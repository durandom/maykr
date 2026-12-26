//! The tools the adapters drive, through the API: everybody who is known
//! may see them, only the Slayer checks or changes one, and a running
//! session of any Project stands against a change.

use std::cell::Cell;
use std::rc::Rc;

use maykr_api::{
    Api, Credentials, ErrorCode, Reply, Request, Settings, TerminalClaim, Tokens, Verb,
};
use maykr_core::{
    ArenaName, Backlog, BeadId, BeadKind, BeadStore, Mux, OldBead, Tool, ToolName, ToolVersion,
    Wanted,
};
use maykr_engine::{HeldWork, ManagedTool, Tools};
use maykr_testkit::{FakeBackup, FakeTool};

use super::{TestApi, World, ganymede, parsed, triton, world};

fn version(text: &str) -> ToolVersion {
    parsed(text)
}

fn name(text: &str) -> ToolName {
    parsed(text)
}

/// A tool with 1.1.0 in use and 1.2.0 to be had.
fn behind() -> FakeTool {
    let mut tool = FakeTool::new();
    let old = version("1.1.0");
    tool.stock(&old);
    tool.install(&Wanted::Version(old.clone()))
        .expect("installed");
    tool.activate(&old).expect("in use");
    tool.stock(&version("1.2.0"));
    tool.offer(&version("1.2.0"));
    tool
}

/// The tools of a factory: the work store's on the daemon's host, with a
/// backup, and the mux's on both Arenas.
struct Shelf {
    store: FakeTool,
    backup: FakeBackup,
    mux_near: FakeTool,
    mux_far: FakeTool,
}

impl Shelf {
    fn new() -> Self {
        Self {
            store: behind(),
            backup: FakeBackup::new(),
            mux_near: behind(),
            mux_far: behind(),
        }
    }

    fn tools(&self) -> Tools {
        let managed = |name: &str, arena: ArenaName, tool: &FakeTool| ManagedTool {
            name: parsed(name),
            arena,
            tool: Box::new(tool.clone()),
            backup: None,
        };
        let mut store = managed("work-store", ganymede(), &self.store);
        store.backup = Some(Box::new(self.backup.clone()));
        Tools::new()
            .with(store)
            .with(managed("mux", ganymede(), &self.mux_near))
            .with(managed("mux", triton(), &self.mux_far))
    }

    /// A new API over the same fakes and the same tools: what a restarted
    /// daemon is.
    fn api(&self, w: &World) -> TestApi {
        let settings = Settings::default();
        Api::new(
            w.projects.clone(),
            w.tokens.clone(),
            w.proof.clone(),
            settings,
        )
        .with_tools(self.tools())
    }

    fn call(
        &self,
        w: &World,
        who: &maykr_api::Credentials,
        verb: Verb,
    ) -> Result<Reply, ErrorCode> {
        let request = maykr_api::Request::new(verb);
        let answer = self.api(w).handle(&request, who, super::t(1));
        answer.into_result().map_err(|error| error.code)
    }
}

fn upgrade(tool: &str) -> Verb {
    Verb::ToolUpgrade {
        name: name(tool),
        arena: None,
    }
}

