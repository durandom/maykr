//! The draft in a harness's input box, read from its visible screen (Claude
//! Code, Codex, pi), so that nothing is typed into what a person writes.
//!
//! Copied from vega 1.0 (`crates/vega-herdr/src/draft.rs`, tests from
//! `plugins/post/src/delivery.rs`) and left as it was, so a fix there can
//! be carried over by comparing the two files. The screen it reads must
//! carry the terminal's styling (SGR sequences): a harness shows its own
//! suggestion dimmed in the input box, and without the styling that
//! suggestion reads as a person's text.
//!
//! Left behind: `draft_input`, the text of the box that 1.0's loop compared
//! between a look and a typing. Here the script that types compares the
//! lines of the box itself (`input_lines`, added below).

// The copy keeps the shape of its source: a lint that came later is let be.
#![allow(clippy::collapsible_if)]

const PROMPTS: [char; 2] = ['❯', '›'];

/// What the user has typed in the input box on this screen (read with its
/// styling): a pointer would join it and submit it.
#[derive(Debug, PartialEq)]
pub enum Draft {
    /// An empty input box.
    None,
    /// Text the relay can stash and type back: lines joined with `\n` (a
    /// soft wrap reads as a line break, which keeps the words).
    Text(String),
    /// Text the screen does not hold faithfully: a paste or image
    /// placeholder, or several lines outside Claude Code.
    Opaque,
    /// No input box this parser knows (another harness, a full-screen
    /// view): the user may be typing, so it is never read as empty.
    Unknown,
}

/// Claude Code: the last line that starts with `❯`, right under a rule and
/// with a rule below. Codex: the last line that starts with `›`, with its
/// status line (`  GPT-… · dir · …` or `? for shortcuts`) below. pi: the box
/// between the last two rules (`─`), without a glyph (pi-tui's editor); a
/// glyph elsewhere is transcript. Any other screen is `Unknown`, also a bare
/// glyph (a shell prompt such as starship's `❯`).
pub fn draft(screen: &str) -> Draft {
    let lines: Vec<&str> = screen.lines().collect();
    let Some(input) = input_box(&lines) else {
        return Draft::Unknown;
    };
    if plain(input[0], true).trim_start().starts_with(PROMPTS) {
        prompt_draft(input)
    } else {
        pi_draft(input)
    }
}

/// Added for maykr: which lines of the screen the input box takes, its
/// bounds included. Whoever types only into a box seen empty looks at
/// these lines again right before it types.
pub fn input_lines(screen: &str) -> Option<std::ops::Range<usize>> {
    let lines: Vec<&str> = screen.lines().collect();
    let input = input_box(&lines)?;
    // The box is a part of `lines`: its first line is found by where it
    // lies in the screen, not by what it says.
    let start = lines
        .iter()
        .position(|line| std::ptr::eq(line.as_ptr(), input[0].as_ptr()))?;
    Some(start..start + input.len())
}

fn input_box<'a, 'b>(lines: &'a [&'b str]) -> Option<&'a [&'b str]> {
    let rule = |i: usize| is_rule(&plain(lines[i], true));
    let rules: Vec<usize> = (0..lines.len()).filter(|&i| rule(i)).collect();
    let prompt = lines
        .iter()
        .rposition(|l| plain(l, true).trim_start().starts_with(PROMPTS));
    if let Some(at) = prompt {
        let glyph = plain(lines[at], true).trim_start().chars().next();
        if glyph == Some('❯') && at > 0 && rule(at - 1) {
            if let Some(bottom) = rules.iter().copied().find(|&r| r > at) {
                return Some(&lines[at..=bottom]);
            }
        }
        if glyph == Some('›') {
            if let Some(bottom) =
                (at + 1..lines.len()).find(|&i| codex_status(&plain(lines[i], true)))
            {
                return Some(&lines[at..bottom]);
            }
        }
    }
    match rules[..] {
        [.., top, bottom] => Some(&lines[top..=bottom]),
        _ => None,
    }
}

