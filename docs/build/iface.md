# Build: iface

The second package of "one Project is one mux session, one agent is one tab, and `o` opens one
and goes there". It lands what a surface and the daemon say to each other about opening a session
and going to one, the final form of a role file, and the one place that says which harness may
run. After it the wire is closed for the first install. Branch `b-iface`, on top of `0ed3170`
(main, the third bundle with `tiers`, the shared file code, and `core`).

The packages named below come after this one. First `mux` (the adapter moves to tabs and shows a
session for real), `daemon` (what happens behind the verbs), `surfaces` (browser and command
line) and `rehearse`. Then `guard2`, `guard3`, `room` (several harnesses in one daemon),
`effort`, `allowed` (which harness may run, for good) and `pi`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What
they should get is at the end.

## What was built

- **Three verbs of the Slayer** (`maykr-api/src/request.rs`, `api.rs`, `api/look.rs`).
  `openings` says what he can have opened. `seat_open` names a role now. It may name a harness,
  and whether the checks of that harness are off. `session_switch` brings a session before him.
  Only `seat_open` changes what the daemon holds.
- **Their answers** (`maykr-api/src/response.rs`). An opening says what the session was asked to
  run as, whether it stays, and whether an app shows it. `OpenedAs` is gone. The list of the
  sessions has a place for a Project that is missing in it. No daemon fills it yet.
- **What he chose goes with the launch** (`maykr-core/src/harness.rs`, `mux.rs`). `Run.opened`
  was a yes or a no. Now it holds the choice, or nothing: then the daemon starts the session by
  itself, and its role file alone says how.
- **The final role file** (`maykr-daemon/src/files.rs`, `roles/uac.toml`, `roles/sentinel.toml`).
  A table `[open]` lets the Slayer open the role. A list `yolo` under `[harness]` names the
  harnesses on which the daemon starts the role without checks. The old line is refused by name.
- **The seam** (`maykr-daemon/src/allowed.rs`): one function says which harness may run a role in
  its Arena, and why another may not. It is asked once per role, when the files of a Project are
  read, and the answer is kept with the role.
- **The launcher** (`maykr-daemon/src/launch.rs`) starts the harness that was chosen, or the one
  of the role file. It is the only place that decides whether checks are off. It keeps harnesses
  by Arena and name.
- **The daemon** (`adapters/maykrd/src/rest.rs`, `seats.rs`, `check.rs`). It opens no Project with
  a role whose own harness may not run, and `maykrd check` says so before it is started. A start
  on another host asks for the program of its own harness and of no other.
- **Command line and browser.** `maykr seat open` and the key `u` ask for the same session as
  before. Both send the role `uac` and the name of the terminal they run in.
- **The test kit.** The coordinating role of every fake Project can be opened, on the harness
  `alpha` and with its checks on. `configure_openings` changes that. `switches_nothing` loses an
  Arena right before a switch.

## The interface as it stands