#[test]
fn everybody_who_is_known_sees_the_tools_and_nobody_else_does() {
    let w = world();
    let shelf = Shelf::new();
    let slayer = w.slayer();

    let Ok(Reply::Tools { tools }) = shelf.call(&w, &slayer, Verb::ToolList {}) else {
        panic!("the Slayer sees the tools");
    };
    let rows: Vec<String> = tools
        .iter()
        .map(|tool| {
            let in_use = tool.in_use.as_ref().map(ToString::to_string);
            format!(
                "{} {} {} {} {}",
                tool.name,
                tool.arena,
                in_use.as_deref().unwrap_or("-"),
                tool.available.as_deref().unwrap_or("-"),
                tool.state
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            "work-store ganymede 1.1.0 1.2.0 behind",
            "mux ganymede 1.1.0 1.2.0 behind",
            "mux triton 1.1.0 1.2.0 behind",
        ]
    );

    // A session sees the same; somebody without a token sees nothing.
    let session = w.sentinel_at_work(&w.one);
    assert!(matches!(
        shelf.call(&w, &session, Verb::ToolList {}),
        Ok(Reply::Tools { tools }) if tools.len() == 3
    ));
    let nobody = maykr_api::Credentials::none();
    assert_eq!(
        shelf.call(&w, &nobody, Verb::ToolList {}),
        Err(ErrorCode::NoToken)
    );
    // A daemon that was told of no tools manages none.
    assert_eq!(
        w.call(&slayer, Verb::ToolList {}),
        Ok(Reply::Tools { tools: vec![] })
    );
}

#[test]
fn only_the_slayer_checks_or_upgrades_a_tool() {
    let w = world();
    let shelf = Shelf::new();
    let session = w.sentinel_at_work(&w.one);
    let check = Verb::ToolCheck {
        name: name("mux"),
        arena: None,
    };

    for verb in [check, upgrade("mux")] {
        assert_eq!(shelf.call(&w, &session, verb), Err(ErrorCode::NotSlayer));
    }

    // Nothing was installed and nothing was switched.
    for tool in [&shelf.mux_near, &shelf.mux_far] {
        assert_eq!(tool.in_use(), Some(version("1.1.0")));
        assert_eq!(tool.on_disk(), [version("1.1.0")]);
    }
}

#[test]
fn a_check_runs_on_the_version_in_use_on_one_arena_or_on_all() {
    let w = world();
    let shelf = Shelf::new();
    shelf.mux_far.fail(&version("1.1.0"), "it answers nothing");
    let slayer = w.slayer();
    let check = |arena: Option<ArenaName>| Verb::ToolCheck {
        name: name("mux"),
        arena,
    };

    let Ok(Reply::ToolChecks { checks }) = shelf.call(&w, &slayer, check(None)) else {
        panic!("the Slayer checks a tool");
    };
    let passed: Vec<(String, bool)> = checks
        .iter()
        .map(|check| (check.arena.to_string(), check.passed))
        .collect();
    assert_eq!(
        passed,
        [("ganymede".to_owned(), true), ("triton".to_owned(), false)]
    );
    assert_eq!(checks[1].version, Some(version("1.1.0")));
    let failed: Vec<&str> = checks[1]
        .cases
        .iter()
        .filter_map(|case| case.failure.as_deref())
        .collect();
    assert_eq!(failed, ["it answers nothing"]);

    let Ok(Reply::ToolChecks { checks }) = shelf.call(&w, &slayer, check(Some(ganymede()))) else {
        panic!("the Slayer checks a tool on one arena");
    };
    assert_eq!(checks.len(), 1);
    assert!(checks[0].passed);

    // A tool nobody manages, and one that is not on that Arena.
    let unknown = Verb::ToolCheck {
        name: name("forge"),
        arena: None,
    };
    assert_eq!(shelf.call(&w, &slayer, unknown), Err(ErrorCode::NoTool));
    let elsewhere = Verb::ToolCheck {
        name: name("work-store"),
        arena: Some(triton()),
    };
    assert_eq!(shelf.call(&w, &slayer, elsewhere), Err(ErrorCode::NoTool));
    assert_eq!(
        shelf.call(&w, &slayer, upgrade("forge")),
        Err(ErrorCode::NoTool)
    );
}

#[test]
fn an_upgrade_is_done_when_no_session_runs_and_says_what_it_did() {
    let w = world();
    let shelf = Shelf::new();
    let slayer = w.slayer();

    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("work-store"))
    else {
        panic!("the Slayer upgrades a tool");
    };

    assert_eq!(upgrades.len(), 1);
    let done = &upgrades[0];
    assert_eq!((done.outcome.as_str(), done.good), ("upgraded", true));
    assert_eq!(done.from, Some(version("1.1.0")));
    assert_eq!(done.to, Some(version("1.2.0")));
    // The work was copied, and the copy restored once, before the switch.
    assert_eq!(done.backup.as_deref(), Some("backup-1"));
    assert_eq!(shelf.backup.verified(), ["backup-1"]);
    assert_eq!(shelf.store.in_use(), Some(version("1.2.0")));
    assert_eq!(shelf.store.on_disk(), [version("1.1.0"), version("1.2.0")]);

    // Asked again, there is nothing to do, and that is good too.
    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("work-store"))
    else {
        panic!("the Slayer upgrades a tool again");
    };
    assert_eq!(
        (upgrades[0].outcome.as_str(), upgrades[0].good),
        ("up_to_date", true)
    );
    assert_eq!(shelf.backup.taken(), 1);
}

