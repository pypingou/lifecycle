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

mod checkpoint_reader;
mod config;
mod heartbeat;
mod metrics;
mod restart_tracker;
mod supervision;
mod systemd_client;
mod systemd_dbus;
mod worker;

use checkpoint_reader::CheckpointReader;
use config::load_config;
use metrics::MetricsCollector;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use systemd_client::SystemdClient;
use tokio::sync::{watch, RwLock};
use worker::EvaluationWorker;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Parse command line arguments
    let config_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/score/systemd-bridge.toml"));

    // Load configuration
    let config = load_config(&config_path)?;

    // Initialize logging based on config
    let log_level = match config.daemon.log_level.as_str() {
        "trace" => "trace",
        "debug" => "debug",
        "info" => "info",
        "warn" => "warn",
        "error" => "error",
        _ => "info",
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(log_level)),
        )
        .init();

    tracing::info!("SCORE systemd bridge starting");
    tracing::info!("Configuration loaded from: {}", config_path.display());
    tracing::info!(
        "Monitoring {} applications",
        config.applications.len()
    );

    if config.daemon.enable_stub_mode {
        tracing::warn!("Running in STUB mode - systemd actions will be logged only");
    }

    // Setup signal handling
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (reload_tx, reload_rx) = watch::channel(false);

    let config_path_clone = config_path.clone();
    let mut signals = signal_hook::iterator::Signals::new(&[SIGINT, SIGTERM, SIGHUP])?;
    std::thread::spawn(move || {
        for sig in signals.forever() {
            match sig {
                SIGHUP => {
                    tracing::info!("Received SIGHUP, reloading configuration");
                    let _ = reload_tx.send_replace(true);
                }
                SIGINT | SIGTERM => {
                    tracing::info!("Received signal {:?}, initiating shutdown", sig);
                    let _ = shutdown_tx.send(true);
                    break;
                }
                _ => {}
            }
        }
    });

    // Create checkpoint reader with all configured application IDs
    let app_ids: Vec<String> = config
        .applications
        .iter()
        .map(|a| a.identifier.clone())
        .collect();

    tracing::info!("Initializing checkpoint reader for apps: {:?}", app_ids);
    let checkpoint_reader = CheckpointReader::new(app_ids);

    // Create systemd client (async because it may connect to D-Bus)
    tracing::info!("Initializing systemd client...");
    let systemd_client = SystemdClient::new(config.daemon.enable_stub_mode).await;

    // Wrap config in RwLock for hot-reload
    let config_lock = Arc::new(RwLock::new(config));

    // Create metrics collector
    let metrics = Arc::new(MetricsCollector::new());

    // Start metrics HTTP server if configured
    let metrics_addr: Option<SocketAddr> = std::env::var("METRICS_ADDR")
        .ok()
        .and_then(|s| s.parse().ok());

    if let Some(addr) = metrics_addr {
        tracing::info!("Starting Prometheus metrics server on {}", addr);
        let metrics_clone = Arc::clone(&metrics);
        tokio::spawn(async move {
            if let Err(e) = start_metrics_server(addr, metrics_clone).await {
                tracing::error!("Metrics server error: {}", e);
            }
        });
    }

    // Create and start evaluation worker
    let mut worker = EvaluationWorker::new(
        Arc::clone(&config_lock),
        checkpoint_reader,
        systemd_client,
        Arc::clone(&metrics),
    );

    worker.run(shutdown_rx, reload_rx, config_path_clone).await;

    tracing::info!("SCORE systemd bridge stopped");
    Ok(())
}

async fn start_metrics_server(
    addr: SocketAddr,
    metrics: Arc<MetricsCollector>,
) -> anyhow::Result<()> {
    use http_body_util::Full;
    use hyper::body::Bytes;
    use hyper::{Request, Response};
    use hyper_util::rt::TokioIo;
    use std::convert::Infallible;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind(addr).await?;
    tracing::info!("Metrics server listening on http://{}/metrics", addr);

    loop {
        let (stream, _) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let metrics_clone = Arc::clone(&metrics);

        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req: Request<hyper::body::Incoming>| {
                let metrics = Arc::clone(&metrics_clone);
                async move {
                    if req.uri().path() == "/metrics" {
                        // Export Prometheus metrics (with empty restart tracker for now)
                        let tracker = restart_tracker::RestartTracker::new();
                        let output = metrics.export_prometheus(&tracker).await;
                        Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(output))))
                    } else {
                        // 404 for other paths
                        let mut response = Response::new(Full::new(Bytes::from("Not Found")));
                        *response.status_mut() = hyper::StatusCode::NOT_FOUND;
                        Ok::<_, Infallible>(response)
                    }
                }
            });

            if let Err(e) = hyper::server::conn::http1::Builder::new()
                .serve_connection(io, service)
                .await
            {
                tracing::error!("Error serving connection: {}", e);
            }
        });
    }
}