```rust
// maykr-core/src/harness.rs
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice { pub harness: String, pub yolo: bool }

// maykr-core/src/mux.rs, in `Run`; `model: Option<String>` stays beside it
pub opened: Option<Choice>,

// maykr-api/src/request.rs
Verb::SessionSwitch { session: WhichSession, asked_from: Option<String> }
Verb::Openings {}
Verb::SeatOpen {
    role: RoleName,
    harness: Option<String>,
    yolo: Option<bool>,
    asked_from: Option<String>,
}

// maykr-api/src/response.rs: an `Option` and an empty `Vec` are left out of the JSON
Reply::Sessions { arenas: Vec<ArenaRow>, sessions: Vec<SessionRow>, problems: Vec<ProjectProblem> }
Reply::SessionSwitched(Box<SwitchedView>)
Reply::Openings { openings: Vec<OpeningView> }
Reply::SeatOpened(Box<SeatOpenedView>)
pub struct OpeningView {
    pub role: RoleName,
    pub seat: SeatAddress,
    pub arena: ArenaName,
    pub harness: String,        // the one the role file names, also when it may not run
    pub harnesses: Vec<String>, // those that may, the preferred one first
    pub yolo: bool,             // what the role file proposes
}
pub struct SeatOpenedView {
    pub seat: SeatAddress,
    pub summon: SummonId,
    pub arena: ArenaName,
    pub started: Option<Choice>, // `None`: one ran already, nothing was started
    pub stays: bool,             // `false`: one the daemon started by itself
    pub shown: ShownView,
}
pub struct SwitchedView {
    pub seat: SeatAddress,
    pub summon: SummonId,
    pub arena: ArenaName,
    pub shown: ShownView,
}
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ShownView { Yes { apps: Vec<String> }, No { why: String } }
pub struct ProjectProblem { pub project: ProjectKey, pub problem: String }
ErrorCode::NoHarness // "no_harness"

// maykr-api/src/projects.rs, in place of `opens_in_yolo`
pub struct MayOpen {
    pub harness: String,
    pub harnesses: Vec<String>,
    pub yolo: bool,
    pub refused: BTreeMap<String, String>, // by harness: why it may not run, and what to change
}
pub trait Projects {
    // default: none
    fn openings(&self, project: &ProjectKey) -> BTreeMap<RoleName, MayOpen>;
}

// maykr-engine/src/seated.rs
pub enum Opened { New, Already(Box<Seated>), Runs { id: SummonId } }
pub fn open_seat(&mut self, seat: &SeatAddress, opened: Seated, choice: Choice, token: Secret,
                 now: Timestamp) -> Result<Opened, SeatError>;

// maykr-daemon/src/files.rs
pub fn load(home: &Home, project: &ProjectKey, known: &[Known]) -> Result<ProjectFiles, FilesError>;
impl ProjectFiles { pub fn openings(&self) -> BTreeMap<RoleName, MayOpen>; }
pub struct OpenByHand { pub yolo: bool }
pub struct RoleSetup {
    // prompt, harness, may, asks and needs are as they were; `yolo` and `profile` are gone
    pub open: Option<OpenByHand>,
    pub yolo_alone: Vec<String>,
    pub profiles: BTreeMap<String, Profile>,
    pub harnesses: Vec<Result<Allowed, NotAllowed>>,
}
impl RoleSetup { pub fn allows(&self, harness: &str) -> Result<&Allowed, NotAllowed>; }

// maykr-daemon/src/launch.rs
impl<M, H> Launching<M, H> {
    pub fn new(inner: M, harness: H, setup: Setup) -> Self; // for a test: one harness for all
    pub fn by_name(inner: M, setup: Setup) -> Self;
    pub fn harness_on(self, arena: ArenaName, name: &str, harness: H) -> Self;
}
pub trait Placing {
    fn place(&mut self, arena: &ArenaName, id: &SummonId, spec: &LaunchSpec, session_dir: &Path,
             harness: &Allowed) -> Result<Place, String>;
}

// maykr-daemon/src/allowed.rs
pub struct Allowed { pub harness: String, pub provider: Option<String> } // FromStr, Display
pub struct Known { pub name: String, pub several: bool }
pub struct NotAllowed { pub harness: String, pub message: String, pub fix: String } // Display
pub fn harnesses(known: &[Known], arena: &Arena, programs: &BTreeMap<String, PathBuf>,
                 profiles: &BTreeMap<String, Profile>, project: &ProjectKey,
                 line: Option<&[Allowed]>) -> Vec<Result<Allowed, NotAllowed>>;

// adapters/maykrd/src/rest.rs
pub fn known() -> Vec<Known>; // one entry until `room`
```

On the wire:

```json
{"project":"maykr","verb":{"type":"openings"}}
{"type":"openings","openings":[{"role":"uac","seat":"uac@maykr","arena":"ganymede",
 "harness":"alpha","harnesses":["alpha","beta"],"yolo":true}]}

{"verb":{"type":"seat_open","role":"uac","harness":"alpha","yolo":false,"asked_from":"terminal:1"}}
{"type":"seat_opened","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede",
 "started":{"harness":"alpha","yolo":false},"stays":true,"shown":{"is":"yes","apps":["laptop"]}}

{"verb":{"type":"session_switch","session":{"seat":"sentinel@maykr/maykr-7"},
 "asked_from":"terminal:1"}}
{"type":"session_switched","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede",
 "shown":{"is":"no","why":"no app is connected"}}
```

A role file, final from the first install:

```toml
[harness]
name = "claude"
yolo = ["codex"]   # shipped in sentinel.toml only

[open]             # the last table of the file; shipped in uac.toml only
yolo = true        # without the line: false
```

What is refused, and when:

```text
not_slayer       a session asks, also the one the Slayer sits at. No token at all: no_token
no_seat          seat_open: the role is not the one that coordinates the Project, or its file
                 has no table [open]. The text names the role that can be opened, or the table.
                 session_switch: the Project has no such role
no_harness       seat_open: the harness may not run the role. The text says why, what to change
                 and which may
no_such_session  session_switch: nothing runs there, and nothing that ended by itself is kept
unavailable      the Arena is away or starts nothing, or the ledger cannot be read
in_use           seat_open: as before, and so is no_tracker
```

