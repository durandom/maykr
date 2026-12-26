# Port: open

One key in the browser, or one command, has the daemon open a session of the role that
coordinates a Project, for the Slayer to sit at. The daemon starts it through the mux, on the
seat of that role. Its harness checks nothing ("yolo") when the role file says so. In 1.0 that
was a spawned session and `vega uac claim`. Branch `p-open`, on top of `p-seat`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited: other
ports write there too. What they should get is at the end.

Built is the cut of the critic, not the whole design. Where design, critic and code disagreed
about a fact, the code won.

## What was done

- **Role key `yolo`** (`maykr-daemon/src/files.rs`): `"never"`, also without the line, or
  `"opened"`. Any other word is refused when the role file is read, and the refusal names both.
  The shipped `roles/uac.toml` says `opened`. PM and Sentinel have no line.
- **`Ask.yolo`** (`maykr-core/src/harness.rs`), in the fake, the contract and the adapter
  (`adapters/harness-claude/src/config.rs`, `lib.rs`). With yolo the adapter passes
  `--permission-mode bypassPermissions`, and writes `skipDangerousModePermissionPrompt: true`
  into the settings file of that one session. `permissions.defaultMode` in that file keeps the
  mode the session has without yolo. No layer may set the new key.
- **`Run.opened`** (`maykr-core/src/mux.rs`) and the launcher (`maykr-daemon/src/launch.rs`). A
  session the Slayer opened is told so in its first instruction (`launch::OPENED`). It asks, and
  it runs in yolo only when its role file says `opened`.
- **Ledger**: `Seated.terminal` is optional. An entry without one is a seat the daemon opened.
  The ledger file holds all four fields of a terminal or none. A part of one is refused.
- **Engine** (`maykr-engine/src/seated.rs`, `engine.rs`): `open_seat`, and `leave_seat` and
  `take_seat` for an entry without a terminal. A pointer is never typed blindly into a session
  the Slayer filled a seat with.
- **`Seating`** (`maykr-api/src/seating.rs`) holds only the entries with a terminal. An opened
  session is one of the real mux: the daemon lists it, types into it and stops it.
- **Verb `seat_open`**, for the Slayer alone, with the answer `seat_opened`. `seat_leave` says
  with `stops` whether the daemon ends a session. `Minting` mints no token for a start that
  brings one. The sweep spares an opened session. `Projects::opens_in_yolo` says the mode, and
  the daemon answers it from the role files. The hint `limits` comes first on every `brief` of
  a session the Slayer filled a seat with.
- **Command** `maykr seat open [--project <key>]`. `maykr seat leave` ends an opened session.
- **Browser** (`maykr-hud`): `u` says what an opening means, `y` sends it, and the answer stays
  on the screen until Esc. It has an `Ask` and a `Told` of its own.
- **Rehearsal** `the_slayer_opens_the_uac_from_the_browser_and_mail_reaches_it`
  (`adapters/maykrd/tests/rehearsal.rs`), and the part of an opened session in the stand-in for
  the harness (`adapters/maykrd/examples/standin.rs`).
- **The role's text**: "You have no tool for it" in `roles/uac.toml` is gone. The line now
  reads: "Never change files in a repository: it is not your work."

Not built, as the critic cut it: `yolo = "always"`, and the mode through `ByHand`.

Left out by the design: places in tabs, other machines, a model or an effort per call, resume,
adopting a session that runs.

## How it works

    maykr seat open                 # the Slayer; with two Projects: --project <key>
    u, then y                       # the same, in the browser
    maykr seat leave uac@widget     # ends it

1. The daemon refuses with `in_use` while anything else fills the seat: a session of its own
   that works or has just reported, a receipt of a session that is gone, or a terminal the
   Slayer took the seat with. When the Arena cannot be asked it answers `unavailable`.
2. It mints a token and writes the seat into the ledger (`seated`, without a terminal). Then it
   starts the session through the mux, in the Arena of the role, in the worktree of the seat in
   the daemon's clone. The window has the name of the seat.
