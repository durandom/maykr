# A fast check

What the branch `b-fast` builds, so that a change is tested in about a minute. Written for
`PLAN.md`, which this branch does not touch: the wording proposed for it stands at the end, after
the rules for builders. The branch was then brought up to `main` `833d26d`, attacked and mended by
a reviewer, and later brought up to `main` `ee1b206`; where a number is his, it says so.

## 1. Two tiers

| Call | What runs | Who calls it |
| --- | --- | --- |
| `sh scripts/check.sh` | format, lints, every test that needs no real tool and waits on no clock, backend names, build settings, the two tiers themselves | everybody, all the time |
| `sh scripts/check.sh --full` | the same with every test there is, the tests of `in-memory-tmp.sh` and `gate.sh`, and the version of a build that is given one (`version.test.sh`) | CI; before `main` |
| `sh scripts/gate.sh` | the full check and both rehearsals, at the same time | before `main` |

`mise run check` and `mise run check-full` call the first two. CI has no worktree tool and no mux
tool, and still says so with `skip`.

A test of the full check alone carries a mark that says why: `#[ignore = "full check: needs the
real git"]`. That is the one mechanism, and it is the test harness's own: the everyday check shows
such a test as `ignored, <why>`, and the full check passes `--include-ignored`. The contract macros
take the mark as their first words. No crate and no test program is left out.

`git` counts as a real tool. It is on every machine, but it waits for the disk like the others.

The full check no longer stops at the first test program that fails (`--no-fail-fast`): a run of
many minutes tells everything it found, and is red all the same.

A test that is part of the run and still does nothing, because its switch is off or nobody asked,
returns through `maykr_testkit::not_run(&why)`. The harness counts it as passed and hides what it
prints, so the line goes to `target/not-run` and `check.sh` shows them all at its end: `not run:
<test>: <why>`. The six scenarios of the rehearsal are such tests in both tiers; only
`rehearsal.sh` and the gate play them, and a mark on one of them would not change that.

What each call ends with, tried with probes in a copy of the tree:

| What is wrong | `check.sh` | `check.sh --full` | `gate.sh` |
| --- | --- | --- | --- |
| a red test without a mark | 101 | 101 | 1 |
| a red test with a mark | 0: it does not run | 101 | 1 |
| a test program that does not compile | 101 | 101 | 101, and nothing is played |
| a test that hangs | no end; the output names the test after 60 s | the same; in CI the runner ends it after 6 hours | 124 after three hours |
| Ctrl-C | 130 | 130 | 130, and nothing of it runs any more |
| a tool that is missing, or named by a relative path; `MAYKR_TEST_REX=skip` | | the tests are red or named as not run | 2, before anything is built |

## 2. The switches

| Variable | What it names | In the full check when it is unset |
| --- | --- | --- |
| `MAYKR_TEST_BD` | the work store tool, absolute path; `skip` | the tests fail and say so |
| `MAYKR_TEST_BD_OLD` | an older version of it | not run: 1 test |
| `MAYKR_TEST_DCG` | the guard's tool, absolute path; `skip` | the tests fail and say so |
| `MAYKR_TEST_REX` | `skip` leaves the mux tool's tests out; the gate refuses that | the tool is looked for on `PATH` |
| `MAYKR_TEST_REX_SSH` | `<user>@<host>:<path>`, a mux tool on another host | not run |
| `MAYKR_TEST_WT` | the worktree tool, absolute path; `skip` | looked for where a package manager puts it; the rehearsal then takes plain git, and does so for a relative path too, which the gate refuses |
| `MAYKR_TEST_GIT` | another git for the rehearsal and the stand-in for the forge | `/usr/bin/git` |
| `MAYKR_TEST_SSH` | `<user>@<host>`, a real connection | not run |
| `MAYKR_TEST_HARNESS` | a real harness program, to provision | not run: 1 test |
| `MAYKR_TEST_CLAUDE` | `1` or `home`: a real session, which is paid for | not run |
| `MAYKR_TEST_CLAUDE_BIN` | the program for it | looked for on `PATH` |
| `MAYKR_TEST_AGENT_BROWSER` | the browser tool | not run |
| `MAYKR_REHEARSAL` | `1` plays the rehearsal; `scripts/rehearsal.sh` sets it | not run |
| `MAYKR_REHEARSAL_KEEP` | `1` keeps the stage | the stage goes |
| `MAYKR_TMP_IN_MEMORY` | `no` keeps the tests' files on the disk | in memory |
| `MAYKR_BUILT` | a directory with the built programs; `scripts/gate.sh` sets it | cargo builds them |

