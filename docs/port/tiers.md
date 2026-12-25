# Port: tiers

How large a model a Session runs on. In 1.0 every start of a Sentinel chose one of three tiers, and
a label on the bead won. In maykr a role file could name one model for all its Sessions, and no
shipped one did. Now a role names a tier, a label on a bead asks for another one, and a table says
which model each tier is. Branch `p-tiers`, from `e36d543`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited: other
ports write there too. What they should get is at the end.

**No real model has run on a tier yet.** The tests use fakes, or read the command line that the
adapter plans. The dress rehearsal has a stand-in for the program, which does not look at the model
it is given.

## How it is used

There is no new command and no new verb.

    # <config>/harness/<harness>.toml. `maykrd init` writes it where there is none.
    [tiers]
    flagship = "opus"
    balanced = "sonnet"
    budget = "haiku"

    # <config>/projects/<project>/roles/sentinel.toml
    [harness]
    name = "<harness>"
    tier = "balanced"      # or model = "<model>"; with neither the harness chooses

    maykr label add maykr-12 tier:flagship
    maykr label remove maykr-12 tier:flagship

`flagship` is for design and root causes, `balanced` for implementation, `budget` for mechanical
work. The prompt of the UAC tells it to label a bead before it assigns it.

## How it works

The daemon chooses the model right before it starts a Session.

1. The bead of the seat carries a tier label: that tier counts. The bead that woke the seat does
   not count when it is another one.
2. There is no such label: what the role file says counts, a tier or a model by its name.
3. The role file says neither: no model is named, and the harness chooses.

Which model a tier is stands in `[tiers]`, in the configuration of the harness. It has three layers:
global, Project, Role. The narrower one wins, tier by tier.

- The seats of the PM and the UAC have no bead. They run on what their role file says.
- A Session that runs keeps its model. A new label counts at the next start.
- When nobody can say which model is meant, nothing starts. That is so for two tier labels, for a
  tier nobody knows, and for any tier label where the harness has no table. No start is used up, no
  worktree is made, and other beads start as usual. The log of the daemon names the bead and the
  label. Once the label is right, the next beat starts the Session.
- `maykr label add` refuses an unknown tier, a second tier and any other spelling, such as
  `Tier:flagship`. The code is `bad_request`. For a second tier the refusal names the command that
  takes the first one off. The same label again is no error.

## What was done

- **Core** (`maykr-core/src/tier.rs`): `Tier`, `Models`, `labelled`, `of_label`. The prefix `tier:`
  stands in `protocol.rs`, beside the other marks the daemon relies on. Whether a label looks like
  one with a prefix is asked in one place now, for `steer:` and for `tier:` (`text::starts_like`).
- **Profile** (`maykr-core/src/harness_config.rs`): the table `[tiers]`, and `Profile::models`. The
  table is no setting: no file of the harness holds it, and no host differs by it. A new case of the
  contract holds that, for the fake and for the real adapter. The shipped profile has a table.
- **Engine** (`maykr-engine/src/config.rs`, `engine.rs`): `RoleConfig` has `model`, a `ModelChoice`,
  and `tiers`. `Engine::fire` chooses after the cap and before the start is counted. A role on a
  tier without a table is refused by `Config::check`.
- **Launch** (`maykr-core/src/mux.rs`, `maykr-daemon/src/launch.rs`): the model goes from the engine
  to the launcher in `Run.model`. The launcher takes it out and gives it to the harness. A mux is
  handed none.
- **Role files** (`maykr-daemon/src/files.rs`): `[harness] tier`, in the place of `model`. Both at
  once are refused. A tier without a model refuses the configuration, and the refusal prints the
  table to add and names the file.
- **API** (`maykr-api/src/api.rs`): the check where a label is put on.
- **Shipped roles**: the PM and the UAC on flagship, the Sentinel on balanced. Two lines in the
  prompt of the UAC.

One test goes the whole way (`adapters/harness-claude/tests/exit.rs`): the shipped roles and the
shipped table, a label over the CLI and the socket, and the model on the next command line.

Not built, as the critic cut it: a record on the bead of what a Session was started with, a command
that lists the models, and a reason of its own for a summon that waits for a label.

Left out by the design: the catalog of 1.0 with prices and scores, a table per host, a cheaper tier
when the quota is low, a reason that must be given for flagship, and the effort per bead.

## Decided

