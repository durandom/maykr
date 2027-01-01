//! A launch made complete: the harness's plan becomes files in the
//! session's own directory and a launch spec the mux can carry out, and
//! the harness trusts the directory the session works in.

mod scratch;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_api::{Minting, Seating};
use maykr_core::harness::{Ask, Choice, May, Plan, PlanFile};
use maykr_core::harness_config::{
    Applied, ConfigError, Drift, Host, Profile, Rendered, Setting, Trusted, Value,
};
use maykr_core::steering::{Guarded, Steering};
use maykr_core::{
    Actor, ArenaName, BeadKind, BeadStore, GuardCall, Harness, HarnessConfig, HarnessError,
    LaunchSpec, Mux, MuxError, NewBead, ProjectKey, RoleName, SeatAddress, Seated, Secret,
    SessionState, Started, SummonId, Switched, Timestamp, env,
};
use maykr_daemon::allowed::{Allowed, Known, NotAllowed};
use maykr_daemon::arenas::ARENAS;
use maykr_daemon::files::{self, DEFAULT_LIMITS, OpenByHand};
use maykr_daemon::launch::{
    CONVERSATION, HOUSE, OPENED, OPENED_ALONE, OPENING, TOKEN as TOKEN_FILE, session_dir,
};
use maykr_daemon::programs::PROGRAMS;
use maykr_daemon::{
    CONFIG_ENV, Contacts, Home, Launching, RoleSetup, STATE_ENV, Setup, Watched, profiles,
};
use maykr_engine::{Engine, Opened};
use maykr_testkit::{
    FakeForge, FakeGate, FakeHarness, FakeLedger, FakeMux, FakeTokens, SharedBeadStore,
};
use scratch::Scratch;

const TOKEN: &str = "launch-token-not-a-secret";

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn id() -> SummonId {
    "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("a summon id")
}

/// The launch spec as the engine and the minting mux hand it on: who the
/// session is, the model it is to run, and its token.
fn spec(id: &SummonId) -> LaunchSpec {
    let mut spec = LaunchSpec::for_summon(id, &"maykr-12".parse().expect("a bead id"));
    spec.run.model = Some("large".to_owned());
    spec.run.token = Some(Secret::new(TOKEN));
    spec
}

/// The configuration of a harness that declares one key.
fn declares(key: &str, value: &str) -> Profile {
    let mut profile = Profile::default();
    let managed = Setting::Managed(Value::String(value.to_owned()));
    profile
        .declare(key.parse().expect("a key"), managed)
        .expect("one key");
    profile
}

/// The entry of a harness that may run.
fn entry(harness: &str) -> Allowed {
    harness.parse().expect("an entry")
}

fn choice(harness: &str, yolo: bool) -> Choice {
    let harness = harness.to_owned();
    Choice {
        harness,
        yolo,
        interactive: true,
    }
}

fn role() -> RoleSetup {
    RoleSetup {
        prompt: "You are the test's sentinel.\n".to_owned(),
        harness: "fake".to_owned(),
        may: vec![May::Read, May::Shell],
        asks: false,
        open: None,
        yolo_alone: Vec::new(),
        needs: Vec::new(),
        profiles: BTreeMap::from([("fake".to_owned(), declares("updates", "off"))]),
        harnesses: vec![Ok(entry("fake"))],
    }
}

fn host() -> Host {
    Host {
        home: PathBuf::from("/home/agent"),
    }
}

/// A guard, which says whose it is.
fn guard(of: &str) -> GuardCall {
    GuardCall {
        command: vec!["/opt/maykr/bin/guard".to_owned(), of.to_owned()],
    }
}

fn setup(scratch: &Scratch) -> Setup {
    let sentinel: RoleName = "sentinel".parse().expect("a role name");
    let mut next = 0u128;
    Setup {
        roles: BTreeMap::from([(sentinel, role())]),
        sessions: scratch.path().join("state/projects/maykr/sessions"),
        work_dir: PathBuf::from("/work/maykr"),
        host: host(),
        guard: guard("setup"),
        daemon: "unix:/run/maykr/daemon.sock".to_owned(),
        salt: Box::new(move || {
            next += 1;
            next
        }),
    }
}

fn launching(scratch: &Scratch) -> (Launching<FakeMux, FakeHarness>, FakeMux) {
    let mux = FakeMux::new();
    let launching = Launching::new(mux.clone(), FakeHarness::new(), setup(scratch));
    (launching, mux)
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path)
        .expect("it is there")
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn a_start_hands_the_mux_the_program_its_environment_its_directory_and_the_daemon() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch);
    let id = id();

    assert_eq!(
        launching.start(&triton(), &id, &spec(&id)),
        Ok(Started::New)
    );

    let launched = mux.launched(&triton(), &id).expect("a session");
    let run = &launched.run;
    assert_eq!(run.command[0], "fake-agent");
    // The last word of the command is the first message: what every
    // session is told, what its role file says, and its first task.
    let first = run.command.last().expect("a first message");
    assert!(first.starts_with(HOUSE), "{first}");
    assert!(
        first.ends_with(&format!("You are the test's sentinel.\n\n{OPENING}")),
        "{first:?}"
    );
    // The model is the harness's to put into the command. The mux could do
    // nothing with it and is handed none.
    assert!(
        run.command
            .windows(2)
            .any(|pair| pair == ["--model", "large"])
    );
    assert_eq!(run.model, None);
    assert_eq!(run.dir.as_deref(), Some(Path::new("/work/maykr")));
    assert_eq!(run.daemon.as_deref(), Some("unix:/run/maykr/daemon.sock"));
    assert_eq!(run.env["FAKE_AGENT_SEAT"], "sentinel@maykr/maykr-12");
    // The mux is handed no token, only the path of the file that holds it.
    assert_eq!(run.token, None);
    let environment = launched.environment();
    assert!(!format!("{environment:?}{run:?}").contains(TOKEN));
    assert_eq!(environment.get(env::TOKEN), None);
    let file = Path::new(&environment[env::TOKEN_FILE]);
    assert_eq!(std::fs::read_to_string(file).unwrap().trim(), TOKEN);
    assert_eq!(environment[env::DAEMON], "unix:/run/maykr/daemon.sock");
    assert_eq!(environment[env::BRIEF], id.to_string());
}

