//! What the daemon writes down of the pager, by itself and not at the
//! request of anybody.

use std::collections::BTreeMap;

use maykr_api::{ErrorCode, Projects, Verb};
use maykr_core::protocol::ALARM;
use maykr_core::{BeadStore, IncidentStatus, ProjectKey};
use maykr_engine::Alarmed;
use maykr_testkit::FakePager;

use super::{parsed, t, uac, world};

#[test]
fn an_incident_is_filed_in_the_project_it_is_given_for_and_wakes_its_coordinating_role() {
    let w = world();
    let other: ProjectKey = parsed("orrery");
    w.projects.clone().add(&other).unwrap();
    let incident = FakePager::sample("QTEST01", IncidentStatus::Triggered);
    let mut api = w.api();

    let filed = api.alarm(&w.project, &incident, t(2)).unwrap();

    let Alarmed::Rang { bead } = filed else {
        panic!("it rings: {filed:?}");
    };
    assert!(w.store().show(&bead).unwrap().labels.contains(ALARM));
    // Read back per Project: only one has it.
    assert_eq!(api.open_alarms(&w.project), Ok(vec![incident.id]));
    assert_eq!(api.open_alarms(&other), Ok(vec![]));
    w.beat(t(3));
    let summon = w.running(&uac()).expect("a session");
    assert_eq!(summon.rule().as_str(), "alarm");
}

#[test]
fn a_project_that_is_not_there_takes_no_incident() {
    let w = world();
    let nowhere: ProjectKey = parsed("no-such-project");
    let incident = FakePager::sample("QTEST01", IncidentStatus::Triggered);
    let refused = w.api().alarm(&nowhere, &incident, t(2)).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NoProject);
    let refused = w.api().open_alarms(&nowhere).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NoProject);
}

#[test]
fn a_session_that_touches_the_marks_of_an_alarm_is_refused() {
    let w = world();
    let incident = FakePager::sample("QTEST01", IncidentStatus::Triggered);
    let filed = w.api().alarm(&w.project, &incident, t(2)).unwrap();
    let Alarmed::Rang { bead } = filed else {
        panic!("it rings: {filed:?}");
    };
    w.beat(t(3));
    let coordinator = w.session(&uac());
    let before = w.last_change();

    let update = |set: &[(&str, &str)], unset: &[&str]| Verb::Update {
        bead: bead.clone(),
        title: None,
        description: None,
        acceptance: None,
        set: BTreeMap::from_iter(set.iter().map(|(k, v)| (k.to_string(), v.to_string()))),
        unset: unset.iter().map(ToString::to_string).collect(),
    };
    let label = ALARM.to_owned();
    let tries = [
        update(&[("alarm.rang", "now")], &[]),
        update(&[], &["alarm.id"]),
        Verb::LabelRemove {
            bead: bead.clone(),
            label: label.clone(),
        },
        Verb::LabelAdd {
            bead: w.one.clone(),
            label,
        },
    ];
    for verb in tries {
        assert_eq!(w.refused(&coordinator, verb), ErrorCode::Refused);
    }
    assert_eq!(w.last_change(), before, "nothing is written");
    // What it knows of the incident it may write down.
    let known = update(&[("cause", "the log of the mail host")], &[]);
    w.call(&coordinator, known).unwrap();
}
