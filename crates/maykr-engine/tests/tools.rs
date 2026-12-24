//! The rules of the tool manager, over the fakes. The first half of the
//! exit test of `PLAN.md` step 10b is here: a tool whose check fails is
//! not taken into use.

use std::cell::Cell;

use maykr_core::{
    ArenaName, BeadId, CheckReport, Installed, LaunchSpec, Mux, SummonId, Tool, ToolError,
    ToolName, ToolVersion, Wanted,
};
use maykr_engine::{
    Closed, HeldWork, ManagedTool, MuxSessions, NoSuchTool, Running, Sessions, ToolState, Tools,
    Upgrade,
};
use maykr_testkit::{FakeBackup, FakeMux, FakeTool, StepLog};

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn name(text: &str) -> ToolName {
    text.parse().expect("a tool name")
}

fn arena(text: &str) -> ArenaName {
    text.parse().expect("an arena name")
}

fn summon() -> SummonId {
    "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("an id")
}

/// The line in the log after which a test reads.
const SETUP_DONE: &str = "-- setup done --";

/// Nobody runs anywhere.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

/// A factory with one tool on ganymede, and the handles to script it.
struct World {
    tools: Tools,
    tool: FakeTool,
    backup: FakeBackup,
    log: StepLog,
}

/// The mux's tool: it holds no work, so no backup stands before it.
fn world() -> World {
    let log = StepLog::new();
    let tool = FakeTool::new().logging(&log);
    let tools = Tools::new().with(ManagedTool {
        name: name("mux"),
        arena: arena("ganymede"),
        tool: Box::new(tool.clone()),
        backup: None,
    });
    World {
        tools,
        tool,
        backup: FakeBackup::new().logging(&log),
        log,
    }
}

/// The work store's tool: a backup stands before every change of it.
fn work_store() -> World {
    let mut w = world();
    w.tools = Tools::new().with(ManagedTool {
        name: name("work-store"),
        arena: arena("ganymede"),
        tool: Box::new(w.tool.clone()),
        backup: Some(Box::new(w.backup.clone())),
    });
    w
}

impl World {
    /// Version `text` is in use, as after an earlier upgrade. What the
    /// test reads with `steps` starts after it.
    fn using(self, text: &str) -> Self {
        let mut tool = self.tool.clone();
        tool.offer(&version(text));
        tool.install(&Wanted::Version(version(text))).unwrap();
        tool.activate(&version(text)).unwrap();
        self.log.push(SETUP_DONE);
        self
    }

    /// The steps since the setup.
    fn steps(&self) -> Vec<String> {
        let all = self.log.steps();
        let after = all.iter().rposition(|step| step == SETUP_DONE);
        all[after.map_or(0, |at| at + 1)..].to_vec()
    }

    fn upgrade(&mut self, tool: &str, sessions: &dyn Sessions) -> Upgrade {
        let mut done = self.tools.upgrade(&name(tool), None, sessions).unwrap();
        assert_eq!(done.len(), 1);
        done.remove(0).outcome
    }
}

// The exit test, first half.

#[test]
fn a_version_whose_check_fails_is_not_taken_into_use() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    w.tool
        .fail(&version("1.2"), "start by id twice gave two sessions");

    let outcome = w.upgrade("mux", &Quiet);

    let Upgrade::CheckFailed {
        version: refused,
        failed,
        in_use,
    } = outcome
    else {
        panic!("the check fails: {outcome:?}");
    };
    assert_eq!(refused, version("1.2"));
    assert_eq!(in_use, Some(version("1.1")));
    assert_eq!(failed.len(), 1);
    assert_eq!(
        failed[0].failure.as_deref(),
        Some("start by id twice gave two sessions")
    );
    // What is in use is what was in use, and nobody tried to switch.
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
    assert_eq!(w.steps(), ["install 1.2", "check 1.2"]);
    // The refused version lies on disk beside the good one; it is not in use.
    assert_eq!(w.tool.on_disk(), [version("1.1"), version("1.2")]);
}

