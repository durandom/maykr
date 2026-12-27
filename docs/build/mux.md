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
- **The hard cut** (F10, design 2.9). A terminal whose label is the namespace, a blank and the id
  of an instance of the server, and nothing else, is a session of the earlier form. It stops every
  verb that looks, whatever instance wrote it. The refusal names the terminal and its session, each
  by its label and by what the server calls it: "a session of an earlier maykr is still open, close
  it: the terminal labelled "..." (block:...) in the session "..." (session:...)". Nothing reads the
  old form. A label that only begins with the namespace and a blank is a person's, and stops
  nothing (changed by the review, see "The review").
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
comment either. The test reads the text, and since the review it reads it for every way to the
server: the tool is reached for its arguments, for a request that names its method in the text
and for the layout of a terminal, and in no other way; a method of a terminal is one of `size`,
`format`, `blob_read`, `program_status`, `process` and `write`, the one event is a paste, and
both stand in the text; a terminal is closed in three places, each time one that a look of the
same run found; nothing loads a text or reaches a file or a process; a comment stands on lines of
its own. `the_check_of_the_script_sees_a_request_in_any_disguise` hangs 21 disguises behind the
script, and each is objected to. What a stop leaves is held by tests on a real server.

A verb about one session fails without an id (`start`, `send`, `stop`, `forget`, `view`): a look
without one is of every terminal in the namespace.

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
to show a session, every connected app is asked: none is connected
to show a session, every connected app is asked: desk, laptop
to show a session, no app is asked: the setting names none
to show a session, the apps named are asked: laptop (connected), tablet (not connected)
connected and not asked: desk
```

What a switch answers. Several reasons are joined with "; ".

```text
Yes { apps }                                  these apps were asked and answered, and none of
                                              the answers was a refusal; what an app shows
                                              cannot be read back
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
- The guard was F10's rule: any terminal whose label begins with the namespace and one blank. The
  review made it the form an earlier maykr wrote, and no wider: see point 10 below. `reach` and
  the verbs for a terminal a person opened do not look, so the guard does not stop them.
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
   *Review: sound, and no stronger than this.* On the server 1.0.1 a request that is answered
   comes back as `{ performed_by, result }`; a refusal, a time-out and an answer that carries no
   result fail the request. So "went" means: the app answered, and did not refuse. Nothing says
   what it shows. The texts say "asked" now.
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
    *Review: not sound, mended.* The namespace is the name of the product, and one tab with notes
    stopped every verb for every Project on the server. An earlier maykr wrote exactly
    `<namespace> <id of the instance>`, so only that stops now. `maykr@notes` still stops `list`,
    and only `list`: the refusal now names the terminal by what the server calls it and says what
    ends it. Any program that runs as the account can still write either label, an agent in its
    own terminal too: see "Open".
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

Each with its place in the head of the branch after the review.

- **What an app does when it is asked.** No app was ever asked `session.select` by this adapter.
  Until eyes saw it, `Yes` means that the app answered and did not refuse (`src/mux.lua:456-473`).
  See "What only eyes can prove". The server 1.0.1 also says who performed the action
  (`performed_by`); the script does not compare that with whom it asked, because no documentation
  names the field.
- **A tab or a session that a person closes in an app runs on, hidden.** No longer a guess:
  `a_terminal_closed_for_undoing_is_hidden_from_every_look_while_its_program_runs_on`
  (`tests/contract.rs`) shows it with a stand-in for an app that stays connected. The note said
  that a script could not make it happen. It could not because the script that closed left, and
  the server frees what a client holds when it leaves.
  - What the server 1.0.1 does: a close that can be undone (`block.close` with `undoable`) keeps
    the terminal for a minute, out of every window. Measured by hand: the program was ended 61
    seconds after the close. The documentation of a later version (`undoable_for_secs`) allows
    ten minutes. The same holds for a window, and for a whole session (`session.destroy`), which
    is every agent of a Project at once.
  - While it is kept, no request names it: it is not in `session.list_blocks`, not in
    `session.view`, `target.resolve` does not find it, and `block.method` and `block.close` with
    its id say `not_found`. A session kept so is not in `session.list`. It comes back under the
    same ids when the client undoes the close, and is freed at once when that client leaves.
  - So for the mux: `state` and `list` say "absent" while the agent works on. A `stop` finds
    nothing and says that it stopped. A `start` makes a second agent under the id. After an undo
    two run: `list` gives one, `send`, `view` and a switch mean the first the server lists, which
    is the older one and not the one that was started last, and a `stop` ends both.
  - What the adapter can do today: nothing. "Never say absent for a block the server still
    lists" already holds (a terminal out of its window is found), and a kept one is not listed.
  - For `daemon`: a session that ran and is absent without a stop of the daemon's has not ended
    for the next minute, ten with a later tool. Do not start it again inside that time, or ask
    the agent itself whether it still works. A stop inside that time has stopped nothing: stop
    again when it is over. To be sure that one agent runs under an id, stop and then start.
  - The eye check is step 7 of the script below.
