# Build: mux

The adapter for the real mux tool moves from "one session of the tool per agent" to "one session
per Project, one tab per agent", and shows a session to a person for real (`switch_to`). Branch
`b-mux`, on top of `0ed3170`, which holds package `core`. The code stands at `fbe8dda`, and this
note is the commit after it.

`core` came before and landed the facade and its contract. `iface` (verbs and shapes) was built at
the same time on other crates. `daemon`, `surfaces` and `rehearse` come after.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What they
should get is at the end.

## What was built

- **Where a session lives** (`adapters/mux-rex/src/mux.lua`, `lib.rs`, `label.rs`). Only the
  label of the terminal is read back. The other two are for people, who may rename them.

  ```text
  session of the tool   the Project             widget
  window (tab)          the seat, for people    sentinel wd-12
  terminal (pane)       the session of maykr    maykr@d4c8f3a1/1042:r4:sentinel@widget/wd-12 wd-12
  ```

- **The mark of the server.** A server that is started again brings every terminal back under its
  label, with a shell in place of the program. So the label carries eight hex digits of a sum over
  the whole id of the instance that started it (F10). The script works it out, because only the
  server knows its instance. `maykr_mux_rex::mark` is the same sum in Rust, and a test on a real
  server compares the two. A terminal with another mark has ended and left no code.
- **One look before every verb.** `server.status`, `session.attach_all`, then `session.list_blocks`
  of every session of the server, not only the Project's: a person may move a tab. A terminal of
  this instance is asked for its `process`. A block that is no terminal is never a session,
  whatever its label. A terminal that is in no window is one all the same.
- **Start.** The session of the Project is the one whose label is the Project key sign for sign.
  Of several, the one that holds a terminal of this namespace, else the first the server lists.
  None: `session.create` with the tab in it. Else `session.new_window` with `focus = false`. Tab
  and terminal are made in one request, with the title. What an earlier session left under the id
  is closed after that, so a start that fails has taken nothing away.
- **Stop and forget** close a terminal the adapter made, by its block id, and nothing else. **The
  script never destroys a session of the tool and never closes a window.** A test over the text of
  the script holds that, and the list of requests it may make at all.
- **The hard cut** (F10, design 2.9). A terminal whose label begins with the namespace and a blank
  is a session of the earlier form. It stops every verb that looks, whatever instance wrote it. The
  refusal names the terminal and its session: "a session of an earlier maykr is still open, close
  it: ...". Nothing reads the old form.
- **Show a session** (A2, `src/apps.rs`, `Mux::switch_to` in `lib.rs`). Which apps go is a setting
  of the mux (`RexMux::with_apps`). The choice (`apps::choose`) and what is said of the outcome
  (`apps::answer`) are two functions without a server, with 17 unit tests. The script asks whom it
  is told to ask. A switch is two runs of the tool with the choice between them, inside 1.5
  seconds.
- **Who looks** (`src/told.rs`, a commit of its own, F9). An app among the clients of a session:
  nobody can tell. Scripts alone: nobody looks, and the tool says so.
- **Following is gone** (F6): `follow.rs`, the verb `labels` and their types. `Terminals::find`
  asks the verb `reach` to tell an Arena that is away from a terminal that is gone.
- **The check of a new version of the tool** (`src/provision.rs`) has a sixth case: two agents of
  one Project share a session and have a tab each, and stopping one leaves the other. After a stop
  it asks for "absent" and an empty list, as `core` left open.
- **A bench on a server that is someone else's** (`tests/support/mod.rs`, F4) keeps its tabs out of
  a person's session and asks none of their apps. See "Decided (please confirm)".
- **The paid test** (`adapters/harness-claude/tests/real.rs`, F4) reads the screen through
  `Mux::screen`. Its own script that read the old labels is gone.

## The verbs of the script

One verb is one run of the tool with `mux.lua`. Its arguments go in on standard input.

