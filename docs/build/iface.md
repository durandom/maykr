# Build: iface

The second package of "one Project is one mux session, one agent is one tab, and `o` opens one
and goes there". It lands what a surface and the daemon say to each other about opening a session
and going to one, the final form of a role file, and the one place that says which harness may
run. After it the wire is closed for the first install. Branch `b-iface`, on top of `0ed3170`
(main, the third bundle with `tiers`, the shared file code, and `core`).

The packages named below come after this one, or are built beside it (`mux`, `rules`). First `mux`
(the adapter moves to tabs and shows a session for real), `rules` (the instruction files of a host),
`daemon` (what happens behind the verbs), `surfaces` (browser and command line) and `rehearse`.
Then `guard2`, `guard3`, `room` (several harnesses in one daemon), `effort`, `allowed` (which harness
may run, for good) and `pi`.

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
  harnesses on which the daemon starts the role without checks. The old line is refused by name,
  and the refusal says what to write instead.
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
    // no default: whoever wraps Projects has to pass it on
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
bad_request      seat_open names no role. The text says that the program that asked may be of
                 another version, and to start it again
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

A role file is refused with the file and the line. Where it shows what was meant, the refusal
says what to write, in words, since `maykrd check` prints all of it on one line:

```text
yolo = "opened"              Take the line `yolo` out, and write two lines at the end of the
                             file: `[open]`, and below it `yolo = true`. ("never": false)
a key of the role in [open]  Move [open] with its own line to the end of the file: a table takes
                             every line below it.
[harness] yolo = true        There it is a list of harnesses. The Slayer's stands below [open].
[open], scope = "bead"       It is for a role with one seat per Project.
[open], no prompt            Nothing says how to run what is opened.
```

## An older surface, a newer daemon, and the other way round

The command line was tried both ways, the one of `0ed3170` and the one of this branch, against a
socket with the real API over the fakes: `health`, `session list`, `project list`, `seat leave`,
`list`, `inbox`, `waits`, `tool list` and `seat open`. The browser was read and not run. `u` sends
the same request as `seat open`, and shows the text of a refusal.

| Asks | Answers | What works |
|---|---|---|
| old `maykr` | new daemon | everything but `maykr seat open`: `bad_request`, "missing field `role` [...] It may come from a program of another version than this daemon: start it again, from the same install" |
| new `maykr` | old daemon | everything but `maykr seat open`: `bad_request`, "unknown field `role`" |

No old surface can get an answer it cannot read. `started` was a word and is an object now, and
`no_harness` is a new code: the types of `0ed3170` read neither. But both come only after an opening,
and the old request for one is refused before. The list of the sessions has `problems` only when
there are some, and the old types pass over the field. So nothing has to be installed on every host
at one moment. **A browser that is open while maykr is installed has to be started again** before
`u` works.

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

## Ruled in review

The seven points the builder asked about.

1. **`MayOpen.refused` is filled already** (the plan: "empty until `allowed`"). Stands. The seam has
   the reasons now, and without them a home that lacks `harness/<name>.toml` would hear `no_harness`
   and not why.
2. **A Project with a role whose own harness may not run is not opened.** Stands. The other way
   would be to refuse that role alone and to open the rest.
   - The plan decided it in these words: "A role whose harness may not run refuses its Project, as a
     foreign harness does today" (`allowed`). It is no new kind of refusal. A harness without an
     adapter, a program that is not named, and an Arena without a home, a work directory or a mux
     each closed the whole Project before. New is only the missing `harness/<name>.toml`, and that
     only for a role that names no tier.
   - It comes while the Slayer is there. These files are read when the daemon starts and when a
     Project is added, never in between. `maykrd check` says the same with the fix before he starts,
     and the daemon says it in its first lines.
   - A Project that is half open looks sound. Its UAC plans and assigns, and nobody works. He would
     learn it from one notice for each bead.
   - The price, for one line in one file: the UAC is locked out, too, though its own harness is there.
     A session of that Project that still runs cannot report until the line is mended. And two verbs
     fail for every other Project as well, see "Open".
   - To refuse the role alone is not dear, should the Slayer want it. The engine has the wait already:
     a summon for a seat that cannot be started costs no start, gives one notice, and `waits` names
     the reason (`Stall::NoSeat`). Missing are a reason of its own in `maykr_engine::NoSeat`, a mark on
     the role (left out of `Config::roles`, its sessions that still run would be out of sight), and
     `Shared::seats` and `launching` in `rest.rs`, which ask every Arena of the Project for the one
     harness. **The moment to ask him is `room`**: with several harnesses it becomes likely that one
     of them is missing.
