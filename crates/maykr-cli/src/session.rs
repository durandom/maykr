//! What the CLI prints of the sessions: which there are, and what one of
//! them says and shows.
//!
//! What is not known is written as unknown, never as none. A screen is
//! text the program of a session wrote: every line of it stands indented
//! or behind its key, so none can pass for a line of maykr's own.

use maykr_api::{ArenaRow, ProjectProblem, ScreenView, SessionRow, ToldView};

use crate::render::{Ctx, slayer_only};
use crate::toon::{Cell, Toon, span};

fn age(told: &ToldView) -> Cell {
    Cell::maybe(told.age_ms.map(span))
}

/// The state of a session in words: how one that ended did.
fn state(session: &SessionRow) -> String {
    match (session.state.as_str(), session.exit_code) {
        ("exited", Some(code)) => format!("exited with code {code}"),
        ("exited", None) => "exited and left no code".to_owned(),
        (state, _) => state.to_owned(),
    }
}

/// Whether the session may run: it was not seen to be over.
fn may_run(session: &SessionRow) -> bool {
    matches!(session.state.as_str(), "running" | "unknown")
}

pub fn list(
    out: &mut Toon,
    hints: &mut Vec<String>,
    arenas: &[ArenaRow],
    sessions: &[SessionRow],
    ctx: &Ctx,
) {
    let count = |n: Option<u32>| n.map_or_else(|| Cell::bare("unknown"), Cell::bare);
    let rows: Vec<Vec<Cell>> = arenas
        .iter()
        .map(|row| {
            vec![
                Cell::text(&row.arena),
                count(row.running),
                count(row.ended),
                Cell::maybe(row.problem.as_ref()),
            ]
        })
        .collect();
    if rows.is_empty() {
        out.plain(0, "arenas", "0 Arenas, no Project was added yet");
    } else {
        let fields = ["arena", "running", "ended", "problem"];
        out.table(0, "arenas", &fields, &rows);
    }

    let (running, ended): (Vec<_>, Vec<_>) = sessions.iter().partition(|row| may_run(row));
    let rows: Vec<Vec<Cell>> = running
        .iter()
        .map(|row| {
            vec![
                Cell::text(&row.seat),
                Cell::text(&row.arena),
                Cell::text(&row.status.what),
                Cell::text(&row.status.source),
                age(&row.status),
                Cell::text(&row.dialog.what),
                Cell::maybe(row.problem.as_ref()),
            ]
        })
        .collect();
    if !rows.is_empty() {
        let fields = [
            "seat", "arena", "status", "source", "age", "dialog", "problem",
        ];
        out.table(0, "running", &fields, &rows);
    } else if arenas.iter().any(|row| row.problem.is_some()) {
        out.plain(0, "running", "0 sessions on the Arenas that answered");
    } else {
        out.plain(0, "running", "0 sessions");
    }

    let rows: Vec<Vec<Cell>> = ended
        .iter()
        .map(|row| {
            vec![
                Cell::text(&row.summon),
                Cell::text(&row.arena),
                Cell::text(state(row)),
            ]
        })
        .collect();
    if !rows.is_empty() {
        out.table(0, "ended", &["summon", "arena", "how"], &rows);
    }

    if !sessions.is_empty() {
        hints.push(ctx.run("session show <seat|summon>", "to look at one of them"));
    }
    if let Some(first) = sessions.iter().find(|row| row.waits) {
        let show = format!("session show {}", first.seat);
        hints.push(ctx.run(&show, "to look at the first that waits"));
    }
}

/// The Projects whose sessions are missing in the list, and why.
pub fn not_listed(out: &mut Toon, problems: &[ProjectProblem]) {
    let rows: Vec<Vec<Cell>> = problems
        .iter()
        .map(|missing| vec![Cell::text(&missing.project), Cell::text(&missing.problem)])
        .collect();
    if !rows.is_empty() {
        out.table(0, "not_listed", &["project", "problem"], &rows);
    }
}

pub fn show(
    out: &mut Toon,
    hints: &mut Vec<String>,
    session: &SessionRow,
    screen: &ScreenView,
    ctx: &Ctx,
) {
    out.text(0, "summon", &session.summon)
        .text(0, "seat", &session.seat)
        .text(0, "bead", &session.bead)
        .text(0, "arena", &session.arena)
        .text(0, "state", state(session))
        .maybe(0, "problem", session.problem.as_ref());
    if session.state == "running" {
        let told = [
            ("status", &session.status),
            ("dialog", &session.dialog),
            ("input", &session.input),
            ("human_attached", &session.attached),
        ];
        let rows = told.map(|(about, told)| {
            vec![
                Cell::text(about),
                Cell::text(&told.what),
                Cell::text(&told.source),
                age(told),
            ]
        });
        out.table(0, "told", &["about", "says", "source", "age"], &rows);
    }
    match screen {
        ScreenView::Shown { text } => {
            let text = text.trim_end();
            if text.is_empty() {
                out.plain(0, "screen", "empty, the terminal shows nothing");
            } else {
                let lines: Vec<String> = text.lines().map(|l| l.trim_end().to_owned()).collect();
                out.lines("screen", &lines);
            }
        }
        ScreenView::Gone {} => {
            out.plain(0, "screen", "none, its terminal is gone");
        }
        // Said already.
        ScreenView::Unknown { reason } if session.problem.as_ref() == Some(reason) => {
            out.plain(0, "screen", "unknown");
        }
        ScreenView::Unknown { reason } => {
            out.text(0, "screen", format!("unknown: {reason}"));
        }
    }
    let bead = format!("show {}", session.bead);
    hints.push(ctx.run(&bead, "for the bead it was woken for"));
    // Where a terminal is, one can go to it.
    if !matches!(screen, ScreenView::Gone {}) {
        let switch = format!("session switch {}", ctx.parsed.arg(0));
        hints.push(slayer_only(&ctx.run(&switch, "to go to it")));
    }
}