#[test]
fn a_version_whose_check_fails_is_refused_again_every_time() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    w.tool.fail(&version("1.2"), "it answers nothing");

    for _ in 0..3 {
        let outcome = w.upgrade("mux", &Quiet);
        assert!(
            matches!(outcome, Upgrade::CheckFailed { .. }),
            "{outcome:?}"
        );
        assert_eq!(w.tool.in_use(), Some(version("1.1")));
    }
}

#[test]
fn a_first_version_is_installed_checked_and_then_taken_into_use() {
    let mut w = world();
    w.tool.offer(&version("1.1"));

    let outcome = w.upgrade("mux", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: None,
            to: version("1.1"),
            backup: None,
        }
    );
    assert_eq!(w.log.steps(), ["install 1.1", "check 1.1", "activate 1.1"]);
}

#[test]
fn an_upgrade_keeps_the_version_before_on_disk_to_go_back_to() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));

    let outcome = w.upgrade("mux", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: Some(version("1.1")),
            to: version("1.2"),
            backup: None,
        }
    );
    assert_eq!(w.tool.on_disk(), [version("1.1"), version("1.2")]);

    let back = w.tools.rollback(&name("mux"), None, &Quiet).unwrap();
    assert_eq!(
        back[0].outcome,
        Upgrade::RolledBack {
            from: version("1.2"),
            to: version("1.1"),
            backup: None,
        }
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
    assert_eq!(w.tool.on_disk(), [version("1.1"), version("1.2")]);
}

#[test]
fn an_install_in_pieces_is_one_install_and_nothing_is_closed_while_it_goes_on() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));
    w.tool.in_pieces(2);
    let mut upgrading = w.tools.begin(&name("work-store"), None).unwrap();
    let mut pieces = Vec::new();

    loop {
        pieces.push(upgrading.next());
        let over = w.tools.go_on(&mut upgrading, &Quiet);
        if upgrading.next() == "install" {
            assert_eq!(w.tools.closed(&upgrading), Closed::Nothing);
            assert_eq!(w.steps(), Vec::<String>::new());
        }
        if over {
            break;
        }
    }

    assert_eq!(
        pieces[..5],
        ["begin", "install", "install", "install", "check"]
    );
    let installs = w.steps().iter().filter(|s| *s == "install 1.2").count();
    assert_eq!(installs, 1);
    assert_eq!(w.tool.in_use(), Some(version("1.2")));
}

