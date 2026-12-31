//! `maykr open` and `maykr session switch`: which session the Slayer may
//! have opened, and what the CLI says when it brought him to one.
//!
//! The first line of such an answer is for him: what came of it, and
//! whether an app was asked to show the session, in the words of
//! `maykr-hud`. The fields below it are for whoever goes on from there.

use maykr_api::{OpeningView, SeatOpenedView, ShownView, SwitchedView};
use maykr_core::{ArenaName, BY_HAND, SeatAddress, SummonId};

use crate::args::Parsed;
use crate::render::{Ctx, joined};
use crate::toon::{Cell, Toon};

/// The word that opens a session, and without a role lists what can be
/// opened.
pub const OPEN: [&str; 1] = ["open"];

/// The words of the version before, which opened the role that coordinates
/// and could open no other.
pub const BEFORE: [&str; 2] = ["seat", "open"];

/// What to type in their place.
pub const INSTEAD: &str = "Run `maykr open uac`: it took the place of `maykr seat open`";

/// What the Slayer chose with `--yolo`. `None`: what the role file says.
pub fn yolo(parsed: &Parsed) -> Result<Option<bool>, String> {
    turned(parsed, "yolo")
}

/// What they chose with `--interactive`. `None`: what the role file says.
pub fn interactive(parsed: &Parsed) -> Result<Option<bool>, String> {
    turned(parsed, "interactive")
}

fn turned(parsed: &Parsed, flag: &str) -> Result<Option<bool>, String> {
    match parsed.opt(flag) {
        None => Ok(None),
        Some("on") => Ok(Some(true)),
        Some("off") => Ok(Some(false)),
        Some(other) => Err(format!("--{flag} takes on or off, got {other:?}")),
    }
}

/// A choice says how one role is opened. In front of the list it would be
/// dropped in silence.
pub fn no_choice(parsed: &Parsed) -> Result<(), String> {
    let mut flags = ["harness", "yolo", "interactive"].into_iter();
    match flags.find(|flag| parsed.has(flag)) {
        Some(flag) => Err(format!(
            "--{flag} belongs to a role: name the one to open, as in `maykr open uac`"
        )),
        None => Ok(()),
    }
}

pub(crate) const fn on_or_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// A seat as a person calls it, with its Project.
fn who(seat: &SeatAddress) -> String {
    format!("{} of {}", seat.title(), seat.project)
}

/// Several names in a sentence: `one, two and three`.
fn names(names: &[String]) -> String {
    match names {
        [] => "an app".to_owned(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

/// Whether an app was asked to show a session. One that was is said to be
/// asked: that it did as it was asked, nobody can see. The reason why none
/// was is said whole, in one line.
pub(crate) fn shown(shown: &ShownView) -> String {
    match shown {
        ShownView::Yes { apps } => format!("asked {} to show it", names(apps)),
        ShownView::No { why } => {
            let words: Vec<&str> = why.split_whitespace().collect();
            format!("not shown: {}", words.join(" "))
        }
    }
}

/// Where a person finds a session the daemon started.
fn tab(seat: &SeatAddress, arena: &ArenaName) -> String {
    let (title, project) = (seat.title(), &seat.project);
    format!("It is the tab `{title}` in the session `{project}` of the mux on {arena}")
}

/// The first line, and which session it is about.
fn head(out: &mut Toon, says: &str, seat: &SeatAddress, arena: &ArenaName, id: &SummonId) {
    out.text(0, "result", says)
        .text(0, "seat", seat)
        .text(0, "arena", arena)
        .text(0, "session", id);
}

/// What the Slayer can have opened, and what the role files propose.
pub fn list(out: &mut Toon, hints: &mut Vec<String>, openings: &[OpeningView], ctx: &Ctx) {
    if openings.is_empty() {
        out.plain(0, "openings", "0 roles are opened by hand");
        hints.push(
            "One whose role file has a table [open] is, from the next start of the daemon"
                .to_owned(),
        );
        return;
    }
    let row = |opening: &OpeningView| {
        vec![
            Cell::text(&opening.role),
            Cell::text(&opening.arena),
            Cell::text(&opening.harness),
            joined(&opening.harnesses),
            Cell::bare(on_or_off(opening.yolo)),
            Cell::bare(on_or_off(opening.interactive)),
        ]
    };
    let rows: Vec<Vec<Cell>> = openings.iter().map(row).collect();
    let fields = [
        "role",
        "arena",
        "harness",
        "harnesses",
        "yolo",
        "interactive",
    ];
    out.table(0, "openings", &fields, &rows);

    hints.push(ctx.run("open <role>", "to open one, or to go to it when it is open"));
    hints.push(
        "Add `--harness <name>`, `--yolo on|off` or `--interactive on|off` to open it otherwise than \
         its role file says"
            .to_owned(),
    );
    // The one its role file names may be one this daemon does not run.
    for opening in openings {
        let (role, own) = (&opening.role, &opening.harness);
        if opening.harnesses.contains(own) {
            continue;
        }
        hints.push(match opening.harnesses.first() {
            Some(other) => format!(
                "The harness {own} may not run {role} now: name another with `--harness {other}`"
            ),
            None => {
                format!("The harness {own} may not run {role} now, and there is no other for it")
            }
        });
    }
}

/// A session the Slayer can talk to: opened just now, or open before. How
/// it runs is said of one that was started now, and of no other: he may
/// have chosen otherwise then.
pub fn opened(out: &mut Toon, hints: &mut Vec<String>, opened: &SeatOpenedView, ctx: &Ctx) {
    let SeatOpenedView {
        seat,
        summon,
        arena,
        started,
        stays,
        shown: view,
    } = opened;
    let now = if started.is_some() {
        "is open"
    } else {
        "was open already"
    };
    let until = if *stays {
        ""
    } else {
        ", and ends with its report"
    };
    let says = format!("{} {now}{until} · {}", who(seat), shown(view));
    head(out, &says, seat, arena, summon);
    match started {
        Some(choice) => {
            out.plain(0, "opened", "true");
            out.text(0, "harness", &choice.harness);
            out.plain(0, "yolo", on_or_off(choice.yolo));
            out.plain(0, "interactive", on_or_off(choice.interactive));
        }
        None => {
            let mut flags = ["harness", "yolo", "interactive"].into_iter();
            let chose = flags.any(|flag| ctx.parsed.has(flag));
            let for_nothing = if chose {
                ", and what you chose now counted for nothing"
            } else {
                ""
            };
            let why = format!("false (no-op: one was open already{for_nothing})");
            out.plain(0, "opened", why);
        }
    }
    hints.push(tab(seat, arena));
    // One the daemon started by itself is none a leave would end.
    if *stays {
        hints.push(ctx.run(
            &format!("seat leave {seat}"),
            "to end it; it ends too when you quit its program",
        ));
    }
}

/// A session the Slayer was to be brought to.
pub fn switched(out: &mut Toon, hints: &mut Vec<String>, switched: &SwitchedView, ctx: &Ctx) {
    let SwitchedView {
        seat,
        summon,
        arena,
        shown: view,
    } = switched;
    let says = format!("{} · {}", who(seat), shown(view));
    head(out, &says, seat, arena, summon);
    // Of a seat he took by hand he sits in the terminal himself: the
    // daemon neither named its tab nor reads its screen.
    if summon.rule().as_str() == BY_HAND {
        return;
    }
    hints.push(tab(seat, arena));
    if matches!(view, ShownView::No { .. }) {
        // By the name he gave it: that is the session that was looked for.
        let show = format!("session show {}", ctx.parsed.arg(0));
        hints.push(ctx.run(&show, "to look at its screen from here"));
    }
}
