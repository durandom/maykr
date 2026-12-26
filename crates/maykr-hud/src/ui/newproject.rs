//! The box "New Project": the path, what the daemon found there, what can
//! be chosen for the onboarding session, and what came of its opening. And
//! the question before such a session is ended.

use maykr_api::{OnboardLookView, OnboardOpenedView, ShownView};
use maykr_core::checkout::{BaseFrom, Layout};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::opening::told;
use super::{
    BLUE, Body, Hit, INK, LEAVE, MAUVE, MUTED, RED, SURFACE, Says, Seen, YELLOW, bold, draw_box,
    fg, fit, inside, on_its_way, one_row, plain, to_the_end,
};
use crate::hud::Hud;
use crate::onboard::{BRING, Ending, Entry, NewProject, Onboards};
use crate::words;

const TITLE: &str = "New Project";

const GO: (&str, KeyCode) = ("y open and go there", KeyCode::Char('y'));
const THERE: (&str, KeyCode) = ("y go there", KeyCode::Char('y'));
const LOOK: (&str, KeyCode) = ("enter look", KeyCode::Enter);
const CHECK: (&str, KeyCode) = ("enter have it checked", KeyCode::Enter);
const DONE: (&str, KeyCode) = ("enter done", KeyCode::Enter);
const TYPE: (&str, KeyCode) = ("enter type", KeyCode::Enter);
const BACK: (&str, KeyCode) = ("esc take it back", KeyCode::Esc);
const LINE: (&str, KeyCode) = ("↑↓ line", KeyCode::Down);
const CHANGE: (&str, KeyCode) = ("←→ change", KeyCode::Right);
const END: (&str, KeyCode) = ("y end it", KeyCode::Char('y'));

/// The most columns what is chosen takes: what is said of it needs room,
/// too.
const VALUE: usize = 24;

/// The columns before it: the name of the line and an arrow.
const BEFORE: usize = 11;

pub(super) fn draw(frame: &mut Frame, hud: &Hud, form: &NewProject, seen: &mut Seen) {
    let width = inside(frame.area());
    let fill = form.stage == Onboards::Fill;
    let lines = match &form.stage {
        Onboards::Open(opened) => opened_lines(opened, width),
        _ => {
            let lines = entries(form, fill, width).into_iter();
            lines.chain(meaning(form)).collect()
        }
    };
    let says = |end: bool| -> Says {
        let error = form.error.clone().map(|error| (error, RED));
        let found = form.found.as_deref();
        let refused = found.and_then(|found| found.refused.clone());
        let refused = refused.map(|why| (why, RED));
        match (&form.stage, form.entry()) {
            (Onboards::Looking(_), _) => {
                let looking = "The daemon looks at the path…".to_owned();
                (Some((looking, BLUE)), &[LEAVE])
            }
            (Onboards::Sent, _) => (Some(on_its_way()), &[]),
            (Onboards::Open(_), _) => (None, &[LEAVE]),
            (Onboards::Fill, Entry::Path) if form.typing.is_some() && found.is_none() => {
                let ask = ("Where is the checkout?".to_owned(), YELLOW);
                (error.or(Some(ask)), &[LOOK, LEAVE])
            }
            (Onboards::Fill, Entry::Path) if form.typing.is_some() => {
                (error.or(refused), &[LOOK, BACK])
            }
            (Onboards::Fill, Entry::Key) if form.typing.is_some() => (error, &[CHECK, BACK]),
            (Onboards::Fill, _) if form.typing.is_some() => (error, &[DONE, BACK]),
            (Onboards::Fill, _) if form.open().is_some() => {
                let key = form.open().map(ToString::to_string).unwrap_or_default();
                let open = format!(
                    "It is being onboarded as {key} already: `y` goes to that session, and \
                     nothing is opened."
                );
                (error.or(Some((open, YELLOW))), &[THERE, TYPE, LEAVE])
            }
            (Onboards::Fill, _) if form.usable().is_none() => {
                (error.or(refused), &[TYPE, LEAVE, LINE, CHANGE])
            }
            // The notice says why not, when the daemon cannot be reached.
            (Onboards::Fill, _) if hud.is_down() => (error, &[LEAVE, LINE, CHANGE]),
            (Onboards::Fill, _) if form.problem().is_some() => {
                let problem = form.problem().cloned().map(|problem| (problem, RED));
                (error.or(problem), &[TYPE, LEAVE, LINE, CHANGE])
            }
            (Onboards::Fill, _) if !end => {
                (error.or(Some(to_the_end())), &[TYPE, LEAVE, LINE, CHANGE])
            }
            (Onboards::Fill, _) => {
                let ask = "Shall the onboarding session be opened?".to_owned();
                (
                    error.or(Some((ask, YELLOW))),
                    &[GO, TYPE, LEAVE, LINE, CHANGE],
                )
            }
        }
    };
    let body = Body::Text(lines, hud.over_scroll);
    let text = draw_box(frame, hud, TITLE, body, says, seen);
    if fill && form.typing.is_none() {
        let first = hud.over_scroll.min(seen.scroll_max);
        let shown = form.entries().len();
        for (line, y) in (usize::from(first)..shown).zip(text.y..text.bottom()) {
            let row = Rect::new(text.x, y, text.width, 1);
            seen.hits.push((row, Hit::Line(line)));
        }
    }
}