#[test]
fn an_install_that_breaks_off_between_two_pieces_changes_nothing_and_is_over() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    w.tool.in_pieces(2);
    let mut upgrading = w.tools.begin(&name("mux"), None).unwrap();
    assert!(!w.tools.go_on(&mut upgrading, &Quiet));
    assert!(!w.tools.go_on(&mut upgrading, &Quiet));
    w.tool.make_unavailable();

    assert!(w.tools.go_on(&mut upgrading, &Quiet), "it is over");

    let outcome = upgrading.into_done().remove(0).outcome;
    assert!(
        matches!(
            outcome,
            Upgrade::Failed {
                step: "install",
                ..
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
    assert_eq!(w.steps(), Vec::<String>::new());
}

#[test]
fn a_tool_that_is_up_to_date_is_left_alone() {
    let mut w = world().using("1.1");

    let outcome = w.upgrade("mux", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::UpToDate {
            version: version("1.1")
        }
    );
    assert_eq!(w.steps(), Vec::<String>::new());
}

// No upgrade while a Session runs.

/// A mux with one running session on triton.
fn busy_mux() -> FakeMux {
    let mut mux = FakeMux::new();
    let bead: BeadId = "maykr-12".parse().unwrap();
    let spec = LaunchSpec::for_summon(&summon(), &bead);
    mux.start(&arena("triton"), &summon(), &spec).unwrap();
    mux
}

#[test]
fn nothing_is_upgraded_while_a_session_runs() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    let mux = busy_mux();
    let sessions = MuxSessions::new(&mux, [arena("ganymede"), arena("triton")]);

    let outcome = w.upgrade("mux", &sessions);

    assert_eq!(
        outcome,
        Upgrade::SessionsRunning {
            sessions: vec![Running {
                arena: arena("triton"),
                session: summon(),
            }],
        }
    );
    // Not even fetched: an installer may touch what a session uses.
    assert_eq!(w.steps(), Vec::<String>::new());
    assert_eq!(w.tool.in_use(), Some(version("1.1")));

    // The session ends: now it goes through.
    mux.end(&arena("triton"), &summon());
    let outcome = w.upgrade("mux", &sessions);
    assert!(matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
}

#[test]
fn an_arena_that_cannot_be_asked_stops_an_upgrade() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    let mux = FakeMux::new();
    mux.make_unreachable(&arena("triton"));
    let sessions = MuxSessions::new(&mux, [arena("ganymede"), arena("triton")]);

    let outcome = w.upgrade("mux", &sessions);

    // Unknown stops: a session may run there.
    assert!(
        matches!(&outcome, Upgrade::SessionsUnknown { reason } if reason.contains("triton")),
        "{outcome:?}"
    );
    assert_eq!(w.steps(), Vec::<String>::new());
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

/// Nobody runs when first asked; from the second question on a session
/// does.
struct StartsMeanwhile(Cell<u32>);

impl Sessions for StartsMeanwhile {
    fn running(&self) -> Result<Vec<Running>, String> {
        self.0.set(self.0.get() + 1);
        if self.0.get() == 1 {
            return Ok(Vec::new());
        }
        Ok(vec![Running {
            arena: arena("triton"),
            session: summon(),
        }])
    }
}

#[test]
fn a_session_that_started_while_the_version_was_fetched_stops_the_switch() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));

    let outcome = w.upgrade("mux", &StartsMeanwhile(Cell::new(0)));

    assert!(
        matches!(outcome, Upgrade::SessionsRunning { .. }),
        "{outcome:?}"
    );
    assert_eq!(w.steps(), ["install 1.2", "check 1.2"]);
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

#[test]
fn going_back_is_a_change_of_the_tool_too_and_waits_for_sessions() {
    let mut w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    w.upgrade("mux", &Quiet);
    let mux = busy_mux();
    let sessions = MuxSessions::new(&mux, [arena("triton")]);

    let back = w.tools.rollback(&name("mux"), None, &sessions).unwrap();

    assert!(
        matches!(back[0].outcome, Upgrade::SessionsRunning { .. }),
        "{back:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.2")));
}

// A backup before the tool that holds the work is changed.

#[test]
fn a_work_store_upgrade_is_preceded_by_a_backup_that_was_restored_once() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));

    let outcome = w.upgrade("work-store", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: Some(version("1.1")),
            to: version("1.2"),
            backup: Some("backup-1".to_owned()),
        }
    );
    assert_eq!(
        w.steps(),
        [
            "install 1.2",
            "check 1.2",
            "backup",
            "restore backup-1",
            "activate 1.2"
        ]
    );
    assert_eq!(w.backup.verified(), ["backup-1"]);
}

#[test]
fn without_a_backup_the_work_store_tool_is_not_changed() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));
    w.backup.fail_to_copy();

    let outcome = w.upgrade("work-store", &Quiet);

    assert!(
        matches!(&outcome, Upgrade::BackupFailed { reason } if reason.contains("could not be made")),
        "{outcome:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
    assert_eq!(w.steps(), ["install 1.2", "check 1.2"]);
}

#[test]
fn a_backup_that_does_not_restore_is_no_backup() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));
    w.backup.fail_to_restore();

    let outcome = w.upgrade("work-store", &Quiet);

    assert!(
        matches!(&outcome, Upgrade::BackupFailed { reason } if reason.contains("does not restore")),
        "{outcome:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
    assert_eq!(
        w.steps(),
        ["install 1.2", "check 1.2", "backup", "restore backup-1"]
    );
}

#[test]
fn the_first_version_of_the_work_store_tool_needs_no_backup() {
    // Nothing is in use, so no store was ever written with it.
    let mut w = work_store();
    w.tool.offer(&version("1.1"));

    let outcome = w.upgrade("work-store", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: None,
            to: version("1.1"),
            backup: None,
        }
    );
    assert_eq!(w.backup.taken(), 0);
}

