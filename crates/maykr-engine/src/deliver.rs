//! Delivery: how a summon reaches a seat whose session runs already.
//!
//! The daemon types a pointer into the session: one short line with the
//! command that fetches the brief, as it can be pasted into a shell. The
//! line is a file (`Config::new_summon`). What the summon is about stays in
//! the work store. A pointer is safe to repeat, and it is repeated until the
//! session has fetched the brief: that fetch is the receipt, and nothing
//! else is.
//!
//! The rules are those of vega 1.0 (`plugins/post/src/delivery.rs`), put
//! on what the Mux facade says about a session and on the engine's own
//! ledger. They are plain functions of a look at the session (`decide`) and
//! of what the ledger holds about the pointer (`due`): no clock is read and
//! nothing is kept in memory.
//!
//! When a pointer may be typed:
//!
//! ```text
//! the program is blocked           never
//! a dialog is on the screen        never
//! a draft stands in the input box  never, whoever wrote it
//! an empty input box was seen      into that box, if it still stands so
//!                                  when the typing is made
//! no input box was seen            only when the program says what it
//!                                  does and nobody looks at the session
//! ```
//!
//! What "unknown" means for each statement of a look, the careful way:
//!
//! ```text
//! status unknown    the program may be blocked: typed only into an input
//!                   box seen to be empty, with no dialog on the screen
//! attached unknown  a human may be looking: as if one were
//! input unknown     a draft may stand there: as above, typed only when
//!                   the program says what it does and nobody looks
//! dialog unknown    the screen was not read, so no input box was seen
//!                   either: the line above decides
//! state unknown     nothing is done
//! ```
//!
//! A statement that nobody makes (`Source::Nobody`) is unknown, whatever
//! it says.
//!
//! When it is typed again: a pointer stands for the receipt deadline of
//! the Project. A session that works has it in its queue, or reads it when
//! its turn is over: while it works the pointer stands on. After the
//! deadline it is typed again, as often as a session may be started for
//! one summon (`max_starts`). Then the Slayer is told, once, and nothing
//! more is typed. A pointer that could not be typed for that long (`max_starts`
//! deadlines) is told of in the same way; it is still typed when it can be.

use std::fmt;
use std::time::Duration;

use maykr_core::{
    Attached, BlockedOn, Dialog, DialogKind, InputBox, Pointer, ProgramStatus, Seen, SessionView,
    Source, SummonId, Timestamp, Told,
};

use crate::engine::later;

/// What is typed into a running session that a new summon waits for, unless
/// the configuration has another text.
pub const DEFAULT_NEW_SUMMON: &str = include_str!("../prompts/new-summon.md");

/// Where such a text has the command to run.
pub const COMMAND: &str = "{command}";

/// The pointer to a summon, with the text maykr ships.
pub fn pointer(id: &SummonId) -> String {
    pointer_in(DEFAULT_NEW_SUMMON, id)
}

/// The pointer to a summon: the text sent to a running session in place of
/// a second session.
pub(crate) fn pointer_in(text: &str, id: &SummonId) -> String {
    let command = format!("maykr brief {}", shell_word(&id.to_string()));
    text.trim().replace(COMMAND, &command)
}

/// A word as a shell reads it back unchanged: quoted only when a sign in it
/// could mean something to one. A bead id may hold any sign but a few.
fn shell_word(word: &str) -> String {
    let plain = |sign: char| sign.is_ascii_alphanumeric() || "@:/._-".contains(sign);
    if word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Why a pointer was not typed into the running session of its seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTyped {
    /// The program of the session is blocked.
    Blocked(BlockedOn),
    /// A dialog is on its screen.
    Dialog(DialogKind),
    /// A text stands in its input box.
    Draft,
    /// A human looks at the session, or may, and no empty input box was
    /// seen.
    Watched,
    /// The program does not say what it does, and no empty input box was
    /// seen.
    StatusUnknown,
    /// The input box was seen empty, and was not when the typing was to be
    /// made.
    Changed,
}

/// In the words of a notice.
impl fmt::Display for NotTyped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Blocked(BlockedOn::Permission) => "it waits for a permission",
            Self::Blocked(BlockedOn::Question) => "it waits for an answer",
            Self::Blocked(BlockedOn::Login) => "it waits for a login",
            Self::Blocked(BlockedOn::Unsaid) => "it is blocked and does not say on what",
            Self::Dialog(DialogKind::Trust) => "it asks whether its folder is trusted",
            Self::Dialog(DialogKind::HookReview) => "it asks for a review of its hooks",
            Self::Dialog(DialogKind::Update) => "it offers an update",
            Self::Dialog(DialogKind::Permission) => "it asks for a permission",
            Self::Dialog(DialogKind::Question) => "it asks a question",
            Self::Dialog(DialogKind::Unrecognized) => "it is blocked on a dialog nobody knows",
            Self::Draft => "a text stands in its input box",
            Self::Watched => "a human looks at it, or may, and no empty input box was seen",
            Self::StatusUnknown => "it does not say what it does, and no empty input box was seen",
            Self::Changed => "its input box did not stay empty",
        })
    }
}

