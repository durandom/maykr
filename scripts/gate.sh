#!/bin/sh
# What a tree passes before main takes it: the full check, and the rehearsal
# twice, with plain git's worktrees and with those of the worktree tool. All
# three at the same time.
#
#   MAYKR_TEST_BD=/path/to/the/work/store/tool \
#   MAYKR_TEST_WT=/path/to/the/worktree/tool sh scripts/gate.sh
#
# The exit code is 0 when all three ended with 0. Their output lies in
# target/gate/, a file for each. Until it has ended, leave the tree alone and
# start no other gate in it.
#
# Every call of cargo puts the programs of the build in their place anew: for
# a moment they are not there. So the rehearsals are played with copies.
set -eu
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
# As in scripts/check.sh: the rehearsals see no git variable of the caller either.
for name in $(env | sed -n 's/^\(GIT_[A-Za-z0-9_]*\)=.*/\1/p'); do unset "$name"; done
# Three hours, five times what the slowest gate on a busy machine took. What
# still runs then hangs.
left=10800

refuse() {
    echo "gate: $1" >&2
    exit 2
}
# With a tool it cannot use, the rehearsal takes plain git and is green.
for tool in "${MAYKR_TEST_BD:-}" "${MAYKR_TEST_WT:-}"; do
    case $tool in
    /*) [ -f "$tool" ] && [ -x "$tool" ] ;;
    *) false ;;
    esac || refuse "set MAYKR_TEST_BD and MAYKR_TEST_WT to the work store tool and the worktree tool, by absolute paths"
done
[ "${MAYKR_TEST_REX:-}" != skip ] || refuse "with MAYKR_TEST_REX=skip nothing is rehearsed"

# Whoever interrupts while the tree is being built, or while the parts are
# being started, waits until it is known what has to be ended.
stop=
trap 'stop=130' INT
trap 'stop=143' TERM HUP

out="$CARGO_TARGET_DIR/gate"
rm -rf "$out"
mkdir -p "$out/debug/deps" "$out/debug/examples"
echo "gate: building"
# The tests bring the programs and the examples along. Cargo says which ones
# there are: beside them lies what the builds of other trees left.
cargo test --offline --locked --quiet --workspace --no-run \
    --message-format=json-render-diagnostics >"$out/build.json"
sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' "$out/build.json" | while read -r program; do
    name=${program#"$CARGO_TARGET_DIR/debug/"}
    case $name in
    deps/rehearsal-*) cp "$program" "$out/debug/deps/rehearsal" ;;
    deps/*) ;;
    *) cp "$program" "$out/debug/$name" ;;
    esac
done
[ -z "$stop" ] || exit "$stop"

# Waits until nothing of the parts runs any more, for half a minute at most.
gone() {
    tries=300
    for part in $parts; do
        while kill -0 "-${part#*=}" 2>/dev/null && [ "$tries" -gt 0 ]; do
            tries=$((tries - 1))
            sleep 0.1
        done
    done
}
# Ends the parts that still run, with everything they started, and waits until
# they are gone: they clean up after themselves. What takes longer than that is
# not asked again.
end() {
    trap '' INT TERM HUP
    for part in $parts; do
        # One that was started just now may not have its group yet.
        kill -TERM "-${part#*=}" "${part#*=}" 2>/dev/null || :
    done
    gone
    for part in $parts; do kill -KILL "-${part#*=}" 2>/dev/null || :; done
    gone
    exit "$1"
}

# Each part in a process group of its own, so that all of it can be ended. A
# shell without a terminal cannot always make one; where setsid is, it can.
if command -v setsid >/dev/null; then alone=setsid; else alone='' && set -m; fi
echo "gate: the full check and both rehearsals run; see $out/*.log"
$alone sh scripts/check.sh --full </dev/null >"$out/check.log" 2>&1 &
parts="check=$!"
MAYKR_BUILT="$out/debug" MAYKR_TEST_WT='' \
    $alone sh scripts/rehearsal.sh </dev/null >"$out/rehearsal-git.log" 2>&1 &
parts="$parts rehearsal-git=$!"
MAYKR_BUILT="$out/debug" \
    $alone sh scripts/rehearsal.sh </dev/null >"$out/rehearsal-tool.log" 2>&1 &
parts="$parts rehearsal-tool=$!"
# The gate waits in its own group: with the other way still on, the shell gives
# the terminal to each program it waits for, and Ctrl-C reaches only that.
set +m
trap 'end 130' INT
trap 'end 143' TERM HUP
[ -z "$stop" ] || end "$stop"

red=0
while :; do
    # Looked at every second: the number of one that ended is soon somebody
    # else's.
    running=
    for part in $parts; do
        if kill -0 "${part#*=}" 2>/dev/null; then
            running="$running $part"
            continue
        fi
        code=0
        wait "${part#*=}" || code=$?
        echo "gate: ${part%=*} ended with $code"
        [ "$code" = 0 ] || red=1
    done
    parts=$running
    [ -n "$parts" ] || break
    if [ "$left" -le 0 ]; then
        for part in $parts; do echo "gate: ${part%=*} hangs" >&2; done
        end 124
    fi
    left=$((left - 1))
    sleep 1
done
grep '^not run: ' "$out/check.log" || :
exit "$red"