- The table in force has a model for every tier, or there is no table. One with a hole refuses the
  configuration of the Project, whatever its role says. A label may ask for any tier.
- What the role says and the table are two fields. So a label counts on a role that names a model.
- What looks like a tier label is never passed over in silence. Another case, a blank before or
  after it, and a tier nobody knows are all errors that name the label.
- The write guard does not reserve `tier:` as it reserves `steer:`. Whoever may label may use it.
  The API only checks the word.
- A tier label is refused beside another one also when nobody can read that other one. It came past
  the API then, from an import for example. `maykr label remove` takes any label off.
- A seat without a bead reads no label. A broken label on the bead that woke the UAC does not keep
  the UAC from coming.
- A summon that waits for a place, or under a hold, is not asked for its model. A bad label is told
  when it is its turn.
- The log tells it when the line of the Project's beat changes, and not at every beat. That is so
  for every reason a Session does not start.
- The kind of a bead chooses no tier. In 1.0 it did. By the default rules an assignment starts a
  Sentinel for epics, tasks and bugs only, and 1.0 ran all three on balanced.
- Names of models stand in the adapter's profile and in no other shipped file. Tests outside the
  adapter use invented names.

## Reused from vega 1.0

- `bead_tier` (`crates/vega-herdr/src/steering/tier.rs`, 37 lines), **adapted**: a label wins, and
  two labels or an unknown one are an error. New here: another spelling is an error as well, and
  the error names the label.
- What a tier is for, from `plugins/mux/help/spawn.md`: the words are in the prompt of the UAC.
- **Not reused**: `plugins/lanista` (about 3,600 lines) with its catalog, its installer and its
  pins. Three lines in the configuration of the harness do what `vega lanista pin` did for a tier.

## Decided (please confirm)

1. **The table holds names that follow the newest model**: `opus`, `sonnet`, `haiku`. 1.0 had exact
   ids and moved them three times in four weeks. An exact name in the table keeps one model.
2. **PM and UAC run on flagship, the Sentinel on balanced.** Until now every Session ran on what the
   account gives by default. So this moves the Sentinels to `sonnet`. `balanced = "opus"` undoes it
   in one line. Better asked before the first install.
3. **Whoever may label may put on `tier:flagship`**, also after the go. That includes a Sentinel on
   its own bead: its next Session runs on it. The change log names who did it.
4. **A tier without a model refuses the configuration of the Project**, and the refusal prints the
   table.
5. **A bad tier label that came past the API starts nothing**, and the log says why. The other way
   would be to pass it over and to run on what the role says.
6. **A label wins on every role whose harness has a table**, also on one that names a model. Without
   a table a bead with a tier label starts nothing.
7. **The table stays below the largest model of the harness.** That one may ask for consent to
   usage credits, and nobody is there to answer. A test holds it. One real run can change it.
8. **The word "Tier"** in the manifest. The text is at the end.

## Open

- Nothing in maykr says which model a Session ran on. Bead and role file say the tier. The command
  line and the transcript name the model. If the Slayer wants it on the bead: one comment by the
  daemon for each start would do.
- Who turns `opus` into a version is not known here: the installed program, or the service. If it is
  the program, two Arenas differ while they run two versions. An exact name in the table avoids it.
- A bad label is told in the log of the daemon and nowhere else. The Inbox does not hear of it.
- A Project whose files were written before this port goes on as before: its roles name no tier.
  Without a table a tier label there starts nothing. The next Project that is onboarded on that
  daemon is refused until its configuration has `[tiers]`.
- `maykr onboard` writes role files and no configuration of a harness. Where `maykrd init` never
  ran, the first Project is refused. The refusal names that command. It comes with the code
  `unavailable`, whose general hint says to try again in a moment. That hint is no help here.

## Needs the real world

No secret is needed.

- One short run for each tier, with the login of each Arena. The paid test of the adapter does one
  (`MAYKR_TEST_CLAUDE=1`), only in a checkout the program trusts already. It asks for `haiku`. For
  the other two its one line with the model is changed for the run. The transcript names the model
  that answered: the program may take another one and say so on its screen only.
- Whether a model of the table opens the question about usage credits. A Session would sit there.

## For the ports that touch the same places

