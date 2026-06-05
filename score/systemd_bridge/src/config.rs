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

use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub daemon: DaemonConfig,
    pub applications: Vec<ApplicationConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DaemonConfig {
    pub evaluation_cycle_ms: u64,
    pub log_level: String,
    pub enable_stub_mode: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplicationConfig {
    pub identifier: String,
    pub systemd_unit: String,
    pub recovery_action: RecoveryAction,
    pub supervision_rules: Vec<SupervisionRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecoveryAction {
    Restart,
    #[serde(rename = "isolate")]
    Isolate { target: String },
}

#[derive(Debug, Clone, Deserialize)]
pub struct SupervisionRule {
    pub rule_type: RuleType,
    pub min_ms: u64,
    pub max_ms: u64,
    pub failed_cycles_tolerance: u32,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RuleType {
    Deadline,
    Heartbeat,
}

pub fn load_config(path: &Path) -> anyhow::Result<Config> {
    let contents = fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("Failed to read config file {}: {}", path.display(), e))?;

    let config: Config = toml::from_str(&contents)
        .map_err(|e| anyhow::anyhow!("Failed to parse config: {}", e))?;

    // Validate configuration
    validate_config(&config)?;

    Ok(config)
}

fn validate_config(config: &Config) -> anyhow::Result<()> {
    if config.daemon.evaluation_cycle_ms == 0 {
        anyhow::bail!("evaluation_cycle_ms must be greater than 0");
    }

    if config.applications.is_empty() {
        anyhow::bail!("At least one application must be configured");
    }

    for app in &config.applications {
        if app.identifier.is_empty() {
            anyhow::bail!("Application identifier cannot be empty");
        }

        if app.systemd_unit.is_empty() {
            anyhow::bail!("Application systemd_unit cannot be empty");
        }

        if app.supervision_rules.is_empty() {
            anyhow::bail!("Application {} must have at least one supervision rule", app.identifier);
        }

        for rule in &app.supervision_rules {
            if rule.min_ms >= rule.max_ms {
                anyhow::bail!(
                    "Application {}: min_ms ({}) must be less than max_ms ({})",
                    app.identifier,
                    rule.min_ms,
                    rule.max_ms
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_valid_config() {
        let toml = r#"
            [daemon]
            evaluation_cycle_ms = 50
            log_level = "info"
            enable_stub_mode = true

            [[applications]]
            identifier = "test_app"
            systemd_unit = "test.service"
            recovery_action = "restart"

            [[applications.supervision_rules]]
            rule_type = "deadline"
            min_ms = 50
            max_ms = 150
            failed_cycles_tolerance = 2
        "#;

        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.daemon.evaluation_cycle_ms, 50);
        assert_eq!(config.applications.len(), 1);
        assert_eq!(config.applications[0].identifier, "test_app");
        assert_eq!(config.applications[0].supervision_rules.len(), 1);
    }

    #[test]
    fn test_validate_min_max() {
        let toml = r#"
            [daemon]
            evaluation_cycle_ms = 50
            log_level = "info"
            enable_stub_mode = true

            [[applications]]
            identifier = "test_app"
            systemd_unit = "test.service"
            recovery_action = "restart"

            [[applications.supervision_rules]]
            rule_type = "deadline"
            min_ms = 150
            max_ms = 50
            failed_cycles_tolerance = 2
        "#;

        let config: Config = toml::from_str(toml).unwrap();
        let result = validate_config(&config);
        assert!(result.is_err());
    }
}
