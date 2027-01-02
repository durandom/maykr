#!/bin/sh
# Tests for check-hud-view.sh. Builds throwaway trees in a temp dir.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
check="$here/check-hud-view.sh"
tmp=$(mktemp -d)
ended=
trap 'rm -rf "$tmp"; [ -n "$ended" ] || exit 1' EXIT
failed=0

# hud <name> <line of Rust>: a HUD whose ui/desk.rs has this as its third line.
# Sets $root.
hud() {
    root="$tmp/$1"
    mkdir -p "$root/crates/maykr-hud/src/ui"
    printf '//! The HUD.\n' >"$root/crates/maykr-hud/src/lib.rs"
    printf '//! Draws.\n\n%s\n' "$2" >"$root/crates/maykr-hud/src/ui/desk.rs"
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

# refused <name> <line>, passes <name> <line>: what the check says of a HUD with
# this line.
refused() {
    hud "$1" "$2"
    expect 1 "refused: $2"
    case "$out" in
    *"crates/maykr-hud/src/ui/desk.rs:3:"*) ;;
    *)
        echo "FAIL: $1: the failure does not name file and line"
        failed=1
        ;;
    esac
}
passes() {
    hud "$1" "$2"
    expect 0 "passes: $2"
}

refused go 'let go = row.steering.as_ref().is_some_and(|says| says.go_in_effect);'
refused run 'if says.would_run { State::Ready }'
refused waits 'let waits = says.blocked_by.len();'
refused mark 'let now = fingerprint(&text.title, &text.description, &text.acceptance);'
refused agreed 'use maykr_core::agreed::Agreed;'
refused session 'let runs = sessions.iter().any(|row| row.state == "running");'
refused status '"working" => State::Works,'
refused closed 'rows.filter(|row| row.state == BeadState::Closed)'
refused open 'rows.filter(|row| row.state != maykr_core::BeadState::Closed)'
refused kind 'matches!(row.kind, BeadKind::Idea | BeadKind::Epic)'
refused asks 'item.kind == InboxKind::Decision'
refused plan 'if says("plan.not-in").is_none() {'
refused done 'let done = bead.metadata.get("done-when");'
refused state 'pub enum State {'
refused next 'enum Next {'

passes view 'let state = hud.look().state_of(row);'
passes draws 'BeadState::Closed => Span::styled("x", fg(GREEN)),'
passes colour 'State::Works => GREEN,'
passes words 'let text = "nothing is running";'
passes longer 'pub struct Steer { pub sections: Vec<NextLine> }'

# Elsewhere it is no matter of this check.
hud elsewhere 'fn draw() {}'
mkdir -p "$root/crates/maykr-view/src" "$root/crates/maykr-hud/tests"
printf 'pub enum State { Works }\n' >"$root/crates/maykr-view/src/state.rs"
printf 'assert!(row.state == BeadState::Closed);\n' >"$root/crates/maykr-hud/tests/hud.rs"
expect 0 "maykr-view and the tests of the HUD are not looked at"

root="$tmp/none"
mkdir -p "$root/crates"
expect 0 "a tree without a HUD passes"

root="$tmp/missing"
mkdir -p "$root"
expect 2 "a root without crates/ is an error, not a pass"

if [ "$failed" -ne 0 ]; then
    echo "check-hud-view.test.sh: FAILED"
    exit 1
fi
ended=1
echo "check-hud-view.test.sh: all passed"
