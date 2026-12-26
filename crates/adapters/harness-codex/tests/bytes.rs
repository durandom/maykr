//! A key in a file that a person writes too, and no other byte of it.

mod support;

use maykr_core::harness_config::{Table, Value};
use maykr_harness_codex::toml_text::{Change, checked, printed, set, table_of};
use support::{SETTINGS, text};

fn change(path: &[&str], value: impl Into<Value>) -> Change {
    Change {
        path: path.iter().map(|name| (*name).to_owned()).collect(),
        value: value.into(),
    }
}

/// A change, the piece of `SETTINGS` it is about, and what stands there
/// afterwards. Every other byte is as it was.
fn cases() -> Vec<(Change, &'static str, &'static str)> {
    vec![
        // A value that is there: the blanks and the comment beside it stay.
        (
            change(&["model"], "x"),
            "\"gpt-6.1-sol\"          # the",
            "\"x\"          # the",
        ),
        (
            change(&["model_reasoning_effort"], "low"),
            "='high'",
            "=\"low\"",
        ),
        (
            change(&["approval_policy"], "never"),
            "   =   \"on-request\"",
            "   =   \"never\"",
        ),
        // One over several lines goes as a whole.
        (
            change(&["notify"], Value::Array(vec![])),
            "[\n    \"bell\",   # a list over\n    \"--quiet\",\n]",
            "[]",
        ),
        (change(&["tool_output_token_limit"], 5), "= 12_000", "= 5"),
        (
            change(&["tui", "theme"], "dracula"),
            "\"gruvbox-light\"",
            "\"dracula\"",
        ),
        (
            change(&["mcp_servers", "docs", "env", "TOKEN"], "none"),
            "\"SECRET\"",
            "\"none\"",
        ),
        (
            change(&["tui", "model_availability_nux", "gpt-6.1-sol"], 5),
            "\"gpt-6.1-sol\" = 4",
            "\"gpt-6.1-sol\" = 5",
        ),
        // One that is missing stands after the last value beside it.
        (
            change(&["check_for_update_on_startup"], false),
            "trust_level = \"trusted\"\n\"\"\"\n",
            "trust_level = \"trusted\"\n\"\"\"\ncheck_for_update_on_startup = false\n",
        ),
        (
            change(&["tui", "show_tooltips"], false),
            "# with a tab\n",
            "# with a tab\nshow_tooltips = false\n",
        ),
        (
            change(&["projects", "/a/first", "x y"], 1),
            "trust_level = 'untrusted'\n",
            "trust_level = 'untrusted'\n\"x y\" = 1\n",
        ),
        // A table that is made by names with dots gets one more of them.
        (
            change(&["mcp_servers", "docs", "env", "OTHER"], "x"),
            "startup_timeout_sec = 1e1\n",
            "startup_timeout_sec = 1e1\nenv.OTHER = \"x\"\n",
        ),
        (
            change(&["notice", "model_migrations", "a.b"], "c"),
            "= \"gpt-6.1-sol\"\n\n[[",
            "= \"gpt-6.1-sol\"\nmodel_migrations.\"a.b\" = \"c\"\n\n[[",
        ),
        // A table that is not there, or has no lines of its own, gets its
        // header at the end.
        (
            change(&["history", "persistence"], "none"),
            "path = \"/s/two\"\nenabled = true\n",
            "path = \"/s/two\"\nenabled = true\n\n[history]\npersistence = \"none\"\n",
        ),
        (
            change(&["tui", "effects", "deep er", "title"], false),
            "path = \"/s/two\"\nenabled = true\n",
            "path = \"/s/two\"\nenabled = true\n\n[tui.effects.\"deep er\"]\ntitle = false\n",
        ),
        (
            change(&["mcp_servers", "on"], true),
            "path = \"/s/two\"\nenabled = true\n",
            "path = \"/s/two\"\nenabled = true\n\n[mcp_servers]\non = true\n",
        ),
    ]
}

/// `SETTINGS`, and the same with one piece of it replaced.
fn replaced(was: &str, new: &str) -> String {
    assert_eq!(SETTINGS.matches(was).count(), 1, "{was:?} is one place");
    SETTINGS.replace(was, new)
}

#[test]
fn setting_a_key_changes_no_other_byte() {
    for (change, was, new) in cases() {
        let after = set(SETTINGS, std::slice::from_ref(&change)).expect("it is set");

        assert_eq!(after, replaced(was, new), "{:?}", change.path);
        // Said again, there is nothing to do.
        assert_eq!(set(&after, &[change]).as_ref(), Ok(&after));
    }
    assert_eq!(set(SETTINGS, &[]).as_deref(), Ok(SETTINGS));
}

