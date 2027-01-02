//! `maykr board`, and what `maykr show` says of a mission beside its texts: what the HUD shows,
//! in words. What follows from what was read is worked out in `maykr-view`, where the HUD has it
//! from, and nowhere here.
//!
//! Both ask the daemon several times, for what anybody may ask who may run them: the beads with
//! steering, what waits for the Slayer, the sessions, and the texts of single beads. The texts
//! are read one by one, so there is a bound, and what was not read is said to be not read.

use std::collections::{BTreeMap, BTreeSet};

use maykr_api::{BeadRow, BeadView, Envelope, InboxView, Reply, Response, SessionRow, Transport};
use maykr_api::{TransportError, Verb};
use maykr_core::agreed::Agreed;
use maykr_core::protocol::INBOX;
use maykr_core::{BeadId, BeadKind, BeadState, ProjectKey, SeatAddress, Timestamp};
use maykr_view::board::{self, Entry, Item, Shown, short};
use maykr_view::next::{Next, TaskSays};
use maykr_view::state::{self, State};
use maykr_view::{Look, page};
use serde_json::{Value, json};

use crate::args::Parsed;
use crate::render::{Ctx, ROW_CLIP, at};
use crate::toon::{Cell, Toon, clip, span};

pub const WORD: &str = "board";

/// The word of the command that says it of one bead.
pub const SHOW: &str = "show";

/// How many texts one command reads when nobody says how many.
pub const TEXTS: usize = 30;

const NOT_READ: &str = "not read";

/// Why there is no board.
pub enum Stop {
    /// The daemon said something else, a refusal for one: that is the answer.
    Said(Box<Response>),
    Lost(TransportError),
}

impl Stop {
    fn said(answer: Response) -> Self {
        Self::Said(Box::new(answer))
    }
}

/// What is not known of a Project, each thing in a sentence.
type Gaps = Vec<String>;

/// What was read of one Project.
struct Read {
    project: Option<ProjectKey>,
    beads: Vec<BeadRow>,
    inbox: Vec<InboxView>,
    sessions: Vec<SessionRow>,
    texts: BTreeMap<BeadId, BeadView>,
    /// Whether a Session asks: it has no Inbox of the Slayer, and "you" is not it.
    session: bool,
    /// Whether the sessions are known at all.
    looked: bool,
    gaps: Gaps,
    /// The beads whose texts were to be read and were not.
    unread: Vec<BeadId>,
    /// The beads with something for the Slayer on them that was not read: who asked, or what was
    /// said, is not known.
    unheard: BTreeSet<BeadId>,
}

/// The way to the daemon for more than one question.
struct Asks<'a> {
    envelope: &'a mut Envelope,
    transport: &'a mut dyn Transport,
    /// How many texts may still be read.
    left: usize,
}

