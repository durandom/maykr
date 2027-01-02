//! The work store through the API: the reads, and every write by the actor
//! the daemon found behind the token.

use std::collections::BTreeMap;

use maykr_api::{BRIEFING, BeadRow, Credentials, ErrorCode, Reply, Verb};
use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadId, BeadKind, BeadState, BeadStore, ChangeKind, ChangeSeq, CommitId, Lander,
    Landing, Put, Reaction,
};

use super::{World, parsed, sentinel, t, uac, world};

fn list(w: &World, who: &Credentials, verb: Verb) -> (u32, Vec<BeadRow>) {
    match w.call(who, verb) {
        Ok(Reply::Beads { total, beads }) => (total, beads),
        other => panic!("no beads: {other:?}"),
    }
}

fn all(limit: Option<u32>) -> Verb {
    Verb::List {
        kind: None,
        state: None,
        label: None,
        parent: None,
        assigned: None,
        steering: false,
        limit,
    }
}

fn update(bead: &BeadId) -> Verb {
    Verb::Update {
        bead: bead.clone(),
        title: None,
        description: None,
        acceptance: None,
        set: BTreeMap::new(),
        unset: Vec::new(),
    }
}

fn changed(reply: Result<Reply, maykr_api::ApiError>) -> bool {
    match reply {
        Ok(Reply::Written { changed, .. }) => changed,
        other => panic!("no write: {other:?}"),
    }
}

#[test]
fn show_gives_the_bead_with_what_steering_says_and_what_lies_below() {
    let w = world();
    let slayer = w.slayer();
    let Ok(Reply::Bead(mission)) = w.call(
        &slayer,
        Verb::Show {
            bead: w.mission.clone(),
        },
    ) else {
        panic!("no bead");
    };
    assert_eq!(mission.id, w.mission);
    assert_eq!(mission.kind, BeadKind::Epic);
    assert_eq!(mission.title, "Ship the skeleton");
    assert_eq!((mission.children, mission.children_open), (2, 2));
    assert_eq!(mission.labels, ["steer:go"]);
    assert!(mission.steering.go_in_effect);
    assert!(mission.steering.would_run);
    assert_eq!(mission.steering.go, format!("go from {}", w.mission));

    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let Ok(Reply::Bead(one)) = w.call(
        &session,
        Verb::Show {
            bead: w.one.clone(),
        },
    ) else {
        panic!("no bead");
    };
    assert_eq!(one.parent, Some(w.mission.clone()));
    assert_eq!(one.state, BeadState::InProgress);
    assert_eq!(one.owner.unwrap().seat, sentinel(&w.one));
    assert_eq!(one.assigned, Some(sentinel(&w.one)));
    assert_eq!(one.steering.owner, Some(sentinel(&w.one)));
}

#[test]
fn a_bead_that_is_not_there_is_not_found_for_every_verb_that_names_one() {
    let w = world();
    let slayer = w.slayer();
    let bead: BeadId = parsed("nowhere-1");
    let verbs = [
        Verb::Show { bead: bead.clone() },
        Verb::Close { bead: bead.clone() },
        Verb::Comment {
            bead: bead.clone(),
            text: "x".to_owned(),
        },
        Verb::LabelAdd {
            bead: bead.clone(),
            label: "x".to_owned(),
        },
        Verb::ExplainSteering { bead: bead.clone() },
        Verb::Land {
            bead: bead.clone(),
            failed: None,
        },
        Verb::Preview {
            action: Action::Go,
            bead,
        },
    ];
    for verb in verbs {
        let name = verb.name();
        assert_eq!(w.refused(&slayer, verb), ErrorCode::NotFound, "{name}");
    }
}

#[test]
fn list_filters_counts_and_cuts() {
    let w = world();
    let slayer = w.slayer();
    let (total, beads) = list(&w, &slayer, all(None));
    assert_eq!(total, 4);
    let ids: Vec<&BeadId> = beads.iter().map(|bead| &bead.id).collect();
    assert_eq!(ids, [&w.tracker, &w.mission, &w.one, &w.two]);
    // The total is the total, whatever the limit.
    let (total, beads) = list(&w, &slayer, all(Some(1)));
    assert_eq!((total, beads.len()), (4, 1));
    let (total, beads) = list(&w, &slayer, all(Some(0)));
    assert_eq!((total, beads.len()), (4, 0));
    let tasks = Verb::List {
        kind: Some(BeadKind::Task),
        state: Some(BeadState::Open),
        label: None,
        parent: Some(w.mission.clone()),
        assigned: None,
        steering: false,
        limit: None,
    };
    let (total, beads) = list(&w, &slayer, tasks);
    assert_eq!(total, 2);
    assert_eq!(beads[0].parent, Some(w.mission.clone()));
    let none = Verb::List {
        kind: Some(BeadKind::Bug),
        state: None,
        label: None,
        parent: None,
        assigned: None,
        steering: false,
        limit: None,
    };
    assert_eq!(list(&w, &slayer, none), (0, Vec::new()));
}

