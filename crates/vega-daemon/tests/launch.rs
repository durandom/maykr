//! A launch made complete: the harness's plan becomes files in the
//! session's own directory and a launch spec the mux can carry out.

mod scratch;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use scratch::Scratch;
use vega_core::harness::{Ask, Delivery, May, Mode, Plan, PlanFile};
use vega_core::{
    ArenaName, Harness, HarnessError, LaunchSpec, Mux, MuxError, RoleName, Secret, SessionState,
    Started, SummonId, env,
};
use vega_daemon::launch::{CONVERSATION, HOUSE, OPENING, session_dir};
use vega_daemon::{Launching, RoleSetup, Setup};
use vega_testkit::{FakeHarness, FakeMux};

const TOKEN: &str = "launch-token-not-a-secret";

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn id() -> SummonId {
    "42:r4-assign:sentinel@vega/vega-12"
        .parse()
        .expect("a summon id")
}

/// The launch spec as the engine and the minting mux hand it on: who the
/// session is, and its token.
fn spec(id: &SummonId) -> LaunchSpec {
    let mut spec = LaunchSpec::for_summon(id, &"vega-12".parse().expect("a bead id"));
    spec.run.token = Some(Secret::new(TOKEN));
    spec
}

fn role(mode: Mode) -> RoleSetup {
    RoleSetup {
        prompt: "You are the test's sentinel.\n".to_owned(),
        harness: "fake".to_owned(),
        model: Some("large".to_owned()),
        mode,
        may: vec![May::Read, May::Shell],
        needs: Vec::new(),
    }
}

fn setup(scratch: &Scratch, mode: Mode) -> Setup {
    let sentinel: RoleName = "sentinel".parse().expect("a role name");
    let mut next = 0u128;
    Setup {
        roles: BTreeMap::from([(sentinel, role(mode))]),
        sessions: scratch.path().join("state/projects/vega/sessions"),
        work_dir: PathBuf::from("/work/vega"),
        daemon: "unix:/run/vega2/daemon.sock".to_owned(),
        salt: Box::new(move || {
            next += 1;
            next
        }),
    }
}

fn launching(scratch: &Scratch, mode: Mode) -> (Launching<FakeMux, FakeHarness>, FakeMux) {
    let mux = FakeMux::new();
    let launching = Launching::new(mux.clone(), FakeHarness::new(), setup(scratch, mode));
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
    let (mut launching, mux) = launching(&scratch, Mode::Cli);
    let id = id();

    assert_eq!(
        launching.start(&triton(), &id, &spec(&id)),
        Ok(Started::New)
    );

    let launched = mux.launched(&triton(), &id).expect("a session");
    let run = &launched.run;
    assert_eq!(run.command[0], "fake-agent");
    assert_eq!(run.command[1..3], ["--mode", "cli"]);
    assert_eq!(run.command.last().map(String::as_str), Some(OPENING));
    assert!(
        run.command
            .windows(2)
            .any(|pair| pair == ["--model", "large"])
    );
    assert_eq!(run.dir.as_deref(), Some(Path::new("/work/vega")));
    assert_eq!(run.daemon.as_deref(), Some("unix:/run/vega2/daemon.sock"));
    assert_eq!(run.env["FAKE_AGENT_SEAT"], "sentinel@vega/vega-12");
    // The token goes through as it came, and into the environment.
    assert_eq!(run.token.as_ref().map(Secret::expose), Some(TOKEN));
    let environment = launched.environment();
    assert_eq!(environment[env::TOKEN], TOKEN);
    assert_eq!(environment[env::DAEMON], "unix:/run/vega2/daemon.sock");
    assert_eq!(environment[env::BRIEF], id.to_string());
}

#[test]
fn the_files_of_the_plan_lie_in_the_sessions_own_directory_for_its_owner_alone() {
    let scratch = Scratch::new("launch");
    let (mut launching, _) = launching(&scratch, Mode::Cli);
    let id = id();

    launching.start(&triton(), &id, &spec(&id)).unwrap();

    let sessions = scratch.path().join("state/projects/vega/sessions");
    let dir = session_dir(&sessions, &id);
    assert_eq!(
        dir.file_name().and_then(|name| name.to_str()),
        Some("42_r4-assign_sentinel_vega_vega-12")
    );
    assert_eq!(mode_of(&dir), 0o700);
    let file = dir.join(FakeHarness::FILE);
    assert_eq!(mode_of(&file), 0o600);
    let text = std::fs::read_to_string(&file).unwrap();
    // What every session is told, then what its role file says.
    assert!(text.contains(HOUSE), "{text}");
    assert!(
        text.ends_with("You are the test's sentinel.\n\n"),
        "{text:?}"
    );
    assert!(text.starts_with("may: read shell\n"), "{text}");
    // The name of the conversation is kept for a session that resumes it.
    let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
    assert_eq!(conversation, format!("fake-{:032x}\n", 1));
    assert_eq!(mode_of(&dir.join(CONVERSATION)), 0o600);
    // The token is in none of them.
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        assert!(!text.contains(TOKEN), "{:?}", entry.path());
    }
}

