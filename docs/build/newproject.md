# Build: newproject

A repository becomes a Project from the browser: the Slayer chooses a path and a few settings in the
HUD, and the rest of the onboarding happens in a session the daemon opens for it. Branch
`b-newproject`, begun on `1c7d2cd`: `main` (`a6781ba`) with the packages `guard2` and `pieces` as they
were built. Their reviewed heads, `5cfbc7c` and `972fefd`, are merged in (`1ba0d86`); the merge met no
conflict. For the owner the same is told in `docs/port/newproject.md`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What they
should get is at the end. The names in the drawings are made up. In the tests they are those of the
test kit.

## What was built

- **One look at a path** (`maykr-core/src/checkout.rs`: `Checkout`, `Layout`, `Remote`, `OldStore`, and
  the facade `Checkouts`). It says whether the path is in a git checkout, which layout it has, its
  remotes, the main line, the repository on the forge, the files that hint at a check, and whether an
  old bead store is there. It has a contract of eleven cases (`maykr-testkit/src/checkouts_contract.rs`),
  a fake, and one real adapter, `adapters/checkout-git`: one script of plain `/bin/sh` and `git`, run
  on the Arena through the same `ArenaExec` the daemon reaches its Arenas with. It runs no program of
  the repository and writes nothing.
- **`maykr onboard` shares it.** The reading of a checkout that `maykr-client` had is gone
  (`maykr-client/src/checkout.rs` keeps the key and the address). The CLI looks with the same adapter,
  on its own device.
- **Three verbs of the API, all the Slayer's** (`maykr-api/src/api/onboard.rs`): `onboard_look`,
  `onboard_open`, `onboard_close`. The look answers with the checkout and what is proposed for it:
  key, remote, base, old beads, harness, yolo, and what is in the way. An opening looks again itself:
  it trusts nothing the asker saw.
- **The onboarding session** (`maykr-core/src/onboarding.rs`). It has the seat address
  `onboard@<key>` and the summon `0:onboard:onboard@<key>`, so every surface that lists sessions lists
  it, and it holds no seat: no token is minted, no claim is made, no bead is its work. The launcher
  gives it a first text of its own (`Run::first`) in the place of what a seat is told.
- **What the daemon keeps of it**: one record per key behind the facade `Onboardings`, with a contract
  of five cases, a fake and the adapter `FileOnboardings` (`<state>/onboarding/<key>.json`, mode 0600). Between two
  beats, once per rhythm, the daemon looks after them (`Api::tend_onboardings`, from `Daemon::tidy`).
- **What it runs with** (`adapters/maykrd/src/onboard.rs`, `maykr-daemon/src/files.rs`): the harness
  and the rights of the coordinating role maykr ships, in the checkout itself, with the
  guard, with the shims first on its `PATH` and the directory of the daemon's store tool behind them.
- **The box "New Project"**, key `n` (`maykr-hud/src/onboard.rs`, `ui/newproject.rs`), and `x` in the
  view Sessions, which ends the onboarding session of the line after a `y`.
- **`maykr onboard open <path>`** and **`maykr onboard close <key>`** (`maykr-cli/src/onboarding.rs`).
- **The guide `onboard`**, rewritten for the session and still right for an agent opened by hand.
- **One scene of the rehearsal** and a repository to try in the demo.

## The screens

### The box asks for the path, on 80 columns

```text
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ▏                                                             │
│                                                                          │
│ The checkout of the repository that shall become a Project, on the Arena │
│ the daemon onboards in. `~` is your home there. The daemon looks at it   │
│ and changes nothing.                                                     │
│                                                                          │
│ Where is the checkout?                                                   │
│ enter look  esc leave                                                    │
└──────────────────────────────────────────────────────────────────────────┘
```

Every key is a letter of the path here. Left, Right, Home, End, Backspace and Delete do what they do
elsewhere. A paste goes where the cursor is, without its line ends. With the control key: `a` and `e`
go to the ends, `b` and `f` one step, `d` takes the letter under the cursor, `w` the last part, `u`
and `k` all of one side.

### A path that is nothing

```text
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ~/work/nothing▏                                               │
│                                                                          │
│ The checkout of the repository that shall become a Project, on the Arena │
│ the daemon onboards in. `~` is your home there. The daemon looks at it   │
│ and changes nothing.                                                     │
│                                                                          │
│ there is no /home/tester/work/nothing on the arena ganymede              │
│ enter look  esc leave                                                    │
└──────────────────────────────────────────────────────────────────────────┘
```

