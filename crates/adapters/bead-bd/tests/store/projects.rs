//! The Projects of the factory over real work stores, in a daemon's home
//! in a throwaway directory: `add` creates the store of a Project, and a
//! daemon that starts anew opens what is there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use maykr_api::{
    Added, AdoptedView, Api, BeadRow, Credentials, Declaration, ErrorCode, ProjectError, Projects,
    Reply, Request, Response, Settings, Tokens, Verb,
};
use maykr_bead_bd::{BdProjects, STORE_DIR, store_dir};
use maykr_core::protocol::ADOPTED;
use maykr_core::rule::SeatScope;
use maykr_core::{
    ArenaName, Bead, BeadId, BeadKind, BeadState, BeadStore, LeftOut, ProjectKey, Timestamp,
};
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens};

use crate::support::{Scratch, around, skipped, tool};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn key(text: &str) -> ProjectKey {
    text.parse().expect("a project key")
}

/// What everything but the work store is made of: the fakes.
pub fn rest() -> FakeProjects {
    let uac = RoleConfig {
        arena: "ganymede".parse().expect("an arena"),
        scope: SeatScope::Project,
        claims: false,
        model: Default::default(),
        tiers: None,
    };
    FakeProjects::new(Config {
        project: key("maykr"),
        roles: BTreeMap::from([("uac".parse().expect("a role"), uac)]),
        cap: 3,
        receipt_deadline: Duration::from_secs(60),
        lease: Duration::from_secs(3600),
        max_starts: 3,
        max_hops: DEFAULT_MAX_HOPS,
        hold_deadline: Duration::from_secs(120),
        silent_after: Duration::ZERO,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    })
}

fn home(scratch: &Scratch) -> Home {
    let vars = [
        (CONFIG_ENV, scratch.path().join("config")),
        (STATE_ENV, scratch.path().join("state")),
    ];
    Home::from_env(|name| {
        let found = vars.iter().find(|(var, _)| *var == name);
        found.map(|(_, path)| path.to_str().expect("a path in text").to_owned())
    })
    .expect("a home")
}

