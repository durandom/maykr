#!/bin/sh
# Tests for how maykr is built: what the scripts tell cargo.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
failed=0

# holds <label> <command>: the command succeeds. Else the last output is shown.
: >"$tmp/out"
holds() {
    label=$1
    shift
    if "$@"; then
        echo "ok: $label"
    else
        echo "FAIL: $label"
        sed 's/^/    /' "$tmp/out"
        failed=1
    fi
}

holds "mise sets what the scripts set" grep -qx 'CARGO_INCREMENTAL = "0"' "$here/../mise.toml"

# A repository with our scripts and nothing to build. Their own tests are left
# empty there: this one would run itself.
root="$tmp/root"
mkdir -p "$root/scripts" "$root/crates" "$tmp/bin"
cp "$here"/*.sh "$root/scripts"
for test in "$root"/scripts/*.test.sh; do
    : >"$test"
done

# In cargo's place: says what it was told, then does what $does says. The
# others are what the scripts ask for before they build.
printf '#!/bin/sh\necho "$CARGO_INCREMENTAL $CARGO_TARGET_DIR"\neval "$does"\n' >"$tmp/bin/cargo"
for tool in git rex store; do
    printf '#!/bin/sh\n' >"$tmp/bin/$tool"
done
chmod +x "$tmp"/bin/*

# What the environment of a caller says: something else, or nothing.
otherwise='CARGO_INCREMENTAL=1 CARGO_TARGET_DIR=/elsewhere'
nothing='-u CARGO_INCREMENTAL -u CARGO_TARGET_DIR'

# run <caller> <what cargo does> <script> [argument]. Sets $code; what was
# printed is in $tmp/out.
run() {
    caller=$1
    does=$2
    script=$3
    shift 3
    code=0
    # $caller is several words.
    env $caller PATH="$tmp/bin:$PATH" does="$does" MAYKR_TEST_BD="$tmp/bin/store" \
        sh "$root/scripts/$script" "$@" >"$tmp/out" 2>&1 || code=$?
}

# Cargo ends the script at its first call, so nothing else of it runs.
builds_here() {
    for caller in "$otherwise" "$nothing"; do
        run "$caller" 'exit 9' "$@"
        holds "$1 builds here and not incrementally, called by env $caller" \
            test "$code $(cat "$tmp/out")" = "9 0 $root/target"
    done
}
builds_here check.sh
builds_here demo.sh
builds_here rehearsal.sh
builds_here release.sh "$tmp/archive"

if [ "$failed" -ne 0 ]; then
    echo "build-settings.test.sh: FAILED"
    exit 1
fi
echo "build-settings.test.sh: all passed"
