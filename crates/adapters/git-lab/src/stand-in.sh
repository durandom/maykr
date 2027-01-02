#!/bin/sh
# In the place of git, for a test that only needs a clone to be opened and not
# what is in it: it says a version, makes an empty directory for a repository,
# keeps the address of its remote, and says whether a remote is there.
# Everything else fails: such a test needs the real one.
while [ "$1" = -c ]; do shift 2; done
case "$1 $2" in
'version ') echo 'git version 2.50.0' ;;
'init '*)
    for last in "$@"; do :; done
    mkdir -p "$last"
    ;;
'remote add') echo "$4" >of-origin ;;
'remote get-url') cat of-origin ;;
'rev-parse --is-bare-repository') echo true ;;
'ls-remote --exit-code') test -d "$4" ;;
*)
    echo "the stand-in of git does not know: $*" >&2
    exit 1
    ;;
esac