/// A daemon over the Projects, as one start of it. The tokens outlive it.
fn daemon(
    home: &Home,
    tokens: &FakeTokens,
) -> Api<BdProjects<FakeProjects>, FakeTokens, FakeProof> {
    let projects = BdProjects::start(home, tool(), rest()).expect("the projects");
    let proof = FakeProof::new("the Slayer's key");
    Api::new(projects, tokens.clone(), proof, Settings::default())
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_project_that_is_added_gets_a_work_store_in_the_daemons_home_and_a_new_start_opens_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("projects");
    let home = home(&scratch);
    let maykr = key("maykr");
    let mut tokens = FakeTokens::new();
    let slayer = Credentials::token(tokens.mint_slayer("a device", T0).expect("a token"));
    let call = |api: &mut Api<_, _, _>, project: Option<&ProjectKey>, verb: Verb| {
        let request = Request {
            project: project.cloned(),
            verb,
        };
        match api.handle(&request, &slayer, T0) {
            Response::Done(reply) => Ok(reply),
            Response::Refused(error) => Err(error),
        }
    };

    // A home without any Project: none is listed, none can be opened.
    let mut first = daemon(&home, &tokens);
    let listed = call(&mut first, None, Verb::ProjectList {}).expect("a list");
    assert!(
        matches!(&listed, Reply::Projects { projects } if projects.is_empty()),
        "{listed:?}"
    );
    assert!(!home.state().join("projects").exists());

    // The Slayer adds one, through the API.
    let project = maykr.clone();
    let added = call(&mut first, None, Verb::ProjectAdd { project }).expect("added");
    let Reply::ProjectAdded {
        created: true,
        tracker,
        ..
    } = added
    else {
        panic!("not added: {added:?}");
    };
    // The store lies where the home says, and nowhere else.
    let dir = store_dir(&home, &maykr);
    assert_eq!(dir, home.state().join("projects/maykr").join(STORE_DIR));
    assert!(dir.join("metadata.json").is_file());
    assert!(
        !home.config().exists(),
        "the configuration tree was written to"
    );
    // Added again, it is the same Project with the same tracker.
    let project = maykr.clone();
    let again = call(&mut first, None, Verb::ProjectAdd { project }).expect("added again");
    assert!(
        matches!(&again, Reply::ProjectAdded { created: false, tracker: same, .. } if *same == tracker),
        "{again:?}"
    );
    // Work goes into the real store.
    let create = Verb::Create {
        kind: BeadKind::Task,
        title: "Add the workspace".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
    };
    let Ok(Reply::Created { bead }) = call(&mut first, Some(&maykr), create) else {
        panic!("no bead");
    };
    drop(first);

    // Beside the store: a directory without one, a name that is no key,
    // and a store that cannot be read.
    fs::create_dir_all(home.state().join("projects/empty")).unwrap();
    fs::create_dir_all(home.state().join("projects/Not A Key").join(STORE_DIR)).unwrap();
    let broken = home.state().join("projects/broken").join(STORE_DIR);
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("metadata.json"), "{ this is no store").unwrap();

    // The daemon starts anew: what has a store is a Project again.
    let projects = BdProjects::start(&home, tool(), rest()).expect("the projects");
    assert_eq!(projects.list(), Ok(vec![key("broken"), maykr.clone()]));
    // What stands behind was told of the Project that can be opened.
    assert_eq!(projects.rest().list(), Ok(vec![maykr.clone()]));
    let parts = projects.open(&maykr).expect("the project");
    assert_eq!(
        parts.store.show(&bead).expect("the bead").title,
        "Add the workspace"
    );
    assert_eq!(
        parts.store.show(&tracker).expect("the tracker").kind,
        BeadKind::Tracker
    );
    assert_eq!(parts.config.project, maykr);
    // Two handles are one store.
    let other = projects.open(&maykr).expect("the project").store;
    assert_eq!(other.show(&bead), parts.store.show(&bead));
    // The one that cannot be read is named with its reason; no other is.
    let refused = projects.open(&key("broken")).expect_err("broken");
    assert!(
        matches!(&refused, ProjectError::Unavailable { project, .. } if *project == key("broken")),
        "{refused:?}"
    );
    let unknown = projects.open(&key("empty")).expect_err("no project");
    assert_eq!(
        unknown,
        ProjectError::Unknown {
            project: key("empty")
        }
    );

    // Through the API of the new start: the same bead, the same tracker,
    // and the broken Project stops only what is asked of it.
    let mut second = daemon(&home, &tokens);
    let shown = call(&mut second, Some(&maykr), Verb::Show { bead: bead.clone() });
    assert!(
        matches!(&shown, Ok(Reply::Bead(view)) if view.id == bead),
        "{shown:?}"
    );
    let project = maykr.clone();
    let again = call(&mut second, None, Verb::ProjectAdd { project }).expect("added again");
    assert!(
        matches!(&again, Reply::ProjectAdded { created: false, tracker: same, .. } if *same == tracker),
        "{again:?}"
    );
    let show = Verb::Show { bead: bead.clone() };
    let stopped = call(&mut second, Some(&key("broken")), show).expect_err("broken");
    assert_eq!(stopped.code, ErrorCode::Unavailable);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_seat_taken_by_hand_gets_what_the_projects_behind_the_stores_give() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("by-hand");
    let home = home(&scratch);
    let mut projects = BdProjects::start(&home, tool(), rest()).expect("the projects");
    let maykr = key("maykr");
    // A Project nobody added has no seat to take.
    assert!(projects.by_hand(&maykr).is_none());
    projects.add(&maykr).expect("added");

    let by_hand = projects.by_hand(&maykr).expect("a hand on terminals");

    assert_eq!(by_hand.prompt, FakeProjects::PROMPT);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn what_can_be_opened_is_what_the_projects_behind_the_stores_say() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("openings");
    let home = home(&scratch);
    let behind = rest();
    let mut projects = BdProjects::start(&home, tool(), behind.clone()).expect("the projects");
    let maykr = key("maykr");
    // A Project nobody added has nothing to open.
    assert!(projects.openings(&maykr).is_empty());
    projects.add(&maykr).expect("added");

    behind.open_in_yolo(&maykr);

    let openings = projects.openings(&maykr);
    assert_eq!(openings, behind.openings(&maykr));
    let roles: Vec<&str> = openings.keys().map(|role| role.as_str()).collect();
    assert_eq!(roles, ["uac"]);
    assert!(openings.values().all(|may| may.yolo));
}

