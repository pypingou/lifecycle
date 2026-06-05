// *******************************************************************************
// Copyright (c) 2026 Contributors to the Eclipse Foundation
//
// See the NOTICE file(s) distributed with this work for additional
// information regarding copyright ownership.
//
// This program and the accompanying materials are made available under the
// terms of the Apache License Version 2.0 which is available at
// https://www.apache.org/licenses/LICENSE-2.0
//
// SPDX-License-Identifier: Apache-2.0
// *******************************************************************************

use crate::checkpoint_reader::CheckpointReader;
use crate::config::{load_config, ApplicationConfig, Config, RecoveryAction, RuleType};
use crate::heartbeat::{evaluate_heartbeat, HeartbeatState};
use crate::metrics::MetricsCollector;
use crate::restart_tracker::{RestartDecision, RestartTracker};
use crate::supervision::{evaluate_deadline, DeadlineState, SupervisionStatus};
use crate::systemd_client::SystemdClient;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use tokio::time::{interval, Duration};

enum SupervisionState {
    Deadline(DeadlineState),
    Heartbeat(HeartbeatState),
}

pub struct EvaluationWorker {
    config: Arc<RwLock<Config>>,
    checkpoint_reader: CheckpointReader,
    systemd_client: SystemdClient,
    supervision_states: HashMap<String, SupervisionState>,
    restart_tracker: RestartTracker,
    metrics: Arc<MetricsCollector>,
}

impl EvaluationWorker {
    pub fn new(
        config: Arc<RwLock<Config>>,
        checkpoint_reader: CheckpointReader,
        systemd_client: SystemdClient,
        metrics: Arc<MetricsCollector>,
    ) -> Self {
        Self {
            config,
            checkpoint_reader,
            systemd_client,
            supervision_states: HashMap::new(),
            restart_tracker: RestartTracker::new(),
            metrics,
        }
    }

    pub fn restart_tracker(&self) -> &RestartTracker {
        &self.restart_tracker
    }

    pub fn metrics(&self) -> Arc<MetricsCollector> {
        Arc::clone(&self.metrics)
    }

