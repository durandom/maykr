//! The Projects of the factory over real work stores, in a daemon's home
//! in a throwaway directory: `add` creates the store of a Project, and a
//! daemon that starts anew opens what is there.

use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

use maykr_api::{
    Added, Api, Credentials, ErrorCode, ProjectError, Projects, Reply, Request, Response, Settings,
    Tokens, Verb,
};
use maykr_bead_bd::{BdProjects, STORE_DIR, store_dir};
use maykr_core::rule::SeatScope;
use maykr_core::{ArenaName, BeadKind, BeadStore, ProjectKey, Timestamp};
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens};

use crate::support::{Scratch, skipped, tool};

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
fn a_project_that_is_added_gets_a_work_store_in_the_daemons_home_and_a_new_start_opens_it() {
    if let Some(why) = skipped() {
        eprintln!("not run: {why}");
        return;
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
fn a_seat_taken_by_hand_gets_what_the_projects_behind_the_stores_give() {
    if let Some(why) = skipped() {
        eprintln!("not run: {why}");
        return;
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
fn the_mode_of_an_opened_session_is_what_the_projects_behind_the_stores_say() {
    if let Some(why) = skipped() {
        eprintln!("not run: {why}");
        return;
    }
    let scratch = Scratch::new("opened-mode");
    let home = home(&scratch);
    let behind = rest();
    let mut projects = BdProjects::start(&home, tool(), behind.clone()).expect("the projects");
    let maykr = key("maykr");
    projects.add(&maykr).expect("added");
    assert!(!projects.opens_in_yolo(&maykr));

    behind.open_in_yolo(&maykr);

    assert!(projects.opens_in_yolo(&maykr));
}

#[test]
fn adding_reports_new_only_for_a_store_it_made() {
    if let Some(why) = skipped() {
        eprintln!("not run: {why}");
        return;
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
