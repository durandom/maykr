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
  old bead store is there. It has a contract of thirteen cases (`maykr-testkit/src/checkouts_contract.rs`),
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
   most five seconds, and the whole look on the daemon's own host may take ten. Meanwhile the
   daemon answers nobody else.
5. **The session runs as the coordinating role maykr ships**: its harness, its rights, yolo as the box
   says. With yolo off it may read and open a guide without asking, and asks for everything else, also
   for every other command of `maykr`. The model and the tier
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
    proposed**, and the box says so. The daemon runs no tool to find out. Since the review it reads the
    beginning from what a store of the current tool calls its database (see "Review").
13. **In the launcher the session's bead is the word `onboarding`**: the launch file needs one, and
    no bead is its work.

## Open

- **How many beads a store of the current tool has stands in no file.** The look says what the ids
  begin with, and the preview of the session counts.
- **The login on a far Arena.** The session is the Slayer by the login file in its home. Where the
  daemon trusts its own host nothing is needed; elsewhere `maykr login` has to be done on that device
  first, and `maykr` and the old tool have to be on the `PATH` there. Not run against a second host.
- **The checkout stays trusted by the harness.** The daemon writes it into the state of the user, as
  for every session, and takes nothing out again. A real harness was never started here.
- **No `SSH_AUTH_SOCK` for the question to the remote.** A remote that needs an agent for its key
  does not answer the look, and `main` is assumed, in yellow.
- **The mux session and the record keep the key they were opened with**, also when the Project is
  made with another one in the session.
- **The words of a refusal for a harness that may not run** speak of "the role onboard", which is no
  role file.
- **Several repositories at once, a group under one coordinator, hosts beyond the role's Arena and
  schedules** are not built (`docs/port/newproject.md`, "Not built").

## Tested, by the builder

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
- Not covered: a real harness, a second host, a real repository.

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
      Decided: the key proposed is what the ids of the old store begin with, read from its files. Where
      it differs from the key, the session settles the key with the Slayer before anything is written.
      Decided: every `maykr` command of the session has the rights of the Slayer. So without yolo its
      harness asks before each one but the guides.
      Open: the daemon answers nobody while it looks: usually a tenth of a second, five seconds more
      where a remote is silent, ten at most on its own host and 45 on another.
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

## Review

A second pair of eyes tried to break the package. `main` (`a9f84d3`) is merged in. It met no conflict.

### Broken, and mended

Each has a test that was red before, with four exceptions. The preview of the old ids was written with its
test and then held against planted faults. Written with their code and never seen red: the two contract tests
of the harnesses for a session with the rights of the Slayer (the test of the composition was red for the
first of them), and the words that say what removes a broken record.

| Where | What was wrong | The test |
|---|---|---|
| rights without yolo | The harness let every `maykr` command go without a question, as in a seat, whose token says what it may. Here each has the rights of the Slayer: `--apply`, `secrets`, a go. Now only `maykr guide` goes unasked. The harness that cannot ask about one is refused without yolo. | `a_session_with_the_rights_of_the_slayer_asks_before_it_uses_them`, `an_onboarding_session_without_yolo_asks_for_everything_but_reading`, `without_yolo_it_is_given_no_session_with_the_rights_of_the_slayer` |
| look, own directories | The clone and the worktrees of another Project, and the daemon's state, were taken for a checkout of the Slayer's. | `an_onboarding_takes_the_clone_of_a_person_and_none_of_the_daemons_own` |
| `look.sh`, injection | A line break in the address of a remote could add a fact of its own, also the directory to work in. | `an_address_over_two_lines_puts_no_fact_of_its_own_in_the_answer`, `a_repository_whose_facts_cannot_be_told_apart_or_shown_is_refused` |
| `look.sh`, `core.worktree` | The settings of a repository could send the session to a directory nobody named. | `a_checkout_whose_settings_put_its_files_elsewhere_is_refused` |
| `look.sh`, layouts | A worktree of a repository that lies elsewhere, or of a bare one, gave a wrong directory. `.bare` without worktrees was accepted. | `a_worktree_of_a_repository_that_lies_elsewhere_is_its_own_top`, `a_worktree_of_a_bare_repository_is_taken_itself`, `a_bare_directory_without_any_worktree_has_no_files_to_work_in` |
| `look.sh`, main line | It was misread beside a local branch `origin/main`, and taken when it was gone. | `the_main_line_is_read_beside_a_local_branch_of_the_same_name`, `a_main_line_that_is_gone_from_the_checkout_is_asked_of_the_remote` |
| old ids | A store of the current tool does say what its ids begin with, in `metadata.json`. A name with `_` in it is not taken: the tool writes `-` and `.` so too. | `the_prefix_is_read_from_what_the_store_calls_its_database` |
| old ids and the key | Nobody said before the `--apply` that they differ. The preview says it first, and the guide settles the key there. The session goes on with the other key. | `onboard_says_first_that_the_old_ids_begin_with_another_word_than_the_key`, `the_guide_to_onboard_settles_the_key_before_the_apply`, `the_project_may_get_another_key_than_the_session_has` |
| guide | It did not say what to do in a checkout with work in it. | `the_guide_to_onboard_touches_nothing_of_a_checkout_that_is_being_worked_in` |
| a seat's session | It could read the screen of an onboarding session. | `a_session_of_a_seat_does_not_read_the_screen_of_an_onboarding_session` |
| record | The same key and path on another Arena replaced the record of the first. | `one_key_has_one_checkout_on_all_arenas` |
| start | A start with a lost answer dropped the record of a session that ran. A failed one left its directory. | `a_start_nobody_can_tell_of_keeps_its_record_when_the_session_runs`, `a_start_that_failed_leaves_no_directory_behind` |
| record | One that cannot be read stops every opening, and nothing said what ends that. | `a_file_that_is_no_record_is_said_and_hides_no_other` |
| address | A password in the address of a remote went to the screen, the record and the first message. | `an_address_with_a_secret_in_it_is_not_shown_and_not_taken`, `an_address_with_a_secret_is_said_before_the_yes_and_y_opens_nothing`, `an_address_with_a_secret_is_a_problem_of_the_preview_and_is_not_printed` |
| base | One that begins with a dash was taken. | `a_main_line_that_reads_as_a_flag_is_refused` |
| box | In a long path of wide characters the cursor left the line. | `a_path_longer_than_its_line_shows_the_part_around_the_cursor` |