#[test]
fn a_version_that_fails_its_check_costs_no_backup() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));
    w.tool
        .fail(&version("1.2"), "a restored store lacks a bead");

    let outcome = w.upgrade("work-store", &Quiet);

    assert!(
        matches!(outcome, Upgrade::CheckFailed { .. }),
        "{outcome:?}"
    );
    assert_eq!(w.backup.taken(), 0);
}

#[test]
fn going_back_with_the_work_store_tool_is_preceded_by_a_backup_too() {
    let mut w = work_store().using("1.1");
    w.tool.offer(&version("1.2"));
    w.upgrade("work-store", &Quiet);

    let back = w.tools.rollback(&name("work-store"), None, &Quiet).unwrap();

    assert_eq!(
        back[0].outcome,
        Upgrade::RolledBack {
            from: version("1.2"),
            to: version("1.1"),
            backup: Some("backup-2".to_owned()),
        }
    );
    let steps = w.steps();
    assert_eq!(
        steps[steps.len() - 3..],
        ["backup", "restore backup-2", "rollback to 1.1"]
    );

    // And without one it does not go back.
    w.backup.fail_to_copy();
    let again = w.tools.rollback(&name("work-store"), None, &Quiet).unwrap();
    assert!(
        matches!(again[0].outcome, Upgrade::BackupFailed { .. }),
        "{again:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

// A tool the daemon cannot install.

#[test]
fn where_the_daemon_cannot_install_it_says_what_a_person_must_do() {
    let mut w = world().using("1.1");
    w.tool
        .human_only("Install the app, version 1.2, from its maker's site.");
    // The daemon knows 1.2 is wanted, and it is not there.
    w.tool.offer(&version("1.2"));

    let outcome = w.upgrade("mux", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::NeedsHuman {
            human: "Install the app, version 1.2, from its maker's site.".to_owned(),
        }
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));

    // Which version is in use and whether it passes can still be told.
    let listed = w.tools.list();
    assert_eq!(listed[0].in_use, Some(version("1.1")));
    assert_eq!(listed[0].state, ToolState::Behind);
    let checked = w.tools.check(&name("mux"), None).unwrap();
    assert_eq!(checked[0].version, Some(version("1.1")));
    assert!(checked[0].passed());
}

#[test]
fn what_a_person_installed_is_checked_before_it_is_taken_into_use() {
    let mut w = world().using("1.1");
    w.tool.human_only("Install the app from its maker's site.");
    w.tool.put(&version("1.2"));
    w.tool.fail(&version("1.2"), "list shows a session twice");

    let outcome = w.upgrade("mux", &Quiet);
    assert!(
        matches!(outcome, Upgrade::CheckFailed { .. }),
        "{outcome:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));

    w.tool.put(&version("1.3"));
    let outcome = w.upgrade("mux", &Quiet);
    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: Some(version("1.1")),
            to: version("1.3"),
            backup: None,
        }
    );
}

// What else can come of an upgrade.

#[test]
fn the_newest_is_known_once_it_is_on_disk() {
    let mut w = world().using("1.1");
    w.tool.offer_newest(&version("1.1"));

    // It was the one in use all along.
    let outcome = w.upgrade("mux", &Quiet);
    assert_eq!(
        outcome,
        Upgrade::UpToDate {
            version: version("1.1")
        }
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));

    w.tool.offer_newest(&version("1.2"));
    let outcome = w.upgrade("mux", &Quiet);
    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: Some(version("1.1")),
            to: version("1.2"),
            backup: None,
        }
    );
}