- **Two daemons with one namespace on one server** are one mux: each sees, types into, stops and
  forgets the sessions of the other, and one id from two stores is one session. The namespace is
  the only fence, and the adapter cannot tell that a second daemon writes it
  (`adapters/maykrd/src/compose.rs`, `mux()`, hands it on).
- **Any program of the account can stop a namespace.** A terminal labelled `<namespace>@x` stops
  `list`, and one with the exact label of the earlier form stops every verb that looks, for every
  Project on the server. An agent can write both: the tool is in its path, and it may rename its
  own terminal, which also makes its session "absent". The refusal names the terminal and what
  ends it. The engine takes a list that fails for an Arena that cannot be asked, and drops the
  reason (`maykr-engine/src/tick.rs:147-153`).
- **What a restart of the server left** under an id (state `lost`) is closed by the next start or
  forgetting without a look at what runs in it (`src/mux.lua`, the verbs `start` and `forget`).
  The server puts a shell there. A person who works on in that tab loses it then. It carries the
  label of the adapter, so it is the adapter's: the install note has to say so. The mux of the
  standing HUD is told otherwise (`RexMux::giving_up`, `docs/build/hudhome.md`).
- **A terminal that carries the label of a session is that session**, whoever made it. All the
  adapter knows is the label. A person who gives a terminal of theirs the full label of an agent,
  or an app that copies a tab with its label, makes a second terminal under the id: a stop closes
  it too, and with the mark of an earlier server the next start does. Whether the app can copy a
  tab so was not seen: step 12 of the eye checks.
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
  times. The contract takes the quicker of two answers. Measured in the review: in three runs of
  `contract.rs`, `switch.rs` and `two_hosts.rs` on a host with nothing else to do, no switch was
  cut off, so none was asked again. What is asked again is an answer of the product, "not in
  time", and nothing else; a test that needs the answer of an app checks what the app heard.
- **A bench on a server it does not own** takes its own session away when it is empty
  (`tests/support/mod.rs:1138`, `TAKE_AWAY_IF_EMPTY`). Between that look and the taking away lie
  milliseconds in which a person could put a tab there. The tool has no request that does both.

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

### After the review and the merge with `main`

On the tree of `3c2f647`: the review, with `main` at `833d26d` merged in. The same host, the tool
1.0.1, without `MAYKR_TEST_REX=skip` and without `MAYKR_TEST_REX_SSH`. Every server was one a
test or the reviewer started; the server of the account was never asked.

| Check | Exit code |
| --- | --- |
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 |
| `sh scripts/check-backend-names.sh` | 0 |
| `cargo test --locked -p maykr-mux-rex` | 0 |
| `cargo test --locked -p maykr-harness-claude --test real --no-run` | 0 |
| `cargo test --workspace --locked --no-fail-fast` | 0, 3583 tests |
| `sh scripts/rehearsal.sh` | 0, seven tests and the demo |

| File | Passed | Ran |
| --- | --- | --- |
| unit tests in `src` | 95 | 95 |
| `tests/contract.rs` | 90 | 90: the 34 cases of the contract and 56 of the adapter's own |
| `tests/switch.rs` | 19 | 19 |
| `tests/there.rs` | 42 | 42 |
| `tests/terminals.rs` | 13 | 13 |
| `tests/provision.rs` | 8 | 8 |
| `tests/token.rs` | 1 | 1 |
| `tests/two_hosts.rs` | 72 | 4: the other 68 are the contract on a second host, and say "was not run" without `MAYKR_TEST_REX_SSH` |

Before the merge, on the review alone, the workspace had 3509 tests and every check ended with 0.
`adapters/harness-claude/tests/real.rs` was built and its paid test not run, as before.

## The review