| Verb | Looks | Asks the server for | Answers |
| --- | --- | --- | --- |
| `survey` | yes | nothing more | `sessions`: label, tail, session, block, window, state, exit code; `strays` |
| `start` | yes | `session.create` or `session.new_window`, then `block.close` of what was left | `started` |
| `send` | yes | the screen when `seen` is given, then paste and Enter | `sent`, `changed` |
| `stop` | yes | `block.close` of every terminal that runs under the id | `stopped` |
| `forget` | yes | `block.close` of every terminal under the id, unless one runs | `forgotten` |
| `view` | yes | status, clients of the session, screen | `sessions`, `look` |
| `apps` | with an id | `client.list` | `terminal`: session and window; `clients`: id, kind, label, name, state |
| `show` | no | `client.perform` with `session.select`, once per client it is given | `asked`: client, went, error |
| `reach` | no | `server.status` | `instance` |
| `find`, `look`, `type` | no | as before: a terminal a person opened, by its full name | as before |

A state is `running`, `exited` or `lost` (a terminal of an earlier instance). `apps` gives the
terminal that runs, else the one that ended by itself, else what a restart left.

The script may ask the server for these and no other: `block.close`, `block.event`, `block.method`,
`client.list`, `client.perform`, `server.status`, `session.attach`, `session.attach_all`,
`session.create`, `session.list_blocks`, `session.list_clients`, `session.new_window`,
`target.resolve`. The words `destroy`, `close_window` and `kill` do not stand in it, not in a
comment either. The test is a tripwire over the text: a request whose name is put together as the
script runs would pass it. What a stop leaves is held by tests on a real server.

## The interface as it stands

```rust
// maykr-mux-rex
pub const SWITCH_WITHIN: Duration = Duration::from_millis(1500);
pub fn mark(instance: &str) -> String; // eight hex digits
pub enum ConfigError { /* .. */ BadApp(String) }
impl RexMux {
    // Nothing set: every connected app. Labels: those apps and no other. No label: none.
    pub fn with_apps<S: AsRef<str>>(self, labels: &[S]) -> Result<Self, ConfigError>;
    // For `maykrd check`: asks who is connected, looks for no session.
    pub fn apps(&self, arena: &ArenaName) -> Result<Apps, MuxError>;
}
pub struct Apps {
    pub named: Option<Vec<String>>, // None: nothing is set
    pub asked: Vec<String>,         // whom a switch would ask now
    pub missing: Vec<String>,       // named and not connected
    pub others: Vec<String>,        // connected and left out
}
impl Apps {
    pub fn lines(&self) -> Vec<String>;
}
pub const SMOKE_CASES: &[&str]; // six
```

What `Apps::lines` gives:

```text
a session is shown in every connected app: none is connected
a session is shown in every connected app: desk, laptop
a session is shown in no app: the setting names none
a session is shown in the apps named: laptop (connected), tablet (not connected)
connected and not asked: desk
```

What a switch answers. Several reasons are joined with "; ".

```text
Yes { apps }                                  the server did not fail the request to these apps
No  no app is connected to the mux of <arena>              nothing is set and no app is there
No  no app is asked: the setting of this mux names none    an empty list is set
No  the app <label> is not connected to the mux of <arena> named and not there
No  the apps <label>, <label> and <label> are not connected to the mux of <arena>
No  the app <name> did not answer in time                  it may still go
No  the app <name> refused: <its words>
No  the app <name> cannot do it: <the server's words>
No  the app <name> cannot be asked now: <the server's words>
No  the app <name> is no longer connected
No  the app <name> failed: <the server's words>
No  the arena <arena> has no session <id>
No  the terminal of <id> is in no window
No  the mux of <arena> did not say in time where <id> is: ...        the look was cut off
No  the mux of <arena> took so long to say where <id> is that no time was left to ask an app
No  asked <names>, and no answer came in time: ...                   it may still go
Err(Unreachable)                              the Arena cannot be reached
Err(Failed)                                   the look failed: a session of an earlier maykr is
                                              still open, the server refused, the answer cannot
                                              be read
```

## Decided

- The mark is a sum over the whole id of the instance, not its last eight signs (F10). The three
  numbers of the sum stand in `mux.lua` and in `label.rs`.
- The guard is F10's rule: any terminal whose label begins with the namespace and one blank.
  `reach` and the verbs for a terminal a person opened do not look, so the guard does not stop
  them.
- Only a terminal can be a session or trip the guard. A view of files that a person labels like a
  session is theirs.
- A new tab never takes the place in front. In a session without any window it becomes the active
  one: there is nothing to steal.
