#!/bin/sh
# The dress rehearsal of the daemon: a real maykrd and the real maykr, the
# real work store tool, private mux servers, real git against a stand-in
# for the hosted forge on the loopback, and a stand-in program in place of the model. Everything
# lives in a throwaway directory; nothing of this host's own maykr is read
# or written.
#
#   MAYKR_TEST_BD=/path/to/the/work/store/tool sh scripts/rehearsal.sh
#
# MAYKR_TEST_WT=<absolute path> makes the worktrees with that tool. Without it
# they are plain git's, and the scenes about the tool itself say "not run".
# MAYKR_REHEARSAL_KEEP=1 keeps the directories for a look afterwards.
#
# The scenes play side by side, each on a stage of its own, and the test of
# the demo beside them. Their files are in memory (scripts/in-memory-tmp.sh),
# or on the disk when they are to be kept. The exit code is 0 when all of it
# went well.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
# How many scenes play at the same time: all there are. They wait for the
# beats of their daemons most of the time.
scenes=8

if [ "${1:-}" != --play ]; then
    if [ -z "${MAYKR_TEST_BD:-}" ]; then
        echo "rehearsal: set MAYKR_TEST_BD to the work store tool to rehearse with" >&2
        exit 2
    fi
    # The rehearsal runs the programs of the build: all of them, built first.
    # MAYKR_BUILT names a directory that holds them already (scripts/gate.sh).
    # Nothing calls cargo once the play has begun: it would put the programs
    # in their place anew while they are started.
    if [ -z "${MAYKR_BUILT:-}" ]; then
        cargo build --offline --workspace --bins --examples
        built=$(cargo test --offline -p maykrd --test rehearsal --no-run \
            --message-format=json-render-diagnostics)
        program=$(printf '%s\n' "$built" |
            sed -n 's|.*"executable":"\([^"]*/deps/rehearsal-[^"]*\)".*|\1|p')
        MAYKR_BUILT="$CARGO_TARGET_DIR/debug"
        export MAYKR_BUILT
    else
        program="$MAYKR_BUILT/deps/rehearsal"
    fi
    if [ ! -x "$program" ]; then
        echo "rehearsal: the build has no program of the scenes: '$program'" >&2
        exit 1
    fi
    if [ "${MAYKR_REHEARSAL_KEEP:-}" = 1 ]; then
        exec sh scripts/rehearsal.sh --play "$program"
    fi
    exec sh scripts/in-memory-tmp.sh sh scripts/rehearsal.sh --play "$program"
fi
program=$2

said=$(mktemp "${TMPDIR:-/tmp}/rehearsal.XXXXXX")
demo=
# Ends the test of the demo with everything it started, and waits until it has
# cleaned up: half a minute at the most.
end() {
    trap '' INT TERM HUP
    if [ -n "$demo" ]; then
        # One that was started just now may not have its group yet.
        kill -TERM "-$demo" "$demo" 2>/dev/null || :
        tries=300
        while kill -0 "-$demo" 2>/dev/null && [ "$tries" -gt 0 ]; do
            tries=$((tries - 1))
            sleep 0.1
        done
        kill -KILL "-$demo" 2>/dev/null || :
    fi
    rm -f "$said"
    exit "$1"
}
trap 'end 130' INT
trap 'end 143' TERM HUP

# The demo plays on the same stage. In a process group of its own, so that all
# of it can be ended.
if command -v setsid >/dev/null; then alone=setsid; else alone='' && set -m; fi
$alone sh scripts/demo.test.sh </dev/null >"$said" 2>&1 &
demo=$!
set +m

# The sessions push to the address of the real forge, and a stand-in on the
# loopback answers. Where the system can hold it, nothing of the rehearsal
# reaches another host, whatever is wrong with the stage.
red=0
began=$(date +%s)
MAYKR_REHEARSAL=1 sh scripts/loopback-only.sh rehearsal \
    "$program" --show-output "--test-threads=$scenes" --include-ignored || red=1
echo "rehearsal: the scenes took $(($(date +%s) - began)) s"
wait "$demo" || red=1
demo=
cat "$said"
echo "rehearsal: all of it took $(($(date +%s) - began)) s"
end "$red"
