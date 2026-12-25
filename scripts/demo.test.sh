#!/bin/sh
# The test of scripts/demo.sh: its set-up comes up, the example work is
# there, and nothing is left behind, however it is left. It asks as the
# Slayer does, with the real `maykr`, which runs in the browser's place.
# scripts/rehearsal.sh runs it, for it needs what the rehearsal needs.
set -eu
cd "$(dirname "$0")/.."

tmp=$(CDPATH='' cd -- "$(mktemp -d "${TMPDIR:-/tmp}/vdt.XXXXXX")" && pwd -P)
ended=
trap 'rm -rf "$tmp"; [ -n "$ended" ] || exit 1' EXIT
mkdir "$tmp/t"

fail() {
    echo "demo.test: $1" >&2
    [ ! -f "$tmp/out" ] || sed 's/^/  | /' "$tmp/out" >&2
    exit 1
}

# Runs the demo with a temporary directory of the test's own.
demo() { TMPDIR="$tmp/t" sh scripts/demo.sh "$@"; }

# No process the demo named still runs, and its directory is gone.
nothing_is_left() {
    [ -s "$tmp/pids" ] || fail "$1: the demo named no process"
    for pid in $(cat "$tmp/pids"); do
        ! kill -0 "$pid" 2>/dev/null || fail "$1: process $pid still runs"
    done
    [ -z "$(ls -A "$tmp/t")" ] || fail "$1: left behind: $(ls -A "$tmp/t")"
    rm "$tmp/pids"
}

# Without the store tool it says what is missing and starts nothing.
code=0
(unset MAYKR_TEST_BD && demo -- true) >"$tmp/out" 2>&1 || code=$?
[ "$code" = 2 ] || fail "without the store tool it ended with $code"
grep -q MAYKR_TEST_BD "$tmp/out" || fail "it does not name MAYKR_TEST_BD"
[ -z "$(ls -A "$tmp/t")" ] || fail "it left something behind"

# The example work is there, for every view. The code of the command that
# ran in the browser's place is the code of the demo.
cat >"$tmp/asks" <<END
cat "\$MAYKR_DEMO/pids" >'$tmp/pids'
maykr inbox --json >'$tmp/inbox' &&
maykr list --json --fields steering >'$tmp/list' &&
maykr briefing --json >'$tmp/briefing' || exit 1
exit 7
END
code=0
demo -- sh "$tmp/asks" >"$tmp/out" 2>&1 || code=$?
[ "$code" = 7 ] || fail "the demo ended with $code"
has() {
    # Without blanks: how the answer is laid out does not matter.
    tr -d ' \n' <"$tmp/$1" | grep -q "$(printf %s "$2" | tr -d ' ')" ||
        fail "$2 is not in the $1: $(cat "$tmp/$1")"
}
has inbox '"kind":"decision"'
has inbox '"kind":"notice"'
has inbox '"kind":"reply"'
has briefing 'Next decision'
for title in 'Ship the widget' 'Tidy up the widget' 'A dark widget' \
    'Rename the settings' 'Write the settings down'; do
    has list "$title"
done
has list '"hold":'
has list '"state":"closed"'
nothing_is_left "after a normal end"

# Ctrl-C in the middle of the set-up: as at a terminal, every process of
# the group gets it, and not the script alone.
TMPDIR="$tmp/t" perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
    sh scripts/demo.sh -- true >"$tmp/out" 2>&1 &
demo=$!
until cp "$tmp"/t/*/s/pids "$tmp/pids" 2>/dev/null && [ -s "$tmp/pids" ]; do
    kill -0 "$demo" 2>/dev/null || fail "it ended before the Ctrl-C"
    sleep 1
done
kill -INT "-$demo"
code=0
wait "$demo" || code=$?
[ "$code" = 130 ] || fail "after Ctrl-C it ended with $code"
! grep -q "did not end in order" "$tmp/out" || fail "Ctrl-C broke the set-up off"
nothing_is_left "after Ctrl-C"

# --keep keeps the directory, says where, and leaves no process.
demo --keep -- sh "$tmp/asks" >"$tmp/out" 2>&1 || :
kept=$(sed -n 's/^demo: kept: //p' "$tmp/out")
[ -d "$kept" ] || fail "--keep kept nothing"
rm -rf "$kept"
nothing_is_left "with --keep"

ended=1
echo "demo.test: ok"
