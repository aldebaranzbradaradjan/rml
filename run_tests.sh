#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR/rml_example"

echo "=== Unit / macro tests ==="
cargo test

echo ""
echo "=== Visual regression tests ==="
cargo run --bin visual_tests

echo ""
echo "All tests passed."