#[test]
#[ignore = "full check: needs the real bd"]
fn adding_reports_new_only_for_a_store_it_made() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("projects-add");
    let home = home(&scratch);
    let maykr = key("maykr");

    let mut projects = BdProjects::start(&home, tool(), rest()).expect("the projects");
    assert_eq!(projects.add(&maykr), Ok(Added::New));
    assert_eq!(projects.add(&maykr), Ok(Added::Existed));
    assert_eq!(projects.list(), Ok(vec![maykr.clone()]));
    // The clones of the Arenas are those of what stands behind.
    let arena: ArenaName = "triton".parse().unwrap();
    let seat = "sentinel@maykr/maykr-1".parse().unwrap();
    let mut trees = projects.worktrees(&maykr, &arena).expect("the clone");
    trees.worktree(&seat).unwrap();
    assert_eq!(projects.rest().trees(&maykr, &arena).there(), [seat]);
    drop(projects);

    // A second daemon over the same home finds it and adds nothing.
    let mut projects = BdProjects::start(&home, tool(), rest()).expect("the projects");
    assert_eq!(projects.add(&maykr), Ok(Added::Existed));
    assert_eq!(projects.rest().list(), Ok(vec![maykr]));
}

/// The checkout of a project that kept its beads with the tool, and four of
/// them: an epic, two beads below it and a board. Nobody and nothing in it
/// is real.
fn old_checkout(scratch: &Scratch) -> (PathBuf, [BeadId; 4]) {
    let checkout = scratch.path().join("kiosk");
    fs::create_dir(&checkout).expect("a checkout");
    let by = |actor: &str, line: &str| {
        let words: Vec<&str> = line.split('|').collect();
        around(&checkout.join(".beads"), actor, &words)
    };
    let new = |line: &str| -> BeadId {
        let id = by("ada", &format!("create|--silent|{line}"));
        id.trim().parse().expect("the id of a new bead")
    };
    by(
        "ada",
        "init|--non-interactive|--quiet|--skip-hooks|--skip-agents|--prefix=kiosk",
    );
    let epic = new(
        "Open the kiosk|--type=epic|--description=Before the spring.\
                    |--design=One room.|--labels=spring,steer:go",
    );
    let door = new(&format!("Paint the door|--type=chore|--parent={epic}"));
    by("bob", &format!("comment|{door}|Which colour?"));
    by("ada", &format!("close|{door}|--reason=Green, dry."));
    let cart = new(&format!(
        "The cart loses a row|--type=bug|--parent={epic}|--deps={door}|--assignee=bob\
         |--status=in_progress|--acceptance=Both rows are shown."
    ));
    let board = new("The board|--labels=uac-tracker");
    new("Somebody looked in|--type=event");
    (checkout, [epic, door, cart, board])
}

