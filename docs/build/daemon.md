# Build: daemon

The daemon's part of "one Project is one mux session, one agent is one tab, and `o` opens one and
goes there". `iface` landed what a surface and the daemon say to each other, `mux` the tabs. This
package makes the daemon use both: any role whose file lets the Slayer can be opened, a session that
is stopped leaves nothing behind, and the daemon copes with what the mux tells it now. Branch
`b-daemon`, on top of `ee1b206` (main with `mux`, `iface` and `rules`).

`surfaces` (browser and command line) is built at the same time. After both comes `rehearse`, the
gate of the first install.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What they
should get is at the end.

## What was built

- **Any role with one seat for the Project can be opened by hand, when its file has the table
  `[open]`** (`maykr-api/src/api.rs`, `maykr-engine/src/seated.rs`, `maykr-daemon/roles/pm.toml`).
  Shipped are the UAC, proposed without the checks of its harness, and the PM, proposed with them. A
  refusal says why and names the roles that can be opened. Taking a seat by hand stays with the
  coordinating role.
- **A session the daemon started by itself is gone to.** Where one is at work on the seat, nothing is
  started. The token that was minted for the opening dies at once, the Slayer is brought to the
  session that runs, and the answer says that it does not stay: it ends with its report.
- **A tier is asked of the harness that starts** (`maykr-engine/src/config.rs`,
  `maykr-daemon/src/files.rs`). A role holds the table of every harness that has one. The model a role
  names counts on its own harness alone. A harness without a table takes its own default. The filter
  in the launcher that threw the model away is gone.
- **What the Slayer chose is kept beside the seat** (`Seated::choice`, in the ledger).
- **Fewer dead tabs.** An opening forgets the ended sessions of its seat once the new one runs. The
  tick keeps three ended sessions of a Project in each Arena, not eight.
- **A session that is stopped leaves nothing behind** (`maykr-daemon/src/launch.rs`). Its directory
  goes with it, here and on another host. One that ended by itself keeps it until it is forgotten. The
  sweep of the tokens has a session forgotten that is absent, so its directory goes, too.
- **A session that is gone and that the daemon did not stop is not started again for 90 seconds**
  (`maykr-engine/src/hidden.rs`, new). A person may have closed its tab in an app. Then the server
  keeps it for a minute, with its program at work, and tells nobody. When the time is over the daemon
  stops it once more, and only then it counts as over.
- **An Arena that refuses to list its sessions is not one that is away** (`tick.rs`, `waits.rs`,
  `maykr-daemon/src/refusals.rs`, new, and `daemon.rs`). Its reason is in the log at every beat and in
  `maykr waits` at once. When it has stood for a minute the Slayer gets a notice with it.
- **One Project that cannot be opened hides no other** (`api/look.rs`, and `seat_take` in `api.rs`).
  The list of the sessions names it under `problems`.
- **`daemon.toml` names the apps that are asked to show a session** (`listen.rs`,
  `adapters/maykrd/src/compose.rs`): `apps = ["laptop"]`.
- **`maykrd check` says more** (`check.rs`, `check_there.rs`): which apps are asked and which of them
  are connected, whom the Slayer can open, and which roles the daemon starts without checks. It asks
  the mux of the daemon's own host now, too.
- **The one program of a start is asked for on every host** (`adapters/maykrd/src/seats.rs`), before
  a worktree, a directory or a tab is made.

## The interface as it stands

No verb and no answer of the wire changed. Two comments in `response.rs` did.

