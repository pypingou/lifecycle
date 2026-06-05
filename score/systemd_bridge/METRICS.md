# Prometheus Metrics Export

The systemd bridge daemon can optionally expose Prometheus-compatible metrics via HTTP.

## Enabling Metrics

Set the `METRICS_ADDR` environment variable to the desired bind address:

```bash
# Start daemon with metrics on port 9090
METRICS_ADDR="0.0.0.0:9090" /usr/bin/score-systemd-bridge /etc/score/systemd-bridge.toml
```

### systemd Integration

Add to your service file:

```ini
# /etc/systemd/system/score-systemd-bridge.service
[Service]
Environment="METRICS_ADDR=127.0.0.1:9090"
ExecStart=/usr/bin/score-systemd-bridge /etc/score/systemd-bridge.toml
```

## Available Metrics

### Supervision Violations

**`score_supervision_violations_total{app="..."}`** (counter)

Total number of supervision violations (deadline or heartbeat) by application.

Example:
```
score_supervision_violations_total{app="webapp"} 42
score_supervision_violations_total{app="api-service"} 7
```

### Recovery Actions

**`score_recovery_actions_total{app="..."}`** (counter)

Total recovery actions triggered (restarts, isolations) by application.

Example:
```
score_recovery_actions_total{app="webapp"} 5
score_recovery_actions_total{app="api-service"} 2
```

### Checkpoints Received

**`score_checkpoints_received_total{app="..."}`** (counter)

Total health checkpoints received from each application.

Example:
```
score_checkpoints_received_total{app="webapp"} 18439
score_checkpoints_received_total{app="api-service"} 9821
```

### Restart Count

**`score_restart_count{app="..."}`** (counter)

Total restarts since daemon started.

Example:
```
score_restart_count{app="webapp"} 12
score_restart_count{app="api-service"} 3
```

### Backoff Level

**`score_backoff_level{app="..."}`** (gauge)

Current exponential backoff level (0 = no backoff, higher = longer backoff).

Example:
```
score_backoff_level{app="webapp"} 3
score_backoff_level{app="api-service"} 0
```

Backoff duration = `5s × 2^(level-1)`:
- Level 0: 0s (no backoff)
- Level 1: 5s
- Level 2: 10s
- Level 3: 20s
- Level 4: 40s
- ...
- Max: 300s

### Recent Restarts

**`score_recent_restarts{app="..."}`** (gauge)

Restarts within the current rate limit window (60 seconds).

Example:
```
score_recent_restarts{app="webapp"} 2
score_recent_restarts{app="api-service"} 0
```

If this reaches 5, the application enters restart loop protection.

---

## Querying Metrics

### Manual Query

```bash
curl http://localhost:9090/metrics
```

### Prometheus Configuration

Add to `prometheus.yml`:

```yaml
scrape_configs:
  - job_name: 'score-systemd-bridge'
    static_configs:
      - targets: ['localhost:9090']
        labels:
          instance: 'production-server-1'
```

### Example PromQL Queries

**Applications with violations in the last 5 minutes:**
```promql
increase(score_supervision_violations_total[5m]) > 0
```

**Restart rate (restarts per minute):**
```promql
rate(score_restart_count[1m])
```

**Applications in backoff:**
```promql
score_backoff_level > 0
```

**Applications approaching restart loop limit:**
```promql
score_recent_restarts >= 4
```

---

## Grafana Dashboard

### Example Panels

#### 1. Supervision Health Overview

```promql
# Violations per application (last hour)
increase(score_supervision_violations_total[1h])
```

**Panel Type:** Bar chart  
**Alert Threshold:** > 10 violations/hour

#### 2. Restart Timeline

```promql
# Restart events over time
increase(score_restart_count[5m])
```

**Panel Type:** Time series graph  
**Alert Threshold:** > 3 restarts in 5 minutes

#### 3. Checkpoint Rate

```promql
# Checkpoints per second
rate(score_checkpoints_received_total[1m])
```

**Panel Type:** Time series graph  
**Expected:** Steady, non-zero rate (indicates applications are alive)

#### 4. Backoff Status

```promql
# Current backoff levels
score_backoff_level
```

**Panel Type:** Stat panel with color thresholds  
- Green: 0  
- Yellow: 1-3  
- Red: 4+

#### 5. Rate Limit Status

```promql
# Restarts in current window
score_recent_restarts
```

**Panel Type:** Gauge  
**Max:** 5 (rate limit threshold)

---

## Alerting Rules

### Critical: Restart Loop Detected

```yaml
groups:
  - name: score_bridge_alerts
    rules:
      - alert: RestartLoopDetected
        expr: score_recent_restarts >= 5
        for: 1m
        labels:
          severity: critical
        annotations:
          summary: "Application {{ $labels.app }} in restart loop"
          description: "{{ $labels.app }} has restarted 5 times in 60s"
```

