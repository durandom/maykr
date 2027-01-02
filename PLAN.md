# PLAN

Status: draft 2, 2026-12-23. This file is the only tracker until step 11; after that, beads.
Read `MANIFEST.md` first. `docs/scenarios.md` holds the scenario walk, the label vocabulary,
the rule and role file fields and the contract changes this plan builds on.

## Goal of the MVP

On two Arenas (ganymede with the daemon, triton for Sentinels), against one central work
store, with maykr itself as the first Project:

- Scenario 1: an idea becomes a Mission, the Slayer says go, a UAC has Sentinels build it, it lands.
- Scenario 3: a stuck Sentinel's question reaches the Slayer and the answer flows back.
- Scenario 4: a hold stops running work.
- Scenario 5a and 5b: a dead session and a daemon restart lose nothing and start nothing twice.
- Scenario 10: UAC and Sentinel on different Arenas.

No human types into a session in any of them.

## Rules of the build

- One plain Claude session in this repository. No vega 1.0 tools, shims or hooks.
- Test first. Every block: contract tests, an in-memory fake that passes them, then the real
  adapter that passes the same tests.
- The core is built and tested against fakes only. Real adapters are tested in throwaway
  directories and databases. Nothing is installed on a host before step 11.
- A backend name outside its adapter fails the check.
- Code may be copied from vega 1.0 (`../vega`) when it fits a contract here; it arrives with
  its tests or gets them first.
- The everyday check is `sh scripts/check.sh`: no real tool, no waiting on a clock, about a
  minute. A test that needs either carries `#[ignore = "full check: <why>"]`, and nothing else
  does.
- Whoever changes an adapter runs its marked tests too, before he hands over:
  `sh scripts/in-memory-tmp.sh cargo test -p <crate> -- --include-ignored`.
- Before a landing the everyday check runs, as the gate of the Project. Beside it the CI runs
  the full check; while that is red on `main`, nothing new lands until it is mended.
- Before every install `sh scripts/gate.sh` ends with 0 once: the full check with the tools the
  CI does not have, and the rehearsal.
- One step at a time. A step is done when its exit test passes and the everyday check is green.

## Steps

- [ ] 0. **Prerequisites** (see below) are named, and those needed for steps 1 to 10 are met.
- [x] 1. **Skeleton.** Cargo workspace, one `check` command (fmt, clippy with warnings as
      errors, tests), the backend-name check, CI.
      Exit: `check` is green on an empty workspace and red when `bd` is named in the core.
      Decided: the check is `sh scripts/check.sh`; `mise run check` only calls it. The script
      sets `CARGO_TARGET_DIR` to `target/` here itself.
      Decided: the backend names are bd, dolt, rex, gh, github, claude, herdr, nats, matched in
      any case in `.rs` and `Cargo.toml` files under `crates/` outside `crates/adapters/`.
      Decided: a name counts as a whole word when no letter or digit touches it. The underscore
      ends a word, so `bd_show` fails and `bdd` passes. A name inside a CamelCase identifier
      (`BdStore`) is not caught.
      Decided: the backend-name check exits 2, not 0, when it cannot run (no `crates/`, a
      failing grep).
      Open: the CI workflow is written but has never run; this repository has no remote yet.
- [x] 2. **Core types.** Actor and its kinds, seat address, bead kinds, numbered change,
      reactions, reports. No IO.
      Exit: the types round-trip and reject malformed input.
      Decided: `ProjectKey` is a short slug: lowercase letters, digits and dashes, first a
      letter or digit, at most 64 bytes. It is the `<project>` of a seat address; the mapping
      to a git remote comes later. `RoleName`, `ArenaName` and `RuleId` follow the same rule.
      Decided: `SessionId` follows the `BeadId` rule (not empty, no whitespace, no `/`, no
      `@`). Both refuse control characters too.
      Decided: `CommitId` is a full commit id, 40 or 64 lowercase hex digits. A branch name or
      a short id is refused, so a head or a base always names one commit.
      Decided: the text of a `SummonId` is `<change number>:<rule>:<seat>`, for example
      `42:r3:sentinel@maykr/maykr-12`. It parses back into its parts; a number written as `042`
      or `+42` is refused.
      Decided: `Timestamp`, `ChangeSeq` and `ClaimNumber` are unsigned 64-bit numbers.
      Decided: in JSON, ids, seat addresses and fixed words are strings (`in_progress` for
      the state), and enums with data are objects with a `type` field in snake_case. Unknown
      fields are ignored.
      Decided: an `Actor` prints as `slayer`, `maykrd` or its seat address, and `maykrd` is the
      daemon's `type` in JSON. The printed form leaves the session out, so it does not parse
      back; JSON does.
      Decided: labels, field names and field values are plain strings for now (`before` and
      `after` are optional text). A comment change carries its addressee, not its text; lease
      expired and timer fired carry no data. Steps 3 to 6 add what they need.
      Decided: a label is reserved when it starts with `steer:` in any case, leading
      whitespace ignored, so a near-miss spelling cannot slip past the test.
      Decided: one `ParseError` for all text forms; `serde_json` is a dev-dependency only.
- [x] 3. **Bead.** Contract tests, fake, then the `bd` adapter.
      Exit: both pass the same contract tests, including claim numbers and numbered changes.
      Done, first half: the facade (`maykr_core::BeadStore`), the fake
      (`maykr_testkit::FakeBeadStore`) and the contract suite (67 cases); the fake passes it.
      Done, second half: the real adapter (`maykr-bead-bd`, `crates/adapters/bead-bd`) on `bd`
      1.4.2 with its embedded engine passes the same suite (72 cases by now), one store
      directory per case.
      Decided: the real adapter follows after step 6, because steps 4 to 6 need only the fake.
      Decided: facades are synchronous traits. They are object-safe, name no IO type and
      return typed errors. Writing verbs take `&mut self`, the time and the actor.
      Decided: the contract suite is the macro `maykr_testkit::bead_store_contract!`. It expands
      to one named test per case, each against a new, empty store.
      Decided: a writing verb returns only what the caller cannot know (the new id, the claim
      number). What it changed is read with changes-since, the one path for seeing changes.
      Change numbers start above zero, so cursor 0 gives everything.
      Decided: the store never reads a clock. The time handed to a verb is stamped on its
      changes; only `claim` judges by it.
      Decided: the owner of a bead is a seat, not a session. `claim` names the owner apart
      from the actor, so the store does not decide who may claim for whom.
      Decided: a lease holds up to and including its expiry time; a claim later than that
      takes the bead over. Until then every claim is refused, the owner's own seat included:
      it renews.
      Decided: the claim number is the only fence for renew and release. Any number but the
      current one is refused; a bead without an owner answers "not owned". A renewal after the
      lease ran out succeeds while nobody else has claimed.
      Decided: the state is derived, no verb sets it: closed after close, in progress exactly
      while the bead has an owner, open otherwise.
      Decided: `ready` takes no time. An owner whose lease ran out is still an owner until the
      bead is released or claimed anew (unknown stops). `ready` ignores steering, assignment
      and children.
      Decided: `close` is refused while a bead directly below is not closed; the error names
      those beads. Nothing cascades, and the rule guards the moment of closing only: a closed
      parent takes new and reopened children.
      Decided: `close` on an owned bead ends the claim first (released, then closed). A closed
      bead cannot be claimed; it still takes comments, labels, dependencies and updates.
      Decided: a dependency that would make a bead wait for itself, directly or through
      others, is refused. Both beads of a dependency must exist.
      Decided: the fields of a field change are `title`, `description`, `acceptance` and
      `metadata.<key>`. The three texts are empty when not given, never absent. One update
      records one change per field that got another value, in that order, metadata by key.
      Decided: `list` and `ready` answer in creation order. A filter's conditions must all
      hold; its parent condition means directly below.
      Decided: the change kinds gained dependency added and removed, renewed and reopened;
      claimed now carries the owner and the end of the lease. A comment carries the number of
      the change that added it.
      Decided: `assign` to the seat already assigned changes nothing; there is no verb to take
      an assignment away. Labels and metadata are stored as given, unchecked.
      Decided: one error, "not available", stands for a store that cannot be asked. The fake
      never gives it.
      Closed in step 6: the facade had no verb for the facts the daemon records from evidence
      (session ended, gate verdict, landing result, lease expired, timer fired). It is
      `record_fact` now.
      Decided: `bead_store_contract!` takes a second argument, `unless <expression>`: a reason
      not to run, as the Mux suite has it. The adapter's tests need `MAYKR_TEST_BD`: the
      absolute path of a `bd` 1.4.2 binary, or `skip`. Without it they fail and name it. CI
      downloads the release binary, checks its sha256 and runs them.
      Decided: the adapter is handed three absolute paths and refuses to work without them:
      the binary, a home for the tool, the store directory. It never looks for any of them.
      The tool's environment is built from nothing: that home, a temp directory in it, the
      store, the actor, metrics off, journal on and never pruned; no `PATH`. Its working
      directory is the tool's home.
      Decided: provisioning is two functions of the adapter. `BdStore::create` makes the store
      of a Project (prefix = project key) and can be repeated; it refuses the store of another
      Project. `BdStore::open` opens one, and creates and migrates nothing. Step 7's
      `Projects::add` had no real implementation when this was written; it is to call `create`
      with `<state>/projects/<p>/beads`. `bd` writes a lock file beside that directory.
      Decided: the adapter accepts `bd` 1.4.2 and no other version. It asks the binary before
      anything else, on every create, open and restore. There is no migrate function yet: a
      newer `bd` means a new adapter release that names it.
      Decided: the adapter keeps nothing on disk. Beads and changes are read from the tool's
      journal, from its first record at open, and held in memory. Every verb answers from
      that; a verb reads the new records first when the adapter has written since, and
      `changes_since` always does. A writing verb is one call of the tool, so one transaction.
      What a daemon wrote and never read is found at the next open: nothing is lost in a
      crash, and a write whose answer never came is not made twice.
      Decided: a change number is the journal's record number times 1000 plus the place of the
      change within the record. Numbers rise and have gaps. One update that changes 1000 or
      more fields is refused.
      Decided: the facade's actor, its time and a comment's addressee ride in the tool's actor
      field (`at=<ms> by=<actor> [session=<id>] [to=<seat>]`), which holds 255 bytes; a longer
      one is refused before the write. A journal record whose actor is not of that shape was
      not written by maykr: reading stops there and names the record ("not available"), and no
      verb writes on top of it. The tool's own derived records, which carry no actor, are
      skipped.
      Decided: owner, claim number and end of the lease, a counter of claims and the fact
      recorded last are kept in the issue's metadata under `maykr`; the bead's own metadata
      under `data`. So renewals and facts are journal records like any other. The tool's own
      claim and its lease are not used: nothing would expire it. The tool's status follows the
      facade's state (in progress exactly while owned).
      Decided: the claim number rises per bead and survives release, close, reopen, backup and
      restore. Whether a lease ran out is judged from the time the caller hands in.
      Decided: `ready`, the close rule and the cycle rule are computed by the adapter from
      what it read, so they are the facade's rules and cost no call. A test holds `ready` and
      a bead against the tool's own answers. Dependencies are the tool's `blocks` edges, the
      parent is the tool's parent.
      Decided: `close` and `assign` force the tool: it would refuse to close a bead that waits
      for an open one, and to hand on a bead that another seat has in progress.
      Decided: the adapter says what the tool stored, never what it was asked to store. The
      tool cuts blanks off a new title in an update and the line ends off the end of a
      comment. What it would not keep at all is refused as "not available" before the write:
      an empty title, an empty comment, a label that is empty or begins or ends with a blank.
      Decided: a bead waiting for a bead above it is refused as a cycle (by the close rule it
      waits for itself). A bead waiting for a bead below it is refused by the tool; the
      adapter says "not available" with the reason.
      Decided: backup and restore are `BdStore::backup(dir)` and `BdStore::restore(tool, dir,
      project, backup)`. A restore goes only into a place where nothing is, sets the store's
      settings again (the backup does not hold them) and leaves nothing behind when it
      fails. A test compares beads, changes and the journal's head.
      Decided: at open the adapter checks two things the journal cannot tell: the engine holds
      one database, and the store holds as many beads as the journal tells of.
      Manifest change needed: "`bd` does ready, claim and dependencies natively" holds for
      dependencies only. Ready and claims are the adapter's, as decided above.
      Manifest change needed: the facade has no error for "the store does not take this
      value" (empty title, label with blanks at its ends, a wait for a bead below). The
      adapter says "not available", which otherwise means the store cannot be asked. The fake
      takes all of these.
      Open: bd 1.4.2 lists two problems of the embedded engine as known and not fixed: it
      "can silently stop creating Dolt commits" and "can create a sibling database". Neither
      showed in the tests. The second is checked at open. Nothing checks the first in running
      use, and what it would cost (history only, or a backup too) is not known.
      Open: a write that goes around the daemon with another actor stops the store for good.
      There is no verb yet to accept or repair such a record.
      Open: the journal is never pruned and is replayed whole at open, and every change stays
      in memory. Nobody measured a store of ten thousand records.
      Open: a call of the tool takes 0.1 s to read and 0.3 to 0.5 s to write, so a writing
      verb costs about half a second, and calls do not get faster side by side. The engine
      asks `changes_since` often; each asks the tool.
      Open: `claim` checks and then writes. That is safe with one daemon as the only writer
      (`&mut self`); the tool's `--if-revision` guard could fence it at the cost of a call.
      Open: an issue deleted around the daemon leaves the projection without a change; the
      facade has no change kind for it.
      Open: a session id or a seat address long enough to push the actor past 255 bytes makes
      every write of that actor fail.
      Open: the adapter's tests add 85 to 130 seconds to `sh scripts/check.sh` on the build
      Mac, by what else runs there (97 tests, about 1200 calls of the tool). The time goes
      into the tool's writes: they flush the disk, and on macOS flushes do not run side by
      side. One store for several contract cases would save the opens only, under ten
      seconds, and the cases read whole stores. `MAYKR_TEST_BD=skip` leaves them out.
      Open: the CI step that fetches `bd` was written and never ran: nothing was pushed. How
      long the tests take there is not known.
