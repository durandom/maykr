//! Draws the browser from its state, and says what was drawn where.
//!
//! The colours, the panes that stand side by side or one above the other,
//! the pinned line of keys and the reading of a review to its end come
//! from beads-tui (`NOTICE.md`).

use maykr_api::{AffectedView, BeadRow, BeadView, BriefingView, InboxView, SteeringView};
use maykr_core::steering::{Action, is_reserved_metadata};
use maykr_core::{BeadState, ChangeKind, InboxKind};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Padding, Paragraph, Wrap};

use crate::ask::{Detail, Trouble};
use crate::hud::{Hud, Known, Link, OLD, RETRY, View};
use crate::newer::Again;
use crate::over::{Editor, Kind, Stage, Steer, Step};
use crate::state::{self, State};
use crate::{tree, words, work};

mod chat;
mod desk;
mod newproject;
mod opening;
mod sessions;

const INK: Color = Color::Rgb(205, 214, 244);
const MUTED: Color = Color::Rgb(127, 132, 156);
const SURFACE: Color = Color::Rgb(49, 50, 68);
const MAUVE: Color = Color::Rgb(203, 166, 247);
const BLUE: Color = Color::Rgb(137, 180, 250);
const GREEN: Color = Color::Rgb(166, 227, 161);
const YELLOW: Color = Color::Rgb(249, 226, 175);
const RED: Color = Color::Rgb(243, 139, 168);
const ORANGE: Color = Color::Rgb(240, 120, 48);

/// How many lines of the Briefing are pinned.
const PINNED: u16 = 3;

/// The most columns a box takes: a longer line is hard to read.
const WIDE: u16 = 100;

/// How many lines a box has room for at least: it does not change its size
/// with every line that is typed and with every step.
const LEAST: u16 = 5;

/// On a terminal with fewer columns or fewer lines than this a box takes
/// all of it.
const SMALL: (u16, u16) = (70, 20);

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

/// Draws the whole screen: the view, and the box that lies over it, if one
/// does.
pub fn draw(frame: &mut Frame, hud: &Hud) -> Seen {
    let mut seen = Seen::default();
    if !hud.covered() {
        draw_view(frame, hud, &mut seen);
        return seen;
    }
    // Where what lies beneath was drawn is not noted: nothing of it can be
    // clicked, and its text stays where it is.
    draw_view(frame, hud, &mut Seen::default());
    let screen = frame.area();
    let beneath = Style::default().add_modifier(Modifier::DIM);
    frame.buffer_mut().set_style(screen, beneath);
    if let Some(editor) = &hud.editor {
        draw_editor(frame, hud, editor, &mut seen);
    } else if let Some(steer) = &hud.steer {
        draw_steer(frame, hud, steer, &mut seen);
    } else if let Some(opening) = &hud.opening {
        opening::draw(frame, hud, opening, &mut seen);
    } else if let Some(form) = &hud.newproject {
        newproject::draw(frame, hud, form, &mut seen);
    } else if let Some(ending) = &hud.ending {
        newproject::draw_ending(frame, hud, ending, &mut seen);
    }
    seen
}

/// Sketch: the browser's own words in a layer. The manifest's word for a goal is mission.
fn named(hud: &Hud, text: &str) -> String {
    if !hud.in_a_layer() {
        return text.to_owned();
    }
    (text.replace("Bead", "Mission")).replace("bead", "mission")
}

/// Sketch: the colour of a state. Orange is the Slayer's.
const fn state_color(state: State) -> Color {
    match state {
        State::WaitsForYou => ORANGE,
        State::Failed | State::OnHold | State::Unclear => RED,
        State::Works => GREEN,
        State::Ready | State::Notice => BLUE,
        State::Waits | State::New | State::Done => MUTED,
    }
}

/// Sketch: how long ago, without counting seconds in a layer.
fn ago(hud: &Hud, then: maykr_core::Timestamp) -> String {
    let past = hud.now.unix_millis().saturating_sub(then.unix_millis());
    if hud.in_a_layer() && past < 60_000 {
        return "just now".to_owned();
    }
    words::ago(then, hud.now)
}

