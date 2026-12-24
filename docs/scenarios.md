# maykr scenario walk-through

Status: stress test of `MANIFEST.md` draft 2 (2026-12-23). Written 2026-12-23. Not a design.

The manifest is the only specification used. Nothing was looked up in vega 1.0, `bd`, `rex` or
any other repository. The Yegge comparison uses `maykr/docs/research/beads-factories.md` only.

## How to read this

- Each scenario has a table and a gap list.
- "Assumed" marks something the manifest does not say. Every assumption is a finding.
- IDs: **A** = assumption needed to walk at all. **X** = cross-cutting finding. **R** = a rule I
  had to invent. Scenario gaps are plain bullets.
- The Mission is called `m`. The two Arenas are ganymede and triton, as in the manifest.

## Verdict in five lines

1. The manifest is a good statement of values. It is not yet enough to build from.
2. The loop has a hole between Session and Gate: nobody is named who starts the gate or lands.
3. "An agent's change wakes no one unless addressed" is undefined at its two key words:
   "agent" and "addressed". Read strictly it deadlocks after the first session.
4. "The daemon" is singular in the text and plural in the actor name `maykrd@<arena>`. On two
   hosts with one database and no bus this decides the whole architecture.
5. There is no clock anywhere. Leases, receipts, CI and holds all need one.

## Assumptions needed before any scenario can be walked

| ID | The manifest says | Assumed here |
| --- | --- | --- |
| A1 | Epics, tasks, bugs, a "question bead", a "tracker bead" and mail are beads. No kind for a one-sentence idea. | Kinds: `idea`, `epic`, `task`, `bug`, `decision`, `message`, `tracker`. |
| A2 | A bead has "state". No states are listed. | open, in progress, closed. "Ready" is derived: open and no open blocker. |
| A3 | Steering is "labels and metadata". No label is named. | `steer:go`: the role in line may work on this bead. `steer:hold`: nobody may start, continue or land. Plus the answer on a decision bead. |
| A4 | "Explicitly addressed" is not defined. | A change is addressed when it is a Post to a seat, or when it assigns a bead to a seat. A decision bead is addressed to the Slayer: it enters the Inbox and wakes no model. |
| A5 | A Rule matches "this kind of actor". No kinds are listed. | Three kinds: human (`slayer`), system (`maykrd@<arena>`), agent (`<role>@<mission>`). The no-wake invariant covers agents only. Facts the daemon records from evidence may wake per rule. |
| A6 | Actor is `<role>@<mission>`. Every Sentinel in a Mission has the same name. | A Sentinel seat is `sentinel@<mission>/<bead>`. |
| A7 | Nothing says who starts the Gate or who lands. | The daemon runs the gate when the owner reports a head. It lands when the verdict is green, go is set and hold is not. This is workflow in the core. |
| A8 | "The daemon", singular. Actor `maykrd@<arena>`, one per Arena. | One daemon matches rules and writes: `maykrd@ganymede`, next to the database. See X3. |
| A9 | Summon "delivers to its running session". No block has a verb for it. | Mux can send text into a session at a turn boundary. |
| A10 | The daemon "subscribes to work store changes". Nothing else wakes it. | The daemon also has timers. What a timer finds is written to the bead as a system fact. |
| A11 | Inbox is "a label on beads". Nobody is named who sets it. | Any role and the daemon may set `inbox`. Only the Slayer's answer or dismiss removes it. |
| A12 | Nothing says how a session ends. | A session ends with one of three reports through the CLI: done (with a head), waiting (on a named post, decision or the Slayer), gave up (with a reason). Ending without a report is a crash. |
| A13 | The loop draws Steering before Rule. The text lets a Slayer comment talk to a planning role, and says a comment is never steering. | Starting work on a work bead needs go. Conversation and mail do not. |

## Rules invented for the walk

The manifest gives the shape of a rule and no example. These eleven were needed.

| ID | Change | Actor kind | On | Summons |
| --- | --- | --- | --- | --- |
| R1 | go applied | human | idea | `pm@m` |
| R2 | comment added | human | any bead whose owner reported "waiting on the Slayer" | the owner seat |
| R3 | go applied | human | epic, or task or bug without an epic | `uac@m` |
| R4 | post sent, or bead assigned to a seat | any | message, or work bead | the addressee seat |
| R5 | decision answered | human | decision | the seat named in `reply-to` |
| R6 | hold cleared | human | owned work bead | the owner seat |
| R7 | session ended without a report | system | owned bead | the same seat, at most twice, then `uac@m` |
| R8 | gate red, or landing conflict | system | owned work bead | the owner seat, at most three times, then `uac@m` |
| R9 | landed and closed | system | task or bug | `uac@m` |
| R10 | created | human | bug | `triage@m` |
| R11 | lease expired, session state unknown | system | owned bead | nobody. An Inbox notice. |

Three reactions could not be written as rules, because a Rule only yields summons:
hold applied (stop the work), head reported (run the gate), gate green (land). They are treated
as core.

## Cross-cutting findings

### X1. "A change made by an agent wakes no one, unless it is explicitly addressed"

Does every scenario still make progress? Only with assumptions A4, A5 and A10. Read strictly,
these points stall:

| # | Stall | Scenario |
| --- | --- | --- |
| 1 | A Sentinel reports done. It is an agent change. Nobody runs the gate. | 1, 2, 8 |
| 2 | The daemon writes a gate verdict or a landing. If the daemon counts as "not the Slayer", nobody is woken. | 1, 8 |
| 3 | A task closes. Its dependent becomes ready. That is a derived fact, not a change on the dependent. Nobody is woken. | 1 |
| 4 | A planner writes epics. Agent change, no go. Nothing follows. | 9 |
| 5 | A Sentinel files a bug it found. Nobody triages it. | 2 |
| 6 | A session dies. That is no work store change at all. | 5a |
| 7 | A lease runs out, a receipt never comes, CI finishes. Time events. No change. | 5 |
| 8 | A limit stops a summon. Nothing re-fires it when capacity returns. | 1 |
| 9 | A session ends while a new post for it is still unread. The post was coalesced into the running session. Nobody is woken again. | 3, 5a |

The invariant also does not deliver what its bracket promises. "No ping-pong" fails twice:

- Posts are addressed by definition. Two agents can thank each other forever.
- Sentinel reports a head, the gate is red, the Sentinel is woken, reports again. That is
  ping-pong between an agent and the daemon.

Only the spend limit stops either. And the spend limit stops everything, not the one loop.

Proposed wording: Three things may wake a role. A change by the Slayer. A change by an agent
that names its addressee, and then only the addressee. A fact the daemon records from evidence.
Every chain is bounded in the core: attempts per bead and rule, hops per mail thread.

### X2. "Agents never steer" against agents that create and label beads

Steering is stored as labels. Agents must set labels. So the invariant is only as good as the
line between the two, and the manifest draws none. Ways an agent steers without touching a
steering label:

| Way | Effect |
| --- | --- |
| Create a child under an approved epic | Widens what was approved, if go is inherited live. |
| Move a bead under an approved epic | Same. |
| Rewrite title or description of an approved bead | Changes what the go means. |
| Turn the idea bead into the epic | "Plan this" becomes "build this" under the same label. |
| Add or remove a dependency | Starts or blocks work. A blocker is a hold by another name. |
| Set priority | Decides what runs first. |
| Close or reopen | Drops or revives the Slayer's intent. |
| Edit the Rule file in a branch and land it | Changes who is woken for what. |
| Act on what the Slayer typed in an interactive session | Real intent, recorded as the agent's. |

What the manifest needs to say:

- A reserved namespace for steering. The daemon rejects writes to it from any actor but the Slayer.
- Go does not inherit live. The Slayer's apply stamps it on the beads listed in the preview.
  Later children need a new go. Hold inherits live, including later children. Permissions are
  snapshots. Vetoes flow down.