#[test]
fn ready_gives_the_work_that_could_start() {
    let w = world();
    let slayer = w.slayer();
    let dep = Verb::DepAdd {
        bead: w.two.clone(),
        on: w.one.clone(),
    };
    assert!(changed(w.call(&slayer, dep)));
    let (total, beads) = list(&w, &slayer, Verb::Ready { limit: None });
    let ids: Vec<&BeadId> = beads.iter().map(|bead| &bead.id).collect();
    assert_eq!((total, ids), (2, vec![&w.mission, &w.one]));
}

#[test]
fn changes_gives_what_happened_after_a_number() {
    let w = world();
    let slayer = w.slayer();
    let since = w.last_change();
    let comment = Verb::Comment {
        bead: w.one.clone(),
        text: "A word.".to_owned(),
    };
    let Ok(Reply::Posted { mail }) = w.call(&slayer, comment) else {
        panic!("no comment");
    };
    let after = Verb::Changes {
        since,
        bead: None,
        limit: None,
    };
    let Ok(Reply::Changes { total, changes, .. }) = w.call(&slayer, after) else {
        panic!("no changes");
    };
    assert_eq!(total, 1);
    assert_eq!(changes[0].seq, mail);
    assert_eq!(changes[0].actor, Actor::Slayer);
    assert_eq!(changes[0].at, t(1));
    let all = Verb::Changes {
        since: ChangeSeq(0),
        bead: None,
        limit: Some(2),
    };
    let Ok(Reply::Changes { total, changes, .. }) = w.call(&slayer, all) else {
        panic!("no changes");
    };
    assert_eq!(total as usize, w.changes().len());
    assert_eq!(changes.len(), 2);
}

/// What a client that begins to follow asks first: where it stands now.
#[test]
fn changes_names_the_last_one_whatever_was_asked_for() {
    let w = world();
    let slayer = w.slayer();
    let ask = |since, bead: Option<&BeadId>, limit| {
        let bead = bead.cloned();
        match w.call(&slayer, Verb::Changes { since, bead, limit }) {
            Ok(Reply::Changes { last, changes, .. }) => (last, changes.len()),
            other => panic!("no changes: {other:?}"),
        }
    };
    let last = w.last_change();
    assert_eq!(ask(ChangeSeq(0), None, Some(0)), (last, 0));
    assert_eq!(ask(last, None, None), (last, 0));
    assert_eq!(ask(ChangeSeq(0), Some(&w.tracker), Some(1)), (last, 1));
    // A number that is still to come: the answer says there is less.
    assert_eq!(ask(ChangeSeq(last.0 + 7), None, None), (last, 0));
}

#[test]
fn changes_of_one_bead_are_its_history() {
    let w = world();
    let slayer = w.slayer();
    let label = Verb::LabelAdd {
        bead: w.one.clone(),
        label: "parser".to_owned(),
    };
    w.call(&slayer, label).unwrap();
    let of = |bead: &BeadId| Verb::Changes {
        since: ChangeSeq(0),
        bead: Some(bead.clone()),
        limit: None,
    };
    let Ok(Reply::Changes { total, changes, .. }) = w.call(&slayer, of(&w.one)) else {
        panic!("no changes");
    };
    let all = w.changes().into_iter();
    let own: Vec<_> = all.filter(|change| change.bead == w.one).collect();
    assert_eq!(changes, own);
    assert_eq!(total as usize, own.len());
    assert!(own.len() >= 2 && own.len() < w.changes().len());
    // A bead nobody knows has no history: that is an error, not silence.
    assert_eq!(
        w.refused(&slayer, of(&parsed("nowhere-1"))),
        ErrorCode::NotFound
    );
}

