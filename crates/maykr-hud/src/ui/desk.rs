//! Sketch: the screens of a layer: the missions of a Project, and one mission or task. Each has
//! the whole screen below one line of status. The symbols are those of vega 1.0's theme.

use std::sync::LazyLock;

use maykr_core::SeatAddress;

use super::*;
use maykr_view::board::{self, Entry, Item, Section, short};
use maykr_view::next::{Mood, Next, Phase, Says, TaskSays};

const BLOOD: Color = Color::Rgb(229, 72, 77);
const LINE: Color = Color::Rgb(69, 71, 90);

/// The colours of the Projects. Those of the states are not among them.
const PROJECTS: [Color; 5] = [
    MAUVE,
    BLUE,
    Color::Rgb(148, 226, 213),
    Color::Rgb(245, 194, 231),
    Color::Rgb(180, 190, 254),
];

/// The symbols of the hosts, from the theme the Slayer has for vega 1.0. A host without one goes
/// by its name.
static HOSTS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let home = std::env::var("HOME").unwrap_or_default();
    let theme = std::fs::read_to_string(format!("{home}/.config/vega/theme.toml"));
    let theme = theme.unwrap_or_default();
    let lines = theme
        .lines()
        .skip_while(|line| line.trim() != "[symbols.hosts]");
    let lines = lines.skip(1).take_while(|line| !line.starts_with('['));
    let host = |line: &str| {
        let (name, symbol) = line.split_once('=')?;
        let symbol = symbol.trim().trim_matches('"').to_owned();
        Some((name.trim().to_owned(), symbol))
    };
    lines.filter_map(host).collect()
});

fn hand(count: usize) -> Span<'static> {
    let symbol = symbol(State::WaitsForYou);
    Span::styled(format!("{symbol} {count} "), bold(ORANGE))
}

/// A role by its symbol where it has one, else by its name.
pub fn name(seat: &SeatAddress) -> Span<'static> {
    match seat.role.as_str() {
        "uac" => Span::styled("u▲c", bold(BLOOD)),
        "sentinel" => {
            let title = seat.title();
            let more = title.strip_prefix("sentinel").unwrap_or(&title).trim();
            Span::styled(
                format!("\u{f0493} {more}").trim_end().to_owned(),
                bold(BLUE),
            )
        }
        _ => Span::styled(seat.title(), bold(BLUE)),
    }
}

/// A seat, and the host its session runs on.
pub fn who(hud: &Hud, seat: &SeatAddress) -> Vec<Span<'static>> {
    let mut says = vec![name(seat)];
    if let Some((_, Ok(told))) = &hud.sessions {
        let mut running = told.sessions.iter().filter(|row| state::runs(row));
        if let Some(row) = running.find(|row| row.seat == *seat) {
            let arena = row.arena.as_str();
            let host = HOSTS.iter().find(|(name, _)| name == arena);
            let host = host.map_or(arena, |(_, symbol)| symbol.as_str());
            says.push(Span::styled(format!(" {host}"), fg(MUTED)));
        }
    }
    says
}

pub fn draw(frame: &mut Frame, hud: &Hud, seen: &mut Seen) {
    let says = hud.typing || hud.message.is_some();
    let says = says.then(|| foot_lines(hud, frame.area()));
    let foot = says.as_ref().map_or(1, Vec::len);
    let [head, _, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(u16::try_from(foot).unwrap_or(u16::MAX)),
    ])
    .areas(frame.area());
    status(frame, head, hud);
    match says {
        Some(says) => frame.render_widget(Paragraph::new(says), foot),
        None => draw_view_keys(frame, foot, hud, seen),
    }
    draw_body(frame, body, hud, seen);
}

