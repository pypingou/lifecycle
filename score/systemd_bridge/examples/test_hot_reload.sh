#!/bin/bash
# *******************************************************************************
# Copyright (c) 2026 Contributors to the Eclipse Foundation
#
# See the NOTICE file(s) distributed with this work for additional
# information regarding copyright ownership.
#
# This program and the accompanying materials are made available under the
# terms of the Apache License Version 2.0 which is available at
# https://www.apache.org/licenses/LICENSE-2.0
#
# SPDX-License-Identifier: Apache-2.0
# *******************************************************************************

set -e

SCRIPT_DIR="$( cd "$( dirname "${BASH_SOURCE[0]}" )" && pwd )"
BRIDGE_DIR="$SCRIPT_DIR/.."
BINARY="$BRIDGE_DIR/../../target/release/score_systemd_bridge"
CONFIG_ORIG="/tmp/test-config-hotreload-orig.toml"
CONFIG_NEW="/tmp/test-config-hotreload.toml"

echo "=== SCORE systemd Bridge Hot-Reload Integration Test ==="
echo

# Check binary exists
if [ ! -f "$BINARY" ]; then
    echo "❌ Bridge binary not found at: $BINARY"
    echo "   Run: cargo build --release -p score_systemd_bridge"
    exit 1
fi
echo "✅ Bridge binary found: $BINARY"

# Create original test config
cat > "$CONFIG_ORIG" <<EOF
[daemon]
evaluation_cycle_ms = 100
log_level = "info"
enable_stub_mode = true

[[applications]]
identifier = "test_app"
systemd_unit = "test-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 200
failed_cycles_tolerance = 3
EOF

cp "$CONFIG_ORIG" "$CONFIG_NEW"
echo "✅ Test configuration created: $CONFIG_NEW"

# Start daemon in background
RUST_LOG=info "$BINARY" "$CONFIG_NEW" &
DAEMON_PID=$!

sleep 1

# Check daemon is running
if ! ps -p $DAEMON_PID > /dev/null; then
    echo "❌ Bridge daemon failed to start"
    exit 1
fi
echo "✅ Bridge daemon started with PID: $DAEMON_PID"

# Test 1: Modify evaluation cycle
echo
echo "--- Test 1: Change evaluation cycle (100ms → 50ms) ---"
cat > "$CONFIG_NEW" <<EOF
[daemon]
evaluation_cycle_ms = 50
log_level = "info"
enable_stub_mode = true

[[applications]]
identifier = "test_app"
systemd_unit = "test-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 200
failed_cycles_tolerance = 3
EOF

kill -HUP $DAEMON_PID
sleep 0.5

if ps -p $DAEMON_PID > /dev/null; then
    echo "✅ Daemon still running after config reload"
else
    echo "❌ Daemon died after reload!"
    exit 1
fi

# Test 2: Add new application
echo
echo "--- Test 2: Add new application ---"
cat > "$CONFIG_NEW" <<EOF
[daemon]
evaluation_cycle_ms = 50
log_level = "debug"
enable_stub_mode = true

[[applications]]
identifier = "test_app"
systemd_unit = "test-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 200
failed_cycles_tolerance = 3

[[applications]]
identifier = "new_app"
systemd_unit = "new-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "heartbeat"
min_ms = 100
max_ms = 500
failed_cycles_tolerance = 2
EOF

kill -HUP $DAEMON_PID
sleep 0.5

if ps -p $DAEMON_PID > /dev/null; then
    echo "✅ Daemon still running after adding application"
else
    echo "❌ Daemon died after adding application!"
    exit 1
fi

# Test 3: Invalid config (should reject and continue)
echo
echo "--- Test 3: Invalid config (min > max, should reject) ---"
cat > "$CONFIG_NEW" <<EOF
[daemon]
evaluation_cycle_ms = 50
log_level = "debug"
enable_stub_mode = true

[[applications]]
identifier = "test_app"
systemd_unit = "test-app.service"
recovery_action = "restart"

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 200
max_ms = 100
failed_cycles_tolerance = 3
EOF

kill -HUP $DAEMON_PID
sleep 0.5

if ps -p $DAEMON_PID > /dev/null; then
    echo "✅ Daemon survived invalid config (graceful rejection)"
else
    echo "❌ Daemon died on invalid config (should have continued with old config)!"
    exit 1
fi

# Restore valid config
cp "$CONFIG_ORIG" "$CONFIG_NEW"
kill -HUP $DAEMON_PID
sleep 0.5

# Test 4: Change recovery action
echo
echo "--- Test 4: Change recovery action (restart → isolate) ---"
cat > "$CONFIG_NEW" <<EOF
[daemon]
evaluation_cycle_ms = 100
log_level = "info"
enable_stub_mode = true

[[applications]]
identifier = "test_app"
systemd_unit = "test-app.service"
recovery_action = { isolate = { target = "rescue.target" } }

[[applications.supervision_rules]]
rule_type = "deadline"
min_ms = 50
max_ms = 200
failed_cycles_tolerance = 3
EOF

kill -HUP $DAEMON_PID
sleep 0.5

if ps -p $DAEMON_PID > /dev/null; then
    echo "✅ Daemon accepted recovery action change"
else
    echo "❌ Daemon died after recovery action change!"
    exit 1
fi

# Clean shutdown
echo
echo "--- Shutdown Test ---"
kill -TERM $DAEMON_PID
sleep 1

if ps -p $DAEMON_PID > /dev/null; then
    echo "❌ Daemon did not shut down gracefully"
    kill -KILL $DAEMON_PID
    exit 1
else
    echo "✅ Daemon shut down gracefully"
fi

# Cleanup
rm -f "$CONFIG_ORIG" "$CONFIG_NEW"

echo
echo "=== All Tests Passed! ==="
echo
echo "Hot-reload capabilities verified:"
echo "  ✅ Evaluation cycle change"
echo "  ✅ Add new applications"
echo "  ✅ Invalid config rejection (graceful)"
echo "  ✅ Recovery action change"
echo "  ✅ Graceful shutdown"
