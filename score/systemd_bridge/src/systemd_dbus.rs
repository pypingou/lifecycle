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

use zbus::{proxy, Connection};

/// D-Bus proxy for systemd Manager interface
#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
trait SystemdManager {
    /// Restart a unit
    fn restart_unit(&self, name: &str, mode: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    /// Start a unit (used for isolate)
    fn start_unit(&self, name: &str, mode: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    /// Stop a unit
    fn stop_unit(&self, name: &str, mode: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    /// Get unit state
    fn get_unit(&self, name: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

/// Real systemd D-Bus client
pub struct SystemdDbusClient {
    connection: Connection,
}

impl SystemdDbusClient {
    /// Create a new D-Bus client connected to system bus
    pub async fn new() -> anyhow::Result<Self> {
        let connection = Connection::system().await.map_err(|e| {
            anyhow::anyhow!("Failed to connect to system D-Bus: {}. Are you running with sufficient permissions?", e)
        })?;

        Ok(Self { connection })
    }

    /// Restart a systemd unit
    pub async fn restart_service(&self, unit_name: &str) -> anyhow::Result<()> {
        tracing::info!("Restarting systemd unit: {}", unit_name);

        let proxy = SystemdManagerProxy::new(&self.connection)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create systemd proxy: {}", e))?;

        let job_path = proxy
            .restart_unit(unit_name, "replace")
            .await
            .map_err(|e| anyhow::anyhow!("Failed to restart unit {}: {}", unit_name, e))?;

        tracing::info!(
            "Restart job created for {}: {}",
            unit_name,
            job_path.as_str()
        );

        Ok(())
    }

    /// Isolate to a target (switch system state)
    pub async fn isolate_target(&self, target_name: &str) -> anyhow::Result<()> {
        tracing::info!("Isolating to systemd target: {}", target_name);

        let proxy = SystemdManagerProxy::new(&self.connection)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create systemd proxy: {}", e))?;

        let job_path = proxy
            .start_unit(target_name, "isolate")
            .await
            .map_err(|e| anyhow::anyhow!("Failed to isolate to {}: {}", target_name, e))?;

        tracing::info!(
            "Isolate job created for {}: {}",
            target_name,
            job_path.as_str()
        );

        Ok(())
    }

    /// Stop a systemd unit
    pub async fn stop_service(&self, unit_name: &str) -> anyhow::Result<()> {
        tracing::info!("Stopping systemd unit: {}", unit_name);

        let proxy = SystemdManagerProxy::new(&self.connection)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create systemd proxy: {}", e))?;

        let job_path = proxy
            .stop_unit(unit_name, "replace")
            .await
            .map_err(|e| anyhow::anyhow!("Failed to stop unit {}: {}", unit_name, e))?;

        tracing::info!(
            "Stop job created for {}: {}",
            unit_name,
            job_path.as_str()
        );

        Ok(())
    }

    /// Check if a unit exists
    pub async fn unit_exists(&self, unit_name: &str) -> bool {
        let proxy = match SystemdManagerProxy::new(&self.connection).await {
            Ok(p) => p,
            Err(_) => return false,
        };

        proxy.get_unit(unit_name).await.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore] // Requires systemd D-Bus to be available
    async fn test_dbus_connection() {
        let result = SystemdDbusClient::new().await;
        // This will fail in CI but shows the API works
        match result {
            Ok(_) => println!("D-Bus connection successful"),
            Err(e) => println!("D-Bus connection failed (expected in test env): {}", e),
        }
    }
}