#[test]
fn the_files_of_the_plan_lie_in_the_sessions_own_directory_for_its_owner_alone() {
    let scratch = Scratch::new("launch");
    let (mut launching, _) = launching(&scratch);
    let id = id();

    launching.start(&triton(), &id, &spec(&id)).unwrap();

    let sessions = scratch.path().join("state/projects/maykr/sessions");
    let dir = session_dir(&sessions, &id);
    assert_eq!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("42_r4-assign_sentinel_maykr_maykr-12")
    );
    assert_eq!(mode_of(&dir), 0o700);
    let file = dir.join(FakeHarness::FILE);
    assert_eq!(mode_of(&file), 0o600);
    let text = std::fs::read_to_string(&file).unwrap();
    // What the role may do, that nobody is asked, and the configuration
    // its role file's harness is declared to have.
    assert_eq!(
        text,
        "may: read shell\nunlisted: deny\nguard: /opt/maykr/bin/guard\tsetup\nupdates = \"off\"\n"
    );
    // What the session is told is its first message, not a file.
    assert!(!text.contains("You are the test's sentinel."), "{text}");
    // The name of the conversation is kept for a session that resumes it.
    let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
    assert_eq!(conversation, format!("fake-{:032x}\n", 1));
    assert_eq!(mode_of(&dir.join(CONVERSATION)), 0o600);
    // The token has a file of its own, and is in none of the others.
    assert_eq!(mode_of(&dir.join(TOKEN_FILE)), 0o600);
    let entries = std::fs::read_dir(&dir).unwrap().flatten();
    for entry in entries.filter(|entry| entry.file_name() != TOKEN_FILE) {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        assert!(!text.contains(TOKEN), "{:?}", entry.path());
    }
}

#[test]
fn the_directory_a_session_works_in_is_trusted_before_it_starts() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let harness = FakeHarness::new();
    let mut launching = Launching::new(mux.clone(), harness.clone(), setup(&scratch));
    let id = id();
    assert_eq!(harness.trusted(&host()), Vec::<PathBuf>::new());

    launching.start(&triton(), &id, &spec(&id)).unwrap();

    assert_eq!(harness.trusted(&host()), [PathBuf::from("/work/maykr")]);
    assert!(OPENING.contains("`maykr brief`"));
    for first in [OPENING, OPENED, OPENED_ALONE] {
        assert!(first.contains("without a filter or a cut"), "{first}");
    }
}

// A session the Slayer opened: the seat of the role that coordinates.

fn ganymede() -> ArenaName {
    "ganymede".parse().expect("an arena name")
}

fn uac_id() -> SummonId {
    "7:opened:uac@maykr".parse().expect("a summon id")
}

/// What a UAC is started with whose role file lists these harnesses as ones
/// it runs on without checks by itself: the first message, and the file of
/// the fake harness.
fn uac_started(yolo_alone: &[&str], opened: Option<Choice>) -> (String, String) {
    let scratch = Scratch::new("launch-opened");
    let mut setup = setup(&scratch);
    let uac = RoleSetup {
        prompt: "You are the test's UAC.\n".to_owned(),
        may: vec![May::Read],
        // What the Slayer is proposed when he opens it is for whoever asks
        // him. Here it counts for nothing.
        open: Some(OpenByHand {
            yolo: true,
            interactive: true,
        }),
        yolo_alone: yolo_alone.iter().map(|&name| name.to_owned()).collect(),
        ..role()
    };
    setup.roles.insert("uac".parse().expect("a role"), uac);
    let mux = FakeMux::new();
    let mut launching = Launching::new(mux.clone(), FakeHarness::new(), setup);
    let id = uac_id();
    let mut spec = LaunchSpec::for_summon(&id, &"maykr-1".parse().expect("a bead id"));
    spec.run.opened = opened;

    assert_eq!(launching.start(&ganymede(), &id, &spec), Ok(Started::New));

    let run = mux.launched(&ganymede(), &id).expect("a session").run;
    let first = run.command.last().expect("a first message").clone();
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    let file = std::fs::read_to_string(dir.join(FakeHarness::FILE)).unwrap();
    (first, file)
}

#[test]
fn a_uac_the_daemon_starts_by_itself_runs_as_before() {
    let (first, file) = uac_started(&[], None);

    assert_eq!(
        file,
        "may: read\nunlisted: deny\nguard: /opt/maykr/bin/guard\tsetup\nupdates = \"off\"\n"
    );
    assert!(
        first.ends_with(&format!("You are the test's UAC.\n\n{OPENING}")),
        "{first:?}"
    );
}

/// The one line of a role file that switches the checks off with nobody at
/// the window. It names the harness: a role that goes to another one does
/// not take it along.
#[test]
fn a_session_the_daemon_starts_by_itself_runs_without_checks_only_on_a_harness_its_role_file_lists()
{
    for (listed, unchecked) in [
        (&["fake"][..], true),
        (&["other", "fake"], true),
        (&["other"], false),
        (&["fak", "fake2"], false),
        (&[], false),
    ] {
        let (first, file) = uac_started(listed, None);

        assert_eq!(file.contains("checks: off\n"), unchecked, "{listed:?}");
        // Nobody sits there all the same: nothing is asked, and it is told
        // what every session is told that the daemon starts.
        assert!(file.contains("unlisted: deny\n"), "{file}");
        assert!(first.ends_with(OPENING), "{first:?}");
    }
}

#[test]
fn what_the_slayer_chose_decides_for_a_session_he_opened_whatever_the_list_says() {
    for listed in [&["fake"][..], &["other"], &[]] {
        for yolo in [true, false] {
            let (first, file) = uac_started(listed, Some(choice("fake", yolo)));

            assert_eq!(file.contains("checks: off\n"), yolo, "{listed:?} {yolo}");
            // He sits at the window: what the role may not do he is asked.
            assert!(file.contains("unlisted: ask\n"), "{file}");
            assert!(first.ends_with(OPENED), "{first:?}");
        }
    }
}

/// The Slayer opened it and left it alone: whatever yolo says, nothing is
/// asked at the window, and it is told where its questions go.
#[test]
fn an_opened_session_that_is_not_interactive_asks_on_beads_alone() {
    for yolo in [true, false] {
        let alone = Choice {
            interactive: false,
            ..choice("fake", yolo)
        };

        let (first, file) = uac_started(&[], Some(alone));

        assert!(file.contains("unlisted: deny\n"), "{file}");
        assert_eq!(file.contains("checks: off\n"), yolo, "{file}");
        assert!(first.ends_with(OPENED_ALONE), "{first:?}");
    }
    let said: Vec<&str> = OPENED_ALONE.split_whitespace().collect();
    let said = said.join(" ");
    for must in [
        "leaves you to work alone",
        "Ask nothing in this window",
        "with `maykr ask`",
        "`maykr report waiting --bead <decision>`",
        "Go and hold are the Slayer's",
        "stay out of the Slayer's checkouts",
    ] {
        assert!(said.contains(must), "it does not say {must:?}");
    }
    assert!(OPENED_ALONE.lines().all(|line| line.len() <= 100));
}

