# Build: what the gate says and what a seat is told (`gate`)

Two beads, `maykr-4n0` and `maykr-7ez`, on top of `maykr-98t`. This file stands in for the entries in
`PLAN.md`, which was not edited.

## `maykr-4n0`: a gate that could not run says no red

- **126 and 127 are no verdict.** The gate says `GateStatus::NotRun` with one line: the exit code and what the
  check said last. The engine treats it as any fault of the gate (`maykr-engine/src/arrival.rs`): `maykr waits`
  shows the reason at once, the coordinating role is woken once after five minutes, the seat never.
- **A verdict counts for one configuration.** The directory of a run carries a number made of the command, the
  environment, the time limit and the size of the evidence.
- **The brief of a red verdict ends with the end of the evidence**, at most 4096 bytes (`EVIDENCE_IN_BRIEF`). Its
  first line, which says what happened, is kept when the middle is cut.

Decided:

- A check that could not run is tried again every five minutes (`RETRY` in `gate-local`). What it missed may be
  installed without a change of `gate.toml`, and nobody can ask for a new run. At every beat would run a long
  script that ends with 127 without an end.
- While it is tried again the gate still says `NotRun`. Otherwise each try would end the fault in the ledger and
  the coordinating role would be told never, or again and again.
  This holds also when the host goes down during such a try.
- "The same head runs again" holds from when the gate comes to the head again: it is reported again, or its
  landing finds that the base moved. A change of `gate.toml` starts nothing by itself.
- Another configuration makes another directory. The old evidence stays where the bead points to, and the old
  verdict counts again when the old configuration is back.
- The end of the evidence is in the reason of the brief, so neither the API nor the command line changed.
  The gate reads only files it pointed to itself.
- Two tests of `gate-local` built the gate of a restarted daemon with another command and expected the old
  verdict. That is what this bead ends; they build it with the same command now.

Open:

- The daemon reads `gate.toml` when it opens the Project: a change counts after its next start.
- A green verdict that is on a bead already lands on the same base, also after `gate.toml` changed: the fact on
  the bead does not name the configuration.
- A run under way when the configuration changes goes on to its end or its time limit beside the new one.
- Runs made before this change have no such number in their name. They count no more, and such a head runs again
  when the gate comes to it.

Looked at in vega 1.0 (`plugins/gate/src/start.rs`, and the map in `docs/reuse-from-vega1.md`): its gate is a
review by a model. It has "the reviewer could not start" apart from a verdict, and its key holds the configuration.
Both ideas are the same here; no code fits.

## `maykr-7ez`: the wake-up line names the command

- A running session that a new summon waits for gets the whole command, at the end of one line:
  `maykr: a new summon waits for your seat. Run exactly this, ...: maykr brief <summon>`. An id with a sign a shell
  could read otherwise stands in single quotes.
- The text is `prompts/new-summon.md`, of the Project, else of the configuration for all, else the shipped one.
  `{command}` in it stands for the command.

Decided:

- A text without `{command}` is refused when it is loaded, and so is one of more than one line: it is pasted into
  an input box and entered, and a program that takes a line at a time would run half of it.
- The message says "summon" and not "task", the word of the bead: what waits may be mail.
- The first message of a new session named the command already, `maykr brief`, which needs no id there. It now
  says "without a filter or a cut" too, in its three forms. It did not become a file: the layers of all prompts are
  `maykr-7ip`.
- A line that is still in the input box is found by the box (`mux-rex/src/bridge/draft.rs`) and never by its
  words, so nothing had to change for another text. Tests now hold that.
- The stand-in of the rehearsal reads the id behind `: maykr brief `. It knows the shipped text only.

Open:

- The line for a hold and the one for a silent session are still texts in the code (`HOLD_TEXT`, `SILENT_TEXT`).
- As for `gate.toml`, a changed text counts after the next start of the daemon.

Looked at in vega 1.0: its pointer names the command as well (`Run: vega post inbox`). The idea is the same; its
inbox takes no id, so it quotes nothing. No code reused.

## `maykr-cyj`: the gate settings may name the real test tools

- **Names that begin with `MAYKR_TEST_` are let through under `[env]` of `gate.toml`.** They are the switches of
  maykr's own tests (`docs/build/fast.md`): they say where the real tools are, and none of them carries a token.
  maykr's own gate runs `sh scripts/gate.sh`, which has to be told that.
- **Every other name that begins with `MAYKR_` is refused, as before**, and the message names it: a check runs as
  nobody, and no token reaches it. `MAYKR_TEST` without the last underscore is refused too.
- Only what stands in the file reaches the check. A switch that the daemon has in its own environment does not.