/// A text with the cursor in it, in so many columns: where it is longer,
/// the part around the cursor.
fn typed(before: &str, after: &str, room: usize) -> Vec<Span<'static>> {
    let before: Vec<char> = before.chars().collect();
    let after: Vec<char> = after.chars().collect();
    let kept = before.len().min(room.saturating_sub(1));
    let before: String = before[before.len() - kept..].iter().collect();
    let rest = room.saturating_sub(kept + 1).min(after.len());
    let after: String = after[..rest].iter().collect();
    vec![
        Span::styled(before, fg(INK)),
        Span::styled("▏", fg(MAUVE)),
        Span::styled(after, fg(INK)),
    ]
}

/// The lines of the box, each in one row. `open`: they can still be
/// changed, and the arrows show where there is something to choose.
fn entries(form: &NewProject, open: bool, width: u16) -> Vec<Line<'static>> {
    let wide = |text: &str| Span::raw(text.to_owned()).width();
    let shown = form.entries();
    // As wide as the widest there is: nothing moves when another is taken.
    let all = shown.iter().filter(|entry| **entry != Entry::Path);
    let all = all.flat_map(|entry| {
        let (mut choices, chosen) = form.choices(*entry);
        choices.push(chosen);
        choices
    });
    // One more for the cursor of a line that is typed in.
    let value = all.map(|text| wide(&text) + 1).max().unwrap_or_default();
    let value = value.min(VALUE);
    let room = usize::from(width).saturating_sub(BEFORE);
    let lines = shown.iter().enumerate().map(|(at, entry)| {
        let here = open && at == form.line;
        let typing = here && form.typing.is_some();
        let (choices, chosen) = form.choices(*entry);
        let (before, after) = if open && choices.len() > 1 {
            ("‹ ", " ›")
        } else {
            ("  ", "  ")
        };
        let mut pieces = vec![
            Span::styled(format!("{:<9}", entry.name()), fg(BLUE)),
            Span::styled(before, fg(MUTED)),
        ];
        let sides = form
            .typed(*entry)
            .filter(|_| typing)
            .map(|text| text.sides());
        if *entry == Entry::Path {
            match sides {
                Some((before, after)) => pieces.extend(typed(&before, &after, room)),
                None => pieces.push(Span::styled(fit(&chosen, room), fg(INK))),
            }
        } else {
            let text = match sides {
                Some((before, after)) => typed(&before, &after, value),
                None => vec![Span::styled(fit(&chosen, value), fg(INK))],
            };
            let taken: usize = text.iter().map(Span::width).sum();
            let blank = " ".repeat(value.saturating_sub(taken));
            let (says, color) = note(form, *entry).unwrap_or_default();
            pieces.extend(text);
            pieces.push(Span::styled(format!("{after}{blank} "), fg(MUTED)));
            pieces.push(Span::styled(says, fg(color)));
        }
        let line = one_row(pieces, width);
        if here {
            let style = Style::default().bg(SURFACE).add_modifier(Modifier::BOLD);
            line.style(style)
        } else {
            line
        }
    });
    lines.collect()
}