#[test]
fn a_version_that_cannot_be_fetched_changes_nothing() {
    let w = world().using("1.1");
    w.tool.offer(&version("1.2"));
    // Offered, and then not to be had.
    let mut tools = Tools::new().with(ManagedTool {
        name: name("mux"),
        arena: arena("ganymede"),
        tool: Box::new(Vanishing(w.tool.clone())),
        backup: None,
    });

    let done = tools.upgrade(&name("mux"), None, &Quiet).unwrap();

    assert!(
        matches!(&done[0].outcome, Upgrade::Failed { step, .. } if *step == "install"),
        "{done:?}"
    );
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

/// A tool whose every install fails.
struct Vanishing(FakeTool);

impl Tool for Vanishing {
    fn installed(&self) -> Result<Option<ToolVersion>, maykr_core::ToolError> {
        self.0.installed()
    }
    fn available(&self) -> Result<Wanted, maykr_core::ToolError> {
        self.0.available()
    }
    fn install(&mut self, _: &Wanted) -> Result<maykr_core::Installed, maykr_core::ToolError> {
        Err(maykr_core::ToolError::Failed {
            reason: "the checksum of the download is not the one published".to_owned(),
        })
    }
    fn check(&self, version: &ToolVersion) -> Result<CheckReport, maykr_core::ToolError> {
        self.0.check(version)
    }
    fn activate(&mut self, version: &ToolVersion) -> Result<(), maykr_core::ToolError> {
        self.0.activate(version)
    }
    fn rollback(&mut self) -> Result<ToolVersion, maykr_core::ToolError> {
        self.0.rollback()
    }
}

#[test]
fn a_tool_that_cannot_be_asked_is_unknown_and_nothing_is_done() {
    let mut w = world().using("1.1");
    w.tool.make_unavailable();

    let listed = w.tools.list();
    assert_eq!(listed[0].state, ToolState::Unknown);
    assert!(listed[0].problem.is_some());
    let checked = w.tools.check(&name("mux"), None).unwrap();
    assert!(!checked[0].passed());
    assert!(checked[0].problem.is_some());
    let outcome = w.upgrade("mux", &Quiet);
    assert!(matches!(outcome, Upgrade::Failed { .. }), "{outcome:?}");
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

// The questions.

#[test]
fn the_list_says_for_every_tool_what_is_in_use_and_what_could_be() {
    let log = StepLog::new();
    let fresh = FakeTool::new().logging(&log);
    fresh.offer(&version("2.1"));
    let current = world().using("1.4").tool;
    let behind = world().using("1.0").tool;
    behind.offer(&version("1.1"));
    let entry = |tool: &str, at: &str, fake: &FakeTool| ManagedTool {
        name: name(tool),
        arena: arena(at),
        tool: Box::new(fake.clone()),
        backup: None,
    };
    let tools = Tools::new()
        .with(entry("work-store", "ganymede", &current))
        .with(entry("mux", "triton", &behind))
        .with(entry("harness", "triton", &fresh));

    let listed = tools.list();

    let rows: Vec<(String, String, Option<String>, ToolState)> = listed
        .iter()
        .map(|row| {
            (
                row.name.to_string(),
                row.arena.to_string(),
                row.in_use.as_ref().map(ToString::to_string),
                row.state,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "work-store".to_owned(),
                "ganymede".to_owned(),
                Some("1.4".to_owned()),
                ToolState::UpToDate
            ),
            (
                "mux".to_owned(),
                "triton".to_owned(),
                Some("1.0".to_owned()),
                ToolState::Behind
            ),
            (
                "harness".to_owned(),
                "triton".to_owned(),
                None,
                ToolState::NotInUse
            ),
        ]
    );
    assert_eq!(listed[1].available, Some(Wanted::Version(version("1.1"))));
    // A list asks; it installs and checks nothing.
    assert_eq!(log.steps(), Vec::<String>::new());
}

#[test]
fn a_check_runs_on_the_version_in_use_and_says_when_there_is_none() {
    let w = world().using("1.1");
    let checked = w.tools.check(&name("mux"), None).unwrap();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].version, Some(version("1.1")));
    assert!(checked[0].passed());
    assert_eq!(checked[0].report.as_ref().map(|r| r.cases.len()), Some(2));

    let w = world();
    let checked = w.tools.check(&name("mux"), None).unwrap();
    assert_eq!(checked[0].version, None);
    assert!(!checked[0].passed());
    assert!(checked[0].problem.is_some());
}

