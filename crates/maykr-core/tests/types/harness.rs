//! The words of the Harness facade.

use maykr_core::harness::May;

use crate::{json_rejected, json_round_trip, text_round_trip};

#[test]
fn permissions_are_words() {
    for word in ["read", "write", "shell", "web"] {
        text_round_trip::<May>(word);
    }
    assert_eq!(json_round_trip(&May::Shell), r#""shell""#);
    assert!(json_rejected::<May>(r#""all""#).contains("is not a permission of a role"));
}
