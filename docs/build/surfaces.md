# Build: surfaces

The package of "one Project is one mux session, one agent is one tab, and `o` opens one and goes
there" that a person touches: the browser `maykr-hud` and the command line `maykr`. After it the
Slayer chooses which role he opens and how it runs, sees every session of every Project, and goes to
any of them. Branch `b-surfaces`, on top of `ee1b206` (main with `mux`, `iface` and `rules`).
`daemon` is built beside it. `rehearse` comes after both.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What they
should get is at the end. The Arenas in the drawings have made-up names. In the tests they have those
of the test kit.

## What was built

- **What lies over a view is a box** (`maykr-hud/src/ui.rs`, `draw_box`). Before, a preview, a review
  or a question took the place of the view. Now the view stays around it, dim, and nothing of it can
  be clicked. A box is as high as its text and at most 100 columns wide. On a terminal under 70
  columns or 20 lines it takes the whole screen. The text of the box and the text beneath each keep
  their own place. All three kinds use it: writing, steering, opening.
- **The key `o`** (`over.rs`, `Pick` and `Opens`; `ui/opening.rs`). It asks the daemon what can be
  opened and shows role, harness and yolo, with what the role file says chosen already. `y` opens it.
  `u` is gone.
- **The view Sessions**, key `S`, the sixth tab (`ui/sessions.rs`). Every session the daemon knows, of
  all Projects. Enter goes to the one of the line.
- **One line that says what happened** after every opening and every jump, also after a no and when the
  answer is lost (`words.rs`). A reason is printed whole: the foot takes the lines it needs.
- **`maykr open [<role>]`** (`maykr-cli/src/opening.rs`) with `--harness` and `--yolo`. Without a role
  it lists what can be opened. `maykr seat open` is gone, and its error names the new command.
- **`maykr session switch <seat|summon>`** goes to a session.
- **The texts in the program**: onboarding ends with the command that opens the UAC, the guide names
  it, `session show` names the way to the session, the help of `seat leave` says whose seat it means
  without a name, and the reminder after a hand-taken seat says that the role decides about files.

## The screens

### The box, on 80 columns

```text
 p Projects  b Beads  w Work  i Inbox 0  v Briefing  S Sessions
 maykr as the daemon has it now
┌ Briefing ────────────────────────────────────────────────────────────────────┐
│ No Briefing is written yet: the UAC writes it.                               │
│ ┌ Open a session in maykr ─────────────────────────────────────────────────┐ │
│ │ role     ‹ uac ›                                                         │ │
└─│ harness    alpha    the only one that may run it                         │─┘
┌ │ yolo     ‹ on ›     its harness checks nothing                           │─┐
│ │                                                                          │ │
│ │ It gets the tab `uac` in the session `maykr` of the mux on workshop. It  │ │
│ │ stays until you leave it, also after a report, and mail for the seat     │ │
│ │ goes to it.                                                              │ │
│ │                                                                          │ │
│ │ With yolo on it can do whatever the account it runs under can, also      │ │
└─│ while nobody looks.                                                      │─┘
┌ │                                                                          │─┐
│ │ Shall it be opened?                                                      │ │
│ │ y open and go there  esc leave  ↑↓ line  ←→ change                       │ │
│ └──────────────────────────────────────────────────────────────────────────┘ │
│ go  no go                                                                    │
│ hold  none                                                                   │
└──────────────────────────────────────────────────────────────────────────────┘

 enter open  g go  h hold  G go back  H hold off  c comment  o open a session
```

The arrows `‹ ›` stand only where there is something to choose. With one choice the line says that it
is the only one:

```text
┌ Open a session in maykr ─────────────────────────────────────────────────┐
│ role       uac      the only one that is opened by hand here             │
│ harness    alpha    the only one that may run it                         │
│ yolo     ‹ off ›    it asks you before what its role may not do          │
│                                                                          │
│ It gets the tab `uac` in the session `maykr` of the mux on workshop. It  │
│ stays until you leave it, also after a report, and mail for the seat     │
│ goes to it.                                                              │
│                                                                          │
│ Shall it be opened?                                                      │
│ y open and go there  esc leave  ↑↓ line  ←→ change                       │
└──────────────────────────────────────────────────────────────────────────┘
```

