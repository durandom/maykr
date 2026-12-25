#!/bin/sh
# The dress rehearsal of the daemon: a real maykrd and the real maykr, the
# real work store tool, private mux servers, real git against a stand-in
# for the hosted forge on the loopback, and a stand-in program in place of the model. Everything
# lives in a throwaway directory; nothing of this host's own maykr is read
# or written.
#
#   MAYKR_TEST_BD=/path/to/the/work/store/tool sh scripts/rehearsal.sh
#
# MAYKR_TEST_WT=<absolute path> makes the worktrees with that tool.
# MAYKR_REHEARSAL_KEEP=1 keeps the directories for a look afterwards.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
if [ -z "${MAYKR_TEST_BD:-}" ]; then
    echo "rehearsal: set MAYKR_TEST_BD to the work store tool to rehearse with" >&2
    exit 2
fi
# The rehearsal runs the programs of the build: all of them, built first.
# MAYKR_BUILT names a directory that holds them already (scripts/gate.sh).
if [ -z "${MAYKR_BUILT:-}" ]; then
    cargo build --offline --workspace --bins --examples
    cargo test --offline -p maykrd --test rehearsal --no-run
    set -- cargo test --offline -p maykrd --test rehearsal --
else
    set -- "$MAYKR_BUILT/deps/rehearsal"
fi
# The sessions push to the address of the real forge, and a stand-in on the
# loopback answers. Where the system can hold it, nothing of the rehearsal
# reaches another host, whatever is wrong with the stage.
MAYKR_REHEARSAL=1 sh scripts/loopback-only.sh rehearsal \
    "$@" --nocapture --test-threads=1 --include-ignored
# The demo plays on the same stage.
sh scripts/demo.test.sh