/// The line ends of the file are the ones a new line gets, whichever they
/// are, and the last one may be missing.
#[test]
fn a_file_keeps_its_own_line_ends() {
    let other = |text: &str| text.replace('\n', "\r\n");
    for (change, was, new) in cases() {
        let after = set(&other(SETTINGS), std::slice::from_ref(&change)).expect("it is set");
        assert_eq!(after, other(&replaced(was, new)), "{:?}", change.path);

        let cut = SETTINGS.strip_suffix('\n').unwrap();
        let after = set(cut, std::slice::from_ref(&change)).expect("it is set");
        let expected = replaced(was, new);
        // What comes after the last line begins on a line of its own.
        let at_the_end = expected.starts_with(cut) && expected != SETTINGS;
        let expected = if at_the_end {
            &expected
        } else {
            expected.strip_suffix('\n').unwrap()
        };
        assert_eq!(after, expected, "{:?}", change.path);
    }
}

#[test]
fn comments_and_order_stay() {
    // Everything at once, and what was there is still there, in its order.
    let missing: Vec<Change> = (cases().into_iter())
        .filter(|(change, ..)| at(&table_of(SETTINGS).unwrap(), &change.path).is_none())
        .map(|(change, ..)| change)
        .collect();
    assert_eq!(missing.len(), 8);

    let after = set(SETTINGS, &missing).expect("they are set");

    let mut left = after.lines();
    for line in SETTINGS.lines() {
        assert!(left.any(|new| new == line), "{line:?} is gone:\n{after}");
    }
    let table = table_of(&after).unwrap();
    for change in &missing {
        assert_eq!(at(&table, &change.path), Some(&change.value));
    }
}

fn at<'t>(table: &'t Table, path: &[String]) -> Option<&'t Value> {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    support::at(table, &names)
}

#[test]
fn a_file_without_settings_gets_the_key_before_its_first_table() {
    let update = || [change(&["check_for_update_on_startup"], false)];
    let line = "check_for_update_on_startup = false\n";
    for (before, after) in [
        ("", line.to_owned()),
        ("# Mine\n", format!("{line}\n# Mine\n")),
        (
            "# The terminal\n[tui]\ntheme = 1\n",
            format!("{line}\n# The terminal\n[tui]\ntheme = 1\n"),
        ),
        ("a = 1", format!("a = 1\n{line}")),
        ("a = 1 # one", format!("a = 1 # one\n{line}")),
        ("a = 1\n\n\n# end\n", format!("a = 1\n{line}\n\n# end\n")),
        ("\n\n[tui]\n", format!("{line}\n\n\n[tui]\n")),
    ] {
        assert_eq!(set(before, &update()).as_ref(), Ok(&after), "{before:?}");
    }
    // The mark some editors put before a text stays the first thing in it.
    let marked = set("\u{feff}[tui]\n", &update()).unwrap();
    assert_eq!(marked, format!("\u{feff}{line}\n[tui]\n"));
    assert!(table_of(&marked).is_ok());
}

#[test]
fn a_table_in_one_line_gets_its_key_between_its_braces() {
    for (before, path, after) in [
        ("a = {}\n", &["a", "k"][..], "a = {k = 1}\n"),
        ("a = { }\n", &["a", "k"], "a = {k = 1 }\n"),
        (
            "a = { b = 2 } # c\n",
            &["a", "k"],
            "a = { b = 2, k = 1 } # c\n",
        ),
        ("a = {b=2}\n", &["a", "k", "l"], "a = {b=2, k.l = 1}\n"),
        (
            "a = { b.c = 2, d = \"}\" }\n",
            &["a", "b", "k"],
            "a = { b.c = 2, d = \"}\", b.k = 1 }\n",
        ),
        (
            "a = { b = { c = [2, 3] } }\n",
            &["a", "b", "k"],
            "a = { b = { c = [2, 3], k = 1 } }\n",
        ),
        ("a = { b = 2 }\n", &["a", "b"], "a = { b = 1 }\n"),
        // The table itself is a value like any other.
        ("a = { b = 2 }\n", &["a"], "a = 1\n"),
    ] {
        let new = set(before, &[change(path, 1)]);
        assert_eq!(new.as_deref(), Ok(after), "{before:?}");
    }
}

