//! Old beads through the API: the Slayer has them copied into a Project
//! that is there, or hands them in when the Project is declared.

use maykr_api::{AdoptedView, ApiError, Credentials, ErrorCode, Part, Reply, Request, Verb};
use maykr_core::protocol::ADOPTED;
use maykr_core::{
    Actor, Backlog, BeadFilter, BeadId, BeadKind, BeadStore, Comment, LeftOut, Link, NewBead,
    OldBead, ProjectKey,
};

use super::{T0, World, api_over, declaration, empty, login, parsed, t, world};

fn old(id: &str) -> OldBead {
    OldBead::new(parsed(id), BeadKind::Task, format!("Old {id}"))
}

fn closed(id: &str) -> OldBead {
    OldBead {
        closed: true,
        ..old(id)
    }
}

/// Three old beads, two of them closed, and what stayed behind.
fn backlog() -> Backlog {
    let left_out = |what: &str, count| LeftOut {
        what: what.to_owned(),
        count,
    };
    Backlog {
        beads: vec![closed("shop-1"), closed("shop-2"), old("shop-3")],
        left_out: vec![left_out("agent beads", 2), left_out("steering labels", 1)],
    }
}

fn adopt(w: &World, backlog: Backlog) -> Verb {
    Verb::ProjectAdopt {
        project: w.project.clone(),
        backlog,
        part: Part::All,
    }
}

fn view(open: u32, closed: u32, there: u32) -> AdoptedView {
    AdoptedView {
        open,
        closed,
        there,
        taken: Vec::new(),
        dropped: Vec::new(),
        not_cleaned: None,
    }
}

/// The log of the tracker.
fn told(w: &World) -> Vec<Comment> {
    w.store().show(&w.tracker).expect("the tracker").comments
}

#[test]
fn only_the_slayer_adopts() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let before = w.changes();
    let nobody = Credentials::none();
    let who = [
        (&nobody, ErrorCode::NoToken),
        (&session, ErrorCode::NotSlayer),
    ];
    for (who, code) in who {
        assert_eq!(w.refused(who, adopt(&w, backlog())), code);
    }
    assert_eq!(w.changes(), before);

    let slayer = w.slayer();
    w.call(&slayer, adopt(&w, backlog())).unwrap();
    // The Slayer asks for it, and the changes are the daemon's: no rule
    // takes an old bead for something the Slayer said.
    let made = w.changes().split_off(before.len());
    assert!(!made.is_empty());
    assert!(made.iter().all(|change| change.actor == Actor::Daemon));
    // Only into a Project that is there.
    let elsewhere = Verb::ProjectAdopt {
        project: parsed("nowhere"),
        backlog: backlog(),
        part: Part::All,
    };
    assert_eq!(w.refused(&slayer, elsewhere), ErrorCode::NoProject);
}