3. The launcher plans the session as one that asks. With `yolo = "opened"` in the role file the
   plan asks the harness to check nothing. The first instruction says what differs for a session
   the Slayer opened.
4. The answer names the seat, the id, the Arena and the mode that was asked for. It holds no
   token. Asked again, it names the session that is open, and starts none.
5. Mail and summons for the seat are typed into the session as a pointer, and only into an
   input box that was seen empty. No second session starts for the seat.
6. `maykr brief` lists what waits. `maykr brief <summon>` fetches one. A report finishes what
   was fetched. Session, seat and token stay. Every `brief` comes with the reminder of what the
   session never does.
7. It ends when the Slayer quits its program, closes its terminal or runs `maykr seat leave`.
   What it had fetched and not reported is a crash then, and `r7-seat` wakes the seat.
8. For that the daemon starts a session of its own. Such a one never runs in yolo.

The id of an opened session is `<ledger cursor>:opened:<seat>`.

## Decided

Role file and harness:

- The key is read for every role. It takes effect in an opened session only, and only the seat
  of the coordinating role can be opened. There is no further check.
- The argument alone says `bypassPermissions`. `permissions.defaultMode` in the settings file
  says `default` for an opened session. Where a managed setting switches yolo off, the harness
  falls back to that mode, so the session asks the Slayer.
- `skipDangerousModePermissionPrompt` is written only with yolo. It is in the list of keys no
  layer may set (`OF_THE_ROLE`): only the role file accepts the warning.
- Nothing is added to the environment of a session. `--no-chrome`, `--strict-mcp-config` and
  the empty `--setting-sources` are as before. `CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS`
  is set nowhere.
- The fake harness shows yolo in its plan (`checks: off`), so the contract tells the plans apart.
- The plan "yolo, and does not ask" has no caller. The adapter defines it, and only the
  adapter's tests use it.
- The role files are read when the daemon opens a Project. A changed line counts from the next
  start of the daemon. The CLI and the browser say so in the answer of a session that asks.

Ledger and engine:

- The id can repeat: a seat that is left and opened again before the ledger moves gets the same
  one. Tokens are told apart by their session, never by this id.
- A seat whose session the Slayer quit is opened again at once, also before a beat has looked.
  Where the id is the same, the mux starts the new session in the place of the one that ended.
  The token of the session before is dead with the new start. What that session had fetched
  and not reported is a crash.
- A seat that is open, with its session running, is not opened twice. The answer is what the
  ledger holds, and it leaves the mode out: the role file may have changed since.
- The ledger is written before the start. A start that fails takes the seat out of `seated`,
  puts it into `ending` and answers `unavailable`. The seat gets no session until the ticks
  have seen that nothing runs for it. A start that answers "exists already" is handled alike.
- `leave_seat` for an opened seat does the same: out of `seated`, into `ending`. The ticks stop
  its program when the time a reported session gets is over, about five seconds.
- `take_seat` against an opened seat answers `in_use` with its id, until `maykr seat leave`.
  The walk over the ledgers of all Projects skips entries without a terminal.
- A pointer for a session the Slayer filled a seat with is never typed "freely". Without an
  empty input box it is held as "watched". That is the rule a seat taken by hand has.
- A session of the daemon's own is typed into as before, also without an input box.
- A hold does not refuse an opening, as it does not refuse `seat take`.
- A daemon that is killed and started again finds session and seat as they were: the ledger,
  the token store and the mux hold them. The rehearsal does that once.
- An opened session takes no place under `cap`, as a seat taken by hand takes none. The count
  was there (`Engine::running`). It goes by the id in `seated`, so the two tests of a seat taken
  by hand hold it for both. No test of this port holds it.

API:

- Who mints, kills. `seat_open` mints the token and hands it to the engine. It kills it on every
  way out that is not a new session: refused, ledger not written, start failed, open already.
  After a new start every other live token of the seat is ended.
