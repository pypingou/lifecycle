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

use crate::restart_tracker::RestartTracker;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Prometheus-format metrics exporter
pub struct MetricsCollector {
    /// Application-level supervision violation counts
    supervision_violations: Arc<RwLock<HashMap<String, u64>>>,
    /// Application-level recovery action counts
    recovery_actions: Arc<RwLock<HashMap<String, u64>>>,
    /// Checkpoint counts
    checkpoints_received: Arc<RwLock<HashMap<String, u64>>>,
}

impl MetricsCollector {
    pub fn new() -> Self {
        Self {
            supervision_violations: Arc::new(RwLock::new(HashMap::new())),
            recovery_actions: Arc::new(RwLock::new(HashMap::new())),
            checkpoints_received: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn record_violation(&self, app_id: &str) {
        let mut violations = self.supervision_violations.write().await;
        *violations.entry(app_id.to_string()).or_insert(0) += 1;
    }

    pub async fn record_recovery(&self, app_id: &str) {
        let mut actions = self.recovery_actions.write().await;
        *actions.entry(app_id.to_string()).or_insert(0) += 1;
    }

    pub async fn record_checkpoint(&self, app_id: &str) {
        let mut checkpoints = self.checkpoints_received.write().await;
        *checkpoints.entry(app_id.to_string()).or_insert(0) += 1;
    }

    /// Export metrics in Prometheus text format
    pub async fn export_prometheus(
        &self,
        restart_tracker: &RestartTracker,
    ) -> String {
        let violations = self.supervision_violations.read().await;
        let actions = self.recovery_actions.read().await;
        let checkpoints = self.checkpoints_received.read().await;

        let mut output = String::new();

        // Supervision violations
        output.push_str("# HELP score_supervision_violations_total Total supervision violations by application\n");
        output.push_str("# TYPE score_supervision_violations_total counter\n");
        for (app_id, count) in violations.iter() {
            output.push_str(&format!(
                "score_supervision_violations_total{{app=\"{}\"}} {}\n",
                app_id, count
            ));
        }

        // Recovery actions
        output.push_str("\n# HELP score_recovery_actions_total Total recovery actions triggered by application\n");
        output.push_str("# TYPE score_recovery_actions_total counter\n");
        for (app_id, count) in actions.iter() {
            output.push_str(&format!(
                "score_recovery_actions_total{{app=\"{}\"}} {}\n",
                app_id, count
            ));
        }

        // Checkpoints received
        output.push_str("\n# HELP score_checkpoints_received_total Total checkpoints received by application\n");
        output.push_str("# TYPE score_checkpoints_received_total counter\n");
        for (app_id, count) in checkpoints.iter() {
            output.push_str(&format!(
                "score_checkpoints_received_total{{app=\"{}\"}} {}\n",
                app_id, count
            ));
        }

        // Restart statistics
        let stats = restart_tracker.get_all_stats();

        output.push_str("\n# HELP score_restart_count Total restarts by application\n");
        output.push_str("# TYPE score_restart_count counter\n");
        for (app_id, stat) in &stats {
            output.push_str(&format!(
                "score_restart_count{{app=\"{}\"}} {}\n",
                app_id, stat.total_restarts
            ));
        }

        output.push_str("\n# HELP score_backoff_level Current exponential backoff level\n");
        output.push_str("# TYPE score_backoff_level gauge\n");
        for (app_id, stat) in &stats {
            output.push_str(&format!(
                "score_backoff_level{{app=\"{}\"}} {}\n",
                app_id, stat.backoff_level
            ));
        }

        output.push_str("\n# HELP score_recent_restarts Restarts in current rate limit window\n");
        output.push_str("# TYPE score_recent_restarts gauge\n");
        for (app_id, stat) in &stats {
            output.push_str(&format!(
                "score_recent_restarts{{app=\"{}\"}} {}\n",
                app_id, stat.recent_restarts
            ));
        }

        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_metrics_collection() {
        let collector = MetricsCollector::new();

        collector.record_violation("app1").await;
        collector.record_violation("app1").await;
        collector.record_recovery("app1").await;
        collector.record_checkpoint("app1").await;
        collector.record_checkpoint("app1").await;
        collector.record_checkpoint("app1").await;

        let restart_tracker = RestartTracker::new();
        let output = collector.export_prometheus(&restart_tracker).await;

        assert!(output.contains("score_supervision_violations_total{app=\"app1\"} 2"));
        assert!(output.contains("score_recovery_actions_total{app=\"app1\"} 1"));
        assert!(output.contains("score_checkpoints_received_total{app=\"app1\"} 3"));
    }

    #[tokio::test]
    async fn test_multiple_apps() {
        let collector = MetricsCollector::new();

        collector.record_violation("app1").await;
        collector.record_violation("app2").await;
        collector.record_violation("app2").await;

        let restart_tracker = RestartTracker::new();
        let output = collector.export_prometheus(&restart_tracker).await;

        assert!(output.contains("score_supervision_violations_total{app=\"app1\"} 1"));
        assert!(output.contains("score_supervision_violations_total{app=\"app2\"} 2"));
    }

    #[tokio::test]
    async fn test_prometheus_format() {
        let collector = MetricsCollector::new();
        collector.record_checkpoint("test").await;

        let restart_tracker = RestartTracker::new();
        let output = collector.export_prometheus(&restart_tracker).await;

        // Check format
        assert!(output.contains("# HELP"));
        assert!(output.contains("# TYPE"));
        assert!(output.contains("score_"));
        assert!(output.contains("{app="));
    }
}