/// Every Project with what waits and what runs there, the open one in its colour.
fn status(frame: &mut Frame, area: Rect, hud: &Hud) {
    let sessions = match &hud.sessions {
        Some((_, Ok(told))) => &told.sessions[..],
        _ => &[],
    };
    let mut spans = vec![Span::raw(" ")];
    for (at, known) in hud.projects.iter().enumerate() {
        let color = PROJECTS[at % PROJECTS.len()];
        let open = Some(&known.key) == hud.open.as_ref();
        let style = if open {
            bold(Color::Black).bg(color)
        } else {
            fg(MUTED)
        };
        spans.push(Span::styled(format!(" {} ", known.key), style));
        spans.push(Span::raw(" "));
        let waits = if open && hud.shown.is_some() {
            hud.look().waits_for_you()
        } else {
            board::waits_elsewhere(&known.key, &known.inbox, sessions)
        };
        if known.trouble.is_some() {
            spans.push(Span::styled("✗ ", bold(RED)));
        }
        if waits > 0 {
            spans.push(hand(waits));
        }
        let works = board::at_work(&known.key, &known.inbox, sessions);
        if works > 0 {
            let symbol = symbol(State::Works);
            spans.push(Span::styled(format!("{symbol} {works} "), fg(GREEN)));
        }
        spans.push(Span::raw(" "));
    }
    let mut right = Vec::new();
    if let Link::Up { heard } = &hud.link
        && hud.now.unix_millis().saturating_sub(heard.unix_millis()) >= 45_000
    {
        let age = words::span(*heard, hud.now);
        right.push(Span::styled(
            format!("not heard from maykrd for {age} "),
            bold(RED),
        ));
    }
    if let Some(built) = hud.built {
        right.push(Span::styled(
            format!("built {} ", ago(hud, built)),
            fg(LINE),
        ));
    }
    let taken: usize = spans.iter().chain(&right).map(Span::width).sum();
    let gap = usize::from(area.width).saturating_sub(taken);
    if gap > 0 {
        spans.push(Span::raw(" ".repeat(gap)));
        spans.append(&mut right);
    }
    frame.render_widget(Line::from(spans), area);
}

/// Who has a mission: its symbol where it has one.
fn has_it(row: &BeadRow) -> Span<'static> {
    state::has_it(row).map_or_else(
        || Span::raw(""),
        |seat| {
            // A Sentinel has the name of its task: the line says it already.
            if seat.role.as_str() == "sentinel" {
                Span::styled("\u{f0493}", bold(BLUE))
            } else {
                name(seat)
            }
        },
    )
}

fn bar(done: usize, of: usize, cells: usize) -> Vec<Span<'static>> {
    let full = (done * cells).checked_div(of).unwrap_or(0);
    vec![
        Span::styled("█".repeat(full), fg(GREEN)),
        Span::styled("░".repeat(cells - full), fg(LINE)),
    ]
}

fn padded(mut span: Span<'static>, width: usize) -> Vec<Span<'static>> {
    span = Span::styled(fit(&span.content, width), span.style);
    let gap = width.saturating_sub(span.width());
    vec![span, Span::raw(" ".repeat(gap))]
}

/// How wide the column of the short ids is, so that every title begins at the same place.
fn ids<'a>(beads: impl Iterator<Item = &'a maykr_core::BeadId>) -> usize {
    beads
        .map(|bead| short(bead).chars().count())
        .max()
        .map_or(0, |most| most.min(8))
}

/// A seat as the texts call it.
fn title(seat: &SeatAddress) -> String {
    name(seat).content.into_owned()
}

/// A few words in the colour of how they are meant.
fn said(says: &Says) -> Span<'static> {
    let color = match says.mood {
        Mood::Yours => ORANGE,
        Mood::Failed => RED,
        Mood::Ready => GREEN,
        Mood::Warns => YELLOW,
        Mood::Quiet => MUTED,
        Mood::As(state) => state_color(state),
    };
    Span::styled(words::line(&says.text), fg(color))
}

/// The one thing that is next, in a few words.
fn sentence(hud: &Hud, row: &BeadRow) -> Span<'static> {
    said(&hud.look().says(row, &title))
}

/// The mark of something that was said to the Slayer, in the one cell before the state.
fn note_mark(is: bool) -> Span<'static> {
    Span::styled(if is { NOTE } else { " " }, fg(BLUE))
}

