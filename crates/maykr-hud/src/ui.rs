//! Draws the browser from its state, and says what was drawn where.
//!
//! The colours, the panes that stand side by side or one above the other,
//! the pinned line of keys and the reading of a review to its end come
//! from beads-tui (`NOTICE.md`).

use maykr_api::{
    AffectedView, BeadRow, BeadView, BriefingView, InboxView, SeatOpenedView, SteeringView,
};
use maykr_core::harness::Choice;
use maykr_core::steering::{Action, is_reserved_metadata};
use maykr_core::{BeadState, ChangeKind, InboxKind};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph, Wrap};

use crate::ask::{Detail, Trouble};
use crate::hud::{Hud, Known, Link, OLD, RETRY, View};
use crate::over::{Editor, Kind, Opening, Opens, Stage, Steer, Step};
use crate::{tree, words, work};

const INK: Color = Color::Rgb(205, 214, 244);
const MUTED: Color = Color::Rgb(127, 132, 156);
const SURFACE: Color = Color::Rgb(49, 50, 68);
const MAUVE: Color = Color::Rgb(203, 166, 247);
const BLUE: Color = Color::Rgb(137, 180, 250);
const GREEN: Color = Color::Rgb(166, 227, 161);
const YELLOW: Color = Color::Rgb(249, 226, 175);
const RED: Color = Color::Rgb(243, 139, 168);

/// How many lines of the Briefing are pinned.
const PINNED: u16 = 3;

/// What lies at a place of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    /// The name of a key.
    Key(KeyCode),
    /// A line of the list, by its place.
    Line(usize),
    /// A text that can be moved.
    Text,
}

/// What a drawing showed: the way back from the screen to the state.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub(crate) hits: Vec<(Rect, Hit)>,
    /// How far down the text goes.
    pub(crate) scroll_max: u16,
    /// The end of the text was on the screen.
    pub(crate) end: bool,
}

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn panel(title: String) -> Block<'static> {
    Block::bordered()
        .title(title)
        .title_style(bold(MAUVE))
        .border_style(fg(SURFACE))
        .padding(Padding::horizontal(1))
}

/// A line of a text: its name, then what it says.
fn fact(name: &str, says: impl AsRef<str>) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{name}  "), fg(BLUE)),
        Span::styled(words::line(says.as_ref()), fg(INK)),
    ])
}

fn plain(text: &str) -> Vec<Line<'static>> {
    let lines = words::lines(text).into_iter();
    lines.map(|line| Line::styled(line, fg(INK))).collect()
}

fn section(lines: &mut Vec<Line<'static>>, name: &str, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    lines.push(Line::default());
    lines.push(Line::styled(name.to_owned(), bold(BLUE)));
    lines.extend(plain(text));
}

/// Two panes: side by side where there is room, else one above the other.
fn panes(area: Rect, first: u16) -> (Rect, Rect) {
    let direction = if area.width >= 100 {
        Direction::Horizontal
    } else {
        Direction::Vertical
    };
    let panes = Layout::default()
        .direction(direction)
        .constraints([
            Constraint::Percentage(first),
            Constraint::Percentage(100 - first),
        ])
        .split(area);
    (panes[0], panes[1])
}

/// Draws the whole screen.
pub fn draw(frame: &mut Frame, hud: &Hud) -> Seen {
    let mut seen = Seen::default();
    if let Some(editor) = &hud.editor {
        draw_editor(frame, hud, editor, &mut seen);
    } else if let Some(steer) = &hud.steer {
        draw_steer(frame, hud, steer, &mut seen);
    } else if let Some(opening) = &hud.opening {
        draw_opening(frame, hud, opening, &mut seen);
    } else {
        draw_view(frame, hud, &mut seen);
    }
    seen
}

fn draw_view(frame: &mut Frame, hud: &Hud, seen: &mut Seen) {
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(frame.area());
    draw_head(frame, head, hud, seen);
    draw_foot(frame, foot, hud, seen);
    match &hud.link {
        Link::Down { why, .. } => return draw_down(frame, body, why),
        Link::Asking => {
            return frame.render_widget(Line::styled(" Asking the daemon…", fg(MUTED)), body);
        }
        Link::Up { .. } => {}
    }
    if hud.view == View::Projects {
        return draw_projects(frame, body, hud, seen);
    }
    if hud.view == View::Inbox && hud.pages.is_empty() {
        return draw_inbox(frame, body, hud, seen);
    }
    let Some(known) = hud.known() else {
        let none = " No Project is open: `p` shows them.";
        return frame.render_widget(Line::styled(none, fg(MUTED)), body);
    };
    if let Some(why) = &known.trouble {
        let block = panel(format!(" {} is not available ", known.key));
        let mut lines = plain(&why.to_string());
        lines.push(Line::default());
        let more =
            "Nothing is shown of it, because nothing is known now. The other Projects go on.";
        lines.push(Line::styled(more, fg(MUTED)));
        let text = Paragraph::new(lines).wrap(Wrap { trim: false });
        return frame.render_widget(text.block(block), body);
    }
    let Some(shown) = &hud.shown else {
        let reading = format!(" Reading {}…", known.key);
        return frame.render_widget(Line::styled(reading, fg(MUTED)), body);
    };
    if !hud.pages.is_empty() {
        return draw_page(frame, body, hud, seen);
    }
    if hud.view == View::Briefing {
        let lines = briefing_lines(&shown.briefing);
        let block = panel(briefing_title(&shown.briefing, hud));
        return draw_text(frame, body, block, lines, hud.scroll, seen);
    }
    // The Briefing is pinned on top, where it leaves room for the rest.
    let pinned = if body.height >= 14 { PINNED + 2 } else { 0 };
    let [card, body] =
        Layout::vertical([Constraint::Length(pinned), Constraint::Fill(1)]).areas(body);
    if pinned > 0 {
        let mut lines = briefing_lines(&shown.briefing);
        if lines.len() > usize::from(PINNED) {
            lines.truncate(usize::from(PINNED) - 1);
            lines.push(Line::styled("… `v` shows all of it", fg(MUTED)));
        }
        let block = panel(briefing_title(&shown.briefing, hud));
        frame.render_widget(Paragraph::new(lines).block(block), card);
        seen.hits.push((card, Hit::Key(KeyCode::Char('v'))));
    }
    let (list, text) = panes(body, 50);
    if hud.view == View::Work {
        draw_work(frame, list, hud, seen);
    } else {
        draw_tree(frame, list, hud, known, seen);
    }
    draw_bead(frame, text, hud, seen);
}

