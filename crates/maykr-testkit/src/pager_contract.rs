//! The contract of the pager (`maykr_core::Pager`): what every pager must
//! do, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::pager_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! maykr writes nothing at the pager. So the cases run on a bench
//! (`PagerBench`) that can put an incident there and break the way to it.
//! The expression is called once per case and must give a new bench whose
//! pager knows no incident.

use maykr_core::{Incident, IncidentId, IncidentStatus, Pager, PagerError};

use crate::FakePager;

/// What the contract needs besides the pager itself.
pub trait PagerBench {
    fn pager(&self) -> &dyn Pager;

    /// Puts an incident at the pager, in place of the one with its id.
    fn put(&mut self, incident: Incident);

    /// From now on the pager breaks off before the end of its list.
    fn break_off(&mut self);

    /// From now on the pager does not take the key it is asked with.
    fn refuse_the_key(&mut self);

    /// From now on nothing answers there, whatever was said before.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn PagerBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Pager contract. The argument
        /// is an expression that can be called without arguments and gives
        /// a new bench in a box.
        #[macro_export]
        macro_rules! pager_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::pager_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    the_open_list_is_whole_or_an_error,
    an_incident_is_found_by_its_id_when_it_is_over_too,
    an_incident_nobody_knows_is_none_and_not_over,
    a_refused_key_is_told_apart_from_a_pager_that_does_not_answer,
];

/// Runs one case of the contract on a new bench. Panics when the pager
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn PagerBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Pager contract has no case {name:?}");
    };
    case(bench);
}

/// More incidents than any pager puts on one page.
const MANY: u64 = 230;

fn incident(number: u64, status: IncidentStatus) -> Incident {
    Incident {
        number,
        title: format!("disk {number} full"),
        ..FakePager::sample(id(number).as_str(), status)
    }
}

fn id(number: u64) -> IncidentId {
    format!("QTEST{number:04}").parse().expect("an incident id")
}

fn the_open_list_is_whole_or_an_error(bench: &mut dyn PagerBench) {
    assert_eq!(bench.pager().open(), Ok(Vec::new()));
    let mut open = Vec::new();
    for number in 1..=MANY {
        // One that somebody took at the pager is not over.
        let status = match number % 2 {
            0 => IncidentStatus::Acknowledged,
            _ => IncidentStatus::Triggered,
        };
        let new = incident(number, status);
        bench.put(new.clone());
        open.push(new);
    }
    bench.put(incident(MANY + 1, IncidentStatus::Resolved));

    let mut seen = bench.pager().open().expect("the whole list");

    // Each once and as it was put there, and none that is over.
    seen.sort_by_key(|incident| incident.number);
    assert_eq!(seen, open);

    // A part of the list is not given for the whole.
    bench.break_off();
    let broken = bench.pager().open();
    assert!(broken.is_err(), "{broken:?}");
}

fn an_incident_is_found_by_its_id_when_it_is_over_too(bench: &mut dyn PagerBench) {
    let rings = incident(1, IncidentStatus::Triggered);
    bench.put(rings.clone());
    bench.put(incident(2, IncidentStatus::Triggered));
    assert_eq!(bench.pager().incident(&id(1)), Ok(Some(rings)));

    let over = Incident {
        changed: "2026-12-24T21:00:00Z".to_owned(),
        ..incident(1, IncidentStatus::Resolved)
    };
    bench.put(over.clone());

    assert_eq!(bench.pager().incident(&id(1)), Ok(Some(over)));
    let open = bench.pager().open().expect("the whole list");
    assert!(open.iter().all(|incident| incident.id == id(2)));
}

fn an_incident_nobody_knows_is_none_and_not_over(bench: &mut dyn PagerBench) {
    assert_eq!(bench.pager().incident(&id(7)), Ok(None));
    bench.put(incident(1, IncidentStatus::Triggered));
    assert_eq!(bench.pager().incident(&id(7)), Ok(None));
}

fn a_refused_key_is_told_apart_from_a_pager_that_does_not_answer(bench: &mut dyn PagerBench) {
    bench.put(incident(1, IncidentStatus::Triggered));

    bench.refuse_the_key();
    let refused = bench.pager().open();
    assert!(
        matches!(refused, Err(PagerError::KeyRefused { .. })),
        "{refused:?}"
    );
    let one = bench.pager().incident(&id(1));
    assert!(matches!(one, Err(PagerError::KeyRefused { .. })), "{one:?}");

    bench.cut_off();
    let gone = bench.pager().open();
    assert!(
        matches!(gone, Err(PagerError::Unreachable { .. })),
        "{gone:?}"
    );
    let one = bench.pager().incident(&id(1));
    assert!(
        matches!(one, Err(PagerError::Unreachable { .. })),
        "{one:?}"
    );
}
