# Tests that do not depend on their host

Two faults of the tests alone, `maykr-0to` and `maykr-bhn`. No product code is changed.

## 1. A stand-in program that is never busy (`maykr-0to`)

**The fault.** Linux does not start a file that anybody has open for writing. A test wrote its
script, closed it and started it. But the tests of one test program are threads of one process,
and every start of a program is a fork first: the child has a copy of every open file of the
process until its own exec closes them. Forked between another thread's open and close, it keeps
that thread's script open for writing for a moment longer, and the start fails with "Text file
busy". Close-on-exec does not help: it acts at the exec, and the moment is before it.

**What closes it.** A file this process never opens for writing cannot be held by a fork of this
process. So `maykr_testkit::put_program(path, text)` writes the text into another file, which is
never started, and a `/bin/sh` of its own copies it to its place and sets the mode. The writer is
`cp`, which nobody forks, and it has ended before the function returns: then no process holds the
program for writing. `copy_program(from, to)` is the same for a program that is there already.
Nothing is repeated and nothing waits for a time.

**What was not taken.**

- Write beside it and rename: the open file goes with the rename. Still busy.
- A lock in the testkit around every write and every start: the code under test starts programs
  itself, and it would have to take the lock.
- Start again while it is busy: what vega 1.0 does in its tests (`vega-bd-sync/src/bd.rs`). It
  works only where the test itself makes the first start, and hides the fault elsewhere.
- A link to one program that was there before any thread: closes it too, but the text of the
  stand-in would have to lie in a second file, `$0` would change, and the shims look at which file
  a program is.
- The text through a pipe to `cat`, as the tests of the guard did it: closes it too. But on macOS
  the standard library cannot open a pipe as close-on-exec in one step, and a program another
  thread starts in between could keep the pipe open, and `cat` waiting, for as long as it runs.
  Those two places use the shared way now.

**Who uses it.** Every test that writes a program and starts it, or has it started: stand-ins for
tools, git hooks, copies of our own programs, the stage of the rehearsal. `maykr-git-lab` depends
on `maykr-testkit` for its hook.

**The search.** This shows every place that makes a file executable or copies one:

```
grep -rnE '0o7[0-9]5|fs::copy|hard_link|bin/chmod' crates --include='*.rs' | grep -v '& 0o777'
```

The review added `bin/chmod`: without it two programs of `checkout-git/tests/look.rs` were missed,
a stand-in for git and the hooks of a repository. They use the shared way now too.

What is left and is a program:

| Where | Why it may |
| --- | --- |
| `maykr-hud/tests/hud/newer.rs`, `maykr-daemon/tests/far.rs`, `shims/src/core.rs` | looked at, never started |
| `guard-dcg/tests/provision.rs` (`packed`), `bead-bd/tests/store/upgrade.rs` (`pack_real`) | only `tar` reads the copy; what is started was unpacked by another process |
| `maykrd/tests/bell.rs`, `alarms.rs` | their `write` calls `put_program` for the mode 0755 |

The others are directories and files that are no programs.

**On Linux.** The fault does not show on macOS, so nothing here proves the cure. The three
programs, 200 times each, with their threads as usual. One test of `service` wants the work
store's tool; `skip` leaves that one out.

```
export MAYKR_TEST_BD=/path/to/the/work/store/tool
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
red=0; n=0
while [ $n -lt 200 ]; do
    n=$((n + 1))
    cargo test --offline --locked -q -p maykrd --test service -- --include-ignored &&
        cargo test --offline --locked -q -p maykr-exec-ssh --test stand_in -- --include-ignored &&
        cargo test --offline --locked -q -p maykr-shims --test recursion -- --include-ignored ||
        { red=$((red + 1)); echo "round $n is red"; }
done >/tmp/rounds.log 2>&1; echo "$red of $n rounds red"
```

The testkit has a test that provokes it, eight threads that put programs in place and start them:
`cargo test -p maykr-testkit --lib program -- --include-ignored`. To see it red on Linux, have
`put_program` write the file itself. It starts hundreds of processes, so it is of the full check.

## 2. Scripts and the locale of the host (`maykr-bhn`)

`gate.test.sh` compared the order in which `ls` names files. It sets `LC_ALL=C` now, as
`before-tabs.sh` does. The `ls` of macOS keeps to the order of C in every locale, so the fault was
shown here with a stand-in for `ls` that leaves dashes out of the order: red before, green after.

The other scripts were read for the same: order, classes of letters, texts of the system, numbers.

- `check-backend-names.sh` had it: whether `é` is a letter, and so whether `ébd` holds a name, was
  the locale's to say, and the same tree could be clean on one host alone. It sets `LC_ALL=C`; its
  test asks in two locales. Letters are those of ASCII now, which is the stricter reading.
- `check.test.sh` sorts both lists it compares in the same call: no fault. `check.sh` sorts only
  what it shows.
- `demo.test.sh` asks `ps` for a date with `LC_ALL=C` already.
- The rest compares nothing that a locale changes.

## Open

- The 200 rounds on Linux, and `gate.test.sh` there with `LANG=en_US.UTF-8` and with `LC_ALL=C`.
- Nothing stops the next test from writing its program itself. Proposed for "How to test" in
  `CLAUDE.md`: "Put a program a test starts in place with `maykr_testkit::put_program`, never with
  `fs::write`: on Linux it can be busy."