`no_seat` for a role and `no_harness` come before a token is minted and before the ledger is
read. That no app shows a session is in the answer and never a refusal.

## Decided

- What the request names wins, the harness and yolo each by itself. What it leaves out is what the
  role file says. So yolo from `[open]` holds for another harness, too: the Slayer sits there.
- For a session the daemon starts by itself only the list under `[harness]` counts, and only with
  the full name of the harness that starts. What `[open]` proposes counts for nothing there. No
  verb, no rule and no call of the engine can ask for a session without checks that nobody opened.
- Such a session is told what every session is told that the daemon starts. It asks nobody, unless
  its role file has `asks = true`.
- An opening goes to the session, and so does one that finds it open already: whoever asks for it
  wants to be there. A switch that fails takes nothing back.
- `session_switch` means the session that runs, or else the newest that ended by itself. A seat the
  Slayer took by hand is found, and the answer is "the Slayer sits in that terminal". Without the
  ledger nobody knows whether he does, so the answer is `unavailable`, and nobody is brought there.
- The daemon does not look at the project of a `session_switch`: the seat names it.
- `asked_from` is a text the caller sends. It is a hint for the mux, and nothing is decided by it.
- The browser hands that name to the way to the daemon alone. In the environment of the client it
  would choose who calls: a seat that was taken by hand in that terminal has a token of its own,
  and every key of the browser is the Slayer's.
- `openings` asks no mux. That an Arena is away is for the opening to say. The coordinating role
  comes first, the others by name.
- A name in the list `yolo` that this daemon has no adapter for refuses nothing. So the line can
  stand there before the adapter does, and a typo takes yolo away and never brings it.
- The model goes only to the harness the role file names. The engine picks it and does not know
  which harness was chosen, so the launcher leaves it out for another.
- One harness has one entry in the answer of the seam. Those that may run come first.
- A refusal of the seam says what is so, where that is said, and what to change.

## Decided, please confirm

1. **`MayOpen.refused` is filled already.** The plan says "empty until `allowed`". The seam has the
   reasons now, and without them a home that lacks `harness/<name>.toml` would hear `no_harness`
   and not why.
2. **A Project with a role whose own harness may not run is not opened.** The daemon refused a
   harness it has no adapter for before. Now a missing program and a missing profile count, too.
   Else every start of that role would fail later, one after the other.
3. **A harness without its global file has no configuration**, also when the Project has a layer
   of its own for it. That follows from the plan's rule for `profiles`. A home without the file ran
   before, with nothing declared. Now its Projects are not opened until `maykrd init` has written
   it (point 2).
4. **A `tools.toml` that cannot be read refuses the files of every Project**, as `arenas.toml` does.
   Read as "no program" it would send the Slayer to add a line that is there.
5. **A line that lists harnesses is honoured by its names** when somebody hands one to the seam. No
   file has one yet. An argument that is passed over would let run what the line leaves out.
6. **`maykrd check` prints the refusal of the harness a role names, and calls it wrong.** The plan
   wants it to print the whole answer. With one harness that is the same. `allowed` prints the
   rest. An Arena that lacks a home, a work directory or a mux has its one line, and none about
   the harness until it is complete.
7. **`openings` tells every role that has the table**, also one that `seat_open` still refuses.
   Only a file the Slayer wrote himself has it. `daemon` lets such a role be opened.

## Open

- **A home that was set up before needs a hand**, between the stop of the old daemon and the start
  of the new one. In `roles/uac.toml` of each Project the line `yolo = "opened"` goes, and at the
  end of the file come `[open]` and `yolo = true`. In `roles/sentinel.toml` `yolo = ["codex"]` may
  come under `[harness]`. Until then the daemon does not open the Project, and `maykrd check`
  names the file, the line and the word. A home that lacks `harness/claude.toml` needs `maykrd
  init` once more; it writes what is missing and touches nothing that is there.
- **A Project whose rules call its coordinating role something else than `uac`** cannot be opened
  by `maykr seat open` or `u`: they send the fixed name now, as the plan says. The refusal names
  the right one. Until this package the daemon filled it in. `surfaces` brings an argument.
- Until `mux` is in, every answer says "this mux shows no session by itself". The command line and
  the browser do not print it. `--json` has it.
