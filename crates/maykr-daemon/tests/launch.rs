//! A launch made complete: the harness's plan becomes files in the
//! session's own directory and a launch spec the mux can carry out, and
//! the harness trusts the directory the session works in.

mod scratch;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_api::{Minting, Seating};
use maykr_core::harness::{Ask, May, Plan, PlanFile};
use maykr_core::harness_config::{
    Applied, ConfigError, Drift, Host, Profile, Rendered, Setting, Trusted, Value,
};
use maykr_core::{
    ArenaName, Harness, HarnessConfig, HarnessError, LaunchSpec, Mux, MuxError, RoleName, Secret,
    SessionState, Started, SummonId, Switched, env,
};
use maykr_daemon::files::Yolo;
use maykr_daemon::launch::{
    CONVERSATION, HOUSE, OPENED, OPENING, TOKEN as TOKEN_FILE, session_dir,
};
use maykr_daemon::{Contacts, Launching, RoleSetup, Setup, Watched};
use maykr_testkit::{FakeHarness, FakeMux, FakeTokens};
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

fn role() -> RoleSetup {
    let mut profile = Profile::default();
    let managed = Setting::Managed(Value::String("off".to_owned()));
    profile
        .declare("updates".parse().expect("a key"), managed)
        .expect("one key");
    RoleSetup {
        prompt: "You are the test's sentinel.\n".to_owned(),
        harness: "fake".to_owned(),
        may: vec![May::Read, May::Shell],
        asks: false,
        yolo: Yolo::Never,
        needs: Vec::new(),
        profile,
    }
}

fn host() -> Host {
    Host {
        home: PathBuf::from("/home/agent"),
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
    assert_eq!(text, "may: read shell\nunlisted: deny\nupdates = \"off\"\n");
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
}

// A session the Slayer opened: the seat of the role that coordinates.

fn ganymede() -> ArenaName {
    "ganymede".parse().expect("an arena name")
}

fn uac_id() -> SummonId {
    "7:opened:uac@maykr".parse().expect("a summon id")
}

/// A launcher whose UAC has this line for yolo in its role file, and the
/// session it starts for the seat: the first message, and the file of the
/// fake harness.
fn uac_started(yolo: Yolo, opened: bool) -> (String, String) {
    let scratch = Scratch::new("launch-opened");
    let mut setup = setup(&scratch);
    let uac = RoleSetup {
        prompt: "You are the test's UAC.\n".to_owned(),
        may: vec![May::Read],
        yolo,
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
    // Whatever its role file says of yolo: nobody sits at the window.
    for yolo in [Yolo::Never, Yolo::Opened] {
        let (first, file) = uac_started(yolo, false);

        assert_eq!(file, "may: read\nunlisted: deny\nupdates = \"off\"\n");
        assert!(
            first.ends_with(&format!("You are the test's UAC.\n\n{OPENING}")),
            "{first:?}"
        );
    }
}

#[test]
fn an_opened_session_is_told_who_sits_there_and_what_a_report_does_not_end() {
    let (first, file) = uac_started(Yolo::Opened, true);

    // What every session is told, what the role file says, and then what
    // differs here.
    assert!(first.starts_with(HOUSE), "{first}");
    assert!(
        first.ends_with(&format!("You are the test's UAC.\n\n{OPENED}")),
        "{first:?}"
    );
    for must in [
        "The Slayer opened this Session and talks to you here",
        "It ends neither this Session nor your seat",
        "you write no code",
        "stay out of the Slayer's checkouts",
        "Nothing lands but through `maykr land`",
        "Push nothing to a main line",
        "never as somebody else",
        "They do not widen what you may do",
        "Run `maykr brief` now, alone on its line",
        "`maykr briefing`",
        "then wait",
    ] {
        assert!(OPENED.contains(must), "it does not say {must:?}");
    }
    assert!(OPENED.lines().all(|line| line.len() <= 100));
    // Its role file says yolo, and somebody sits at the window.
    assert_eq!(
        file,
        "may: read\nunlisted: ask\nchecks: off\nupdates = \"off\"\n"
    );
}

#[test]
fn an_opened_session_without_yolo_asks_the_person_who_opened_it() {
    let (first, file) = uac_started(Yolo::Never, true);

    // What the role may not do is asked of the Slayer, not denied in
    // silence, and no check is off.
    assert_eq!(file, "may: read\nunlisted: ask\nupdates = \"off\"\n");
    assert!(first.ends_with(OPENED), "{first:?}");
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
    mux.make_reachable(&triton());
    launching.stop(&triton(), &id()).unwrap();
    assert_eq!(held(&scratch), None);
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