### What was found, on 80 columns

```text
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ~/work/widget                                                 │
│ key        wd            what the ids of the old beads begin with        │
│ remote   ‹ origin ›      git@forge.example:acme/widget.git               │
│ base       trunk         as the checkout says                            │
│ arena      ganymede      the only one the daemon onboards in             │
│ old beads‹ bring them ›  as `maykr onboard --adopt-from` does            │
│ harness  ‹ agent ›                                                       │
│ yolo     ‹ on ›          its harness checks nothing                      │
│                                                                          │
│ /home/tester/work/widget is a plain clone of acme/widget on              │
│ forge.example. Found there: Cargo.toml. An old bead store is in it (its  │
│ ids begin with `wd`, 12 beads in its last export).                       │
│                                                                          │
│ The session gets the tab `onboard` in the session `wd` of the mux on     │
│ ganymede and works in the checkout itself, not in a worktree. It holds   │
│ no seat: every `maykr` command it runs is yours. The Project comes to be │
│ only by its `maykr onboard … --apply` on your yes: until then nothing is │
│ kept.                                                                    │
│                                                                          │
│ With yolo on it can do whatever the account it runs under can, also      │
│ while nobody looks.                                                      │
│                                                                          │
│ Shall the onboarding session be opened?                                  │
│ y open and go there  enter type  esc leave  ↑↓ line  ←→ change           │
└──────────────────────────────────────────────────────────────────────────┘
```

A line with `‹ ›` has more than one choice. The word after a value says where it comes from, in
yellow where it is a guess: `nobody names one: this is assumed` for a base no one names, `its name;
the old ids may begin otherwise` for a key beside an old store whose files do not say what its ids
begin with.

### It is open, and no app was asked

```text
┌ New Project ─────────────────────────────────────────────────────────────┐
│ The onboarding session of wd is open.                                    │
│                                                                          │
│ not shown  no app is connected to the mux of ganymede                    │
│ where      the tab `onboard` in the session `wd` of the mux on ganymede  │
│ works in   /home/tester/work/widget                                      │
│ session    0:onboard:onboard@wd                                          │
│ mode       started with yolo, on the harness agent                       │
│ stays      until its last step, `maykr onboard close wd`. `x` among the  │
│            sessions (`S`) ends it, too.                                  │
│                                                                          │
│ esc leave                                                                │
└──────────────────────────────────────────────────────────────────────────┘
```

With an app the box goes, and the foot says the same in one line.

### Ending one, from the view Sessions

```text
┌ End the onboarding session of wd ────────────────────────────────────────┐
│ Its program is stopped and its tab closes. Nothing of the session is     │
│ kept. A Project it has made stays; one it has not made yet is not made.  │
│                                                                          │
│                                                                          │
│                                                                          │
│                                                                          │
│ Shall it be ended?                                                       │
│ y end it  esc leave                                                      │
└──────────────────────────────────────────────────────────────────────────┘
```

## The keys

| Key | Where | What it does |
|---|---|---|
| `n` | every view | opens the box "New Project". Named on the key lines of Projects and Briefing |
| Enter | the path | has the daemon look |
| Up, Down | the box | another line; a path that was changed takes what was found away |
| Left, Right | a line with `‹ ›` | another choice; another Arena is looked at at once |
| Enter | key, base | types in the line; Enter again ends it, and has a new key looked at |
| Esc | while typing | takes back what was typed in the line |
| `y` | the box, not while typing | opens the session and asks an app to show it; for a checkout that is being onboarded already it goes to that session |
| Esc | the box | leaves; nothing is kept |
| `x` | Sessions, on an onboarding session | asks whether to end it; `y` ends it |

`y` counts only when the text of the box was read to its end, the daemon answers, and nothing is in
the way. `x` on a session in a seat says that it ends with `maykr seat leave`.

## The command line

    maykr onboard open <path> [--key <key>] [--remote <name>] [--base <branch>] [--arena <name>]
                              [--harness <name>] [--yolo on|off] [--no-old-beads] [--apply]
    maykr onboard close <key>

Without `--apply` it is the look with what was chosen laid over it, and nothing opens:

```text
onboarding: "preview: nothing was opened"
arena: ganymede
checkout: /home/tester/work/widget
layout: a plain clone
key: wd
remote: origin
address: "git@forge.example:acme/widget.git"
remotes[2]{name,address}:
  fork,"https://forge.example/me/gadget.git"
  origin,"git@forge.example:acme/widget.git"
base: trunk
old_beads: "yes, from the old store in /home/tester/work/widget (its ids begin with `wd`, 41 beads in its last export)"
harness: alpha
harnesses: alpha|beta
yolo: on
help[3]:
  Show this to the Slayer. On their yes run `maykr onboard open /home/tester/work/widget --apply`
  Choose otherwise with --key <key>, --remote <name>, --base <branch>, --harness <name>, --yolo on|off, --no-old-beads
  The session opens as the tab `onboard` in the session `wd` of the mux on ganymede, and follows `maykr guide onboard`
```

What is in the way stands under `problems`, all of it at once, and then no command with `--apply` is
offered. The path is absolute or begins with `~`: a relative one would mean the directory of the
shell, which the daemon does not know. With `--apply`:

```text
result: "the onboarding session of wd is open · not shown: <why>"
key: wd
arena: ganymede
session: "0:onboard:onboard@wd"
checkout: /home/tester/work/widget
opened: true
harness: alpha
yolo: on
```

A second `--apply` for the same checkout opens nothing, says `opened: false (no-op: …)` and goes to
the one that is open. `maykr onboard close` twice is once. Both verbs are refused in a Session, by the
daemon: a token of a seat is not the Slayer.

## Decided

- **The session holds no seat** (the Slayer, 2026-12-26: no trust model for now). Its `maykr` commands
  are the Slayer's, by the login of the device, exactly as in an agent opened by hand. The guide holds
  it to "you show a preview, and only the Slayer applies a go". When a trust model comes, every step
  of this session that only the Slayer may do becomes a confirmation in the HUD.
- **The Project comes to be by the session's `maykr onboard … --apply` alone.** The box and
  `onboard_open` declare nothing and write no file of configuration. So a box that was left, and a
  session that ended early, leave nothing behind.
- **How the daemon keeps a session that belongs to no Project.** The mux has it, under the summon
  `0:onboard:onboard@<key>`: that is what lists it, goes to it and stops it. Beside it one record per
  key says which checkout it is for, so that one checkout has one session and one key one checkout.
  Between two beats the daemon looks after the records: a session that ended is forgotten with its
  record; one that is not listed any more gets the 90 seconds every session gets, and is then stopped
  and its record removed. After the `--apply` the key is a Project's, and every list shows the session
  with it: nothing has to be moved.
- **How it ends.** The plain way is the agent's last step, `maykr onboard close <key>`, which the
  first text and the guide name. Quitting the program, closing the tab, `x` in `S` and the same
  command from the Slayer's shell end it too. Each leaves nothing of it.
- **One look, shared.** `maykr onboard`, `maykr onboard open` and the box read a checkout by the same
  function, behind one facade.
- **The key proposed** is what the ids of the old store begin with, when a file of the store says it,
  else the name of the repository. A key that is taken, or a name that is no key, is said and not
  bent.
- **A repository without a remote is refused**, with the reason. So is a bare repository without
  worktrees.
- **Nothing else is asked in the box**: no check, no secrets, no alarms.
- **The old tool reaches the session through the `PATH`.** In a session the daemon started the shims
  stand first. A shim hands a call on when its session has no token, so the tool is found when it
  stands anywhere behind them: the directory of the daemon's own store tool is the last entry of the
  session's `PATH`. The rehearsal goes this way with the real programs, also since the review of
  `pieces` has the tool run with a closed environment.
- **The repository's own instruction files are changed on a branch**, shown as a diff first, and never
  pushed without a yes for that push.

## Decided (please confirm)

1. **`n` is the key**, in every view, and `x` among the sessions ends an onboarding session. `n` is
   named on the key lines of Projects and Briefing only: on 80 columns the others are full.
2. **The verbs are `maykr onboard open <path>` and `maykr onboard close <key>`**, beside the
   `maykr onboard` that declares.
3. **With `.bare` and worktrees beside it the session works in the directory around them**, not in one
   worktree: none of them is the repository's main line for certain.
4. **The look asks the remote for its main line only when the checkout does not say it**, once, for at
   most five seconds, and the whole look on the daemon's own host may take twenty. Meanwhile the
   daemon answers nobody else.
5. **The session runs as the coordinating role maykr ships**: its harness, its rights, yolo as the box
   says. With yolo off it may read without asking and asks for everything else. The model and the tier
   of that role are not used: the harness's own default is.
6. **The guard is as strict in the Slayer's own checkout as in a worktree**: what it refuses elsewhere
   it refuses here, and the session asks.