#[test]
fn a_tool_nobody_manages_is_no_such_tool() {
    let mut w = world();

    let unknown = NoSuchTool {
        name: name("harness"),
        arena: None,
    };
    assert_eq!(w.tools.check(&name("harness"), None), Err(unknown.clone()));
    assert_eq!(
        w.tools.upgrade(&name("harness"), None, &Quiet),
        Err(unknown)
    );
    // Nor one that is managed, on an Arena where it is not.
    let elsewhere = w
        .tools
        .upgrade(&name("mux"), Some(&arena("triton")), &Quiet);
    assert_eq!(
        elsewhere,
        Err(NoSuchTool {
            name: name("mux"),
            arena: Some(arena("triton")),
        })
    );
}

#[test]
fn a_tool_on_several_arenas_is_upgraded_on_each_or_on_the_one_named() {
    let (one, two) = (FakeTool::new(), FakeTool::new());
    for tool in [&one, &two] {
        tool.offer(&version("2.1"));
    }
    let entry = |at: &str, fake: &FakeTool| ManagedTool {
        name: name("harness"),
        arena: arena(at),
        tool: Box::new(fake.clone()),
        backup: None,
    };
    let mut tools = Tools::new()
        .with(entry("ganymede", &one))
        .with(entry("triton", &two));

    let only = tools
        .upgrade(&name("harness"), Some(&arena("triton")), &Quiet)
        .unwrap();
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].arena, arena("triton"));
    assert_eq!(one.in_use(), None);
    assert_eq!(two.in_use(), Some(version("2.1")));

    let both = tools.upgrade(&name("harness"), None, &Quiet).unwrap();
    assert_eq!(both.len(), 2);
    assert!(matches!(both[0].outcome, Upgrade::Upgraded { .. }));
    assert!(matches!(both[1].outcome, Upgrade::UpToDate { .. }));
}

#[test]
fn a_tool_that_was_changed_past_the_daemon_is_not_trusted_and_is_checked_anew() {
    let mut w = world().using("1.1");
    // The app updated itself: what is there is 1.2, and nobody checked it.
    w.tool.drift("1.2");
    w.tool.put(&version("1.2"));

    let listed = w.tools.list();
    assert_eq!(listed[0].state, ToolState::Unknown);
    assert!(
        listed[0]
            .problem
            .as_deref()
            .is_some_and(|p| p.contains("1.2")),
        "{listed:?}"
    );
    let checked = w.tools.check(&name("mux"), None).unwrap();
    assert!(!checked[0].passed());

    let outcome = w.upgrade("mux", &Quiet);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: None,
            to: version("1.2"),
            backup: None,
        }
    );
    assert_eq!(w.steps(), ["check 1.2", "activate 1.2"]);
}

// The work is opened with every version before it is taken into use.

/// The work of the store's tool: says what it is asked, and fails where
/// the test wants it to.
#[derive(Clone)]
struct Work {
    log: StepLog,
    any: bool,
    fail: Option<&'static str>,
}

impl HeldWork for Work {
    fn any(&self) -> Result<bool, String> {
        Ok(self.any)
    }

    fn prepare(&mut self, version: Option<&ToolVersion>) -> Result<(), String> {
        let with = version.map_or_else(|| "the one before".to_owned(), ToString::to_string);
        self.log.push(format!("open the work with {with}"));
        if self.fail == Some("prepare") {
            return Err("project maykr: other beads".to_owned());
        }
        Ok(())
    }

    fn settle(&mut self) {
        self.log.push("go on with it");
    }

    fn undo(&mut self) -> Result<(), String> {
        self.log.push("put the work back");
        if self.fail == Some("undo") {
            return Err("the disk is full".to_owned());
        }
        Ok(())
    }
}

/// A tool that cannot be taken into use.
struct Stuck(FakeTool);

impl Tool for Stuck {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.0.installed()
    }
    fn available(&self) -> Result<Wanted, ToolError> {
        self.0.available()
    }
    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        self.0.install(wanted)
    }
    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.0.check(version)
    }
    fn activate(&mut self, _: &ToolVersion) -> Result<(), ToolError> {
        Err(ToolError::Failed {
            reason: "the pointer cannot be moved".to_owned(),
        })
    }
    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        self.activate(&version("1.1")).map(|()| version("1.1"))
    }
}