/// The way to the daemon, in red letters, and nothing else.
fn draw_down(frame: &mut Frame, area: Rect, why: &Trouble) {
    let (title, advice) = down(why);
    let mut lines = vec![Line::styled(title, bold(RED)), Line::default()];
    lines.extend(plain(&why.to_string()));
    lines.push(Line::default());
    lines.extend(plain("Nothing is shown, because nothing is known now."));
    lines.extend(plain(&advice));
    let text = Paragraph::new(lines).wrap(Wrap { trim: false });
    frame.render_widget(text.block(panel(String::new())), area);
}

/// What is wrong with the way to the daemon, and what to do.
fn down(why: &Trouble) -> (&'static str, String) {
    let again = format!(
        "The browser asks again every {} s; `r` asks at once.",
        RETRY / 1000
    );
    match why {
        Trouble::NotLoggedIn(_) => (
            "You are not logged in on this device",
            "Run `maykr login` in a shell of this device. The browser finds the login by itself."
                .to_owned(),
        ),
        Trouble::Silent(_) => ("The daemon does not answer", again),
        Trouble::Garbled(_) => (
            "What answers is not a daemon of this version",
            format!("Check MAYKR_DAEMON. {again}"),
        ),
        Trouble::Unreachable(_) | Trouble::Refused { .. } => (
            "The daemon cannot be reached",
            format!("Check MAYKR_DAEMON and that the daemon runs. {again}"),
        ),
    }
}

