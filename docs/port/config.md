# Port: the status line of a Session (`maykr-statusline`)

vega 1.0 keeps the harness of every host alike with `vega config`: whole files, single keys,
defaults, and the status line. The design brings all of it. The critic cut it to the status line
of the Sessions, and that is what this port is. The rest is under "Left out", with what has to
come first.

This text is for PLAN.md, which this branch does not touch. The wording is at the end.

## Done

Every Session has a line at the foot of its terminal:

```
opus-4.6 high · ━━━━━╸── 71%/1M · feat-api · sentinel maykr-12
```

- `maykr-statusline`, a program in the new crate `crates/adapters/statusline`. The harness runs
  it, hands it JSON and shows what it prints. Model, effort and context come from the JSON, the
  branch from the files of git, role and bead from `MAYKR_ROLE` and `MAYKR_BEAD`.
- It prints one line and ends with 0, whatever comes in: no input, no JSON, more than 1 MiB of
  it, a `HEAD` that git did not write, nobody who reads the line. It asks no daemon, opens no
  socket and starts no other program.
- `scripts/release.sh` packs it beside `maykr` and `maykr-shim`, and the daemon refuses an archive
  that lacks one of the three. A test holds the script, the daemon's list and the shipped key
  together.
- The shipped configuration of the harness has the key, as a managed one of the global layer:
  `statusLine = { type = "command", command = "maykr-statusline" }`. The harness finds the program
  by its name: it lies beside the CLI, and that directory is on the `PATH` of every Session.
- The reader of the input box is tried on a caught screen that has the line below the box. The
  reader needed no change.
- The reuse map does not say "leave" to the status line any more.

No facade, no verb, no command of `maykr`, no file of configuration and no row in the manifest
came in. Like the shims it is a program that others start. `unicode-width` is a direct dependency
now. It was in the lock file before.

## On a running install

`tools.toml` and the configuration of the harness are read when the daemon starts, so the order
matters:

1. Build the archives of a new version (`sh scripts/release.sh <dir>`, on a host of each kind).
   Copy them to the daemon's host and name them in `tools.toml`. Nothing changes yet.
2. Start the new `maykrd`. What is placed already stays in use.
3. `maykr tool upgrade maykr --arena <arena>` on each Arena, while no Session runs. Not before
   step 2: the old daemon would unpack the two programs it knows of. The new one then finds that
   version there and leaves it as it is, and only the next version has the third program.
4. Where `tools.toml` names a path and not `managed`, so also on the daemon's own host, the
   programs are a person's. Put `maykr-statusline` beside the `maykr` it names.
5. Add the key to `<config>/harness/claude.toml` by hand, and start the daemon again.
   `maykrd init` changes no file that is there. The Sessions started from then on have the line.

Whoever adds the key before step 2 saves the second start. Until the program is there, a Session
has no line. Nothing else is different, and no error is shown.

A Project or a Role that wants another line declares the whole key `statusLine` in its layer, and
the narrower layer wins, as for every key. A part of it, such as `statusLine.command`, is refused
beside the global key.

## What the real harness showed

Tried by hand on 2026-12-25, with a test that was thrown away: the real harness, started by the
adapter with the shipped configuration, in a private server of the mux. It had a throwaway home,
no login, and a stand-in for the model on the same host.

- The program is found by its name. It is run at the start, after an answer, and when the terminal
  changes its size. Each time it gets `COLUMNS`, with the new size too.
- A line of 76 columns is shown whole on 80. On 60 the program cuts it. When `COLUMNS` is taken
  away from the program, the harness cuts the line at the same column.
- 284 000 tokens in a window of a million are 47 % for version 2.1.358, and 28 % for 2.1.323.
- Without the program there is no line, and no word about it.
- The mux adapter says of that screen: the input box is empty, no dialog is open.

## Decided

- The harness needs four columns for itself, so the line takes `COLUMNS` less four. 1.0 left six.
  The page of the harness says four, and the real one agrees (above).
- A line that is too long is cut at its end, with `…`. Model and context stay, role and bead go
  first. In the worktree of a seat the name of the branch says both once more.
