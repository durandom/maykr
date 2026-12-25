# Port: notify, the Bell

A decision that waits in the Inbox and that nobody answers rings the Slayer's phone, through a
program the Slayer names. Built 2026-12-25 on the branch `p-notify`.

## Know this first

- **Nothing here has rung a phone.** The tests and the rehearsal ring a script. The times are
  what was agreed for vega 1.0. No phone ever rang by them there either: they are defaults and no
  lesson.
- **Without `bell.toml` nobody is rung.** The log says so at every start.
- **A ring only tells.** A tap on the phone answers nothing. The Slayer answers with `maykr answer`
  or `maykr-hud`, over ssh from the phone, in a shell of the daemon's user on its host.
- **Only decisions ring.** A notice waits unseen: a refused landing, a bound that is used up, an
  Arena that does not answer.
- **The question and its options leave the host.** Where they go is up to the program.
  `maykr ask --help` tells the agents to put no secret into them.

## How it is used

The Slayer writes `<config>/bell.toml`. Only `[channel] program` has to be there. The numbers and
the quiet hours here are the defaults. Without `args` the program gets none.

```toml
after  = 900             # seconds a decision waits, from when the daemon first saw it
remind = 3600            # seconds from that same moment to the second ring, the last one
quiet  = "22:30-07:30"   # nothing rings then, by the clock of the daemon's host

[channel]
program  = "/opt/bell/push"   # by its absolute path
args     = ["--strict"]       # given to it as they are written
patience = 60                 # seconds one ring may take
```

The daemon reads the file when it starts.

```sh
maykrd check   # is the file read, is the program there and may it be run; does not run it
maykrd ring    # rings once, now and whatever the time; exit 1 if the program did not take it
```

`maykrd ring` needs no daemon and writes nothing. Run it as the daemon's user on its host: then it
goes the way the daemon's rings go.

What the program has to do:

- It finds the title as the first line of its standard input, and then the text.
- It ends with exit code 0 when the ring was taken, and with another one when it was not. A program
  that ends with 0 whatever happens hides every failure.
- It ends by itself, within its `patience`. One that leaves something running that holds its output
  open counts as running. Its ring is taken for one that did not arrive, and the phone rings
  again every minute.
- It finds two variables: `HOME`, that of the daemon, and `PATH=/usr/bin:/bin`. It runs in `/`.
  Nothing else of the daemon's environment reaches it.
- Its arguments are in no log, no error and no Inbox. But every user of the host sees them in the
  list of processes. A secret belongs into a file the program reads.

With the Moshi hook as the program: `args = ["notify", "--strict"]`. Without `--strict` it ends with
0 for a push that was not taken.

## What the phone shows

```text
A decision waits: widget-12
widget-12: Keep the old API?
1. keep
2. break
Recommended: keep
Asked by uac@widget.

maykr answer widget-12 --project widget --option keep
```

The last line answers the decision with what is recommended. It does so only when that is one of
the options and is shown whole. Else the line ends with `--option <option>`, or with
`--text <text>` when there are no options. A shell refuses both as they stand, so nothing is
answered by mistake.

The option and the id of the bead are written so that a shell reads each back as one word, whatever
is in them.

## What happens

1. A minute after its last look the daemon reads the Inbox of every Project, one per turn. Requests
   and beats go in between.
2. For a decision it has not seen before it writes down the time, in `<state>/bell.json`.
3. After 15 minutes it rings. The Inbox is read again before every ring: a decision that was
   answered or dismissed meanwhile does not ring.
4. An hour after it was first seen it rings once more, and then never.
5. Quiet hours hold a ring. At their end a decision rings once, however many of its two rings they
   held.
6. A ring that did not arrive is tried again with every look. The Slayer finds one notice about it
   in the Inbox, with the program and why it failed. There is no second one until a ring arrives or
   none is due any more. After that, the next ring that fails brings a new one, unless the old one
   lies there. A reason that changes is a line in the log and no second notice.
7. A daemon that is killed anywhere on the way costs one more ring at most.

The daemon's log has a line for every ring that arrived, and for one that did not when the reason
is new. Each begins with `bell: `. No line holds a text of the work.

## What was done

- **Facade `Bell`** in the core: `channel` and `ring`. A `Ring` is a title and a text. Errors:
  `Unreachable`, `Refused`. The fake and the adapter pass one contract.
- **Adapter `bell-program`**: runs the program once per ring.
- **`Api::waiting`**: the Inbox of one Project, for the daemon itself.
- **`Ringing`** in `maykr-daemon`, in `bell.rs`, with the text of a ring, the reading of `bell.toml`
  and `bell.json`. `Daemon::ring` stands beside `look` and `keep`, with a line of its own in the
  loop. What rings does so on a thread of its own: a channel that hangs holds up no request and no
  beat.
- **`maykrd`** makes it from the file, notes when the file is not there, has a line about it in
  `maykrd check`, and has `maykrd ring`.
- **`maykr ask --help`** says that question and options may go to the Slayer's phone.
- **A scene of the rehearsal**, `a_question_nobody_answers_rings_the_phone`: the planner asks, the
  phone rings, and the command of the ring answers.

Not built, as the critic of the design cut it: a tap that answers, buttons, a channel over HTTPS,
verbs and commands of `maykr` for the Bell.

## Reused from 1.0

- The reading of a time of the day and the comparison for quiet hours over midnight.
- The cleaning of what an agent wrote, with its test. It takes out more here: the characters that
  turn the direction of a text. With them a command could look other than what it runs.
- The rules: ring after a while, once more, then never; quiet hours hold; a failed send is no
  receipt; an unknown state answers nothing.