3. **A harness without its global file has no configuration**, also when the Project has a layer of
   its own for it. Stands. Whoever has not set a harness up has not decided what it may do. A role
   on a tier, as each shipped one is, was refused without that file already.
4. **A `tools.toml` that cannot be read refuses the files of every Project**, as `arenas.toml` does.
   Stands. The daemon does not start with such a file at all, so only `maykrd check` and a Project
   that is added later ever see it.
5. **A line that lists harnesses is honoured by its names** when somebody hands one to the seam. No
   file has one yet. Stands: an argument that is passed over would let run what the line leaves
   out.
6. **`maykrd check` prints the refusal of the harness a role names, and calls it wrong.** The plan
   wants it to print the whole answer. Stands while there is one harness: it is the same then.
   `allowed` prints the rest. An Arena that lacks a home, a work directory or a mux has its one
   line, and none about the harness until it is complete.
7. **`openings` tells every role that has the table**, also one that `seat_open` still refuses.
   Stands: only a file the Slayer wrote himself has it, and `daemon` lets such a role be opened. But
   it told a role with a seat per bead, too, with the address of a seat that cannot be. Such a file
   is refused now.

## Mended in review

Each has a test that was red. The second of the two wrappers was found by the compiler.

- **The refusal of the old line did not say what to write.** It named the line and listed the keys
  there are. Every home that was set up before meets it. Now it says the two lines that take its
  place, and that they go to the end of the file. So do the two mistakes that are near: `[open]`
  above the prompt, and `yolo = true` below `[harness]` (`maykr-daemon/src/files.rs`, `instead`).
- **`[open]` was taken on a role that cannot be opened.** On one with a seat per bead, `openings`
  offered a seat that cannot be. On one without a prompt and a harness, `seat_open` said "has no
  table [open]". Both files are refused now (`files.rs`, `Role::setup`). The plan had left this to
  `daemon`.
- **An Arena that names no mux was blamed on `tools.toml`** (`maykr-daemon/src/allowed.rs`). Of such
  an Arena nobody knows whether it is the daemon's own host. The advice was to add a table that helps
  nobody. Before the seam the daemon named the mux that is missing, and it does again.
- **For another host without any program the advice stopped the daemon.** `[arena.<name>.harness]`
  alone is no table of an Arena: the daemon refuses the whole file and does not start. The answer
  names the table above it, too.
- **A `harness/<name>.toml` that is a link leading nowhere was called missing.** The refusal sent the
  reader to `maykrd init`, and that leaves a link alone, so the next check said the same again. The
  link itself is named now (`files.rs`, `declared_for`), in the words `held` has for the files of a
  host.
- **Two more wrappers of `Projects` did not pass `openings` on**, both in tests
  (`maykr-daemon/tests/daemon.rs`, `serve.rs`). The default of the trait hid it. It is gone, so the
  compiler names the next one.
- **A request of another version was refused with the name of a field and nothing else**
  (`maykr-api/src/wire.rs`, `read_line`).

What was attacked and held, with new tests where there was none:

- No session runs without checks that nobody chose. `Run::opened` is set in `Engine::open_seat` and
  nowhere else, it is written into no ledger and no label, and every other start goes through
  `LaunchSpec::for_summon`, which leaves it empty. So nothing survives a restart, a second start of
  the seat or an old ledger. No profile of a harness can switch the checks off: the adapter refuses
  the four keys that would.
- A session gets none of the three verbs, and neither does a caller without a token over the
  network, under `trust = "none"` too. There a caller without a token on the daemon's own socket is
  the Slayer, as everywhere (see "Open").
- No way out of `seat_open` leaves a token for a session that does not run. New are: the start fails
  and the ledger does not take the seat back, a Project without a tracker bead, and a daemon that
  dies after each of the side effects of an opening.
- `asked_from` with escape sequences, quotes or a megabyte of letters reaches the mux as it was
  sent. It is in no ledger, no bead, no launch and no answer. A line of more than 4 MiB ends that
  one connection.

## Open

- **A home that was set up before needs a hand**, between the stop of the old daemon and the start
  of the new one. Each of the two refuses the file of the other.
  1. In `projects/<project>/roles/uac.toml` of each Project the line `yolo = "opened"` goes, with the
     three lines of comment above it, and the last two lines of the file become:

     ```toml
     [open]
     yolo = true
     ```

     A file that never had the line needs these two as well, or `maykr seat open` answers `no_seat`.
  2. In `roles/sentinel.toml` `yolo = ["codex"]` may come below `[harness]`, under `tier`. Nothing
     needs it before codex is there.
  3. `roles/pm.toml` stays as it is until `daemon`.
  4. `harness/claude.toml` has to be there. `maykrd init` writes it where it is missing and touches
     nothing that is there. One that `init` wrote before has no table `[held]`. A Project opens
     without it, and a session runs the same. Only the settings of a host are not written then
     (`docs/build/held.md`), and nothing writes them before `rules`. Whoever wants the table copies it
     from the end of the shipped file, `adapters/harness-claude/profile.toml`.
  5. `maykrd check` with the new program, then the start. A browser that is open is started again.

  The ledger is the same, so a session that is open may stay open for this package. That the plan
  wants every seat left before the first install is because of `mux`.