- Without `COLUMNS`, or with one that is no size, the whole line comes out, and the harness cuts
  it. The two versions that were tried hand the variable over. The oldest one a Session may run
  was not at hand.
- The colours are the terminal's own, by their names, with bold and dim: no fixed values, no theme
  file. The person at the terminal chose what reads well there. Each of 1.0's colours became the
  named one next to it. The bar is green, from 60 % yellow, from 80 % red and bold.
- What nobody says is left out, together with its mark. Before the first answer there is no bar.
- A character that takes no column is left out of every text: the end of a line, whatever steers
  a terminal, a mark that turns the text around. The name of a branch may hold some of them.
  A separator of lines or of paragraphs (U+2028, U+2029) is left out too: a terminal gives it a
  column, and whoever reads lines ends one there.
- The short name of a model is made from its id alone. `medium` is written `med`. Both as in 1.0.
- No sign stands before the branch and nothing at the right edge, as in the design. So no font
  with signs of its own is needed.
- A clone that keeps its refs in tables (`reftable`) has `.invalid` in its `HEAD`, and only git
  reads the tables. The line names no branch then.
- Three variables are read, each by its name. The environment also holds the way to the token of
  the Session. Nothing else of it gets into the line, and the program prints no error.
- The key has no `refreshInterval`, as in 1.0: a Session that rests runs nothing.
- The check of a release runs the first two programs, as before. A `maykr` that a person put on a
  host without the third one stays usable: the Session has no line, and works.
- The JSON is that of one harness. No other is read: maykr has no second one.

## Decided (please confirm)

1. The reuse map said "leave" to the status line on 2026-12-23. It is ported now, for Sessions.
2. The percentage is the one the harness counts, as in 1.0. Since its version 2.1.336 it counts up
   to the point where it compacts the conversation. The size beside it is that of the model's
   window. So `47%/1M` is not 47 % of a million, and the colour warns before the conversation is
   compacted. The other way is the share of the whole window: 28 % in the example above.
3. The key is in the global layer, so it is a managed key of every host. The same layer says in
   `[held]` that vega 1.0 writes its own line there (`docs/build/held.md`). So `maykrd drift` does
   not name `statusLine`, and nothing is written there while 1.0 holds the key. A layer without
   that table still has it as changed or missing. The other way is a default in the adapter that
   no layer declares and no drift shows.
4. In the worktree of a seat the branch is `maykr/sentinel/maykr-12`, so role and bead stand in the
   line twice. It just fits on 80 columns. Left as the design has it.

## Left out

The host half of the design, its steps 1 to 7: the Slayer's own layer (`slayer.toml`), whole files
in a profile, Markdown beside a layer, the write on another Arena, the token, `HarnessHosts`, the
verbs `harness_drift` and `harness_apply`, the code `no_arena`, the commands `maykr harness …`,
the fourth layer in the manifest.

What has to come first:

1. Nothing of 1.0's. The take-over does not wait for its end (Slayer, 2026-12-25). The keys it
   writes, `statusLine` among them, are held by it until then.
2. The guard against destructive commands for the Slayer's own claude. There is one now, for the
   Sessions of the daemon alone (`docs/port/guard.md`). Without one for the host a take-over keeps a
   hook that calls 1.0, or loses the guard.
3. A look that shows every write. Done with `held`: `drift` names the default of a fleeting key
   that is missing, too.
4. The Slayer's word: an install step, `maykrd apply` beside `maykrd drift` as step 10j has it, or
   verbs. The critic is for the install step, and for letting whoever is the daemon's user take it,
   as in 1.0. Neither binds anything yet.
5. A way to reach a host that is no Arena, or the word that only Arenas are kept alike.
6. The full path of the status line on a host. By its name it is found in a Session only.
7. A rule that `cleanupPeriodDays` never reaches a Session with a small value. Sessions delete no
   transcripts today only because nothing they read names that key, and they keep them in the same
   directory as the Slayer's own use.

## Open

- Nothing says that the program is missing: no line, and no word of `maykrd check`.
- When a later version of the harness calls a field by another name, that part of the line goes
  away, and nothing says so.