    pub async fn run(
        &mut self,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
        mut reload: tokio::sync::watch::Receiver<bool>,
        config_path: PathBuf,
    ) {
        let evaluation_cycle = {
            let config = self.config.read().await;
            Duration::from_millis(config.daemon.evaluation_cycle_ms)
        };
        let mut ticker = interval(evaluation_cycle);

        tracing::info!(
            "Evaluation worker started with {}ms cycle",
            evaluation_cycle.as_millis()
        );

        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    self.evaluate_all().await;
                }
                _ = reload.changed() => {
                    if *reload.borrow() {
                        tracing::info!("Reloading configuration from {:?}", config_path);
                        match load_config(&config_path) {
                            Ok(new_config) => {
                                let mut config = self.config.write().await;
                                *config = new_config;
                                tracing::info!("Configuration reloaded successfully");

                                // Update ticker with new cycle time
                                let new_cycle = Duration::from_millis(config.daemon.evaluation_cycle_ms);
                                if new_cycle != evaluation_cycle {
                                    ticker = interval(new_cycle);
                                    tracing::info!("Evaluation cycle updated to {}ms", new_cycle.as_millis());
                                }
                            }
                            Err(e) => {
                                tracing::error!("Failed to reload configuration: {}", e);
                                tracing::warn!("Continuing with previous configuration");
                            }
                        }
                    }
                }
                _ = shutdown.changed() => {
                    tracing::info!("Evaluation worker shutting down");
                    break;
                }
            }
        }
    }

    async fn evaluate_all(&mut self) {
        // Clone config to avoid borrow checker issues
        let applications = {
            let config = self.config.read().await;
            config.applications.clone()
        };

        for app_config in &applications {
            self.evaluate_application(app_config).await;
        }
    }

    async fn evaluate_application(&mut self, app: &ApplicationConfig) {
        let events = self.checkpoint_reader.read_checkpoints(&app.identifier);
        let now = Instant::now();

        // Evaluate supervision rules and collect recovery needs
        let mut needs_recovery = false;

        for rule in &app.supervision_rules {
            let key = format!("{}_{:?}", app.identifier, rule.rule_type);

            // Get or create supervision state based on rule type
            let state = self
                .supervision_states
                .entry(key.clone())
                .or_insert_with(|| match rule.rule_type {
                    RuleType::Deadline => SupervisionState::Deadline(DeadlineState::new()),
                    RuleType::Heartbeat => SupervisionState::Heartbeat(HeartbeatState::new()),
                });

            // Update state with received checkpoints
            for event in &events {
                match state {
                    SupervisionState::Deadline(s) => s.report_checkpoint(event.timestamp),
                    SupervisionState::Heartbeat(s) => s.report_heartbeat(event.timestamp),
                }

                // Record checkpoint metric
                self.metrics.record_checkpoint(&app.identifier).await;

                tracing::trace!(
                    "Received checkpoint from {} ({:?}) at {:?}",
                    app.identifier,
                    rule.rule_type,
                    event.timestamp
                );
            }

            // Evaluate based on rule type
            let (status, violations) = match state {
                SupervisionState::Deadline(s) => {
                    let status = evaluate_deadline(rule, s, now);
                    (status, s.current_violations)
                }
                SupervisionState::Heartbeat(s) => {
                    let status = evaluate_heartbeat(rule, s, now);
                    (status, s.current_violations)
                }
            };

            match status {
                SupervisionStatus::Ok => {
                    // All good
                }
                SupervisionStatus::TooEarly | SupervisionStatus::TooLate => {
                    // Record violation metric
                    self.metrics.record_violation(&app.identifier).await;

                    if violations > rule.failed_cycles_tolerance {
                        tracing::error!(
                            "Supervision expired for app {} ({:?}): {:?} (violations: {}, tolerance: {})",
                            app.identifier,
                            rule.rule_type,
                            status,
                            violations,
                            rule.failed_cycles_tolerance
                        );
                        needs_recovery = true;
                    } else {
                        tracing::warn!(
                            "Supervision violation for app {} ({:?}): {:?} (violations: {}/{})",
                            app.identifier,
                            rule.rule_type,
                            status,
                            violations,
                            rule.failed_cycles_tolerance
                        );
                    }
                }
                SupervisionStatus::Expired => {
                    // Already handled above
                }
            }
        }

        // Trigger recovery if needed (after state mutation is complete)
        if needs_recovery {
            self.trigger_recovery(app).await;
        }
    }

    async fn trigger_recovery(&mut self, app: &ApplicationConfig) {
        // Check restart limits
        match self.restart_tracker.should_restart(&app.identifier) {
            RestartDecision::Allowed => {
                tracing::info!(
                    "Triggering recovery action for app {}: {:?}",
                    app.identifier,
                    app.recovery_action
                );

                let result = match &app.recovery_action {
                    RecoveryAction::Restart => {
                        self.systemd_client.restart_service(&app.systemd_unit).await
                    }
                    RecoveryAction::Isolate { target } => {
                        self.systemd_client.isolate_target(target).await
                    }
                };

                match result {
                    Ok(_) => {
                        self.restart_tracker.record_restart(&app.identifier);
                        self.metrics.record_recovery(&app.identifier).await;
                        tracing::info!(
                            "Recovery action completed successfully for {}",
                            app.identifier
                        );
                    }
                    Err(e) => {
                        tracing::error!(
                            "Recovery action failed for {}: {}",
                            app.identifier,
                            e
                        );
                    }
                }
            }
            RestartDecision::InBackoff {
                remaining_secs,
                backoff_secs,
            } => {
                tracing::warn!(
                    "Restart blocked for {} due to backoff: {}/{}s remaining",
                    app.identifier,
                    remaining_secs,
                    backoff_secs
                );
            }
            RestartDecision::TooManyRestarts {
                count,
                window_secs,
            } => {
                tracing::error!(
                    "Restart blocked for {}: {} restarts in {}s window (restart loop detected)",
                    app.identifier,
                    count,
                    window_secs
                );
            }
        }
    }
}
