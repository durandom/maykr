#!/bin/sh
# The test of scripts/demo.sh: its set-up comes up, the example work is
# there, and nothing is left behind, however it is left. It asks as the
# Slayer does, with the real `maykr`, which runs in the browser's place.
# scripts/rehearsal.sh runs it beside the scenes, for it needs what they need.
set -eu
cd "$(dirname "$0")/.."

tmp=$(CDPATH='' cd -- "$(mktemp -d "${TMPDIR:-/tmp}/vdt.XXXXXX")" && pwd -P)
ended=
trap 'rm -rf "$tmp"; [ -n "$ended" ] || exit 1' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
mkdir "$tmp/t"

fail() {
    echo "demo.test: $1" >&2
    [ ! -f "$tmp/out" ] || sed 's/^/  | /' "$tmp/out" >&2
    exit 1
}

# Runs the demo with a temporary directory of the test's own.
demo() { TMPDIR="$tmp/t" sh scripts/demo.sh "$@"; }

# When a process began. With its number that is one process and no other: on a
# busy host every number is given out again within two minutes, and the one of
# a program that has ended may be a stranger's by the time it is looked for.
began() { LC_ALL=C ps -o lstart= -p "$1" 2>/dev/null | tr -s ' ' | sed 's/ $//'; }

# Waits until the demo has named its processes, and notes which they are.
# Not a command of the demo's: those may not run `ps`, which is another user's.
name_them() {
    until cat "$tmp"/t/*/s/pids >"$tmp/pids" 2>/dev/null && [ -s "$tmp/pids" ]; do
        [ -z "${1:-}" ] || kill -0 "$1" 2>/dev/null || fail "it ended before it named a process"
        sleep 1
    done
    for pid in $(cat "$tmp/pids"); do
        echo "$pid $(began "$pid")"
    done >"$tmp/named.new"
    mv "$tmp/named.new" "$tmp/named"
}

# No process the demo named still runs. There is no waiting here: when the
# demo says that everything is stopped, it is.
none_runs() {
    [ -s "$tmp/named" ] || fail "$1: the demo named no process"
    while read -r pid since; do
        [ -n "$since" ] || fail "$1: process $pid was named and did not run"
        [ "$(began "$pid")" != "$since" ] ||
            fail "$1: process $pid still runs: $(ps -o command= -p "$pid")"
    done <"$tmp/named"
    rm "$tmp/named"
}

# The demo names its daemon and its servers alone. What else it started, a
# session or a child of one, in whatever group, has its directory on its
# command line, and no process of anybody else has.
nobody_is_of_it() {
    others=$(pgrep -fl "$tmp/t/" || :)
    [ -z "$others" ] || fail "$1: still runs: $others"
}

# Nor is anything of its directory there.
nothing_is_left() {
    none_runs "$1"
    nobody_is_of_it "$1"
    [ -z "$(ls -A "$tmp/t")" ] || fail "$1: left behind: $(ls -A "$tmp/t")"
}

# The look itself: it sees a process that runs, and takes one that has the
# number of an ended one for a stranger.
sleep 60 &
left=$!
echo "$left $(began "$left")" >"$tmp/named"
! (none_runs "the look") 2>/dev/null || fail "a process that runs is not seen"
echo "$left Thu Jan 1 00:00:00 1970" >"$tmp/named"
(none_runs "the look") || fail "a stranger with the number of an ended process is blamed"
kill "$left"
wait "$left" 2>/dev/null || :
perl -e 'setpgrp(0, 0); sleep 60' "$tmp/t/x" &
left=$!
until pgrep -f "$tmp/t/x" >/dev/null; do kill -0 "$left" && sleep 1; done
! (nobody_is_of_it "the look") 2>/dev/null || fail "a process nobody named is not seen"
kill "$left"
wait "$left" 2>/dev/null || :

# Runs the demo with this command in the browser's place, and notes what it
# started meanwhile.
watched() {
    name_them &
    names=$!
    code=0
    demo "$@" >"$tmp/out" 2>&1 || code=$?
    kill "$names" 2>/dev/null || :
    wait "$names" 2>/dev/null || :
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
until [ -e '$tmp/named' ]; do sleep 1; done
maykr inbox --json >'$tmp/inbox' &&
maykr list --json --fields steering >'$tmp/list' &&
maykr briefing --json >'$tmp/briefing' &&
maykr open --json >'$tmp/openings' &&
maykr session list --json >'$tmp/sessions' &&
maykr onboard open '~/src/depot' --json >'$tmp/look' &&
maykr open uac --json >'$tmp/opened' || exit 1
exit 7
END
watched -- sh "$tmp/asks"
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
# A session is open for the view of them, and the UAC is there to be opened.
has openings '"role":"uac"'
has openings '"role":"pm"'
has sessions '"seat":"pm@widget"'
has opened '"seat":"uac@widget"'
has opened '"started":'
# A repository that is no Project yet is there to be brought in.
has look '"type":"onboarding_preview"'
has look '"key":"dp"'
has look '"prefix":"dp"'
grep -q "n brings a repository in: its path is ~/src/depot" "$tmp/out" ||
    fail "the demo does not name the path to try"
nothing_is_left "after a normal end"

# Ctrl-C in the middle of the set-up: as at a terminal, every process of
# the group gets it, and not the script alone.
TMPDIR="$tmp/t" perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
    sh scripts/demo.sh -- true >"$tmp/out" 2>&1 &
demo=$!
name_them "$demo"
kill -INT "-$demo"
code=0
wait "$demo" || code=$?
[ "$code" = 130 ] || fail "after Ctrl-C it ended with $code"
! grep -q "did not end in order" "$tmp/out" || fail "Ctrl-C broke the set-up off"
nothing_is_left "after Ctrl-C"

# --keep keeps the directory, says where, and leaves no process.
watched --keep -- sh "$tmp/asks"
kept=$(sed -n 's/^demo: kept: //p' "$tmp/out")
[ -d "$kept" ] || fail "--keep kept nothing"
rm -rf "$kept"
nothing_is_left "with --keep"

ended=1
echo "demo.test: ok"