### The box, on a wide terminal

```text
┌ Open a session in maykr ─────────────────────────────────────────────────────────────────────────┐
│ role       uac      the only one that is opened by hand here                                     │
│ harness  ‹ alpha ›  its role file names gamma, which may not run here                            │
│ yolo     ‹ on ›     its harness checks nothing                                                   │
│                                                                                                  │
│ It gets the tab `uac` in the session `maykr` of the mux on workshop. It stays until you leave    │
│ it, also after a report, and mail for the seat goes to it.                                       │
│                                                                                                  │
│ With yolo on it can do whatever the account it runs under can, also while nobody looks.          │
│                                                                                                  │
│ Shall it be opened?                                                                              │
│ y open and go there  esc leave  ↑↓ line  ←→ change                                               │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Up and down go from line to line, left and right take another choice. Another role brings the harness
and the yolo of its own file. A harness the role file names but that may not run is not proposed, and
the line says why another one is there.

### What came of it

An app was asked: the box goes, and the foot says it. No app was asked: the box stays, for all it
takes to find the session by hand stands in it.

```text
 p Projects  b Beads  w Work  i Inbox 0  v Briefing  S Sessions
 maykr as the daemon has it now
┌ Briefing ────────────────────────────────────────────────────────────────────┐
│ No Briefing is written yet: the UAC writes it.                               │
│                                                                              │
│                                                                              │
└─┌ Open a session in maykr ─────────────────────────────────────────────────┐─┘
┌ │ uac of maykr is open.                                                    │─┐
│ │                                                                          │ │
│ │ not shown  no app is connected to the mux of workshop                    │ │
│ │ where      the tab `uac` in the session `maykr` of the mux on workshop   │ │
│ │ session    uac@maykr  (4:opened:uac@maykr)                               │ │
│ │ mode       started with yolo, on the harness alpha                       │ │
└─│ stays      until you quit it, or run `maykr seat leave uac@maykr`        │─┘
┌ │                                                                          │─┐
│ │ esc leave                                                                │ │
│ └──────────────────────────────────────────────────────────────────────────┘ │
│                                                                              │
│ go  no go                                                                    │
│ hold  none                                                                   │
└──────────────────────────────────────────────────────────────────────────────┘
 uac of maykr is open (alpha, yolo on) · not shown: no app is connected to the
 mux of workshop
 enter open  g go  h hold  G go back  H hold off  c comment  o open a session
```

It was open before the key. What was chosen did not count, and nobody can say how that one runs, so
no line says it. This one the daemon had started by itself:

```text
┌ Open a session in maykr ─────────────────────────────────────────────────┐
│ uac of maykr was open already: nothing was started, and what you chose   │
│ here did not count.                                                      │
│                                                                          │
│ not shown  no app is connected to the mux of workshop                    │
│ where      the tab `uac` in the session `maykr` of the mux on workshop   │
│ session    uac@maykr  (41:r2-comment:uac@maykr)                          │
│ stays      until it reports: the daemon started it by itself             │
│                                                                          │
│ esc leave                                                                │
└──────────────────────────────────────────────────────────────────────────┘
```

A no, in the words of the daemon:

```text
┌ Open a session in maykr ─────────────────────────────────────────────────┐
│ role       pm                                                            │
│ harness    alpha    the only one that may run it                         │
│ yolo       off      it asks you before what its role may not do          │
│                                                                          │
│ Not opened: the role pm is not opened by hand: roles/pm.toml of the      │
│ project maykr has no table [open]. Add one as its last table. It counts  │
│ from the next start of maykrd.                                           │
│                                                                          │
│ o choose again  esc leave                                                │
└──────────────────────────────────────────────────────────────────────────┘
```

### The sessions

```text
 p Projects  b Beads  w Work  i Inbox 0  v Briefing  S Sessions
 all Projects
┌ Sessions · as of 4 s ago, `r` asks again ────────────────────────────────────┐
│ maykr  sentinel bead-4  harbor    asks a question      5 min                 │
│ other  sentinel bead-7  harbor    wants a permission   1 min                 │
│ maykr  uac              workshop  works                 12 s                 │
│ maykr  pm               workshop  is idle                3 s                 │
│ Ended                                                                        │
│ maykr  sentinel bead-3  harbor    exited with code 0                         │
└──────────────────────────────────────────────────────────────────────────────┘

 enter go there  o open a session  r read anew  q quit
