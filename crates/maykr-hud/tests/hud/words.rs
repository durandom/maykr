//! The parts that are plain functions: the tree, the groups of the work,
//! and the words for a change and for an age.

use maykr_api::{BeadRow, SteeringView};
use maykr_core::{BeadId, BeadKind, BeadState, ChangeKind};
use maykr_hud::tree::{self, Shown};
use maykr_hud::words::{ago, change};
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
