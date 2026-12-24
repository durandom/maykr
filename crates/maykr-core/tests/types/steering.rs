use maykr_core::steering::{STEER_GO, STEER_HOLD, STEER_PREFIX, is_reserved_label};

#[test]
fn the_steering_labels_are_fixed() {
    assert_eq!(STEER_PREFIX, "steer:");
    assert_eq!(STEER_GO, "steer:go");
    assert_eq!(STEER_HOLD, "steer:hold");
}

#[test]
fn go_and_hold_are_reserved() {
    assert!(is_reserved_label(STEER_GO));
    assert!(is_reserved_label(STEER_HOLD));
}

#[test]
fn the_whole_namespace_is_reserved_not_only_the_known_labels() {
    assert!(is_reserved_label("steer:"));
    assert!(is_reserved_label("steer:anything-added-later"));
    assert!(is_reserved_label("steer:go:now"));
}

#[test]
fn another_case_or_leading_blanks_do_not_leave_the_namespace() {
    assert!(is_reserved_label("STEER:GO"));
    assert!(is_reserved_label("Steer:hold"));
    assert!(is_reserved_label(" steer:go"));
    assert!(is_reserved_label("\tsteer:go"));
}

#[test]
fn other_labels_are_not_reserved() {
    for label in [
        "",
        "inbox",
        "steer",
        "steering",
        "steer-go",
        "xsteer:go",
        "to:steer:go",
        "stéer:go",
    ] {
        assert!(!is_reserved_label(label), "{label:?}");
    }
}