/// What the work store is held by: opened again in three pieces, between
/// two versions after the first.
struct Held(Rc<Cell<u32>>);

impl HeldWork for Held {
    fn any(&self) -> Result<bool, String> {
        Ok(true)
    }
    fn prepare(&mut self, _: Option<&ToolVersion>) -> Result<(), String> {
        unreachable!("it is done in pieces")
    }
    fn prepare_piece(&mut self, _: Option<&ToolVersion>) -> Result<bool, String> {
        self.0.set(self.0.get() + 1);
        Ok(self.0.get() == 3)
    }
    fn in_between(&self) -> bool {
        self.0.get() > 0
    }
    fn settle(&mut self) {
        self.0.set(0);
    }
    fn undo(&mut self) -> Result<(), String> {
        self.0.set(0);
        Ok(())
    }
}

#[test]
fn an_upgrade_in_pieces_answers_between_them_and_closes_the_work_while_it_is_copied() {
    let w = world();
    let shelf = Shelf::new();
    shelf.backup.in_pieces(2);
    let slayer = w.slayer();
    let held = Rc::new(Cell::new(0));
    let holding = Box::new(Held(Rc::clone(&held)));
    let tools = shelf.tools().holding(name("work-store"), holding);
    let mut api = shelf.api(&w).with_tools(tools);
    let now = super::t(1);
    let ask = |api: &mut TestApi, who: &maykr_api::Credentials, verb: Verb| {
        let answer = api.handle(&maykr_api::Request::new(verb), who, now);
        answer.into_result().map_err(|error| error.code)
    };
    let write = || Verb::Comment {
        bead: w.one.clone(),
        text: "written meanwhile".to_owned(),
    };
    let session = w.sentinel_at_work(&w.one);
    let wanted = maykr_api::Request::new(upgrade("work-store"));
    // Nobody but the Slayer begins one; `handle` has the refusal.
    assert_eq!(api.begin_upgrade(&wanted, &session), None);
    let nothing = maykr_api::Request::new(Verb::Health {});
    assert_eq!(api.begin_upgrade(&nothing, &slayer), None);
    w.exit(&super::sentinel(&w.one));

    assert_eq!(api.begin_upgrade(&wanted, &slayer), Some(()));
    let (mut steps, mut writes, mut reads) = (Vec::new(), Vec::new(), Vec::new());
    let done = loop {
        let step = api.upgrading().expect("an upgrade is under way");
        steps.push(step.trim_start_matches("work-store: ").to_owned());
        reads.push(
            ask(
                &mut api,
                &slayer,
                Verb::Show {
                    bead: w.one.clone(),
                },
            )
            .is_ok(),
        );
        writes.push(ask(&mut api, &slayer, write()).is_ok());
        // What needs none of the work is always answered.
        assert!(ask(&mut api, &slayer, Verb::Health {}).is_ok());
        assert!(ask(&mut api, &slayer, Verb::LoginList {}).is_ok());
        // One at a time.
        let second = ask(&mut api, &slayer, upgrade("mux"));
        assert_eq!(second, Err(ErrorCode::Unavailable));
        if let Some(done) = api.upgrade_piece(now) {
            break done;
        }
    };
    assert_eq!(
        steps,
        [
            "begin", "install", "check", "backup", "backup", "backup", "reopen", "reopen", "reopen"
        ]
    );
    let (t, f) = (true, false);
    assert_eq!(writes, [t, t, t, f, f, f, f, f, f]);
    assert_eq!(reads, [t, t, t, t, t, t, t, f, f]);
    let Ok(Reply::ToolUpgrades { upgrades }) = done.into_result() else {
        panic!("it says what it did");
    };
    assert_eq!(upgrades[0].outcome, "upgraded");
    assert_eq!(api.upgrading(), None);
    assert!(ask(&mut api, &slayer, write()).is_ok());
}