- Go is bound to the content it approved. After go, an agent may add notes and comments. It may
  not change kind, title, description or acceptance text.
- Only the daemon closes a work bead, on landing evidence. Agents report; they do not close.
- Rule files are not in a place where a Sentinel's branch can change them.
- How the Slayer is recognised. If "no session token" means "Slayer", the strongest identity is
  the default. It must be the other way round.

### X3. "The daemon is the only writer": which daemon, on which host?

The manifest contradicts itself. It says "the daemon" everywhere. It names the actor
`maykrd@<arena>`, which means one per Arena. On two hosts with one database and no bus:

| Option | How it works | Problem |
| --- | --- | --- |
| A. One daemon, next to the database | It matches rules and writes. `maykr` on any Arena calls it over the tailnet. It drives the other Arena through Mux and Forge over ssh. | That host is a single point of failure. The database already is. Needs a network API with session tokens. |
| B. One daemon per Arena, all write, all match | Each sees every change. | Every rule fires twice. Fixing it needs a summon record claimed in the store. The database password is on every Arena. |
| C. One per Arena, each acts only on its own sessions | Local supervision. | Placement is not decided before a session exists, so nobody owns a new summon. Nobody notices a dead Arena. |

Option A fits "few dependencies" and makes other questions vanish:

- The daemon sees every change because it made it. No polling, no push subscription. The open
  question "push or poll a hash" disappears. A change journal is needed only for restart.
- One clock for leases. One total order for mail.
- The database password exists on one host only.

Option A holds only if every write goes through the daemon. That includes the Slayer's beads
browser. A browser that writes with `bd` directly breaks actor stamping, the steering namespace
and the "sees every change" property. The manifest says a HUD is "a client of the API". The API
is not a block and has no contract.

Under any option: "Agents never hold the database password" is a file permission if the daemon
and the sessions share an OS user on one host. That is the open threat-model question.

### X4. Mail over beads

| Topic | Finding |
| --- | --- |
| Volume | Scenario 1 needs about six posts per task: assign, question, answer, done, verdict, landed. Each post is a create, an ack and a close. Mail beads will outnumber work beads by ten to one. |
| Work view | An open message bead is "ready" by the Beads definition. So are decision and tracker beads. `ready`, the Slayer's browser and epic progress must filter by kind. The manifest has no kinds. |
| Ordering | Two hosts, two clocks. Order must come from the store's commit order, or from the one daemon. Not stated. Threads need an in-reply-to field. |
| Acknowledgement | "ack" can mean delivered to the session, read by the model, or handled. Only "handled" is safe: a UAC that acks and then dies has lost the question. Summon has its own "ack" too. The two are not told apart. |
| Lost wake-up | Mail that arrives while the seat's session is winding down. Needs a check at session end: unread mail for this seat fires a new summon. |
| Addressing | `<role>@<mission>` cannot address one Sentinel. Session ids are disposable and must not be addresses. |
| Retention | No verb to expire or purge. The Bead contract has no list or query, so `inbox` cannot be built from it. |
| Cross-Mission | Which store holds a post from Mission A to Mission B? Not stated. |

A cheaper shape to consider: a post is an addressed comment on the bead it is about. The
conversation stays where the work is. No extra beads, order is comment order. The acknowledgement
becomes a read marker per seat. Mail with no subject bead goes on the tracker bead.

### X5. Exactly-once summoning across daemon restarts

The contract is "fire, ack, coalesce". That names the goal, not the mechanism. Exactly-once
start is not achievable. What is achievable: wake at least once, and let at most one owner have
effect. The pieces the manifest lacks:

1. Every change has a number from one sequence. The cursor is such a number.
2. A summon has an id computed from change number, rule and seat. The same change gives the
   same id after a restart.
3. The daemon writes the summon as "intended" before it starts anything. Cursor and intent are
   saved together.
4. Mux starts a session under the summon id. Starting the same id twice is a no-op. Mux can
   list sessions.
5. The receipt is the session's first call to `maykr`: it fetches its brief with the summon id.
   Fetching the brief and acknowledging are one step.
6. After a restart the daemon lists intended summons without a receipt and asks Mux. Running:
   wait. Absent for certain: start again. Unreachable: stop and say why.
7. The claim is the last guard. It carries a number that rises with every new owner. A session
   without the current number can neither write nor have its branch fetched.
8. A session that cannot claim does no work. A hook enforces it, not the prompt.

### X6. There is no clock

Principle 5 makes the daemon purely reactive to work store changes. These need time:

- "Claim with a lease": expiry is a time event.
- Summon receipt that never comes.
- Hold that the session never confirms.
- CI that finishes outside the work store.
- A Briefing that goes stale (`age` exists, nothing acts on it).
- A session left in interactive mode.
- A retry after a limit or an unreachable Arena.

The research the manifest cites recommends a cheap check on a clock, in code. The manifest
dropped the clock. A timer in the daemon costs no model call. It belongs in the core.

### X7. Durable work lives outside the work store

"Everything durable lives in the work store; everything else may be lost." A Sentinel's commits
are durable work. They live in a worktree on one Arena. The Sentinel cannot push: it has no
forge identity. Until the Forge fetches the branch, one disk holds the work. The manifest does
not say when the Forge fetches. The same holds for harness conversations and role memory.

### X8. "The core knows no roles and no workflow"

The core in the manifest knows two roles and one workflow:

- The Role block defines UAC and Sentinel. A Mission has "one accountable UAC".
- An invariant names the Sentinel and its worktree.
- The loop itself (Session, Gate, Forge) is a workflow, and assumption A7 puts it in the core.

Either say so, or phrase the invariant without a role: "a role that writes to the repository
works in its own worktree".

## Scenario 1: idea to epic

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Slayer creates B1 with one sentence. | `slayer` | B1: kind idea (A1), open, no labels, no owner. Log: created by slayer. | Sees a creation by a human. No rule fires: no steering yet (A13). The manifest does not say whether a creation alone may summon. |
| 2 | The Slayer applies go on B1, after a preview. | `slayer` | B1: `steer:go`. Journal: go by slayer. | Sees a steering change by a human on an idea. R1 matches. Summons `pm@m`. Starts a session on some Arena. Which one is not defined. |
| 3 | The PM session starts, fetches its brief, claims B1. | `pm@m` | B1: in progress, owner `pm@m`, lease. Metadata: arena, session. | Records the receipt. The claim is an agent change: nobody. |
| 4 | The PM writes three questions as a comment, marks B1 for the Slayer, reports "waiting on the Slayer". The session ends. | `pm@m` | B1: comment by `pm@m`. Label `inbox`. `waiting-on: slayer`. Owner still `pm@m`. | Agent change, addressed to no seat: nobody. B1 appears in the Inbox view. The session ended with a report: no crash rule. |
| 5 | The Slayer answers in a comment. | `slayer` | B1: comment by slayer. `inbox` removed (assumed: by the Inbox answer). | Sees a comment by a human on a bead with a waiting owner. R2 matches. Summons `pm@m`. No session runs, so one starts. |
| 6 | The PM writes epic E1 with tasks T1, T2, T3. T2 depends on T1. | `pm@m` | E1: kind epic, open, linked to B1 (how is undefined). T1..T3: kind task, open, children of E1. T2 blocked by T1. No steering on any. | Agent creations: nobody. |
| 7 | The PM asks for approval with decision D1: approve, revise or drop, with a recommendation. Reports done on B1. | `pm@m` | D1: kind decision, `inbox`, `reply-to: pm@m`, about E1. B1: done reported. Who closes it is undefined. | Enters the Inbox. No model is woken. |
| 8 | The Slayer approves: answers D1 and applies go on E1. | `slayer` | D1: answer "approve", closed. E1: `steer:go`. T1..T3: `steer:go`, stamped from the preview (assumed). Journal entries. | Two human changes. R5 on D1 would wake `pm@m` for nothing. R3 on E1 summons `uac@m`. |
| 9 | The UAC session starts, reads E1, claims it. | `uac@m` | E1: in progress, owner `uac@m`. | Receipt. |
| 10 | The UAC assigns T1 and T3 to Sentinel seats. | `uac@m` | T1: `seat: sentinel@m/T1`. T3 likewise. Open, not yet owned. | Agent change, addressed (A4). R4 matches twice. Checks go, no hold, ready, not owned, limits. Summons two Sentinels. Creates worktrees through the Forge. |
| 11 | The Sentinels start, claim, work, commit in their worktrees. | `sentinel@m/T1`, `sentinel@m/T3` | T1, T3: in progress, owner, lease, arena, branch, session. | Receipts. Who renews the lease is undefined. |
| 12 | The Sentinel on T1 reports done with head h1. | `sentinel@m/T1` | T1: `head: h1`, done reported. Still in progress. | Agent change, not addressed. By the invariant: nobody. Assumed core reaction (A7): fetch the branch, run the gate for h1. |
| 13 | Gate green. The daemon lands and closes T1. | `maykrd@ganymede` | T1: `gate: pass@h1`, `landed: <sha>`, closed, claim released. T2 is now ready. | System facts. R9 matches. Summons `uac@m`: delivers to the running session, or starts one. |
| 14 | The UAC assigns T2. Steps 10 to 13 repeat. | `uac@m` | T2: as T1. | As above. |
| 15 | The last task lands. The UAC closes E1 and sets the Briefing. | `uac@m` | E1: closed. Tracker bead: Briefing updated. | Agent changes: nobody. |