- The sweep: while `seated` holds the seat under the id of a token, nothing is stopped. The
  token lives when `seated` names its session, and ends when it names another. A session that
  has ended or is absent ends its token, as before. Unknown stops nothing.
- The answer `seat_opened` has `seat`, `summon`, `arena` and `started` (`yolo` or `asking`).
  It has neither a token nor a session.
- The answer says what was asked for, not what is. The daemon cannot see the mode a harness
  took. The texts name the proof: the status line of the session.
- `Projects::opens_in_yolo` has the default "no". An opening needs no hand on other terminals.
- `seat_leave` answers `stops: true` for an opened seat and `stops: false` for a taken one.
- A session may leave its own opened seat. Only the Slayer opens one.
- The reminder is the first hint, so the cap of two hints cannot cut it off. A seat taken by
  hand gets it too.

CLI and browser:

- `maykr seat open` finds its Project as every command does: `--project`, then `MAYKR_PROJECT`,
  then the one Project. It does not look at the checkout, as `seat take` does.
- After a lost answer the CLI says: ask again, a session that is open is not opened twice.
- The report of an opened session says that the session goes on. It names no `seat leave`:
  that command would end the session that reads the line.
- The words "bypass permissions on" stand in the texts of the CLI and the browser. They name no
  product. A second harness would need its own words, from its adapter.
- In the browser `y` sends only when the whole text was shown and the daemon can be reached.
  While an opening is on its way no key leaves the screen or sends it again.
- `u` on the screen of a failed opening shows the question again. The answer of a done opening
  stays until Esc, also while the daemon cannot be reached.
- In the list of Projects `u` is about the line it stands on, elsewhere about the open Project.
- The key works in every view. Its name stands in the foot of Projects, Inbox, Briefing and
  Work. In Beads and on the pages there is no room for it at 120 columns.

Rehearsal:

- The stand-in reads two of its arguments now: the permission mode, which it notes, and the
  first message, which says whether the Slayer opened the session. An opened one draws an
  empty input box as the harness does, and stays after its reports.

## Decided (please confirm)

1. The Slayer named the flag `--dangerously-skip-permissions`. maykr passes
   `--permission-mode bypassPermissions`. The documentation of the harness calls the two
   equivalent. No plan holds the flag itself, and a contract test says so.
2. The daemon writes the line the harness counts as the acceptance of the yolo warning, into
   the settings file of that one session, and only when the role file says `opened`. The Slayer
   never sees the warning. What accepts it is the Slayer's decision of 2026-12-24 and a yes to
   this point. The other way: he answers the warning in the opened terminal, at every opening.
3. While the session is open, every wake of the seat goes to it: reports, red gates, mail, also
   at night. A yolo session then acts with nobody watching. A seat has one session, so the
   other way would be two sessions of one role.
4. The mode is a line in the role file. Shipped: `opened`, for the UAC alone. A Project that
   exists needs the line by hand in its `roles/uac.toml`, and then a restart of the daemon.
   First the new daemon, then the line: an old one refuses a key it does not know.
5. No `always`. A session the daemon starts by itself never runs in yolo, whatever a role file
   says.
6. The session stays after a report. It ends when the Slayer quits the harness, closes the
   terminal or runs `maykr seat leave`.
7. Opening is refused while the daemon's own session of the role works, and for some seconds
   after its report. The Slayer asks again.
8. After `maykr seat leave` the program is stopped some seconds later, not at once. Until it is
   gone the seat cannot be opened again.
9. `u`, then `y` in the browser. `maykr seat open` opens at once, with no question.
10. Tool upgrades wait while a session is open. For a seat taken by hand they do not. An
    upgrade asks the mux itself for what runs. That was there, and no test of this port holds it.
11. An opened session without yolo asks the Slayer. It does not refuse in silence.
12. The reminder with every `brief`: "this session never steers, changes no file in a
    repository, pushes to no main line, and lands only with `maykr land`".
