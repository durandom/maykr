# Build: rehearse

The last package of the wave "tabs". The rehearsal and the demo play what `mux`, `daemon` and `surfaces`
built: a human opens a session of a role from the HUD, sees every session, and goes to one. It is the gate
of the first install with tabs. Branch `b-rehearse`, on `main` (`5fbf22c`), which has `surfaces` and the
reviewed `daemon`.

What a person reads before that install is `docs/port/tabs.md`. This file stands in for the entries in
`PLAN.md` and `MANIFEST.md`. Neither was edited.

## What was built

Two scenes in `crates/adapters/maykrd/tests/rehearsal.rs`, with the real daemon, the real command line, the
real HUD with a screen in memory, a private server of the mux and the stand-in for the harness.

**`the_slayer_chooses_whom_to_open_and_goes_from_one_session_to_another`**, on a stage with two Projects:

0. A home of before is brought over by the script in `docs/port/tabs.md`, taken out of that text as a person
   copies it. `maykrd check` refuses the home before and passes it after.
1. `maykr open` lists the UAC with yolo and the PM without. `maykr seat open` ends with 2 and names the new
   command, a Sentinel is refused with the names of those that can be opened, a harness this daemon does
   not have with those it has. Nothing starts.
2. `o`: the PM with yolo on, which its file does not propose, and the UAC with yolo off, which its file does.
   Nothing starts before the `y`, and what the screen said is what starts. The tabs are `widget/pm`,
   `widget/uac` and `gadget/uac`. The proposal is as it was afterwards.
3. `S` lists the sessions of both Projects. Enter asks to go to the one of the line, the foot says "not shown"
   with its reason, and the daemon's log has the switch once. `maykr session switch` says the same and ends
   with 0.
4. Both seats are left: no program, no tab and no directory stays.
5. Mail for the PM: the daemon starts a session by itself, without yolo. While it works the Slayer opens the
   PM, in the HUD and in the shell. Nothing is started, he is taken to the one that runs and is told that it
   ends with its report. It does, and leaves nothing either.

**`a_tab_a_person_closes_leaves_its_seat_empty_until_nothing_can_run_on`**:

1. A stand-in for an app closes the tab of the UAC so that it can be undone, and stays connected. The program
   works on and no list has it. Mail waits, nothing starts, and an opening is refused with the reason.
2. The same a minute later, for a daemon that was started again; after a jump of the clock by ten minutes; and
   after the mux let go of the program.
3. When the time is over the mail brings one session of the daemon's own. Of the closed one nothing is left.

**Beside them**

- The scene of the UAC opened from the HUD, with mail, a killed daemon and `maykr seat leave`, is that of
  `surfaces`. It was not changed.
- **The demo** has a session of the PM open for the view `S`, opened as `maykr open pm` does, and the UAC is
  there to be opened with `o`. `scripts/demo.sh` says so, and names `maykr open`. Its test asks for the list,
  the sessions and an opening.
- **`docs/port/tabs.md`**: what is different, ten steps on the host with the script for the files, the way back,
  the settings of the app, the twelve looks in plain words, and what does not work yet.
- **`crates/maykr-hud/README.md`** was checked against the scenes. Added: a session of the daemon's own, that a
  choice counts once, the 90 seconds, and what the demo shows.

## How the stage plays it

- **The 90 seconds.** The time a session is gone stands in the ledger (`ran`). `is_missed_for` ends the daemon,
  tells the ledger that it was earlier, and starts the daemon again. The scene with the worktrees did that
  before. A new process has seen no jump of a clock, so the steady clock of the review does not stand in the way.
- **The jump of the clock** (`the_clock_jumps_ahead`). The process rests, and the daemon it would make is made in
  the test by the same `compose` and handed the times. This is the one test that holds the wiring of the steady
  clock in `compose.rs`, which the review of `daemon` missed.
- **The app.** The script that closes the tab stays connected and leaves with a goodbye (`TERM`). When it is
  killed instead, the server takes its connection for lost and keeps the tab until its minute is over: seen,
  60 seconds from the close.
- **`STANDIN_HOLD`**: while that file is there a session of the daemon's own does not report, so the scene does
  not race it.
- **A stand-in is told from a stranger** (`is_a_standin`). See the next section: `plays` and the last look of
  `stop_daemon` went by the bare number of a process that may have ended minutes ago.

## The flake of `scripts/demo.test.sh`

`demo.test: after a normal end: process 24112 still runs`. **The test did not look too early and the demo left no
process: most likely the number belonged to somebody else by then.** What says so:

- The stage waits for each process it names and checks that it is gone, before it ends itself. If one were
  left it would fail, and the demo would print "the stage did not end in order". In the log of that run it did not.
- The number of a process is given out again when the system has gone once around, at 99999. On this host, with
  three agents at work, 12579 numbers were used in ten seconds: once around in 80 seconds. The demo runs
  longer than that.
- Seen directly: the number of a process that had ended was watched by a script. 855 seconds later it belonged to
  a running program of another agent's rehearsal.
- It is rare: of 400 numbers of ended processes one was in use again when they were looked at three minutes later,
  and none before that. So it hits a test that looks at three numbers once in a hundred runs or less often.
- `kill -0`, which the test asked, sees a number and not a process.

I did not see the failure itself again. So this is the only explanation that fits, not a replay.

Now the test notes when each process began, while the demo runs, and a process counts as left only when number and
beginning are the same. There is no waiting and no second try, so a process that is left for a moment is
still an error. The test proves its own look at each run: a process that runs is seen, and a stranger with the
number of an ended one is not blamed. With a program that the demo starts, names
and leaves behind it was red ("process 99534 still runs: sleep 600").