- A branch that is checked out between two answers shows with the next one.
- An accent that is a character of its own takes no column, so it is left out with the rest:
  `café` written that way shows as `cafe`, and a name in Thai loses its vowels. No name that maykr
  makes has such a character.
- The Slayer's own use of the harness gets no line from this. No file of a home is written.
- The CI builds the archive with the new program, and starts only `maykr` from it.

## Needs the real world

No secret is involved.

- A Session of the real daemon with a real model, for a day. Does the line help? Does it read well
  with the Slayer's own colours, on a dark ground and on a light one?
- The release, built for a second Arena, upgraded there, and a Session on it.
- The oldest version a Session may run, 2.1.295. The two named above were at hand.

## Reused from vega 1.0

From `vega/src/statusline.rs`, taken over by hand, because the source needs 1.0's mux, its theme
and a second harness: the short name of a model, the bar of eight cells in half steps with its
marks at 60 and 80 %, the size of a window in `k` and `M`, the reader of the branch. The test of
that reader came as it is, but for the helper that makes its directory.

Not reused: the second harness, the theme file, the facts of the daemon (parent, mail, state of
the tree), the home view, the question to the terminal for its width. One fault was not taken
over: a `HEAD` with letters beyond ASCII and no branch ended the program.

## Tested

16 tests are new: 14 for the program, one for the release, one for the caught screen. Three others
expect more than before. The tests came first and were seen red. Two were green at once, the
caught screen and the worktree that git itself made. Each was shown red with a planted error that
no other test saw.

Mutations by hand in the new crate, 49, each made, the tests run, taken back: names, sizes, bar,
colours and their marks, the width, the cut, what is left out, the reader of the branch, the
limit of the input, the exit.

- 45 were seen red at once.
- Two took a number that is no version for one (`a-model-5-2026`, `a-model-of-20`). One took the
  path in the `.git` of a worktree for a relative one, and git writes a whole one. Each has a
  test now, and was seen red with it.
- One is no error: a percentage below 0 becomes 0 without the lower bound too.

In the reader of the input box, two kinds of errors that take the status line for the lower rule
of the box: red. The list of the daemon without the script: red.

A second look on the same day planted 54 errors of its own, one at a time: in the program, in the
list of a release, in the script and in the shipped key. The tests as they stood saw 40.

- Twelve took a look away or gave another: the bold of the model, the colour of the effort, of
  the branch or of the bead, the dim of what stands between the parts. Only the bar was held. One
  test holds the look of every part now.
- Two let the program read less than a megabyte of its input, one of them a kilobyte. The sample
  of the harness has more than two kilobytes, so that line would have named neither model nor
  context nor branch. One test holds a whole megabyte now.

All 54 are red with these two tests. One fault was found and mended: a separator of lines or of
paragraphs stayed in the line.

`scripts/release.sh` was run for this kind of host: the archive holds the three programs, and each
of them starts. `scripts/rehearsal.sh` passed, its daemon with the shipped configuration. The
stand-in for the harness runs no status line there, so that shows only that nothing else suffers.

## For PLAN.md

The step, under the next free letter:

> - [x] 12x. **The status line of a Session.** `maykr-statusline` prints one line for the foot of
>   the terminal: model, effort, how full the conversation is, the branch, and in a Session its
>   role and its bead. It lies beside the CLI in every release, and the shipped configuration of
>   the harness names it.
>   Decided: a program like the shims. No facade, no verb, no question to the daemon, no process
>   of its own, always one line and exit 0.
>   Decided (please confirm): the percentage is the harness's own, which counts up to the point
>   where it compacts the conversation; the key is a managed one, and `[held]` leaves 1.0's line
>   on a host alone.
>   Open: the harness configuration of the hosts themselves. What comes first is in
>   `docs/port/config.md`.

Three places that are there:

- Step 9, "Decided: the global layer maykr ships": it manages `statusLine` too.
- Step 10j, point 1: `scripts/release.sh` builds and packs three programs.
- Step 12a, "Open": the script packs `maykr`, `maykr-shim` and `maykr-statusline`. The browser is
  still not in it.
