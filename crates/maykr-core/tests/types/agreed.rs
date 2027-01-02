use maykr_core::agreed::{Agreed, MARK, fingerprint};
use maykr_core::steering::is_reserved_metadata;

#[test]
fn a_fingerprint_is_of_all_three_texts_and_the_same_in_every_build() {
    let of = fingerprint("A title", "Why", "When");
    assert_eq!(of, fingerprint("A title", "Why", "When"));
    assert_eq!(fingerprint("", "", ""), "81d23fd7003c2305");
    for other in [
        ("A titl", "eWhy", "When"),
        ("A title", "", "WhyWhen"),
        ("A title", "Why", "When."),
    ] {
        assert_ne!(of, fingerprint(other.0, other.1, other.2), "{other:?}");
    }
    // An agent may write it: it is no steering.
    assert!(!is_reserved_metadata(MARK));
}

#[test]
fn a_mark_fits_only_the_texts_it_was_made_of() {
    let mark = fingerprint("A title", "Why", "When");
    let says =
        |acceptance: &str, mark: Option<&str>| Agreed::of("A title", "Why", acceptance, mark);
    assert_eq!(says("When", Some(&mark)), Agreed::Yes);
    assert_eq!(says("When.", Some(&mark)), Agreed::Changed);
    assert_eq!(says("When", None), Agreed::No);
}

#[test]
fn a_mission_is_agreed_to_with_every_open_task_below_it() {
    use Agreed::{Changed, No, Unread, Yes};
    assert_eq!(Yes.with_below([]), Yes);
    assert_eq!(Yes.with_below([Yes, Yes]), Yes);
    assert_eq!(Yes.with_below([Yes, No]), No);
    assert_eq!(Yes.with_below([No, Unread]), Unread);
    assert_eq!(Yes.with_below([No, Unread, Changed]), Changed);
    // Its own mark comes first.
    for own in [No, Changed, Unread] {
        assert_eq!(own.with_below([Yes, Changed]), own);
    }
}
