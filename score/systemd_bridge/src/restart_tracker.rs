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

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Tracks restart attempts to prevent restart loops
#[derive(Debug)]
pub struct RestartTracker {
    /// Per-application restart state
    app_state: HashMap<String, AppRestartState>,
    /// Maximum restarts within the window
    max_restarts_per_window: u32,
    /// Time window for counting restarts
    window_duration: Duration,
    /// Minimum backoff between restarts
    min_backoff: Duration,
    /// Maximum backoff between restarts
    max_backoff: Duration,
}

#[derive(Debug)]
struct AppRestartState {
    /// Recent restart timestamps
    restart_times: Vec<Instant>,
    /// Last restart attempt
    last_restart: Option<Instant>,
    /// Current backoff multiplier
    backoff_level: u32,
    /// Total restarts since daemon started
    total_restarts: u32,
}

impl RestartTracker {
    pub fn new() -> Self {
        Self {
            app_state: HashMap::new(),
            max_restarts_per_window: 5,
            window_duration: Duration::from_secs(60),
            min_backoff: Duration::from_secs(5),
            max_backoff: Duration::from_secs(300), // 5 minutes
        }
    }

    /// Check if restart is allowed for an application
    pub fn should_restart(&mut self, app_id: &str) -> RestartDecision {
        let now = Instant::now();

        let state = self
            .app_state
            .entry(app_id.to_string())
            .or_insert_with(|| AppRestartState {
                restart_times: Vec::new(),
                last_restart: None,
                backoff_level: 0,
                total_restarts: 0,
            });

        // Clean up old restart times outside the window
        state
            .restart_times
            .retain(|&t| now.duration_since(t) < self.window_duration);

        // Check if we've exceeded the max restarts in the window
        if state.restart_times.len() >= self.max_restarts_per_window as usize {
            return RestartDecision::TooManyRestarts {
                count: state.restart_times.len() as u32,
                window_secs: self.window_duration.as_secs(),
            };
        }

        // Check backoff period
        if let Some(last) = state.last_restart {
            let backoff_level = state.backoff_level;
            let backoff = self.calculate_backoff(backoff_level);
            let elapsed = now.duration_since(last);

            if elapsed < backoff {
                let remaining = backoff - elapsed;
                return RestartDecision::InBackoff {
                    remaining_secs: remaining.as_secs(),
                    backoff_secs: backoff.as_secs(),
                };
            }
        }

        RestartDecision::Allowed
    }

    /// Record a restart attempt
    pub fn record_restart(&mut self, app_id: &str) {
        let now = Instant::now();

        let state = self
            .app_state
            .entry(app_id.to_string())
            .or_insert_with(|| AppRestartState {
                restart_times: Vec::new(),
                last_restart: None,
                backoff_level: 0,
                total_restarts: 0,
            });

        state.restart_times.push(now);
        state.last_restart = Some(now);
        // Increment backoff level and total restarts
        state.backoff_level = state.backoff_level.saturating_add(1);
        state.total_restarts = state.total_restarts.saturating_add(1);

        tracing::debug!(
            "Recorded restart for {}: {} restarts in window, backoff level {}, total {}",
            app_id,
            state.restart_times.len(),
            state.backoff_level,
            state.total_restarts
        );
    }

    /// Reset restart tracking for an application (e.g., after successful recovery)
    pub fn reset(&mut self, app_id: &str) {
        if let Some(state) = self.app_state.get_mut(app_id) {
            state.backoff_level = 0;
            tracing::debug!("Reset restart tracking for {}", app_id);
        }
    }

    /// Calculate backoff duration based on level (exponential backoff)
    fn calculate_backoff(&self, level: u32) -> Duration {
        if level == 0 {
            return Duration::ZERO;
        }

        // Exponential backoff: min_backoff * 2^(level-1)
        let multiplier = 2u64.pow((level - 1).min(8));
        let backoff_millis = self.min_backoff.as_millis() as u64 * multiplier;
        let backoff = Duration::from_millis(backoff_millis);

        if backoff > self.max_backoff {
            self.max_backoff
        } else {
            backoff
        }
    }

    /// Get statistics for an application
    pub fn get_stats(&self, app_id: &str) -> Option<RestartStats> {
        self.app_state.get(app_id).map(|state| RestartStats {
            restarts_in_window: state.restart_times.len() as u32,
            backoff_level: state.backoff_level,
            last_restart: state.last_restart,
        })
    }

