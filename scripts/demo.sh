#!/bin/sh
# A demo of the browser: a real daemon in a throwaway directory with one
# Project full of example work, and `maykr-hud` in front of it. It plays on
# the stage of the rehearsal (scripts/rehearsal.sh): a mux server of its
# own, a stand-in for the forge on the loopback, a stand-in program in place
# of the model, and one in place of the guard's tool. Nothing is installed; nothing of this host's own maykr is
# read or written. When the browser is left, all of it is gone.
#
#   MAYKR_TEST_BD=/path/to/the/work/store/tool sh scripts/demo.sh
#
# --keep          keeps the directory and says where it is
# -- <command>    runs this in the browser's place, as the Slayer
set -eu
cd "$(dirname "$0")/.."

keep=
while [ $# -gt 0 ]; do
    case $1 in
    --keep) keep=1 ;;
    --) shift && break ;;
    *)
        echo "usage: MAYKR_TEST_BD=<work store tool> sh scripts/demo.sh [--keep] [-- <command>]" >&2
        exit 2
        ;;
    esac
    shift
done
case ${MAYKR_TEST_BD:-} in
/*) ;;
*)
    echo "demo: set MAYKR_TEST_BD to the work store tool to play with (an absolute path)" >&2
    exit 2
    ;;
esac
if [ ! -x "$MAYKR_TEST_BD" ]; then
    echo "demo: MAYKR_TEST_BD is $MAYKR_TEST_BD, which is no program" >&2
    exit 2
fi
if ! command -v rex >/dev/null; then
    echo "demo: rex is not on the PATH: the demo starts a private server of it" >&2
    exit 2
fi
[ $# -gt 0 ] || set -- maykr-hud

# MAYKR_BUILT names a directory with the programs, built already.
if [ -z "${MAYKR_BUILT:-}" ]; then
    export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
    cargo build --offline --quiet --workspace --bins --examples
    MAYKR_BUILT="$CARGO_TARGET_DIR/debug"
fi

dir=$(CDPATH='' cd -- "$(mktemp -d "${TMPDIR:-/tmp}/vd.XXXXXX")" && pwd -P)
stage=
# Ends the stage, by its pid, and waits: it ends what it started.
leave() {
    code=$?
    trap '' INT TERM HUP
    trap - EXIT
    if [ -n "$stage" ]; then
        kill -TERM "$stage" 2>/dev/null || :
        if ! wait "$stage"; then
            echo "demo: the stage did not end in order:" >&2
            tail -n 30 "$dir/log" >&2
            [ "$code" != 0 ] || code=1
        fi
    fi
    if [ -n "$keep" ]; then
        echo "demo: kept: $dir"
    # After a stage that broke, a program of it may still write its last.
    elif rm -rf "$dir" 2>/dev/null || { sleep 2 && rm -rf "$dir"; }; then
        echo "demo: everything is stopped and removed"
    else
        echo "demo: could not remove $dir" >&2
    fi
    exit "$code"
}
trap leave EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

echo "demo: setting up in $dir: about a minute; q leaves the browser"
echo "demo: in the browser S shows the sessions, and o opens one: the UAC is there to be opened"
echo "demo: n brings a repository in: its path is ~/src/depot, then Enter and y. Its onboarding"
echo "demo:   session is a stand-in that says yes to everything: soon the Project dp is there"
echo "demo: once it is up, in another terminal, as the Slayer: $dir/s/as-slayer maykr open"
MAYKR_REHEARSAL_KEEP=1 sh scripts/loopback-only.sh demo \
    "$MAYKR_BUILT/examples/demo" "$dir/s" >"$dir/log" 2>&1 &
stage=$!
until [ -e "$dir/s/ready" ]; do
    # A stage that is gone says why in its log, which `leave` shows.
    kill -0 "$stage" 2>/dev/null || exit 1
    sleep 1
done

sh scripts/loopback-only.sh demo "$dir/s/as-slayer" "$@"