- **`open`, on `main` since this branch began, got a hand at the merge.** It starts a Session in a
  second place: `Engine::open_seat` in `maykr-engine/src/seated.rs`. Git showed no conflict there
  and the compiler no error, and still the UAC that the Slayer opens would have run on the default
  of the account. Before it writes the ledger it asks `self.model(seat)` now, and puts the answer
  into `spec.run.model`. Two tests of the engine hold that, and one that goes the whole way.
- `adopt`, on `main` too: an adopted bead keeps the tier label it had in 1.0, and it counts here.
  With two of them, or with a tier nobody knows, nothing starts for the bead until one is taken
  off.
- `capacity`: its check comes after the cap, and the choice of the model after both.
- `review`: with a label the model belongs to the bead and not to the role.
- `arenas`, `janitor`, `orchestration`: `RoleConfig` has two fields more. Where they do not matter,
  a test writes `model: Default::default(), tiers: None`.
- `orchestration`: a summon that cannot start because of its label leaves no mark in the ledger. The
  view `maykr waits` does not show it.
- `config`: `Profile::parse` has one more arm, and its message lists `[tiers]` among the parts.
- Whoever adds to the prompt of the UAC: it has 32 of its 40 lines now.
- `browser` changes the last two lines of `docs/reuse-from-vega1.md` too.

## For MANIFEST.md and PLAN.md

Not written there. Proposed for `MANIFEST.md`, after the Slayer's yes:

- **Role**, the definition gets one sentence: "Names a **tier**, how large a model its Sessions
  need: flagship, balanced or budget. A `tier:` label on the bead of the seat wins."
- **Harness**, the definition: "A program and the models it can run. Its configuration says which
  model each tier is." It says "A model plus its program" today.

Proposed for `PLAN.md`:

- Where the role file is described: `[harness]` has `name`, and `model` or `tier`.
- Where the profile is described: `[tiers]` is a part of it and no setting. The contract has one
  case more.
- Where the questions of the program are listed: the consent for usage credits is "the role file's
  choice" there. It is the choice of the table now, and the shipped one stays below that model.
- The decisions and the open points above, under the step this port belongs to.

## Checks

See the hand-back of the branch for the four checks and their exit codes.

33 mutations were put in, one at a time, each to break one rule: in the engine (6), its
configuration (3), the launcher (2), the files (5), the API (6), the core (7) and the shipped files
(4). Every one turned a test red.

The dress rehearsal and the demo passed on this code, on one host. There `maykrd init` writes the
table, and the shipped roles start their Sessions through the real daemon and a private mux server.

## Second look

A second pair of eyes read the branch against the cut and its list of errors, and tried to break
it. Nothing is built that the cut dropped. Nothing of the cut is missing. No error of the list is
repeated. No code of the port was changed: only tests, and one fake of the testkit.

49 more mutations were put in, one at a time: in the engine and its configuration (16), the core
(12), the launcher and the files (8), the API (7) and the shipped files (6). 45 turned a test red.
Four did not. Each of the four has a test now, and turns it red:

- The engine noted the worktree of a seat before it chose the model. The note stayed in memory
  until another summon of the same beat saved the ledger. One test now reads the ledger after
  such a beat.
- The engine passed over a work store that could not be asked for the bead of the seat, and
  started the Session on what the role says. No fake store could fail a read. The shared fake
  store now fails one `show` when a test says so (`fail_on_show`). One test lets every question
  of a beat go unanswered in turn: nothing starts on a guess, and no start is used up.
- The engine asked for the model before it pointed a Session that runs to new mail. With a label
  nobody can read, the mail would have waited. One test holds that it is delivered.
- The refusal of an unknown part of a profile did not list `[tiers]` among the parts.

Read on 2026-12-25 on the public page of the harness about its models: the three names of the
shipped table are names it takes. The largest model may ask for consent to usage credits in a
terminal Session. After five minutes it ends the turn and sends nothing. So decision 7 stands.

Small, and not changed:

- A model in `[tiers]` with a blank before or after it is taken as it is, and reaches the command
  line. Only a name of blanks alone is refused. `[harness] model` in a role file had no check
  before this port and has none now.
- The refusal of a tier without a model has several lines, for the table. The log of the daemon
  prints them as they are. The CLI shows one quoted text with `\n` in it. `maykrd check` puts
  it on one line and turns `"` into `'`. The table is still easy to read in both.

For whoever lands this: `main` gave the shared fake store a way to refuse comments, and later one
to be unavailable as a whole. The failing `show` met the second at the merge and needed a hand: a
store that is unavailable says so first, and that `show` is not counted.