- `Opened::Runs` is in the type and no engine answers it: a seat with a session of the daemon's own
  is `in_use`, as before. The API is ready for it (`stays: false`, the token dead at once), but no
  test can reach that line until `daemon`.
- No test covers the line of `maykr-hud/src/main.rs` that asks for the name of the terminal: the
  binary needs a real one. What the library does with the name is tested.
- `Known::several` is not read. To refuse a harness that has several providers is `allowed`'s.
- A table `[open]` is taken on a role with a bead of its own, and on one without a prompt. Neither
  can be opened. `daemon` refuses both in the file.
- `docs/port/open.md` still tells of `yolo = "opened"`, as the note of its time.

## Where the plan and the code disagreed

The plan was written before `tiers` and `core` were in. What had landed stayed.

- `Run` has `opened` and `model`. Only `opened` changed.
- `Engine::open_seat` asks for the model of the role. That stays, and `choice` came between
  `opened` and `token`. See "Decided" for what becomes of the model on another harness.
- `[harness]` has `model` or `tier` already. `yolo` stands beside them.
- `RoleConfig::tiers` is one table, the one of the role's own harness. It is read from that entry
  of `profiles`. The table by harness is `daemon`'s.
- `BdProjects`, `Rest` and the Projects of a test all have to pass `openings` on. The default of
  the trait is "none", so a wrapper that forgets it refuses every opening. One test did, and was
  mended.
- The plan has `files::load` keep the answer and `Rest` make `MayOpen` of it. That second step is
  `ProjectFiles::openings`, so that whoever reads the files says the same.

## Tested

| Check | Exit | What it says |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 3480 passed. On the base: 3432 |
| `sh scripts/rehearsal.sh` | 0 | 7 scenes and the demo; not one line of the stage was changed |

- The rehearsal ran on `d624a98`. After it only tests and this note changed.
- The tests were seen red before their code, 47 of them by an assertion, against bodies that decide
  nothing. Four could be red only as a compile error:
  `a_session_the_daemon_starts_by_itself_names_no_choice`,
  `the_new_verbs_and_answers_read_back_as_written`, `seat_open_without_a_role_is_a_bad_request` and
  `only_the_slayer_opens_goes_to_a_session_and_sees_what_can_be_opened`.
  `without_a_name_the_role_file_decides` was never red: it holds what was so before. That
  `session_switch` refuses without the ledger was tested after its code.
- So a fault was put into each new rule, 141 one at a time: the seam 14, the role files 22, the
  launcher 20, what can be opened and the opening 40, going to a session 7, the wire 14, the
  daemon, its check and the stores 10, engine and launch spec 2, the command line 8, the browser 4.
  A test noticed 133. Eight went by: there the code was right and had no test. Now it has
  (`fc01e1b`), and each of the 141 is noticed.
- Not covered by any test: the line of the browser's binary that asks for its terminal, and what the
  API does with `Opened::Runs` (see "Open").

## Outside the plan's file list

- `maykr-api/src/api/look.rs`: `session_switch` and `problems` belong there. Finding the session
  that is meant is one function now, for `session_show` and `session_switch`.
- `maykr-daemon/roles/sentinel.toml`: the list for codex. The plan ships it, and the list of files
  leaves it out.
- `adapters/maykrd/src/check_there.rs` and `check_alarms.rs`: one call of `files::load` each.
- `maykr-testkit/src/mux_contract.rs`: one literal of `Run`. `fake_mux.rs`: `switches_nothing`. An
  Arena that is away stops the start, too, so a test could not have it go away between the two.
- `adapters/terminal/src/lib.rs`: its head said that only `maykr` asks there.
- `adapters/mux-rex/tests/contract.rs` and `token.rs`: one literal of `Run` and one of `RoleSetup`,
  which the plan's list names for all tests. **Nothing else in that crate was touched**, but `mux`
  works on it at the same time and meets these two places at the merge.
- `adapters/harness-claude/tests/exit.rs`: its home names the programs of its two Arenas now, and
  its Projects pass on what can be opened. It also holds that the shipped UAC starts in yolo.

## Wording for PLAN.md

Two entries say something else now.

- Line 1471, on the mode that skips permissions. For "a session the Slayer opens on a seat whose
  role file says `yolo = "opened"`; see `docs/port/open.md`" write: "a session the Slayer opens
  with yolo, or one the daemon starts on a harness its role file lists under `[harness] yolo`; see
  `docs/build/iface.md`".
- Line 3237, on `open`. For "when the role file says `yolo = "opened"`" write: "when the role file
  proposes it (`[open] yolo = true` since package `iface`)".