#[test]
fn an_opened_session_is_told_who_sits_there_and_what_a_report_does_not_end() {
    let (first, file) = uac_started(&[], Some(choice("fake", true)));

    // What every session is told, what the role file says, and then what
    // differs here.
    assert!(first.starts_with(HOUSE), "{first}");
    assert!(
        first.ends_with(&format!("You are the test's UAC.\n\n{OPENED}")),
        "{first:?}"
    );
    let words: Vec<&str> = OPENED.split_whitespace().collect();
    let said = words.join(" ");
    for must in [
        "The Slayer opened this Session and talks to you here",
        "It ends neither this Session nor your seat",
        // Whatever its role: the role file has said what it does and what it
        // never does.
        "what your role never does you do not do here either",
        "stay out of the Slayer's checkouts",
        "Nothing lands but through `maykr land`",
        "Push nothing to a main line",
        "never as somebody else",
        "They do not widen what you may do",
        // A question is kept on a bead and settled here.
        "Never ask the Slayer anything that is not on a bead yet",
        "First `maykr ask <bead>`",
        "also when you are told to settle something in this window",
        "go on with what does not need the answer",
        "`maykr list --kind decision --state open`",
        "one at a time",
        "`maykr decided <decision>`",
        "Write down only what they said",
        "A decision is no go",
        "Run `maykr brief` now, alone on its line",
        "`maykr briefing`",
        "then wait",
    ] {
        assert!(said.contains(must), "it does not say {must:?}");
    }
    for of_one_role in ["write no code", "change no file"] {
        assert!(!said.contains(of_one_role), "{of_one_role:?}");
    }
    assert!(OPENED.lines().all(|line| line.len() <= 100));
    // The Slayer chose yolo, and sits at the window.
    assert_eq!(
        file,
        "may: read\nunlisted: ask\nchecks: off\nguard: /opt/maykr/bin/guard\tsetup\nupdates = \"off\"\n"
    );
}

/// A session that is given its first text holds no seat: it is told what
/// its own role says and that text, and nothing of what a seat is told.
#[test]
fn a_session_with_a_first_text_of_its_own_is_told_that_and_not_what_a_seat_is_told() {
    let scratch = Scratch::new("launch-first");
    let mut setup = setup(&scratch);
    let onboard = RoleSetup {
        prompt: "You bring a repository in.\n".to_owned(),
        ..role()
    };
    setup
        .roles
        .insert("onboard".parse().expect("a role"), onboard);
    let mux = FakeMux::new();
    let mut launching = Launching::new(mux.clone(), FakeHarness::new(), setup);
    let id: SummonId = "0:onboard:onboard@widget".parse().expect("a summon id");
    let mut spec = LaunchSpec::for_summon(&id, &"onboarding".parse().expect("a bead id"));
    spec.run.opened = Some(choice("fake", false));
    spec.run.first = Some("- key: widget\nRun `maykr guide onboard` now.".to_owned());

    assert_eq!(launching.start(&ganymede(), &id, &spec), Ok(Started::New));

    let run = mux.launched(&ganymede(), &id).expect("a session").run;
    let first = run.command.last().expect("a first message");
    assert_eq!(
        first,
        "You bring a repository in.\n\n- key: widget\nRun `maykr guide onboard` now."
    );
    assert!(!first.contains("maykr brief"), "{first}");
    // It is in the command, and the mux is handed it no second time.
    assert_eq!(run.first, None);
    // No token is written for it.
    assert!(!run.env.contains_key("MAYKR_TOKEN_FILE"), "{:?}", run.env);
}

/// One role may be run with something else in one Arena: there its own
/// setup counts, and everywhere else the one of the role.
#[test]
fn a_role_with_a_setup_of_its_own_in_an_arena_is_run_with_that_there() {
    let scratch = Scratch::new("launch-arena");
    let mux = FakeMux::new();
    let there = RoleSetup {
        prompt: "You are the role on triton.\n".to_owned(),
        ..role()
    };
    let role_name: RoleName = "sentinel".parse().expect("a role");
    let mut launching = Launching::new(mux.clone(), FakeHarness::new(), setup(&scratch)).role_on(
        triton(),
        role_name,
        there,
    );
    let first = |launching: &mut Launching<FakeMux, FakeHarness>, arena: &ArenaName| {
        let id = id();
        launching.start(arena, &id, &spec(&id)).expect("it starts");
        let run = mux.launched(arena, &id).expect("a session").run;
        run.command.last().expect("a first message").clone()
    };

    assert!(first(&mut launching, &triton()).contains("You are the role on triton."));
    assert!(!first(&mut launching, &ganymede()).contains("You are the role on triton."));
}

#[test]
fn an_opened_session_without_yolo_asks_the_person_who_opened_it() {
    let (first, file) = uac_started(&[], Some(choice("fake", false)));

    // What the role may not do is asked of the Slayer, not denied in
    // silence, and no check is off.
    assert_eq!(
        file,
        "may: read\nunlisted: ask\nguard: /opt/maykr/bin/guard\tsetup\nupdates = \"off\"\n"
    );
    assert!(first.ends_with(OPENED), "{first:?}");
}

/// A role file may say that a person sits at the window of its sessions,
/// whoever starts them.
#[test]
fn a_role_that_asks_does_so_in_a_session_the_daemon_starts_by_itself_too() {
    let scratch = Scratch::new("launch");
    let mut setup = setup(&scratch);
    setup.roles.values_mut().for_each(|role| role.asks = true);
    let mut launching = Launching::new(FakeMux::new(), FakeHarness::new(), setup);
    let id = id();

    launching.start(&triton(), &id, &spec(&id)).unwrap();

    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    let file = std::fs::read_to_string(dir.join(FakeHarness::FILE)).unwrap();
    assert!(file.contains("unlisted: ask\n"), "{file}");
}

// Which harness runs a session, where a daemon has more than one.

/// A launcher without a spare harness: `alpha` and `beta` are in ganymede,
/// and nowhere else. The UAC names `alpha`, may run on both, and each has a
/// configuration of its own.
struct Two {
    scratch: Scratch,
    mux: FakeMux,
    alpha: FakeHarness,
    beta: FakeHarness,
    /// The harness each place was asked for with.
    placed: std::rc::Rc<std::cell::RefCell<Vec<Allowed>>>,
    launching: Launching<FakeMux, FakeHarness>,
}