/// The way the Slayer goes: the export as `HOW` says it, then one request
/// that adds the Project and brings its old beads along.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_made_up_old_store_comes_over_whole() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("old-store");
    let (checkout, [epic, door, cart, board]) = old_checkout(&scratch);
    assert!(maykr_old_store::is_there(&checkout));
    let file = scratch.path().join("old.jsonl");
    let how = maykr_old_store::HOW.split('`').nth(1).expect("a command");
    let how = how.replace("<file>", file.to_str().expect("a path in text"));
    let words: Vec<&str> = how.split(' ').skip(1).collect();
    around(&checkout.join(".beads"), "ada", &words);
    let backlog = maykr_old_store::read_file(&file).expect("the old beads");
    let left = |left: &LeftOut| (left.what.clone(), left.count);
    let left: BTreeMap<String, u32> = backlog.left_out.iter().map(left).collect();
    // The label was handed down to both beads below.
    let sorts = [
        ("event beads", 1),
        ("owners and assignees", 1),
        ("steering labels", 3),
    ];
    assert_eq!(left, sorts.map(|(what, n)| (what.to_owned(), n)).into());

    let home = home(&scratch);
    let shop = key("shop");
    let mut tokens = FakeTokens::new();
    let slayer = Credentials::token(tokens.mint_slayer("a device", T0).expect("a token"));
    let declare = Request::new(Verb::ProjectDeclare {
        project: shop.clone(),
        declaration: Declaration {
            remote: "https://forge.example/acme/kiosk.git".to_owned(),
            base: None,
            repository: None,
            check: vec!["/bin/true".to_owned()],
            time_limit: 60,
        },
        backlog: Some(backlog),
        part: maykr_api::Part::All,
    });
    let answer = daemon(&home, &tokens).handle(&declare, &slayer, T0);
    let expected = AdoptedView {
        open: 2,
        closed: 2,
        there: 0,
        taken: Vec::new(),
        dropped: Vec::new(),
        not_cleaned: None,
    };
    assert!(
        matches!(&answer, Response::Done(Reply::ProjectDeclared { adopted: Some(adopted), .. })
            if *adopted == expected),
        "{answer:?}"
    );

    // A daemon that starts anew has every one, as the commands above made
    // it, and none of them would run.
    let list = Request {
        project: Some(shop.clone()),
        verb: Verb::List {
            kind: None,
            state: Some(BeadState::Open),
            label: Some(ADOPTED.to_owned()),
            parent: None,
            assigned: None,
            steering: true,
            limit: None,
        },
    };
    let answer = daemon(&home, &tokens).handle(&list, &slayer, T0);
    let Response::Done(Reply::Beads { beads, .. }) = answer else {
        panic!("no list: {answer:?}");
    };
    let open: BTreeSet<&BeadId> = beads.iter().map(|row| &row.id).collect();
    assert_eq!(open, [&epic, &cart].into());
    let runs = |row: &BeadRow| row.steering.as_ref().is_none_or(|says| says.would_run);
    assert!(!beads.iter().any(runs), "{beads:?}");

    let projects = BdProjects::start(&home, tool(), rest()).expect("the projects");
    let store = projects.open(&shop).expect("the project").store;
    let show = |id: &BeadId| store.show(id).expect("an old bead");
    let log = |bead: &Bead| -> Vec<String> {
        let comments = bead.comments.iter();
        comments.map(|comment| comment.text.clone()).collect()
    };
    let bead = show(&epic);
    assert_eq!((bead.kind, bead.parent.as_ref()), (BeadKind::Epic, None));
    assert_eq!(bead.title, "Open the kiosk");
    assert_eq!(bead.description, "Before the spring.");
    assert_eq!(bead.labels, [ADOPTED, "spring"].map(str::to_owned).into());
    assert_eq!(log(&bead), ["Design: One room."]);
    let bead = show(&door);
    assert_eq!((bead.kind, bead.state), (BeadKind::Task, BeadState::Closed));
    assert_eq!(bead.parent.as_ref(), Some(&epic));
    assert_eq!(
        log(&bead),
        ["bob: Which colour?", "Close reason: Green, dry."]
    );
    assert!(bead.metadata[ADOPTED].starts_with("chore, closed, priority 2, created "));
    let bead = show(&cart);
    assert_eq!(
        (bead.kind, bead.parent.as_ref()),
        (BeadKind::Bug, Some(&epic))
    );
    assert_eq!(bead.dependencies, [door].into());
    assert_eq!(bead.acceptance, "Both rows are shown.");
    assert_eq!((bead.assigned, bead.owner), (None, None));
    assert_eq!(show(&board).state, BeadState::Closed);
}