impl World {
    fn holding(mut self, any: bool, fail: Option<&'static str>) -> Self {
        let work = Work {
            log: self.log.clone(),
            any,
            fail,
        };
        self.tools = self.tools.holding(name("work-store"), Box::new(work));
        self
    }
}

#[test]
fn the_work_is_backed_up_then_opened_with_the_new_version_and_only_then_is_that_in_use() {
    let mut w = work_store().using("1.1").holding(true, None);
    w.tool.offer(&version("1.2"));
    let outcome = w.upgrade("work-store", &Quiet);
    assert!(matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
    let steps = w.steps();
    assert_eq!(steps[..2], ["install 1.2", "check 1.2"]);
    let backed = &steps[2..steps.len() - 3];
    assert!(
        !backed.is_empty() && backed.iter().all(|step| step.contains("backup")),
        "{steps:?}"
    );
    assert_eq!(
        steps[steps.len() - 3..],
        ["open the work with 1.2", "activate 1.2", "go on with it"]
    );
    // Going back is the same way.
    w.log.push(SETUP_DONE);
    let back = w.tools.rollback(&name("work-store"), None, &Quiet).unwrap();
    assert!(back[0].outcome.good(), "{back:?}");
    let steps = w.steps();
    let at = steps
        .iter()
        .position(|step| step == "open the work with the one before")
        .expect("the work is opened");
    assert!(steps[..at].iter().any(|step| step.contains("backup")));
    assert_eq!(steps.last().map(String::as_str), Some("go on with it"));
}

#[test]
fn work_the_new_version_does_not_open_keeps_the_old_version_in_use() {
    let mut w = work_store().using("1.1").holding(true, Some("prepare"));
    w.tool.offer(&version("1.2"));
    let outcome = w.upgrade("work-store", &Quiet);
    let Upgrade::Failed { step, reason } = &outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        (*step, reason.as_str()),
        ("reopen", "project maykr: other beads")
    );
    assert!(!w.steps().iter().any(|step| step.starts_with("activate")));
    assert_eq!(w.tool.in_use(), Some(version("1.1")));
}

#[test]
fn a_version_that_cannot_be_taken_into_use_gives_the_work_back_as_it_was() {
    for (fail, also) in [(None, false), (Some("undo"), true)] {
        let mut w = work_store().using("1.1");
        w.tools = Tools::new().with(ManagedTool {
            name: name("work-store"),
            arena: arena("ganymede"),
            tool: Box::new(Stuck(w.tool.clone())),
            backup: Some(Box::new(w.backup.clone())),
        });
        let mut w = w.holding(true, fail);
        w.tool.offer(&version("1.2"));
        let outcome = w.upgrade("work-store", &Quiet);
        let Upgrade::Failed { step, reason } = &outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(*step, "activate");
        assert!(reason.contains("the pointer cannot be moved"), "{reason}");
        assert_eq!(reason.contains("the disk is full"), also, "{reason}");
        assert_eq!(
            w.steps().last().map(String::as_str),
            Some("put the work back")
        );
    }
}

#[test]
fn work_that_was_made_before_the_tool_was_managed_is_backed_up_before_the_first_version() {
    let mut w = work_store().holding(true, None);
    w.tool.offer(&version("1.1"));
    let outcome = w.upgrade("work-store", &Quiet);
    assert!(
        matches!(
            &outcome,
            Upgrade::Upgraded {
                from: None,
                backup: Some(_),
                ..
            }
        ),
        "{outcome:?}"
    );
    // Without any there is nothing to back up.
    let mut w = work_store().holding(false, None);
    w.tool.offer(&version("1.1"));
    let outcome = w.upgrade("work-store", &Quiet);
    assert!(
        matches!(&outcome, Upgrade::Upgraded { backup: None, .. }),
        "{outcome:?}"
    );
}
