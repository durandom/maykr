#!/bin/sh
# The one check: format, lints with warnings as errors, tests, backend names,
# build settings.
# Runs the same on a developer machine and in CI.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

# Always build into this repository and never incrementally, whatever the
# caller's environment says: CARGO_INCREMENTAL there beats the profile. A bare
# cargo call has to set both.
CARGO_TARGET_DIR="$root/target"
CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR CARGO_INCREMENTAL

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
sh scripts/check-backend-names.sh
sh scripts/check-backend-names.test.sh
sh scripts/build-settings.test.sh