- A stop closes what runs under the id. What ended by itself stays as the record of how it ended,
  as `core` decided. A forget takes everything under the id unless one runs.
- A session of the tool whose last tab went stays, empty, also one the adapter made. The next
  start uses it. A person closes it in the app if it bothers them.
- Two muxes with different namespaces and one Project share its session of the tool. Each sees
  and stops only its own.
- A switch that was cut off is `Ok(No)`. An Arena that cannot be reached is `Err(Unreachable)`. A
  look that failed is `Err(Failed)`: nobody is taken to a session while one may run unseen beside
  it.
- `from` is not used. A2 took the look at the owner of a terminal out of the choice.
- No Arena is followed. The facade's default says so, and the contract allows it.
- No idempotency key (design 2.3).

## Decided (please confirm)

1. **A label of the setting** is compared sign for sign, upper and lower case counted, after the
   blanks at its ends are taken off, as the server takes them off. It names every app that carries
   it: labels are not unique. An empty one, one with a control character and one over 64 bytes are
   refused when the mux is set up (`ConfigError::BadApp`): no app can carry them. The limit and the
   trimming were seen on a private server.
2. **An empty list is not "nothing set".** Nothing set: every connected app. An empty list: no app
   is ever asked.
3. **An app without a label cannot be named.** An answer calls it by its program and the last
   eight signs of its id.
4. **One list for all Arenas.** The mux has one setting. An app that is connected to the servers
   of two Arenas must carry the same label on both.
5. **An app went when the server did not fail the request.** What comes back with it does not
   count: the documentation says an action without output answers with nothing. Before, the script
   asked for a table that names who performed it, a shape seen only with a stand-in.
6. **`Yes` does not say that a named app was missing.** The shape has no room. `maykrd check` says
   it. `No` names every app that is missing.
7. **The times.** A switch has 1.5 seconds for both runs of the tool. Of what the first run
   leaves, 300 ms are kept back for the second run itself: its start, its connection, its answer.
   With less than 100 ms left after that, no app is asked. The apps are asked one after the other
   and share the rest equally: after a first run of 100 ms, one app has 1.1 seconds. How long a
   real app takes was never seen.
8. **What is shown.** The terminal that runs, else the one that ended by itself, else what a
   restart of the server left under the id.
9. **An app whose connection dropped** counts as not connected. The server keeps it listed as
   `lost` for up to 60 seconds.
10. **The guard also stops for a person's terminal.** One that a person labels `maykr notes` stops
    the mux of the namespace `maykr` until it is renamed. The refusal names it. The same holds for
    a label in today's form that nobody can read, `maykr@notes`: it stops `list`, as before.
11. **A terminal in no window is the session.** The tool lets a client take a terminal out of its
    window and keep it. The look finds it, no second one is started, and a switch says that it is
    in no window.
12. **The check of a new version** is stricter after a stop and has one more case. It does not
    cover the switch: no app is connected to its server.
13. **A bench on a server it does not own.** Only the run with `MAYKR_TEST_REX_SSH` meets one. The
    bench makes an empty session of the tool labelled with its own namespace and keeps its id. Its
    starts are sent there: the word `project` is changed where the adapter hands its arguments to
    the Arena, because the cases of the contract name the Project `maykr`. The label of the
    terminal stays as the adapter wrote it. The mux of that bench is set to ask no app, and a
    request to ask one fails the test before it is sent. At its end the bench takes its session
    away by id (`session.destroy`), and only when no block and no window is in it. Between that
    look and the taking away lie milliseconds in which a person could put a tab there. The script
    of the adapter destroys nothing. The tests do, in three places, and each time a session the
    test made itself: this one, `take_away` for a session a test made by hand, and the bench of
    `tests/terminals.rs`, which was there before, goes by the beginning of a label and runs on a
    private server only.
14. **The description in `adapters/mux-rex/Cargo.toml`** said "one session of the tool per session".
    It is outside the file list, and a commit of its own (`cec9c22`).
15. **Stand-ins for apps.** Nothing but an app connects as one. `tests/fixtures/labelled-as-apps`
    is a program in front of the tool that changes one word of one answer for the script of the
    adapter: a client that carries a label is listed as an app. So six tests see a whole switch
    through the adapter on a server of their own, with scripts in the place of apps. Who is
    connected, what each is asked and what comes back are the server's.

