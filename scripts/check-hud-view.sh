#!/bin/sh
# Fails when crates/maykr-hud/src works out for itself what is so: a state, a
# section, what is next, what a plan lacks, whether it was agreed to. The HUD is
# a view of the CLI (MANIFEST.md): both have such things from crates/maykr-view.
#
# usage: check-hud-view.sh [root]     root defaults to the repository
# exit:  0 clean, 1 something was found (file:line:text on stdout), 2 the check
#        itself could not run
#
# It knows the facts such a thing is worked out from, by their names: what
# steering makes of a bead, the words of a session, the state of a bead that is
# compared, the metadata of a plan, and the types of maykr-view written once
# more. To draw a fact (a `match` on it) is the HUD's own and passes. It reads
# lines and understands no Rust: what gets by it is for the test that holds the
# screen against the commands (crates/maykr-view/tests/same.rs).
set -eu
LC_ALL=C
export LC_ALL

steering='(^|[^[:alnum:]_])(go_in_effect|would_run|blocked_by|fingerprint)([^[:alnum:]_]|$)'
session='"(running|exited|absent|working|idle)"'
compared='([!=]= *|matches!\(.*)([[:alnum:]_]+::)*(BeadState|BeadKind|InboxKind)::'
plan='"(plan|sitrep)\.|"(done-when|objective)"|agreed\.text|agreed::'
again='(enum|struct) +(State|Section|Agreed|Next|Phase|Group|Board)([^[:alnum:]_]|$)'
pattern="$steering|$session|$compared|$plan|$again"

root=${1:-$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)}
if [ ! -d "$root/crates" ]; then
    echo "check-hud-view: no crates/ directory in $root" >&2
    exit 2
fi
# A tree without a HUD has nothing to look at.
[ -d "$root/crates/maykr-hud/src" ] || exit 0

files=$(find "$root/crates/maykr-hud/src" -type f -name '*.rs' -print)

found=0
set -f
IFS='
'
for file in $files; do
    # /dev/null makes grep print the file name. grep exits 1 for "no match"
    # and above 1 for an error; an error must not pass as clean.
    if grep -En -- "$pattern" /dev/null "$file"; then
        found=1
    else
        status=$?
        if [ "$status" -ne 1 ]; then
            echo "check-hud-view: grep failed on $file" >&2
            exit 2
        fi
    fi
done

if [ "$found" -ne 0 ]; then
    echo "check-hud-view: the HUD works something out by itself." >&2
    echo "Put it into crates/maykr-view, and have a maykr command say it too." >&2
    exit 1
fi
