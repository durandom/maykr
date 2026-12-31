#!/bin/sh
# Test for the version of a build that is given one, as scripts/release.sh
# gives it: every program that prints a version, the health answer and the log
# of the daemon name that one. The tests of the workspace ask the same of a
# build without it. Builds in a directory of its own, so that the programs of
# the everyday build stay as they are.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
CARGO_TARGET_DIR="$root/target/versioned"
CARGO_INCREMENTAL=0
MAYKR_VERSION=0.0.0+0123456789ab
export CARGO_TARGET_DIR CARGO_INCREMENTAL MAYKR_VERSION

# one <package> <test program> <test>: exactly this test runs, and passes. A
# name that fits none would pass too.
one() {
    said=$(cargo test --locked -p "$1" --test "$2" -- --exact "$3" 2>&1) || {
        echo "$said"
        echo "version.test.sh: FAILED"
        exit 1
    }
    case $said in
    *"test result: ok. 1 passed"*) echo "ok: $1: $3" ;;
    *)
        echo "$said"
        echo "version.test.sh: FAILED: no test $3"
        exit 1
        ;;
    esac
}
one maykrd service the_daemon_its_health_and_its_log_name_the_version_of_the_build
one maykr-cli binary the_version_is_answered_without_a_daemon_and_without_an_environment
one maykr-hud binary the_version_is_that_of_the_build
echo "version.test.sh: all passed"