## Open

- **What an app does when it is asked.** No app was ever asked `session.select` by this adapter.
  Until eyes saw it, `Yes` means that the server did not fail the request. See "What only eyes can
  prove".
- **A session of the tool that a person closes in the app can be hidden for ten minutes.** The
  documentation says so (`session.destroy` with `undoable_for_secs`): its programs run on, and to
  every client it is destroyed. No look can see it. With one session per Project that is every
  agent of the Project at once. The mux says "absent" for all of them, and a daemon that starts
  them again has two agents per seat in one worktree until the hidden ones are closed. Should the
  person undo the close, both stay, and every verb means the first that runs. The same may hold
  for a single tab a person closes (`block.close` with `undoable_for_secs`): whether the server
  lists a terminal it holds so is not documented. A script could not make either happen: with
  that word from a script, a terminal and a session were gone at once, and nothing was left to
  undo. So no test holds what the adapter sees then. For `daemon`: a session that ran and is
  absent without a stop of the daemon's may be one of these.
- **64 tabs in a Project.** The server takes 64 windows in a session and 64 sessions, unless it is
  started with other limits. A tab is an agent that runs, the record of one that ended by itself,
  or a person's. A start into a full session fails with the server's words. A record makes room
  only when it is forgotten: the start under its id makes the new tab first.
- **Two starts at the same moment for a Project that has no session yet** make two sessions with
  its name. One daemon does one job at a time, so only two muxes with different namespaces can do
  that. Each then keeps to the one that holds its terminals.
- **Typing is still two requests**, paste and Enter. The tool has one request that does both
  (`input`). Not changed here.
- **Tests that measure time on a real server.** On a host with much to do, one run of the tool
  can take a second, and a switch then says "not in time". The tests ask again, up to twenty
  times. The contract takes the quicker of two answers.

## Tested

All of it on a host with the mux tool (1.0.1), without `MAYKR_TEST_REX=skip`, on the tree of
`fbe8dda`. Every server was one the test started itself.

| Check | Exit code |
| --- | --- |
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 |
| `sh scripts/check-backend-names.sh` | 0 |
| `cargo test --locked -p maykr-mux-rex` | 0 |
| `cargo test --locked -p maykr-harness-claude --test real --no-run` | 0 |
| `cargo test --workspace --locked --no-fail-fast` | 0, 3500 tests |
| `sh scripts/rehearsal.sh` | 0, seven tests and the demo |

The tests of `adapters/mux-rex`, by file. "Ran" leaves out those that return at once.

| File | Passed | Ran |
| --- | --- | --- |
| unit tests in `src` | 92 | 92 |
| `tests/contract.rs` | 84 | 84: the 34 cases of the contract and 50 of the adapter's own |
| `tests/switch.rs` | 19 | 19 |
| `tests/there.rs` | 42 | 42: the contract through the way to another host, which this host plays |
| `tests/terminals.rs` | 13 | 13 |
| `tests/provision.rs` | 8 | 8 |
| `tests/token.rs` | 1 | 1 |
| `tests/two_hosts.rs` | 71 | 3: the other 68 are the contract on a second host, and say "was not run" without `MAYKR_TEST_REX_SSH` |

`adapters/harness-claude/tests/real.rs` has two tests. One ran. The one that starts a real session
returned at once, so the new reading of its screen was compiled and never run.

- **Seen red before their code:** the tests of the tabs, the mark, the session of a Project and
  the guard in `contract.rs`; the choice and the answer in `apps.rs`; the verbs `apps` and `show`
  in `switch.rs`; who looks in `told.rs`; the sixth case of the check; the two tests of the bench;
  what counts as "went"; the labels of a setting.
- **Written after their code,** and seen red only with a fault: the tests of the switch in
  `lib.rs` that put the two runs together, the test of a call with a time of its own in `tool.rs`,
  the six tests of a whole switch in `switch.rs`, and four in `contract.rs`:
  `what_is_no_terminal_is_none_of_ours_whatever_its_label`,
  `a_start_that_fails_leaves_the_record_of_how_the_one_before_ended`,
  `an_agent_whose_terminal_was_taken_out_of_its_window_is_still_the_session` and
  `a_script_that_is_attached_to_the_session_of_rex_is_nobody_who_looks`. The test over the text
  of the script, `the_script_never_destroys_a_session` in `lib.rs`, came after the new script and
  was red against the old one.
