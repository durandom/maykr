#!/bin/sh
# The dress rehearsal of the daemon: a real vegad and the real vega, the
# real work store tool, private mux servers, real git against a local bare
# repository, and a stand-in program in place of the model. Everything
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
VEGA2_REHEARSAL=1 cargo test --offline -p vegad --test rehearsal -- --nocapture --test-threads=1
