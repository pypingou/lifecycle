# Configuration Hot-Reload

The systemd bridge daemon supports runtime configuration reloading via the `SIGHUP` signal. This allows you to modify the configuration without restarting the daemon and interrupting monitoring.

## Usage

### Send SIGHUP Signal

```bash
# Find the daemon PID
sudo systemctl status score-systemd-bridge.service

# Send SIGHUP to reload
sudo kill -HUP <pid>

# Or use systemctl
sudo systemctl reload score-systemd-bridge.service
```

### What Gets Reloaded

✅ **Hot-reloaded** (immediate effect):
- Application list (`[[applications]]` sections)
- Supervision rules (min/max timing, tolerance)
- Recovery actions (restart, isolate)
- Evaluation cycle time
- Log level

❌ **Not reloaded** (requires restart):
- systemd D-Bus connection (daemon mode vs stub mode)
- Working directory paths
- Shared memory buffer initialization

### Configuration Validation

When you send `SIGHUP`, the daemon:

1. **Loads** new configuration from disk
2. **Validates** all fields (min < max, non-empty strings, etc.)
3. **Applies** if validation passes
4. **Logs error and continues** with old config if validation fails

```
INFO Received SIGHUP, reloading configuration
INFO Reloading configuration from /etc/score/systemd-bridge.toml
INFO Configuration reloaded successfully
INFO Evaluation cycle updated to 50ms
```

### Error Handling

If the new configuration is invalid, the daemon **continues running** with the previous configuration:

```
INFO Received SIGHUP, reloading configuration
ERROR Failed to reload configuration: min_ms (200) must be < max_ms (150)
WARN Continuing with previous configuration
```

**This prevents accidentally breaking a running daemon with a bad config edit.**

---

## Example Workflow

### 1. Initial Configuration

```toml
# /etc/score/systemd-bridge.toml
[daemon]
evaluation_cycle_ms = 100
log_level = "info"

[[applications]]
identifier = "webapp"
systemd_unit = "webapp.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 200
failed_cycles_tolerance = 3
```

Start daemon:
```bash
sudo systemctl start score-systemd-bridge.service
```

### 2. Add New Application

Edit `/etc/score/systemd-bridge.toml`:
```toml
# ... existing config ...

[[applications]]
identifier = "api-service"
systemd_unit = "api.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 100
max_ms = 300
failed_cycles_tolerance = 2
```

Reload without restart:
```bash
sudo systemctl reload score-systemd-bridge.service
```

Verify in logs:
```bash
sudo journalctl -u score-systemd-bridge.service -f
```

### 3. Adjust Timing Constraints

Edit `/etc/score/systemd-bridge.toml`:
```toml
[[applications]]
identifier = "webapp"
systemd_unit = "webapp.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 150  # Tightened from 200ms
failed_cycles_tolerance = 2  # Reduced from 3
```

Reload:
```bash
sudo systemctl reload score-systemd-bridge.service
```

### 4. Change Recovery Action

Change from restart to isolate:
```toml
[[applications]]
identifier = "critical-service"
systemd_unit = "critical.service"
recovery_action = { isolate = { target = "rescue.target" } }
```

Reload:
```bash
sudo systemctl reload score-systemd-bridge.service
```

---

## systemd Integration

Add to your service file:

```ini
# /etc/systemd/system/score-systemd-bridge.service
[Service]
ExecStart=/usr/bin/score-systemd-bridge /etc/score/systemd-bridge.toml
ExecReload=/bin/kill -HUP $MAINPID
Type=simple
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Now you can use:
```bash
sudo systemctl reload score-systemd-bridge.service
```

---

## State Preservation

### What's Preserved Across Reload

- ✅ **Restart tracker state**: Backoff levels and restart history remain
- ✅ **D-Bus connection**: No reconnection required
- ✅ **Running supervision state**: Violation counts continue

This means:
- If an app is in backoff, it stays in backoff after reload
- If an app has 2 violations (tolerance = 3), it keeps those 2 violations
- Restart rate limiting windows aren't reset

### What's Reset After Reload

- ❌ **New applications**: Start with clean state (no violations, no restarts)
- ❌ **Removed applications**: State is dropped immediately
- ❌ **Renamed applications** (identifier changed): Treated as remove + add

---

## Best Practices

### 1. Test Configuration Before Reload

```bash
# Validate TOML syntax
cat /etc/score/systemd-bridge.toml | tomlq .

# Or use the daemon in validation mode (if implemented)
/usr/bin/score-systemd-bridge --validate /etc/score/systemd-bridge.toml
```

### 2. Watch Logs During Reload

Always watch logs when reloading to catch validation errors:
```bash
sudo journalctl -u score-systemd-bridge.service -f
```

### 3. Version Control Your Configs

```bash
# Keep config in git
cd /etc/score
sudo git init
sudo git add systemd-bridge.toml
sudo git commit -m "Initial config"

# Before editing
sudo git diff systemd-bridge.toml

# After successful reload
sudo git commit -am "Tighten webapp deadline to 150ms"
```

### 4. Gradual Rollout for Timing Changes

When tightening constraints, do it gradually:

**Bad** (risky):
```
max_ms = 500  →  max_ms = 100  # Too aggressive!
```

**Good** (safe):
```
max_ms = 500  →  max_ms = 400  # Reload, monitor
max_ms = 400  →  max_ms = 300  # Reload, monitor
max_ms = 300  →  max_ms = 200  # Reload, monitor
```

---

## Troubleshooting

### Reload Not Taking Effect?

Check daemon is actually receiving SIGHUP:
```bash
# Enable debug logging first
sed -i 's/log_level = "info"/log_level = "debug"/' /etc/score/systemd-bridge.toml
sudo systemctl reload score-systemd-bridge.service

# Check for reload message
sudo journalctl -u score-systemd-bridge.service | grep SIGHUP
```

### Configuration Rejected?

Check validation error in logs:
```bash
sudo journalctl -u score-systemd-bridge.service -n 50 | grep -A 5 "Failed to reload"
```

Common validation errors:
- `min_ms must be < max_ms`
- Missing required field: `identifier`
- Invalid recovery action syntax
- Negative or zero timing values

### Want to Force a Restart Instead?

Sometimes it's cleaner to restart than reload:
```bash
sudo systemctl restart score-systemd-bridge.service
```

This gives you:
- Fresh supervision state (all violations reset)
- Clean restart tracker (no backoff)
- Guaranteed config application

---

## Performance Impact

Hot-reload is **fast** and **non-blocking**:

| Metric | Value | Notes |
|--------|-------|-------|
| **Reload time** | < 10ms | TOML parse + validation |
| **Evaluation pause** | 0ms | No interruption |
| **Checkpoint loss** | None | Ring buffers unaffected |
| **Memory spike** | < 1 MB | Temporary config clone |

**The daemon never stops evaluating during reload.**

---

## Limitations

### Can't Change These at Runtime

To change these, you **must restart** the daemon:

1. **Stub mode** (`enable_stub_mode`): Requires D-Bus reconnection
2. **Shared memory paths**: Ring buffers are created at startup
3. **Application identifiers**: Changing an ID breaks ring buffer linkage

### Workaround for Application Renames

If you need to rename an application identifier:

1. Add new application with new identifier
2. Reload
3. Update your app to use new identifier
4. Restart app
5. Remove old application from config
6. Reload again

---

## See Also

- `README.md` - General usage and installation
- `config/systemd-bridge-production.toml` - Production config example
- `systemd/score-systemd-bridge.service` - systemd unit file with `ExecReload`