    /// Get statistics for all applications
    pub fn get_all_stats(&self) -> HashMap<String, RestartStatsExt> {
        self.app_state
            .iter()
            .map(|(app_id, state)| {
                (
                    app_id.clone(),
                    RestartStatsExt {
                        total_restarts: state.total_restarts,
                        recent_restarts: state.restart_times.len() as u32,
                        backoff_level: state.backoff_level,
                    },
                )
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartDecision {
    Allowed,
    InBackoff {
        remaining_secs: u64,
        backoff_secs: u64,
    },
    TooManyRestarts {
        count: u32,
        window_secs: u64,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct RestartStatsExt {
    pub total_restarts: u32,
    pub recent_restarts: u32,
    pub backoff_level: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct RestartStats {
    pub restarts_in_window: u32,
    pub backoff_level: u32,
    pub last_restart: Option<Instant>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_first_restart_allowed() {
        let mut tracker = RestartTracker::new();
        assert_eq!(tracker.should_restart("app1"), RestartDecision::Allowed);
    }

    #[test]
    fn test_backoff() {
        let mut tracker = RestartTracker::new();
        tracker.min_backoff = Duration::from_millis(100);

        // First restart
        assert_eq!(tracker.should_restart("app1"), RestartDecision::Allowed);
        tracker.record_restart("app1");

        // Immediate second restart should be blocked
        match tracker.should_restart("app1") {
            RestartDecision::InBackoff { .. } => (),
            other => panic!("Expected InBackoff, got {:?}", other),
        }

        // After backoff, should be allowed
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(tracker.should_restart("app1"), RestartDecision::Allowed);
    }

    #[test]
    fn test_exponential_backoff() {
        let tracker = RestartTracker::new();

        // Level 0: no backoff
        assert_eq!(tracker.calculate_backoff(0), Duration::ZERO);
        // Level 1: min_backoff (5s)
        assert_eq!(tracker.calculate_backoff(1), Duration::from_secs(5));
        // Level 2: min_backoff * 2 (10s)
        assert_eq!(tracker.calculate_backoff(2), Duration::from_secs(10));
        // Level 3: min_backoff * 4 (20s)
        assert_eq!(tracker.calculate_backoff(3), Duration::from_secs(20));
        // Level 4: min_backoff * 8 (40s)
        assert_eq!(tracker.calculate_backoff(4), Duration::from_secs(40));

        // Should cap at max_backoff (300s)
        assert_eq!(tracker.calculate_backoff(10), Duration::from_secs(300));
    }

    #[test]
    fn test_too_many_restarts() {
        let mut tracker = RestartTracker::new();
        tracker.max_restarts_per_window = 3;
        tracker.window_duration = Duration::from_secs(60);
        tracker.min_backoff = Duration::from_millis(1);

        // Do 3 restarts
        for _ in 0..3 {
            assert_eq!(tracker.should_restart("app1"), RestartDecision::Allowed);
            tracker.record_restart("app1");
            std::thread::sleep(Duration::from_millis(2));
        }

        // 4th should be rejected
        match tracker.should_restart("app1") {
            RestartDecision::TooManyRestarts { count, .. } => assert_eq!(count, 3),
            other => panic!("Expected TooManyRestarts, got {:?}", other),
        }
    }

    #[test]
    fn test_reset() {
        let mut tracker = RestartTracker::new();
        tracker.min_backoff = Duration::from_millis(100);

        tracker.record_restart("app1");

        // Should be in backoff
        match tracker.should_restart("app1") {
            RestartDecision::InBackoff { .. } => (),
            other => panic!("Expected InBackoff, got {:?}", other),
        }

        // Reset
        tracker.reset("app1");

        // Should be allowed now (backoff reset)
        assert_eq!(tracker.should_restart("app1"), RestartDecision::Allowed);
    }

    #[test]
    fn test_stats() {
        let mut tracker = RestartTracker::new();

        assert!(tracker.get_stats("app1").is_none());

        tracker.record_restart("app1");
        let stats = tracker.get_stats("app1").unwrap();
        assert_eq!(stats.restarts_in_window, 1);
        assert_eq!(stats.backoff_level, 1);
        assert!(stats.last_restart.is_some());
    }
}
