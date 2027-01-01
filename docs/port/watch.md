# Port: look at a session

What the branch `p-watch` builds. Written for `PLAN.md` and `MANIFEST.md`, which this branch does
not touch: the wording for both stands at the end.

A session that stalls must be looked at before anybody acts on it. In 1.0 the next step for a
silent agent was to look at its pane. In maykr the Slayer got a notice about a stalled session and
could not look. Now the notice names a command, and the command shows the session.

## How it is used

```text
$ maykr session list
arenas[2]{arena,running,ended,problem}:
  far,1,1,""
  near,1,0,""
running[2]{seat,parent,bead,title,arena,state,since,model,waits_for}:
  sentinel@maykr/maykr-7,uac@maykr,maykr-7,Add the check,far,"blocked_on_permission, dialog permission","2027-01-01T09:12:00Z",large,""
  uac@maykr,nobody,maykr-1,The work of maykr,near,working,"2027-01-01T08:00:00Z",unknown,""
ended[1]{summon,arena,how}:
  "20:r4-assign:sentinel@maykr/maykr-5",far,exited with code 1
help[2]:
  Run `maykr session show <seat|summon>` to look at one of them
  Run `maykr session show sentinel@maykr/maykr-7` to look at the first that waits
```

```text
$ maykr session show sentinel@maykr/maykr-7
summon: "41:r4-assign:sentinel@maykr/maykr-7"
seat: sentinel@maykr/maykr-7
bead: maykr-7
arena: far
state: running
title: Add the check
parent: uac@maykr
since: "2027-01-01T09:12:00Z"
harness: some-agent
model: large
effort: high
branch: maykr/sentinel/maykr-7
head: unknown
last_work: "2027-01-01T09:40:00Z"
context: unknown
waits_for: nothing
told[4]{about,says,source,age}:
  status,blocked_on_permission,tool,4m
  dialog,permission,bridge,0s
  input,unknown,nobody,""
  human_attached,no,tool,""
screen[3]:
  Do you want to proceed?
  > 1. Yes
    2. No
help[1]: Run `maykr show maykr-7` for the bead it was woken for
```

- `source` is who says it. `tool`: the mux by itself. `bridge`: it was read off the screen just
  now. `nobody`: it is unknown.
- A seat means the session that runs in it, or the newest that ended by itself. A summon means one
  session. One that was stopped, as every session is after its report, is not there any more
  (`docs/build/core.md`).
- With `--json` both commands print the whole reply.

## Done

- **API.** The verbs `sessions {}` and `session_show { session }`, where `session` is
  `{"seat": ..}` or `{"summon": ..}`. Both only read. The code `no_such_session`.
  (`maykr-api/src/api/look.rs`)
- **Core.** `Screen::plain` gives the text of a screen without any escape sequence and without any
  control character but the newline. Where the cursor steps forward it leaves as many blanks.
  `Session` in the list of a mux says how a session ended.
- **CLI.** `maykr session list` and `maykr session show <seat|summon>`.
- **Engine.** The two notices about a session that cannot be pointed to its summon end with
  `maykr session show <seat>`. A test follows that command from the full Inbox to the screen.
- **Mux**, a commit of its own. The last screen of a session that ended by itself can be read.

## Decided

- An Arena is listed once, also when two Projects share it. A session that runs is looked at once.
  One that has ended is not looked at for the list: how it ended stands in the list of the mux.
- The list names every Arena a role runs in, also one without a session. An Arena that does not
  answer is a row with its reason, and its counts are unknown, not zero.
- When the time of a beat (10 s) is over, no further look begins. The sessions that are left are
  named and say that they were not looked at.
- What waits for somebody comes first: blocked, failed, or with a dialog on the screen. An error
  counts as waiting: nobody goes on by itself after it. The longest comes before the others. Then
  come the other sessions that run, and at last what has ended, the newest first.
- A session that was stopped is in no list, and `session show` answers `no_such_session`. One that
  goes while it is looked at is `absent`, and its terminal with it: that is not said to be a
  reading that failed. A reading that failed says `unknown` and why.
- A session that went with its mux when that was started again is listed as "exited and left no
  code". It has no last screen: another program sits in its terminal.
- The seat names the Project for `session_show`. The Slayer needs no `--project` for it.
- Only the Arena the role runs in now is asked. A session from before the role was moved to
  another Arena is not found.
- A role the Project does not have is `no_seat`. An Arena that is away is `unavailable`. Only an
  Arena that answered and has no such session is `no_such_session`.
- One Project that cannot be opened refuses the whole list, as it does for `inbox`. The Slayer can
  name another one with `--project`.
- The cleaner drops tabs too: a terminal has no tabs on its screen. A sequence that does not end
  takes no more than its line, so a program cannot hide the rest of its screen.
- One sequence leaves something behind. The terminal of the mux writes down what a program left
  blank as a step forward of the cursor, not as blanks: the gap of a tab, the room between two
  columns. The cleaner leaves as many blanks there, a thousand at most for one step. Without them
  `left` and `right` in two columns read `leftright`. Every other movement leaves nothing.
- Every line of a screen is printed indented or behind its key. None can pass for a line of
  maykr's own.
