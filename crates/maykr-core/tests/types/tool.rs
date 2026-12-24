use maykr_core::{Call, CheckReport, ParseError, Ran, ToolName, ToolVersion};

use crate::{json_rejected, json_round_trip, text_round_trip};

#[test]
fn a_tool_version_round_trips_as_the_tool_says_it() {
    for text in [
        "1.4.2",
        "2.1.357",
        "1.0.1-preview.2",
        "0.9_3+build7",
        "v2",
        "7",
    ] {
        text_round_trip::<ToolVersion>(text);
        json_round_trip(&text.parse::<ToolVersion>().unwrap());
    }
}

#[test]
fn a_tool_version_holds_nothing_a_path_could_be_built_from() {
    let what = "tool version";
    assert_eq!("".parse::<ToolVersion>(), Err(ParseError::Empty { what }));
    for (text, found) in [
        ("..", '.'),
        (".hidden", '.'),
        ("-rf", '-'),
        ("1/2", '/'),
        ("../1.4.2", '.'),
        ("1.4.2 ", ' '),
        ("1.4.2\n", '\n'),
        ("1;rm", ';'),
        ("$HOME", '$'),
        ("1~2", '~'),
    ] {
        assert_eq!(
            text.parse::<ToolVersion>(),
            Err(ParseError::BadChar { what, found }),
            "{text:?}"
        );
    }
    let longest = "1".repeat(64);
    text_round_trip::<ToolVersion>(&longest);
    assert_eq!(
        "1".repeat(65).parse::<ToolVersion>(),
        Err(ParseError::TooLong { what, max: 64 })
    );
    json_rejected::<ToolVersion>("\"../x\"");
}

#[test]
fn a_tool_name_is_a_slug() {
    for text in ["work-store", "mux", "harness"] {
        text_round_trip::<ToolName>(text);
    }
    assert!("Work Store".parse::<ToolName>().is_err());
}

#[test]
fn a_check_that_tried_nothing_has_not_passed() {
    let mut report = CheckReport::new();
    assert!(!report.passed());

    report.case("says its version", Ok(()));
    assert!(report.passed());
    assert_eq!(report.failures(), []);

    report.case("creates a store", Err("it hangs".to_owned()));
    assert!(!report.passed());
    let failures = report.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].name, "creates a store");
    assert_eq!(failures[0].failure.as_deref(), Some("it hangs"));
}

#[test]
fn what_varies_in_a_shell_call_is_an_argument_and_never_its_text() {
    let call = Call::sh("cat \"$1\"", &["/tmp/a b; rm -rf /"]);
    assert_eq!(call.program, "/bin/sh");
    assert_eq!(call.args, ["-c", "cat \"$1\"", "sh", "/tmp/a b; rm -rf /"]);
}

#[test]
fn a_command_says_what_it_wrote_first_on_its_error_stream() {
    let ran = |stdout: &str, stderr: &str| Ran {
        code: Some(1),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    };
    assert_eq!(
        ran("out\n", "\n  no such file \nmore").said(),
        "no such file"
    );
    assert_eq!(ran("only out\n", " \n").said(), "only out");
    assert_eq!(ran("", "").said(), "it said nothing");
    assert!(!ran("", "").ok());
}
