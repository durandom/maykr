#!/bin/sh
# Runs a command with its temporary directory in memory, and gives the code
# the command ended with. The tools that keep a database or a repository wait
# for the disk after every write, many times in one call; in memory nobody
# waits. Nothing else is different for the command.
#
#   sh scripts/in-memory-tmp.sh <command> [arguments]
#
# Where such a directory cannot be made it says so, and the command runs with
# the TMPDIR there is. MAYKR_TMP_IN_MEMORY=no asks for that.
set -eu

# How much a volume may hold, in blocks of 512 bytes: 6 GiB. Memory is taken
# as it is written to, not before.
blocks=12582912
# How much must be free where the system has such a directory already, in
# blocks of 1024 bytes: 3 GiB. The full check was seen to take 2.
least=3145728

[ $# -gt 0 ] || {
    echo "usage: in-memory-tmp.sh <command> [arguments]" >&2
    exit 2
}

on_disk() {
    echo "in-memory-tmp: $1: the temporary files are in ${TMPDIR:-/tmp}"
}

if [ "${MAYKR_TMP_IN_MEMORY:-}" = no ]; then
    on_disk "MAYKR_TMP_IN_MEMORY=no"
    exec "$@"
fi

# What to end with. It is 1 until the command has run: with a trap for its end
# the sh of macOS gives 0 where it breaks off at a variable that is not set.
code=1
# Whoever interrupts while the directory is being made waits until it is known
# what has to be taken away.
stop=
trap 'stop=130' INT
trap 'stop=143' TERM HUP

system=$(uname)
if [ "$system" = Darwin ]; then
    dir=/tmp/maykr-tmp.$$
else
    dir=/dev/shm/maykr-tmp.$$
fi

# take_away <directory> <its volume>: of this run or of one that was killed,
# whatever still has it open.
take_away() {
    if [ "$system" = Darwin ]; then
        [ -z "$2" ] || hdiutil detach "$2" >/dev/null 2>&1 ||
            hdiutil detach -force "$2" >/dev/null 2>&1 || :
        rmdir "$1" 2>/dev/null || :
    else
        # A test may have closed a directory of its own.
        rm -rf "$1" 2>/dev/null || { chmod -R u+rwx "$1" && rm -rf "$1"; } || :
    fi
    [ ! -e "$1" ] || echo "in-memory-tmp: $1 could not be taken away" >&2
}

# What this run has made so far.
made=
disk=
clean() {
    # A second Ctrl-C does not cut this off.
    trap '' INT TERM HUP
    [ -z "$made" ] || take_away "$dir" "$disk"
    made=
}

# After runs that were killed: the number of the process is in the name.
# Another name, a link and what is somebody else's stay as they are.
clean_after_others() {
    for old in "${dir%.*}".*; do
        pid=${old##*.}
        case $pid in
        '' | *[!0-9]*) continue ;;
        esac
        if [ -L "$old" ] || [ ! -d "$old" ] || [ ! -O "$old" ]; then
            continue
        fi
        if [ "$pid" = $$ ] || ! kill -0 "$pid" 2>/dev/null; then
            take_away "$old" "$old"
        fi
    done
}

# A volume of this system in memory, at $dir. No rights are needed for it.
volume() {
    why="no volume in memory could be made"
    # Ctrl-C reaches every program at the terminal. This one finishes all the
    # same: cut off, it leaves a disk that nobody knows of.
    disk=$(
        trap '' INT TERM HUP
        hdiutil attach -nomount "ram://$blocks" 2>/dev/null | tr -d ' \t'
    )
    [ -n "$disk" ] && newfs_apfs -v maykr-tmp "$disk" >/dev/null 2>&1 || return 1
    # The volume shows up a moment later, as a disk of its own.
    tries=0
    while [ -z "$stop" ] && [ "$tries" -lt 50 ]; do
        own=$(diskutil info "$disk" 2>/dev/null | sed -n 's/^ *APFS Container: *//p')
        if [ -n "$own" ] && mount -t apfs -o nobrowse "/dev/${own}s1" "$dir" 2>/dev/null; then
            # For this user alone, as the system's own is.
            chmod 700 "$dir"
            return 0
        fi
        tries=$((tries + 1))
        sleep 0.1
    done
    return 1
}

# A directory where the system keeps files in memory anyway.
directory() {
    why="nothing can be run in ${dir%/*}"
    # The tests run programs they put there.
    printf '#!/bin/sh\n' >"$dir/try"
    chmod 700 "$dir/try"
    "$dir/try" 2>/dev/null || return 1
    rm "$dir/try"
    why="${dir%/*} has less than $((least / 1048576)) GiB free"
    free=$(df -Pk "$dir" | awk 'NR == 2 { print $4 }')
    [ "$free" -ge "$least" ]
}

make() {
    clean_after_others
    why="${dir%/*} cannot be written to"
    mkdir -m 700 "$dir" 2>/dev/null || return 1
    made=1
    if [ "$system" = Darwin ]; then volume; else directory; fi
}

trap 'clean; exit "$code"' EXIT
if make; then
    TMPDIR=$dir
    export TMPDIR
elif [ -z "$stop" ]; then
    clean
    on_disk "$why"
fi
trap 'code=130; exit' INT
trap 'code=143; exit' TERM HUP
if [ -n "$stop" ]; then
    code=$stop
elif "$@"; then
    code=0
else
    code=$?
fi