fn entry_line(hud: &Hud, entry: &Entry, ids: usize, width: usize) -> Line<'static> {
    let row = &hud.beads()[entry.at];
    let mut right = Vec::new();
    let runs = entry.section == Section::Engaged && entry.of > 0;
    if runs && width >= 80 {
        right.extend(bar(entry.done, entry.of, 10));
        let count = format!(" {}/{}", entry.done, entry.of);
        right.extend(padded(Span::styled(count, fg(MUTED)), 7));
    }
    let says = (width * 2 / 5).clamp(18, 56);
    let says = says.saturating_sub(right.iter().map(Span::width).sum());
    right.extend(padded(sentence(hud, row), says));
    if width >= 60 {
        right.push(Span::raw("  "));
        right.extend(padded(has_it(row), 7));
    }
    let taken: usize = right.iter().map(Span::width).sum();
    let room = width.saturating_sub(taken + ids + 8);
    let ink = if matches!(entry.state, State::Done | State::OnHold) {
        MUTED
    } else {
        INK
    };
    let mark = format!(" {} ", symbol(entry.state));
    let mut line = vec![
        note_mark(entry.note && entry.state != State::Notice),
        Span::styled(mark, fg(state_color(entry.state))),
    ];
    line.extend(padded(
        Span::styled(short(&row.id).to_owned(), fg(MUTED)),
        ids,
    ));
    line.push(Span::raw("  "));
    line.extend(padded(Span::styled(row.title.clone(), fg(ink)), room));
    line.push(Span::raw("  "));
    line.append(&mut right);
    Line::from(line)
}

/// The missions of the open Project.
pub fn missions(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    if hud.is_chat() {
        return mission(frame, area, hud, seen);
    }
    let board = hud.board();
    if board.is_empty() {
        let filter = hud.known().map_or("", |known| &known.place.shown.filter);
        let none = if filter.is_empty() {
            "  Arena clear.".to_owned()
        } else {
            format!("  Nothing holds “{}”: esc shows all.", words::line(filter))
        };
        return frame.render_widget(Line::styled(none, fg(MUTED)), area);
    }
    let width = usize::from(area.width);
    let mut lines = Vec::new();
    let mut before = None;
    let shown = board.iter().filter_map(|item| match item {
        Item::Entry(entry) => Some(&hud.beads()[entry.at].id),
        Item::Fold { .. } => None,
    });
    let ids = ids(shown);
    for (at, item) in board.iter().enumerate() {
        let section = match item {
            Item::Entry(entry) => entry.section,
            Item::Fold { .. } => Section::Skirmishes,
        };
        if before != Some(section) {
            if before.is_some() {
                lines.push((None, Line::default()));
            }
            if section != Section::Skirmishes {
                let title = format!(" {}", section.title());
                lines.push((None, Line::styled(title, bold(MUTED))));
            }
        }
        before = Some(section);
        let line = match item {
            Item::Entry(entry) => entry_line(hud, entry, ids, width),
            Item::Fold { open, works } => {
                let mut line = vec![
                    Span::styled(format!(" {}", section.title()), bold(MUTED)),
                    Span::styled(format!("  {open} open"), fg(MUTED)),
                ];
                if *works > 0 {
                    line.push(Span::styled(format!("  ● {works}"), fg(GREEN)));
                }
                if at == hud.line() {
                    line.push(Span::styled("  enter shows or folds them", fg(LINE)));
                }
                Line::from(line)
            }
        };
        lines.push((Some(at), line));
    }
    draw_list(frame, area, Block::default(), lines, hud.line(), seen);
}

const LABEL: usize = 12;

