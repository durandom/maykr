# Port: look back at what was done

What the branch `p-history` builds. Written for `PLAN.md` and `MANIFEST.md`, which this branch does
not touch: the wording for both stands at the end.

In 1.0 the Slayer asked for a complete record (`vega-lhc.249`, 2026-11-05): keep what goes through
vega, delete nothing, stay off the live path, and look after a month at what the setup can do
better. That is an export for analysis, not an audit. 1.0 copied its events into a store of their
own for it. maykr needs no copy: the work store of a Project keeps every change with its number,
its actor and its time, and the backup has it. Only the question was missing.

The other use in 1.0 was `vega post log`: what was said in the last two hours, and the mail of one
seat over many beads. The same command answers that.

## How it is used

```text
$ maykr history --who uac@maykr
count: 3 of 3 total
history[3]{at,project,seq,bead,actor,what,text}:
  "2026-12-23T04:27:40Z",maykr,10,maykr-3,slayer,comment_added to=uac@maykr,Begin with the parser.
  "2026-12-23T04:51:40Z",maykr,11,maykr-5,uac@maykr,created kind=decision,Keep the old API?
  "2026-12-23T04:51:40Z",maykr,12,maykr-5,uac@maykr,label_added label=inbox,""
```

```text
$ maykr history --bead maykr-3 --since 1h --limit 2
count: 2 of 5 total
history[2]{at,project,seq,bead,actor,what,text}:
  "2026-12-23T05:16:40Z",maykr,13,maykr-5,slayer,field_set after=One year. field=metadata.answer,""
  "2026-12-23T05:16:40Z",maykr,14,maykr-5,slayer,closed,""
help[1]: Run `maykr history --bead maykr-3 --since 1h --limit 5` for all 5
```

- The Slayer gets every Project, or the one that `--project` or `MAYKR_PROJECT` names. A session
  gets its own.
- `--bead` is a bead and everything below it.
- `--who` is `slayer`, `maykrd` or a seat. With a seat also the mail to it and what else names it.
- `--since` is a span (`45s`, `30m`, `2h`, `7d`) or a time in UTC (`2026-12-23T04:26:40Z`).
- `--limit` keeps the newest, 100 unless it is named. `--full` cuts no text.
- `maykr history --limit <total> --json` is the export: the whole changes with the sessions.

`maykr changes` stays what it was. It follows one Project by number and keeps the oldest. Both
helps name the other command.

## Done

- **API.** The verb `history` with `bead`, `who`, `since` and `limit`, for everybody who is known.
  It only reads. The reply has `total` and `entries`, the oldest first. An entry is
  `{ project, change, text }`, with the change as the work store has it.
  (`maykr-api/src/api/history.rs`)
- **CLI.** `maykr history [--bead] [--who] [--since] [--limit] [--full] [--json]`. After a lost
  answer it may be asked again.
- **Daemon.** `parse_utc` beside `utc`: it reads what `utc` prints and nothing else. Whoever needs
  a time from a command line uses this one.
- **Core.** `steering::below` is public. There is no second walk over the beads.
- **Testkit.** A `SharedBeadStore` can stop answering, for a Project that is open and cannot be
  read.
- No new block, no facade, no adapter, no dependency. Nothing new is kept and nothing is written.

## Decided

- **Which changes name a seat.** `--who <seat>` finds what any session of the seat did, and the
  changes that hold the seat: a comment to it, a bead handed to it, a claim of it, the end of its
  session. `slayer` and `maykrd` find what they did, and no more.
- **How an actor is written.** On the command line as it is printed. On the wire as an entry has
  it: `{"type":"seat","seat":"uac@maykr","session":null}`. With a session it is that one run, and
  only what the run did. The CLI has no way to name a session.
- **Which Project a bead is in.** The Slayer who names no Project gets the bead from whichever has
  it. The id is not taken apart. A bead no Project has is `not_found`, not an empty list.
- **Below** means as the work hangs today, not as it hung then.
- **How a time goes over the wire.** An object with a `type`: `{"type":"span","millis":7200000}` or
  `{"type":"moment","at":1798000000000}`. The daemon takes a span off its own clock. What was done
  at that very moment is in the answer.
- **A moment in UTC is built**, in exactly the form the CLI prints. An export can go on where the
  last one ended. A day alone, a time without the `Z`, another zone, a month 13 or a 30 February
  are wrong command lines (exit code 2). The daemon is not asked.
- **The text of an entry.** For a comment its words. For a new bead the title it was made with,
  also when the title was changed later. A question is the title of its decision, and no change
  holds it: without this a question would be in the history without its words. The answer stands
  in the change itself (`metadata.answer`).
- **The order** is by time. At one moment the changes of a Project stay in the order of their
  numbers, and the Projects in the order of their keys.
- **`total`** counts what meets every filter. `history --limit` gives the newest of them and
  `changes --limit` the oldest, since one looks back and the other goes on from a number.
- **A Project that cannot be read** fails the whole answer and is named, as in `inbox`. A part
  must not pass for the whole. The Slayer can name another one with `--project`.
- **`--full`** also shows a long value in `what` whole, an answer for example.
- The hint of a cut list is the whole command, with every filter that was given.
- A row names the seat, as everywhere in the CLI. Which session it was stands in the JSON.
- A test holds an answer to be longer than the longest line a client may send (4 MiB). The export
  needs that.

## Decided (please confirm)