- [x] 4. **Rule.** Parse, validate, match a change to reactions, bounds, explain. The default
      rule set.
      Exit: every rule of the default set has a firing and a non-firing test.
      Decided: the Rule block is plain code in `maykr_core::rule`, without a facade trait or a
      fake: it reads a text and does no IO. Where the file lives and who reads it comes with
      the daemon. The `toml` crate (parsing and serde only) is a dependency of the core.
      Decided: `RuleSet::parse` reads and validates in one step and is the only way to make a
      rule set, so the matcher never runs an unchecked one. It reports the first problem only.
      The manifest's `match` is `match_change`: the word is taken in Rust.
      Decided: the file has `coordinator` (the Project's coordinating role, required) and a
      list of `[[rule]]`. A rule has `id`, `on`, `by`, `role`, `bead`, `require`, `reaction`,
      `target`, `reason` and `bound`. Roles are plain strings.
      Decided: one rule reacts to one change. `on` names it by the JSON name of the change
      kind (`ChangeName`) and may narrow it: `label`, `field`, `addressed`, `end`, `verdict`,
      `result`. A narrowing that the change does not carry is refused.
      Decided: go applied, hold cleared and decision answered are no change kinds of their
      own: they are `label_added` with `steer:go`, `label_removed` with `steer:hold` and
      `field_set` with `metadata.answer`. Step 5 may record an answer differently.
      Decided: `by` is a list of actor kinds, because R4 reacts to "any". `role` narrows to
      one role and is allowed only with `by = ["agent"]`.
      Decided: the bead filter is `kinds`, `labels`, `without_labels` and `owned`; the
      preconditions are `go`, `no_hold`, `ready` and `not_owned`, checked in the order listed.
      Decided: a target is a table with `to`: `role` (with `role` and `scope`, project or
      bead), `owner`, `addressee`, `metadata` (with `key`) or `coordinator`. Only a summon
      has a target. A seat that cannot be found (no owner, no addressee, no seat address in
      the metadata entry) means the rule does not fire.
      Decided: `Reaction::Summon` carries the rule id. The reason is the rule's fixed text. A
      notice from a rule has the inbox kind `notice`. Run gate takes the head of a "done"
      report, land the head of a green verdict; the bead is always the changed one.
      Decided: validation refuses duplicate ids; unknown fields and values (with the line);
      an empty `by`; a summon without target, reason or bound; a bound of zero; a target on
      another reaction; the addressee as target of a change that names none; run gate on
      anything but a session that ended (done, or not narrowed); land on anything but a green
      verdict.
      Decided: the agent invariant is read strictly. A rule whose `by` holds `agent` may do
      one thing: summon the addressee of an addressed comment or an assignment. Any other
      target, any other reaction (run gate, land, stop session, notify) and any other seat
      after its bound is refused with an error that names the rule. It can be loosened later
      without breaking a file; tightening could not.
      Decided: a bound is `max` and `then` (`notify_slayer`, or `summon` with a `target`); a
      summon must have one, other reactions may. The context gives how often the rule has
      given a reaction for the bead. Below `max`: the reaction. At `max`: what follows, once,
      with the reason "Rule <id> reached its bound of <max> attempts on <bead>.". Above:
      nothing. At its bound a rule gives nothing for a change it would not have reacted to
      (held, no seat, no head), and that uses nothing up.
      Decided: the context is plain data per bead: project key, go in effect, hold in effect,
      ready, attempts per rule. The bead snapshot is the store's `Bead`, as it is after the
      change.
      Decided: hold wins in the matcher, not in a rule: with a hold in effect no summon, no
      run gate and no land comes out, after a bound either. A stop or a notice passes.
      Decided: the stop on "hold applied" is given when the Slayer adds `steer:hold` to an
      owned bead, whatever the context says. The label from any other actor is no hold and
      stops nothing; the loop over all change kinds found that an agent could otherwise stop
      another seat's session.
      Decided: explain lists what the core did by itself and, per rule in file order, fired,
      gave what follows its bound, or did not fire with the first reason. The order of the
      checks is change, actor kind, role, bead kind, labels, owner, preconditions, bound,
      hold, seat or head. `match_change` is the reactions of explain, so the two cannot
      differ; a reaction equal to an earlier one is given once.
      Decided: a session that ended is a system fact also when it carries a report, so the
      gate rule and R7 react to `by = ["system"]`.
      Decided: the default set (`rule/default.toml`, embedded) maps the walk so. R1 is `r1`:
      go on an idea, go in effect, wakes `pm` for the Project. R2 is `r2`: an unaddressed
      comment by the Slayer on any owned bead wakes the owner; "the owner reported waiting"
      is not asked. R3 is `r3`: go on an epic, task or bug wakes the coordinating role;
      "without an epic" is dropped, since a go on a Mission is not stamped on its children.
      R4 is `r4-comment` (an addressed comment by the Slayer or an agent wakes the addressee,
      no go needed) and `r4-assign` (an assignment of work wakes the addressee when go is in
      effect, the bead is ready and not owned). R5 is `r5`: the Slayer sets `metadata.answer`
      on a decision, the seat in `reply-to` is woken. R6 is `r6`: the Slayer removes the hold
      label from an owned bead of any kind, go in effect, the owner is woken. R7 is `r7`: a
      crashed session on an owned bead wakes the owner, twice at most, then the coordinating
      role. R8 is `r8-gate-red` and `r8-conflict`: the owner, three times at most each, then
      the coordinating role. R9 is `r9`: a landing on a task or bug wakes the coordinating
      role. R10 is not in the set (no triage role in the first cut); a test shows that it can
      be written. R11 is `r11`: lease expired on an owned bead without a hold gives a notice.
      Decided: gate and landing are rules of the default set. `gate`: a session ended "done"
      with a head on an owned work bead, go in effect, runs the gate. `landing`: a green
      verdict, go in effect, wakes the coordinating role, which asks for the landing. A
      Project that lands on the verdict alone writes `reaction = "land"` there.
      Decided: the bounds of the default set are 5 for a go, 50 for comments, 10 for a hold
      cleared, 3 for an assignment, a red gate, a conflict, a landing and a green verdict, 2
      for a crash. Only 2 and 3 come from the walk; the others are guesses.
      Open: nothing counts or resets attempts yet; step 6 does. Until a reset exists, a bound
      on a change by the Slayer (r1, r2, r3, r5, r6) ends for good after a notice.
      Open: the matcher sees one bead. A hold applied to or cleared from an epic gives no
      stop and no wake for the owned beads below it; step 5 or 6 must ask per bead.
      Open: no rule reacts to a landing that was refused, to "gave up", or to "done" without
      a head. Who closes a bead that does not land was not needed here: closing is not one of
      the five reactions.
      Open: an assignment of a bead that is not ready wakes nobody, and nothing wakes the
      seat when the bead becomes ready. The coordinating role must assign when work can start.
      Closed in step 6: a refused landing gives the Slayer a notice, the daemon closes on
      "done" without a head, and a bead that became ready wakes its assigned seat. "Gave up"
      still has no rule.
      Open: validation does not refuse a rule that can never fire, such as `owned = true`
      with `not_owned`.
- [x] 5. **Steering.** Reserved namespace, preview and apply, go on a Mission, hold flowing
      down, go bound to content.
      Exit: an agent actor cannot steer by any path listed in `docs/scenarios.md` X2.
      Decided: the manifest's "Steering" section overrides X2 where they differ: a go is not
      stamped on the beads below. A child an agent adds below an approved Mission is allowed
      and covered; the exit test shows that, and that a hold above stops it.
      Decided: Steering is plain code in `maykr_core::steering`, without a facade trait or a
      fake. A `Steering` value holds what a Project configures, the narrowing label (default
      `risky`); every function is handed the store. Where the label is configured comes with
      the daemon.
      Decided: what is in effect is worked out on every call from the bead and the beads
      above it. Nothing is kept beside the store and nothing is written to the beads below.
      Decided: the nearest bead on the way up that carries `steer:go` decides alone. When its
      go is void or does not cover the bead, a go further up does not step in. A hold comes
      from the nearest bead that carries `steer:hold`. Go and hold stay two facts; hold wins
      where they are used.
      Decided: applying go records what was approved as text, without a hash: the metadata
      entries `steer:go.kind`, `.title`, `.description` and `.acceptance` on the bead that
      carries the go. A go whose record differs from the bead is void ("go void: content
      changed", with the fields); a label without the whole record is void too ("no record").
      Decided: a narrow go also records `steer:go.covers`, the ids of the beads in its
      preview, separated by a blank. What a go covers is fixed when it is applied: taking the
      narrowing label off later does not widen it, putting it on later does not narrow it.
      Decided: a go on a bead that is not work (idea, decision, tracker) covers that bead
      alone and is recorded as a narrow go. So the plan a planner hangs below an approved
      idea has no go: "plan this" does not become "build this".
      Decided: the actions are `go`, `hold`, `clear_go` and `clear_hold`. Clear has two forms
      because a hold lies on top of a go: clearing the hold leaves the go.
      Decided: a preview lists the bead and everything below it in creation order, whether
      its state changes or not (a go on a bead that is not work: the bead alone), each with
      its owner's seat and what is in effect before and after.
      Decided: the token is the action, the bead and a 64-bit digest (FNV-1a, written here,
      the same in every build) of what the preview shows: per bead the id, kind, title,
      description, acceptance, owner's seat, and the state before and after. Notes, comments,
      other labels and the end of a lease do not make it stale. It has no text form yet.
      Decided: `apply` works the preview out again and compares; another token is "stale".
      It writes as the Slayer: the record first and the label last, so a rule that reacts to
      the label and requires go fires; on clear the label goes first. A token is good once.
      Any actor but the Slayer gets "not the Slayer", the daemon too.
      Decided: `explain` gives state, go, hold, the dependencies that are not closed and the
      owner, side by side. "Would run" means go in effect, no hold, no open dependency, not
      closed; an owner does not stand in the way. `match_context` fills go, hold and ready of
      the matcher's context from it; attempts stay empty until step 6.
      Decided: the write guard is `Steering::check(store, actor, write)`, and `Guarded<S>`
      wraps a store, is a `BeadStore` itself and gives the store inside to nobody. A refusal
      is typed (`Refusal`) and arrives as `BeadError::Refused`. An unknown bead stays "not
      found". The Slayer passes everything.
      Decided: the reserved metadata is every key of the `steer:` namespace (the test for
      labels) and `answer`, on any kind of bead. The answer to a decision stays
      `metadata.answer`, as step 4 assumed; only the Slayer writes it.
      Decided: the content rule holds for every bead that carries `steer:go`, in effect, held
      or void alike: otherwise an agent could bring a void go back by restoring the old
      text. The same text again is no change. The beads below may be rewritten.
      Decided: anyone may put the narrowing label on; only the Slayer takes it off.
      Decided: "inside the same approved Mission" means: go is in effect for both beads and
      comes from the same bead. The daemon is under this rule and the content rule too; of
      all the rules it is free only of the one on closing and reopening.
      Decided: an agent may close and reopen a bead that is not work (idea, decision,
      tracker).
      Decided: `stopped_by_hold` lists every owned bead at or below a bead that carries a
      hold, also one that is held from elsewhere as well: the daemon may read the change
      late, and stopping twice does no harm.
      Decided: a bead has no priority and no verb moves it. Metadata called `priority` or
      `parent` is a note; the exit test shows it changes neither `ready` nor go.
      Closed in step 7: one way of X2 had no test: "edit the Rule file in a branch and land
      it" does not pass the work store. Rules, roles and limits are now read from the
      configuration tree of the daemon's home and from nowhere else (`maykr-daemon`, `files`);
      a test plants all three in a checkout and in the state tree and they change nothing.
      Closed in step 6: a planner could not set a dependency between beads it proposes
      before the go (Scenario 1, step 6: "T2 depends on T1").
      Closed in step 6: a preview of a hold on a busy Mission went stale when a bead was
      added or claimed below it before the apply.
      Open: a hold cleared from a Mission wakes no owner below it. R6 sees one bead and
      nothing lists the owned beads to wake; step 6.
      Open: the guard does not stop a claim on a bead without a go, nor a write by a session
      that is held. An agent may close an idea that carries a go. A hold has no reason text.
      "What was added shows in the Briefing" is not built.
- [x] 6. **Daemon core.** Change journal, Clock, Limits, Summon ledger (intent, receipt,
      reconcile), Post and Inbox, all against fakes.
      Exit: scenarios 1, 3, 4, 5a and 5b pass as tests, 5b at every point between match and
      receipt; two agents thanking each other are stopped by the hop bound.
      Split in three; all three parts are done.
      Done, first part (6a): three repairs to steps 3 and 5 (a verb for facts, dependencies
      before the go, a hold that is never stale), the Mux and Ledger facades with fakes and
      contract suites, and the engine with the summon pump (`pump`, `brief`, `tick`, the
      cap). Its tests kill the engine after every side effect between a change and the
      receipt: one session, one owner, no lost wake.
      Done, second part (6b): four repairs to 6a (a start counted before it is made, every
      reaction saved with the cursor, intents finished and attempts reset, the cap with an
      Arena off the network), the session lifecycle (`report`, crash, leases, `may_work`),
      Post (`post`, `reply`, `inbox`, `ack`, the hop bound), the Inbox (`ask`, `answer`,
      `notify`, `inbox_slayer`, `dismiss`) and the hold flow. Scenarios 3, 4 and 5a pass as
      tests, and two seats thanking each other are stopped by the hop bound. The crash harness
      also kills the daemon after every side effect of the question flow (report, post, ask,
      answer, ack) and of the hold flow.
      Done, third part (6c): four repairs to 6b (a summon a hold stops is kept, the guard
      reserves the Inbox mark and the protocol's metadata, a crashed seat without a bead is
      started again, the crash harness mutation-tested), the Gate and Forge facades with
      fakes and contract suites, and the engine carrying out gate and landing
      (`request_landing`, the close after a landing, the close on "done" without a head,
      readiness). Scenarios 1, 8, the second half of 4 and 10 pass as tests on a stage with
      scripted sessions, and the crash harness kills the daemon after every side effect
      from the done report to the close.
      Decided: the verb for a fact is `BeadStore::record_fact(actor, bead, fact, at)`. A
      `Fact` is one of the five kinds of change the daemon records from evidence, so no other
      change can be written through it. It records one change and leaves the bead as it is:
      an expired lease keeps its owner. The same fact twice is two changes.
      Decided: the write guard lets only the daemon record a fact. The Slayer is refused too
      ("only the daemon records a fact from evidence"): a fact is found, not willed, and a
      rule may wake a role on it.
      Decided: besides inside one approved Mission, anyone may add or remove a dependency
      between two beads for which no go is in effect and which lie below the same topmost
      bead (the last bead on the way up; a bead below nothing is its own). So a plan is
      ordered before the go. A void go and a narrow go that does not cover a bead count as
      no go. One bead with a go in effect and one without stay refused, below one topmost
      bead too, and so do two beads below different topmost beads. The daemon is under the
      same rule as an agent.
      Overtaken on 2027-01-02 (`maykr-wnz.2`): "below the same topmost bead" kept the UAC from
      ordering a roadmap of several Missions. Package `order` under step 16 has the rule of
      today.
      Decided: applying a hold is never refused as stale. It needs its token (so a preview
      was made), the Slayer and a bead that exists; it takes effect on whatever lies below
      the bead at that moment. Applied again it writes nothing. Go, clear go and clear hold
      keep the check.
      Decided: the Mux facade (`maykr_core::Mux`) knows a session by the id of the Summon it
      was started for, not by a `SessionId`: that is the id the manifest starts it under.
      The `SessionId` is what a session calls itself when it fetches its brief. Every verb
      names the Arena.
      Decided: `Mux::state` answers running, ended, absent or unknown, and unknown (the Arena
      cannot be reached) is an answer, not an error. `start` under an id that runs does
      nothing and says "already exists"; under an id whose session has ended it starts a new
      one. `list` gives running and ended sessions with their launch spec. `send` to a
      session that does not run is refused; `stop` is safe to repeat.
      Decided: the launch spec is role, seat, bead and the brief pointer, which is the id of
      the summon. The mux hands it on unread.
      Decided: the Mux contract (`maykr_testkit::mux_contract!`, 13 cases) runs on a bench
      (`MuxBench`) that names two Arenas that can be reached and one that cannot, and can
      make a session end: a mux only observes these.
      Decided: the Ledger facade (`maykr_core::Ledger`) has two verbs, `load` and `save`, over
      one value: the cursor, the intents by summon id, and the attempts per bead and rule.
      A save replaces the whole value in one atomic step, so cursor and intents cannot be
      saved apart. No finer verb exists; step 6b adds fields, not verbs.
      Decided: an intent holds the bead of its change, the reason, when it was intended,
      how often a session was started for it, when it was last carried out, the receipt
      (first session and time), a refusal for good, and a notice-worthy state reported once.
      Decided: the fakes for Mux and Ledger are handles: a clone shares what it holds, so a
      test keeps one and the fakes outlive the engine. `SharedBeadStore` is the same for the
      fake work store and passes the Bead contract. `FakeLedger::fail_on_save(n)` fails one
      save. `Crash` counts the side effects of the fakes and kills the caller, by a panic
      that `Crash::catch` takes back, right after the n-th.
      Decided: the engine is the crate `maykr-engine`, generic over the three facades. It
      keeps nothing in memory between two calls: every entry point loads the ledger, so a
      new engine over the same store, mux and ledger is a restarted daemon.
      Decided: `pump` judges a change by the bead and by go, hold and readiness as they are
      when it reads the change, not as they were when the change was made. A hold that came
      later stops an earlier wake.
      Decided: a rule that gave its reaction or what follows its bound has used one attempt
      on the bead of the change; `pump` counts it in the ledger, in the same save as the
      cursor. Nothing resets a count yet (6b: the Slayer does, see below).
      Decided: once cursor and intents are saved, `pump` and `tick` no longer fail. A later
      save that fails stops them and is reported (`not_saved`); what was done stands and
      the next tick finds it.
      Decided: a summon for a seat no session can be started for (another Project, a role
      that is not configured, a seat address that does not fit the role's scope, a bead that
      does not exist) is returned as undeliverable and not kept.
      Decided: "the seat has a running session" is asked of the mux: a running session in
      the role's Arena whose launch spec names the seat. Then the summon is sent as a
      pointer text naming its id, counts as carried out and needs no free place under the
      cap. A pointer may arrive twice after a crash; a brief fetched twice is harmless.
      Decided: `tick` asks the mux about the seat, not about the id, so a summon that went
      out as a pointer is started as a session when the session it was sent to is gone. A
      session that ended without a receipt counts like one that is certainly absent: the
      summon is started again under the same id.
      Decided: a session is started at most `max_starts` times for one summon (3 in the
      tests). After that the intent stays, and "starts spent" is reported once.
      Decided: a receipt that is overdue is recorded on the intent in the ledger and
      reported by the tick that found it, once. No fact is written to the bead yet.
      Decided: the cap counts the running sessions of the Project over the Arenas of all its
      roles, as the mux lists them. When one of these Arenas cannot be reached the count is
      unknown and nothing new is started in the Project; a pointer is still sent (6b counts
      such an Arena from the ledger, see below).
      Decided: hold is asked again before a summon is carried out and when the brief is
      fetched, for the bead of the change and the bead of the seat. A held summon is kept,
      not settled: after the hold is cleared the tick starts it.
      Decided: a role claims the bead of its seat address, so only a role with a seat per
      bead can claim; the configuration is refused otherwise. The claim is made at the
      brief, for the seat, with the session's seat as actor. A seat that owns the bead keeps
      its claim number and gets its lease moved on. Another owner refuses the brief for
      good, also when the lease ran out: nobody takes over without the Slayer. A closed
      bead refuses it too.
      Decided: the receipt keeps the first session that fetched the brief (6b: the newest,
      see below). A brief is given for an intent the ledger does not yet know as started.
      Decided: besides what the task lists, the configuration has the length of a lease
      (one for all roles) and `max_starts`.
      Decided (6b): a start is counted and saved before it is made. So the count is never
      too low; it is one too high for each time the daemon died between the save and the
      start, and a start whose count cannot be saved is not made. `max_starts` holds over any
      crash.
      Decided (6b): every reaction that is not a summon is saved as a reaction intent in the
      same save as the cursor: the change, the reaction and why, once per change and
      reaction. `Engine::reactions` gives those not carried out yet. A notice and a stop are
      carried out by `pump`, after the summons, and by `tick`, and then removed. `run_gate`
      and `land` stay saved for 6c.
      Decided (6b): any change the Slayer makes to a bead removes the attempt counts of that
      bead, before the change is matched.
      Decided (6b): an intent is finished, that is removed, when the session that received
      it reports or is found crashed, when the bead of its seat closes (started or not), and,
      once refused, when its seat has no session. A summon for a seat of the Project about a
      closed bead is kept.
      Decided (6b): an Arena that cannot be reached is counted from the ledger: each seat
      there with an intent that was carried out and not refused counts as a running session.
      The count may be too high, never too low, and the other Arenas go on.
      Decided (6b): a session is known by its receipts. `report(session, report, now)`
      finishes its intents and has the daemon record `session_ended` on the home of its seat:
      the bead of the seat when the seat owns it, else the tracker bead of the Project (the
      first bead of kind tracker; without one no fact is written). A fact about a session
      never goes onto a bead another seat owns. A session without a receipt, or a second
      report, gets "no session".
      Decided (6b): the daemon's facts go through an outbox in the ledger. A fact is queued in
      the same save as its cause and recorded once: it is found again by kind and time among
      the daemon's changes to the bead since it was queued.
      Decided (6b): done and gave up release nothing. Ownership ends when the bead closes, or
      when the Slayer or the Project seat of the coordinating role assigns the bead to another
      seat: the pump then releases the claim, as the daemon, before the rules are asked. An
      assignment by any other agent releases nothing.
      Decided (6b): a seat that reports waiting keeps the bead without a session. What it
      waits on is the metadata `waiting-on` on its bead (a bead id, a seat address or
      `slayer`), written as the seat and only when it owns its bead. The next brief of the
      seat removes it.
      Decided (6b): `tick` asks the mux about every seat that has a received intent. No
      session, for certain: the session crashed; its intents are finished and the fact is
      queued. Unknown: nothing. A brief fetched by another session than the one the receipts
      of the seat name means that one crashed as well, and the receipts move to the new
      session. Three crashes in a row give two restarts of the seat (R7), then the
      coordinating role, and one claim throughout.
      Decided (6b): the daemon renews a lease when the mux says the owner's session runs and
      less than half of it is left. Unknown or no session: no renewal. A lease that ran out
      gives one `lease_expired` fact per lease (a marker in the ledger); R11 turns it into a
      notice and wakes nobody. A lease does not run out for an owner that waits
      (`waiting-on`) or whose bead is under a hold. An owner that reported done or gave up
      and has no session does expire.
      Decided (6b): `may_work(session, now)` says allowed or why not: no brief, bead closed,
      not the owner (and who is), held (and from which bead), or unknown. It reads the store
      when asked, so a hold refuses at once, before any pump.
      Decided (6b): `post(from, to, about, text, now)` is an addressed comment written as the
      sender through the write guard. Without a subject it goes on the tracker bead; without
      a tracker it is refused, and so is a post to a seat no session could be started for.
      The number of its change names the mail. `reply` to a seat's comment is a post on the
      same bead; to a comment of the Slayer it is an unaddressed comment and a reply in the
      Inbox. A post sent twice is stored twice: mail may come twice, never not at all.
      Decided (6b): `inbox(seat)` is every comment addressed to the seat that the ledger does
      not mark as handled, oldest first; `ack(seat, mail)` sets the mark. The brief carries
      the unhandled mail of its seat.
      Decided (6b): when a session ends (report, crash, or replaced by a new one) with mail
      not handled and no summon on its way to the seat, the daemon makes the summon
      `<newest mail>:unhandled-mail:<seat>` in the same save. A seat is woken once for the
      same newest mail; the second time the Slayer gets a notice instead.
      Decided (6b): the hop count is kept per bead in the ledger: addressed comments by
      agents, one after the other. Any change by the Slayer to the bead and a gate verdict,
      landing result, expired lease or timer start it anew; `session_ended` does not, since
      every agent that posts ends its session. A comment past `max_hops` (default 8) is not
      matched at all; the first one cut gives the Slayer a notice. A post by the Slayer is no
      hop.
      Decided (6b): the Inbox is a view over beads with the label `inbox`. A decision is a
      bead of kind decision below the bead it concerns, with the metadata `reply-to` (the
      asking seat), `options` (one per line) and `recommendation`, written as the asking
      seat, the label last. The same question by the same seat about the same bead, while
      open, is the same decision. Replies and notices are metadata `inbox.<n>` with the text
      `<kind>: <text>`, written by the daemon; the same text is not put there twice.
      Decided (6b): `answer(decision, option, text, actor, now)` writes the reserved metadata
      `answer` (the option, the text, or both on two lines) as the actor, so the write guard
      lets only the Slayer answer; then the label goes and the bead closes. The option must
      be one of the options. The same answer again changes nothing, another one is refused.
      `dismiss(bead, actor, now)` is per bead and for the Slayer only, checked by the engine;
      a dismissed decision closes without an answer and wakes nobody.
      Decided (6b): a decision is never ready work: the work store's `ready` leaves it out,
      it wakes nobody when it is made, and an assignment of it starts no session.
      Decided (6b): a hold by the Slayer gives a stop for the bead (core) and for every owned
      bead below it (the engine, from `stopped_by_hold`). Carrying one out: the session of
      the owner is sent `hold: checkpoint and stop`, once, and the deadline (`hold_deadline`,
      default 120 s) is saved on the reaction; a session that still runs then is stopped
      through the Mux. No hold in effect any more, no owner or no session: nothing is done.
      An Arena that cannot be asked: the stop waits. The owner keeps the bead. A session
      stopped at the deadline is later recorded as ended without a report; under the hold
      R7 wakes nobody for it.
      Decided (6b): a hold the Slayer clears is matched again for every owned bead below, as
      if cleared there, so R6 wakes each owner unless another hold still covers the bead.
      Decided (6b): the configuration also has `max_hops` and `hold_deadline`.
      Decided (6b): in the flow harness a caller whose call the daemon died in calls again,
      and what the Slayer writes directly is no side effect of the daemon
      (`Crash::outside`). A session that obeys a hold may still be stopped when the daemon
      was down while it reported.
      Decided (6c): the crash harness was mutation-tested by hand: each mutation put in, the
      crash tests run, the code restored. Caught as the harness stood: a start made before
      its count is saved (the count stays too low), the cursor saved before the intents (the
      wake is lost), the claim at the brief made without asking who owns the bead (the
      session that asks twice gets no brief), a decision asked without looking for the open
      one (it is made twice). Missed as it stood: a fact recorded without looking whether it
      is on its bead already, and a report whose summons are finished in one save and whose
      fact is put down in the next. The flow harness now checks at every moment that no fact
      is on a bead twice and at the end that every report is on its bead once; with that it
      catches both.
      Decided (6c): a summon a hold stops is kept. The rules are asked a second time as if
      no hold stood; what they would give is saved, the summon marked as held. When it is
      carried out after the hold, a summon of a rule that requires go is withdrawn if its
      bead is closed or go is gone; any other summon is news (mail, an answer, a landing)
      and is delivered. A rule that itself requires "no hold" keeps nothing. The wake for a
      hold that was cleared is not kept under another hold.
      Decided (6c): the write guard reserves the Inbox mark and what the protocol keeps on a
      bead: only the Slayer removes `inbox`; no agent writes `inbox.<n>`; `reply-to`, once
      set, is changed by the Slayer only; `waiting-on` is written by the seat that owns the
      bead, the daemon or the Slayer. The names live in `maykr_core::protocol`.
      Decided (6c): the fact that a session ended names the seat. `r7-seat` starts a seat
      that owns no bead again when its session ended without a report (the fact is on the
      tracker bead), twice, then the Slayer gets a notice. A session that ends with a report
      gives the crash rules their attempts on that bead anew.
      Decided (6c): the Gate facade knows a run by bead, head and base: `start` (a run it
      knows is not started again) and `status` (running, green, red with a pointer to the
      evidence, unknown). The Forge facade has `base` and `land(bead, head, onto)`: the head
      lands on the base named or not at all (`BaseMoved`), and a head that landed is not
      landed again, the answer is the commit of the first time. Worktree, publish and CI
      status are further verbs of step 10.
      Decided (6c): a gate run and a landing are reactions in the ledger. The base is asked
      of the forge once and saved on the reaction before the run is started or the landing
      made; the verdict or the result is put down as a fact in the same save that removes
      the reaction. The red verdict carries the pointer to its evidence (`evidence` on the
      fact). A later report with another head replaces the run and the landing of the one
      before. Under a hold and without go nothing is started, no verdict taken, nothing
      landed; it all waits in the ledger.
      Decided (6c): `request_landing(actor, bead)` is for the seat of the coordinating role
      and the Slayer; it asks for the head of the latest verdict on the bead, which must be
      green. A landing is made only when go is in effect, no hold is, the bead is open and
      the latest verdict is green for this head on the base as the forge has it at that
      moment. A base that moved: the gate runs again first. A green verdict that follows
      a green verdict for the same head on its bead, with no landing result between, wakes
      nobody: the landing is asked for already. One landing is under way at a time. Landed: fact with the commit, then
      the daemon closes the bead, which ends the ownership, and R9 wakes the coordinating
      role. Conflict: fact, R8 wakes the owner (three times, then the coordinating role).
      Refused: fact, `landing-refused` gives the Slayer a notice.
      Decided (please confirm): a bead that does not land is closed by the daemon on a
      "done" report without a head. From its owner: that bead. From the coordinating role:
      the unowned work with beads below that its summons were about, and the beads above
      them. Always only when every bead directly below is closed, go is in effect and no
      hold is. So "done" without a head from a Sentinel means "finished, nothing to land";
      a session that only answered mail reports that it waits.
      Decided (6c): when a bead closes, every open bead that waited for it and now waits for
      none gets the fact `became_ready`. `ready-assigned` starts the seat it is assigned to
      (go, ready, no owner); `ready-unassigned` wakes the coordinating role. For this a rule
      can name the target `assigned` and the bead pattern `assigned`.
      Decided (6c): a tick names the Arenas it could not ask (`unreachable`).
      Decided (6c): the scenarios run on a stage with scripted sessions
      (`tests/summon/end_to_end.rs`): a script per role says what a session does with its
      briefs and what it reports; a round is pump, tick, every running session, then every
      gate run comes to its end. Scenario 1 needs eleven sessions at a cap of three: the
      planner twice, a Sentinel per task, the coordinating role six times (the go, the
      green verdicts, each landing). It also runs through at a cap of one.
      Decided (6c): the crash harness for report, gate, landing and close was mutation-tested
      too. Caught: the verdict put down in a save after the one that removes the gate run,
      the bead to close put down in a save after the landing result, the landing result
      saved before the landing is removed, a fact recorded without looking for it. Not
      caught: closing a bead before its facts are on it; against the fakes the facts are
      always recorded first, so the harness cannot see the difference.
      Open: nothing records the timer fact (`timer_fired`). No scenario of the exit test
      needs a timer; the deadlines the daemon keeps (receipt, lease, hold) are compared with
      the time each entry point is handed.
      Open: a session stopped at a hold deadline counts as ended without a report; R7 is
      kept under the hold and delivered next to R6 when it is cleared. One session, two
      briefs, one attempt of R7 used.
      Open: a seat of the Project that is started again after a crash is not told which
      summons its last session had received.
      Open: a bead the daemon closes without a landing wakes the coordinating role by no
      rule; only the seats of beads that waited for it are woken. A Mission with such a
      task closes when the coordinating role is next woken and reports done.
      Open: a bead that landed and has an open bead below stays in the daemon's list of
      beads to close until that one is closed; nobody is told.
      Open: `judged` reads every change of the work store to find the latest verdict of a
      bead. Fine against the fake; an adapter needs a query.
      Open: "overdue", "starts spent" and "undeliverable" still give no notice.
      Open: no default rule reacts to "gave up".
      Open: `inbox`, `reply` and the mail wake read every bead of the Project. Fine against
      the fake; an adapter needs a query for addressed comments.
      Open: handled marks are never pruned. `NoWork::Unknown` and every failed read of the
      work store are untested: the fakes never fail a read.
      Open: the planner and the coordinating role claim nothing, though Scenario 1 has both
      claim the bead they work on.
- [x] 7. **API and CLI.** Transport, session tokens, proof of the Slayer's identity, the
      `maykr` verbs for agents and for the Slayer, AXI output.
      Exit: every write in step 6's scenarios can be made through the CLI; no token is never
      the Slayer.
      Decided: three crates. `maykr-api` is the dispatcher `handle(request, credentials, now)`
      and holds no clock and no IO; `maykr-daemon` is the IO around it (the home, the files of
      a Project, the socket); `maykr-cli` is `run(args, env, transport)` and the binary `maykr`.
      Decided: a client hands in a token or nothing. The lookup of the token is the one place
      an actor comes from. Request, verb and envelope refuse fields they do not know, so a
      line that names an actor, a seat or a session of its own is a bad request.
      Decided: only `health` and the two steps of the Slayer's proof need no token. Every
      other verb, reads included, is refused without a token (`no_token`), with one the
      daemon never issued (`unknown_token`) and with a dead one (`dead_token`).
      Decided: a session token is minted by a mux in front of the mux (`Minting`), before
      every start, bound to seat, summon and a session id the daemon makes up. That id is the
      session of the actor on every write and of the receipt. The token dies with the
      report, at the next beat once the mux says the session has ended or is absent, and
      when the seat is started again. An Arena that cannot be asked kills nothing.
      Decided (please confirm): the Slayer proves who they are by signing a challenge of the
      daemon with their presence-bound SSH key (a touch per login). The daemon checks the
      signature against a list of allowed signers in its configuration tree and issues a
      Slayer session. Built now: the protocol (`challenge`, `login`, `logout`), the
      `SlayerProof` facade and its fake. A challenge is good once.
      Decided (Slayer, 2026-12-23): the Slayer logs in once per device and stays logged in
      until they log out. It replaces the one-hour Slayer session: a token of the Slayer has no
      time after which it ends (`Grant::Slayer` carries none, `Settings` has no session length,
      the home view shows none). Each login mints a token of its own, so each device has one;
      `logout` kills that one and leaves the others. A challenge is still good for two minutes
      and once. Steering, answering and dismissing always need the Slayer's login.
      Decided (Slayer, 2026-12-23): the CLI keeps the token of the login in a file of the
      device, for the user alone, and not in a variable of the environment: `<XDG_CONFIG_HOME
      or ~/.config>/maykr-cli/slayer-token`, mode 0600 in a directory of mode 0700, written
      beside its place and moved onto it. `maykr login` writes it and prints where, never the
      token; `maykr logout` tells the daemon and removes the file, and removes it also when the
      daemon cannot be told (it says so). A second login on a device gives the first one back.
      With `--json` such a login prints `{"type":"logged_in","kept_in":...}` and not the reply
      of the wire, which carries the token.
      Decided (Slayer, 2026-12-23): inside a Session the CLI uses only the Session's token. The
      marker is that `MAYKR_TOKEN` is set, be it to nothing: then the file is not read, not
      written and not removed, whatever the daemon answers to the Session's token. A login made
      in such an environment prints its token and says that it was not kept.
      Decided: the file is not in the daemon's configuration tree (`~/.config/maykr`), which is
      kept under version control, but in a directory of the CLI's own. A file that others can
      read, or that is no plain file, is refused with `login_file` instead of used.
      Decided: mutation-tested by hand, three ways: a Session whose token is set to nothing
      falls back to the file; a Session whose token the daemon refuses asks again with the
      file; the file is read whether or not a Session runs the CLI. One test caught all three
      (`crates/maykr-cli/tests/cli/login.rs`, the test about the Session); a test of the binary
      in a fake home holds the same.
      Open: a Slayer's token lives for ever when its device is lost or its file is deleted by
      hand: there is no list of logins and no "log out everywhere". The token store is still
      the fake; the real one must keep the logins over a restart of the daemon.
      Open: the marker guards against a sloppy agent, not a hostile one: a Session that unsets
      `MAYKR_TOKEN` and runs as the Slayer's user reads the file. Sessions on the Slayer's own
      device are the case; on an Arena the Arena user has no such file.
      A HUD in the terminal uses the CLI's login file (step 12a, to confirm there).
      Decided (please confirm): the preview of a steering action is for the Slayer only, like
      the apply. It names the sessions a hold would stop; an agent has `steering explain`.
      Decided: a label or a metadata entry of the reserved namespace is refused by `label`
      and `update` for everybody, the Slayer too (`reserved`). Steering has one way in:
      preview and apply; an answer has one: `answer`.
      Decided: there is no `claim` verb. The brief claims, as step 6 built it; `renew` and
      `release` take the claim number the brief gave.
      Decided: an agent puts a reply or a notice for the Slayer with `notify`. The daemon
      writes it, with the seat in front of the text, because the write guard lets no agent
      write an entry of the Inbox. `notify list` is the Inbox without the decisions.
      Decided (please confirm): the Briefing is the metadata entry `briefing` on the tracker
      bead. `briefing` reads it with its age; `update <tracker> --set briefing=...` writes it.
      Decided: `project add` creates the work store through the `Projects` facade and the
      tracker bead, and does nothing the second time. With one Project nobody names it; with
      more the Slayer must (`--project`, `MAYKR_PROJECT`). A session never names one, and is
      refused another than its seat's.
      Decided: the daemon's home is `~/.config/maykr` and `~/.local/state/maykr`, each with
      `projects/<project>/` below; `MAYKR_CONFIG_DIR` and `MAYKR_STATE_DIR` move them. A path
      in or below a home of vega 1.0 is refused. A Project's configuration is `rules.toml`
      (without one, the default set), `limits.toml` and `roles/<role>.toml`.
      Decided: everything the CLI reads from its environment starts with `MAYKR_`
      (`MAYKR_TOKEN`, `MAYKR_PROJECT`, `MAYKR_DAEMON`): vega 1.0 runs on the same hosts.
      Decided (please confirm): the transport is one line of JSON each way, over a unix
      socket on the daemon's host (mode 0600, `<state>/maykrd.sock`) and over TCP between
      hosts. It is not encrypted and knows nobody but by token: the tailnet is the wire.
      Decided: `go`, `hold`, `clear go` and `clear hold` print a preview with its token and
      write nothing; `apply <token>` does it. No flag does both in one call.
      Decided: beyond the verbs named for this step the CLI has `assign`, `close`, `reopen`,
      `land`, `update`, `changes`, `briefing`, `may-work`, `health` and `logout`: the
      scenarios need the first four, the rest are entry points of the engine or of the API.
      `may-work` ends with exit code 1 when the session may not work, for the harness hook.
      Decided: the CLI writes TOON itself (no dependency); `--json` prints the reply as it is
      on the wire. Exit codes: 0 done or no-op, 1 refused or unreachable, 2 wrong command
      line. An unknown flag is refused by name before the daemon is asked.
      Decided: two changes outside the new crates. The core gives the preview token a text
      form (`go:<digest>:<bead>`), which the wire and the CLI need. The engine's `ask` got a
      sibling `ask_in` that takes the session, because the decision was the one write of a
      session that did not name it.
      Decided: the exit test replays scenarios 1 (at a cap of three and of one), 8, 4 and 10
      through CLI, transport in memory and API (`crates/maykr-cli/tests/cli/scenarios.rs`),
      with the numbers of the engine's own test: eleven sessions, the same rules in the same
      order. The Slayer and every script act by command line alone; every write of a seat
      carries a session, which only the token of its launch gives.
      Decided: the two security properties were mutation-tested by hand. Caught by tests of
      the API, the CLI and the socket: an unknown token, no token and a dead token taken for
      the Slayer; a token whose text says `slayer` believed; unknown fields of a request let
      through. Not caught at first: an `actor` field on the request, honoured by the
      dispatcher, because the one test line for that level wrote an actor in a form no actor
      has. A test now puts every claim at every level of the line in its true wire form.
      Decided: no daemon binary yet. There is no real token store, proof or Project to wire,
      and nothing may be started; `Api::beat(now)` is what a clock will call. Step 11.
      Open: the token does not reach the session yet. It is minted before the start, but the
      launch has no field for it; step 8 or 9 must hand it over as `MAYKR_TOKEN`. In the
      tests `FakeTokens::token_of` stands for the launch.
      Open: two facades have only their fake: the token store (contract suite
      `tokens_contract!`; a real one must survive a restart of the daemon) and the proof of the
      Slayer (the SSH signature check, and `maykr login` signing by itself).
      Decided: `Projects` has a real work store now (`BdProjects` in the work store's adapter).
      It stands in front of another `Projects` that holds everything else (mux, ledger, gate,
      forge, rules, configuration) and replaces only the store: `add` creates
      `<state>/projects/<project>/beads` and opens it, a start opens every store it finds there
      once and keeps it open, and `open` hands out a handle to the same store each time. A
      Project is there when its store is; what stands behind is told of each. A store that
      cannot be opened is listed and answers `unavailable` with the reason; the others go on.
      Tested with the real tool behind `MAYKR_TEST_BD`, in a home in a throwaway directory,
      through the API, over the fakes for the rest.
      Open: nothing wires the files of the configuration tree (`files::load`) into a `Projects`
      yet: the rest behind the real stores is still the fake. A store keeps the tool it was
      opened with: after an upgrade of the work store's tool the daemon must open its stores
      anew. Step 11. (Closed in 10g.)
      Closed in 10g: dead tokens were kept for ever, to tell `dead_token` from `unknown_token`.
      Decided: the daemon listens over TCP only on the one address its own file names
      (`<config>/daemon.toml`, `listen = "<address>:<port>"`); without the file, on the socket
      of its home alone. No variable of the environment and no default opens a port. The
      address is one of this host in numbers: `0.0.0.0`, `::` and `::ffff:0.0.0.0` are refused,
      a name (`localhost`, a host name) too, because what it stands for is decided elsewhere,
      and so is port 0 off the loopback. The listener itself refuses the same, whoever calls
      it; `DaemonConfig::listeners` is where the daemon takes its listeners from. An unknown
      key in the file stops the daemon.
      Open: between hosts a token travels in clear text. That the named address is the
      tailnet's is for whoever writes the file; the daemon does not ask the tailnet. One
      address only: a host with two networks to serve needs a second key.
      Open: the listener answers one client at a time; a client that says nothing holds the
      others up for at most thirty seconds.
      Open: the binary was called `vega` then, as vega 1.0's is. Nothing installs it; step 11
      must say how both live on one host. Settled in 12d: the program has its own name.
      Open: an agent can put the label `inbox` on a bead with `label add` (the guard only
      refuses taking it off), and a session can give its own token back with `logout`; it
      then counts as crashed.
      Open: the hints of a list carry `--project` on, but not its other filters. AXI 7 (a
      session hook) is not built: maykr's deviation applies, a skill stub comes with step 9.
      Open: the scenarios run over the transport in memory. The socket has the contract
      suite and two tests with the API behind a TCP listener on loopback; no scenario runs
      over it, and nothing ran between two real hosts.
- [ ] 8. **Mux.** Contract tests, fake, then the `rex` adapter, local and on a second host.
      Exit: start by id twice gives one session; list, state, send and stop work on both.
      Done, on one host: the adapter (`maykr-mux-rex`, `crates/adapters/mux-rex`) passes the Mux
      contract on rex 1.0.1 servers that are private to the test process.
      Not done: the run on a second host. It is written and was never run. With
      `MAYKR_TEST_REX_SSH=builder@triton sh scripts/check.sh` the contract runs in both orders,
      this host first and the other host first (`tests/two_hosts.rs`); without the variable
      every case says it was not run. The step stays unticked until that run is green.
      Decided: the facade says how a session ended. `SessionState::Ended` carries an `Ending`:
      exited by itself, with the exit code when it left one, or stopped from outside. A stop
      after the end leaves it as it was. The engine does not read it yet.
      Decided: the contract gives every verb ten seconds to say that an Arena cannot be
      reached (`UNREACHABLE_WITHIN`).
      Decided: `MuxError::Failed` is new: the Arena was reached and the mux could not do what
      it was asked, or the call was cut off and nobody knows how far it got. A server that
      takes no more sessions, an id that does not fit and an answer that cannot be read are
      not "cannot be reached". `state` answers unknown for it.
      Decided: `mux_contract!` takes a second argument, `unless <expression>`: a reason not to
      run. It serves a machine without rex and the two-host run.
      Decided: a session of maykr's is one rex session on the server of its Arena, with one
      window and one terminal. The adapter keeps no state of its own. All it knows is in
      labels, so a restarted daemon finds its sessions by asking the server.
      Decided: the label of the session is `<namespace>/<summon id> <bead>`; the namespace is
      `maykr` unless the mux is given another. A launch spec that is not the summon's own is
      written out behind it (`<role> <seat> <brief>`). rex takes 128 characters; a label that
      would be longer fails the start before anything is done. The window's label is the seat.
      Decided: the adapter lists, stops and replaces only sessions whose label lies in its
      namespace. A label in the namespace that it did not write fails `list` (unknown stops:
      it may be a session of maykr's that someone relabelled); `state` of one id still answers.
      Decided: start looks for a session that runs under the id, and only when there is none
      removes what an earlier one left and creates the session, in one run of one script on
      one connection. rex's idempotency key is not used: it would also swallow the start that
      follows an ended session.
      Decided: how a session ended is read from rex alone. The terminal is made to stay when
      its program is over, and then holds the exit code: exited. `stop` closes the terminal
      and leaves the empty session: stopped. The next start under the id clears either away.
      rex gives -1 for a program that a signal ended: no code.
      Decided: the program is started directly, not through a shell and not under `login`:
      on macOS `login` swallows the exit code. A program is over when its terminal says how it
      exited, not when its process cannot be seen.
      Decided: the label of the terminal is the namespace and the instance id of the server
      that started it. A rex server that is started again restores its sessions with a shell
      where each program ran, and without the exit codes; read plainly, every such session
      would run for ever. A terminal of an earlier instance is a session that ended without a
      code. A terminal that a person opened in the session does not count.
      Decided: send pastes the text and then enters it with a carriage return: two requests
      on one connection. When the second fails the text sits there typed, and the error says
      so.
      Decided: the launch spec reaches the program as the variables `MAYKR_ROLE`, `MAYKR_SEAT`,
      `MAYKR_BEAD` and `MAYKR_BRIEF`. A mux has one command for all its sessions, given when it
      is made.
      Decided: an Arena is one rex server: the daemon's own, a socket on the daemon's host, or
      `ssh://[user@]host[:port]`, which rex reaches with the daemon's own ssh. The server is
      named on the command line of every call. Every `REX_` variable is taken out of the
      environment, so a daemon that was started inside a rex terminal acts on no other server
      than the one it names. A server that does not run is never started (`--autostart=false`,
      `REX_AUTOSTART=0`): it cannot be reached, and that is the answer.
      Decided: every verb is one run of `rex do` with one Lua script (`src/mux.lua`): one
      process and one connection, also over ssh. rex waits 4 seconds for a server
      (`--timeout`); a call that does not come back is killed after 9 seconds and has failed.
      Decided: exit status 4 of rex is "the server could not be reached", as its documentation
      says. Every other failure is `Failed`.
      Decided: the adapter's tests against rex run in the normal check, on servers that are
      private to the test process: own socket, state directory, home and empty config in a new
      temporary directory, named by address in every call, ended with the test process
      however that ends. The rex server of the account that runs the check is never asked.
      `MAYKR_TEST_REX=skip` leaves these tests out; without rex and without the variable they
      fail and name it. The CI workflow sets it: its runner has no rex.
      Open: nothing was run against a second host. Not known: whether rex gives exit status 4
      for a refused ssh login or a host that does not answer, whether `--timeout` bounds the
      ssh connection, and whether `--autostart=false` holds over ssh. rex's documentation says
      it starts the account's server on the other host unless `REX_AUTOSTART=0` is set there.
      So the two-host run may start a rex server for `builder` on triton if none runs.
      Open: an ended session stays on the server until the next start under its id. Nothing
      else clears it, the facade has no verb to forget a session, and rex refuses new sessions
      at 64 unless it is started with another `--max-sessions`.
      Open: two starts for one id at the same moment, from two daemons, can give two sessions.
      One daemon is the rule. `state` and `list` then show one of them, the running one.
      Open: stop hangs the program up (closing a terminal sends SIGHUP). A program that
      ignores it runs on where the mux no longer sees it. Not tested.
      Open: after a restart rex resumes by itself a program it trusts, and it ships a rule for
      the harness. Such a program runs while the mux says its session ended; the next start
      under the id removes it. Step 11 decides whether the Arenas' servers run with
      `--restore=false`.
      Open: one command per mux and no working directory. Step 9 needs a command per role,
      step 10 a worktree per seat. The names of the four variables live in the adapter; they
      belong where the harness can read them too.
      Open: send does not look whether the session waits for input. A text for a harness that
      is busy, or for a terminal a person types in, is entered all the same. Step 9 (deliver
      at a turn boundary) decides.
      Open: `list` asks three things per session. Many sessions on a slow connection inside
      the 9 seconds is not tested.
      Open: CI never runs the adapter against rex. rex exists for Linux; installing it in the
      workflow would close this.
      Open: `watch` and `set mode` stand in the manifest's Mux contract and not in the facade,
      since step 6. With this adapter a person watches by attaching a rex client to the
      session, which is found by its label.
      **State and delivery, 2026-12-23.** After the decisions "The daemon delivers" and "The
      daemon owns the state of every Session's harness". Branch `mux2-state`.
      Done: the facade gives one view per Session (`Mux::view`): the state as before, the
      status its program reports (working, idle, done, blocked on a permission, a question, a
      login or unsaid, error, unknown), whether a human is attached, the input box (empty,
      draft, unknown) and the dialog on the screen (none, its kind, unknown). Every statement
      carries who makes it (the tool, a bridge, nobody) and its age where the maker gives one.
      New verbs: `screen` (the lines, and whether they carry styling), `send_if_unchanged`
      (type only when the input box still stands as a view saw it), `forget` (take an ended
      session away), `follow` (hints of changes, in place of polling) and `report_command`
      (what a program runs to report its status). All have a default that says "cannot", so a
      mux that tells nothing is a mux whose sessions are unknown. Fake and contract follow (11
      new cases).
      Done: who says what with rex 1.0.1, proven on private servers with a stand-in program
      that reports OSC 7501 and draws the screens:
        status     the tool. `program_status` of the terminal, root record. Age from its
                   `updated_at`. No record: unknown, said by nobody.
        ended      the tool, as before (exit code kept by the terminal, instance label).
        attached   the tool. `session.list_clients` with the kind each client gives. An `app`
                   client is a human: yes. Only `cli` or `agent` clients: no. Any other kind,
                   or none given: unknown. Not proven with a real app client: none can attach
                   to a private server from a test, the kinds are rex's schema and its docs.
        input      a bridge. The screen is read with styling (`format` with `vt`) and 1.0's
                   draft code tells the box, a dimmed suggestion and a draft apart. No box of
                   the known harness on the screen: unknown, never empty.
        dialog     a bridge. 1.0's dialog code reads the screen while the program is blocked
                   or says nothing. Blocked and no known dialog: open, kind unrecognized.
        age        of what a bridge says: zero, the screen was read for this view.
      Answers to the four questions. A script can tell that a human client views a session, by
      the client kind `app`; a client that names no kind cannot be placed. The screen can be
      read with attributes; dim arrives as SGR 2. There is an event stream a daemon can
      follow, `rex events --all --json`: session created and destroyed, client joined and
      left, status changed and removed, child exited. `follow` reads it and gives hints only:
      what changed is asked with `view`. The status hook is one line, given by
      `maykr_mux_rex::report_command(status)` and by `Mux::report_command`, for the agent that
      configures the harness; nothing was installed anywhere:
        { printf '\033]7501;state=working\033\\' >/dev/tty; } 2>/dev/null || :
      with `state=idle`, `state=done`, `state=error`, `state=blocked:kind=permission`,
      `state=blocked:kind=question`, `state=blocked:kind=auth`, `state=blocked` and
      `state=clear` (takes the report back: unknown). It works from a hook, a child without a
      terminal of its own, because it writes to `/dev/tty`; outside a terminal it does nothing
      and never fails.
      Reused from vega 1.0: `crates/vega-herdr/src/draft.rs` whole, with the five draft tests
      of `plugins/post/src/delivery.rs`, as `mux-rex/src/bridge/draft.rs`; `dialog.rs` for the
      kinds, with its three tests, as `bridge/dialog.rs`. Both read the harness's screen and
      so live in the mux adapter for now. Not taken from `dialog.rs`: options and title (the
      daemon answers no dialog) and the `regex` crate (one pattern, written by hand, with a
      test). Not copied: `plugins/post/src/delivery.rs` itself. Its rules are in the engine
      (`maykr-engine/src/deliver.rs`, each test names the 1.0 test it stands for), but the
      file is bound to the wall clock, NATS floors, pause files and bounces, and the engine
      keeps its state in the ledger and is handed the time.
      Done: delivery (`maykr-engine/src/deliver.rs`, `Engine::point`). A summon for a seat
      whose Session runs is a pointer typed into that Session. The rules, first match wins:
      blocked: never. A dialog on the screen: never. A draft in the input box: never, whoever
      wrote it. An input box seen empty: typed with `send_if_unchanged`, so not when the box
      changed since the look. No box seen: typed only when the program says what it does and
      nobody is attached. A Session that works is typed into (the harness queues), as in 1.0.
      Decided: the rule for each unknown. Status unknown: the program may be blocked, so only
      an input box seen empty takes a pointer. Attached unknown: as if a human were attached.
      Input unknown: a draft may stand there, so only when the status is known and nobody is
      attached. Dialog unknown: the screen was not read, so no box was seen either and the
      line before decides. State unknown: nothing is done and nothing is written. A statement
      that nobody makes counts as unknown whatever it says.
      Decided: the rhythm and the bound. A typed pointer stands for `receipt_deadline`; while
      the Session works it stands on. Then it is typed again, `max_starts` times in all. Then
      the intent is `ReceiptOverdue`, the Slayer gets one notice and nothing more is typed. A
      pointer that could not be typed for `max_starts` deadlines is `NotDelivered` (new), one
      notice, and is still typed when it can be. The Slayer is told, not the coordinating
      role: the silent seat is often its own.
      Decided: the record. `Intent.pointer` holds since when, how often and when last. A
      typing is counted and saved before it is made, like a start. When the mux says for
      certain that nothing was typed (box changed, not running, not reached) the count is
      taken back. When the daemon dies in between, or the call was cut off, the pointer
      stands as typed and is typed again after its deadline: never lost, never twice in a row.
      The crash harness kills the daemon after every side effect of the pointer path, after
      any two, and along a run of ten deadlines with a Session that never fetches.
      Decided (please confirm): the receipt is the fetch of the brief, as before. A Session
      that only reads its inbox leaves no receipt and is pointed again.
      Decided (please confirm): no new settings. The rhythm is `receipt_deadline` and the
      bound `max_starts`; 1.0 had 5 minutes and a backoff of 2, 5 and 15 minutes.
      Decided (please confirm): 1.0 waited five minutes on an unknown status and then typed
      into an empty input box. Here an empty box that is seen takes the pointer at once: the
      box is looked at again right before the typing.
      Decided (please confirm): the daemon switches rex's own resume off for its Sessions and
      starts them itself. The adapter starts every program through a shell that takes
      `OSC7577_TOKEN` away and then becomes the program; without the token neither the program
      nor a hook can ask to be brought back. Proven: on a restoring private server with a
      trust rule, the stand-in that asks comes back in a session of someone else and not in a
      session of maykr's. Why not use it: a program that came back runs in a terminal of an
      earlier instance, which reads as ended, so the daemon would start a second one; the
      daemon counts every start and hands each a new token; whether rex brings a program back
      hangs on rules in the server's `init.lua` and on a hook of `rex skill setup`, and rex
      tries once. Not covered: a rule with `detect = true` that someone writes for the
      harness's command line; rex then needs no request. `--restore=false` stays a choice
      for step 11. This closes the point above for programs that ask.
      Done: ended sessions are forgotten. The tick keeps the newest 8 ended sessions of the
      Project in each Arena (`ENDED_KEPT`) for a look and forgets the older ones; a running
      session and one of another Project is never touched. This closes the point above about
      the 64 sessions. Decided (please confirm): 8, and a constant.
      Manifest change needed: the Mux contract names `list`, `state`, `send`, `stop`, `watch`
      and `set mode`; it now also has the view, the screen, the guarded typing, `forget` and
      `follow`. The intent states have `NotDelivered` and the step `Held`.
      Open: `Launching` in `maykr-daemon` wraps the mux and forwards none of the new verbs, and
      that crate is not this branch's. Until it does (six plain forwards; for a harness that
      asks at its turn boundary, `send_if_unchanged` answers as its `send` does), every view
      in a real daemon is unknown, so no pointer is typed and the Slayer gets the notice.
      Open: the look and the typing are two requests. rex 1.0.1 has no write that depends on
      the screen, so a human can still begin to type in between; the gap is one run of one
      script. A pointer for a Session without a known input box that nobody is attached to
      is typed without that second look.
      Open: every view formats the whole scrollback on the server and reads its end (128 KiB);
      rex 1.0.1 has no option to format the visible area only. A view is one process and one
      connection, a tick makes one per pointer that is due.
      Open: ages are measured against the daemon's clock; an Arena whose clock is off gives
      wrong ages. Nothing decides on an age yet.
      Open then, mended in 10e: the hold text was typed without a look (`hold.rs`).
      Open: rex keeps a terminal's environment across a restart (the stand-in came back with
      its variables). The token of a Session is among them; where rex stores it was not
      looked at.
      Open: a start whose program does not exist now gives a session that ended with 127,
      also without a directory.
      Open: the daemon does not use `follow` yet; the tick polls. Nothing ran on a second
      host.
- [x] 9. **Harness and roles.** The `claude` adapter: start with a brief, resume, deliver at
      a turn boundary, hooks before each tool call and at session end. Role files `pm`, `uac`,
      `sentinel`.
      Exit: a session without a claim cannot run a tool; a session that ends without a report
      is recorded as a crash.
      (Reworked on 2026-12-23: see "Rework 2026-12-23" at the end of this step for the exit
      as it holds now and for which of the lines below no longer hold.)
      Decided: the exit test is `crates/adapters/harness-claude/tests/exit.rs`. A daemon over
      the fakes listens on a socket and is configured with the shipped role files. The engine
      starts the session through the minting mux and the launching mux with the adapter's
      plan. A stand-in (`tests/support`) plays the program from the command line and the
      environment the mux was handed: it reads the session's settings file and runs the real
      hook program with the input JSON of each event, by the rules of
      https://code.claude.com/docs/en/hooks. Slayer and agent call through the CLI's code.
      Only the model and the mux are not real.
      Decided: one test runs the real program: `tests/real.rs`, only with
      `MAYKR_TEST_CLAUDE=1` (`MAYKR_TEST_CLAUDE_BIN` names the program), never in the check.
      It was run on 2026-12-23 against version 2.1.357, three times, about 0.002 USD each at
      list price (smallest model, one prompt, at most four turns), with the login of the
      account that ran it. Shown: the program takes the plan's command line, with every file
      source off it loads no MCP server, no plugin but its built-in ones and none of the
      account's skills, it asks the hook before the tool call, the "no" stops the call, the
      model then ran `maykr report waiting --slayer` as the refusal told it, and the hooks at
      the turn boundary and at the end reach the daemon. Each run leaves a transcript under
      `~/.claude/projects` of that account: the cost of the shared login, see below.
      Decided: mutations by hand. `may_work` always yes: 11 tests fail, the exit test among
      them. The hook lets every call through: unit, contract and exit test fail. No crash is
      ever recorded: 11 tests fail, the exit test among them. The hook at the end tells
      nobody: unit and exit test fail. The verb `ended` records nothing: only its API test
      fails; the exit test still passes, because the verb stops the session in the mux and
      the next beat records the crash. The property holds on both ways.
      Decided: the Harness facade (`maykr_core::Harness`) answers one question, `plan`: the
      program and its arguments, its environment, the files it needs, and the name of its
      conversation, for a fresh start or a resumed one, in mode `cli` or `interactive`. It
      starts nothing: a mux carries the plan out. It is asked without the token, so no plan
      can hold one. `delivery` says how a summon reaches a running session. The contract
      (`harness_contract!`) plays the program on a bench: before a tool call, at the end of a
      turn, at the end of the program, against a daemon that answers what the case says.
      Decided: the launch spec has two parts. Who the session is (role, seat, bead, brief) is
      what a mux keeps and lists. How its program is run (command, directory, environment,
      token, daemon address) a mux carries out once and keeps nowhere; `list` gives none of
      it back. The token reaches the program in `MAYKR_TOKEN` and by no other way. The mux
      adapter now hands its tool the arguments on standard input: a command line can be read
      by every user of the host. This closes the open point of step 7 (the token reaches the
      session) and two of step 8 (a command per start, a working directory).
      Decided: the names of the variables are in the core (`maykr_core::env`), all with the
      prefix `MAYKR_`: `TOKEN`, `DAEMON`, `PROJECT`, `ROLE`, `SEAT`, `BEAD`, `BRIEF`.
      Decided: the mux adapter starts a program that has a directory through
      `/bin/sh -c 'cd -- "$1" || exit 97; shift; exec "$@"'`. rex's own option for a
      directory falls back to another one without a word when the directory is not there,
      and a session must not work where it was not sent. Directory and program are arguments
      of that shell, not its text.
      Decided: the hooks run a hook program of the adapter, `maykr-claude-hook`, not
      `maykr may-work` itself. Two reasons, both from the documentation. A hook that exits 1
      does not block a tool call (only exit 2 does), and `maykr may-work` exits 1 for "no".
      And the hook must see the tool call, to let the session's own calls of the CLI through.
      The hook program is the CLI under another dialect: it runs the CLI's own code
      (`maykr_cli::run`) over the CLI's own transport and reads its `--json` answer.
      Decided (please confirm): the session's own call of the CLI runs without asking the
      daemon: a shell command that is the word `maykr`, its arguments, and no sign a shell
      reads as a second command, a pipe, a redirection or a substitution
      (`maykr_core::harness::own_call`). The brief is the first call of a session and what
      makes its claim, and under a hold the report must still get out. The daemon checks
      every such call by its token. Everything else is asked about, also `./maykr`, a full
      path and `maykr brief && make`.
      Decided: the check before a tool call fails closed. The hook has `onFailure: "block"`:
      a hook program that is missing, crashes or takes longer than 30 seconds blocks the
      call. A daemon that cannot be reached, a dead token and an answer nobody can read
      block it too. Every refusal says why and what to do next, per reason.
      Decided (please confirm): delivery at a turn boundary is asked, not typed. The hook at
      the end of a turn runs `maykr may-stop`; while a summon of the seat waits for its brief
      the session is kept going and told which brief to fetch. Typing through the mux was
      the other way: in mode `cli` the program reads no input, so the text is lost; in mode
      `interactive` it lands in the line a person is typing. The launching mux therefore
      sends nothing to a session whose harness asks, and answers as the mux would (a session
      that does not run is not reached). The engine is unchanged: it still "points" the
      running session, which is what makes the summon show up in `may-stop`.
      Decided (please confirm): in mode `cli` a session that has work and has not reported is
      told once, at the end of its turn, to report. If it stops again, it stops, and the
      crash is recorded. In mode `interactive` this is not asked: a person ends turns all
      the time.
      Decided: two verbs beside `may-work`, both for a session only. `maykr may-stop
      [--mode cli|interactive]` exits 1 while something stands against the end of the turn.
      `maykr ended --how <word>` is the word of the program that it is ending: without a
      report before it the crash is recorded at once (the engine's existing fact), the token
      is dead, and the mux is told to stop the session, so the seat is started for its next
      summon and not pointed into a program that is going away. The beat stays the backstop
      for a program that dies without a word.
      Decided: chat is not a channel, said in three places. Every session's prompt starts
      with the same paragraph (`maykr_daemon::launch::HOUSE`): results leave through `maykr`,
      nobody reads the chat, and if a person types here, answer them and put what was
      decided on the bead. The brief ends with it. The refusal at the turn boundary says it.
      Decided: isolation from what the Arena user has set up for themselves is one value of
      the adapter, `Isolation`. Both values switch off all three file sources
      (`--setting-sources ""`: no settings, instructions, rules, hooks, skills, commands,
      agents or plugins of the user or of the repository), load no MCP server
      (`--strict-mcp-config`), no auto memory and no connectors of the account, add only the
      session's own settings file (`--settings`), and set the whole `PATH` to the list the
      adapter is given, so no shim of another system is seen. `SharedLogin` uses the login of
      the Arena user. It costs: `~/.claude.json` is still read and written by the program,
      transcripts land under `~/.claude/projects` beside the user's own, and managed policy
      settings of the host still apply. `OwnConfigDir(dir)` sets `CLAUDE_CONFIG_DIR`:
      nothing is shared, and it needs a login of its own in that directory. The two short
      ways cannot be used: `--bare` and `--safe-mode` both switch hooks off, and `--bare`
      takes no subscription login.
      Open (Slayer decides): which isolation the Arenas get. `OwnConfigDir` is the clean one
      and needs a person once per Arena user: an interactive login in that directory, or a
      long-lived token from `claude setup-token` that the daemon would have to keep and hand
      over. Nothing of that was done or worked around; the tests and the default use
      `SharedLogin`. A dedicated Arena user (already wanted for triton) makes `SharedLogin`
      clean by itself, because that user has nothing of its own.
      Open: the mux adds to the environment of its server, it does not replace it. A server
      started from a shell of vega 1.0 hands every session that shell's variables. The
      `PATH` is replaced; the rest is only as clean as the server's start. Step 11.
      Decided: what a role may do is `may` in its role file: `read`, `write`, `shell`, `web`.
      The adapter turns it into allow rules; the CLI is every role's. In mode `cli` what is
      not allowed is denied without a question (`dontAsk`); in mode `interactive` the person
      is asked (`default`).
      Decided: the mode is a field, of the role file (`[harness] mode`, default `cli`) and of
      the question to the harness. `cli` is one prompt run to its end (`--print`): the
      process ends with the work, so the mux sees the end. `interactive` is the window a
      person types into. A switch is: stop, then resume the same conversation in the other
      mode. The facade can plan that; nothing calls it yet.
      Open: who switches the mode and through which verb (`set mode` is in the manifest's
      Mux contract and in no facade), and what wakes an interactive session that sits idle:
      it reaches no turn boundary until somebody types, so a summon waits for the receipt
      deadline.
      Decided: every start is a fresh conversation. The adapter names it
      (`--session-id`, a UUID made of a random number of the daemon) and the launching mux
      writes the name into the session's directory (`conversation`), so a later start can
      resume it (`--resume`). The facade and the adapter plan a resume; the contract tests
      the plan.
      Open: nothing resumes yet. Who decides (the rule file's "resume or fresh"), what is
      done when the conversation is not there (not tried against the real program), and
      that a transcript lies on the disk of one Arena and not of another.
      Decided: role files. `roles/<role>.toml` gains `prompt`, `may`, `needs` and a
      `[harness]` table (`name`, `model`, `mode`). Prompt and harness come together or not at
      all; a role with neither is known to the engine and cannot be started. maykr ships
      `pm`, `uac` and `sentinel` in `crates/maykr-daemon/roles/`
      (`maykr_daemon::files::DEFAULT_ROLES`). Tests keep them honest: the daemon loads them,
      each says how the work comes, how it goes back and what is never done, in at most 40
      lines, and every command and flag they name is one the CLI has.
      Decided (please confirm): the shipped role files name the harness (`name = "claude"`).
      It is the one place a backend name stands outside `crates/adapters/`: in data the
      Slayer edits, not in code. The check does not scan `.toml` files beside `Cargo.toml`.
      Open: nothing reads `[harness] name` or `needs` yet. With one harness there is nothing
      to choose, and the Arena of a role is still the one its file names. Keycards, the
      workspace kind, the brief's contents and the limits of the role file in
      `docs/scenarios.md` are not in the file.
      Decided: the launching mux (`maykr_daemon::Launching`) stands between the minting mux
      and the real one. It asks the harness, writes the plan's files (mode 0600, directory
      0700) into `<state>/projects/<project>/sessions/<summon id>/`, refuses a plan with a
      file anywhere else, and never touches the token. Nothing is written under `~/.claude`
      or into the directory the session works in.
      Open: the settings file lies in the state tree on the daemon's host. An Arena on
      another host cannot read it. Ways out: `--settings` takes the JSON itself on the
      command line (it holds no secret), or the mux copies the files. Step 9 is one host.
      Open: a session works in the one directory the launching mux is given. Step 10 gives
      each seat its worktree.
      Open: with the project source off, the repository's own `CLAUDE.md` is not loaded.
      That is on purpose: the same switch keeps out `.claude/settings.json` of a branch,
      whose hooks an agent could write. The Sentinel's prompt says to read the file.
      Open: under a hold nothing runs but `maykr`. `docs/scenarios.md` scenario 4 wants the
      Sentinel to commit its work in progress first; that needs a verb of the Forge or an
      exception, step 10. The refusal tells the session to report `waiting --slayer`.
      Open: how the program ended (`--how`: `prompt_input_exit`, `logout`, `other`) is taken
      and not kept: the fact `session_ended` has no place for it.
      Open: the verb `ended` stops the session in the mux while the program is still on its
      way out. Not tried with the real mux and the real program together: whether the last
      lines of the transcript are written before that.
      Open: the real program was only run in mode `cli`. Not tried: mode `interactive` (the
      trust question for a new directory, permission questions), a resume, tool calls of
      sub-agents, a hook that runs into its timeout, and the hook's cost per tool call (one
      process and one call to the daemon).
      Open: a rex server that saves its sessions was checked: every file of its state is
      readable by its user alone, and the token stands in no file outside it in plain text.
      Its snapshot is a database that was not decoded.
      Manifest change needed: the Harness contract names two hooks. There are three: the one
      at the turn boundary is how "deliver at a turn boundary" works. "End reason" is taken
      and not recorded (see above). The Mux contract's `send` stays for a harness that is
      typed to; none is.
      Manifest change needed: the API has two verbs the manifest does not name, `may_stop`
      and `ended`, both for a session only.
      **Rework 2026-12-23.** The manifest's decisions of that day change this step: agents are
      steered by shims and not by a check before every tool call, the daemon delivers by
      typing a pointer through the Mux, a Session is the harness's normal terminal program
      with the Role as its first message, and the daemon owns the configuration and the
      trust of every harness. The lines above stay as the record of the first cut. No longer
      true of them: the hook program and its three hooks, `own_call`, the verbs `may-stop`
      and `ended`, the mode (`cli`, `interactive`, `--print`), `delivery` and the launching
      mux that swallows a send, the role as a system prompt file, `Isolation` with
      `OwnConfigDir`, `arena = ` as the way a role finds its Arena, the stand-in program of
      the tests, and the first real runs (they showed the hooks).
      Exit (reworked): a session without a claim cannot hand anything in; a session that ends
      without a report is recorded as a crash, through the Mux's report that its program
      ended.
      Decided: the exit test is still `crates/adapters/harness-claude/tests/exit.rs`, through
      CLI, API and engine over the fakes, with the shipped role files, the shipped profile
      and the adapter's plan; no hook and no stand-in program. Without its brief a Sentinel
      is refused `maykr report done` and `maykr may-work` (the check of the shim before a
      commit and a push), both with `no_session`, and the UAC, which the go woke, is refused
      `maykr land` the same way. With the brief the check passes, a hold stops it (`held`),
      and after the report the token is dead. For the crash the test ends the program in the
      fake mux and nothing else: the next beat records the crash, kills the token and starts
      the seat again; a session that reported leaves no crash.
      Decided (please confirm): a seat asks for a landing only while it may work. `maykr land`
      by a session now runs the engine's `may_work` first (no brief, work ended, hold: no
      landing). Before, a UAC session that had fetched no brief could ask. The Slayer's own
      `maykr land` is unchanged.
      Decided: `may-stop` and `ended` are removed everywhere (API verbs, CLI commands, the
      engine's `may_stop` and `ended`, the replies `stop` and `ended`), and so is the hook
      program. `may-work` stays, for the shims. No end hook: the Mux reports a program's end
      (`SessionState::Ended`), the beat records the crash and the sweep kills the token.
      What that costs: a crash is known at the next beat, not at once; a session is no longer
      told once, at the end of its turn, that it owes its report; and how a program ended is
      the exit code the mux has, not the harness's word.
      Decided (please confirm): the daemon stops the program of a session when it reports
      (`Engine::stop_session`, called by the API where the token dies). The terminal program
      does not end by itself as `--print` did; a seat whose mux still says "running" would be
      pointed to its next summon instead of being started for it, and would count against
      the cap. The role files say it: the report ends the Session.
      Open: that stop comes while the program is still in the turn that ran `maykr report`.
      Whether the transcript keeps its last lines was not tried. A mux that cannot be reached
      at that moment is not asked again: the program stays until somebody closes it.
      Open: a session that goes silent without a report and whose program stays open is no
      crash: nothing is recorded until the program ends. Before, the hook at the turn
      boundary reminded it once. Whether the daemon types a reminder through the Mux, or a
      lease that runs out ends the session, is not decided.
      Decided: the Harness facade answers one question, `plan`, for one shape of start. The
      question has no mode; it has `asks` and the declared `profile`. The plan has the
      command, the environment, the files, the conversation, the first message
      (`initial_prompt`) and what of the host still reaches the Session (`leaks`). The
      contract (`harness_contract!`, 10 cases) reads the plan: the role and the first task
      are the first message, one argument of the program, and stand in no file, variable or
      other argument; a resume names the conversation and sends the role again; `may`,
      `asks`, the model and the declared configuration reach the program; a secret does not.
      Decided: the `claude` adapter plans `claude --session-id <uuid> | --resume <id>
      --settings <session file> --setting-sources "" --strict-mcp-config --permission-mode
      <mode> --no-chrome [--plugin-dir <dir>]… [--model <m>] -- <first message>`: no
      `--print`, no system prompt flag. The first message is the standing instructions of
      the profile, the house text, the prompt of the role file and the first task. It is
      refused above 100 000 bytes (one argument of a program holds 128 KiB on Linux). The
      environment of the plan is the `PATH` alone; everything else is in the settings file.
      Decided (please confirm): a resumed session is sent the role again, as its next
      message. The role file may have changed, and a long conversation may have lost the
      text.
      Open: nothing resumes yet; every start is fresh, as before. Two things stand in the
      way, both from the documentation: `--resume` of a conversation whose transcript is not
      there ends with exit code 1, and the program may ask "resume from summary?" for a
      long conversation, with no setting to answer it.
      Decided: the permission mode comes from the Role. `may` becomes allow rules as before.
      A new key `asks` (default `false`) says what becomes of everything else: denied without
      a question (`dontAsk`, and `permissions.denyInsteadOfPrompting` for a plan or a
      question of the model), since as a rule nobody sits at the window; with `asks = true`
      the person is asked (`default`). The shipped roles do not ask.
      Decided: the house text every session starts with (`maykr_daemon::launch::HOUSE`) now
      also says: some tools, `git` among them, answer with a hint on stderr, a line that
      begins with `maykr:`; do what it says. And: the daemon may type a short line here; run
      the `maykr` command it names. The sentence about refused tool calls is gone.
      Decided: the role files `pm`, `uac`, `sentinel` are rewritten as first messages for a
      reader who knows nothing else: who you are, how the work comes (`maykr brief`), how it
      goes back (one report; a question through `maykr ask`, never a question dialog and
      never waiting in the window), what is never done. Tests keep them short (40 lines, 100
      columns), keep every `maykr` command they name real, and keep the old sentences out.
      Reused from vega 1.0: from `.beads/PRIME.md` the rules for discovered work (a bead of
      its own, never a wider scope), for a bead that stands alone and has a testable
      acceptance, and that agents never steer; from the sentinel footer of
      `plugins/mux/src/unix.rs` report once, no acknowledgements and no progress mail; from
      `docs/design/uac-rules.md` coordinate and do not do the Sentinel's work, never read
      silence as a yes, land only what the gate found green, never rebase pushed history,
      never weaken a test for a green check, never approve a trust or permission question.
      Not reused: everything about `bd`, Dolt, mux panes, worktree handling and the close
      reason contract: the daemon does that here.
      Decided: a role says what it needs, and the daemon picks the Arena.
      `<config>/arenas.toml` lists the Arenas with their capabilities, in the order of
      preference; a role runs in the first one that has everything in its `needs`
      (`maykr_daemon::arenas`). The pick is made when the configuration is loaded, so the
      engine still reads one Arena per role and is untouched. A role file may still say
      `arena = "<name>"`: the exception; the Arena must be declared and have what the role
      needs. A role no Arena fits refuses the configuration and says what is missing where.
      Shipped: `sentinel` needs `build`, `pm` and `uac` need nothing.
      Decided (please confirm): without an `arenas.toml` a pinned Arena is taken as it is
      (the configurations of the earlier steps keep loading), and a role without a pin is
      refused.
      Open: capabilities are free words. The trust level of an Arena (key-poor triton) is not
      a field; a role that must not run there says so by a need the Arena lacks. The pick is
      per role, not per Session: load and reachability do not move a Session elsewhere.
      Decided: the managed configuration of a harness is a facade of its own,
      `maykr_core::harness_config`, with no backend name. A profile is a TOML file:
      `instructions`, `skills`, `plugins`, `secret = [keys]`, `[managed]`, `[fleeting]`. A
      key is the harness's own name with dots; it stands for everything below it. Managed:
      the daemon writes it, a change by hand is drift. Fleeting: the daemon sets a default
      once and leaves the key alone. Secret: named only; the format has no place for its
      value, and a `[secret]` table is refused. A key is declared once, and two keys of
      which one lies below the other are refused. Three layers lie over one another, the
      narrower wins key by key (also over the kind); instructions and lists add up, widest
      first; no layer may give a value to what a wider one calls secret. `HarnessConfig` has
      `render` (the configuration of one Session), `drift` (what on a host differs),
      `apply` and `trust`. The fake and the contract (`harness_config_contract!`, 13 cases)
      are in the testkit; the contract puts a marker where a secret is and looks for it in
      every answer.
      Decided: the tree. `<config>/harness/<harness>.toml` is the global layer,
      `<config>/projects/<project>/harness/<harness>.toml` the Project's,
      `<config>/projects/<project>/harness/<harness>/<role>.toml` the Role's
      (`maykr_daemon::profiles`). A missing file declares nothing. The loader lays them over
      one another into `RoleSetup.profile`; a file with a problem refuses the configuration
      and names the file, never a value.
      Decided: the global layer maykr ships lies in the adapter
      (`crates/adapters/harness-claude/profile.toml`, `maykr_harness_claude::PROFILE`), not in
      `crates/maykr-daemon`: the code that names the file would otherwise name the backend
      outside `crates/adapters/`. It declares the logins as secret (`apiKeyHelper`,
      `env.ANTHROPIC_API_KEY`, `env.ANTHROPIC_AUTH_TOKEN`, `env.CLAUDE_CODE_OAUTH_TOKEN`),
      manages `env.DISABLE_AUTOUPDATER = "1"` and `hooks = {}` (a hook nobody declared is
      drift), and has `theme` as a fleeting default.
      Open: nothing installs that file into the tree, and no verb shows drift or applies it.
      Step 11.
      Decided: what a Session reads. The adapter renders one settings file into the
      session's directory, and the documented precedence does the rest: `--settings` wins
      over every file source and `--setting-sources ""` loads none of them. The file holds
      the managed keys and the fleeting defaults of the layers, the role's permissions, one
      hook, the guard, asked before every command (package `guard2`), and
      what a Session has unless a layer declares the key: `autoMemoryEnabled: false`,
      `disableClaudeAiConnectors: true`, `env.DISABLE_AUTOUPDATER: "1"`,
      `feedbackSurveyRate: 0`, `tui: "default"`. A secret is never rendered. A profile that
      declares a key of `permissions.allow`, `permissions.defaultMode` or
      `permissions.denyInsteadOfPrompting` is refused: that is the role file's. A plugin is
      a directory, loaded with `--plugin-dir`. Hooks are rendered if a layer declares any;
      the adapter itself writes none.
      Decided: what still applies to a Session is named in every plan (`Plan.leaks`), since
      it cannot be kept out: the managed policy settings of the Arena's administrator
      (`/Library/Application Support/ClaudeCode/managed-settings.json` on a Mac,
      `/etc/claude-code/managed-settings.json` on Linux, the `managed-settings.d` beside
      each, a device profile), settings the account's organization sends, the state file
      `~/.claude.json` (login, trust, and the keys the program keeps there and in no
      settings file), and the environment of the mux server. A declared key that lives in
      the state file (`autoConnectIde` and twelve others, `config::STATE_KEYS`) is named as a
      leak of its own and not written into the settings, where the program would not read
      it.
      Decided (please confirm): the standing instructions of the profile go to the head of
      the first message of a Session, not into an instructions file. With the user source
      off, the program reads no `~/.claude/CLAUDE.md`, and the Role is a message too.
      Open: `skills`. The program loads no skill for one Session alone, so a profile that
      lists one is refused for a Session with the advice to ship it in a plugin directory.
      On a host the lists are not applied at all; `enabledPlugins` is a key and can be
      declared as one.
      Decided: the take-over of a host's own harness files, designed and tested, applied to
      no real home. Adapted from vega 1.0 (`docs/design/config.md`, "Ownership rules", and
      `plugins/config/src/merge.rs`). `~/.claude/settings.json` is merged key by key: a
      managed key that differs is written, a fleeting key is written only where it is
      missing, a secret is neither read nor written, everything else stays. Drift is every
      managed key that is missing or changed, and every key of the file that no layer
      declares, named without its value (it may be a login); a table is looked into only
      where a declared key lies in it, and a changed table or list is shown as its size,
      not its contents. `~/.claude/CLAUDE.md` is owned whole once a layer declares
      instructions, and left alone otherwise. `~/.claude.json` is merged only for the
      declared keys the program keeps there, under the program's own lock, and the rest of
      it is never looked at. Before a file is written its old text is kept beside it
      (`<file>.maykr-bak`); the new text is a new file put in its place in one step. A file
      that is not what the program writes is an error and stays untouched; everything is
      read before anything is written. A home without `~/.claude` gets nothing made up.
      Tests: the contract on throwaway homes and `tests/takeover.rs`.
      Not reused from vega 1.0: `upsert_hook` and the seeded keys of `merge.rs` (2.0 declares
      no hook and has the fleeting kind for a default), and the per-tool registry of
      `plugins/config`: the profile is the registry.
      Decided (please confirm): a file maykr rewrites comes out with its keys sorted. The
      program does not mind, a person reading a diff might. Keeping the order needs a
      feature of the JSON library that would change the order of every JSON the workspace
      prints. vega 1.0 kept the order.
      Decided: folder trust. The program keeps it in the state file of the user,
      `~/.claude.json`, as `projects["<path>"].hasTrustDialogAccepted`; no flag, variable or
      settings key answers the question for the terminal program, and trust for the home
      directory is never kept. The writer (`maykr_harness_claude::trust`) is adapted from
      vega 1.0 (`crates/vega-herdr/src/launch.rs`: `trust_claude_in`, `set_trust`, `Lock`,
      with its tests): under the program's lock directory `<file>.lock` it reads again,
      sets the one key, puts the new file in place in one step and reads it back. It keys
      on the top of the working tree (the nearest directory with a `.git`), as vega 1.0 saw
      the program do, and for a worktree also on the root of its main checkout, as the
      documentation says. It refuses the home directory, a path that is not absolute, a
      state file that is broken, and a state file that is not there (the harness has never
      run for that user). Not reused: trust for the second harness, and vega 1.0's rule
      that trust only spreads from a repository that is trusted already (see the next
      line).
      Decided (please confirm): the launching mux has the harness trust the directory of a
      Session before every start (`Setup.host` is the home of the Arena user); a start whose
      directory cannot be trusted is not made. So adding a Project is the Slayer's word
      that its checkouts are trusted, also for their own use of the program there.
      Decided: no test writes a real home. The writer runs against throwaway homes; the real
      test tries it on a copy of the real state file and compares the rest (one entry more,
      111 keys and 316 projects unchanged).
      Open: the trust entry and the session's files are written on the daemon's own file
      system. An Arena on another host needs the mux, or a helper there, to write them: the
      open point of the settings file above, now also for trust.
      Open: a worktree of a bare clone (`repo/.bare`): which path the program looks up is
      not documented and was not tried. The writer trusts the worktree itself.
      Decided: what can stop a start with a question, from the documentation, and how each
      is avoided. Folder trust: written before the start (above). The first-run setup of a
      user (theme, login, security notes, terminal setup): cannot be answered ahead by any
      documented key, so it is a prerequisite: a person runs the program and logs in once
      per Arena user; the state file then says so (this account's has a key
      `hasCompletedOnboarding`; it is not documented and the adapter does not write it).
      Approval of a project's `.mcp.json`
      servers: `--strict-mcp-config`. Approval of imports of a project `CLAUDE.md`, and
      project settings that ask for a mode: the project and local sources are off. A broken
      settings file: the one file is JSON the adapter makes. Approval of an API key found
      in the environment: the plan sets none; the environment of the mux server must not
      (named as a leak). The offer of the fullscreen renderer: `tui` is set. The browser
      extension: `--no-chrome`. The survey about a session: `feedbackSurveyRate: 0`. The
      warning of the mode that skips permissions: that mode is not used (since step 13
      one case uses it: a session the Slayer opens on a seat whose role file says
      `yolo = "opened"`; see `docs/port/open.md`). Questions of the
      model to the user and plan approval: `permissions.denyInsteadOfPrompting`. Permission
      questions: `dontAsk`. Not avoided, named: "resume from summary?" (nothing resumes
      yet), a changed account on resume, the consent for usage credits of a larger model
      (the model is the role file's choice), approval of server-managed settings and of an
      `--add-dir` directory (not used).
      Decided: the real test, `tests/real.rs`, never in the check. `MAYKR_TEST_CLAUDE=1`
      uses the real home and writes nothing there itself: it runs only where the checkout is
      trusted already. `MAYKR_TEST_CLAUDE=home` gives the program a home of the test's own
      with a copy of the state file, in which the adapter's writer trusts a new directory.
      The mux is the real adapter on a server of the test alone.
      It was run on 2026-12-24 against 2.1.357, twice with `=home`, at no cost: the program
      found no login from that home, so no model was called. Shown: started in a directory
      only the adapter's writer had trusted, the program asked nothing and went straight to
      the first message; the session's settings file was in force (its status line command
      and the `dontAsk` mode stood on the screen); the transcript lay at
      `<home>/.claude/projects/<directory with dashes>/<conversation>.jsonl`; the program
      stayed, waiting for input. Not shown: that the model acts on the first message. From
      a home of its own the program finds the login keychain of the user locked, whether
      the home links to the keychains or names the keychain by its path. With `=1` the test
      stopped before starting anything: this checkout is not trusted by the program of the
      account, no directory that is trusted is the test's to use, and the test does not
      write the real state file. One start by a person in the checkout (or the Slayer's
      word that the test may write one trust entry) makes `=1` runnable.
      Decided: mutations by hand. No claim check before a landing: the API test and the exit
      test fail. A trust that fails no longer stops the start: the launch test fails. No
      stop at the report: only its API test fails; the exit test passes either way.
      Open: the daemon's own composition is not written: nothing builds `Setup.host`, the
      `PATH` with the shims first, or the mux for the first install. Step 11.
      Manifest change needed: the Harness contract row still names hooks and "deliver at a
      turn boundary"; it is now "plan the start of the terminal program with the Role as
      first message; resume; render, drift, apply and trust of the managed configuration".
      The Session row still names the modes `cli` and `interactive`. The invariant "no work
      without a claim" says a hook enforces it: it is the API (report, landing) and the
      shims (`may-work` before a commit and a push). The API verbs `may_stop` and `ended`
      were never in the manifest and are gone. The manifest names no file for the Arenas and
      their capabilities (`arenas.toml`) and no key for a role that asks (`asks`).
- [x] 10. **Forge, Gate, shims.** Worktree per seat, sync, publish a branch with an App token,
      land, local gate for a head on a base. Shims: deny direct `bd`, refuse agent commits in
      a main checkout.
      Exit: a red gate goes back to the owner at most three times; a landing conflict does
      not land.
      Done as adapters with their tests: `crates/adapters/forge-git` (Forge and Worktrees on
      plain git), `gate-local` (Gate), `shims`, `git-lab` (the throwaway repositories of the
      tests). The exit test is `gate-local/tests/exit.rs`: the engine over the fake work
      store, mux and ledger, the real gate and the real forge, with a bare repository as
      remote. Not done: the real mint of App tokens, and everything that puts these parts
      into a running daemon (see Open).
      Decided (please confirm): the Forge block has two facades. `Forge` (the base, land) is
      as step 6c left it. `Worktrees` is new: the worktree of a seat (make, reuse, remove,
      discard), sync, publish, what is published, what is ahead. One adapter, `GitForge`,
      is both. Remove refuses while work is in the worktree that is not on the remote;
      discard is the way to say "whatever is in it".
      Decided (please confirm): a landing is the main line moved forward to the head when the
      head has the base in it, else one merge commit (base first, head second) by the
      identity the Project configures for landings. It is made in the clone without a
      working tree (`git merge-tree --write-tree`, git 2.38 or newer; an older git is refused
      when the clone is opened) and pushed with a lease on the base the verdict was for. So
      the remote itself refuses when the base moved between the look and the push. A base
      that moved is also said before anything is tried. A conflict makes no commit and pushes
      nothing. A head that landed before is answered with the commit it landed as.
      Decided: a head with no history in common with the base is a conflict, not a failure:
      asked again it would be the same, and "unavailable" would be asked again for ever.
      Decided: every `git` of the adapters runs in an emptied environment: no system or user
      configuration, no prompt, no hooks, a home in the daemon's own tree. A remote address
      with a credential in it is refused. A clone the adapter makes is bare, so it has no
      main checkout; a clone that has one is taken as it is, and worktrees are refused inside
      it. Branch `maykr/<role>/<bead>` or `maykr/<role>`; worktree `bead/<role>/<bead>` or
      `seat/<role>` below the directory configured.
      Decided (please confirm): the gate checks what would land: the head when it has the
      base in it, else the merge of the two, in a working tree of its own on no branch. A
      head that does not merge is red without a check. So with this gate the owner hears of a
      conflict as a red gate (r8-gate-red) and both count against the same bound; the forge
      says conflict only where the gate did not look. Both are in the exit test.
      Decided: a run is a directory `<head>-<base>-<bead>` under the Project's state. A script
      that is no child of the daemon runs the check, stops it and everything it started at
      the time limit, and writes the evidence (what happened, then the last bytes of the
      output) and last the verdict. The adapter keeps nothing in memory: a verdict outlives
      the daemon, a run goes on while the daemon restarts, and a run whose processes are gone
      without a verdict is unknown, which the engine answers by starting it again. The
      working tree of a finished run is removed at the next start; verdict and evidence stay.
      Decided (please confirm): the gate reads the clock of its host to tell a run that still
      runs from one that was cut off (30 seconds past the time limit). Everything else in the
      engine is handed its time.
      Decided: the check of a Project is `gate.toml` in the daemon's configuration of the
      Project: `command` (program and arguments), `time_limit` in seconds, `evidence_bytes`
      (8192), `[env]`. `forge.toml` there has `remote`, `base` (main) and `repository`.
      `maykr_daemon::evidence` reads both. Nothing is read from the repository. A check gets
      the environment it is given and `MAYKR_GATE_BEAD`, `_HEAD`, `_BASE`; a `MAYKR_` name in
      `[env]` is refused.
      Decided: forge tokens are a facade of their own, `ForgeTokens`: a token for one
      repository of one Project, at most an hour. Which repository a Project has is the
      mint's configuration, never the caller's word. A session asks with the new verb
      `forge_credential` (a seat only; the Project is the one of its seat), refused as
      `no_credential` for any other repository. Nothing is kept or written; every call mints.
      Decided: git gets the token through `maykr git-credential`, which speaks git's
      credential helper protocol and asks the daemon with the session's token. Without a
      credential it says `quit=true`: git asks no other helper and no person. The helper is
      configured by the environment of the session alone (`GIT_CONFIG_COUNT` and its keys,
      with every other helper dropped and `credential.useHttpPath`), never in a repository or
      a home; the secret is on no command line and in no address. Tested with the real git
      and the real binary against a daemon on a socket.
      Decided (please confirm): `maykr forge credential <repository>` shows that a credential
      is there and never the secret, with `--json` too. The secret leaves the CLI through
      the helper only.
      Decided (please confirm): every seat of a Project gets a token for the Project's
      repository: no rule per role, and a hold does not stop it.
      Decided (please confirm): the guard of the main checkout is a `git` shim, not a hook. A
      hook would be written into a repository the Slayer uses too, or would take the place
      of the Project's own hooks, and it sees neither a pull nor a merge that moves the
      branch forward nor `--no-verify`. The shim refuses commit, merge, cherry-pick, revert,
      rebase, am and pull (an alias for one of them too) in the main checkout of the clone
      that `MAYKR_WORKTREE` belongs to, and in no other repository: a test suite that makes
      repositories of its own is left alone. It is a rail, not a wall.
      Decided: a shim is inert without `MAYKR_TOKEN`: the call goes to the next tool of the
      name on PATH with its output and exit code. A refusal is exit code 126, nothing on
      stdout, and the `maykr` command to use on stderr. `materialise` writes the shims into a
      directory; `session_env` gives PATH with that directory first, `MAYKR_WORKTREE` and the
      helper configuration. Nothing is installed and no real PATH or hook is touched.
      Decided: the tests with git run against throwaway repositories with a bare repository
      as remote (`git-lab`), with `/usr/bin/git` or `MAYKR_TEST_GIT` and an emptied
      environment. One such repository at a time per test program: many `git` at once are
      slow on macOS. The scripts were also run under `dash`.
      Decided: mutation-tested by hand, each put in, the tests run, taken out. Caught: a
      conflicting landing let through (5 tests, the exit test among them); a landing onto the
      base as it is now, whatever was judged (2); the lease of the push taken out (1); the
      `bd` shim passing the call (4), and denying but still running the tool (2); the guard
      letting a commit through (3), guarding every repository (1); no time limit (1);
      unbounded evidence (1); a failing check green (6); the CLI showing the secret (1).
      Two were not caught at first and got a test each: the early look at the base taken out
      alone, and the guard active without a token.
      Open: the real mint is not built. It needs a signature with the App's key and a call
      to the forge: two new dependencies, a key made at test time, and an App that does not
      exist yet. Only `FakeForgeTokens` passes the contract. Until then no session can publish
      with an App token; the adapter publishes with whatever credential its git has.
      Open: nothing here is in a running daemon. No real `Projects` builds a `GitForge` and a
      `LocalGate` from the two files; no launch calls `Worktrees::worktree`, `materialise` or
      `session_env`, and the mux has no working directory to start a session in. Step 11.
      Open: the adapters run git on the host they are on. A worktree on another Arena needs
      the adapter there, or git over ssh as the mux does it. Not built, not tested.
      Open: the evidence of a red verdict is a path on the daemon's host. A Sentinel on
      another Arena cannot read it. A verb that gives the evidence, or the excerpt in the
      brief, is missing.
      Open: a check is the Project's code at the head an agent wrote, run as the daemon's
      account with what that account can read. The threat model allows it; an account or a
      sandbox for the gate is the hardening.
      Open: the token may write to the whole repository, the main line too. That only the
      landing moves the main line is the forge's ruleset to hold; nothing here tests it. How
      the daemon's own push authenticates (the Slayer's account, says the manifest) is step
      11: the adapter's git has no credential helper and takes named variables only.
      Open: git drops a credential whose `password_expiry_utc` is past. A clock on an Arena
      that runs ahead of the daemon's by the life of a token would refuse every push.
      Open: the guard does not see an alias that runs a shell, a git called by its full path,
      or another program that commits; and it refuses commits only, not a reset or a checkout
      in the main checkout. In a session every other `git` call costs one more `git` (the
      alias lookup).
      Open: gate runs are not capped: every head offered runs the whole check at once. Run
      directories and the commits of checked merges are never cleared away.
      Open: CI has not run any of this. On Linux `/bin/sh` is another shell and git another
      build; the scripts passed under `dash` here and the tests need git 2.38.
      Open: under load on this Mac the tests with git take a minute and more, and a test
      waits at most 60 seconds for a gate run.
      Manifest change needed: the Forge row names one contract. The code has it as `Forge`,
      `Worktrees` and `ForgeTokens`. `CI status for a head` is in the row and in no facade.
      **Rework 2026-12-23** (after the Slayer's decisions of that day: the shims on maykr
      1.0's shim core and asking the daemon, hints with every answer, worktrees with
      worktrunk, the real mint).
      Shims. Reused from vega 1.0 (the map's section 1): `crates/vega-shim/src/lib.rs` is
      copied as `shims/src/core.rs` with its tests (find the real tool past every shim
      directory, same file and shim binary; the marker per tool with the process id; exit 126
      on a loop, 127 without an original; exec unchanged), `shims/activate.sh` as
      `shims/src/activate.sh`, and the recursion tests of `shims/git` and `shims/bd` (two
      shims on PATH, a wrapper loop, a hard link, no real tool). The global options of git
      that take a value are from `plugins/gate/src/push.rs`. Not copied: `session_id`,
      `pane_key`, `is_pane`, the once-a-session hint files and the call counter (they know the
      old multiplexer and a state directory 2.0 does not have), the override variable for the
      real tool, the legacy marker value, `shims/gh`, `shims/bd` (it routes 1.0 commands) and
      the `wt-guard` hook. The shell scripts of step 10 are gone: one binary, `maykr-shim`,
      linked under the name of each tool.
      Decided: the markers are `MAYKR_<TOOL>_SHIM_ACTIVE` and `MAYKR_SHIM_HOPS`, and the
      signature in the binary is 2.0's own. A 1.0 shim on the same PATH is an ordinary tool
      to a 2.0 shim and the other way round; the hop limit ends a loop of the two.
      Decided: the `git` shim asks the daemon at `commit` and `push` and at nothing else, an
      alias for one of them too, in the clone of `MAYKR_WORKTREE` only. A commit is where work
      comes into being, a push is where it leaves the Arena. Everything that reads, and
      everything that moves work that is already there (rebase, merge, stash, checkout,
      reset), is not asked: each question is a round trip to the daemon, and a Session that
      may not work is stopped by its harness, not by git. The shim runs
      `"$MAYKR_BIN" may-work --json` (the `maykr` of the Session by its whole path, never one
      from PATH) and waits 10 seconds. `allowed: false` refuses with the daemon's reason and
      the command to use (`maykr brief`, `maykr steering explain <bead>`, `maykr show <bead>`)
      on stderr, exit 126, nothing on stdout. A token the daemon does not know refuses too.
      A daemon that cannot be reached, an answer nobody can read, and a panic of the shim
      itself let the call through with one line on stderr. The guard of the main checkout is
      as it was. Everything else is `exec`ed unchanged.
      Decided: no `gh` shim. 1.0 denies a watch loop and names its replacement; 2.0 has no
      command to name in its place, and a Session has no credential for the hosted forge
      besides the one-repository token.
      Decided (please confirm): `wt-guard` (the post-checkout hook of 1.0) is not copied.
      Nothing of maykr is written into a repository; a worktree made without the adapter has
      no ready mark and is set up when the adapter is asked for it.
      Hints. Decided: an answer of the API is `Answer`: the response as it was, and beside it
      `hints` (left out when empty, so an answer without hints is the line it always was).
      `Api::answer` is `handle` plus the hints, found after the request in the same call, for
      a caller that is a live Session and for nobody else. At most two, in this order: no
      brief yet or the work is stopped (the reason of `may-work`), the claim runs out (a
      quarter of the Project's lease or less is left), mail waits. A hint that repeats what
      the response itself says is left out. `Transport::ask` carries them; it is a provided
      method, so a transport that knows only `call` still works and carries none, and the
      transport contract has a case that fails for a transport that drops them. The CLI
      writes each hint as one line `hint: ...` after everything else on stderr, cut to one
      line and 120 characters of the daemon's words. stdout and the exit code are untouched.
      Decided (please confirm): the hints are written with `--json` too, on stderr only.
      stdout stays one JSON document. A caller that reads stderr as an error text sees them.
      Worktrees. Reused from vega 1.0 (the map's section 6): the design of
      `plugins/mux/src/worktree.rs` and `worktree/hooks.rs` (`wt switch` with `--no-hooks
      --no-cd --format=json`, then each phase with `wt hook <phase>` under a time limit,
      "needs approval" as an answer of its own, removal only through `wt remove
      --foreground`). The code is not reused: it is bound to the old multiplexer's `Failure`
      and builder, and it leaves the approval to a person at a terminal.
      Done as `crates/adapters/worktree-wt` (`WtWorktrees`), which passes the Worktrees
      contract three times with the real `wt` (a clone the adapter made, a clone with a main
      checkout, a Project with approved hooks). It wraps `GitForge`: the branch and the
      directory of a seat, sync, publish and the check for work that is not published are the
      plain git adapter's; only making and removing a worktree go through `wt`. Landing stays
      with `Forge`; `wt merge` is not used.
      Decided: the hooks are run from inside the new worktree (`wt hook pre-start`, then
      `wt hook post-start --foreground`), because worktrunk reads a Project's hooks from the
      worktree a command runs in and the clone of an Arena is bare. A worktree whose hooks ran
      is marked in its own git directory and not set up again; one without the mark is set
      up when it is asked for again. A hook that fails or takes longer than its limit (90
      seconds unless configured, as in 1.0) is `Unavailable`, and is run again next time.
      Decided (please confirm): who approves a Project's hooks. worktrunk runs no command of
      a Project that was not approved, keeps approvals by Project and by the text of the
      command, and asks at a terminal; without one it stops with exit code 3. The adapter
      never asks and never passes `--yes` to a command that runs hooks. It is given a list
      of command texts the Slayer approved (`Config::approved`, from the daemon's
      configuration). In a new worktree it asks worktrunk which commands of the Project wait
      for approval (`wt config approvals list --format=json`; hooks of every phase and
      aliases). Only when every one of them is in the Slayer's list does it record them
      (`wt config approvals add --yes`), in a settings directory of its own
      (`XDG_CONFIG_HOME` of every `wt` it runs), whose `worktrunk/approvals.toml` is the
      record. Otherwise nothing is recorded and nothing runs: `worktree` answers `Refused`
      and names the commands. A command that changed is a command that waits again. At a
      removal nothing is ever recorded: `remove` is `Refused` when a hook of the removal is
      not approved as the worktree has it, `discard` then removes without hooks. vega 1.0
      never recorded an approval itself; this is the one place where 2.0 does, on the
      Slayer's written list. The Slayer can also approve by hand, with `wt config approvals
      add` and that settings directory, and leave the list empty.
      Decided (please confirm): `pre-switch` and `post-switch` hooks are not run: no shell
      changes its directory. The check of 1.0 that the worktree's `mise` configuration is
      trusted is not copied; a Project that needs it says so in a hook.
      Decided: `wt` is a managed tool of step 10b that is checked and not installed
      (`WtTool`, a `PlacedTool`): found where a package manager or `cargo` puts it, its
      version read from `wt --version`, and checked by the help of every command the adapter
      runs naming every flag it passes. Installing is a person's: `brew install worktrunk`
      (macOS and Linux), `pacman -S worktrunk` (Arch), `cargo install worktrunk` (any host
      with Rust), `conda install -c conda-forge worktrunk`, `winget install
      max-sixty.worktrunk` (Windows), as its documentation says.
      Decided: the tests against the real `wt` are switched by `MAYKR_TEST_WT` (the path of
      the tool, or `skip`; CI sets `skip`). They run in throwaway repositories with an
      emptied environment and a settings directory of their own.
      Mint. Reused from vega 1.0 (the map's section 4): `plugins/secrets/src/git_credential.rs`
      is copied into `crates/adapters/forge-token-github`: the JWT (RS256, signed in memory,
      made a minute ago, at its end in nine), the call (`POST
      /app/installations/<id>/access_tokens` with one repository and `contents: write`, 15
      seconds, no redirect, no proxy, at most 128 KiB), `valid_token`, `check_expiry` with
      its bounds, the fixed reasons that repeat nothing, and the tests (the request and the
      JWT as the forge sees them, every bad answer, a key that is no key, the expiry bounds,
      the request over a listener on this host). Not copied: the git helper protocol and the
      ssh forced command (2.0's API and its helper do that), the callers of the policy (a
      Session is its Project here), the App ids in the code (they are configuration), and the
      secret store (the key is a file).
      Done: `GithubAppTokens` passes the ForgeTokens contract on a forge in memory that
      checks the JWT against the App's public key, as the real one does. The allowlist maps a
      Project to its repository, the App id, the installation id and the path of the key
      file (`Allowlist::from_toml`, one table a Project). The keys of the tests are made
      when the tests run and lie in a temporary directory; none is in the repository.
      Decided: the answer of the forge is checked beyond 1.0: when it says what the token is
      for (`repository_selection`, `repositories`, `permissions`), that must be the one
      repository and no more than writing contents, or no token is handed out.
      Decided: the end of a token is the forge's, and never later than an hour after the
      daemon's own time, so a forge clock that is ahead breaks no promise of the facade.
      Decided: a key file that its group or others can read is refused, as ssh does it. The
      key is read for one mint and kept nowhere; the mint asks no clock.
      Decided: the versions are 1.0's (`jsonwebtoken` 9, `ureq` 2), though newer ones exist:
      the copy stays the copy.
      Decided: mutation-tested by hand, each put in, the tests run, taken out. Caught: the
      `git` shim letting a commit through without a claim (3 tests, one of them through the
      `maykr` binary), the shim refusing when the daemon cannot be asked (2), a hint line on
      stdout (24), the mint not naming the one repository (5, by the mint's own look at the
      answer; with that look taken out too, 3, the contract's case of the scope among them),
      the worktree adapter recording commands the Slayer did not approve (2).
      Open (step 11): a first real use of the mint needs the id of the GitHub App, the id of
      its installation on the owner of the repository, and its private key as a file on the
      daemon's host that only the daemon's account can read. The App needs the permission
      to write contents and must be installed for the repository. Nothing here has talked to
      the real forge: that the answer names `repositories` and `permissions` as the fake
      does is from its documentation, to be looked at with the first real token.
      Open (step 11): no daemon calls `Api::answer` yet; the serve loop must, or no hint is
      ever sent. Nothing builds a `WtWorktrees` or a `GithubAppTokens` from the daemon's
      configuration: where the Slayer's list of approved commands, the settings directory
      and the mint's file lie is not decided. `forge.toml` names a Project's repository and
      the mint's file names it again; they must say the same.
      Open (step 11): who sources `activate.sh` and sets `MAYKR_SHIMS` and `MAYKR_BIN` is
      the harness configuration's. The hooks of a Project run with the adapter's emptied
      environment (the git of the adapter and `/usr/bin:/bin` on PATH); what a real
      Project's hooks need on PATH must be given to the adapter.
      Open: the hints cost reads of the work store with every call of a Session (the bead,
      the claim, the inbox). Not measured against the real store.
      Open: the shim drops what `maykr may-work` writes to stderr, so a hint does not reach a
      Session through `git`. A push of a Session to the main line is not refused by the
      shim; the forge's ruleset is the wall.
      Open: `cargo test -p maykr-cli` alone does not build `maykr-shim`; two tests of the
      binary need the whole workspace built, as the check does it.
      Open: the Worktrees facade has no verb that lists worktrees, so the adapter has none.
      worktrunk writes `worktrunk.*` keys into the configuration of the clone and a `wt`
      directory into its git directory. Hooks block the call that asks for the worktree;
      a hook that is given up on is not killed with `wt`, and what it started runs on. That
      a command slipped in between the look at the hooks and their recording is refused in
      the code and has no test. A worktree on another Arena needs the adapter there.
      Open: the test of the local gate for a run that is cut off
      (`a_run_that_was_cut_off_is_unknown_and_starting_it_runs_it_again`) failed once in a
      whole check under load (the run still counted as running after 5 seconds) and passed
      in every run after it. Not looked into further.
      Open: the lock file grew by 110 packages for the mint (the signature, TLS, and the key
      of the tests). It was resolved without a network from this machine's cache.
      Manifest change needed: the answer of the API carries hints beside the response, and
      the CLI writes them to stderr. The Forge row: `Worktrees` has two adapters (plain git,
      worktrunk), and the mint of `ForgeTokens` is real. worktrunk is a managed tool that
      is checked, not installed.
- [x] 10b. **Tools.** One facade for every tool an adapter drives (work store tool, mux tool,
      harness): which version is there, install or upgrade, check with the adapter's contract
      tests. On macOS and Linux, in the daemon's home or the Arena user's home, never through a
      package manager. Where the daemon cannot install (an app bundle), it checks and reports.
      A work store upgrade is preceded by a backup. No upgrade while a Session runs.
      Exit: a fake tool with a failing contract is not taken into use; a real upgrade of the
      work store tool in a temp home keeps the old version and a restorable backup.
      Reused from vega 1.0 (`../vega/vega/src/generations.rs`, the map's section 7): the
      design. A version is staged in a directory of its own, checked, taken into use by one
      atomic move of a pointer, and the version before stays on disk to go back to. The code is
      not reused: there every step is a call of the standard library on the daemon's own host;
      here every step must be a command that an Arena can run (`ArenaExec`), local or remote
      alike. Not taken over: the journal for publications cut off half way (here a half-made
      version lies in a staging directory that the next install clears) and the pruning of old
      generations.
      Decided: three facades in the core, each with a fake. `Tool`: `installed`, `available`,
      `install`, `check`, `activate`, `rollback` (contract suite `tool_contract!`). `Backup`:
      `take` and `verify`, where verify means restored once into a throwaway place and
      compared. `ArenaExec`: run one command with an environment on an Arena and give its exit
      code and what it wrote; the real one over ssh is step 11.
      Decided: the rules live in one manager in the engine (`maykr_engine::Tools`), proven over
      the fakes. The order of an upgrade: what is in use, what could be had, do sessions run,
      install, check, copy the work and restore the copy once (only for the tool that holds the
      work, and only when a version is in use), do sessions run now, activate. A version that
      fails its check stays on disk and is never activated, and is refused again every time.
      Every outcome is a value the CLI shows: `up_to_date`, `upgraded`, `rolled_back`,
      `check_failed`, `sessions_running`, `sessions_unknown`, `needs_human`, `backup_failed`,
      `failed`.
      Decided (please confirm): while a session runs the manager refuses and names the
      sessions; it does not wait. A session on any Arena of any Project stands against every
      upgrade, also of a tool on another Arena, and an Arena that cannot be asked counts as
      busy. The Slayer runs the command again when the factory is quiet.
      Decided: on a host a tool lives in `<tools>/<name>/<version>/`, with two small files
      beside the versions: `active` and `before`. For the daemon's own host `<tools>` is
      `<state>/tools`. The steps (`maykr_daemon::tools`) are commands through `ArenaExec`:
      `uname` for the platform, `curl` to fetch (https only, or a file for the tests; plain
      http is refused), `sha256sum` or `shasum` to compare, `tar` to unpack one named member,
      `mv` to switch. The command a step runs is built from nothing but the home and a fixed
      `PATH`: no variable of the daemon's environment reaches a tool. Three kinds: an archive
      with a checksum file (`ArchiveTool`), an installer of the makers (`InstallerTool`: run
      it, then copy what it placed into the version directory), and a tool a person placed
      (`PlacedTool`: find, check, record; no install, no going back).
      Decided: the work store's tool is fetched as the release archive for the host's system
      and processor with the release's checksum file; an archive that is not listed, or whose
      sum differs, is not unpacked. The binary must say the version that was asked for. Its
      usage metrics are off on every call. Its check is the version plus six cases through the
      adapter's own store code on a throwaway store: create and open; create, change, label,
      link and comment; claim, renew, release and a stale claim; close, reopen and a fact; the
      journal read from a cursor and after a reopen; backup and restore. Not covered: a large
      or an old store, two processes on one store, a store written by an older version, timing.
      The check runs as local processes on the daemon's host, which is the only place this tool
      lives.
      Decided: the backup before a work store upgrade is a full copy of every Project's store
      into `<backups>/<number>/<project>/`, verified by restoring it into a throwaway directory
      and comparing beads and journal with the live store.
      Decided: the mux's tool on Linux is installed by its makers' script, fetched as a file
      and run with `--user --channel stable`, which puts it into `~/.local/bin` without root.
      On macOS there is only the app: `install` answers that a person must install or update
      the app, and `installed` and `check` find the binary inside the bundle and work. Its
      check is the version, and on the daemon's own host five cases against a server of its own
      that the candidate starts and that ends with the check: the server comes up; a session
      started twice is one session; it is listed and running; text is sent to it; it is stopped
      and gone. Not covered: on a remote Arena only the version is checked; sessions that
      outlive a restart of the server; the service the script sets up; what the screen shows.
      Decided: the harness is first installed by its makers' script (fetched as a file, run
      with `bash`), and after that by its own commands (`update`, or `install <version>`),
      through the launcher in `~/.local/bin`; what it placed is copied into the version
      directory. Every call of the daemon sets `DISABLE_AUTOUPDATER=1`, as every session does
      since step 9: it switches the background update off and leaves the manual one (from
      https://code.claude.com/docs/en/setup). Its check is the version, and that its help names
      the eight options the adapter starts a session with and the two commands the daemon
      updates it with. Not covered: a login, a call of a model, hooks firing, and the option
      `--append-system-prompt-file`, which the help does not list.
      Decided: the API has `tool_list` (everybody who is known), `tool_check` and
      `tool_upgrade` (the Slayer); the CLI has `maykr tool list`, `maykr tool check <name>
      [--arena]` and `maykr tool upgrade <name> [--arena]`. A check that does not pass and an
      upgrade after which the tool is not as it should be end with exit code 1, with the failed
      case or the reason in the output. A tool nobody manages is `no_tool`. The name of a tool
      is data the composition root gives; the core knows none.
      Decided (please confirm): `tool check` is for the Slayer only. It starts processes and,
      for the mux's tool, a server; an agent has `tool list`.
      Decided: the exit test has two halves. A fake tool whose check fails is not taken into
      use: `crates/maykr-engine/tests/tools.rs`
      (`a_version_whose_check_fails_is_not_taken_into_use`), and again through API and CLI. A
      real upgrade in a temp home keeps the old version and a restorable backup:
      `crates/adapters/bead-bd/tests/store/upgrade.rs`
      (`a_real_upgrade_keeps_the_version_before_and_a_backup_that_restores`), behind
      `MAYKR_TEST_BD`. There the real 1.4.2 is fetched from a mirror in a directory (`file://`),
      with a checksum file, installed, checked and used to write a store. The upgrade goes to a
      stand-in "1.4.3": a script around the same real binary that says the other version,
      because the adapter accepts only 1.4.2 and no second real version exists that it accepts.
      The stand-in passes the full check against real stores. After it: 1.4.3 in use, 1.4.2 on
      disk and able to go back to, one backup, restored with the old binary and equal to the
      work.
      Decided: the adapter's list of accepted versions decides which version may hold work, not
      the check. Tried by hand: the real 1.3.4, told to be accepted, passes all six cases.
      Published under the name of 1.4.2 it is refused at install, because the binary says
      1.3.4; under its own name it fails the first case, "works with no other version" (opt-in
      test, `MAYKR_TEST_BD_OLD`). `Tool::accepting` and `BdRelease::accepting` widen the list
      for tests only.
      Decided: the three rules were mutation-tested by hand in the manager. Activate despite a
      failing check: caught (four tests). Skip the backup before a work store upgrade: caught
      (four tests). Take the backup and never restore it: caught (three tests).
      Decided: no test asks the network and none installs anything on the machine: every
      download is a file in a temp directory, every home is a temp directory. Never exercised
      for real: the download of the work store tool's release and its checksum file from the
      forge (URL pattern and checksum handling are unit-tested only); the mux tool's install
      script (never fetched, never run; its flags are from its documentation); the search for
      the app in `/Applications` (a stand-in bundle in a temp directory); the harness's install
      script and its `update` and `install <version>` (stand-in scripts); any remote Arena. Run
      by hand on this machine, read only: the mux tool's five cases against the installed 1.0.1
      with a server of its own, and the harness's check against the installed binary in an
      empty home.
      Open: the facade is used by nothing but the manager and its verbs. No composition root
      registers the three tools, so `maykr tool list` on a real daemon shows none. Step 11.
      Open: versions pile up on disk; nothing prunes them. vega 1.0 kept three generations or
      seven days. (Backups piled up too, and were copied to no second host: closed in 10g.)
      Open: the mux tool's script takes no version and has no checksum; what "stable" gives is
      what is installed, and the daemon learns the version afterwards. On a host with systemd
      the script also installs and restarts the server's service; what that does to the
      daemon's own server is not known. Going back switches the daemon's pointer to its copy of
      the version before; what the script placed in `~/.local/bin`, and a server that runs from
      it, stay the newer one. On macOS the app updates itself; the daemon sees it only as a
      version that is not the one it took into use, and checks it anew.
      Open: the harness is offered as "the newest", on the makers' default channel; the daemon
      names no channel. The makers' installer checks its own download; the daemon checks
      nothing of it again. Whether `update` behaves when sessions were started from the copy in
      the version directory is not tried, nor whether the launcher and the copy can drift
      apart.
      Open: on a remote Arena the tools need `curl`, `tar`, `sh` and a sha256 program on the
      host; the daemon installs none of them. worktrunk, which the manifest names as one more
      managed tool, has no adapter yet (step 10).
      Open: the manager can go back to the version before (`Tools::rollback`); no verb and no
      command asks for it yet.
      Open: the real upgrade test and the check of a real store make the work store's tests the
      longest of the check (about three minutes of five).
      Manifest change needed: none for the contract. Two sentences could be sharper. "No tool
      upgrades itself while a Session runs" holds for the harness (switched off per call) and
      for what the daemon installs; the mux's app on macOS updates itself and is only detected.
      "Does it pass the contract tests" is, for a real tool, a small check built into the
      adapter (named above per tool), not the adapter's whole contract suite, which needs a
      test harness the daemon does not carry.
- [x] 10c. **The daemon program and the rehearsal.** The process around the engine: `maykrd`,
      its configuration, `maykrd check`, and a dress rehearsal with the real tools and a
      stand-in for the model. Nothing is installed: step 11 does that.
      Exit: scenario 1 with three tasks and scenario 10 on one host run through a real `maykrd`
      and the real `maykr`, with `maykrd` killed once on the way and nothing landed twice.
      Built, generic over the facades (`maykr-daemon`, tested against the fakes): `Daemon` gives
      one Project its beat per turn (`Api::beat_project`: pump, tick, sweep) and answers every
      request through `Api::answer`, so the hints reach the sessions; a Project a request
      wrote to has its beat next. `serve` is the process loop, `process` the lock and the
      signals. `FileLedger` and `FileTokens` keep the ledger and the tokens in one file each,
      written whole (new file beside, fsync, rename, fsync of the directory; mode 0600), so a
      daemon that is killed finds both again; a file that cannot be read or is of a newer
      format is unavailable, never empty. `SshProof` checks the Slayer's signature with
      `ssh-keygen -Y verify` against `<config>/slayer/allowed_signers`. `Launching::placing`
      gives every session its own place (directory, user, variables, the way to the daemon).
      Built, the composition root (`crates/adapters/maykrd`, the one crate that names every
      tool, which is why it lies with the adapters and the backend-name check needs no
      exception): `compose` makes the real adapters from the configuration, `rest` holds what
      a Project has besides its work (file ledger, launcher and mux, local gate and git forge
      on the daemon's own clone in the state tree), `seats` gives a session the worktree of
      its seat in its Arena's clone and its shims, `run` is the process, `check` and `init`
      the two commands beside it. `main` only reads the arguments.
      Decided (please confirm): the process model is one core thread and threads that only
      carry lines. The core owns every store, ledger, mux, gate, forge and the token store,
      and does one job at a time: one request, or the beat of one Project. Each client has a
      thread that reads its line, hands it to the core and writes the answer back (at most 64
      clients; a silent one holds up nobody). Requests that wait go before the next beat (64 at
      most between two beats, so the clock always ticks). So at most one call of a work store's
      tool runs in the whole daemon at any moment, by construction: the stores are not `Send`
      and nothing but the core holds one. What a slow store costs another Project: a request
      waits for the one job in hand and for the requests that came before it, and never for a
      second beat. One call of the store tool is cut off by its adapter after 60 s, the mux
      after 9 s, git after 120 s, a worktree hook after 90 s; a beat is several such calls,
      so the bound is a beat of the slowest Project, not a number of seconds. Why not a lane
      per Project: the verbs that span Projects (the Slayer's Inbox and home, the list of
      Projects, the tools) and the one token store would need a router of their own, and the
      rehearsal says the store is not the bottleneck at this size (numbers below). The lanes
      are the way up when one Project's beat gets long: `Daemon` already beats one Project at
      a time.
      Decided: the daemon polls. `Mux::follow` stays unused: a beat every `rhythm` seconds
      (default 2, 1 in the rehearsal) and at once after a write is enough for the scenarios,
      and a hint from the mux would save at most one rhythm.
      Decided: one daemon over one home. The lock is `<state>/maykrd.lock`, taken with the
      standard library before anything of the home is touched; the system frees it when the
      process ends, however it ends, so a kill leaves nothing to clear. The file holds the
      process id for a person to read; the lock decides, never the number. With the lock held
      a socket that lies there is nobody's and is replaced.
      Decided: `SIGTERM`, `SIGINT` and `SIGHUP` set a flag; the core finishes the job in hand,
      removes the socket and exits 0. No signal reads the configuration anew: the
      configuration is read when the daemon starts and when a Project is added, and a change
      takes effect with the next start. `maykrd check` is what to run before that.
      Decided (please confirm): the configuration, all in the config tree, none of it a
      secret. `daemon.toml`: `listen`, `rhythm`, `log_calls`, `namespace` (first part of
      session and branch names; default the adapters' own), `[author]` (who the
      daemon's merge commits are by). `arenas.toml`, per Arena: `home` (the user the sessions
      run as), `work` (clones and worktrees: `<work>/<project>/clone` and `/worktrees`), `mux`
      (`own`, `socket:<path>`, `ssh:[<user>@]<host>`), `daemon` (how a session there reaches
      the daemon; default the socket). `tools.toml`: the absolute path of every program
      (`store`, `mux`, `git`, `maykr`, `shim`, `proof`), `path` (a session's PATH behind its
      shims), `[harness] <name> = <program>`, `[worktrees] program, hook_patience`.
      `projects/<p>/worktrees.toml`: `approved`, the hook commands the Slayer approved.
      `forge-tokens.toml`: the mint's allowlist with the App id, the installation id and the
      path of the key file (the adapter's format; without the file no session gets a token).
      `slayer/allowed_signers`: one line, `slayer <public ssh key>`.
      Decided: `maykrd check` reads all of it and prints one line per finding with what to do
      (`checks[N]{status,name,message,fix}` and a summary; exit 1 when something is missing or
      wrong). It opens nothing for writing, makes no directory, runs no program, listens
      nowhere, and asks a key file only for its kind and mode. It says when `forge.toml` and
      the mint's file name different repositories.
      Decided (please confirm): the daemon never writes into the config tree. `maykrd init
      [--project <p>]` is the one command that does, run by the Slayer: it writes the shipped
      harness profile to `<config>/harness/<name>.toml`, and the shipped role files of a
      Project, each only where no file is. So `maykr project add <p>` needs the Project's
      configuration first; without it the store is made and the answer says what is missing.
      Decided (please confirm): the managed tools are registered for every Arena on the
      daemon's own host (the work store tool once). The daemon runs the programs `tools.toml`
      names; an upgrade made through the tools facade is used once `tools.toml` names the
      managed copy. An Arena behind ssh gets none: nothing runs a command there yet.
      Changed outside the daemon crate: `Api::sweep` now also stops a session that still runs
      although the ledger no longer knows its summon, and kills its token. Found by the crash
      harness: a daemon killed between the report and the end of the session left the program
      running with a live token for good. No facade of `maykr-core` was changed; the ledger
      file mirrors the core's types instead of deriving on them.
      Reused from vega 1.0: the lock (`../vega/plugins/post/src/service.rs`: `File::try_lock`
      on a file in the state directory, the process id written into it, freed by the system);
      the shape of the doctor's answer (`../vega/plugins/lanista/src/main.rs`) for `maykrd
      check`; "the daemon needs starting, not supervising": no
      restart loop, no child supervisor, state in files; the atomic write (new file, fsync,
      rename). Not reused: the socket probe with the inode check (the lock makes the socket
      safe to replace); 1.0 catches no signal, here a signal ends the job in hand first; 1.0
      has no measure of a store call, the rehearsal measures from outside with a wrapper.
      The rehearsal (`sh scripts/rehearsal.sh`, or `MAYKR_REHEARSAL=1` with `MAYKR_TEST_BD`;
      skipped with a line otherwise; `MAYKR_TEST_REX=skip` leaves it out): a real `maykrd`, the
      real `maykr` and `maykr-shim`, the real work store tool behind a wrapper that notes every
      call, a private mux server per Arena started as the mux adapter's tests start theirs,
      real git against a local bare repository, the local gate, and a stand-in program in
      place of the harness's (`examples/standin.rs`), started through the real launcher and
      mux. The stand-in plays pm, uac and sentinel with the real `maykr` and `git` of its PATH:
      brief, ask, create, assign, comment, commit and push through the shim, post, land,
      report; it reports its status to its terminal (OSC 7501) and follows the pointers the
      daemon types to it. The Slayer's steps are `maykr` calls with a login made by a key
      generated in the temp home. Scenario 1: idea, question, answer, plan (three tasks, one
      waits for another), go, `kill -9` of `maykrd` when the first Sentinel has started, start
      again, the Mission closes; each task's commit is on the main line once and the journal
      has one landing per task. A second Project without configuration is refused, reported
      at every start, and stops nothing. Scenario 10: uac in one Arena, the Sentinel in a
      second one with its own mux server, clone and worktrees, reaching the daemon over TCP;
      question and answer by post, the answer typed as a pointer through the second server;
      gate and landing on the daemon's clone. At the end `SIGTERM`: exit 0, socket gone, every
      process gone by pid; no token and no line of the Slayer's key in any output.
      Scenario 10 does not prove: ssh (the mux reaching a server on another host, and its
      latency), the tailnet (TCP is the loopback), a second file system (the session's
      settings file, the trust entry, the shims and the worktree are all written by the
      daemon on its own disk: an Arena on another host gets none of them yet), a second
      user account, clocks of two hosts, and step 9 of the scenario (cleanup of the worktree
      and the session on the other host: nothing calls `Worktrees::remove`).
      The numbers, for the Slayer's question whether the store is the new bottleneck (this
      host, debug build, rhythm 1 s, one run; three runs lay within a third of each other):
      Scenario 1: 54 s; 194 store-tool calls, median 121 ms, worst 3162 ms (the making of the
      store; 511 ms without it); never two store-tool processes at once; 122 API calls, the
      longest waited 1720 ms; the longest beat that did something 1251 ms.
      Scenario 10: 30 s; 75 store-tool calls, median 150 ms, worst 4239 ms (the making of the
      store; 548 ms without it); never two at once; 61 API calls, the longest waited 1842 ms;
      the longest beat that did something 1186 ms.
      What they say: the store tool is where the time of every job goes (a beat that does
      something is five to ten calls of 120 to 150 ms, about a second; `report` and `land`
      take 0.5 to 1.5 s), and it is no bottleneck at this size: nothing queued behind it for
      longer than one beat and a request. They do not say what a store with thousands of
      beads costs per call, nor what several Projects with work at the same moment do to the
      wait: with n busy Projects a request still waits for one beat, a Project for n.
      Mutations by hand (each made, the test seen red, taken back):
      Nothing landed twice after a kill. The ledger's save writes nothing: red in
      `a_daemon_killed_after_any_one_side_effect_loses_nothing_and_does_nothing_twice` and
      four more of `tests/daemon.rs`, and in the rehearsal. The token store writes nothing:
      red in the same and in `tests/tokens.rs`. The sweep does not stop a session whose
      summon is finished: red in
      `a_session_whose_summon_the_ledger_has_finished_is_stopped_at_the_next_beat` (API) and
      in the crash test of the daemon. The sweep stops sessions while the ledger cannot be
      read: red in `a_session_is_not_stopped_while_the_ledger_cannot_be_read`. The new file
      is copied over the old one instead of moved: survived at first;
      `a_save_moves_the_new_file_into_place_and_leaves_none_beside_it` was added and is red
      with it. The rehearsal's own count "on the main line once" was never seen red:
      no mutation was found that lands twice without failing earlier.
      No secret in any output. `maykrd check` shows the text of the key file: red in
      `the_check_writes_nothing_makes_nothing_and_shows_no_key`. The daemon writes every
      request line (with its token) to its log: red only in the rehearsal ("a secret is in
      .../maykrd.log"); no test of the plain check sees the log of a running daemon. The
      files are written with mode 0644: red in `the_file_is_for_the_daemon_alone`.
      One store call at a time. Two beats in a row before the requests that wait: red in
      `a_request_waits_for_one_slow_beat_at_most_however_many_projects_are_slow`. No cap on
      the requests between two beats: red in
      `clients_that_never_stop_asking_do_not_keep_the_clock_from_ticking`. Clients read on
      the acceptor's thread: red in
      `a_client_that_says_nothing_holds_up_nobody`. The lock not taken: red in
      `a_second_daemon_over_the_same_home_is_refused_and_told_who_runs`. The measure of the
      rehearsal counts spans that only touch, or never more than one: red in
      `spans_that_lie_over_one_another_are_counted_and_spans_that_touch_are_not`. A Project
      is not marked as beaten, or stays marked as written to: red in all of
      `tests/daemon.rs`. `no_two_jobs_are_ever_under_way_at_once` was never seen red: the
      daemon is owned by one thread and the stores cannot be sent to another, so no change
      of a line makes two jobs overlap.
      Found on the way, mended in 10e: a Sentinel woken once more by late mail that reports
      a plain `done` closes its bead under the head that waits for the gate or the landing
      (the engine closes on "done" without a head); the head never lands and `maykr land` is
      refused as closed. The first rehearsal ran into it. The stand-in now reports its head
      again; a model may not.
      Open: no status hook is in the shipped harness profile, so a real session is typed to
      only through its empty input box; the stand-in reports its status itself.
      Open then, mended in 10e: a session's report was answered after its program was stopped,
      so the program never saw the answer of its own report.
      Open: nothing removes a session directory when a bead is closed, or a daemon clone when a
      Project is dropped (the worktrees: 10e; the rest: closed in 10j). `tools.toml` and the managed tools are two sources
      for one path. (Tokens in the clear in their file, and dead ones kept for good: closed in 10g.)
      (The CLI gave up after 30 s while one store call may take 60 s: closed in 10g.)
      Open: an Arena on another host: worktrees, session files, trust and tools (see above).
      Built in 10d, and the tools in 10j.
      Open: the worktree tool was not rehearsed here (no binary given); the adapter's own
      tests are what covers it. The mint was not rehearsed (a local remote asks for no token).
      Manifest change needed: none.
- [x] 10d. **Arenas on another host.** What a session needs is made on its Arena, by commands.
      Built: `ArenaFiles` (`maykr-daemon`): private directory, file, link, removal and a look
      for programs, each a command through `ArenaExec`. A text goes in on standard input, its
      bytes are counted there, and it is moved into place in one step with mode 0600.
      `Placing::ground` tells the launcher that an Arena has files of its own; then the
      session's files, its shims, the trust entry, the clone and the worktree are made there.
      `Git::on` runs git, and with it the forge's and the worktree tool's work, on an Arena.
      `ArenaHarness` reads and writes the trust entry there under the harness's own lock, and
      writes nothing when the file changed since it was read. When the mux forgets an ended
      session, its directory is removed there, and the worktree when no other session of the
      seat is listed. A worktree with work that is nowhere else stays.
      `exec-ssh`: `ArenaExec` over ssh. Batch mode, a known host key or no connection, 10 s to
      connect, 120 s a call. The whole call goes over standard input; the command line of ssh
      is the same for every call but for one number. Marks around the output tell the exit code
      of the command from a failure of ssh; a call that arrived in part is not run.
      Configuration: `reach` in `arenas.toml` (without it: as the mux is reached), `ssh` and
      `[arena.<name>]` in `tools.toml` with the programs by their paths there.
      `maykrd check` asks every such Arena, by commands that only look: the account and its
      home, the work directory, each program, the version of git, the path entries, the state
      file and a sign of a login of the harness, and whether git there reads each Project's
      remote. One line each with what to do; an Arena that is away gets one line.
      No facade in `maykr-core` was changed. For an Arena on the daemon's host no command is
      run and nothing changes, but that a clone whose sync failed is opened anew.
      Proven by: a contract suite for `ArenaExec` (new; none existed), run on the local way,
      on the ssh adapter with a stand-in for `ssh`, and on `FarArena`, a double with a file
      system of its own: the daemon knows the Arena by paths that are not there on this host,
      and a command that names a path of the daemon's host fails the test. The worktrees
      contract runs on it with plain git and with the worktree tool.
      Scenario 10 of the rehearsal declares triton as another host, reached through a stand-in
      for `ssh` with another home and programs of its own. 33 commands went there, for one
      `maykrd check` and one launch with a new clone.
      Not proven: the wire (no ssh was run), a second user, a second system and its clock, the
      tailnet, the mux's own way to another host. In the rehearsal the far paths are real
      paths of this host, since the mux starts programs in them: a daemon that wrote them
      directly is caught by the tests with `FarArena`, not by the rehearsal.
      The real test: `MAYKR_TEST_SSH=<user>@<host> cargo test -p maykr-exec-ssh --test real`.
      From vega 1.0: the ssh options of `plugins/secrets/src/git_credential.rs` and the request
      over standard input; `GIT_SSH_COMMAND` with batch mode from `maykr mux spawn`; the lock and
      the reading back of `docs/design/launch-trust.md`. Not reused: `maykr-mux prepare` on the
      target host, which needs maykr installed there in a matching version.
      Mutations by hand (each made, the test seen red, taken back):
      Nothing on the daemon's disk. Files written here, the ground dropped, shims made here,
      trust written here, git run here, the daemon's own programs used: red in
      `everything_of_a_session_is_made_on_its_arena_and_removed_there` (maykrd) or
      `everything_of_a_session_on_another_arena_is_made_there_and_nothing_here` (daemon). A
      directory looked for here: `a_directory_in_the_way_there_is_seen_there`.
      The token. A text as an argument:
      `a_file_is_written_there_whole_for_its_owner_alone_and_its_text_is_no_argument`. The token
      as an argument: the two of "everything" above. The call on the command line of ssh, or
      repeated in an error: `nothing_of_a_call_stands_on_the_command_line_of_ssh`. A variable
      set by `env`: survived at first;
      `a_variable_is_set_by_the_shell_and_handed_to_no_program` was added and is red with it.
      Owner-only. Files 0644 or directories 0755: the test of the file above. The state file
      0644: `a_directory_there_is_trusted_there_and_the_rest_of_the_state_stays`.
      Whole or not at all. Bytes not counted: `half_a_text_never_takes_the_place_of_a_file`.
      Half a call run: `half_a_call_is_never_run`. No end mark taken as success:
      `a_connection_that_ends_before_the_command_is_no_answer`. The state file replaced though
      it changed: `what_the_program_writes_in_between_is_never_lost`.
      Removal. Nothing removed: `a_session_that_is_forgotten_leaves_nothing_there`. Work
      discarded: `work_that_is_nowhere_else_is_never_removed`.
      Mended on the way: a hook that took longer than its limit ran on after `wt` was killed,
      in the worktree the next try works in. `run_bounded` now ends the whole process group:
      `a_command_that_is_given_up_on_leaves_nothing_running`. The test
      `hooks_that_take_longer_than_their_limit_are_given_up_on` was red now and then, since its
      clock also measured the twelve programs that run before the hook (6.5 to 9.3 s under
      load, of which the hook 0.3 to 0.4 s). It now looks at what the hook left and at no clock.
      Decided (please confirm): an Arena on another host inherits no path of the daemon's host;
      without `[arena.<name>]` and without `daemon` no Project with a role there opens.
      Decided (please confirm): an Arena that is away stops its own sessions only; the Project
      opens, and the clone there is opened by the first launch.
      Decided (please confirm): the daemon keeps `<work>/.maykr` and
      `<work>/<project>/{clone,worktrees,sessions}` on the Arena.
      Decided (please confirm): the files go when the mux forgets the session, which is when
      more than eight ended ones are kept. On the daemon's own host they stay, as before.
      Decided (please confirm): no sign of a harness login is a note and not a fault, since the
      login may be kept where the check does not look.
      Open: the tools of an Arena on another host are placed by hand; `compose::tools` registers
      only those of the daemon's host.
      Open: git there reads the remote with what the account has: a public remote or a key of
      its own. The daemon's git has no credential helper, there or here.
      Open: every command is a connection of its own, and the daemon does one thing at a time:
      a slow Arena slows every Project. Not measured. One shared connection would help.
      Open: a command that is given up on may run on there. The same holds for `LocalExec`,
      which kills the program and not what it started.
      Open: the harness's whole profile is not compared with a user on another host.
      Open: a role's evidence and the gate's logs are paths of the daemon's host.
      The gate on the Sentinel's Arena, not built. Today the gate runs what an agent wrote as
      the daemon's account, which can read the token store and the mint's keys. It would take:
      a second account there, since a gate under the Sentinel's own account could be forged by
      the Sentinel; a clone of that account, with head and base fetched; the runner of
      `LocalGate` (process group, time limit, run directory) started detached through
      `ArenaExec` as a script or a small program there; the verdict and the bounded evidence
      read back through `ArenaExec`; "not reached" as "not known yet" and never as a pass or a
      fail; time limits measured by the clock there; the cap on runs counted per Arena; and
      which Arena checks a Project, in `gate.toml`. The landing stays with the daemon. A
      second account on the daemon's own host closes most of the hole for less work.
      Manifest change needed: none.
- [x] 10e. **Findings of the rehearsal.** What the rehearsal of step 10c showed to be wrong in
      the engine and the API, each found again by a test first and then mended.
      **1. A bead was closed before its work had landed.** The ledger now holds the head each
      bead was last reported done with (`LedgerState::offered`), written in the save that takes
      the report. As long as a bead is there, no report closes it: neither a plain `done` of its
      owner nor one of the coordinating role. It leaves when that head landed, when the owner
      reports `gave_up`, or when somebody closed the bead. A head reported over a close that
      still waits takes the close back. An older head does not land once a newer one was
      reported, and one that was already landing does not close the bead under the newer one.
      A red verdict or a conflict ends nothing: a plain `done` after it leaves the bead open.
      Reused from vega 1.0: the rule itself (`../vega/docs/design/orchestration.md`: a report
      neither closes the bead nor lands; the close follows the landing). Not reused: there the
      coordinating role closes by hand with a receipt; here the daemon does it from the ledger.
      The stand-in no longer reports its head again: the coordinating role thanks a Sentinel
      by post, which wakes it once more, and it reports a plain `done`. The rehearsal asserts
      that this happened.
      Decided (please confirm): giving up withdraws the head, not the evidence. A gate run in
      hand goes on, and the coordinating role may still have a green head landed.
      Open: the session that reports a plain `done` is not told that its bead stays open for a
      head. When nobody goes on, the lease runs out and the rules say who is told.
      **2. The program of a session was stopped before it saw the answer to its report.** The
      report is taken, recorded and answered, and the token dies, as before; the program is
      stopped by a later beat. The save that takes the report notes the seat with the time
      (`LedgerState::ending`). The first beat 5 s after that (`REPORT_GRACE`) stops the program,
      and the note goes when the mux says for certain that no session runs for the seat. Until
      then the seat is neither pointed to a summon nor given a second session
      (`Pending::Ending`): what comes for it starts a session in the beat that stops the old
      one, or in the next. A time is needed because the beat after a write comes at once, before
      the program can have read its answer. So a program outlives its report by at most 5 s and
      one beat, plus the time its Arena cannot be asked; it can do nothing in it, its token is
      dead. No report is lost: a kill after every side effect of a flow in which the program
      does not end by itself leaves the report on the bead once, one stop, and one new session.
      A daemon killed between the report and its answer cannot answer it; the caller that asks
      again is told that its session is over.
      Reused from vega 1.0: the order (the pane is closed after the report was taken, never by
      it). Not reused: closing by hand after the landing; here the program holds a place under
      the cap.
      Decided (please confirm): 5 s. A seat with more to do waits that long for its next session.
      **3. Nothing ever removed a worktree.** The ledger notes the seat of a bead in the save
      that counts the start of its session (`LedgerState::worktrees`), before there is a
      worktree. As long as the seat has a session, a summon to come or an open bead of its own,
      the worktree stays, whatever was reported: a seat that gave up still owns its bead and may
      be woken. When that ends, the time it is kept for a look begins, by the last word on the
      work: landed, 1 day (the work is on the main line; what is left is what git ignores, build
      output and logs); claimed and not landed (given up, closed by the Slayer, handed to
      another seat), 7 days (the one a person wants to see, with a weekend in between); never
      claimed, 1 hour (nobody worked in it). A seat that is woken again starts over. Then
      `Engine::clear_worktree`, called by the beat for one worktree at a time, looks once more
      whether anybody needs it, syncs the clone and calls `Worktrees::remove`, never `discard`.
      Work the remote does not have is never lost: such a worktree stays, the Slayer gets one
      notice, and it is tried again once a day. An Arena or a clone that does not answer is
      asked again.
      Crash-safe: the note goes only after the removal answered. In the clone a removal is noted
      before the first file goes (`<git dir>/maykr-removing/`), and `remove`, `discard` and
      `worktree` finish one that was cut off before anything else, so half a worktree is never
      taken for unpublished work nor handed to a session. The contract has two new cases for it,
      which the fake, plain git and the worktree tool pass.
      `Projects::worktrees(project, arena)` is new in `maykr-api` and gives the API the clone of
      an Arena; it has no default, so nobody forgets it. An Arena the daemon has no hand on
      answers `None`, and nothing is removed there.
      Reused from vega 1.0 (`../vega/plugins/uac/src/land/prune.rs`): never with a session in
      it, "cannot be asked" is never "nobody is there", only what is published, never forced, and
      a refusal is reported. Not reused: removal at once by whoever lands (here the daemon does
      it after a time).
      Decided (please confirm): 1 day, 7 days, 1 hour, as constants; seats of the Project (pm,
      uac) keep their worktree; the branch on the remote stays.
      Overtaken on 2027-01-02 (`maykr-08p`): the 1 day of landed work.
      Decided (the Slayer, 2027-01-02): the worktree of a bead that landed and is closed is kept
      for 1 hour. Each task leaves 6 to 7 GB of build output on its Arena; in the night of
      2027-01-01 two landed ones filled the disk below the limit for a build, and the work stood
      still. The code is on the main line, and what the gate said lies with the daemon. The 7
      days, the 1 hour of a worktree nobody claimed in, and the rules of the removal stay.
      Open: there is no verb for the Slayer to discard a worktree with unpublished work: he
      removes it by hand, and the daemon notices. Session directories and the clones of a
      dropped Project are still never removed. (All three: closed in 10j.) A worktree from before this change is not known.
      **4. The hold text was typed without a look.** It is now typed under the rules of a
      pointer, by the same function (`deliver::decide`): never into a blocked session, a dialog
      or a draft, "unknown" is never taken for empty, and a box is looked at once more right
      before the typing. What cannot be typed now is tried at every beat. It is typed once
      (`ReactionIntent::told`); a call the mux cannot say the end of counts as typed.
      Where a hold differs: its deadline runs from the first look, told or not, because a hold
      always wins. So a session that can never be told is stopped `hold_deadline` and a beat
      after the first look (plus the time its Arena cannot be asked) without having been asked
      to checkpoint: what it had not committed stays in its worktree, and the bead stays its
      owner's. The daemon's calls refuse it work from the moment of the hold. A daemon killed
      between the typing and the save types it a second time.
      Reused from vega 1.0: the delivery rules (`../vega/plugins/post/src/delivery.rs`), as they
      came into `deliver.rs`. vega 1.0 typed no hold text; its brief told agents to look.
      Decided (please confirm): the deadline runs although the text could not be typed.
      Mutations by hand (each made, the test seen red, taken back), by finding:
      1. A plain `done` looks at no head: `a_plain_done_after_a_head_leaves_the_bead_open...`
      and three more of `closing.rs`. The head is not remembered, a waiting close is kept, giving
      up or landing keeps the head, an older landing closes, a waiting landing is not dropped, an
      older verdict lands, a closed bead is not forgotten: each red in its own test there. Lost
      in the file: the ledger contract.
      2. No grace, the report not noted, the beat stops nothing, a seat pointed to a summon while
      it ends, forgotten when the Arena is off, a failed stop ignored: red in `ending.rs`. The
      hold types into an ended session: `a_hold_types_nothing_into_a_program_whose_session_reported`.
      The token lives on: five API tests. Lost in the file: the ledger contract.
      3. Not noted before the start, an open bead or a running session ignored, an unreachable
      Arena taken for empty, the wrong time kept, no second look, the note dropped first,
      `discard` for `remove`, told at every refusal, tried at every beat: red in
      `worktrees.rs`. The beat never clears: `sessions.rs` (API) and `daemon.rs`. The removal not
      noted in the clone: `a_removal_git_died_in_is_finished_by_the_next_call`. The note ignored
      or left, files left over: the Worktrees contract and `worktree-wt/tests/contract.rs`. A
      refusal of the worktree tool taken for a cut: `hooks.rs`.
      4. Typed without a look, the box not looked at again, the time begins only when told, or
      anew at every look, or not for a screen nobody can read, told at every pass, a failed
      call typed again, a changed screen taken for told: red in `hold.rs`. Lost in the file:
      the ledger contract.
      Survived at first and got a test: a landed head kept, a failed stop ignored, the Slayer
      told at every refusal, the worktree tool's adapter ignoring a cut-off removal. One
      showed a fault: a session listed and never readable had no deadline at all.
- [x] 10f. **Status, the mux's memory, a test under load.** Three gaps around the harness and the
      mux, on branch `fix-harness`.
      Exit: the status of a real session is known to the daemon with source "tool"; the token of
      a session is in nothing the mux keeps; the gate test is green under the load that broke it.
      **Status.** Found, and it turns the task round: the program reports its status by itself.
      From 2.1.295 on it asks its terminal whether that keeps a status (OSC 7501) and then tells
      it, without a setting (https://code.claude.com/docs/en/terminal-config, "See session status
      in your terminal"). The mux tool keeps it, so the daemon's view has it with source "tool".
      The step 10c line "no status hook is in the shipped harness profile, so a real session is
      typed to only through its empty input box" is no gap. Seen with the real adapters, the
      real program (2.1.357) and a private mux server (`MAYKR_TEST_CLAUDE=home`, 0 tokens):
        started without a first message    idle after 0.26 s
        a prompt or a `!` command runs     working
        no login                           blocked on a login
        a folder that is not trusted       blocked on a permission, dialog "trust"
      Found: a hook could not report it. The program runs its hooks in a session of their own
      without a controlling terminal, so the line of `Mux::report_command`, which writes to
      `/dev/tty`, fails without a word; seen for `SessionStart`, `UserPromptSubmit` and
      `StopFailure`. The one field in which a hook may hand the program an escape sequence
      (`terminalSequence`) does not let OSC 7501 through.
      Decided (please confirm): no hook is written; `hooks = {}` stays, and `Harness`, `Ask` and
      the launcher carry no report lines. A detour (the hook writes to the terminal's device by
      its path) was not built: a report replaces the one before it whole, so two reporters of
      one record overwrite one another, and the program knows more than its hooks do (the trust
      question comes before any hook runs; it counts background work as working).
      `Mux::report_command` stays, for a harness that reports nothing by itself; its comments
      say now where the line works.
      Which moment a hook would mark, from the documentation, should one ever be needed:
      idle `SessionStart` (not `compact`) and `Interrupt`; working `UserPromptSubmit` and
      `PostToolBatch`; done `Stop`; permission `PermissionRequest`; question the `Notification`
      types `elicitation_dialog` and `elicitation_url_dialog` (`AskUserQuestion` has only
      `PreToolUse`, which must not come back); login `StopFailure` with `authentication_failed`,
      `oauth_org_not_allowed` or `cloud_credential_error`; error every other `StopFailure`. No
      hook at all: the trust question, the login window, the update window.
      Done: the plan sets `CLAUDE_CODE_DISABLE_TERMINAL_TITLE=0` in the environment of the
      program. With `1` there, which an Arena may give every program, it reports nothing and the
      status is unknown (seen); a `0` in the settings file does not undo it (seen), so it is not
      a key of the profile.
      Done: the real test asserts that the status comes from the tool, that the session has no
      hook, and, without a login, that the status is "blocked on a login". That every status a
      program reports reaches the view with source "tool" is a case of the mux contract
      (`a_view_gives_the_status_the_program_reports_and_who_says_so`), run on a private server
      with a stand-in, and that the launcher passes the view through is a test of the launcher.
      Open: done, a permission and a question of a tool call, and an error were not seen from the
      real program: they need a model. The first `=1` run prints the status.
      Open: a program older than 2.1.295 reports nothing; the check of a new version does not
      ask for that (closed in 10j). A login window or `/status` opened by hand was not seen to change the status.
      Reused from vega 1.0: the finding of `docs/design/mux-decoupling.md` that the status is the
      mux tool's own, from what the program reports. Not reused: the hooks of
      `docs/design/config.md` that note a state per session in files (`maykr mux hook state`,
      `docs/design/vegad.md`, "Claude hook shadow state"): 1.0 only compared them with the
      tool's status and never acted on them.
      **The mux's memory.** Found on a private server: the mux tool saves what it restores its
      terminals from in `<state dir>/servers/<id>/snapshot/snapshot.db` (a database, with
      `-wal` and `-shm` beside it while the server runs). The files are the user's, mode 0600.
      The environment of each terminal is in it, in
      the clear, within three seconds of the start. It survives the end of the server. It is NOT
      removed with the session: after the session was destroyed and the server had ended, the
      text was still in the file. With `--restore=false` nothing is saved.
      Decided (please confirm): so the mux is handed no token. The launcher takes it out of the
      launch spec and writes it to `<session directory>/token` (mode 0600 in a directory of mode
      0700, one more file of the plan); the environment has only the path, `MAYKR_TOKEN_FILE`.
      `maykr` and `maykr git-credential` read the file; where the variable is set they look nowhere
      else, not in `MAYKR_TOKEN` and never at the Slayer's login. A file that is missing or that
      others can read is an error (`token_file`), and the daemon is not asked. The shims and
      `activate.sh` take either variable as the mark of a Session.
      Decided: the file goes when the session is stopped or forgotten; a session that runs keeps
      it. When a start turns out to have started nothing, the token that was there is put back:
      the minting mux kills the new one, and the session that runs needs its own.
      Decided (please confirm): `MAYKR_TOKEN` still works for a client that is handed a token
      directly, and `LaunchSpec::environment` still carries a token somebody leaves in the
      launch spec. The launcher, the one way the daemon starts anything, leaves none.
      In `maykr-core` only the name `env::TOKEN_FILE` was added, and comments changed.
      Open: the file lies on the daemon's own disk, like the settings file and the trust entry;
      an Arena on another host needs it written, and removed, there. It is one more file of the
      plan, so whatever carries those files carries it; the removal has to follow.
      Open: anything else in the environment of a session is kept by the mux tool for good. No
      secret may be put there, by a Project's configuration either.
      Open: the session that ends by itself keeps its file until it is forgotten; its token is
      dead by then.
      Reused from vega 1.0: nothing; its sessions have no token.
      **The test under load.** `a_run_that_was_cut_off_is_unknown_and_starting_it_runs_it_again`
      failed in 4 of 400 runs at 40 side by side. The race: `LocalGate::stop` sent one signal to
      the process group. macOS signals the processes it finds in the group when it looks; one
      that a member is starting at that moment joins after the look and lives on. What was left
      was the `sleep <limit>` of `run.sh`: a process of the group is there, so the run counted
      as running for its whole time limit. The fault was in the code, not in the test: `stop`
      promises that everything is killed.
      Done: `stop` signals the group until no process of it is left (5 s at most, for one the
      system cannot end). A new test stops a check that starts processes all the time and looks
      for what is left. The old test is unchanged: 0 of 1200 runs failed.
      Open: `run.sh` ends its own group with one signal, and it is in that group, so it cannot
      signal twice: a check stopped at its time limit while it starts a process can leave that
      one behind. The verdict is written before and is right. It needs a killer outside the
      group.
      **Found on the way: git asks the resolver who writes.** The adapters' `git` had no identity.
      For the reflog of a new worktree it then makes an address from the full name of the host.
      While this host could not resolve its own name, `git worktree add` took 15 s (three times
      5 s) and 0.014 s with an identity; a test of the worktree adapter with a limit of 3 s was
      red each time. Done: `Git::environment` names a committer (`maykr <maykr@localhost>`). A
      merge commit names its own, as before.
      Decided (please confirm): the name also reaches `wt` and the hooks of a Project it runs,
      so a commit such a hook makes is by `maykr`.
      Mutations by hand (each made, the test seen red, taken back):
      - the mux gets the token (kept in the launch spec, or copied into the environment):
        `a_start_hands_the_mux_the_program_its_environment_its_directory_and_the_daemon`,
        `the_server_keeps_the_environment_of_a_session_for_good_and_never_its_token` (private
        server),
        `a_session_is_started_as_the_terminal_program_with_its_role_as_the_first_message`.
      - file readable by others:
        `the_files_of_the_plan_lie_in_the_sessions_own_directory_for_its_owner_alone`, the
        private-server test.
      - file left at forget, or taken from a running session:
        `the_token_of_a_session_goes_when_it_is_forgotten_and_not_while_it_runs`.
      - file left at stop: `the_token_of_a_session_goes_when_it_is_stopped`.
      - old token not put back:
        `a_session_that_ran_after_all_keeps_the_token_it_was_started_with`,
        `a_start_that_fails_leaves_no_token_behind`.
      - CLI ignores the file, or a file does not mark a session:
        `a_session_finds_its_token_in_the_file_it_is_named_and_nowhere_else`.
      - the `maykr` program does not read the variable:
        `the_token_of_the_environment_goes_to_the_daemon_the_environment_names`.
      - shims, or `activate.sh`, know only `MAYKR_TOKEN`: ten tests in `shims.rs`;
        `the_shims_go_first_only_in_a_session_and_only_in_a_shell_of_commands`.
      - the plan does not set the title variable:
        `nothing_the_arena_has_set_keeps_the_program_from_reporting_its_status`.
      - a reported status loses its source "tool":
        `a_view_gives_the_status_the_program_reports_and_who_says_so`.
      - `stop` signals the group once:
        `a_stopped_run_leaves_no_process_behind_however_many_it_is_starting` (20 of 20 runs).
      Manifest change needed: none for the hooks ("No harness hook is needed for delivery" and
      "first what the mux tool reports about the program by itself" are what was found). One word
      for the token, in the report of this step.
- [x] 10g. **Backups, upgrades, tokens at rest, logins.** Five gaps closed before the first
      install.
      *Tokens at rest.* The token store (`FileTokens`, form 2) holds no token: of each it keeps
      a mark, a random salt of its own and the HMAC-SHA256 of the token under it (`ring`, which
      the forge token adapter brought in already). Marks are compared in constant time and
      every mark is looked at. The facade `Tokens` (in `maykr-api`, not in the core) gives no
      token out again: `sessions` gives what the live ones are bound to, `end_session` ends one
      by the name of its session. The newest 256 dead tokens are remembered (`DEAD_KEPT`); an
      older one is `unknown_token` where it was `dead_token`, and refused either way.
      Reused from vega 1.0: nothing. Its tokens lie in the clear in files of mode 0600; the one
      constant-time comparison there (`plugins/browser/src/dev/share.rs`) guards a link of a
      development server, with a hash without a salt.
      Decided (please confirm): the bound for dead tokens is a number, not an age, because the
      store reads no clock. A file of form 1 is refused, not taken over: nothing is installed.
      Open: the challenges lie in the file as they are; one opens nothing without the Slayer's
      signature, and it lives two minutes.
      Mutations seen red: the token itself in the place of its hash, or as its own salt
      (`no_file_of_the_store_holds_a_token_live_or_dead`, `what_the_file_holds_opens_nothing`);
      one salt for all (`every_token_has_a_salt_of_its_own`); no purge, or the newest purged
      (`a_dead_token_is_forgotten_after_so_many_newer_ones_and_is_refused_all_the_same`);
      `end_session` ends every session
      (`a_session_that_is_ended_by_its_name_has_a_dead_token_and_no_other_has`); a new session
      leaves the older tokens of its seat alive (`tests/api/sessions.rs`).
      *Logins.* `logout_everywhere` (`maykr logout --everywhere`) ends every login of the Slayer
      on every device in one write, the caller's own too, and lets go of every challenge that
      waits, so nothing begun before becomes a login afterwards. `login_list`
      (`maykr login list`) gives the device's name, since when and when last used, and marks the
      login that asks. Both are the Slayer's alone; the sessions' tokens are not touched. A login
      carries the name of its device (`--device`, else what `uname -n` says); it is the client's
      word, cut to one line of 64 characters, and decides nothing. Nothing like it is in maykr
      1.0: there is no login to end there.
      Decided (please confirm): "last used" is noted to about a minute (`USED_STEP`), so that
      not every request is a write to the disk; every call of the Slayer counts as a use, the
      list too. `maykr logout --everywhere` removes the login of this device only after the
      daemon said that all have ended: it is what the Slayer asks again with.
      Open: no single login on another device can be ended; everywhere is the way.
      Mutations seen red: the sessions end too, or the waiting challenges stay (the Tokens
      contract); only the caller's login ends, a session may ask for it
      (`the_slayer_logs_out_everywhere_at_once_and_no_session_ends`,
      `a_session_is_refused_every_verb_of_the_slayer`); the list shows a token, a use is not
      noted (`the_logins_say_which_device_since_when_and_last_used_and_show_no_secret`); the
      device forgets its login when the daemon did not answer
      (`a_logout_everywhere_the_daemon_did_not_hear_keeps_the_login_to_ask_again_with`).
      *How long who waits.* The two bounds stand together in `maykr-api/src/bounds.rs`, and the
      build fails when they do not fit: one store call at most 45 s (it was 60; the slowest
      measured took 4.2 s), a client 110 s: two store calls, its own and the one of the request
      ahead, and 20 s besides. Silence after the connection was made is an error of its own
      (`no_answer`, not `unreachable`): the message says that the daemon may still be doing
      it, and names for every verb the command that shows what became of it, which only reads;
      where the request itself only read, it says to ask again (`maykr-cli/src/again.rs`). maykr
      1.0 has no such pair of bounds to reuse.
      Decided (please confirm): 45 s and 110 s. A harness gives a command up after two minutes
      by default; a client that waited longer would never be heard.
      Open: a request that makes several slow store calls, or that waits behind a tool upgrade
      or several other requests, can still outlast the client. That is what the message is for.
      Mutations seen red: the client waits 30 s again
      (`a_client_waits_for_a_slow_store_call_and_for_the_one_of_the_request_ahead`); a store
      call may take 60 s (the build); silence counts as unreachable
      (`a_daemon_that_says_nothing_is_given_up_on`); the help names the command that was just
      sent (`a_daemon_that_does_not_answer_in_time_may_still_be_at_it_and_every_command_says_how_to_look`).
      *Backups.* `maykr_daemon::Backups` copies the work of every Project on a rhythm
      (`[backup] every`, 6 h), one Project per job between two beats, and before the store tool
      is changed all of them at once. A copy is written beside its place, restored into a
      throwaway directory, compared bead by bead and change by change, and only then gets its
      name, the time it was made: `<state>/backups/<project>/<time>`. The newest `keep` (28) stay,
      here and at the target. Shipping is a new facade, `maykr_core::Shipping`, with a contract,
      a fake and one real adapter, `DirShipping`: a directory, which may be a mount. It runs on
      a thread of its own, so a mount that hangs holds up nothing. A directory without the mark
      `.maykr-backups` is not reached: an unmounted mount point looks like an empty directory,
      and the backups would land on the disk they are to outlive. A copy that fails and a target
      that is not reached come into the Slayer's Inbox once (`Api::tell`, on a tracker bead) and
      are tried again on the rhythm; when it is well again the next failure is news. No failure
      stops a beat. `maykrd check` says per Project when the last good backup was made and when it
      was shipped, and calls it wrong after two missed rounds. The rehearsal ships to a directory.
      Restoring is `DirShipping::fetch` and `BdStore::restore`; no verb does it.
      Reuse: vega 1.0 has no backup on a rhythm to take over; `docs/design/beads-central.md` there
      asks for one with a restore that is proven and an alarm on its age, which is what this does.
      From `generations.rs` comes the rule that what is in use or not known is never pruned: only
      copies this daemon's record says it shipped are removed at the target.
      Decided (please confirm): four copies a day, 28 kept, about a week. Before an upgrade of the
      store tool a configured target must take the copy, or the tool is not changed
      (`backup_failed`); without a target the copy on this host is enough.
      Decided (please confirm): a copy holds the whole of the work in the clear, at the target too.
      Files are 0600 and directories 0700; nothing is encrypted.
      Open: no adapter over ssh. Open: a copy is made on the core's thread (requests wait for it;
      a real store of size was not measured). Open: a record that is lost leaves the older copies
      at the target for a person to remove. Open: `StoreBackups` as a `Backup` of its own (step
      10b) is used by its tests alone now.
      Mutations seen red (`maykr-daemon/tests/backups.rs` unless named): a copy that does not
      restore gets its name; a copy is written at its name (the crash test); nothing is pruned
      here, or at the target; a failure is told every time; a failed copy is tried again at once;
      a copy that did not arrive is not sent again; an upgrade goes on though the target did not
      take the copy; any backup counts as proven; a directory without the mark is taken; a half
      copy at the target has a name; the notice is not marked as told, the daemon never turns the
      backups (`tests/daemon.rs`).
      *Stores and the version of their tool.* The order, in `maykr-engine/src/tools.rs`: no Session
      runs; the version is fetched and passes its check; the work is backed up, proven and
      shipped; still no Session runs; every store is opened with the new version and found the
      same (`HeldWork::prepare`); the version is taken into use, one step and the last that can
      fail; the daemon goes on with the stores it opened (`settle`). If a step fails the version
      before and the stores as they were stay in use, the answer says at which step, and a
      notice lies in the Inbox for whoever did not wait. The stores change over in
      `maykr_daemon::StoreSwitch`: the new version opens a copy first, so a form it cannot go back
      from happens to the copy alone; then the copies take the place of the stores under a mark
      (`.switch.json`). A daemon killed in it looks, when it starts and before it opens a store,
      at the mark and at the version in use, and goes on or puts the stores back. The daemon now
      opens its stores with the version it took into use, and with `store` of `tools.toml` only
      while there is none. Going back is the same way; a store in a form the version before
      cannot read makes it refuse, and the backup is the way then.
      Reuse: vega 1.0's switch of a generation is one pointer that is moved last, the same idea;
      it has no stores to change over with it.
      Decided (please confirm): when the version in use cannot be told, or its binary is not what
      was taken into use, the daemon does not start and says so. It would guess otherwise.
      Decided (please confirm): the backup is made after the check of the new version, as in step
      10b, not before the download: a version that fails its check costs no backup.
      Open: during a change the disk holds every store twice, and the core answers nobody.
      Mutations seen red: the version is in use before the work is opened, the work is not put
      back, no backup of work from before the tool was managed (`maykr-engine/tests/tools.rs`);
      stores are moved without a mark, the mark goes too early, the stores do not go back, an old
      mark is ended by the next change, the recovery does not look at the version in use, copies
      are left beside the store (`maykr-daemon/tests/store_switch.rs`); the work is not compared,
      the daemon keeps its old handle, a new Project gets the old tool (`bead-bd`, with the real
      tool); the start does not recover (`maykrd/tests/check.rs`); a failed upgrade is not told
      (`maykr-api/tests/api/tools.rs`).
- [x] 10h. **Integration of 10d, 10e, 10f and 10g.** Four branches from one base, merged one after
      the other, each merge with a full check and a rehearsal at `exit 0` for its very tree.
      The blocks above stay as they were written; where this one says otherwise, it holds.
      **Decided by the coordinator, and changing a branch:**
      - The engine alone removes worktrees, by the rule of 10e, on every Arena. 10d removed the
        worktree of a seat when the mux forgot its last listed session: on another host a
        worktree could be gone seconds after a landing, or while its bead was open. 10d's
        "the files go when the mux forgets the session" now holds for the session's directory
        only. `Placing::clear` had nothing left to do and is gone.
        `the_worktree_of_a_landed_seat_outlives_the_session_the_mux_forgets`,
        `the_worktree_of_an_open_bead_outlives_the_session_the_mux_forgets`.
      - The token of a Session is in one file, in the session's directory on the Session's Arena
        (10f over 10d, which handed it to the mux). On another host it is written, kept over a
        start that fails, and removed there by commands. It goes in on standard input; its path
        alone is in the environment. A token that is there is copied aside there and not read
        back. `the_token_there_goes_when_the_session_is_stopped_and_when_it_is_forgotten`,
        `a_start_there_that_fails_leaves_the_token_that_was_there_and_no_other`.
      **Conflicts git did not show:**
      - 10e wrote, looked for and removed the note of a removal, and the files left over, on the
        daemon's disk. All of it goes through `Git` to where the clone is (`Git::take_off`), and
        `Projects::worktrees` gives the clone the sessions of the Arena are placed in
        (`ArenaClone`). `the_worktree_of_a_landed_seat_is_removed_on_its_arena_after_its_time`;
        red with the note looked for on this host.
      - A `Call` showed the text for its standard input in its debug form, and a token goes in
        there now. It shows how many bytes: `a_call_shows_how_much_goes_in_and_not_what`.
      - The stand-in of the rehearsal kept its token from the variable; it reads the file.
      **Conflicts git showed:** the text of this plan; imports and signatures in `forge-git`,
      `bead-bd`, `maykrd` (`rest.rs`, `check.rs`, `compose.rs`), `maykr-daemon`, `maykr-testkit`; in
      `launch.rs` the files of a plan (10d: written here or there) and the token (10f: one more
      of them). Both sides are kept in each.
      **Tests that say something else now:**
      - `everything_of_a_session_is_made_on_its_arena_and_removed_there` (maykrd): the worktree is
        there after the forget, the directory of the session is not; the token is in its one file
        and in no other, and gone after the stop.
      - `everything_of_a_session_on_another_arena_is_made_there_and_nothing_here` (daemon): the
        mux gets no token; the file is there, 0600; the token is on the standard input of one
        command, and in no argument and no environment.
      - `a_session_that_is_forgotten_leaves_nothing_there` (daemon): the directory of that session
        goes and no other's; the worktree stays. It counted the calls of `Placing::clear` before.
      - `a_session_on_the_daemons_own_host_is_made_here_as_ever`: no command is run for the forget
        either, in place of no call of `Placing::clear`.
      - `work_that_is_nowhere_else_is_never_removed`: asks the engine's way too, which refuses.
      - `no_secret_in_any_output` (rehearsal): what goes to the other host on standard input holds
        one token for each session there and no other secret; it held none. New: nothing below
        the directory of a mux server holds a secret.
      **What fits as it is:**
      - Order at the end of a session: the report is answered and the token dies; the first beat
        5 s later stops the program and the file of the token goes; the directory goes when the
        mux forgets the session, which it never does for one that runs; the worktree goes last,
        by its own rule, never while the seat is ending. Nothing removes what a later step needs.
        A program that ends by itself leaves its file, with a dead token, until it is forgotten.
      - The daemon keeps a hash, the file holds the token. That a session gets through: the
        rehearsal closes both Missions with sessions that have nothing but the file, scenario 10
        with one on another host (`answered by post: 1 mail`, one landing), and finds those
        tokens in no `tokens.json`. In every check, `tests/daemon.rs` plays a Mission with the
        tokens of the launches against the hashed store, and `exit.rs` reads them from the file.
      **Open (closed by 10i): a far command may take longer than a client waits.** One command on another host is
      given up after 120 s, or after the limit of the Project's hooks when that is longer; a
      client gives up after 110 s, and the daemon does one thing at a time. A host that cannot be
      connected to costs 10 s a command. One that connects and hangs costs a beat 120 s for one
      launch, and up to 120 s more to take the token back; every further summon and stop for that
      Arena in the same beat adds its own. A launch that is slow and does not hang has some
      thirty commands, each with the whole limit. So there is no bound on a beat, and any request
      of any Project behind it can end in `no_answer` while the daemon still does it. The 45 s of
      a store call and the 5 s of grace contradict neither: the grace is a least time, and a slow
      beat only makes it longer.
      Open (closed by 10i): a backup is one job on the same thread: open, copy, restore and compare, several store
      calls of up to 45 s each, so a request can wait longer than its client there too. An upgrade
      does this for every Project in one request and answers nobody meanwhile. Not measured.
      Open (closed by 10i): `run_bounded` (10d) ends a process group with one signal. 10f found for the gate that
      a process started at that moment can live on, and repeats the signal there; not here.
      Open (closed by 10i): what is lost when a daemon dies in the middle of a start on another host: a copy of
      the old, dead token may stay beside the new one until the session is stopped or forgotten.
- [x] 10i. **Bounds.** The daemon is never blocked for long, whatever a program or an Arena does.
      The process model stays: one core thread, one job at a time. A request waits for the job in
      hand and the requests ahead of it, so the bound of a job is the bound of a wait. The numbers
      stand together in `maykr-api/src/bounds.rs` and are compared when it is compiled.
      | who waits for what | bound | measured |
      |---|---|---|
      | any job: a beat, a request, a piece | programs 55 s together (`JOB`), one 45 s | healthy, longest wait 4.0 s in scenario 10 and 5.6 s in scenario 1, both a store being made |
      | a beat, healthy | begins nothing after 10 s, and the piece in hand | 1.0 s and 1.9 s; 8.1 s on a host under load |
      | one Arena away | one job of up to 55 s when it is lost in the middle of a command, then one question of 5 s a minute | 51.0 s once (the third scene), then 5 s each time it was asked |
      | a backup | one piece: one store call, 45 s | 3.6 s, and 8.8 s under load: the store being made |
      | an upgrade | one piece: one step of one Project; writes are refused at once meanwhile | not measured |
      | the client | 110 s: a job, a store call of its own, 10 s | never reached |
      **Built:**
      - `maykr-bounded`, one crate that runs a program with a limit, for all that had one of their
        own: git, the local exec, the store's tool, the mux's tool, ssh, the gate. Given up on
        means gone: the group is killed until it is empty. The limit of a job is held there too,
        so thirty commands of one start share 55 s.
      - Over ssh a second shell beside the command watches it on the other host and ends its group
        when the connection is gone (looks once a second) or the time is up, for a connection
        that only seems to live.
      - The beat has a pace (`maykr-engine/src/pace.rs`): between two pieces it looks at the time,
        stops, and the next one goes on at that place, so that nothing starves.
      - `Contacts` (`maykr-daemon/src/away.rs`): an Arena not heard from for 10 s is asked first,
        for 5 s at most. One that does not answer is away for 60 s: nothing is asked there, no
        start is counted, everybody is told at once. It is asked again by the loop; the Slayer is
        told once per absence, after the second miss.
      - A backup of a Project is four jobs, and an upgrade one step of one Project per turn. An
        upgrade stays all or nothing (10g); one that was begun is finished before the daemon stops.
      - The log says behind which job a request waited (`behind="…" for_ms=…`).
      - The token a killed start left beside the new one, or half written, goes when the Arena is
        heard from: at the start of the daemon, after an absence, after a command that broke off.
      **The 6.5 s** were the first backup of a new Project. It is due right after `project add`
      and was one job: copy, make a throwaway store, restore, compare (8.1 s in the baseline of
      this step, and the `create` behind it waited 8.1 s). 10g brought the backups; before there
      was nothing to wait for. Now the longest piece is making the throwaway store, one call of
      the store's tool of 4 to 5 s that `project add` needs as well. It cannot be split; it can
      only be asked for less often.
      **Found by the third scene of the rehearsal:** a clone was made in its place and given its
      remote after that. An Arena lost in between left a clone that knows no remote, and every
      start there was refused from then on, until three starts were spent. It is made beside its
      place now and moved there whole
      (`a_clone_and_a_worktree_that_were_cut_off_at_any_command_are_made_once_it_is_back`).
      **Reuse.** From 1.0 `output_within` (`vega-herdr`): a group of its own, drained pipes, an
      output that is held open counts as no answer; not its single kill. From `plugins/post`
      (`outage.rs`): leave a peer alone while it is away, ask on a rhythm, one note per outage;
      not the async code, nor the growing pause: a host is asked once a minute from the start.
      **Tests that say something else now:** two asked whether a group was empty that never was a
      group, and passed with the process group, or the limit on the other host, taken away. They
      ask for the program by its own number.
      **Decided (please confirm):**
      - The numbers above. They are constants, no settings.
      - The Slayer hears of an Arena at the second miss, so about a minute late, and a host that
        restarts makes no noise.
      - A hook of a Project may take 45 s at most (90 before); a longer `hook_patience` is refused.
      - While the store's tool is upgraded, writes are refused with `unavailable` from the copy on,
        everything about the work while its stores move, and no Project has a beat.
      - `Backup::take_piece` is new in the facade of tools (`maykr-core`), with a default: without
        it an upgrade copies every Project in one job.
      **Open:**
      - Store calls are not cut by the job: a request that makes several slow ones, each under
        45 s, can take longer than its client waits. None was seen near that.
      - How many requests wait is not bounded.
      - A first clone, a download or an install that needs more than 45 to 55 s fails, with its
        reason, each time it is tried. A large repository has to be cloned by hand first.
        (Sent and fetched archives: done in pieces since 10l.)
      - What can stay behind on another host: a program that moved to a session of its own, for
        good; any other for about 2 s after the connection ended, and up to its limit and 2 s
        when the connection only seems to live.
      - A mux that hangs on the daemon's own host costs its own limit per call; the beat's pace
        is what cuts that.
      - A running session on an Arena that is away is not looked after until it is back.
      - Scenario 1 of the rehearsal wants a Sentinel to be woken by late mail before its head has
        landed (10e). Who is first is a race: it failed once in this step, when the session was
        started and the landing ended its token before its first `brief`. The stand-in should
        hold the landing back until then. (Closed in 10l.)
- [x] 10j. **Tools on every Arena.** The rule "the daemon installs and upgrades every tool, on
      every host" now holds on an Arena that is another host, and four small gaps are closed.
      Proved on the double with a file system of its own; no ssh was run and nothing was fetched.
      **1. Managed tools on another host.** In `tools.toml`, `[arena.<name>]` gives each program a
      path (a person placed it; the daemon checks it and never changes it) or the word `"managed"`
      (the daemon places it, by commands through `ArenaExec`).
      - maykr's CLI and shim program, one archive for both: `managed` places the release named in
        `[release.maykr]`. The harness: `managed` runs its makers' installer there. The worktree
        tool: `managed` places `[release.wt]`. git: checked, never installed.
      - Everything of it lies below `<work>/.maykr/tools` on that host: a directory per version,
        the names of the version in use and of the one before. Sessions run
        `<work>/.maykr/tools/use/<tool>/<program>`, a link that is moved in one step, so a path in
        the environment of a session holds over an upgrade.
      - The order is the engine's, unchanged: which version, sessions?, install beside, check,
        sessions?, switch. `maykr tool list|check|upgrade --arena <a>`. The Arena of the tool is now
        asked for sessions also when no role names it any more. A running session on any Arena
        stands against every upgrade, as before: stricter than asked.
      - Where maykr's binaries come from: the daemon cannot build for another host. `[release.*]`
        names a version, a place (`from`: a directory of the daemon's host that the Slayer fills,
        or an `https://` address the Arena fetches from) and per platform a file and its SHA-256. A
        file from the directory is compared here before anything is made there, and again after it
        arrived; a fetched one is compared there before it is unpacked. Only the named programs are
        unpacked, and the version the binary says must be the one named. `scripts/release.sh
        <dir>`, run on a host of the wanted kind, builds and packs the two programs, gives them a
        version of their own (`MAYKR_VERSION`) and prints the table.
      **2. A minimum version**, in the description of the tool (`Recipe::minimum`): the harness
      2.1.295 (it reports its status from there on), git 2.38 (landing merges without a working
      tree). Below it a version fails its check and is not taken into use; `maykrd check` names the
      version found, the one needed, what for, and what to do, on this host and on the others.
      **3. The profile.** `maykrd init` already put the shipped harness profile into the
      configuration tree and never overwrote one. New: `maykrd drift [--arena <a>]` shows where the
      harness files of each host's user differ from the managed configuration. It only reads; no
      value nobody declared is shown. Applying it stays an install step.
      **4. Small answers.** (a) A plain `done` while a head reported before has not landed is
      answered with "`<bead>` stays open", the head and why. (b) `maykr worktree show <seat>` lists
      the commits and files the remote does not have and gives a token; `maykr worktree discard
      <seat> <token>` removes exactly that. Slayer only; refused when the worktree changed since, a
      session is there or may come, or the seat has its work still. (c) The rule for what is left
      over:
      - The directory of a session goes when the mux forgets the session, on every Arena, the
        daemon's own host now included.
      - A Project is dropped when its directory is gone from the configuration tree and the daemon
        was started since. Seven days after the daemon first saw that, the session directories, the
        daemon's clone and every Arena's clone with its worktrees go. Never while a session of it
        runs, an Arena cannot be asked, or a clone or worktree holds a commit or a change that is
        nowhere else: then all of it stays, and the log says which one. The work store, the ledger,
        the gate's runs and the backups are never removed by a rule.
      Reused from vega 1.0 (`../vega/vega/src/generations.rs`), as ideas: a directory per version,
      a checksum before use, a link swapped by rename, the staged binary run before the switch, the
      version before kept. Not reused: its way to other hosts (`scripts/install-cli.sh`, `maykr
      deploy`, `docs/design/triton-builder.md`) builds in a checkout on every host, which needs a
      clone and a Rust toolchain there and gives each host a binary nobody compared. Its journal is
      not needed: the names of the versions are the state.
      Facades changed in `maykr-core`: `Worktrees::unpublished` is new, because nobody else can say
      what a discard loses; contract case `unpublished_lists_what_only_the_worktree_has`.
      Existing tests changed: the harness stand-ins of three test files say a version from 2.1.295
      on; `a_session_on_the_daemons_own_host_is_made_here_as_ever` now asks that a forgotten
      session's directory is gone (it asked that it stays); the harness's far test expected drift
      on another host to be refused, which now works.
      Crash harness: the daemon dies before every command and before every line of the scripts that
      move something, for an upgrade and for going back; a checked version is in use each time and
      the next upgrade ends well
      (`a_daemon_that_dies_at_any_point_of_*_leaves_a_checked_version_in_use`).
      Mutations by hand (each made, the test seen red, taken back):
      - the switch without a passed check:
        `a_version_that_fails_its_check_there_is_not_taken_into_use_there`,
        `a_version_below_the_minimum_does_not_pass`;
      - sessions not asked before the install:
        `nothing_is_placed_while_a_session_runs_there_or_nobody_knows`; not asked again before the
        switch: `a_session_that_started_while_the_version_was_fetched_stops_the_switch`;
      - the checksum compared nowhere: `a_wrong_checksum_places_nothing_and_sends_nothing`; not
        compared there: `an_archive_that_arrives_changed_is_not_unpacked`;
      - a file written on the daemon's disk:
        `a_tool_is_placed_on_the_arena_and_nothing_of_it_on_the_daemons_disk`; the commands run on
        the daemon's host:
        `a_managed_program_is_placed_there_and_a_session_then_runs_it_by_a_path_that_stays`;
      - a discard without the token: `nothing_is_discarded_that_was_not_shown`; a dropped Project
        removed unasked: `a_dropped_project_loses_nothing_that_is_nowhere_else`.
      Decided (please confirm): `managed` is a word per program and not the default; the checksum
      stands in the Slayer's `tools.toml`, not beside the archive; seven days for a dropped
      Project; a tool of an Arena is upgraded only on the Slayer's word, as on the daemon's host.
      What a person must still provide for a second host:
      1. ssh from the daemon's user to the user there, its host key known, and the Slayer's yes.
      2. In `arenas.toml`: `home`, `work`, `mux`, `daemon` (the address a session there reaches).
      3. git 2.38 or newer and the paths of git and of the other programs of a session's `PATH`; a
         POSIX shell with `tar`, `base64` and `sha256sum` or `shasum`, and `curl` for what that
         host fetches itself.
      4. An archive of maykr for its platform, built on a host of that kind (`sh scripts/release.sh
         <dir>`), copied to the directory `from` names, and its checksum in `[release.maykr]`. If
         the worktree tool is used: the same for `[release.wt]`, or its path there.
      5. For a managed harness: outbound HTTPS there. The makers' installer also leaves its own
         copy in `~/.local/bin` of that user. The login of the harness, always.
      6. The mux tool there: the daemon does not place it (see open).
      7. Then, once: `maykr tool upgrade maykr --arena <a>`, the same for `claude` (and `wt`), and
         `maykrd check`.
      Open: the mux tool on another host is not managed: a server that holds the
      sessions runs there, and an upgrade under it was not looked at. (An Arena that is away cost `maykr tool list` one timeout per
      tool: closed in 10l.) Old versions of a tool are never removed there, as here. The release script was run for
      this kind of host only; no archive for Linux existed (closed in 10n). A sent archive goes in pieces of 1
      MiB, a command each, on the daemon's one thread. Why a dropped Project is kept is only in the
      log. A session the mux lost without forgetting leaves its directory.

- [x] 10k. **The rehearsal with worktrunk and a forge that asks.** The two blocks the rehearsal had
      never touched. `sh scripts/rehearsal.sh` plays both scenarios against a stand-in for the
      hosted forge; with `MAYKR_TEST_WT` the worktrees are worktrunk's, with hooks.
      *The stand-in* (`maykrd/tests/forge/`). One listener on a free loopback port, in the test's own
      process. It answers `POST /app/installations/<id>/access_tokens` (it checks the JWT against
      the App's public key) and is the proxy `git` is told to use: `CONNECT github.com:443` ends in
      it, with a certificate made for the run, and the repositories are served by
      `git http-backend`. So addresses, credential helper and mint are the real ones. An `update`
      hook plays the ruleset of the main line. Keys, certificates and secrets are made at test
      time. `tests/forge_standin.rs` runs the real mint and the real git against it in every check.
      *What the rehearsal shows.* The first token a Sentinel gets is dead: the helper says what to
      do, the Sentinel does it, the next token is taken. Every token is for `widget` alone and ends
      in an hour. Each Sentinel pushes to `main` by force and is refused; each head lands once, by
      the landing identity. For another repository the daemon gives no token and says where to
      push. At the end every token, JWT, the landing secret and the App's key are looked for in
      every file of the stage, with the arguments and environment of every `git` and `maykr` of the
      sessions noted there: the last two are each in their own file, the others nowhere. (Not
      looked into: objects git has compressed; the arguments and environment of any other program,
      and of a `git` started by its whole path.)
      *Hooks.* An approved hook ran once per worktree, over a daemon that was killed; the hook of a
      removal ran once. An unapproved one: no hook of the Project runs, no Session starts, the log
      names the command; approved and the daemon started again, both ran once. A hook that never
      ends is given up on after `hook_patience`, and its process is gone.
      *Changed in the product, each test first:*
      - The mint refused every token of the forge's present format (below). It would have failed
        at the first real use. vega 1.0 has the same check
        (`plugins/secrets/src/git_credential.rs`), not touched here.
      - `git-credential erase`, which git calls when a token was not taken, and the refusals of
        `get` say what to do. `the_helper_stores_nothing_and_erases_nothing` asked for a silent
        `erase`; it asks for that of `store` alone now.
      - The daemon's log names why a Session was not started. It said `1 summons`, and an
        unapproved hook was named nowhere.
      - `api = "http://127.0.0.1:<port>"` in `forge-tokens.toml`. Decided (please confirm): the
        file may name a stand-in, on this host's loopback and nowhere else; `maykrd check` notes it.
      *Against the forge's documentation* (docs.github.com, read 2026-12-24):

      | Field | Code | Documentation |
      |---|---|---|
      | call | `POST /app/installations/{id}/access_tokens` | agrees |
      | `Authorization` | `Bearer <JWT>` | agrees |
      | `Accept` | `application/vnd.github+json` | agrees |
      | `X-GitHub-Api-Version` | `2022-11-28` | supported to 2028-03-10; 2026-03-10 is current |
      | JWT | RS256; `iat` 60 s back; `exp` 540 s on | agrees (at most 10 min) |
      | JWT `iss` | the App's id | accepted; the client id is recommended |
      | `repositories` | the one name, without owner | agrees |
      | `permissions` | `contents: write` | agrees |
      | answer 201: `expires_at`, `permissions`, `repository_selection`, `repositories[].full_name` | read and checked | agrees |
      | answer: `token` | letters, digits, `_` | **differed**: `ghs_<app>_<JWT>`, some 520 characters with `.` and `-`; fixed |
      | 401, 403, 404, 422 | no token | agrees |
      | git over https | user `x-access-token`, the token as password | agrees |

      *A guess about the real forge:* the statuses and words of a refused push (401, 403, 404,
      `GH013`); that a token for another repository gets 404 when it is private and 403 when
      public; that `metadata: read` is in the answer; that the hook behaves as the ruleset. Not
      played: rate limits, a clock that is off, TLS to the API's own host, large pushes.
      *Nothing leaves the host.* The first run did: on the stage's second Arena the `git` lay
      beside `maykr-shim`, the shim takes every tool in its own directory for a shim, found
      `/usr/bin/git`, and four pushes to an invented owner went to the real forge, three of them
      with an invented token. All were refused at the first question; no commit was sent. Three things stand against it now: that `git` lies elsewhere;
      a session's environment sends any program to the stand-in; and `scripts/rehearsal.sh` has
      macOS refuse every connection to another host. On Linux the third is missing and said so.
      Reuse: vega 1.0's design (`docs/design/sentinel-git-credentials.md`): https with tokens of
      an App, one mint per request, `store` keeps nothing, keys made at test time, a local fake of
      the API. It has no fake of git over https; that is new.
      **The first real use needs, from a person:** the App with "Contents: write" (and
      "Workflows: write" if Sentinels may change `.github/workflows`), installed on the one
      repository; its App id and installation id; its private key as a 0600 file of the daemon's
      account; the ruleset on `main` ("Restrict updates", "Restrict deletions", "Block force
      pushes") with the landing identity on the bypass list and the App not on it.
      **Open, and in the way of the first real use:** the daemon's own `git` has no way to
      authenticate: no helper, no setting. A private repository cannot be fetched and nothing can
      land over https; the rehearsal hands the landing identity over in the `git` it names. On
      another Arena a private repository cannot be cloned either, so scenario 10 has a public one.
      Open: a Session that cannot start for good (`max_starts` spent) tells the Slayer nothing in
      the Inbox, and after an approval that summon is not tried again; a new `go` was needed. The
      approvals are read when the daemon starts.
      Mutations seen red: the mint names no repository, or any that is asked for
      (`forge-token-github`, `forge_standin`); the stand-in takes a token for another repository, a
      dead one, or any push to `main` (`forge_standin`); the helper repeats the token
      (`maykr-cli/tests/cli/credential.rs`); `api` names another host (`tokens/mint.rs`); an
      unapproved hook runs (`worktree-wt` with the tool; the rehearsal's scenario 1); the token is
      in a log, an argument, an environment, or a Session pushes with the landing identity (the
      rehearsal's scenario 10).
      Open: a `git` in the directory of `maykr-shim` is passed over without a word; `maykrd check`
      could say so.
- [x] 10l. **Integration of 10i, 10j and 10k.** Three branches from one base in one line: 10k and
      10j were in it, 10i came last. What each decided still holds, except where it says so here.
      **Conflicts git showed**, and what stands now:
      - This file: every block and every box as it was, in order. A conflict marker that an
        earlier merge had left behind 10k went.
      - `compose.rs`, `ways.rs`: one way to an Arena, 10i's watched one, for sessions, worktrees,
        tools and the removal of dropped Projects. 10j's second way for tools, with 900 s for one
        command, is gone: a request would have waited for all of it.
      - `run.rs`, `serve.rs`, `daemon.rs`: the core now has, in this order, a look at an Arena, a
        backup, 10j's chore, a beat. Of the first three at most one runs before the next beat. The
        chore is a job with the limit of a job
        (`a_chore_is_done_in_jobs_with_requests_and_beats_in_between`).
      - `api.rs`: 10i's upgrade in pieces asks for sessions on the Arena of the tool too, as 10j
        decided (`Tools::concerned`).
      **Conflicts git did not show:**
      - *An install needs longer than a command or a job may take* (10i: 45 s and 55 s). A longer
        limit of its own does not fit under the client's wait of 110 s, which a harness's two
        minutes bound. So an install runs in pieces, each a job, with the requests answered in
        between: `Tool::install_piece` in `maykr-core`, with a default of one piece. A sent archive
        is one piece per MiB. A fetched one is fetched by parts of 30 s, each going on where the
        last one ended (`curl --continue-at`), at most 20 of them, because no Project has a beat
        while a tool is changed; a part that brings nothing ends it. A maker's installer is one
        piece per command. When a piece fails or the Arena goes away, what was staged goes, the
        version before stays in use, the Slayer gets one notice, and nothing tries again: only
        the Slayer's word begins an upgrade
        (`an_arena_that_goes_away_while_an_archive_is_sent_keeps_its_version_and_is_asked_no_more`,
        `a_download_that_*`, `every_command_of_the_makers_installer_is_a_piece_of_its_own`,
        `an_install_in_pieces_is_one_install_and_nothing_is_closed_while_it_goes_on`). 10j's tests
        of a daemon that dies before every command hold for the pieces unchanged.
      - *An Arena that is away is one nobody knows about*: 10j's rule needed no new code, since the
        sessions are asked through the watched mux. Now a test:
        `an_arena_that_is_away_may_have_a_session_so_no_tool_is_changed`. `maykr tool list` costs
        one question for an Arena that is away, not one timeout per tool (open in 10j).
      - *A clone is made beside its place (10i), and what a dropped Project left is removed by name
        (10j)*: the daemon's own half clone, `repo.part`, was named by nobody and would have stayed
        for good after a drop. It goes with the rest
        (`a_removal_the_daemon_died_in_is_finished_by_the_next_one`). On an Arena the whole
        directory goes, half clones included. In a Project that is not dropped the next opening
        removes the half and begins anew, as 10i made it. The look for stale tokens touches only
        `sessions/*/token.*` of a Project, nothing of the tools or of what is moved aside.
      - *The third scene of the rehearsal (10i) knew no forge (10k)*: it now closes the stand-in,
        looks for its secrets, and asks that each worktree was set up once although a start was
        cut in the middle. All three scenes run in the sandbox, with worktrunk and without.
      - *The hook limit*: 10k's rehearsal gives a hook 20 s, under 10i's 45 s. Nothing to change.
      **The race of 10i's rehearsal** (a landing ended a session 1.7 s after late mail had started
      it). Both guesses were half right.
      - No design puts a landing behind the mail. It asks for go, no hold, an open bead and a green
        verdict; the coordinating role says when; and the seat of a bead that closes is done, its
        session included. The rehearsal asserted an order nobody promised. The stand-in's
        coordinating role now deals with its mail first and holds the landing back until the
        Sentinel has reported a second time. The assertion stays.
      - Under it lay a real gap: mail not handled when its seat's bead closes was kept, read by
        nobody and told to nobody. "Mail may come twice, never not at all" did not hold. Now the
        closing gives the Slayer one notice, with the seat and the last sender, saved with the
        cursor; mail that was handled, or that the Slayer was told of before, gives none.
        Reproduced with the fake clock, in the order of the kept log:
        `a_landing_waits_for_no_mail_and_the_slayer_hears_what_nobody_read`; and with a daemon that
        dies at every point: `a_daemon_that_dies_at_any_point_of_that_tells_the_slayer_once`. It
        costs one more reading of the beads per closing.
      **Decided (please confirm):** the notice goes to the Slayer. Not chosen: a word to the
      sender, as vega 1.0 did, which wakes a session for each; and a landing that waits for the
      mail, which an Arena that is away or a Sentinel that never reads would hold up for good.
      **Open:**
      - A maker's installer that needs more than 45 s in its one command fails each time: the
        harness on a slow line has to be installed there by a person. The remedy would be a command
        that goes on there while the daemon asks after it; nothing here does that yet.
      - The tools of the daemon's own host that come from a release host (the store's tool) are
        still fetched, compared and unpacked in one job of 55 s, as 10i had it.
      - A first clone of a large repository: as in 10i.
      - No Project has a beat during an upgrade: a slow download can cost them ten minutes.
- [x] 10m. **The trust writer changes nothing else.** It read the harness's state file as JSON and
      printed all of it anew: on a copy of a real one, five numbers lost digits and every key moved.
      The file is a program's and a person's. The rule: a writer adds its entry, and every other
      byte stays.
      *How.* `harness-claude/src/json_text.rs`: the text is parsed only to find the place, the entry
      is put there in the layout of the file, and before anything is written the result is parsed
      again and compared with what was read, numbers and strings as their text. Lock, fresh read,
      checksum, replace in one step, read-back and owner-only mode are as before.
      *Left untouched, and the answer says why:* a key on the way that stands twice in one object;
      something else where an object belongs; what is not JSON in UTF-8, among it half a character
      (`"\ud83e"`), which the program can write. Such a file gets no trust until a person looks.
      On another Arena the text is also compared with the checksum taken there: a command's output
      arrives with bytes that are no text replaced, and that would have been written back.
      *The other writers.* `apply` merged `settings.json` and the state file and printed both anew:
      the same fault, fixed the same way. Whole files are fine where the daemon owns them: `CLAUDE.md`
      once a layer declares instructions, a `settings.json` that was not there, the settings file of
      a Session. `drift` writes nothing, but read numbers one off in the last digit and so could
      report a number that is as declared, for good; it reads the nearest number now.
      *vega 1.0.* `set_trust` (`crates/vega-herdr/src/launch.rs`) was the origin of this writer, and
      `plugins/config/src/merge.rs` keeps the order of the keys by a feature of `serde_json`. Not
      reused: the feature holds for the whole workspace, and it keeps neither digits nor layout.
      `tests/real.rs` compares byte for byte now, and that part runs in every check on a made-up
      file. It was not run on a real file since.
      Mutations seen red: the document printed anew, keys sorted, a digit lost
      (`trust_adds_its_entry_and_changes_no_other_byte`, the same for another Arena, and
      `a_managed_key_changes_no_other_byte_of_the_settings_or_of_the_state`); the check of the result
      left out (`the_check_sees_every_change_that_is_not_ours`); a key that stands twice taken; the
      checksum not compared.
- [x] 10n. **The archive for Linux, and a check that was red there.** triton runs Linux and
      the daemon's host does not: nothing built what a Session there needs of maykr itself.
      *How.* The workflow has a second job, `archive`, on a runner for x64 and one for arm64: it
      runs `scripts/release.sh`, unpacks the archive, starts `maykr --version`, and keeps the archive
      and the table for `tools.toml` with the run. Nothing is published.
      *Found on the way.* The check on Linux was red for two merges (10l, 12a) and nobody looked:
      after a push only its arrival was verified. Two tests of the ssh adapter gave the stand-in
      for the far side a group of its own with `set -m` in `/bin/sh`, and the `sh` of Linux
      refuses that without a terminal. The stand-in is now read by `bash`; the command for the far
      side is still read by `/bin/sh`, so on Linux the watch script runs under the shell that would
      read it there. The adapter's code was not changed.
      Rule from now on: after a push to `main`, the result of the workflow is read before the work
      is called done.
      Open: a person fetches the archive from the run and copies it to the daemon's host; nothing
      does that yet. "managed" is still chosen per tool. The browser is in no archive: it runs on
      the Slayer's device, and is built there.

- [ ] 11. **First install.** Daemon on ganymede, triton as second Arena, the central work
      store, maykr as the first Project.
      Exit: scenarios 1 and 10 run live. From here the build tracks itself in beads.
- [ ] 12. **HUD.** Briefing and Inbox in the CLI, then the btui fork on the API.
      Exit: the Slayer steers one Mission from the browser alone.
- [x] 12a. **The browser.** Step 12 before step 11 (Slayer, 2026-12-24). `crates/maykr-hud`, the
      binary `maykr-hud`: a client of the daemon's API and of nothing else. Projects, the beads as a
      tree with detail and log, the work with steering, the Inbox over all Projects, the Briefing.
      The box of step 12 stays open: it needs the install.
      *What the API lacked.* No verb was missing. Two were extended, in three places:
      - `changes --bead <id>`: the history of one bead.
      - `changes` names the last change of the Project, whatever was asked for: where a client that
        follows begins, and whether it is behind.
      - `list --fields steering`: what steering makes of each bead of a list, in one question. The
        browser would have asked once per bead.
      *How it is made.*
      - `maykr-client`, a new crate: the environment, the login of the device and the way to the
        daemon went there from `maykr-cli`. Which token goes with a call is decided once for both.
      - `Source` is the facade of the data layer: an `Ask` goes in, a `Told` comes out. `Hud` is the
        state: keys, clicks, the time and what was told go in, the next ask comes out. It never
        waits and reads no clock. `ui` draws it. Only `terminal.rs` has threads: one for reads, one
        for previews and writes, so a hold does not wait behind a slow read of the browser.
      - It follows by one small `changes` every 2 s for the open Project and every 15 s for the
        others, and reads a Project anew only when something happened in it
        (`a_quiet_project_costs_one_small_question_at_a_time`).
      *The daemon is not there.* What was read is forgotten, in the state and not only on the screen
      (`what_was_read_before_the_daemon_went_is_not_shown_when_it_is_back`); the screen says what is
      wrong and what to do; a text being written stays. An answer that is late for 10 s is said in
      red. The read-only way past the daemon is gone from step 12 and from the manifest, as the
      Slayer decided.
      *Writes.* Each is shown whole, `y` sends it, once. When the answer is lost the browser says
      that nobody knows whether it was done, and does not offer it again. A preview must be read to
      its end; one that is stale is shown anew and wants a `y` of its own.
      *Proof of the exit condition:*
      `the_slayer_steers_one_mission_from_the_browser_alone`: the state and the data layer against
      the engine, the API in memory: Briefing, preview, go, the UAC woken, its question answered in
      the Inbox. And one more scene of the rehearsal,
      `the_slayer_steers_one_mission_from_the_browser`: the same state and data layer over the
      socket of the real `maykrd`, from the go on an idea to the closed Mission.
      *Found while testing:* a preview that came late was shown as the one asked for after it, and
      its `y` would have applied the first (`a_late_preview_is_not_taken_for_another_one`); a new
      line above the selection moved the keys to another bead
      (`what_is_shown_as_selected_stays_selected`); a session's token in the login file was reported
      as a daemon of another version (`a_token_that_is_not_the_slayers_is_no_login`).
      *In the rehearsal, not in the browser:* scenario 1 failed once. The stand-in's coordinating role
      thanked for the mail in its brief, but acknowledged whatever was in its inbox: a Sentinel's
      "is built" that came between the two was never answered, and the landing waited 120 s for a
      session nobody woke. It answers what it acknowledges now.
      The tree, the groups of the work, the asks and the data layer were drafted before their tests.
      So 17 mutations were made in state, data layer and drawing. Four stayed green; with three
      new tests and one made sharper all were red.
      *From beads-tui:* `crates/maykr-hud/README.md` says which parts, `NOTICE.md` has the license.
      Colours, panes, the way of a write and of a preview were adapted; the state and the data layer
      are new, because the old ones follow the store tool and its output.
      **Decided (please confirm):**
      - The name `maykr-hud`, a binary of its own and not a verb of `maykr`: `maykr` is what agents
        call, and it stays free of a terminal library.
      - The browser uses the login file of the CLI: one `maykr login` per device is enough.
      - It does not start inside a session. Every key in it is the Slayer's.
      - Keys. `p`, `w`, `v`, `g`, `h` and `y` mean what they mean in our fork of btui. Changed: its
        `c` cleared steering in the Work view; here `c` is a comment everywhere, `G` takes the go
        back and `H` takes the hold off. Its `d` answered a decision; here `a` answers and `d`
        dismisses. New: `b` beads, `i` Inbox, `l` log, `+` and `-` for a label.
      - Left out of btui: starting a session (the daemon does that), the choice of an agent, the
        update notice (the daemon upgrades tools), sorting and the store tool's own filters, the
        comparison of two revisions, "why is it ready" as a view of its own (the bead says what it
        waits for).
      - Not in the browser, though `maykr` has it: creating a bead, changing a title or a
        description, closing, dependencies, assigning. The brief asked for comments and labels.
      - A new dependency, `ratatui` 0.30.2 with `crossterm` 0.29.0, for `maykr-hud` and for the test
        of `maykrd` that drives it.
      **Open:**
      - It was not used by a person yet. In a pseudo-terminal it was started without a daemon and
        left by `q` and by Ctrl-C; against a real daemon only its state and data layer ran.
      - The install: `scripts/release.sh` packs `maykr` and `maykr-shim` only.
      - The daemon answers one request after the other. A hold does not wait for the browser's own
        reads, but it waits for whatever the daemon is doing.
      - A Project with many beads is read whole after each change in it. That was not measured.
      - No view of the daemon's health, the Arenas or the sessions.
- [x] 12b. **A demo of the browser**, to try by hand before the install: `sh scripts/demo.sh`, with
      the store tool in `MAYKR_TEST_BD`. A real `maykrd` and `maykr-hud` on the stage of the rehearsal,
      in a throwaway directory, with example work in every view. A go starts real sessions with the
      stand-in program.
      - *One stage.* `examples/demo.rs` of `maykrd` includes the rehearsal's own stage and forge, so
        the set-up is written once. `scripts/loopback-only.sh` is the network block of both.
      - *Example work.* The planner's question, its reply and the Mission come from stand-in
        sessions, the notice from the daemon (a bead closed with unread mail). The Briefing is
        written by the Slayer's login, because no role writes one with the stand-in.
      - *Leaving.* The stage has a process group of its own. A Ctrl-C in the set-up reached every
        program of it at first: the daemon was killed in the middle of a call of the store tool, and
        once the directory stayed behind.
      *Proof:* `scripts/demo.test.sh`, run by `scripts/rehearsal.sh` and not by the check: the work
      is there, asked through `maykr`; no process and no directory is left after a normal end, a
      Ctrl-C in the set-up and `--keep`.
      **Open:**
      - The set-up takes about a minute.
      - A stage killed with `kill -9` leaves its daemon behind.
      - Every idea with a go becomes a Mission named "Ship the widget": the stand-in knows no other.

After the MVP: interactive mode, planner and researcher roles, CI in the gate, a second
Project, spend metering, Arena fail-over, role memory, Keycard as a block.

- [x] 12d. **The name is maykr.** Until 2026-12-24 this program was called vega 2.0, its commands
      `vega`, `vegad`, `vega-hud` and `vega-shim`, its homes `~/.config/vega2` and
      `~/.local/state/vega2`, its variables `VEGA2_…`. vega 1.0 owns the name `vega` on every
      host (commands, homes, variables, the status line of the harness), so a first install
      needed either a suffix that is hard to take away later or the end of 1.0 on that host on
      the same day. The Slayer chose a name of its own instead (2026-12-24): maykr. In the game
      the Maykrs are the makers, and VEGA is their Father.
      Done: one pass over the whole tree. Commands `maykr`, `maykrd`, `maykr-hud`,
      `maykr-shim`; crates `maykr-…`; homes `~/.config/maykr`, `~/.local/state/maykr`, the
      login of a device in `~/.config/maykr-cli`; variables `MAYKR_…` (the path of the CLI a
      session is handed is `MAYKR_BIN`); the namespace of a login proof `maykr-login`; the
      marker of a backup place `.maykr-backups`; the key of the first Project in every example
      `maykr`. Kept: every word that means vega 1.0, the paths of its repository, and the
      three homes of 1.0 that the daemon refuses (`.config/vega`, `.local/state/vega`,
      `.local/share/vega`).
      Fourteen tests hung on the name and were changed with it, none of them for a change in
      the program: eight expected `other` or `orrery` before the first Project in a sorted
      list (the expectation was turned, or the second Project got a name that still sorts
      first); three counted the letters of the name (a label of 171 characters, the seven
      letters before a command in a prompt, the first letter of a refused key); one read a
      line from a terminal that is now wider than its 80 columns and prints two lines instead;
      and two name a variable of vega 1.0 on purpose (`VEGA_SEAT`, `VEGA_ACTOR`), which the
      pass had renamed too.
      The repository is renamed with it, on the forge and on disk: `durandom/maykr` (the Slayer,
      2026-12-24). The forge answers the old address with the new one.
      Earlier blocks of this file now say maykr where they were written with the old name;
      where a sentence was about the clash of names it was reworded.
      Follows: the prerequisite "vega 1.0 stopped before the install" is gone, and so is the
      plan to cut 1.0 in a hurry. Both run beside each other until maykr has what 1.0's users
      need.
- [x] 12e. **No login for now.** The Slayer, 2026-12-24, before the first use: the trust model
      needs another look, and until then maykr has none, as vega 1.0 had none.
      Done: `daemon.toml` takes `trust`. `"login"` is the default and is what was built: no
      token is nobody, and the Slayer logs in with their key. `"none"`: a call without a
      token is the Slayer. A token still is what it stands for: a session is its seat, and a
      dead or an unknown token is nobody. So a session, which is always handed a token, still
      does not steer by accident; an agent that takes its token away is the Slayer, as any
      agent was in 1.0. Rules in the prompt hold that, and nothing else.
      Decided: `trust = "none"` and `listen` together are refused. Such a daemon answers the
      socket in its home alone, which is its user's (mode 0600): who reaches it is decided by
      the host. A HUD on another host comes through ssh as that user.
      Decided: nothing of the login was taken out. `maykr login`, the token store and the
      proof stay and are tested; under `trust = "none"` nobody needs them. A logout without a
      token ends no login.
      Decided: the daemon that starts with `trust = "none"` says so in one note.
      Open: the trust model as a whole (who is the Slayer, what a token may do, proof per
      action, more than one human). The one-step login (`b8-login`) waits for that.
      Open: `maykrd check` still asks for `slayer/allowed_signers` and the proof program
      under `trust = "none"`.
- [x] 12f. **Onboarding a Project from its checkout.** The Slayer, 2026-12-24: a new Project is
      onboarded from an agent session opened in its directory, as `/vega uac` did in 1.0, with
      the guide in the CLI and no global skill for now (1.0 still owns the skills directory).
      Until now a Project took three hand-written files, `maykrd init --project` and
      `maykr project add`.
      Done: `maykr onboard`, a command of the Slayer. Run in a checkout it reads, with `git`,
      the name of the repository, the address of `origin`, its main line, and which files
      hint at a check (`maykr_client::checkout`). Without `--apply` it asks the daemon nothing:
      it prints what would be declared, what is missing, and the command line that declares
      exactly that, every part named. With `--apply` it sends the new verb `project_declare`:
      the daemon writes `forge.toml`, `gate.toml`, the shipped `limits.toml` and the shipped
      roles, each only where no file is, and adds the Project. The answer lists every file
      as written or kept.
      Decided: the check is never guessed. The checkout only says where to look; the agent
      chooses the command with the Slayer and names it with `--check`. It is one command
      line, run as `/bin/sh -c <line>`, with a time limit of 1800 s unless named.
      Decided: the key is the name of the repository (the last part of the remote), in
      lowercase, and the directory's name only without a remote: a worktree's directory is
      named after its branch. A name that is no key is said, not bent.
      Decided: the remote is declared as the checkout has it. What the checkout can fetch,
      the daemon on the same host can. The repository on the forge is read from the address
      (`https://`, `ssh://`, `user@host:path`); a path on this host names none.
      Decided: the gate of a declared Project gets the `path` of `tools.toml` as its `PATH`
      and the home directory of its own Arena as `HOME`, and nothing else: the daemon knows
      both, the one who declares does not. Without `HOME` most programs a check runs stop
      (found with a Go project on the day `onboard` was first used: the build cache has no
      place). Decided (please confirm): `HOME` is no secret, and what lies under it the
      check could read by its path anyway.
      Decided: a declaration that is wrong (no remote, a credential in it, no check, no
      time) is refused before a file is written. A Project that is declared and cannot be
      added (the remote does not answer, no work store) is taken back: the files this call
      wrote are removed, the ones it found stay. Otherwise the next try would keep a wrong
      file.
      Decided: `maykrd init` is no longer the only writer of the configuration tree. Both
      write only when the Slayer asks and never change a file that is there.
      Open: the session that onboards becomes the UAC of the Project (the Slayer,
      2026-12-24). Not built: a session the daemon did not start has no seat, so no mail
      pointer reaches it. A Rex terminal names itself (`REX_BLOCK`), which is how the daemon
      can find it.
      Open: `maykr guide`, the guides in the program as `vega skills` had them, and a stub
      skill once 1.0 no longer owns the harness's skills.
      Done, package `newproject`: a repository becomes a Project from the browser. `n` asks for
      a path on the Arena; the daemon looks at it and proposes key, remote, base, Arena, old
      beads, harness and yolo; `y` opens an onboarding session in the checkout, which follows
      `maykr guide onboard` with the Slayer. The same from the shell: `maykr onboard open <path>`,
      `maykr onboard close <key>`. `x` among the sessions ends one. The Slayer, 2026-12-26: the
      browser only takes a path and a few settings; most of the onboarding is done in a session.
      Notes: `docs/build/newproject.md`, `docs/port/newproject.md`.
      Decided: the onboarding session holds no seat. Its commands are the Slayer's, as in an
      agent opened by hand. With a trust model every step of it that only the Slayer may do
      becomes a confirmation in the HUD.
      Decided: the Project comes to be only by the session's `maykr onboard … --apply`. Until
      then the daemon keeps one record of the session and nothing else, and a session that ends
      leaves nothing.
      Decided: one function looks at a checkout, for `maykr onboard` and for the daemon (facade
      `Checkouts`, adapter `checkout-git`). It runs no program of the repository and writes
      nothing. It refuses the clone and the worktrees of another Project, the daemon's own
      state, a repository whose settings put its files elsewhere, and an address with a secret.
      Decided: the session ends with its last step, `maykr onboard close <key>`.
      Decided: the key proposed is what the ids of the old store begin with, read from its
      files. Where it differs from the key, the session settles the key with the Slayer before
      anything is written.
      Decided: every `maykr` command of the session has the rights of the Slayer. So without
      yolo its harness asks before each one but the guides, and a harness that cannot ask is
      refused without yolo.
      Decided (please confirm): fourteen points, in `docs/build/newproject.md`; the review
      says yes to each, with ten seconds for the look on the daemon's own host.
      Open: with yolo only the guide and the guard stand between the session and everything
      the Slayer can do with `maykr`, and it pushes with the Slayer's own `git` credentials.
      Open: the daemon answers nobody while it looks: usually a tenth of a second, five
      seconds more where a remote is silent, ten at most on its own host and 45 on another.
      Open: the record of a session on an Arena that is no longer declared cannot be closed; a
      repository that is a Project already under another key is not recognised; the checkout
      stays trusted by the harness after the session.
      Open: a group of repositories under one coordinator, the hosts a Project may run on
      beyond the Arena of each role, and schedules.
      Open: no real harness and no second host ran it.
      Mended before the landing, after a run on Linux: a remote that never answered left the
      helpers of `git` behind, which wait for the remote and not for the `git` that asked.
      The look ends what the question started with it now. A test asks through a stand-in
      with helpers of its own, so the host of the build sees it too.
      Open: with a stand-in whose helper kept the pipe of the answer open, the look of the
      unmended script did not come back for five minutes on the bench of the tests. Whether
      the daemon's own limit cuts such a look off was not tried.
      The rehearsal covers `onboard` with the real work store and an old store now (scene
      `the_slayer_brings_a_repository_in_and_its_onboarding_session_does_the_rest`).
- [x] 13. **Port from vega 1.0, first bundle.** The Slayer, 2026-12-24: port as much of
      vega 1.0 as is worth it, with many agents at once. Each piece was designed, cut by a
      critic, built test-first on a branch of its own and then attacked by a reviewer. What
      each piece does, what was decided, what waits for the Slayer's yes ("Decided (please
      confirm)") and what only the real world can show stands in `docs/port/<piece>.md`.
      In this bundle:
      `guide` (`maykr guide`: the guides are in the program),
      `seat` (a session opened by hand takes the UAC seat and gets the pointers),
      `open` (`maykr seat open`, `u` in the browser: the daemon opens the UAC's session;
      real yolo for it when the role file says `yolo = "opened"`, the Slayer's decision),
      (since package `surfaces`: `maykr open uac`, `o`),
      `secrets` (sealed values on the daemon's host, `maykr secret list|set|run`),
      `arenas` (a second Arena; who a call without a token is depends on the way it came),
      `watch` (`maykr session list|show`: what runs and its last screen),
      `alarms` (alarm intake as beads),
      `browser` (the agent's browser as a tool),
      `adopt` (the old beads of a project, once, from an export file),
      and the home of the daemon's user for the check of a declared Project.
      Decided at the merge: under `trust = "none"` a call without a token is the Slayer only
      when it came by the socket in the daemon's home; over the network it is nobody.
      Open: `maykr session list` does not show a seat taken by hand (done since, `maykr-17i.7`);
      the guides name none of the commands of this bundle; an adopted bead may bring the label `alarm`.
      Open: nothing of this bundle ran with the real harness, a second host or a real secret.
      The points under "Decided (please confirm)" of each piece wait for the Slayer.
- [x] 14. **Port from vega 1.0, second bundle.** Built and attacked as the first; the notes are
      in `docs/port/<piece>.md`. In this bundle:
      `history` (look back at what was done, by Project, bead or seat),
      `notify` (the Bell: a decision that waits and that nobody answers rings the Slayer's
      phone through a program the Slayer names, twice at most, never in the quiet hours;
      `maykrd ring` tries it),
      `service` (`maykrd service`: the host's own job runner starts the daemon at login and
      again after a failure),
      `orchestration` (`maykr waits` and the watch: a session that went silent, an owner who
      waits for a bead long closed, work that was given up and a brief nobody fetched now
      wake a seat or tell the Slayer; four rules more in the default set).
      Decided at the merge: the four new rules stand before `alarm`, then `gate`, and
      `landing` stays last. A closed decision is no longer in the Inbox, so it does not ring.
      Found by the rehearsal at the merge and mended: a session that asked a question and
      then reported that it waits for the answer was refused when the Slayer had answered a
      moment before (a wait for a closed bead), so it never ended. Such a wait is taken while
      the answer has not reached the seat.
      Open: the same moment with `maykr report waiting --slayer` is taken, and still tells the
      Slayer that nothing of it is in the Inbox; `maykr ask` hints `--bead <decision>` where
      the role files say `--slayer`.
      Open: the notices and `maykr waits` do not name `maykr session show <seat>`; history
      by a seat does not show that seat's silence (the timer carries no seat).
      Open: nothing of this bundle ran with a real phone, the host's real job runner or the
      real mux. The points under "Decided (please confirm)" of each piece wait for the Slayer.
- [x] 15. **Port from vega 1.0, third bundle, and the shared file code.** In this bundle:
      `build-settings` (no build is incremental, debug information is packed, and the check
      looks for loose object files, so a full build in many worktrees does not fill the disk),
      `config` (`maykr-statusline`: one line for the foot of the terminal, a third program in
      every release, named by the shipped harness configuration; details and what was left
      out in `docs/port/config.md`),
      `tiers` (a role names a tier, flagship, balanced or budget, or a model; the harness
      profile says in `[tiers]` which model each tier is; a `tier:` label on the bead of the
      seat wins; details in `docs/port/tiers.md`),
      `files` (`crates/adapters/harness-files` holds what every harness adapter does alike
      with a file of a host: lock, replace in one step, set a key and change no other byte,
      own an instruction file whole, find the checkout of a directory; `harness-codex` and
      `harness-pi` are there as shells that refuse every plan, and the names check knows
      `codex` and `pi`; details in `docs/build/files.md`).
      Decided at the merge: a session the Slayer opens starts on the model its role names, as
      a summoned one does. A summon that stood at the cap and is then stopped by its tier
      label no longer counts as waiting for a place.
      Decided at the merge: the test that a stopped check leaves no process behind waits up
      to thirty seconds for the system to take the killed ones away. At a load above twenty
      the full check was red twice on a sound tree.
      Needs a hand on a home set up before: `harness/claude.toml` gets `[tiers]` with all
      three lines at its end, and `statusLine` inside `[managed]`, between the stop of the
      old daemon and the start of the new one (`docs/port/tiers.md`, `docs/port/config.md`).
      Without the table `maykr onboard` answers `unavailable` and names the file.
      `[held]` as it is in the shipped file comes with them, before anything is written on a
      host. Without that table maykr writes no settings there.
      `maykrd drift` prints the table that an older file lacks.
      Open: the look for loose object files is red after a build that was killed in the
      middle, until `cargo clean`; nothing of `build-settings` ran on Linux before the CI.
      Open: `ci` (the Gate asks the forge's own checks) is built and not in: two things it
      takes for granted are not yet read off a real answer of the forge.
      Not built, by the Slayer's word: `janitor` (a repository of its own), `review`.
      Open: nothing of this bundle ran with a real model on a tier or the real harness.
- [ ] 16. **Tabs, any harness, and the HUD as the place to steer from.** The Slayer,
      2026-12-25. What is decided, before the first piece is in:
      1. A Project is one session of the mux and every agent of it is a tab there.
      2. The mux shows another session only when the Slayer asks for it. Which of the
         Slayer's apps follows is a setting; without it all do.
      3. One opener for any role replaces `maykr seat open`. By hand: `uac` and `pm`.
      4. The harness and yolo are chosen at the opening, with defaults from the role file.
      5. The HUD shows every session the daemon knows and is where the Slayer goes from one
         to the other. A short choice is a floating box, long reading a page of its own.
      6. A codex Sentinel runs without the harness's own brakes, as in vega 1.0.
      7. The daemon knows per host and per Project which harness, and for pi which
         provider, may run. Both must allow it.
      8. pi has no permission system of its own. That weaker limit is accepted.
      9. The guard against destructive commands of vega 1.0 is built in, with its tool. The
         Slayer decided this knowing the rider of the tool's licence.
      10. The instruction files of a host name neither vega nor maykr, and the daemon
          manages them. Now, not when 1.0 ends: both programs run side by side, and vega 1.0
          is changed where that needs it. This overtakes point 1 under "Left out" in
          `docs/port/config.md`.
      11. A settings file two programs write is shared by keys: each owns its keys and
          leaves the others.
      12. How hard a model thinks stands in the tiers table beside the model.
      13. The tests must be fast: a quick check for every change, and the slow runs against
          real tools only before a landing.
      14. What the Slayer asks for is begun at once, beside what is still landing.
      The order of the pieces: `held`, `codex`, `core`, `rules`, `iface`; then `mux`,
      `daemon`, `surfaces` and a rehearsal, then the first install with tabs; then `guard`,
      `room`, `effort`, `allowed`, `pi`.
      Done, package `core`: the Mux facade the rest builds against, its contract (34 cases), its
      fake, and today's adapter keeping to it. Notes: `docs/build/core.md`.
      Decided: a stopped session is absent at once and in no list. The mux keeps no record that
      it was stopped; the daemon knows. What is listed as ended ended by itself, and only of
      that the tick keeps the newest 8. This overtakes what steps 6 and 8 say of a stopped
      session and of how a session ended.
      Decided: `Mux::switch_to` brings a session before the human. It is for an action a person
      just took and is called by no rule and no tick. `Yes` names the apps that show it, `No`
      says why none does; neither changes the session. `No` comes within two seconds and is no
      error, so an app that does not react never makes an Arena count as away.
      Decided: a seat the Slayer took by hand is not gone to.
      Decided: the name of a seat for people is `SeatAddress::title`: `uac`, `sentinel tb-12`.
      Decided: no verb closes a terminal that a person opened beside a session. What is left to
      them loses the label, so one id has one session on the server too.
      Open: until package `daemon` a stopped session leaves its directory for good. So nothing is
      installed before it is in.
      Open: `daemon` removes that directory at the stop, and the name of the conversation with
      it. A session that is to resume one needs the name kept per seat.
      Done, package `held`: a profile names the keys that others hold. maykr and vega 1.0
      share the settings files of the harnesses, split by keys. `[held]` in the global profile
      names the keys of the others, by owner; such a key is neither written nor drift on a
      host, and a Session still gets what is declared for it. A key has one owner and lies
      neither above nor below a declared one. maykr writes no settings of a host whose
      profile does not have the table; an empty one says that nobody else writes. The shipped
      profile names nine keys: eight of vega 1.0, and `hooks`. Notes: `docs/build/held.md`.
      Decided: the text of a host's instruction file is apart from the instructions of a
      Session: it is in no profile file and reaches no Session, and the `instructions` of a
      profile reach no host. The file is owned whole once a text for the host is declared, and
      left alone otherwise. The first write leaves what was there as `<file>.before-maykr`
      for good, an empty file where there was nothing.
      Decided: drift is every managed key that is missing or changed, every default that is
      not set, and every key no layer declares and nobody holds, named without its value.
      Decided: a link that leads nowhere in place of such a file is an error and stays. A
      link in place of a file that others write into stays, and the file it leads to is
      written. Before the first write everything is read and the lock is taken.
      This overtakes what step 9 says of the take-over, of drift and of hooks nobody declared;
      the contract of the configuration has 23 cases.
      Open: whoever deletes `.before-maykr` gets a new one at the next write, and that can
      hold maykr's text. On another host a link is still replaced by a file.
      Done, package `mux`: the rex adapter keeps the sessions of a Project as the tabs of one rex
      session, and shows a session to the human. Notes: `docs/build/mux.md`.
      Decided: a session of maykr's is one terminal, in a window of its own, its tab, in the rex
      session that carries the name of its Project. The label of the terminal is
      `<namespace>@<mark>/<summon id> <bead>`; the mark is eight hex digits of a sum over the id
      of the server's instance. The label of the window is the title of the seat. Only the label
      of the terminal is read back. This overtakes what step 8 says of one rex session for every
      session, of its label and of the instance label.
      Decided: the session of a Project is found by its label, which must be the Project key sign
      for sign. Of several, the one that holds a terminal of the mux, else the first listed. One
      that a person made is used as it is.
      Decided: a start makes the tab first and only then closes what an earlier session left
      under the id. The adapter destroys no session of rex and closes no window: a stop closes
      the terminal it made, by its id, and the rex session stays, also empty. This overtakes
      "loses the label" under `core`, and what step 8 says of the order of a start.
      Decided: a terminal of the earlier form (its label is exactly `<namespace> <id of the
      instance>`) stops every verb that looks until a person closes it, and the refusal names it
      by its label and by what rex calls it. A label that only begins so stops nothing. Nothing
      reads the old form.
      Decided: which apps go to a session is a setting of the mux, a list of app labels. Nothing
      set: every connected app. A named app that is not connected is an answer, not an error. An
      app went when it answered the request and did not refuse; what it shows cannot be read
      back, so a surface says "asked". A switch answers within 1.5 seconds; cut off, it says no.
      Decided: with an app open nobody can tell who looks at a session: `attached` is unknown,
      said by nobody. This overtakes "an `app` client is a human: yes" in step 8.
      Decided: the adapter follows no Arena, and `follow.rs` is gone. This overtakes what step 8
      says of `rex events`.
      Open: no real app was asked yet. The eye checks are in the notes.
      Open: a tab or a rex session that a person closes in the app runs on, hidden, for a minute
      (rex 1.0.1; ten by the documentation of a later one). The mux says "absent" for its agents
      then and cannot stop them; a test holds this. The daemon must not take "absent" for
      "ended" inside that time.
      Done, package `iface`: what a surface and the daemon say to each other about opening a
      session and going to one, the final role file, and the one place that says which harness
      may run. The wire is closed for the first install. Notes: `docs/build/iface.md`.
      Decided: the Slayer chooses harness and yolo each time he opens a session. What he leaves
      out is what the role file says.
      Decided: what the daemon starts by itself runs without checks only on a harness that the
      role file lists by name (`[harness] yolo`). The shipped Sentinel lists codex, no other role
      lists one.
      Decided: a role can be opened by hand when its file has the table `[open]`. Shipped is the
      UAC's. The old line `yolo = "opened"` is refused by name, and the refusal says what to
      write instead. The table is refused on a role with a seat per bead.
      Decided: `openings` says what can be opened and asks no mux. `session_switch` goes to a
      session and changes nothing about it. An opening goes there by itself. That no app shows
      it is part of the answer and no error.
      Decided: which harness may run is said by one function (`maykr-daemon/src/allowed.rs`),
      once per role when the files are read. The opener, the launcher, the browser and `maykrd
      check` go by that answer.
      Decided: the daemon opens no Project with a role whose own harness may not run.
      Needs a hand on a home set up before: `roles/uac.toml` of each Project loses the line
      `yolo = "opened"` and gets `[open]` with `yolo = true` as its last table, between the stop
      of the old daemon and the start of the new one.
      Open: the coordinating role alone is opened until package `daemon`. The command line and
      the browser ask for the role `uac` by that name until package `surfaces`.
      Done, package `rules`: a person sees how a host differs and puts it right. `maykrd drift` looks at claude, codex
      and pi. It names what differs, what others hold, and what nobody declared. `maykrd apply` writes the rows of the
      first table and nothing else. Notes: `docs/build/rules.md`. Who owns what beside vega 1.0, and the steps on a
      host: `docs/port/beside.md`.
      Decided: the instruction file of a host is one text of the configuration, byte for byte: `instructions.md`, or a
      harness's own `harness/<name>.md`. A text that names a product of ours, or is empty, is refused with its line, and
      then nothing is written on any host. maykr writes no text itself: `maykrd check` has the command that makes a file
      its own source.
      Decided: `maykrd check`, `maykrd drift` and `maykrd apply` never show a text of a host, whoever declared its key.
      They count lines and the entries of a table that go.
      Decided: a write leaves the mode of a file as it is, and is refused where another user owns the file.
      Decided: `[held]` stands in the global file alone. In a file of a Project or a Role it is refused, and that file
      is named.
      Decided (please confirm): `maykrd apply` ends with 1 as long as anything is left, and is refused inside a Session.
      Decided (please confirm): a layer that is a link leading nowhere stops every Project that reads it, at the next
      start of the daemon. `maykrd check` names it.
      Open: on another host nothing is written yet (package `far`).
      Open: `[held]` counts for every host, so a settings file is taken whole when vega 1.0 has left the last one.
      Open: when nobody holds `hooks` any more, `maykrd apply` takes every hook of a host. Which of them maykr declares
      then is to be decided before the line `"others"` goes.
      Done, package `codex`: the harness adapter for codex. It plans a start as the normal
      terminal program, with every setting as an option and no file; trusts the directory before
      the start by one entry at the end of `config.toml`, under the lock of vega 1.0; keeps the
      settings of a host by the rules of `held`; and checks a version by trying every command line
      a role can give, offline. Nothing calls it before `room`. Notes: `docs/build/codex.md`.
      Decided: a codex session without a shell runs in the program's own sandbox with the network
      on, since the socket of the daemon is closed without it. One with a shell has no sandbox. No
      hook runs until `guard3`.
      Decided: what codex cannot be given for one session (a skill, a plugin, a hook, a trusted
      directory) is refused.
      Open: no session of the real program was started. What it has to show is a list in
      `docs/build/codex.md`.
      Found in the review and mended: a repository the Slayer trusts could open any path to a
      role that only reads, and three places could put a directory before the shims. A session
      gets a sandbox under a name nobody can guess, and its `PATH` lies over all others. The
      adapter of claude no longer trusts a repository that lies around the home.
      Open: a role without `web` on codex still reaches the network; other variables of a
      session can be set by `~/.codex/.env`; the servers and rules a repository brings load.
      Done, package `fast`: the check has two tiers and a gate (the Slayer, 2026-12-25: the
      tests must be fast). `sh scripts/check.sh` is the everyday check, `--full` runs every
      test and is what CI runs, `sh scripts/gate.sh` runs the full check and both rehearsals at
      once. The files of the tests lie on a volume in memory. Notes: `docs/build/fast.md`.
      Decided: one mark, `#[ignore = "full check: <why>"]`, and only on a test that runs a real
      tool, waits for seconds or starts hundreds of processes. The check names at its end every
      test that did nothing because its tool is switched off.
      This overtakes three calls named in earlier steps: "the check is `sh scripts/check.sh`"
      is the everyday check now; the run on a second host (`MAYKR_TEST_REX_SSH`) needs
      `--full`; `cargo test -p maykr-exec-ssh --test real` needs `-- --include-ignored`.
      Open: nothing of the volume in memory ran on Linux before the CI. No check notices a
      mark that was forgotten. `maykrd check` calls a backup "shipped never" while its first
      copy is still on its way, so the rehearsals stay on the disk. (Mended, package `fewer`.)
      Mended after the first CI run: the test of the build settings names the mux tool itself,
      because the CI switches it off and the gate refuses that. The volume in memory runs on
      Linux.
      Done, package `surfaces`: the Slayer chooses what he opens, sees every session and goes
      to any of them, in the browser and in the shell. Notes: `docs/build/surfaces.md`.
      Decided: `o` in the browser opens a box with the role, the harness and yolo, as the role
      file proposes them; `y` opens it. `u` is gone. `maykr open [<role>]` takes the place of
      `maykr seat open`, whose error names it. There is no alias.
      Decided: the view Sessions (`S`) has every session the daemon knows, of all Projects.
      Enter goes there, and so does `maykr session switch`. The view is asked for when somebody
      looks and never by the clock. Its title says how old it is and what is missing in it.
      Decided: a surface says which app was asked, and never that it shows anything. That none
      was is an answer with its reason, and exit 0.
      Decided: what lies over a view is a floating box, and fills the screen only on a small
      terminal. The view beneath stays where it is.
      Open: for a browser that is always open the list of the sessions could be asked for when
      its terminal gets the focus. Esc does not leave the box while an opening is on its way.
      The Slayer has not yet confirmed the seven points of the note ("Decided (please
      confirm)").
      Done, package `daemon`: the daemon uses the tabs and the opener. Notes:
      `docs/build/daemon.md`. It landed together with `surfaces`: two tests of the surfaces
      are red on either alone.
      Decided: every role with one seat for the Project whose file has `[open]` can be opened
      by hand. Shipped are `uac`, proposed with yolo, and `pm`, proposed without. A seat is
      taken by hand for the coordinating role alone.
      Decided: where a session the daemon started by itself is at work on the seat, the
      opening starts none and goes there. It stays the daemon's and ends with its report.
      Decided: a tier is what the harness that starts says it is. The model a role names
      counts on its own harness alone. The ledger holds what the Slayer chose for an open
      session.
      Decided: a stop removes the directory of the session, on every host. One that ended by
      itself keeps it until it is forgotten; three such are kept in each Arena. A link that
      stands where the directory was is removed and not followed.
      Decided (please confirm): a session that is gone without a stop of the daemon's may run
      on. Its seat gets no other for 90 seconds (`HIDDEN_FOR`), counted by a clock that does
      not jump, from the first look that missed it. Then it is stopped once more and is over.
      The ledger holds which sessions run, and a stop is written there before it is made.
      Decided: an Arena that was reached and does not list its sessions is not away. Its
      reason is in the log and in `maykr waits` at once, and in the Inbox after a minute.
      Decided: which apps are asked to show a session is the line `apps` in `daemon.toml`.
      `maykrd check` prints it with the apps that are connected.
      Decided (please confirm): the check asks the mux of the daemon's own host. That it does
      not answer or does not list is a problem, and the check ends with 1.
      Decided: every host is asked for the one program of a start before anything is made for
      it.
      This overtakes: "the tick keeps the newest 8" in steps 8 and 16 (3 now); "a session
      that ended without a receipt counts like one that is certainly absent" in step 6, for
      a session that is absent; "the files go when the mux forgets the session" for a session
      that was stopped; the open point of step 8 on a start whose program does not exist;
      and the open points of `core` (the directory of a stopped session), `mux` (a tab that
      a person closes) and `iface` (the coordinating role alone is opened).
      Needs a hand on a home set up before: `roles/pm.toml` of each Project gets `[open]`
      with `yolo = false` as its last table. A `[tiers]` table with a tier missing in
      `harness/claude.toml`, beside a role that names another harness, now refuses the
      Project: `maykrd check` before the daemon is started anew.
      Open: no answer says how an open session runs, though the ledger holds it. The notice
      about a program that is missing says "was started 3 times" and names no program; only
      the log does. A role that is moved to another mux of the same host while its session
      runs gets a second session after the wait, and the directory of the first is removed:
      stop the role's sessions before such a change. A jump of the clock while no daemon
      runs is not seen. The wiring of the steady clock in `maykrd` has no test. The Slayer
      has not yet confirmed the seven points of the note, the 90 seconds among them.
      Mended after the CI run of that landing: the test of the forge stand-in asks for five
      seconds whether its port is free again; one try was red once on Linux and green on the
      second run of the same commit.
      Done, package `rehearse`: the rehearsal and the demo play the opener, the list of all
      sessions, the way to one, and a tab a person closes. Notes: `docs/build/rehearse.md`.
      What a person does before the first install with tabs: `docs/port/tabs.md`.
      Decided: the files of an old home are changed by `scripts/before-tabs.sh`. It has
      tests of its own (`tests/before_tabs.rs`), and the rehearsal runs it on a home of
      before, which `maykrd check` passes afterwards. It ends at once when a daemon runs
      over the home, keeps a copy of the configuration, changes each file in one step, and
      names every file it changed with the old value of `yolo` and the new one.
      Decided (please confirm): a role file of the UAC that never had the line `yolo` gets
      `yolo = true` from the script, as `docs/build/iface.md` says; until now such a UAC
      asked. The other way is one word in the script.
      Decided: whoever asks whether a process is left asks for its beginning or its program
      too, never for its number alone. On a busy host every number is given out again
      within two minutes.
      Open: the twelve looks at a real app, the script on a real old home, and the run on
      two hosts. No scene has a second harness to choose: the daemon knows one.
      Done, package `guard1`: the guard is there and nothing asked it yet (`guard2`, below,
      wires it). `Guard`
      (`maykr-core/src/guard.rs`) judges a command before it runs: a go, a no with another
      way, or no answer, which is a no. `crates/adapters/guard-dcg` asks dcg 0.18.1 by the
      rules in its `guard.toml`; the daemon places the tool by checksum. A harness runs
      `maykr-shim guard <tool> <directory>`; exit 0 is the only go. Notes, and what the guard
      does not see: `docs/build/guard1.md`.
      Decided: the adapter asks the tool about more than one text of a command, and reads
      what a shell is handed by `<<`, by a file written before, or behind another program.
      The tool alone let 1,442 of 8,000 agent-style scripts with a destructive command go;
      the adapter lets none of them go, and refuses 64 of 8,000 harmless ones (the tool
      alone: 393).
      Decided: only an answer of the version the adapter knows, about this very command,
      counts. The version stands in the adapter and in no configuration. Without the tool
      the tests that need it fail (`MAYKR_TEST_DCG`; `skip` leaves them out and names them).
      The names check knows `dcg` as a backend name.
      Decided (please confirm): a file inside the worktree may be written over by its whole
      path; what stands behind `maykr secret run … --` is judged by itself; PowerShell is
      refused; `maykr` counts as plain only in its exact form.
      The licence of the tool is the "MIT License (with OpenAI/Anthropic Rider)": it gives
      no rights to those two companies, their affiliates and whoever acts for them, and
      forbids making the tool available to them. maykr does not hold or pass on the tool:
      the daemon and the CI fetch the maker's release by checksum. That maykr uses it is the
      Slayer's decision (2026-12-25), taken before anybody had read the text of the rider,
      and said again with the rider known (2026-12-26).
      Open, for the Slayer: the rule
      `core.filesystem:redirect-truncate-dynamic-path`, which makes most false alarms
      (builder and reviewer recommend `let`); the groups of rules that are off (`strict_git`,
      containers, databases, clouds and others, listed in the note).
      Open: what the guard does not see (`make reset`, a script fetched and then run, words
      that come from elsewhere; the list is in the note). Nobody ran the Linux build of the
      tool before the CI.
      Done, package `guard2`: the guard is asked before every command of every Session the
      daemon starts with claude, whatever the role and in yolo too. `Ask::guard` holds the
      words; claude runs them as a `PreToolUse` hook that blocks on every failure. claude
      must be 2.1.295 or newer for that, and a start asks. `guard.toml` says what is
      stopped, for all and per Project; without it the shipped rules count. The daemon
      places the tool (`maykr tool upgrade dcg`) and, before every start, tries the very
      words of the hook on the Arena: `git status` must go and `git reset --hard` must not,
      or nothing starts. A seat taken by hand has no guard. codex and pi follow (`guard3`,
      `pi`). Notes: `docs/build/guard2.md`; for the owner of a host, with the steps from
      the tabs version to the guard: `docs/port/guard.md`.
      Decided: a profile that names `disableAllHooks`, or a variable that switches hooks
      off, is refused, and so is a hook of a layer the program would not read. A
      `guard.toml` that cannot be read is an error, never the shipped rules. The directory
      of a Session's rules is made anew at every start.
      Decided (please confirm): `"core.git:reset-hard" = "let"` is refused, since the trial
      before a start needs that rule; a harness refuses to plan a Session without a guard;
      only a running daemon places the tool, so after the programs are put in place no
      Session starts until `maykr tool upgrade dcg` has run, and `maykrd check` names it.
      Open: no real claude was seen asking the guard (`harness-claude/tests/real.rs` was
      not run), nor the refusal arriving in one. The daemon's own placing of the real tool
      was tested with a stand-in. A Session started before the guard has none until it
      ends. A new `maykr-shim` put in place while a Session runs can get that Session a no
      to almost every command until it ends. A link between the worktree and the home is
      not seen. What gets past the hook: commands a skill runs while it loads, a layer's
      hook that rewrites a command after the guard judged it, managed settings of the host
      that switch hooks off.
      Done, package `pieces`: old beads come over from a store of any size, in ordered
      pieces, and the store is cleaned after each import. `--from-store` (`maykr project
      adopt`) and `--adopt-from` (`maykr onboard`) have the old tool make the file. Notes:
      `docs/build/pieces.md`; for the Slayer: `docs/port/adopt.md`.
      Decided: the daemon keeps nothing between two pieces. A stop leaves whole pieces, and
      the same command brings the rest.
      Decided: the CLI may run the old tool for the Slayer, with a closed environment. The
      daemon never does, and a session may not have it done.
      Decided: what the store cannot take, and an export of a store maykr keeps, is refused
      before anything is sent.
      Open: the first adoption of a real store. Whether a piece is two seconds instead of
      three (above ten seconds a commit in a Session goes through unasked). One run of the
      kill test once ended a bead short and nobody could make it happen again; the reader
      now stops an export that names a bead twice, and the kill test stays to show it.
      Mended after the CI run of that landing: on Linux an interrupted export left the old
      tool running. The watcher ended its group with `kill -KILL -- -<group>`, and the
      shell of that system takes no `--` behind the short form of a signal; it is
      `kill -s KILL` now. A test runs the watcher in every shell the system has, so the
      host of the build sees it too.
      Mended after the CI run of `answer`, which showed two faults of this package. The
      watcher took the directory away as soon as the old tool had ended, now and then before
      the caller had read the file: "the export is empty", and nothing came over. It waits
      for the caller now. And the kill test ended a bead short once more, this time with the
      reason in its answer: the tracker had got the id `shop-170` by chance, so the old bead
      of that id was named as taken and stayed behind, as decided. The test's old beads have
      ids now that the store never makes.
      Done, package `hudhome`: the daemon keeps one standing HUD on its host, in the session
      `hud` of the mux (the Slayer, 2026-12-27: to start the HUD is maykr's business). After
      `q` the installed version starts again; a HUD that runs says when a new one is there.
      `maykrd hud` goes to it, `hud = false` in `daemon.toml` switches it off, `maykrd check`
      tells how it stands. Notes: `docs/build/hudhome.md`; for the owner:
      `docs/port/hudhome.md`.
      Decided: the daemon never starts the mux's server for it. It waits until one is there.
      Decided (please confirm): the seven points of the note. The HUD is on without a line in
      the configuration, and other tabs in the session `hud` do not matter.
      Open: the change from the hand-made loop at the installation, and its return after a
      restart of the host.
      Seen in the real world on 2026-12-27, on the daemon's host: `o` and `y` in the HUD
      opened the UAC and the app went to its tab; a real claude (2.1.358, with yolo) asked the
      guard and got the no to `git reset --hard`. That closes the open point of `guard2` on
      both, and the jump among the twelve looks of `docs/port/tabs.md`. The session that builds
      maykr took the seat of its UAC by hand.
      Decided (Slayer, 2026-12-27): no Sentinel of maykr starts on the daemon's host. triton is
      in the configuration as an Arena, with the mux's server as a service of its account. What
      a first Sentinel there still needs is the bead `maykr-4j0`. From here on new work is on
      beads in maykr itself, and this plan gets what landed.
      Done, package `answer` (Slayer, 2026-12-31): a question is kept on a bead, settled in the
      session, and its answer goes back to the bead: `maykr decided <decision> --option ... --why
      ...`. An agent that has a question in the middle of its work asks with `maykr ask` and goes
      on with the rest; when the Slayer sits at a session, it brings the open ones up one by one.
      Decided (Slayer): no hook reads the answer from the dialog; the models are trusted to write
      down what was said. Who wrote it down stays on the bead (`noted-by`), and the change is the
      agent's, never the Slayer's.
      Decided: a command of its own. `maykr answer` stays the Slayer's, and the entry `answer`
      stays closed to every other write of an agent. The seat that asked writes it down, or the
      coordinating role for any seat, since the session of a Sentinel may be long gone; then a
      comment tells the seat that asked, and wakes it. A decision is no go.
      Looked at in vega 1.0: `crates/vega-uber-msg` has hooks keep every input of the Slayer, and
      an answer names the line it comes from. Not reused: the Slayer wants no hook.
      Done, package `interactive` (Slayer, 2026-12-31): whoever opens a session chooses whether
      they talk with it: `maykr open <role> --interactive on|off`, a line of the box in the HUD,
      and `interactive` in the table `[open]` of the role file for what is proposed. Without the
      line it is off (Slayer). The shipped UAC says on, for it is whom the Slayer works with; the
      shipped PM says off. Off means that it works alone: no question dialog, no question for a right it
      does not have, and what it asks goes on a bead. A session the daemon starts by itself is as
      before: nobody sits there.
      Decided: with interactive off the harness claude is started without the tool of its
      question dialog, in yolo too. That is an option at the start and no hook.
      Seen on 2026-12-31: a PM asked in its dialog and put nothing on a bead, for a mail from the
      prototype of the HUD had told it to settle things in its window. So the first instruction
      begins with that rule now, and says that it holds also when a mail says otherwise.
      Looked at in vega 1.0: `vega mux spawn --headless|--headed` is the same choice, and its hook
      `ask-parent` stops the dialog of a headless one. The choice is reused, the hook is not.
      Done, bead `maykr-98t`: a head that was reported done and does not arrive at the gate waits
      in silence no longer (`maykr-engine/src/arrival.rs`). The seat that reported it is woken
      with what did not arrive, in the words of the gate; `maykr waits` shows the reason.
      Decided (Slayer, 2026-12-31): a contract by prompts. How work gets to the gate is said by
      the role file of the Project (the shipped Sentinel: commit, push, report). The daemon
      refuses no report for it, asks no remote at the report, and does not know the word.
      Decided: the gate says by an answer of its own (`GateError::HeadMissing`) that it looked and
      the head is not there. Everything else, a base that is missing and a remote that is away
      too, is a fault of nobody at the seat.
      Decided: the seat is woken once per report and three times in a row per bead, whatever the
      heads; then each further report that does not arrive wakes the coordinating role. The count
      begins anew when the gate starts. A seat that is at work or being woken already is left
      alone until that is over.
      Decided: "after some tries" is a time, for the gate is tried at every beat, each two
      seconds: a fault that has lasted five minutes wakes the coordinating role, once for as long
      as it lasts.
      Decided: the daemon gives these summons itself, as the one for mail that is not handled. A
      rule for them would be missing in every rule file that is a copy of an older default set.
      Decided: the text is `prompts/not-arrived.md`, of the Project, else of the configuration for
      all, else the shipped one. `maykrd init` writes no copy, so a better shipped text arrives by
      itself. The layers of all prompts are `maykr-7ip`.
      Looked at in the map of vega 1.0 (its code is not on this host): its gate runs before the
      push and has no such case. Nothing reused.
      Open: a role file that was installed before is a copy and does not say push; the UAC brings
      it up to date with the Slayer. A head whose owner gave up is still tried at every beat; the
      coordinating role hears of the giving up, and `maykr waits` shows the row.
      Done, 2027-01-01, built in the coding session on the Slayer's word, for they stood in the way
      of every Sentinel. Each was attacked and mended by a second agent; what was decided, what
      vega 1.0 has for it and what stays open stands in the notes:
      - `maykr-4n0` and `maykr-7ez`, `docs/build/gate.md`: a check that could not run is no
        verdict, a verdict counts for the configuration it was made with, and the brief of a red
        one carries the end of the evidence. The wake-up line names the whole command.
      - `maykr-8nv`, `docs/build/ident.md`: the commits of a Session are by the `[author]` of the
        Project's `forge.toml`. Without one git refuses them. No Session takes the Slayer's name
        by default. Every Project needs its `[author]` before a daemon with this starts.
      - `maykr-a1q`, `docs/build/land.md`: the session of the coordinating role lands itself, by
        `maykr land`, with the Slayer's name and login (`acts_as = "slayer"` in its role file).
        The daemon says what may land and sees at the remote that it did; it pushes to no main
        line. When that moved, the gate runs again by itself. `maykr waits` has the reason.
      - `maykr-0to` and `maykr-bhn`, `docs/build/tests.md`: a test never opens a program it starts
        for writing (`maykr_testkit::put_program`), and no script depends on the locale.
      Done, bead `maykr-17i.7`: `maykr session list` and `session show` have every session of the
      Project, a seat taken by hand too, and say what is known of each: title, parent, since when,
      harness, model, effort, branch, last head, last sign of work, what it waits for
      (`maykr-api/src/api/look.rs`, `KnownView`).
      Decided: a taken seat is asked about apart from its Arena. A terminal that is gone is a row
      that says so and counts as no running session; one that cannot be asked is `unknown`. Neither
      hides another session. Its screen is not read out: the Slayer sits there.
      Decided: the parent is worked out at each question and stored nowhere (`Engine::parent`,
      `maykr-engine/src/parent.rs`): the owner of the nearest bead above, never the seat itself, at
      last the coordinating role, whose own parent is `nobody`. `maykr-17i.1` uses the same one.
      Decided: how a session was started is kept in the ledger (`LedgerState::started`), in the save
      that comes before the start: later the configuration may be another. It goes when the Arena
      has the session no more. An older ledger loads, and its sessions say `unknown`.
      Decided: a model that was left to the harness is `unknown`, and so is everything about the
      program in a seat taken by hand. How hard a model thinks is a key of the harness's own, which
      its adapter names (`Known::effort`).
      Decided: a session that works gave its last sign of work now; any other when its program began
      to say that it does not work. A head is shown only while its seat owns the bead.
      Decided: the list is short (seat, parent, bead, title, arena, state, since, model, waits for);
      why little is known of one stands in a small table below. `session show` and `--json` have
      the rest.
      Open: how full the context is stays `unknown`. The status line program has the number, and by
      its own rule asks no daemon. To bring it here takes a verb, a place to keep it and a call
      after every answer: a channel, which the bead says not to build.
      Looked at in the map of vega 1.0: it has no list of sessions with a parent. Nothing reused.
      Done, bead `maykr-17i.8`, `docs/build/hudview.md`: the HUD is a view of the CLI. What it works
      out lies in `crates/maykr-view`, and `maykr board`, `maykr show`, `maykr waits` and
      `maykr list --fields work` say it. The note has the table of what the HUD shows and the command.
      With it the HUD of `hud-base` and `maykr agreed` come to main (`docs/build/hudtruth.md`).
      Decided: `board` and the page in `show` are put together in the CLI from requests there are. No
      new verb, so nobody sees more than before; a Session reads what waits for the Slayer from the
      beads labelled `inbox`.
      Decided: texts are read one by one and 30 at most (`--texts`); the rest is "not read".
      Decided: a test holds the screen against the commands (`maykr-view/tests/same.rs`), and
      `scripts/check-hud-view.sh` refuses a HUD that works such things out itself. It knows the names
      of the facts, no Rust.
      Decided: `waits` names a bead that lacks only the go, a green head nobody landed and a seat
      that waits for a bead. The daemon still starts nothing by itself.
      Looked at in the map of vega 1.0: nothing for this. Nothing reused.
      Package `fewer` (`maykr-2d1`): fewer tests with real tools. Seven scenes of the rehearsal
      are tests on the fakes now; the rest play side by side and in memory, once, with the
      worktree tool. Notes, with what proves each scene and test now: `docs/build/fewer.md`.
      Decided (the Slayer, 2027-01-02): the everyday check before a landing, the full check
      beside it in the CI, the gate once before every install. This overtakes "`main` takes only
      a tree whose gate ended with 0".
      Decided: a first copy of a backup that is on its way is a note of `maykrd check`, and wrong
      when it is late or held up.
      Decided: no mock library for git. Where many tests need a repository, one is made and
      copied; where git only has to be there, a stand-in of 21 lines answers.
      Package `order` (`maykr-wnz.2`): the UAC can order a plan across Missions.
      Decided (the Slayer, 2027-01-02): the bead that waits decides. While no go is in effect for
      it, anyone may add and remove its dependencies, on any bead of the Project, with a go or
      without. While one is, both beads must be covered by the go of the same bead, else only the
      Slayer does it. A void go and a narrow go that does not cover the bead count as no go.
      Decided (the Slayer, 2027-01-02): a bead moves, with all that lies below it, below another
      one or below none (`maykr update <bead> --parent <bead>`, `--no-parent`). An agent and the
      daemon may where no go and no hold is in effect for the bead, for anything below it and for
      the new parent. Else only the Slayer: both flow down. The id stays.
      Decided: the guard also judges what would hold after the move. A narrow go names its beads,
      and one the Slayer took out of its reach would be covered again.
      Decided: a move is a verb of its own in the facade (`BeadStore::set_parent`) and in the API
      (`move`), and the command takes no other flag beside it: no update is done by half. It is
      one change, `field_set` of `parent`, on the bead that moved.
      Decided: no bead comes to lie below itself, nor where it or one below it and the new parent
      or one above that wait for each other (`can_lie_below`, in the core, for every store). The
      tool behind the store lets the one way through and refuses the other.
      Decided: a move by the Slayer under a go wakes the seat that was assigned before, as a go
      does; one under a hold stops the sessions it reaches, and one out of a hold wakes the
      owners.

## Prerequisites

Needed by step 11 unless noted. All are the Slayer's to grant or do.

- [x] A remote for this repository (needed from step 1 for CI).
- [x] No database server and no account: the work store is embedded in the daemon's home
      (Slayer, 2026-12-23, after a test of the work store tool; orrery told. Confirmed
      2026-12-24 after a server of its own was measured against it: the daemon is the only
      caller and does one thing at a time.)
- [ ] A backup target on a second host for the work store. A person mounts a directory of that
      host on the daemon's, makes the empty file `.maykr-backups` in it while it is mounted, and
      names it in `daemon.toml`: `[backup] to = "dir:<path>"`. `maykrd check` says whether it is
      reached. Nothing was shipped to a second host yet.
- [ ] ssh from the daemon's user on ganymede to the Arena user on triton (the mux tool reaches
      other hosts over ssh), and one tailnet port from triton to the daemon. Note: the mux tool
      starts a server for the Arena user on triton on first contact; that needs the Slayer's yes.
- [ ] A harness login for the Arena user on triton (the Slayer's grant; triton is key-poor).
      The daemon installs the harness itself. Outbound HTTPS from triton is confirmed (orrery,
      2026-12-23).
- [ ] The Slayer's grant for short-lived forge tokens in sessions on triton.
- [ ] The GitHub App installed on this repository; its key available to the daemon on ganymede.
- [ ] A ruleset on the main branch that refuses pushes by the App.
- [x] No longer needed since 12d: vega 1.0 keeps running on ganymede and triton beside maykr;
      they share no name, path or variable.

## Open questions

Carried from the manifest; decide when a step needs them.

- Who closes a bead that does not land (step 4).
- Post as addressed comments or as beads of their own (step 6).
- Where role memory lives (after the MVP).
