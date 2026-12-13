#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUST_DIR="$ROOT_DIR/rust"
BIN_DIR="$ROOT_DIR/bin"
BINARY_NAME="omarchy-kids-routines"

echo "Building $BINARY_NAME (release)..."
cargo build --locked --release --manifest-path "$RUST_DIR/Cargo.toml"

mkdir -p "$BIN_DIR"
install -m 0755 "$RUST_DIR/target/release/$BINARY_NAME" "$BIN_DIR/$BINARY_NAME"
echo "Installed $BIN_DIR/$BINARY_NAME"