fn draw_head(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let up = matches!(hud.link, Link::Up { .. });
    let inbox = if up {
        // A Project that was not read may hold more.
        let unknown = hud.projects.iter().any(|known| !known.read());
        format!(
            "Inbox {}{}",
            hud.inbox().len(),
            if unknown { "?" } else { "" }
        )
    } else {
        "Inbox".to_owned()
    };
    let tabs = [
        ('p', View::Projects, "Projects".to_owned()),
        ('b', View::Beads, "Beads".to_owned()),
        ('w', View::Work, "Work".to_owned()),
        ('i', View::Inbox, inbox),
        ('v', View::Briefing, "Briefing".to_owned()),
    ];
    let mut spans = Vec::new();
    let mut x = area.x;
    for (key, view, name) in tabs {
        let style = if hud.view == view {
            Style::default().bg(MAUVE).fg(Color::Black)
        } else {
            fg(BLUE)
        };
        let span = Span::styled(format!(" {key} {name} "), style);
        let width = u16::try_from(span.width()).unwrap_or(u16::MAX);
        if x.saturating_add(width) <= area.right() && area.height > 0 {
            let place = Rect::new(x, area.y, width, 1);
            seen.hits.push((place, Hit::Key(KeyCode::Char(key))));
        }
        x = x.saturating_add(width);
        spans.push(span);
    }
    let project = hud.open.as_ref().map_or("no Project", |open| open.as_str());
    let mut state = vec![Span::styled(format!(" {project} "), bold(INK))];
    if let Link::Up { heard } = &hud.link {
        let quiet = hud.now.unix_millis().saturating_sub(heard.unix_millis());
        if quiet >= OLD {
            let age = words::span(*heard, hud.now);
            let old = format!("not heard from the daemon for {age}: this may be out of date");
            state.push(Span::styled(old, bold(RED)));
        } else {
            state.push(Span::styled("as the daemon has it now", fg(MUTED)));
        }
    }
    let lines = vec![Line::from(spans), Line::from(state)];
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_foot(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let [says, keys] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let filter = hud.known().map_or("", |known| &known.place.shown.filter);
    let line = if hud.typing {
        Line::from(vec![
            Span::styled(format!(" /{}", words::line(filter)), bold(MAUVE)),
            Span::styled("▏  enter keeps it · esc clears it", fg(MUTED)),
        ])
    } else if let Some(message) = &hud.message {
        Line::styled(format!(" {}", words::line(message)), fg(YELLOW))
    } else if let Some(news) = hud.news.as_ref().filter(|_| !hud.is_down()) {
        let what = words::change(&news.what);
        let ago = words::ago(news.at, hud.now);
        let news = format!(" {ago}  {}  {}: {what}", news.bead, news.actor);
        Line::styled(news, fg(MUTED))
    } else {
        Line::default()
    };
    frame.render_widget(line, says);
    let named: &[(&str, KeyCode)] = if hud.is_down() {
        &[("r ask again", KeyCode::Char('r'))]
    } else if !hud.pages.is_empty() {
        &[
            ("esc back", KeyCode::Esc),
            ("tab next", KeyCode::Tab),
            ("enter follow", KeyCode::Enter),
            ("l log", KeyCode::Char('l')),
            ("g go", KeyCode::Char('g')),
            ("h hold", KeyCode::Char('h')),
            ("G go back", KeyCode::Char('G')),
            ("H hold off", KeyCode::Char('H')),
            ("c comment", KeyCode::Char('c')),
            ("+ label", KeyCode::Char('+')),
            ("- label", KeyCode::Char('-')),
        ]
    } else {
        match hud.view {
            View::Projects => &[
                ("enter open", KeyCode::Enter),
                OPEN,
                ("r read anew", KeyCode::Char('r')),
            ],
            View::Inbox => &[
                ("a answer", KeyCode::Char('a')),
                ("d dismiss", KeyCode::Char('d')),
                ("enter open the bead", KeyCode::Enter),
                OPEN,
                ("r read anew", KeyCode::Char('r')),
            ],
            View::Briefing => &[OPEN, ("r read anew", KeyCode::Char('r'))],
            View::Beads => &[
                ("enter open", KeyCode::Enter),
                ("g go", KeyCode::Char('g')),
                ("h hold", KeyCode::Char('h')),
                ("G go back", KeyCode::Char('G')),
                ("H hold off", KeyCode::Char('H')),
                ("c comment", KeyCode::Char('c')),
                ("+ label", KeyCode::Char('+')),
                ("- label", KeyCode::Char('-')),
                ("/ find", KeyCode::Char('/')),
                ("x all", KeyCode::Char('x')),
                ("s closed", KeyCode::Char('s')),
                ("space fold", KeyCode::Char(' ')),
            ],
            View::Work => &[
                ("enter open", KeyCode::Enter),
                ("g go", KeyCode::Char('g')),
                ("h hold", KeyCode::Char('h')),
                ("G go back", KeyCode::Char('G')),
                ("H hold off", KeyCode::Char('H')),
                ("c comment", KeyCode::Char('c')),
                ("+ label", KeyCode::Char('+')),
                ("- label", KeyCode::Char('-')),
                OPEN,
            ],
        }
    };
    let quit = [("q quit", KeyCode::Char('q'))];
    draw_keys(frame, keys, named.iter().chain(&quit), seen);
}

/// The key that has a session of the UAC opened, as the line of keys names
/// it where there is room for it. It asks first (`draw_opening`): a key on
/// the screen can be clicked.
const OPEN: (&str, KeyCode) = ("u open the UAC", KeyCode::Char('u'));

/// The line of keys. One that does not fit whole is not shown and cannot
/// be clicked.
fn draw_keys<'a>(
    frame: &mut Frame,
    area: Rect,
    keys: impl Iterator<Item = &'a (&'a str, KeyCode)>,
    seen: &mut Seen,
) {
    if area.height == 0 {
        return;
    }
    let mut x = area.x.saturating_add(1);
    for (name, key) in keys {
        let span = Span::styled((*name).to_owned(), fg(MUTED));
        let width = u16::try_from(span.width()).unwrap_or(u16::MAX);
        if x.saturating_add(width) > area.right() {
            return;
        }
        let place = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(span), place);
        seen.hits.push((place, Hit::Key(*key)));
        x = x.saturating_add(width + 2);
    }
}

/// A list: its lines, some of which can be selected. The selected one is
/// kept in the middle, where the list is longer than its place.
fn draw_list(
    frame: &mut Frame,
    area: Rect,
    block: Block<'static>,
    lines: Vec<(Option<usize>, Line<'static>)>,
    selected: usize,
    seen: &mut Seen,
) {
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let height = usize::from(inner.height);
    let at = lines.iter().position(|(line, _)| *line == Some(selected));
    let most = lines.len().saturating_sub(height);
    let first = at.unwrap_or(0).saturating_sub(height / 2).min(most);
    let shown = lines.into_iter().skip(first).take(height);
    for (y, (place, line)) in (inner.y..).zip(shown) {
        let area = Rect::new(inner.x, y, inner.width, 1);
        let line = if place == Some(selected) {
            let style = Style::default().bg(SURFACE).add_modifier(Modifier::BOLD);
            frame.render_widget(Block::default().style(style), area);
            line.style(style)
        } else {
            line
        };
        frame.render_widget(line, area);
        if let Some(place) = place {
            seen.hits.push((area, Hit::Line(place)));
        }
    }
}

/// A text that is as long as it is. What was drawn of it is noted.
fn draw_text(
    frame: &mut Frame,
    area: Rect,
    block: Block<'static>,
    lines: Vec<Line<'static>>,
    scroll: u16,
    seen: &mut Seen,
) {
    let inner = block.inner(area);
    let text = Paragraph::new(lines).wrap(Wrap { trim: false });
    let most = text.line_count(inner.width);
    let max = most.saturating_sub(usize::from(inner.height));
    seen.scroll_max = u16::try_from(max).unwrap_or(u16::MAX);
    let scroll = scroll.min(seen.scroll_max);
    // In a slit nothing can be read, whatever is drawn.
    seen.end = scroll == seen.scroll_max && inner.width >= 24 && inner.height > 0;
    frame.render_widget(text.block(block).scroll((scroll, 0)), area);
    seen.hits.push((area, Hit::Text));
}

/// A text in one line of at most this width.
fn fit(text: &str, width: usize) -> String {
    let text = words::line(text);
    if Span::raw(text.as_str()).width() <= width {
        return text;
    }
    let mut fitted = String::new();
    let mut left = width.saturating_sub(1);
    for c in text.chars() {
        let wide = Span::raw(c.to_string()).width();
        if wide > left {
            break;
        }
        left -= wide;
        fitted.push(c);
    }
    if width > 0 {
        fitted.push('…');
    }
    fitted
}

fn briefing_title(card: &BriefingView, hud: &Hud) -> String {
    match card.updated.filter(|_| card.text.is_some()) {
        Some(updated) => format!(" Briefing · written {} ", words::ago(updated, hud.now)),
        None => " Briefing ".to_owned(),
    }
}

fn briefing_lines(card: &BriefingView) -> Vec<Line<'static>> {
    match card.text.as_deref().filter(|text| !text.trim().is_empty()) {
        Some(text) => plain(text),
        None => vec![Line::styled(
            "No Briefing is written yet: the UAC writes it.",
            fg(MUTED),
        )],
    }
}

