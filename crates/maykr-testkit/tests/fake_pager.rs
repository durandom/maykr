//! The in-memory pager passes the contract of the Pager facade, and gives a
//! test the handles a real pager has no verbs for.

use maykr_core::{Incident, IncidentStatus, Pager, PagerError};
use maykr_testkit::{FakePager, FakePagerBench};

maykr_testkit::pager_contract!(|| Box::new(FakePagerBench::new()));

#[test]
fn a_clone_is_a_handle_to_the_same_pager_and_trouble_can_be_undone() {
    let kept = FakePager::new();
    let given: Box<dyn Pager> = Box::new(kept.clone());
    let incident = FakePager::sample("QTEST01", IncidentStatus::Triggered);
    kept.put(incident.clone());

    let refused = PagerError::KeyRefused {
        reason: "the test took it away".to_owned(),
    };
    kept.fail_with(Some(refused.clone()));
    assert_eq!(given.open(), Err(refused));
    kept.fail_with(None);

    assert_eq!(given.open(), Ok(vec![incident]));
    assert_eq!(kept.looks(), 2, "every look is counted");
}

#[test]
fn one_incident_alone_can_be_kept_from_an_answer_or_forgotten() {
    let pager = FakePager::new();
    let [one, two] = ["QTEST01", "QTEST02"].map(|id| {
        let incident = FakePager::sample(id, IncidentStatus::Resolved);
        pager.put(incident.clone());
        incident
    });

    pager.fail_for(&one.id);
    assert!(pager.incident(&one.id).is_err());
    assert_eq!(pager.incident(&two.id), Ok(Some(two.clone())));
    pager.forget(&two.id);
    assert_eq!(pager.incident(&two.id), Ok(None::<Incident>));

    assert_eq!(pager.asked(), [one.id, two.id.clone(), two.id]);
}
