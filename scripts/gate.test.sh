#!/bin/sh
# Tests for scripts/gate.sh: it is green when both of its parts are and
# after the last of them, it plays with the programs of this build, and an
# interrupt ends everything it started. The parts are stand-ins that do what a
# test tells them; nothing is built.
set -eu
# In which order ls names the programs is a matter of the locale.
LC_ALL=C
export LC_ALL

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
# What runs of the last gate, and what one that fails its test left running.
end_all() {
    [ -z "$gate" ] || kill -KILL "-$gate" 2>/dev/null || :
    while read -r pid; do kill -KILL "$pid" 2>/dev/null || :; done <"$tmp/pids"
    rm -rf "$tmp"
    [ -n "$ended" ] || exit 1
}
: >"$tmp/pids"
ended=
gate=
trap end_all EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
failed=0

# holds <label> <command>: the command succeeds. Else what the gate and its
# parts said is shown.
: >"$tmp/out"
: >"$tmp/said"
holds() {
    label=$1
    shift
    if "$@"; then
        echo "ok: $label"
    else
        echo "FAIL: $label"
        sed 's/^/    /' "$tmp/out" "$tmp/said"
        failed=1
    fi
}

root="$tmp/root"
mkdir -p "$root/scripts" "$tmp/bin"
# It looks more often than once in a second here, to save the time.
sed 's/^    sleep 1$/    sleep 0.1/' "$here/gate.sh" >"$root/scripts/gate.sh"
# With a pause after each part it starts.
awk '{ print } / 2>&1 &$/ { print "sleep 0.3 || :" }' "$root/scripts/gate.sh" >"$root/scripts/slow-gate.sh"
# With less patience, for a part that hangs and for one that will not go.
sed -e 's/^left=10800$/left=10/' -e 's/tries=300$/tries=5/' \
    "$root/scripts/gate.sh" >"$root/scripts/hasty-gate.sh"
holds "the stand-ins of the gate differ from it as they should" \
    test "$(grep -c '^sleep 0.3 || :$' "$root/scripts/slow-gate.sh")" -eq 2 -a \
    "$(grep -c -e '^left=10$' -e ' tries=5$' "$root/scripts/hasty-gate.sh")" -eq 2

# Two tools to name.
for tool in store worktree; do
    printf '#!/bin/sh\n' >"$tmp/bin/$tool"
done

# Notes in which process group whoever waits has its pause.
cat >"$tmp/bin/sleep" <<'END'
#!/bin/sh
echo "$PPID in $(ps -o pgid= -p $$ | tr -d ' ')" >>"$slept"
exec /bin/sleep "$@"
END

# In cargo's place: notes how it was called, and builds what a build of the
# whole workspace does.
cat >"$tmp/bin/cargo" <<'END'
#!/bin/sh
echo "cargo $*" >>"$said"
env | grep '^GIT_' >>"$of_git"
echo $$ >>"$pids"
case $breaks in
build) exit 101 ;;
slowly) sleep 1 ;;
copy) echo '{"reason":"compiler-artifact","executable":"/nowhere/maykr-lost","fresh":true}' ;;
esac
debug=$CARGO_TARGET_DIR/debug
mkdir -p "$debug/deps" "$debug/examples"
for name in maykr maykrd maykr-hud maykr-shim maykr-new \
    examples/demo examples/standin examples/storewrap deps/rehearsal-0a1b deps/other-2c3d; do
    echo "$name of this build" >"$debug/$name"
    case $* in
    *json*) echo "{\"reason\":\"compiler-artifact\",\"executable\":\"$debug/$name\",\"fresh\":true}" ;;
    esac