fn draw_view(frame: &mut Frame, hud: &Hud, seen: &mut Seen) {
    if hud.in_a_layer() {
        return desk::draw(frame, hud, seen);
    }
    draw_body_and_edges(frame, hud, seen);
}

fn draw_body_and_edges(frame: &mut Frame, hud: &Hud, seen: &mut Seen) {
    let says = foot_lines(hud, frame.area());
    let [head, body, foot, keys] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(u16::try_from(says.len()).unwrap_or(u16::MAX)),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    draw_head(frame, head, hud, seen);
    frame.render_widget(Paragraph::new(says), foot);
    draw_view_keys(frame, keys, hud, seen);
    draw_body(frame, body, hud, seen);
}

fn draw_body(frame: &mut Frame, body: Rect, hud: &Hud, seen: &mut Seen) {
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
    if hud.view == View::Sessions {
        return sessions::draw(frame, body, hud, seen);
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
    if hud.is_chat() || (hud.on_desk() && hud.pages.is_empty()) {
        return desk::missions(frame, body, hud, seen);
    }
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
        (
            if hud.in_a_layer() { 'm' } else { 'b' },
            View::Beads,
            named(hud, "Beads"),
        ),
        ('w', View::Work, "Work".to_owned()),
        ('i', View::Inbox, inbox),
        ('v', View::Briefing, "Briefing".to_owned()),
        ('S', View::Sessions, "Sessions".to_owned()),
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
    // The sessions are those of all Projects, and say their age themselves.
    let all = hud.view == View::Sessions;
    let project = match &hud.open {
        _ if all => "all Projects",
        Some(open) => open.as_str(),
        None => "no Project",
    };
    let mut state = vec![Span::styled(format!(" {project} "), bold(INK))];
    let mut warned = false;
    if let Link::Up { heard } = &hud.link {
        let quiet = hud.now.unix_millis().saturating_sub(heard.unix_millis());
        // A look at the sessions may take that long, and the view says that
        // it is under way.
        let looks = all && hud.asks_for_sessions();
        // The others are asked every 15 s: less than that is no silence.
        let old = if hud.in_a_layer() { 45_000 } else { OLD };
        if quiet >= old && !looks {
            let age = words::span(*heard, hud.now);
            let old = format!("not heard from the daemon for {age}: this may be out of date");
            state.push(Span::styled(format!("{old}  "), bold(RED)));
            warned = true;
        } else if !all && !hud.in_a_layer() {
            state.push(Span::styled("as the daemon has it now", fg(MUTED)));
        }
    }
    if let Some(again) = hud.newer {
        let how = match again {
            Again::ByItself => "q starts it",
            Again::ByHand => "quit and start again",
        };
        let new = Span::styled(format!("a new version is there: {how}  "), bold(YELLOW));
        // A narrow screen cuts off what is last. That the view may be out of
        // date matters more than this, and how fresh it is less.
        state.insert(if warned { state.len() } else { 1 }, new);
    }
    if let Some(built) = hud.built {
        let built = format!("prototype, built {}", ago(hud, built));
        state.push(Span::styled(built, fg(MUTED)));
    }
    let lines = vec![Line::from(spans), Line::from(state)];
    frame.render_widget(Paragraph::new(lines), area);
}

/// What stands above the keys: what came of the last one, else the last
/// thing that happened. It is one line, and more where a message needs
/// them: a reason is read to its last word.
fn foot_lines(hud: &Hud, screen: Rect) -> Vec<Line<'static>> {
    let filter = hud.known().map_or("", |known| &known.place.shown.filter);
    let line = if hud.typing {
        Line::from(vec![
            Span::styled(format!(" /{}", words::line(filter)), bold(MAUVE)),
            Span::styled("▏  enter keeps it · esc clears it", fg(MUTED)),
        ])
    } else if let Some(message) = &hud.message {
        let width = screen.width.saturating_sub(2);
        // The head and the keys stay.
        let room = usize::from(screen.height.saturating_sub(3)).max(1);
        let mut lines = wrapped(&words::line(message), width);
        if lines.len() > room {
            let rest = lines.split_off(room - 1).join(" ");
            lines.push(fit(&rest, usize::from(width)));
        }
        let line = |line: String| Line::styled(format!(" {line}"), fg(YELLOW));
        return lines.into_iter().map(line).collect();
    } else if let Some(news) = hud.news.as_ref().filter(|_| !hud.is_down()) {
        let what = words::change(&news.what);
        let ago = ago(hud, news.at);
        let news = format!(" {ago}  {}  {}: {what}", news.bead, news.actor);
        Line::styled(news, fg(MUTED))
    } else {
        Line::default()
    };
    vec![line]
}