Gaps:

- No kind for an idea. A rule cannot tell "plan this" from "build this". Go means one thing on an
  idea and another on a task.
- Step 1: may a creation by the Slayer wake a role? Is steering a precondition, a trigger, or both?
- Step 4: the PM waits for hours and owns B1. Its lease runs out. There is no "waiting" state
  for an owner without a session. Either this looks like a crash, or nobody renews the lease.
- Step 5: comments have no read marker. A fresh PM session cannot tell which comments are new.
  Three Slayer comments in a minute give one wake or three. Coalescing has no key and no window.
- Step 6: if the PM rewrites B1 into the epic, the go on B1 changes meaning. See X2.
- Step 8: does go on an epic cover its tasks? Not said. See X2.
- Step 8: "approve" is not named as steering. It is go on the epic, or the answer to a decision,
  or both. If both, one will be forgotten.
- Step 10: the UAC has no verb to dispatch. Bead has no assign. Role has `fill`, with no caller
  named. A plain label is an unaddressed agent change and wakes no one.
- Step 10: who picks the Arena? What happens to a summon that a limit stops: kept or dropped?
- Step 12: who starts the gate, who lands. The largest hole in the loop.
- Step 13: who closes a work bead. If a Sentinel may, closed does not mean landed.
- Step 13: a dependent becoming ready is no change on that bead. `watch` may never report it.
- Steps 9 to 15: the UAC is woken at least four times for three tasks. Each wake may be a fresh
  session that reads the epic again. A rule "ready, go, not owned: summon a Sentinel" needs no
  model. Then what does the UAC coordinate? The manifest does not say what needs its judgement.
- Step 15: nothing wakes the UAC to refresh the Briefing when nothing else happens.

## Scenario 2: bug

Two ways in. The Slayer files it (1a). A Sentinel finds it while working (1b).

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1a | The Slayer creates bug G1. | `slayer` | G1: kind bug, open. | Human change. R10 matches. Summons `triage@m`. Whether a summon without go is allowed is undefined (A13). |
| 1b | A Sentinel on T3 files bug G2, linked to T3. | `sentinel@m/T3` | G2: kind bug, open, link to T3. | Agent change, not addressed: nobody. G2 waits forever, unless the Sentinel also posts to the UAC. |
| 2 | Triage reproduces the bug, sets priority and labels, comments. | `triage@m` | G1: priority, `triaged`, comment with the repro. Claimed during triage, then released. | Agent changes: nobody. |
| 3 | Triage asks the Slayer with decision D2: fix now, later or never, with a recommendation. | `triage@m` | D2: decision, `inbox`, `reply-to: uac@m`, about G1. | Enters the Inbox. |
| 4 | The Slayer answers "fix now" and applies go on G1. | `slayer` | D2: answered, closed. G1: `steer:go`. | R5 summons `uac@m`. R3 summons `uac@m` too. Coalesced into one wake. |
| 5 | The UAC assigns G1 to a Sentinel seat. | `uac@m` | G1: `seat: sentinel@m/G1`. | R4. Summons the Sentinel. |
| 6 | The Sentinel fixes it and reports a head. | `sentinel@m/G1` | G1: in progress, owner, `head`. | Core: gate. |
| 7 | Gate green. Landed. Closed. | `maykrd@ganymede` | G1: gate pass, landed, closed. | R9. Summons `uac@m`. |
| 8 | The Slayer learns the bug is fixed. | nobody defined | The Briefing, if the UAC updates it. | No notice path exists. |

Gaps:

- "A bug arrives" from where? There is no way in for outside sources: a red CI on main, a
  GitHub issue, a crash report. The daemon only sees work store changes.
- 1b: a bug found by an agent wakes no one.
- Every bug needs a go from the Slayer. There is no standing intent such as "fix priority one
  bugs without asking". Steering lives on single beads only. If standing intent goes into the
  Rule file, the Rule file is steering, and it must be protected like steering.
- Priority: is it steering? If triage sets it and it orders dispatch, an agent ranks the work.
- Duplicates and "will not fix": may triage close a bead the Slayer created?
- Step 2: Bead has no release verb.
- An urgent bug at the concurrency limit: no pre-emption, no order among waiting summons.
- A regression after landing: who reopens? Does the old go count on a reopened bead?
- Step 8: Inbox lists "notices", but no verb creates one.

## Scenario 3: question mid-build

Start: `sentinel@m/T2` runs on triton and owns T2.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Sentinel sends a post to `uac@m` with its question. It commits its work in progress and reports "waiting on M1". | `sentinel@m/T2` | M1: kind message, from, to `uac@m`, about T2, unread. T2: in progress, owner kept, `waiting-on: M1`. | Agent change, addressed. R4 matches. Summons `uac@m`: delivers to the running session (A9), or starts one. |
| 2 | The UAC reads M1 and acknowledges it. | `uac@m` | M1: acknowledged. | The ack is an agent change: nobody. Summon receipt recorded. |
| 3 | The UAC cannot decide. It creates decision D3 with options and a recommendation. | `uac@m` | D3: decision, `inbox`, `reply-to: uac@m`, about T2. | Enters the Inbox. No model. |
| 4 | Optional: the UAC posts "escalated, wait" to the Sentinel. | `uac@m` | M2 to `sentinel@m/T2`. | R4 would wake the Sentinel only to hear "wait". A wasted wake. |
| 5 | The UAC reports waiting. Its session may end. | `uac@m` | Epic: `waiting-on: D3`. | Nobody. |
| 6 | The Slayer answers D3 with option B in the Inbox. | `slayer` | D3: `answer: B`, by slayer, closed. Journal entry. | Human change on a decision. R5 matches. Summons the seat in `reply-to`: `uac@m`. A new session if the old one is gone. |
| 7 | The UAC reads the answer and posts M3 to the Sentinel, in reply to M1. | `uac@m` | M3: message, to `sentinel@m/T2`, about T2, in reply to M1. | Agent change, addressed. R4. Summons `sentinel@m/T2` on triton (arena from T2). No session: resume the same conversation in the same worktree. |
| 8 | The Sentinel acknowledges M3, clears waiting, continues. | `sentinel@m/T2` | M3: acknowledged. T2: `waiting-on` cleared. | Nobody. |

Gaps:

- Three model wakes carry one answer (steps 6, 7, 8). The UAC wake only relays.
- A rule's target must be computed: "the seat in reply-to", "the owner of the bead this is
  about". The manifest says "summons this role", which reads as a fixed name.
