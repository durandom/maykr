//! The history: who did what, when and with which words, over one Project
//! or over all of them.

use std::collections::BTreeSet;

use maykr_api::wire::request_line;
use maykr_api::{
    ApiError, Credentials, EntryView, Envelope, ErrorCode, Reply, Request, Since, Verb,
};
use maykr_core::{
    Actor, BeadId, BeadKind, BeadStore, Change, ChangeKind, ChangeName, ChangeSeq, ProjectKey,
    Report, SeatAddress, Timestamp,
};

use super::{World, api_over, empty, login, parsed, sentinel, t, uac, world};

/// What a test asks the history for.
#[derive(Debug, Clone, Default)]
struct Look {
    bead: Option<BeadId>,
    who: Option<Actor>,
    since: Option<Since>,
    limit: Option<u32>,
}

impl Look {
    fn verb(self) -> Verb {
        Verb::History {
            bead: self.bead,
            who: self.who,
            since: self.since,
            limit: self.limit,
        }
    }
}

/// The entries of a reply, and how many there are whatever the limit.
fn entries(reply: Result<Reply, ApiError>) -> (u32, Vec<EntryView>) {
    match reply {
        Ok(Reply::History { total, entries }) => (total, entries),
        other => panic!("no history: {other:?}"),
    }
}

/// What the history gives at second 100.
fn found(w: &World, who: &Credentials, look: Look) -> Vec<EntryView> {
    let (total, entries) = entries(w.call_at(who, look.verb(), t(100)));
    assert_eq!(total as usize, entries.len());
    entries
}

/// One call about a Project that is named.
fn in_project(w: &World, who: &Credentials, project: &str) -> Result<Reply, ApiError> {
    let request = Request::new(Look::default().verb()).in_project(parsed(project));
    w.api().handle(&request, who, t(100)).into_result()
}

fn add_project(w: &World, project: &str, at: Timestamp) -> ProjectKey {
    let project: ProjectKey = parsed(project);
    let add = Verb::ProjectAdd {
        project: project.clone(),
    };
    w.call_at(&w.slayer(), add, at).expect("a second project");
    project
}

fn comment(w: &World, who: &Credentials, bead: &BeadId, text: &str, at: Timestamp) {
    let bead = bead.clone();
    let text = text.to_owned();
    w.call_at(who, Verb::Comment { bead, text }, at)
        .expect("a comment");
}

fn post(w: &World, who: &Credentials, to: SeatAddress, about: &BeadId, text: &str) {
    let post = Verb::Post {
        to,
        about: Some(about.clone()),
        text: text.to_owned(),
    };
    w.call(who, post).expect("a post");
}

/// A seat, whichever session fills it.
fn whoever_fills(seat: SeatAddress) -> Actor {
    let session = None;
    Actor::Seat { seat, session }
}

fn changes(entries: Vec<EntryView>) -> Vec<Change> {
    entries.into_iter().map(|entry| entry.change).collect()
}

fn texts(entries: &[EntryView]) -> Vec<&str> {
    let texts = entries.iter().filter_map(|entry| entry.text.as_deref());
    texts.collect()
}

fn kinds(entries: &[EntryView]) -> Vec<ChangeName> {
    let kinds = entries.iter().map(|entry| entry.change.what.name());
    kinds.collect()
}

#[test]
fn the_slayer_who_names_no_project_gets_all_of_them() {
    let w = world();
    let slayer = w.slayer();
    comment(&w, &slayer, &w.one, "Later than the other.", t(6));
    let other = add_project(&w, "other", t(5));
    let elsewhere = w.projects.store(&other).changes_since(ChangeSeq(0));
    let elsewhere = elsewhere.expect("changes");

    let all = found(&w, &slayer, Look::default());
    assert_eq!(all.len(), w.changes().len() + elsewhere.len());
    // Oldest first over both, not one Project after the other.
    let times: Vec<Timestamp> = all.iter().map(|entry| entry.change.at).collect();
    assert!(times.is_sorted(), "{times:?}");
    let last = &all[all.len() - 2..];
    assert_eq!((&last[0].project, &last[1].project), (&other, &w.project));
    // A change is given as it is.
    assert_eq!(Some(&last[1].change), w.changes().last());
    assert_eq!(last[1].text.as_deref(), Some("Later than the other."));

    // One that is named is the only one, and it must be there.
    let (_, named) = entries(in_project(&w, &slayer, "other"));
    assert_eq!(changes(named), elsewhere);
    let error = in_project(&w, &slayer, "nowhere").unwrap_err();
    assert_eq!(error.code, ErrorCode::NoProject);
}