```rust
// maykr-engine/src/seated.rs: the signature is that of `iface`, and `Runs` is answered now
pub fn open_seat(&mut self, seat: &SeatAddress, opened: Seated, choice: Choice, token: Secret,
                 now: Timestamp) -> Result<Opened, SeatError>;

// maykr-engine/src/config.rs
pub struct RoleConfig { /* as before, but */ pub tiers: Option<Tiers> }
pub struct Tiers {
    pub harness: String,                  // the one the role names
    pub models: BTreeMap<String, Models>, // by harness; one without a table is not in here
}

// maykr-engine/src/hidden.rs
pub const HIDDEN_FOR: Duration = Duration::from_secs(90);
/// Notes that the daemon ends the session, saves that, and stops it. `Ok(true)`: it went through.
pub fn stop_session((mux, ledger): (&mut impl Mux, &mut impl Ledger), state: &mut LedgerState,
                    arena: &ArenaName, id: &SummonId) -> Result<bool, LedgerError>;
/// More time is gone on the clock than has passed: taken out of the time sessions are gone.
pub fn after_a_jump_ahead(self, by: Duration) -> Self;                       // of `Engine`

// maykr-api/src/api.rs, of `Api`: a clock nobody sets, to tell such a jump
pub fn beside_a_steady_clock(self, clock: impl Fn() -> Duration + 'static) -> Self;

// maykr-engine/src/tick.rs, in `Ticked`, beside `unreachable`
pub refused: BTreeMap<ArenaName, String>,

// maykr-core/src/ledger.rs
pub struct Seated { /* as before, and */ pub choice: Option<Choice> }
pub struct LedgerState {
    // as before, and
    pub refused: BTreeMap<ArenaName, String>,
    pub ran: BTreeMap<SummonId, Option<Timestamp>>, // since when it is gone; `None`: it is there
}

// maykr-daemon/src/listen.rs, in `DaemonConfig`
pub apps: Option<Vec<String>>, // `None`: every connected app; empty: no app

// adapters/maykrd/src/compose.rs
pub fn fits_the_mux(config: &DaemonConfig) -> Result<(), String>; // asks no server

// maykr-testkit, `FakeMux`
pub fn close_in_app(&self, arena: &ArenaName, id: &SummonId);
pub fn undo_close(&self, arena: &ArenaName, id: &SummonId);
pub fn told_to_stop(&self) -> Vec<(ArenaName, SummonId)>; // every stop, in its order
pub fn refuses_lists(&self, arena: &ArenaName, why: Option<&str>);
pub fn forgets_nothing(&self, arena: &ArenaName, broken: bool);
```

A ledger of before is read as it is: what is not in it is empty. The number of its form stays 1. An
older daemon would read the new one and pass over what it does not know.

## Decided

- **Two ask, each what it knows.** The API asks the role files (`[open]`), with one function for the
  list and for the opening. The engine asks its configuration: a role that is there, with one seat for
  the Project, in its Arena. So a caller that forgets the first can still open no Sentinel.
- **`Runs` changes nothing in the ledger.** The session stays the daemon's. How it runs and when it
  ends was settled at its start.
- **A stop is written down before it is made.** The ledger holds the sessions that run (`ran`). One
  leaves it when it is listed as ended, and before the daemon stops it. What is still in it and is in
  no list was ended by nobody we know. That also holds for a daemon that was killed in between: then
  the session runs, the next look puts it back, and it is stopped again. What cannot be written down
  is not done.
- **A session that may run on is "unknown", and unknown stops, as everywhere.** Its seat gets no other
  session, by the daemon or by hand. It is no crash yet. It keeps its place under the cap, its
  worktree, its directory and its token: the agent may still report. When the person undoes the close,
  it is in the list again, and nothing has happened.
- **The time runs from the first look that misses it**, not from the close. So it is never too short,
  and a beat too long at most.
- **It is stopped only by a tick that has just missed it, too.** While an Arena does not list its
  sessions, a person may undo the close, and a stop goes by the id and needs no list. The time goes on
  meanwhile: the first list without the session is enough.
- **A terminal the Slayer took a seat in by hand is not waited for.** The daemon did not start what
  runs there and never stops it.
- **The sweep of the tokens follows the same rule**: a token of a session that may run on lives. While
  the ledger cannot be read nobody knows which those are, so only a session that has *ended* loses its
  token then.
- **A stop that went through stays one**, also when the files of the session could not be removed. The
  mux has it no more. What stays is a directory with a dead token.
- **A name in the list of `[harness] yolo` that is no harness counts for nothing** and is named by the
  check. It only takes yolo away, so it refuses no Project.
