//! Projects through the API: the Slayer adds one, and with more than one
//! says which is meant.

use maykr_api::{Credentials, Declaration, ErrorCode, Placed, Reply, Request, Response, Verb};
use maykr_core::{Actor, BeadFilter, BeadId, BeadKind, BeadStore, ChangeSeq, ProjectKey};

use maykr_testkit::FakeProjects;

use super::{api_over, declaration, empty, login, parsed, t, world};

#[test]
fn adding_a_project_creates_its_work_store_with_a_tracker_bead() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let mut call = |verb: Verb| api.handle(&Request::new(verb), &slayer, t(1));
    assert_eq!(
        call(Verb::ProjectList {}),
        Response::Done(Reply::Projects { projects: vec![] })
    );
    // Without a Project there is nothing to ask about.
    let Response::Refused(error) = call(Verb::Ready { limit: None }) else {
        panic!("read without a project");
    };
    assert_eq!(error.code, ErrorCode::NoProject);

    let project: ProjectKey = parsed("maykr");
    let add = || Verb::ProjectAdd {
        project: parsed("maykr"),
    };
    let Response::Done(Reply::ProjectAdded {
        created, tracker, ..
    }) = call(add())
    else {
        panic!("no project");
    };
    assert!(created);
    let store = projects.store(&project);
    let all = store.list(&BeadFilter::default()).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].id.clone(), all[0].kind),
        (tracker.clone(), BeadKind::Tracker)
    );
    assert_eq!(all[0].title, "maykr");
    let created_by = store.changes_since(maykr_core::ChangeSeq(0)).unwrap();
    assert_eq!(created_by[0].actor, Actor::Slayer);

    // Added again: the same Project, the same tracker, nothing new.
    let again = call(add());
    let same = Reply::ProjectAdded {
        project: project.clone(),
        created: false,
        tracker,
    };
    assert_eq!(again, Response::Done(same));
    assert_eq!(store.list(&BeadFilter::default()).unwrap().len(), 1);
    assert_eq!(
        call(Verb::ProjectList {}),
        Response::Done(Reply::Projects {
            projects: vec![project]
        })
    );
}

#[test]
fn with_more_than_one_project_the_slayer_names_the_one_meant() {
    let w = world();
    let slayer = w.slayer();
    // One Project: it is the one.
    assert!(w.call(&slayer, Verb::Ready { limit: None }).is_ok());
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).unwrap();
    let ready = Verb::Ready { limit: None };
    let error = w.call(&slayer, ready.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::ProjectRequired);
    assert!(error.message.contains("maykr, other"), "{error}");

    let ask = |project: &str, who: &Credentials| {
        let request = Request::new(ready.clone()).in_project(parsed(project));
        w.api().handle(&request, who, t(1)).into_result()
    };
    let Ok(Reply::Beads { total, .. }) = ask("maykr", &slayer) else {
        panic!("no beads");
    };
    assert_eq!(total, 3);
    let Ok(Reply::Beads { total, .. }) = ask("other", &slayer) else {
        panic!("no beads");
    };
    assert_eq!(total, 0);
    assert_eq!(
        ask("nowhere", &slayer).unwrap_err().code,
        ErrorCode::NoProject
    );
}

#[test]
fn a_project_that_cannot_be_opened_stops_the_request_and_no_other() {
    let w = world();
    let slayer = w.slayer();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).unwrap();
    w.projects.make_unavailable(&other);
    let ask = |project: &ProjectKey| {
        let request = Request::new(Verb::Ready { limit: None }).in_project(project.clone());
        w.api().handle(&request, &slayer, t(1)).into_result()
    };
    assert_eq!(ask(&other).unwrap_err().code, ErrorCode::Unavailable);
    assert!(ask(&w.project).is_ok());
    // The beat goes on with the Projects it can open.
    let beat = w.api().beat(t(2));
    let done: Vec<(&str, bool)> = beat
        .projects
        .iter()
        .map(|(project, done)| (project.as_str(), done.is_ok()))
        .collect();
    assert_eq!(done, [("maykr", true), ("other", false)]);
}

