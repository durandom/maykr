//! The view of all sessions: a line for each, and one for everything the
//! daemon could not look at.

use maykr_api::{ArenaRow, SessionRow};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::{
    BLUE, INK, MUTED, RED, Seen, YELLOW, bold, draw_list, fg, fit, one_row, panel, upto, wrapped,
};
use crate::ask::Sessions;
use crate::hud::Hud;
use crate::{state, words};

/// The fewest columns a name is cut down to before what is said of the
/// session is cut, too.
const NAME: usize = 8;

/// The columns of an age, at the end of a line: `59 min`.
const AGE: usize = 6;

pub(super) fn draw(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let block = panel(String::new());
    let width = block.inner(area).width;
    let (title, lines) = match &hud.sessions {
        None => {
            let asking = "Asking which sessions there are…";
            (String::new(), vec![(None, Line::styled(asking, fg(MUTED)))])
        }
        Some((_, Err(why))) => {
            let says = format!("Which sessions there are is not known: {why}");
            (age(hud), beneath(&says, "", RED, width).collect())
        }
        Some((_, Ok(sessions))) => {
            let title = format!("{}{}", age(hud), without(sessions));
            (title, lines(sessions, width, hud))
        }
    };
    let title = fit(&format!("Sessions{title}"), usize::from(width));
    let block = panel(format!(" {title} "));
    draw_list(frame, area, block, lines, hud.line(), seen);
}

/// How old the list is, and what is done about it.
fn age(hud: &Hud) -> String {
    let Some((asked, _)) = &hud.sessions else {
        return String::new();
    };
    // It asks by itself in a layer: only a list that stays old says so.
    if hud.in_a_layer() && hud.now.unix_millis().saturating_sub(asked.unix_millis()) < 90_000 {
        return String::new();
    }
    let ago = words::ago(*asked, hud.now);
    if hud.asks_for_sessions() {
        format!(" · as of {ago}, asking again…")
    } else {
        format!(" · as of {ago}, `r` asks again")
    }
}

/// What the list says nothing of: a long one may not show it on the screen.
fn without(sessions: &Sessions) -> String {
    let away = |row: &&ArenaRow| row.problem.is_some();
    let arenas = sessions.arenas.iter().filter(away);
    let arenas = arenas.map(|row| row.arena.to_string());
    let projects = sessions.problems.iter().map(|row| row.project.to_string());
    let missing: Vec<String> = arenas.chain(projects).collect();
    if missing.is_empty() {
        return String::new();
    }
    format!(" · without {}", words::names(&missing))
}