#[test]
fn list_says_what_steering_makes_of_every_bead_when_it_is_asked() {
    let w = world();
    let slayer = w.slayer();
    let dep = Verb::DepAdd {
        bead: w.two.clone(),
        on: w.one.clone(),
    };
    w.call(&slayer, dep).unwrap();
    w.steer(&slayer, Action::Hold, &w.one);
    let (_, plain) = list(&w, &slayer, all(None));
    assert!(plain.iter().all(|row| row.steering.is_none()));

    let mut asked = all(None);
    if let Verb::List { steering, .. } = &mut asked {
        *steering = true;
    }
    let (_, beads) = list(&w, &slayer, asked);
    assert_eq!(beads.len(), 4);
    for row in &beads {
        // Word for word what the bead alone is explained as.
        let bead = row.id.clone();
        let Ok(Reply::Steering(alone)) = w.call(&slayer, Verb::ExplainSteering { bead }) else {
            panic!("no explanation");
        };
        assert_eq!(row.steering.as_ref(), Some(&*alone), "{}", row.id);
    }
    let of = |bead: &BeadId| {
        let row = beads.iter().find(|row| row.id == *bead);
        row.and_then(|row| row.steering.clone()).expect("a row")
    };
    assert!(of(&w.mission).would_run);
    assert_eq!(of(&w.one).hold, Some(w.one.clone()));
    assert_eq!(of(&w.two).blocked_by, std::slice::from_ref(&w.one));
    assert!(!of(&w.tracker).go_in_effect);
}

/// Puts a label on `one`, as the Slayer.
fn label(w: &World, label: &str) -> Result<Reply, maykr_api::ApiError> {
    let add = Verb::LabelAdd {
        bead: w.one.clone(),
        label: label.to_owned(),
    };
    w.call(&w.slayer(), add)
}

fn unlabel(w: &World, label: &str) -> Result<Reply, maykr_api::ApiError> {
    let remove = Verb::LabelRemove {
        bead: w.one.clone(),
        label: label.to_owned(),
    };
    w.call(&w.slayer(), remove)
}

#[test]
fn an_unknown_or_a_second_tier_label_is_refused_where_it_is_put_on() {
    let w = world();
    assert!(changed(label(&w, "tier:budget")));
    // Again: nothing to do, and that is no error.
    assert!(!changed(label(&w, "tier:budget")));

    let second = label(&w, "tier:flagship").unwrap_err();

    assert_eq!(second.code, ErrorCode::BadRequest);
    let command = format!("`maykr label remove {} 'tier:budget'`", w.one);
    assert!(second.message.contains(&command), "{second}");
    // One that names no tier is refused for that, whatever else is there:
    // the one that counts stays on.
    let unknown = label(&w, "tier:huge").unwrap_err();
    assert_eq!(unknown.code, ErrorCode::BadRequest);
    let there_are = "tier:flagship, tier:balanced or tier:budget";
    assert!(unknown.message.contains(there_are), "{unknown}");
    // A label about anything else is none of this.
    assert!(changed(label(&w, "parser")));
    let labels = w.store().show(&w.one).unwrap().labels;
    assert_eq!(labels, ["parser", "tier:budget"].map(str::to_owned).into());

    // What the refusal says to do helps.
    assert!(changed(unlabel(&w, "tier:budget")));
    assert!(changed(label(&w, "tier:flagship")));
}

#[test]
fn a_tier_label_in_another_spelling_is_refused_and_not_kept_unread() {
    let w = world();
    for spelled in [
        "Tier:flagship",
        "TIER:budget",
        " tier:balanced",
        "tier:Flagship",
        "tier:budget ",
        "tier:",
    ] {
        let refused = label(&w, spelled).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadRequest, "{spelled:?}");
        assert!(refused.message.contains("tier:flagship"), "{refused}");
    }
    assert!(w.store().show(&w.one).unwrap().labels.is_empty());
}

#[test]
fn a_tier_label_nobody_can_read_is_taken_off_before_another_goes_on() {
    let w = world();
    // It came past the API, as from an import. A shell takes the command
    // the refusal names as it stands, whatever is in the label.
    let odd = "Tier:it's $(big)";
    let mut store = w.store();
    store.add_label(&Actor::Slayer, &w.one, odd, t(0)).unwrap();

    let refused = label(&w, "tier:budget").unwrap_err();

    assert_eq!(refused.code, ErrorCode::BadRequest);
    let command = format!("`maykr label remove {} 'Tier:it'\\''s $(big)'`", w.one);
    assert!(refused.message.contains(&command), "{refused}");
    // It keeps no other label out.
    assert!(changed(label(&w, "parser")));
    assert!(changed(unlabel(&w, odd)));
    assert!(changed(label(&w, "tier:budget")));
}