fn two() -> Two {
    let scratch = Scratch::new("launch-two");
    let mut setup = setup(&scratch);
    let gamma = NotAllowed {
        harness: "gamma".to_owned(),
        message: "gamma may not run in the arena ganymede: nobody put it there".to_owned(),
        fix: "put it there".to_owned(),
    };
    let uac = RoleSetup {
        harness: "alpha".to_owned(),
        profiles: BTreeMap::from([
            ("alpha".to_owned(), declares("updates", "off")),
            ("beta".to_owned(), declares("level", "high")),
        ]),
        harnesses: vec![Ok(entry("alpha")), Ok(entry("beta:north")), Err(gamma)],
        ..role()
    };
    setup.roles.insert("uac".parse().expect("a role"), uac);
    let mux = FakeMux::new();
    let (alpha, beta) = (FakeHarness::new(), FakeHarness::new());
    let placed = std::rc::Rc::default();
    let placing = Noting(std::rc::Rc::clone(&placed));
    let launching = Launching::by_name(mux.clone(), setup)
        .placing(Box::new(placing))
        .harness_on(ganymede(), "alpha", alpha.clone())
        .harness_on(ganymede(), "beta", beta.clone());
    Two {
        scratch,
        mux,
        alpha,
        beta,
        placed,
        launching,
    }
}

/// Gives every session the same place and notes the harness it is for.
struct Noting(std::rc::Rc<std::cell::RefCell<Vec<Allowed>>>);

impl maykr_daemon::launch::Placing for Noting {
    fn place(
        &mut self,
        _: &ArenaName,
        _: &SummonId,
        _: &LaunchSpec,
        _: &Path,
        harness: &Allowed,
    ) -> Result<maykr_daemon::launch::Place, String> {
        self.0.borrow_mut().push(harness.clone());
        Ok(maykr_daemon::launch::Place {
            work_dir: PathBuf::from("/work/maykr"),
            host: host(),
            guard: guard("noting"),
            env: BTreeMap::new(),
            daemon: None,
        })
    }
}

impl Two {
    /// Starts the UAC, on the model of a tier of its own harness.
    fn start(&mut self, arena: &ArenaName, opened: Option<Choice>) -> Result<Started, MuxError> {
        let id = uac_id();
        let mut spec = LaunchSpec::for_summon(&id, &"maykr-1".parse().expect("a bead id"));
        spec.run.opened = opened;
        spec.run.model = Some("large".to_owned());
        self.launching.start(arena, &id, &spec)
    }

    /// What the harness that planned the session wrote for it.
    fn file(&self) -> String {
        let sessions = self.scratch.path().join("state/projects/maykr/sessions");
        let dir = session_dir(&sessions, &uac_id());
        std::fs::read_to_string(dir.join(FakeHarness::FILE)).expect("a file")
    }

    /// How often `alpha` and `beta` were asked to trust a directory.
    fn trusted(&self) -> (usize, usize) {
        let times = |harness: &FakeHarness| harness.trusted(&host()).len();
        (times(&self.alpha), times(&self.beta))
    }

    fn command(&self) -> Vec<String> {
        let launched = self.mux.launched(&ganymede(), &uac_id());
        launched.expect("a session").run.command
    }
}

#[test]
fn the_harness_named_at_the_start_plans_it() {
    let mut two = two();

    let started = two.start(&ganymede(), Some(choice("beta", false)));

    assert_eq!(started, Ok(Started::New));
    // It plans, it trusts, and it is run with what is declared for it, not
    // with what is declared for the one in the role file.
    assert_eq!(two.trusted(), (0, 1));
    assert_eq!(
        two.file(),
        "may: read shell\nunlisted: ask\nguard: /opt/maykr/bin/guard\tnoting\nlevel = \"high\"\n"
    );
    // Whoever makes the place hears which one it is, provider and all.
    assert_eq!(*two.placed.borrow(), [entry("beta:north")]);
}

#[test]
fn without_a_name_the_role_file_decides() {
    let mut two = two();

    assert_eq!(two.start(&ganymede(), None), Ok(Started::New));

    assert_eq!(two.trusted(), (1, 0));
    assert_eq!(
        two.file(),
        "may: read shell\nunlisted: deny\nguard: /opt/maykr/bin/guard\tnoting\nupdates = \"off\"\n"
    );
    assert_eq!(*two.placed.borrow(), [entry("alpha")]);
}

#[test]
fn a_harness_the_arena_does_not_have_starts_nothing() {
    let reason = |arena: &ArenaName, harness: &str| {
        let mut two = two();
        let refused = two.start(arena, Some(choice(harness, true)));
        let Err(MuxError::Failed { reason, .. }) = refused else {
            panic!("{harness}: {refused:?}");
        };
        // Said before anything is made: no place, no file, no session.
        assert_eq!(*two.placed.borrow(), []);
        assert!(!two.scratch.path().join("state").exists(), "{harness}");
        assert_eq!(two.trusted(), (0, 0));
        assert_eq!(two.mux.started(), []);
        reason
    };

    // Whoever read the files knows why, and it is said in those words.
    let gamma = reason(&ganymede(), "gamma");
    assert!(
        gamma.contains("nobody put it there. Put it there."),
        "{gamma}"
    );
    // One nobody has an adapter for.
    let omega = reason(&ganymede(), "omega");
    assert!(omega.contains("omega"), "{omega}");
    assert!(omega.contains("no adapter"), "{omega}");
    // It may run, and this launcher has it in another Arena only.
    let elsewhere = reason(&triton(), "alpha");
    assert!(elsewhere.contains("alpha"), "{elsewhere}");
    assert!(elsewhere.contains("triton"), "{elsewhere}");
}