- **A pin of the tool, not of the adapter:**
  `the_tab_keeps_its_name_when_the_program_in_it_sets_a_title`. No fault of the adapter's makes it
  red by itself.
- **Faults.** At the end 84 faults were put into the head, one at a time, each at a rule that is
  new: 39 in the script, 19 in the choice and the answer, 11 in the switch and the list in
  `lib.rs`, 4 in who looks, 3 in the label, 2 in the time of a call, 2 in the check of a new
  version, 4 in the bench. Four of them ran twice, against other tests, which makes 88 runs. All
  88 were noticed: the crate built, and a test went red. A fault ran against the tests of its
  rule, not against the whole crate.
- Three faults were noticed by the test over the text of the script alone: a stop that destroys
  the session, a stop that closes the window, and another action than `session.select`. Each ran
  again with the tests on a real server alone, and was noticed there too: the first two by what a
  stop leaves (two of the four that ran twice), the third by seven tests of the switch, in a run
  after the 88.
- **Six faults hang on one test each.** With that test left out and every other test of the
  crate run, the fault passed. The tests: `what_is_no_terminal_is_none_of_ours_whatever_its_label`
  (two faults), `a_start_that_fails_leaves_the_record_of_how_the_one_before_ended`,
  `a_script_that_is_attached_to_the_session_of_rex_is_nobody_who_looks`,
  `an_agent_whose_terminal_was_taken_out_of_its_window_is_still_the_session`, and in the check of
  a new version `two_agents_share_a_session_when_they_are_in_one_and_have_a_window_each`.

## What only eyes can prove

No app is connected to a private server of the tests, and the default server was never asked. So
these lines rest on the tool's documentation and on the earlier probe alone. The line numbers are
those of the head of the branch.

| Line | Rests on | Seen instead |
| --- | --- | --- |
| `mux.lua:421-426`, verb `show`: `action = "session.select"` with `session_id` and `window_id` | the app's list of actions ("Go to Session") | a stand-in script was sent exactly that |
| `mux.lua:432`, verb `show`: no error means the app went | `client.reply`: an action without output answers with nothing | nothing, `true` and a table all count; a refusal, a time-out and a client that left do not |
| `apps.rs:26`, `APP`, and `mux.lua:404-405`: an app says it is of the kind `app` and carries a label | the probe (section 10), `client.list` | a script that carries a label, taken for an app by the fixture |
| `apps.rs:32`, `LOST`, and `apps.rs:256`, `refusal` for `client_unavailable` | `client.list`, `client.perform` | a script whose connection dropped |
| `apps.rs:255`, `refusal` for `not_supported` | `client.perform` | nothing: a script lists no actions |
| `mux.lua:500`, `focus = false` | `session.new_window` | the active window of the session stayed; what an app shows was not seen |
| `mux.lua:104`, `session.attach_all` in every look | the probe | nothing an app shows of it |
| `mux.lua:491` and `:499`, the title of a tab | nothing | the label of the window stays when a program sets a title, and the terminal then has a title of its own (`the_tab_keeps_its_name_when_the_program_in_it_sets_a_title`) |
| the look, for a tab or a session closed in the app | `undoable_for_secs` | a terminal taken out of its window is still found; closed or destroyed with that word from a script, both were gone at once |

The script of eye checks. Two apps are open: the one on the host of the daemon, labelled `desk`
here, and the one the Slayer works at, `laptop`. `daemon.toml` names `laptop`. A Project has a UAC
that runs.

1. **Who is connected.** `maykrd check` says "a session is shown in the apps named: laptop
   (connected)" and "connected and not asked: desk". If it says "not connected" while the app is
   open, the app does not carry the label, or does not say it is an `app`.
