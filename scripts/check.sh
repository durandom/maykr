#!/bin/sh
# The check: format, lints with warnings as errors, tests, backend names.
# Runs the same on a developer machine and in CI.
#
#   sh scripts/check.sh          the everyday check: every test that needs no
#                                real tool and waits on no clock
#   sh scripts/check.sh --full   every test there is: what CI runs, and what
#                                a tree passes before main takes it
#
# The tests of the full check alone carry #[ignore = "full check: ..."]. See
# docs/build/fast.md.
set -eu

case $#:${1:-} in
# The tests of the gate's adapter carry no marks yet, and start hundreds of
# processes with the real git: the whole crate waits for the full check.
0:) set -- --exclude maykr-gate-local ;;
1:--full) set -- --no-fail-fast -- --include-ignored ;;
*)
    echo "usage: check.sh [--full]" >&2
    exit 2
    ;;
esac

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

# Always build into this repository, whatever the caller's environment says.
CARGO_TARGET_DIR="$root/target"
export CARGO_TARGET_DIR

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
# What a test did not run, for want of its tool or because nobody asked, is
# shown at the end: the test harness counts such a test as passed.
MAYKR_TEST_NOT_RUN=$(mktemp "${TMPDIR:-/tmp}/maykr-not-run.XXXXXX")
export MAYKR_TEST_NOT_RUN
trap 'rm -f "$MAYKR_TEST_NOT_RUN"' EXIT
code=0
sh scripts/in-memory-tmp.sh cargo test --workspace --locked "$@" || code=$?
# The testkit's own tests of a contract that is left out say so too.
grep -v ': this test says so$' "$MAYKR_TEST_NOT_RUN" | sort
[ "$code" = 0 ] || exit "$code"
sh scripts/check-backend-names.sh
sh scripts/check-backend-names.test.sh