fn draw_projects(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let line = |(at, known): (usize, &Known)| {
        let (says, color) = match &known.trouble {
            Some(why) => (format!("not available: {why}"), RED),
            None if !known.read() => ("asking…".to_owned(), MUTED),
            None => match known.inbox.len() {
                0 => ("nothing waits for you".to_owned(), MUTED),
                1 => ("1 thing waits for you".to_owned(), YELLOW),
                n => (format!("{n} things wait for you"), YELLOW),
            },
        };
        let open = Some(&known.key) == hud.open.as_ref();
        let line = Line::from(vec![
            Span::styled(if open { "● " } else { "  " }, fg(GREEN)),
            Span::styled(format!("{:<24} ", known.key.as_str()), bold(INK)),
            Span::styled(words::line(&says), fg(color)),
        ]);
        (Some(at), line)
    };
    let mut lines: Vec<_> = hud.projects.iter().enumerate().map(line).collect();
    if lines.is_empty() {
        let none = "There is no Project yet. `maykr onboard` in its checkout adds one.";
        lines.push((None, Line::styled(none, fg(MUTED))));
    }
    draw_list(
        frame,
        area,
        panel(" Projects ".to_owned()),
        lines,
        hud.line(),
        seen,
    );
}

fn state_mark(state: BeadState) -> Span<'static> {
    match state {
        BeadState::Open => Span::styled("○ ", fg(BLUE)),
        BeadState::InProgress => Span::styled("◆ ", fg(YELLOW)),
        BeadState::Closed => Span::styled("✓ ", fg(GREEN)),
    }
}

/// Go and hold in words, each for itself.
fn steering_marks(steering: Option<&SteeringView>) -> Vec<Span<'static>> {
    let Some(says) = steering else {
        return vec![Span::styled(" steering unknown", fg(RED))];
    };
    let mut marks = Vec::new();
    if says.go_in_effect {
        marks.push(Span::styled(" go", fg(GREEN)));
    }
    if says.hold.is_some() {
        marks.push(Span::styled(" hold", bold(RED)));
    }
    marks
}

/// One bead in one line: `front`, the title as far as it fits, then `back`.
fn bead_line(
    front: Vec<Span<'static>>,
    row: &BeadRow,
    back: Vec<Span<'static>>,
    width: u16,
) -> Line<'static> {
    let id = Span::styled(format!(" {}", row.id), fg(MUTED));
    let wide = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    let taken = wide(&front) + id.width() + wide(&back);
    let title = fit(&row.title, usize::from(width).saturating_sub(taken));
    let mut spans = front;
    spans.push(Span::styled(title, fg(INK)));
    spans.push(id);
    spans.extend(back);
    Line::from(spans)
}

fn draw_tree(frame: &mut Frame, area: Rect, hud: &Hud, known: &Known, seen: &mut Seen) {
    let shown = &known.place.shown;
    let beads = hud.beads();
    let mut title = " Beads ".to_owned();
    if !shown.filter.is_empty() {
        title.push_str(&format!("· /{} ", words::line(&shown.filter)));
    }
    if shown.closed {
        title.push_str("· with the closed ones ");
    }
    let block = panel(title);
    let width = block.inner(area).width;
    let lines = tree::lines(beads, shown);
    let line = |(place, line): (usize, tree::Line)| {
        let row = &beads[line.at];
        let mark = match (line.branch, line.folded) {
            (true, true) => "▸ ",
            (true, false) => "▾ ",
            (false, _) => "  ",
        };
        let front = vec![
            Span::raw("  ".repeat(line.depth)),
            Span::styled(mark, fg(MUTED)),
            state_mark(row.state),
        ];
        let back = steering_marks(row.steering.as_ref());
        (Some(place), bead_line(front, row, back, width))
    };
    let mut lines: Vec<_> = lines.into_iter().enumerate().map(line).collect();
    if lines.is_empty() {
        lines.push((None, Line::styled("No bead to show here.", fg(MUTED))));
    }
    draw_list(frame, area, block, lines, hud.line(), seen);
}