// A plain-text read loses the dim styling. Exact known placeholders only;
// with styling they must be dim to count (see `prompt_draft`).
// rotating hints: https://github.com/openai/codex/blob/rust-v0.100.0/codex-rs/tui/src/chatwidget.rs#L7060-L7069
pub const CODEX_PLACEHOLDERS: &[&str] = &[
    "Ask Codex to do anything",
    "Explain this codebase",
    "Summarize recent commits",
    "Implement {feature}",
    "Find and fix a bug in @filename",
    "Write tests for @filename",
    "Improve documentation in @filename",
    "Run /review on my current changes",
    "Use /skills to list available skills",
];

/// A line of Codex's footer: `  GPT-6.1-Sol medium · maykr · Ready` or
/// `  ? for shortcuts` (seen live).
fn codex_status(line: &str) -> bool {
    line.starts_with("  ") && (line.contains(" · ") || line.trim_end().ends_with("for shortcuts"))
}

/// A full-width rule: only `─`, or pi's scroll indicator (`─── ↑ 3 more ─`).
fn is_rule(line: &str) -> bool {
    let l = line.trim();
    l.starts_with("───") && l.ends_with('─')
}

/// The box from its top to its bottom rule. pi's draft is restored only as
/// one line: ctrl+c clears its editor, but twice within 0.5 s quits pi, and
/// a soft wrap cannot be told from a line break.
fn pi_draft(boxed: &[&str]) -> Draft {
    let (top, bottom) = (plain(boxed[0], true), plain(boxed[boxed.len() - 1], true));
    let mut text: Vec<String> = boxed[1..boxed.len() - 1]
        .iter()
        .map(|l| plain(l, false).trim_end().to_string())
        .collect();
    while text.last().is_some_and(|l| l.trim().is_empty()) {
        text.pop();
    }
    while text.first().is_some_and(|l| l.trim().is_empty()) {
        text.remove(0);
    }
    if text.is_empty() {
        return Draft::None;
    }
    let text = text.join("\n");
    if text.contains('\n')
        || text.contains("[paste #")
        || top.contains(" more ")
        || bottom.contains(" more ")
    {
        Draft::Opaque
    } else {
        Draft::Text(text)
    }
}

/// From the prompt line on: the box ends at the next rule (`─`),
/// continuation lines are indented two columns. Dim text is the agent's
/// suggestion, not the user's.
fn prompt_draft(lines: &[&str]) -> Draft {
    let first = plain(lines[0], false);
    let first = first.trim_start();
    let claude = first.starts_with('❯');
    let first = first
        .trim_start_matches(PROMPTS)
        .trim_start_matches([' ', '\u{a0}']);
    // Codex's input ends before its footer. Keep multiline drafts opaque,
    // including when the first prompt line is empty. ANSI reads retain the
    // dim distinction: never discard an undimmed user-written placeholder.
    if !claude {
        let rest_empty = lines[1..].iter().all(|l| plain(l, false).trim().is_empty());
        let placeholder =
            !lines.iter().any(|l| l.contains('\x1b')) && CODEX_PLACEHOLDERS.contains(&first.trim());
        return if rest_empty && (first.trim().is_empty() || placeholder) {
            Draft::None
        } else {
            Draft::Opaque
        };
    }
    let mut text: Vec<String> = vec![first.trim_end().to_string()];
    text.extend(
        lines[1..]
            .iter()
            .map(|l| plain(l, false))
            .take_while(|l| !l.trim_start().starts_with('─'))
            .map(|l| l.strip_prefix("  ").unwrap_or(&l).trim_end().to_string()),
    );
    while text.last().is_some_and(|l| l.trim().is_empty()) {
        text.pop();
    }
    let text = text.join("\n");
    if text.trim().is_empty() {
        Draft::None
    } else if text.contains("[Pasted text #") || text.contains("[Image #") {
        Draft::Opaque
    } else {
        Draft::Text(text)
    }
}