// The beat of one Project, and which Project a request is about: what the
// daemon's loop asks to give every Project its turn.

#[test]
fn the_beat_of_one_project_leaves_the_others_alone() {
    let w = world();
    let slayer = w.slayer();
    let other: ProjectKey = parsed("orrery");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).expect("a second project");
    let before = w.projects.ledger(&other).state();
    let behind = w.projects.ledger(&other).state().cursor;

    let (done, _) = w.api().beat_project(&w.project, t(2));
    done.expect("the beat of maykr");
    // The other Project was not pumped: its cursor stands where it stood,
    // behind the change that made its tracker bead.
    assert_eq!(w.projects.ledger(&other).state(), before);
    let last = w
        .projects
        .store(&other)
        .changes_since(ChangeSeq(0))
        .unwrap();
    assert!(behind < last.last().expect("the tracker was made").seq);

    let (done, _) = w.api().beat_project(&other, t(2));
    done.expect("the beat of the other");
    assert_ne!(w.projects.ledger(&other).state().cursor, behind);
}

#[test]
fn a_project_that_cannot_be_opened_says_so_at_its_beat_and_stops_no_other() {
    let w = world();
    let slayer = w.slayer();
    let other: ProjectKey = parsed("orrery");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).expect("a second project");
    w.projects.make_unavailable(&other);

    let (done, killed) = w.api().beat_project(&other, t(2));
    assert_eq!(done.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(killed, 0);
    let (done, _) = w.api().beat_project(&w.project, t(2));
    done.expect("the beat of the Project that is there");
    assert_eq!(w.api().projects().unwrap(), [w.project.clone(), other]);
}

#[test]
fn the_project_of_a_request_is_the_one_handle_would_find() {
    let w = world();
    let slayer = w.slayer();
    let list = Request::new(Verb::Ready { limit: None });
    // One Project: the Slayer need not name it.
    assert_eq!(
        w.api().project_about(&list, &slayer),
        Some(w.project.clone())
    );
    // Nobody is in no Project.
    assert_eq!(w.api().project_about(&list, &Credentials::none()), None);
    let made_up = Credentials::token("made-up");
    assert_eq!(w.api().project_about(&list, &made_up), None);

    let other: ProjectKey = parsed("orrery");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).expect("a second project");
    // Two Projects: only a request that names one is about one.
    assert_eq!(w.api().project_about(&list, &slayer), None);
    let named = list.clone().in_project(other.clone());
    assert_eq!(w.api().project_about(&named, &slayer), Some(other));
}

#[test]
fn a_verb_that_only_reads_does_not_count_as_a_write() {
    let bead: BeadId = parsed("maykr-1");
    assert!(!Verb::Show { bead: bead.clone() }.writes());
    assert!(!Verb::Inbox {}.writes());
    assert!(!Verb::MayWork {}.writes());
    assert!(!Verb::Health {}.writes());
    assert!(Verb::Close { bead: bead.clone() }.writes());
    assert!(Verb::Brief { summon: None }.writes());
    assert!(
        Verb::Comment {
            bead,
            text: "seen".to_owned()
        }
        .writes()
    );
}

/// The files of a declaration, all written or all kept.
fn files(written: bool) -> Vec<Placed> {
    let placed = |file: &str| Placed {
        file: file.to_owned(),
        written,
    };
    FakeProjects::FILES.map(placed).into()
}