```

What waits for somebody is yellow, what has failed is red. "Ended" is a heading. An Arena that is
away and a Project that cannot be read have their own lines below the sessions, and the title names
them, for a long list may not show those lines:

```text
 p Projects  b Beads  w Work  i Inbox 0  v Briefing  S Sessions
 all Projects
┌ Sessions · as of 0 s ago, `r` asks again · without harbor ───────────────────┐
│ maykr  uac  workshop  works      12 s                                        │
│ maykr  pm   workshop  is idle     3 s                                        │
│ harbor does not answer: the arena harbor cannot be reached: the test took it │
│ off the network                                                              │
└──────────────────────────────────────────────────────────────────────────────┘

 enter go there  o open a session  r read anew  q quit
```

A long name keeps its beginning, and the name of a seat keeps its end, too: the bead is what tells
two sentinels apart. What a session does is cut last.

```text
│ a-project-with-a-…  sentinel …eed-1234  workshop  wants a permission   1 min │
│ maykr               uac                 harbor    runs, says nothing         │
```

### The foot

```text
uac of maykr is open (alpha, yolo on) · asked laptop to show it
uac of maykr is open (alpha, yolo on) · not shown: no app is connected to the mux of workshop
uac of maykr was open already · asked laptop to show it
uac of maykr was open already, and ends with its report · asked laptop to show it
pm of maykr is not open: <the reason of the daemon, whole>
Whether uac of maykr was opened is not known.
sentinel bead-7 of other · asking an app to show it…
sentinel bead-7 of other · asked laptop and tablet to show it
sentinel bead-7 of other · not shown: <the reason, whole>
sentinel bead-7 of other · whether an app was asked to show it is not known
No Project is open: choose one with `p`, then open a session of it.
```

## The keys

| Key | Where | What it does |
|---|---|---|
| `o` | every view | the box, for the open Project; among Projects and Sessions for the Project of the line |
| `S` | every view | all sessions |
| Enter | Sessions | has an app asked to show the session of the line |
| `r` | every view | reads everything anew; the sessions only while they are on the screen |
| up, down, `j`, `k` | in the box | the line; past the last line the text |
| left, right | in the box | another choice; behind the last comes the first |
| click | in the box | goes to a line; a second click changes it |
| `y` | in the box | opens and goes there; it counts only when the text was read to its end and the daemon answers |
| `o` | in the box | after a no or a lost answer: back to the choice; when nothing could be chosen: asks again |
| Esc | in the box | leaves it; not while an opening is on its way |

`u` does nothing any more. While a box is there no key reaches the view, `q` neither.

## The command line

```text
$ maykr open
openings[2]{role,arena,harness,harnesses,yolo}:
  uac,workshop,alpha,alpha|beta,on
  pm,workshop,beta,beta,off
help[2]:
  Run `maykr open <role>` to open one, or to go to it when it is open
  Add `--harness <name>` or `--yolo on|off` to open it otherwise than its role file says

$ maykr open uac
result: uac of maykr is open · asked laptop to show it
seat: uac@maykr
arena: workshop
session: "4:opened:uac@maykr"
opened: true
harness: alpha
yolo: on
help[2]:
  It is the tab `uac` in the session `maykr` of the mux on workshop
  Run `maykr seat leave uac@maykr` to end it; it ends too when you quit its program

$ maykr open uac --yolo off        (it is open)
result: "uac of maykr was open already · not shown: no app is connected to the mux of workshop"
...
opened: "false (no-op: one was open already, and what you chose now counted for nothing)"

$ maykr session switch sentinel@maykr/maykr-7
result: sentinel maykr-7 of maykr · asked laptop to show it
seat: sentinel@maykr/maykr-7
arena: harbor
session: "41:r4-assign:sentinel@maykr/maykr-7"
help[1]: It is the tab `sentinel maykr-7` in the session `maykr` of the mux on harbor