/// An adoption tries its import on a copy beside the store, under the name
/// an upgrade gives its own copies. While an upgrade copies the work the
/// adoption is refused, so the two never meet.
#[test]
fn old_beads_are_not_adopted_while_an_upgrade_copies_the_work() {
    let w = world();
    let shelf = Shelf::new();
    shelf.backup.in_pieces(2);
    let slayer = w.slayer();
    let holding = Box::new(Held(Rc::new(Cell::new(0))));
    let tools = shelf.tools().holding(name("work-store"), holding);
    let mut api = shelf.api(&w).with_tools(tools);
    let now = super::t(1);
    let old: BeadId = parsed("shop-1");
    let adopt = || {
        let backlog = Backlog {
            beads: vec![OldBead::new(old.clone(), BeadKind::Task, "An old bead")],
            left_out: Vec::new(),
        };
        maykr_api::Request::new(Verb::ProjectAdopt {
            project: w.project.clone(),
            backlog,
            part: maykr_api::Part::All,
        })
    };
    let wanted = maykr_api::Request::new(upgrade("work-store"));
    assert_eq!(api.begin_upgrade(&wanted, &slayer), Some(()));

    let mut answers = Vec::new();
    loop {
        let step = api.upgrading().expect("an upgrade is under way");
        if step.ends_with("backup") || step.ends_with("reopen") {
            let answer = api.handle(&adopt(), &slayer, now).into_result();
            answers.push(answer.map_err(|error| error.code));
        }
        if api.upgrade_piece(now).is_some() {
            break;
        }
    }

    assert_eq!(answers.len(), 6, "{answers:?}");
    let refused = |answer: &Result<Reply, ErrorCode>| *answer == Err(ErrorCode::Unavailable);
    assert!(answers.iter().all(refused), "{answers:?}");
    assert!(w.store().show(&old).is_err());
    // When the upgrade is over the same request brings them.
    let answer = api.handle(&adopt(), &slayer, now).into_result();
    assert!(answer.is_ok(), "{answer:?}");
    assert!(w.store().show(&old).is_ok());
}

#[test]
fn a_running_session_of_any_project_stands_against_an_upgrade() {
    let w = world();
    let shelf = Shelf::new();
    let slayer = w.slayer();
    // A session runs on triton. The tool to change lives on ganymede.
    w.sentinel_at_work(&w.one);
    let running = w.projects.mux().list(&triton()).unwrap();
    assert_eq!(running.len(), 1);

    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("work-store"))
    else {
        panic!("an answer, not a refusal");
    };

    let held = &upgrades[0];
    assert_eq!(
        (held.outcome.as_str(), held.good),
        ("sessions_running", false)
    );
    assert_eq!(held.sessions.len(), 1);
    assert_eq!(held.sessions[0].arena, triton());
    assert_eq!(held.sessions[0].session, running[0].id);
    // Nothing was installed, nothing was copied, nothing was switched.
    assert_eq!(shelf.store.in_use(), Some(version("1.1.0")));
    assert_eq!(shelf.store.on_disk(), [version("1.1.0")]);
    assert_eq!(shelf.backup.taken(), 0);
}

/// The Slayer opens a terminal on ganymede, where the work store's tool
/// lives, and takes the seat of the coordinating role from it. Gives what
/// a command of the harness in it says of its terminal, and the
/// credentials of the session in the seat.
fn seated(w: &World) -> (impl Fn() -> Option<TerminalClaim>, Credentials) {
    w.projects.terminals().open(&ganymede(), "terminal:1", 4711);
    let claim = || {
        Some(TerminalClaim {
            name: "terminal:1".to_owned(),
            under: vec![4711],
        })
    };
    let take = Verb::SeatTake { terminal: claim() };
    let Ok(Reply::SeatTaken(taken)) = w.call(&w.slayer(), take) else {
        panic!("the seat is free");
    };
    (claim, Credentials::token(taken.token.clone()))
}

