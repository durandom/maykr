//! Which dialog a harness shows, read from its visible screen (Claude Code,
//! Codex).
//!
//! Copied from vega 1.0 (`crates/vega-herdr/src/dialog.rs`) with its
//! captured screens: the phrases, their order of precedence and the gate
//! on the status. Left behind: the options and the title of a dialog,
//! which 1.0 read to answer it; nobody answers a dialog here. Its two
//! patterns are written out by hand, so the adapter needs no pattern
//! library.

/// The dialogs the screen is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Trust,
    HooksTrust,
    Update,
    Permission,
    Question,
    /// The program says it is blocked and the screen shows none of the
    /// above.
    Unknown,
}

/// What the program says of itself, as far as the reading depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Blocked,
    /// It said nothing.
    Unknown,
    /// It works, rests, is done or failed.
    Other,
}

/// The dialog on the screen. A dialog is looked for only while the program
/// is blocked or says nothing: a transcript may quote any of the phrases.
/// A blocked program whose screen shows no dialog that is known has an
/// unknown one.
pub fn classify(screen: &str, status: Status) -> Option<Kind> {
    if status == Status::Other {
        return None;
    }
    let lines: Vec<&str> = screen.lines().map(str::trim).collect();
    let find = |patterns: &[&str]| lines.iter().any(|l| patterns.iter().any(|p| l.contains(p)));
    let trust = find(&["Yes, I trust this folder", "Trust this folder?"]);
    let hooks = find(&["Hooks need review"]);
    // Codex's startup "Update available · 0.162.0 → 0.162.1" screen; its
    // in-chat banner says "Update available!" without these options.
    let update = find(&["Skip until next version"]);
    let permission = find(&[
        "Do you want to proceed?",
        "Would you like to run the following command?",
        "Do you want to allow this connection?",
        "requests your input",
    ]);
    let question = lines.iter().any(|l| {
        question_head(l)
            || (l.contains("Enter to select · Tab/Arrow keys to navigate")
                || l.contains("Enter to select · ↑/↓ to navigate"))
    }) || newer_model(&lines);
    if trust {
        Some(Kind::Trust)
    } else if hooks {
        Some(Kind::HooksTrust)
    } else if update {
        Some(Kind::Update)
    } else if permission {
        Some(Kind::Permission)
    } else if question {
        Some(Kind::Question)
    } else if status == Status::Blocked {
        Some(Kind::Unknown)
    } else {
        None
    }
}

/// Codex offers a newer model before the first message: a choice of two, or,
/// when the chosen model is gone, a text and the keys that go on. 1.0 does
/// not know this screen. Its two options have to stand as they do there, one
/// below the other: one of the phrases alone may stand in any conversation.
fn newer_model(lines: &[&str]) -> bool {
    let option = |line: &str, says: &str| line.trim_start_matches('›').trim_start() == says;
    let choice = lines
        .windows(2)
        .any(|two| option(two[0], "1. Try new model") && option(two[1], "2. Use existing model"));
    choice
        || lines
            .iter()
            .any(|line| line.starts_with("enter/esc continue · "))
}