#[test]
fn a_session_creates_comments_labels_and_orders_as_its_seat() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let before = w.last_change();
    let create = Verb::Create {
        kind: BeadKind::Task,
        title: "Split out the parser".to_owned(),
        description: "It grew.".to_owned(),
        acceptance: "The check is green.".to_owned(),
        parent: Some(w.mission.clone()),
    };
    let Ok(Reply::Created { bead: new }) = w.call(&session, create) else {
        panic!("no bead");
    };
    let held = w.store().show(&new).unwrap();
    assert_eq!(held.description, "It grew.");
    assert_eq!(held.acceptance, "The check is green.");
    assert_eq!(held.parent, Some(w.mission.clone()));

    let label = |label: &str| Verb::LabelAdd {
        bead: new.clone(),
        label: label.to_owned(),
    };
    assert!(changed(w.call(&session, label("parser"))));
    // Again: nothing to do, and that is no error.
    assert!(!changed(w.call(&session, label("parser"))));
    let unlabel = Verb::LabelRemove {
        bead: new.clone(),
        label: "parser".to_owned(),
    };
    assert!(changed(w.call(&session, unlabel.clone())));
    assert!(!changed(w.call(&session, unlabel)));

    // Inside the approved Mission an agent orders the work.
    let dep = Verb::DepAdd {
        bead: new.clone(),
        on: w.two.clone(),
    };
    assert!(changed(w.call(&session, dep.clone())));
    assert!(!changed(w.call(&session, dep)));
    let cycle = Verb::DepAdd {
        bead: w.two.clone(),
        on: new.clone(),
    };
    assert_eq!(w.refused(&session, cycle), ErrorCode::Cycle);
    let undep = Verb::DepRemove {
        bead: new.clone(),
        on: w.two.clone(),
    };
    assert!(changed(w.call(&session, undep)));

    let mut note = update(&new);
    if let Verb::Update { set, title, .. } = &mut note {
        set.insert("note".to_owned(), "seen".to_owned());
        *title = Some("Split the parser out".to_owned());
    }
    assert!(changed(w.call(&session, note.clone())));
    assert!(!changed(w.call(&session, note)));
    let mut drop_note = update(&new);
    if let Verb::Update { unset, .. } = &mut drop_note {
        unset.push("note".to_owned());
    }
    assert!(changed(w.call(&session, drop_note)));
    let held = w.store().show(&new).unwrap();
    assert_eq!(held.title, "Split the parser out");
    assert_eq!(held.metadata.get("note"), None);

    // Every one of these writes is the seat's.
    let after: Vec<_> = w.changes().into_iter().filter(|c| c.seq > before).collect();
    assert!(after.len() >= 8, "{after:?}");
    for change in after {
        let own = matches!(&change.actor, Actor::Seat { seat, session: Some(_) } if *seat == sentinel(&w.one));
        assert!(own, "{change:?}");
    }
}

#[test]
fn the_write_guard_stands_behind_the_api() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let before = w.changes();
    // An agent does not close work, and does not rewrite what a go approved.
    let close = Verb::Close {
        bead: w.two.clone(),
    };
    assert_eq!(w.refused(&session, close), ErrorCode::Refused);
    let mut retitle = update(&w.mission);
    if let Verb::Update { title, .. } = &mut retitle {
        *title = Some("Ship something else".to_owned());
    }
    assert_eq!(w.refused(&session, retitle), ErrorCode::Refused);
    // Nor takes a bead out of the Inbox.
    let unmark = Verb::LabelRemove {
        bead: w.one.clone(),
        label: "inbox".to_owned(),
    };
    assert_eq!(w.refused(&session, unmark), ErrorCode::Refused);
    assert_eq!(w.changes(), before);
}

#[test]
fn closing_and_reopening_say_whether_they_changed_anything() {
    let w = world();
    let slayer = w.slayer();
    let close = |bead: &BeadId| Verb::Close { bead: bead.clone() };
    let reopen = |bead: &BeadId| Verb::Reopen { bead: bead.clone() };
    assert_eq!(
        w.refused(&slayer, close(&w.mission)),
        ErrorCode::OpenChildren
    );
    assert!(changed(w.call(&slayer, close(&w.one))));
    assert!(!changed(w.call(&slayer, close(&w.one))));
    assert!(changed(w.call(&slayer, reopen(&w.one))));
    assert!(!changed(w.call(&slayer, reopen(&w.one))));
    assert_eq!(w.store().show(&w.one).unwrap().state, BeadState::Open);
}

