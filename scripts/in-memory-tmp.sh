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

# How much it may hold, in blocks of 512 bytes: 6 GiB. Memory is taken as it
# is written to, not before.
blocks=12582912

[ $# -gt 0 ] || {
    echo "usage: in-memory-tmp.sh <command> [arguments]" >&2
    exit 2
}

on_disk() {
    echo "in-memory-tmp: $1: the temporary files are in ${TMPDIR:-/tmp}"
}

# Ends the volume at a directory of ours, whatever still has it open.
end_volume() {
    hdiutil detach "$1" >/dev/null 2>&1 ||
        hdiutil detach -force "$1" >/dev/null 2>&1 || :
    rmdir "$1" 2>/dev/null || echo "in-memory-tmp: $1 could not be taken away" >&2
}

# A volume of this system in memory, at $dir. No rights are needed for it.
make_volume() {
    # Of a run that was killed: its number is in the name.
    for old in /tmp/maykr-tmp.*; do
        if [ -O "$old" ] && ! kill -0 "${old##*.}" 2>/dev/null; then
            end_volume "$old"
        fi
    done
    mkdir -m 700 "$dir" || return 1
    disk=$(hdiutil attach -nomount "ram://$blocks" 2>/dev/null | tr -d ' \t') || return 1
    [ -n "$disk" ] || return 1
    if newfs_apfs -v maykr-tmp "$disk" >/dev/null 2>&1; then
        # The volume shows up a moment later, as a disk of its own.
        tries=0
        while [ "$tries" -lt 50 ]; do
            made=$(diskutil info "$disk" 2>/dev/null | sed -n 's/^ *APFS Container: *//p')
            if [ -n "$made" ] && mount -t apfs -o nobrowse "/dev/${made}s1" "$dir" 2>/dev/null; then
                # For this user alone, as the system's own is.
                chmod 700 "$dir"
                return 0
            fi
            tries=$((tries + 1))
            sleep 0.1
        done
    fi
    hdiutil detach "$disk" >/dev/null 2>&1 || :
    return 1
}

clean() {
    case $kind in
    volume) end_volume "$dir" ;;
    plain) rm -rf "$dir" ;;
    esac
}

kind=none
if [ "${MAYKR_TMP_IN_MEMORY:-}" = no ]; then
    on_disk "MAYKR_TMP_IN_MEMORY=no"
elif [ "$(uname)" = Darwin ]; then
    dir=/tmp/maykr-tmp.$$
    trap 'clean' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM HUP
    if make_volume; then
        kind=volume
    else
        rmdir "$dir" 2>/dev/null || :
        on_disk "no volume in memory could be made"
    fi
elif dir=$(mktemp -d /dev/shm/maykr-tmp.XXXXXX 2>/dev/null); then
    kind=plain
    trap 'clean' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM HUP
    # The tests run programs they put there.
    printf '#!/bin/sh\n' >"$dir/try"
    chmod 700 "$dir/try"
    if ! "$dir/try" 2>/dev/null; then
        clean
        kind=none
        on_disk "nothing can be run in /dev/shm"
    else
        rm "$dir/try"
    fi
else
    on_disk "there is no /dev/shm to write to"
fi

if [ "$kind" != none ]; then
    TMPDIR=$dir
    export TMPDIR
fi
code=0
"$@" || code=$?
exit "$code"
