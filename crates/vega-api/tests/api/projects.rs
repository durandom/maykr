//! Projects through the API: the Slayer adds one, and with more than one
//! says which is meant.

use vega_api::{Credentials, ErrorCode, Reply, Request, Response, Verb};
use vega_core::{Actor, BeadFilter, BeadKind, BeadStore, ProjectKey};

use super::{api_over, empty, login, parsed, t, world};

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

    let project: ProjectKey = parsed("vega");
    let add = || Verb::ProjectAdd {
        project: parsed("vega"),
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
    assert_eq!(all[0].title, "vega");
    let created_by = store.changes_since(vega_core::ChangeSeq(0)).unwrap();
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
    assert!(error.message.contains("other, vega"), "{error}");

    let ask = |project: &str, who: &Credentials| {
        let request = Request::new(ready.clone()).in_project(parsed(project));
        w.api().handle(&request, who, t(1)).into_result()
    };
    let Ok(Reply::Beads { total, .. }) = ask("vega", &slayer) else {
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
    assert_eq!(done, [("other", false), ("vega", true)]);
}