type Listed = (Option<usize>, Line<'static>);

/// What a session does. Sketch: in a layer one word out of the small set.
fn does(hud: &Hud, row: &SessionRow) -> String {
    if hud.in_a_layer() {
        return state::agent(row, hud.inbox().into_iter()).word().to_owned();
    }
    words::session(row)
}

fn lines(sessions: &Sessions, width: u16, hud: &Hud) -> Vec<Listed> {
    let columns = Columns::of(&sessions.sessions, usize::from(width), hud);
    let mut lines: Vec<Listed> = Vec::new();
    let mut ended = false;
    for (at, row) in sessions.sessions.iter().enumerate() {
        if has_ended(row) && !ended {
            ended = true;
            lines.push((None, Line::styled("Ended", bold(BLUE))));
        }
        lines.push((Some(at), columns.line(row, width, hud)));
        if let Some(why) = &row.problem {
            lines.extend(beneath(why, "  ", MUTED, width));
        }
    }
    if lines.is_empty() {
        lines.push((None, Line::styled("No session is open.", fg(MUTED))));
    }
    for row in &sessions.arenas {
        if let Some(why) = &row.problem {
            let says = format!("{} does not answer: {why}", row.arena);
            lines.extend(beneath(&says, "", RED, width));
        }
    }
    for row in &sessions.problems {
        let says = format!(
            "the Project {} cannot be read: {}",
            row.project, row.problem
        );
        lines.extend(beneath(&says, "", RED, width));
    }
    lines
}

/// A text that is no session, whole: it cannot be selected.
fn beneath(
    text: &str,
    before: &'static str,
    color: ratatui::style::Color,
    width: u16,
) -> impl Iterator<Item = Listed> {
    let room = usize::from(width).saturating_sub(before.len());
    let room = u16::try_from(room).unwrap_or(u16::MAX);
    let lines = wrapped(&words::line(text), room).into_iter();
    lines.map(move |line| (None, Line::styled(format!("{before}{line}"), fg(color))))
}

fn has_ended(row: &SessionRow) -> bool {
    matches!(row.state.as_str(), "exited" | "absent")
}

/// How wide the parts of a line are, so that they stand beneath each other.
struct Columns {
    project: usize,
    who: usize,
    arena: usize,
    does: usize,
}

impl Columns {
    /// As wide as the widest of each. Where that is too much, the widest
    /// name gives way first, and what a session does last.
    fn of(rows: &[SessionRow], width: usize, hud: &Hud) -> Self {
        let most = |of: &dyn Fn(&SessionRow) -> String| {
            let wide = rows.iter().map(|row| Span::raw(of(row)).width());
            wide.max().unwrap_or_default()
        };
        let mut names = [
            most(&|row| row.seat.project.to_string()),
            most(&|row| row.seat.title()),
            most(&|row| row.arena.to_string()),
        ];
        // Two blanks behind each of the names and the words.
        let room = width.saturating_sub(4 * 2 + AGE);
        let mut does = most(&|row| does(hud, row));
        while names.iter().sum::<usize>() + does > room {
            let widest = names.iter_mut().max().filter(|name| **name > NAME);
            match widest {
                Some(name) => *name -= 1,
                None if does > 0 => does -= 1,
                None => break,
            }
        }
        let [project, who, arena] = names;
        Self {
            project,
            who,
            arena,
            does,
        }
    }

    fn line(&self, row: &SessionRow, width: u16, hud: &Hud) -> Line<'static> {
        let over = has_ended(row);
        let (name, mut color) = match row.status.what.as_str() {
            _ if over => (MUTED, MUTED),
            "error" => (INK, RED),
            _ if row.waits => (INK, YELLOW),
            _ => (INK, INK),
        };
        let column = |text: String, of: usize| {
            let blank = of.saturating_sub(Span::raw(text.as_str()).width());
            format!("{text}{}  ", " ".repeat(blank))
        };
        let project = fit(row.seat.project.as_str(), self.project);
        let who = without_its_middle(&row.seat.title(), self.who);
        let arena = fit(row.arena.as_str(), self.arena);
        let says = fit(&does(hud, row), self.does);
        if hud.in_a_layer() {
            color = super::state_color(state::agent(row, hud.inbox().into_iter()));
        }
        let held = words::held(row).unwrap_or_default();
        one_row(
            vec![
                Span::styled(column(project, self.project), fg(MUTED)),
                Span::styled(column(who, self.who), fg(name)),
                Span::styled(column(arena, self.arena), fg(MUTED)),
                Span::styled(column(says, self.does), fg(color)),
                Span::styled(format!("{held:>AGE$}"), fg(MUTED)),
            ],
            width,
        )
    }
}

/// A name in at most this width that keeps its beginning and its end: the
/// role of a session, and the number of its bead.
fn without_its_middle(name: &str, width: usize) -> String {
    if Span::raw(name).width() <= width || width == 0 {
        return fit(name, width);
    }
    let kept = width - 1;
    let last = upto(name.chars().rev(), kept / 2);
    let last: String = last.chars().rev().collect();
    // What a wide character at the end left over is the beginning's.
    let first = upto(name.chars(), kept - Span::raw(last.as_str()).width());
    format!("{first}…{last}")
}
