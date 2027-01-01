//! What the CLI prints of the sessions: which there are, and what one of
//! them says and shows.
//!
//! What is not known is written as unknown, never as none. A screen is
//! text the program of a session wrote: every line of it stands indented
//! or behind its key, so none can pass for a line of maykr's own.

use maykr_api::{ArenaRow, ProjectProblem, ScreenView, SessionRow, ToldView, WaitView};
use maykr_core::{BY_HAND, Timestamp};

use crate::render::{Ctx, ROW_CLIP, at, slayer_only};
use crate::toon::{Cell, Toon, clip, span};

fn age(told: &ToldView) -> Cell {
    Cell::maybe(told.age_ms.map(span))
}

/// What is not known says so.
const UNKNOWN: &str = "unknown";

fn known(text: Option<impl std::fmt::Display>) -> Cell {
    text.map_or_else(|| Cell::bare(UNKNOWN), Cell::text)
}

fn when(time: Option<Timestamp>) -> Cell {
    known(time.map(at))
}

/// What a session that may run does, in one cell: what its program says,
/// and the dialog on its screen where the program does not say that itself.
/// That it runs and says nothing is never "idle".
fn does(session: &SessionRow) -> String {
    let says = match session.status.what.as_str() {
        _ if session.state != "running" => return state(session),
        UNKNOWN => "running",
        says => says,
    };
    match session.dialog.what.as_str() {
        "none" | UNKNOWN => says.to_owned(),
        "unrecognized" if says != "running" => says.to_owned(),
        dialog => format!("{says}, dialog {dialog}"),
    }
}

/// For whom or what a session waits, in one cell. Empty: for nothing.
fn waits_for(session: &SessionRow) -> Cell {
    let on = |waits: &Vec<WaitView>| {
        let on: Vec<&str> = waits.iter().map(|wait| wait.on.as_str()).collect();
        on.join("|")
    };
    known(session.known.waits_for.as_ref().map(on))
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
            let title = row.known.title.as_ref();
            vec![
                Cell::text(&row.seat),
                known(row.known.parent.as_ref()),
                Cell::text(&row.bead),
                known(title.map(|title| clip(title, ROW_CLIP, false).0)),
                Cell::text(&row.arena),
                Cell::text(does(row)),
                when(row.known.since),
                known(row.known.model.as_ref()),
                waits_for(row),
            ]
        })
        .collect();
    if !rows.is_empty() {
        let fields = [
            "seat",
            "parent",
            "bead",
            "title",
            "arena",
            "state",
            "since",
            "model",
            "waits_for",
        ];
        out.table(0, "running", &fields, &rows);
    } else if arenas.iter().any(|row| row.problem.is_some()) {
        out.plain(0, "running", "0 sessions on the Arenas that answered");
    } else {
        out.plain(0, "running", "0 sessions");
    }

    // Why so little is known of one, where it is.
    let rows: Vec<Vec<Cell>> = running
        .iter()
        .filter_map(|row| {
            Some(vec![
                Cell::text(&row.seat),
                Cell::text(row.problem.as_ref()?),
            ])
        })
        .collect();
    if !rows.is_empty() {
        out.table(0, "problems", &["seat", "problem"], &rows);
    }

    let rows: Vec<Vec<Cell>> = ended
        .iter()
        .map(|row| {
            vec![
                Cell::text(&row.summon),
                Cell::text(&row.arena),
                Cell::text(row.problem.clone().unwrap_or_else(|| state(row))),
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

/// What the daemon knows of a session, each on its line.
fn told_by_the_daemon(out: &mut Toon, session: &SessionRow) {
    let its = &session.known;
    let mut line = |key: &str, text: Option<String>| {
        match text {
            Some(text) => out.text(0, key, text),
            None => out.plain(0, key, UNKNOWN),
        };
    };
    line("title", its.title.clone());
    line("parent", its.parent.clone());
    line("since", its.since.map(at));
    line("harness", its.harness.clone());
    line("model", its.model.clone());
    line("effort", its.effort.clone());
    line("branch", its.branch.clone());
    line("head", its.head.as_ref().map(ToString::to_string));
    line("last_work", its.worked_at.map(at));
    line("context", its.context.map(|full| format!("{full}%")));
    match &its.waits_for {
        None => {
            out.plain(0, "waits_for", UNKNOWN);
        }
        Some(waits) if waits.is_empty() => {
            out.plain(0, "waits_for", "nothing");
        }
        Some(waits) => {
            let row = |wait: &WaitView| {
                vec![
                    Cell::text(&wait.on),
                    Cell::text(span(wait.age_ms)),
                    Cell::text(&wait.why),
                ]
            };
            let rows: Vec<Vec<Cell>> = waits.iter().map(row).collect();
            out.table(0, "waits_for", &["for", "since", "why"], &rows);
        }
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
    told_by_the_daemon(out, session);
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
    // Where a terminal is, one can go to it, but to the one he sits at.
    let by_hand = session.summon.rule().as_str() == BY_HAND;
    if !by_hand && !matches!(screen, ScreenView::Gone {}) {
        let switch = format!("session switch {}", ctx.parsed.arg(0));
        hints.push(slayer_only(&ctx.run(&switch, "to go to it")));
    }
}
