#!/bin/sh
# Tests for scripts/rehearsal.sh: it builds before it plays and not while it
# does, it plays the scenes side by side and the test of the demo beside them,
# it is green when both are, its files are in memory unless they are to be
# kept, and an interrupt leaves nothing running. Stand-ins take the place of
# cargo, of the program of the scenes and of the demo's test; nothing is built.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
tmp=$(CDPATH='' cd -- "$(mktemp -d)" && pwd -P)
end_all() {
    [ -z "$group" ] || kill -KILL "-$group" 2>/dev/null || :
    while read -r pid; do kill -KILL "$pid" 2>/dev/null || :; done <"$tmp/pids"
    rm -rf "$tmp"
    [ -n "$ended" ] || exit 1
}
: >"$tmp/pids"
ended=
group=
trap end_all EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
failed=0

: >"$tmp/out"
: >"$tmp/said"
holds() {
    label=$1
    shift
    if "$@"; then
        echo "ok: $label"
    else
        echo "FAIL: $label"
        sed 's/^/    /' "$tmp/out" "$tmp/said"
        failed=1
    fi
}

root="$tmp/root"
mkdir -p "$root/scripts" "$tmp/bin" "$tmp/built/deps"
cp "$here/rehearsal.sh" "$root/scripts"

# What the two that play do: each waits for the other, so neither ends when
# they do not play at the same time.
cat >"$tmp/play" <<'END'
echo $$ >>"$pids"
echo "$part begins in ${TMPDIR:-nowhere} with $*" >>"$noted"
trap 'echo "$part cleaned up" >>"$noted"; exit 143' TERM
tries=0
until grep -q "^$other begins" "$noted"; do
    tries=$((tries + 1))
    [ "$tries" -lt 50 ] || { echo "$part is alone" >>"$noted"; exit 1; }
    sleep 0.1
done
if [ -n "$stays" ]; then
    sleep 20 &
    echo $! >>"$pids"
    wait $!
fi
echo "$part ended, built: ${MAYKR_BUILT:-no}" >>"$noted"
echo "a word of the $part"
[ "$fails" != "$part" ]
END
{ echo '#!/bin/sh'; echo 'part=scenes other=demo'; cat "$tmp/play"; } >"$tmp/scenes"
{ echo 'part=demo other=scenes'; cat "$tmp/play"; } >"$root/scripts/demo.test.sh"
chmod +x "$tmp/scenes"
cp "$tmp/scenes" "$tmp/built/deps/rehearsal"
cat >"$root/scripts/loopback-only.sh" <<'END'
shift
exec "$@"
END
cat >"$root/scripts/in-memory-tmp.sh" <<'END'
TMPDIR="$in_memory"
export TMPDIR
exec "$@"
END
mkdir "$tmp/memory" "$tmp/disk"
cat >"$tmp/bin/cargo" <<'END'
#!/bin/sh
echo "cargo $*" >>"$noted"
[ -z "$breaks" ] || exit 101
mkdir -p "$CARGO_TARGET_DIR/debug/deps"
case $* in
*json*)
    cp "$stand_in" "$CARGO_TARGET_DIR/debug/deps/rehearsal-0a1b"
    echo '{"reason":"compiler-artifact","executable":null}'
    echo "{\"reason\":\"compiler-artifact\",\"executable\":\"$CARGO_TARGET_DIR/debug/deps/rehearsal-0a1b\"}"
    ;;
esac
END
chmod +x "$tmp/bin/cargo"

calm() { red='' stays='' breaks='' store=/a/store built='' keep=''; }
start() {
    : >"$tmp/said"
    : >"$tmp/pids"
    env PATH="$tmp/bin:$PATH" noted="$tmp/said" pids="$tmp/pids" stand_in="$tmp/scenes" \
        in_memory="$tmp/memory" TMPDIR="$tmp/disk" fails="$red" stays="$stays" breaks="$breaks" \
        MAYKR_TEST_BD="$store" MAYKR_BUILT="$built" MAYKR_REHEARSAL_KEEP="$keep" \
        perl -e 'setpgrp(0, 0); $SIG{INT} = "DEFAULT"; exec @ARGV or die' \
        sh "$root/scripts/rehearsal.sh" >"$tmp/out" 2>&1 &
    group=$!
}
finish() {
    code=0
    wait "$group" || code=$?
    group=
}
run() { start; finish; }
both() { grep -q "^scenes $1" "$tmp/said" && grep -q "^demo $1" "$tmp/said"; }
none_played() { ! grep -q ' begins ' "$tmp/said"; }

calm && run
holds "two green halves make it green" test "$code" -eq 0
holds "they play at the same time and to their end" both ended
holds "their files are in memory" both "begins in $tmp/memory"
holds "several scenes play at once" grep -q '^scenes begins.* --test-threads=[2-9]' "$tmp/said"
holds "it builds before it plays and not again" \
    test "$(sed -n '1,2p' "$tmp/said" | grep -c '^cargo ')" -eq 2 -a "$(grep -c '^cargo ' "$tmp/said")" -eq 2
holds "the demo is told where the build is" grep -q "^demo ended, built: $root/target/debug$" "$tmp/said"
holds "what the demo's test said is shown" grep -q '^a word of the demo$' "$tmp/out"
holds "nothing of its own stays" test -z "$(ls -A "$tmp/memory")"

for half in scenes demo; do
    calm && red=$half && run
    holds "one red half makes it red: $half" test "$code" -eq 1
    holds "and the other is played to its end: $half" both ended
done

calm && built="$tmp/built" && run
holds "with a build that is there it plays" test "$code" -eq 0
holds "and calls no cargo" sh -c "! grep -q '^cargo ' '$tmp/said'"

calm && keep=1 && run
holds "what is to be kept lies on the disk" both "begins in $tmp/disk"

calm && store='' && run
holds "without the work store tool it is refused" test "$code" -eq 2
holds "and nothing is built or played" test ! -s "$tmp/said"

calm && breaks=1 && run
holds "a build that fails is red" test "$code" -ne 0
holds "and nothing is played" none_played

for how in INT TERM; do
    calm && stays=1 && start
    tries=0
    until both begins && [ "$(wc -l <"$tmp/pids")" -ge 4 ]; do
        tries=$((tries + 1))
        [ "$tries" -lt 100 ] || break
        sleep 0.1
    done
    # As a terminal and as the gate do it: to the whole group.
    kill "-$how" "-$group"
    finish
    holds "an interrupt ends it with its own code: $how" test "$code" -ge 130
    holds "the demo's test was told and cleaned up: $how" grep -q '^demo cleaned up$' "$tmp/said"
    holds "nothing of the demo runs: $how" test "$(pgrep -f "$root/scripts/demo.test.sh" | wc -l)" -eq 0
done

if [ "$failed" -ne 0 ]; then
    echo "rehearsal.test.sh: FAILED"
    exit 1
fi
ended=1
echo "rehearsal.test.sh: all passed"
