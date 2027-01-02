# maykr manifest

Status: draft 3, 2026-12-23. Written with the Slayer; not yet approved as a whole.
Sections marked *(proposal)* have not been confirmed. Draft 3 folds in the findings of
`docs/scenarios.md` (a walk of ten scenarios through draft 2; it still says "Mission" where
this text says "Project").

## What maykr is

maykr is a software factory for one human, the Slayer. The Slayer states intent on beads. The
daemon sees every change and decides, without a model, what must happen. Roles do the work in
disposable sessions. Evidence decides what lands. Durable facts live in two places: work in the
work store, code on the forge remote. Everything else may be lost.

## The loop

```
Bead ── Steering ── Rule ── Reaction ── Session ── report ── Gate ── Forge
 work    Slayer     what     summon,     a role     done,     may it   land
 unit    says so    now?     gate, land  works      waiting   land?    it
```

## Principles

1. **Work is durable, sessions are disposable.** The assignment hangs on the bead, never on a
   process. If a session, the daemon or an Arena is lost, the work survives and waits; nothing
   is done twice.
2. **One source per fact.** Everything else is a view and may be rebuilt. The Slayer's inbox
   and agent mail are views over beads, not second stores.
3. **Four separate facts.** Intent (steering), readiness (dependencies), ownership (claim) and
   the landing verdict (gate) are never folded into one flag.
4. **Unknown stops.** Missing or stale evidence means "unknown". maykr waits and says why.
   It never guesses, never starts a second worker, never kills on suspicion.
5. **Cheap code first.** The daemon reacts to changes and to its clock, and matches rules in
   plain code. A model is woken only when a rule says there is work it can act on.
6. **Authority is explicit and attributable.** Every write names its actor. Agents never steer.
7. **A facade before every building block.** The core speaks maykr's vocabulary. A backend's
   name (`bd`, `dolt`, `rex`, `gh`) appears only inside its adapter; a check enforces it.
   One adapter is enough to start. The facade exists so the block is never bound to it.
8. **Contracts, fakes, tests first.** A contract states what maykr needs, not what a product
   offers. Every block has an in-memory fake. Fake and real adapter pass the same contract
   tests. All code is written test-first against the fakes.
