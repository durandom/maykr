//! The status line of a Session: what `maykr-statusline` prints when the
//! harness runs it.
//!
//! ```text
//! opus-4.6 high · ━━━━━╸── 71%/1M · feat-api · sentinel maykr-12
//! ```
//!
//! The harness hands the program what it knows of the conversation, as
//! JSON on its input, and shows the line the program prints. This is the
//! JSON of one harness, Claude Code
//! (<https://code.claude.com/docs/en/statusline>). No other is read. The
//! branch comes from the files of git, the role and the bead from the
//! environment of the Session.
//!
//! The harness runs the program after every answer, in every Session. So
//! it asks no daemon and starts no other program. It always ends well: for
//! one that fails the harness shows nothing.
//!
//! The environment also holds the way to the token of the Session. Three
//! variables are read, by their names, and nothing else of it gets into
//! the line.

use std::fs;
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;
use std::path::Path;

use maykr_core::env::{BEAD, ROLE};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

/// The variable the harness gives the width of its terminal in.
const COLUMNS: &str = "COLUMNS";

/// The columns the harness needs for itself. It cuts a line that leaves
/// it less.
const FREE: usize = 4;

/// The cells of the bar. Each fills in two steps.
const BAR: usize = 8;

// How a text looks, as a terminal is told. The colours are the terminal's
// own: its user chose them, for a dark ground or for a light one.
const PLAIN: &str = "";
const BOLD: &str = "1";
const DIM: &str = "2";
const GREEN: &str = "32";
const YELLOW: &str = "33";
const MAGENTA: &str = "35";
const CYAN: &str = "36";
const BOLD_RED: &str = "1;31";
const BOLD_MAGENTA: &str = "1;35";

