#!/bin/sh
# Tests for scripts/in-memory-tmp.sh, on both kinds of system whatever this one
# is: what the system does for it is done by stand-ins, in directories of the
# test. Only the last test makes a real one.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
# What still runs of the last one goes too.
end_all() {
    [ -z "$group" ] || kill -KILL "-$group" 2>/dev/null || :
    chmod -R u+rwx "$tmp"
    rm -rf "$tmp"
    [ -n "$ended" ] || exit 1
}
ended=
group=
trap end_all EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
failed=0

# holds <label> <command>: the command succeeds. Else what was printed and what
# the system was asked for is shown.
holds() {
    label="$system: $1"
    shift
    if "$@"; then
        echo "ok: $label"
    else
        echo "FAIL: $label"
        sed 's/^/    /' "$tmp/out" "$tmp/asked"
        failed=1
    fi
}

# The script, with the two places where it makes directories below ours.
place="$tmp/place"
mkdir "$tmp/bin" "$tmp/disk" "$tmp/command"
sed -e "s|/dev/shm|$place|g" -e "s|/tmp/maykr-tmp|$place/maykr-tmp|g" \
    "$here/in-memory-tmp.sh" >"$tmp/script.sh"

# The system. A disk is a file as long as it is there, and says where it is
# mounted. $fails names what does not work, $interrupted during what somebody
# presses Ctrl-C.
cat >"$tmp/bin/system" <<'END'
#!/bin/sh
name=${0##*/}
[ $# -eq 0 ] || echo "$name $*" >>"$fake/asked"
[ "$fails" != "$name" ] || exit 1
case $name in
uname)
    [ "$interrupted" != uname ] || { trap '' INT && kill -INT 0; }
    echo "$system"
    ;;
hdiutil)
    case $1 in
    attach)
        : >"$fake/disk/disk99"
        [ "$interrupted" != attach ] || kill -INT 0
        printf '/dev/disk99          \t         \t\n'
        ;;
    detach)
        shift
        [ "$1" != -force ] || shift
        for disk in "$fake"/disk/*; do
            [ -e "$disk" ] || exit 1
            at=$(cat "$disk")
            if [ "$1" = "/dev/${disk##*/}" ] || [ "$1" = "$at" ]; then
                [ -z "$at" ] || chmod -R u+rwx "$at"
                [ -z "$at" ] || rm -rf "$at"/*
                rm "$disk"
                exit 0
            fi
        done
        exit 1
        ;;
    esac
    ;;
newfs_apfs) [ "$interrupted" != newfs ] || kill -INT 0 ;;
diskutil) echo "   APFS Container:            disk99" ;;
mount)
    for at; do :; done
    printf %s "$at" >"$fake/disk/disk99"
    [ "$interrupted" != mount ] || kill -INT 0
    ;;
df)
    [ "$interrupted" != df ] || kill -INT 0
    printf 'Filesystem 1024-blocks Used Available Capacity Mounted\ntmpfs 9 9 %s 1%% /\n' "$free"
    ;;
sleep) exec /bin/sleep 0.01 ;;
chmod) exec /bin/chmod "$@" ;;
esac
END
chmod +x "$tmp/bin/system"
for name in uname hdiutil newfs_apfs diskutil mount df sleep chmod; do
    ln -s system "$tmp/bin/$name"
done

# A new day: nothing is there, and everything works.
calm() {
    fails='' interrupted='' free=99999999 kept=''
    chmod -R u+rwx "$place" 2>/dev/null || :
    rm -rf "$place" "$tmp"/disk/* "$tmp"/command/*
    mkdir "$place"
}
# start <command>: runs the script in a process group of its own, as a terminal
# does.
start() {
    : >"$tmp/asked"
    env PATH="$tmp/bin:$PATH" TMPDIR=/of/the/caller fake="$tmp" command="$tmp/command" system="$system" \
        fails="$fails" interrupted="$interrupted" free="$free" MAYKR_TMP_IN_MEMORY="$kept" \
        perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
        sh "$tmp/script.sh" "$@" >"$tmp/out" 2>&1 &
    group=$!
}
# Waits for its end. Sets $code.
finish() {
    code=0
    wait "$group" || code=$?
    group=
}
run() { start "$@"; finish; }

# What a command says of where its files lie, and leaves there.
look='echo "in $TMPDIR"; echo "$TMPDIR" >"$command/dir"; ls -ld "$TMPDIR" >"$command/mode"; echo x >"$TMPDIR/left"'
nothing_is_left() { [ -z "$(ls -A "$place")" ] && [ -z "$(ls -A "$tmp/disk")" ]; }
in_memory() { grep -q "^in $place/maykr-tmp\.[^/]*$" "$tmp/out"; }
on_disk() { grep -qx 'in /of/the/caller' "$tmp/out" && grep -q '^in-memory-tmp: .*/of/the/caller$' "$tmp/out"; }

