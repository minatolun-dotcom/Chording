#!/usr/bin/env bash
# Run the unattended overall detector tuning pass.
#   scripts/overnight-optimize.sh --hours 8 --apply
# Without --apply it writes a report and best settings under target/overnight/.
set -euo pipefail
cd "$(dirname "$0")/.."
exec cargo run -p chordai-core --release --example overnight -- "$@"
