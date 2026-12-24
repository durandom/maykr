//! The contract of the Shipping facade (`maykr_core::Shipping`): what every
//! target of backups must do, the fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::shipping_contract!(|| Box::new(MyBench::new()));
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::{ProjectKey, ShipError, Shipping};

/// A target under test, and a way to take it away.
pub trait ShippingBench {
    fn target(&mut self) -> &mut dyn Shipping;

    /// From now on the target cannot be reached.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn ShippingBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Shipping contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box, whose target holds nothing.
        #[macro_export]
        macro_rules! shipping_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::shipping_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_new_target_holds_nothing,
    what_was_shipped_comes_back_as_it_was,
    shipping_a_copy_again_changes_nothing,
    another_copy_under_a_name_that_is_taken_is_refused,
    the_copies_of_a_project_are_listed_oldest_first_and_apart_from_other_projects,
    a_removed_copy_is_gone_and_removing_it_again_is_harmless,
    a_copy_that_is_not_there_cannot_be_fetched,
    a_copy_is_fetched_only_to_where_nothing_is,
    a_name_that_leads_elsewhere_is_refused,
    a_target_that_is_cut_off_says_so_at_every_verb,
];

/// Runs one case of the contract. Panics when the target breaks the
/// contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn ShippingBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Shipping contract has no case {name:?}");
    };
    case(bench);
}

/// A throwaway directory with copies to ship from and places to fetch to.
struct Desk(PathBuf);

impl Desk {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("v2-ship-desk-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// A copy as a store writes one: files, directories in directories, an
    /// empty file, an empty directory, bytes that are no text.
    fn copy(&self, name: &str, text: &str) -> PathBuf {
        let dir = self.path(name);
        fs::create_dir_all(dir.join("data/deep")).expect("directories");
        fs::create_dir_all(dir.join("empty")).expect("a directory");
        fs::write(dir.join("manifest"), text).expect("a file");
        fs::write(dir.join("data/deep/chunk"), [0u8, 159, 146, 150, 255]).expect("a file");
        fs::write(dir.join("data/none"), "").expect("a file");
        dir
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every file (with its bytes) and directory below `dir`, sorted.
pub fn tree(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_owned()];
    while let Some(at) = open.pop() {
        for entry in fs::read_dir(&at).expect("a directory").flatten() {
            let path = entry.path();
            let name = path.strip_prefix(dir).expect("below it").to_owned();
            if path.is_dir() {
                open.push(path);
                found.push((name, None));
            } else {
                found.push((name, Some(fs::read(&path).expect("a file"))));
            }
        }
    }
    found.sort();
    found
}

fn project(text: &str) -> ProjectKey {
    text.parse().expect("a project key")
}

const ONE: &str = "20261224T101500000Z";
const TWO: &str = "20261224T161500000Z";

fn a_new_target_holds_nothing(bench: &mut dyn ShippingBench) {
    assert_eq!(bench.target().held(&project("maykr")), Ok(Vec::new()));
    assert!(!bench.target().target().is_empty());
}

fn what_was_shipped_comes_back_as_it_was(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    let before = tree(&from);
    bench.target().ship(&maykr, ONE, &from).unwrap();
    assert_eq!(tree(&from), before, "shipping changed what it shipped");
    fs::remove_dir_all(&from).unwrap();
    let to = desk.path("back");
    bench.target().fetch(&maykr, ONE, &to).unwrap();
    assert_eq!(tree(&to), before);
}

fn shipping_a_copy_again_changes_nothing(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    bench.target().ship(&maykr, ONE, &from).unwrap();
    bench.target().ship(&maykr, ONE, &from).unwrap();
    assert_eq!(bench.target().held(&maykr), Ok(vec![ONE.to_owned()]));
}

fn another_copy_under_a_name_that_is_taken_is_refused(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let (one, other) = (desk.copy("one", "one"), desk.copy("other", "two"));
    bench.target().ship(&maykr, ONE, &one).unwrap();
    let refused = bench.target().ship(&maykr, ONE, &other);
    assert!(
        matches!(refused, Err(ShipError::Failed { .. })),
        "{refused:?}"
    );
    let to = desk.path("back");
    bench.target().fetch(&maykr, ONE, &to).unwrap();
    assert_eq!(tree(&to), tree(&one), "the first copy is as it was");
}

fn the_copies_of_a_project_are_listed_oldest_first_and_apart_from_other_projects(
    bench: &mut dyn ShippingBench,
) {
    let desk = Desk::new();
    let from = desk.copy("made", "one");
    let (maykr, other) = (project("maykr"), project("orrery"));
    bench.target().ship(&maykr, TWO, &from).unwrap();
    bench.target().ship(&maykr, ONE, &from).unwrap();
    bench.target().ship(&other, TWO, &from).unwrap();
    let held = bench.target().held(&maykr).unwrap();
    assert_eq!(held, [ONE, TWO]);
    assert_eq!(bench.target().held(&other).unwrap(), [TWO]);
}

fn a_removed_copy_is_gone_and_removing_it_again_is_harmless(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    bench.target().ship(&maykr, ONE, &from).unwrap();
    bench.target().ship(&maykr, TWO, &from).unwrap();
    bench.target().remove(&maykr, ONE).unwrap();
    bench.target().remove(&maykr, ONE).unwrap();
    assert_eq!(bench.target().held(&maykr).unwrap(), [TWO]);
}

fn a_copy_that_is_not_there_cannot_be_fetched(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let to = desk.path("back");
    let none = bench.target().fetch(&maykr, ONE, &to);
    assert!(matches!(none, Err(ShipError::NoCopy { .. })), "{none:?}");
    assert!(!to.exists());
}

fn a_copy_is_fetched_only_to_where_nothing_is(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    bench.target().ship(&maykr, ONE, &from).unwrap();
    let to = desk.copy("there", "already");
    let before = tree(&to);
    let refused = bench.target().fetch(&maykr, ONE, &to);
    assert!(
        matches!(refused, Err(ShipError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(tree(&to), before);
}

fn a_name_that_leads_elsewhere_is_refused(bench: &mut dyn ShippingBench) {
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    for name in ["", ".", "..", "../up", "a/b", "/abs", ".hidden", "a b"] {
        assert!(
            bench.target().ship(&maykr, name, &from).is_err(),
            "{name:?}"
        );
        assert!(bench.target().remove(&maykr, name).is_err(), "{name:?}");
        let to = desk.path("back");
        assert!(bench.target().fetch(&maykr, name, &to).is_err(), "{name:?}");
    }
    assert_eq!(bench.target().held(&maykr), Ok(Vec::new()));
}

fn a_target_that_is_cut_off_says_so_at_every_verb(bench: &mut dyn ShippingBench) {
    fn lost<T: std::fmt::Debug>(result: Result<T, ShipError>) {
        assert!(
            matches!(result, Err(ShipError::Unreachable { .. })),
            "{result:?}"
        );
    }
    let (desk, maykr) = (Desk::new(), project("maykr"));
    let from = desk.copy("made", "one");
    bench.target().ship(&maykr, ONE, &from).unwrap();
    bench.cut_off();
    lost(bench.target().held(&maykr));
    lost(bench.target().ship(&maykr, TWO, &from));
    lost(bench.target().remove(&maykr, ONE));
    lost(bench.target().fetch(&maykr, ONE, &desk.path("back")));
}