New tests for what was right: a click in the box, a control key (`terminal.rs`), and the composition in
`adapters/maykrd/src/onboard.rs` (six in `tests/far.rs`). Eleven faults were planted there one at a time.
One got by, a work directory declared through a link; its test was widened and notices it now. Two more
in the preview's words about the old ids were noticed. The rehearsal's old store has no export any more:
its prefix comes from the store itself.

### Tried, and it held

- Paths with blanks, quotes, `$(…)`, globs, a dash first, a backslash; links, dead ones too; `..`, the home,
  `/`; a detached HEAD, an empty repository, several remotes and none.
- Hostile git settings: no program named there runs, nor does an `ext::` remote. A remote that never answers
  costs its patience and leaves no program. The script runs under two other shells.
- The three verbs are the Slayer's only. The guard is tried before the start and stands in the settings.
- A mux session a person made with the name of the key is used, and what they have in it stays (`mux-rex`,
  `a_session_a_person_made_with_the_name_of_the_project_is_used`,
  `stopping_the_last_agent_leaves_the_session_and_what_a_person_has_in_it`).

### What the look costs

Usually 0.08 to 0.10 s. The daemon answers nobody meanwhile: the browser, a Session and a beat wait. `y`
looks once more. A silent remote adds five seconds. The limit on the daemon's own host is ten seconds now; on
another host it is the 45 of every command there. A client waits 110 s, so none gives up for a look.

### What an agent in this session can do that a seat cannot

Everything the Slayer can with `maykr` where they are logged in: declare a Project and bring beads in, give a
go and answer decisions, set secrets, open and stop sessions, upgrade tools, and read every Project. It
pushes with the Slayer's own `git` credentials and works in their own checkout, not in a worktree. No token
bounds it and no landing checks it. With yolo only the guide and the guard stand before that. The guard stops
destructive commands and none of `maykr`. Without yolo the Slayer is asked before each.

### The points to confirm

1. `n` and `x`: yes.
2. The two verbs: yes.
3. `.bare`: yes, and only with a worktree beside it.
4. The look's limits: yes with ten seconds for twenty.
5. The coordinating role's rights: yes, but not its leave to run `maykr` unasked.
6. The guard as strict as elsewhere: yes.
7. `git` stays the Slayer's: yes. It is also what makes a push possible that no seat could make.
8. The record stays while the tab is hidden: yes.
9. The refusal is the daemon's: yes.
10. The guide names no tool: yes.
11. A key not looked at is taken back: yes.
12. The repository's name without a prefix: yes, as the last resort only.
13. The bead word `onboarding`: yes.
14. The old tool through the `PATH`, the daemon's own last: yes. On another host it has to be on the `PATH`
    there.

### Open

- The record of a session on an Arena that is no longer declared cannot be closed: declare the Arena again,
  or remove the file by hand.
- A repository that is a Project already under another key is not recognised.
- On another host `work` declared through a link is compared as it is written.
- The checkout stays trusted by the harness after the session.
- No real harness, no second host.

### Checks

On `58eda32`, the merged tree. After it only this table was added. One at a time, judged by exit code.

| Check | Exit | What it says |
|---|---|---|
| `sh scripts/check.sh` | 0 | 3668 passed, 0 failed; 721 are left to the full check |
| `sh scripts/check.sh --full` | 0 | 4389 passed, 0 failed; 94 said they did not run, each for a tool or a second host that was not named |
| `sh scripts/rehearsal.sh` | 0 | 11 scenes passed, and the test of the demo |
| the same with `MAYKR_TEST_WT` | 0 | 11 scenes passed, and the test of the demo |