#[test]
fn the_slayer_declares_a_project_and_it_is_written_down_and_added_in_one_step() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let project: ProjectKey = parsed("widget");
    let declare = |declaration: Declaration| Verb::ProjectDeclare {
        project: parsed("widget"),
        declaration,
        backlog: None,
        part: maykr_api::Part::All,
    };

    let answer = api.handle(&Request::new(declare(declaration())), &slayer, t(1));
    let Response::Done(Reply::ProjectDeclared {
        project: named,
        created,
        tracker,
        files: placed,
        ..
    }) = answer
    else {
        panic!("not declared: {answer:?}");
    };
    assert_eq!((named, created), (project.clone(), true));
    assert_eq!(placed, files(true));
    assert_eq!(projects.declared(&project), Some(declaration()));
    // It is a Project like one that was added: listed, with its tracker.
    assert_eq!(
        api.handle(&Request::new(Verb::ProjectList {}), &slayer, t(1)),
        Response::Done(Reply::Projects {
            projects: vec![project.clone()]
        })
    );
    let store = projects.store(&project);
    assert_eq!(store.show(&tracker).unwrap().kind, BeadKind::Tracker);

    // Declared again, with other words: what is there is kept, and said.
    let other = Declaration {
        base: None,
        time_limit: 60,
        ..declaration()
    };
    let again = api.handle(&Request::new(declare(other)), &slayer, t(2));
    assert_eq!(
        again,
        Response::Done(Reply::ProjectDeclared {
            project: project.clone(),
            created: false,
            tracker,
            files: files(false),
            adopted: None,
            left_out: Vec::new(),
        })
    );
    assert_eq!(projects.declared(&project), Some(declaration()));
}

#[test]
fn a_declaration_that_is_wrong_is_refused_before_anything_is_written_down() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let good = declaration;
    let wrong = [
        (
            Declaration {
                remote: " ".to_owned(),
                ..good()
            },
            "remote is empty",
        ),
        (
            Declaration {
                remote: "https://bot:hunter2@forge.example/acme/widget.git".to_owned(),
                ..good()
            },
            "holds a credential",
        ),
        (
            Declaration {
                base: Some(String::new()),
                ..good()
            },
            "main line is empty",
        ),
        (
            Declaration {
                check: Vec::new(),
                ..good()
            },
            "names no program",
        ),
        (
            Declaration {
                check: vec![" ".to_owned(), "check".to_owned()],
                ..good()
            },
            "names no program",
        ),
        (
            Declaration {
                time_limit: 0,
                ..good()
            },
            "time limit",
        ),
    ];
    let project: ProjectKey = parsed("widget");
    for (declaration, why) in wrong {
        let verb = Verb::ProjectDeclare {
            project: project.clone(),
            declaration,
            backlog: None,
            part: maykr_api::Part::All,
        };
        let Response::Refused(error) = api.handle(&Request::new(verb), &slayer, t(1)) else {
            panic!("declared: {why}");
        };
        assert_eq!(error.code, ErrorCode::BadRequest, "{why}");
        assert!(error.message.contains(why), "{why}: {}", error.message);
        // The secret of a remote is not said back.
        assert!(!error.message.contains("hunter2"));
    }
    assert_eq!(projects.declared(&project), None);
    assert_eq!(
        api.handle(&Request::new(Verb::ProjectList {}), &slayer, t(1)),
        Response::Done(Reply::Projects { projects: vec![] })
    );
}

#[test]
fn a_declaration_of_a_project_that_cannot_be_added_is_taken_back() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let project: ProjectKey = parsed("widget");
    let declare = |declaration: Declaration| {
        Request::new(Verb::ProjectDeclare {
            project: parsed("widget"),
            declaration,
            backlog: None,
            part: maykr_api::Part::All,
        })
    };
    projects.refuse_adds(Some("the remote does not answer"));

    let Response::Refused(error) = api.handle(&declare(declaration()), &slayer, t(1)) else {
        panic!("added");
    };
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(error.message.contains("the remote does not answer"));
    assert_eq!(projects.declared(&project), None);

    // The next try is not held to what the failed one wrote.
    projects.refuse_adds(None);
    let better = Declaration {
        remote: "https://forge.example/acme/widget-2.git".to_owned(),
        ..declaration()
    };
    let answer = api.handle(&declare(better.clone()), &slayer, t(2));
    assert!(
        matches!(
            answer,
            Response::Done(Reply::ProjectDeclared { created: true, .. })
        ),
        "{answer:?}"
    );
    assert_eq!(projects.declared(&project), Some(better));
}
