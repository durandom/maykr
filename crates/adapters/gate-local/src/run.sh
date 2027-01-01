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
# is over), `evidence` and then `verdict`, which holds green, red or, for a
# check that could not run, "not-run <exit code>", and marks the end. As long
# as a process of the group is there and no verdict is, the run is under way.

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

# A check that is no program (126) or not there (127) says nothing about the
# work. A script that ends so because it misses a program cannot be told from
# that, and need not.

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
    case $code in
    0) settle green "The check passed." ;;
    126 | 127) settle "not-run $code" "The check could not run: exit code $code." ;;
    *) settle red "The check failed: exit code $code." ;;
    esac
    kill -s KILL -- "-$group"
fi
# The time ran out at this very moment: the other one writes the verdict
# and ends the group, this script with it.
wait