A tool that is looked for must be there: a missing one is a red test, not a skip. So it was before.

## 3. Why it was slow, and what was done

The work store tool and git wait for the disk after every write, many times in one call. One
`create` took 4 to 5 s of wall clock with 0.3 s of processor time on a busy machine, and 0.13 s in
memory. The copy of a prepared store was there already; the waiting was the cost.

- `scripts/in-memory-tmp.sh` runs a command with `TMPDIR` on a volume in memory. It holds up to
  6 GiB and takes memory as it is written to; the highest use seen was about 1.9 GB. A full one
  makes the tests red: "No space left on device". It takes the volume away at the end, whenever
  Ctrl-C comes, and that of an earlier run that was killed: only what carries the number of a
  process that is gone. Where it cannot make one it says so and the files are on the disk, as they
  are with `MAYKR_TMP_IN_MEMORY=no`. `check.sh` runs the tests in it.
- The tests of an upgrade pack the archive of the real tool once per program, not once per test.
- `release.rs` plays its deaths in eight lanes, each on hosts of its own. The tests of the token
  adapter make their two keys in two threads.

No test asserts anything else than before.

## 4. The numbers

Measured on a Mac with 4 fast and 6 slow cores, on 2026-12-25, with other builds running. The load
is that of one minute. The review measured `35d455e`, with the tests `main` had got by then, and
`559754f`, after the merge with `main` `ee1b206`. That time the machine was about twice as busy.

| | Before | After, by the builder | The review | After the last merge |
| --- | --- | --- | --- | --- |
| tests, and how many are marked | 3276 | 3277, 528 (and one crate left out) | 3506, 590 | 3691, 643 |
| everyday check, warm | 12 min 39 s (it was the full one) | 49 s and 60 s, load 10 to 12 | 57 s, load 8 to 11 | 1 min 24 s, load 14 to 31 |
| the same after a rebuild of lints and tests | | 2 min 21 s | | |
| full check | 12 min 39 s | 12 min 24 s alone, load 13 to 39; about 9 min beside both rehearsals, load 9 to 26 | 11 min 7 s alone, load 7 to 30; 11 min 37 s beside both rehearsals, load 12 to 43 | 12 min 56 s alone, load 15 to 56 |
| sum over its test programs | 690 s; 2184 s in a run at a high load, stopped before its end | 676 s and 526 s | 611 s | 745 s |
| store tests, 132 | 326 s; 803 s at the high load | 147 s and 115 s in the full check; alone 105 s at load 6 to 22, 134 s and 143 s at load 22 to 39 | 85 s in the full check | 175 s in the full check |

The time of the full check hangs on the load more than on anything else, so before and after are
no clean comparison. The store tests are about two to four times faster. Those of the worktree tool
took 58 s before and 89 to 91 s after, those of git and of another host 30 s before and 40 to 58 s
after; that is the load and not the memory: alone, the 49 contract tests of the worktree tool took
65 and 79 s in memory and, between the two, 380 s on the disk.

The store tests miss the target of 60 s. They start the tool about 2330 times and take 470 to
510 s of processor time. On ten cores that is 47 s with nothing else running and every core as
good as the best. What is left is the tool's own work, not waiting.

The everyday check runs 3048 tests and shows 643 as ignored. In the first runs of the review it
spent 43 to 55 s in the tests, in the last one, on the busier machine, 67 s: `recursion.rs` 15 s,
`release.rs` 10 s, the token adapter 6 s, `daemon.rs` 3 s, the rest is starting programs.

Nothing is lost: `main` `ee1b206` has 3690 tests, and the full check ran every one of them, compared
name by name, and one new one, which tests `not_run`. 3047 of them run in the everyday check too. So
no test is run by neither. The full check started all 144 test programs of the build and ignored no
test. 90 of the 3691 did nothing there, as on `main`: 6 play the rehearsal, the others wait for a
second host, a browser, a real harness or an older store tool. The check names them at its end.

## 5. Tests that start many processes

A user may have 4000 processes on this Mac. Seconds do not show who takes them. Most at once per
test program, sampled about seven times a second in a full check:

| Test program | Most at once |
| --- | --- |
| `maykr-bounded`, `tests/bounded.rs` | 252 to 282 |
| `maykr-exec-ssh`, `tests/stand_in.rs` | 121 to 151 |
| `maykr-mux-rex`, `tests/contract.rs` and `terminals.rs` | 51 and 36 |
| `maykr-daemon`, `tests/release.rs` | 44 to 47 |
| the store tests | 28 (about 2000 one after another) |
| `maykr-gate-local`, `tests/check.rs` | 366 in each of 5 rounds, by the count of the landing branch; the sampler did not see them |