#[test]
fn what_was_done_at_one_moment_stands_by_project_and_then_by_number() {
    let w = world();
    let slayer = w.slayer();
    // Its key comes before `maykr`, and it was added later. More is done at
    // the one moment than a sort leaves in its order by chance.
    let early = add_project(&w, "early", t(7));
    let (mut there, mut here) = (w.projects.store(&early), w.store());
    let made = there.changes_since(ChangeSeq(0)).expect("changes");
    let tracker = made[0].bead.clone();
    for n in 0..40 {
        let text = format!("The comment {n}.");
        let said = there.comment(&Actor::Slayer, &tracker, None, &text, t(7));
        said.expect("a comment");
        let said = here.comment(&Actor::Slayer, &w.one, None, &text, t(7));
        said.expect("a comment");
    }

    let all = found(&w, &slayer, Look::default());
    let at_once = all.iter().filter(|entry| entry.change.at == t(7));
    let at_once: Vec<(&ProjectKey, ChangeSeq)> = at_once
        .map(|entry| (&entry.project, entry.change.seq))
        .collect();
    assert!(at_once.len() > 80, "{at_once:?}");
    assert_eq!(at_once[0].0, &early);
    assert_eq!(at_once[at_once.len() - 1].0, &w.project);
    assert!(at_once.is_sorted(), "{at_once:?}");
}

#[test]
fn without_a_project_the_history_is_empty() {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, t(0));
    let ask = Request::new(Look::default().verb());
    let reply = api.handle(&ask, &slayer, t(1)).into_result();
    assert_eq!(entries(reply), (0, vec![]));
}

#[test]
fn a_session_sees_its_own_project_and_no_other() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    add_project(&w, "other", t(1));
    let own = found(&w, &session, Look::default());
    assert!(own.iter().all(|entry| entry.project == w.project));
    // Many were made at one moment: they stay in the order of numbers.
    assert_eq!(changes(own), w.changes());
    let error = in_project(&w, &session, "other").unwrap_err();
    assert_eq!(error.code, ErrorCode::OtherProject);
}

#[test]
fn every_filter_must_hold_and_since_is_inclusive() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    comment(&w, &slayer, &w.one, "slayer, one, 10", t(10));
    comment(&w, &slayer, &w.two, "slayer, two, 20", t(20));
    comment(&w, &session, &w.one, "sentinel, one, 20", t(20));
    comment(&w, &slayer, &w.one, "slayer, one, 30", t(30));
    // Asked at second 30, for what was said since the first comment.
    let said = |bead: Option<&BeadId>, who: Option<Actor>, since: Option<Since>| {
        let look = Look {
            bead: bead.cloned(),
            who,
            since: since.or(Some(Since::Moment { at: t(10) })),
            limit: None,
        };
        let (_, entries) = entries(w.call_at(&slayer, look.verb(), t(30)));
        let texts = texts(&entries);
        texts.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let everything = [
        "slayer, one, 10",
        "slayer, two, 20",
        "sentinel, one, 20",
        "slayer, one, 30",
    ];
    assert_eq!(said(None, None, None), everything);

    // What happened at the very moment is in it, for both ways to say when.
    let at_20 = Some(Since::Moment { at: t(20) });
    assert_eq!(said(None, None, at_20), everything[1..]);
    let ten_seconds = Some(Since::Span { millis: 10_000 });
    assert_eq!(said(None, None, ten_seconds), everything[1..]);
    let less = Some(Since::Span { millis: 9_999 });
    assert_eq!(said(None, None, less), everything[3..]);
    // Longer ago than the clock can say is from the beginning.
    let ever = Some(Since::Span { millis: u64::MAX });
    assert!(said(None, None, ever).ends_with(&everything.map(str::to_owned)));

    // Two filters, and then all three: each of them leaves something out.
    let one = Some(&w.one);
    let by = || Some(Actor::Slayer);
    assert_eq!(said(one, by(), None), [everything[0], everything[3]]);
    assert_eq!(said(one, None, at_20), everything[2..]);
    assert_eq!(said(None, by(), at_20), [everything[1], everything[3]]);
    assert_eq!(said(one, by(), at_20), everything[3..]);
}

