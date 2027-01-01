//! The box in which a session is opened: what there is to choose, what it
//! means, and what came of it.

use maykr_api::{SeatOpenedView, ShownView};
use maykr_core::ProjectKey;
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::{
    BLUE, Body, Hit, INK, LEAVE, MUTED, RED, SURFACE, Says, Seen, YELLOW, bold, draw_box, fg, fit,
    inside, on_its_way, one_row, plain, to_the_end, wrapped,
};
use crate::hud::Hud;
use crate::over::{Field, Opening, Opens, Pick};
use crate::words;

const GO: (&str, KeyCode) = ("y open and go there", KeyCode::Char('y'));
const LINE: (&str, KeyCode) = ("↑↓ line", KeyCode::Down);
const CHANGE: (&str, KeyCode) = ("←→ change", KeyCode::Right);
const CHOOSE: (&str, KeyCode) = ("o choose again", KeyCode::Char('o'));
const ASK: (&str, KeyCode) = ("o ask again", KeyCode::Char('o'));

/// The most columns what is chosen takes: what is said of it needs room,
/// too.
const VALUE: usize = 24;

/// The columns before it: the name of the line and an arrow.
const BEFORE: u16 = 14;

/// The columns the name of a fact takes, with the blanks behind it.
const NAME: u16 = 11;

pub(super) fn draw(frame: &mut Frame, hud: &Hud, opening: &Opening, seen: &mut Seen) {
    let title = hud.opens_for().map_or_else(
        || format!("Open a session in {}", opening.project),
        |mission| format!("Open an agent for: {mission}"),
    );
    let width = inside(frame.area());
    let project = &opening.project;
    let lines = match &opening.stage {
        Opens::Asking => Vec::new(),
        Opens::Unknown(why) => red(&format!("What can be opened is not known: {why}")),
        Opens::Nothing => plain(&format!(
            "No role of {project} is opened by hand. One whose role file has a table [open] is, \
             from the next start of the daemon."
        )),
        Opens::Pick(pick) => choice(pick, true, width)
            .chain(meaning(project, pick, width))
            .collect(),
        Opens::Sent(pick) => choice(pick, false, width)
            .chain(meaning(project, pick, width))
            .collect(),
        Opens::Failed(pick, why) => {
            let says = if why.may_be_done() {
                format!(
                    "Whether it was opened is not known. Press `o` and open it again: one that \
                     is open is not opened twice. ({why})"
                )
            } else {
                format!("Not opened: {why}")
            };
            let lines = choice(pick, false, width).chain([Line::default()]);
            lines.chain(red(&says)).collect()
        }
        Opens::Open(opened) => opened_lines(opened, width),
    };
    let says = |end: bool| -> Says {
        match &opening.stage {
            Opens::Asking => {
                let asking = "Asking what can be opened…".to_owned();
                (Some((asking, BLUE)), &[LEAVE])
            }
            // The notice says why not, when the daemon cannot be reached.
            Opens::Unknown(_) | Opens::Nothing if hud.is_down() => (None, &[LEAVE]),
            Opens::Unknown(_) | Opens::Nothing => (None, &[ASK, LEAVE]),
            Opens::Pick(_) if hud.is_down() => (None, &[LEAVE, LINE, CHANGE]),
            Opens::Pick(_) if !end => (Some(to_the_end()), &[LEAVE, LINE, CHANGE]),
            Opens::Pick(_) => {
                let ask = "Shall it be opened?".to_owned();
                (Some((ask, YELLOW)), &[GO, LEAVE, LINE, CHANGE])
            }
            Opens::Sent(_) => (Some(on_its_way()), &[]),
            Opens::Failed(..) => (None, &[CHOOSE, LEAVE]),
            Opens::Open(_) => (None, &[LEAVE]),
        }
    };
    let body = Body::Text(lines, hud.over_scroll);
    let text = draw_box(frame, hud, &title, body, says, seen);
    if matches!(opening.stage, Opens::Pick(_)) {
        let first = hud.over_scroll.min(seen.scroll_max);
        for (line, y) in (usize::from(first)..Field::ALL.len()).zip(text.y..text.bottom()) {
            let row = Rect::new(text.x, y, text.width, 1);
            seen.hits.push((row, Hit::Line(line)));
        }
    }
}

fn red(text: &str) -> Vec<Line<'static>> {
    let lines = plain(text).into_iter();
    lines.map(|line| line.style(fg(RED))).collect()
}

/// The lines of the choice, each in one row. `open`: it can still be
/// changed, and the arrows show where there is something to choose.
fn choice(pick: &Pick, open: bool, width: u16) -> impl Iterator<Item = Line<'static>> {
    let wide = |text: &str| Span::raw(text).width();
    // As wide as the widest there is: nothing moves when another is taken.
    let all = Field::ALL.iter().flat_map(|field| {
        let (mut choices, chosen) = pick.choices(*field);
        choices.push(chosen);
        choices
    });
    let value = all.map(wide).max().unwrap_or_default().min(VALUE);
    Field::ALL.into_iter().enumerate().map(move |(at, field)| {
        let (choices, chosen) = pick.choices(field);
        let (before, after) = if open && choices.len() > 1 {
            ("‹ ", " ›")
        } else {
            ("  ", "  ")
        };
        let chosen = fit(chosen, value);
        let blank = " ".repeat(value - wide(&chosen));
        let (says, color) = note(pick, field).unwrap_or_default();
        let line = one_row(
            vec![
                Span::styled(format!("{:<12}", field.name()), fg(BLUE)),
                Span::styled(before, fg(MUTED)),
                Span::styled(chosen, fg(INK)),
                Span::styled(format!("{after}{blank}  "), fg(MUTED)),
                Span::styled(says, fg(color)),
            ],
            width,
        );
        if open && at == pick.line {
            let style = Style::default().bg(SURFACE).add_modifier(Modifier::BOLD);
            line.style(style)
        } else {
            line
        }
    })
}