#[test]
fn an_assignment_by_the_slayer_wakes_the_seat() {
    let w = world();
    let seat = sentinel(&w.one);
    let assign = Verb::Assign {
        bead: w.one.clone(),
        seat: seat.clone(),
    };
    assert!(changed(w.call(&w.slayer(), assign.clone())));
    assert!(!changed(w.call(&w.slayer(), assign)));
    w.beat(t(2));
    assert!(w.running(&seat).is_some());
}

#[test]
fn only_the_coordinating_role_and_the_slayer_ask_for_a_landing() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let land = Verb::Land {
        bead: w.one.clone(),
        failed: None,
    };
    assert_eq!(w.refused(&session, land.clone()), ErrorCode::NotCoordinator);
    assert_eq!(w.refused(&slayer, land.clone()), ErrorCode::NoGreenVerdict);

    // The Sentinel offers a head, the gate judges it green.
    let head: CommitId = parsed(&"a".repeat(40));
    let report = maykr_core::Report::Done {
        head: Some(head.clone()),
    };
    w.call_at(&session, Verb::Report { report }, t(2)).unwrap();
    w.exit(&sentinel(&w.one));
    w.beat(t(3));
    w.projects.gate(&w.project).finish_all();
    w.beat(t(4));
    w.beat(t(4));
    // The coordinating role was woken for the verdict; it asks.
    let coordinator = w.session(&uac());
    w.call(&coordinator, Verb::Brief { summon: None }).unwrap();
    let ask = |at| match w.call_at(&coordinator, land.clone(), at) {
        Ok(Reply::Landing { bead, landing }) if bead == w.one => landing,
        other => panic!("no answer about the landing: {other:?}"),
    };
    let Landing::May(may) = ask(t(5)) else {
        panic!("it may land");
    };
    assert_eq!((&may.bead, &may.head), (&w.one, &head));
    // The daemon lands nothing. Who asked does, and asks again.
    let mut forge = w.projects.forge(&w.project);
    w.beat(t(5));
    assert_eq!(forge.landings(), []);
    assert_eq!(forge.land(&may, &mut || true), Ok(Put::Done));
    let landed = Landing::Landed {
        head: head.clone(),
        commit: forge.tip(),
    };
    assert_eq!(ask(t(6)), landed);
    let landings = forge.landings();
    assert_eq!(landings.len(), 1);
    assert_eq!((&landings[0].0, &landings[0].1), (&w.one, &head));
    w.beat(t(6));
    assert_eq!(w.store().show(&w.one).unwrap().state, BeadState::Closed);
    // Asked again, it says what is so.
    let again = w.call_at(&slayer, land, t(7));
    let landing = landed;
    let bead = w.one.clone();
    assert_eq!(again, Ok(Reply::Landing { bead, landing }));
}

#[test]
fn the_briefing_is_the_card_on_the_tracker_bead_with_its_age() {
    let w = world();
    let slayer = w.slayer();
    let Ok(Reply::Briefing(empty)) = w.call(&slayer, Verb::Briefing {}) else {
        panic!("no briefing");
    };
    assert_eq!(empty.tracker, Some(w.tracker.clone()));
    assert_eq!(
        (empty.text.clone(), empty.updated, empty.age_ms),
        (None, None, None)
    );

    let mut write = update(&w.tracker);
    if let Verb::Update { set, .. } = &mut write {
        set.insert(BRIEFING.to_owned(), "TLDR: two tasks open.".to_owned());
    }
    w.call_at(&slayer, write, t(10)).unwrap();
    let Ok(Reply::Briefing(card)) = w.call_at(&slayer, Verb::Briefing {}, t(70)) else {
        panic!("no briefing");
    };
    assert_eq!(card.project, w.project);
    assert_eq!(card.text.as_deref(), Some("TLDR: two tasks open."));
    assert_eq!(card.updated, Some(t(10)));
    assert_eq!(card.age_ms, Some(60_000));
}