- **Whoever may ask as the Slayer chooses the checks.** Before, `yolo = "never"` was a bound: no
  request could go past it. Now `[open] yolo = false` is a proposal. Under `trust = "none"` a session
  that drops its token is the Slayer (`docs/port/open.md`, point 14), so it could open one without
  checks whatever the file says. Only a file without `[open]` is a bound. That is what the plan
  says ("request > role file"), and it belongs into the manifest.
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
- One Project that is refused takes two verbs with it for all others: the list of the sessions
  without `--project` (`maykr-api/src/api/look.rs`, `sessions`), and taking a seat by hand
  (`api.rs`, `seat_take`, where it reads the ledger of each). Both were so before. For the first
  `problems` is the place, and `daemon` fills it. `seat_open` asks no other Project.
- What `files::load` says of a role on a tier without a model is several lines, with a table to copy
  (`maykr-daemon/src/files.rs`, `models`, from `tiers`). `maykrd check` prints it on one line, and
  what one copies from there is no TOML. The refusals of this package are worded for one line.
- `docs/port/open.md` still tells of `yolo = "opened"`, as the note of its time.

## Where the plan and the code disagreed

The plan was written before `tiers` and `core` were in. What had landed stayed.

- `Run` has `opened` and `model`. Only `opened` changed.
- `Engine::open_seat` asks for the model of the role. That stays, and `choice` came between
  `opened` and `token`. See "Decided" for what becomes of the model on another harness.
- `[harness]` has `model` or `tier` already. `yolo` stands beside them.
- `RoleConfig::tiers` is one table, the one of the role's own harness. It is read from that entry
  of `profiles`. The table by harness is `daemon`'s.
- `BdProjects`, `Rest` and the Projects of a test all have to pass `openings` on. The plan gives the
  trait a default, "none", and a wrapper that forgets then refuses every opening. Three of the six
  forgot, all in tests. So there is no default.
- "No code reads the old line": one place does, `instead` in `files.rs`, and only when the file is
  refused already. It takes from the line what to say instead.
- The plan has `files::load` keep the answer and `Rest` make `MayOpen` of it. That second step is
  `ProjectFiles::openings`, so that whoever reads the files says the same.

## Tested

On `479a737`, after the merge with main (`833d26d`, with `held`). After it only this note changed. No
file was changed on both sides of that merge.

| Check | Exit | What it says |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 3565 passed. Before the review: 3480. The review added 12, the rest came with main. On the base: 3432 |
| `sh scripts/rehearsal.sh` | 0 | 7 scenes and the demo; not one line of the stage was changed |

- The builder's tests were seen red before their code, 47 of them by an assertion, against bodies that
  decide nothing. Four could be red only as a compile error:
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
- Of the 12 tests of the review eight were red first. Four were green at once: the code was right and
  nothing held it (three in `maykr-api/tests/api/opened.rs`, one in `trust.rs`).
- 19 faults more went into what was mended and into the two places that end a token, the opening itself
  and the sweep of every beat. Each was noticed, and each of the two places by a test of its own.
- The hand steps under "Open" were done on a throwaway home with the role files and the harness file of
  `0ed3170`. Before them `maykrd check` refuses `uac.toml` and says what to write. After the first step
  alone it reads the Project as sound.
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
- `adapters/mux-rex/tests/contract.rs` (in `shown`: `opened: None`) and `token.rs` (the `RoleSetup` of
  its one test): one literal each, which the plan's list names for all tests. **Nothing else in that
  crate was touched**, but `mux` works on it at the same time and meets these two places at the
  merge.
- `maykr-api/src/wire.rs`: the text of a request that cannot be read (from the review).
- `maykr-daemon/tests/daemon.rs` and `serve.rs`: their Projects pass `openings` on.
- `adapters/harness-claude/tests/exit.rs`: its home names the programs of its two Arenas now, and
  its Projects pass on what can be opened. It also holds that the shipped UAC starts in yolo.

## Wording for PLAN.md

Two entries say something else now. The lines are those of `833d26d`.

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

## Wording for MANIFEST.md