All of the user's processes together went from about 700 to 1055 in a full check, and to 1107 with
both rehearsals beside it. So the number is no reason against several full checks at once, as long
as nothing leaks. On 2026-12-25 something did: see "What went wrong".

The heavy tests of `maykr-bounded` and `maykr-gate-local` are in the full check alone, and so are
all others of `maykr-gate-local` but one: they need git. Of `stand_in.rs` the three that wait on a
clock are marked; the others run every day.

## 6. The check and the rehearsals at once

They can share one `target`, but not the programs in it. What they write there:

- cargo locks the directory while it builds, not while the tests run. So a second cargo may build
  while a rehearsal plays.
- `cargo test --workspace` and `cargo build --workspace` with the same settings compile nothing the
  second time, but put the programs of `target/debug/examples` in their place anew each time.
- `cargo test -p maykrd --test rehearsal` chooses other features of the shared crates. It puts
  another build of `target/debug/maykrd` in place.

A rehearsal starts these programs all the time, so a build beside it swaps them in the middle.
`scripts/gate.sh` therefore builds once, copies the programs and the test program to
`target/gate/`, and plays both rehearsals with the copies. It takes what cargo names for this
build, so nothing an earlier build left is among them, and the stage looks for its programs beside
its own: it cannot reach those in `target/debug`. Each run has its own temporary directory, home,
mux server and port already.

The build keeps to the committed `Cargo.lock`. Without that it would write a new one where a
`Cargo.toml` had changed, and the check after it would pass on a tree that CI refuses.

Each of the three parts has a process group of its own and no terminal to read from. An interrupt
ends all three and waits until they have cleaned up. That takes seconds, and half a minute at the
most: a daemon on the stage finishes the job it has in hand first, and what still runs then is
killed. Tried with real gates at seven moments, among them the busiest, one with the daemons of
both stages up and, with the script as it is now, one by Ctrl-C at a terminal: no process of the
parts was left. What can be left is one `sleep 600` of `maykr-exec-ssh`, whose test leaves it behind
on purpose for two seconds, and the directories of a rehearsal (`vr-*`, 28 MB) and of the test of
the demo (`vdt.*`) in the temporary directory of the system.

The files of the rehearsals stay on the disk. In memory one alone took 9 min 27 s and passed, but
beside the full check scenario 10 failed in both, on a false alarm of the product: see "Open". A
stage that failed would also be gone with the volume.

Four runs of the gate, each with other builds on the machine. The last is the review's, of
`ec11215`. It was stopped from outside after 19 minutes, because the machine was overloaded:

| Files of the rehearsals | Full check | With plain git | With the worktree tool | Whole gate |
| --- | --- | --- | --- | --- |
| in memory | 0 | red: the false alarm, 9 min 50 s | red: the false alarm, 11 min 10 s | 11 min 14 s, exit 1 |
| on the disk, with other measurements beside it | red: the test mended by `46a21a8` | 0, 27 min 26 s | 0 | 36 min 7 s, exit 1 |
| on the disk | 0, about 9 min | 0, 25 min 2 s | 0, 27 min 29 s | **32 min 58 s, exit 0** |
| on the disk, the review's | 0, 11 min 37 s, load 12 to 43 | its 7 tests green, cut off in the demo's | 6 of 7 tests green, cut off | none: not played to its end |

So the only gate that ended with 0 is the builder's, from before `main` was merged and `gate.sh`
mended. The merged tree has still to pass a whole one before it lands.

The fastest gate that is safe today takes 33 minutes, and the disk is what it waits for: the
load fell to 4 while the rehearsals went on. Before, one after the other, it was 12 min 39 s, about
13 min and about 15 min: 40 minutes. With the rehearsals in memory it is about 11 minutes; one
false alarm stands before that.

**May the full check run beside other full checks?** From other worktrees yes: they share neither
`target` nor `TMPDIR` nor a server. It costs time, and each may take up to 6 GiB of memory; none
was seen above 1.9 GB. In one worktree no: the second waits for the first one's build and may swap
its programs.

## 7. What went wrong