/// The keys of the view that is on the screen.
fn draw_view_keys(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let page = desk::keys(hud);
    let named: &[(&str, KeyCode)] = if hud.is_down() {
        &[("r ask again", KeyCode::Char('r'))]
    } else if hud.is_chat() && hud.chat.writing {
        &[
            ("enter send", KeyCode::Enter),
            ("tab to somebody else", KeyCode::Tab),
            ("esc stop writing", KeyCode::Esc),
        ]
    } else if hud.is_chat() && hud.thread {
        &[
            ("esc back", KeyCode::Esc),
            ("↑↓ read", KeyCode::Down),
            ("c order", KeyCode::Char('c')),
            ("L facts", KeyCode::Char('L')),
        ]
    } else if hud.is_chat() {
        &page
    } else if hud.on_desk() && hud.pages.is_empty() {
        &[
            ("enter open", KeyCode::Enter),
            ("←→ project", KeyCode::Right),
            ("i next call", KeyCode::Char('i')),
            ("p plan", KeyCode::Char('p')),
            ("g go", KeyCode::Char('g')),
            ("h hold", KeyCode::Char('h')),
            ("o session", KeyCode::Char('o')),
            ("c order", KeyCode::Char('c')),
            ("/ find", KeyCode::Char('/')),
            ("s cleared", KeyCode::Char('s')),
            ("S agents", KeyCode::Char('S')),
            ("v briefing", KeyCode::Char('v')),
        ]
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
                NEW,
                ("r read anew", KeyCode::Char('r')),
            ],
            View::Inbox => &[
                ("a answer", KeyCode::Char('a')),
                ("d dismiss", KeyCode::Char('d')),
                (
                    if hud.in_a_layer() {
                        "enter open the mission"
                    } else {
                        "enter open the bead"
                    },
                    KeyCode::Enter,
                ),
                OPEN,
                ("r read anew", KeyCode::Char('r')),
            ],
            View::Briefing => &[OPEN, NEW, ("r read anew", KeyCode::Char('r'))],
            View::Sessions => &[
                ("enter go there", KeyCode::Enter),
                OPEN,
                ("x end onboarding", KeyCode::Char('x')),
                ("r read anew", KeyCode::Char('r')),
            ],
            View::Beads => &[
                ("enter open", KeyCode::Enter),
                ("g go", KeyCode::Char('g')),
                ("h hold", KeyCode::Char('h')),
                ("G go back", KeyCode::Char('G')),
                ("H hold off", KeyCode::Char('H')),
                ("c comment", KeyCode::Char('c')),
                OPEN,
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
                OPEN,
                ("+ label", KeyCode::Char('+')),
                ("- label", KeyCode::Char('-')),
            ],
        }
    };
    let write = [("c write to it", KeyCode::Char('c'))];
    let write = &write[..usize::from(hud.in_a_layer() && hud.view == View::Sessions)];
    let quit = [(
        if hud.in_a_layer() { "q hide" } else { "q quit" },
        KeyCode::Char('q'),
    )];
    // While a message is written every letter is one of it.
    let quit = &quit[usize::from(hud.is_chat() && hud.chat.writing)..];
    let [_, keys] = Layout::horizontal([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    draw_keys(frame, keys, write.iter().chain(named).chain(quit), seen);
}

/// The key that has a session opened, as the line of keys names it. It
/// asks first (`opening`): a key on the screen can be clicked.
const OPEN: (&str, KeyCode) = ("o open a session", KeyCode::Char('o'));

/// The key that brings a repository in: it asks for a path first, and
/// opens nothing before the yes (`newproject`).
const NEW: (&str, KeyCode) = ("n new Project", KeyCode::Char('n'));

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
    let mut x = area.x;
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
    let mut fitted = upto(text.chars(), width.saturating_sub(1));
    if width > 0 {
        fitted.push('…');
    }
    fitted
}

