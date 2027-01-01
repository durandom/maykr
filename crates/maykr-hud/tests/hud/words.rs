//! The parts that are plain functions: the tree, the groups of the work,
//! and the words for a change and for an age.

use maykr_api::{BeadRow, SessionRow, ShownView, SteeringView, ToldView};
use maykr_core::{BeadId, BeadKind, BeadState, ChangeKind, SummonId};
use maykr_hud::tree::{self, Shown};
use maykr_hud::words::{ago, change, held, session, shown};
use maykr_hud::work::{Group, group};

use super::parsed;

fn row(id: &str, parent: Option<&str>) -> BeadRow {
    let id: BeadId = parsed(id);
    BeadRow {
        kind: BeadKind::Task,
        state: BeadState::Open,
        title: format!("title of {id}"),
        parent: parent.map(parsed),
        labels: Vec::new(),
        dependencies: Vec::new(),
        assigned: None,
        owner: None,
        steering: Some(SteeringView {
            bead: id.clone(),
            state: BeadState::Open,
            would_run: false,
            go_in_effect: false,
            go: "no go".to_owned(),
            hold: None,
            blocked_by: Vec::new(),
            owner: None,
        }),
        id,
    }
}

fn drawn(beads: &[BeadRow], shown: &Shown) -> Vec<String> {
    let lines = tree::lines(beads, shown);
    let lines = lines
        .iter()
        .map(|line| format!("{}{}", "-".repeat(line.depth), beads[line.at].id));
    lines.collect()
}

#[test]
fn every_bead_has_one_line_whatever_the_store_says_of_its_parent() {
    let beads = [
        row("v-3", Some("v-1")),
        row("v-1", None),
        row("v-2", Some("nowhere")),
        row("v-4", Some("v-3")),
        // Two that lie below one another.
        row("v-5", Some("v-6")),
        row("v-6", Some("v-5")),
    ];
    let lines = drawn(&beads, &Shown::default());
    assert_eq!(lines, ["v-1", "-v-3", "--v-4", "v-2", "v-5", "-v-6"]);
    let mut shown = Shown::default();
    shown.folded.insert(parsed("v-1"));
    assert_eq!(drawn(&beads, &shown), ["v-1", "v-2", "v-5", "-v-6"]);
}

#[test]
fn an_open_bead_below_a_closed_one_is_shown_with_its_way() {
    let mut beads = [row("v-1", None), row("v-2", Some("v-1")), row("v-3", None)];
    beads[0].state = BeadState::Closed;
    beads[2].state = BeadState::Closed;
    assert_eq!(drawn(&beads, &Shown::default()), ["v-1", "-v-2"]);
}

#[test]
fn a_bead_is_put_where_the_first_thing_in_its_way_is() {
    let with = |change: &dyn Fn(&mut BeadRow, &mut SteeringView)| {
        let mut bead = row("v-1", None);
        let mut steering = bead.steering.take().unwrap();
        change(&mut bead, &mut steering);
        bead.steering = Some(steering);
        group(&bead)
    };
    let owner = || Some(parsed("sentinel@maykr/v-1"));
    assert_eq!(with(&|_, _| {}), Some(Group::NoGo));
    assert_eq!(with(&|_, s| s.go_in_effect = true), Some(Group::Waits));
    let runs = |s: &mut SteeringView| (s.go_in_effect, s.would_run) = (true, true);
    assert_eq!(with(&|_, s| runs(s)), Some(Group::MayRun));
    let owned = with(&|b, s| {
        runs(s);
        b.owner = owner();
    });
    assert_eq!(owned, Some(Group::AtWork));
    let held = with(&|b, s| {
        b.owner = owner();
        s.hold = Some(parsed("v-1"));
    });
    assert_eq!(held, Some(Group::Held));
    assert_eq!(with(&|b, _| b.state = BeadState::Closed), None);
    assert_eq!(with(&|b, _| b.kind = BeadKind::Tracker), None);
    // Unknown is not "no go".
    let mut unknown = row("v-1", None);
    unknown.steering = None;
    assert_eq!(group(&unknown), None);
}

#[test]
fn an_age_is_said_in_its_largest_unit() {
    let of = |seconds: u64| {
        ago(maykr_core::Timestamp::from_unix_millis(1000), {
            maykr_core::Timestamp::from_unix_millis(1000 + seconds * 1000)
        })
    };
    assert_eq!(of(0), "0 s ago");
    assert_eq!(of(59), "59 s ago");
    assert_eq!(of(60), "1 min ago");
    assert_eq!(of(7199), "1 h ago");
    assert_eq!(of(200_000), "2 d ago");
}

#[test]
fn a_change_is_said_in_words() {
    let set = |field: &str, before: Option<&str>, after: Option<&str>| ChangeKind::FieldSet {
        field: field.to_owned(),
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
    };
    let label = "parser".to_owned();
    assert_eq!(
        change(&ChangeKind::LabelAdded { label }),
        "label parser added"
    );
    assert_eq!(
        change(&set("title", Some("Old"), Some("New"))),
        "title set to New"
    );
    assert_eq!(change(&set("title", Some("Old"), None)), "title removed");
    let long = change(&set("description", None, Some(&"ü".repeat(200))));
    assert_eq!(long, format!("description set to {}…", "ü".repeat(60)));
    let on = parsed("v-2");
    assert_eq!(change(&ChangeKind::DependencyAdded { on }), "waits for v-2");
    assert_eq!(change(&ChangeKind::LeaseExpired), "lease expired");
}

