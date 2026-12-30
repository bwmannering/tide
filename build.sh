#!/bin/sh
# Run inside Ubuntu (WSL): sh build.sh
set -e
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/build/journal}"
cargo test --lib
cargo build --release
mkdir -p "$HOME/bin" && cp "$CARGO_TARGET_DIR/release/tide" "$HOME/bin/tide.new" && mv "$HOME/bin/tide.new" "$HOME/bin/tide"
echo "built $HOME/bin/tide"