$ maykr seat open                  (exit 2)
error: "unknown command \"seat open\""
help[1]: Run `maykr open uac`: it took the place of `maykr seat open`
```

- The first line, `result:`, is for a person. The fields below are for whoever goes on from there.
  `--json` prints the answer as it came.
- "Not shown" is exit 0: the session is open, and the answer says where.
- A choice without a role (`maykr open --yolo off`) is a usage error, and so is another word than `on`
  or `off`. Else it would be dropped in silence.
- When the session is not shown, `session switch` names `maykr session show <what was typed>`.
- `no_seat` after `open` names `maykr open`, and so does `no_harness`.

## Decided

- What an app was asked is said, never that it shows anything: "asked laptop to show it".
- The browser sends the harness and the yolo that were on the screen, always. The role file may have
  changed since, and what the Slayer said yes to is what he read. The command line sends only what
  was typed.
- When the answer to an opening is lost nobody knows whether it runs. The box says so and offers `o`:
  a session that is open is not opened twice, so asking again costs nothing.
- `openings` and the opening go the way of the writes, so they do not wait behind a slow read.
- The sessions are asked for on entry, after an opening, after a jump and with `r`. Only while the
  view is on the screen, and never by the clock. How old the list is counts from the question, not
  from the answer: a look may take seconds. While it is asked for again the old list stays and the
  title says "asking again…".
- What is chosen in the list is chosen by its id. A session that comes or goes moves no choice.
  When the chosen one itself is gone, none is chosen (see "Review").
- A second Enter on the same line sends nothing while the first is on its way. An answer about a
  session the Slayer has left for another one is not said.
- While the daemon cannot be reached no session is shown, as with everything else in the browser. A
  message stays then: it may be the only word on what the last key did.
- A name from outside (an app, a role, a harness) goes through the same filter as every text, so none
  can move the cursor.

## Decided (please confirm)

1. **`maykr seat open` is gone at once**, with no alias for one version. Its error names the new
   command, with and without `--help`. The old words opened the role `uac` and nothing else, and no
   guide, role file or script of the repository names them now.
2. **The box goes when an app was asked, and stays when none was.** Asked is all anybody knows. Whoever
   comes back finds the view, and the line at its foot.
3. **Only `y` opens.** Enter in the box does nothing, as in the box for steering.
4. **The view has the key `S` and stands last among the tabs.** `s` was taken in Beads. The browser
   still starts in Beads. For a browser that is always open, Sessions may be the better first view: it
   is one line to change, and a look at the start costs every Arena its time.
5. **The commands that open or switch are marked `(Slayer only)`** where an agent may read the hint
   (onboarding, `session show`).
6. **`maykr seat take` stays**, but no guide and no onboarding names it any more.
7. **The order in the list is the daemon's**, by who waits and not by Project.

## Open

- **An always-open browser shows an old list.** Nothing asks for the sessions by the clock, as decided.
  A cheap way out is to ask when the terminal gets the focus: the terminal tells a program so, and it
  happens only when somebody looks. Not built, nobody asked for it.
- A seat taken by hand (`seat take`) is in no list: the daemon does not list it. `session switch` finds
  it and answers that the Slayer sits in that terminal.
- Until `daemon` is in, `sessions` fills no `problems`: one Project that cannot be read refuses the whole
  list. The view says why and has nothing else to show. The lines for such a Project are built and
  tested.
- Until `daemon` is in, every role but the coordinating one is refused after the `y`. The box says so in
  the daemon's words.
- How a session runs that was open before is known to nobody (`started` is missing). To say it, the
  ledger has to hold the choice (`docs/build/iface.md`, for `daemon`).
- Beads and a bead's page have more keys than fit on 80 columns. `o` is named where it fits, and in the
  README. The `?` page that would name all was cut.
- The line of `maykr-hud/src/main.rs` that asks for the terminal's name is still covered by no test.

## Where the design and the code disagreed

The landed code won in each. So did the cuts of the critic (no timer, no `runs`, no `?`, no "N wait").

- **`Opens` has other cases than the design's.** `Unknown` (what can be opened was not told) and `Nothing`
  (no role is opened by hand) are cases of their own, for each says something else and offers another
  key. `Failed` always has the choice.
- The design's `Failed` asks again with `o` at once. Here `o` goes back to the choice, where it stood,
  and `y` sends it: the next try may need another harness.
- The design's box knows that a session is open already and offers no choice then. That was cut (`runs`).
  So the box may offer a choice that does not count, and the answer says that it did not.
- The view says "is idle" and "works", not the bare words of the wire. A word it does not know is
  printed as it came.
- The foot separates what happened from what an app was asked with ` · `, as the title of a review
  does.
- **The first line of the command line is `result:`.** The design has the fields `opened` and `shown`.
  A line for a person has to say both at once, and `shown` would say what nobody knows. `opened` is
  there as before.
- `session show` names the way to the session. The design does not ask for it. It is the one place where
  one has a session before him and is not there.
- The words for a seat, for several names and for an answer stand twice, in the browser (`words.rs`) and
  in the command line (`opening.rs`), about 25 lines. Their one place would be `maykr-client`, which both
  use and which is not in the list of this package.
- `tests/hud/steers.rs`: the terminal of `a_long_preview_is_read_to_its_end_before_the_yes_counts` has 12
  lines and not 16. In a box the same text has more room than it had, and it has to be longer than its
  place for the test to say anything.

## Mended on the way

- **Without an open Project the view of all Projects was taken off the screen** (`hud.rs`, `found`).
  Whenever the Projects were read anew (with `r`, or when the daemon was back) and none was open, the
  browser went to the Projects. That is right for the beads of one. The Inbox had it before this
  package. Both stay now, and the only Project is opened beneath them.
- **A box took the text beneath along.** Both shared one number for how far the text was moved
  (`scroll`). Each has its own.

## Tested

On `43c9046`. After it only this note changed.

| Check | Exit | What it says |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo test --locked -p maykr-hud -p maykr-cli` | 0 | 371 passed: 246 of the command line, 125 of the browser |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 3777 passed, 0 failed |
| `sh scripts/rehearsal.sh` | 0 | 7 scenes and the demo |