/// What there is to say of what stands on a line.
fn note(form: &NewProject, entry: Entry) -> Option<(String, Color)> {
    let found = form.found.as_deref()?;
    let only = form.choices(entry).0.len() == 1;
    let says = match entry {
        Entry::Path => return None,
        Entry::Key if found.key_problem.is_some() => {
            return Some(("cannot be used: see below".to_owned(), RED));
        }
        Entry::Key => {
            let key = form.key.text();
            let old = found.checkout.old.as_ref();
            let prefix = old.and_then(|old| old.prefix.as_deref());
            let name = found.repository.as_ref().map(|repository| {
                let path = repository.path();
                path.rsplit('/').next().unwrap_or(path).to_owned()
            });
            let name = name.or_else(|| found.checkout.name.clone());
            let named = name.is_some_and(|name| name.eq_ignore_ascii_case(&key));
            if prefix == Some(key.as_str()) {
                "what the ids of the old beads begin with"
            } else if named && old.is_some() && prefix.is_none() {
                // No file of the store says it, and no tool is run to look.
                let says = "its name; the old ids may begin otherwise";
                return Some((says.to_owned(), YELLOW));
            } else if named {
                "the name of the repository"
            } else {
                return None;
            }
        }
        Entry::Remote => {
            let remotes = found.checkout.remotes.iter();
            let chosen = remotes.clone().find(|remote| remote.name == form.remote)?;
            return Some((words::line(&chosen.url), MUTED));
        }
        Entry::Base if form.base.text() != found.base => return None,
        Entry::Base => match found.checkout.base_from {
            BaseFrom::Checkout => "as the checkout says",
            BaseFrom::Remote => "as the remote says",
            BaseFrom::Nobody => "nobody names one: this is assumed",
        },
        Entry::Arena if only => "the only one the daemon onboards in",
        Entry::Arena => return None,
        Entry::Old if found.checkout.old.is_none() => "no old bead store is in the checkout",
        Entry::Old if form.choices(entry).1 == BRING => "as `maykr onboard --adopt-from` does",
        Entry::Old => "they stay where they are, for `maykr project adopt`",
        Entry::Harness if found.harnesses.is_empty() => "none may run it here",
        Entry::Harness if !found.harnesses.contains(&found.harness) => {
            let named = words::line(&found.harness);
            let says = format!("{named} is named for it, which may not run here");
            return Some((says, YELLOW));
        }
        Entry::Harness if only => "the only one that may run it",
        Entry::Harness => return None,
        Entry::Yolo if form.yolo => return Some(("its harness checks nothing".to_owned(), YELLOW)),
        Entry::Yolo => "it asks you before what its role may not do",
    };
    Some((says.to_owned(), MUTED))
}

/// What was found at the path, in a sentence or two.
fn facts(found: &OnboardLookView) -> String {
    let checkout = &found.checkout;
    let top = checkout.top.as_ref().map(|top| top.display().to_string());
    let lies = match checkout.layout {
        Layout::Plain => "is a plain clone",
        Layout::Worktree => "is the main checkout of the worktree that was named: a clone",
        Layout::LoneWorktree => "is a worktree of a repository without a main checkout",
        Layout::BareWithWorktrees => {
            "holds a bare repository (`.bare`) and its worktrees beside it: a clone"
        }
        Layout::Bare => "A bare repository",
    };
    let of = found.repository.as_ref().map(|repository| {
        let (path, host) = (repository.path(), repository.host());
        format!(" of {path} on {host}")
    });
    let of = of.unwrap_or_default();
    let mut says = match top {
        Some(top) => format!("{top} {lies}{of}."),
        None => format!("{lies}{of}."),
    };
    if !checkout.signs.is_empty() {
        says.push_str(&format!(" Found there: {}.", checkout.signs.join(", ")));
    }
    if let Some(old) = &checkout.old {
        let at = if Some(&old.dir) == checkout.top.as_ref() {
            "it".to_owned()
        } else {
            old.dir.display().to_string()
        };
        says.push_str(&format!(" An old bead store is in {at}{}.", old.says()));
        if old.prefix.is_none() {
            says.push_str(
                " No file of it says what its ids begin with, and the daemon runs no tool to \
                 look: the preview in the session names them.",
            );
        }
    }
    words::line(&says)
}

