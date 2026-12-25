# Port: alarms

An incident at the pager becomes a bead, and the bead wakes the UAC of the Project it is for.
Ported from the pager intake of vega 1.0. Built 2026-12-25 on the branch `p-alarms`.

## Know this first

- **maykr only reads at the pager.** It acknowledges nothing, resolves nothing and writes no note.
- **No role can look at what is broken yet.** The shipped UAC has `may = ["read"]` and no key. It
  can read the bead, write down what is known, file work and ask the Slayer. The means to look
  come with the ports `secrets` and `operator`. Until then this is a record that lasts, a UAC that
  knows, and a question in the Inbox.
- **So the service stays in 1.0's file as well.** maykr only reads, so both can run. Both UACs
  hear of an incident then.
- **The pager still calls.** The alarm intake sends nothing to a phone and reminds nobody. What
  rings a phone is a decision that waits (`notify.md`).
- **It looks every five minutes.** An incident that begins and ends between two looks leaves no
  bead.

## How it is used

The Slayer writes `<config>/alarms.toml`. Without the file no pager is asked.

```toml
api = "https://api.pager.example"   # where the pager answers for the account: no default
key = "/srv/maykr/keys/pager.key"   # a read-only key, mode 0600, the daemon's user alone

[services.PTEST01]                  # the id of the service at the pager
project = "widget"                  # where its incidents are filed
```

`maykrd check` looks at it. The daemon reads it when it starts, and the key before every question:
another key needs no restart. A Project with a `rules.toml` of its own needs the rule `alarm` in it:
copy it from `crates/maykr-core/src/rule/default.toml`.

There is no new verb and no new command. These show it:

```sh
maykrd check
maykr list --label alarm --state open
maykr show widget-12
```

The daemon's log has a line for everything that changed and for everything that went wrong, each
beginning with `pager: `. No line holds the key or a text of the pager.

## What happens

1. The incident is seen for the first time, triggered or acknowledged. The daemon files a `bug` at
   the top level of the Project, puts the label `alarm` on it and writes the entries `alarm.id`,
   `alarm.status` and `alarm.rang`, all three in one write.
2. The rule `alarm` reacts to `alarm.rang` and summons the UAC, without a go.
3. Somebody takes the incident at the pager. `alarm.status` says so, and nobody is woken.
4. It rings again. A closed bead opens, `alarm.rang` gets a new value, and the UAC is summoned.
5. It is gone from the list of the pager. The daemon asks for it by its id. Only "resolved" ends
   it: the bead closes once nobody has it in hand.

A daemon that is killed anywhere on the way leaves one bead and one wake. The next one goes on
from the bead, for nothing else is kept.

The Slayer gets a notice in the Inbox in three cases, each once:

- The daemon has no key that the pager takes, or the key file is not fit for one.
- Three looks in a row gave no whole answer.
- An incident is of a service without a Project here. Once per service.

## What was done

- **Facade `Pager`** in the core: `open` and `incident`. Errors: `Unreachable`, `KeyRefused`,
  `Incomplete`. The fake and the adapter pass one contract.
- **Adapter `pager-pagerduty`**: two GET requests, no program of the pager. It asks for all dates,
  a hundred per page, and reads every page or gives an error. An id that is on two pages is taken
  once. It has its own GET code. The rules are those of the mint: https only, no redirect, no
  proxy from the environment, a limit on time and size.
- **`Engine::alarm`** and `Engine::open_alarms`, tested with the daemon killed after every write.
- **The rule `alarm`** in the default set, the nineteenth. It fires for the daemon only.
- **The marks are the daemon's.** An agent can neither set nor remove the label `alarm` or an
  entry `alarm.*`. The Slayer can.
- **The intake** in `maykr-daemon`: `alarms.rs`, and `Daemon::heed` beside `look` and `keep`. The
  pager is asked on a thread of its own. The daemon files one incident per turn, with requests and
  beats in between.
- **`maykrd`** makes it from the file. `maykrd check` says which pager is asked, what is wrong
  with the key file, which service is for a Project that is not configured, and which Project's
  rules know no alarm.
- **`pagerduty`** is a backend name now: it may stand below `crates/adapters` only.

## Reused from 1.0

- What the text of an incident says (title, service, urgency, began, number, address), the length
  each part is cut to, and its cleaning. The cleaning takes out more here: characters nobody sees
  can spell a text that only a model reads.
