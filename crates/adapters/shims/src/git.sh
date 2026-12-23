#!/bin/sh
# The shim for `git` in a vega 2.0 Session: the guard of the main checkout.
#
# A seat works in a worktree of its own and never in the main checkout of
# the clone that worktree belongs to. This shim refuses the commands that
# make a commit there. Everything else, and every call outside a Session
# (no VEGA2_TOKEN), goes to the next `git` on PATH unchanged, with its
# output and its exit code.
#
# The guard is a rail, not a wall: it catches the agent that took a wrong
# turn, not one that calls another git on purpose. What keeps the main
# line whole is the forge, which lands only what the gate judged.

set -f

# The next executable of this name on PATH that is not this file.
real=
old_ifs=$IFS
IFS=:
for dir in $PATH; do
    candidate=${dir:-.}/git
    if [ -x "$candidate" ] && [ ! -d "$candidate" ] && [ ! "$candidate" -ef "$0" ]; then
        real=$candidate
        break
    fi
done
IFS=$old_ifs

if [ -z "$real" ]; then
    echo "git: command not found" >&2
    exit 127
fi

# Outside a Session, and in one whose worktree is not known, the shim is
# not there.
if [ -z "${VEGA2_TOKEN:-}" ] || [ -z "${VEGA2_WORKTREE:-}" ]; then
    exec "$real" "$@"
fi

# The command, past the options of git itself: `globals` is how many
# words come before it.
globals=0
value=0
command=
for word in "$@"; do
    if [ "$value" = 1 ]; then
        value=0
        globals=$((globals + 1))
        continue
    fi
    case $word in
        -C | -c | --git-dir | --work-tree | --namespace | --config-env | --attr-source)
            value=1
            globals=$((globals + 1))
            ;;
        -*) globals=$((globals + 1)) ;;
        *)
            command=$word
            break
            ;;
    esac
done

# Asks the real git something with the options the call came with, so it
# answers for the repository the call is about. usage: with_globals <n>
# <how many words follow for git> <those words...> <the whole call...>
with_globals() (
    n=$1
    extra=$2
    shift 2
    total=$#
    i=0
    for word in "$@"; do
        i=$((i + 1))
        if [ "$i" -gt "$extra" ] && [ "$i" -le $((extra + n)) ]; then
            set -- "$@" "$word"
        fi
    done
    i=0
    for word in "$@"; do
        i=$((i + 1))
        if [ "$i" -le "$extra" ]; then
            set -- "$@" "$word"
        fi
    done
    shift "$total"
    exec "$real" "$@" 2> /dev/null
)

# An alias that stands for a command of git is that command.
case $command in
    '' | -*) ;;
    *)
        alias=$(with_globals "$globals" 3 config --get "alias.$command" "$@") || alias=
        case $alias in
            '' | '!'*) ;;
            *) command=${alias%% *} ;;
        esac
        ;;
esac

case $command in
    commit | merge | cherry-pick | revert | rebase | am | pull) ;;
    *) exec "$real" "$@" ;;
esac

# Where would it commit? A main checkout is a working tree whose git
# directory is the one all worktrees of the clone share.
git_dir=$(with_globals "$globals" 2 rev-parse --absolute-git-dir "$@") || exec "$real" "$@"
common=$(with_globals "$globals" 3 rev-parse --path-format=absolute --git-common-dir "$@") || exec "$real" "$@"
bare=$(with_globals "$globals" 2 rev-parse --is-bare-repository "$@") || exec "$real" "$@"
if [ "$git_dir" != "$common" ] || [ "$bare" = true ]; then
    exec "$real" "$@"
fi

# Only the clone this Session's worktree belongs to is guarded: a
# repository a test suite makes for itself is none of the shim's business.
own=$("$real" -C "$VEGA2_WORKTREE" rev-parse --path-format=absolute --git-common-dir 2> /dev/null) || exec "$real" "$@"
if [ "$own" != "$common" ]; then
    exec "$real" "$@"
fi

{
    echo "vega: refused: git $command in the main checkout (${common%/.git})."
    echo "Nothing was run. A seat commits in its own worktree and nowhere else:"
    echo "  cd $VEGA2_WORKTREE"
} >&2
exit 126