- Every test the plan names was seen red before its code. By package of work: the boxes 8, the opening 33, the
  sessions 25, the command line 44, the view that was taken away and the browser's help 4.
- **Then a fault was put into each new rule, 172 one at a time**: the browser 122, the command line 50.
  150 were noticed at once. 22 got by, 20 and 2: the code was right, and no test held it. Each has a test now, was
  planted again and is noticed.
- Every screen is read as drawn text, on 80 columns and on 120, with long names. The box, at each of its steps, and
  the view are drawn once in sizes from 1 by 1 to 300 by 90.
- The help and the usage errors of the command line were read by hand from the built program, with an empty
  environment and a throwaway home. No daemon was asked.
- **One of my own tests could hang** (`maykr-cli/tests/binary.rs`,
  `an_opening_and_a_switch_tell_the_daemon_their_terminal`), found while the faults ran at a load above 25. A
  listener takes its socket file with it when it goes, and four rounds shared one directory. Reproduced with a delay
  of 5 ms, mended with a directory for each round. Whoever writes a test with `Listener::bind` in a thread: join it,
  or give it a directory of its own.
- No new test runs a real tool or waits on a clock, so none needs the mark `full check` that `main` has by now.
- Not covered: the line of `maykr-hud/src/main.rs` that asks for the terminal's name, and any real app.

## Outside the file list

Each because a check was red without it.

- `maykr-daemon/roles/uac.toml`, line 47, a comment: the words `(maykr seat open)` are gone. A test of the
  command line holds that a shipped role file names only commands that exist. The file of the PM in
  `b-daemon` names none there either.
- `adapters/harness-claude/tests/exit.rs`, one line: it opens the seat with `open uac`.
- `adapters/maykrd/tests/rehearsal.rs`, the scene
  `the_slayer_opens_the_uac_from_the_browser_and_mail_reaches_it`: the key is `o`, two texts of the
  screen are the new ones, and the shell says `open uac`. Nothing else of the scene or the stage was
  touched.

## For the packages that come next

`daemon`

- No field and no verb was missing in the wire.
- `maykr-daemon/tests/roles.rs` has its own list of the commands a prompt may name. `open` is not in it.
  Whoever lets a role file name `maykr open` adds the word there.