/// Shapes that no random text comes upon: what looks like a header, a key or
/// a brace inside a text or a comment, one table in several places, and a
/// table in braces over several lines.
#[test]
fn what_only_looks_like_a_header_or_an_end_is_none() {
    for (before, path, after) in [
        (
            "s = \"\"\"\n[t]\nk = 0\n\"\"\"\n[t]\n# k = 0\nk = 2 # k = 0\n",
            &["t", "k"][..],
            "s = \"\"\"\n[t]\nk = 0\n\"\"\"\n[t]\n# k = 0\nk = 1 # k = 0\n",
        ),
        (
            "[a.b]\nx = 0\n[c]\n[a]\nz = '''\n[a]\n'''\n[a.d]\n",
            &["a", "k"],
            "[a.b]\nx = 0\n[c]\n[a]\nz = '''\n[a]\n'''\nk = 1\n[a.d]\n",
        ),
        (
            "a = {\n  b = 2, # x }\n  # [t]\n}\n",
            &["a", "k"],
            "a = {\n  b = 2, k = 1, # x }\n  # [t]\n}\n",
        ),
        (
            "a = { # none }\n}\n",
            &["a", "k"],
            "a = {k = 1 # none }\n}\n",
        ),
        // Names with dots, and a header below what they made.
        (
            "[a]\nb.c = 0\n[a.b.d]\ne = 0\n",
            &["a", "b", "k"],
            "[a]\nb.c = 0\nb.k = 1\n[a.b.d]\ne = 0\n",
        ),
        (
            "[a]\nb.c = 0\n[a.b.d]\ne = 0\n",
            &["a", "b", "x", "k"],
            "[a]\nb.c = 0\nb.x.k = 1\n[a.b.d]\ne = 0\n",
        ),
        // The mark before a text moves no place in it.
        (
            "\u{feff}\"\u{fc}\" = 0\r\n[t]\r\nk = 0 # c\r\n",
            &["t", "k"],
            "\u{feff}\"\u{fc}\" = 0\r\n[t]\r\nk = 1 # c\r\n",
        ),
        (
            "\u{feff}b = 0\r\n[t]\r\n",
            &["k"],
            "\u{feff}b = 0\r\nk = 1\r\n[t]\r\n",
        ),
    ] {
        let new = set(before, &[change(path, 1)]);
        assert_eq!(new.as_deref(), Ok(after), "{before:?}");
    }
}

/// What stands in the way is named, and nothing of a value is: the file may
/// hold a login.
#[test]
fn what_cannot_be_written_into_safely_is_refused_with_its_reason() {
    for (before, path, why) in [
        // A table with lines of its own where a value is wanted.
        (
            "[a]\nb = \"SECRET\"\n",
            &["a"][..],
            "a stands there as a table",
        ),
        (
            "[a.b]\nc = \"SECRET\"\n",
            &["a"],
            "a stands there as a table",
        ),
        ("a.b = \"SECRET\"\n", &["a"], "a stands there as a table"),
        (
            "a = { b.c = 1 }\n",
            &["a", "b"],
            "a.b stands there as a table",
        ),
        (
            "[[a]]\nb = \"SECRET\"\n",
            &["a"],
            "a stands there as a table",
        ),
        // A value or a list of tables where a table is wanted.
        (
            "a = \"SECRET\"\n",
            &["a", "k"],
            "a is there and is no table",
        ),
        (
            "[t]\na = [1]\n",
            &["t", "a", "k"],
            "t.a is there and is no table",
        ),
        ("[[a]]\nb = 1\n", &["a", "k"], "a is there and is no table"),
    ] {
        let refused = set(before, &[change(path, 1)]).unwrap_err();
        assert!(refused.contains(why), "{before:?}: {refused}");
        assert!(!refused.contains("SECRET"), "{refused}");
    }
    for (broken, place) in [
        ("a = \"SECRET\"\nb = \n", "line 2, column 5"),
        ("a = \"SECRET\"\na = 1\n", "line 2, column 1"),
        ("SECRET\n", "line 1, column "),
        ("\u{fc} = 1\n", "line 1, column 1"),
        ("a = '\u{fc}\u{fc}' x\n", "line 1, column 10"),
    ] {
        let refused = set(broken, &[change(&["k"], 1)]).unwrap_err();
        assert!(refused.contains("not TOML"), "{refused}");
        assert!(refused.contains(place), "{broken:?}: {refused}");
        assert!(!refused.contains("SECRET"), "{refused}");
    }
}

#[test]
fn a_text_that_does_not_read_back_is_not_written() {
    let wanted = table_of("a = 1\nb = { c = [nan, 2] }\n").unwrap();
    // The same said otherwise will do, whatever its order.
    let same = "[b]\nc = [\n  nan, 2,\n]\n";
    let same = format!("a = 0x1\n{same}");
    assert_eq!(checked(same.clone(), &wanted), Ok(same));
    for wrong in [
        "a = 1\n",
        "a = 1\nb = { c = [nan, 3] }\n",
        "a = 1\nb = { c = [nan, 2] }\nd = 1\n",
        "a = \"1\"\nb = { c = [nan, 2] }\n",
        "a = 1.0\nb = { c = [nan, 2] }\n",
        "a = 1\nb = { c = [nan, 2] }\nb = ",
    ] {
        assert!(checked(wrong.to_owned(), &wanted).is_err(), "{wrong:?}");
    }
}

