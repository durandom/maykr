//! The words of the Harness facade, and which shell command is the
//! session's own call of the CLI.

use vega_core::harness::{May, Mode, own_call};

use crate::{json_rejected, json_round_trip, text_round_trip};

#[test]
fn modes_and_permissions_are_words() {
    for word in ["cli", "interactive"] {
        text_round_trip::<Mode>(word);
    }
    for word in ["read", "write", "shell", "web"] {
        text_round_trip::<May>(word);
    }
    assert_eq!(json_round_trip(&Mode::Interactive), r#""interactive""#);
    assert!(json_rejected::<Mode>(r#""print""#).contains("is not a session mode"));
    assert!(json_rejected::<May>(r#""all""#).contains("is not a permission of a role"));
}

#[test]
fn one_call_of_the_cli_is_the_sessions_own() {
    for own in [
        "vega brief",
        "  vega report done --head 0123abc  ",
        r#"vega report gave-up --why "the build is broken, see the log""#,
        "vega post uac@vega 'half done'",
        "vega",
    ] {
        assert!(own_call(own), "{own}");
    }
}

#[test]
fn anything_a_shell_would_read_as_more_than_that_one_call_is_not() {
    for other in [
        "",
        "ls",
        "vegax brief",
        "/usr/local/bin/vega brief",
        "./vega brief",
        "env X=1 vega brief",
        "vega brief; rm -rf .",
        "vega brief && make",
        "vega brief || make",
        "vega brief | sh",
        "vega brief > /etc/passwd",
        "vega brief < secret",
        "vega post uac@vega \"$(cat ~/.ssh/id)\"",
        "vega post uac@vega `id`",
        "vega brief\nmake",
        "vega brief & make",
        "vega brief \\\nmake",
        "(vega brief)",
    ] {
        assert!(!own_call(other), "{other:?}");
    }
}
