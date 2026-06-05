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

use crate::config::SupervisionRule;
use crate::supervision::SupervisionStatus;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// State for heartbeat supervision
#[derive(Debug)]
pub struct HeartbeatState {
    /// Recent heartbeat timestamps within the reference cycle
    heartbeats: VecDeque<Instant>,
    /// Current violation count
    pub current_violations: u32,
    /// Last evaluation time
    last_evaluation: Instant,
}

impl HeartbeatState {
    pub fn new() -> Self {
        Self {
            heartbeats: VecDeque::new(),
            current_violations: 0,
            last_evaluation: Instant::now(),
        }
    }

    pub fn report_heartbeat(&mut self, timestamp: Instant) {
        self.heartbeats.push_back(timestamp);
        self.current_violations = 0;
    }

    /// Clean up old heartbeats outside the reference window
    fn cleanup_old_heartbeats(&mut self, reference_cycle: Duration, now: Instant) {
        while let Some(&oldest) = self.heartbeats.front() {
            if now.duration_since(oldest) > reference_cycle {
                self.heartbeats.pop_front();
            } else {
                break;
            }
        }
    }
}

/// Evaluate heartbeat supervision
///
/// Heartbeat monitoring checks that an application sends periodic "alive" signals
/// within expected frequency bounds (min/max indications per reference cycle).
pub fn evaluate_heartbeat(
    rule: &SupervisionRule,
    state: &mut HeartbeatState,
    now: Instant,
) -> SupervisionStatus {
    let reference_cycle = Duration::from_millis(rule.max_ms);

    // Clean up old heartbeats
    state.cleanup_old_heartbeats(reference_cycle, now);

    let heartbeat_count = state.heartbeats.len() as u64;

    // Calculate expected heartbeats based on min/max ms as cycle time
    // min_ms = minimum time between heartbeats (max frequency)
    // max_ms = maximum time between heartbeats (min frequency / reference cycle)

    // For heartbeat, we interpret differently than deadline:
    // The reference cycle is max_ms
    // Expected heartbeats per cycle = reference_cycle / expected_interval
    // We expect at least: reference_cycle / max_interval (slower heartbeat)
    // We expect at most: reference_cycle / min_interval (faster heartbeat)

    let min_interval = Duration::from_millis(rule.min_ms);
    let max_expected = (reference_cycle.as_millis() / min_interval.as_millis()).max(1) as u64;
    let min_expected = 1; // At least 1 heartbeat per reference cycle

    // Check if we have too few heartbeats
    if heartbeat_count < min_expected {
        state.current_violations += 1;
        tracing::debug!(
            "Heartbeat violation: too few ({} < {} expected)",
            heartbeat_count,
            min_expected
        );
        return SupervisionStatus::TooLate; // Too slow / missing heartbeats
    }

    // Check if we have too many heartbeats
    if heartbeat_count > max_expected {
        state.current_violations += 1;
        tracing::debug!(
            "Heartbeat violation: too many ({} > {} expected)",
            heartbeat_count,
            max_expected
        );
        return SupervisionStatus::TooEarly; // Too fast / excessive heartbeats
    }

    // Heartbeat count is within bounds
    state.current_violations = 0;
    SupervisionStatus::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RuleType;

    #[test]
    fn test_heartbeat_within_bounds() {
        let rule = SupervisionRule {
            rule_type: RuleType::Heartbeat,
            min_ms: 50,  // Max 1 heartbeat per 50ms (20 Hz)
            max_ms: 200, // Reference cycle: 200ms
            failed_cycles_tolerance: 1,
        };

        let mut state = HeartbeatState::new();
        let now = Instant::now();

        // Report 2 heartbeats in 200ms window (expected: 1-4)
        state.report_heartbeat(now - Duration::from_millis(150));
        state.report_heartbeat(now - Duration::from_millis(50));

        let status = evaluate_heartbeat(&rule, &mut state, now);
        assert_eq!(status, SupervisionStatus::Ok);
        assert_eq!(state.current_violations, 0);
    }

    #[test]
    fn test_heartbeat_too_few() {
        let rule = SupervisionRule {
            rule_type: RuleType::Heartbeat,
            min_ms: 50,
            max_ms: 200,
            failed_cycles_tolerance: 1,
        };

        let mut state = HeartbeatState::new();
        let now = Instant::now();

        // No heartbeats in window
        let status = evaluate_heartbeat(&rule, &mut state, now);
        assert_eq!(status, SupervisionStatus::TooLate);
        assert_eq!(state.current_violations, 1);
    }

    #[test]
    fn test_heartbeat_cleanup() {
        let rule = SupervisionRule {
            rule_type: RuleType::Heartbeat,
            min_ms: 50,
            max_ms: 200,
            failed_cycles_tolerance: 1,
        };

        let mut state = HeartbeatState::new();
        let now = Instant::now();

        // Add old heartbeats that should be cleaned up
        state.report_heartbeat(now - Duration::from_millis(300));
        state.report_heartbeat(now - Duration::from_millis(250));
        // Add recent heartbeat
        state.report_heartbeat(now - Duration::from_millis(100));

        assert_eq!(state.heartbeats.len(), 3);

        // Evaluate - should clean up old ones
        let _status = evaluate_heartbeat(&rule, &mut state, now);

        // Only recent heartbeat should remain
        assert_eq!(state.heartbeats.len(), 1);
    }

    #[test]
    fn test_heartbeat_recovery() {
        let rule = SupervisionRule {
            rule_type: RuleType::Heartbeat,
            min_ms: 50,
            max_ms: 200,
            failed_cycles_tolerance: 2,
        };

        let mut state = HeartbeatState::new();
        let now = Instant::now();

        // First violation (no heartbeats)
        let _status = evaluate_heartbeat(&rule, &mut state, now);
        assert_eq!(state.current_violations, 1);

        // Report heartbeat (recovery)
        state.report_heartbeat(now);

        // Violations should be reset
        assert_eq!(state.current_violations, 0);
    }
}