- Does the waiting Sentinel session stay alive? Alive: it holds a slot and a lease, maybe
  overnight. Ended: it needs a resume on the same Arena with the conversation still there.
  A third way is a CLI call that blocks until the reply comes. Post has no wait verb.
- Waiting against the lease, as in Scenario 1.
- What "ack" means. See X4. If the UAC acknowledges M1 and dies before step 3, the question is
  gone and the Sentinel waits forever.
- Addressed posts can ping-pong. See X1.
- The Slayer answers with a comment on D3 instead of the answer action. A comment is never
  steering. Nothing happens. Correct by the manifest, and an easy mistake in a HUD.
- A free-text answer outside the options: is it steering? The agent then interprets it.
- May a Sentinel ask the Slayer directly? Not said. If it does, the UAC never learns of it.
- Two questions, answers in the other order: needs threads. See X4.
- No time limit on a decision. Fine. But nothing writes "waiting for you since" on the Briefing.
- If D3 blocks T2 as a dependency, T2 is "blocked" and "in progress" at once. How waiting is
  shown is undefined.

## Scenario 4: hold during work

Start: T2 is in progress. `sentinel@m/T2` runs on triton. Go is set.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Slayer previews a hold on T2. | `slayer` | No change. | Computes the preview: owned, session running on triton, will be told to checkpoint, landing will be denied. No write. |
| 2 | The Slayer applies the hold. | `slayer` | T2: `steer:hold` added. Go stays (assumed: hold lies on top). Journal: hold by slayer, with a reason. | Human steering change. Core, not a rule (assumed). Cancels waiting summons for T2. Denies gate and landing for T2. Tells the running session: checkpoint, report, stop (A9). A harness hook denies further tool calls except commit and report. |
| 3 | The Sentinel commits its work in progress and reports "held at head h". | `sentinel@m/T2` | T2: `head: h`, checkpoint comment, hold confirmed. Owner kept. | Agent change: nobody. Assumed: the Forge fetches the branch off triton. Mux stops the session if it does not end by itself. The deadline needs a clock (A10). |
| 4 | Days pass. The lease runs out. | nobody | T2: lease expired, owner still set. | With a clock: expired and held, so no action. Without a rule for it: looks like a crash. |
| 5 | A post for the held seat arrives. | `uac@m` | M4: unread. | R4 matches. The summon is held back by the hold. It stays pending. |
| 6 | The Slayer clears the hold. | `slayer` | T2: `steer:hold` removed. Journal entry. | Human change. R6 matches. Summons the owner seat: resume on triton. M4 is delivered with it. |

Gaps:

- What hold means is not defined. No new starts? Also no landing? Also stop the running session
  now? The Slayer expects the last.
- Hold is not listed as core. As a rule, a wrong Rule file disables the brake.
- Go and hold on one bead: a conflict, or hold on top? Does clearing the hold resume the work?
- Soft or hard stop? Soft needs delivery into a running session (no verb) and a deadline (no
  clock). Hard means Mux stop. "Never kills on suspicion" does not forbid it: a hold is an
  order. The manifest must say which.
- Principle 12 points at the answer: a harness hook checks for a hold before each tool call.
  The Harness contract only says "hooks". If only `maykr` calls are checked, a session that
  does not call `maykr` keeps running and spending.
- Race with landing. The hold arrives while the daemon lands T2. The steering check and the
  landing must be one step in the daemon. Not stated.
- A hold on an epic: does it stop the Sentinels on its tasks? See X2.
- A long hold and "one owner, claim with a lease". Held work needs a lease that does not expire,
  or a release with a checkpoint.
- The held branch sits on one Arena. See X7.
- The UAC is not told. No rule was needed to walk this, but it will plan around a task that
  is not coming.
- The UAC cannot pause a Sentinel itself. Hold is steering. There is no agent-side verb to stop
  a session or take a task back.
- A hold cannot be applied while the store is down. See Scenario 5c.

## Scenario 5: crashes

### 5a. A session dies mid-task

Start: T2 in progress, `sentinel@m/T2` on triton, lease valid.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The session process dies: crash, rate limit or full context. | nobody | Unchanged. No report. | No work store change. The daemon can only learn it from Mux. |
| 2 | The daemon records the fact. | `maykrd@ganymede` | T2: session ended, no report, reason if known. `attempt: 1`. | System fact. R7 matches. Summons the same seat on the same Arena in the same worktree. |
| 3 | A new session starts. Its brief says: you resume; read the log; check the worktree. | `sentinel@m/T2` | T2: new session id. Lease renewed by the same seat. | Receipt. |
| 4 | It dies twice more. | nobody | T2: `attempt: 3`. | R7 limit reached. No summon. The daemon posts to `uac@m`. |

Gaps:

- A dead session is a Mux fact, not a bead change. The manifest does not say that the daemon
  turns Mux, Gate and Forge facts into bead changes. Without that, nothing happens here.
- Why the session ended is not in any contract. Rate limit means wait. Crash means retry.
  Full context means start fresh.
- Is the owner the seat or the session? If the session, the claim hangs on a process, against
  principle 1, and the new session must steal it. If the seat, the new session inherits it.
- Who renews the lease: the session, or the daemon for it?
- Half-done effects. The dead session may have sent a post. The new one sends it again. The brief
  should list the seat's own recent writes. Role files must make sessions write progress.
- Retry limits are not part of a Rule. A crash loop burns the spend limit, which then stops all
  summons in the Mission.
- Resume or fresh start? Nobody is named who decides.
- A UAC session that dies mid-dispatch: T1 assigned, T3 not. Fine if dispatch shows on the
  beads. Its unread mail wakes no one again. See X1, stall 9.
- If Mux cannot tell: principle 4 says wait and say why. No block owns the place where "why" is
  written.

### 5b. The daemon restarts between summoning and the receipt

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The UAC assigns T1 to a Sentinel seat. | `uac@m` | T1: `seat`. | Change number 42. R4 matches. |
| 2 | The daemon starts a session through Mux on triton. | `maykrd@ganymede` | By the manifest: nothing yet. | Fire. |
| 3 | The daemon dies. | nobody | Unchanged. | Nothing. |
| 4 | The session comes up and calls `maykr` for its receipt and claim. | `sentinel@m/T1` | No write: the only writer is down. | Nothing. The CLI fails. The session retries, gives up, or works without a claim. Undefined. |
| 5 | The daemon restarts and reads from its cursor. | `maykrd@ganymede` | Unchanged. | Cursor saved before firing: 42 is not replayed. If the session never came up, the wake is lost for good. Cursor saved after the receipt: 42 replays, R4 matches, a second session starts. |
| 6 | The second session tries to claim. | second session | T1: claimed by the first, if it got through. | The claim refuses the second. It must exit. If the first never claimed, the second wins and two sessions exist for one bead. |

Gaps:

- "Wakes a role once, with a receipt" is a goal. See X5 for the missing mechanism.
- Where cursor and summon records live. On the daemon's disk, a lost host loses them, against
  principle 1. In the work store, they are more writes, and the daemon must not react to them.
- Mux has no list and no start that is safe to repeat.
- What the receipt is: process started, hook fired, or the model called the CLI.
- No clock: a receipt that never comes is never noticed.
- A session that cannot reach the daemon must not work. Not stated.
- A delivery to a running session, replayed: the same message twice. Needs an id to drop it.

