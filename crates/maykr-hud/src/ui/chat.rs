//! Sketch: the log of a mission, and the line for one order or one answer. To talk there is the
//! session of the agent.

use maykr_api::CommentView;
use maykr_core::{Actor, SeatAddress};
use ratatui::widgets::Borders;

use super::*;

fn head(who: Span<'static>, more: String) -> Line<'static> {
    Line::from(vec![who, Span::styled(more, fg(MUTED))])
}

fn says(lines: &mut Vec<Line<'static>>, text: &str, width: u16) {
    for line in wrapped(text.trim_end(), width.saturating_sub(2)) {
        lines.push(Line::styled(format!("  {line}"), fg(INK)));
    }
    lines.push(Line::default());
}

/// The seat that was written to last and has said nothing since.
pub fn owes(comments: &[CommentView]) -> Option<&CommentView> {
    let at = comments
        .iter()
        .rposition(|c| c.author == Actor::Slayer && c.to.is_some())?;
    let asked = &comments[at];
    let answered = comments[at + 1..]
        .iter()
        .any(|c| matches!(&c.author, Actor::Seat { seat, .. } if Some(seat) == asked.to.as_ref()));
    (!answered).then_some(asked)
}

fn status(hud: &Hud, seat: &SeatAddress) -> String {
    let Some((_, Ok(told))) = &hud.sessions else {
        return "asking what it does…".to_owned();
    };
    let row = told
        .sessions
        .iter()
        .find(|row| row.seat == *seat && row.state == "running");
    row.map_or_else(
        || "no session of it is listed; it hears of it when one is there".to_owned(),
        |row| state::agent(row, hud.inbox().into_iter()).word().to_owned(),
    )
}

/// Replies and notices for the Slayer: they are no comments, and stand on the bead itself until
/// he puts them away, without a time. Who says it, and what.
pub fn told(bead: &BeadView) -> Vec<(String, String)> {
    let mut told: Vec<(u64, &String)> = bead
        .metadata
        .iter()
        .filter_map(|(key, text)| {
            let number = key.strip_prefix(maykr_core::protocol::INBOX_ENTRY)?;
            Some((number.parse().ok()?, text))
        })
        .collect();
    told.sort_unstable();
    let split = |(_, entry): (u64, &String)| {
        let text = entry.split_once(": ").map_or(entry.as_str(), |(_, t)| t);
        let who = text.split_once(": ");
        let who = who.and_then(|(who, text)| Some((who.parse::<SeatAddress>().ok()?, text)));
        who.map_or_else(
            || ("maykrd".to_owned(), text.to_owned()),
            |(seat, text)| (desk::name(&seat).content.into_owned(), text.to_owned()),
        )
    };
    told.into_iter().map(split).collect()
}

/// Everything that was said of a mission, in full.
pub fn log(frame: &mut Frame, area: Rect, hud: &Hud, bead: &BeadView, seen: &mut Seen) {
    // A longer line is hard to read.
    let area = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(1).min(WIDE + 4),
        ..area
    };
    let width = area.width.saturating_sub(2);
    let mut lines = Vec::new();
    for (name, text) in [
        ("OBJECTIVE", &bead.description),
        ("DONE WHEN", &bead.acceptance),
    ] {
        if !text.trim().is_empty() {
            lines.push(Line::styled(name, bold(YELLOW)));
            says(&mut lines, text, width);
        }
    }
    lines.push(Line::styled("LOG", bold(YELLOW)));
    for comment in &bead.comments {
        let who = match &comment.author {
            Actor::Slayer => Span::styled("you", bold(MAUVE)),
            Actor::Daemon => Span::styled("maykrd", bold(MUTED)),
            Actor::Seat { seat, .. } => desk::name(seat),
        };
        let to = comment.to.as_ref();
        let to = to.map(|to| format!(" → {}", desk::name(to).content));
        let ago = ago(hud, comment.at);
        lines.push(head(who, format!("{}  {ago}", to.unwrap_or_default())));
        says(&mut lines, &comment.text, width);
    }
    let detail = hud.detail.as_ref().filter(|(of, ..)| *of == bead.id);
    let detail = detail.and_then(|(_, _, told)| told.as_ref().ok());
    let questions = detail.map_or(&[][..], |detail| &detail.questions);
    for question in questions.iter().filter(|q| q.state == BeadState::Closed) {
        let answer = question.metadata.get(maykr_core::steering::ANSWER);
        let answer = answer.map_or("closed without an answer", String::as_str);
        lines.push(Line::styled("Your call", bold(ORANGE)));
        for line in wrapped(&question.title, width.saturating_sub(2)) {
            lines.push(Line::styled(format!("  {line}"), fg(MUTED)));
        }
        let more = |key: &str, name: &str| {
            let text = question.metadata.get(key);
            text.map_or_else(String::new, |text| format!("\n{name} {text}"))
        };
        let more = format!("{}{}", more("why", "why:"), more("noted-by", "noted by"));
        says(&mut lines, &format!("→ {answer}{more}"), width);
    }
    for (who, text) in told(bead) {
        let who = Span::styled(who, bold(BLUE));
        lines.push(head(who, " → you".to_owned()));
        says(&mut lines, &text, width);
    }
    if let Some(asked) = owes(&bead.comments)
        && let Some(seat) = &asked.to
    {
        let waits = format!("… {}: {}", desk::name(seat).content, status(hud, seat));
        lines.push(Line::styled(waits, fg(GREEN)));
    }
    let scroll = if hud.chat.stick { u16::MAX } else { hud.scroll };
    draw_text(frame, area, Block::default(), lines, scroll, seen);
}

fn typed(hud: &Hud, width: u16) -> Vec<Line<'static>> {
    let chat = &hud.chat;
    let (before, after) = chat.draft.sides();
    if let Some(text) = &chat.sending {
        let text = fit(&format!("sending: {text}"), usize::from(width));
        return vec![Line::styled(text, fg(BLUE))];
    }
    wrapped(&format!("{before}▏{after}"), width)
        .into_iter()
        .map(|line| Line::styled(line, fg(INK)))
        .collect()
}

/// How many lines the line takes with its rule: none while nothing is written.
pub fn line_height(hud: &Hud, area: Rect) -> u16 {
    if !hud.chat.writing && hud.chat.sending.is_none() {
        return 0;
    }
    let lines = typed(hud, area.width.saturating_sub(2)).len();
    u16::try_from(lines)
        .unwrap_or(u16::MAX)
        .min(area.height / 2)
        + 1
}

pub fn line(frame: &mut Frame, area: Rect, hud: &Hud, seen: &mut Seen) {
    let typed = typed(hud, area.width.saturating_sub(2));
    // The end of what is typed stays to be seen.
    let shown = typed.len().min(usize::from(area.height.saturating_sub(1)));
    let typed = typed[typed.len() - shown..].to_vec();
    let to = hud.writes_to();
    let to = to.map_or_else(
        || "nobody".to_owned(),
        |to| desk::name(&to).content.into_owned(),
    );
    let title = if hud.answers().is_some() {
        " YOUR CALL · in your own words ".to_owned()
    } else {
        format!(" ORDER to {to} · tab: somebody else ")
    };
    let block = Block::new()
        .borders(Borders::TOP)
        .border_style(fg(ORANGE))
        .title(title)
        .title_style(bold(ORANGE))
        .padding(Padding::horizontal(1));
    frame.render_widget(Paragraph::new(typed).block(block), area);
    seen.hits.push((area, Hit::Text));
}