/// The text of an ANSI line; `keep_dim`: also the dim (SGR 2) text.
pub fn plain(line: &str, keep_dim: bool) -> String {
    let mut out = String::new();
    let mut dim = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            if keep_dim || !dim {
                out.push(c);
            }
            continue;
        }
        if chars.next() != Some('[') {
            continue;
        }
        let mut params = String::new();
        let mut last = None;
        for p in chars.by_ref() {
            if ('@'..='~').contains(&p) {
                last = Some(p);
                break;
            }
            params.push(p);
        }
        if last == Some('m') {
            dim = sgr_dim(&params, dim);
        }
    }
    out
}

/// The dim state after an SGR sequence; skips 38/48 colour arguments.
fn sgr_dim(params: &str, mut dim: bool) -> bool {
    let mut it = params.split(';');
    while let Some(p) = it.next() {
        match p {
            "" | "0" | "22" => dim = false,
            "2" => dim = true,
            "38" | "48" | "58" => match it.next() {
                Some("5") => {
                    it.next();
                }
                Some("2") => {
                    it.nth(2);
                }
                _ => {}
            },
            _ => {}
        }
    }
    dim
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_is_undimmed_text_after_the_last_prompt() {
        let grey = "\x1b[0m\x1b[38;2;153;153;153m❯\u{a0}\x1b[0m";
        let rule = "────────";
        let line = |s: &str| Draft::Text(s.into());
        // Claude's box: a rule above and below its input line.
        let claude = |input: &str| format!("answer\n{rule}\n{input}\n{rule}\n  status");
        // Empty input; an earlier prompt in the transcript does not count.
        assert_eq!(
            draft(&format!("❯ old question\n{}", claude(grey))),
            Draft::None
        );
        // The agent's dim suggestion is not a draft.
        assert_eq!(
            draft(&claude("❯\u{a0} \x1b[0m\x1b[2mwann sind die rennen\x1b[0m")),
            Draft::None
        );
        assert_eq!(
            draft(&claude(&format!("{grey}\x1b[0mhalf a sentence"))),
            line("half a sentence")
        );
        // Seen live: codex's box, empty (dim placeholder) and with a draft.
        let status = "\n\n  \x1b[0m\x1b[38;5;6mGPT-6.1-Sol medium\x1b[0m · \x1b[0m\x1b[38;5;2mmaykr\x1b[0m · \x1b[0m\x1b[38;5;6mReady\x1b[0m";
        let codex = format!(
            "\x1b[0m\x1b[1m› \x1b[0m\x1b[2mAsk Codex to do anything\x1b[0m{status}\n  \x1b[0m\x1b[1m? \x1b[0mfor shortcuts\n"
        );
        assert_eq!(draft(&codex), Draft::None);
        assert_eq!(
            draft(&format!("\x1b[0m\x1b[1m› \x1b[0mhalf a sentence{status}")),
            Draft::Opaque
        );
        assert_eq!(
            draft(&format!("› codex\n  two lines{status}")),
            Draft::Opaque
        );
        // A truecolor argument of 2 is not dim.
        assert_eq!(
            draft(&claude("\x1b[38;2;2;2;2m❯ typed\x1b[0m")),
            line("typed")
        );
        assert_eq!(
            draft(&format!("{rule}\n❯ first\n  second\n\n{rule}")),
            line("first\nsecond")
        );
        assert_eq!(
            draft(&claude("❯ see [Pasted text #1 +20 lines]")),
            Draft::Opaque
        );
        assert_eq!(draft("no prompt on screen"), Draft::Unknown);
    }

    #[test]
    fn codex_plain_placeholders_are_empty_but_user_text_and_continuations_hold() {
        let screen = |input: &str| {
            format!(
                "output\n› {input}\n\n  GPT-6.1-Sol medium · maykr · Working\n  ← for agents · ? for shortcuts\n"
            )
        };
        for hint in CODEX_PLACEHOLDERS {
            assert_eq!(draft(&screen(hint)), Draft::None, "{hint}");
            assert_eq!(draft(&screen(&format!("{hint} edited"))), Draft::Opaque);
            assert_eq!(
                draft(&screen(&format!("{hint}\n  user continuation"))),
                Draft::Opaque
            );
            assert_eq!(draft(&screen(&format!("\x1b[0m{hint}"))), Draft::Opaque);
            assert_eq!(
                draft(&screen(&format!("\x1b[2m{hint}\x1b[0m"))),
                Draft::None
            );
        }
        assert_eq!(draft(&screen("\n  real second line")), Draft::Opaque);
        assert_eq!(draft(&screen("An unknown placeholder")), Draft::Opaque);
        assert_eq!(draft(&screen("")), Draft::None);
    }

    /// pi's screen as a read with styling shows it (seen live, rules
    /// shortened): transcript, a separator, the editor box, the footer.
    fn pi(boxed: &str) -> String {
        let rule = |c: &str| format!("\x1b[0m\x1b[38;2;{c}m────────────\x1b[0m");
        let foot = "\x1b[0m\x1b[38;2;127;132;156m";
        format!(
            "Welcome to pi\n - pi-subagents\n{}\n\n{}\n{boxed}\n{}\n\
             {foot}~/src/maykr (main)\x1b[0m\n\
             {foot}$0.000 (sub) 0.0%/500k (auto)   (xai) grok-4.7 • medium\x1b[0m\n\
             {foot}◆ \x1b[0m\x1b[38;2;166;173;200m1 checkpoint\x1b[0m",
            rule("249;226;175"),
            rule("148;226;213"),
            rule("148;226;213"),
        )
    }

    #[test]
    fn pi_draft_is_the_text_in_its_editor_box() {
        let cursor = "\x1b[0m\x1b[7m \x1b[0m";
        assert_eq!(draft(&pi(&format!("{cursor}            "))), Draft::None);
        assert_eq!(
            draft(&pi(&format!("half a sentence{cursor}      "))),
            Draft::Text("half a sentence".into())
        );
        // Several lines (or one soft-wrapped): not restorable, held.
        assert_eq!(
            draft(&pi(&format!("half a sentence   \nsecond line{cursor}  "))),
            Draft::Opaque
        );
        assert_eq!(draft(&pi("see [paste #1 +20 lines]")), Draft::Opaque);
        // A Claude prompt in pi's transcript is not the input line.
        let quoted = pi(&format!("my draft{cursor}")).replace(
            "Welcome to pi",
            "\x1b[38;2;153;153;153m❯\u{a0}\x1b[0mquoted claude screen",
        );
        assert_eq!(draft(&quoted), Draft::Text("my draft".into()));
        // Scrolled: lines above the box are hidden.
        let scrolled = pi("last line").replacen("────────────", "─── ↑ 3 more ───", 2);
        assert_eq!(draft(&scrolled), Draft::Opaque);
    }

    #[test]
    fn unknown_harness_screen_is_never_empty() {
        // A box drawn without rules, a bare shell prompt, nothing at all.
        for screen in [
            "╭──────╮\n│ > typing here │\n╰──────╯\n  esc to cancel",
            "user@host ~/src $ half a command",
            // A bare glyph is no known box: an empty or typed shell prompt.
            "~/src/maykr main\n❯ ",
            "~/src/maykr main\n❯ half a command",
            "› ",
            "",
        ] {
            assert_eq!(draft(screen), Draft::Unknown, "{screen:?}");
        }
    }

    #[test]
    fn a_slash_command_left_by_the_completion_menu_reads_as_that_text() {
        // A plain read of a working Claude Code screen after a send (2026-11-10).
        let rule = "─".repeat(40);
        let screen = format!(
            "  ❯ theme=dark\n    theme=dark-ansi\n{rule}\n❯\u{a0}/config theme=dark\n{rule}\n  🧠 Opus"
        );
        assert_eq!(draft(&screen), Draft::Text("/config theme=dark".into()));
    }
}