#[test]
fn the_answer_and_the_tracker_say_what_came_over_and_what_was_left_out() {
    let w = world();
    let slayer = w.slayer();

    let answer = w.call(&slayer, adopt(&w, backlog()));

    let expected = Reply::ProjectAdopted {
        project: w.project.clone(),
        adopted: view(1, 2, 0),
        left_out: backlog().left_out,
    };
    assert_eq!(answer, Ok(expected));
    let [note] = &told(&w)[..] else {
        panic!("one comment: {:?}", told(&w));
    };
    assert_eq!(
        (&note.author, &note.to, note.at),
        (&Actor::Daemon, &None, t(1))
    );
    assert_eq!(
        note.text,
        "Old beads came over: 3 (1 open, 2 closed). There already: 0.\n\
         Left out: 2 agent beads, 1 steering labels."
    );

    // Again, with one more, and with names that are in use here.
    let mut store = w.store();
    let new = NewBead::new(BeadKind::Task, "Made here");
    let here = store.create(&Actor::Slayer, new, T0).unwrap();
    let mut beads = backlog().beads;
    beads.push(OldBead {
        dependencies: [parsed("shop-1"), parsed("shop-9")].into(),
        ..old("shop-4")
    });
    beads.push(old(here.as_str()));
    let more = Backlog {
        beads,
        left_out: Vec::new(),
    };
    let answer = w.call_at(&slayer, adopt(&w, more), t(2));

    let link = Link {
        from: parsed("shop-4"),
        to: parsed("shop-9"),
    };
    let expected = Reply::ProjectAdopted {
        project: w.project.clone(),
        adopted: AdoptedView {
            taken: vec![here.clone()],
            dropped: vec![link],
            ..view(1, 0, 3)
        },
        left_out: Vec::new(),
    };
    assert_eq!(answer, Ok(expected));
    let text = format!(
        "Old beads came over: 1 (1 open, 0 closed). There already: 3.\n\
         Left out, their id is in use here: {here}.\n\
         Links that were not made: shop-4 to shop-9."
    );
    assert_eq!(told(&w)[1].text, text);

    // It is written also when nothing came: the Slayer asked.
    w.call_at(&slayer, adopt(&w, backlog()), t(3)).unwrap();
    assert_eq!(told(&w).len(), 3);
}

/// The answer has all of them. The log of the tracker is read by agents,
/// so it stays short.
#[test]
fn the_tracker_names_twenty_of_a_sort_and_counts_the_rest() {
    let w = world();
    let slayer = w.slayer();
    let ids = |n: u32| parsed::<BeadId>(&format!("gone-{n}"));
    let new = NewBead::new(BeadKind::Task, "Made here");
    let mut store = w.store();
    let here: Vec<BeadId> = (0..23)
        .map(|_| store.create(&Actor::Slayer, new.clone(), T0).unwrap())
        .collect();
    let mut beads = vec![OldBead {
        dependencies: (10..31).map(ids).collect(),
        ..old("shop-1")
    }];
    beads.extend(here.iter().map(|id| old(id.as_str())));
    let many = Backlog {
        beads,
        ..Backlog::default()
    };

    let answer = w.call(&slayer, adopt(&w, many));

    let Ok(Reply::ProjectAdopted { adopted, .. }) = answer else {
        panic!("not adopted: {answer:?}");
    };
    assert_eq!((adopted.taken, adopted.dropped.len()), (here.clone(), 21));
    let text = &told(&w)[0].text;
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(
        lines[1].ends_with(&format!(", {} and 3 more.", here[19])),
        "{text}"
    );
    assert!(
        lines[2].ends_with(", shop-1 to gone-29 and 1 more."),
        "{text}"
    );
}

#[test]
fn a_tracker_that_cannot_be_told_does_not_hide_that_the_beads_are_there() {
    let w = world();
    let slayer = w.slayer();
    w.store().refuse_comments(Some("the disk is full"));

    let error = w.call(&slayer, adopt(&w, backlog())).unwrap_err();

    assert_eq!(error.code, ErrorCode::Unavailable);
    let start = format!(
        "the old beads are there, but not the comment on {}",
        w.tracker
    );
    assert!(error.message.starts_with(&start), "{error}");
    assert!(error.message.contains("the disk is full"), "{error}");
    let there = w.store().show(&parsed("shop-1")).unwrap();
    assert!(there.metadata.contains_key(ADOPTED));

    // The same request again writes it.
    w.store().refuse_comments(None);
    let again = w.call(&slayer, adopt(&w, backlog()));
    assert!(matches!(again, Ok(Reply::ProjectAdopted { adopted, .. }) if adopted == view(0, 0, 3)));
    assert_eq!(told(&w).len(), 1);
}

