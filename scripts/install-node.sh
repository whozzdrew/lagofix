#!/usr/bin/env bash
set -euo pipefail

BIND_ADDR="${1:-0.0.0.0:41820}"
KEY_DIR="/etc/phantom-node"

echo "Building phantom-node in release mode..."
cargo build --release --bin phantom-node

sudo mkdir -p "$KEY_DIR"
sudo cp target/release/phantom-node /usr/local/bin/phantom-node

echo "Starting phantom-node on $BIND_ADDR (key stored at $KEY_DIR/node.key)..."
exec /usr/local/bin/phantom-node --bind "$BIND_ADDR" --key-file "$KEY_DIR/node.key"
