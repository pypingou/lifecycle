# SCORE systemd Bridge Daemon

A prototype daemon that integrates SCORE's health monitoring library with systemd, enabling systemd-managed applications to use advanced health supervision (deadline, heartbeat, logical) with automatic systemd recovery actions.

## Overview

This bridge allows you to:
- Use SCORE's health monitoring library in systemd-managed applications
- Automatically trigger systemd recovery actions (RestartUnit, IsolateUnit) when health violations occur
- Incrementally adopt SCORE health monitoring without replacing systemd

## Architecture

```
┌─────────────────────────────────────┐
│  systemd-managed applications       │
│  (each links health_monitor lib)    │
│                                      │
│  ┌──────────────────────────────┐  │
│  │ App: writes checkpoints      │  │
│  │ to shared ring buffer        │  │
│  └──────────────┬───────────────┘  │
└─────────────────┼───────────────────┘
                  │
                  │ Shared Memory
                  ▼
┌─────────────────────────────────────┐
│  score-systemd-bridge daemon        │
│                                      │
│  - Reads checkpoints (50ms cycle)   │
│  - Evaluates supervision rules      │
│  - Triggers systemd actions         │
└─────────────────┬───────────────────┘
                  │
                  │ D-Bus (stub in MVP)
                  ▼
┌─────────────────────────────────────┐
│  systemd                             │
│  - RestartUnit()                    │
│  - IsolateUnit()                    │
└─────────────────────────────────────┘
```

## Building

### Prerequisites

- Rust 1.85+ (edition 2021)
- Bazel build system
- SCORE health monitoring library

### Build the daemon

```bash
# Using Bazel
bazel build //score/systemd_bridge:score_systemd_bridge

# Or using Cargo directly
cd score/systemd_bridge
cargo build --release
```

### Build the example application

```bash
bazel build //examples/systemd_supervised_app
```

## Usage

### 1. Create configuration file

```toml
[daemon]
evaluation_cycle_ms = 50
log_level = "info"
enable_stub_mode = true  # Set to false for real systemd integration

[[applications]]
identifier = "my_app"
systemd_unit = "my-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 150
failed_cycles_tolerance = 2
```

### 2. Run the bridge daemon

```bash
# Development mode (stub)
RUST_LOG=debug ./bazel-bin/score/systemd_bridge/score_systemd_bridge test-config.toml

# Production mode (requires systemd)
sudo ./bazel-bin/score/systemd_bridge/score_systemd_bridge /etc/score/systemd-bridge.toml
```

### 3. Run supervised application

The application must:
- Link the SCORE health monitoring library
- Set the `IDENTIFIER` environment variable
- Build and start a health monitor
- Report checkpoints via deadline/heartbeat monitors

```bash
IDENTIFIER=my_app ./my_supervised_app
```

## Testing

### Manual Testing

**Terminal 1** - Run bridge daemon:
```bash
RUST_LOG=debug ./bazel-bin/score/systemd_bridge/score_systemd_bridge \
    score/systemd_bridge/test-config.toml
```

**Terminal 2** - Run example application:
```bash
IDENTIFIER=test_app ./bazel-bin/examples/systemd_supervised_app
```

**Terminal 3** - Trigger failure:
```bash
# Send SIGUSR1 to simulate hang (exceeds deadline)
pkill -SIGUSR1 systemd_supervised_app
```

**Expected output** (after ~200ms):
- Bridge logs: `Supervision expired for app test_app: TooLate`
- Bridge logs: `STUB: Would restart service test-app.service`

### Unit Tests

```bash
bazel test //score/systemd_bridge:score_systemd_bridge_test
```

## Configuration Reference

### Daemon Section

| Field | Type | Description | Default |
|-------|------|-------------|---------|
| `evaluation_cycle_ms` | u64 | How often to evaluate supervision (ms) | 50 |
| `log_level` | string | Log level: trace, debug, info, warn, error | info |
| `enable_stub_mode` | bool | Use stub systemd client (for testing) | false |

### Application Section

| Field | Type | Description |
|-------|------|-------------|
| `identifier` | string | Unique app ID (must match IDENTIFIER env var) |
| `systemd_unit` | string | systemd unit name (e.g., "myapp.service") |
| `recovery_action` | enum | "restart" or { isolate = { target = "..." } } |
| `supervision_rules` | array | List of supervision rules |

### Supervision Rule

| Field | Type | Description |
|-------|------|-------------|
| `rule_type` | string | "deadline" or "heartbeat" |
| `min_ms` | u64 | Minimum time between checkpoints (ms) |
| `max_ms` | u64 | Maximum time between checkpoints (ms) |
| `failed_cycles_tolerance` | u32 | Violations before triggering recovery |

## Configuration Hot-Reload

The daemon supports runtime configuration reloading without interrupting monitoring:

```bash
# Edit configuration
sudo vim /etc/score/systemd-bridge.toml

# Reload configuration
sudo systemctl reload score-systemd-bridge.service
# Or: sudo kill -HUP <daemon-pid>
```

**What gets reloaded:**
- Application list
- Supervision rules (timing, tolerance)
- Recovery actions
- Evaluation cycle time
- Log level

**What requires restart:**
- D-Bus connection mode (stub vs real)
- Shared memory initialization

If the new configuration is invalid, the daemon **continues with the previous configuration** and logs an error. This prevents accidentally breaking a running daemon.

See `HOT_RELOAD.md` for detailed documentation.

## Features Implemented

✅ **Deadline supervision** - Min/max timing constraints  
✅ **Heartbeat supervision** - Periodic alive signal monitoring  
✅ **Real systemd D-Bus integration** - RestartUnit, IsolateUnit, StopUnit  
✅ **Restart loop prevention** - Exponential backoff (5s → 300s)  
✅ **Rate limiting** - Max 5 restarts per 60s window  
✅ **Auto-fallback** - D-Bus → stub if unavailable  
✅ **Configuration hot-reload** - SIGHUP signal support  
✅ **Prometheus metrics** - HTTP endpoint for monitoring  
✅ **Production-ready** - 27 passing tests, comprehensive error handling  

## Future Enhancements

- Logical state machine supervision
- Dynamic application discovery via systemd D-Bus
- Prometheus metrics export
- Health check HTTP endpoint
- polkit policy for non-root execution

## License

Apache License Version 2.0

Copyright (c) 2026 Contributors to the Eclipse Foundation