#[test]
fn an_adoption_the_guard_refuses_is_refused_and_nothing_is_written() {
    let w = world();
    let slayer = w.slayer();
    let before = w.changes();
    let steered = OldBead {
        labels: ["steer:go".to_owned()].into(),
        ..old("shop-1")
    };
    let tracker = OldBead::new(parsed("shop-1"), BeadKind::Tracker, "maykr");
    for (bead, code) in [
        (steered, ErrorCode::Refused),
        (tracker, ErrorCode::BadRequest),
    ] {
        let one = Backlog {
            beads: vec![old("shop-2"), bead],
            ..Backlog::default()
        };
        assert_eq!(w.refused(&slayer, adopt(&w, one)), code);
    }
    assert_eq!(w.changes(), before);
}

fn declare(backlog: Option<Backlog>) -> Request {
    Request::new(Verb::ProjectDeclare {
        project: parsed("shop"),
        declaration: declaration(),
        backlog,
        part: Part::All,
    })
}

#[test]
fn onboarding_with_old_beads_is_one_request() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let shop: ProjectKey = parsed("shop");

    let request = declare(Some(backlog()));
    let answer = api.handle(&request, &slayer, t(1)).into_result();

    let Ok(Reply::ProjectDeclared {
        created: true,
        tracker,
        adopted,
        left_out,
        ..
    }) = answer
    else {
        panic!("not declared: {answer:?}");
    };
    assert_eq!(adopted, Some(view(1, 2, 0)));
    assert_eq!(left_out, backlog().left_out);
    let store = projects.store(&shop);
    let all = store.list(&BeadFilter::default()).unwrap();
    let ids: Vec<&str> = all.iter().map(|bead| bead.id.as_str()).collect();
    assert_eq!(ids, [tracker.as_str(), "shop-1", "shop-2", "shop-3"]);
    assert_eq!(all[0].comments.len(), 1, "the tracker was told");

    // Without old beads the answer says nothing of any.
    let answer = api.handle(&declare(None), &slayer, t(2)).into_result();
    let Ok(Reply::ProjectDeclared {
        adopted: None,
        left_out,
        ..
    }) = answer
    else {
        panic!("old beads out of nowhere: {answer:?}");
    };
    assert_eq!(left_out, []);
}

/// What was declared is right, and a Project is not taken away. So it
/// stays, and the answer must not read as if nothing had happened.
#[test]
fn a_project_that_was_added_stays_and_the_error_says_so() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let shop: ProjectKey = parsed("shop");
    let mut call = |request: Request, seconds| -> Result<Reply, ApiError> {
        api.handle(&request, &slayer, t(seconds)).into_result()
    };
    let mut wrong = backlog();
    wrong.beads[1].kind = BeadKind::Tracker;

    let error = call(declare(Some(wrong)), 1).unwrap_err();

    assert_eq!(error.code, ErrorCode::BadRequest);
    let why = "project shop is there, but its old beads are not, or not all of them: \
               old bead shop-2 is a tracker";
    assert!(error.message.starts_with(why), "{error}");
    let then = "`maykr project adopt shop <file>`";
    assert!(error.message.contains(then), "{error}");
    assert_eq!(projects.declared(&shop), Some(declaration()));
    let list = Request::new(Verb::ProjectList {});
    let projects_there = vec![shop.clone()];
    assert_eq!(
        call(list, 2),
        Ok(Reply::Projects {
            projects: projects_there
        })
    );

    // Both ways on: the verb of its own, and the same request again.
    let first = Backlog {
        beads: vec![closed("shop-1")],
        ..Backlog::default()
    };
    let adopt = Request::new(Verb::ProjectAdopt {
        project: shop,
        backlog: first,
        part: Part::All,
    });
    assert!(call(adopt, 3).is_ok());
    let again = call(declare(Some(backlog())), 4);
    assert!(
        matches!(
            &again,
            Ok(Reply::ProjectDeclared { created: false, adopted: Some(adopted), .. })
                if *adopted == view(1, 1, 1)
        ),
        "{again:?}"
    );
}

fn part(w: &World, beads: Vec<OldBead>, left_out: Vec<LeftOut>, part: Part) -> Verb {
    Verb::ProjectAdopt {
        project: w.project.clone(),
        backlog: Backlog { beads, left_out },
        part,
    }
}