/// A character of the line, and how it looks.
type Cell = (&'static str, char);

/// The line for what the harness says and for the environment `var` reads.
/// What neither of them says is left out.
pub fn line(said: &[u8], var: impl Fn(&str) -> Option<String>) -> String {
    let said: Value = serde_json::from_slice(said).unwrap_or_default();
    let text = |at: &str| said.pointer(at).and_then(Value::as_str);
    let told = |name: &str| var(name).unwrap_or_default();

    let model = short_name(text("/model/id").unwrap_or_default());
    let effort = match text("/effort/level").unwrap_or_default() {
        "medium" => cells(CYAN, "med"),
        "high" => cells(YELLOW, "high"),
        level @ ("xhigh" | "max") => cells(BOLD_MAGENTA, level),
        level => cells(DIM, level),
    };
    let dir = text("/workspace/current_dir").map(Path::new);
    let branch = dir.and_then(resolve_git_branch).unwrap_or_default();

    let blank = cells(PLAIN, " ");
    let line = join(
        [
            join([cells(BOLD, &model), effort], &blank),
            context(&said["context_window"]),
            cells(MAGENTA, &branch),
            join(
                [cells(PLAIN, &told(ROLE)), cells(CYAN, &told(BEAD))],
                &blank,
            ),
        ],
        &cells(DIM, " · "),
    );
    let columns = var(COLUMNS).and_then(|columns| columns.parse::<NonZeroUsize>().ok());
    painted(&match columns {
        Some(columns) => cut(line, columns.get().saturating_sub(FREE)),
        // The harness cuts what is too long.
        None => line,
    })
}

/// What people call a model: `opus-4.6` for `claude-opus-4-6-20260301`.
fn short_name(id: &str) -> String {
    let number = |text: &str, digits: RangeInclusive<usize>| {
        digits.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    // A gateway names the maker before it, the harness the size of a large
    // window behind it: `maker/claude-opus-4-6[1m]`.
    let name = id.rsplit('/').next().unwrap_or(id);
    let name = name.split('[').next().unwrap_or(name);
    let name = name.strip_prefix("claude-").unwrap_or(name);
    let name = match name.rsplit_once(['-', '@']) {
        Some((name, day)) if number(day, 8..=8) => name,
        _ => name,
    };
    if let Some((front, minor)) = name.rsplit_once('-')
        && let Some((_, major)) = front.rsplit_once('-')
        && number(major, 1..=2)
        && number(minor, 1..=2)
    {
        return format!("{front}.{minor}");
    }
    name.to_owned()
}

/// How full the conversation is: a bar, the percentage, and the size of
/// the model's window. The harness counts the percentage up to the point
/// where it compacts the conversation, which may come before the window
/// is full.
fn context(window: &Value) -> Vec<Cell> {
    let Some(percent) = window["used_percentage"].as_f64() else {
        return Vec::new();
    };
    let percent = percent.clamp(0.0, 100.0).round() as usize;
    let look = match percent {
        80.. => BOLD_RED,
        60.. => YELLOW,
        _ => GREEN,
    };
    let steps = (percent * BAR * 2 + 50) / 100;
    let bar = "━".repeat(steps / 2) + ["", "╸"][steps % 2];
    let rest = "─".repeat(BAR - steps.div_ceil(2));
    let size = window["context_window_size"].as_u64();
    let size = size.map(|size| format!("/{}", short_size(size as f64)));
    [
        cells(look, &bar),
        cells(DIM, &rest),
        cells(PLAIN, " "),
        cells(look, &format!("{percent}%")),
        cells(DIM, &size.unwrap_or_default()),
    ]
    .concat()
}

/// The size of a window, in thousands or in millions of tokens.
fn short_size(tokens: f64) -> String {
    if tokens < 1e6 {
        format!("{}k", (tokens / 1e3).round())
    } else {
        format!("{}M", (tokens / 1e5).round() / 10.0)
    }
}

/// The branch that is checked out where `start` lies, from the files of
/// git: the name in `HEAD`, or the beginning of the commit where there is
/// no branch.
pub fn resolve_git_branch(start: &Path) -> Option<String> {
    let tree = start.ancestors().find(|dir| dir.join(".git").exists())?;
    let mut git = tree.join(".git");
    if !git.is_dir() {
        // In a worktree it is a file that names the directory.
        let pointer = fs::read_to_string(&git).ok()?;
        git = tree.join(pointer.strip_prefix("gitdir:")?.trim());
    }
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.lines().next()?.trim();
    let name: String = match head.strip_prefix("ref: ") {
        Some(name) => name.strip_prefix("refs/heads/").unwrap_or(name).to_owned(),
        None => head.chars().take(7).collect(),
    };
    // No branch has a name that starts with a dot. `.invalid` stands there
    // when git keeps its refs in tables, which only git reads.
    (!name.is_empty() && !name.starts_with('.')).then_some(name)
}

/// A text of the line. What takes no column is left out: the end of a
/// line, whatever steers a terminal, a mark that turns the text around.
/// So is a separator of lines or of paragraphs: a terminal gives it a
/// column, and whoever reads lines ends one there.
fn cells(look: &'static str, text: &str) -> Vec<Cell> {
    let separates = |c: &char| matches!(c, '\u{2028}' | '\u{2029}');
    let shown = text.chars().filter(|c| width(*c) > 0 && !separates(c));
    shown.map(|c| (look, c)).collect()
}

fn width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// The parts that are there, with `between` between them.
fn join<const N: usize>(parts: [Vec<Cell>; N], between: &[Cell]) -> Vec<Cell> {
    let mut parts = Vec::from(parts);
    parts.retain(|part| !part.is_empty());
    parts.join(between)
}

/// As much of the line as `room` columns take, with a mark at its end when
/// that is not all of it.
fn cut(line: Vec<Cell>, room: usize) -> Vec<Cell> {
    if line.iter().map(|(_, c)| width(*c)).sum::<usize>() <= room {
        return line;
    }
    let mark = (DIM, '…');
    let mut taken = width(mark.1);
    let fits = |(_, c): &Cell| {
        taken += width(*c);
        taken <= room
    };
    let mut kept: Vec<Cell> = line.into_iter().take_while(fits).collect();
    if room > 0 {
        kept.push(mark);
    }
    kept
}

/// The line as a terminal is told it.
fn painted(line: &[Cell]) -> String {
    let texts = line.chunk_by(|one, next| one.0 == next.0).map(|cells| {
        let text: String = cells.iter().map(|(_, c)| c).collect();
        match cells[0].0 {
            PLAIN => text,
            look => format!("\x1b[{look}m{text}\x1b[0m"),
        }
    });
    texts.collect()
}