13. What yolo removes: the session can run every command and change every file of the account
    it runs under. It can steer by dropping its token where `trust = "none"`, write into the
    Slayer's checkouts, and push past the gate where the forge lets that account. Two fences are
    left: the text of the role, and the guard, which stops a command that destroys what nothing
    brings back (`docs/port/guard.md`). The documentation advises the mode for containers and VMs only.
14. Under `trust = "none"` every caller without a token is the Slayer. A session that drops its
    token could open a session as well as say go.
15. A daemon from before this piece cannot read a ledger with an opened seat. Leave the seat
    before a step back.
16. The sentences for the manifest, at the end of this file.

## Open

- Does a session of the coordinating role that the daemon starts by itself also run in yolo?
  Built: no. A yes is one more value of the key.
- The Slayer's second answer was "weg a". Neither the design, the critic nor this build knows
  the question it answered. Nothing is built on it. Whoever holds the question compares.
- The house text and the role file say that a report ends the Session. The first instruction of
  an opened session says what differs. A guide for the role could say it in one place.
- With the Slayer at the input box a draft is the normal state. Pointers will often wait, and
  the notice that exists for a pointer that could not be typed tells him.
- The rule file refuses neither a rule called `opened` nor one called `by-hand`. No rule of the
  default set has such a name.
- There is no list of open seats. `maykr seat open` names the one of the Project.
- The window is found by its name. Nothing switches the Slayer's mux to it.
- The worktree of a seat without a bead is made once and never moved to the newest main line.
  A session that reads files there reads old ones. That is so without this piece too.

## What needs the real world

No secret is needed. One opening by the Slayer, on the daemon's host, with a harness that is
logged in:

- No warning appears with the key in the `--settings` file and an empty `--setting-sources`.
  The documentation says so. Nobody has tried it.
- The status line says "bypass permissions on". If not, a managed setting has switched the mode
  off, and the session asks instead.
- The environment of the mux server holds neither `CLAUDE_CODE_RESTRICTED` nor
  `CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS`.
- The Slayer finds the window by the name in the answer.
- The model acts on the first message. That has been open since the step of the launcher.
- One pointer arrives in the empty input box of the real harness. None arrives while a draft
  or a question stands there, and the Inbox says so.
- The version of the harness that is installed is one the adapter takes.

And one look at the forge: does the ruleset of the main line bind the Slayer's own account?

What I read in the documentation of the harness myself, on 2026-12-25: the scope of the key
that skips the warning, files passed with `--settings` among them; that an interactive session
counts the key there as the acceptance of the warning; that the argument wins over
`permissions.defaultMode` for one session; that a session opens in another mode, such as that
one, where the mode is switched off; that the flag and the argument are equivalent.

Not checked by me, taken from the critic's reading of 2026-12-24: that deny rules and hooks
still hold, that the mode is refused for root and in the restricted mode, the question before
an `rm` on a critical path, that subagents run in the same mode, and the folder trust dialog.

## For MANIFEST.md and PLAN.md

Not written there. Proposed:

- MANIFEST, vocabulary, **Session**, one sentence for this port and for `seat`: "A Session the
  Slayer opened, or took a seat with, ends when he leaves it or its terminal closes, not with
  its report. Its reports finish summons."
- MANIFEST, threat model: "A role file may switch the checks of a harness off (`yolo`). Then
  the text of the role holds the Session, and what the daemon and the forge refuse."
- MANIFEST, commands: `maykr seat open [--project <key>]`; the verb `seat_open`; the hint
  `limits`.
- PLAN, the list of dialogs the plan of a session avoids: "The warning of the mode that skips
  permissions: that mode is not used" is not true any more. Proposed: "that mode is used only
  for a session the Slayer opened, when its role file says `yolo = \"opened\"`. The settings
  file of that session then holds the key the harness counts as the acceptance."
- PLAN, the browser, "Left out of btui: starting a session (the daemon does that)": the daemon
  still does. Add: "`u` asks it to open the session of the UAC."
- PLAN: a step for this port, after the one of `seat`, with the decisions and the open points
  above.

## Checks