impl Asks<'_> {
    fn ask(&mut self, verb: Verb) -> Result<Reply, Stop> {
        self.envelope.request.verb = verb;
        match self.transport.call(self.envelope) {
            Ok(Response::Done(reply)) => Ok(reply),
            Ok(refused) => Err(Stop::said(refused)),
            Err(lost) => Err(Stop::Lost(lost)),
        }
    }

    /// The texts of these beads, in this order, as long as the bound allows.
    fn read(&mut self, read: &mut Read, beads: Vec<BeadId>) -> Result<(), Stop> {
        for bead in beads {
            if read.texts.contains_key(&bead) {
                continue;
            }
            if self.left == 0 {
                if !read.unread.contains(&bead) {
                    read.unread.push(bead);
                }
                continue;
            }
            self.left -= 1;
            match self.ask(Verb::Show { bead: bead.clone() })? {
                Reply::Bead(text) => read.texts.insert(bead, *text),
                other => return Err(Stop::said(Response::Done(other))),
            };
        }
        Ok(())
    }

    /// What waits for the Slayer. A Session is not given their Inbox: the same stands on the
    /// beads that carry its label, and those it may read.
    fn inbox(&mut self, read: &mut Read) -> Result<(), Stop> {
        let items = match self.ask(Verb::Inbox {})? {
            Reply::Inbox { items } => items,
            Reply::Mail { .. } => {
                read.session = true;
                self.marked_beads(read)?
            }
            other => return Err(Stop::said(Response::Done(other))),
        };
        read.inbox = state::waiting(items, &read.beads);
        Ok(())
    }

    fn marked_beads(&mut self, read: &mut Read) -> Result<Vec<InboxView>, Stop> {
        let Some(project) = read.project.clone() else {
            return Ok(Vec::new());
        };
        let marked = |row: &&BeadRow| {
            row.state != BeadState::Closed && row.labels.iter().any(|label| label == INBOX)
        };
        let marked: Vec<BeadRow> = read.beads.iter().filter(marked).cloned().collect();
        self.read(read, marked.iter().map(|row| row.id.clone()).collect())?;
        let mut items = Vec::new();
        for row in &marked {
            match read.texts.get(&row.id) {
                Some(text) => items.extend(page::for_the_slayer(&project, text)),
                None => {
                    read.unheard.insert(row.id.clone());
                    items.push(page::unheard(&project, row));
                }
            }
        }
        Ok(items)
    }

    fn sessions(&mut self, read: &mut Read) -> Result<(), Stop> {
        match self.ask(Verb::Sessions {}) {
            Ok(Reply::Sessions {
                arenas, sessions, ..
            }) => {
                let away = arenas.iter().filter_map(|row| {
                    let why = row.problem.as_ref()?;
                    Some(format!("the sessions on {}: {why}", row.arena))
                });
                read.gaps.extend(away);
                read.sessions = sessions;
                read.looked = true;
            }
            Ok(other) => return Err(Stop::said(Response::Done(other))),
            // Nothing else hangs on them: the rest is said all the same.
            Err(Stop::Said(said)) => match *said {
                Response::Refused(error) => {
                    read.gaps.push(format!("the sessions: {}", error.message));
                }
                other => return Err(Stop::said(other)),
            },
            Err(lost) => return Err(lost),
        }
        Ok(())
    }

    /// The beads of the Project and what waits for the Slayer in it.
    fn project(&mut self) -> Result<Read, Stop> {
        let beads = match self.ask(all())? {
            Reply::Beads { beads, .. } => beads,
            other => return Err(Stop::said(Response::Done(other))),
        };
        // Where none is named it is the one of the Session, or the only one there is.
        let project = match self.envelope.request.project.clone() {
            Some(project) => Some(project),
            None => match self.ask(Verb::Home {})? {
                Reply::Home(home) => home.projects.into_iter().next(),
                other => return Err(Stop::said(Response::Done(other))),
            },
        };
        let mut read = Read {
            project,
            beads,
            inbox: Vec::new(),
            sessions: Vec::new(),
            texts: BTreeMap::new(),
            session: false,
            looked: false,
            gaps: Vec::new(),
            unread: Vec::new(),
            unheard: BTreeSet::new(),
        };
        self.inbox(&mut read)?;
        Ok(read)
    }
}

/// Every bead of the Project, with what steering makes of it: what `maykr board` asks first.
pub fn all() -> Verb {
    Verb::List {
        kind: None,
        state: None,
        label: None,
        parent: None,
        assigned: None,
        steering: true,
        limit: None,
    }
}

/// How many texts may be read, as the command line says.
pub fn texts(parsed: &Parsed) -> Result<usize, String> {
    match parsed.opt("texts") {
        Some(text) => parsed.number(text, "--texts"),
        None => Ok(TEXTS),
    }
}

impl Read {
    fn look<'a>(&'a self, listed: &'a [BeadRow]) -> Look<'a> {
        Look {
            project: self.project.as_ref(),
            beads: listed,
            inbox: &self.inbox,
            sessions: &self.sessions,
            texts: &self.texts,
            page: None,
            behind: &[],
        }
    }