#[test]
fn every_session_is_told_that_the_chat_is_not_a_channel_and_that_a_person_may_type() {
    for must in [
        "never through this chat",
        "vega report",
        "vega post",
        "vega ask",
    ] {
        assert!(HOUSE.contains(must), "{must}");
    }
    assert!(HOUSE.contains("If a person types to you here"));
    assert!(HOUSE.lines().all(|line| line.len() <= 100));
    assert!(OPENING.contains("`vega brief`"));
}

#[test]
fn a_second_start_under_the_same_summon_writes_the_files_anew_and_closes_them_again() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch, Mode::Cli);
    let id = id();
    launching.start(&triton(), &id, &spec(&id)).unwrap();
    let dir = session_dir(&scratch.path().join("state/projects/vega/sessions"), &id);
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
    assert!(std::fs::read_to_string(&file).unwrap().contains(HOUSE));
    // A new start, a new conversation.
    let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
    assert_eq!(conversation, format!("fake-{:032x}\n", 2));
}

#[test]
fn a_role_nothing_says_how_to_run_is_not_started() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch, Mode::Cli);
    let id: SummonId = "7:r1-mail:uac@vega".parse().unwrap();
    let spec = LaunchSpec::for_summon(&id, &"vega-1".parse().unwrap());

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
    let mut launching = Launching::new(mux.clone(), harness, setup(&scratch, Mode::Cli));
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

impl Harness for Stray {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let mut plan = FakeHarness::new().plan(ask)?;
        plan.files.push(PlanFile {
            path: self.0.clone(),
            text: "hooks".to_owned(),
        });
        Ok(plan)
    }

    fn delivery(&self, _mode: Mode) -> Delivery {
        Delivery::Typed
    }
}

#[test]
fn a_plan_with_a_file_outside_the_sessions_directory_is_refused_whole() {
    let scratch = Scratch::new("launch");
    let id = id();
    let sessions = scratch.path().join("state/projects/vega/sessions");
    let inside = session_dir(&sessions, &id);
    for stray in [
        scratch.path().join("home/.config/agent/settings.json"),
        inside.join("../other/settings.json"),
        PathBuf::from("settings.json"),
    ] {
        let mux = FakeMux::new();
        let harness = Stray(stray.clone());
        let mut launching = Launching::new(mux.clone(), harness, setup(&scratch, Mode::Cli));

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
fn a_session_that_asks_at_its_turn_boundary_is_sent_nothing() {
    let scratch = Scratch::new("launch");
    let (mut launching, mux) = launching(&scratch, Mode::Cli);
    let id = id();
    // Nothing runs: no text has reached anybody.
    let not_running = MuxError::NotRunning { id: id.clone() };
    assert_eq!(
        launching.send(&triton(), &id, "A summon waits."),
        Err(not_running.clone())
    );
    launching.start(&triton(), &id, &spec(&id)).unwrap();

    assert_eq!(launching.send(&triton(), &id, "A summon waits."), Ok(()));

    assert_eq!(mux.sent(&triton(), &id), Vec::<String>::new());
    mux.end(&triton(), &id);
    assert_eq!(launching.send(&triton(), &id, "Another."), Err(not_running));
}

#[test]
fn a_session_of_a_harness_that_is_typed_to_gets_the_text() {
    let scratch = Scratch::new("launch");
    let mux = FakeMux::new();
    let harness = Stray(session_dir(&setup(&scratch, Mode::Cli).sessions, &id()).join("x"));
    let mut launching = Launching::new(mux.clone(), harness, setup(&scratch, Mode::Cli));
    let id = id();
    launching.start(&triton(), &id, &spec(&id)).unwrap();

    launching.send(&triton(), &id, "A summon waits.").unwrap();

    assert_eq!(mux.sent(&triton(), &id), ["A summon waits."]);
    // The rest goes straight through.
    assert_eq!(launching.list(&triton()).unwrap().len(), 1);
    launching.stop(&triton(), &id).unwrap();
    assert_ne!(launching.state(&triton(), &id), SessionState::Running);
}

#[test]
fn the_system_gives_a_number_for_a_start_and_not_the_same_twice() {
    let (one, two) = (
        vega_daemon::launch::random().unwrap(),
        vega_daemon::launch::random().unwrap(),
    );
    assert_ne!(one, two);
}