See the hand-back of the branch for the four checks and their exit codes.

74 tests were new with the build. One of them is the rehearsal, which runs only when asked for.
The review added five (see "Review").

The rehearsal ran on a stage of its own: the real daemon, the real CLI, the state and the data
layer of the browser, a private mux server, and the stand-in for the harness. It passed, and so
did scenario 1 with the changed stand-in. The other three scenarios and the demo were not run.
It shows what no fake does: the program is started with `--permission-mode bypassPermissions`
and the first message of an opened session, a pointer is typed into its empty input box, the
session goes on when the daemon is killed and started again, the session of the daemon's own
that follows is started with `dontAsk`, and no token is in any output. Run once with a
stand-in that draws no input box, it failed as it should: for two minutes nothing was typed,
though the program said it was idle and nobody looked.

Mutations, each put in by hand, the tests run, and taken out again:

- Eight in the code of the API. Every one was caught.
- Four in the browser. Three were caught. The fourth had no test that failed without it: an
  answer to an opening is taken only while one is on its way (`told`, `Opens::Sent`). The tests
  of the build answer at once, so they cannot tell. The review wrote the test.

Not seen red by themselves during the build:

- The two tests of `Seating` and the walk in `seat_take` were written together with the change
  of the type. They were green from their first run. The review saw each of them red.
- The first red of the tests of the role file and the launcher was a build that failed, not an
  assertion.

## Review

A second pair of eyes read the whole diff against the cut of the critic, on 2026-12-25. All
sixteen points of the critic are kept. Nothing the cut dropped is built.

57 mutations were put into the new code, one at a time, and taken out again: 17 in the engine,
18 in the API, 6 in the daemon, 5 in the adapters, 7 in the browser, 4 in the CLI. The tests of
the build caught 50. Both tests of `Seating` and the test of the walk in `seat_take` went red
under theirs. Seven had no test that failed. Five new tests hold them now:

- An opening no longer ended the older tokens of the seat, and only a later beat did:
  `a_seat_whose_session_was_quit_is_opened_again_at_once_and_the_token_before_is_dead`.
- An opening did not take the seat from the session before, or did not put its crash down:
  `a_seat_opened_again_after_its_session_was_quit_takes_what_that_one_held_for_a_crash`.
- `seat_open` was said to be no write. That decides whether it is refused while an upgrade has
  closed the work: `while_an_upgrade_has_closed_the_work_no_seat_is_opened`.
- The browser took an answer nobody waited for, and one about another Project:
  `an_answer_nobody_waits_for_changes_no_screen`.
- A yes opened before the text was read to its end:
  `what_an_opening_means_is_read_to_its_end_before_a_yes_opens_one`.

Mended:

- This file said that a seat the Slayer quits and opens again within one beat answers
  `unavailable` once. That was not so. The contract of the mux starts a new session in the place
  of one that ended, the launcher writes its files anew, and the first two of the tests above
  hold it. The point moved from "Open" to "Decided".
- This file said that the browser tells when a changed role file counts. Only the CLI did. The
  screen of a session that was started asking has the sentence now.

Looked for and not found: a token in an answer, a write past the daemon, a second caller that
sets `Run.opened`, a path that types into an opened session without an empty input box, a verb
or a command missing from a fixed list, a real name.

The rehearsal of an opening ran once more at the reviewed head, on a stage of its own, and
passed. The other three scenarios and the demo were not run by the review either.

Read in the documentation of the harness by the reviewer, on 2026-12-25: the flag and the
argument are equivalent, and the key that skips the warning counts in a file passed with
`--settings`. Nothing else of the real harness was checked.

Still as they are, and small:

- A start that fails from the daemon's view and runs after all is stopped by the ticks. When
  the ledger cannot be written at that moment too, the session stays without a token until
  `maykr seat leave`. No test plays that.
- The answer for a session started asking says that a line added to the role file counts from
  the next start of the daemon. The answer for one started with yolo does not say that a line
  taken out counts as late. It names the mode, so the Slayer sees it.
