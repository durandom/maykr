//! How a value is told in a report: how much goes when it is written over,
//! and nothing of what it holds.

use maykr_harness_files::shown::{declared, found};
use serde_json::{Value, json};

const LOGIN: &str = "NOT-A-REAL-LOGIN";

#[test]
fn a_table_or_a_list_that_is_written_over_says_how_much_of_it_stays() {
    let hook = |command: &str| json!({ "type": "command", "command": command });
    let stop = json!([{ "hooks": [hook(LOGIN)] }]);
    let hooks = json!({
        "Stop": stop,
        "PreToolUse": [
            { "matcher": "Bash", "hooks": [hook("a"), hook("b"), hook("b")] },
            { "matcher": "Edit", "hooks": [hook("c")] },
            // A group without a hook is still one that somebody wrote.
            { "matcher": "Read", "hooks": [] },
        ],
        "Notification": [],
    });
    let cases: Vec<(Value, Value, &str)> = vec![
        // What `hooks = {}` does: every command of every event goes.
        (
            hooks.clone(),
            json!({}),
            "a table of 3 with 6 entries: none stays",
        ),
        (
            hooks.clone(),
            json!(null),
            "a table of 3 with 6 entries: none stays",
        ),
        (
            hooks.clone(),
            json!({ "Stop": stop }),
            "a table of 3 with 6 entries: 1 stays",
        ),
        // One command of a group is another: the group is not the one it was.
        (
            hooks.clone(),
            json!({ "Stop": stop, "PreToolUse": [{ "matcher": "Bash", "hooks": [hook("a")] }] }),
            "a table of 3 with 6 entries: 1 stays",
        ),
        (
            json!({ "Stop": [] }),
            json!({}),
            "a table of 1 with 0 entries: none stays",
        ),
        (
            json!({ "a": { "b": LOGIN } }),
            json!({ "a": {} }),
            "a table of 1: none stays",
        ),
        (
            json!({ "a": [LOGIN, 1] }),
            json!({ "a": [1] }),
            "a table of 1 with 2 entries: 1 stays",
        ),
        (
            json!({ "a": [[LOGIN]] }),
            json!({}),
            "a table of 1: none stays",
        ),
        (json!({}), json!({ "a": 1 }), "a table of 0"),
        // A value that is another one does not stay either.
        (
            json!({ "type": "command", "command": LOGIN, "padding": 0 }),
            json!({ "type": "command", "command": "ours" }),
            "a table of 3: 1 stays",
        ),
        (
            json!({ "a": 1 }),
            json!({ "a": 1, "b": 2 }),
            "a table of 1: 1 stays",
        ),
        // Of the same item twice, one is wanted. Where it stands is no matter.
        (
            json!(["a", LOGIN, "b", "b"]),
            json!(["b", "a"]),
            "a list of 4: 2 stay",
        ),
        (json!(["a"]), json!("a"), "a list of 1: none stays"),
        (json!([]), json!(["a"]), "a list of 0"),
    ];
    for (there, wanted, says) in cases {
        assert_eq!(found(&there, &wanted), says, "{there} by {wanted}");
    }
}

#[test]
fn a_value_that_is_neither_stands_as_it_is() {
    for (value, says) in [
        (json!("x"), "\"x\""),
        (json!(1.5), "1.5"),
        (json!(false), "false"),
        (json!(null), "null"),
    ] {
        assert_eq!(declared(&value), says);
        assert_eq!(found(&value, &json!({})), says);
    }
    assert_eq!(declared(&json!({ "a": LOGIN })), "a table of 1");
    assert_eq!(declared(&json!([LOGIN, 2])), "a list of 2");
}