type Lines = Vec<(Option<usize>, Line<'static>)>;

/// A text beside its name, in at most so many lines.
fn field(lines: &mut Lines, label: Span<'static>, text: &str, width: u16, most: usize) {
    let room = width.saturating_sub(u16::try_from(LABEL).unwrap_or(0) + 1);
    let mut wrapped = wrapped(text.trim(), room);
    if wrapped.len() > most {
        wrapped.truncate(most);
        if let Some(last) = wrapped.last_mut() {
            let short = fit(last, usize::from(room).saturating_sub(2));
            *last = format!("{} …", short.trim_end_matches('…').trim_end());
        }
    }
    let mut label = Some(label);
    for text in wrapped {
        let mut line = vec![Span::raw(" ")];
        line.extend(padded(label.take().unwrap_or_default(), LABEL));
        line.push(Span::styled(text, fg(INK)));
        lines.push((None, Line::from(line)));
    }
}

fn gap(lines: &mut Lines) {
    if lines.last().is_some_and(|(_, line)| line.width() > 0) {
        lines.push((None, Line::default()));
    }
}

/// The first paragraph: what comes after it is in the log.
fn first(text: &str) -> &str {
    text.trim().split("\n\n").next().unwrap_or("")
}

/// How the mission stands: the bar is counted here, the texts are the UAC's.
fn sitrep(lines: &mut Lines, hud: &Hud, bead: &BeadView, width: u16) {
    let Some(says) = hud.look().sitrep(bead) else {
        return;
    };
    let mut head = vec![Span::raw(" ")];
    head.extend(padded(Span::styled("SITREP", bold(YELLOW)), LABEL));
    if says.of > 0 {
        head.extend(bar(says.done, says.of, 20));
        let count = format!("  {}/{}   ", says.done, says.of);
        head.push(Span::styled(count, fg(INK)));
    }
    if let Some(at) = says.written {
        head.push(Span::styled("u▲c", bold(BLOOD)));
        head.push(Span::styled(format!("  {}", ago(hud, at)), fg(MUTED)));
        if says.since > 0 {
            let tasks = if says.since == 1 { "task" } else { "tasks" };
            head.push(Span::styled(
                format!(" · since then {} {tasks} done", says.since),
                fg(ORANGE),
            ));
        }
    } else {
        head.push(Span::styled("none written yet", fg(MUTED)));
    }
    gap(lines);
    lines.push((None, Line::from(head)));
    for (text, name, color) in [
        (says.was_done, "Done", MUTED),
        (says.stuck, "Stuck", RED),
        (says.now, "Now", MUTED),
        (says.next, "Next", MUTED),
    ] {
        if let Some(text) = text {
            field(
                lines,
                Span::styled(format!("  {name}"), fg(color)),
                text,
                width,
                3,
            );
        }
    }
}

/// What was decided, the latest first: the question, the answer, and why where that is known.
fn decisions(lines: &mut Lines, hud: &Hud, bead: &BeadView, width: u16) {
    let detail = hud.detail.as_ref().filter(|(of, ..)| *of == bead.id);
    let detail = detail.and_then(|(_, _, told)| told.as_ref().ok());
    let decided = page::decided(detail.map_or(&[][..], |detail| &detail.questions));
    let many = decided.len();
    for (at, decided) in decided.into_iter().take(3).enumerate() {
        if at == 0 {
            gap(lines);
        }
        let label = if at == 0 { "DECISIONS" } else { "" };
        let label = Span::styled(label, bold(YELLOW));
        field(lines, label, &words::line(decided.question), width, 1);
        let why = decided
            .why
            .map_or_else(String::new, |why| format!(" ({})", words::line(why)));
        let says = format!("→ {}{why}", words::line(decided.answer));
        field(lines, Span::raw(""), &says, width, 2);
    }
    if many > 3 {
        let more = format!("{}{} more: l log", " ".repeat(LABEL + 1), many - 3);
        lines.push((None, Line::styled(more, fg(MUTED))));
    }
}

/// What the pm proposes. It stands where the sitrep comes once the mission runs.
fn plan(lines: &mut Lines, bead: &BeadView, width: u16) {
    let plan = page::plan(bead);
    gap(lines);
    for (text, name, color) in [
        (plan.what, "PLAN", bold(YELLOW)),
        (plan.not_in, "  Not in", fg(MUTED)),
        (plan.risk, "  Risk", fg(MUTED)),
    ] {
        let text = text.unwrap_or("not said yet");
        field(lines, Span::styled(name, color), text, width, 4);
    }
}

/// A key that is an answer to what stands above it.
fn choice(lines: &mut Lines, key: &str, says: &str, style: Style, more: &str) {
    lines.push((
        None,
        Line::from(vec![
            Span::raw(" ".repeat(LABEL)),
            Span::styled(format!(" {key}  {says} "), style),
            Span::styled(more.to_owned(), fg(GREEN)),
        ]),
    ));
}

/// The one thing only the Slayer can bring on. Nothing stands here when it goes on without them.
fn your_call(lines: &mut Lines, hud: &Hud, bead: &BeadView, width: u16) {
    let Some(row) = hud.row(&bead.id) else {
        return;
    };
    let look = hud.look();
    let next = look.next(row);
    let calls = look.call(row, &title);
    // Several questions may stand here: each has less room.
    let most = if matches!(next, Next::Answer(..)) {
        4
    } else {
        6
    };
    for (at, text) in calls.iter().enumerate() {
        let label = if at == 0 { "YOUR CALL" } else { "" };
        field(lines, Span::styled(label, bold(ORANGE)), text, width, most);
    }
    let plain = fg(INK);
    match next {
        Next::Answer(..) => {
            let says = match look.settles(&bead.id) {
                Some(session) => format!("Settle it with {}", title(&session.seat)),
                None => "Open an agent to settle it with".to_owned(),
            };
            choice(lines, "o", &says, plain, "");
        }
        Next::Talk(seat) => {
            choice(lines, "o", &format!("Talk to {}", title(&seat)), plain, "");
        }
        Next::Failed(_) => choice(lines, "o", "Look at its session", plain, ""),
        Next::Below(_) => choice(lines, "↑↓", "Choose it below, enter opens it", plain, ""),
        Next::Plan => choice(lines, "p", "Plan it with the pm", plain, ""),
        Next::Go => {
            for lack in look.lacks(row) {
                let lack = format!("{}⚠ {lack}", " ".repeat(LABEL + 1));
                lines.push((None, Line::styled(lack, fg(YELLOW))));
            }
            let (_, of) = board::progress(hud.beads(), &bead.id);
            let says = match of {
                0 => "Go".to_owned(),
                1 => "Go, 1 task".to_owned(),
                _ => format!("Go, all {of} tasks"),
            };
            choice(lines, "g", &says, plain, "");
            if board::is_mission(hud.beads(), row) {
                match look.agent_on(&bead.id).map(|row| title(&row.seat)) {
                    Some(who) => choice(lines, "o", &format!("Change it with {who}"), plain, ""),
                    None => choice(lines, "p", "Change it with the pm", plain, ""),
                }
            }
        }
        Next::Held => choice(lines, "H", "Let it go on", plain, ""),
        Next::Nothing => {}
    }
    gap(lines);
}

/// What was said to the Slayer here and is not put away. It asks for nothing.
fn notices(lines: &mut Lines, hud: &Hud, bead: &BeadView, width: u16) {
    if !hud.look().has_note(&bead.id) {
        return;
    }
    for (at, (who, text)) in chat::told(bead).into_iter().enumerate() {
        let label = if at == 0 { "NOTICE" } else { "" };
        let text = format!("{who}: {text}");
        field(lines, Span::styled(label, bold(BLUE)), &text, width, 4);
    }
    choice(lines, "d", "Put it away", fg(INK), "");
    gap(lines);
}

/// The keys that make sense on this page now.
pub fn keys(hud: &Hud) -> Vec<(&'static str, KeyCode)> {
    let mut keys = vec![("esc back", KeyCode::Esc)];
    let bead = hud.bead().map(|(_, bead)| bead);
    if let Some(row) = bead.as_ref().and_then(|bead| hud.row(bead)) {
        let next = hud.look().next(row);
        let runs = hud.look().agent_on(&row.id).is_some();
        match &next {
            Next::Answer(..) => keys.push(("o settle it", KeyCode::Char('o'))),
            Next::Plan => keys.push(("p plan", KeyCode::Char('p'))),
            Next::Go => {
                keys.push(("g go", KeyCode::Char('g')));
                if !runs && board::is_mission(hud.beads(), row) {
                    keys.push(("p change plan", KeyCode::Char('p')));
                }
            }
            Next::Held => keys.push(("H hold off", KeyCode::Char('H'))),
            Next::Talk(_) | Next::Failed(_) | Next::Below(_) | Next::Nothing => {}
        }
        if hud.look().has_note(&row.id) {
            keys.push(("d put away", KeyCode::Char('d')));
        }
        if runs && !matches!(next, Next::Answer(..)) {
            keys.push(("o session", KeyCode::Char('o')));
        }
        if !hud.related().is_empty() {
            keys.push(("enter open task", KeyCode::Enter));
        }
        let state = hud.look().state_of(row);
        if hud.look().section_of(row) == Section::Engaged && state != Some(State::OnHold) {
            keys.push(("h hold", KeyCode::Char('h')));
        }
    }
    keys.push(("c order", KeyCode::Char('c')));
    keys.push(("l log", KeyCode::Char('l')));
    keys.push(("i next call", KeyCode::Char('i')));
    keys
}

fn headline(hud: &Hud, bead: &BeadView, width: u16) -> Line<'static> {
    let mut path = Vec::new();
    if let Some((project, _)) = hud.bead() {
        path.push(Span::styled(format!(" {project} › "), bold(MAUVE)));
    }
    let look = hud.look();
    let above = look.above(bead.parent.as_ref()).into_iter().take(6);
    let above: Vec<&BeadRow> = above.collect();
    let above = above.into_iter().rev();
    path.extend(above.map(|row| Span::styled(format!("{} › ", fit(&row.title, 24)), fg(MUTED))));
    let row = hud.row(&bead.id);
    let phase = row.map_or(Phase::Task(State::Unclear), |row| look.phase(row));
    let mut right = vec![match phase {
        Phase::OnHold => Span::styled(phase.word(), bold(MUTED)),
        Phase::Mission(Section::Engaged) => Span::styled(phase.word(), bold(GREEN)),
        Phase::Mission(_) => Span::styled(phase.word(), bold(YELLOW)),
        Phase::Task(state) => {
            let says = format!("{} {}", symbol(state), phase.word());
            Span::styled(says, fg(state_color(state)))
        }
    }];
    let alone = !row.is_some_and(|row| board::is_mission(hud.beads(), row));
    let seat = bead.owner.as_ref().map(|owner| &owner.seat);
    if let Some(seat) = seat.or(bead.assigned.as_ref()) {
        right.push(Span::raw("   "));
        right.extend(who(hud, seat));
    }
    if alone && work::marks(&bead.steering).go {
        right.push(Span::styled("   go", fg(GREEN)));
    }
    // What an agent calls it, whole: the lists show the short one.
    right.push(Span::styled(format!("   {} ", bead.id), fg(MUTED)));
    let taken: usize = path.iter().chain(&right).map(Span::width).sum();
    let room = usize::from(width).saturating_sub(taken + 2);
    path.extend(padded(
        Span::styled(words::line(&bead.title), bold(INK)),
        room,
    ));
    path.push(Span::raw("  "));
    path.append(&mut right);
    Line::from(path)
}