for system in Darwin Linux; do
    calm && run sh -c "$look"
    holds "the command has its files in memory" in_memory
    holds "nobody else can look at them" grep -q '^drwx------' "$tmp/command/mode"
    holds "the code is the command's: 0" test "$code" -eq 0
    holds "nothing is left after it" nothing_is_left

    calm && run sh -c "$look; mkdir \"\$TMPDIR/closed\"; : >\"\$TMPDIR/closed/file\"; chmod 500 \"\$TMPDIR/closed\"; exit 7"
    holds "the code is the command's: 7" test "$code" -eq 7
    holds "nothing is left after one that failed, nor what it closed" nothing_is_left

    calm && kept=no && run sh -c "echo \"in \$TMPDIR\"; exit 7"
    holds "MAYKR_TMP_IN_MEMORY=no leaves the files where they were" on_disk
    holds "and the code is the command's" test "$code" -eq 7
    holds "and the system is asked for nothing" test ! -s "$tmp/asked"

    # Runs that were killed, and what only looks like one.
    calm
    sleep 30 &
    alive=$!
    mkdir "$place/maykr-tmp.99999999" "$place/maykr-tmp.$alive" "$place/maykr-tmp.mine" "$tmp/command/far"
    ln -s "$tmp/command/far" "$place/maykr-tmp.99999998"
    : >"$tmp/command/far/file"
    run sh -c "$look"
    kill "$alive"
    holds "what a killed run left is taken away" test ! -e "$place/maykr-tmp.99999999"
    holds "what a run has that goes on is not" test -d "$place/maykr-tmp.$alive"
    holds "nor another name" test -d "$place/maykr-tmp.mine"
    holds "nor what a link leads to" test -L "$place/maykr-tmp.99999998" -a -f "$tmp/command/far/file"

    calm && rmdir "$place" && run sh -c "echo \"in \$TMPDIR\"; exit 7"
    holds "without the place the files stay where they were" on_disk
    holds "and the code is still the command's" test "$code" -eq 7

    calm && start sh -c "$look; /bin/sleep 30; /bin/sleep 30"
    until [ -s "$tmp/command/mode" ]; do sleep 0.1; done
    kill -INT "-$group"
    finish
    holds "Ctrl-C ends it" test "$code" -eq 130
    holds "and nothing is left" nothing_is_left

    calm && start sh -c "$look; /bin/sleep 0.5"
    until [ -s "$tmp/command/mode" ]; do sleep 0.1; done
    kill -TERM "$group"
    finish
    holds "when it alone is told to end, it does so after the command" test "$code" -eq 143
    holds "and nothing is left then" nothing_is_left
done

system=Darwin
for fails in hdiutil newfs_apfs diskutil mount; do
    broken=$fails
    calm && fails=$broken && run sh -c "echo \"in \$TMPDIR\"; exit 7"
    holds "without $broken the files stay where they were" on_disk
    holds "and the code is the command's, without $broken" test "$code" -eq 7
    [ "$broken" = hdiutil ] || holds "and no disk is left, without $broken" nothing_is_left
done
for interrupted in uname attach newfs mount df; do
    at=$interrupted
    [ "$at" != df ] || system=Linux
    calm && interrupted=$at && run sh -c "$look"
    holds "Ctrl-C during $at ends it" test "$code" -eq 130
    holds "no directory is left, and no disk that nobody knows of: $at" nothing_is_left
    holds "and the command was not started: $at" test ! -e "$tmp/command/dir"
done

system=Linux
calm && free=1000000 && run sh -c "echo \"in \$TMPDIR\"; exit 7"
holds "with too little memory the files stay where they were" on_disk
holds "and nothing is left there" nothing_is_left
calm && fails=chmod && run sh -c "echo \"in \$TMPDIR\"; exit 7"
holds "where no program can be run the files stay where they were" on_disk
holds "and nothing is left there either" nothing_is_left

# With a trap for its end, the sh of macOS gives 0 when it breaks off at a
# variable that is not set.
awk '{ print } /^make\(\) \{$/ { print ": \"$not_set\"" }' "$tmp/script.sh" >"$tmp/broken.sh"
mv "$tmp/broken.sh" "$tmp/script.sh"
calm && run sh -c "$look"
holds "a script that breaks off before the command is red" test "$code" -ne 0
holds "and has not run it" test ! -e "$tmp/command/dir"

# What this system really does.
system=here
: >"$tmp/asked"
code=0
command="$tmp/command" sh "$here/in-memory-tmp.sh" sh -c "$look; exit 7" >"$tmp/out" 2>&1 || code=$?
holds "the code is the command's" test "$code" -eq 7
holds "its files are gone or where they always were" \
    sh -c "! ls '$(cat "$tmp/command/dir")/left' 2>/dev/null || grep -q '^in-memory-tmp: ' '$tmp/out'"
rm -f "$(cat "$tmp/command/dir")/left"

if [ "$failed" -ne 0 ]; then
    echo "in-memory-tmp.test.sh: FAILED"
    exit 1
fi
ended=1
echo "in-memory-tmp.test.sh: all passed"
