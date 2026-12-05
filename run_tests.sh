#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "=== Unit / macro / regression tests ==="
cargo test --workspace

echo ""
echo "=== Visual regression tests ==="
cargo run -p rml_example --bin visual_tests

echo ""
echo "All tests passed."