A probe of this branch ran the everyday tests in a sandbox that forbids every real tool. It also
forbade `/bin/ps`, and two tests of `stand_in.rs` that start children until they are told to stop
could not see them any more. 3289 `sleep 600` were left over from about 14:44 to 14:50 on
2026-12-25, the limit of 4000 was reached, and other work on the machine failed with `fork:
Resource temporarily unavailable`. They were ended by their process groups, after a look at what
was in them. The probe is not part of the branch.

Its findings chose the marks. The review repeated it without a sandbox: every tool the tests can
name, and every name of one on the `PATH`, led to a program that notes its call and fails, and a
library in our own programs noted what they start and whom they connect to. The everyday tests
passed, that program was never called, no such tool was started by its path either, and nobody was
connected to but 127.0.0.1 and socket files. Before that it had found three tests that ran the
host's git without a mark: two are marked now, the third has no git to find. And two that need no
tool were marked: they run every day again. Repeated after the last merge, it found two of `main`'s
new tests that reading them had missed: they make a git repository through a helper.

**A 0 that meant nothing.** With a trap for its end, the `sh` of macOS (bash 3.2) gives 0 where a
script breaks off at a variable that is not set (`set -u`); newer versions of bash and dash do
not. `check.sh` had such a trap: any slip below it would have been green. It has none now,
`in-memory-tmp.sh` starts from 1 until the command has run, and every `*.test.sh` says that it came
to its end. A new script with such a trap has to do the same.

**A Ctrl-C that is more than a signal.** The gate makes its process groups with `set -m`. While
that is on, the shell gives the terminal to every program it waits for, and Ctrl-C goes to that
one alone: the key ended the gate's pause and the gate, and all three parts went on. A signal sent
to the whole group did not show it; a key press in a pseudo-terminal did. The gate turns `set -m`
off as soon as its parts are started.

## 8. Fewer test programs

The workspace links 144 test programs, 110 of them from files under `tests/`. Joining those of one
crate into one was tried on `maykr-daemon` (24 programs and 459 tests then) in a copy that is thrown
away:

| `maykr-daemon` | 24 programs | 1 program |
| --- | --- | --- |
| build after a change in its `lib.rs` | 10.9 and 17.2 s, 38 s of processor time | 7.7 and 8.0 s, 13 s |
| its tests, in memory | 28 and 37 s | 23 and 25 s |

All 458 tests that run there passed joined as well. So about 25 s of processor time per build and
5 to 10 s of wall clock per run for this crate. For all crates it is not measured.

## 9. Decided, and confirmed by the review

- `git` is a real tool: its 176 tests are in the full check alone. Together they took 1643 s in the
  last full check, more than five times what all everyday tests took (286 s; many run at the same
  time). The price: of the 84 tests of `maykr-forge-git` two run every day, so whoever changes that
  crate runs its marked tests himself.
- The full check goes on after a red test program. It ends with 101 all the same.
- The rehearsals keep their files on the disk, until the false alarm below is mended.

The everyday check leaves no crate out any more.

## 10. Open

- **A false alarm of `maykrd check`.** Between the moment the first backup of a Project is made and
  the moment it has arrived at its target, the check says `wrong` and "shipped never: that is more
  than 7200 s ago". `crates/adapters/maykrd/src/check.rs` takes a copy that never arrived for an old
  one: `old(shipped)` holds where nothing was shipped yet. The scene that shows it: `sh
  scripts/in-memory-tmp.sh sh scripts/rehearsal.sh` beside a full check. In
  `scenario_10_two_arenas_on_one_host` the stage calls `maykrd check`
  (`the_check_reaches_the_daemon_from_there`) while the daemon's first backup is on its way, and
  the scenario is red with that line. It is a race that is there on the disk too; a fast store makes
  it likely. Proposed: while `shipped` is empty, measure the age of the copy that was made. Then the
  rehearsals can go into memory: put `sh scripts/in-memory-tmp.sh` before both plays in
  `scripts/rehearsal.sh`.
- **Linux.** Nothing of this has run there; CI will be the first. The scripts and their tests were
  tried on the Mac with dash, which is the `sh` of the runner, and with stand-ins for what Linux has
  and macOS has not (`/dev/shm`, `setsid`). Not shown: that every test passes with its files in
  `/dev/shm`, and that the runner has the 3 GiB free there that the script asks for. Where it has
  not, the files are on the disk as before. If CI is red for the place alone,
  `MAYKR_TMP_IN_MEMORY: no` in `check.yml` gives the old behaviour.