    /// What is next for it, in the words of the HUD. Who asked is said only where it was read.
    fn next(&self, look: &Look, row: &BeadRow) -> String {
        if let Next::Answer(None, question) = look.next(row)
            && self.unheard_on(row)
        {
            return format!("asked, by whom is {NOT_READ}: {question}");
        }
        let says = look.says(row, &SeatAddress::to_string).text;
        // The HUD leaves the place empty until it has read the texts.
        if says.is_empty() {
            NOT_READ.to_owned()
        } else {
            says
        }
    }

    fn unheard_on(&self, row: &BeadRow) -> bool {
        let here = |bead: &BeadId| {
            let asked = self.beads.iter().find(|row| row.id == *bead);
            *bead == row.id || asked.is_some_and(|asked| asked.parent.as_ref() == Some(&row.id))
        };
        self.unheard.iter().any(here)
    }
}

/// Whether the Slayer agreed to it, where that is a question: what has a go or is done needs no
/// word of it any more.
fn agreed(look: &Look, row: &BeadRow) -> Option<&'static str> {
    let go = row.steering.as_ref().is_some_and(|says| says.go_in_effect);
    let over = matches!(look.state_of(row), None | Some(State::Done | State::Notice));
    (!go && !over).then(|| match look.agreed(row) {
        Agreed::Yes => "yes",
        Agreed::No => "no",
        Agreed::Changed => "changed since",
        Agreed::Unread => NOT_READ,
    })
}

/// What `maykr board` prints, in the form of its JSON.
#[derive(Debug)]
pub struct Board(Value);

/// Asks for the board.
pub fn board(
    envelope: &mut Envelope,
    transport: &mut dyn Transport,
    parsed: &Parsed,
) -> Result<Board, Stop> {
    let mut asks = Asks {
        envelope,
        transport,
        left: texts(parsed).unwrap_or(TEXTS),
    };
    let mut read = asks.project()?;
    asks.sessions(&mut read)?;
    let listed = board::listed(read.beads.clone(), &read.inbox);
    let shown = Shown {
        filter: parsed.opt("find").unwrap_or_default(),
        cleared: parsed.has("cleared"),
        single: parsed.has("single"),
        stays: None,
    };
    let found = read.look(&listed).board(shown);
    // Only what is shown is read, a mission with its tasks before the next one.
    let mut wanted = Vec::new();
    {
        let look = read.look(&listed);
        let unagreed = look.unagreed();
        for item in &found.items {
            let Item::Entry(Entry { at, .. }) = item else {
                continue;
            };
            let top = &listed[*at].id;
            let of_it = unagreed
                .iter()
                .filter(|bead| board::root(&listed, bead) == top);
            wanted.extend(of_it.cloned());
        }
    }
    asks.read(&mut read, wanted)?;

    let look = read.look(&listed);
    let (mut open, mut works) = (0, 0);
    let mut missions = Vec::new();
    for item in &found.items {
        match item {
            Item::Fold {
                open: of,
                works: at,
            } => (open, works) = (*of, *at),
            Item::Entry(entry) => {
                let row = &listed[entry.at];
                missions.push(json!({
                    "section": entry.section.title(),
                    "state": entry.state.word(),
                    "id": row.id,
                    "short": short(&row.id),
                    "title": row.title,
                    "single": entry.alone,
                    "done": entry.done,
                    "of": entry.of,
                    "who": state::has_it(row),
                    "next": read.next(&look, row),
                    "notice": entry.note && entry.state != State::Notice,
                    "agreed": agreed(&look, row),
                }));
            }
        }
    }
    let here = |row: &&SessionRow| Some(&row.seat.project) == read.project.as_ref();
    let running = read
        .sessions
        .iter()
        .filter(here)
        .filter(|row| state::runs(row));
    let sessions: Vec<Value> = running
        .map(|row| {
            json!({
                "seat": row.seat,
                "state": state::agent(row, read.inbox.iter()).word(),
                "says": maykr_view::sessions::does(row),
                "for_ms": maykr_view::sessions::held(row),
                "arena": row.arena,
            })
        })
        .collect();
    let agents = read.project.as_ref().filter(|_| read.looked);
    let agents = agents.map(|project| board::at_work(project, &read.inbox, &read.sessions));
    Ok(Board(json!({
        "type": "board",
        "project": read.project,
        "you": if read.session { "the Slayer" } else { "you" },
        "waits_for_you": look.waits_for_you(),
        // Questions about what is done stand on no line of the list.
        "asked_when_done": look.asked_when_done(),
        "agents_at_work": agents,
        "agents": sessions,
        "missions": missions,
        "single_tasks": { "open": open, "at_work": works },
        "folded": { "cleared": found.cleared, "single_tasks": found.single },
        "texts_not_read": read.unread,
        "not_known": read.gaps,
    })))
}