#[test]
fn a_bead_stands_for_everything_below_it() {
    let w = world();
    let slayer = w.slayer();
    let create = Verb::Create {
        kind: BeadKind::Task,
        title: "A part of the first".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: Some(w.one.clone()),
    };
    let Ok(Reply::Created { bead: part }) = w.call(&slayer, create) else {
        panic!("no bead");
    };
    let look = |bead: &BeadId| Look {
        bead: Some(bead.clone()),
        ..Look::default()
    };
    let beads = |top: &BeadId| -> BTreeSet<BeadId> {
        let found = found(&w, &slayer, look(top)).into_iter();
        found.map(|entry| entry.change.bead).collect()
    };
    let set = |beads: &[&BeadId]| -> BTreeSet<BeadId> { beads.iter().copied().cloned().collect() };
    assert_eq!(
        beads(&w.mission),
        set(&[&w.mission, &w.one, &w.two, &part]),
        "and not the tracker"
    );
    assert_eq!(beads(&w.one), set(&[&w.one, &part]));

    // The Slayer need not say in which Project the bead is.
    add_project(&w, "other", t(2));
    assert_eq!(beads(&w.one), set(&[&w.one, &part]));
    // One that is in none is no empty answer.
    let error = w.call(&slayer, look(&parsed("bead-99")).verb());
    let error = error.expect_err("there is no such bead");
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(error.message.contains("bead-99"), "{error}");
}

#[test]
fn who_finds_what_a_seat_did_and_the_mail_to_it() {
    let w = world();
    let slayer = w.slayer();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    post(&w, &slayer, seat.clone(), &w.one, "Mind the tests.");
    comment(&w, &slayer, &w.one, "A word to nobody.", t(1));
    post(&w, &session, uac(), &w.one, "It is built.");
    let report = Report::GaveUp {
        reason: "The host is gone.".to_owned(),
    };
    w.call(&session, Verb::Report { report }).unwrap();

    let by = |who: Actor| {
        let look = Look {
            who: Some(who),
            ..Look::default()
        };
        found(&w, &slayer, look)
    };
    // The bead was handed to it, it claimed it, had mail, wrote mail, and
    // its session ended.
    let of_the_seat = by(whoever_fills(seat.clone()));
    assert_eq!(
        kinds(&of_the_seat),
        [
            ChangeName::Assigned,
            ChangeName::Claimed,
            ChangeName::CommentAdded,
            ChangeName::CommentAdded,
            ChangeName::SessionEnded,
        ]
    );
    assert_eq!(texts(&of_the_seat), ["Mind the tests.", "It is built."]);
    // A seat nobody fills is found by what names it, whoever wrote that.
    let claimed = w
        .store()
        .claim(&Actor::Slayer, &w.two, &uac(), t(900), t(1));
    claimed.expect("a claim");
    let of_the_other = by(whoever_fills(uac()));
    let named = [ChangeName::CommentAdded, ChangeName::Claimed];
    assert_eq!(kinds(&of_the_other), named);
    assert_eq!(texts(&of_the_other), ["It is built."]);

    // With its session, as an entry names it: what that run did alone.
    let run = of_the_seat[3].change.actor.clone();
    assert_ne!(run, whoever_fills(seat), "an entry names the session");
    let of_the_run = by(run.clone());
    assert!(of_the_run.iter().all(|entry| entry.change.actor == run));
    assert_eq!(texts(&of_the_run), ["It is built."]);

    // Nothing names the Slayer or the daemon: what they did, and no more.
    for who in [Actor::Slayer, Actor::Daemon] {
        let done = by(who.clone());
        assert!(!done.is_empty(), "{who}");
        assert!(done.iter().all(|entry| entry.change.actor == who));
    }
}

#[test]
fn the_newest_are_given_oldest_first_with_the_total() {
    let w = world();
    let slayer = w.slayer();
    let all = found(&w, &slayer, Look::default());
    let newest = |limit: u32| {
        let look = Look {
            limit: Some(limit),
            ..Look::default()
        };
        entries(w.call(&slayer, look.verb()))
    };
    let total = u32::try_from(all.len()).unwrap();
    assert_eq!(newest(2), (total, all[all.len() - 2..].to_vec()));
    assert_eq!(newest(total), (total, all.clone()));
    assert_eq!(newest(total + 1), (total, all));
    assert_eq!(newest(0), (total, vec![]));
}

#[test]
fn a_project_that_cannot_be_read_fails_the_answer_and_is_named() {
    let w = world();
    let slayer = w.slayer();
    let other = add_project(&w, "other", t(1));
    let ask = || w.call(&slayer, Look::default().verb());
    assert!(ask().is_ok());

    // Its store is open and does not answer.
    w.projects.store(&other).make_unavailable();
    let error = ask().expect_err("a part must not pass for the whole");
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(error.message.contains("project other"), "{error}");
    // It cannot be opened at all.
    w.projects.make_unavailable(&other);
    let error = ask().expect_err("a part must not pass for the whole");
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(error.message.contains("project other"), "{error}");
    // Whoever asks about another one gets it.
    assert!(in_project(&w, &slayer, "maykr").is_ok());
}