fn draw_work(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let block = panel(" Work ".to_owned());
    let width = block.inner(area).width;
    let beads = hud.beads();
    let mut lines = Vec::new();
    let mut last = None;
    for (place, (group, at)) in work::lines(beads).into_iter().enumerate() {
        if last != Some(group) {
            last = Some(group);
            lines.push((None, Line::styled(group.title(), bold(BLUE))));
        }
        let row = &beads[at];
        let mut back = steering_marks(row.steering.as_ref());
        if let Some(waits) = row.steering.as_ref().map(|says| says.blocked_by.len())
            && waits > 0
        {
            back.push(Span::styled(format!(" waits for {waits}"), fg(YELLOW)));
        }
        if let Some(owner) = &row.owner {
            back.push(Span::styled(format!(" {}", owner.role), fg(MAUVE)));
        }
        let front = vec![Span::raw("  "), state_mark(row.state)];
        lines.push((Some(place), bead_line(front, row, back, width)));
    }
    if lines.is_empty() {
        lines.push((None, Line::styled("No work is open.", fg(MUTED))));
    }
    draw_list(frame, area, block, lines, hud.line(), seen);
}

/// The selected bead beside its list.
fn draw_bead(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let lines = hud.bead().map_or_else(Vec::new, |_| bead_lines(hud));
    draw_text(
        frame,
        area,
        panel(" Bead ".to_owned()),
        lines,
        hud.scroll,
        seen,
    );
}

fn draw_page(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let (text, side) = panes(area, 70);
    let related = hud.related().into_iter().enumerate();
    let mut lines: Vec<_> = related
        .map(|(at, (how, bead))| {
            let title = hud.row(&bead).map_or("", |row| &row.title);
            let line = Line::from(vec![
                Span::styled(format!("{how} "), fg(BLUE)),
                Span::styled(words::line(title), fg(INK)),
                Span::styled(format!(" {bead}"), fg(MUTED)),
            ]);
            (Some(at), line)
        })
        .collect();
    if lines.is_empty() {
        lines.push((None, Line::styled("no other bead", fg(MUTED))));
    }
    let block = panel(" Hangs together with ".to_owned());
    draw_list(frame, side, block, lines, hud.related_at, seen);
    let title = if hud.log { " Bead · log " } else { " Bead " };
    let lines = bead_lines(hud);
    draw_text(
        frame,
        text,
        panel(title.to_owned()),
        lines,
        hud.scroll,
        seen,
    );
}

/// What is known of the bead the keys act upon. Never what was read of
/// another one.
fn bead_lines(hud: &Hud) -> Vec<Line<'static>> {
    let Some((_, bead)) = hud.bead() else {
        return Vec::new();
    };
    match &hud.detail {
        Some((of, _, Ok(detail))) if *of == bead => detail_lines(detail, hud),
        Some((of, _, Err(why))) if *of == bead => {
            let mut lines = vec![Line::styled(format!("{bead} cannot be read"), bold(RED))];
            lines.extend(plain(&why.to_string()));
            lines
        }
        _ => vec![Line::styled(format!("Reading {bead}…"), fg(MUTED))],
    }
}

fn detail_lines(detail: &Detail, hud: &Hud) -> Vec<Line<'static>> {
    let bead: &BeadView = &detail.bead;
    let state = bead.state.as_str().replace('_', " ");
    let mut lines = vec![
        Line::styled(words::line(&bead.title), bold(INK)),
        Line::from(vec![
            state_mark(bead.state),
            Span::styled(format!("{state} · {} · {}", bead.kind, bead.id), fg(MUTED)),
        ]),
        Line::default(),
    ];
    // Four facts, side by side.
    let says = &bead.steering;
    lines.push(fact("go", &says.go));
    let hold = says.hold.as_ref();
    lines.push(fact(
        "hold",
        hold.map_or("none".to_owned(), |on| format!("from {on}")),
    ));
    let waits: Vec<&str> = says
        .blocked_by
        .iter()
        .map(maykr_core::BeadId::as_str)
        .collect();
    let waits = if waits.is_empty() {
        "nothing".to_owned()
    } else {
        waits.join(", ")
    };
    lines.push(fact("waits for", waits));
    let owner = bead.owner.as_ref();
    lines.push(fact(
        "owner",
        owner.map_or("none".to_owned(), |by| by.seat.to_string()),
    ));
    if let Some(seat) = &bead.assigned {
        lines.push(fact("assigned to", seat.to_string()));
    }
    if bead.children > 0 {
        let below = format!("{} beads, {} not closed", bead.children, bead.children_open);
        lines.push(fact("below", below));
    }
    if !bead.labels.is_empty() {
        lines.push(fact("labels", bead.labels.join(", ")));
    }
    section(&mut lines, "Description", &bead.description);
    section(&mut lines, "Acceptance", &bead.acceptance);
    for (key, value) in &bead.metadata {
        // The Briefing has a view, and steering's own records are said
        // above, in words.
        if key == maykr_api::BRIEFING {
            continue;
        }
        if key == maykr_core::steering::ANSWER || !is_reserved_metadata(key) {
            section(&mut lines, key, value);
        }
    }
    if let Some(log) = &detail.log {
        lines.push(Line::default());
        lines.push(Line::styled("Log, the latest first", bold(BLUE)));
        let renewed = |what: &ChangeKind| matches!(what, ChangeKind::Renewed { .. });
        let left_out = log.iter().filter(|change| renewed(&change.what)).count();
        for change in log.iter().rev().filter(|change| !renewed(&change.what)) {
            let what = words::change(&change.what);
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{:>10}  ", words::ago(change.at, hud.now)),
                    fg(MUTED),
                ),
                Span::styled(format!("{}: {what}", change.actor), fg(INK)),
            ]));
        }
        if left_out > 0 {
            let left_out = format!("{left_out} renewals of a lease are left out");
            lines.push(Line::styled(left_out, fg(MUTED)));
        }
    }
    lines.push(Line::default());
    let title = format!("Comments {}", bead.comments.len());
    lines.push(Line::styled(title, bold(BLUE)));
    for comment in &bead.comments {
        let to = comment.to.as_ref().map(|to| format!(" to {to}"));
        let ago = words::ago(comment.at, hud.now);
        let head = format!("{}{} · {ago}", comment.author, to.unwrap_or_default());
        lines.push(Line::styled(head, fg(MUTED)));
        lines.extend(plain(&comment.text));
        lines.push(Line::default());
    }
    lines
}