### 5c. The central database is unreachable for ten minutes

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The database goes away. | nobody | Frozen. | Knows it is blind. Stops all new summons. |
| 2 | A running Sentinel calls `maykr` to comment or report done. | `sentinel@m/T2` | No write. | Cannot write. Returns an error with the reason. Or queues the write: undefined. |
| 3 | The Sentinel keeps coding in its worktree. | `sentinel@m/T2` | Unchanged. | Nothing. |
| 4 | The Slayer tries to hold T2. | `slayer` | No write. | Steering cannot be applied. The brake is down with the store. |
| 5 | Leases shorter than ten minutes run out. | nobody | Expired on paper. | Cannot read or renew. |
| 6 | A gate run for T1 finishes. | `maykrd@ganymede` | The verdict cannot be recorded. | Must not land without a record. The result is lost if the daemon restarts. |
| 7 | The database returns. | `maykrd@ganymede` | Leases renewed for sessions Mux still shows alive. | Resumes from the cursor. Treats leases that ran out while blind as unknown, not as dead. |
| 8 | A session that gave up during the outage has ended without a report. | nobody | Session ended, no report. | Looks like a crash. R7. The new session finds the work complete and reports. One wasted wake. |

Gaps:

- Does the daemon queue writes? A queue is a second store, against principle 2, and it
  reorders history. No queue means every agent call fails for ten minutes. Agents then
  improvise. The CLI needs a failure contract: an exit code and the hint "store unreachable;
  wait; do not work around it".
- No emergency stop that does not need the store.
- A recovery rule for leases: "ran out while blind" is unknown.
- Where maykr "says why". Not on a bead. The HUD needs daemon health that does not come from
  the store. No block for it.
- The database is a single point of failure. Principle 1 says any host can be lost and the
  work continues. Backup and restore are not mentioned. After a restore, the cursor may point
  past the end and summon records may be gone.
- Inbox and Briefing are views over the store. They are dark too.

### 5d. One of two Arenas goes offline while a Sentinel runs there

Start: `sentinel@m/T2` on triton. The daemon is on ganymede (A8).

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | triton drops off the network. | nobody | Unchanged. | Mux state over ssh fails. That is unknown, not dead. |
| 2 | The lease on T2 runs out. | nobody | Lease expired. | With a clock: expired plus unreachable is unknown. R11: no summon. An Inbox notice by `maykrd@ganymede`: wait, or declare lost. |
| 3a | triton returns. The session was alive the whole time. | `sentinel@m/T2` | Its calls during the cut had failed. | Sees the session, renews the lease, closes the notice. |
| 3b | Or: the Slayer declares the worker lost. | `slayer` | T2: owner cleared, attempt raised, claim number raised. The steering word for this does not exist. | Human change. Summons the seat on ganymede. New worktree from the last fetched commit. If nothing was fetched: from main, and the triton work is gone. |
| 4 | triton returns after 3b. The old session still runs. | old session | It calls `maykr` with the old claim. | Must refuse: old claim number. Must not fetch its branch over the new one. Stops the old session. |

Gaps:

- "The work continues" (principle 1) and "maykr waits" (principle 4) say opposite things here.
  What survives is the record. Progress stops until the Slayer decides.
- Declaring a worker lost is a human decision. It is steering. It is in no vocabulary.
- A lease alone cannot fence. See X5, point 7.
- The commits on triton. See X7.
- If the lost Arena runs the daemon or the database, the whole factory stops. The manifest does
  not say where either runs. With one daemon per Arena that watches only its own sessions,
  nobody notices a dead Arena.
- If the UAC session was on the lost Arena, the Mission has no known coordinator. The same stop
  applies. A second UAC is less dangerous than a second Sentinel, since claims guard dispatch.
  The manifest makes no difference between the two.
- A worktree on a host that returns weeks later. The Forge has no verb to remove one.

## Scenario 6: mode switch

Start: a Sentinel works on T2 in mode `cli`.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Slayer watches the session. | `slayer`, read only | Unchanged. | Nothing. No change, no rule. |
| 2 | The Slayer sets the mode to interactive. | `slayer` | T2: `mode: interactive`, since when, by slayer. Assumed: the manifest gives Mux the verb and does not mention the bead. | If recorded: a human change. Core: hold back deliveries to this session, keep the lease alive. No summon. |
| 3 | The Slayer talks to the Sentinel in the window and redirects the approach. | `slayer` types, `sentinel@m/T2` acts | Only what the Sentinel writes through `maykr`, as `sentinel@m/T2`. The Slayer's words are not on the bead. | Agent changes: nobody. |
| 4 | A post for the seat arrives meanwhile. | `uac@m` | M5: unread. | R4 matches. Delivery is held back (assumed). |
| 5 | The Slayer hands back: sets the mode to `cli`. | `slayer` | T2: `mode: cli`. A hand-back note by the Sentinel. | Human change. Delivers "continue" and the pending M5. Whether this is a summon with a receipt is undefined. |

Gaps:

- What `cli` mode is, technically. If it is a run without a window, "set mode" means: stop,
  then resume the same conversation in a window. That is a new process, maybe mid-turn, maybe
  with a new session id. The manifest presents it as a flag.
- "The session mode changes where a reply is shown, never what is recorded." The core cannot
  enforce this. In a window a model answers in the window and may write nothing to the bead.
  It also clashes with principle 14: a chat counts only once it is on a bead. Either a hook
  forces a note at hand-back, or this is a wish, not an invariant.
- Who may switch the mode? An agent that sets itself to interactive parks itself.
- The Slayer says "also do Y" in the chat. That is steering in fact and recorded nowhere. After
  a crash the next session reads the bead and drops Y.
- Writes in interactive mode are stamped as the role. So the Slayer cannot steer through the
  session. Correct, and it must be said, because the Slayer will try.
- Lease and slot while the Slayer is at lunch.
- The Slayer closes the window without handing back. The session stays interactive forever.
- Deliveries during interactive mode. Inject, and collide with typing. Or hold back, and delay
  answers and holds.
- What "watch" shows for a session without a window. Not said.

## Scenario 7: two Missions

Start: `sentinel@a/TA` owns TA in Mission A. It needs a change in the repository of Mission B.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Sentinel posts to `uac@a`: blocked, need X in B. Reports waiting. | `sentinel@a/TA` | M1 in A. TA: `waiting-on: M1`. | R4. Summons `uac@a`. |
| 2 | UAC A posts a request to `uac@b`. | `uac@a` | M2: message to `uac@b`. In which store is undefined. Assumed: B's. | Assumed: the daemon watches both stores. R4 in B. Summons `uac@b`. |
| 3 | UAC B creates task TB and asks the Slayer with decision D. | `uac@b` | TB: task, open, no steering. D: decision, `inbox`, `reply-to: uac@b`. | Enters the Inbox, which spans Missions. |
| 4 | The Slayer answers and applies go on TB. | `slayer` | D: closed. TB: `steer:go`. | R5 and R3. Summons `uac@b` once. |
| 5 | UAC B tells UAC A the bead id. UAC A records that TA waits for TB. | `uac@b`, then `uac@a` | M3 in A. TA: dependency on a bead in another store. | R4 for M3. The dependency is an agent change: nobody. |
| 6 | The Sentinel on TA commits, reports, releases its claim. | `sentinel@a/TA` | TA: open, blocked, no owner, branch kept. | Nobody. |
| 7 | In B: TB is built, gated, landed, closed. | `maykrd@ganymede` | TB: closed. | R9 in B. Summons `uac@b`. Nothing changes in A. |
| 8 | UAC B posts "landed" to `uac@a`. Or the daemon resolves the dependency. | `uac@b` or `maykrd@ganymede` | TA: dependency met, ready. | R4. Summons `uac@a`, which assigns TA again. |

Gaps:

- "Mission: one work store" and "one central Dolt server". One database per Mission, or one
  for all? Everything in this scenario depends on it.
- Dependencies across stores. `dep` and `ready` work inside one store. TA cannot be blocked
  by TB there. Then readiness, one of the four facts, is wrong for TA.
- No address for a bead in another Mission.
- May `uac@a` write into B's store? A Role has "scope". Writes across Missions are not covered.
- Go on TA does not cover TB. Good. But only the Slayer can rank TB against B's own work, and
  there is no word for rank.