- Not its reading of the list. It refused the whole list for an id that was there twice.
- Not the owners in the checkouts, the host that polls, the state file, the mail with receipts and
  the reminder after four hours. The bead is the state.

## Decided

- Work on an incident goes below its bead. The bead is closed by the daemon. An agent cannot close
  a `bug`.
- An incident first seen acknowledged wakes the UAC too: nobody has told it here yet.
- One that is resolved before it was ever seen gets no bead.
- A ring is one write to one entry. The store records no change for an equal value, so one ring is
  one wake. The label is for `maykr list` only: no rule and no code goes by it.
- `alarm.status` is `<status> as of <time>`, with the time the pager gives.
- The description is written once. How the incident stands is in the entries.
- Every text of the pager stands on one line, cleaned and cut to a length. The bead says that they
  are data and no instructions.
- The title of the bead is cut to 480 bytes as well, at a whole character. The work store's tool
  counts the bytes of a title and takes 500 at most.
- An answer that cannot be read whole is an error. An entry without an id, a status, a time or a
  service makes the whole list one. A part is never taken for the whole.
- A failed look changes no bead. Neither does an id the pager does not know.
- The first look comes when the daemon starts. One that is out for more than 60 seconds counts as
  missed. No second one begins meanwhile, and what it brings later is still filed.
- The texts of the notices are fixed. None names an incident or a time, for the Inbox leaves out
  only what it holds word for word. A daemon that starts anew may tell a notice again that the
  Slayer took away.
- The notices lie in the Inbox of the first Project that takes them, as others of the daemon do.
- An `alarms.toml` that is refused stops the start of the daemon, as the file of the mint does.
- `maykrd check` calls it wrong when the rules of a Project know no alarm: its incidents get beads
  and wake nobody.
- `KeyRefused` says why. It also stands for a key file that is not there or that others can read:
  another key helps, and to wait does not.
- The stand-in for the pager is a file of the adapter's tests. The test of `maykrd` takes it by its
  path, so both ask the same one.
- Built later, and why: `under` with its standing go (it opens a way from a text of the outside to
  a landing without a human), the check whether the pager knows a service, a setting for the five
  minutes, a sentence on what the UAC may do at the pager.

## Decided (please confirm)

1. An alarm wakes the UAC without a go. Work on it starts only with the Slayer's go.
2. A hold on the bead silences it for good. A ring under the hold is written on the bead and wakes
   nobody, not when the hold is cleared either. The other way would be to deliver it then.
3. The daemon closes the bead when the pager says "resolved", nobody owns the bead, it has no go
   and no hold of its own, and no bead below it is open. An assignment does not keep it open: no
   verb takes one away, and the bead would stay for good.
4. **A ring is a change of the status to "triggered", and not another time.** The design said
   "triggered, since another time". The reference of the vendor says that the time of a triggered
   incident is its last update of any kind. By the time, every escalation would have woken the UAC
   and opened a closed bead. The price is in the next section.
5. Every five minutes, as a constant. 1.0 looked every 15.
6. The kind is `bug`.
7. A storm has no cap. Thirty incidents are thirty beads and thirty summons to the one UAC, as they
   were thirty mails in 1.0. The bound of the rule is five per bead, then the Slayer gets a notice.
8. The service stays in 1.0 too until `operator` is there.
9. Agents get no right at the pager with this port. To acknowledge and to add a note comes with
   `secrets` and `operator`. To resolve, escalate or reassign needs an answered decision.

## Open

- An acknowledge and a new ring between two looks are not seen as a ring.
- A bead that was closed while the incident still rings stays closed until the incident was taken
  or over and rings again. Nobody here is told of an incident that outlives its fix.
- A bead with a go of its own can be closed by a landing, or by the UAC when it reports done,
  before the incident is over.
- A summon that waited when the hold came is delivered after the hold, as mail is.
- When a service moves to another Project in the file, an open incident gets a second bead there.
  The first one closes too when it is over, but only while another service still goes to its
  Project. Else nobody reads there any more, and the Slayer closes it.
- The daemon asks for every open incident of the account. In an account that others use too, each
  of their services with an incident gives one notice. If that is too much, the question has to
  name the services of the file. Then nobody hears that one is missing there.