A second pair of eyes went over the package after `b94f275`, to break it. What it found, by the
order of its brief. Every mend has a test that was red before it.

**Ways to close or destroy what is not the adapter's.**

| Found | Now |
| --- | --- |
| A `stop` without an id closed every running terminal of the namespace on the server, a `forget` and a `start` took every record, a `send` typed to whichever came first. The facade always names an id, so only a caller of the script could do it. | Closed: `look_at_one`, `src/mux.lua:192-197`. Tests `a_stop_that_names_no_session_ends_none`, `a_forgetting_or_a_start_that_names_no_session_takes_no_record_away`. |
| The test over the text of the script read one form of a request. The tables of the tool that send any method, a second name for the call, a name made as the script runs, a method of a terminal or an event handed in by a caller, a text run as a script and a long comment all passed it. None is in the script. | Closed for later hands: `faults_of` in `src/lib.rs`, tests `the_script_never_destroys_a_session` and `the_check_of_the_script_sees_a_request_in_any_disguise`. |
| A label with a mark in capital letters, under the id of a session, was taken for what an earlier server left, and the next start or forgetting under that id closed the terminal. | Closed: a mark is eight signs in small letters, `src/mux.lua:139`. Test `a_mark_in_capital_letters_is_none_this_mux_wrote`. |
| `take_away`, the helper of the tests that destroys a session, ran on a server marked as a person's. | Closed: `tests/support/mod.rs:385-393`. Test `no_test_takes_a_session_away_on_a_server_that_is_someone_elses`. |
| A terminal that a restart left under an id is closed by the next start, whatever a person runs in it now. | Open, by design: it carries the adapter's label. See "Open". |
| A stop that met a terminal whose tab a person moved to another session between its look and its close took the terminal for closed, and said that it stopped while the agent ran on. Nothing foreign was closed; an agent was left. | Closed: a stop looks again after a close that found nothing, `src/mux.lua:565-585`. Test `a_stop_ends_a_terminal_that_is_moved_while_it_is_stopped`. |
| Two daemons with one namespace stop each other's sessions. A terminal that carries the full label of a session is that session, whoever made it. | Open. See "Open". |