#[test]
fn a_harness_that_may_run_and_has_no_configuration_starts_nothing() {
    let scratch = Scratch::new("launch");
    let mut setup = setup(&scratch);
    for role in setup.roles.values_mut() {
        role.profiles.clear();
    }
    let mux = FakeMux::new();
    let mut launching = Launching::new(mux.clone(), FakeHarness::new(), setup);

    let refused = launching.start(&triton(), &id(), &spec(&id()));

    // It would run as if nothing were declared for it.
    let Err(MuxError::Failed { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("harness/fake.toml"), "{reason}");
    assert_eq!(mux.started(), []);
}

/// Whose model it is, the engine has settled by then: it knows which
/// harness starts, and what that one calls it.
#[test]
fn the_model_at_a_start_goes_to_whichever_harness_starts() {
    for opened in [
        None,
        Some(choice("alpha", true)),
        Some(choice("beta", true)),
    ] {
        let mut two = two();
        two.start(&ganymede(), opened.clone()).expect("it starts");
        assert_eq!(model(&two.command()), Some("large"), "{opened:?}");
    }
}

/// The model the fake harness was asked for, as its command line has it.
fn model(command: &[String]) -> Option<&str> {
    let named = command.windows(2).find(|pair| pair[0] == "--model")?;
    Some(&named[1])
}

// From the files of a Project to the command line, through the engine.

/// What a session is started with that the Slayer has opened on this
/// harness, or that the daemon starts by itself: its command line and what
/// the harness wrote for it. The role file says this about the model, and
/// both harnesses are set up, each with a table of its tiers.
fn started_from_files(says: &str, on: Option<&str>) -> (Vec<String>, String) {
    let scratch = Scratch::new("launch-files");
    let home = Home::from_env(|name| {
        let tree = match name {
            CONFIG_ENV => "config",
            STATE_ENV => "state",
            _ => return None,
        };
        Some(scratch.path().join(tree).display().to_string())
    });
    let home = home.expect("a home");
    let write = |path: PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(path, text).expect("a file");
    };
    let project: ProjectKey = "maykr".parse().expect("a project");
    let dir = home.project_config(&project);
    write(dir.join("limits.toml"), DEFAULT_LIMITS);
    let role = format!(
        "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"alpha\"\n{says}\n[open]\n"
    );
    write(dir.join("roles/uac.toml"), &role);
    for (harness, large) in [("alpha", "ample"), ("beta", "broad")] {
        let tiers = format!(
            "[managed]\nof = \"{harness}\"\n\n\
             [tiers]\nflagship = \"{large}\"\nbalanced = \"b\"\nbudget = \"c\"\n"
        );
        write(profiles::global_file(&home, harness), &tiers);
    }
    let arena = "[[arena]]\nname = \"ganymede\"\nmux = \"own\"\n";
    write(home.config().join(ARENAS), arena);
    let mut programs = String::new();
    for tool in ["store", "mux", "git", "maykr", "shim"] {
        programs.push_str(&format!("{tool} = \"/opt/bin/{tool}\"\n"));
    }
    programs.push_str("path = [\"/usr/bin\"]\n\n[harness]\n");
    programs.push_str("alpha = \"/opt/bin/alpha\"\nbeta = \"/opt/bin/beta\"\n");
    write(home.config().join(PROGRAMS), &programs);
    let known = ["alpha", "beta"].map(|name| Known {
        name: name.to_owned(),
        several: false,
        effort: None,
    });
    let files = files::load(&home, &project, &known).expect("the files of the project");

    let mut setup = setup(&scratch);
    setup.roles = files.setups;
    let (mux, store) = (FakeMux::new(), SharedBeadStore::new());
    let launching = Launching::by_name(mux.clone(), setup)
        .harness_on(ganymede(), "alpha", FakeHarness::new())
        .harness_on(ganymede(), "beta", FakeHarness::new());
    let evidence = (FakeGate::new(), FakeForge::new());
    let mut engine = Engine::new(
        Guarded::new(store.clone(), Steering::default()),
        launching,
        FakeLedger::new(),
        evidence,
        files.rules,
        files.config,
    )
    .expect("a valid configuration");
    let (uac, now): (SeatAddress, _) =
        ("uac@maykr".parse().unwrap(), Timestamp::from_unix_millis(1));
    let id = match on {
        Some(harness) => {
            let id = uac_id();
            let opened = Seated {
                id: id.clone(),
                session: "o-1".parse().unwrap(),
                arena: ganymede(),
                terminal: None,
                tracker: "maykr-1".parse().unwrap(),
                since: now,
                choice: None,
            };
            let choice = choice(harness, false);
            let done = engine.open_seat(&uac, opened, choice, Secret::new(TOKEN), now);
            assert_eq!(done, Ok(Opened::New));
            id
        }
        None => {
            let task = NewBead::new(BeadKind::Task, "One Assignment");
            let mut store = store;
            let task = store.create(&Actor::Slayer, task, now).unwrap();
            let mail = engine.post(&Actor::Slayer, &uac, Some(&task), "How far?", now);
            mail.expect("mail");
            engine.pump(now).expect("it pumps");
            mux.started()[0].1.clone()
        }
    };
    let command = mux
        .launched(&ganymede(), &id)
        .expect("a session")
        .run
        .command;
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    let file = std::fs::read_to_string(dir.join(FakeHarness::FILE)).expect("its file");
    (command, file)
}

#[test]
fn an_opened_session_runs_with_the_harness_that_was_chosen_and_its_profile() {
    let tier = "tier = \"flagship\"\n";
    for (on, own, large) in [
        ("alpha", "of = \"alpha\"", "ample"),
        ("beta", "of = \"beta\"", "broad"),
    ] {
        let (command, file) = started_from_files(tier, Some(on));

        assert!(file.contains(own), "{on}: {file}");
        assert_eq!(model(&command), Some(large), "{on}");
    }
}

/// The name of a model is a word of the harness its role file names.
#[test]
fn the_model_of_a_role_is_not_handed_to_another_harness() {
    let named = "model = \"special\"\n";
    for (on, wanted) in [
        (None, Some("special")),
        (Some("alpha"), Some("special")),
        (Some("beta"), None),
    ] {
        let (command, _) = started_from_files(named, on);

        assert_eq!(model(&command), wanted, "{on:?}: {command:?}");
    }
}

#[test]
fn a_session_whose_directory_the_harness_will_not_trust_is_not_started() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let harness = FakeHarness::new();
    harness.distrust(&host());
    let mut launching = Launching::new(mux.clone(), harness, setup(&scratch));
    let id = id();

    // It would sit at a question nobody answers.
    let refused = launching.start(&triton(), &id, &spec(&id));

    let Err(MuxError::Failed { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("/work/maykr"), "{reason}");
    assert!(reason.contains("not trusted"), "{reason}");
    assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
}

#[test]
fn a_second_start_under_the_same_summon_writes_the_files_anew_and_closes_them_again() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch);
    let id = id();
    launching.start(&triton(), &id, &spec(&id)).unwrap();
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    let file = dir.join(FakeHarness::FILE);
    // While it runs, a start does nothing: the files stay as they are.
    std::fs::write(&file, "changed").unwrap();
    assert_eq!(
        launching.start(&triton(), &id, &spec(&id)),
        Ok(Started::AlreadyExists)
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed");

    // It ends, and somebody opens the directory up.
    mux.end(&triton(), &id);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        launching.start(&triton(), &id, &spec(&id)),
        Ok(Started::New)
    );

    assert_eq!((mode_of(&dir), mode_of(&file)), (0o700, 0o600));
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("may: "));
    // A new start, a new conversation.
    let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
    assert_eq!(conversation, format!("fake-{:032x}\n", 2));
}