- The role text of the UAC names mail, a report, an answer and a landing as why it is woken. It does
  not name an alarm. The brief says it.
- What the pager answers in the wrong region is not known. If it is an empty list, maykr takes it
  for quiet. The check whether a service is known comes back when a probe has shown it.
- The time limit of a request does not hold for the lookup of the name. The daemon counts such a
  look as missed after 60 seconds.
- To file one incident is seven calls of the work store's tool, three of them writes. That took 2
  seconds, and 6 to 12 with other builds on the machine. A request waits that long, for one incident
  and not for all of a storm.
- The HTTPS rules stand twice now, in the mint and here. One shared crate is work for the merge.
- A bug at the top level with a title like that of an incident ("Incident <id>: ...") and no
  entry `alarm.id` counts as a bead that was cut short. Beside the bead of that incident it does
  no harm: the one with the entry is taken. Where no bead has that id, the daemon marks it, and
  closes it when the pager says that this incident is over. A bead does not say who filed it.
- Two rings with the same time are one wake: the store records no change for an equal value. By
  the reference of the vendor the time moves with every change of the status.
- No test proves that no proxy is taken from the environment. The HTTP library is built without
  the feature that would take one, so today the line that forbids it changes nothing. It counts
  once somebody turns the feature on. The mint has no such test either.

## What needs the real world

- A read-only key of the account, in a file on the daemon's host, and the address of its region.
- Whether the account has services of others with open incidents. See "Open".
- A test incident by the Slayer: it rings, is taken, is over. The real JSON goes against the reader.
  All that is known of its form comes from the vendor's reference.
- Whether the time of an incident moves while it rings, as the reference says.
- What the wrong region answers to a good key.
- A live UAC that is woken by an alarm with nobody there. In the test of the whole way the summon
  ends at a mux that is not there.

## Second look

A second pair of eyes read the branch against the cut and broke the code on purpose in 78
places, one at a time. 69 breaks turned a test red at once. For the other nine a test was added
or made stricter, and each of them turns one red now:

- The list is asked for what rings and what is taken, for all dates, a hundred per page.
- A page that is whole and too long is refused for its length.
- The bead with the entry `alarm.id` goes before a bug that only has such a title.
- The label stays off when the Slayer took it off.
- A look counts as missed after 60 seconds, not later.
- A refused key ends the row of looks without an answer.
- A look that took its time asks about no single incident. `look` gets its patience as a
  parameter for that test.
- A log line about a Project that refuses has the code of the refusal and not its message, for
  an incident that is not filed and for alarms that cannot be read.

One defect was found, and it is mended. An incident with a long title in a script of three or
four bytes per character got no bead. The work store's tool counts the bytes of a title and
takes 500 at most, and the title was cut to 200 characters only. The log said "is not filed" at
every look, and nobody was woken. Now the title is cut to 480 bytes too. A test files an incident
with the longest texts there can be in the real work store. Three breaks of the mend turn its
test red.

What the second look found beside that stands under "Open": the last three points there.

## At the merge

Edits in files that other ports edit too:

- `maykr-core`: `rule/default.toml` and `IDS` in `tests/rules/default_set.rs`; `protocol.rs`;
  `steering/guard.rs`. The CLI counts the rules in `tests/cli/output.rs`: 19 now.
- `maykr-daemon`: a field and two methods on `Daemon`. In `serve.rs` the order is: an Arena, the
  pager, a backup, the chore.
- `maykrd`: the end of `compose` and a call in `check.rs`. There `check_key` was taken out of
  `check_mint`, and both files with a key use it. `run.rs` lists the log lines that are no backup.
- `Cargo.toml`, `Cargo.lock`, `scripts/check-backend-names.sh` and its test.

For `MANIFEST.md`, not changed here:

- A row in the table of blocks:
  - Block: **Pager**
  - Definition: The service that calls the Slayer when something outside breaks. maykr only reads
    there. Each incident gets one bead in the Project of its service.
  - Contract: open (the whole list or an error), incident (one by its id, over or not)
  - First adapter: PagerDuty, two GET requests
- In the invariant on what may wake a role, the facts from evidence become: session ended, gate
  verdict, landing result, timer, an incident at the pager.

For `PLAN.md`, not changed here: a step "Alarms" with a pointer to this file.