/// The head of a question: the tab bar of Claude Code (`←  ☐ Colour`) or
/// Codex's `Question 1/1`. In 1.0 the pattern
/// `^(?:←\s+[☐☒]|Question \d+/\d+)`.
fn question_head(line: &str) -> bool {
    if let Some(rest) = line.strip_prefix('←') {
        let boxes = rest.trim_start();
        return boxes.len() < rest.len() && boxes.starts_with(['☐', '☒']);
    }
    let Some(rest) = line.strip_prefix("Question ") else {
        return false;
    };
    let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let asked = digits(rest);
    let Some(of) = rest[asked..].strip_prefix('/') else {
        return false;
    };
    asked > 0 && digits(of) > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_screens() {
        let cases = [
            (
                "claude",
                "Quick safety check: Is this a project you\ncreated or one you trust?\n❯ No, exit\n Yes, I trust this folder\nEnter to confirm · Esc to cancel",
                Kind::Trust,
            ),
            (
                "codex",
                "Trust this folder? Codex can read, edit, and run\n› 1. Trust and continue\n 2. Quit\nenter continue · esc quit",
                Kind::Trust,
            ),
            (
                "codex",
                "Hooks need review\n› 1. Review hooks\n2. Trust all and continue",
                Kind::HooksTrust,
            ),
            (
                "codex",
                "  Update available · 0.162.0 → 0.162.1\n  Release notes: https://github.com/openai/codex/releases/latest\n› 1. Update now (runs `npm install -g @openai/codex`)\n  2. Skip\n  3. Skip until next version\n  enter continue · esc skip",
                Kind::Update,
            ),
            (
                "claude",
                "Bash command\ncurl -sI https://example.com\nDo you want to proceed?\n❯ 1. Yes\n2. Yes, and don't ask again for: curl *\n3. Yes, and switch to auto mode\n4. No\nEsc to cancel · Tab to amend",
                Kind::Permission,
            ),
            (
                "codex",
                "Would you like to run the following command?\n$ touch probe.txt\n› 1. Yes, proceed (y)\n2. Yes, and don't ask again (p)\n3. No (esc)\nPress enter to confirm or esc to cancel",
                Kind::Permission,
            ),
            (
                "claude",
                "←  ☐ Colour  ☐ Pets  ✔ Submit  →\nWhich colour do you prefer?\n❯ 1. Red\n     Red\n2. Blue\n3. Type something.\n4. Chat about this\nEnter to select · Tab/Arrow keys to navigate · Esc to cancel",
                Kind::Question,
            ),
            (
                "codex",
                "Question 1/1 (1 unanswered)\nWhich colour do you prefer?\n› 1. Red                Choose Red.\n2. Blue               Choose Blue.\n3. None of the above  Optionally, add details in notes (tab)\ntab to add notes | enter to submit answer | esc to interrupt",
                Kind::Question,
            ),
        ];
        for (agent, screen, kind) in cases {
            assert_eq!(classify(screen, Status::Blocked), Some(kind), "{agent}");
        }
    }

    #[test]
    fn live_single_question() {
        let kind = classify(
            " ☐ Colour\nWhich colour do you prefer?\n❯ 1. Red\n2. Blue\n3. Type something.\n4. Chat about this\nEnter to select · ↑/↓ to navigate · Esc to cancel",
            Status::Blocked,
        );
        assert_eq!(kind, Some(Kind::Question));
    }

    /// Codex asks this before the first message, when the chosen model has a
    /// successor. Not captured: put together from its source at 0.180.0
    /// (`tui/src/model_migration.rs`).
    #[test]
    fn a_newer_model_offered_at_the_start_is_a_question() {
        let screen = "\n  Codex just got an upgrade. Introducing gpt-5.1-codex-max.\n\n  \
                      Upgrade to gpt-5.2-codex for the latest and greatest agentic coding model.\
                      \n\n  You can continue using gpt-5.1-codex-mini if you prefer.\n\n\
                      › 1. Try new model\n  2. Use existing model\n\n  \
                      enter/esc confirm · ⌃c quit";
        // It says nothing of itself yet.
        for status in [Status::Unknown, Status::Blocked] {
            assert_eq!(classify(screen, status), Some(Kind::Question), "{status:?}");
        }
        assert_eq!(classify(screen, Status::Other), None);
    }

    /// The words alone may stand in any conversation, and a harness that says
    /// nothing of itself is read like this one.
    #[test]
    fn who_only_speaks_of_the_newer_model_asks_nothing() {
        for screen in [
            "I would pick \"Use existing model\" there.",
            "2. Use existing model",
            "1. Try new model\n\n2. Use existing model",
            "› 1. Try new model, then compare\n  2. Use existing model for the rest",
        ] {
            assert_eq!(classify(screen, Status::Unknown), None, "{screen}");
        }
        // Whichever of the two is chosen.
        let screen = "  1. Try new model\n› 2. Use existing model     \n\n  enter/esc confirm";
        assert_eq!(classify(screen, Status::Unknown), Some(Kind::Question));
    }

    /// For a model the program has no more there is no choice. From its source
    /// as well.
    #[test]
    fn a_model_that_is_gone_is_a_question_too() {
        let screen = "\n  GPT-5.4 is no longer available\n\n  Codex now uses GPT-6 Sol in place of \
                      GPT-5.4. Switch to GPT-6 Sol to continue.\n\n  enter/esc continue · ⌃c quit";
        assert_eq!(classify(screen, Status::Unknown), Some(Kind::Question));
        let said = "press enter/esc continue · ⌃c quit";
        assert_eq!(classify(said, Status::Unknown), None);
    }

    #[test]
    fn safe_precedence_and_empty_states() {
        let s = "Question 1/1\nDo you want to proceed?\n❯ 1. Yes";
        assert_eq!(classify(s, Status::Blocked), Some(Kind::Permission));
        assert_eq!(classify(s, Status::Other), None);
        assert_eq!(classify("normal screen", Status::Unknown), None);
        assert_eq!(
            classify("unrecognized prompt", Status::Blocked),
            Some(Kind::Unknown)
        );
        assert_eq!(
            classify("Hooks need review", Status::Unknown),
            Some(Kind::HooksTrust)
        );
    }

    /// The two patterns of 1.0, written out by hand, match what they did.
    #[test]
    fn the_head_of_a_question_is_a_tab_bar_or_a_count() {
        for head in [
            "←  ☐ Colour  ☐ Pets  ✔ Submit  →",
            "← ☒ Colour",
            "Question 1/1 (1 unanswered)",
            "Question 12/30",
        ] {
            assert!(question_head(head), "{head}");
        }
        for other in [
            "←☐ Colour",
            "← Colour",
            "☐ Colour",
            "Question",
            "Question 1",
            "Question 1/",
            "Question /1",
            "Question a/1",
            "A Question 1/1",
        ] {
            assert!(!question_head(other), "{other}");
        }
    }
}