2. **The jump** (E2, E5). With another tab in front, ask for the UAC's session. Pass: `laptop`
   shows its tab, the next keys land in it, `desk` does not move, and the answer names `laptop`.
   - The answer is yes and the app did not move: the action does something else. Stop: design 1.3
     needs another action.
   - "cannot do it": the app does not offer the action to other clients.
   - "failed: ... (bad_request)": the arguments do not fit. `rex client inspect` of the app shows
     what the action takes.
   - "did not answer in time" and the app went: it takes longer than its share. Measure it, then
     `SWITCH_WITHIN` and what is kept back are the two numbers to change.
   - `desk` moved too: the action is not for one app alone.
3. **Another session of the tool.** The same while `laptop` shows a session of another Project. It
   has to change the session and the tab.
4. **The title** (E3). The tab of a harness that runs still says `uac`. If it shows what the
   program set, the harness has to be given the short name as its title.
5. **Starts and stops beside a person** (E4). Agents start and stop in a session the Slayer looks
   at, in another tab, and the first agent of another Project starts, which makes a session of
   the tool: what he looks at does not change. Then the agent whose tab he looks at is stopped: he
   sees where his keys go (F8).
6. **The look.** While the daemon runs, the app shows nothing new: no client in its lists, no
   session that comes to the front, no terminal that changes its size.
7. **A tab closed in the app.** Close the tab of an agent with the key of the app, and ask for the
   list of sessions within ten minutes. Listed as running: good, and a switch says that it is in
   no window. Absent while its program runs on: see "Open". Then the same with the whole session of
   the Project.
8. **An app that drops off.** Close the lid of the laptop. Within a minute `maykrd check` says
   "laptop (not connected)", and a switch says the same.
9. **A second Arena** (E6), when there is one. Ask for a session on it. With `laptop` connected
   to the server of that host under the same label, it goes there. Without, the answer is "the app
   laptop is not connected to the mux of" that Arena.
10. **The long label of the pane** (E7): is it shown, and does it disturb.

## Deviations

From the brief:

- `the_mark_of_the_server_differs_after_its_restart` was not the first test of all. The first
  commit takes the following out, with the test of F6. The unit test of the sum came before the
  one on a server.
- `the_script_never_destroys_a_session` was written after the new script. It was seen red against
  the old one.
- Tests that came after their code are named under "Tested". Each was seen red with a fault.
- The change in `real.rs` was compiled and not run: its test starts a paid session.
- The five tests the critic names for the choice of the app follow his rule, which A2 replaced.
  Their place is taken by:

  | The critic's name | Here |
  | --- | --- |
  | `the_owner_of_the_callers_terminal_is_asked_alone` | `named_apps_go_and_no_other` |
  | `the_only_app_is_asked_when_no_owner_is_known` | `without_a_setting_every_connected_app_is_asked` |
  | `several_apps_and_no_owner_follow_the_setting` | `several_apps_follow_the_setting_in_its_order` |
  | `an_app_that_dropped_off_is_not_asked` | the same |
  | `an_owner_that_is_no_app_does_not_count` | `a_client_that_is_no_app_does_not_count_even_when_named` |

- `a_title_longer_than_the_tool_takes_is_cut_and_the_start_goes_on` is a unit test of the title.
  Through a start the cut cannot be reached: the label of the terminal holds the seat and is
  longer than the title, and a label that is too long refuses the start first.
- The labels of apps in the tests are `desk`, `laptop`, `tablet` and `phone`. The probe names the
  two real apps by the hosts they run on.

From the design:

- The switch is two runs of the tool, not one verb with `within_ms` (2.5). A2 asks for the choice
  as one function in Rust, so it sits between the look and the asking.
- `from` and the owner of a terminal are not used (2.5 step 3, A2).
- The guard is wider than "exactly `<namespace> <full instance id>`" (2.2 step 7, F10).
- There is no verb `views` (2.4): the critic cut it, and the facade has none.

## Outside the plan's file list

- `adapters/mux-rex/Cargo.toml`: one line, the description. Commit `cec9c22`, to be dropped alone
  if it is not wanted.

## For `daemon`, `surfaces`, `rehearse`, and the merge with `iface`

`daemon`:

- The setting has to reach the mux. `adapters/maykrd/src/compose.rs`, `mux()`, has the place: where
  it hands on the namespace, it hands on the labels with `.with_apps(..)`. The key in `daemon.toml`
  and its reading (`maykr-daemon/src/listen.rs`) are yours. A key that is not there must stay
  "nothing set", and an empty list "no app".