/// What there is to say of what is chosen on a line.
fn note(pick: &Pick, field: Field) -> Option<(String, Color)> {
    let opening = pick.opening();
    let only = pick.choices(field).0.len() == 1;
    let says = match field {
        Field::Role if only => "the only one that is opened by hand here",
        Field::Harness if opening.harnesses.is_empty() => "none may run it here",
        Field::Harness if !opening.harnesses.contains(&opening.harness) => {
            let named = &opening.harness;
            let says = format!("its role file names {named}, which may not run here");
            return Some((says, YELLOW));
        }
        Field::Harness if only => "the only one that may run it",
        Field::Role | Field::Harness => return None,
        Field::Yolo if pick.yolo => return Some(("its harness checks nothing".to_owned(), YELLOW)),
        Field::Interactive if pick.interactive => "it asks you at its window",
        Field::Interactive => "it works alone, and asks on beads",
        Field::Yolo if !pick.interactive => "what its role may not do is refused",
        Field::Yolo => "it asks you before what its role may not do",
    };
    Some((says.to_owned(), MUTED))
}

/// What it means to open what is chosen. A harness whose name is cut on its
/// line is named here: a yes is for what can be read.
fn meaning(project: &ProjectKey, pick: &Pick, width: u16) -> Vec<Line<'static>> {
    let opening = pick.opening();
    let mut lines = vec![Line::default()];
    lines.extend(plain(&format!(
        "It gets the tab `{}` in the session `{project}` of the mux on {}. It stays until you \
         leave it, also after a report, and mail for the seat goes to it.",
        opening.seat.title(),
        opening.arena
    )));
    let room = VALUE.min(usize::from(width.saturating_sub(BEFORE)));
    if Span::raw(pick.harness.as_str()).width() > room {
        lines.extend(plain(&format!("It runs on the harness {}.", pick.harness)));
    }
    if pick.yolo {
        let all = "With yolo on it can do whatever the account it runs under can, also while \
                   nobody looks.";
        lines.push(Line::default());
        lines.push(Line::styled(all, fg(YELLOW)));
    }
    lines
}

/// A line of what the daemon said: its name, then what it says. A long one
/// goes on beneath itself.
pub(super) fn told(name: &str, says: &str, width: u16) -> Vec<Line<'static>> {
    let room = width.saturating_sub(NAME).max(NAME);
    let lines = wrapped(says, room).into_iter().enumerate();
    let line = |(at, line): (usize, String)| {
        let name = if at == 0 { name } else { "" };
        Line::from(vec![
            Span::styled(format!("{name:<0$}", usize::from(NAME)), fg(BLUE)),
            Span::styled(line, fg(INK)),
        ])
    };
    lines.map(line).collect()
}

/// What the daemon said of a session it opened, or of one that was open:
/// why no app was asked to show it, and all it takes to find it by hand.
///
/// The mode is what was asked for: what the harness made of it, only the
/// session itself shows. How one runs that was open already nobody says:
/// the choice made here did not count.
fn opened_lines(opened: &SeatOpenedView, width: u16) -> Vec<Line<'static>> {
    let SeatOpenedView {
        seat,
        summon,
        arena,
        started,
        stays,
        shown,
    } = opened;
    let who = words::who(seat);
    let head = match started {
        Some(_) => format!("{who} is open."),
        None => format!(
            "{who} was open already: nothing was started, and what you chose here did not count."
        ),
    };
    let mut lines = vec![Line::styled(head, bold(INK)), Line::default()];
    if let ShownView::No { why } = shown {
        lines.extend(told("not shown", why, width));
    }
    let place = format!(
        "the tab `{}` in the session `{}` of the mux on {arena}",
        seat.title(),
        seat.project
    );
    lines.extend(told("where", &place, width));
    lines.extend(told("session", &format!("{seat}  ({summon})"), width));
    if let Some(started) = started {
        let harness = &started.harness;
        let mode = if started.yolo {
            format!("started with yolo, on the harness {harness}")
        } else if started.interactive {
            format!(
                "started without yolo, on the harness {harness}: it asks you before what its role \
                 may not do"
            )
        } else {
            format!(
                "started without yolo, on the harness {harness}: what its role may not do is \
                 refused"
            )
        };
        if !started.interactive {
            let alone = "it works alone, and puts what it asks on beads";
            lines.extend(told("alone", alone, width));
        }
        lines.extend(told("mode", &mode, width));
    }
    let until = if *stays {
        format!("until you quit it, or run `maykr seat leave {seat}`")
    } else {
        "until it reports: the daemon started it by itself".to_owned()
    };
    lines.extend(told("stays", &until, width));
    lines
}
