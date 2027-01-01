#!/bin/sh
# Tests for the two tiers of scripts/check.sh: which tests each asks cargo for,
# that a red one makes it red, and that what was not run is said. A stand-in
# takes cargo's place; nothing is built.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
# What still runs of the last check goes too.
end_all() {
    [ -z "$group" ] || kill -KILL "-$group" 2>/dev/null || :
    rm -rf "$tmp"
    [ -n "$ended" ] || exit 1
}
ended=
group=
trap end_all EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
failed=0

# holds <label> <command>: the command succeeds. Else what the check printed
# and what it asked cargo for is shown.
: >"$tmp/out"
: >"$tmp/asked"
holds() {
    label=$1
    shift
    if "$@"; then
        echo "ok: $label"
    else
        echo "FAIL: $label"
        sed 's/^/    /' "$tmp/out" "$tmp/asked"
        failed=1
    fi
}

holds "CI asks for the full check" \
    grep -qx ' *run: sh scripts/check.sh --full' "$here/../.github/workflows/check.yml"

# A repository with our scripts and nothing to build. Their own tests only say
# their name there: this one would run itself.
root="$tmp/root"
mkdir -p "$root/scripts" "$root/crates" "$root/target/debug/deps" "$tmp/bin" "$tmp/tmp"
cp "$here"/*.sh "$root/scripts"
for test in "$root"/scripts/*.test.sh; do
    echo "echo \"stand-in: ${test##*/}\"; env | grep '^GIT_' >>\"\$of_git\" || :" >"$test"
done
cat >"$tmp/bin/cargo" <<'END'
#!/bin/sh
# Before the call is noted: whoever waits for the note ends this at once.
[ -z "$waits" ] || [ "$1" != test ] ||
    trap 'sleep 0.5; echo "cleaned up" >>"$asked"; exit 1' INT TERM
echo "$*" >>"$asked"
env | grep '^GIT_' >>"$of_git"
if [ "$1" = test ]; then
    echo "not run: far::a_test: no tool" >>"$MAYKR_TEST_NOT_RUN"
    echo "not run: contract::left_out: this test says so" >>"$MAYKR_TEST_NOT_RUN"
    if [ -n "$waits" ]; then
        sleep 20 &
        wait
    fi
fi
[ "$red" != "$1" ] || exit 101
END
printf '#!/bin/sh\n' >"$tmp/bin/git"
chmod +x "$tmp"/bin/*

red='' waits=''
# start [argument]: runs the check in a process group of its own, as a terminal
# does.
start() {
    : >"$tmp/asked"
    : >"$tmp/of_git"
    env PATH="$tmp/bin:$PATH" asked="$tmp/asked" red="$red" waits="$waits" of_git="$tmp/of_git" \
        GIT_AUTHOR_NAME="Some One" GIT_COMMITTER_NAME="Some One" GIT_CONFIG_COUNT=1 \
        GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0="!of a session" \
        TMPDIR="$tmp/tmp" MAYKR_TMP_IN_MEMORY=no \
        perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
        sh "$root/scripts/check.sh" "$@" >"$tmp/out" 2>&1 &
    group=$!
}
# Waits for its end. Sets $code.
finish() {
    code=0
    wait "$group" || code=$?
    group=
}
run() { start "$@"; finish; }
tests() { grep '^test ' "$tmp/asked"; }
# The tests of the scripts it played, and those there are: the rehearsal plays
# that of the demo.
played() { sed -n 's/^stand-in: //p' "$tmp/out" | sort; }
there_are() {
    for test in "$here"/*.test.sh; do
        [ "${test##*/}" = demo.test.sh ] || echo "${test##*/}"
    done | sort
}

run
holds "a green check ends with 0" test "$code" -eq 0
holds "every day it leaves out what is marked, and no crate" test "$(tests)" = "test --workspace --locked"
holds "the last thing it says is what was not run" \
    test "$(tail -n 1 "$tmp/out")" = 'not run: far::a_test: no tool'
run --full
holds "a green full check ends with 0" test "$code" -eq 0
holds "the full check runs every test, and goes on after a red program" \
    test "$(tests)" = "test --workspace --locked --no-fail-fast -- --include-ignored"
holds "and every test of the scripts" test "$(played)" = "$(there_are)"
# A Session says by such variables who commits and what its credentials are.
holds "nothing it starts sees a git variable of whoever starts it" test ! -s "$tmp/of_git"

for tier in '' --full; do
    for red in fmt clippy test; do
        run $tier
        holds "red $red makes it red: check.sh $tier" test "$code" -eq 101
    done
    holds "it says what was not run all the same: check.sh $tier" \
        grep -qx 'not run: far::a_test: no tool' "$tmp/out"
    holds "and not what the testkit tries on itself: check.sh $tier" \
        test "$(grep -c '^not run: ' "$tmp/out")" -eq 1
done
red=''

for wrong in --ful full '--full --full' '-- --include-ignored'; do
    run $wrong
    holds "it takes no other argument: $wrong" test "$code" -eq 2
    holds "and does nothing then: $wrong" test ! -s "$tmp/asked"
done

# What neither tier plays, the rehearsal does.
mkdir -p "$tmp/built/deps"
printf '#!/bin/sh\necho "played with: $*"\n' >"$tmp/built/deps/rehearsal"
chmod +x "$tmp/built/deps/rehearsal"
MAYKR_TEST_BD="$tmp/bin/git" MAYKR_BUILT="$tmp/built" sh "$root/scripts/rehearsal.sh" >"$tmp/out" 2>&1 || :
holds "the rehearsal leaves out no scenario, not even one that is marked" \
    grep -qx 'played with: .* --include-ignored' "$tmp/out"
holds "and it plays the test of the demo" test "$(played)" = demo.test.sh

# INT is what Ctrl-C sends, TERM what the gate does, both to the whole group.
for signal in INT TERM; do
    waits=1
    start --full
    until [ -n "$(tests)" ]; do sleep 0.1; done
    kill -$signal "-$group"
    finish
    holds "a red code says that it was ended: $signal" test "$code" -ge 130
    holds "it ends after what runs below it has cleaned up: $signal" grep -qx 'cleaned up' "$tmp/asked"
done
holds "it leaves no file behind" test -z "$(ls "$tmp/tmp")"

# With a trap for its end, the sh of macOS gives 0 when it breaks off at a
# variable that is not set.
waits=''
echo ': "$not_set"' >>"$root/scripts/check.sh"
run
holds "a check that breaks off is red" test "$code" -ne 0

if [ "$failed" -ne 0 ]; then
    echo "check.test.sh: FAILED"
    exit 1
fi
ended=1
echo "check.test.sh: all passed"