#[test]
fn a_seat_taken_by_hand_does_not_stand_against_an_upgrade() {
    let w = world();
    let shelf = Shelf::new();
    let (_, session) = seated(&w);

    let done = shelf.call(&w, &w.slayer(), upgrade("work-store"));

    // The session in the Slayer's terminal runs none of the daemon's
    // tools: it is not counted, however long it sits there.
    let Ok(Reply::ToolUpgrades { upgrades }) = done else {
        panic!("an answer, not a refusal");
    };
    assert_eq!(
        (upgrades[0].outcome.as_str(), upgrades[0].good),
        ("upgraded", true)
    );
    assert!(upgrades[0].sessions.is_empty());
    assert_eq!(shelf.store.in_use(), Some(version("1.2.0")));
    // And the seat is as it was.
    assert!(w.call(&session, Verb::Home {}).is_ok());
}

#[test]
fn while_an_upgrade_has_closed_the_work_no_seat_is_taken_or_left() {
    let w = world();
    let shelf = Shelf::new();
    shelf.backup.in_pieces(2);
    let slayer = w.slayer();
    let (claim, session) = seated(&w);
    let mut api = shelf.api(&w);
    let now = super::t(2);
    let ask = |api: &mut TestApi, who: &Credentials, verb: Verb| {
        let answer = api.handle(&Request::new(verb), who, now);
        answer.into_result().map_err(|error| error.code)
    };
    let wanted = Request::new(upgrade("work-store"));
    assert_eq!(api.begin_upgrade(&wanted, &slayer), Some(()));
    // Up to the copy of the work, which closes it to every write.
    while api.upgrading().as_deref() != Some("work-store: backup") {
        assert!(api.upgrade_piece(now).is_none(), "the upgrade is over");
    }

    let left = ask(&mut api, &session, Verb::SeatLeave { seat: None });
    let taken = ask(&mut api, &slayer, Verb::SeatTake { terminal: claim() });

    // Both write the ledger, and are refused like every write.
    assert_eq!(left.map(|_| ()), Err(ErrorCode::Unavailable));
    assert_eq!(taken.map(|_| ()), Err(ErrorCode::Unavailable));
    let done = loop {
        if let Some(done) = api.upgrade_piece(now) {
            break done;
        }
    };
    assert!(matches!(
        done.into_result(),
        Ok(Reply::ToolUpgrades { upgrades }) if upgrades[0].good
    ));
    // The seat was neither left nor taken anew: its token is the one.
    let left = ask(&mut api, &session, Verb::SeatLeave { seat: None });
    let was_taken = matches!(left, Ok(Reply::SeatLeft { was_taken, .. }) if was_taken);
    assert!(was_taken, "{left:?}");
}

#[test]
fn while_an_upgrade_has_closed_the_work_no_seat_is_opened() {
    let w = world();
    let shelf = Shelf::new();
    shelf.backup.in_pieces(2);
    let slayer = w.slayer();
    let mut api = shelf.api(&w);
    let now = super::t(2);
    let open = |api: &mut TestApi| {
        let answer = api.handle(&Request::new(super::opening("uac")), &slayer, now);
        answer.into_result().map_err(|error| error.code)
    };
    let wanted = Request::new(upgrade("work-store"));
    assert_eq!(api.begin_upgrade(&wanted, &slayer), Some(()));
    // Up to the copy of the work, which closes it to every write.
    while api.upgrading().as_deref() != Some("work-store: backup") {
        assert!(api.upgrade_piece(now).is_none(), "the upgrade is over");
    }

    let opened = open(&mut api);

    // It writes the ledger and starts a session: refused like every write.
    assert_eq!(opened.map(|_| ()), Err(ErrorCode::Unavailable));
    assert_eq!(w.projects.mux().started(), []);
    let state = w.projects.ledger(&w.project).state();
    assert!(state.seated.is_empty());
    assert_eq!(w.tokens.sessions().unwrap(), []);
    let done = loop {
        if let Some(done) = api.upgrade_piece(now) {
            break done;
        }
    };
    assert!(matches!(
        done.into_result(),
        Ok(Reply::ToolUpgrades { upgrades }) if upgrades[0].good
    ));
    // The work is open again, and so is the seat.
    assert!(matches!(open(&mut api), Ok(Reply::SeatOpened(_))));
}