- The browser's and the command line's tests hold before and after your change: where they need a
  refusal they set it themselves (`Factory::refuse` in `maykr-hud/tests/hud/main.rs`).
- Tried in a scratch clone: `main` (`03c7e42`), then `b-daemon` (`e20055a`), then this branch. It meets no
  conflict with either, and the tests of `maykr-hud` and `maykr-cli` pass on the three together: exit 0,
  366 passed, 5 left for the full check. `b-daemon` and `main` meet in one place,
  `adapters/maykrd/tests/far.rs`: the test has `main`'s mark and `b-daemon`'s new name. No rehearsal was
  played on that tree.
- Three comments still say what your change ends: the doc of `SeatOpen::role` in
  `maykr-api/src/request.rs` ("the daemon opens no other yet"), and "said that they show it now" on
  `ShownView::Yes` (`maykr-api/src/response.rs`) and `Switched::Yes` (`maykr-core/src/mux.rs`). An app was
  asked, no more is known.
- A reason of yours is printed whole, at the foot, in the box and in the shell. Word it so that it can
  stand after "pm of maykr is not open: ".

`rehearse`

- **To play `o`:** `browser.press('o')`, then wait for `Open a session in <project>` and `Shall it be
  opened?`. `openings` was asked by then and `seat_open` was not. Down and Right change the choice.
  `browser.press('y')` opens.
- **No app is connected on the stage.** So the box stays after the `y` and says `not shown  no app is
  connected to the mux of <arena>`. Its first line is `uac of <project> is open.`, and the mode is
  `started with yolo, on the harness <name>`. `Esc` leaves it, and the foot repeats the answer in one line.
  With an app the box would be gone, and the foot would say `asked <app> to show it`.
- **To play Enter:** `browser.press('S')`, wait for the id of the bead or the name of the seat, move with
  Down, then `Enter`. The foot says `<seat> of <project> · not shown: no app is connected to the mux of
  <arena>`. It is an answer and no error. The daemon's log has `session_switch` once.
- The list is asked for on entry and with `r` only. A scene that waits for a session to appear has to press
  `r`, and not in a tight loop: each look asks every Arena.
- The screen of the stage is 200 by 60, so a box is 100 columns wide and its lines are cut there. Look for a
  short piece of a sentence, or join the lines.
- To look at with a real app, once: `o` and `y` from the laptop; the box is gone and the app stands on the
  tab; back in the browser the foot still says what was asked. Enter on a session of a second Arena. A jump
  while no app is there. The dim view beneath a box, in the terminal's own colours.

`allowed`, `room`

- The box and `maykr open` take their harnesses from `openings`. A second harness shows up with its arrows
  as soon as the daemon names it. Nothing here knows a harness by name.
- When the harness of the role file may not run, the browser proposes the first that may and says so.
  The list of `maykr open` names it: "name another with `--harness alpha`". Put the reason into
  `MayOpen::refused`: `seat_open` answers with it.

## Wording for PLAN.md

The entry of `iface` under step 16 has an "Open" that is done: "The command line and the browser ask for the
role `uac` by that name until package `surfaces`." The entry of the package:

      Done, package `surfaces`: the Slayer chooses what he opens, sees every session and goes to any of them,
      in the browser and in the shell. Notes: `docs/build/surfaces.md`.
      Decided: `o` in the browser opens a box with the role, the harness and yolo, as the role file proposes
      them; `y` opens it. `u` is gone. `maykr open [<role>]` takes the place of `maykr seat open`, whose error
      names it. There is no alias.
      Decided: the view Sessions (`S`) has every session the daemon knows, of all Projects. Enter goes there, and
      so does `maykr session switch`. The view is asked for when somebody looks and never by the clock. Its title
      says how old it is and what is missing in it.
      Decided: a surface says which app was asked, and never that it shows anything. That none was is an answer
      with its reason, and exit 0.
      Decided: what lies over a view is a floating box, and fills the screen only on a small terminal. The view
      beneath stays where it is.
      Open: for a browser that is always open the list of the sessions could be asked for when its terminal gets
      the focus.

Two older entries name the old command. Step 13, on `open`: after "(`maykr seat open`, `u` in the browser: ...)"
add "(since package `surfaces`: `maykr open uac`, `o`)". Step 16, point 3, stands as it is.

