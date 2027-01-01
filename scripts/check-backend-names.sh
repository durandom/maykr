#!/bin/sh
# Fails when a backend name appears in a .rs or Cargo.toml file or in a guide
# (guides/*.md of a crate) under crates/ outside crates/adapters/ (manifest
# principle 7).
#
# usage: check-backend-names.sh [root]     root defaults to the repository
# exit:  0 clean, 1 a name was found (file:line:text on stdout), 2 the check
#        itself could not run
#
# A name counts when it stands as a whole word, in any case. Letters and digits
# continue a word; everything else ends it, the underscore too, so `bd_show`
# counts and `bdd` does not. Only those of ASCII are meant, whatever the locale
# of the host says: the same tree is clean everywhere or nowhere.
set -eu
LC_ALL=C
export LC_ALL

names='bd|dolt|rex|gh|github|claude|codex|pi|herdr|nats|pagerduty|dcg'
pattern="(^|[^[:alnum:]])($names)([^[:alnum:]]|\$)"

root=${1:-$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)}
if [ ! -d "$root/crates" ]; then
    echo "check-backend-names: no crates/ directory in $root" >&2
    exit 2
fi

files=$(find "$root/crates" -path "$root/crates/adapters" -prune -o \
    -type f \( -name '*.rs' -o -name 'Cargo.toml' -o -path "$root/crates/*/guides/*.md" \) -print)

found=0
set -f
IFS='
'
for file in $files; do
    # /dev/null makes grep print the file name. grep exits 1 for "no match"
    # and above 1 for an error; an error must not pass as clean.
    if grep -Ein -- "$pattern" /dev/null "$file"; then
        found=1
    else
        status=$?
        if [ "$status" -ne 1 ]; then
            echo "check-backend-names: grep failed on $file" >&2
            exit 2
        fi
    fi
done

if [ "$found" -ne 0 ]; then
    echo "check-backend-names: a backend name ($names) stands outside crates/adapters/." >&2
    echo "Use maykr's own word for the block, or move the code into its adapter crate." >&2
    exit 1
fi