fn mission(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let high = chat::line_height(hud, area);
    let [top, _, body, line] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(high),
    ])
    .areas(area);
    if high > 0 {
        chat::line(frame, line, hud, seen);
    }
    let Some((_, id)) = hud.bead() else {
        return;
    };
    let Some(bead) = hud.look().text_of(&id) else {
        // It is there in a moment; only what went wrong is said.
        if let Some((of, _, Err(why))) = &hud.detail
            && *of == id
        {
            frame.render_widget(Paragraph::new(plain(&why.to_string())), body);
        }
        return;
    };
    frame.render_widget(headline(hud, bead, top.width), top);
    if hud.thread {
        return chat::log(frame, body, hud, bead, seen);
    }
    let width = body.width.min(WIDE + 14);
    let tasks = hud.related();
    let most = if tasks.is_empty()
        && !hud
            .row(&id)
            .is_some_and(|row| board::is_mission(hud.beads(), row))
    {
        usize::MAX
    } else {
        3
    };
    let mut lines = Lines::new();
    your_call(&mut lines, hud, bead, width);
    notices(&mut lines, hud, bead, width);
    let settled = |text: &str| {
        let text = if text.trim().is_empty() {
            "not settled yet"
        } else {
            text
        };
        text.to_owned()
    };
    let objective = page::objective(bead).unwrap_or_else(|| {
        if most == 3 {
            first(&bead.description)
        } else {
            &bead.description
        }
    });
    field(
        &mut lines,
        Span::styled("OBJECTIVE", bold(YELLOW)),
        &settled(objective),
        width,
        most,
    );
    gap(&mut lines);
    field(
        &mut lines,
        Span::styled("DONE WHEN", bold(YELLOW)),
        &settled(page::done_when(bead)),
        width,
        most,
    );
    if most == 3 {
        if hud.look().is_planned(bead) {
            plan(&mut lines, bead, width);
        } else {
            sitrep(&mut lines, hud, bead, width);
        }
    }
    decisions(&mut lines, hud, bead, width);
    if most == 3 {
        gap(&mut lines);
        let title = if tasks.is_empty() {
            " TASKS       none yet"
        } else {
            " TASKS"
        };
        lines.push((None, Line::styled(title, bold(YELLOW))));
    }
    let ids = ids(tasks.iter().map(|(_, task)| task));
    for (at, (_, task)) in tasks.iter().enumerate() {
        let Some(row) = hud.row(task) else {
            continue;
        };
        let state = hud.look().state_of(row).unwrap_or(State::Unclear);
        let note = match hud.look().task_says(row, &title) {
            TaskSays::After(on) => Span::styled(format!("after “{}”", fit(&on, 20)), fg(MUTED)),
            TaskSays::Nothing => Span::raw(""),
            TaskSays::Says(says) => said(&says),
        };
        let mut right = padded(has_it(row), 9);
        right.extend(padded(note, 30));
        let ink = if state == State::Done { MUTED } else { INK };
        let mark = format!(" {} ", symbol(state));
        let noted = board::has_note(hud.beads(), row, hud.shown_inbox());
        let mut line = vec![
            Span::raw(" "),
            note_mark(noted),
            Span::styled(mark, fg(state_color(state))),
        ];
        line.extend(padded(Span::styled(short(task).to_owned(), fg(MUTED)), ids));
        line.push(Span::raw("  "));
        let room = usize::from(body.width).saturating_sub(48 + ids);
        line.extend(padded(Span::styled(row.title.clone(), fg(ink)), room));
        line.push(Span::raw("  "));
        line.append(&mut right);
        lines.push((Some(at), Line::from(line)));
    }
    if tasks.is_empty() {
        let lines = lines.into_iter().map(|(_, line)| line).collect();
        return draw_text(frame, body, Block::default(), lines, hud.scroll, seen);
    }
    draw_list(frame, body, Block::default(), lines, hud.related_at, seen);
}

/// What a go on this would lack, for the box that asks.
pub fn lacks(hud: &Hud, bead: &maykr_core::BeadId) -> Vec<Line<'static>> {
    let lacks = hud
        .row(bead)
        .map(|row| hud.look().lacks(row))
        .unwrap_or_default();
    let warn = |text: &&str| Line::styled(format!("⚠ {text}"), bold(ORANGE));
    let mut lines: Vec<Line<'static>> = lacks.iter().map(warn).collect();
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}