### Warning: High Backoff

```yaml
      - alert: HighBackoffLevel
        expr: score_backoff_level >= 5
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: "Application {{ $labels.app }} in extended backoff"
          description: "Backoff level {{ $value }} (>= 80s between restarts)"
```

### Warning: Supervision Violations

```yaml
      - alert: FrequentSupervisionViolations
        expr: rate(score_supervision_violations_total[5m]) > 0.5
        for: 10m
        labels:
          severity: warning
        annotations:
          summary: "Frequent violations for {{ $labels.app }}"
          description: "{{ $labels.app }} averaging {{ $value }} violations/sec"
```

### Info: No Checkpoints

```yaml
      - alert: NoCheckpointsReceived
        expr: rate(score_checkpoints_received_total[5m]) == 0
        for: 2m
        labels:
          severity: info
        annotations:
          summary: "No checkpoints from {{ $labels.app }}"
          description: "{{ $labels.app }} hasn't reported in 2 minutes"
```

---

## Performance Impact

| Metric | Impact |
|--------|--------|
| **CPU overhead** | < 0.01% (metrics collection) |
| **Memory overhead** | ~100 KB (counter storage) |
| **HTTP response time** | < 1ms (typical) |
| **Scrape interval** | 15s (Prometheus default) |

**Recommendation:** Use a dedicated metrics port and restrict access via firewall or network policy.

---

## Security

### Bind to Localhost

For single-server deployments:
```bash
METRICS_ADDR="127.0.0.1:9090"
```

Then use Prometheus node_exporter or SSH tunneling for remote scraping.

### Firewall Restrictions

Allow only Prometheus server:
```bash
sudo iptables -A INPUT -p tcp --dport 9090 -s <prometheus-ip> -j ACCEPT
sudo iptables -A INPUT -p tcp --dport 9090 -j DROP
```

### No Authentication

The metrics endpoint has **no built-in authentication**. Options:

1. **Reverse proxy** with authentication (nginx, Apache)
2. **VPN/private network** - only expose on internal interface
3. **Firewall rules** - restrict to Prometheus server IP
4. **SSH tunnel** - for remote access

Example nginx reverse proxy with basic auth:

```nginx
location /metrics {
    proxy_pass http://127.0.0.1:9090/metrics;
    auth_basic "Metrics";
    auth_basic_user_file /etc/nginx/.htpasswd;
}
```

---

## Troubleshooting

### Metrics endpoint not accessible

Check daemon logs:
```bash
sudo journalctl -u score-systemd-bridge.service | grep -i metrics
```

Verify environment variable:
```bash
sudo systemctl show score-systemd-bridge.service | grep METRICS_ADDR
```

Test connectivity:
```bash
curl -v http://localhost:9090/metrics
```

### All counters are zero

Verify applications are running and reporting checkpoints:
```bash
# Check for checkpoint messages in daemon logs
sudo journalctl -u score-systemd-bridge.service | grep checkpoint
```

### High memory usage

Check for metric cardinality explosion. Each unique `app` label creates separate time series. With 100 applications, expect ~500 time series total (5 metrics × 100 apps).

---

## Example Output

```
# HELP score_supervision_violations_total Total supervision violations by application
# TYPE score_supervision_violations_total counter
score_supervision_violations_total{app="webapp"} 23
score_supervision_violations_total{app="api-service"} 5

# HELP score_recovery_actions_total Total recovery actions triggered by application
# TYPE score_recovery_actions_total counter
score_recovery_actions_total{app="webapp"} 3
score_recovery_actions_total{app="api-service"} 1

# HELP score_checkpoints_received_total Total checkpoints received by application
# TYPE score_checkpoints_received_total counter
score_checkpoints_received_total{app="webapp"} 1849202
score_checkpoints_received_total{app="api-service"} 982103

# HELP score_restart_count Total restarts by application
# TYPE score_restart_count counter
score_restart_count{app="webapp"} 8
score_restart_count{app="api-service"} 2

# HELP score_backoff_level Current exponential backoff level
# TYPE score_backoff_level gauge
score_backoff_level{app="webapp"} 2
score_backoff_level{app="api-service"} 0

# HELP score_recent_restarts Restarts in current rate limit window
# TYPE score_recent_restarts gauge
score_recent_restarts{app="webapp"} 1
score_recent_restarts{app="api-service"} 0
```

---

## See Also

- `README.md` - General usage and configuration
- `HOT_RELOAD.md` - Configuration hot-reload documentation
- `systemd/score-systemd-bridge.service` - systemd unit file template