/// Many small files and many keys: whatever is not refused holds what was
/// wanted, and the file from before with one piece put into it.
#[test]
fn no_shape_of_a_file_loses_a_byte() {
    let files = [
        "",
        "\n",
        "# c",
        "a = 1",
        "a = 1 # c\n",
        "a.b = 1\n",
        "a.b.c = 1 # c\nd = 2",
        "a = {}\n",
        "a = { b = {} }\n",
        "a = { b.c = 1 }\nd = 2\n",
        "[a]\n",
        "[a]",
        "[a] # c",
        "[a]\nb = 1\n[d]\ne = 1\n",
        "[a.b]\nc = 1\n",
        "[a.b]\n[a]\n",
        "[d]\n[a.b.c]\ne = 1\n# end",
        "[a]\nb.c = 1\n[d]\n",
        "[a]\nb = {}\n",
        "[[a]]\nb = 1\n[[a]]\n",
        "[a]\n[[a.b]]\nc = 1\n",
        "a = [\n1, # c\n2]\n",
        "a = '''\n[b]\n'''\n[d]\ne = \"\"\"x\"\"\"",
        "'a' = 1\n\"b\" = 2\n",
    ];
    let paths = [
        &["a"][..],
        &["b"],
        &["d"],
        &["a", "b"],
        &["a", "x"],
        &["a", "b", "c"],
        &["a", "b", "x"],
        &["a", "b", "c", "x"],
        &["d", "e"],
        &["d", "x", "y"],
        &["x", "y"],
    ];
    let mut done = 0;
    for file in files {
        for end in ["\n", "\r\n"] {
            let file = file.replace('\n', end);
            let before = table_of(&file).unwrap();
            for path in paths {
                let wanted = change(path, "v");
                let there = support::at(&before, path).is_some();
                let after = match set(&file, &[wanted]) {
                    Ok(after) => after,
                    Err(why) => {
                        // For these two reasons and no other: none of them
                        // was tried and came out wrong.
                        let known = ["is there and is no table", "stands there as a table"];
                        let known = known.iter().any(|known| why.contains(known));
                        assert!(known, "{file:?} {path:?}: {why}");
                        continue;
                    }
                };
                done += 1;
                let table = table_of(&after).unwrap();
                assert_eq!(support::at(&table, path), Some(&text("v")));
                if !there {
                    let piece = inserted(&file, &after);
                    let piece = piece.unwrap_or_else(|| panic!("{file:?} became {after:?}"));
                    assert!(piece.contains(" = \"v\""), "{piece:?}");
                    // Every line end in it is one of the file's kind.
                    let ends = piece.matches('\n').count();
                    let known = file.contains('\n');
                    assert!(!known || piece.matches(end).count() == ends, "{piece:?}");
                }
            }
        }
    }
    assert_eq!(done, 384);
}

/// What was put into `before`, in one piece, to make `after`. `None`: some
/// byte of `before` is not there any more.
fn inserted<'a>(before: &str, after: &'a str) -> Option<&'a str> {
    let more = after.len().checked_sub(before.len())?;
    (0..=before.len())
        .filter(|at| before.is_char_boundary(*at))
        .find(|at| after.starts_with(&before[..*at]) && after.ends_with(&before[*at..]))
        .map(|at| &after[at..at + more])
}

#[test]
fn a_value_is_printed_on_one_line_the_same_each_time() {
    let table = "z = 1\na = [1.0, -0.0, 1e300, inf, -inf, nan]\n\"b.c\" = { d = [] }\n\
                 day = 1979-05-27\nq = \"\\u007F\\\"\\\\\\n\"\n\"\" = true\n";
    let printed = printed(&Value::Table(table_of(table).unwrap()));

    assert_eq!(
        printed,
        "{\"\"=true,a=[1.0,-0.0,1e300,inf,-inf,nan],\"b.c\"={d=[]},day=1979-05-27,\
         q=\"\\u007F\\\"\\\\\\n\",z=1}"
    );
    assert_eq!(
        printed_again(&printed),
        printed,
        "it is TOML, and says the same"
    );
}

fn printed_again(text: &str) -> String {
    let table = table_of(&format!("v = {text}")).expect("it is TOML");
    printed(&table["v"])
}
