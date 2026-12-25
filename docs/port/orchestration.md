# Port: who waits for whom (`maykr waits` and the watch)

What the branch `p-orchestration` builds. In maykr several things stood still and nobody heard of
it. A session stopped without a report. An owner waited for a bead that was closed long ago. Work
was given up. A brief was never fetched. Now each of these wakes a seat or gives the Slayer a
notice, and one command shows what stands still. What it does not show is under "Open".

It is the port `orchestration`, as the critic cut it. This text is for `PLAN.md` and `MANIFEST.md`,
which the branch does not touch. The wording for both stands at the end.

## How it is used

```text
$ maykr waits
count: 3 of 3 total
waits[3]{bead,who,for,since,why,next}:
  maykr-7,sentinel@maykr/maykr-7,slayer,2h,Keep the old API?,maykr show maykr-12
  maykr-8,sentinel@maykr/maykr-8,maykr-7,40m,Add the importer,maykr show maykr-7
  maykr-9,uac@maykr,a place,5m,at most 2 Sessions run at once,maykr show maykr-9
```

- `who` waits, or is to be woken. `for` is the Slayer, a seat, a bead, an Arena, `a place`, `its
  Session`, `gate` or `landing`. What waits longest comes first.
- `next` is a command that ends the wait, or one that shows more. When a post ends it, it is
  written out: `maykr post sentinel@maykr/maykr-8 "<answer>" --about maykr-8`.
- `unknown` names the Arenas the daemon could not ask. It stands there only when there is one.
- `--limit <n>` cuts the rows, `count` keeps the total. `--json` prints the whole reply.

## Done

One commit for each point of the cut, two for the watch. The commits after them mend what a review
of the whole and the mutations found. The last six are from a second review: see "Tested".

1. **Reports that nobody heard.** Two default rules wake the UAC: `gave-up`, and `nothing-to-land`
   for a "done" without a head. For that a trigger on `session_ended` can say `head = true` or
   `head = false`.
2. **Stalls.** The Slayer gets one notice for each of four: a started session that does not fetch
   its brief, spent starts, a summon for a seat nobody can fill, a summon whose role has left the
   configuration.
3. **Waits end.** `maykr report waiting` is refused where nothing could end the wait: for the own
   bead (`bad_request`), a closed one (`closed`), an unknown one (`not_found`), a seat nobody can
   fill (`no_seat`). The session goes on and reports something else. One closed bead is no such
   wait: a question of the seat's own that the Slayer answered before the report. While that
   answer has not reached the seat, the report is taken and the answer wakes the seat. When the
   awaited bead closes, or the bead of the awaited seat, the rule `wait-over` wakes the owner. When
   an owner waits for the Slayer and has nothing in the Inbox, a notice says so there, once, at
   the report.
4. **A go starts what was assigned before it.** So it wakes an owner whose wait ended while there
   was no go.
5. **The view.** The verb `waits { limit? }` and the command `maykr waits`, for every seat and for
   the Slayer. It only reads.
6. **The watch.** The daemon finds a session that stopped without a report. The next section says
   how.
7. **The UAC's role** names `maykr waits`. An exit scene over the real forge and the real gate
   shows the whole way: a Sentinel stops in the middle of its work, is reminded, the UAC sees it in
   the view and posts to it, the same session goes on, and its work lands. The Slayer does nothing.

### How the watch works

It looks at every session that has fetched a brief, every half of `silent_after`. A session is
silent when its program has said for `silent_after` that it is not at work, and has said nothing
new in that time. Then, each step once per brief:

1. The session gets a line, typed by the rules for a pointer:
   `no report yet: go on, or run maykr report done, waiting or gave-up`
2. Silent as long again: the daemon records `timer_fired` on the bead. The rule `silent` wakes the
   UAC, twice per bead. After that the Slayer gets a notice.

The Slayer gets a notice in the place of step 2 when no UAC could help: the seat owns no bead, or
silent sessions take every place there is. And in the place of step 1 when nothing may be typed: the
program waits for a permission, shows a dialog, or a text stands in its input box.

What the daemon saw and did is in the ledger. One that dies and comes back reminds nobody twice.

## Decided

Reports and stalls:

- `gate` gets no `head = true`. The core refuses a gate without a head already.
- Both new rules are for epics, tasks and bugs. The report of a seat without a bead lies on the
  tracker, so the UAC's own report wakes nobody. Neither rule needs a go: it is news and starts no
  work. Under a hold the wake is kept until the hold is gone.
- A plain "done" while an older head still waits to land wakes the UAC once more.
- The four notices go through `stall`, or through the one place that tells (`tell`). The two stalls
  of a pointer had their notice before and are not told twice.
- A notice says what to do. Where the starts are spent it names the post that starts the seat
  again. That post brings the old summon along.