fn draw_inbox(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let (list, text) = panes(area, 50);
    let items = hud.inbox();
    let line = |(at, item): (usize, &&InboxView)| {
        let color = if item.kind == InboxKind::Decision {
            YELLOW
        } else {
            MUTED
        };
        let line = Line::from(vec![
            Span::styled(format!("{:<8} ", item.kind.as_str()), fg(color)),
            Span::styled(format!("{}  ", item.project), fg(BLUE)),
            Span::styled(words::line(&item.text), fg(INK)),
        ]);
        (Some(at), line)
    };
    let mut lines: Vec<_> = items.iter().enumerate().map(line).collect();
    let unread = hud.projects.iter().filter(|known| !known.read());
    let unread: Vec<_> = unread
        .map(|known| {
            let why = known.trouble.as_ref().map(ToString::to_string);
            let why = why.unwrap_or_else(|| "it is being asked".to_owned());
            let says = format!("{} may hold more: {}", known.key, words::line(&why));
            (None, Line::styled(says, fg(RED)))
        })
        .collect();
    if lines.is_empty() && unread.is_empty() {
        lines.push((None, Line::styled("Nothing waits for you.", fg(MUTED))));
    }
    lines.extend(unread);
    draw_list(
        frame,
        list,
        panel(" Inbox ".to_owned()),
        lines,
        hud.line(),
        seen,
    );
    let lines = items.get(hud.item_at()).map(|item| item_lines(item));
    let block = panel(" What waits ".to_owned());
    draw_text(
        frame,
        text,
        block,
        lines.unwrap_or_default(),
        hud.scroll,
        seen,
    );
}

fn item_lines(item: &InboxView) -> Vec<Line<'static>> {
    let mut lines = plain(&item.text);
    lines.push(Line::default());
    lines.push(fact("kind", item.kind.as_str()));
    lines.push(fact("bead", format!("{} in {}", item.bead, item.project)));
    if let Some(about) = &item.about {
        lines.push(fact("about", about.as_str()));
    }
    if let Some(seat) = &item.asked_by {
        lines.push(fact("asked by", seat.to_string()));
    }
    if !item.options.is_empty() {
        lines.push(Line::default());
        lines.push(Line::styled("Options", bold(BLUE)));
        for option in &item.options {
            lines.push(option_line(
                option,
                item.recommendation.as_ref() == Some(option),
            ));
        }
    }
    // A recommendation that is none of the options is a text of its own.
    if let Some(other) = &item.recommendation
        && !item.options.contains(other)
    {
        section(&mut lines, "Recommendation", other);
    }
    lines
}

fn option_line(option: &str, recommended: bool) -> Line<'static> {
    let mut spans = vec![Span::styled(words::line(option), fg(INK))];
    if recommended {
        spans.push(Span::styled("  (recommended)", fg(GREEN)));
    }
    Line::from(spans)
}

/// What the notice says when nothing else does and the way to the daemon
/// is lost: whoever writes learns it before they send.
fn notice(hud: &Hud, says: Option<(String, Color)>) -> Line<'static> {
    let (says, color) = says.unwrap_or_else(|| match &hud.link {
        Link::Down { why, .. } => (format!("{}.", down(why).0), RED),
        _ => (String::new(), INK),
    });
    Line::styled(format!(" {}", words::line(&says)), bold(color))
}

fn failed(why: &Trouble) -> (String, Color) {
    if why.may_be_done() {
        let look = "Whether it was done is not known: look at the bead before you do it again.";
        return (format!("{look} ({why})"), RED);
    }
    (format!("Not done: {why}"), RED)
}

/// A screen that lies over everything: a title, a text or choices, a
/// notice, and the keys.
fn over_areas(frame: &Frame) -> [Rect; 4] {
    Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
        Constraint::Length(1),
    ])
    .areas(frame.area())
}

fn over_notice(frame: &mut Frame, area: Rect, line: Line<'static>) {
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
}