9. **Freedom fits the risk** ([Anthropic, "Set appropriate degrees of freedom"][dof]: "Match
   the level of specificity to the task's fragility and variability"). It applies to the
   system itself:

   | Layer | Freedom | Holds |
   | --- | --- | --- |
   | Core (code) | low | the invariants and the fixed set of reactions |
   | Rules (config per Project) | medium | which change triggers which reaction for which role |
   | Roles (text) | high | how a PM plans, how a planner asks, how a Sentinel builds |

10. **The core knows reactions, not workflows.** It can summon a role, run a gate, land, stop
    a session and notify the Slayer. Which of these follows which change is a rule. PM,
    planner, researcher, bug triage, UAC and Sentinel are role files; maykr ships a default
    set. Labels and metadata are the protocol.
11. **AXI for every CLI.** The ten [AXI][axi] principles are the output contract. Deviations
    are written down one by one, with a reason.
12. **Steer at the tool.** A rule for agents lives in the tool they already use: a shim or a
    harness hook, not a prompt. A shim keeps the original output and exit code and adds
    hints; it denies only where a rule demands it (for example direct `bd`).
13. **The CLI is the default channel.** What counts leaves a session through the `maykr` CLI,
    not through its chat window. A session can be switched to interactive and back.
14. **Everything ends on a bead.** Every HUD is a client of the same API, and a chat with an
    agent is a HUD too: what was decided there counts once it is on a bead.
15. **Few dependencies.** 2.0 starts with a work store, a mux and a harness. No message bus.
16. **No cruft.** A block enters the core only when the loop needs it.

## Invariants (core, not configurable)

- Only the Slayer steers. The steering namespace is reserved; the daemon rejects any other
  actor. A Session is always handed its own token and is its seat, never the Slayer. Who a
  call without a token is, is a setting of the daemon (`trust`): with `login` it is nobody,
  and the Slayer proves identity separately; with `none` it is the Slayer, as in vega 1.0,
  and the daemon answers its own host only. The trust model is open again (Slayer,
  2026-12-24): until it is settled the factory runs with `none`.
- Hold always wins: no start, no continuing, no landing, for the bead and everything below it.
- One owner per bead at a time. A claim carries a lease and a number that rises with each new
  owner; an old owner can neither write nor land.
- Every change carries its actor and its kind: human, system or agent.
- Three things may wake a role: a change by the Slayer; a change by an agent that names an
  addressee (and then only that addressee); a fact the daemon records from evidence (session
  ended, gate verdict, landing result, timer).
- Every chain is bounded: attempts per bead and rule, hops per mail thread.
- Unknown stops (principle 4).
- Limits stop new summons; a stopped summon stays pending, it is not lost.
- A role that writes to a repository works in its own worktree, never in a main checkout.
- No work without a claim. A hook enforces it, not a prompt.
- The HUD shows nothing the CLI cannot say (Slayer, 2027-01-01). Every fact, state, count and
  hint on its screens comes from one place both use, and a `maykr` command prints it for an
  agent as for the Slayer. The HUD draws and steers; it works nothing out by itself. What is
  the HUD's own is only how it looks: colour, symbol, order on the screen, what is folded.
- Every Session of a Project can be seen, whoever started it (Slayer, 2027-01-01): that of the
  coordinating role too, and one opened or seated by hand, each with what is known of it. A
  parent has to be able to ask for that as the Slayer does.

## Vocabulary

Doom names for actors and places, Beads words for work, plain words for mechanisms.

## Building blocks

| Block | Definition | Contract (what maykr needs) | First adapter |
| --- | --- | --- | --- |
| **Slayer** | The one human. Source of all intent and authority. | | |
| **Project** | One identity, one work store, one Briefing, one accountable UAC. The daemon creates a Project's work store itself when the Project is added. | add (creates the work store), identify, list, config | normalized git remote |
| **Mission** | A goal with an end: a feature, an epic or a milestone. Not a new kind of record: one bead and everything below it. | (a view over beads) | a root bead with children |
| **Briefing** | The pinned status card of a Project: ELI5, TLDR, evidence, next decision. | get, set, age | a field on the tracker bead |
| **Bead** | A unit of work with a kind, state, dependencies, labels, metadata and a log. Beads terms are kept. Kinds: idea, epic, task, bug, decision, tracker. | create, show, list, update, move, comment, label, dep, ready (work kinds only), assign, claim, renew, release, close, watch (numbered changes with actor, before, after) | `bd` with its embedded engine, in the daemon's home |
| **Steering** | The Slayer's will on a bead, as reserved labels and metadata; the answer to a decision, but for one an agent writes down (Inbox). | preview, apply (on a set), clear, effective, explain | labels on beads |
| **Rule** | Config: "this change, by this kind of actor, on this kind of bead, triggers this reaction for this role", with bounds. Lives where no agent branch can change it. | validate, match(change) → reactions, explain | a file per Project |
| **Role** | A durable seat: scope, keycards, memory, degree of freedom. Address `<role>@<project>` or, per bead, `<role>@<project>/<bead>`. **UAC** coordinates one Project. **Sentinel** works one bead. | define, brief (compose from bead, mail, last checkpoint), fill, release | role files |
| **Keycard** | Authority: which `maykr` verbs, labels, addressees and secrets a role may use. | check, list | a table in the role file |
| **Session** | One disposable model run that fills a seat. Ends with a report through the CLI: done (with a head), waiting (on what), gave up (why). No report is a crash. Mode `cli` (default) or `interactive`. | report | |
| **Harness** | A model plus its program. | start with brief, resume same conversation, deliver at a turn boundary, hooks (before each tool call, at session end), end reason | `claude` |
| **Arena** | A machine where sessions run, with capabilities and a trust level. | list, capabilities, health | ssh over the tailnet |
| **Mux** | Starts, observes and stops a session in an Arena. A window is optional; watching is not interacting. | start by id (safe to repeat), list, state, send, stop (nothing is left of it), show it to the human, watch, set mode | `rex` |
| **Post** | An addressed, durable message between seats. *(proposal)* It is an addressed comment on the bead it concerns; mail without a subject goes on the tracker bead. | send, reply, inbox, ack (= handled) | comments in the work store |
| **Inbox** | What waits for the Slayer, across Projects: decisions, replies, notices. A decision is talked over in a session; the seat that asked, or the UAC, writes down what the Slayer said, why, and that it noted it. | ask, notify, list, answer, decided, dismiss | a label on beads |
| **Summon** | Wakes a seat at least once, with at most one owner taking effect: delivers to its running session or starts one. | intend, fire, receipt, pending, reconcile, cancel | the daemon |
| **Gate** | The evidence that a change may land: checks, CI, review. | run, verdict for a head on a base | local check + CI |
| **Forge** | Repository, worktree, branch and landing. Landing style (direct or pull request) and who triggers it are a rule per Project; the UAC is the default. | worktree, sync, publish branch, CI status for a head, land (landed, conflict, refused) | git + GitHub |
| **Clock** | Time events: lease expiry, missing receipt, hold not confirmed. Findings are written as system facts. | at, after, cancel | the daemon |
| **Limits** | Concurrency and spend per Project. | check, reserve, release | a counter in the daemon |
| **API** | The one way in for every CLI and HUD, with proof of identity. | call, subscribe | the daemon, over the tailnet |
| **HUD** | Any surface for the Slayer. The daemon keeps one standing on its own host. It is no Session: it holds no seat, no token and no bead. | client of the API | CLI, then the btui fork |

## The daemon

One daemon per factory, on ganymede. It is the only writer to the work store, the only rule matcher, and
it owns the clock. `maykr` on every Arena and every HUD call its API with a token issued at
session start. It drives the Arenas through Mux and Forge. It sees every change because it
made it; `watch` is for restart and for finding writes that went around it.

## Summoning

1. The daemon writes the intent before it starts anything. The id comes from change number,
   rule and seat, so a restart computes the same id.
2. Mux starts a session under that id; starting it twice does nothing.
3. The receipt is the session's first `maykr` call: it fetches its brief.
4. After a restart the daemon checks intents without a receipt against Mux. Running: wait.
   Certainly over: start again. Gone without a stop of the daemon's: an app may keep it for a
   while, so wait, stop it once more, then start again. Unreachable: stop and say why.
5. When a session ends, unread mail for its seat fires a new summon.

## Steering

- `steer:go` allows work on a bead; `steer:hold` forbids it. The Slayer sees a preview of the
  affected set before applying.
- Hold flows down to everything below, including beads added later.
- Go is bound to the content it approved: afterwards an agent may add notes and comments,
  not change kind, title, description or acceptance.
- A comment by the Slayer is never steering. Only an explicit steering action counts.
- A go on a Mission covers the beads agents add below it later. Beads an agent creates
  outside an approved Mission wait for the Slayer. What was added shows in the Briefing.
- A rule per Project can narrow this: a go on a bead marked risky covers exactly the beads
  shown in the preview.

## How the Slayer interacts

Mostly in the HUD, a browser of the work and of every session. From there the Slayer opens a
session and goes to it.

| Exchange | Direction | Where |
| --- | --- | --- |
| Status | UAC → Slayer | Briefing, pinned on top |
| Decision | role → Slayer → role | a decision bead with options and a recommendation; settled in the session, kept on the bead with the reason |
| Steering | Slayer → factory | reserved labels and metadata on a bead |
| Conversation | Slayer ↔ a planning or research role | comments on a bead |
| Interactive | Slayer ↔ a session | the session's window, mode `interactive` |
| Session | Slayer → a session of a role | opened and chosen in the HUD or with `maykr open`; an app of the Slayer's is asked to show it |
| Onboarding | Slayer → a new Project | a path and a few settings in the HUD (`n`) or with `maykr onboard open`; the rest in an onboarding session the daemon opens in the checkout |

An interactive planning or research session ends by writing its result down as epics and
tasks. They are proposals until the Slayer steers them; then the UAC coordinates the work.

## Identities

| Layer | What | Issued by |
| --- | --- | --- |
| Actor | Who did it: `slayer`, `maykrd`, or a seat address, plus the session id as detail. | the daemon, at session start |
| Arena user | The OS account sessions run as. | the host |
| Forge identity | Who pushes and lands. | the factory's GitHub App; the Slayer's account for the UAC |
| Harness account | Whose model subscription pays. | the harness login per Arena user |

- Agents call `maykr`; the daemon stamps the actor. Agents cannot reach the work store; it
  is a directory in the daemon's home, and a shim denies direct `bd`.
- Coordination runs over branches on the forge remote. A Sentinel pushes its feature branch
  with a short-lived, single-repository token of the factory's GitHub App, sees all other
  branches, and reads the CI result of its own branch or pull request, so it can fix a red
  one without the UAC. The App's private key stays on the admin Arena; a credential helper
  mints tokens on request.
- Only the UAC acts with the Slayer's forge account, and only the UAC lands. The forge
  itself refuses a Sentinel's push to the main branch (a ruleset, not a prompt).
- Every Arena has its own clone; git is the sync. No checkout is shared over a network
  file system.
- Threat model: sloppy agents, not hostile ones. Shims, hooks and the daemon as single
  writer suffice; daemon and agents may share an OS account. Hardening later means moving
  the daemon to its own account, without a redesign.
- A role file may name harnesses on which the daemon starts the role with their checks off
  (`yolo`), and may propose it for a session the Slayer opens. Then the text of the role
  holds the Session, and what the daemon and the forge refuse. A role file is no bound for
  what the Slayer opens: whoever may ask as the Slayer may switch the checks off. Under
  `trust = "none"` that is whoever comes by the daemon's socket without a token.

## Decisions so far (2026-12-23)

- vega 1.0 and all its projects stand still while 2.0 is built.
- 2.0 is a new repository, Rust, built test-first by a plain Claude session with `PLAN.md`,
  without vega 1.0 tooling. Code worth keeping is copied from 1.0.
- 2.0 is a new, separate operation with few Projects. No migration is forced. The Slayer,
  2026-12-24: the old beads of a project can be adopted once, from an export of the old
  tool, which the command line may have made (`maykr onboard --adopt`, `maykr project adopt`).
- A Project has no repository, one or several (the Slayer, 2026-12-31; until then it was
  exactly one). How work is brought together is a matter of each repository and never built
  in. Today's code still knows one repository with a remote; another case is built when a
  real Project needs it.
- A Project is brought in from the HUD; its onboarding session holds no seat and acts as the
  Slayer until there is a trust model (the Slayer, 2026-12-26).
- Work store: a thin facade; `bd` does ready, claim and dependencies natively.
- Post between agents runs over beads. No NATS.
- Mux: `rex` first; no herdr in 2.0.
- The MVP runs on two Arenas from the start (ganymede and triton), with shims that deny
  direct `bd` and with worktrees per Sentinel.
- ganymede is the headless host that is always on: the daemon lives there. proteus is the
  Slayer's laptop: the HUD runs there, and it may be asleep or away at any time.
- proteus becomes a third Arena after the MVP: a macOS Arena with a desktop, a browser and
  estate credentials. So an Arena's capabilities and trust level, not its name, decide which
  Session may run there, and the tool management must work on macOS and Linux alike.
- The first Project is maykr itself; a second, small one follows for the two-Project case.
- Landing is a rule per Project; the UAC is the default trigger.
- "Project" is the unit with one work store and one UAC; "Mission" is a goal with an end.
- A go covers the whole Mission, including beads added below it later.
- The daemon creates and owns every Project's work store itself, as a directory in its home,
  with `bd`'s embedded engine: no database server, no port, no password, no administrator.
  (Decided 2026-12-23 after a test of `bd` 1.4.2; it replaces the central Dolt server.) The
  price is speed, about half a second per call, one call at a time. If that hurts, a
  database server on the daemon's host is a change inside the adapter.
- The work store now lives on one host only. The daemon copies it to a second host on a
  rhythm and before every upgrade of the work store's tool, and the restore is tested.
- The work store's tool sends nothing to its makers: usage metrics are switched off.
- A repository carries no work store files and no maykr configuration, and knows nothing of
  the work store. The daemon's home on its host has one directory per Project, in two trees:
  - configuration (rules, roles, limits): only the Slayer changes it, and it is kept under
    version control of its own;
  - state (the work store itself, the ledger): only the daemon writes it. It is the one
    source of the work and is covered by the backup above.
  The home does not share a path with vega 1.0.
- The daemon installs and upgrades every tool its adapters drive, on every host where it is
  needed: the harness and the mux's tool in the Arena user's home on each Arena, the work
  store's tool in its own home. Each tool answers the same three questions: which version is
  there, install or upgrade it, does it pass the contract tests. Where the daemon cannot
  install a tool itself, it still checks the version and the tests and tells the Slayer what
  is missing; it never works with an unchecked one. Nobody pins a version
  from outside, and no tool upgrades itself while a Session runs; the daemon decides when.
  The daemon does not use a tool that a package manager put on the host. A new version is
  taken into use only after the adapter's contract tests pass against it; the version before
  it stays on disk to go back to.
- Agents are steered by shims and by the `maykr` CLI's own answers, not by a check before
  every tool call (Slayer, 2026-12-23; it replaces step 9's hook before each tool call). A
  shim sits in front of a known tool at the few moments that matter (a commit, a push, the
  work store's tool), asks the daemon there, and otherwise passes the call through with the
  original output and exit code. A refusal names the reason and the command to use instead,
  on stderr. If the daemon cannot be reached, a shim lets the call through and says so. This
  works the same for every harness. What a shim lets slip is caught where it counts: the
  daemon checks every report and every landing. One thing is asked before every command:
  whether it destroys what nothing brings back (Slayer, 2026-12-25). The answer is given on
  the Arena, without the daemon. No answer is a no.
- The daemon delivers. It knows each Session's state through the Mux and types a short
  pointer into the Session ("you have mail; run `maykr inbox`"); the content stays in the
  work store. vega 1.0 did this only on its old multiplexer, which could refuse a send to a
  busy Session by itself; on the present mux tool 1.0 held such pointers on purpose, because
  a look at the screen followed by typing leaves a gap in which a human may start a draft.
  2.0 accepts that gap under rules still to be proven against the real tool: type freely
  when no human is attached; when one is, type only into an input box seen to be empty. A pointer is safe to repeat and is repeated until the Session has
  fetched its mail, so a lost one costs nothing. The daemon does not type into a draft a
  human is writing or into a dialog. No harness hook is needed for delivery, so a Session is
  just a harness's normal terminal program in the Mux: it can be watched and typed into at
  any time, and "interactive" is not a separate way to start it.
- The daemon owns the state of every Session's harness, as one view: working, idle, blocked
  (on a permission, a question, a login, a trust dialog), a draft in the input box, an
  update waiting, ended. It also manages trust (a new worktree is trusted before the
  harness starts, so no Session sits at a dialog). This grows one state at a time, not all
  at once. Each state has a source: first what the mux tool reports about the program by
  itself; where it reports nothing yet, a bridge in the adapter (reading the screen, a file
  the harness writes) until it does. A state nobody can tell is "unknown", never a guess,
  and the daemon acts on "unknown" the careful way.
- The daemon manages the whole configuration of every harness it supports, globally: on
  every host, for the Sessions it starts and for the Slayer's own use of the harness alike
  (Slayer, 2026-12-23: "maykrd managed alles, global"). Hooks, settings, permissions, trust,
  update behaviour, state reporting, instructions, skills, plugins and whatever else the
  harness reads. It is declared in the daemon's configuration, in layers (global, then
  Project, then Role), and rendered by the harness's adapter. Every setting has one of three
  kinds: managed (the daemon writes it; a change by hand is drift, which is reported and
  put right), fleeting (the daemon sets at most a default and leaves it alone, such as a
  light or dark theme), or secret (a login; never in the configuration). No other tool
  manages these files or installs a hook of its own; the mux tool's own setup for a harness
  is not run. Hooks are not forbidden; unmanaged ones are. It is taken over one host at a
  time, and that does not wait for vega 1.0 to end there (Slayer, 2026-12-25). While both
  run, the global instruction files are the daemon's, whole, and name no product of ours, from one text the Slayer
  writes; a harness may have a text of its own. A
  settings file that both write is split by keys: each writes its own, the profile names
  those that somebody else holds, and those are no drift. The daemon takes such a file
  whole when 1.0 has left the host.
- A Role reaches its Session as the initial prompt, the first message of the conversation,
  not as a system prompt or a harness setting. So it works with any harness and can be read
  in the transcript.
- A Session uses the harness login of its Arena user and writes its transcripts where the
  harness normally writes them, so the Slayer's transcript collector finds them. What it
  loads is what the daemon declares for it, nothing a hand or another tool left on the host.
- Worktrees are made with worktrunk (`wt`), the Slayer's own worktree tool, as the first
  adapter of the worktree facade; the Project's own worktree hooks run. Landing stays with
  the daemon. worktrunk is one more tool the daemon manages on every Arena.
- Under `trust = "login"` the Slayer logs in once per device (one signature with their own
  key) and stays logged in on that device until they log out. Inside a Session the `maykr`
  CLI uses only the Session's own token, never the Slayer's login, so an agent cannot steer
  by accident. This guards
  against sloppy agents, not hostile ones; a proof per action can be added behind the same
  facade later.
- The beads browser reads and writes only through the daemon. If the daemon is down it says so
  and shows nothing: there is no way past the daemon (Slayer, 2026-12-24).
- One daemon for the whole factory, on ganymede: only writer, only rule matcher, owner of
  the clock. Every CLI and HUD, including the beads browser, goes through its API.

## Open questions

- Who closes a bead that does not land (research, planning)?
- Post as addressed comments, or as beads of their own?
- Where role memory lives.
- Names not yet confirmed one by one: Briefing, Keycard, Summon, HUD, Inbox, Rule.

## Sources

- Steve Yegge's factories (Gas Town, Gas City, Wheelhouse): vega 1.0 `docs/research/beads-factories.md`.
- [Skill authoring best practices][dof], Anthropic.
- [AXI][axi], Agent eXperience Interface.
- `docs/scenarios.md`: the scenario walk, with a label vocabulary, rule and role file fields,
  contract changes and a proposed MVP cut.

[dof]: https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices
[axi]: https://axi.md/