## Faults found in the product

None that needed a mend. One thing is as designed, and a person may stumble over it: between the report of a
session of the daemon's own and the end of its program, about five seconds, opening the role is refused ("the
seat is in use: its session is over and its program is not gone yet"). Before and after that it works. The demo
tries again.

## Decided

- One stage for all choices and jumps and one for the closed tab, instead of a scene for each sentence: the
  set-up of a stage takes 10 to 25 seconds.
- The script for the files of an old home stands in `docs/port/tabs.md` and nowhere else, and the rehearsal runs it
  from there. So the text cannot go stale unseen. It covers what the plan asked for (the role files, the old
  directories) and `[tiers]`, `[held]` and `statusLine` of `harness/claude.toml`, block 15 of the plan.
- An old `yolo = "never"` becomes `yolo = false`. A file that never had the line gets `yolo = true`, as
  `docs/build/iface.md` says.
- "Another harness, where one is offered": this daemon knows one. The scene holds that the box says so and that
  another one is refused. `room` brings the second and with it that half of the scene.
- An app of the mux is not played: the server takes a script for a script. The jump with an app is held by
  `adapters/mux-rex/tests/switch.rs`, and by the eyes of a person.

## Please confirm

1. **The demo opens the PM for the visitor**, so that `S` is not empty, and leaves the UAC to him.
2. **The script turns yolo on for the UAC of a home whose file never had the line**, as `docs/build/iface.md` says
   and the shipped file proposes. Whoever does not want that changes one word after it ran.

## Open

- **No real app, no real model.** The twelve looks in `docs/port/tabs.md` are the rest of the gate.
- The run on two hosts (`MAYKR_TEST_REX_SSH`) that the plan names in the gate of this package was not made: it
  needs a second host.
- The script for the old home was tried on role files and a profile from the history of this repository, not on a
  real home.
- `guard2` is not in, so the stage has no stand-in for a guard.
- `tests/stage/person.rs` and the tests of the mux adapter each have a script that closes a tab as an app does.
  The one of the adapter stands in its own test support, which no other crate can use.

## Tested

On commit `3c16f48`, tree `7270df7`, one after the other, judged by the exit code. What came after changes this
file only.

| Check | Exit | Result | Time |
|---|---|---|---|
| `sh scripts/check.sh` | 0 | 3369 passed, 0 failed | 251 s |
| `sh scripts/check.sh --full` | 0 | 4017 passed, 0 failed | 755 s |
| `sh scripts/rehearsal.sh` | 0 | 9 scenes passed, `demo.test: ok` | 948 s, scenes 772 s |
| the same with `MAYKR_TEST_WT` | 0 | 9 scenes passed, `demo.test: ok` | 1082 s, scenes 909 s |

The full check names 92 tests it did not run, for want of a second host and the like.

**Time of the rehearsal.** Before: 1022 s, scenes 817 s, with a full build and under more load from others, so the
two do not compare. What the two scenes add is about 47 and 46 seconds, and 43 and 58 in the second run.

**Seen red.** The product was there before the scenes, so a scene could not be red for want of it. Instead a fault was
planted in the product, one at a time and taken out at once, and the scene played. Each one ended red, at the
line that belongs to it:

| Fault | Seen by |
|---|---|
| `compose.rs` does not hand the daemon its steady clock | closed tab: started twice, after the jump |
| `HIDDEN_FOR` is 20 s | closed tab: started twice, a minute after the close |
| the time is never over | closed tab: no session for the mail |
| an opening does not ask whether something may run on | closed tab: the UAC opens beside the hidden program |
| a stop leaves the directory of the session | choice: something is left of the two |
| the daemon drops the choice of yolo | choice: the box says yolo, the session does not |
| the daemon's own session runs in yolo | choice: its mode |
| a session that runs is said to stay | choice: the word that it ends with its report |
| an opening beside the daemon's own is refused | choice: he is not taken to it |
| the list has the first Project only | choice: the lines of `S` |
| the HUD opens the first role whatever is chosen | choice: another role is opened |
| the HUD sends the proposal instead of the choice | choice: yolo |
| Enter in `S` sends nothing | choice: no "not shown" at the foot |
| a tab has the raw name of the seat | choice: the tabs |
| all Projects share one group in the mux | choice: the tabs |
| `maykr seat open` does not name `maykr open` | choice: its text |
| the script of `tabs.md` forgets the PM | choice: `maykrd check` |

One fault goes unseen here: when the list opens only the first Project to learn its Arenas, it still shows the
sessions of both, for the two Projects of the stage share one Arena. `one_project_that_cannot_be_read_does_not_hide_the_sessions_of_the_others`
in `maykr-api` went red with it. The fault in the table narrows the question to one Project instead.

## Outside the file list

- `crates/adapters/maykrd/tests/browser/mod.rs`: `opens_in`, which finds the line of a Project and presses `o`.

## Wording for PLAN.md

      Done, package `rehearse`: the rehearsal and the demo play the opener, the list of all sessions, the way to one,
      and a tab a person closes. Notes: `docs/build/rehearse.md`. What a person does before the first install with
      tabs, with a script for the files of an old home: `docs/port/tabs.md`.
      Decided: the rehearsal runs that script out of the text, on a home of before, and `maykrd check` passes it.
      Decided: whoever asks whether a process is left asks for its beginning or its program too, never for its
      number alone. On a busy host every number is given out again within two minutes.
      Open: the twelve looks at a real app, and the run on two hosts.

`MANIFEST.md`: nothing beyond what `daemon` and `surfaces` ask for.