#[test]
fn a_question_and_its_answer_are_in_the_history_with_their_texts() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned(), "break".to_owned()],
        recommendation: None,
    };
    let Ok(Reply::Asked { decision }) = w.call_at(&session, ask, t(2)) else {
        panic!("no decision");
    };
    let answer = Verb::Answer {
        decision: decision.clone(),
        option: Some("keep".to_owned()),
        text: Some("For a year.".to_owned()),
    };
    w.call_at(&slayer, answer, t(3)).unwrap();

    // It lies below the bead it is about.
    let look = Look {
        bead: Some(w.one.clone()),
        since: Some(Since::Moment { at: t(2) }),
        ..Look::default()
    };
    let entries = found(&w, &slayer, look);
    let asked = &entries[0];
    assert_eq!(asked.text.as_deref(), Some("Keep the old API?"));
    assert_eq!((&asked.change.bead, asked.change.at), (&decision, t(2)));
    let seat = sentinel(&w.one);
    assert!(
        matches!(&asked.change.actor, Actor::Seat { seat: by, session: Some(_) } if *by == seat),
        "{asked:?}"
    );
    let answered = |entry: &&EntryView| {
        let words = "keep\nFor a year.";
        matches!(&entry.change.what, ChangeKind::FieldSet { after: Some(after), .. } if after == words)
    };
    let answered = entries.iter().find(answered).expect("the answer");
    assert_eq!(
        (&answered.change.bead, answered.change.at),
        (&decision, t(3))
    );
    assert_eq!(answered.change.actor, Actor::Slayer);
}

#[test]
fn a_bead_is_in_the_history_with_the_title_it_was_made_with() {
    let w = world();
    let slayer = w.slayer();
    let edits = [
        (None, Some("Why, for the first time.")),
        (Some("Second title"), None),
        (Some("Third title"), Some("Why, for the second time.")),
    ];
    for (title, description) in edits {
        let update = Verb::Update {
            bead: w.one.clone(),
            title: title.map(str::to_owned),
            description: description.map(str::to_owned),
            acceptance: None,
            set: Default::default(),
            unset: Vec::new(),
        };
        w.call(&slayer, update).unwrap();
    }
    let made: Vec<EntryView> = found(&w, &slayer, Look::default())
        .into_iter()
        .filter(|entry| matches!(entry.change.what, ChangeKind::Created { .. }))
        .collect();
    let titles = [
        "maykr",
        "Ship the skeleton",
        "Add the workspace",
        "Add the check",
    ];
    assert_eq!(texts(&made), titles);
}

#[test]
fn a_time_goes_over_the_wire_with_its_type_and_an_actor_as_an_entry_names_it() {
    let ask = |since: Since, who: Actor| {
        let look = Look {
            bead: Some(parsed("maykr-7")),
            who: Some(who),
            since: Some(since),
            limit: Some(5),
        };
        let request = Request::new(look.verb());
        let token = None;
        request_line(&Envelope { token, request })
    };
    let line = |who: &str, since: &str| {
        let verb = format!(
            r#"{{"type":"history","bead":"maykr-7","who":{who},"since":{since},"limit":5}}"#
        );
        format!(r#"{{"request":{{"verb":{verb}}}}}"#)
    };
    let span = ask(Since::Span { millis: 7_200_000 }, Actor::Slayer);
    let wanted = r#"{"type":"span","millis":7200000}"#;
    assert_eq!(span, line(r#"{"type":"slayer"}"#, wanted));
    let run = Actor::Seat {
        seat: uac(),
        session: Some(parsed("s-7")),
    };
    let moment = ask(Since::Moment { at: t(0) }, run);
    let who = r#"{"type":"seat","seat":"uac@maykr","session":"s-7"}"#;
    let wanted = r#"{"type":"moment","at":1798000000000}"#;
    assert_eq!(moment, line(who, wanted));
}

#[test]
fn a_look_back_without_a_filter_goes_over_the_wire_as_its_name_alone() {
    let request = Request::new(Look::default().verb());
    let token = None;
    let envelope = Envelope { token, request };
    let bare = r#"{"request":{"verb":{"type":"history"}}}"#;
    assert_eq!(request_line(&envelope), bare);
    assert_eq!(serde_json::from_str::<Envelope>(bare).ok(), Some(envelope));
}
