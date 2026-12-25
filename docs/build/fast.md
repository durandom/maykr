# A fast check

What the branch `b-fast` builds, so that a change is tested in about a minute. Written for
`PLAN.md`, which this branch does not touch: the wording proposed for it stands at the end.

## 1. Two tiers

| Call | What runs | Who calls it |
| --- | --- | --- |
| `sh scripts/check.sh` | format, lints, every test that needs no real tool and waits on no clock, backend names | everybody, all the time |
| `sh scripts/check.sh --full` | the same with every test there is | CI; before `main` |
| `sh scripts/gate.sh` | the full check and both rehearsals, at the same time | before `main` |

`mise run check` and `mise run check-full` call the first two. CI has no worktree tool and no mux
tool, and still says so with `skip`.

A test of the full check alone carries a mark that says why: `#[ignore = "full check: needs the
real git"]`. That is the one mechanism, and it is the test harness's own: the everyday check shows
such a test as `ignored, <why>`, and the full check passes `--include-ignored`. The contract macros
take the mark as their first words. The everyday check also leaves out the whole crate
`maykr-gate-local`: see "Open".

`git` counts as a real tool. It is on every machine, but it waits for the disk like the others.

The full check no longer stops at the first test program that fails (`--no-fail-fast`): a run of
twelve minutes tells everything it found.

A test that is part of the run and still does nothing, because its switch is off or nobody asked,
returns through `maykr_testkit::not_run(&why)`. The harness counts it as passed and hides what it
prints, so the line goes to a file and `check.sh` shows them all at its end: `not run: <test>:
<why>`.

## 2. The switches

| Variable | What it names | In the full check when it is unset |
| --- | --- | --- |
| `MAYKR_TEST_BD` | the work store tool, absolute path; `skip` | the tests fail and say so |
| `MAYKR_TEST_BD_OLD` | an older version of it | not run: 1 test |
| `MAYKR_TEST_REX` | `skip` leaves the mux tool's tests out | the tool is looked for on `PATH` |
| `MAYKR_TEST_REX_SSH` | `<user>@<host>:<path>`, a mux tool on another host | not run |
| `MAYKR_TEST_WT` | the worktree tool, absolute path; `skip` | looked for where a package manager puts it; the rehearsal then takes plain git |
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
  6 GiB and takes memory as it is written to; the highest use seen was about 1.9 GB. It takes the
  volume away at the end, and that of an earlier run that was killed. Where it cannot make one it
  says so and the files are on the disk. `check.sh` runs the tests in it.
- The tests of an upgrade pack the archive of the real tool once per program, not once per test.
- `release.rs` plays its deaths in eight lanes, each on hosts of its own. The tests of the token
  adapter make their two keys in two threads.

No test asserts anything else than before.

## 4. The numbers

Measured on a Mac with 4 fast and 6 slow cores, on 2026-12-25, with other builds running. The load
is that of one minute.

| | Before | After |
| --- | --- | --- |
| everyday check, warm | 12 min 39 s (it was the full one) | 49 s and 60 s, load 10 to 12 |
| the same after a rebuild of lints and tests | | 2 min 21 s |
| full check | 12 min 39 s | 12 min 24 s alone, load 13 to 39; about 9 min beside both rehearsals, load 9 to 26 |
| sum over its 156 test programs | 690 s; 2184 s in a run at a high load, stopped before its end | 676 s and 526 s |
| store tests, 132 | 326 s; 803 s at the high load | 147 s and 115 s in the full check; alone 105 s at load 6 to 22, 134 s and 143 s at load 22 to 39 |

The time of the full check hangs on the load more than on anything else, so before and after are
no clean comparison. The store tests are two to three times faster. The tests of the worktree tool
took 58 s before and 89 to 91 s after, those of git and of another host 30 s before and 40 to 58 s
after; that is the load and not the memory: alone, the 49 contract tests of the worktree tool took
65 and 79 s in memory, and on the disk, right after, they were not done after 4 min 30 s.

The store tests miss the target of 60 s. They start the tool about 2330 times and take 470 to
510 s of processor time. On ten cores that is 47 s with nothing else running and every core as
good as the best. What is left is the tool's own work, not waiting.

The everyday check runs 2718 tests in 151 programs and marks 528. It spends 43 to 55 s in the
tests: `release.rs` 10 s, `recursion.rs` 5 s, `daemon.rs` 3 to 5 s, the token adapter 3 to 4 s, the
rest is starting programs.

Nothing is lost: compared name by name, the full check ran the 3276 tests of the run before and
one new one, which tests `not_run`.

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

The heavy tests of `maykr-bounded` and `maykr-gate-local` are in the full check alone. Of
`stand_in.rs` the three that wait on a clock are marked; the others run every day.