- A summon for a seat nobody can fill is told and not kept. One whose role has left is kept, and
  starts when the role is back.
- A notice on a decision that was answered no longer brings the question back into the Inbox. The
  new notices showed that defect; it was there before.

Waits and go:

- An owner gets `became_ready` for what it reported to wait for, and for nothing else. A
  dependency that closes while it works is no news to it.
- An answer wakes its asker by `r5`, as before. The close of that decision wakes nobody a second
  time.
- The Slayer answers when he likes, also between the question and the report of who asked. Both
  are requests to one daemon, and nothing puts the report first. `report waiting --bead
  <decision>` is taken then, as it was before this port, and the answer wakes the seat when the
  session is gone. That holds while the answer has not reached the seat: the daemon has not read
  it yet, or the summon for it waits for the seat. The wait is refused as `closed` when no answer
  is on its way: the question was dismissed, another seat asked it, or a session of the seat has
  fetched the brief of the answer. Refused in that moment, as it was at first, the session went
  on; a seat without a bead of its own then reported `done`, and the answer started it again.
- `became_ready` means: nothing is in the way of the bead any more. The meaning in the code and
  the reason in the brief are worded so that they are true for a go as well.
- A go given anew after a change counts as a go. One that is taken back does not, also where
  another go still covers the work. Nothing is recorded where the seat is woken anyway. Under a
  hold the start is kept.
- A narrow go that is given for all below counts as a go too. The store records one change for
  it: the list of what the go covered leaves the bead. It counts while the bead still carries the
  label of the go. A go that is taken back removes the label first.
- `became_ready` is put down once, also when the pump has no time for all its changes and reads
  the cause in parts: a go of two changes, or two beads that closed together. It is not put down
  beside one the daemon recorded behind that change and has not read yet. A fact an agent wrote
  does not stand for it.
- No notice about a wait for the Slayer when a hold stopped the session: the Slayer knows.

The view:

- It is worked out from the beads and the ledger when it is asked for. Nothing is stored for it. It
  asks no Arena: the daemon answers between two beats, and an Arena that hangs would hold up both.
- `unknown` is what the last beat could not ask. The ledger keeps that now. The rows about such an
  Arena stay, as they were known.
- What still has its time is no row: a session just started, a pointer just typed, a session that
  was reminded. A seat that is being woken is no row either; what its summon waits for is one.
- That a summon waits for a place is a mark in the ledger. The reason is exact, and not guessed
  from the number of sessions.

The watch:

- A statement of a program is known by the stamp of whoever made it (`Told::stamp`), never by its
  age. An age comes from the clock of whoever looks, and moves from look to look. For the mux
  adapter the stamp is the moment of the report. No stamp: nothing is concluded.
- It looks only at sessions the daemon started. It rests under a hold and while a summon for the
  seat is on its way: whoever types the pointer also tells when nobody answers.
- A silent session that was given a new brief, or that reported, no longer counts as silent, also
  before the next look.
- When an Arena was away and the program says the same as before, the time counts on.

## Decided (please confirm)

1. **A question the Slayer dismisses wakes who asked it. Not built.** Step 6b of `PLAN.md` says the
   opposite, so it needs the Slayer's yes. Until then the asker sleeps for good, and its lease rests
   with it. Only the view shows it: "maykr-12 is closed, and that woke nobody". With the yes it is
   one condition in `readied` (`landing.rs`). The test that holds today's behaviour is
   `a_dismissed_question_wakes_nobody_not_even_who_waits_for_it`.
2. **A go starts the work that was assigned before it.** The role file of the UAC promised it.
3. **Who hears of a silent session:** itself, once; then the UAC, twice per bead; then the Slayer.
   The Slayer comes first where no UAC can help, see "How the watch works".
4. **`silent_after = 120` seconds for each step.** It is on from the first install, and also where
   an existing `limits.toml` does not name it. `0` turns the watch off.
5. **The daemon never ends a silent session.** A hold does, and that is the Slayer's.
6. **The watch rests while a person is attached**, as in 1.0. When nobody can tell whether one is,
   the rules for a pointer decide: it types only into an empty input box.
7. **`timer_fired` has one meaning:** the session on this bead stayed silent past the daemon's
   deadline. A wait for a time (port `schedule`) should end as every wait does, with `became_ready`.
8. **Every seat may look at `maykr waits`**, as in 1.0.

## Left out

- By the cut: a command that stores a wait, one that clears it with evidence, `park`, a status page
  of the UAC, a daily list, a view in `maykr-hud`.
- Two kinds of rows. "Mail that is not handled": the daemon wakes that seat once more and then tells
  the Slayer. "Work with a go that nothing moves": there is no sharp rule for it yet.
- A count of the work without a seat: `maykr ready` has it.

