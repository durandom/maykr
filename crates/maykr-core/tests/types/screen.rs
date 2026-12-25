//! The screen of a session, made fit to be printed on somebody else's
//! terminal: a program writes on its screen what it likes.

use maykr_core::Screen;

fn plain(text: &str) -> String {
    let screen = Screen {
        text: text.to_owned(),
        styled: true,
    };
    screen.plain()
}

#[test]
fn a_plain_screen_has_no_escape_sequence_of_any_kind() {
    let cases = [
        (
            "no sequence",
            "one line\nand another",
            "one line\nand another",
        ),
        (
            "a colour",
            "\x1b[0m\x1b[38;2;153;153;153mgrey\x1b[0m",
            "grey",
        ),
        (
            "a cursor that is hidden and moved",
            "\x1b[?25la\x1b[2;5Hb\x1b[ qc",
            "abc",
        ),
        ("a title, ended by a bell", "\x1b]0;a title\x07text", "text"),
        (
            "a title, ended by a terminator",
            "\x1b]0;a title\x1b\\text",
            "text",
        ),
        (
            "a link",
            "see \x1b]8;;https://forge.example/x\x1b\\this\x1b]8;;\x1b\\ here",
            "see this here",
        ),
        ("the clipboard", "\x1b]52;c;aGVsbG8=\x07text", "text"),
        (
            "a device control string",
            "a\x1bP1$r0m\x07still in it\x1b\\b",
            "ab",
        ),
        ("an application string", "a\x1b_Gf=100;AAAA\x1b\\b", "ab"),
        ("a private message", "a\x1b^private\x1b\\b", "ab"),
        ("a start of a string", "a\x1bXstring\x1b\\b", "ab"),
        ("a character set", "\x1b(0a\x1b(Bb\x1b#8c\x1b%Gd", "abcd"),
        ("two characters", "\x1b7a\x1b8b\x1bcc\x1b=d", "abcd"),
        (
            "a sequence that begins in another",
            "\x1b[3\x1b[1mbold",
            "bold",
        ),
        (
            "a sequence that is cancelled",
            "\x1b[31\x18a\x1b]0;b\x1ac",
            "ac",
        ),
        ("one character for the beginning", "\u{9b}31mred", "red"),
        (
            "one character for both ends",
            "\u{9d}0;a title\u{9c}text",
            "text",
        ),
        (
            "letters that begin nothing",
            "\x1b\u{e9}t\u{e9} \u{2502}",
            "\u{e9}t\u{e9} \u{2502}",
        ),
    ];
    for (what, text, wanted) in cases {
        assert_eq!(plain(text), wanted, "{what}");
    }
}

#[test]
fn what_the_cursor_steps_over_on_a_line_is_as_many_blanks() {
    // A terminal says so of every place it was never told to draw in: the
    // gap of a tab, between two columns, before what stands to the right.
    let cases = [
        ("one step", "a\x1b[Cb", "a b"),
        ("seven steps", "a\x1b[7Cb", "a       b"),
        ("no step, which is one", "a\x1b[0Cb", "a b"),
        (
            "at the beginning of a line",
            "one\n\x1b[4Ctwo",
            "one\n    two",
        ),
        (
            "between two colours",
            "\x1b[31mred\x1b[5C\x1b[0mgap",
            "red     gap",
        ),
        ("one character for the beginning", "a\u{9b}2Cb", "a  b"),
        // Any other movement says where to go, not how many blanks.
        ("back", "ab\x1b[2Dc", "abc"),
        ("up and down", "a\x1b[2Ab\x1b[2Bc", "abc"),
        ("to a place", "a\x1b[2;5Hb", "ab"),
        // And what holds more than a number is no step.
        ("a mark of its own", "a\x1b[?7Cb", "ab"),
        ("two numbers", "a\x1b[2;3Cb", "ab"),
        ("a sign before its letter", "a\x1b[2 Cb", "ab"),
        ("a step that does not end", "a\x1b[2\nCb", "a\nCb"),
    ];
    for (what, text, wanted) in cases {
        assert_eq!(plain(text), wanted, "{what}");
    }
    // No line of a terminal is as long as that: a number alone makes no
    // screen big.
    let far = plain("a\x1b[99999999999999999999999Cb\x1b[1001Cc");
    let most = " ".repeat(1000);
    assert_eq!(far, format!("a{most}b{most}c"));
}

#[test]
fn a_plain_screen_has_no_control_character_but_the_newline() {
    let all: String = (0..=0x9f).filter_map(char::from_u32).collect();
    // The escape character is not among them: it takes what follows along.
    let all = all.replace('\x1b', "");
    let (low, high) = all.split_at(all.find('\u{80}').expect("there are more"));

    let printed: String = (' '..='~').collect();
    assert_eq!(plain(low), format!("\n{printed}"));
    assert_eq!(plain(high), "");
    assert_eq!(plain("one\r\ntwo\x08\x7f\n"), "one\ntwo\n");
}

#[test]
fn a_sequence_that_does_not_end_takes_no_more_than_its_line() {
    for begun in [
        "\x1b",
        "\x1b[31",
        "\x1b]0;title",
        "\x1bPdata",
        "\x1b(",
        "\u{9d}0;title",
    ] {
        assert_eq!(plain(&format!("one{begun}\ntwo")), "one\ntwo", "{begun:?}");
        assert_eq!(plain(&format!("one{begun}")), "one", "{begun:?}");
    }
}

/// Every text of up to five of these characters: what begins, goes on and
/// ends a sequence, and what is text.
#[test]
fn what_is_left_of_any_screen_steers_no_terminal_and_keeps_every_line() {
    const PARTS: [char; 13] = [
        '\x1b', '[', ']', 'P', '\\', '(', '3', 'C', '\x07', '\u{9b}', '\u{9c}', '\n', '\u{e9}',
    ];
    let mut texts = vec![String::new()];
    let mut from = 0;
    for _ in 0..5 {
        let until = texts.len();
        for at in from..until {
            for part in PARTS {
                texts.push(format!("{}{part}", texts[at]));
            }
        }
        from = until;
    }
    let lines = |text: &str| text.matches('\n').count();
    for text in texts {
        let left = plain(&text);
        assert!(
            !left.chars().any(|c| c.is_control() && c != '\n'),
            "{text:?}"
        );
        assert_eq!(lines(&left), lines(&text), "{text:?}");
        assert_eq!(plain(&left), left, "{text:?}");
    }
}