## 6. The check and the rehearsals at once

They can share one `target`, but not the programs in it. What they write there:

- cargo locks the directory while it builds, not while the tests run. So a second cargo may build
  while a rehearsal plays.
- `cargo test --workspace` and `cargo build --workspace` with the same settings compile nothing the
  second time, but put the programs of `target/debug/examples` in their place anew each time.
- `cargo test -p maykrd --test rehearsal` chooses other features of the shared crates. It puts
  another build of `target/debug/maykrd` in place.

A rehearsal starts these programs all the time, so a build beside it swaps them in the middle.
`scripts/gate.sh` therefore builds once, copies the seven programs and the test program to
`target/gate/`, and plays both rehearsals with the copies. Each run has its own temporary
directory, home, mux server and port already.

The files of the rehearsals stay on the disk. In memory one alone took 9 min 27 s and passed, but
beside the full check scenario 10 failed in both, on a false alarm of the product: see "Open". A
stage that failed would also be gone with the volume.

Three runs of the gate, each with other builds on the machine:

| Files of the rehearsals | Full check | With plain git | With the worktree tool | Whole gate |
| --- | --- | --- | --- | --- |
| in memory | 0 | red: the false alarm, 9 min 50 s | red: the false alarm, 11 min 10 s | 11 min 14 s, exit 1 |
| on the disk, with other measurements beside it | red: the test mended by `46a21a8` | 0, 27 min 26 s | 0 | 36 min 7 s, exit 1 |
| on the disk | 0, about 9 min | 0, 25 min 2 s | 0, 27 min 29 s | **32 min 58 s, exit 0** |

So the fastest gate that is safe today takes 33 minutes, and the disk is what it waits for: the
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

Its findings chose the marks. It was not repeated after the marking, so that the everyday check
starts no real tool is not shown by a run.

## 8. Fewer test programs

The workspace links 156 test programs, 131 of them from files under `tests/`. Joining those of one
crate into one was tried on `maykr-daemon` (24 programs, 459 tests) in a copy that is thrown away:

| `maykr-daemon` | 24 programs | 1 program |
| --- | --- | --- |
| build after a change in its `lib.rs` | 10.9 and 17.2 s, 38 s of processor time | 7.7 and 8.0 s, 13 s |
| its tests, in memory | 28 and 37 s | 23 and 25 s |

All 458 tests that run there passed joined as well. So about 25 s of processor time per build and
5 to 10 s of wall clock per run for this crate. For all crates it is not measured.

## 9. Decided (please confirm)

- `git` is a real tool: its tests are in the full check alone, 88 of them.
- The full check goes on after a red test program.
- The everyday check leaves the crate `maykr-gate-local` out as a whole.
- The rehearsals keep their files on the disk.

## 10. Open

- **A false alarm of `maykrd check`.** Between the moment the first backup of a Project is made and
  the moment it has arrived at its target, the check says `wrong` and "shipped never: that is more
  than 7200 s ago". `crates/adapters/maykrd/src/check.rs` takes a copy that never arrived for an old
  one. It is a race that is there on the disk too; a fast store makes it likely. Proposed: while
  `shipped` is empty, measure the age of the copy that was made. Then the rehearsals can go into
  memory: put `sh scripts/in-memory-tmp.sh` before both plays in `scripts/rehearsal.sh`.
- **The marks of `maykr-gate-local/tests/check.rs`.** The file was being mended elsewhere and is not
  touched here. When this branch and the mend are together: mark its tests that need git or start
  hundreds of processes, and take the `--exclude` out of `scripts/check.sh`.
- `CARGO_INCREMENTAL` is not set by `check.sh`. With another value than the last run everything is
  built a second time.
- The part of `in-memory-tmp.sh` for Linux (`/dev/shm`) has not run yet; CI will be the first. The
  script has no test of its own.

## 11. Next, by seconds saved for the effort

1. Mend the false alarm and put the rehearsals into memory: a small change, about 20 minutes per
   gate.
2. Join the test programs per crate, `maykr-daemon` (24) and `maykr-testkit` (17) first: work by
   hand but simple, seconds on every build.
3. `release.rs` and `recursion.rs`: 15 s of the everyday check's minute.
4. The store tests: fewer calls of the tool per test. Most effort, and the only way below 60 s.

## 12. Proposed for the rules of the build in `PLAN.md`

> - The everyday check is `sh scripts/check.sh`: no real tool, no waiting on a clock, about a
>   minute. A test that needs either carries `#[ignore = "full check: <why>"]`, and nothing else
>   does.
> - `main` takes only a tree whose `sh scripts/gate.sh` ended with 0: the full check, and the
>   rehearsal with plain git's worktrees and with those of the worktree tool.
> - A step is done when its exit test passes and the gate is green.
