#!/bin/sh
# Tests for how maykr is built: what the scripts tell cargo, what check.sh lets
# a build leave behind, and what the profile in Cargo.toml comes to.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
ended=
trap 'rm -rf "$tmp"; [ -n "$ended" ] || exit 1' EXIT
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
printf '#!/bin/sh\necho "$CARGO_INCREMENTAL $CARGO_TARGET_DIR" >&2\neval "$does"\n' >"$tmp/bin/cargo"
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
    # $caller is several words. There is nothing to keep in memory. The tools
    # are named here: a caller may have switched one off, and the gate
    # refuses that before it builds.
    env $caller PATH="$tmp/bin:$PATH" does="$does" MAYKR_TMP_IN_MEMORY=no \
        MAYKR_TEST_BD="$tmp/bin/store" MAYKR_TEST_WT="$tmp/bin/store" \
        MAYKR_TEST_REX="$tmp/bin/rex" \
        sh "$root/scripts/$script" "$@" >"$tmp/out" 2>&1 || code=$?
}

# Cargo ends the script at its first call, so nothing else of it runs.
builds_here() {
    for caller in "$otherwise" "$nothing"; do
        run "$caller" 'exit 9' "$@"
        holds "$1 builds here and not incrementally, called by env $caller" \
            test "$code $(grep -v '^gate: ' "$tmp/out")" = "9 0 $root/target"
    done
}
builds_here check.sh
builds_here demo.sh
builds_here gate.sh
builds_here rehearsal.sh
builds_here release.sh "$tmp/archive"

check() { run "$otherwise" "$1" check.sh; }
check :
holds "a check that cannot look at what the build left is red" test "$code" -ne 0
check 'mkdir -p "$CARGO_TARGET_DIR/debug/deps"'
holds "a build that leaves no loose object passes" test "$code" -eq 0
check ': >"$CARGO_TARGET_DIR/debug/deps/maykr-0a1b.x.rcgu.o"'
holds "a loose object fails the check" test "$code" -eq 1
holds "the failure names the object" grep -q 'maykr-0a1b.x.rcgu.o' "$tmp/out"
holds "the failure names the command that clears this directory and no other" \
    grep -q 'cargo clean --target-dir target' "$tmp/out"

# The profile alone, with the real cargo, on a host that sets nothing itself.
mkdir -p "$tmp/dep/src" "$tmp/probe/src"
printf '[package]\nname = "dep"\nedition = "2024"\n' >"$tmp/dep/Cargo.toml"
: >"$tmp/dep/src/lib.rs"
cd "$tmp/probe"
cp "$here/../rust-toolchain.toml" .
{
    printf '[package]\nname = "probe"\nedition = "2024"\n\n'
    printf '[dependencies]\ndep = { path = "../dep" }\n\n'
    sed -n '/^\[profile\./,$p' "$here/../Cargo.toml"
} >Cargo.toml
printf 'fn main() {\n    panic!("as asked");\n}\n' >src/main.rs
build() {
    env -u CARGO_INCREMENTAL -u CARGO_TARGET_DIR CARGO_HOME="$tmp/home" \
        cargo build --verbose --offline >"$tmp/out" 2>&1
}
holds "cargo builds a program with the profile" build
holds "our own code has line tables and no more debug information" \
    grep -q 'crate-name probe .* debuginfo=line-tables-only ' "$tmp/out"
holds "a dependency has no debug information" \
    test -z "$(grep 'crate-name dep .* debuginfo=' "$tmp/out")"
holds "a build leaves no loose object" test -z "$(find target/debug -name '*.o')"
holds "a build leaves nothing incremental" test -z "$(ls -A target/debug/incremental)"
RUST_BACKTRACE=1 target/debug/probe >"$tmp/out" 2>&1 || :
holds "the backtrace of a panic still names our lines" grep -q ' at ./src/main.rs:2' "$tmp/out"

if [ "$failed" -ne 0 ]; then
    echo "build-settings.test.sh: FAILED"
    exit 1
fi
ended=1
echo "build-settings.test.sh: all passed"
