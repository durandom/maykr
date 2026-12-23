# PLAN

Status: draft 2, 2026-12-23. This file is the only tracker until step 11; after that, beads.
Read `MANIFEST.md` first. `docs/scenarios.md` holds the scenario walk, the label vocabulary,
the rule and role file fields and the contract changes this plan builds on.

## Goal of the MVP

On two Arenas (ganymede with the daemon, triton for Sentinels), against one central work
store, with vega 2.0 itself as the first Project:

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
- One step at a time. A step is done when its exit test passes and `check` is green.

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
      `42:r3:sentinel@vega/vega-12`. It parses back into its parts; a number written as `042`
      or `+42` is refused.
      Decided: `Timestamp`, `ChangeSeq` and `ClaimNumber` are unsigned 64-bit numbers.
      Decided: in JSON, ids, seat addresses and fixed words are strings (`in_progress` for
      the state), and enums with data are objects with a `type` field in snake_case. Unknown
      fields are ignored.
      Decided: an `Actor` prints as `slayer`, `vegad` or its seat address, and `vegad` is the
      daemon's `type` in JSON. The printed form leaves the session out, so it does not parse
      back; JSON does.
      Decided: labels, field names and field values are plain strings for now (`before` and
      `after` are optional text). A comment change carries its addressee, not its text; lease
      expired and timer fired carry no data. Steps 3 to 6 add what they need.
      Decided: a label is reserved when it starts with `steer:` in any case, leading
      whitespace ignored, so a near-miss spelling cannot slip past the test.
      Decided: one `ParseError` for all text forms; `serde_json` is a dev-dependency only.
- [ ] 3. **Bead.** Contract tests, fake, then the `bd` adapter.
      Exit: both pass the same contract tests, including claim numbers and numbered changes.
      Done, first half: the facade (`vega_core::BeadStore`), the fake
      (`vega_testkit::FakeBeadStore`) and the contract suite (67 cases); the fake passes it.
      Not done, second half: the real adapter. The step stays unticked until it passes too.
      Decided: the real adapter follows after step 6, because steps 4 to 6 need only the fake.
      Decided: facades are synchronous traits. They are object-safe, name no IO type and
      return typed errors. Writing verbs take `&mut self`, the time and the actor.
      Decided: the contract suite is the macro `vega_testkit::bead_store_contract!`. It expands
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
      Open: the facade has no verb for the facts the daemon records from evidence (session
      ended, gate verdict, landing result, lease expired, timer fired). Step 6 decides where
      they are written.
- [ ] 4. **Rule.** Parse, validate, match a change to reactions, bounds, explain. The default
      rule set.
      Exit: every rule of the default set has a firing and a non-firing test.
- [ ] 5. **Steering.** Reserved namespace, preview and apply, go on a Mission, hold flowing
      down, go bound to content.
      Exit: an agent actor cannot steer by any path listed in `docs/scenarios.md` X2.
- [ ] 6. **Daemon core.** Change journal, Clock, Limits, Summon ledger (intent, receipt,
      reconcile), Post and Inbox, all against fakes.
      Exit: scenarios 1, 3, 4, 5a and 5b pass as tests, 5b at every point between match and
      receipt; two agents thanking each other are stopped by the hop bound.
- [ ] 7. **API and CLI.** Transport, session tokens, proof of the Slayer's identity, the
      `vega` verbs for agents and for the Slayer, AXI output.
      Exit: every write in step 6's scenarios can be made through the CLI; no token is never
      the Slayer.
- [ ] 8. **Mux.** Contract tests, fake, then the `rex` adapter, local and on a second host.
      Exit: start by id twice gives one session; list, state, send and stop work on both.
- [ ] 9. **Harness and roles.** The `claude` adapter: start with a brief, resume, deliver at
      a turn boundary, hooks before each tool call and at session end. Role files `pm`, `uac`,
      `sentinel`.
      Exit: a session without a claim cannot run a tool; a session that ends without a report
      is recorded as a crash.
- [ ] 10. **Forge, Gate, shims.** Worktree per seat, sync, publish a branch with an App token,
      land, local gate for a head on a base. Shims: deny direct `bd`, refuse agent commits in
      a main checkout.
      Exit: a red gate goes back to the owner at most three times; a landing conflict does
      not land.
- [ ] 11. **First install.** Daemon on ganymede, triton as second Arena, the central work
      store, vega 2.0 as the first Project.
      Exit: scenarios 1 and 10 run live. From here the build tracks itself in beads.
- [ ] 12. **HUD.** Briefing and Inbox in the CLI, then the btui fork on the API, with the
      direct read-only fallback.
      Exit: the Slayer steers one Mission from the browser alone.

After the MVP: interactive mode, planner and researcher roles, CI in the gate, a second
Project, spend metering, Arena fail-over, role memory, Keycard as a block.

## Prerequisites

Needed by step 11 unless noted. All are the Slayer's to grant or do.

- [ ] A remote for this repository (needed from step 1 for CI).
- [ ] A new database and an account for the daemon on the central Dolt server.
- [ ] `claude` with a login for the Arena user on triton.
- [ ] Outbound HTTPS to the forge for the Arena user on triton.
- [ ] The GitHub App installed on this repository; its key available to the daemon on ganymede.
- [ ] A ruleset on the main branch that refuses pushes by the App.
- [ ] vega 1.0 stopped on ganymede and triton before 2.0 is installed there.

## Open questions

Carried from the manifest; decide when a step needs them.

- Who closes a bead that does not land (step 4).
- Post as addressed comments or as beads of their own (step 6).
- Where role memory lives (after the MVP).
