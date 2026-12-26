//! The records of the onboarding sessions in files of the state tree.

mod scratch;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use maykr_core::onboarding::Onboardings;
use maykr_daemon::FileOnboardings;
use maykr_testkit::onboardings_contract::{OnboardingsBench, record};
use scratch::Scratch;

struct Bench {
    scratch: Scratch,
    kept: FileOnboardings,
}

fn dir(scratch: &Scratch) -> PathBuf {
    scratch.path().join("state/onboarding")
}

impl Bench {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let kept = FileOnboardings::new(dir(&scratch));
        Self { scratch, kept }
    }
}

impl OnboardingsBench for Bench {
    fn onboardings(&mut self) -> &mut dyn Onboardings {
        &mut self.kept
    }

    fn again(&self) -> Box<dyn Onboardings> {
        Box::new(FileOnboardings::new(dir(&self.scratch)))
    }
}

maykr_testkit::onboardings_contract!(|| Box::new(Bench::new("onboardings-contract")));

#[test]
fn a_record_is_a_file_of_its_key_for_the_daemons_user_alone() {
    let mut bench = Bench::new("onboardings-file");
    bench.kept.put(&record("widget")).expect("it is kept");

    let file = dir(&bench.scratch).join("widget.json");
    let mode = |path: &PathBuf| {
        fs::metadata(path)
            .expect("it is there")
            .permissions()
            .mode()
    };
    assert_eq!(mode(&file) & 0o777, 0o600);
    assert_eq!(mode(&dir(&bench.scratch)) & 0o777, 0o700);
    // When the last one goes, nothing of it stays but the empty directory.
    bench
        .kept
        .remove(&"widget".parse().unwrap())
        .expect("it goes");
    assert_eq!(fs::read_dir(dir(&bench.scratch)).unwrap().count(), 0);
}

#[test]
fn without_a_directory_nothing_is_kept_and_none_is_made_by_asking() {
    let bench = Bench::new("onboardings-none");
    assert_eq!(bench.kept.list(), Ok(Vec::new()));
    assert!(!dir(&bench.scratch).exists(), "a look made the directory");
}

#[test]
fn a_file_that_is_no_record_is_said_and_hides_no_other() {
    let mut bench = Bench::new("onboardings-odd");
    bench.kept.put(&record("widget")).expect("it is kept");
    fs::write(dir(&bench.scratch).join("gadget.json"), "{ not json").unwrap();
    // What is no record of a key is not read: a note, a file half written.
    fs::write(dir(&bench.scratch).join("README"), "notes").unwrap();
    fs::write(dir(&bench.scratch).join("widget.json.new"), "{").unwrap();

    let refused = bench.kept.list().expect_err("a record cannot be read");
    assert!(refused.contains("gadget.json"), "{refused}");
    assert!(refused.contains("maykr onboard close gadget"), "{refused}");
    // The one that cannot be read can still be removed, and then the rest
    // is there.
    bench
        .kept
        .remove(&"gadget".parse().unwrap())
        .expect("it goes");
    assert_eq!(bench.kept.list(), Ok(vec![record("widget")]));
}

#[test]
fn a_record_under_the_name_of_another_key_is_refused() {
    let mut bench = Bench::new("onboardings-name");
    bench.kept.put(&record("widget")).expect("it is kept");
    let file = dir(&bench.scratch).join("widget.json");
    fs::rename(&file, dir(&bench.scratch).join("gadget.json")).unwrap();

    let refused = bench.kept.list().expect_err("the file names another key");
    assert!(refused.contains("gadget.json"), "{refused}");
    assert!(refused.contains("widget"), "{refused}");
}
