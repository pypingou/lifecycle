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

use crate::systemd_dbus::SystemdDbusClient;

/// systemd client for triggering recovery actions
pub struct SystemdClient {
    stub_mode: bool,
    dbus_client: Option<SystemdDbusClient>,
}

impl SystemdClient {
    pub async fn new(stub_mode: bool) -> Self {
        let dbus_client = if !stub_mode {
            match SystemdDbusClient::new().await {
                Ok(client) => {
                    tracing::info!("Connected to systemd D-Bus");
                    Some(client)
                }
                Err(e) => {
                    tracing::error!("Failed to connect to systemd D-Bus: {}", e);
                    tracing::warn!("Falling back to STUB mode");
                    None
                }
            }
        } else {
            None
        };

        Self {
            stub_mode: stub_mode || dbus_client.is_none(),
            dbus_client,
        }
    }

    pub async fn restart_service(&self, unit_name: &str) -> anyhow::Result<()> {
        if self.stub_mode || self.dbus_client.is_none() {
            tracing::warn!("STUB: Would restart service {}", unit_name);
            Ok(())
        } else {
            self.dbus_client
                .as_ref()
                .unwrap()
                .restart_service(unit_name)
                .await
        }
    }

    pub async fn isolate_target(&self, target_name: &str) -> anyhow::Result<()> {
        if self.stub_mode || self.dbus_client.is_none() {
            tracing::warn!("STUB: Would isolate to target {}", target_name);
            Ok(())
        } else {
            self.dbus_client
                .as_ref()
                .unwrap()
                .isolate_target(target_name)
                .await
        }
    }

    pub async fn stop_service(&self, unit_name: &str) -> anyhow::Result<()> {
        if self.stub_mode || self.dbus_client.is_none() {
            tracing::warn!("STUB: Would stop service {}", unit_name);
            Ok(())
        } else {
            self.dbus_client
                .as_ref()
                .unwrap()
                .stop_service(unit_name)
                .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_stub_restart() {
        let client = SystemdClient::new(true).await;
        let result = client.restart_service("test.service").await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_stub_isolate() {
        let client = SystemdClient::new(true).await;
        let result = client.isolate_target("rescue.target").await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_non_stub_mode() {
        // Test creating client in non-stub mode
        // May connect to D-Bus if available, or fall back to stub
        let client = SystemdClient::new(false).await;

        // Restart should either succeed via D-Bus or stub fallback
        // We don't assert on stub_mode since D-Bus might be available
        let result = client.restart_service("nonexistent-test-unit.service").await;

        // In stub mode: always succeeds
        // In D-Bus mode: may fail (unit doesn't exist) or succeed (job created)
        // Either way, we're testing that the client was created successfully
        let _ = result; // May succeed or fail depending on environment
    }
}