/// How a pointer is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum How {
    /// Into the input box that was seen empty, if it still stands so.
    IntoTheBox(Seen),
    /// As it is: no box was seen, the program says what it does, and
    /// nobody looks.
    Freely,
}

/// What a statement says, unless nobody says it.
pub(crate) fn said<T: Copy>(told: &Told<T>, unknown: T) -> T {
    if told.source == Source::Nobody {
        unknown
    } else {
        told.what
    }
}

/// Whether the session works, as its program says.
pub(crate) fn works(view: &SessionView) -> bool {
    said(&view.status, ProgramStatus::Unknown) == ProgramStatus::Working
}

/// Whether a pointer may be typed into a session that looks like this,
/// and how.
pub(crate) fn decide(view: &SessionView) -> Result<How, NotTyped> {
    let status = said(&view.status, ProgramStatus::Unknown);
    let input = said(&view.input, InputBox::Unknown);
    let dialog = said(&view.dialog, Dialog::Unknown);
    let attached = said(&view.attached, Attached::Unknown);

    if let ProgramStatus::Blocked(on) = status {
        return Err(NotTyped::Blocked(on));
    }
    if let Dialog::Open(kind) = dialog {
        return Err(NotTyped::Dialog(kind));
    }
    if input == InputBox::Draft {
        return Err(NotTyped::Draft);
    }
    // An empty box that can be looked at again right before the typing.
    let empty_box = (input == InputBox::Empty && dialog == Dialog::None)
        .then(|| view.seen.clone())
        .flatten();
    if let Some(seen) = empty_box {
        return Ok(How::IntoTheBox(seen));
    }
    if status == ProgramStatus::Unknown {
        return Err(NotTyped::StatusUnknown);
    }
    if attached != Attached::No {
        return Err(NotTyped::Watched);
    }
    Ok(How::Freely)
}

/// Where a pointer stands in its rhythm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Due {
    /// It was typed and its time is not over: it stands.
    Stands,
    /// It is to be typed: for the first time, or again.
    Now,
    /// It was typed as often as allowed and the last time is over.
    Spent,
}

/// Whether a pointer is to be typed at `now`: `deadline` is how long one
/// typing stands, `tries` how often it is typed at most.
pub(crate) fn due(pointer: &Pointer, now: Timestamp, deadline: Duration, tries: u32) -> Due {
    if let Some(last) = pointer.last
        && now <= later(last, deadline)
    {
        return Due::Stands;
    }
    if pointer.typed >= tries {
        Due::Spent
    } else {
        Due::Now
    }
}

/// Whether a pointer that cannot be typed has waited too long: as long as
/// all its typings together would have stood.
pub(crate) fn waited_out(
    pointer: &Pointer,
    now: Timestamp,
    deadline: Duration,
    tries: u32,
) -> bool {
    now > later(pointer.since, deadline.saturating_mul(tries))
}

#[cfg(test)]
mod tests {
    use maykr_core::SessionState;

    use super::*;

    const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

    const fn t(seconds: u64) -> Timestamp {
        Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
    }

    fn told<T>(what: T) -> Told<T> {
        Told::by_tool(what, Some(Duration::ZERO))
    }

    /// A session at rest with an empty input box that nobody looks at.
    fn at_rest() -> SessionView {
        SessionView {
            state: SessionState::Running,
            status: told(ProgramStatus::Idle),
            attached: told(Attached::No),
            input: told(InputBox::Empty),
            dialog: told(Dialog::None),
            seen: Some(Seen::new("the box")),
        }
    }

    fn into_the_box() -> Result<How, NotTyped> {
        Ok(How::IntoTheBox(Seen::new("the box")))
    }

    /// A session whose screen shows no input box anyone knows.
    fn no_box() -> SessionView {
        SessionView {
            input: Told::by_nobody(InputBox::Unknown),
            seen: None,
            ..at_rest()
        }
    }