#[test]
fn a_role_nothing_says_how_to_run_is_not_started() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch);
    let id: SummonId = "7:r1-mail:uac@maykr".parse().unwrap();
    let spec = LaunchSpec::for_summon(&id, &"maykr-1".parse().unwrap());

    let refused = launching.start(&triton(), &id, &spec);

    let Err(MuxError::Failed { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("the role file of uac"), "{reason}");
    assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
    assert!(
        !scratch.path().join("state").exists(),
        "nothing was written"
    );
}

#[test]
fn a_harness_that_refuses_starts_nothing() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let mut harness = FakeHarness::new();
    harness.refuse("no such model");
    let mut launching = Launching::new(mux.clone(), harness, setup(&scratch));
    let id = id();

    let refused = launching.start(&triton(), &id, &spec(&id));

    let Err(MuxError::Failed { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("no such model"), "{reason}");
    assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
}

/// A harness that plans a file where none of its business is.
struct Stray(PathBuf);

impl HarnessConfig for Stray {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        FakeHarness::new().render(ask)
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        FakeHarness::new().drift(profile, host)
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        FakeHarness::new().apply(profile, host)
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        FakeHarness::new().trust(host, dir)
    }
}

impl Harness for Stray {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let mut plan = FakeHarness::new().plan(ask)?;
        plan.files.push(PlanFile {
            path: self.0.clone(),
            text: "hooks".to_owned(),
        });
        Ok(plan)
    }
}

#[test]
fn a_plan_with_a_file_outside_the_sessions_directory_is_refused_whole() {
    let scratch = Scratch::new("launch");
    let id = id();
    let sessions = scratch.path().join("state/projects/maykr/sessions");
    let inside = session_dir(&sessions, &id);
    for stray in [
        scratch.path().join("home/.config/agent/settings.json"),
        inside.join("../other/settings.json"),
        PathBuf::from("settings.json"),
    ] {
        let mux = FakeMux::new();
        let harness = Stray(stray.clone());
        let mut launching = Launching::new(mux.clone(), harness, setup(&scratch));

        let refused = launching.start(&triton(), &id, &spec(&id));

        let Err(MuxError::Failed { reason, .. }) = &refused else {
            panic!("{stray:?}: {refused:?}");
        };
        assert!(
            reason.contains("outside the session's directory"),
            "{reason}"
        );
        assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
        // Not one file of the plan was written.
        assert!(!inside.exists(), "{stray:?}");
        assert!(!scratch.path().join("home").exists());
    }
}

#[test]
fn what_is_sent_to_a_session_is_typed_into_it_through_the_mux() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch);
    let id = id();
    // Nothing runs: no text has reached anybody.
    let not_running = MuxError::NotRunning { id: id.clone() };
    assert_eq!(
        launching.send(&triton(), &id, "You have mail. Run: maykr inbox"),
        Err(not_running.clone())
    );
    launching.start(&triton(), &id, &spec(&id)).unwrap();

    launching
        .send(&triton(), &id, "You have mail. Run: maykr inbox")
        .unwrap();

    // No hook of a harness stands between the daemon and the session.
    assert_eq!(
        mux.sent(&triton(), &id),
        ["You have mail. Run: maykr inbox"]
    );
    // The rest goes straight through too.
    assert_eq!(launching.list(&triton()).unwrap().len(), 1);
    launching.stop(&triton(), &id).unwrap();
    assert_ne!(launching.state(&triton(), &id), SessionState::Running);
    assert_eq!(launching.send(&triton(), &id, "Another."), Err(not_running));
}

#[test]
fn the_system_gives_a_number_for_a_start_and_not_the_same_twice() {
    let (one, two) = (
        maykr_daemon::launch::random().unwrap(),
        maykr_daemon::launch::random().unwrap(),
    );
    assert_ne!(one, two);
}

#[test]
fn what_the_mux_tells_of_a_session_reaches_the_daemon_through_the_launcher() {
    let scratch = Scratch::new("launch-view");
    let (mut launching, mux) = launching(&scratch);
    let id = id();
    launching.start(&triton(), &id, &spec(&id)).unwrap();
    mux.report(&triton(), &id, maykr_core::ProgramStatus::Idle);

    // The view is the mux's own, not the "unknown" of a mux that tells nothing.
    let view = launching.view(&triton(), &id);
    assert_eq!(view, mux.view(&triton(), &id));
    assert_ne!(
        view,
        maykr_core::SessionView::unknown(SessionState::Running)
    );
    assert_eq!(launching.screen(&triton(), &id), mux.screen(&triton(), &id));
    assert!(launching.follow(&triton()).is_ok());
    assert_eq!(
        launching.report_command(maykr_core::ProgramStatus::Idle),
        mux.report_command(maykr_core::ProgramStatus::Idle)
    );

    // A typing that depends on the screen goes through as it is.
    let seen = view.seen.expect("the fake saw the screen");
    assert_eq!(
        launching.send_if_unchanged(&triton(), &id, "You have mail. Run: maykr inbox", &seen),
        Ok(maykr_core::Sent::Typed)
    );
    assert_eq!(
        mux.sent(&triton(), &id),
        ["You have mail. Run: maykr inbox"]
    );

    // An ended session is forgotten in the mux, not only in the launcher.
    mux.end(&triton(), &id);
    launching.forget(&triton(), &id).unwrap();
    assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
}

/// The mux of a Project as the daemon stacks it, around a fake. A wrapper
/// that hands nothing on would give the answer of the facade's default:
/// that nothing can be shown.
#[test]
fn a_switch_reaches_the_mux_through_every_wrapper() {
    let scratch = Scratch::new("launch");
    let (fake, id) = (FakeMux::new(), id());
    fake.shows(&triton(), &["laptop"]);
    let watched = Watched::new(fake.clone(), Contacts::default());
    let launching = Launching::new(watched, FakeHarness::new(), setup(&scratch));
    let seating = Seating::new(launching, None, None);
    let mut tokens = FakeTokens::new();
    let mut mux = Minting::new(seating, &mut tokens);
    mux.start(&triton(), &id, &spec(&id)).unwrap();

    let shown = mux.switch_to(&triton(), &id, Some("block-7"));

    let apps = vec!["laptop".to_owned()];
    assert_eq!(shown, Ok(Switched::Yes { apps }));
    let asked = (triton(), id, Some("block-7".to_owned()));
    assert_eq!(fake.switched(), [asked]);
}

// The token of a session: a file, as long as the session is there.

/// Where the launcher of a test keeps the token of the session.
fn token_file(scratch: &Scratch) -> PathBuf {
    let sessions = scratch.path().join("state/projects/maykr/sessions");
    session_dir(&sessions, &id()).join(TOKEN_FILE)
}

fn held(scratch: &Scratch) -> Option<String> {
    let text = std::fs::read_to_string(token_file(scratch)).ok()?;
    Some(text.trim().to_owned())
}