fn draw_editor(frame: &mut Frame, hud: &Hud, editor: &Editor, seen: &mut Seen) {
    let [head, body, says, keys] = over_areas(frame);
    let what = match &editor.kind {
        Kind::Comment => "Comment on",
        Kind::LabelAdd => "Add a label to",
        Kind::LabelRemove => "Take a label off",
        Kind::Answer => "Answer",
        Kind::Dismiss { .. } => "Take out of the Inbox",
    };
    let title = format!(
        " {what} {} in {} · {}",
        editor.bead,
        editor.project,
        words::line(&editor.title)
    );
    frame.render_widget(Line::styled(title, bold(MAUVE)), head);
    let mut lines = Vec::new();
    match (&editor.step, &editor.kind) {
        (Step::Choose, kind) => {
            for (at, choice) in editor.choices.iter().enumerate() {
                let line = option_line(choice, editor.recommended == Some(at));
                lines.push((Some(at), line));
            }
            if *kind == Kind::Answer {
                let own = Line::styled("an answer of your own", fg(MUTED));
                lines.push((Some(editor.choices.len()), own));
            }
            draw_list(frame, body, panel(String::new()), lines, editor.at, seen);
        }
        (step, kind) => {
            let mut lines = match (kind, editor.picked()) {
                (Kind::Dismiss { notes, decision }, _) => {
                    let mut lines = Vec::new();
                    if *decision {
                        let closes =
                            "This decision closes without an answer, and nobody is woken by it.";
                        lines.push(Line::styled(closes, bold(YELLOW)));
                        lines.push(Line::default());
                    }
                    for note in notes {
                        lines.extend(plain(note));
                        lines.push(Line::default());
                    }
                    lines
                }
                (Kind::Answer, Some(option)) => vec![fact("Answer:", option).patch_space()],
                (_, Some(label)) => vec![fact("Label:", label).patch_space()],
                (_, None) => plain(&editor.text),
            };
            let typing = *step == Step::Type;
            if typing {
                if lines.is_empty() || editor.text.ends_with('\n') {
                    lines.push(Line::default());
                }
                if let Some(last) = lines.last_mut() {
                    last.spans.push(Span::styled("▏", fg(MAUVE)));
                }
            }
            // The end of what is typed is where it is typed.
            let scroll = if typing { u16::MAX } else { hud.scroll };
            draw_text(frame, body, panel(String::new()), lines, scroll, seen);
        }
    }
    let error = editor.error.clone().map(|error| (error, RED));
    let to_the_end = ("It is longer: ↓ read to the end first.".to_owned(), YELLOW);
    let (notes, named): (_, &[(&str, KeyCode)]) = match &editor.step {
        Step::Choose => (
            error,
            &[
                ("enter choose", KeyCode::Enter),
                ("esc leave", KeyCode::Esc),
            ],
        ),
        Step::Type => (
            error,
            &[
                ("enter review", KeyCode::Enter),
                ("esc leave", KeyCode::Esc),
            ],
        ),
        Step::Review if !seen.end => (error.or(Some(to_the_end)), &[("esc leave", KeyCode::Esc)]),
        Step::Review if matches!(editor.kind, Kind::Dismiss { .. }) => (
            error,
            &[("y send", KeyCode::Char('y')), ("esc leave", KeyCode::Esc)],
        ),
        Step::Review => (
            error,
            &[
                ("y send", KeyCode::Char('y')),
                ("backspace change", KeyCode::Backspace),
                ("esc leave", KeyCode::Esc),
            ],
        ),
        Step::Sent => (Some(("On its way to the daemon…".to_owned(), BLUE)), &[]),
        Step::Failed(why) if why.may_be_done() => {
            (Some(failed(why)), &[("esc leave", KeyCode::Esc)])
        }
        Step::Failed(why) => (
            Some(failed(why)),
            &[
                ("backspace change", KeyCode::Backspace),
                ("esc leave", KeyCode::Esc),
            ],
        ),
    };
    over_notice(frame, says, notice(hud, notes));
    draw_keys(frame, keys, named.iter(), seen);
}

/// `fact` has two blanks after the name; a name that ends with a colon
/// takes one.
trait PatchSpace {
    fn patch_space(self) -> Self;
}

impl PatchSpace for Line<'static> {
    fn patch_space(mut self) -> Self {
        if let Some(name) = self.spans.first_mut() {
            name.content = format!("{} ", name.content.trim_end()).into();
        }
        self
    }
}

fn draw_steer(frame: &mut Frame, hud: &Hud, steer: &Steer, seen: &mut Seen) {
    let [head, body, says, keys] = over_areas(frame);
    let title = format!(
        " {} · {} in {} · {}",
        steer.name(),
        steer.bead,
        steer.project,
        words::line(&steer.title)
    );
    let title = match steer.action {
        Action::Go | Action::Hold => title.replacen(" · ", " on ", 1),
        Action::ClearGo | Action::ClearHold => title,
    };
    frame.render_widget(Line::styled(title, bold(MAUVE)), head);
    let leave = ("esc leave", KeyCode::Esc);
    let mut lines = Vec::new();
    if let Stage::Shown { preview, again } = &steer.stage {
        if *again {
            let changed = "It has changed since it was shown, and nothing was done. This is how \
                           it is now.";
            lines.push(Line::styled(changed, bold(YELLOW)));
            lines.push(Line::default());
        }
        lines.extend(preview_lines(preview));
    }
    draw_text(frame, body, panel(String::new()), lines, hud.scroll, seen);
    let (notes, named): (_, &[(&str, KeyCode)]) = match &steer.stage {
        Stage::Asking { .. } => (
            Some(("Asking what it would do…".to_owned(), BLUE)),
            &[leave],
        ),
        Stage::Shown { .. } if !seen.end => (
            Some(("It is longer: ↓ read to the end first.".to_owned(), YELLOW)),
            &[leave],
        ),
        Stage::Shown { .. } => (
            Some(("Shall this be done?".to_owned(), YELLOW)),
            &[("y do it", KeyCode::Char('y')), leave],
        ),
        Stage::Applying => (Some(("On its way to the daemon…".to_owned(), BLUE)), &[]),
        Stage::Failed(why) => (Some(failed(why)), &[leave]),
    };
    over_notice(frame, says, notice(hud, notes));
    draw_keys(frame, keys, named.iter(), seen);
}

