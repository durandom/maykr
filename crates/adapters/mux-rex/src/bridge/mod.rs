//! What the adapter reads off a session's screen, where rex says nothing by
//! itself yet: the input box of the harness and the dialog it shows. Both
//! readers are vega 1.0's, copied with their tests.
//!
//! A reading is of the screen as it stood at one moment. It never says
//! "empty" or "no dialog" for a screen it does not know.

pub(crate) mod dialog;
pub(crate) mod draft;

use maykr_core::{Dialog, DialogKind, InputBox, ProgramStatus};

/// What a screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    pub input: InputBox,
    pub dialog: Dialog,
    /// Where the input box stands, when there is one.
    pub input_box: Option<Boxed>,
}

/// The input box on a screen: how many lines from the bottom it begins,
/// and its lines as the terminal gave them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Boxed {
    pub from_bottom: usize,
    pub lines: Vec<String>,
}

/// Reads the lines of a screen, top to bottom, with the terminal's styling
/// in them. `status` is what the program says of itself: a dialog is looked
/// for only while it is blocked or says nothing.
pub(crate) fn read(lines: &[String], status: ProgramStatus) -> Reading {
    let screen = lines.join("\n");
    let input = match draft::draft(&screen) {
        draft::Draft::None => InputBox::Empty,
        draft::Draft::Text(_) | draft::Draft::Opaque => InputBox::Draft,
        draft::Draft::Unknown => InputBox::Unknown,
    };
    let input_box = draft::input_lines(&screen).map(|at| Boxed {
        from_bottom: lines.len() - at.start,
        lines: lines[at].to_vec(),
    });
    let said = match status {
        ProgramStatus::Blocked(_) => dialog::Status::Blocked,
        ProgramStatus::Unknown => dialog::Status::Unknown,
        _ => dialog::Status::Other,
    };
    // The phrases are looked for in the text alone.
    let plain: Vec<String> = lines.iter().map(|l| draft::plain(l, true)).collect();
    let dialog = match dialog::classify(&plain.join("\n"), said) {
        None => Dialog::None,
        Some(kind) => Dialog::Open(match kind {
            dialog::Kind::Trust => DialogKind::Trust,
            dialog::Kind::HooksTrust => DialogKind::HookReview,
            dialog::Kind::Update => DialogKind::Update,
            dialog::Kind::Permission => DialogKind::Permission,
            dialog::Kind::Question => DialogKind::Question,
            dialog::Kind::Unknown => DialogKind::Unrecognized,
        }),
    };
    Reading {
        input,
        dialog,
        input_box,
    }
}

#[cfg(test)]
mod tests {
    use maykr_core::BlockedOn;

    use super::*;

    fn lines(screen: &str) -> Vec<String> {
        screen.lines().map(str::to_owned).collect()
    }

    const RULE: &str = "────────────────────";

    #[test]
    fn an_input_box_is_found_with_its_place_and_its_lines() {
        let screen = lines(&format!(
            "answer\n{RULE}\n❯ half a sentence\n{RULE}\n  status\n"
        ));

        let reading = read(&screen, ProgramStatus::Idle);

        assert_eq!(reading.input, InputBox::Draft);
        assert_eq!(reading.dialog, Dialog::None);
        let boxed = reading.input_box.expect("the box");
        // The prompt line and the rule below it, three lines from the end.
        assert_eq!(boxed.from_bottom, 3);
        assert_eq!(boxed.lines, ["❯ half a sentence", RULE]);
    }

    #[test]
    fn what_the_harness_suggests_dimmed_is_no_draft_and_plain_it_is_one() {
        let dimmed = format!("{RULE}\n❯ \x1b[0m\x1b[2mTry \"fix lint errors\"\x1b[0m\n{RULE}");
        let plain = format!("{RULE}\n❯ Try \"fix lint errors\"\n{RULE}");

        let empty = read(&lines(&dimmed), ProgramStatus::Idle);
        let guessed = read(&lines(&plain), ProgramStatus::Idle);

        assert_eq!(empty.input, InputBox::Empty);
        // Without the styling the suggestion cannot be told from a draft:
        // the reading fails to the careful side.
        assert_eq!(guessed.input, InputBox::Draft);
    }

    #[test]
    fn a_screen_without_a_known_input_box_is_unknown_never_empty() {
        for screen in ["", "user@host ~ $ ", "plain output\nmore output"] {
            let reading = read(&lines(screen), ProgramStatus::Idle);
            assert_eq!(reading.input, InputBox::Unknown, "{screen:?}");
            assert_eq!(reading.input_box, None);
        }
    }

    #[test]
    fn a_dialog_is_named_while_the_program_is_blocked_or_says_nothing() {
        let permission =
            lines("Bash command\n\x1b[1mDo you want to proceed?\x1b[0m\n❯ 1. Yes\n  2. No");
        let open = Dialog::Open(DialogKind::Permission);

        let blocked = ProgramStatus::Blocked(BlockedOn::Permission);
        assert_eq!(read(&permission, blocked).dialog, open);
        assert_eq!(read(&permission, ProgramStatus::Unknown).dialog, open);
        // A program that works may quote a dialog in what it writes.
        assert_eq!(
            read(&permission, ProgramStatus::Working).dialog,
            Dialog::None
        );
        // Blocked, and nothing on the screen that is known.
        let unrecognized = Dialog::Open(DialogKind::Unrecognized);
        let blocked = ProgramStatus::Blocked(BlockedOn::Unsaid);
        assert_eq!(read(&lines("something new"), blocked).dialog, unrecognized);
    }
}
