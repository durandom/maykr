#!/bin/sh
# The check: format, lints with warnings as errors, tests, backend names, a HUD
# that works nothing out by itself, build settings, and these scripts themselves.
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

full=
case $#:${1:-} in
0:) ;;
1:--full) full=1 && set -- --no-fail-fast -- --include-ignored ;;
*)
    echo "usage: check.sh [--full]" >&2
    exit 2
    ;;
esac

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

# Always build into this repository and never incrementally, whatever the
# caller's environment says: CARGO_INCREMENTAL there beats the profile. A bare
# cargo call has to set both.
CARGO_TARGET_DIR="$root/target"
CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR CARGO_INCREMENTAL

# No git of a test sees what whoever starts the check has set for theirs: a
# Session has its author and its credential helper there. The gate of a landing
# does the same (inherited_env in crates/adapters/gate-local).
for name in $(env | sed -n 's/^\(GIT_[A-Za-z0-9_]*\)=.*/\1/p'); do unset "$name"; done

# Whoever ends the check has it wait for what runs below it to clean up.
trap 'exit 130' INT
trap 'exit 143' TERM HUP
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
# What a test did not run, for want of its tool or because nobody asked, is
# shown at the end: the test harness counts such a test as passed. The list
# stays in target. A trap to take it away would have the sh of macOS end with 0
# where this script breaks off at a variable that is not set.
mkdir -p "$CARGO_TARGET_DIR"
export MAYKR_TEST_NOT_RUN="$CARGO_TARGET_DIR/not-run"
: >"$MAYKR_TEST_NOT_RUN"
# The testkit's own tests of a contract that is left out say so too.
say_what_was_not_run() { grep -v ': this test says so$' "$MAYKR_TEST_NOT_RUN" | sort; }
code=0
sh scripts/in-memory-tmp.sh cargo test --workspace --locked "$@" || code=$?
[ "$code" = 0 ] || {
    say_what_was_not_run
    exit "$code"
}
sh scripts/check-backend-names.sh
sh scripts/check-backend-names.test.sh
sh scripts/check-hud-view.sh
sh scripts/check-hud-view.test.sh
sh scripts/build-settings.test.sh
sh scripts/check.test.sh
# These wait on the clock, and the last one builds the programs once more.
if [ -n "$full" ]; then
    sh scripts/in-memory-tmp.test.sh
    sh scripts/gate.test.sh
    sh scripts/rehearsal.test.sh
    sh scripts/version.test.sh
fi

# Unpacked debug information leaves the loose objects of every program beside
# it: that is how one build directory of vega 1.0 came to 865,763 files.
loose=$(find "$CARGO_TARGET_DIR/debug/deps" -name '*.o' -print -quit)
if [ -n "$loose" ]; then
    echo "check: loose objects in target/debug/deps, such as ${loose##*/}" >&2
    echo "check: if a build from before the profile in Cargo.toml left them, clear them once:" >&2
    echo "    cargo clean --target-dir target" >&2
    exit 1
fi
say_what_was_not_run
