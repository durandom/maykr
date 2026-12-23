#!/bin/sh
# The shim for `bd` in a vega 2.0 Session.
#
# A Session does not write to the work store by itself: every read and
# every write goes through the daemon, which knows who is calling. In a
# Session this shim runs nothing and says which `vega` command to use.
#
# Outside a Session (no VEGA2_TOKEN) it is not there: the call goes to the
# next `bd` on PATH unchanged, with its output and its exit code.

set -f

# The next executable of this name on PATH that is not this file.
real=
old_ifs=$IFS
IFS=:
for dir in $PATH; do
    candidate=${dir:-.}/bd
    if [ -x "$candidate" ] && [ ! -d "$candidate" ] && [ ! "$candidate" -ef "$0" ]; then
        real=$candidate
        break
    fi
done
IFS=$old_ifs

if [ -z "${VEGA2_TOKEN:-}" ]; then
    if [ -z "$real" ]; then
        echo "bd: command not found" >&2
        exit 127
    fi
    exec "$real" "$@"
fi

# The first word that is no flag says what was meant.
asked=
for word in "$@"; do
    case $word in
        -*) ;;
        *) asked=$word; break ;;
    esac
done

case $asked in
    ready) instead='vega ready' ;;
    show) instead='vega show <bead>' ;;
    list | search | blocked) instead='vega list   (flags: vega list --help)' ;;
    create | q) instead='vega create <kind> "<title>" [--parent <bead>]' ;;
    update) instead='vega update <bead> --set <key>=<value>, or vega comment <bead> "<text>" for a note' ;;
    comment | comments | note) instead='vega comment <bead> "<text>"' ;;
    label) instead='vega label add|remove <bead> <label>' ;;
    dep) instead='vega dep add|remove <bead> <on>' ;;
    close) instead='vega report done [--head <commit>]: the daemon closes a bead on evidence' ;;
    reopen) instead='vega reopen <bead>' ;;
    prime | onboard | quickstart) instead='vega brief   (what you were started for), then vega --help' ;;
    *) instead='vega --help   (every command in one line)' ;;
esac

{
    echo "bd is not for a vega 2.0 Session: the work store is reached through the daemon, which knows who is calling."
    echo "Nothing was run. Use in its place:"
    echo "  $instead"
} >&2
exit 126