Not found: a request whose name is built at run time; a close of an id from an earlier run
(every close names what the look of the same run found; a switch carries ids from its first run to
its second and only asks an app with them); a destroy by a test of a session it did not make
(`take_away` is called with ids of sessions the test made or of a Project only that test has, on
private servers; the bench of `tests/terminals.rs` takes a `PrivateServer` by its type; the bench
on someone else's server destroys the one session it made, by its id, when it is empty). No test
runs the real tool against the server of the account: the unit tests that name it run a stand-in
program or a canned answer.

**Identity.** The parts of a label are slugs and tokens of `maykr-core`: no blank, no control
character, no `@` or `/` inside a part. So an id followed by a blank is matched whole, never as
the beginning of another. Seen on a private server: the tool refuses a label over 128 characters
and one with a control character, it does not cut; it takes the blanks off both ends, also a
no-break space; it keeps quotes, two blanks in a row, composed and decomposed letters and
invisible signs as they are. The adapter refuses a label over 128 characters before the tool
does, so no two labels differ only after a cut. The sum of the mark is the same arithmetic over
bytes in both languages; only ids of real instances were ever run through both. Two sessions with
the label of a Project, one a person's: the start uses the one that holds its terminals, else the
first, and closes nothing there but its own.

**The guard.** See point 10 and "Open".

**The switch.** `choose` and `answer` follow A2 in every case the review tried. What "went" is
worth is said under point 5. Measured with stand-ins for the tool
(`a_switch_whose_tool_is_late_says_no_in_its_time_whichever_run_is_late`): a tool that hangs in
its first run, or says late where the session is and then hangs, gives a "no" between 1.5 and 2
seconds; one that says it too late asks nobody and does not wait; one that answers what nobody
can read, or fails, is an error within a second.

**Cost.** One verb is one start of the tool, which is most of its time. On a private server
(1.0.1, a socket of this host, nothing else to do), with 1, 10 and 40 terminals of the namespace
in four Projects and five terminals of others beside them. Median of 15, in milliseconds, lowest
and highest in brackets:

| Terminals | `list` | `state` | `send` | `view` |
| --- | --- | --- | --- | --- |
| 1 | 58 (45 to 111) | 60 (46 to 89) | 72 (57 to 104) | 66 (47 to 90) |
| 10 | 69 (55 to 102) | 61 (51 to 81) | 67 (55 to 95) | 62 (51 to 69) |
| 40 | 106 (82 to 154) | 62 (53 to 86) | 70 (59 to 89) | 69 (60 to 105) |

A stop took 69 ms, measured before it learned to look again; it looks once more only after a
close that found nothing. A list asks every terminal of the namespace for its process, about a
millisecond each; a verb about one id asks only the terminals under it. Nothing here needs a
change at 40.

**The 15 points.** Sound as they stand: 1, 2, 3, 6, 7, 8, 9, 11, 12, 14, 15. Sound for now, and
`daemon` should know: 4, one list for all Arenas. Sound, with the wording changed: 5. Not sound
and mended: 10. Sound with the mend of `take_away`: 13.

**The deviations.** Tests after their code: each was seen red with a fault, and the review added
a second thread for three of the six faults that hung on one test
(`a_look_takes_only_terminals_and_a_start_makes_room_last`); the other three are thin and not
dangerous. The cut of a title cannot be reached through a start: right, the label holds the seat
twice over and is refused first. `from` is not used: right, the tool does not say at which app a
key was pressed. The line in `Cargo.toml`: right.

**The tests of the review.** Red before their mend: `a_stop_that_names_no_session_ends_none`,
`a_forgetting_or_a_start_that_names_no_session_takes_no_record_away`,
`the_check_of_the_script_sees_a_request_in_any_disguise`,
`a_label_that_only_begins_like_one_of_an_earlier_maykr_stops_nothing`,
`a_mark_in_capital_letters_is_none_this_mux_wrote`,
`no_test_takes_a_session_away_on_a_server_that_is_someone_elses`,
`a_stop_ends_a_terminal_that_is_moved_while_it_is_stopped`, the new lines of
`a_session_of_an_earlier_maykr_that_is_still_open_stops_every_look` and of
`a_terminal_in_the_namespace_that_the_mux_did_not_write_stops_the_list`, and the lines of
`Apps::lines`. Never red, because they hold what is:
`a_terminal_closed_for_undoing_is_hidden_from_every_look_while_its_program_runs_on` is a pin of
the tool, `a_switch_whose_tool_is_late_says_no_in_its_time_whichever_run_is_late` is a
measurement, and `a_look_takes_only_terminals_and_a_start_makes_room_last` was seen red with two
faults put in by hand.

**Two commits of the review that do not stand alone.** `d4e1fb7` carries a change of `list`
whose other half is in `ae52db3`: it does not build by itself. `0f4d9f9` emptied
`tests/switch.rs` by a slip, and `da7d5b7` brought its 19 tests back as they were. Whoever looks
for a fault commit by commit skips these two.

## What only eyes can prove

No app is connected to a private server of the tests, and the default server was never asked. So
these lines rest on the tool's documentation and on the earlier probe alone. The line numbers are
those of the head of the branch.

| Line | Rests on | Seen instead |
| --- | --- | --- |
| `mux.lua:456-461`, verb `show`: `action = "session.select"` with `session_id` and `window_id` | the app's list of actions ("Go to Session") | a stand-in script was sent exactly that |
| `mux.lua:469`, verb `show`: no error means the app answered and did not refuse | `client.reply`; on 1.0.1 an answer comes back as `{ performed_by, result }` | `true` and a table count; a refusal, a time-out, a client that left and an answer without a result do not |
| `apps.rs:26`, `APP`, and `mux.lua:439-440`: an app says it is of the kind `app` and carries a label | the probe (section 10), `client.list` | a script that carries a label, taken for an app by the fixture |
| `apps.rs:32`, `LOST`, and `apps.rs:259`, `refusal` for `client_unavailable` | `client.list`, `client.perform` | a script whose connection dropped |
| `apps.rs:258`, `refusal` for `not_supported` | `client.perform` | nothing: a script lists no actions |
| `mux.lua:537`, `focus = false` | `session.new_window` | the active window of the session stayed; what an app shows was not seen |
| `mux.lua:114`, `session.attach_all` in every look | the probe | nothing an app shows of it |
| `mux.lua:528` and `:536`, the title of a tab | nothing | the label of the window stays when a program sets a title, and the terminal then has a title of its own (`the_tab_keeps_its_name_when_the_program_in_it_sets_a_title`) |
| the look, for a tab or a session closed in the app | `undoable`, `undoable_for_secs` | closed by a stand-in that stays, the terminal is kept for a minute, runs on, and no request names it (see "Open"); whether the app closes a tab so was not seen |

The script of eye checks, as it stands after the review. Two apps are open: the one on the host
of the daemon, labelled `desk` here, and the one the Slayer works at, `laptop`. `daemon.toml` names
`laptop`. A Project has a UAC that runs.

1. **Who is connected.** Run `maykrd check`. Look for "to show a session, the apps named are
   asked: laptop (connected)" and "connected and not asked: desk".
   - "laptop (not connected)" while the app is open: the app does not carry the label, or does
     not say that it is an `app`. Nothing else can pass before this does.
2. **The jump** (E2, E5). With another tab in front, ask for the UAC's session. Look for:
   `laptop` shows its tab, the next keys land in it, `desk` does not move, the answer names
   `laptop`.
   - The answer names `laptop` and the app did not move: the action does something else. Stop:
     design 1.3 needs another action, and until then no "yes" is worth anything.
   - "cannot do it": the app does not offer the action to other clients.
   - "failed: ... (bad_request)": the arguments do not fit what the app declared. `rex client
     inspect` of the app shows what the action takes.
   - "did not answer in time" and the app went: it takes longer than its share. Measure it;
     `SWITCH_WITHIN` and what is kept back are the two numbers to change.
   - `desk` moved too: the action is not for one app alone.
3. **Another session of the tool.** The same while `laptop` shows a session of another Project.
   Look for: it changes the session and the tab.
   - Only the session changes: the app does not take `window_id`, and the jump lands on the tab
     that was in front there.
4. **The title** (E3). Look at the tab of a harness that runs: it still says `uac`. If it shows
   what the program set, the harness has to be given the short name as its title.
5. **Starts and stops beside a person** (E4). Agents start and stop in a session the Slayer looks
   at, in another tab, and the first agent of another Project starts, which makes a session of
   the tool. Look for: what he looks at does not change. Then the agent whose tab he looks at is
   stopped: he sees where his keys go (F8). A tab that comes to the front by itself: `focus =
   false` is not what the app goes by.
6. **The look.** While the daemon runs, look at the app for a minute: no client in its lists, no
   session that comes to the front, no terminal that changes its size. Anything of it: the look
   (`session.attach_all`) shows in the app, and every verb does it.
7. **A tab closed in the app.** Note the process id of an agent, close its tab with the key of the
   app, and within the minute ask for the list of sessions and for the process.
   - Listed as running: the app keeps a closed tab where the mux finds it. Good.
   - Absent and the process is gone: the app closes without an undo. Good.
   - Absent and the process runs on: the hole of "Open", as the test with a stand-in shows it.
     Then look at three things. How long until the process ends: a minute with 1.0.1. Whether
     the daemon starts a second agent for the seat meanwhile. And undo the close in the app: two
     tabs for one seat are there, and a stop of the session has to end both.
   - Then the same with the whole session of the Project: every agent of it at once.
8. **An app that drops off.** Close the lid of the laptop. Look for: within a minute `maykrd
   check` says "laptop (not connected)", and a switch says the same. A "yes" that names `laptop`
   after that: the state `lost` is not what the server gives.
9. **A second Arena** (E6), when there is one. Ask for a session on it. With `laptop` connected
   to the server of that host under the same label, it goes there. Without, the answer is "the app
   laptop is not connected to the mux of" that Arena.
10. **The long label of the pane** (E7): is it shown, and does it disturb.
11. **A tab of your own.** Label a terminal of yours `maykr notes`, in the session of a Project.
    Look for: every verb goes on, and the tab stays when its agents are stopped. Then label it
    `maykr@notes`: the list of sessions fails, and its refusal names this tab, by its label, its
    session and what the server calls both. Give it another label: the list is back.
12. **A copy of a tab.** If the app can duplicate a tab, duplicate the one of an agent and look at
    the label of the copy (`rex block ls -A`).
    - Another label, or no such command in the app: good.
    - The same label: the copy is a second terminal under the id of the agent. A stop of the
      session closes the copy too. Say so in the install note, or give the copy another label.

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
- The guard was wider than "exactly `<namespace> <full instance id>`" (2.2 step 7, F10). Since the
  review it is exactly that.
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

Added by the review:

- **"Absent" is not "ended" for a minute** (ten with a later tool) when no stop of yours went
  before: the terminal may be kept by an app, with its agent at work. See "Open" for what to do
  and for what a stop is worth then.
- **A `Failed` list is a refusal, not an Arena that is away.** Its reason names one terminal and
  says what ends it. `maykr-engine/src/tick.rs:147-153` takes every list that fails for an Arena
  that cannot be asked: tell the two apart there, and bring the reason before a person, or one
  label stops every Project on a server and nobody learns which.
- **One namespace for one daemon on a server.** Two daemons with the same one are one mux to the
  server, and each stops the sessions of the other.
- **Two under one id.** After a start that was cut off and made again, or after a person undid a
  close, two terminals run under one id. `list` gives one session. `send`, `view` and a switch
  mean the first the server lists, which is the one that was started first, not the one you
  started last. A stop ends both. So a daemon that is not sure stops and starts.
- The script refuses `start`, `send`, `stop`, `forget` and `view` without an id. The facade
  cannot leave it out, so this shows only in a caller of the script.
- `Apps::lines` reads "to show a session, ... is asked" now.

`surfaces`:

- The reasons of a `No` are sentences without a full stop, written to be printed after "not
  shown:". Several are joined with "; ".
- The names in a `Yes` are the labels of the apps. Print them: a jump of the wrong app is then
  seen at once.
- After "did not answer in time" the app may still go.

Added by the review:

- **A `Yes` is "asked", not "shown".** The apps in it answered the request and did not refuse.
  Nothing reads back what an app shows. Print "asked laptop to show it", never "laptop shows it".
  The comment on `Switched::Yes` in `maykr-core/src/mux.rs` says "said they show it now": the
  same change of wording belongs there, with `core`.
- The refusal of a look that stopped is long: it carries a label, the label of a session and
  what the server calls both. Print it whole. It is all a person has to find the tab.

`rehearse`:

- No app is connected on the stage. A switch says "no app is connected to the mux of <arena>".
- What reads the server of the stage has to count terminals by their label
  (`<namespace>@<mark>/<summon id> <bead>`), not sessions of the tool: a Project has one, and it
  stays when its last agent is stopped.
- The install note has to say how the hard cut is made: every session of the earlier maykr is
  closed before the new daemon starts. The guard names what was left.
- To set once in the app (critic 4.5): "Let agents name sessions" off, and closing the last tab
  keeps the session.

Added by the review:

- The hard cut stops for the exact label of the earlier form only, `<namespace> <id of the
  instance>`. A stage that keeps a tab labelled `<namespace> something` is no longer stopped.
- The install note also has to say: a tab that a restart of the server left under the label of an
  agent is the adapter's, and goes with the next start of that seat; and closing the tab of an
  agent in the app does not end the agent for a minute.
- A rehearsal that closes a tab "as a person would" has to stay connected while it looks, or the
  server frees the tab at once and the rehearsal sees nothing of the hole.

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
      Decided: a terminal of the earlier form (its label is exactly `<namespace> <id of the
      instance>`) stops every verb that looks until a person closes it, and the refusal names it
      by its label and by what rex calls it. A label that only begins so stops nothing. Nothing
      reads the old form.
      Decided: which apps go to a session is a setting of the mux, a list of app labels. Nothing
      set: every connected app. A named app that is not connected is an answer, not an error. An
      app went when it answered the request and did not refuse; what it shows cannot be read
      back, so a surface says "asked". A switch answers within 1.5 seconds; cut off, it says no.
      Decided: with an app open nobody can tell who looks at a session: `attached` is unknown,
      said by nobody. This overtakes "an `app` client is a human: yes" in step 8.
      Decided: the adapter follows no Arena, and `follow.rs` is gone. This overtakes what step 8
      says of `rex events`.
      Open: no real app was asked yet. The eye checks are in the notes.
      Open: a tab or a rex session that a person closes in the app runs on, hidden, for a minute
      (rex 1.0.1; ten by the documentation of a later one). The mux says "absent" for its agents
      then and cannot stop them; a test holds this. The daemon must not take "absent" for
      "ended" inside that time.

What step 8 says and no longer holds, by its lines on `0ed3170`: 862 to 868 (one rex session per
session, the label), 872 to 875 (the order of a start), 876 to 879 (a stop leaves the empty
session), 958 to 961 (`attached`), 969 to 973 and 1061 (`follow`).

`MANIFEST.md`: the row "Mux" stands as `core` worded it.