- `waits` stands only in the JSON. It is true when a session is seen to wait. It is false, too,
  when nothing is known, so the CLI does not print it. It prints what is known.
- No hint to `session list` hangs on the other notices. An Arena that does not answer is a notice
  too, and there the list helps nobody.

## Decided (please confirm)

1. **Who may look.** Any session, as in 1.0, but only in its own Project. The Slayer everywhere.
   Nothing is masked: a screen can show a secret, and then every session of the Project can read
   it.
2. **The last screen of a session that ended by itself is shown.** It may be all that says why the
   session ended. The contract of the mux said `NotRunning` there; one case changed. It can show a
   secret as any screen can, until the session is forgotten: the newest eight that ended are kept.

## Open

- What a look costs is known from one machine only. There, on a private server, under load, with
  eight sessions of long output: the list of a mux 0.05 s, one look 0.1 s, `session list` 0.6 s.
  It was not measured on the daemon's host, nor on a second Arena.
- No client may ask on a timer before that is measured. The daemon answers one request after the
  other, and every look is a program of its own. On the stage of the rehearsal `session show` took
  0.3 s when nothing else went on, and once 11 s: it waits its turn, and others wait for it.
- On a second Arena a look that fails after three seconds or more marks the Arena as away for a
  minute, for the engine too. So one sick terminal, looked at again and again, can hold up the
  Arena.
- `session show` asks the mux three times: the list, what the session says, its screen. The last
  two read the same terminal. One question for both would save a program. It would change the
  facade, so it is not built.
- No role file names the commands yet. Until one does, the Slayer uses them, and an agent that
  reads the help.
- `maykr inbox` cuts a text after 200 characters, and a notice about a stalled session is longer:
  about 250 with a short seat of a task. So the command at its end is cut off there, for every
  such seat, as it is in the notice about a worktree that is kept. The list then says that
  `--full` shows the whole text, and there the command stands. Whether the command comes first in
  the text, or the Inbox cuts elsewhere, is not decided.
- The transcript is the next step, a branch of its own: a facade for the harness's log, its reader
  in the adapter of the harness, `maykr session transcript`.
- A view of the sessions in `maykr-hud` comes later: after a look was measured on both Arenas and
  a person has used the HUD. Then without a timer: a key asks again.

## Needs the real world

- One look on the daemon's host and one on a second Arena, with the time each takes.
- The last screen on a second Arena. It was read on private servers on one machine. CI has no such
  server, and the tests with two hosts were not run.
- A real program of the harness: what it reports, which dialogs it shows, and what stands on its
  terminal after it ended by itself.
- The screen of a real program of the harness without its styling. The gaps were read back from a
  tab, a column and a step that a shell drew on a private server, not from a real harness.

## Tested

- 38 new tests and two new cases of the Mux contract. The cases run over the fake and over the
  real adapter on private servers.
- 32 faults were put into the code on purpose. The tests noticed all but one, and that one changes
  nothing anybody can see: which of two Projects asks an Arena that both share.
- A second pair of eyes put in 95 more, one at a time. Eight went unseen. Six of them have a test
  now: a session that goes while it is looked at, a terminal that goes before its screen is read,
  the word for what a bridge read, the fake's record of a look at a screen. Two are left, and
  neither changes what anybody sees today: the age of a dialog in the order of the list, which is
  always zero, and which of two sessions under one summon gives the last screen, which no mux has.
- The same look found the gaps: a screen read from a private server had its words in a row.
- Both commands ran once against a real daemon on the stage of the rehearsal, with stand-in
  sessions: one that ran, one that was stopped, one whose program was killed. That was a
  scratch test. It is not in the repository.

## For whoever merges this

- `Session` in the core has a new field, `ended`. A branch that builds a `Session` must fill it.
- `the_screen_is_read_as_it_stands` in the contract asks a stopped session now, not an ended one.
  `the_last_screen_of_a_session_that_ended_by_itself_is_still_read` is new.
- The commit "Show the last screen of a session that ended by itself" is the only one that
  touches the script of the mux adapter. No other needs it, so it can land later: the tests of the
  crates it touches were green at the commit before it. The commits after it add tests, keep the
  gaps of a screen and correct this file. They share files with it and need nothing of it.
- `look.rs` opens the mux as the sweep of the tokens does, through `Projects::open(..).mux`. When a
  seat can be filled in another way, `look.rs` must learn that way too.
- Every verb and command stands in the usual lists: `request.rs`, `api.rs`, `again.rs`,
  `render.rs`, `commands.rs`, `every_verb` and `busy().lines()` in the tests.

## Wording for the other files

`PLAN.md`, a new step:

> **A look at a session.** Done: `maykr session list` and `maykr session show <seat|summon>`, over
> the verbs `sessions` and `session_show`. The notices about a stalled session name the command.
> See `docs/port/watch.md`.

`PLAN.md`, step 12a, in place of "No view of the daemon's health, the Arenas or the sessions":

> No view of the daemon's health, the Arenas or the sessions. For the sessions there is
> `maykr session list`.

`MANIFEST.md`, the row of the Mux: `watch` is three questions, `list`, `view` and `screen`. For a
person they are `maykr session list` and `maykr session show`.