#[test]
fn a_move_is_written_once_counted_and_refused_where_a_go_covers() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let create = |kind, title: &str| {
        let verb = Verb::Create {
            kind,
            title: title.to_owned(),
            description: String::new(),
            acceptance: String::new(),
            parent: None,
        };
        match w.call(&session, verb) {
            Ok(Reply::Created { bead }) => bead,
            other => panic!("no bead: {other:?}"),
        }
    };
    let plan = create(BeadKind::Epic, "A plan");
    let task = create(BeadKind::Task, "A task");
    let go_to = |bead: &BeadId, parent: Option<&BeadId>| Verb::Move {
        bead: bead.clone(),
        parent: parent.cloned(),
    };
    assert!(changed(w.call(&session, go_to(&task, Some(&plan)))));
    let moved = w.changes().pop().unwrap();
    assert_eq!(moved.bead, task);
    assert_eq!(moved.what.name().as_str(), "field_set");
    assert!(!changed(w.call(&session, go_to(&task, Some(&plan)))));
    let Ok(Reply::Bead(held)) = w.call(&session, Verb::Show { bead: plan.clone() }) else {
        panic!("no bead");
    };
    assert_eq!((held.children, held.children_open), (1, 1));

    let itself = go_to(&plan, Some(&task));
    assert_eq!(w.refused(&session, itself), ErrorCode::Cycle);
    let nowhere = go_to(&plan, Some(&parsed("nowhere-1")));
    assert_eq!(w.refused(&session, nowhere), ErrorCode::NotFound);
    for covered in [go_to(&task, Some(&w.mission)), go_to(&w.two, None)] {
        let refused = w.refused(&session, covered.clone());
        assert_eq!(refused, ErrorCode::Refused);
        assert!(changed(w.call(&slayer, covered)));
    }
}

#[test]
fn explain_steering_puts_intent_readiness_and_ownership_side_by_side() {
    let w = world();
    let slayer = w.slayer();
    let dep = Verb::DepAdd {
        bead: w.two.clone(),
        on: w.one.clone(),
    };
    w.call(&slayer, dep).unwrap();
    w.steer(&slayer, Action::Hold, &w.mission);
    let explain = Verb::ExplainSteering {
        bead: w.two.clone(),
    };
    let Ok(Reply::Steering(why)) = w.call(&slayer, explain) else {
        panic!("no explanation");
    };
    assert_eq!(why.bead, w.two);
    assert!(why.go_in_effect);
    assert_eq!(why.hold, Some(w.mission.clone()));
    assert_eq!(why.blocked_by, std::slice::from_ref(&w.one));
    assert_eq!(why.owner, None);
    assert!(!why.would_run);
}

#[test]
fn explain_rule_says_what_every_rule_makes_of_a_change() {
    let w = world();
    let slayer = w.slayer();
    let seat = sentinel(&w.one);
    let assign = Verb::Assign {
        bead: w.one.clone(),
        seat: seat.clone(),
    };
    w.call(&slayer, assign).unwrap();
    let change = w.last_change();
    let Ok(Reply::Rules(rules)) = w.call(&slayer, Verb::ExplainRule { change }) else {
        panic!("no explanation");
    };
    assert_eq!(rules.change.seq, change);
    assert_eq!(
        rules.change.what,
        ChangeKind::Assigned { seat: seat.clone() }
    );
    assert!(rules.go && rules.ready && !rules.hold);
    assert_eq!(rules.fired, 1);
    let fired: Vec<_> = rules
        .rules
        .iter()
        .filter(|r| r.reaction.is_some())
        .collect();
    assert_eq!(fired[0].rule.as_str(), "r4-assign");
    assert_eq!(fired[0].outcome, "fired");
    assert!(
        matches!(&fired[0].reaction, Some(Reaction::Summon { seat: woken, .. }) if *woken == seat)
    );
    let other = rules
        .rules
        .iter()
        .find(|r| r.rule.as_str() == "r1")
        .unwrap();
    assert_eq!(other.outcome, "not_fired");
    assert_eq!(other.why.as_deref(), Some("it reacts to another change"));

    // Under a hold the same change wakes nobody, and the answer says why.
    w.steer(&slayer, Action::Hold, &w.mission);
    let Ok(Reply::Rules(held)) = w.call(&slayer, Verb::ExplainRule { change }) else {
        panic!("no explanation");
    };
    assert!(held.hold);
    assert_eq!(held.fired, 0);
    // A number no change has.
    let none = Verb::ExplainRule {
        change: ChangeSeq(9999),
    };
    assert_eq!(w.refused(&slayer, none), ErrorCode::NoChange);
    let zero = Verb::ExplainRule {
        change: ChangeSeq(0),
    };
    assert_eq!(w.refused(&slayer, zero), ErrorCode::NoChange);
}