- `maykrd check` prints `mux.apps(&arena)?.lines()` for every Arena that has a mux. It looks for
  no session, so the guard does not stop it.
- A switch never fails because an app is slow. It answers within `SWITCH_WITHIN`, also when the
  server hangs: then it says no, and the next verb with the usual patience finds the Arena away.
- With an app open, a view says that nobody can tell who looks. The watch over silent sessions
  rests only on a "yes", so it runs for the first time on the day of the hard cut (F9). The test
  in the engine is yours. The change is commit `77eea77` and can be taken back alone.
- A stopped session leaves no tab. The session of the tool stays, also empty.
- After the hard cut, a session of the earlier form that is still open fails every verb of its
  namespace with a reason that names it. Nothing is started, typed or stopped until it is closed.
- See "Open" for a session that a person closed in the app, and for a full session.

`surfaces`:

- The reasons of a `No` are sentences without a full stop, written to be printed after "not
  shown:". Several are joined with "; ".
- The names in a `Yes` are the labels of the apps. Print them: a jump of the wrong app is then
  seen at once.
- After "did not answer in time" the app may still go.

`rehearse`:

- No app is connected on the stage. A switch says "no app is connected to the mux of <arena>".
- What reads the server of the stage has to count terminals by their label
  (`<namespace>@<mark>/<summon id> <bead>`), not sessions of the tool: a Project has one, and it
  stays when its last agent is stopped.
- The install note has to say how the hard cut is made: every session of the earlier maykr is
  closed before the new daemon starts. The guard names what was left.
- To set once in the app (critic 4.5): "Let agents name sessions" off, and closing the last tab
  keeps the session.

The merge with `iface`: it changes the literals of `Run` and of the role setup in tests, among
them `shown()` in `adapters/mux-rex/tests/contract.rs` and `tests/token.rs`. This branch left
those lines as they were.

## Wording for PLAN.md

The plan keeps what a step said and names what overtakes it, as the entry of `core` does. So one
entry, under the step that holds the tabs, after the one of `core`:

      Done, package `mux`: the rex adapter keeps the sessions of a Project as the tabs of one rex
      session, and shows a session to the human. Notes: `docs/build/mux.md`.
      Decided: a session of maykr's is one terminal, in a window of its own, its tab, in the rex
      session that carries the name of its Project. The label of the terminal is
      `<namespace>@<mark>/<summon id> <bead>`; the mark is eight hex digits of a sum over the id
      of the server's instance. The label of the window is the title of the seat. Only the label
      of the terminal is read back. This overtakes what step 8 says of one rex session for every
      session, of its label and of the instance label.
      Decided: the session of a Project is found by its label, which must be the Project key sign
      for sign. Of several, the one that holds a terminal of the mux, else the first listed. One
      that a person made is used as it is.
      Decided: a start makes the tab first and only then closes what an earlier session left
      under the id. The adapter destroys no session of rex and closes no window: a stop closes
      the terminal it made, by its id, and the rex session stays, also empty. This overtakes
      "loses the label" under `core`, and what step 8 says of the order of a start.
      Decided: a terminal of the earlier form (label `<namespace> <instance>`) stops every verb
      that looks until a person closes it. Nothing reads the old form.
      Decided: which apps go to a session is a setting of the mux, a list of app labels. Nothing
      set: every connected app. A named app that is not connected is an answer, not an error. An
      app went when the server did not fail the request to it. A switch answers within 1.5
      seconds; cut off, it says no.
      Decided: with an app open nobody can tell who looks at a session: `attached` is unknown,
      said by nobody. This overtakes "an `app` client is a human: yes" in step 8.
      Decided: the adapter follows no Arena, and `follow.rs` is gone. This overtakes what step 8
      says of `rex events`.
      Open: no real app was asked yet. The eye checks are in the notes.
      Open: a rex session that a person closes in the app may run on, hidden, for ten minutes.
      The mux sees none of its agents then.

What step 8 says and no longer holds, by its lines on `0ed3170`: 862 to 868 (one rex session per
session, the label), 872 to 875 (the order of a start), 876 to 879 (a stop leaves the empty
session), 958 to 961 (`attached`), 969 to 973 and 1061 (`follow`).

`MANIFEST.md`: the row "Mux" stands as `core` worded it.