- **The gate does not notice when the tree changes while it runs.** Its check builds again from
  what is there by then, the rehearsals go on with their copies, and the 0 at the end is for
  neither tree. So it was with three calls by hand. Until the gate compares the tree at its
  beginning and end, whoever starts it leaves the tree alone.
- A bare `check.sh` has no limit for a test that hangs; the gate has one, and CI has the runner's.
- `hdiutil`, which makes the volume on macOS, says of its `detach` that it is going to be replaced
  (`diskutil eject`). Without it the files would be on the disk again.
- A memory disk stays when the script is killed with `KILL` in the third of a second between making
  the disk and mounting it: it has no name by which a later run could know it.

## 11. Next, by seconds saved for the effort

1. Mend the false alarm and put the rehearsals into memory: a small change, about 20 minutes per
   gate.
2. Join the test programs per crate, `maykr-daemon` (25) and `maykr-testkit` (17) first: work by
   hand but simple, seconds on every build.
3. `release.rs` and `recursion.rs`: 15 s of the everyday check's minute, 25 s on a busy machine.
4. The store tests: fewer calls of the tool per test. Most effort, and the only way below 60 s.

Not faster but safer: **no check notices a mark that was forgotten.** Such a test is green wherever
the tool is there. The review looked for them by leading every switch, and every name of a real tool
on the `PATH`, to a program that fails; a test that calls one is red then, and the everyday tests of
today pass. `check.sh` could do the same without `--full`.

## 12. Rules for builders

**A new test.** Mark it when it runs a real tool, waits for seconds of real time, or starts hundreds
of processes. Mark no other. The mark stands under `#[test]`:

    #[ignore = "full check: needs the real git"]

- The reasons in use: `needs the real git` (`bd`, `rex`, `wt`), `waits for seconds of real time`
  (those that carry it take 2.4 s and more), `starts hundreds of processes`. Where the test does
  something only when a switch asks for it, add `, and only when asked`.
- A tool behind a helper counts too: `far()` in the tests of `maykrd` makes a git repository.
- A contract takes the mark as its first words:
  `forge_contract!(#[ignore = "full check: ..."] || ...)`.
- A test that finds its tool switched off says so: `return maykr_testkit::not_run(&why)`. After a
  bare `return` or an `eprintln!` it counts as passed, and nobody hears that it did nothing.
- Where a comment or a document says how to run a marked test, the call ends with
  `-- --include-ignored`.

**A new script.** `check.sh` calls its `scripts/<name>.test.sh`; the check is red for one that
nobody calls. A script with a trap for its end sets its failure code itself: see "What went wrong".

**A branch from before the marks.** Where a merge with `main` meets in a test, keep the branch's
name and body and `main`'s mark. Then mark the tests the branch brings, and turn its
`if skipped().is_some() { return; }` into `not_run`.

**Before you hand over.** `sh scripts/check.sh`. After a change to an adapter its marked tests too,
with the switch of its tool set:

    sh scripts/in-memory-tmp.sh cargo test -p <crate> -- --include-ignored

After a change to a contract or a port: `sh scripts/check.sh --full`, because the adapters that keep
it are tried with their real tools there alone.

**Before `main` takes a tree.** `sh scripts/gate.sh`, one at a time in a worktree, with the store
tool and the worktree tool named by absolute paths. Leave the tree alone until it has ended, and
take the tree only when it ended with 0.

## 13. Proposed for the rules of the build in `PLAN.md`

> - The everyday check is `sh scripts/check.sh`: no real tool, no waiting on a clock, about a
>   minute. A test that needs either carries `#[ignore = "full check: <why>"]`, and nothing else
>   does.
> - Whoever changes an adapter runs its marked tests too, before he hands over:
>   `sh scripts/in-memory-tmp.sh cargo test -p <crate> -- --include-ignored`.
> - `main` takes only a tree whose `sh scripts/gate.sh` ended with 0: the full check, and the
>   rehearsal with plain git's worktrees and with those of the worktree tool.
> - A step is done when its exit test passes and the gate is green.

Three calls that stand in `PLAN.md` have changed their meaning. The tests they are for are marked
now, so without the flag they are shown as ignored and nothing is tried:

- "Decided: the check is `sh scripts/check.sh`": that is the everyday check; what `main` takes is
  the gate, above.
- `MAYKR_TEST_REX_SSH=… sh scripts/check.sh` (the run on a second host): add `--full`, or run
  `cargo test -p maykr-mux-rex --test two_hosts -- --include-ignored`.
- `MAYKR_TEST_SSH=… cargo test -p maykr-exec-ssh --test real`: add `-- --include-ignored`.
