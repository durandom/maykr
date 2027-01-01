#!/bin/sh
# Tests for check-backend-names.sh. Builds throwaway trees in a temp dir.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
check="$here/check-backend-names.sh"
tmp=$(mktemp -d)
ended=
trap 'rm -rf "$tmp"; [ -n "$ended" ] || exit 1' EXIT
failed=0

# clean_tree <name>: a core without any backend name. Sets $root.
clean_tree() {
    root="$tmp/$1"
    mkdir -p "$root/crates/maykr-core/src"
    printf '[package]\nname = "maykr-core"\n' >"$root/crates/maykr-core/Cargo.toml"
    printf '//! Core types.\n' >"$root/crates/maykr-core/src/lib.rs"
}

# expect <exit code> <label>: runs the check on $root. Sets $out.
expect() {
    if out=$(sh "$check" "$root" 2>&1); then got=0; else got=$?; fi
    if [ "$got" -eq "$1" ]; then
        echo "ok: $2"
    else
        echo "FAIL: $2: expected exit $1, got $got"
        echo "$out" | sed 's/^/    /'
        failed=1
    fi
}

# expect_output <text> <label>: $out of the last run contains the text.
expect_output() {
    case "$out" in
    *"$1"*) echo "ok: $2" ;;
    *)
        echo "FAIL: $2: output lacks '$1'"
        echo "$out" | sed 's/^/    /'
        failed=1
        ;;
    esac
}

clean_tree clean
expect 0 "a clean core passes"

clean_tree planted
printf '//! Core types.\n\n// bd\n' >"$root/crates/maykr-core/src/lib.rs"
expect 1 "bd in the core fails"
expect_output "crates/maykr-core/src/lib.rs:3:" "the failure names file and line"

clean_tree adapter
mkdir -p "$root/crates/adapters/x/src"
printf '// bd\n' >"$root/crates/adapters/x/src/lib.rs"
printf '[package]\nname = "maykr-bd"\n' >"$root/crates/adapters/x/Cargo.toml"
expect 0 "bd inside crates/adapters/ passes"

clean_tree contained
printf '// regex bdd rexx sigh claudette donats codexes pipe api spin\n' >"$root/crates/maykr-core/src/lib.rs"
expect 0 "a word that only contains a name passes"

clean_tree mixed_case
printf '// see GitHub\n' >"$root/crates/maykr-core/src/lib.rs"
expect 1 "a name in another case fails"

# What counts as a letter is a matter of the locale, and the check has its own.
for locale in C en_US.UTF-8; do
    clean_tree "locale_$locale"
    printf '// \303\251bd\n' >"$root/crates/maykr-core/src/lib.rs"
    export LC_ALL="$locale"
    expect 1 "a name after a letter outside ASCII fails with LC_ALL=$locale"
done
unset LC_ALL

clean_tree identifier
printf 'fn bd_show() {}\n' >"$root/crates/maykr-core/src/lib.rs"
expect 1 "a name as one part of a snake_case identifier fails"

clean_tree manifest
printf '[package]\nname = "maykr-core"\n\n[dependencies]\nnats = "1"\n' >"$root/crates/maykr-core/Cargo.toml"
expect 1 "a name in a Cargo.toml fails"
expect_output "crates/maykr-core/Cargo.toml:5:" "the failure names the Cargo.toml line"

clean_tree guide
mkdir -p "$root/crates/maykr-core/guides" "$root/crates/adapters/x/guides"
printf 'bd\n' >"$root/crates/adapters/x/guides/own.md"
expect 0 "a name in a guide inside crates/adapters/ passes"
printf '# Plan\n\nRun bd.\n' >"$root/crates/maykr-core/guides/plan.md"
expect 1 "a name in a guide fails"
expect_output "crates/maykr-core/guides/plan.md:3:" "the failure names the line of the guide"

clean_tree other_files
printf 'bd dolt rex\n' >"$root/crates/maykr-core/notes.md"
expect 0 "files other than .rs, Cargo.toml and guides are not checked"

for name in bd dolt rex gh github claude codex pi herdr nats pagerduty dcg; do
    clean_tree "name_$name"
    printf '// uses %s here\n' "$name" >"$root/crates/maykr-core/src/lib.rs"
    expect 1 "$name in the core fails"
done

root="$tmp/missing"
mkdir -p "$root"
expect 2 "a root without crates/ is an error, not a pass"

if [ "$failed" -ne 0 ]; then
    echo "check-backend-names.test.sh: FAILED"
    exit 1
fi
ended=1
echo "check-backend-names.test.sh: all passed"