7. **`git` stays the Slayer's in that session**: the credentials a seat's session is given for the
   forge are left out.
8. **A session that is closed while its tab is hidden keeps its record** until the 90 seconds are
   over, so that a tab that comes back is still the one session of its key.
9. **The refusal in a Session is the daemon's**, not the command line's: a Session's token is no
   Slayer's. The command line sends the request and prints the refusal.
10. **The guide names `AGENTS.md` and "the file of that kind your harness reads"**, and "the tool of
    the old store": the check of backend names does not let a guide name a harness or a tool.
11. **A key that was typed and not looked at is taken back** when the line is left with Up or Down.
    Only Enter has the daemon look.
12. **A store whose files do not say what its ids begin with gets the repository's name as the key
    proposed**, and the box says so. The daemon runs no tool to find out.
13. **In the launcher the session's bead is the word `onboarding`**: the launch file needs one, and
    no bead is its work.

## Open

- **A store of the current tool names neither its prefix nor its beads in a file.** The look then
  says only that a store is there. The demo and the rehearsal write an export beside it, as an older
  store has one. Whether the look should read the store's own configuration instead needs a look at a
  real one, which this package may not take.
- **The login on a far Arena.** The session is the Slayer by the login file in its home. Where the
  daemon trusts its own host nothing is needed; elsewhere `maykr login` has to be done on that device
  first, and `maykr` and the old tool have to be on the `PATH` there. Not run against a second host.
- **The harness's own trust in the checkout's directory** is the harness's business. A real harness
  was never started here.
- **No `SSH_AUTH_SOCK` for the question to the remote.** A remote that needs an agent for its key
  does not answer the look, and `main` is assumed, in yellow.
- **The key cannot be changed inside the session.** The mux session and the record have it as their
  name.
- **The words of a refusal for a harness that may not run** speak of "the role onboard", which is no
  role file.
- **A click in the box** has no test: the lines are chosen with the keys.
- **`maykr-hud/src/terminal.rs`**, the one line that hands a key with the control key on, has no
  test: it is the terminal's side.
- **The composition in `adapters/maykrd/src/onboard.rs` has no test of its own.** The scene of the
  rehearsal holds it (see the faults below).
- **Several repositories at once, a group under one coordinator, hosts beyond the role's Arena and
  schedules** are not built (`docs/port/newproject.md`, "Not built").

## Tested

On `1ba0d86`, the merge of the reviewed `guard2` and `pieces`. After it only this note changed. Each
check was run alone, with the real store tool and the real guard tool named in `MAYKR_TEST_BD` and
`MAYKR_TEST_DCG`.

| Check | Exit | What it says |
|---|---|---|
| `sh scripts/check.sh` | 0 | 3648 passed, 0 failed; 705 are left to the full check |
| `sh scripts/check.sh --full` | 0 | 4353 passed, 0 failed, none left out; 94 said they did not run, each for a tool or a second host that was not named |
| `sh scripts/rehearsal.sh` | 0 | 11 scenes passed, the one of this package among them, and the test of the demo |

Before the merge, on `08c2106`, `sh scripts/check.sh` ended with 0 (3636 passed). The full check
hung there in a test of `pieces` that waits for an interrupt, which its review mended; that run was
ended by its process numbers.

- **Test first, and where not.** The look (core, contract, fake, adapter), the launcher's first text,
  the record, the box and the guide each had their failing test before their code. Not so: the tests
  of the API's three verbs and of the two commands were written before the code and first run after
  it; the stand-in's part, the stage's made-up clone and the scene were written together, and the
  scene failed first for a real reason (a store that names no prefix).
- **Then a fault was put into each rule, 38 one at a time**: the look's script 2, the API 11, the
  core 2, the daemon 3, the command line 2, the guide 3, the browser 12, the composition 3 (those
  through the scene of the rehearsal). 32 were noticed at once. 6 got by: the code was right, and no
  test held it. Each has a test now, was planted again and is noticed: a remote that is asked without
  a limit; `--no-old-beads` with `--apply`; the terminal an onboarding is asked from; an answer to a
  look nobody waits for; `y` while the daemon is away; the guard taking the Slayer's checkout for the
  session's own. One more test was written before its fault was planted: that `git` in the session is
  the Slayer's.
