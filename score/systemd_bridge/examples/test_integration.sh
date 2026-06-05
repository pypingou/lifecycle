#!/bin/bash
# Integration test script for SCORE systemd bridge
# Demonstrates the bridge daemon working with mock checkpoint data

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BRIDGE_BIN="$SCRIPT_DIR/../../../target/release/score_systemd_bridge"
CONFIG_FILE="$SCRIPT_DIR/../test-config.toml"

echo "=== SCORE systemd Bridge Integration Test ==="
echo ""

# Check if binary exists
if [ ! -f "$BRIDGE_BIN" ]; then
    echo "❌ Bridge binary not found at: $BRIDGE_BIN"
    echo "   Run: cargo build --release"
    exit 1
fi

echo "✅ Bridge binary found: $BRIDGE_BIN"

# Check if config exists
if [ ! -f "$CONFIG_FILE" ]; then
    echo "❌ Config file not found at: $CONFIG_FILE"
    exit 1
fi

echo "✅ Config file found: $CONFIG_FILE"
echo ""

echo "--- Starting bridge daemon in background ---"
RUST_LOG=info "$BRIDGE_BIN" "$CONFIG_FILE" &
BRIDGE_PID=$!

echo "Bridge daemon started with PID: $BRIDGE_PID"
sleep 1

# Check if it's running
if ps -p $BRIDGE_PID > /dev/null; then
    echo "✅ Bridge daemon is running"
else
    echo "❌ Bridge daemon failed to start"
    exit 1
fi

echo ""
echo "--- Letting daemon run for 3 seconds ---"
sleep 3

echo ""
echo "--- Sending shutdown signal ---"
kill -TERM $BRIDGE_PID

# Wait for graceful shutdown
sleep 1

if ps -p $BRIDGE_PID > /dev/null 2>&1; then
    echo "⚠️  Daemon still running, force killing"
    kill -9 $BRIDGE_PID 2>/dev/null || true
else
    echo "✅ Daemon shut down gracefully"
fi

echo ""
echo "=== Integration Test Complete ==="
echo ""
echo "Next steps:"
echo "  1. Build C++ example in container: see score_logging/Containerfile.x86_64"
echo "  2. Run full integration with supervised application"
echo "  3. Implement real D-Bus integration"