fn with_token(token: &str) -> LaunchSpec {
    let mut spec = spec(&id());
    spec.run.token = Some(Secret::new(token));
    spec
}

#[test]
fn the_token_of_a_session_goes_when_it_is_stopped() {
    let scratch = Scratch::new("launch-token");
    let (mut launching, _) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();
    assert_eq!(held(&scratch).as_deref(), Some(TOKEN));

    launching.stop(&triton(), &id()).unwrap();

    assert_eq!(held(&scratch), None);
}

#[test]
fn a_session_that_could_not_be_stopped_keeps_its_token() {
    let scratch = Scratch::new("launch-token");
    let (mut launching, mux) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();
    mux.make_unreachable(&triton());

    assert!(launching.stop(&triton(), &id()).is_err());

    // It runs on, and its report still has to reach the daemon.
    assert_eq!(held(&scratch).as_deref(), Some(TOKEN));
    let dir = token_file(&scratch).with_file_name(FakeHarness::FILE);
    assert!(dir.is_file(), "it needs what else is there, too");
    mux.make_reachable(&triton());
    launching.stop(&triton(), &id()).unwrap();
    assert_eq!(held(&scratch), None);
}

// The directory of a session: there as long as its mux has the session.

/// What the programs of a session left in its directory: a file below a
/// directory of its own, and links to what is not the session's.
fn used(dir: &Path, person: &Path) {
    std::fs::create_dir_all(person).unwrap();
    std::fs::write(person.join("notes"), "mine").unwrap();
    std::fs::create_dir_all(dir.join("cache/deep")).unwrap();
    std::fs::write(dir.join("cache/deep/file"), "of the session").unwrap();
    for (what, link) in [(person.join("notes"), "notes"), (person.to_owned(), "home")] {
        std::os::unix::fs::symlink(what, dir.join(link)).unwrap();
    }
}

#[test]
fn a_stopped_session_leaves_no_directory_behind() {
    let scratch = Scratch::new("launch-stop");
    let (mut launching, mux) = launching(&scratch);
    let sessions = scratch.path().join("state/projects/maykr/sessions");
    let other: SummonId = "43:r4-assign:sentinel@maykr/maykr-13".parse().unwrap();
    for id in [&id(), &other] {
        launching.start(&triton(), id, &spec(id)).unwrap();
    }
    let (dir, beside) = (
        session_dir(&sessions, &id()),
        session_dir(&sessions, &other),
    );
    let person = scratch.path().join("person");
    used(&dir, &person);

    launching.stop(&triton(), &id()).unwrap();

    assert!(!dir.exists());
    // What a link in it led to is there, and so is the session beside it.
    assert_eq!(
        std::fs::read_to_string(person.join("notes")).unwrap(),
        "mine"
    );
    assert!(beside.join(TOKEN_FILE).is_file());
    assert_eq!(mux.state(&triton(), &other), SessionState::Running);
    // A stop is safe to repeat, with nothing there.
    assert_eq!(launching.stop(&triton(), &id()), Ok(()));
    assert!(beside.is_dir());
}

/// Something else stands where the directory was: the link goes, and nothing
/// it leads to.
#[test]
fn a_link_in_the_place_of_the_directory_is_not_followed_by_a_stop() {
    let scratch = Scratch::new("launch-stop");
    let (mut launching, _mux) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id());
    let person = scratch.path().join("person");
    used(&dir, &person);
    std::fs::rename(&dir, scratch.path().join("moved")).unwrap();
    std::os::unix::fs::symlink(&person, &dir).unwrap();

    launching.stop(&triton(), &id()).unwrap();

    assert!(std::fs::symlink_metadata(&dir).is_err());
    let notes = std::fs::read_to_string(person.join("notes"));
    assert_eq!(notes.unwrap(), "mine");
}

#[test]
fn a_session_that_ended_by_itself_keeps_its_directory_until_it_is_forgotten() {
    let scratch = Scratch::new("launch-stop");
    let (mut launching, mux) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id());
    mux.end(&triton(), &id());

    // A stop leaves how it ended to be read, and so its files. Nobody calls
    // with its token any more.
    launching.stop(&triton(), &id()).unwrap();
    assert!(matches!(
        mux.state(&triton(), &id()),
        SessionState::Ended(_)
    ));
    assert!(dir.join(FakeHarness::FILE).is_file());
    assert_eq!(held(&scratch), None);

    launching.forget(&triton(), &id()).unwrap();
    assert!(!dir.exists());
}

/// A person closed its terminal. The mux has nothing under its id, and
/// whoever finds that out has it forgotten.
#[test]
fn a_session_that_is_gone_without_a_stop_leaves_no_directory_once_it_is_forgotten() {
    let scratch = Scratch::new("launch-stop");
    let (mut launching, mux) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id());
    mux.vanish(&triton(), &id());

    launching.forget(&triton(), &id()).unwrap();

    assert!(!dir.exists());
}

#[test]
fn the_token_of_a_session_goes_when_it_is_forgotten_and_not_while_it_runs() {
    let scratch = Scratch::new("launch-token");
    let (mut launching, mux) = launching(&scratch);
    launching.start(&triton(), &id(), &spec(&id())).unwrap();

    // A session that runs is not forgotten: it still calls the daemon.
    launching.forget(&triton(), &id()).unwrap();
    assert_eq!(mux.state(&triton(), &id()), SessionState::Running);
    assert_eq!(held(&scratch).as_deref(), Some(TOKEN));

    mux.end(&triton(), &id());
    launching.forget(&triton(), &id()).unwrap();
    assert_eq!(held(&scratch), None);
}

/// A mux that does not know that a session runs until it is to start it,
/// as one whose Arena could not be asked for a moment.
struct Forgetful(FakeMux);

impl Mux for Forgetful {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        self.0.start(arena, id, spec)
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<maykr_core::Session>, MuxError> {
        self.0.list(arena)
    }

    fn state(&self, _: &ArenaName, _: &SummonId) -> SessionState {
        SessionState::Unknown {
            reason: "no answer in time".to_owned(),
        }
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        self.0.send(arena, id, text)
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.0.stop(arena, id)
    }
}

#[test]
fn a_session_that_ran_after_all_keeps_the_token_it_was_started_with() {
    let scratch = Scratch::new("launch-token");
    let mux = Forgetful(FakeMux::new());
    let mut launching = Launching::new(mux, FakeHarness::new(), setup(&scratch));
    let first = launching.start(&triton(), &id(), &with_token("the-first"));
    assert_eq!(first, Ok(Started::New));

    // The minting mux kills the second token when nothing was started.
    let second = launching.start(&triton(), &id(), &with_token("the-second"));

    assert_eq!(second, Ok(Started::AlreadyExists));
    assert_eq!(held(&scratch).as_deref(), Some("the-first"));
    assert_eq!(mode_of(&token_file(&scratch)), 0o600);
}