/// An app is said to have been asked, and never to show anything. A reason
/// comes from another program: it is one line, and nothing in it moves the
/// cursor.
#[test]
fn what_an_app_was_asked_is_said_in_one_line() {
    let asked = |apps: &[&str]| {
        let apps = apps.iter().map(|&app| app.to_owned()).collect();
        shown(&ShownView::Yes { apps })
    };
    assert_eq!(asked(&["laptop"]), "asked laptop to show it");
    assert_eq!(
        asked(&["laptop", "desk"]),
        "asked laptop and desk to show it"
    );
    assert_eq!(asked(&[]), "asked an app to show it");
    let why = "no tab\nhas this \u{1b}[31mlabel".to_owned();
    let says = shown(&ShownView::No { why });
    assert!(says.starts_with("not shown: no tab has this "), "{says:?}");
    assert!(!says.contains(char::is_control), "{says:?}");
}

/// What a mux says of a session that runs: what its program says, and the
/// dialog on its screen, each with its age in seconds.
fn runs(status: (&str, Option<u64>), dialog: (&str, Option<u64>)) -> SessionRow {
    let told = |(what, age): (&str, Option<u64>)| ToldView {
        what: what.to_owned(),
        source: "tool".to_owned(),
        age_ms: age.map(|age| age * 1000),
    };
    let summon: SummonId = parsed("41:r3-post:uac@maykr");
    SessionRow {
        seat: summon.seat().clone(),
        bead: parsed("v-1"),
        arena: parsed("ganymede"),
        state: "running".to_owned(),
        exit_code: None,
        waits: false,
        status: told(status),
        dialog: told(dialog),
        input: told(("unknown", None)),
        attached: told(("unknown", None)),
        problem: None,
        known: Default::default(),
        summon,
    }
}

#[test]
fn what_a_session_does_is_said_in_words() {
    for (status, says) in [
        ("working", "works"),
        ("idle", "is idle"),
        ("done", "is done"),
        ("error", "has failed"),
        ("blocked", "is blocked"),
        ("blocked_on_permission", "wants a permission"),
        ("blocked_on_question", "asks a question"),
        ("blocked_on_login", "wants a login"),
        // Not known is never "idle".
        ("unknown", "runs, says nothing"),
        // A daemon of a later version has a word this browser does not know.
        ("dreaming", "dreaming"),
    ] {
        for dialog in ["none", "unknown"] {
            let row = runs((status, None), (dialog, None));
            assert_eq!(session(&row), says, "{status}, {dialog}");
        }
    }
}

/// A dialog that covers the screen says more than what the program says.
#[test]
fn a_dialog_goes_before_what_the_program_says() {
    for (dialog, says) in [
        ("trust", "asks whether to trust its directory"),
        ("hook_review", "wants its hooks reviewed"),
        ("update", "offers an update"),
        ("permission", "wants a permission"),
        ("question", "asks a question"),
        ("surprise", "surprise"),
    ] {
        for status in ["unknown", "working", "blocked"] {
            let row = runs((status, None), (dialog, None));
            assert_eq!(session(&row), says, "{status}, {dialog}");
        }
    }
    // One nobody knows says nothing: what the program says is better.
    let row = runs(("blocked_on_question", None), ("unrecognized", None));
    assert_eq!(session(&row), "asks a question");
    let row = runs(("unknown", None), ("unrecognized", None));
    assert_eq!(session(&row), "shows a dialog nobody knows");
}

#[test]
fn a_session_that_does_not_run_says_how_it_is() {
    let with = |state: &str, code| {
        let mut row = runs(("unknown", None), ("unknown", None));
        state.clone_into(&mut row.state);
        row.exit_code = code;
        session(&row)
    };
    assert_eq!(with("exited", Some(1)), "exited with code 1");
    assert_eq!(with("exited", None), "exited");
    assert_eq!(with("absent", None), "gone since it was listed");
    assert_eq!(with("unknown", None), "nobody can tell");
    assert_eq!(with("paused", None), "paused");
}

/// For how long it has been so: as the daemon measures it when it says who
/// waits the longest.
#[test]
fn a_session_waits_as_long_as_its_dialog_or_its_program_says() {
    let of = |status, dialog| held(&runs(status, dialog));
    assert_eq!(
        of(("working", Some(12)), ("none", Some(900))).unwrap(),
        "12 s"
    );
    assert_eq!(
        of(("blocked", Some(12)), ("trust", Some(90))).unwrap(),
        "1 min"
    );
    assert_eq!(
        of(("blocked", Some(7200)), ("trust", Some(90))).unwrap(),
        "2 h"
    );
    assert_eq!(of(("unknown", None), ("trust", Some(90))).unwrap(), "1 min");
    assert_eq!(of(("unknown", None), ("unknown", None)), None);
}