## Open

Not every wait ends. These do not, and the view is where they show:

- A wait for a seat of the Project (`uac@maykr`) ends only when that seat posts. No rule tells that
  seat that somebody waits for it.
- Two owners that wait for each other. An owner that waits for a bead above its own.
- An owner that waits for a decision another seat asked is not woken by the answer.
- A seat that owns no bead has none to say on what it waits for. So the UAC's own waits are no rows.

The rest:

- When the UAC itself gives up, that stands on the tracker and no rule reacts. A rule that tells
  the Slayer would be a few lines.
- `maykr show` does not print the words of who gave up. The brief of the UAC names the command
  that does: `maykr changes --bead <bead> --json`.
- A go given anew, or given for all below, starts the work, but wakes no UAC: `r3` reacts to the
  label only, as before.
- The rule `silent` has a bound, as every rule. After the notice that follows it, a further
  silence on the same bead tells nobody anew until the Slayer changes that bead. The watch still
  writes down that the UAC was told, and the view names the UAC for it.
- For a beat or two a wait that just ended reads "is closed, and that woke nobody", with a post
  as the next step: the daemon has not read the close yet, or has not read its own fact. So does
  the wait of an owner for a question that was answered before its report, until the daemon has
  read the answer.
- A session that waits for a command in the background must not look idle, or it is reminded. Step
  10f of `PLAN.md` says that the program counts such work as working. Nobody has seen it here.
- The UAC cannot look at the screen of a silent session. It can read the bead, post, hand the bead
  on or ask. The port `watch` changes that.
- Each look costs one question to the mux for each session and one save of the ledger, once a
  minute with the shipped limits. That was not measured with a second Arena.
- When an owner waits, `maykr waits` goes through all changes of the Project once, to find since
  when. The store adapter holds them in memory. It was not measured with a long history.
- Three older notices (twice in `post.rs`, once in `worktrees.rs`) still build theirs by hand. They
  could go through `tell` as well.

## Needs the real world

**Do not call the hole "a session goes silent" closed before the first two were seen.** If either
fails, the watch never fires, and no test here would show it.

- Which status the real program reports after a turn. Step 10f saw `idle` at the start, `working`
  in a turn, and two kinds of `blocked`. It did not see `done` or `error`.
- Whether the stamp of a report holds while nothing happens. On a private server of the real mux it
  does, with a stand-in for the program.
- That the mux says who is attached, for a person at the real window.
- The reminder in a real session: does the model go on, or report?
- The case of the mux contract about the stamp on a second Arena. No second host was named here
  (`MAYKR_TEST_REX_SSH`), so it was not run there.

## Reused from vega 1.0

The design only, no code: 1.0 knows panes, hosts and a broker.

- `docs/design/orchestration.md`: one row with waiter, whom, why, age and the next command. A source
  that cannot be asked is named and never shown as empty. Reading a row is no answer.
- `vega uac park`: a closed or an unknown bead is refused, and a bead that closes wakes once.
- `plugins/post/src/supervise.rs`: one wake for each new state, also after a restart.
- `for_user` in `crates/vega-herdr/src/state.rs`: silence where a person works is that person's.

Not reused: the store of waits. 1.0 kept one beside the beads; here the bead and the ledger say it.

## Tested

- 93 new tests and two new cases in the contracts. They came before the code, step by step. Those
  that hold what was true already were green at once, and so were those the mutations asked for.
- Ledger contract, `what_was_seen_of_a_session_comes_back`: the fake, and the file of the daemon.
- Mux contract, `a_status_that_holds_keeps_its_stamp_and_a_new_report_has_another`: the fake, and
  the real adapter over a private server on this host.
- Killed after every side effect and started again: the wake at the end of a wait, the start by a
  go, the notice of a stall, the fact about a silent session. Each comes once. The reminder comes
  once at most: it is written down before it is typed.
- The exit scene goes over the real git forge and the real local gate. The mux, the store and the
  ledger in it are the fakes, and its sessions are scripted: no program ran.
- Some scenes of before now see more: a "done" without a head and a "gave up" wake the UAC, and a
  session that fetches no brief is told of. They say so. None was taken out.
- Mutations: 221 small changes to the new code and rules, 82 chosen by hand and 139 by a script
  (`&&` for `||`, `==` for `!=`, `any` for `all` in each line the branch adds). Five do not
  compile. 15 got through at first. For 14 there is a test now; the last one showed a check that
  decided nothing, and the check is gone. Three still get through. One changes nothing: `>=` for
  `>` between a go and an assignment, which are never the same change. Two are in the check in
  `react` for a reaction that is there already. It stood there before, and nothing shows it: the
  Inbox and the gate take the same thing twice as once.