## Wording for MANIFEST.md

- "How the Slayer interacts", first sentence. For "Mostly in a beads browser, rarely in a harness session"
  write: "Mostly in the HUD, a browser of the work and of every session. From there the Slayer opens a session
  and goes to it."
- The same table, a new row after "Conversation": "Session | Slayer → a session of a role | opened and chosen in
  the HUD or with `maykr open`; an app of the Slayer's is asked to show it".
- "The beads browser reads and writes only through the daemon": stands.

## The browser's README

`crates/maykr-hud/README.md` is in the list of this package and is written: the keys, "Opening a session" and
"All sessions".

## Review

A second pair of eyes tried to break the package. `main` (`03c7e42`) is merged in. It met no conflict.

### Broken, and mended

Each with a test that was red before, one commit each.

| Where | What was wrong | The test |
|---|---|---|
| `hud.rs`, `session_at` | The chosen session was gone after a new look, and the choice fell to the first line. Enter then sent the app to a session nobody had chosen. Now none is chosen, Enter says so, and the next arrow chooses the first. The end of `a_session_that_comes_or_goes_does_not_move_the_choice` held the old way and was changed. | `a_choice_that_is_gone_is_no_other_one` |
| `ui/sessions.rs`, `without_its_middle` | A bead id of wide characters was cut to twice its room and pushed the line aside. | `names_of_wide_characters_break_no_line` |
| `ui.rs`, `fit` | Characters that are wider together than alone were counted too narrow. In a debug build the browser ended with a subtraction overflow. | the same, second name |
| `ui/opening.rs`, `meaning` | Two harnesses that differ only behind the cut looked the same, and `y` took one of them. The text names a harness whole when its line cuts it. | `a_harness_whose_name_is_cut_is_named_whole_before_the_yes` |

### Tried, and right

- Keys, answers, lost answers and time in thrown orders, sixty runs of 150 steps: no opening without a `y`, none
  but the one on the screen, no jump without Enter, and nothing that waits for ever. Six runs of 100 steps stay
  (`tests/hud/orders.rs`).
- A box that gets smaller while it is open takes no yes. No printable key but `y` opens, nor Enter, Tab, Backspace,
  Delete, Insert or F1. A pasted `y` does not either, and `yy` opens once.
- Of five hundred sessions the chosen one is on the screen.
- The command line from the built program, with a throwaway home and no daemon: the old words with flags, a role and
  `--json`; flags that are doubled, empty, without a value or without a role. Wrong lines end with 2, a daemon that
  is not there with 1.
- The three files outside the list: a comment, one line, and the words of one scene. As small as said.
- No new test needs the mark of the full check: none runs a real tool, waits on a clock or starts hundreds of
  processes.

### Open

- **For the Slayer: Esc does not leave the box while an opening is on its way.** A daemon that says nothing holds it
  for up to 110 s (`CLIENT_WAIT`). Only Ctrl-C leaves, and it ends the browser. Steering and writing do the same,
  so it was not changed here.
- `sh scripts/rehearsal.sh` was red once, after its seven scenes had passed: `demo.test: after a normal end: process
  24112 still runs`. The process was gone when it was looked for. The same tree passed the second time. This
  branch changes neither the demo nor the stage. The cause is not known. It is not one of the known flakes.

### Checks

On tree `52a4e4d` (commit `793adbd`), one after the other. After it only this note changed.

| Check | Exit | Tests |
|---|---|---|
| `sh scripts/check.sh`, first run | 1 | 3298 passed, 0 failed, 643 left out. Red for five `symbols.o` in `target/debug/deps`, left by a linker that was cut off before the review. Those five directories were removed. |
| `sh scripts/check.sh --full` | 0 | 3941 passed, 0 failed; 90 lines "not run" for want of a second host, a tool or a switch, and these count as passed |
| `sh scripts/rehearsal.sh`, first run | 1 | 7 scenes passed, `demo.test.sh` red, see "Open" |
| `sh scripts/check.sh`, second run | 0 | 3298 passed, 0 failed, 643 left out |
| `sh scripts/rehearsal.sh`, second run | 0 | 7 scenes passed, `demo.test.sh` ok |