/// So many of these characters as fit into this width. They are measured
/// together: some are wider beside each other than each for itself.
fn upto(chars: impl Iterator<Item = char>, width: usize) -> String {
    let mut taken = String::new();
    for c in chars {
        taken.push(c);
        if Span::raw(taken.as_str()).width() > width {
            taken.pop();
            break;
        }
    }
    taken
}

/// One line of at most this width out of several pieces, and as wide as
/// that: what it is marked with goes to its end.
fn one_row(pieces: Vec<Span<'static>>, width: u16) -> Line<'static> {
    let mut left = usize::from(width);
    let mut row = Vec::new();
    for piece in pieces {
        let fitted = fit(&piece.content, left);
        left -= Span::raw(fitted.as_str()).width();
        row.push(Span::styled(fitted, piece.style));
    }
    row.push(Span::raw(" ".repeat(left)));
    Line::from(row)
}

/// A text in lines of at most this width, cut between its words where it
/// can be. For a list, where a line is one line of the screen.
fn wrapped(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width);
    let wide = |text: &str| Span::raw(text).width();
    let mut lines = Vec::new();
    for text in words::lines(text) {
        let mut line = String::new();
        for word in text.split(' ') {
            if !line.is_empty() && wide(&line) + 1 + wide(word) <= width {
                line.push(' ');
                line.push_str(word);
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word that is longer than a line goes over several.
            for c in word.chars() {
                if !line.is_empty() && wide(&line) + wide(c.encode_utf8(&mut [0; 4])) > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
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
    let mut title = named(hud, " Beads ");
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
        lines.push((
            None,
            Line::styled(named(hud, "No bead to show here."), fg(MUTED)),
        ));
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
        panel(named(hud, " Bead ")),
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
        lines.push((None, Line::styled(named(hud, "no other bead"), fg(MUTED))));
    }
    let block = panel(" Hangs together with ".to_owned());
    draw_list(frame, side, block, lines, hud.related_at, seen);
    let title = if hud.log { " Bead · log " } else { " Bead " };
    let lines = bead_lines(hud);
    draw_text(
        frame,
        text,
        panel(named(hud, title)),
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
    Line::styled(words::line(&says), bold(color))
}

fn failed(why: &Trouble) -> (String, Color) {
    if why.may_be_done() {
        let look = "Whether it was done is not known: look at the bead before you do it again.";
        return (format!("{look} ({why})"), RED);
    }
    (format!("Not done: {why}"), RED)
}

/// What a box holds between its title and its notice.
enum Body {
    /// A text, moved so far down.
    Text(Vec<Line<'static>>, u16),
    /// What is asked, lines to choose from, and the one chosen.
    List(String, Vec<Line<'static>>, usize),
}

/// What a box says beneath that, and the keys it takes: the notice first.
type Says = (Option<(String, Color)>, &'static [(&'static str, KeyCode)]);

/// The key that leaves a box.
const LEAVE: (&str, KeyCode) = ("esc leave", KeyCode::Esc);

/// Whether a box takes all of this screen.
const fn is_small(screen: Rect) -> bool {
    screen.width < SMALL.0 || screen.height < SMALL.1
}

/// How many columns the text of a box has on this screen: the frame and a
/// blank inside of it are off on each side.
fn inside(screen: Rect) -> u16 {
    let width = if is_small(screen) {
        screen.width
    } else {
        WIDE.min(screen.width - 4)
    };
    width.saturating_sub(4)
}

/// Draws a box in the middle of the screen, over whatever is there: a
/// title, a text or choices, a notice, and the keys. It is as high as what
/// is in it, as far as the screen allows. `says` is asked what to say when
/// the text was read to its end (`true`), and when it was not. Gives where
/// the text is.
fn draw_box(
    frame: &mut Frame,
    hud: &Hud,
    title: &str,
    body: Body,
    says: impl Fn(bool) -> Says,
    seen: &mut Seen,
) -> Rect {
    let screen = frame.area();
    let small = is_small(screen);
    let inside = inside(screen);
    let width = if small { screen.width } else { inside + 4 };
    let high = |text: Vec<Line<'static>>| {
        let text = Paragraph::new(text).wrap(Wrap { trim: false });
        u16::try_from(text.line_count(inside)).unwrap_or(u16::MAX)
    };
    let lines = match &body {
        Body::Text(lines, _) => high(lines.clone()),
        Body::List(asked, lines, _) => {
            let asked = match wrapped(asked, inside).len() {
                0 => 0,
                lines => lines + 1,
            };
            u16::try_from(asked + lines.len()).unwrap_or(u16::MAX)
        }
    };
    // It does not change its size when the end of the text is reached.
    let notes = [false, true].map(|end| match notice(hud, says(end).0) {
        nothing if nothing.width() == 0 => 0,
        note => high(vec![note]),
    });
    let notes = notes.into_iter().max().unwrap_or_default();
    // Two lines of frame, a blank one above the notice, and the keys.
    let wanted = lines.max(LEAST).saturating_add(notes).saturating_add(4);
    let height = if small {
        screen.height
    } else {
        wanted.min(screen.height - 4)
    };
    let area = Rect {
        x: screen.x + (screen.width - width) / 2,
        y: screen.y + (screen.height - height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, area);
    let title = fit(title, usize::from(inside));
    let block = panel(format!(" {title} ")).border_style(fg(MAUVE));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // Where there is not room for everything, the text has the most of it.
    let notes = notes.min(inner.height.saturating_sub(1) / 2);
    let blank = u16::from(inner.height >= notes + 6);
    let [text, _, note, keys] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(blank),
        Constraint::Length(notes),
        Constraint::Length(1),
    ])
    .areas(inner);
    match body {
        Body::Text(lines, scroll) => draw_text(frame, text, Block::new(), lines, scroll, seen),
        Body::List(asked, lines, at) => {
            let mut all: Vec<_> = wrapped(&asked, text.width)
                .into_iter()
                .map(|line| (None, Line::styled(line, bold(INK))))
                .collect();
            if !all.is_empty() {
                all.push((None, Line::default()));
            }
            let lines = lines.into_iter().enumerate();
            all.extend(lines.map(|(at, line)| (Some(at), line)));
            draw_list(frame, text, Block::new(), all, at, seen);
        }
    }
    let (says, named) = says(seen.end);
    let says = Paragraph::new(notice(hud, says)).wrap(Wrap { trim: false });
    frame.render_widget(says, note);
    draw_keys(frame, keys, named.iter(), seen);
    text
}

/// What a box says of a text that is not read to its end.
fn to_the_end() -> (String, Color) {
    ("It is longer: ↓ read to the end first.".to_owned(), YELLOW)
}

/// What a box says while what was confirmed is with the daemon.
fn on_its_way() -> (String, Color) {
    ("On its way to the daemon…".to_owned(), BLUE)
}

fn draw_editor(frame: &mut Frame, hud: &Hud, editor: &Editor, seen: &mut Seen) {
    let what = match &editor.kind {
        Kind::Comment => "Comment on",
        Kind::LabelAdd => "Add a label to",
        Kind::LabelRemove => "Take a label off",
        Kind::Answer => "Answer",
        Kind::Dismiss { .. } => "Take out of the Inbox",
    };
    let mut title = format!("{what} {} in {}", editor.bead, editor.project);
    // What is asked has no room in a title: it stands in the box.
    let asked = if editor.kind == Kind::Answer {
        editor.title.clone()
    } else {
        title.push_str(&format!(" · {}", editor.title));
        String::new()
    };
    let body = match (&editor.step, &editor.kind) {
        (Step::Choose, kind) => {
            let choices = editor.choices.iter().enumerate();
            let mut lines: Vec<_> = choices
                .map(|(at, choice)| option_line(choice, editor.recommended == Some(at)))
                .collect();
            if *kind == Kind::Answer {
                lines.push(Line::styled("an answer of your own", fg(MUTED)));
            }
            Body::List(asked, lines, editor.at)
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
            if !asked.is_empty() {
                let mut above = plain(&asked);
                above.push(Line::default());
                lines.splice(0..0, above);
            }
            // The end of what is typed is where it is typed.
            let scroll = if typing { u16::MAX } else { hud.over_scroll };
            Body::Text(lines, scroll)
        }
    };
    let says = |end: bool| -> Says {
        let error = editor.error.clone().map(|error| (error, RED));
        match &editor.step {
            Step::Choose => (error, &[("enter choose", KeyCode::Enter), LEAVE]),
            Step::Type => (error, &[("enter review", KeyCode::Enter), LEAVE]),
            Step::Review if !end => (error.or(Some(to_the_end())), &[LEAVE]),
            Step::Review if matches!(editor.kind, Kind::Dismiss { .. }) => {
                (error, &[("y send", KeyCode::Char('y')), LEAVE])
            }
            Step::Review => (
                error,
                &[
                    ("y send", KeyCode::Char('y')),
                    ("backspace change", KeyCode::Backspace),
                    LEAVE,
                ],
            ),
            Step::Sent => (Some(on_its_way()), &[]),
            Step::Failed(why) if why.may_be_done() => (Some(failed(why)), &[LEAVE]),
            Step::Failed(why) => (
                Some(failed(why)),
                &[("backspace change", KeyCode::Backspace), LEAVE],
            ),
        }
    };
    draw_box(frame, hud, &title, body, says, seen);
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
    let title = format!(
        "{} · {} in {} · {}",
        steer.name(),
        steer.bead,
        steer.project,
        steer.title
    );
    let title = match steer.action {
        Action::Go | Action::Hold => title.replacen(" · ", " on ", 1),
        Action::ClearGo | Action::ClearHold => title,
    };
    let mut lines = Vec::new();
    if let Stage::Shown { preview, again } = &steer.stage {
        if *again {
            let changed = "It has changed since it was shown, and nothing was done. This is how \
                           it is now.";
            lines.push(Line::styled(changed, bold(YELLOW)));
            lines.push(Line::default());
        }
        if hud.in_a_layer() && steer.action == Action::Go {
            lines.extend(desk::lacks(hud, &steer.bead));
        }
        lines.extend(preview_lines(preview));
    }
    let says = |end: bool| -> Says {
        match &steer.stage {
            Stage::Asking { .. } => (
                Some(("Asking what it would do…".to_owned(), BLUE)),
                &[LEAVE],
            ),
            Stage::Shown { .. } if !end => (Some(to_the_end()), &[LEAVE]),
            Stage::Shown { .. } => (
                Some(("Shall this be done?".to_owned(), YELLOW)),
                if hud.in_a_layer() && steer.action == Action::Go {
                    &[
                        ("y go", KeyCode::Char('y')),
                        ("p plan first", KeyCode::Char('p')),
                        LEAVE,
                    ]
                } else {
                    &[("y do it", KeyCode::Char('y')), LEAVE]
                },
            ),
            Stage::Applying => (Some(on_its_way()), &[]),
            Stage::Failed(why) => (Some(failed(why)), &[LEAVE]),
        }
    };
    let body = Body::Text(lines, hud.over_scroll);
    draw_box(frame, hud, &title, body, says, seen);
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