- Writes to two stores are not one step. A crash in between leaves TB without the dependency.
- "Landed in B" is not "usable in A". A release or a version bump may be needed.
- Bead has no release verb for step 6.
- Limits: per Mission, per Arena or overall? Two UACs share the same Arenas.
- The Sentinel may try to patch B from its A worktree. Nothing stated stops it.
- No group across Missions. The Slayer sees two unrelated beads in two Briefings.

## Scenario 8: red gate, then a landing conflict

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Sentinel reports done with head h1. | `sentinel@m/T1` | T1: `head: h1`, done reported. | Core (A7). The Forge fetches the branch from the Sentinel's Arena and checks its tip is h1. Runs the gate for h1. |
| 2 | The gate is red. | `maykrd@ganymede` | T1: gate fail for h1, link to the evidence, gate attempt 1. | System fact. R8. Summons the owner seat. The session has likely ended: resume in the same worktree. |
| 3 | The Sentinel fixes it and reports head h2. | `sentinel@m/T1` | T1: `head: h2`. | Runs the gate for h2. |
| 4 | The gate is green. | `maykrd@ganymede` | T1: gate pass for h2 on main at m1. | Core. Checks go, no hold, verdict is for the current head. Lands. |
| 5 | Landing fails. Main moved to m2. Conflict. | `maykrd@ganymede` | T1: landing conflict with m2. The verdict is stale. | System fact. R8. Summons the owner seat. |
| 6 | The Sentinel needs m2 in its worktree. | nobody defined | Unchanged. | The Forge must bring m2 to that Arena: the Sentinel has no forge identity. No verb for it. |
| 7 | The Sentinel merges, resolves, reports head h3. | `sentinel@m/T1` | T1: `head: h3`. | Runs the gate for h3 on m2. |
| 8 | Green. Landed. Closed. | `maykrd@ganymede` | T1: gate pass for h3, landed commit, closed, claim released. | R9. Summons `uac@m`. Cleans up worktree, branch and session. |

Gaps:

- Who runs the gate, where and when. If a role must ask for it, the role must stay awake for
  the run or be woken by the verdict.
- Where: on the Sentinel's Arena, in a used worktree, on a host of lower trust. Or on the
  landing host after the fetch, clean, at the price of a second build.
- "Verdict for a head" is too little. A verdict is for a head on a base. When main moves, the
  verdict is stale, and principle 4 calls stale unknown. Each landing then voids all waiting
  verdicts. Without a landing queue, parallel Sentinels re-gate each other.
- No landing queue. No statement that landings in a Mission happen one at a time.
- The landing strategy is undefined. If landing makes a new commit, the landed commit is not
  the gated head.
- The loop of steps 2 and 3 has no bound in the manifest. See X1.
- Red for reasons outside the task: a flaky test, a main that is already red. The Sentinel
  cannot fix it. Who may waive? Only the Slayer, as a separate recorded fact. No verb for it.
- "Review" as evidence. By whom? A role: then the gate summons, and the gate is a workflow.
  The Slayer: then it is an Inbox item.
- CI is outside the work store and takes time. Someone must poll and write the result to the
  bead. CI needs a push. The Forge contract has no push, though the identity section uses one.
- Gate logs are large. The bead holds a link. To what, kept how long?
- Forge lacks: push, bring main to a worktree, remove a worktree. "Fetch" is ambiguous: from
  the origin, or from an Arena.
- A hold between steps 4 and 5. See Scenario 4.
- Main turns red after the landing. Revert? A bug bead? By whom?

## Scenario 9: interactive planning or research session

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The Slayer starts a live session with the planner role. | `slayer` | By the manifest: no bead is needed. Assumed: an anchor bead P1, kind idea, owner `planner@m`, mode interactive. | No rule matches. This is a summon fired by the Slayer directly. Who may call fire is not said. |
| 2 | They talk in the window. The planner reads code. | `slayer`, `planner@m` | Nothing, unless the planner writes drafts. | Nothing. |
| 3 | The session crashes after an hour. | nobody | P1: unchanged. | With an anchor: R7 resumes the same conversation. Without: the daemon knows nothing and the hour is lost. |
| 4 | The planner writes the result: epics E2 and E3, their tasks, dependencies, a summary. | `planner@m` | E2, E3 and tasks: open, no steering. P1: summary comment with links. | Agent changes: nobody. |
| 5 | The session ends. | `planner@m` | P1: done reported. | Nobody. |
| 6 | "The UAC then coordinates their implementation." | nobody | No steering on E2 or E3. | Nothing. No human change, no addressed change, no go. |
| 7 | The Slayer applies go on E2 and E3 in one action, after one preview. | `slayer` | `steer:go` on both epics and their current tasks. | R3. One summon of `uac@m`. Then as Scenario 1 from step 9. |

Gaps:

- The manifest reads as if the hand-over to the UAC were automatic. By its own invariants it is
  not. Step 7 is required and missing from the text.
- The tempting shortcut: an interactive session carries the Slayer's authority. That breaks
  "agents never steer" and attribution. The manifest should say outright that it does not.
- A session that starts without a bead has no anchor for claim, cost, recovery or record.
  "Everything ends on a bead" should add: every session starts on one.
- Steering on a set of beads with one preview. Not in the contract.
- Draft beads written during the talk show up for the UAC and in `ready`. They need a draft
  mark. Writing only at the end loses the hour on a crash.
- Where a research result lives. A long text does not fit a bead well. As a file in the
  repository it needs a worktree, the Gate and the Forge. The worktree invariant names only the
  Sentinel. What other roles may write, and where, is undefined.
- The UAC and the Sentinels get the beads and nothing else. Nothing checks in code that a task
  has the minimum: scope and acceptance. A cheap check before dispatch would.
- The session never ends: the Slayer walks away. Nothing is written. No clock.
- The chat is not kept. Fine by principle 14. The harness transcript on the Arena is the only
  trace, and the bead does not link to it.

## Scenario 10: two Arenas

The UAC session runs on ganymede. The Sentinel runs on triton. One central database.

| # | Step | Who acts | On the bead afterwards | What the daemon does |
| --- | --- | --- | --- | --- |
| 1 | The UAC assigns T1 to a Sentinel seat. | `uac@m`, written by `maykrd@ganymede` | T1: `seat: sentinel@m/T1`. | Which daemon sees it? With one daemon (A8): `maykrd@ganymede`. R4 matches. Placement on triton. Who decides is undefined. |
| 2 | The daemon records the summon, creates a worktree on triton, starts the session there through Mux over ssh. | `maykrd@ganymede` | T1: summon id, `arena: triton`, branch, base commit. | Fire. Needs a clone of the repository on triton, kept fresh by the Forge. |
| 3 | The session fetches its brief and claims T1. | `sentinel@m/T1` | T1: in progress, owner, lease, session. | `maykr` on triton calls `maykrd@ganymede` over the tailnet, with a token issued at start (assumed). Receipt. |
| 4 | The Sentinel posts a question to `uac@m`. | `sentinel@m/T1` | M1 in the central store. | R4. Delivers to the UAC session on ganymede. |
| 5 | The UAC answers by post. | `uac@m` | M1: acknowledged. M2 to `sentinel@m/T1`. | R4. Delivers to the session on triton through Mux over ssh. |
| 6 | The Sentinel commits and reports head h. | `sentinel@m/T1` | T1: `head: h`. | The Forge on ganymede fetches the branch from triton over ssh. Checks the tip is h. The commits now exist on two hosts. |
| 7 | The gate runs on ganymede in a clean checkout of h (assumed). | `maykrd@ganymede` | T1: gate pass for h on main at m. | Core. |
| 8 | The daemon lands: pushes under the factory identity. | `maykrd@ganymede` | T1: landed commit, closed. | R9. Summons `uac@m`. |
| 9 | Cleanup on triton: worktree and session. | `maykrd@ganymede` | T1: cleanup recorded. | Over ssh. If triton is off: pending. The retry needs a clock. |

Gaps:

- Which daemon. See X3.
- How `maykr` on triton reaches the writer: transport and proof of identity are undefined.
- Who chooses triton. An Arena has "capabilities and a trust level". Nothing says who reads
  them, or what a trust level forbids.
- Is the database password on triton? With a daemon on triton, yes.
- The repository on triton: who clones and refreshes it, under which identity. If the factory
  credential must stay off triton, ganymede must push commits to triton over ssh.
- When the branch leaves triton. Only at "done" means one disk holds the work until then.
  Fetch at every report and every checkpoint.
- The daemon must land exactly the commit the owner reported, fetched from the Arena on the
  bead, under the current claim number. Not stated.
- Mail volume, order and acknowledgement. See X4.
- Which clock measures the lease. Two hosts have two.
- The harness account on triton must exist. Its rate limit and spend are per account. No
  contract can read them, yet an invariant depends on spend.
- ganymede down: the sessions on triton cannot write. As in 5c.
- Mux over ssh: start, send, stop and list must work on the other host. Whether `rex` reaches
  across hosts, or the daemon uses ssh to reach a local `rex`, is not said.

## Compared with Yegge's factories

From `beads-factories.md`. Product behaviour there is from documents, not from trials.

| Yegge | Manifest | Finding |
| --- | --- | --- |
| Gas Town: the assignment hangs on the worker's hook and survives a restart. | Principle 1 says the same. | Agreed. But the manifest's owner may be a session (A6). |
| Gas City: a session claims a ready item itself at startup. | The daemon pushes a summon with a brief. | Pull makes claim and receipt one step. Push needs X5. Point 5 of X5 borrows the pull. |
| Gas City orders fire on cooldown, cron, condition, event or by hand. | Events only. | No clock. See X6. |
| Gas City: an open batch suppresses another run; a timeout while checking skips dispatch. | "Coalesce" and "unknown stops", as words. | The mechanism is missing. |
| Gas City events carry sequence numbers for replay. | `watch` with a cursor. | Same idea. Must also carry the actor and the value before and after. |
| Gas City pools have a minimum, a maximum and a demand check. | "Limits stop new summons." | No block, no queue of stopped summons. |
| Gas City labels classify records; metadata routes work to an agent. | No kinds, no address field. | A1 and A4. |
| Gas Town Refinery: a merge queue; rebase; follow-up work on conflict; failures go back to the worker. | Gate and Forge, no queue, no way back. | Scenario 8. |
| Gas Town: the worker pushes its branch and files a merge request bead. | Sentinels cannot push. | The Forge must collect. See X7. Protocol records as beads have a precedent. |
| Gas Town Witness restarts a crashed session in its worktree. | No supervisor role. | A system fact plus R7 does it without a model. Needs A5 and A10. |
| A supervisor killed live crews it took for stale. | Principle 4. | The right answer. It needs the human "declare lost" step. |
| Wheelhouse: waking 18 seats on a timer costs inference; some were parked. | No model is woken without work. | Good. But the research recommends a cheap clock in code, not no clock. |
| Convoy groups tickets across rigs. | Nothing across Missions. | Scenario 7. |
| A seat keeps scope, authority and history across sessions. | Role: "scope, keycards, memory". | Where memory lives is undefined. |

## What holds up

- The four separate facts (principle 3). Every scenario needed them apart.
- "Unknown stops". It gives the right outcome in 5b, 5c and 5d.
- One central store. It gives one order for changes and mail, and a claim that is truly exclusive.
- The claim as the last guard against two workers.
- Sentinels without a forge identity. It forces every landing through one place.

## Minimal label and metadata vocabulary

"Daemon" in the second column means: written by the daemon from evidence, never on an agent's
request.

| Name | Who may set it | Meaning |
| --- | --- | --- |
| kind: `idea`, `epic`, `task`, `bug`, `decision`, `message`, `tracker` | The creator, once. Never changed. | What the bead is. Decides what go means, and which views and `ready` show it. |
| `steer:go` | Slayer only | The role in line may work on this bead. Stamped on each bead in the preview. Not inherited later. |
| go revision | Daemon, at apply | The content the go approved. |
| `steer:hold` | Slayer only | No start, no continue, no landing. Inherited live by all children. Lies on top of go. |
| hold reason | Slayer only | Free text. |
| `answer` | Slayer only | The chosen option on a decision, plus free text. |
| `options`, `recommendation` | The asking role | Content of a decision. |
| `inbox` | Any role or the daemon, through ask or notify. Removed only by the Slayer. | Waits for the Slayer. |
| inbox kind: decision, reply, notice | As `inbox` | Whether an answer is steering. |
| `to` | The sender | The addressee seat of a message. |
| `from` | Daemon | The sender. |
| `about` | The sender or asker | The bead a message or decision concerns. |
| `in-reply-to` | The sender | Thread. |
| `reply-to` | The asker | The seat to wake on an answer. |
| acknowledged by, at | The addressee | Handled, not merely read. |
| `seat` | UAC | The seat a work bead is assigned to. This is an addressed change. |
| owner, lease, claim number | Daemon, at claim | Who owns the bead. The number rises with each new owner. |
| `waiting-on` | The owner | A bead id or `slayer`. The owner has no session and is not dead. |
| `arena`, `session`, `mode`, summon id | Daemon | Where the owner's session runs and how. |
| `attempt`, end reason | Daemon | Retries and why the last session ended. |
| `branch`, `base` | Daemon | The worktree's branch and where it started. |
| `head` | The owner, by reporting | The commit offered for landing or as a checkpoint. |
| fetched | Daemon | The last commit that is safely off the Arena. |
| gate verdict, with head, base, evidence link, attempt | Daemon | The landing verdict. |
| landed | Daemon | The commit on main. Set together with close. |

Later: gate waiver (Slayer), declare lost (Slayer), rank across Missions (Slayer), draft mark
(any role). Priority: decide whether it is steering before anyone uses it for dispatch.

## Missing or wrong in the manifest, ranked

### Blockers for an MVP

1. **"Agent" and "addressed" are undefined.** No actor kinds. No definition of an addressed
   change. No statement that daemon-recorded facts may wake. No bound on chains. (X1, A4, A5)
2. **The loop has no driver between Session and Gate.** Who starts the gate, who lands, who
   closes. A Rule can only summon, so this is either core workflow or a paid model pressing
   "next". (A7, X8)
3. **Which daemon.** Singular in the text, per Arena in the actor name. How `maykr` on an Arena
   reaches the writer. The API is not a block. (X3)
4. **Summon has no mechanism.** No durable intent, no defined receipt, no Mux list, no start
   that is safe to repeat, no delivery into a running session, no check for unread mail at
   session end. (X5, A9)
5. **Seat and ownership.** `<role>@<mission>` cannot tell two Sentinels apart. Owner is seat or
   session? Who renews the lease? No waiting state. No claim number to fence an old owner. (A6)
6. **No clock.** (X6)
7. **Steering has no semantics.** No vocabulary. Go and hold undefined. Inheritance undefined.
   Hold is not core and has no way to stop a session. Go is not bound to content. The namespace
   is not enforced. The Slayer's identity is not established. Rule files are unprotected. (X2)
8. **Code is durable and outside the work store.** No rule for when the Forge fetches a
   Sentinel's branch. Forge lacks push and has an ambiguous fetch. (X7)
9. **No bead kinds, and a Bead contract without list, assign, release and renew.** Mail,
   decision and tracker beads appear as ready work. Inbox and Post cannot be built. (X4, A1)
10. **Dispatch and limits.** No verb for the UAC to hand a bead to a Sentinel. No placement.
    A summon stopped by a limit is neither kept nor retried. Spend cannot be read anywhere.

### Wrong as written

- "Everything durable lives in the work store; everything else may be lost." False for commits.
- "Any session, daemon or host can be lost and the work continues." With one database and one
  dispatcher the work survives; it does not continue. Principle 4 says it waits.