/// Many old beads come in several requests. The tracker is told once, by the
/// last one, and what it says is what came of all of them.
#[test]
fn the_tracker_is_told_once_what_came_of_all_the_pieces() {
    let w = world();
    let slayer = w.slayer();
    let gone = OldBead {
        dependencies: [parsed("shop-9")].into(),
        ..closed("shop-2")
    };
    let mut before = AdoptedView::default();
    for (seconds, beads) in [(1, vec![closed("shop-1"), gone]), (2, vec![old("shop-3")])] {
        let request = part(&w, beads, Vec::new(), Part::Piece);
        let answer = w.call_at(&slayer, request, t(seconds));
        let Ok(Reply::ProjectAdopted { adopted, .. }) = answer else {
            panic!("not adopted: {answer:?}");
        };
        before = before.and(adopted);
        assert_eq!(told(&w), [], "not before the last one");
    }
    let link = Link {
        from: parsed("shop-2"),
        to: parsed("shop-9"),
    };
    let expected = AdoptedView {
        dropped: vec![link],
        ..view(1, 2, 0)
    };
    assert_eq!(before, expected);

    // It may bring beads itself. The answer says what this one did.
    let last = Part::Last { before };
    let request = part(&w, vec![old("shop-4")], backlog().left_out, last);
    let answer = w.call_at(&slayer, request, t(3));

    let expected = Reply::ProjectAdopted {
        project: w.project.clone(),
        adopted: view(1, 0, 0),
        left_out: backlog().left_out,
    };
    assert_eq!(answer, Ok(expected));
    let [note] = &told(&w)[..] else {
        panic!("one comment: {:?}", told(&w));
    };
    assert_eq!(
        note.text,
        "Old beads came over: 4 (2 open, 2 closed). There already: 0.\n\
         Left out: 2 agent beads, 1 steering labels.\n\
         Links that were not made: shop-2 to shop-9."
    );
}

#[test]
fn a_project_is_added_with_the_first_piece_and_its_tracker_is_not_told_yet() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let Verb::ProjectDeclare {
        project,
        declaration,
        backlog,
        ..
    } = declare(Some(backlog())).verb
    else {
        unreachable!()
    };
    let request = Request::new(Verb::ProjectDeclare {
        project: project.clone(),
        declaration,
        backlog,
        part: Part::Piece,
    });

    let answer = api.handle(&request, &slayer, t(1)).into_result();

    let Ok(Reply::ProjectDeclared {
        created: true,
        tracker,
        adopted: Some(adopted),
        ..
    }) = answer
    else {
        panic!("not declared: {answer:?}");
    };
    assert_eq!(adopted, view(1, 2, 0));
    let tracker = projects.store(&project).show(&tracker).unwrap();
    assert_eq!(tracker.comments, []);
}

/// A client that sends everything at once says nothing of parts, as before.
#[test]
fn a_request_without_a_part_is_all_of_it() {
    let verb = Verb::ProjectAdopt {
        project: parsed("shop"),
        backlog: Backlog::default(),
        part: Part::All,
    };
    let text = serde_json::to_string(&verb).unwrap();
    assert!(!text.contains("part"), "{text}");
    assert_eq!(serde_json::from_str::<Verb>(&text).unwrap(), verb);
}

#[test]
fn a_store_that_was_cleaned_by_a_later_piece_is_clean() {
    let dirty = |open| AdoptedView {
        not_cleaned: Some("the disk is full".to_owned()),
        ..view(open, 0, 0)
    };
    assert_eq!(dirty(1).and(view(1, 0, 0)), view(2, 0, 0));
    // A piece that brought nothing cleaned nothing either.
    assert_eq!(dirty(1).and(view(0, 0, 0)), dirty(1));
    assert_eq!(view(1, 0, 0).and(dirty(1)), dirty(2));
}