    // 1.0: peer_mail_queues_while_working_as_one_line, and "free" (idle,
    // done) gets a pointer.
    #[test]
    fn a_session_at_rest_or_at_work_is_typed_into() {
        for status in [
            ProgramStatus::Idle,
            ProgramStatus::Done,
            ProgramStatus::Error,
            // The harness queues what is typed while it works.
            ProgramStatus::Working,
        ] {
            let view = SessionView {
                status: told(status),
                ..at_rest()
            };
            assert_eq!(decide(&view), into_the_box(), "{status:?}");
            let view = SessionView {
                status: told(status),
                ..no_box()
            };
            assert_eq!(decide(&view), Ok(How::Freely), "{status:?}");
        }
    }

    // 1.0: blocked_and_unknown_wait, parent_mail_is_queued_while_working_
    // never_blocked.
    #[test]
    fn a_blocked_session_is_never_typed_into() {
        for on in [
            BlockedOn::Permission,
            BlockedOn::Question,
            BlockedOn::Login,
            BlockedOn::Unsaid,
        ] {
            // Whatever the screen shows, and whoever looks.
            for view in [at_rest(), no_box()] {
                let view = SessionView {
                    status: told(ProgramStatus::Blocked(on)),
                    ..view
                };
                assert_eq!(decide(&view), Err(NotTyped::Blocked(on)));
            }
        }
    }

    #[test]
    fn a_session_with_a_dialog_on_its_screen_is_never_typed_into() {
        for kind in [
            DialogKind::Trust,
            DialogKind::HookReview,
            DialogKind::Update,
            DialogKind::Permission,
            DialogKind::Question,
            DialogKind::Unrecognized,
        ] {
            // At its start a program says nothing and may sit at a dialog.
            for status in [ProgramStatus::Unknown, ProgramStatus::Idle] {
                let view = SessionView {
                    status: told(status),
                    dialog: told(Dialog::Open(kind)),
                    ..at_rest()
                };
                assert_eq!(decide(&view), Err(NotTyped::Dialog(kind)), "{status:?}");
            }
        }
    }

    // 1.0: the relay types only on `Draft::None`.
    #[test]
    fn a_draft_is_never_typed_into_whoever_wrote_it() {
        for attached in [Attached::Yes, Attached::No, Attached::Unknown] {
            let view = SessionView {
                attached: told(attached),
                input: told(InputBox::Draft),
                ..at_rest()
            };
            assert_eq!(decide(&view), Err(NotTyped::Draft), "{attached:?}");
        }
    }

    #[test]
    fn with_a_human_attached_only_an_input_box_seen_empty_is_typed_into() {
        for attached in [Attached::Yes, Attached::Unknown] {
            let watched = |view: SessionView| SessionView {
                attached: match attached {
                    Attached::Unknown => Told::by_nobody(attached),
                    _ => told(attached),
                },
                ..view
            };
            // Seen empty: typed into that box, if it still stands so.
            assert_eq!(decide(&watched(at_rest())), into_the_box(), "{attached:?}");
            // No box seen: a human may be typing somewhere on that screen.
            assert_eq!(
                decide(&watched(no_box())),
                Err(NotTyped::Watched),
                "{attached:?}"
            );
            // Seen empty, and nothing to look at again before the typing.
            let unguarded = SessionView {
                seen: None,
                ..at_rest()
            };
            assert_eq!(
                decide(&watched(unguarded)),
                Err(NotTyped::Watched),
                "{attached:?}"
            );
        }
    }

    // 1.0: a_long_unknown_status_lets_the_pointer_go, which typed only into
    // an input box read as empty.
    #[test]
    fn a_program_that_says_nothing_is_typed_into_only_through_an_empty_input_box() {
        let silent = |view: SessionView| SessionView {
            status: Told::by_nobody(ProgramStatus::Unknown),
            ..view
        };
        assert_eq!(decide(&silent(at_rest())), into_the_box());
        // Nobody looks, and still: it may be blocked.
        assert_eq!(decide(&silent(no_box())), Err(NotTyped::StatusUnknown));
        // An empty box under a screen that was not read for a dialog.
        let unread = SessionView {
            dialog: Told::by_nobody(Dialog::Unknown),
            ..at_rest()
        };
        assert_eq!(decide(&silent(unread)), Err(NotTyped::StatusUnknown));
    }