#[test]
fn an_arena_that_cannot_be_asked_stands_against_an_upgrade_too() {
    let w = world();
    let shelf = Shelf::new();
    let slayer = w.slayer();
    w.projects.mux().make_unreachable(&triton());

    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("mux")) else {
        panic!("an answer, not a refusal");
    };

    // Both Arenas: a session may run on the one that does not answer.
    assert_eq!(upgrades.len(), 2);
    for held in &upgrades {
        assert_eq!(held.outcome, "sessions_unknown");
        assert!(
            held.reason
                .as_deref()
                .is_some_and(|why| why.contains("triton"))
        );
    }
    assert_eq!(shelf.mux_near.in_use(), Some(version("1.1.0")));
}

#[test]
fn a_version_that_fails_its_check_is_reported_and_not_taken_into_use() {
    let w = world();
    let shelf = Shelf::new();
    shelf.mux_far.fail(&version("1.2.0"), "no server comes up");
    let slayer = w.slayer();

    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("mux")) else {
        panic!("an answer, not a refusal");
    };

    let outcomes: Vec<(&str, bool)> = upgrades
        .iter()
        .map(|done| (done.outcome.as_str(), done.good))
        .collect();
    assert_eq!(outcomes, [("upgraded", true), ("check_failed", false)]);
    let failed = &upgrades[1];
    assert_eq!(failed.from, Some(version("1.1.0")));
    assert_eq!(failed.to, Some(version("1.2.0")));
    assert_eq!(
        failed.failed[0].failure.as_deref(),
        Some("no server comes up")
    );
    assert_eq!(shelf.mux_far.in_use(), Some(version("1.1.0")));
    assert_eq!(shelf.mux_near.in_use(), Some(version("1.2.0")));
}

#[test]
fn an_upgrade_that_fails_is_in_the_inbox_too_for_whoever_did_not_wait() {
    let w = world();
    let slayer = w.slayer();
    let shelf = Shelf::new();
    shelf.backup.fail_to_restore();
    let notices = || -> usize {
        match w.call(&slayer, Verb::Inbox {}) {
            Ok(Reply::Inbox { items }) => serde_json::to_string(&items)
                .unwrap()
                .matches("work-store on ganymede was not upgraded (backup_failed)")
                .count(),
            other => panic!("no inbox: {other:?}"),
        }
    };
    assert_eq!(notices(), 0);
    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, upgrade("work-store"))
    else {
        panic!("the Slayer asks for an upgrade");
    };
    assert_eq!(upgrades[0].outcome, "backup_failed");
    assert_eq!(notices(), 1);
    // One that goes well says so in its answer alone.
    let done = shelf.call(&w, &slayer, upgrade("mux"));
    assert!(matches!(done, Ok(Reply::ToolUpgrades { .. })));
    assert_eq!(notices(), 1);
}

#[test]
fn a_session_on_an_arena_no_role_names_any_more_still_stands_against_its_tools() {
    let w = world();
    let shelf = Shelf::new();
    let slayer = w.slayer();
    w.sentinel_at_work(&w.one);
    // The Slayer moves every role to the daemon's own host. The session
    // from before goes on on triton.
    w.projects.configure(&w.project, |config| {
        for role in config.roles.values_mut() {
            role.arena = ganymede();
        }
    });
    let verb = Verb::ToolUpgrade {
        name: name("mux"),
        arena: Some(triton()),
    };

    let Ok(Reply::ToolUpgrades { upgrades }) = shelf.call(&w, &slayer, verb) else {
        panic!("an answer, not a refusal");
    };

    assert_eq!(upgrades[0].outcome, "sessions_running");
    assert_eq!(shelf.mux_far.in_use(), Some(version("1.1.0")));
}
