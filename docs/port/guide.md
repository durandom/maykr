# Port: guides in the CLI (`maykr guide`)

The Slayer asked for guides in the program, as vega 1.0 had them (PLAN.md, 12f). This is that
line of 12f without the stub skill. It is for PLAN.md, which this branch does not touch.

## Done

- `maykr guide` lists the guides and when to read each. `maykr guide <name>` prints one as it is
  written. Both take `--json`. An unknown name ends with exit code 2 and the names there are.
- Two guides, in `crates/maykr-cli/guides/`. `onboard` is the way from a checkout to the first
  go. `no-seat` is for an agent that was started by hand: it has no role file, and the daemon
  takes it for the Slayer.
- Pointers. `maykr --help` names the guides. The home view of the Slayer sends an agent to
  `no-seat` before anything else. The preview of `maykr onboard` names `onboard`.
- A mark, `(Slayer only)`, at the end of a next step that is the Slayer's: the apply of a
  steering preview, an answer, a dismissal, the discard of a worktree. Two steps of the tools
  had these words already. One helper owns them now (`slayer_only` in `render.rs`).
- Checks. Every file is in the list, and every row has its file. Every command and flag a guide
  names is one the CLI has. A guide is no longer than a role prompt (40 lines of 100
  characters). It holds no date that goes stale.
- `scripts/check-backend-names.sh` reads the guides too.

No verb, no facade, no configuration and no dependency came in. The change is in `maykr-cli` and
that script.

## Decided

- `no-seat` states its rule by the marks of `maykr --help`: a command marked `slayer` is run only
  when the Slayer asks for it in the chat. A list of commands would go stale with the next one.
  Three are named, because they are never run: `apply`, `answer`, `dismiss`.
- The pointer to `no-seat` stands in every home view of the Slayer. It does not depend on
  `trust`. An agent started by hand uses the login of the device, so it is the Slayer under
  `trust = "login"` too. A Session does not get the pointer: it has a seat and a role file.
- A guide is added only for a way that crosses several commands, that no single answer can
  carry, for a reader who has no role file. What one answer can say is its next step. The rule
  stands in `guide.rs` as well. vega 1.0 came to 27 guides, one per plugin.
- Two deviations from AXI. AXI 1 wants TOON: a guide is Markdown, since it is prose and no data.
  The list of the guides is TOON. AXI 3 cuts long texts: a guide is never cut, since half a way
  leads nowhere. Its length is limited where it is written.
- `guide` asks the daemon nothing, so it has no line in `busy().lines()`. Three checks want one
  request per command. They walk `asking()` now: every command but `guide`. The examples in its
  help are run against a daemon that must not be asked.
- The reader of the role prompts (`tests/cli/usage.rs`) became a helper for both. It did not read
  code blocks, did not know `--project`, `--json` and `--help`, failed on `maykr --help`, and let
  a second word pass that nobody has (`maykr label rename`). It has a test of its own now.
- Two next steps are worded anew, so that the mark stands at their end: the apply ("unless the
  beads changed since") and the discard ("and lose all of the above"). The apply stays the last
  line of its preview.
- The guide `onboard` says what the gate gives a check: a clean tree, the daemon's `PATH` and no
  other variable. Its line for a trial only empties the environment, and the guide says so. The
  trial keeps the `PATH` and the tree of the chat, so a check can pass it and be red at the
  first gate. The guide names what to tell the Slayer then.
- Reused from vega 1.0: `time_sensitive`, with its three cases, and the shape: a list that says
  when to read what, and one text at a time. The texts are new: those of 1.0 name its commands.

## Decided (please confirm)

1. A command may answer without the daemon, for guides, as `--help` does. There is no facade, no
   fake and no verb for it: a guide has no backend, no state and no authority.
2. What keeps an agent without a seat from steering is text: the guide, the pointer, the mark.
   Nothing is proven and nobody is stopped. It was so in vega 1.0.
3. Such an agent may declare a Project (`maykr onboard ... --apply`) on the Slayer's yes in the
   chat. It never applies a go, not on that yes and not on another.
4. The names: `maykr guide`, `onboard`, `no-seat`.
5. The words of the mark: `(Slayer only)`.

## Left out

- The stub skill and `maykrd init --skill`. 12f wants no global skill for now, and vega 1.0 still
  owns the skills directory. A file there is configuration of the harness and belongs behind
  `HarnessConfig`. Until then the Slayer types "run `maykr guide onboard`".
- A line in the house text of the Sessions. Neither guide is for a Session.
- A guide on writing beads. The role files say it, and two texts for one rule drift.
- "A hint only once per session" (a row of the inventory). The hints of a Session come from the
  daemon, two at most, and are no part of this.
- Personal skills. The loop does not need them, and those of vega 1.0 go on beside maykr.

## Open

- "Only the Slayer steers" is not enforced for an agent without a seat. That is the trust model,
  open in 12e. This port does not close it.
- With `--json` a reply has no next steps, so the pointer of the home view and the marks are
  missing there. The preview of `maykr onboard` and the errors have theirs in JSON too.
- The advice on a refusal (`reserved`, `stale`) names `maykr apply`, `maykr answer` and
  `maykr dismiss` without the mark.
- A check that needs a variable, `HOME` for one, is red at the gate of a declared Project.
  `gate.toml` takes more under `[env]`, but `maykr onboard` has no flag for it.
- So is a check whose program is not on the `path` of the daemon's `tools.toml`: that list is
  the whole `PATH` of the gate. No command shows it, so an agent cannot try a check on it.
- The session that onboards becoming the UAC (12f) is not touched. The guide tells it to leave
  the work to the daemon.

## Needs the real world

- Whether a fresh agent reads the pointer, loads the right guide, follows it and stops at the
  apply. That takes the Slayer's own harness login on the daemon's host. No secret is involved.
- The way of `onboard` as a whole. Its commands are tested one by one. Nobody has walked it with
  a real repository yet. The first one corrects the guide.

## Tested

The tests came first and were seen red. Two kinds were green at once: the checks over the texts,
and the line in `binary.rs` that runs the program itself. They were shown red with planted
errors.

Mutations by hand, each made, the test seen red, taken back:

- The command: gone, and answered only with a token.
- In a guide: a command nobody has, a flag the command has not, a guide nobody wrote, a line too
  long, a guide too long, a date, an open backtick, a backend's name. A file without a row. A
  text changed on its way out.
- The pointer of the home view: gone, only with a Project, only without one, for a Session too,
  not first. The pointers of the help and of `maykr onboard`: gone.
- The mark: gone from each of the six steps, worded otherwise. A line after the apply.
- A command without a line in `busy().lines()`, and a second one that makes no request.

None survived.

## Second pair of eyes

A second session read the branch against the cut and broke it again on purpose: 46 breaks, one
at a time, each taken back. 29 were in the code, 3 in the script and what it reads, 8 in the
texts of the guides, 6 in the reader of the texts. 44 went red. Two passed every test:

- An unknown guide was answered in TOON to a caller who asked for JSON.
- The command `guide` was marked `slayer` in the help. An agent that follows `no-seat` leaves
  such a command alone until the Slayer asks, so it would read no guide by itself.

Both have a test now, each seen red with its break. One text was mended: the trial of the check
in `onboard` (see Decided). Nothing of the cut was missing, and nothing it dropped was built.

Seen and left as it is, since the cut names the steps that get the mark: other next steps name
a command of the Slayer without it, `maykr logout --everywhere` for one. The rule of `no-seat`
covers them by the marks of the help.
