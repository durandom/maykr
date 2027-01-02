# Build: hudview

The HUD is a view of the CLI (bead `maykr-17i.8`): what it shows, a `maykr` command says too, from the same
code. Begun on `main` with `origin/hud-base` merged into it. The HUD looks as before and its keys do the same.

## What was built

- **`crates/maykr-view`**: what follows from the beads, the Inbox, the sessions and the texts. State and its word,
  section, progress, next step, what a plan lacks, whether it was agreed to, the groups of the work, the tree. Plain
  data in, plain data out. `maykr-hud` has the colours, the symbols and the keys; `maykr-cli` prints the words.
- **`maykr board`**: the missions as the HUD lists them, and who is at work. `--cleared` and `--single` unfold, `--find`
  looks for a text, `--texts <n>` is the bound below. A line says how many are folded, and which flag shows them.
- **`maykr show <bead>`** says after the texts where a mission or a task stands, as its page in the HUD does.
- **`maykr waits`** names three more: a bead that lacks only the go (for the Slayer), a green head nobody landed (for
  the coordinating role, `maykr land`), and a seat that reported it waits for a bead. The HUD shows nothing new of it.
- **`maykr list --fields work`**: the group of each bead in the view Work.
- **`scripts/check-hud-view.sh`** refuses a HUD that works such things out itself again.

## What the HUD shows, and the command that says it

| In the HUD | The command |
| --- | --- |
| The missions: section, state, done of all, who, next step, notice, agreed | `maykr board` |
| Cleared missions, single tasks, find | `maykr board --cleared`, `--single`, `--find <text>` |
| The page of a mission: phase, next step, tasks, your call, what the plan lacks, the sitrep, what was decided | `maykr show <bead>` |
| What hangs together with a bead: above, below, waits for, waited for by | `maykr show <bead>` |
| The log of a mission: its texts and comments, who still owes an answer | `maykr show <bead> --full` |
| The log of a bead: every change | `maykr changes --bead <bead>` |
| The beads as a tree | `maykr list --fields parent` |
| Work: held, at work, may run, waits, without a go | `maykr list --fields work` |
| Inbox: kind, Project, text, options, recommendation | `maykr inbox` |
| Inbox: what an item is about, who asked | `maykr inbox --json` |
| Projects, and how much waits in each | `maykr project list`, `maykr inbox` |
| The line at the top: what waits for you, how many agents work | `maykr board --project <key>` |
| Sessions of all Projects: who, where, what each does, what has ended, which Arena does not answer | `maykr session list` |
| The state of an agent in the HUD's own words, and for how long | `maykr board` |
| Briefing, and its age | `maykr briefing` |
| What a go or a hold would do | `maykr go`, `maykr hold`, `maykr clear` |
| What there is to open, and a new Project | `maykr open`, `maykr onboard` |

Without a command, because it is about the HUD on the screen and not about the work: that a new version of it is there,
when it was built, and how old what it shows is. A command asks anew each time, and says when nobody answers.

## Decided

- **The CLI puts `board` and `show` together** from requests the daemon has already. There is no new verb, so nobody
  sees more than before. A Session may not read the Slayer's Inbox: for it, what waits is read from the beads with the
  label `inbox`, which it could list and show already.
- **"You" is the Slayer**, in the words of the HUD. To a Session the board says so in a line of its own.
- **Texts are read one by one, 30 at most** unless `--texts` says otherwise. What is past the bound is "not read", is
  counted, and the command that reads it is named. Nothing is said about its agreement.
- **`show` is the bead first.** When the rest cannot be asked, the bead is printed as before and `not_known` says what is
  missing. The sessions are asked only where somebody may be at the bead: that look costs every Arena its time.
- **Whether a mark fits is decided once**, in `maykr_core::agreed`: the engine needs it for `waits`, the view for the rest.
- **The check knows names of facts, not Rust.** It refuses what the old code worked with: what steering says, the words
  of a session, a compared state, the metadata of a plan, the types of the view. To draw a fact by a `match` passes.
  What gets by it is for the test below.

## Tests

- `crates/maykr-view/tests/same.rs`: one Project with a mission in every state and section, over one daemon. The screen
  of the HUD is read as text and held against what the two commands print. Tried by hand, one change at a time: another
  state and another progress in the CLI, another section and another next step in the HUD. Each made it fail.
- `crates/maykr-api/tests/api/waits.rs` has the new rows of `waits`; `crates/maykr-cli/tests/cli/board.rs` has the flags, the
  bound, and a daemon that answers only half.
- **No test of the HUD from `hud-base` was changed.** One helper of the engine's tests was (`row` in
  `maykr-engine/tests/summon/landing.rs`): a head that may land waits for the coordinating role by its name now, no
  more for "landing". The helper finds such a row and asserts that it is the one that says `maykr land`.

## Looked at in vega 1.0

In `docs/reuse-from-vega1.md` only: the repository is not on the Arena this was built on. The map has nothing for a list
of missions in words, or for a view shared by a screen and a command. Nothing was reused.

## Open

- `maykr session list` has its own, longer words for what a session does; the HUD's word for it is in `maykr board`.
- `maykr inbox` leaves who asked, and about what, to `--json`.