- Not `local_minute`: it needs `unsafe`, which maykr has nowhere. `/bin/date` is asked, and only
  when a ring is due.
- Not the levels, the receipts, the presence of the Slayer and the channels.

## Decided

- The time of a decision begins when the daemon first sees it. A bead does not say when it was
  made. So a ring may come late, and never early.
- `bell.json` holds ids, times and why nothing rings. The Inbox alone says what waits. The file may
  be lost at any time: every decision that waits is new then. It is not forced onto the disk: when
  the power fails, one more ring.
- An Inbox that cannot be read is no empty one. Its decisions keep their time, and nothing rings for
  them until it can be read. The log says it once.
- While the system does not say what time it is, it is quiet, and the Slayer is told.
- A clock that is set back makes a decision wait its time anew, and no longer than that. When it
  rang goes back as far. So it keeps what it has still to come: its last ring, or none.
- One ring at a time. One that fails does not hold up that of another decision.
- What an agent wrote stays on one line and is cut: a question to 500 characters, an option to 100,
  nine options and the number of the rest.
- A file that is refused stops the start of the daemon, as that of the mint does. A program that is
  not there does not: the Slayer is told when a ring fails.
- The second ring may not come before the first: `remind` must be more than `after`.
- `maykrd ring` rings in quiet hours too.

## Decided (please confirm)

1. **The channel is a program the Slayer names by its absolute path.** On the first install that can
   be the Moshi hook's `notify`, with `--strict`: it is what rings the phone in 1.0 today. A server
   of one's own is a change in `bell.toml`.
2. **A tap answers nothing**, as in 1.0.
3. **The ring carries the question and its options**, and goes where the Slayer's program sends it.
4. **Only decisions ring**, for agents can write notices. The price: a refused landing waits unseen.
5. **The times are 1.0's**: after 15 minutes, once more an hour after the daemon first saw it, quiet
   from 22:30 to 07:30.
6. **`maykrd check` does not run the program**, it looks at its path and its mode. `maykrd ring`
   runs it.
7. **The Bell is a block of its own** in the manifest, beside the Inbox. The row is below, as a
   proposal.

## Open

- `maykrd check` does not know that rings fail. The notice in the Inbox, the daemon's log and
  `maykrd ring` do. Who dismisses the notice while a decision still waits is not told of it again.
- A ring that takes longer than its `patience` counts as not arrived, though it may have. Then the
  phone rings again.
- A decision that was closed by hand, and not answered or dismissed, no longer rings: since the
  merge with `orchestration` the Inbox does not list a closed decision. No test pins this.
- With `trust = "login"` the command of a ring needs the Slayer's login where it is pasted. With
  `trust = "none"` it does not.
- A daemon that is told to stop does not wait for the ring that is out. It rings once more after the
  next start.
- The first ring comes up to two looks after the 15 minutes: one to see the decision, one to find
  that it is due.
- The text is written for a phone and was read on none.
- Nothing bounds how many decisions a Session asks. So nothing bounds how often the phone rings:
  twice for each of them.
- A Project that was taken out of the home by hand stays in `bell.json`. Its decisions count as due
  from then on. So a trouble the Slayer was told of ends only when a ring arrives.
- Quiet hours cannot be switched off. The shortest are one minute long.

## What needs the real world

After the first install (`PLAN.md`, step 11), on the daemon's host:

- `maykrd ring` with the Slayer's program, and a look at the phone.
- Whether a command that is copied from a notice reaches the shell on the phone unchanged.
- With the Moshi hook: whether it is paired on that host, whether it finds what it needs with
  `HOME` and `PATH` alone, and whether what it seals covers `notify`. Only its help texts were
  read, those of 0.4.54 on another host. Nothing was sent.
- Whether 15 minutes, an hour and the quiet hours are right.

What may come later, and what comes first:

- A tap that answers needs the trust model, the Slayer's word that a tap is their answer, and a ring
  that has worked. Then look at the hook's `ask --options` before a protocol is made.
- A notice that means a standstill needs a mark that no agent can write.

## At the merge

Edits in files that other ports edit too:

- `maykr-core`, `maykr-testkit`, `maykr-daemon`: a module at the end of each `lib.rs`, and in
  `maykr-api` at the end of `api.rs`. The testkit's `FakeProjects` has `make_available`.
- `maykr-api`: the head of `bounds.rs` names the jobs of the daemon. A look into an Inbox is one.
- `maykr-daemon`: a field and two methods on `Daemon`. In `serve.rs` the order is: an Arena, the
  bell, a backup, the chore. With the port `alarms`, the pager goes before the bell. `passed` in
  `backups.rs` is `pub(crate)`, as in that port.
- `maykrd`: the end of `compose`, a call in `check.rs`, where `is_program` is `pub(crate)`, an arm
  and two lines of help in `main.rs`. `run.rs` lists the log lines that are no backup, in the form
  the port `alarms` has: put both words into one list.
- `maykr-cli`: what `ask` does, in `commands.rs`.
- `Cargo.toml`, `Cargo.lock`, `docs/reuse-from-vega1.md`, `tests/rehearsal.rs` and
  `tests/stage/mod.rs` of `maykrd`.
- `scripts/check-backend-names.sh` is as it was: no product is named.

For `MANIFEST.md`, not changed here, a row below the Inbox:

- Block: **Bell** *(proposal)*
- Definition: What rings the Slayer when a decision waits and nobody answers. It only tells: the
  answer goes the way of the Inbox.
- Contract: ring (taken, refused or no answer)
- First adapter: a program the Slayer names

For `PLAN.md`, not changed here: a step "Bell" with a pointer to this file, and `maykrd ring` in the
list of what step 11 tries on the real host.