- Threat model: "A role file may name harnesses on which the daemon starts the role with their
  checks off (`yolo`), and may propose it for a session the Slayer opens. Then the text of the role
  holds the Session, and what the daemon and the forge refuse. A role file is no bound for what the
  Slayer opens: whoever may ask as the Slayer may switch the checks off. Under `trust = "none"` that
  is whoever comes by the daemon's socket without a token."
- Row "Harness" of the contracts: nothing. Row "Mux": nothing, `core` has it.

## For the packages that come next

`rules`
- It lands beside this package. Git shows one conflict, in `adapters/maykrd/tests/check.rs`: both
  sides added tests at one place, and all of them stay. **One thing git does not show:** the check needs
  `profiles` among its imports again (`adapters/maykrd/src/check.rs`). Tried in a copy: with that the
  tests of the check and of the role files are green.
- `rules` makes `profiles::layer` name a link that leads nowhere. Then the three lines about it in
  `declared_for` can go, when a link counts as there: `exists() || is_symlink()`.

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
- `roles/pm.toml` gets `[open]` as its last table. That the table is refused on a role with a seat
  per bead, and on one without prompt or harness, is done (`files.rs`, `Role::setup`).
- `Rest::open` refuses a Project for a role whose harness may not run. `problems` in the answer
  `sessions` is the place to name such a Project beside the others. Until it is filled, one such
  Project ends the whole answer (`api/look.rs`, `sessions`). `seat_take` in `api.rs` has the same
  weakness and no place in any answer yet.
- What the Slayer chose is held nowhere once the session runs: `Seated` in the ledger has neither the
  harness nor yolo. An opening that finds one open leaves `started` out for that reason. To say how
  that one runs, the ledger has to hold it, and an old one has to be read without.
- `Seats::place` asks another host for the one program. The daemon's own host is asked for none.
- What the check says of `yolo` and of `[open]` is yours: `yolo_alone`, `open` and `allows` have it.
  Nothing names a typo in the list of `[harness] yolo` before. It only takes yolo away.
- The check prints a finding on one line. Word a refusal with a table in it so that it can be typed
  from there.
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
- `started` is missing when a session was open already. Then the choice of the opener counted for
  nothing, and nobody can say how that session runs. Do not show the choice as if it had been taken.
- What `[open] yolo` proposes is a default and no limit. The opener may offer both, always.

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
- `Shared::seats` asks every Arena of a Project for the program of the one harness, and `launching`
  gives the launcher that one (`rest.rs`). With several, an Arena needs those that may run there and
  no other.
- `files::load` lays the layers of every known harness for every role (`declared_for`). So one
  `harness/<name>.toml` that cannot be read refuses every Project, also those that never use it. With
  one harness that is right. With three it is a decision.
- `files::load` reads `tools.toml` and `arenas.toml` as they are now, `Shared` has them as they were
  when the daemon started. A Project that is added in between can hear that its harness may run, and
  then that no program is named for it. It is refused either way, and the text is odd.
- Whether one missing harness closes the whole Project is to be asked again here: "Ruled in
  review", 2.

`allowed`
- The body of `harnesses` is yours, its callers stay. `files::load` hands it `line: None` today.
- `Allowed::provider` reaches `Placing::place` with the entry. `Ask` has no field for it yet.
- `FakeProjects::configure_openings` sets `refused`. `refuse_harness` can be built on it.
- Two answers of the seam are about an Arena and not about a harness: one that names no mux, and
  another host that `tools.toml` has no table for. Keep them before your list. A list cannot mend
  either, and "add a program" would send the reader to the wrong file.
- A refusal says what is so and what to change in one sentence each. `maykrd check`, the daemon's
  first lines and `no_harness` print the same two.
- Whoever wraps `Projects` has to pass `openings` on. The trait has no default.

`guard2`, `effort`
- `Ask` is made in one place, `Launching::prepare`. The entry, the choice and the profile of the
  harness that starts are at hand there. How hard a model thinks belongs to the model: what becomes
  of the one on another harness becomes of the other.

`guard2`
- `Ask::yolo` is the only word on whether the checks are off. It comes from two sides: the Slayer's
  choice, and the list of the role file for a session the daemon starts by itself. `Run::opened` alone
  does not tell: a Sentinel on codex has none and runs without checks.
- `[open] yolo = false` in a role file keeps nobody from a session without checks. The request wins.
- **A guard that does not answer must not cost a start.** What stops `prepare` comes out as
  `MuxError::Failed`, and the engine has counted the start by then. After three of them each summon
  lies in the Inbox as "was started 3 times". Only for `MuxError::Unreachable` the count is taken
  back (`maykr-engine/src/engine.rs`, `fire`). So answer with that one, or ask the guard when the
  Project is opened.