And the entry of the package, under step 16:

      Done, package `iface`: what a surface and the daemon say to each other about opening a
      session and going to one, the final role file, and the one place that says which harness
      may run. The wire is closed for the first install. Notes: `docs/build/iface.md`.
      Decided: the Slayer chooses harness and yolo each time he opens a session. What he leaves
      out is what the role file says.
      Decided: what the daemon starts by itself runs without checks only on a harness that the
      role file lists by name (`[harness] yolo`). The shipped Sentinel lists codex, no other role
      lists one.
      Decided: a role can be opened by hand when its file has the table `[open]`. Shipped is the
      UAC's. The old line `yolo = "opened"` is refused by name.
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

## Wording for MANIFEST.md

- Threat model: "A role file may name harnesses on which the daemon starts the role with their
  checks off (`yolo`), and may propose it for a session the Slayer opens. Then the text of the role
  holds the Session, and what the daemon and the forge refuse."
- Row "Harness" of the contracts: nothing. Row "Mux": nothing, `core` has it.

## For the packages that come next

`daemon`
- `seat_open` refuses every role but the coordinating one in `api.rs` (`if role != coordinator`).
  That check goes, and the rule of the engine takes its place. `openings` needs no change.
- Let the engine answer `Opened::Runs { id }` where it says `InUse(HeldBy::Session)` for a session
  of its own. The API kills the token, says `stays: false` and goes there. Test that line then.
- `RoleConfig::tiers` becomes a table by harness, and `open_seat` asks it with `choice.harness`.
  `RoleSetup::profiles` has the table of each harness that has a file. **`Launching::prepare` leaves
  the model out on a harness the role file does not name.** That goes in the same step, or the model
  you picked for the chosen harness never arrives. The engine then has to know which harness the
  role file names, for `[harness] model` counts there alone.
- `roles/pm.toml` gets `[open]` as its last table. Refuse the table on a role that is scoped to a
  bead, and on one without prompt and harness.
- `Rest::open` refuses a Project for a role whose harness may not run. `problems` in the answer
  `sessions` is the place to name such a Project beside the others.
- `Seats::place` asks another host for the one program. The daemon's own host is asked for none.
- What the check says of `yolo` and of `[open]` is yours: `yolo_alone`, `open` and `allows` have it.
- The first sentence of `launch::OPENED` is what the stand-in of the rehearsal looks for.

`surfaces`
- The test `every_verb_of_the_api_has_a_command` names `openings` and `session_switch` as the two
  without a command. Take each off that list with its command.
- `render.rs` prints both answers already, plainly. `stays` and `shown` of an opening are left out
  there and in `opened_lines` of the browser, each with a comment.
- Fill `asked_from` from `env.terminal()` in the command line, and from the one the browser's
  `Daemon` holds. **Do not put the terminal's name into the browser's `Env`.**
- `openings` tells the role that coordinates first, when it can be opened. When its file has no
  table, the first is another role. So look at the role before you put the first one in the place of
  the two constants `COORDINATES`.
- A harness the role file names and that may not run is in `harness` and not in `harnesses`.

`mux`
- `asked_from` arrives as the caller sent it: no length, no letters are checked. Do that where you
  use it. A name you do not know is no error.
- `Err` from `switch_to` is written into the answer as "no", with your text. So is `No`: "the app
  `<label>` is not connected" fits there (addendum A2). `Yes` must name at least one app.
- The daemon calls `switch_to` right after `start`, in the same request.

`rehearse`
- The rehearsal passed unchanged on this branch. It reads "started with yolo" on the screen of the
  browser and `bypassPermissions` in the log of the stand-in.

`room`
- `rest::known` is the one list of the adapters, for the daemon and the check. Give each harness to
  the launcher with `harness_on(arena, name, harness)`.
- A role can be opened on a second harness as soon as `known`, `tools.toml` and its global file
  have it. Nothing in the API or the launcher changes for that.

`allowed`
- The body of `harnesses` is yours, its callers stay. `files::load` hands it `line: None` today.
- `Allowed::provider` reaches `Placing::place` with the entry. `Ask` has no field for it yet.
- `FakeProjects::configure_openings` sets `refused`. `refuse_harness` can be built on it.

`guard2`, `effort`
- `Ask` is made in one place, `Launching::prepare`. The entry, the choice and the profile of the
  harness that starts are at hand there. How hard a model thinks belongs to the model: what becomes
  of the one on another harness becomes of the other.