- The box is read as drawn text, on 80 columns in five states and on 120.
- The scene `the_slayer_brings_a_repository_in_and_its_onboarding_session_does_the_rest` runs the
  real `maykrd`, `maykr`, `maykr-hud`, shim, store tool and guard tool, a private mux server and the
  stand-in in the harness's place: a made-up clone with an old store of three beads, the look from the
  shell, the refusals, the box, the session in the clone with no token, the preview, the check, the
  one `--apply`, the three old beads in the new Project, the word to agents on a branch and nothing
  pushed, the status card, the session ended by its last step and nothing kept, and `o` opening the
  UAC of the new Project.
- New tests marked `full check`: nine, each because it runs the real `git`. Eight are in
  `adapters/checkout-git/tests/look.rs`, one in `maykr-cli/tests/binary.rs`.
- Not covered: a real harness, a second host, a real repository, a click in the box, and the one line
  of `terminal.rs`.

## Outside the file list

`guard2` and `pieces` were under review while this was built. What was changed in files they wrote,
each because this package needed it:

- `maykr-cli/src/onboard.rs` (74 lines in, 65 out): the reading of the checkout went to the shared
  look. What the command prints is the same; its tests in `tests/cli/onboard.rs` and `adopt.rs` got
  the made-up checkouts of the test kit.
- `maykr-daemon/src/files.rs`, `launch.rs`: `files::onboard` and `Run::first`. Nothing a seat's
  session is started with changed.
- `adapters/maykrd/src/seats.rs`, `rest.rs`: the place of a session in a checkout that is given, and
  the composition of `Onboardings` and the looks.
- `maykr-api/src/request.rs`, `response.rs`, `api.rs`: the three verbs and their answers.
- `maykr-cli/src/commands.rs`, `main.rs`, `render.rs`, `lib.rs`: the two commands.
- `adapters/maykrd/examples/standin.rs`, `tests/rehearsal.rs`, `tests/stage/mod.rs`,
  `examples/demo.rs`, `scripts/demo.sh`, `scripts/demo.test.sh`: the scene and the path to try.
- `adapters/harness-claude/tests/exit.rs`, `maykr-daemon/tests/*.rs`, `maykr-cli/tests/binary.rs`,
  `maykr-api/tests/api/main.rs`: a field more in a struct, and the new cases.

## Wording for PLAN.md

Under step 12f, "Onboarding a Project from its checkout", the "Open: the session that onboards
becomes the UAC of the Project" stands. A new entry after it:

      Done, package `newproject`: a repository becomes a Project from the browser. `n` asks for a path
      on the Arena; the daemon looks at it and proposes key, remote, base, Arena, old beads, harness and
      yolo; `y` opens an onboarding session in the checkout, which follows `maykr guide onboard` with
      the Slayer. The same from the shell: `maykr onboard open <path>`, `maykr onboard close <key>`.
      Notes: `docs/build/newproject.md`, `docs/port/newproject.md`.
      Decided: the onboarding session holds no seat. Its commands are the Slayer's, as in an agent
      opened by hand. With a trust model every step of it that only the Slayer may do becomes a
      confirmation in the HUD.
      Decided: the Project comes to be only by the session's `maykr onboard … --apply`. Until then the
      daemon keeps one record of the session and nothing else, and a session that ends leaves nothing.
      Decided: one function looks at a checkout, for `maykr onboard` and for the daemon (facade
      `Checkouts`, adapter `checkout-git`). It runs no program of the repository and writes nothing.
      Decided: the session ends with its last step, `maykr onboard close <key>`.
      Open: a store of the current tool names no prefix in a file the look may read; then the key
      proposed is the repository's name.
      Open: a group of repositories under one coordinator, the hosts a Project may run on beyond the
      Arena of each role, and schedules.

Step 12f, "Open: no run with the real work store covers `onboard`; the rehearsal adds its Project the
old way": the scene `the_slayer_brings_a_repository_in_and_its_onboarding_session_does_the_rest`
covers it now, with the real store tool and an old store.

## Wording for MANIFEST.md

- "How the Slayer interacts", the table, a new row after "Session": "Onboarding | Slayer → a new
  Project | a path and a few settings in the HUD (`n`) or with `maykr onboard open`; the rest in an
  onboarding session the daemon opens in the checkout".
- "Decisions so far", after the line about old beads: "A Project is one repository. It is brought in
  from the HUD; its onboarding session holds no seat and acts as the Slayer until there is a trust
  model."
- No word of the vocabulary changes. "Onboarding session" is a Session without a seat; if the manifest
  shall name it, the place is under "Session".

## The browser's README

`crates/maykr-hud/README.md` has the keys `n` and `x`, the section "A new Project", and the path of
the demo.