    #[test]
    fn what_nobody_says_is_unknown_whatever_it_says() {
        // A view that names no source for "idle", "empty" and "nobody
        // looks" says nothing.
        let unsaid = SessionView {
            status: Told::by_nobody(ProgramStatus::Idle),
            attached: Told::by_nobody(Attached::No),
            input: Told::by_nobody(InputBox::Empty),
            dialog: Told::by_nobody(Dialog::None),
            ..at_rest()
        };
        assert_eq!(decide(&unsaid), Err(NotTyped::StatusUnknown));
        assert!(!works(&SessionView {
            status: Told::by_nobody(ProgramStatus::Working),
            ..at_rest()
        }));
        // A view of nothing at all.
        let nothing = SessionView::unknown(SessionState::Running);
        assert_eq!(decide(&nothing), Err(NotTyped::StatusUnknown));
    }

    /// The words `maykr` is called with when a shell runs `line`.
    fn called_with(line: &str) -> Vec<String> {
        let script = format!("maykr() {{ printf '%s\\n' \"$@\"; }}\n{line}");
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &script])
            .output()
            .expect("a shell");
        assert!(out.status.success(), "{line}: {out:?}");
        let said = String::from_utf8(out.stdout).expect("text");
        said.lines().map(str::to_owned).collect()
    }

    #[test]
    fn a_pointer_holds_the_command_as_it_can_be_pasted_into_a_shell() {
        for id in [
            "42:r3:uac@maykr",
            "42:r8-gate-red:sentinel@maykr/maykr-0h4c.106",
            "7:r2:sentinel@maykr/it's",
            "7:r2:sentinel@maykr/$HOME`id`$(id)",
            "7:r2:sentinel@maykr/a;b&c|d>e<f",
            "7:r2:sentinel@maykr/*?[a]{b,c}~!#",
            "7:r2:sentinel@maykr/\"a\\b\"(c)",
            "7:r2:sentinel@maykr/gr\u{fc}n",
        ] {
            let id: SummonId = id.parse().expect("a summon id");
            // With the text maykr ships the command is the end of the line.
            let line = super::pointer(&id);
            let at = line.find("maykr brief ").expect("the command");
            assert_eq!(called_with(&line[at..]), ["brief", &id.to_string()]);
            assert!(!line.contains('\n') && !line.contains(COMMAND), "{line}");
            // And with any other.
            let other = pointer_in(COMMAND, &id);
            assert_eq!(called_with(&other), ["brief", &id.to_string()]);
        }
        // What needs no quotes has none.
        let plain: SummonId = "42:r3:sentinel@maykr/maykr-12.1".parse().unwrap();
        let line = super::pointer(&plain);
        assert!(line.ends_with(": maykr brief 42:r3:sentinel@maykr/maykr-12.1"));
        assert!(line.contains("exactly this") && line.contains("without a filter"));
    }

    const DEADLINE: Duration = Duration::from_secs(60);

    fn pointer(typed: u32, last: Option<u64>) -> Pointer {
        Pointer {
            since: t(0),
            typed,
            last: last.map(t),
        }
    }

    // 1.0: no_second_line_until_working_again, stale_pointer_is_repeated_
    // once_per_bound.
    #[test]
    fn a_pointer_stands_for_its_deadline_and_is_then_due_again() {
        assert_eq!(due(&pointer(0, None), t(0), DEADLINE, 3), Due::Now);
        let typed = pointer(1, Some(10));
        assert_eq!(due(&typed, t(10), DEADLINE, 3), Due::Stands);
        assert_eq!(due(&typed, t(70), DEADLINE, 3), Due::Stands);
        assert_eq!(due(&typed, t(71), DEADLINE, 3), Due::Now);
    }

    #[test]
    fn a_pointer_is_typed_as_often_as_allowed_and_then_spent() {
        let last = pointer(3, Some(200));
        // Its last typing stands like any other.
        assert_eq!(due(&last, t(260), DEADLINE, 3), Due::Stands);
        assert_eq!(due(&last, t(261), DEADLINE, 3), Due::Spent);
        assert_eq!(due(&last, t(100_000), DEADLINE, 3), Due::Spent);
        // Counted, and typed never: the count is what holds.
        assert_eq!(due(&pointer(3, None), t(1), DEADLINE, 3), Due::Spent);
        // A Project that allows no try types nothing.
        assert_eq!(due(&pointer(0, None), t(1), DEADLINE, 0), Due::Spent);
    }

    #[test]
    fn a_pointer_that_cannot_be_typed_has_waited_out_after_all_its_tries() {
        let held = pointer(0, None);
        assert!(!waited_out(&held, t(180), DEADLINE, 3));
        assert!(waited_out(&held, t(181), DEADLINE, 3));
        // The time counts from when it was first to be typed, not from a
        // typing in between.
        assert!(waited_out(&pointer(1, Some(170)), t(181), DEADLINE, 3));
    }
}
