#!/bin/sh
# What a tree passes before main takes it: the full check, and the rehearsal
# twice, with plain git's worktrees and with those of the worktree tool. All
# three at the same time.
#
#   MAYKR_TEST_BD=/path/to/the/work/store/tool \
#   MAYKR_TEST_WT=/path/to/the/worktree/tool sh scripts/gate.sh
#
# The exit code is 0 when all three ended with 0. Their output lies in
# target/gate/, a file for each.
#
# Every call of cargo puts the programs of the build in their place anew: for
# a moment they are not there. So the rehearsals are played with copies.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
for tool in "${MAYKR_TEST_BD:-}" "${MAYKR_TEST_WT:-}"; do
    [ -x "$tool" ] || {
        echo "gate: set MAYKR_TEST_BD and MAYKR_TEST_WT to the work store tool and the worktree tool" >&2
        exit 2
    }
done

out="$CARGO_TARGET_DIR/gate"
rm -rf "$out"
mkdir -p "$out/debug/deps" "$out/debug/examples"
echo "gate: building"
# The tests bring the programs and the examples along.
cargo test --offline --quiet --workspace --no-run
play=$(cargo test --offline --workspace --test rehearsal --no-run 2>&1 |
    sed -n 's/^ *Executable .*(\(.*\/rehearsal-[0-9a-f]*\))$/\1/p')
cp "$play" "$out/debug/deps/rehearsal"
for program in maykr maykrd maykr-hud maykr-shim examples/demo examples/standin examples/storewrap; do
    cp "$CARGO_TARGET_DIR/debug/$program" "$out/debug/$program"
done

# Each of the three in a process group of its own: Ctrl-C ends all of it.
set -m
echo "gate: the full check and both rehearsals run; see $out/*.log"
sh scripts/check.sh --full >"$out/check.log" 2>&1 &
check=$!
MAYKR_BUILT="$out/debug" MAYKR_TEST_WT='' sh scripts/rehearsal.sh >"$out/rehearsal-git.log" 2>&1 &
plain=$!
MAYKR_BUILT="$out/debug" sh scripts/rehearsal.sh >"$out/rehearsal-tool.log" 2>&1 &
tool=$!
trap 'kill -TERM -- "-$check" "-$plain" "-$tool" 2>/dev/null; wait; exit 130' INT TERM HUP

red=0
ended() {
    code=0
    wait "$2" || code=$?
    echo "gate: $1 ended with $code"
    [ "$code" = 0 ] || red=1
}
ended "the rehearsal with plain git" "$plain"
ended "the rehearsal with the worktree tool" "$tool"
ended "the full check" "$check"
grep '^not run: ' "$out/check.log" || :
exit "$red"