- A last reading of the whole found what no mutation had: a go that is taken back counted as a go.
- A second review broke the code in 137 more places, one at a time. 121 went red at once. For
  twelve of the rest there is a test now. Four change nothing that a test here can show. A status
  that nobody told has no stamp, so naming it in `at_rest` decides nothing. The seat that is looked
  at is never among those somebody was told of. Whether a recorded `became_ready` stands before or
  behind the change that is read made no difference in any scene: before it, its summon is on its
  way. And a cleared hold may be matched for a bead without an owner too: its rule wants one.
- That review found two defects, both in the start by a go, and mended them test first. A narrow
  go that was given for all below started nothing. And a pump that read a go in two parts put
  `became_ready` down twice, so the seat was woken twice. See "Waits and go". 19 tests are new.
- The dress rehearsal found a third after the merge, in scenario 1. Its Slayer answers the moment
  the question is in the Inbox, and that answer reached the daemon before the planner's
  `report waiting --bead <decision>`. The report was refused as `closed`, and the session stayed
  until its stand-in gave up. No test here had an answer before the report. It is mended test
  first, see "Waits and go". Three tests are new, and twelve breaks of the new check go red.

## For an installation that is there already

- A Project with a `rules.toml` of its own does not get the four new rules, nor the new words of
  `ready-assigned` and `ready-unassigned`. They are to be added by hand. Without the rule `silent`
  a silent session is reminded, and then only the view shows it.
- A `roles/uac.toml` that is there keeps its text. The line about `maykr waits` is to be added.
- A `limits.toml` that is there needs no change, see "please confirm", 4.
- The ledger file of before is read as it is.

## For whoever merges this

- `Config` has a new field, `silent_after`. Every test that builds one by hand must name it.
- `LedgerState` has `unreachable` and `watched`, `Intent` has `at_cap`, `Told` has `stamp`.
- `default.toml` has 22 rules. The new ones stand before `landing`, which must stay the last. The
  number stands in `IDS` (`default_set.rs`) and twice in `output.rs` of the CLI's tests.
- `Verb::Waits` stands in the usual lists: `request.rs`, `api.rs`, `again.rs`, `commands.rs`,
  `render.rs`, `every_verb`, `busy().lines()`, and the commands the daemon's `tests/roles.rs`
  knows. The lists in `identity.rs` do not name it: every seat may call it, and the Slayer.
- With the port `watch`: the notices that say "look at it there", and `next` of a row about a
  session that must be looked at, should name `maykr session show <seat>`.
- With the port `seat`: the session of a taken seat runs under an id the ledger holds no summon of.
  So the watch leaves it alone. A test that says so belongs to the merge.
- With the port `schedule`: see "please confirm", 7.
- Points 1 to 4 touch no verb and no mux. If the branch is split, they can land first.

## Wording for the other files

`PLAN.md`, a new step:

> **Who waits for whom.** Done: `maykr waits` over the verb `waits`, the watch for silent
> sessions, four default rules (`gave-up`, `nothing-to-land`, `wait-over`, `silent`), the missing
> notices about summons that stand still. See `docs/port/orchestration.md`. The watch counts as
> proven when step 11 has seen the status of the real program after a turn, and its stamp.

`PLAN.md`, the open points this answers:

- Step 4, no rule reacts to "gave up" or to "done" without a head. Step 6, no default rule reacts to
  "gave up"; a bead the daemon closes without a landing wakes the UAC by no rule. Closed: `gave-up`,
  `nothing-to-land`.
- Step 6, nothing records `timer_fired`. Closed: the watch does.
- Step 6, "overdue", "starts spent" and "undeliverable" give no notice. Step 10k, a session that
  cannot start for good tells the Slayer nothing. Closed: a notice each, and a post starts it again.
- Step 9, a session that goes silent is no crash, and what to do about it is not decided. Decided:
  a line typed through the Mux, then the UAC, then the Slayer. Nothing ends the session.
- Step 6b, a dismissed decision wakes nobody. It stays so until the Slayer has said yes.

`MANIFEST.md`:

- The row **Clock**: "Time events: lease expiry, missing receipt, hold not confirmed, a session
  that stopped without a report." The fact of the last one is `timer_fired`. It has no other
  meaning.
- The row **Session**, after "No report is a crash.": "One that stops and stays is reminded once;
  then the UAC hears of it."
- "Summoning", a sixth point: "An owner that reported what it waits for is woken when that is
  closed. `maykr waits` shows who waits for whom."

`docs/reuse-from-vega1.md`, section 11, at the end of the verdict:

> The rules of `supervise.rs`, `for_user` of `crates/vega-herdr/src/state.rs` and the view of
> `docs/design/orchestration.md` were reused as design in the port `orchestration`
> (`docs/port/orchestration.md`): `silence.rs` and `waits.rs` of `maykr-engine`.