done
case $* in
*json*) echo '{"reason":"compiler-artifact","executable":null,"fresh":true}' ;;
*) echo "  Executable tests/rehearsal.rs ($debug/deps/rehearsal-0a1b)" ;;
esac
END
chmod +x "$tmp"/bin/*

# In the place of the parts. Each has a program below it, as a check has its
# tests, and says when it has ended.
cat >"$root/scripts/part.sh" <<'END'
part=$1
shift
echo $$ >>"$pids"
env | grep '^GIT_' >>"$of_git"
[ "$ends_gate" != "$part" ] || kill -INT "-$PPID"
line=
read -r line || :
echo "$part called with: $*; input: $line; $(ls "${MAYKR_BUILT:-/nowhere}" 2>/dev/null | tr '\n' ' ')" >>"$said"
trap 'sleep 0.3; echo "$part cleaned up" >>"$said"; exit 143' TERM
[ "$stays" != "$part" ] || trap '' TERM
sleep "$seconds" &
echo $! >>"$pids"
echo "$part runs" >>"$said"
wait $!
[ "$slow" != "$part" ] || sleep 0.5
echo "$part ended" >>"$said"
[ "$red" != "$part" ]
END
printf 'exec sh scripts/part.sh check "$@"\n' >"$root/scripts/check.sh"
printf 'exec sh scripts/part.sh rehearsal "with ${MAYKR_TEST_WT:-git}" "$@"\n' >"$root/scripts/rehearsal.sh"
# A setsid that takes its time with the rehearsal: until it is done that has
# no process group of its own.
mkdir "$tmp/late"
cat >"$tmp/late/setsid" <<'END'
#!/bin/sh
case $* in
*rehearsal*) /bin/sleep 0.5 ;;
esac
exec perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die' "$@"
END
chmod +x "$tmp/late/setsid"
check=check
play=rehearsal

# What the parts and cargo do unless a test says otherwise.
calm() {
    red='' slow='' seconds=0 stays='' breaks='' ends_gate='' script=gate.sh path="$tmp/bin"
    store="$tmp/bin/store" worktree="$tmp/bin/worktree" rex=''
}
calm

# Starts the gate as a terminal does, in a process group of its own, with a
# line to read. Its number is in $gate.
start() {
    : >"$tmp/said"
    : >"$tmp/slept"
    : >"$tmp/of_git"
    echo "a line" | env PATH="$path:$PATH" said="$tmp/said" pids="$tmp/pids" red="$red" slow="$slow" \
        slept="$tmp/slept" of_git="$tmp/of_git" \
        GIT_AUTHOR_NAME="Some One" GIT_COMMITTER_NAME="Some One" GIT_CONFIG_COUNT=1 \
        GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0="!of a session" \
        seconds="$seconds" stays="$stays" breaks="$breaks" ends_gate="$ends_gate" \
        MAYKR_TEST_BD="$store" MAYKR_TEST_WT="$worktree" MAYKR_TEST_REX="$rex" \
        perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
        sh "$root/scripts/$script" >"$tmp/out" 2>&1 &
    gate=$!
}
# Waits for its end. Sets $code.
finish() {
    code=0
    wait "$gate" || code=$?
    gate=
}
run() { start; finish; }

said() { grep -qx -- "$1" "$tmp/said"; }
told() { grep -q -- "$1" "$tmp/out"; }
all() { for part in "$check" "$play"; do said "$part $1" || return 1; done; }
none_started() { ! grep -q ' called with: ' "$tmp/said"; }
# No process of a part runs any more.
all_gone() {
    while read -r pid; do
        ! kill -0 "$pid" 2>/dev/null || { echo "process $pid runs" >>"$tmp/out"; return 1; }
    done <"$tmp/pids"
}

# What lies in target from the build of another tree.
mkdir -p "$root/target/debug/deps" "$root/target/gate/debug"
echo "of another tree" >"$root/target/debug/maykr-old"
echo "of an earlier gate" >"$root/target/gate/debug/maykr-older"
echo "of another tree" >"$root/target/debug/deps/rehearsal-9f9f"

run
holds "two green parts make a green gate" test "$code" -eq 0
holds "both were played to their end" all ended
holds "nothing it starts sees a git variable of whoever starts it" test ! -s "$tmp/of_git"
holds "the check is the full one" grep -q '^check called with: --full;' "$tmp/said"
copies="$root/target/gate/debug"
holds "the rehearsal plays with the programs of this build" \
    test "$(cat "$copies/maykr" "$copies/maykrd" "$copies/examples/demo" "$copies/deps/rehearsal")" = \
    "maykr of this build
maykrd of this build
examples/demo of this build
deps/rehearsal-0a1b of this build"
holds "a program that is new in this tree is among them" test -f "$copies/maykr-new"
holds "a program that this tree does not build is not" \
    test ! -e "$copies/maykr-old" -a ! -e "$copies/maykr-older"
given="^rehearsal called with: with $tmp/bin/worktree; .* maykr maykr-hud maykr-new maykr-shim maykrd "
holds "the rehearsal is given that directory and the worktree tool, and plays once" \
    test "$(grep -c "$given" "$tmp/said")" -eq 1 -a "$(grep -c '^rehearsal called' "$tmp/said")" -eq 1
holds "no part can wait for somebody to type" sh -c "! grep -q 'input: a line' '$tmp/said'"
holds "the build keeps to the Cargo.lock that is committed" \
    sh -c "! grep '^cargo ' '$tmp/said' | grep -v -e ' --locked'"

for part in "$check" "$play"; do
    calm && red=$part && slow=$part && run
    holds "one red part makes it red: ${part##*/}" test "$code" -eq 1
    holds "it does not end before its last part does: ${part##*/}" all ended