fn word<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn count(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

fn many(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn words(value: &Value) -> Vec<&str> {
    many(value).iter().filter_map(Value::as_str).collect()
}

/// How far it is, where there is anything to count.
fn progress(value: &Value) -> Cell {
    let of = count(&value["of"]);
    let far = format!("{}/{of}", count(&value["done"]));
    Cell::text(if of == 0 { String::new() } else { far })
}

/// What was left out and what is not known is said, whatever else is.
fn gaps(out: &mut Toon, hints: &mut Vec<String>, value: &Value, again: Option<&str>, ctx: &Ctx) {
    let unread = words(&value["texts_not_read"]);
    if !unread.is_empty() {
        out.list(0, "texts_not_read", &unread);
        if let Some(again) = again {
            let bound = texts(ctx.parsed).unwrap_or(TEXTS);
            let all = format!("{again} --texts {}", bound + unread.len());
            hints.push(ctx.run(&all, "to read them too: each is a request of its own"));
        }
    }
    let gaps = words(&value["not_known"]);
    if !gaps.is_empty() {
        out.list(0, "not_known", &gaps);
    }
}

impl Board {
    pub fn json(&self) -> String {
        format!("{}\n", self.0)
    }

    pub fn toon(&self, ctx: &Ctx) -> String {
        let board = &self.0;
        let mut out = Toon::new();
        let mut hints = Vec::new();
        out.maybe(0, "project", board["project"].as_str());
        if word(board, "you") != "you" {
            out.text(0, "you", "in these words is the Slayer, not this session");
        }
        out.plain(0, "waits_for_you", count(&board["waits_for_you"]));
        match board["agents_at_work"].as_u64() {
            Some(agents) => out.plain(0, "agents_at_work", agents),
            None => out.plain(0, "agents_at_work", "not known"),
        };
        let asked = words(&board["asked_when_done"]);
        if !asked.is_empty() {
            out.list(0, "asked_about_what_is_done", &asked);
        }
        let mut cut = false;
        let missions = many(&board["missions"]);
        let rows: Vec<Vec<Cell>> = missions
            .iter()
            .map(|mission| {
                let (next, clipped) = clip(word(mission, "next"), ROW_CLIP, ctx.parsed.has("full"));
                cut |= clipped;
                let notice = mission["notice"] == true;
                vec![
                    Cell::text(word(mission, "section")),
                    Cell::text(word(mission, "state")),
                    Cell::text(word(mission, "short")),
                    Cell::text(word(mission, "title")),
                    progress(mission),
                    Cell::text(word(mission, "who")),
                    Cell::text(next),
                    Cell::text(if notice { "yes" } else { "" }),
                    Cell::text(word(mission, "agreed")),
                ]
            })
            .collect();
        if rows.is_empty() {
            out.plain(0, "missions", "0 missions to show");
        } else {
            let fields = [
                "section", "state", "id", "title", "done", "who", "next", "notice", "agreed",
            ];
            out.table(0, "missions", &fields, &rows);
        }
        let single = &board["single_tasks"];
        if count(&single["open"]) > 0 {
            let works = count(&single["at_work"]);
            let says = format!("{} open, {works} at work", count(&single["open"]));
            out.plain(0, "single_tasks", says);
        }
        let agents = many(&board["agents"]);
        if !agents.is_empty() {
            let row = |agent: &Value| {
                let held = agent["for_ms"].as_u64().map(span);
                vec![
                    Cell::text(word(agent, "state")),
                    Cell::text(word(agent, "seat")),
                    Cell::text(word(agent, "says")),
                    Cell::maybe(held),
                    Cell::text(word(agent, "arena")),
                ]
            };
            let rows: Vec<Vec<Cell>> = agents.iter().map(row).collect();
            let fields = ["state", "seat", "says", "for", "arena"];
            out.table(0, "agents", &fields, &rows);
        }
        // The same question again with one flag more.
        let mut asked = WORD.to_owned();
        for flag in ["cleared", "single", "full"] {
            if ctx.parsed.has(flag) {
                asked.push_str(&format!(" --{flag}"));
            }
        }
        if let Some(text) = ctx.parsed.opt("find") {
            asked.push_str(&format!(" --find {text:?}"));
        }
        let folded = &board["folded"];
        let (cleared, single) = (count(&folded["cleared"]), count(&folded["single_tasks"]));
        if cleared + single > 0 {
            let says = format!("cleared {cleared}, single tasks {single}");
            out.plain(0, "folded", says);
            if cleared > 0 {
                hints.push(ctx.run(&format!("{asked} --cleared"), "for the cleared ones too"));
            }
            if single > 0 {
                hints.push(ctx.run(&format!("{asked} --single"), "for the single tasks too"));
            }
        }
        gaps(&mut out, &mut hints, board, Some(&asked), ctx);
        if cut {
            hints.push(ctx.run(&format!("{asked} --full"), "for the complete texts"));
        }
        if let Some(first) = missions.first() {
            let id = word(first, "id");
            let front = id.strip_suffix(word(first, "short")).unwrap_or_default();
            hints.push(ctx.run(&format!("show {front}<id>"), "for one of them"));
        }
        out.help(&hints);
        out.finish()
    }
}

/// What the page of the HUD says of one bead, in the form of its JSON.
#[derive(Debug)]
pub struct Page(Value);

/// Asks for what the HUD says of a bead that was read. `None`: the HUD has no page of its own
/// for it, a question or the card of the Project.
pub fn page(
    envelope: &mut Envelope,
    transport: &mut dyn Transport,
    bead: &BeadView,
) -> Option<Page> {
    if matches!(bead.kind, BeadKind::Tracker | BeadKind::Decision) {
        return None;
    }
    let mut asks = Asks {
        envelope,
        transport,
        left: TEXTS,
    };
    // The bead itself is there, whatever becomes of the rest.
    Some(match read_page(&mut asks, bead) {
        Ok(page) => page,
        Err(Stop::Said(said)) => match *said {
            Response::Refused(error) => Page::unknown(&error.message),
            Response::Done(_) => Page::unknown("the daemon said something else"),
        },
        Err(Stop::Lost(why)) => Page::unknown(&why.to_string()),
    })
}

fn read_page(asks: &mut Asks, bead: &BeadView) -> Result<Page, Stop> {
    let mut read = asks.project()?;
    read.texts.insert(bead.id.clone(), bead.clone());
    let listed = board::listed(read.beads.clone(), &read.inbox);
    let Some(row) = listed.iter().find(|row| row.id == bead.id) else {
        return Ok(Page::unknown("it is not in the list of the Project"));
    };
    // A look at the sessions costs every Arena its time: only where somebody may be at it.
    let handed = |row: &BeadRow| state::has_it(row).is_some();
    let asked = read.inbox.iter().any(state::asks);
    if handed(row) || board::open_below(&listed, &bead.id).any(handed) || asked {
        asks.sessions(&mut read)?;
    }
    let of_it = |other: &BeadId| {
        let mut at = Some(other);
        for _ in 0..listed.len() {
            match at {
                Some(id) if *id == bead.id => return true,
                Some(id) => {
                    let row = listed.iter().find(|row| row.id == *id);
                    at = row.and_then(|row| row.parent.as_ref());
                }
                None => return false,
            }
        }
        false
    };
    let mut wanted = read.look(&listed).unagreed();
    wanted.retain(of_it);
    asks.read(&mut read, wanted)?;
    // What was decided about it, the latest ones, as the HUD has them.
    let decided = |row: &&BeadRow| {
        row.kind == BeadKind::Decision
            && row.state == BeadState::Closed
            && row.parent.as_ref() == Some(&bead.id)
    };
    let decided: Vec<BeadId> = (read.beads.iter().filter(decided))
        .map(|row| row.id.clone())
        .collect();
    let latest = decided[decided.len().saturating_sub(3)..].to_vec();
    asks.read(&mut read, latest.clone())?;
    let questions: Vec<BeadView> = (latest.iter())
        .filter_map(|bead| read.texts.get(bead).cloned())
        .collect();

    let look = read.look(&listed);
    let state = look.state_of(row).unwrap_or(State::Unclear);
    let next = look.next(row);
    let (done, of) = board::progress(&listed, &bead.id);
    // A go that is there needs nothing any more.
    let lacks = if next == Next::Go {
        look.lacks(row)
    } else {
        Vec::new()
    };
    let settle = look.settles(&bead.id).map(|session| &session.seat);
    let settle = settle.filter(|_| matches!(next, Next::Answer(..)));
    let sitrep = look.sitrep(bead).filter(|_| !look.is_planned(bead));
    let sitrep = sitrep.and_then(|says| {
        let written = says.written?;
        Some(json!({ "written": written, "done_since": says.since }))
    });
    let waited = look.related(&bead.id).into_iter();
    let waited = waited.filter(|(how, _)| *how == page::WAITED_FOR_BY);
    let waited: Vec<BeadId> = waited.map(|(_, bead)| bead).collect();
    let plan = page::plan(bead);
    let parts = [
        ("what", plan.what),
        ("not in", plan.not_in),
        ("risk", plan.risk),
    ];
    let unsaid = parts.iter().filter(|(_, text)| text.is_none());
    let unsaid: Vec<&str> = unsaid.map(|(name, _)| *name).collect();
    let unsaid = if look.is_planned(bead) {
        unsaid
    } else {
        Vec::new()
    };
    let decisions: Vec<Value> = (page::decided(&questions).into_iter())
        .map(|one| json!({ "question": one.question, "answer": one.answer, "why": one.why }))
        .collect();
    let tasks: Vec<Value> = board::tasks(&listed, &bead.id)
        .map(|task| {
            let (done, of) = board::progress(&listed, &task.id);
            let next = match look.task_says(task, &SeatAddress::to_string) {
                TaskSays::Nothing => String::new(),
                TaskSays::After(title) => format!("after “{title}”"),
                TaskSays::Says(_) => read.next(&look, task),
            };
            json!({
                "state": look.state_of(task).unwrap_or(State::Unclear).word(),
                "id": task.id,
                "short": short(&task.id),
                "title": task.title,
                "done": done,
                "of": of,
                "who": state::has_it(task),
                "next": next,
                "notice": board::has_note(&listed, task, &read.inbox),
            })
        })
        .collect();
    Ok(Page(json!({
        "mission": board::is_mission(&listed, row),
        "you": if read.session { "the Slayer" } else { "you" },
        "phase": look.phase(row).word(),
        "section": look.section_of(row).title(),
        "state": state.word(),
        "next": read.next(&look, row),
        "done": done,
        "of": of,
        "call": look.call(row, &SeatAddress::to_string),
        "settle_with": settle,
        "notice": look.has_note(&bead.id),
        "waited_for_by": waited,
        "no_answer_from": page::owes(&bead.comments).and_then(|asked| asked.to.as_ref()),
        "agreed": agreed(&look, row),
        "lacks": lacks,
        "plan_does_not_say": unsaid,
        "sitrep": sitrep,
        "decisions": decisions,
        "decisions_before": decided.len() - latest.len(),
        "tasks": tasks,
        "texts_not_read": read.unread,
        "not_known": read.gaps,
    })))
}

impl Page {
    fn unknown(why: &str) -> Self {
        Self(json!({ "not_known": [format!("what the HUD says of it: {why}")] }))
    }

    pub const fn value(&self) -> &Value {
        &self.0
    }

    pub fn toon(&self, out: &mut Toon, hints: &mut Vec<String>, ctx: &Ctx) {
        let page = &self.0;
        if page.get("state").is_some() {
            self.known(out);
        }
        gaps(out, hints, page, None, ctx);
    }

    fn known(&self, out: &mut Toon) {
        let page = &self.0;
        let mission = page["mission"] == true;
        out.open(0, if mission { "mission" } else { "task" });
        if word(page, "you") != "you" {
            out.text(1, "you", "in these words is the Slayer, not this session");
        }
        if mission {
            out.text(1, "phase", word(page, "phase"));
        }
        out.text(1, "state", word(page, "state"));
        out.text(1, "next", word(page, "next"));
        let (done, of) = (count(&page["done"]), count(&page["of"]));
        if of > 0 {
            out.plain(1, "done", format!("{done} of {of} tasks"));
        }
        let call = words(&page["call"]);
        if !call.is_empty() {
            out.list(1, "your_call", &call);
        }
        out.maybe(1, "settle_with", page["settle_with"].as_str());
        if page["notice"] == true {
            out.plain(1, "notice", "yes, it stands under metadata as inbox.<n>");
        }
        let waited = words(&page["waited_for_by"]);
        if !waited.is_empty() {
            out.list(1, "waited_for_by", &waited);
        }
        out.maybe(1, "no_answer_from", page["no_answer_from"].as_str());
        out.maybe(1, "agreed", page["agreed"].as_str());
        for key in ["lacks", "plan_does_not_say"] {
            let says = words(&page[key]);
            if !says.is_empty() {
                out.list(1, key, &says);
            }
        }
        if let Some(written) = page["sitrep"]["written"].as_u64() {
            let written = at(Timestamp::from_unix_millis(written));
            let since = count(&page["sitrep"]["done_since"]);
            let says = format!("written {written}, {since} tasks done since");
            out.text(1, "sitrep", says);
        }
        let decisions = many(&page["decisions"]);
        if !decisions.is_empty() {
            let row = |one: &Value| {
                let cell = |key| Cell::text(clip(word(one, key), ROW_CLIP, false).0);
                vec![cell("question"), cell("answer"), cell("why")]
            };
            let rows: Vec<Vec<Cell>> = decisions.iter().map(row).collect();
            out.table(1, "decided", &["question", "answer", "why"], &rows);
            let before = count(&page["decisions_before"]);
            if before > 0 {
                out.plain(1, "decided_before", before);
            }
        }
        let tasks = many(&page["tasks"]);
        if !tasks.is_empty() {
            let row = |task: &Value| {
                let notice = task["notice"] == true;
                vec![
                    Cell::text(word(task, "state")),
                    Cell::text(word(task, "id")),
                    Cell::text(word(task, "title")),
                    progress(task),
                    Cell::text(word(task, "who")),
                    Cell::text(clip(word(task, "next"), ROW_CLIP, false).0),
                    Cell::text(if notice { "yes" } else { "" }),
                ]
            };
            let rows: Vec<Vec<Cell>> = tasks.iter().map(row).collect();
            let fields = ["state", "id", "title", "done", "who", "next", "notice"];
            out.table(1, "tasks", &fields, &rows);
        } else if mission {
            out.plain(1, "tasks", "none yet");
        }
    }
}