/// What it means to open what is chosen, beneath the lines.
fn meaning(form: &NewProject) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default()];
    let Some(found) = form.found.as_deref() else {
        lines.extend(plain(
            "The checkout of the repository that shall become a Project, on the Arena the daemon \
             onboards in. `~` is your home there. The daemon looks at it and changes nothing.",
        ));
        return lines;
    };
    lines.extend(plain(&facts(found)));
    if form.usable().is_none() {
        return lines;
    }
    let key = match &found.key {
        Some(key) => format!("`{key}`"),
        None => "of its key".to_owned(),
    };
    lines.push(Line::default());
    lines.extend(plain(&format!(
        "The session gets the tab `onboard` in the session {key} of the mux on {} and works in \
         the checkout itself, not in a worktree. It holds no seat: every `maykr` command it runs \
         is yours. The Project comes to be only by its `maykr onboard … --apply` on your yes: \
         until then nothing is kept.",
        found.arena
    )));
    if form.yolo {
        let all = "With yolo on it can do whatever the account it runs under can, also while \
                   nobody looks.";
        lines.push(Line::default());
        lines.push(Line::styled(all, fg(YELLOW)));
    }
    lines
}

/// What the daemon said of the session it opened, or of one that was open:
/// why no app was asked to show it, and all it takes to find it by hand.
fn opened_lines(opened: &OnboardOpenedView, width: u16) -> Vec<Line<'static>> {
    let OnboardOpenedView {
        key,
        summon,
        arena,
        path,
        started,
        shown,
    } = opened;
    let head = match started {
        Some(_) => format!("The onboarding session of {key} is open."),
        None => format!(
            "The onboarding session of {key} was open already: nothing was started, and what \
             you chose here did not count."
        ),
    };
    let mut lines = vec![Line::styled(head, bold(INK)), Line::default()];
    if let ShownView::No { why } = shown {
        lines.extend(told("not shown", why, width));
    }
    let place = format!("the tab `onboard` in the session `{key}` of the mux on {arena}");
    lines.extend(told("where", &place, width));
    lines.extend(told("works in", &words::line(path), width));
    lines.extend(told("session", &summon.to_string(), width));
    if let Some(started) = started {
        let harness = words::line(&started.harness);
        let mode = if started.yolo {
            format!("started with yolo, on the harness {harness}")
        } else {
            format!(
                "started without yolo, on the harness {harness}: it asks you before what its role \
                 may not do"
            )
        };
        lines.extend(told("mode", &mode, width));
    }
    let until = format!(
        "until its last step, `maykr onboard close {key}`. `x` among the sessions (`S`) ends \
         it, too."
    );
    lines.extend(told("stays", &until, width));
    lines
}

/// The question before an onboarding session is ended.
pub(super) fn draw_ending(frame: &mut Frame, hud: &Hud, ending: &Ending, seen: &mut Seen) {
    let title = format!("End the onboarding session of {}", ending.key);
    let lines = plain(
        "Its program is stopped and its tab closes. Nothing of the session is kept. A Project it \
         has made stays; one it has not made yet is not made.",
    );
    let says = |end: bool| -> Says {
        if ending.sent {
            (Some(on_its_way()), &[])
        } else if hud.is_down() {
            (None, &[LEAVE])
        } else if !end {
            (Some(to_the_end()), &[LEAVE])
        } else {
            let ask = "Shall it be ended?".to_owned();
            (Some((ask, YELLOW)), &[END, LEAVE])
        }
    };
    draw_box(
        frame,
        hud,
        &title,
        Body::Text(lines, hud.over_scroll),
        says,
        seen,
    );
}