#[test]
fn a_start_that_fails_leaves_no_token_behind() {
    let scratch = Scratch::new("launch-token");
    let harness = FakeHarness::new();
    harness.distrust(&host());
    let mut launching = Launching::new(FakeMux::new(), harness, setup(&scratch));

    assert!(launching.start(&triton(), &id(), &spec(&id())).is_err());

    assert_eq!(held(&scratch), None);
}

// A place per session: its seat's worktree in its Arena.

/// Gives every session a directory below the Arena's, and one variable.
struct PerSeat {
    asked: std::rc::Rc<std::cell::RefCell<Vec<(ArenaName, SummonId, PathBuf)>>>,
    refuse: bool,
    /// One more variable, beside `PATH`.
    more: Option<(&'static str, &'static str)>,
}

impl maykr_daemon::launch::Placing for PerSeat {
    fn place(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
        session_dir: &Path,
        _: &Allowed,
    ) -> Result<maykr_daemon::launch::Place, String> {
        let mut asked = self.asked.borrow_mut();
        asked.push((arena.clone(), id.clone(), session_dir.to_owned()));
        if self.refuse {
            return Err("the repository cannot be reached".to_owned());
        }
        Ok(maykr_daemon::launch::Place {
            work_dir: PathBuf::from(format!("/arenas/{arena}/{}", spec.bead)),
            host: Host {
                home: PathBuf::from(format!("/home/{arena}")),
            },
            guard: guard(arena.as_str()),
            env: [("PATH", "/shims:/usr/bin")]
                .into_iter()
                .chain(self.more)
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            // The Arena of the test's sentinel reaches the daemon over
            // the net; every other where the setup says.
            daemon: (*arena == triton() && self.more.is_none())
                .then(|| "tcp:100.64.0.5:7411".to_owned()),
        })
    }
}

#[test]
fn a_session_with_a_place_of_its_own_works_and_is_trusted_there_with_what_the_place_adds() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let harness = FakeHarness::new();
    let asked = std::rc::Rc::default();
    let placing = PerSeat {
        asked: std::rc::Rc::clone(&asked),
        refuse: false,
        more: None,
    };
    let mut launching =
        Launching::new(mux.clone(), harness.clone(), setup(&scratch)).placing(Box::new(placing));
    let id = id();

    launching.start(&triton(), &id, &spec(&id)).unwrap();

    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    assert_eq!(*asked.borrow(), [(triton(), id.clone(), dir)]);
    let run = mux.launched(&triton(), &id).expect("a session").run;
    assert_eq!(
        run.dir.as_deref(),
        Some(Path::new("/arenas/triton/maykr-12"))
    );
    // What the place adds lies beside what the harness planned.
    assert_eq!(run.env["PATH"], "/shims:/usr/bin");
    assert_eq!(run.env["FAKE_AGENT_SEAT"], "sentinel@maykr/maykr-12");
    assert_eq!(run.daemon.as_deref(), Some("tcp:100.64.0.5:7411"));
    // The harness of the Arena's user trusts that directory, and not the
    // one of the setup.
    let there = Host {
        home: PathBuf::from("/home/triton"),
    };
    let trusted = harness.trusted(&there);
    assert_eq!(trusted, [PathBuf::from("/arenas/triton/maykr-12")]);
    assert_eq!(harness.trusted(&host()), Vec::<PathBuf>::new());
    let token = std::fs::read_to_string(&run.env[env::TOKEN_FILE]).unwrap();
    assert_eq!(token.trim(), TOKEN);
}

/// The harness is asked with the guard of the place, and what that is
/// differs from one Arena to the next. It is in what the program reads.
#[test]
fn the_guard_of_the_place_reaches_the_harness() {
    let scratch = Scratch::new("launch");
    let sessions = scratch.path().join("state/projects/maykr/sessions");
    let written = |id: &SummonId| {
        std::fs::read_to_string(session_dir(&sessions, id).join(FakeHarness::FILE)).unwrap()
    };
    let placing = PerSeat {
        asked: std::rc::Rc::default(),
        refuse: false,
        more: None,
    };
    let mut launching = Launching::new(FakeMux::new(), FakeHarness::new(), setup(&scratch))
        .placing(Box::new(placing));
    let ganymede = "ganymede".parse().unwrap();
    for (arena, yolo) in [(triton(), false), (triton(), true), (ganymede, true)] {
        let id = id();
        let mut spec = spec(&id);
        spec.run.opened = Some(Choice {
            interactive: true,
            harness: "fake".to_owned(),
            yolo,
        });

        launching.start(&arena, &id, &spec).unwrap();

        let words = guard(arena.as_str()).command.join("\t");
        let file = written(&id);
        assert!(file.contains(&format!("guard: {words}\n")), "{file}");
        assert_eq!(file.matches("guard: ").count(), 1, "{file}");
        launching.stop(&arena, &id).unwrap();
    }
}

#[test]
fn a_session_that_cannot_be_given_its_place_is_not_started() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let placing = PerSeat {
        asked: std::rc::Rc::default(),
        refuse: true,
        more: None,
    };
    let mut launching =
        Launching::new(mux.clone(), FakeHarness::new(), setup(&scratch)).placing(Box::new(placing));
    let id = id();

    let refused = launching.start(&triton(), &id, &spec(&id));

    let Err(MuxError::Failed { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(
        reason.contains("the repository cannot be reached"),
        "{reason}"
    );
    assert_eq!(mux.state(&triton(), &id), SessionState::Absent);
    // Nothing of the session was written either.
    let dir = session_dir(&scratch.path().join("state/projects/maykr/sessions"), &id);
    assert!(!dir.exists());
}

#[test]
fn a_variable_the_place_and_the_plan_both_name_is_the_places() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let placing = PerSeat {
        asked: std::rc::Rc::default(),
        refuse: false,
        more: Some(("FAKE_AGENT_SEAT", "the place wins")),
    };
    let mut launching =
        Launching::new(mux.clone(), FakeHarness::new(), setup(&scratch)).placing(Box::new(placing));
    let id = id();
    launching.start(&triton(), &id, &spec(&id)).unwrap();
    let run = mux.launched(&triton(), &id).expect("a session").run;
    assert_eq!(run.env["FAKE_AGENT_SEAT"], "the place wins");
    // A place that names no way to the daemon leaves the setup's.
    assert_eq!(run.daemon.as_deref(), Some("unix:/run/maykr/daemon.sock"));
}