- "A change made by an agent wakes no one, unless it is explicitly addressed. (No ping-pong.)"
  It does not prevent ping-pong, and it stalls the loop as written.
- "The core knows no roles and no workflow." It knows UAC, Sentinel and the landing loop.
- "The session mode changes where a reply is shown, never what is recorded." Not enforceable
  by the core, and at odds with principle 14.
- "`match(change)` → summons." Hold, gate and landing are reactions that are not summons.
- The interaction text "the UAC then coordinates their implementation" skips the Slayer's go.
- Summon's first adapter is "the maykr daemon", but the daemon is not a block and has no contract.

### Can wait

- Keycard design. For the MVP: a static table of allowed verbs per role.
- The threat model. For the MVP: sloppy agents. Still run the daemon as its own OS user.
- More than one Mission: stores, dependencies across them, addresses, rank. (Scenario 7)
- Interactive mode and live planning. (Scenarios 6 and 9)
- Gate: waiver, review, CI, landing queue. The base-aware verdict should not wait long.
- Standing intent for bugs. Intake from outside sources.
- Spend metering. Start with a concurrency cap.
- Arena loss: declare lost, restart elsewhere.
- Role memory. Briefing refresh. Backup and restore. HUD health view. Mail retention.

## Contract changes

| Block | Add | Remove or change |
| --- | --- | --- |
| Bead | list (by kind, label, parent, address); assign; release; renew; reopen; kind at create; claim returns a number | `watch` must give: sequence number, bead, field, before, after, actor. `close` on work beads is for the daemon only. `ready` returns work kinds only. |
| Steering | clear; effective (with inherited hold); explain (why a bead would or would not run); apply on a set | `apply` stamps the listed beads. `journal` is a view over the bead log, not a second store. |
| Rule | validate; explain (which rules a change would fire); version | Result is "reactions", or hold, gate and landing are declared core. Targets may be computed. |
| Role | seat address; brief (compose from bead, mail and checkpoint) | Say who may call `fill` and `release`. |
| Keycard | list | First adapter: a table in the role file. |
| Session | report (done, waiting, gave up); a contract of its own | Not only "owned by Mux". |
| Harness | deliver at a turn boundary; interrupt; usage; end reason; conversation id | "hooks" must name at least: before each tool call, at session end. |
| Arena | health and last seen | Say what a trust level forbids. |
| Mux | list; send; start by name, safe to repeat; end status | `set mode` must say whether it restarts the process. |
| Post | reply (thread); wait; expire | Define `ack` as handled. Address is a seat, never a session. |
| Inbox | ask (decision with options); notify; dismiss | `answer` on a decision is steering; on a reply it is a comment. Say so. |
| Summon | intend; pending; reconcile; cancel; defer | `ack` renamed receipt, to tell it from the Post ack. `fire` by hand: say who may. |
| Gate | status; waive | Verdict is for a head on a base. Say where it runs. |
| Forge | push; collect (from an Arena); sync (main into a worktree); remove worktree; landing queue | Split `fetch` into collect and sync. `land` returns landed, conflict or refused. |
| Mission | config (limits, rules location) | Say whether "one work store" means one database each. |
| Briefing | none | Say what refreshes it. |
| New: Daemon | health; the place where "why it waits" is shown | It is the adapter of Summon today and nothing else. |
| New: API | transport; proof of identity for Slayer and sessions | HUD and the CLI on other Arenas depend on it. |
| New: Clock | at; after; cancel | Findings are written as system facts. |
| New: Limits | check; reserve; release | Stopped summons stay pending. |

## What a Rule file and a Role file must contain

Rule, one entry per rule:

- Id and version.
- The change: created, go applied, hold cleared, comment added, post sent, assigned, decision
  answered, session ended, gate verdict, landing result, lease expired, timer.
- The actor kind: human, system, agent. Optionally a role.
- The bead filter: kind, labels, state, owned or not, waiting or not.
- Preconditions checked in code: go in effect, no hold, ready, not owned, required fields present.
- The target: a named role; the owner; the addressee; the seat in a metadata field; the
  Mission's UAC.
- The seat scope: one per Mission, or one per bead.
- Delivery: to the running session or start one. Resume or fresh.
- Coalescing: key and window.
- Bounds: attempts per bead, back-off, what happens after the last attempt.
- Receipt deadline and what happens when it passes.
- Placement: required Arena capabilities and trust.
- The reason text put into the brief: why you were woken.

Rule files live where no agent branch can change them. Only the Slayer edits them.

Role, one file per role:

- Name. Seat scope: per Mission or per bead. How many at once.
- Purpose and method: the text the model reads. High freedom.
- Harness, model, default mode.
- Arena needs: capabilities and trust.
- Keycards: which `maykr` verbs; which kinds it may create; which labels it may set; whom it may
  post to; whether it may ask the Slayer; which secrets.
- Workspace: none, read-only checkout, or its own worktree.
- Claim: whether it claims its bead; lease length; who renews.
- Brief: what is included at start: the bead, the parent, unread mail, the last checkpoint, the
  seat's own recent writes, the reason for the wake.
- End protocol: the reports it must use. Duties enforced by a hook: no work without a claim;
  checkpoint before stopping; stop on hold.
- Escalation: to whom it turns first, and whether it may reach the Slayer.
- Limits: time and turns per session; retries.
- Memory: where it is kept.

## Proposed MVP cut

Goal: scenarios 1, 3, 4, 5a and 10 on ganymede and triton.

Shape:

- One daemon, on the host of the database. It is the only writer and the only rule matcher.
- `maykr` on both Arenas calls it over the tailnet with a token issued at session start. The
  Slayer proves identity separately. No token never means Slayer.
- The daemon reaches triton over ssh for Mux and Forge.
- The daemon has a clock.

Blocks in:

| Block | MVP scope |
| --- | --- |
| Bead | Facade over `bd` with kinds, list, assign, claim with a number, release, renew, and a change journal with sequence numbers. |
| Steering | `steer:go` and `steer:hold`, the decision answer, preview, apply. Namespace enforced in the daemon. Go stamped; hold inherited. |
| Rule | One file, outside the repository. R1 to R9 and R11. Computed targets. Attempt bounds. |
| Core reactions | Hold stops work. Reported head runs the gate. Green lands. Session end without a report is recorded. |
| Summon | Intent before start, receipt by brief fetch, reconcile on restart, pending while held or at the limit, unread-mail check at session end. |
| Role | Three files: `pm`, `uac`, `sentinel`. Allowed verbs as a table inside each. |
| Mux | `rex`: start by name, list, state, send, stop. No mode switch. |
| Harness | `claude`: start with brief, resume, a hook before each tool call (claim present, no hold), end reason. |
| Post | Addressed, with reply and ack as handled. Kind `message`, kept out of the work view. |
| Inbox | Decision beads with ask and answer, through the CLI. |
| Forge | Worktree, collect from an Arena at every report, sync, land one at a time, push, remove worktree. |
| Gate | A local check on the landing host, for a head on a base. Red goes back to the owner, three times at most. |
| Arena | Two, from a static file. Placement named in the role file. |
| Limits | A concurrency cap per Mission. |
| Clock | Lease expiry, receipt deadline, hold deadline. |

Blocks out: Keycard as a block, Briefing, CI, review, landing queue beyond "one at a time",
interactive mode, planner, researcher and triage roles, a second Mission, spend metering, Arena
fail-over, the btui HUD, role memory.

Tests that show the cut works, all against fakes first:

1. Scenario 1 end to end with three tasks, one depending on another.
2. Scenario 3 with the Sentinel session ended while it waits.
3. Scenario 4 with the hold arriving during a tool call, and again during landing.
4. Scenario 5a with three crashes in a row.
5. Scenario 5b at every point between match and receipt: no second owner, no lost wake.
6. Scenario 10 with triton unplugged after "done" and before the fetch.
7. Two agents posting thanks to each other: stopped by the hop bound, not by the spend limit.
