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
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct DeadlineState {
    pub last_checkpoint: Option<Instant>,
    pub current_violations: u32,
}

impl DeadlineState {
    pub fn new() -> Self {
        Self {
            last_checkpoint: None,
            current_violations: 0,
        }
    }

    pub fn report_checkpoint(&mut self, timestamp: Instant) {
        self.last_checkpoint = Some(timestamp);
        self.current_violations = 0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisionStatus {
    Ok,
    TooEarly,
    TooLate,
    Expired,
}

pub fn evaluate_deadline(
    rule: &SupervisionRule,
    state: &mut DeadlineState,
    now: Instant,
) -> SupervisionStatus {
    match state.last_checkpoint {
        None => SupervisionStatus::Ok, // First checkpoint not yet received
        Some(last) => {
            let elapsed = now.duration_since(last);
            let min = Duration::from_millis(rule.min_ms);
            let max = Duration::from_millis(rule.max_ms);

            if elapsed < min {
                state.current_violations += 1;
                tracing::debug!(
                    "Deadline violation: too early ({}ms < {}ms)",
                    elapsed.as_millis(),
                    rule.min_ms
                );
                SupervisionStatus::TooEarly
            } else if elapsed > max {
                state.current_violations += 1;
                tracing::debug!(
                    "Deadline violation: too late ({}ms > {}ms)",
                    elapsed.as_millis(),
                    rule.max_ms
                );
                SupervisionStatus::TooLate
            } else {
                state.current_violations = 0;
                SupervisionStatus::Ok
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RuleType;

    #[test]
    fn test_deadline_first_checkpoint() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 1,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        let status = evaluate_deadline(&rule, &mut state, now);
        assert_eq!(status, SupervisionStatus::Ok);
    }

    #[test]
    fn test_deadline_within_bounds() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 1,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        state.report_checkpoint(now);

        let future = now + Duration::from_millis(100);
        let status = evaluate_deadline(&rule, &mut state, future);

        assert_eq!(status, SupervisionStatus::Ok);
        assert_eq!(state.current_violations, 0);
    }

    #[test]
    fn test_deadline_too_early() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 1,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        state.report_checkpoint(now);

        let future = now + Duration::from_millis(20);
        let status = evaluate_deadline(&rule, &mut state, future);

        assert_eq!(status, SupervisionStatus::TooEarly);
        assert_eq!(state.current_violations, 1);
    }

    #[test]
    fn test_deadline_too_late() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 1,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        state.report_checkpoint(now);

        let future = now + Duration::from_millis(200);
        let status = evaluate_deadline(&rule, &mut state, future);

        assert_eq!(status, SupervisionStatus::TooLate);
        assert_eq!(state.current_violations, 1);
    }

    #[test]
    fn test_deadline_tolerance() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 2,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        state.report_checkpoint(now);

        // First violation
        let future1 = now + Duration::from_millis(200);
        let status1 = evaluate_deadline(&rule, &mut state, future1);
        assert_eq!(status1, SupervisionStatus::TooLate);
        assert_eq!(state.current_violations, 1);

        // Second violation
        let future2 = future1 + Duration::from_millis(200);
        let status2 = evaluate_deadline(&rule, &mut state, future2);
        assert_eq!(status2, SupervisionStatus::TooLate);
        assert_eq!(state.current_violations, 2);

        // Third violation exceeds tolerance
        let future3 = future2 + Duration::from_millis(200);
        let _status3 = evaluate_deadline(&rule, &mut state, future3);
        assert_eq!(state.current_violations, 3);
        assert!(state.current_violations > rule.failed_cycles_tolerance);
    }

    #[test]
    fn test_deadline_recovery() {
        let rule = SupervisionRule {
            rule_type: RuleType::Deadline,
            min_ms: 50,
            max_ms: 150,
            failed_cycles_tolerance: 2,
        };
        let mut state = DeadlineState::new();
        let now = Instant::now();

        state.report_checkpoint(now);

        // Violation
        let future1 = now + Duration::from_millis(200);
        let _status1 = evaluate_deadline(&rule, &mut state, future1);
        assert_eq!(state.current_violations, 1);

        // Report new checkpoint (recovery)
        state.report_checkpoint(future1);

        // Violations should be reset
        assert_eq!(state.current_violations, 0);
    }
}
