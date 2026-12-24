//! The output boundary: values that read back as what they were, times
//! and spans, and texts that are cut.

use maykr_cli::toon::{Cell, Toon, clip, span, time, value};

#[test]
fn a_text_is_bare_where_it_can_be_and_quoted_where_it_must() {
    for bare in [
        "maykr-7",
        "Add the model",
        "uac@maykr",
        "sentinel@maykr/maykr-7",
        "a.b_c",
        "1.2.3",
    ] {
        assert_eq!(value(bare), bare);
    }
    let quoted = [
        ("", "\"\""),
        (" lead", "\" lead\""),
        ("trail ", "\"trail \""),
        ("a,b", "\"a,b\""),
        ("a: b", "\"a: b\""),
        ("say \"hi\"", "\"say \\\"hi\\\"\""),
        ("back\\slash", "\"back\\\\slash\""),
        ("two\nlines\tand a tab", "\"two\\nlines\\tand a tab\""),
        ("true", "\"true\""),
        ("null", "\"null\""),
        ("42", "\"42\""),
        ("-1.5", "\"-1.5\""),
        ("- item", "\"- item\""),
        ("[x]", "\"[x]\""),
        ("{x}", "\"{x}\""),
    ];
    for (text, wanted) in quoted {
        assert_eq!(value(text), wanted, "{text:?}");
    }
    // One value is one line, whatever the text.
    assert!(!value("a\r\nb\u{1b}[0m").contains(['\n', '\r', '\u{1b}']));
}

#[test]
fn a_document_is_fields_blocks_lists_and_tables() {
    let mut out = Toon::new();
    out.text(0, "title", "Fix it, now").plain(0, "count", 3);
    out.maybe(0, "parent", None::<&str>)
        .maybe(0, "owner", Some("uac@maykr"));
    out.open(0, "bead").text(1, "id", "maykr-7");
    out.list(1, "labels", &["a", "b,c"])
        .list(1, "none", &[] as &[&str]);
    let rows = vec![
        vec![
            Cell::bare(1),
            Cell::text("Fix auth, twice"),
            Cell::maybe(None::<&str>),
        ],
        vec![Cell::bare(true), Cell::text("42"), Cell::maybe(Some("x"))],
    ];
    out.table(0, "rows", &["n", "title", "owner"], &rows);
    out.help(&["Run `maykr show <id>`".to_owned()]);
    let wanted = "title: \"Fix it, now\"\ncount: 3\nowner: uac@maykr\nbead:\n  id: maykr-7\n  \
                  labels[2]: a,\"b,c\"\n  none[0]:\nrows[2]{n,title,owner}:\n  \
                  1,\"Fix auth, twice\",\"\"\n  true,\"42\",x\nhelp[1]: Run `maykr show <id>`\n";
    assert_eq!(out.finish(), wanted);

    let mut out = Toon::new();
    out.help(&[]);
    assert_eq!(out.finish(), "");
    let mut out = Toon::new();
    out.help(&["one".to_owned(), "two".to_owned()]);
    assert_eq!(out.finish(), "help[2]:\n  one\n  two\n");
}

#[test]
fn a_time_is_rfc_3339_in_utc() {
    assert_eq!(time(0), "1970-01-01T00:00:00Z");
    assert_eq!(time(951_782_400_000), "2000-02-29T00:00:00Z");
    assert_eq!(time(1_709_251_199_999), "2024-02-29T23:59:59Z");
    assert_eq!(time(1_798_000_000_000), "2026-12-23T04:26:40Z");
    assert_eq!(time(4_102_444_800_000), "2100-01-01T00:00:00Z");
}

#[test]
fn a_span_is_in_the_largest_unit_that_fits() {
    let spans = [
        (0, "0s"),
        (59_999, "59s"),
        (60_000, "1m"),
        (3_599_000, "59m"),
        (3_600_000, "1h"),
        (86_399_000, "23h"),
        (86_400_000, "1d"),
        (900_000_000, "10d"),
    ];
    for (millis, wanted) in spans {
        assert_eq!(span(millis), wanted);
    }
}

#[test]
fn a_text_is_cut_by_characters_and_says_how_long_it_was() {
    assert_eq!(clip("short", 10, false), ("short".to_owned(), false));
    assert_eq!(
        clip("exactly ten", 11, false),
        ("exactly ten".to_owned(), false)
    );
    let (cut, was_cut) = clip("abcdefghij", 4, false);
    assert_eq!(
        (cut.as_str(), was_cut),
        ("abcd... (truncated, 10 chars total)", true)
    );
    // Whole on request, and never in the middle of a character.
    assert_eq!(
        clip("abcdefghij", 4, true),
        ("abcdefghij".to_owned(), false)
    );
    let (cut, _) = clip("äöüßäöüß", 3, false);
    assert_eq!(cut, "äöü... (truncated, 8 chars total)");
}