- **The check says who runs without checks as a note, not as a problem.** The Slayer decided that for
  the Sentinel on codex. As shipped, on claude, the line says `none`, and that the list of the Sentinel
  is not in force.
- **What a harness has no model for is one line now**, an inline table. `maykrd check` prints one line
  for each finding, and a table of three lines was no TOML there.

## Decided (please confirm)

1. **90 seconds, not 600.** The server in use keeps a closed terminal for a minute, and its program was
   measured to end 61 s after the close (`mux`). The rest is room. The documentation of a later version
   allows ten minutes. I did not take that: after a restart of a host every session is gone in the same
   way, and each seat there would stand empty for ten minutes. **Whoever brings a later version of the
   tool in has to look at `HIDDEN_FOR` again.** Best would be a mux that says itself how long it hides.
2. **What that costs.** After a restart of a host, or of the server of the mux, every seat with a
   session there waits 90 s. So does the Slayer who closes the tab of a session in the app and opens
   the role again at once: he is refused, with the reason and the time. `maykr seat leave` does not
   shorten it. Who ends the program first and closes the tab after that waits for nothing, once the
   daemon has looked (every two seconds). And each start writes the ledger once more.
3. **A mux of the daemon's own host that does not answer, or does not list, is `wrong`** in the check,
   which then ends with 1. That is what it says of another host. The daemon starts no server, so nothing
   would run, and only its log would say so.
4. **A label the mux does not take in `apps` stops the daemon's start**, as such a namespace does. The
   check says so of `daemon.toml`.
5. **The notice about an Arena that refuses comes after a minute** (`AWAY`, as long as another host that
   did not answer is left alone), once for all Projects, and again only when the reason changes or the
   Arena listed in between.
6. **A table of tiers with a tier missing refuses the Project, on whichever harness it stands.** A
   session that is opened there would run on another model than was asked for, and nobody would say so.
7. **A Project that cannot be opened stands in the way of `seat take` only while a seat of it is taken
   by hand.** Its ledger cannot be asked then whether that terminal is the same.

## Open

- **`maykr waits` has no row for the 90 seconds.** The log says why nothing starts, at every beat, and
  so do the answers to `seat open` and `seat take`. A row would need a place in the ledger.
- **Nobody is told how an open session runs.** The ledger holds the harness and yolo now. No answer of
  the wire has a place for them: `SeatOpenedView` and `SessionRow` would need a field. The wire is
  closed until the first install.
- **One Project that cannot be opened still ends three answers for all**, when no Project is named:
  `home` (what `maykr` alone prints), the Inbox and the history (`api.rs`, each opens every Project).
  Their answers have no field for it. For the history it is on purpose and has a test.
- **A slow refusal from another host counts as away for a while.** `away.rs` takes every call that
  fails after more than 3 s for an Arena that is lost. Then the reason comes later, or as that of an
  Arena that is away.
- **A lease is not renewed while a session may run on.** Half of it is always left when the session
  goes. So only a lease shorter than three minutes can run out in that time.
- **A tool upgrade does not count a session that may run on.** It looks at the list of the mux.
- **A host that sleeps.** A jump of the clock ahead, as after a sleep or when the time is put right, is
  taken out of the 90 seconds while the daemon runs (see "Review"). A jump while no daemon runs, or
  across its restart, is not seen: a session that was closed right before may then run on for the rest of
  its minute beside a new one.
- **A close that waits while the input box holds a draft** (critic, question 4) is not built.
- **Two daemons with one namespace on one server of the mux** stop the sessions of each other
  (`docs/build/mux.md`, "Open"). `namespace` in `daemon.toml` keeps them apart. Nothing checks it: neither
  can see that the other is a daemon.
- **Nothing here was seen in a real app.** That a tab closed in one is hidden for a minute is known from
  a stand-in that `mux` wrote. Step 7 of the eye checks in `docs/build/mux.md` is the proof.

### Hand steps on a home that was set up before

After those in `docs/build/iface.md`, "Open", between the stop of the old daemon and the start of the
new one:

1. `projects/<project>/roles/pm.toml` of each Project gets, as its last lines:

   ```toml
   [open]
   yolo = false
   ```

   Without them the PM is not opened by hand. Everything else works. `maykrd check` shows it: the line
   `opened by hand` names the roles.
2. If not every app is to follow, `daemon.toml` gets `apps = ["<label>"]` above its first table. The
   label is the one the app has at the mux. `maykrd check` prints what is asked for, and what is
   connected.
3. The server of the mux has to run before the check: the check asks it now. It names a session of the
   earlier form that is still open.
4. `maykrd check` with the new program, then the start.
5. Whenever there is time: the directories of sessions that an earlier daemon stopped lie under
   `<state>/projects/<project>/sessions/`, here, and under `<work>/<project>/sessions/` on another
   host. Nothing reads them. A person may remove those of sessions that are over.

## Where the plan and the code disagreed

- **Nine tests of the plan are there since `iface`** (`openings_ask_no_mux`,
  `a_switch_that_fails_leaves_the_opening_open_and_says_why`, `an_opening_goes_there_and_says_so` and
  six more, all in `maykr-api/tests/api/`). They stay as they are and were seen red there.
- **"`RoleConfig` gets no new field"** (design 3.5): it has none for `[open]`. But the engine has to
  know which harness the role names, or the model of one harness goes to another. That stands in
  `Tiers`, in the place of the one table.
- **"The sweep calls `mux.forget` for every session that is absent"** (design 1.5): not for one that may
  run on. `a_session_closed_in_the_app_takes_its_files_and_its_token_with_it` therefore waits first.
- **"It asks for the one harness and no longer for all"** (design 3.3) was done for another host. The
  test that held it is renamed to the name of the plan and plays both hosts.
- **`views` and `runs` in the openings are cut**, and so are the three tests about them.
- **`a_role_per_bead_is_not_opened_by_hand` and `a_role_nothing_says_how_to_run_is_not_opened_by_hand`**
  are one test since `iface`: `the_open_table_is_refused_on_a_role_that_cannot_be_opened`.
  `a_session_the_daemon_starts_by_itself_never_runs_in_yolo_whatever_the_file_says` is overtaken by the
  list for codex.
- **`of_the_shipped_roles_only_the_sentinel_runs_without_checks_by_itself_and_only_on_codex`** names a
  harness, so it stands in `adapters/maykrd/tests/check.rs`, not with the role files.
- **The names of the conversation go with the directory.** Nothing resumes one. A session that is to do
  so needs the name kept by seat.
- **Three notes of others say what is over now.** `docs/build/core.md` and `docs/port/watch.md` name eight
  ended sessions, and `core.md` says that a stopped one leaves its directory. They tell how it was when they
  were written, and were not edited.

## Tested

On `e20055a`. After it only this note changed.