/// What the Slayer is told before a session of the UAC is opened. Every
/// line is short enough to stand whole in a pane of 100 columns.
const OPENING: [&str; 6] = [
    "The daemon opens a terminal in the mux of the UAC's Arena, with the UAC of this Project in it.",
    "It stays until you leave it. The mail and the reports for the seat go to it too.",
    "",
    "With yolo = true under [open] in the role file of the UAC its harness checks nothing:",
    "it can do whatever the account it runs under can, also while nobody looks.",
    "Without that line it asks you first.",
];

/// What the daemon said of a session it opened, or of one that was open.
/// The mode is what was asked for: what the harness made of it, only the
/// session itself shows, and the line says where.
fn opened_lines(opened: &SeatOpenedView) -> Vec<Line<'static>> {
    let SeatOpenedView {
        seat,
        summon,
        arena,
        started,
        // Neither is shown yet: every session that is opened stays, and the
        // lines say how to get to it.
        stays: _,
        shown: _,
    } = opened;
    let project = &seat.project;
    let head = match started {
        Some(_) => format!("The UAC of {project} is open."),
        None => format!("The UAC of {project} was open already: nothing was started."),
    };
    let mut lines = vec![
        Line::styled(head, bold(INK)),
        fact("  switch to", format!("{seat}  ({summon})")),
        fact("  arena    ", format!("{arena}, in its mux")),
    ];
    match started {
        Some(Choice { yolo: true, .. }) => lines.push(fact(
            "  mode     ",
            "started with yolo: its status line says \"bypass permissions on\" when the checks are off",
        )),
        Some(Choice { yolo: false, .. }) => {
            lines.push(fact(
                "  mode     ",
                "started asking: it asks you before what its role may not do",
            ));
            // The line that switches the checks off was named before the
            // yes. Whoever has just written it is told why it did not count.
            let counts = "A line added to the role file counts from the next start of the daemon.";
            lines.push(Line::styled(counts, fg(MUTED)));
        }
        // How that one runs is not said: its role file may have changed.
        None => {}
    }
    let ends = format!("It ends when you quit its program, or with `maykr seat leave {seat}`.");
    lines.push(Line::styled(ends, fg(MUTED)));
    lines
}

fn draw_opening(frame: &mut Frame, hud: &Hud, opening: &Opening, seen: &mut Seen) {
    let [head, body, says, keys] = over_areas(frame);
    let title = format!(" Open a session of the UAC in {}", opening.project);
    frame.render_widget(Line::styled(title, bold(MAUVE)), head);
    let lines = match &opening.stage {
        Opens::Open(opened) => opened_lines(opened),
        _ => {
            let lines = OPENING.iter();
            lines.map(|line| Line::styled(*line, fg(INK))).collect()
        }
    };
    draw_text(frame, body, panel(String::new()), lines, hud.scroll, seen);
    let leave = ("esc leave", KeyCode::Esc);
    let again = ("u ask again", KeyCode::Char('u'));
    let (notes, named): (_, &[(&str, KeyCode)]) = match &opening.stage {
        // The notice says why not, when the daemon cannot be reached.
        Opens::Review if hud.is_down() => (None, &[leave]),
        Opens::Review if !seen.end => (
            Some(("It is longer: ↓ read to the end first.".to_owned(), YELLOW)),
            &[leave],
        ),
        Opens::Review => (
            Some(("Shall it be opened?".to_owned(), YELLOW)),
            &[("y open", KeyCode::Char('y')), leave],
        ),
        Opens::Sent => (Some(("On its way to the daemon…".to_owned(), BLUE)), &[]),
        Opens::Open(_) => (None, &[leave]),
        Opens::Failed(why) if why.may_be_done() => {
            let unknown = format!(
                "Whether it was opened is not known: press `u` again, a session that is open is \
                 not opened twice. ({why})"
            );
            (Some((unknown, RED)), &[again, leave])
        }
        Opens::Failed(why) => (Some((format!("Not opened: {why}"), RED)), &[again, leave]),
    };
    over_notice(frame, says, notice(hud, notes));
    draw_keys(frame, keys, named.iter(), seen);
}

fn preview_lines(preview: &maykr_api::PreviewView) -> Vec<Line<'static>> {
    let of = preview.affected.len();
    let mut lines = vec![Line::styled(
        format!("It changes {} of {of} beads.", preview.changed),
        bold(INK),
    )];
    if preview.action == Action::Go {
        let covers = if preview.narrow {
            "The go covers exactly these beads, and none that is added later."
        } else {
            "The go covers what is added below later, too."
        };
        lines.push(Line::styled(covers, fg(MUTED)));
    }
    for bead in preview.affected.iter().filter(|bead| bead.changes) {
        lines.push(Line::default());
        lines.extend(affected_lines(preview.action, bead));
    }
    lines
}

fn affected_lines(action: Action, bead: &AffectedView) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::styled(words::line(&bead.title), bold(INK)),
        Span::styled(format!("  {}", bead.bead), fg(MUTED)),
    ])];
    let (before, after) = (&bead.before, &bead.after);
    if before.go != after.go {
        lines.push(fact("  go", format!("{} → {}", before.go, after.go)));
    }
    if before.hold != after.hold {
        let says = |hold: &Option<maykr_core::BeadId>| {
            hold.as_ref()
                .map_or("none".to_owned(), |on| format!("from {on}"))
        };
        let hold = format!("{} → {}", says(&before.hold), says(&after.hold));
        lines.push(fact("  hold", hold));
    }
    if let Some(owner) = bead.owner.as_ref().filter(|_| action == Action::Hold) {
        let stops = format!("  stops the session of {owner}");
        lines.push(Line::styled(stops, fg(RED)));
    }
    lines
}