done

for breaks in build copy; do
    at=$breaks
    calm && breaks=$at && run
    holds "a tree whose programs are not there is red: $at" test "$code" -ne 0
    holds "and nothing is played: $at" none_started
done

for leaves_out in 'rex=skip' 'worktree=../bin/worktree' 'worktree=' 'worktree=skip' 'store=' 'store=/nowhere/store'; do
    calm && eval "$leaves_out" && run
    holds "a caller that leaves a part out is refused: $leaves_out" test "$code" -eq 2
    holds "before anything is built: $leaves_out" test ! -s "$tmp/said"
done

# Waits until the command succeeds, for ten seconds at the most.
soon() {
    tries=0
    until "$@"; do
        tries=$((tries + 1))
        [ "$tries" -lt 100 ] || break
        sleep 0.1
    done
}
for how in "INT, as Ctrl-C does, to the whole group" "TERM to the gate alone"; do
    : >"$tmp/pids"
    calm && seconds=20 && start
    soon all runs
    # The shell gives the terminal to a program it waits for when that has a
    # group of its own. Ctrl-C would end the pause then, and not the gate.
    soon grep -q "^$gate in " "$tmp/slept"
    holds "a Ctrl-C at the terminal reaches the gate and not its pause alone" \
        test "$(grep "^$gate in " "$tmp/slept" | sort -u)" = "$gate in $gate"
    case $how in
    INT*) kill -INT "-$gate" && wanted=130 ;;
    TERM*) kill -TERM "$gate" && wanted=143 ;;
    esac
    finish
    holds "it ends with $wanted after a $how" test "$code" -eq "$wanted"
    holds "every part was told and cleaned up before the gate ended: $how" all 'cleaned up'
    holds "nothing of them runs: $how" all_gone
done

# The first part interrupts the gate before the others are there.
: >"$tmp/pids"
calm && seconds=20 && ends_gate=check && script=slow-gate.sh && run
holds "an interrupt while the parts are being started ends it" test "$code" -eq 130
holds "and what was started by then" all_gone

: >"$tmp/pids"
calm && seconds=20 && ends_gate=check && path="$tmp/late:$tmp/bin" && run
sleep 0.7
holds "an interrupt before the parts have their process groups ends it" test "$code" -eq 130
holds "and nobody goes on after it" sh -c "! grep -q '^rehearsal runs$' '$tmp/said'"
holds "nor does what had its group" all_gone

: >"$tmp/pids"
calm && breaks=slowly && start
until [ -s "$tmp/pids" ]; do sleep 0.1; done
kill -TERM "$gate"
finish
holds "a TERM to the gate alone while it builds ends it" test "$code" -eq 143
holds "after the build, so that cargo does not go on alone" all_gone
holds "and nothing is played after a TERM" none_started

: >"$tmp/pids"
calm && seconds=20 && stays=rehearsal && script=hasty-gate.sh && run
holds "a part that hangs makes it red" test "$code" -eq 124
holds "it says what hangs" told '^gate: check hangs$'
holds "and nothing of them runs, not even what will not go" all_gone

if [ "$failed" -ne 0 ]; then
    echo "gate.test.sh: FAILED"
    exit 1
fi
ended=1
echo "gate.test.sh: all passed"
