#!/bin/sh
# One run of the local gate: runs the check of a Project in the working
# tree it is started in, stops it when its time is up, and leaves the
# verdict with a bounded excerpt of the output as evidence.
#
# usage: run.sh <group> <run directory> <seconds> <bytes> <command> [argument...]
#
# <group> is the process group this script and everything it starts are in.
# When the run is over the whole group is killed, so nothing a check left
# behind runs on. The script outlives whoever started it: the verdict is
# written whether the daemon is still there or not.
#
# Files in the run directory: `log` (the output so far, gone when the run
# is over), `evidence` and then `verdict`, which holds one word, green or
# red, and marks the end. As long as a process of the group is there and no
# verdict is, the run is under way.

group=$1
dir=$2
limit=$3
bytes=$4
shift 4

# What the script itself needs, whatever PATH the check is given.
PATH_OF_TOOLS=/usr/bin:/bin

tool() {
    PATH=$PATH_OF_TOOLS command "$@"
}

# The check that ends and the time that runs out may meet: whoever makes
# this file first writes the verdict, the other one writes nothing.
claim() {
    ( set -C; : > "$dir/settled" ) 2> /dev/null
}

# settle <verdict> <what happened>
settle() {
    {
        echo "$2"
        echo "--- the last $bytes bytes of the output ---"
        tool tail -c "$bytes" "$dir/log"
    } > "$dir/evidence.tmp" 2> /dev/null
    tool mv "$dir/evidence.tmp" "$dir/evidence"
    tool rm -f "$dir/log"
    echo "$1" > "$dir/verdict.tmp" && tool mv "$dir/verdict.tmp" "$dir/verdict"
}

"$@" > "$dir/log" 2>&1 < /dev/null &
check=$!

(
    tool sleep "$limit"
    if claim; then
        settle red "The check did not end within $limit seconds and was stopped."
        kill -s KILL -- "-$group"
    fi
) &

wait "$check"
code=$?
if claim; then
    if [ "$code" -eq 0 ]; then
        settle green "The check passed."
    else
        settle red "The check failed: exit code $code."
    fi
    kill -s KILL -- "-$group"
fi
# The time ran out at this very moment: the other one writes the verdict
# and ends the group, this script with it.
wait
