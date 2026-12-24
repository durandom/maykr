#!/bin/sh
# The dress rehearsal of the daemon: a real vegad and the real vega, the
# real work store tool, private mux servers, real git against a stand-in
# for the hosted forge on the loopback, and a stand-in program in place of the model. Everything
# lives in a throwaway directory; nothing of this host's own vega is read
# or written.
#
#   VEGA_TEST_BD=/path/to/the/work/store/tool sh scripts/rehearsal.sh
#
# VEGA_TEST_WT=<absolute path> makes the worktrees with that tool.
# VEGA2_REHEARSAL_KEEP=1 keeps the directories for a look afterwards.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target"
if [ -z "${VEGA_TEST_BD:-}" ]; then
    echo "rehearsal: set VEGA_TEST_BD to the work store tool to rehearse with" >&2
    exit 2
fi
# The rehearsal runs the programs of the build: all of them, built first.
cargo build --offline --workspace --bins --examples
cargo test --offline -p vegad --test rehearsal --no-run
# The sessions push to the address of the real forge, and a stand-in on the
# loopback answers. Where the system can hold it, nothing of the rehearsal
# reaches another host, whatever is wrong with the stage.
set -- cargo test --offline -p vegad --test rehearsal -- --nocapture --test-threads=1
if [ -x /usr/bin/sandbox-exec ]; then
    echo "rehearsal: the system refuses every connection to another host"
    set -- /usr/bin/sandbox-exec -p '(version 1)
        (allow default)
        (deny network-outbound (remote ip "*:*"))
        (allow network-outbound (remote ip "localhost:*"))' "$@"
else
    echo "rehearsal: no sandbox-exec here: only the stage itself keeps the sessions on this host"
fi
VEGA2_REHEARSAL=1 "$@"
