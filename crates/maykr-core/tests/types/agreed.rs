use maykr_core::agreed::{MARK, fingerprint};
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