| Check | Exit | What it says |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo test --workspace --locked --no-fail-fast` | **101** | 3755 passed, 2 failed: the two tests of `surfaces` named below, which hold the old rule |
| `sh scripts/rehearsal.sh` | 0 | 7 passed; the demo is ok |

- **Red first.** 72 tests are new. The logs show 46 of them red in a run while their rule was built. For the
  other 26 they show none: most of these hold what must *not* happen (a session that ended by itself is not
  waited for, a stop stays one), some are about the fake, and some were written together with their code.
  Each of the 26 was seen red with a fault. That was looked up test by test.
- **Faults.** 97 were put in, one at a time, one or more for each new rule: 38 in the engine, 14 in the API,
  25 in the daemon crate and its role files, 15 in `maykrd`, 5 in the fake mux. 90 were noticed at once. Of
  the other seven, four had no test and have one now (`015ac07`), one made its test run for ever instead of
  failing, which is mended, and two are held by the tests of the API and not by those of the engine. Now
  each of the 97 is noticed.
- **What no fault showed.** That a session is stopped for being gone although its Arena did not list its
  sessions just then was found by reading the code again, after the faults. A fault can only show that a
  test is missing for a rule that is there. It is mended in `e20055a`, with two tests that were red before.
- **By hand**, in a throwaway home with stand-ins for every tool: `maykrd init` and `maykrd check`, with an
  app that is named and one that is not connected, a mux that refuses, a harness without tiers and a label
  that is none. The lines were read as a person would. That what the check prints for missing tiers can be
  typed into the file as it stands is held by a test.
- **Not covered by any test**: a real app; and the 90 seconds as they pass. The tests of the engine set the
  clock.
- **One commit does not build its tests.** `3b003b5` was put together from single pieces, and two landed in
  the wrong functions of `adapters/maykrd/tests/far.rs`. `31390ad` right after it puts them where they
  belong. The program is the same in both. Whoever bisects skips `3b003b5`. Every commit after it was
  compiled with its tests.

### Old tests that say something else now

- **Renamed, because the rule changed.** Engine: `a_seat_is_not_opened_while_a_session_works_for_it` is
  `opening_a_seat_the_daemon_fills_starts_nothing_and_says_which_session_runs`, and
  `only_the_seat_of_the_coordinating_role_of_the_project_is_opened` is
  `only_a_seat_of_the_project_without_a_bead_is_opened`. API: the refusal names all roles that can be
  opened, not the one. Role files: the PM can be opened, too. Launcher:
  `a_model_counts_only_for_the_harness_beside_it` is `the_model_at_a_start_goes_to_whichever_harness_starts`,
  for the engine sees to it now.
- **Two tests of `surfaces` hold the old rule and are red on this branch**:
  `open::a_seat_in_use_is_not_opened_and_the_refusal_says_what_frees_it` (`maykr-cli`) and
  `opens::a_seat_in_use_is_not_opened_and_the_screen_says_what_fills_it` (`maykr-hud`). They fill the seat
  with a session of the daemon's own and expect that the opening is refused. Now the Slayer is taken to
  that session. Both crates belong to `surfaces`, so nothing was changed there. That package has written
  both anew already: in them the Slayer sits in the seat himself. This package at `e20055a` and `surfaces`
  at `43c9046`, laid over one another in an export, go together without a conflict. There every target of
  the workspace compiles, and all 371 tests of `maykr-cli` and `maykr-hud` pass. The rest of the tests and
  the rehearsal were not run on both together.
- **A session that is "gone".** Five tests of the engine let a session vanish and mean that its program
  ended (three in `tick.rs`, two in `stalls.rs`). They end it now, as a program that ends by itself is
  listed. In one of them the second save fails and not the first, for the end is saved, too.
  `a_session_that_is_certainly_absent_is_started_again_under_the_same_id` and, in the API,
  `the_token_of_an_opened_session_dies_with_its_terminal` wait for the 90 seconds.
- **One more point to die at.** `alarms.rs` and `crash.rs` count the side effects of a start: seven, not
  six. A start is saved once more, with the session that runs.
- **What a stop leaves.** `everything_of_a_session_is_made_on_its_arena_and_removed_there`
  (`adapters/maykrd/tests/far.rs`): nothing is there "for a look" any more.
- **The check.** `the_tool_of_the_mux_says_its_version_once_and_then_the_mux_is_asked` expects two questions
  to the mux of another host, the sessions and the apps: one login more. The stand-in of the mux in
  `tests/check.rs` answers now, for it is asked.

### The rehearsal

Its scenes are the same. Two of them looked at directories a stop now removes, and were changed as
little as that takes:

- `no_secret_in_any_output` counts the sessions of the second Arena by what the stand-in noted at its
  start, not by their directories.
- `second_arena_is_apart` asked whether the directory of the Sentinel lies on the second Arena and on
  no other. Scenario 10 asks that now while the Sentinel works (`the_sentinel_lives_on_the_second_arena`),
  and at the end that it is gone, for which it waits up to 30 s.

## Review

By a second pair of eyes, on `665b2b0`. Each fault has a commit of its own, with a test that was red before
the mend.

### Broken and mended

- **A session of another Project was stopped for being gone** (`3902824`, `tick.rs`), when the ledger
  named one, as a copied or damaged ledger may. In a sound one that does not happen.
  Test: `a_session_of_another_project_is_never_stopped_for_being_gone`.
- **A close that was undone between the look and the second stop cost the session** (`894dbd5`,
  `hidden.rs`). The mux is asked for that one session right before the stop now, and only "absent" lets it
  go on. Test: `a_close_that_is_undone_right_after_the_look_costs_no_session`.
- **A clock that jumped ahead ended the 90 seconds at once** (`3dcd0b5`, `maykr-api/src/steady.rs`, new).
  The seat then got a second session beside the hidden one. Every beat compares the clock with one
  that nobody sets, and a jump of a second or more is taken out of the time a session is gone.
  Test: `a_clock_that_jumps_ahead_ends_no_session_that_may_run_on`. That `maykrd` hands in the second
  clock (`compose.rs`) is held by no test.
- **The timing test of `serve.rs`** (`146887e`), `a_request_waits_for_one_slow_beat_at_most_...`, counts the
  beats between the sending and the answer and reads no clock for it. Under a load of 30 busy processes
  the old one was red in 3 of 180 runs, the new one in none of 180. With the fault it is for (a second
  beat before the queue is looked at) the new one was red in 8 of 8.

### Attacked, and it held

- **A kill at every point** while a session may run on, with the close undone and not: no second session, no
  dead seat (`a_daemon_killed_anywhere_while_a_session_may_run_on_starts_no_second_and_leaves_no_dead_seat`).
  A clock that was set back makes no seat wait longer.
- **The sweep of the tokens** saves the ledger it loaded at its start. Nothing else can write in between: one
  thread owns every ledger, one daemon owns a home, and the sweep itself calls only the mux and the
  tokens there. By reading, not by a test.
- **A program that is missing on the daemon's own host** uses up a start, as the tab that failed did before.
  Three tries, one notice, nothing made
  (`a_summon_whose_harness_is_not_there_is_tried_three_times_and_told_once`).
- **Opening by hand**: twice, against the daemon's own start, refused half way, a role without `[open]`, a
  harness that may not run. The choice is only recorded and reaches no later start of the daemon's. No
  fault found; the tests were there.
- **The directory of a stopped session.** Its path is always one name below `sessions`, made from an id that
  was parsed. A link inside it, and now a link in its own place, is removed and not followed, here and
  there (`a_link_in_the_place_of_the_directory_...`, two tests).
- **Homes the stricter check stops.** The check is no part of the start: a daemon that ran goes on running.
  `maykrd check` now ends with 1 where the mux server of the daemon's own host does not run at that
  moment, where it refuses its list (a stray terminal with the label of the namespace), and where a
  session of the earlier form is open. A bad label in `apps` stops the start, but no older daemon took
  that key, so no home has one. A half table of tiers in `harness/claude.toml` beside a role that
  names another harness refuses the Project.

### Open, for the owner

- **90 seconds or another number**: "Decided (please confirm)", 1 and 2.
- **The notice about a missing program does not name it.** It says that a session "was started 3 times" and
  that none fetched the brief. The reason is in the log alone.
- **Another mux for a role on the same host while its session runs.** The new one lists nothing, so after 90
  seconds the daemon stops the session there, where it is not, and removes the directory of the one that
  works on in the old mux. A second session starts beside it, as it did before this package, only at
  once. Found by reading. Until it is decided: stop the sessions of a role before its Arena is changed.
- **A clock that jumps while no daemon runs** is not seen (above, "Open").
- **A clock set back right after a report** keeps the seat for as long as it was set back: the grace after a
  report goes by the clock. That was so before this package.

### Checks of the review

On `0bba801`, tree `f3650015`, with `main` at `03c7e42` merged in. After it only this section was written.

| Check | Exit | What it says |
|---|---|---|
| `sh scripts/check.sh` | **101** | format and lints pass; it stops at the first red test, that of `maykr-cli` |
| its tests again with `--no-fail-fast` | **101** | 3272 passed, 2 failed, 648 left for the full check |
| `sh scripts/check.sh --full` | **101** | 3920 passed, 2 failed |
| the six script steps a red test keeps it from, one by one | 0 | |
| `sh scripts/rehearsal.sh` | 0 | 7 passed; the demo is ok. With the worktrees of plain git: no worktree tool was named |

The two red ones are those of `surfaces` named under "Tested", each time and no other. Because of them no
run of `check.sh` ended with 0 here: that is still to be seen once both packages are together.

## Outside the file list

- `maykr-engine/src/hidden.rs` (new): the rule has one place. `session.rs`, `hold.rs`, `worktrees.rs`:
  they ask whether a session runs, and the first two stop one. `waits.rs`: the reason of an Arena that
  refuses. `lib.rs`: what is exported.
- `maykr-core/src/ledger.rs` and `maykr-daemon/src/ledger_file.rs`: the three new things. With them
  `maykr-testkit/src/ledger_contract.rs` and `maykr-daemon/tests/ledger.rs`.
- `maykr-daemon/src/{daemon,refusals,lib}.rs` and `tests/daemon.rs`: the notice and the line of the log.
- `maykr-daemon/src/listen.rs`, `tests/settings.rs`, `adapters/maykrd/src/compose.rs`: the key `apps`,
  which `docs/build/mux.md` gives to this package.
- `adapters/maykrd/src/check_there.rs`: the mux of every host is looked at by one function.
- `maykr-testkit/src/fake_mux.rs` and `tests/fake_mux.rs`: a mux that hides a session, one that refuses
  its list, and one that forgets nothing.
- `maykr-api/src/response.rs`: two comments that had become wrong. No shape changed.
- `adapters/maykrd/tests/{rehearsal.rs,stage/mod.rs}`: see "The rehearsal".
- Not touched though it was on the list: `rest.rs`, `init.rs`, `fake_projects.rs`, `standin.rs`.

## Wording for PLAN.md

Some entries say something else now. The lines are those of `ee1b206`.

- Line 1035, on ended sessions: "The tick keeps the newest 3 (8 until package `daemon`)". And in 1038:
  "3, and a constant".
- Line 1059, on a program that does not exist: "Closed by package `daemon`: such a start is refused
  before anything is made, on every host."
- Line 2195, on the files on an Arena: "the files go when the session is stopped, and those of one that
  ended by itself when the mux forgets it, on the daemon's own host, too (package `daemon`)".
- Line 3340, on what is listed as ended: "the newest 3".
- Four open points are closed: 3350 and 3352 (the directory of a stopped session), 3403 (a tab that a person
  closes) and 3428 (the coordinating role alone is opened), its first sentence.

And the entry of the package, under step 16:

      Done, package `daemon`: the daemon uses the tabs and the opener. Notes: `docs/build/daemon.md`.
      Decided: every role with one seat for the Project whose file has `[open]` can be opened by hand.
      Shipped are `uac`, proposed with yolo, and `pm`, proposed without. A seat is taken by hand for the
      coordinating role alone.
      Decided: where a session the daemon started by itself is at work on the seat, the opening starts
      none and goes there. It stays the daemon's and ends with its report.
      Decided: a tier is what the harness that starts says it is. The model a role names counts on its own
      harness alone. The ledger holds what the Slayer chose for an open session.
      Decided: a stop removes the directory of the session, on every host. One that ended by itself keeps
      it until it is forgotten; three such are kept in each Arena. This overtakes what `core` and `mux` say
      of the directories, and the number 8 in steps 8 and 16.
      Decided (please confirm): a session that is gone without a stop of the daemon's may run on. Its seat
      gets no other for 90 seconds (`HIDDEN_FOR`), counted from the first look that missed it. Then it is
      stopped once more and is over. The ledger holds which sessions run, and a stop is written there
      before it is made. This overtakes "a session that ended without a receipt counts like one that is
      certainly absent" in step 6 for a session that is absent, and closes the open point of `mux`.
      Decided: an Arena that was reached and does not list its sessions is not away. Its reason is in the
      log and in `maykr waits` at once, and in the Inbox after a minute.
      Decided: which apps are asked to show a session is the line `apps` in `daemon.toml`. `maykrd check`
      prints it with the apps that are connected.
      Decided (please confirm): the check asks the mux of the daemon's own host. That it does not answer or
      does not list is a problem.
      Decided: every host is asked for the one program of a start before anything is made for it.
      Needs a hand on a home set up before: `roles/pm.toml` of each Project gets `[open]` with
      `yolo = false` as its last table.
      Open: no answer says how an open session runs, though the ledger holds it.

## Wording for MANIFEST.md

- "Summoning", step 4, for "Certainly absent: start again": "Certainly over: start again. Gone without a
  stop of the daemon's: an app may keep it for a while, so wait, stop it once more, then start again."
- Row "Mux" of the contracts: nothing.

## For the packages that come next

`surfaces`
- The openings hold `pm` now, and any role with `[open]`. The coordinating role comes first.
- `started` is missing when a session was open already. The choice of the opener counted for nothing
  then. `stays: false`: it is one of the daemon's own and ends with its report. Say so.
- `sessions` fills `problems` now, when no Project is named. Each has the key and the reason.
- Three new refusals to print whole: a role that cannot be opened (`no_seat`; it names those that can), a
  seat whose session may run on (`unavailable`; it says for how long), and a program that is not there
  (`unavailable`; it says where it was looked for).
- `unknown` in the answer `waits` also names an Arena that refused to list. The hint "An Arena under
  `unknown` could not be asked" (`maykr-cli/src/render.rs`) should say "did not say which sessions it
  has". The reason is in the rows: "it lists no Sessions: ...".
- The screen's words for a role that "the daemon does not open yet"
  (`a_role_the_daemon_does_not_open_yet_is_refused_in_its_words`) are those of a daemon of before. This one
  says for a Sentinel: "the role sentinel of the project maykr has one seat per bead, and only a role with
  one seat for the Project is opened by hand. These are opened by hand there: pm, uac."

`rehearse`
- The stage has no app, and the mux closes a tab at once when the client that closed it leaves. To play a
  tab that a person closes, the client has to stay connected while the daemon looks. The seat then
  waits 90 s.
- `second_arena_is_apart` counts no directories any more (F4 of the critic, done here). `tokens_on_triton`
  in `an_arena_that_stops_answering_in_the_middle_holds_up_nobody` still counts token files: it is true,
  but it proves less, for a stopped session leaves none. The rule is held at every point a daemon can
  die by `maykr-daemon/tests/far.rs`.
- A refusing Arena is easy to play: a terminal with the label `<namespace>@x`. The log and `maykr waits`
  say why at once, the Inbox after a minute.
- `maykrd check` on the stage asks its private servers now.

`guard2`
- **What stops a start in `prepare` or in `Seats::place` is `MuxError::Failed`, and the engine has counted
  the start by then.** After `max_starts` of them the summon lies in the Inbox. Only for `Unreachable` the
  count is taken back (`engine.rs`, `fire`). This now also goes for a program that is missing on the
  daemon's own host. A guard that does not answer must not end like that.
- `Ask::yolo` is still the one word on whether the checks are off. `Seated::choice` is a record for later
  and decides nothing.
- What a guard writes into the directory of a session goes with the stop. What must outlive it belongs
  elsewhere.

`room`
- `rest::known` is still the one list of adapters. The tests in `adapters/maykrd/tests/far.rs` build a
  launcher over two harnesses (`with_two_harnesses`): the seats, the launcher, the role files and the
  engine do their part. `Shared::seats` and `Shared::launching` still name one.
- `Seats::place` keeps the one harness of the start out of all that are named for the Arena. Nothing
  changes there for a second.
- A half table of tiers in `harness/<name>.toml` refuses every Project now, for any harness that is known,
  as an unreadable file there does. With three harnesses that is a decision.
- The line "without checks by itself" of the check goes by `known`. As shipped it ends with "codex is no
  harness this maykrd has: there it counts for nothing". That part goes by itself once codex is known.

`far`, or whoever brings a new version of the mux tool in
- `HIDDEN_FOR` stands on what version 1.0.1 of the tool does. The contract test of the adapter that pins the
  minute is `a_terminal_closed_for_undoing_is_hidden_from_every_look_while_its_program_runs_on`.