1. **The Slayer reads everything, a session its own Project**, as `show` and `changes` give it
   today. Nothing is masked. A secret somebody wrote into a comment can be read there too.
2. **No new block.** If the manifest gets a row for it, the row says "a view over changes", as the
   Mission says "a view over beads". The wording stands below.
3. **The flag is called `--who`.** A test of the CLI forbade a flag of that name for every command,
   so that nobody can say who is calling. It allows it on `history` alone now, and shows that it
   says nothing about the caller: a session that names the Slayer there stays in its own Project,
   and a call without a token is let in by it no more than without it.

## Open

- After a lost answer `maykr post`, `maykr reply` and `maykr apply` point to `maykr changes`. It
  begins with the oldest hundred. `maykr history` would show the post at once. It was not asked
  for, so it was left.
- The description and the acceptance a bead was made with are in no entry. `maykr show` has them as
  they are today.
- The answer to a question is a change by the Slayer that names no seat. `--bead` finds it,
  `--who <the seat that asked>` does not. The same holds for a notice of a seat: the daemon writes
  it into the Inbox, and the seat stands only in its text.
- That a seat handled a mail (`maykr ack`) stands in the ledger. It is no change, so it is not in
  the history.
- One go is five changes, one question at least four. The list shows them all, as `changes` does.
  There is no filter by the kind of a change.
- A time on the command line is to the second, and `--since` is inclusive. So an export that goes on
  where the last one ended has the changes of that second twice. `project` and `seq` together tell
  a change apart.
- An upgrade that went well is no change either: `maykr tool list` shows the version in use, and the
  daemon's log has every piece. One that went wrong is told to the Slayer, so it is in the history.
- No role file names the command, and the HUD has no view of it.

## Later

- **When and where a session started.** First the install, real sessions and somebody who asks. Then
  the Arena, the time of the start and the number of starts belong on the fact the daemon records
  at the end of a session (`SessionEnded`). About fifty places name that fact, so it is a step of
  its own. It is no second store.
- **A record of refused calls and of logins.** First the trust model. Before that `log_calls` in
  the daemon's log can name the outcome and who asked, without a store.

## Needs the real world

- How long a look takes over the real Projects. The daemon answers one request after the other, so
  everybody else waits as long. For each Project it asks the store's tool once for what is new, and
  goes over all the changes, which the adapter holds in memory.
- What was seen so far, on one machine with other builds on it: 0.25 to 0.4 s for each Project over
  real work stores in a throwaway home. That did not grow up to 309 changes. More was not tried.
  Against a real `maykrd` with one small Project the command took 0.6 to 1.1 s, and once 5 s. Why
  was not looked into; it may have waited its turn.
- The view itself costs little. Over the fake store 10,000 changes took 3 ms and gave 2.6 MB of
  JSON, and 100,000 took 36 ms and gave 26 MB (built for release).
- Whether a person and an agent find what they look for in the rows.

## Tested

- 23 new tests. The tests every command goes through cover it too: no token, a dead token, the help
  and its examples, a daemon that does not answer.
- The whole workspace, with the real tool of the work store: 2463 tests passed, none failed. The
  four scenarios of the rehearsal run only when asked for, and were not run.
- The span parser of `vega post log` was put in first as it is in 1.0. The tests caught both of its
  faults, each on its own: the panic on a last character that is not ASCII, and the overflow.
- 52 faults were put into the code on purpose, one at a time. Four went unseen and have a test now:
  a changed field that is not the title, a claim somebody else wrote down, and the hint for whole
  texts when only a text or only a value was cut. One changes nothing, and one does not compile.
- Once over real work stores in a throwaway home, through the API: two Projects in one order of
  time, a title from before it was changed, a comment of two lines, the mail of a seat.
- Once on the stage of the rehearsal: the real `maykr` against a real `maykrd` over its socket, with
  a real work store. The list, a cut list, all three filters, a wrong time and the JSON.
- Both were scratch tests. They are not in the repository. What the view relies on stands in the
  contract of the work store: the number of a comment is the number of its change, and a new title
  names the old one.

## For whoever merges this

- `below` is made public in the same words as on `p-orchestration`. `maykr` and `wrong` in
  `tests/cli/usage.rs` are opened in the same words as on `p-guide` and `p-browser`.
- `named` in `api/history.rs` lists the changes that hold a seat. A branch that adds a kind of
  change with a seat in it must add it there. The compiler does not ask for it.
- `SharedBeadStore` has a new field, and `p-adopt` adds one at the same place. Both stay.
- The verb and the command stand in the usual lists: `request.rs`, `api.rs`, `again.rs`,
  `render.rs`, `commands.rs`, `every_verb` and `busy().lines()` in the tests.

## Wording for the other files

`PLAN.md`, a new step:

> **A look back.** Done: `maykr history`, over the verb `history`: who did what, by time, for the
> Slayer in every Project and for a session in its own, with the words of a comment and the title a
> bead was made with. `--limit <total> --json` is the export. It is a view over the changes of the
> work stores, and nothing new is kept. See `docs/port/history.md`.

`PLAN.md`, step 12a, in place of "`changes --bead <id>`: the history of one bead":

> `changes --bead <id>`: the changes of one bead. `history --bead <id>` has what lies below it too.

`MANIFEST.md`, a row after the Mission, on one line, if the Slayer wants one:

> | **History** | Who did what, by time, across Projects. Not a new kind of record. | (a view over
> changes) | the journal of the work store |
