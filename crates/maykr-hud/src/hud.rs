//! The state of the browser: keys, clicks, the time and what the daemon
//! told go in; what is asked next comes out. It never waits, reads no
//! clock and draws nothing (`ui` does, from what stands here).
//!
//! What it asks for by itself is one thing at a time: what happened in the
//! open Project after the last change it knows. Only when something did is
//! the Project read anew. When the daemon does not answer, everything that
//! was read is forgotten: what is on the screen is known, or it is not
//! there.
//!
//! The sessions are another matter. A look at them costs every Arena its
//! time, so they are asked for when somebody looks at them, and never by the
//! clock. How old they are stands above them.

use maykr_api::{
    BeadRow, InboxView, OnboardOpenedView, OpeningView, SeatOpenedView, SessionRow, ShownView,
    SwitchedView, WhichSession,
};
use maykr_core::onboarding::is_onboarding;
use maykr_core::protocol::INBOX;
use maykr_core::steering::{Action, is_reserved_label};
use maykr_core::{
    BeadId, BeadKind, BeadState, Change, ChangeSeq, InboxKind, ProjectKey, RoleName, SeatAddress,
    SummonId, Timestamp,
};
use ratatui::crossterm::event::KeyCode;

use std::collections::BTreeMap;

use crate::ask::{Ask, Detail, Sessions, Snapshot, Told, Trouble, Write};
use crate::board::{self, Item};
use crate::chat::Chat;
use crate::newer::Again;
use crate::next::Next;
use crate::onboard::{Ending, Entry, NewProject, Onboards};
use crate::over::{Editor, Field, Kind, Opening, Opens, Pick, Stage, Steer, Step};
use crate::state::{self, State};
use crate::tree::{self, Shown};
use crate::ui::{Hit, Seen};
use crate::{words, work};

/// How often the browser asks what happened in the open Project, in
/// milliseconds.
pub const FOLLOW: u64 = 2_000;

/// How often it asks in the others, and in one that is not available.
pub const FOLLOW_OTHERS: u64 = 15_000;

/// How long it waits before it tries a daemon again that is not there.
pub const RETRY: u64 = 3_000;

/// When what is shown is no longer called fresh, though nothing failed:
/// so long nothing was heard.
pub const OLD: u64 = 10_000;

/// What fills the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Projects,
    Beads,
    Work,
    Inbox,
    Briefing,
    /// Of all Projects.
    Sessions,
}

/// What is known of the way to the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Link {
    /// Nothing was answered yet.
    Asking,
    Up {
        heard: Timestamp,
    },
    /// Nothing is known.
    Down {
        why: Trouble,
        tried: Timestamp,
    },
}

/// Where the Slayer is in a Project. It is kept while another one is open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub shown: Shown,
    /// The bead the keys act upon, in the tree and in the work.
    pub bead: Option<BeadId>,
}

/// One Project as the browser knows it.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    pub key: ProjectKey,
    pub inbox: Vec<InboxView>,
    /// Why the Project cannot be read, when the daemon says so.
    pub trouble: Option<Trouble>,
    pub place: Place,
    seen: Option<ChangeSeq>,
    /// Something happened, or nothing was read yet.
    behind: bool,
    heard: Option<Timestamp>,
}

impl Known {
    fn new(key: ProjectKey) -> Self {
        Self {
            key,
            inbox: Vec::new(),
            trouble: None,
            place: Place::default(),
            seen: None,
            behind: true,
            heard: None,
        }
    }

    /// Whether what is known of it was read and holds.
    pub(crate) const fn read(&self) -> bool {
        self.seen.is_some() && self.trouble.is_none()
    }

    fn forget(&mut self) {
        self.inbox.clear();
        self.trouble = None;
        self.seen = None;
        self.behind = true;
        self.heard = None;
    }
}

/// Which item of the Inbox is selected: by what it is, not by its number,
/// so that one that comes or goes does not move the keys to another.
type ItemKey = (ProjectKey, BeadId, String);

fn key_of(item: &InboxView) -> ItemKey {
    (item.project.clone(), item.bead.clone(), item.text.clone())
}

/// The browser.
#[derive(Debug)]
pub struct Hud {
    pub(crate) now: Timestamp,
    pub(crate) link: Link,
    pub(crate) view: View,
    pub(crate) projects: Vec<Known>,
    /// The Projects are not read, or to be read again.
    projects_behind: bool,
    /// The place of the choice among the Projects.
    pub(crate) project_at: usize,
    pub(crate) open: Option<ProjectKey>,
    /// The open Project, as it was read last. `None`: it is not known.
    pub(crate) shown: Option<Box<Snapshot>>,
    /// The bead asked for last, whether with its log, and what came.
    pub(crate) detail: Option<(BeadId, bool, Result<Box<Detail>, Trouble>)>,
    detail_behind: bool,
    /// The beads opened one from the other, over the view.
    pub(crate) pages: Vec<BeadId>,
    /// The place of the choice among the related beads of a page.
    pub(crate) related_at: usize,
    pub(crate) log: bool,
    item: Option<ItemKey>,
    /// The sessions as they were told last, or why they were not, and when
    /// they were asked for.
    pub(crate) sessions: Option<(Timestamp, Result<Box<Sessions>, Trouble>)>,
    /// They are to be asked for: somebody looks, or has done something.
    sessions_behind: bool,
    /// Since when the question for them is on its way.
    sessions_asked: Option<Timestamp>,
    /// Which one is selected: by what it is, as in the Inbox.
    session: Option<SummonId>,
    /// The one an app is being asked to show.
    going: Option<SummonId>,
    /// The filter is being typed.
    pub(crate) typing: bool,
    /// How far down the text of the view is.
    pub(crate) scroll: u16,
    /// How far down the text of the box is that lies over it.
    pub(crate) over_scroll: u16,
    pub(crate) editor: Option<Editor>,
    pub(crate) steer: Option<Steer>,
    pub(crate) opening: Option<Opening>,
    pub(crate) newproject: Option<NewProject>,
    pub(crate) ending: Option<Ending>,
    /// What came of the last key.
    pub(crate) message: Option<String>,
    /// The last thing that happened in the open Project.
    pub(crate) news: Option<Box<Change>>,
    /// A read is under way.
    reading: bool,
    /// What is to be sent next on the way of the writes.
    to_write: Option<Ask>,
    /// Sketch: the page said what a go lacks, and it lacks nothing: it is not asked for again.
    sure: bool,
    seen: Seen,
    over: bool,
    /// Sketch: it runs in a layer over a tab, which can be hidden.
    layer: bool,
    /// Sketch: when the program that runs was built.
    pub(crate) built: Option<Timestamp>,
    /// Sketch: the terminal has the keys. A hidden layer has not.
    looked_at: bool,
    /// Sketch: the mission a session is being opened for.
    opening_for: Option<(ProjectKey, BeadId)>,
    pub(crate) chat: Chat,
    /// Sketch: what was begun to write, mission by mission.
    drafts: BTreeMap<BeadId, String>,
    /// Sketch: the texts of the missions, for the list, and which of them are to be read.
    views: BTreeMap<BeadId, maykr_api::BeadView>,
    views_behind: Vec<BeadId>,
    /// Sketch: the skirmishes are shown one by one; and the choice stands on their one line.
    unfolded: bool,
    pub(crate) on_fold: bool,
    /// Sketch: the page shows the log of the mission.
    pub(crate) thread: bool,
    /// Sketch: the session that is being opened is to plan.
    planning: bool,
    /// Sketch: the Projects to begin with, the best first.
    wanted: Vec<String>,
    /// Sketch: the layer is to be hidden now.
    hide: bool,
    /// Another build is installed, and how it comes up.
    pub(crate) newer: Option<Again>,
}

impl Hud {
    /// The browser as it starts. `project` is the one to open; without it
    /// the only one is, or the Slayer chooses.
    pub fn new(project: Option<ProjectKey>, now: Timestamp) -> Self {
        Self {
            now,
            link: Link::Asking,
            view: View::Beads,
            projects: Vec::new(),
            projects_behind: true,
            project_at: 0,
            open: project,
            shown: None,
            detail: None,
            detail_behind: false,
            pages: Vec::new(),
            related_at: 0,
            log: false,
            item: None,
            sessions: None,
            sessions_behind: false,
            sessions_asked: None,
            session: None,
            going: None,
            typing: false,
            scroll: 0,
            over_scroll: 0,
            editor: None,
            steer: None,
            opening: None,
            newproject: None,
            ending: None,
            message: None,
            news: None,
            reading: false,
            to_write: None,
            seen: Seen::default(),
            over: false,
            layer: false,
            built: None,
            looked_at: false,
            opening_for: None,
            chat: Chat::default(),
            drafts: BTreeMap::new(),
            views: BTreeMap::new(),
            views_behind: Vec::new(),
            unfolded: false,
            on_fold: false,
            thread: false,
            planning: false,
            sure: false,
            wanted: Vec::new(),
            hide: false,
            newer: None,
        }
    }

    /// Sketch: it stands in a layer. It begins with the desk.
    pub fn in_layer(&mut self, built: Option<Timestamp>, wanted: Vec<String>) {
        self.wanted = wanted;
        self.built = built;
        self.layer = true;
        self.view = View::Beads;
        self.sessions_behind = true;
    }

    /// Sketch: the keys come here now, or go somewhere else.
    /// A terminal says so only when it changes: until then nobody looks.
    pub fn looks(&mut self, here: bool) {
        self.looked_at = here;
        self.sessions_behind |= here && !self.on_desk();
    }

    pub(crate) const fn opened_project(&self) -> Option<&ProjectKey> {
        self.open.as_ref()
    }

    pub(crate) const fn in_a_layer(&self) -> bool {
        self.layer
    }

    /// Sketch: a bead is shown as a thread of messages.
    pub(crate) fn is_chat(&self) -> bool {
        self.layer && !self.pages.is_empty() && !self.log
    }

    /// Sketch: the one screen of a layer: the missions, and the thread of the selected one.
    pub(crate) fn on_desk(&self) -> bool {
        self.layer && self.view == View::Beads
    }

    /// Sketch: the lines of the list. The selected one stays, whatever becomes of it: the keys
    /// move to no other by themselves.
    pub(crate) fn board(&self) -> Vec<Item> {
        let (Some(shown), Some(known)) = (&self.shown, self.known()) else {
            return Vec::new();
        };
        let place = &known.place;
        let how = (
            place.shown.filter.as_str(),
            place.shown.closed,
            self.unfolded,
        );
        let stays = place.bead.as_ref();
        let stays = stays.filter(|_| !self.on_fold && place.shown.filter.is_empty());
        board::items(&shown.beads, &shown.inbox, self.all_sessions(), how, stays)
    }

    /// Sketch: what is known of a bead's own texts: as the page has it, else as it was read
    /// for the list.
    pub(crate) fn text_of(&self, bead: &BeadId) -> Option<&maykr_api::BeadView> {
        // What was read for a page is among them too, and may be older than what came since.
        self.views.get(bead).or_else(|| {
            let detail = self.detail.as_ref().filter(|(of, ..)| of == bead);
            let detail = detail.and_then(|(_, _, told)| told.as_ref().ok())?;
            Some(&detail.bead)
        })
    }

    /// The same, unless it changed and was not read again yet.
    pub(crate) fn fresh_text_of(&self, bead: &BeadId) -> Option<&maykr_api::BeadView> {
        let text = self.text_of(bead)?;
        (!self.views_behind.contains(bead)).then_some(text)
    }

    /// Sketch: the beads whose texts the list and the pages speak of: the missions, and what has
    /// no go yet with everything below it. The missions come first.
    fn to_read(&self, beads: &[BeadRow], touched: Option<&[BeadId]>) -> Vec<BeadId> {
        let no_go = |row: &BeadRow| !row.steering.as_ref().is_some_and(|says| says.go_in_effect);
        let spoken_of = |row: &&BeadRow| {
            let top = board::root(beads, &row.id);
            let top = beads.iter().find(|row| row.id == *top);
            row.state != BeadState::Closed
                && !matches!(row.kind, BeadKind::Tracker | BeadKind::Decision)
                && (board::is_mission(beads, row) || no_go(row) || top.is_some_and(no_go))
        };
        let holds = |row: &BeadRow| {
            touched.is_some_and(|touched| !touched.contains(&row.id))
                && self.views.contains_key(&row.id)
                && !self.views_behind.contains(&row.id)
        };
        let mut rows: Vec<&BeadRow> = beads.iter().filter(spoken_of).collect();
        rows.retain(|row| !holds(row));
        rows.sort_by_key(|row| !board::is_mission(beads, row));
        rows.into_iter().map(|row| row.id.clone()).collect()
    }

    /// Sketch: the open questions about a bead that is closed. It is done, and they are not.
    pub(crate) fn asked_when_done(&self) -> Vec<BeadId> {
        let items = self.shown_inbox().iter().filter(|item| state::asks(item));
        let about = items.filter_map(|item| item.about.clone());
        let closed = |bead: &BeadId| {
            self.row(bead)
                .is_some_and(|row| row.state == BeadState::Closed)
        };
        about.filter(closed).collect()
    }

    /// Sketch: whether something was said on this bead itself that is not put away.
    pub(crate) fn has_note(&self, bead: &BeadId) -> bool {
        let mut notes = self.shown_inbox().iter().filter(|item| !state::asks(item));
        notes.any(|item| item.bead == *bead)
    }

    /// Sketch: the session of the seat that has the mission, when one runs.
    pub(crate) fn session_for(&self, bead: &BeadId) -> Option<&SessionRow> {
        let row = self.row(bead)?;
        let seat = row.owner.as_ref().or(row.assigned.as_ref())?;
        let mut sessions = self.all_sessions().iter();
        sessions.find(|session| session.seat == *seat && session.state == "running")
    }

    /// Sketch: where the open question of a mission is settled: with who asked, or with the
    /// coordinating role where that session is gone.
    pub(crate) fn settles(&self, bead: &BeadId) -> Option<&SessionRow> {
        let row = self.row(bead)?;
        let asked_by = match self.next(row) {
            Next::Answer(seat, _) => seat,
            _ => return self.session_for(bead),
        };
        let running = |fits: &dyn Fn(&SeatAddress) -> bool| {
            let mut sessions = self.all_sessions().iter();
            sessions.find(|session| session.state == "running" && fits(&session.seat))
        };
        // One the daemon started works by itself: nobody talks to it there.
        let asked = running(&|seat| Some(seat) == asked_by.as_ref() && seat.bead.is_none());
        let project = &self.open;
        asked.or_else(|| {
            running(&|seat| seat.role.as_str() == "uac" && Some(&seat.project) == project.as_ref())
        })
    }

    /// Sketch: goes to the agent of the mission, or has one opened for it.
    fn enter_session(&mut self) {
        let session = self.bead().and_then(|(_, bead)| {
            let session = self.settles(&bead)?;
            Some(session.summon.clone())
        });
        match session {
            Some(session) => self.go_to(session),
            None => self.open_session(),
        }
    }

    /// Sketch: opens the pm for the mission, to settle its objective and its tasks.
    fn plan(&mut self) {
        let Some((_, bead)) = self.bead() else {
            return;
        };
        let pm = self.session_for(&bead);
        if pm.is_some_and(|session| session.seat.role.as_str() == "pm") {
            return self.enter_session();
        }
        self.open_session();
        self.planning = true;
    }

    /// Sketch: the line for one order to an agent, or for an answer in his own words.
    fn begin_line(&mut self, answer: bool) {
        let Some((_, bead)) = self.bead() else {
            return;
        };
        if self.pages.is_empty() {
            self.page(bead);
        }
        self.tune();
        if answer {
            self.chat.to = None;
            if self.answers().is_none() {
                self.message = Some("Nothing is asked here.".to_owned());
                return;
            }
        } else {
            self.chat.to = self.writes_to();
        }
        self.chat.writing = true;
    }

    /// Sketch: the thread on the screen is that of this mission, with what was begun to write.
    fn tune(&mut self) {
        if !self.layer || self.chat.writing {
            return;
        }
        let bead = self.bead().map(|(_, bead)| bead);
        if self.chat.of == bead {
            return;
        }
        self.fresh_chat();
        if let Some(draft) = bead.as_ref().and_then(|bead| self.drafts.remove(bead)) {
            self.chat.draft = crate::onboard::Typed::of(&draft);
        }
        self.chat.of = bead;
    }

    /// Sketch: the next thing that waits for the Slayer, in whatever Project it is.
    fn next_waiting(&mut self) {
        let now = self.pages.first().cloned();
        self.view = View::Beads;
        let beads = self.beads();
        let waits = self.board().into_iter().filter_map(|item| match item {
            Item::Entry(entry) if entry.state == State::WaitsForYou => {
                Some(beads[entry.at].id.clone())
            }
            _ => None,
        });
        let waits: Vec<BeadId> = waits.chain(self.asked_when_done()).collect();
        let at = waits.iter().position(|bead| Some(bead) == now.as_ref());
        if let Some(next) = waits.get(at.map_or(0, |at| at + 1)).cloned() {
            return self.go_into(next);
        }
        let open = (self.projects.iter()).position(|known| Some(&known.key) == self.open.as_ref());
        let many = self.projects.len();
        let others = (1..many).map(|by| (open.unwrap_or(0) + by) % many);
        let mut others = others.filter_map(|at| self.projects.get(at));
        let there = others.find_map(|known| {
            let item = known.inbox.iter().find(|item| state::asks(item))?;
            let bead = item.about.as_ref().unwrap_or(&item.bead);
            Some((known.key.clone(), bead.clone()))
        });
        if let Some((project, bead)) = there {
            self.open(project);
            self.go_into(bead);
        } else if let Some(first) = waits.first().filter(|first| Some(*first) != now.as_ref()) {
            self.go_into(first.clone());
        } else {
            self.message = Some("Nothing else waits for you.".to_owned());
        }
    }

    fn go_into(&mut self, bead: BeadId) {
        self.pages.clear();
        self.on_fold = false;
        let top = board::root(self.beads(), &bead).clone();
        self.select(Some(top));
        self.page(bead);
    }

    /// Sketch: the Project beside the open one.
    fn beside(&mut self, by: isize) {
        let many = self.projects.len();
        let open = self
            .projects
            .iter()
            .position(|known| Some(&known.key) == self.open.as_ref());
        if many > 1 {
            let step = if by < 0 { many - 1 } else { 1 };
            let at = open.map_or(0, |at| (at + step) % many);
            self.open(self.projects[at].key.clone());
        }
    }

    /// Sketch: who can be written to on this bead. First who hears it when
    /// nobody was chosen: its owner, else the role that coordinates.
    fn seats(&self) -> Vec<SeatAddress> {
        let Some((project, bead)) = self.bead() else {
            return Vec::new();
        };
        let mut seats = Vec::new();
        let read = self.detail.as_ref().filter(|(of, ..)| *of == bead);
        let read = read.and_then(|(_, _, told)| told.as_ref().ok());
        seats.extend(read.and_then(|read| Some(read.bead.owner.as_ref()?.seat.clone())));
        // Whom it was handed to hears it, when somebody sits there.
        let handed = read.and_then(|read| read.bead.assigned.clone());
        seats.extend(handed.filter(|seat| {
            let mut sessions = self.all_sessions().iter();
            sessions.any(|row| row.seat == *seat && row.state == "running")
        }));
        seats.extend(format!("uac@{project}").parse::<SeatAddress>().ok());
        for comment in read.iter().flat_map(|read| &read.bead.comments) {
            if let maykr_core::Actor::Seat { seat, .. } = &comment.author {
                seats.push(seat.clone());
            }
            seats.extend(comment.to.clone());
        }
        let running = self.all_sessions().iter();
        let running = running.filter(|row| row.state == "running" && row.seat.project == project);
        seats.extend(running.map(|row| row.seat.clone()));
        let mut once: Vec<SeatAddress> = Vec::new();
        for seat in seats {
            if !once.contains(&seat) {
                once.push(seat);
            }
        }
        once
    }

    /// Sketch: the open question a text answers, unless somebody was chosen to write to.
    pub(crate) fn answers(&self) -> Option<&InboxView> {
        self.asked().filter(|_| self.chat.to.is_none())
    }

    /// Sketch: the open question on this page. The Inbox has it at once, before the page is read.
    pub(crate) fn asked(&self) -> Option<&InboxView> {
        let (_, bead) = self.bead()?;
        let mut items = self.shown_inbox().iter();
        items.find(|item| {
            item.kind == maykr_core::InboxKind::Decision
                && item.about.as_ref().unwrap_or(&item.bead) == &bead
        })
    }

    /// Sketch: the title of the mission a session is being opened for.
    pub(crate) fn opens_for(&self) -> Option<String> {
        let (_, bead) = self.opening_for.as_ref()?;
        Some(self.row(bead)?.title.clone())
    }

    /// Sketch: a number chooses an option of the open question, Enter sends it.
    fn send(&mut self, text: String, write: Write) {
        if self.to_write.is_some() {
            return;
        }
        if self.is_down() {
            self.message = Some("Not sent: the daemon cannot be reached.".to_owned());
        } else if let Some(project) = self.open.clone() {
            self.to_write = Some(Ask::Write { project, write });
            self.chat.sending = Some(text);
            self.chat.stick = true;
        }
    }

    pub(crate) fn writes_to(&self) -> Option<SeatAddress> {
        let chosen = self.chat.to.clone();
        chosen.or_else(|| self.seats().into_iter().next())
    }

    fn write_key(&mut self, key: KeyCode) {
        match key {
            _ if self.chat.sending.is_some() => {}
            KeyCode::Esc => self.chat.writing = false,
            KeyCode::Tab | KeyCode::BackTab => {
                let seats = self.seats();
                let now = self.writes_to();
                let question = self.asked().is_some();
                let last = if key == KeyCode::Tab {
                    seats.last()
                } else {
                    seats.first()
                };
                if question && self.chat.to.is_some() && last == now.as_ref() {
                    // Round again: the text is the answer.
                    self.chat.to = None;
                } else if question && self.chat.to.is_none() {
                    let first = if key == KeyCode::Tab {
                        seats.first()
                    } else {
                        seats.last()
                    };
                    self.chat.to = first.cloned();
                } else if !seats.is_empty() {
                    let at = seats.iter().position(|seat| Some(seat) == now.as_ref());
                    let by = if key == KeyCode::Tab {
                        1
                    } else {
                        seats.len() - 1
                    };
                    let at = at.map_or(0, |at| (at + by) % seats.len());
                    self.chat.to = seats.get(at).cloned();
                }
            }
            KeyCode::Enter => {
                let text = self.chat.draft.text().trim().to_owned();
                if let Some(question) = self.answers()
                    && !text.is_empty()
                {
                    let decision = question.bead.clone();
                    let write = Write::Answer {
                        decision,
                        option: None,
                        text: Some(text.clone()),
                    };
                    return self.send(text, write);
                }
                let there = self.bead().zip(self.writes_to());
                // Who hears it is not known before the bead was read.
                let read = self.bead().is_some_and(|(_, bead)| {
                    (self.detail.as_ref()).is_some_and(|(of, _, told)| *of == bead && told.is_ok())
                });
                if text.is_empty() || !read {
                    return;
                }
                if let Some(((_, bead), to)) = there {
                    let write = Write::Post {
                        to,
                        bead,
                        text: text.clone(),
                    };
                    self.send(text, write);
                }
            }
            KeyCode::Up => self.move_text(-1),
            KeyCode::Down => self.move_text(1),
            KeyCode::PageUp => self.move_text(-10),
            KeyCode::PageDown => self.move_text(10),
            _ => {
                self.chat.draft.key(key);
            }
        }
    }

    /// Sketch: whether the layer is to be hidden, told once.
    pub fn take_hide(&mut self) -> bool {
        std::mem::take(&mut self.hide)
    }

    /// The Slayer has quit.
    pub const fn over(&self) -> bool {
        self.over
    }

    /// Another build of the browser is installed. It is said, and nothing
    /// else happens.
    pub fn newer(&mut self, again: Again) {
        self.newer = Some(again);
    }

    pub fn tick(&mut self, now: Timestamp) {
        self.now = now;
    }

    /// What was drawn last: where a click goes, and how far a text reaches.
    /// What was drawn as selected is selected from now on: a line that
    /// comes above it does not move the keys to another bead.
    pub fn seen(&mut self, seen: Seen) {
        self.tune();
        let on_top = self.on_top();
        *on_top = (*on_top).min(seen.scroll_max);
        if self.is_chat() && !self.covered() && self.chat.stick && self.thread {
            self.scroll = seen.scroll_max;
        }
        self.seen = seen;
        if !self.pages.is_empty() {
            return;
        }
        match self.view {
            View::Inbox => self.item = self.item().map(key_of),
            // While no list is there it is known where he was.
            View::Sessions => {
                if let Some(row) = self.selected() {
                    self.session = Some(row.summon.clone());
                }
            }
            View::Beads | View::Work => {
                if let Some((_, bead)) = self.bead()
                    && let Some(place) = self.place()
                {
                    place.bead = Some(bead);
                }
            }
            View::Projects | View::Briefing => {}
        }
    }

    /// Whether a box lies over the view. It takes every key then.
    pub(crate) const fn covered(&self) -> bool {
        self.editor.is_some()
            || self.steer.is_some()
            || self.opening.is_some()
            || self.newproject.is_some()
            || self.ending.is_some()
    }

    /// How far down the text is that can be moved: the one of the box, and
    /// where none lies over the view, that of the view.
    const fn on_top(&mut self) -> &mut u16 {
        if self.covered() {
            &mut self.over_scroll
        } else {
            &mut self.scroll
        }
    }

    // What is asked.

    /// The next read, unless one is under way. Whoever takes it hands what
    /// came of it to `told`.
    pub fn read(&mut self) -> Option<Ask> {
        if self.reading {
            return None;
        }
        let ask = self.due()?;
        self.reading = true;
        if ask == Ask::Sessions {
            // What happens from now on may not be in the answer.
            self.sessions_behind = false;
            self.sessions_asked = Some(self.now);
        }
        Some(ask)
    }

    /// The next preview or write.
    pub fn write(&mut self) -> Option<Ask> {
        self.to_write.take()
    }

    fn since(&self, then: Option<Timestamp>) -> u64 {
        let now = self.now.unix_millis();
        then.map_or(u64::MAX, |then| now.saturating_sub(then.unix_millis()))
    }

    fn due(&self) -> Option<Ask> {
        if let Link::Down { tried, .. } = &self.link {
            return (self.since(Some(*tried)) >= RETRY).then_some(Ask::Projects);
        }
        if self.projects_behind {
            return Some(Ask::Projects);
        }
        if self.sessions_behind && self.view == View::Sessions {
            return Some(Ask::Sessions);
        }
        let heard = self.sessions.as_ref().map(|(at, _)| *at);
        // A hidden one asks seldom: each question costs the daemon a look at
        // every host.
        let every = if self.looked_at { 5_000 } else { 60_000 };
        let shows = self.layer && matches!(self.view, View::Sessions | View::Beads);
        if shows && self.since(heard) >= every {
            return Some(Ask::Sessions);
        }
        // One that is not available is not asked again at once.
        let wanted = |known: &Known| {
            known.behind && (known.trouble.is_none() || self.since(known.heard) >= FOLLOW_OTHERS)
        };
        let open = self.known();
        if let Some(known) = open {
            if wanted(known) {
                let read = self.shown.as_ref().map(|shown| shown.seen);
                return Some(Ask::Project(known.key.clone(), read));
            }
            // Sketch: each read of a bead takes the daemon a while: only for what is on the screen.
            let read = !self.layer || !self.pages.is_empty() || self.steer.is_some();
            let bead = self.shown.as_ref().filter(|_| read);
            if let Some(bead) = bead.and_then(|_| self.bead()) {
                let log = self.log && !self.pages.is_empty();
                let there = (self.detail.as_ref())
                    .is_some_and(|(id, with, _)| (id, *with) == (&bead.1, log));
                if !there || self.detail_behind {
                    let (project, bead) = bead;
                    return Some(Ask::Bead { project, bead, log });
                }
            }
        }
        if let Some((project, bead)) = self.open.clone().zip(self.views_behind.first().cloned()) {
            return Some(Ask::View { project, bead });
        }
        let follow = |known: &Known, every: u64| {
            let seen = known.seen.filter(|_| !known.behind)?;
            let project = known.key.clone();
            (self.since(known.heard) >= every).then_some(Ask::Since { project, seen })
        };
        if let Some(ask) = open.and_then(|known| follow(known, FOLLOW)) {
            return Some(ask);
        }
        let mut others =
            (self.projects.iter()).filter(|known| Some(&known.key) != self.open.as_ref());
        others.find_map(|known| {
            let waiting = wanted(known).then(|| Ask::Waiting(known.key.clone()));
            waiting.or_else(|| follow(known, FOLLOW_OTHERS))
        })
    }

    // What is told.

    pub fn told(&mut self, told: Told) {
        // What went the way of the writes ends no read.
        self.reading &= matches!(
            told,
            Told::Preview { .. }
                | Told::Written(_)
                | Told::Openings(..)
                | Told::Opened { .. }
                | Told::Switched(..)
                | Told::Looked { .. }
                | Told::Onboarded(_)
                | Told::OnboardingEnded(..)
        );
        let trouble = match &told {
            Told::Projects(Err(why))
            | Told::Project(_, Err(why))
            | Told::Waiting(_, Err(why))
            | Told::Since(_, Err(why))
            | Told::Bead(_, _, Err(why))
            | Told::View(_, Err(why))
            | Told::Preview {
                preview: Err(why), ..
            }
            | Told::Written(Err(why))
            | Told::Openings(_, Err(why))
            | Told::Opened {
                opened: Err(why), ..
            }
            | Told::Sessions(Err(why))
            | Told::Switched(_, Err(why))
            | Told::Looked {
                looked: Err(why), ..
            }
            | Told::Onboarded(Err(why))
            | Told::OnboardingEnded(_, Err(why)) => Some(why.clone()),
            _ => None,
        };
        match trouble.filter(Trouble::nothing_is_known) {
            Some(why) => self.lost(why),
            None => self.link = Link::Up { heard: self.now },
        }
        match told {
            Told::Projects(Ok(keys)) => self.found(keys),
            Told::Project(project, Ok(snapshot)) => {
                self.heard(&project, |known| {
                    known.seen = Some(snapshot.seen);
                    known.inbox.clone_from(&snapshot.inbox);
                    known.behind = false;
                    known.trouble = None;
                });
                if self.open.as_ref() == Some(&project) {
                    let mut snapshot = snapshot;
                    if self.layer {
                        // Sketch: the card of the Project is the Briefing, and a question
                        // stands in the thread of its mission.
                        let inbox = &snapshot.inbox;
                        let marked = |row: &BeadRow| inbox.iter().any(|item| item.bead == row.id);
                        snapshot.beads.retain(|row| match row.kind {
                            BeadKind::Tracker => marked(row),
                            BeadKind::Decision => row.parent.is_none(),
                            _ => true,
                        });
                    }
                    if self.layer {
                        // What was read of a Project that was left meanwhile may have changed.
                        let touched = snapshot.touched.as_deref();
                        let touched = touched.filter(|_| self.shown.is_some());
                        self.views_behind = self.to_read(&snapshot.beads, touched);
                        // One that changed and is not read again now is not known any more: it
                        // would pass for what it says once the list speaks of it.
                        let behind = &self.views_behind;
                        self.views.retain(|bead, _| {
                            let same = touched.is_some_and(|touched| !touched.contains(bead));
                            same || behind.contains(bead)
                        });
                    }
                    self.shown = Some(snapshot);
                    self.detail_behind = true;
                }
            }
            Told::Waiting(project, Ok((last, inbox))) => self.heard(&project, |known| {
                known.seen = Some(last);
                known.inbox = inbox;
                known.behind = false;
                known.trouble = None;
            }),
            Told::Since(project, Ok((last, news))) => {
                self.heard(&project, |known| known.behind |= known.seen != Some(last));
                if self.open.as_ref() == Some(&project) && news.is_some() {
                    self.news = news;
                }
            }
            Told::View(bead, told) => {
                self.views_behind.retain(|behind| *behind != bead);
                match told {
                    Ok(view) => self.views.insert(bead, *view),
                    Err(_) => self.views.remove(&bead),
                };
            }
            Told::Bead(project, bead, detail) => {
                if let Ok(detail) = &detail
                    && self.layer
                {
                    self.views_behind.retain(|behind| *behind != bead);
                    self.views.insert(bead.clone(), detail.bead.clone());
                }
                if self.open.as_ref() == Some(&project) && !self.is_down() {
                    let log = matches!(&detail, Ok(detail) if detail.log.is_some());
                    let log = log || (detail.is_err() && self.log && !self.pages.is_empty());
                    self.detail = Some((bead, log, detail));
                    self.detail_behind = false;
                }
            }
            // The Project cannot be read now, and nothing of it is known.
            Told::Project(project, Err(why))
            | Told::Waiting(project, Err(why))
            | Told::Since(project, Err(why)) => {
                if !why.nothing_is_known() {
                    self.heard(&project, |known| {
                        known.forget();
                        known.trouble = Some(why);
                    });
                    if self.open.as_ref() == Some(&project) {
                        self.shown = None;
                        self.detail = None;
                    }
                }
            }
            Told::Projects(Err(_)) => self.projects_behind = true,
            Told::Preview {
                project,
                action,
                bead,
                preview,
            } => {
                let of = |steer: &Steer| {
                    (&steer.project, steer.action, &steer.bead) == (&project, action, &bead)
                };
                if self.steer.as_ref().is_some_and(of) {
                    self.previewed(preview);
                }
            }
            Told::Written(done) => self.written(done),
            Told::Openings(project, openings) => self.can_be_opened(&project, openings),
            Told::Opened {
                project,
                role,
                opened,
            } => {
                self.sessions_behind = true;
                self.opened(&project, &role, opened);
            }
            Told::Sessions(sessions) => {
                let asked = self.sessions_asked.take().unwrap_or(self.now);
                self.sessions = (!self.is_down()).then_some((asked, sessions));
            }
            Told::Switched(session, switched) => {
                self.sessions_behind = true;
                self.switched(&session, switched);
            }
            Told::Looked {
                path,
                arena,
                key,
                looked,
            } => {
                if let Some(form) = &mut self.newproject {
                    form.looked(&(path, arena, key), looked);
                    self.cover();
                }
            }
            Told::Onboarded(opened) => {
                self.sessions_behind = true;
                self.onboarded(opened);
            }
            Told::OnboardingEnded(key, ended) => {
                self.sessions_behind = true;
                self.ended(&key, ended);
            }
        }
    }

    /// Something was heard of a Project just now.
    fn heard(&mut self, project: &ProjectKey, change: impl FnOnce(&mut Known)) {
        let now = self.now;
        if let Some(known) = self.projects.iter_mut().find(|known| known.key == *project) {
            change(known);
            known.heard = Some(now);
        }
    }

    pub(crate) const fn is_down(&self) -> bool {
        matches!(self.link, Link::Down { .. })
    }

    /// Nothing is known any more. Where the Slayer is and what they write
    /// stays, and so does what was said since it was lost.
    fn lost(&mut self, why: Trouble) {
        self.shown = None;
        self.detail = None;
        self.news = None;
        if !self.is_down() {
            self.message = None;
        }
        self.projects_behind = true;
        self.projects.iter_mut().for_each(Known::forget);
        self.sessions = None;
        self.sessions_behind = true;
        if let Some(steer) = &mut self.steer
            && matches!(steer.stage, Stage::Asking { .. } | Stage::Shown { .. })
        {
            steer.stage = Stage::Failed(why.clone());
        }
        self.link = Link::Down {
            why,
            tried: self.now,
        };
    }

    fn found(&mut self, keys: Vec<ProjectKey>) {
        self.projects_behind = false;
        let mut before = std::mem::take(&mut self.projects);
        let known = |key: ProjectKey| {
            let at = before.iter().position(|known| known.key == key);
            at.map_or_else(|| Known::new(key), |at| before.swap_remove(at))
        };
        self.projects = keys.into_iter().map(known).collect();
        // What is of all Projects needs none that is open: it stays.
        let of_all = matches!(self.view, View::Inbox | View::Sessions).then_some(self.view);
        match self.open.take() {
            Some(open) if self.projects.iter().any(|known| known.key == open) => {
                self.open = Some(open);
            }
            Some(gone) => {
                self.message = Some(format!("There is no Project {gone}."));
                self.leave();
                self.view = View::Projects;
            }
            None => match &self.projects[..] {
                [only] if self.view != View::Projects => self.open(only.key.clone()),
                [first, ..] if self.layer => {
                    let known = |key: &String| {
                        let mut all = self.projects.iter();
                        all.find(|known| known.key.as_str() == key)
                    };
                    let best = self.wanted.iter().find_map(known).unwrap_or(first);
                    self.open(best.key.clone());
                }
                _ => self.view = View::Projects,
            },
        }
        self.view = of_all.unwrap_or(self.view);
        self.project_at = self.project_at.min(self.projects.len().saturating_sub(1));
    }

    fn previewed(&mut self, told: Result<Box<maykr_api::PreviewView>, Trouble>) {
        let Some(steer) = &mut self.steer else {
            return;
        };
        let Stage::Asking { again } = steer.stage else {
            return;
        };
        let sure = std::mem::take(&mut self.sure) && !again;
        steer.stage = match told {
            Ok(preview) if sure && preview.changed > 0 => {
                self.to_write = Some(Ask::Write {
                    project: steer.project.clone(),
                    write: Write::Apply(preview.token),
                });
                Stage::Applying
            }
            Ok(preview) => Stage::Shown { preview, again },
            Err(why) => Stage::Failed(why),
        };
        self.cover();
    }

    fn written(&mut self, done: Result<(), Trouble>) {
        let stale = matches!(
            &done,
            Err(Trouble::Refused {
                code: maykr_api::ErrorCode::Stale,
                ..
            })
        );
        let mut touched = None;
        if let Some(sent) = self.chat.sending.take() {
            touched = self.open.clone();
            self.message = match done {
                Ok(()) => {
                    // Another mission may be on the screen by now.
                    if self.chat.draft.text().trim() == sent {
                        self.chat.draft = crate::onboard::Typed::of("");
                    }
                    if self.layer {
                        self.chat.writing = false;
                    }
                    self.drafts.retain(|_, draft| draft.trim() != sent);
                    self.detail_behind = true;
                    self.layer.then(|| format!("Sent: {sent}"))
                }
                Err(why) if why.may_be_done() => {
                    Some(format!("Whether it was sent is not known: {why}"))
                }
                Err(why) => Some(format!("Not sent: {why}")),
            };
        } else if let Some(steer) = &mut self.steer {
            touched = Some(steer.project.clone());
            match done {
                Ok(()) => self.message = self.steer.take().map(|steer| steer.done()),
                Err(_) if stale => {
                    steer.stage = Stage::Asking { again: true };
                    self.to_write = Some(Ask::Preview {
                        project: steer.project.clone(),
                        action: steer.action,
                        bead: steer.bead.clone(),
                    });
                }
                Err(why) => steer.stage = Stage::Failed(why),
            }
        } else if let Some(editor) = &mut self.editor {
            touched = Some(editor.project.clone());
            match done {
                Ok(()) => self.message = self.editor.take().map(|editor| editor.done()),
                Err(why) => editor.step = Step::Failed(why),
            }
        }
        // What it did is asked for at once.
        if let Some(project) = touched
            && let Some(known) = self.projects.iter_mut().find(|known| known.key == project)
        {
            known.heard = None;
        }
    }

    // Where the Slayer is.

    pub(crate) fn known(&self) -> Option<&Known> {
        let open = self.open.as_ref()?;
        self.projects.iter().find(|known| known.key == *open)
    }

    fn place(&mut self) -> Option<&mut Place> {
        let open = self.open.as_ref()?;
        let known = self.projects.iter_mut().find(|known| known.key == *open)?;
        Some(&mut known.place)
    }

    pub(crate) fn beads(&self) -> &[BeadRow] {
        self.shown.as_ref().map_or(&[], |shown| &shown.beads)
    }

    pub(crate) fn row(&self, bead: &BeadId) -> Option<&BeadRow> {
        self.beads().iter().find(|row| row.id == *bead)
    }

    /// The beads of the list on the screen, line by line.
    fn listed(&self) -> Vec<&BeadId> {
        let beads = self.beads();
        let Some(known) = self.known() else {
            return Vec::new();
        };
        let places: Vec<usize> = match self.view {
            View::Beads if self.layer => {
                let entry = |item| match item {
                    Item::Entry(entry) => Some(entry.at),
                    Item::Fold { .. } => None,
                };
                self.board().into_iter().filter_map(entry).collect()
            }
            View::Beads => {
                let lines = tree::lines(beads, &known.place.shown);
                lines.into_iter().map(|line| line.at).collect()
            }
            View::Work => work::lines(beads).into_iter().map(|(_, at)| at).collect(),
            View::Projects | View::Inbox | View::Briefing | View::Sessions => Vec::new(),
        };
        places.into_iter().map(|at| &beads[at].id).collect()
    }

    /// The bead the keys act upon, and its Project.
    pub fn bead(&self) -> Option<(ProjectKey, BeadId)> {
        let open = self.open.clone()?;
        if let Some(page) = self.pages.last() {
            return Some((open, page.clone()));
        }
        if self.layer && self.chat.writing && self.chat.of.is_some() {
            // What is being written goes to this one and to no other.
            return self.chat.of.clone().map(|bead| (open, bead));
        }
        if self.on_desk() && self.on_fold {
            return None;
        }
        let listed = self.listed();
        let at = self.known()?.place.bead.as_ref();
        let at = at.filter(|at| listed.contains(at));
        let bead = at.or_else(|| listed.first().copied())?;
        Some((open, bead.clone()))
    }

    /// Everything that waits for the Slayer, Project by Project.
    pub(crate) fn inbox(&self) -> Vec<&InboxView> {
        self.projects
            .iter()
            .flat_map(|known| &known.inbox)
            .collect()
    }

    /// The place of the selected item in the Inbox.
    pub(crate) fn item_at(&self) -> usize {
        let selected = |item: &&InboxView| Some(key_of(item)) == self.item;
        self.inbox().iter().position(selected).unwrap_or(0)
    }

    /// The item the keys act upon: the selected one, or what waits on the
    /// bead of the page.
    fn item(&self) -> Option<&InboxView> {
        self.item_for(true)
    }

    /// The same. Where a question and a notice are on one page it is the question, or else the
    /// notice.
    fn item_for(&self, question: bool) -> Option<&InboxView> {
        if self.layer && self.view != View::Inbox {
            let (project, bead) = self.bead()?;
            let items = self.inbox().into_iter().filter(|item| {
                item.project == project && (item.bead == bead || item.about.as_ref() == Some(&bead))
            });
            return items.min_by_key(|item| state::asks(item) != question);
        }
        match self.pages.last() {
            Some(page) => {
                let on_page = |item: &&&InboxView| {
                    item.bead == *page && Some(&item.project) == self.open.as_ref()
                };
                self.inbox().iter().find(on_page).copied()
            }
            None if self.view == View::Inbox => self.inbox().get(self.item_at()).copied(),
            None => None,
        }
    }

    /// The sessions that are listed, in the order of the daemon.
    /// What waits for the Slayer in the open Project.
    pub(crate) fn shown_inbox(&self) -> &[InboxView] {
        self.shown.as_ref().map_or(&[], |shown| &shown.inbox)
    }

    pub(crate) fn all_sessions(&self) -> &[SessionRow] {
        match &self.sessions {
            Some((_, Ok(sessions))) => &sessions.sessions,
            _ => &[],
        }
    }

    /// The place of the selected session in the list: the first until one
    /// is chosen. `None` when the chosen one is not listed any more: no
    /// other takes its place by itself, for Enter would go there.
    fn session_at(&self) -> Option<usize> {
        let sessions = self.all_sessions();
        match &self.session {
            Some(chosen) => sessions.iter().position(|row| row.summon == *chosen),
            None => (!sessions.is_empty()).then_some(0),
        }
    }

    /// The session the keys act upon.
    fn selected(&self) -> Option<&SessionRow> {
        self.all_sessions().get(self.session_at()?)
    }

    /// Whether what is said of the sessions is about to be said anew.
    pub(crate) const fn asks_for_sessions(&self) -> bool {
        self.sessions_behind || self.sessions_asked.is_some()
    }

    /// The beads a page leads to, and how each hangs together with it.
    pub(crate) fn related(&self) -> Vec<(&'static str, BeadId)> {
        let Some(page) = self.pages.last() else {
            return Vec::new();
        };
        if self.layer {
            let tasks = board::tasks(self.beads(), page);
            return tasks.map(|row| ("below", row.id.clone())).collect();
        }
        let mut related = Vec::new();
        if let Some(row) = self.row(page) {
            related.extend(row.parent.iter().map(|above| ("above", above.clone())));
            let waits = row.dependencies.iter();
            related.extend(waits.map(|on| ("waits for", on.clone())));
        }
        let rows = self.beads().iter();
        let waiting = rows.filter(|row| row.dependencies.contains(page));
        related.extend(waiting.map(|row| ("waited for by", row.id.clone())));
        let rows = self.beads().iter();
        let below = rows.filter(|row| row.parent.as_ref() == Some(page));
        related.extend(below.map(|row| ("below", row.id.clone())));
        related
    }

    fn title(&self, bead: &BeadId) -> String {
        self.row(bead)
            .map_or_else(String::new, |row| row.title.clone())
    }

    /// Opens a Project. What was read of the one before is forgotten, where
    /// the Slayer was in it is not.
    fn open(&mut self, project: ProjectKey) {
        self.leave();
        self.open = Some(project);
        self.view = View::Beads;
        let open = self.open.clone();
        let mut known = self.projects.iter_mut();
        if let Some(known) = known.find(|known| Some(&known.key) == open.as_ref()) {
            known.behind = true;
            known.trouble = None;
        }
    }

    fn leave(&mut self) {
        self.open = None;
        self.shown = None;
        self.detail = None;
        self.news = None;
        self.turn();
    }

    /// Another text comes onto the screen.
    fn turn(&mut self) {
        self.pages.clear();
        self.thread = false;
        self.fresh_chat();
        self.related_at = 0;
        self.scroll = 0;
    }

    /// What is on its way stays known: its answer is still to come.
    fn fresh_chat(&mut self) {
        let sending = self.chat.sending.take();
        if let Some(of) = self.chat.of.take()
            && !self.chat.draft.text().trim().is_empty()
        {
            self.drafts.insert(of, self.chat.draft.text().to_owned());
        }
        self.chat = Chat {
            sending,
            ..Chat::default()
        };
    }

    fn page(&mut self, bead: BeadId) {
        // Sketch: a question is answered in the thread it is about.
        let mut bead = bead;
        if self.layer {
            let items = self.inbox();
            let mut items = items.iter().filter(|item| item.bead == bead);
            if let Some(about) = items.find_map(|item| item.about.clone()) {
                bead = about;
            }
        }
        self.pages.push(bead);
        self.thread = false;
        self.fresh_chat();
        self.related_at = 0;
        self.scroll = 0;
    }

    // Keys.

    pub fn key(&mut self, key: KeyCode) {
        self.looked_at = true;
        self.tune();
        if self.editor.is_some() {
            return self.editor_key(key);
        }
        if self.steer.is_some() {
            return self.steer_key(key);
        }
        if self.opening.is_some() {
            return self.opening_key(key);
        }
        if self.newproject.is_some() {
            return self.newproject_key(key);
        }
        if self.ending.is_some() {
            return self.ending_key(key);
        }
        if self.is_chat() && self.chat.writing {
            self.message = None;
            return self.write_key(key);
        }
        if self.typing {
            return self.filter_key(key);
        }
        self.message = None;
        let view = match key {
            KeyCode::Char('q') if self.layer => {
                self.hide = true;
                return;
            }
            KeyCode::Esc if self.layer && self.pages.is_empty() => {
                if self.view != View::Beads {
                    self.view = View::Beads;
                    return;
                }
                let filter = self.place().map(|place| &mut place.shown.filter);
                match filter.filter(|filter| !filter.is_empty()) {
                    Some(filter) => filter.clear(),
                    None => self.hide = true,
                }
                return;
            }
            KeyCode::Char('i') if self.layer => return self.next_waiting(),
            KeyCode::Left if self.on_desk() && self.pages.is_empty() => return self.beside(-1),
            KeyCode::Right if self.on_desk() && self.pages.is_empty() => return self.beside(1),
            KeyCode::Char('q') => {
                self.over = true;
                return;
            }
            KeyCode::Char('r') => return self.read_anew(),
            KeyCode::Char('p') if self.on_desk() => return self.plan(),
            KeyCode::Char('w') if self.layer => return,
            KeyCode::Char('p') => View::Projects,
            KeyCode::Char('b') => View::Beads,
            KeyCode::Char('m') if self.layer => View::Beads,
            KeyCode::Char('w') => View::Work,
            KeyCode::Char('i') => View::Inbox,
            KeyCode::Char('v') => View::Briefing,
            KeyCode::Char('S') => View::Sessions,
            _ if self.is_down() => return,
            _ => return self.view_key(key),
        };
        // A choice that was gone when he left is none he comes back to.
        if self.view != view && !self.all_sessions().is_empty() && self.selected().is_none() {
            self.session = None;
        }
        self.view = view;
        self.turn();
        if view == View::Projects {
            let open = |known: &Known| Some(&known.key) == self.open.as_ref();
            self.project_at = self.projects.iter().position(open).unwrap_or(0);
            self.projects_behind = true;
        }
        self.sessions_behind |= view == View::Sessions;
    }

    /// Everything is asked for again, whenever it was read.
    fn read_anew(&mut self) {
        if let Link::Down { tried, .. } = &mut self.link {
            *tried = Timestamp::from_unix_millis(0);
        }
        self.projects_behind = true;
        self.sessions_behind = true;
        for known in &mut self.projects {
            known.behind = true;
            known.trouble = None;
        }
    }

    fn view_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up | KeyCode::Char('k') => self.step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.step(1),
            KeyCode::Home => self.step(isize::MIN),
            KeyCode::End => self.step(isize::MAX),
            KeyCode::PageUp => self.move_text(-10),
            KeyCode::PageDown => self.move_text(10),
            KeyCode::Enter => self.enter(),
            KeyCode::Esc | KeyCode::Backspace if self.thread || (self.layer && self.log) => {
                self.thread = false;
                self.log = false;
                self.scroll = 0;
            }
            KeyCode::Esc | KeyCode::Backspace => {
                let left = self.pages.pop();
                self.fresh_chat();
                let related = self.related();
                let at = related
                    .iter()
                    .position(|(_, bead)| Some(bead) == left.as_ref());
                self.related_at = at.filter(|_| self.layer).unwrap_or(0);
                self.scroll = 0;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let step = if key == KeyCode::Tab { 1 } else { -1 };
                self.related_at = stepped(self.related_at, step, self.related().len());
            }
            KeyCode::Char('l' | 'L') if self.layer => {
                if self.pages.is_empty()
                    && let Some((_, bead)) = self.bead()
                {
                    self.page(bead);
                }
                if key == KeyCode::Char('l') {
                    self.log = false;
                    self.thread = !self.thread;
                } else {
                    self.log = !self.log;
                }
                self.chat.stick = true;
                self.scroll = 0;
            }
            KeyCode::Char('l') if !self.pages.is_empty() => self.log = !self.log,
            KeyCode::Char('g') => self.steer(Action::Go),
            KeyCode::Char('h') => self.steer(Action::Hold),
            KeyCode::Char('G') => self.steer(Action::ClearGo),
            KeyCode::Char('H') => self.steer(Action::ClearHold),
            // Sketch: write to the seat of this session, on the bead it is at.
            KeyCode::Char('c') if self.layer && self.view == View::Sessions => {
                let row = self.selected();
                if let Some((seat, bead)) = row.map(|row| (row.seat.clone(), row.bead.clone())) {
                    if self.open.as_ref() == Some(&seat.project) {
                        self.view = View::Beads;
                    } else {
                        self.open(seat.project.clone());
                    }
                    self.page(bead);
                    self.tune();
                    self.chat.to = Some(seat);
                    self.chat.writing = true;
                }
            }
            KeyCode::Char('c') if self.on_desk() => self.begin_line(false),
            // A question is settled in the session of who asked.
            KeyCode::Char('a') if self.on_desk() => self.enter_session(),
            KeyCode::Char('o') if self.on_desk() => self.enter_session(),
            KeyCode::Char('n' | '+' | '-') if self.on_desk() => {}
            KeyCode::Char('c') => self.edit(Kind::Comment),
            KeyCode::Char('+') => self.edit(Kind::LabelAdd),
            KeyCode::Char('-') => self.edit(Kind::LabelRemove),
            KeyCode::Char('a') => self.answer(),
            KeyCode::Char('d') => self.dismiss(),
            KeyCode::Char('o') => self.open_session(),
            KeyCode::Char('n') => {
                self.newproject = Some(NewProject::new());
                self.cover();
            }
            KeyCode::Char('x') if self.view == View::Sessions => self.end_onboarding(),
            _ if self.view == View::Beads && self.pages.is_empty() => self.tree_key(key),
            _ => {}
        }
    }

    fn tree_key(&mut self, key: KeyCode) {
        let bead = self.bead().map(|(_, bead)| bead);
        let Some(place) = self.place() else {
            return;
        };
        let shown = &mut place.shown;
        match (key, bead) {
            (KeyCode::Char('s'), _) => shown.closed = !shown.closed,
            (KeyCode::Char('x'), _) => shown.filter.clear(),
            (KeyCode::Char('/'), _) => self.typing = true,
            (KeyCode::Left, Some(bead)) => {
                shown.folded.insert(bead);
            }
            (KeyCode::Right, Some(bead)) => {
                shown.folded.remove(&bead);
            }
            (KeyCode::Char(' '), Some(bead)) => {
                shown.fold_or_unfold(bead);
            }
            _ => {}
        }
    }

    fn filter_key(&mut self, key: KeyCode) {
        let Some(place) = self.place() else {
            self.typing = false;
            return;
        };
        let filter = &mut place.shown.filter;
        match key {
            KeyCode::Char(c) => filter.push(c),
            KeyCode::Backspace => {
                filter.pop();
            }
            KeyCode::Esc => {
                filter.clear();
                self.typing = false;
            }
            KeyCode::Enter => self.typing = false,
            _ => {}
        }
    }

    /// A key that was pressed with the control key. It edits the line that
    /// is typed in the box "New Project", and does nothing anywhere else.
    pub fn chord(&mut self, key: KeyCode) {
        if self.is_chat() && self.chat.writing && !self.covered() {
            self.chat.draft.chord(key);
        }
        if let Some(form) = &mut self.newproject
            && form.stage == Onboards::Fill
            && let Some(typed) = form.typed_mut()
        {
            typed.chord(key);
            form.error = None;
        }
    }

    /// A text that was pasted. It is never a key.
    pub fn paste(&mut self, text: &str) {
        if self.is_chat() && self.chat.writing && !self.covered() {
            return self.chat.draft.add(&text.replace(['\n', '\r'], " "));
        }
        if let Some(form) = &mut self.newproject {
            if form.stage == Onboards::Fill
                && let Some(typed) = form.typed_mut()
            {
                typed.add(text);
                form.error = None;
            }
        } else if let Some(editor) = &mut self.editor {
            if editor.step == Step::Type {
                editor.add(text);
            }
        } else if self.typing
            && self.steer.is_none()
            && let Some(place) = self.place()
        {
            let plain = text.chars().filter(|c| !c.is_control());
            place.shown.filter.extend(plain);
        }
    }

    /// Moves the selection, or the text where there is none.
    fn step(&mut self, by: isize) {
        if self.is_chat() && !self.thread {
            let many = self.related().len();
            if many > 0 {
                self.related_at = stepped(self.related_at, by, many);
                return;
            }
        }
        if !self.pages.is_empty() || self.view == View::Briefing {
            return self.move_text(by);
        }
        if self.on_desk() {
            let board = self.board();
            let at = stepped(self.line(), by, board.len());
            match board.get(at) {
                Some(Item::Fold { .. }) => self.on_fold = true,
                Some(Item::Entry(entry)) => {
                    let bead = self.beads()[entry.at].id.clone();
                    self.on_fold = false;
                    self.select(Some(bead));
                }
                None => {}
            }
            return;
        }
        match self.view {
            View::Projects => {
                self.project_at = stepped(self.project_at, by, self.projects.len());
            }
            View::Inbox => {
                let at = stepped(self.item_at(), by, self.inbox().len());
                self.item = self.inbox().get(at).map(|item| key_of(item));
                self.scroll = 0;
            }
            View::Sessions => {
                let sessions = self.all_sessions();
                // From nowhere the first step down goes to the first.
                let at = match self.session_at() {
                    Some(at) => stepped(at, by, sessions.len()),
                    None => stepped(0, by.saturating_sub(1), sessions.len()),
                };
                self.session = sessions.get(at).map(|row| row.summon.clone());
            }
            View::Beads | View::Work => {
                let now = self.bead().map(|(_, bead)| bead);
                let listed = self.listed();
                let at = listed.iter().position(|bead| Some(*bead) == now.as_ref());
                let at = stepped(at.unwrap_or(0), by, listed.len());
                let next = listed.get(at).copied().cloned();
                self.select(next);
            }
            View::Briefing => {}
        }
    }

    fn select(&mut self, bead: Option<BeadId>) {
        if let Some(place) = self.place()
            && place.bead != bead
        {
            place.bead = bead;
            self.scroll = 0;
        }
    }

    fn move_text(&mut self, by: isize) {
        let max = usize::from(self.seen.scroll_max);
        let on_top = self.on_top();
        let to = stepped(usize::from(*on_top), by, max + 1);
        *on_top = u16::try_from(to).unwrap_or(u16::MAX);
        if self.is_chat() && !self.covered() {
            self.chat.stick = to == max;
        }
    }

    fn enter(&mut self) {
        if self.is_chat() {
            let task = self.related().into_iter().nth(self.related_at);
            match task.filter(|_| !self.thread) {
                Some((_, task)) => self.page(task),
                None => {
                    let session = self.bead().and_then(|(_, bead)| {
                        let session = self.settles(&bead)?;
                        Some(session.summon.clone())
                    });
                    match session {
                        Some(session) => self.go_to(session),
                        None => {
                            let none = "Nobody is on it: o opens an agent, p plans it.";
                            self.message = Some(none.to_owned());
                        }
                    }
                }
            }
            return;
        }
        if self.on_desk() && self.on_fold {
            self.unfolded = !self.unfolded;
            return;
        }
        if !self.pages.is_empty() {
            if let Some((_, bead)) = self.related().into_iter().nth(self.related_at) {
                self.page(bead);
            }
            return;
        }
        match self.view {
            View::Projects => {
                let chosen = self.projects.get(self.project_at);
                if let Some(project) = chosen.map(|known| known.key.clone()) {
                    self.open(project);
                }
            }
            View::Inbox => {
                let item = self
                    .item()
                    .map(|item| (item.project.clone(), item.bead.clone()));
                if let Some((project, bead)) = item {
                    if self.open.as_ref() != Some(&project) {
                        self.open(project);
                    }
                    self.page(bead);
                }
            }
            View::Beads | View::Work => {
                if let Some((_, bead)) = self.bead() {
                    self.select(Some(bead.clone()));
                    self.page(bead);
                }
            }
            View::Sessions => {
                if let Some(session) = self.selected().map(|row| row.summon.clone()) {
                    self.go_to(session);
                } else if !self.all_sessions().is_empty() {
                    let gone = "The session that was chosen is not listed any more: choose one \
                                with ↑↓.";
                    self.message = Some(gone.to_owned());
                }
            }
            View::Briefing => {}
        }
    }

    // Steering.

    fn steer(&mut self, action: Action) {
        // What is not on the screen is not steered.
        let Some((project, bead)) = self.bead().filter(|(_, bead)| self.row(bead).is_some()) else {
            return;
        };
        // Sketch: only from the page that shows the plan. From the list it is asked for.
        self.sure = self.is_chat()
            && action == Action::Go
            && self
                .row(&bead)
                .is_some_and(|row| self.next(row) == Next::Go && self.lacks(row).is_empty());
        self.to_write = Some(Ask::Preview {
            project: project.clone(),
            action,
            bead: bead.clone(),
        });
        let title = self.title(&bead);
        self.steer = Some(Steer {
            action,
            project,
            bead,
            title,
            stage: Stage::Asking { again: false },
        });
        self.cover();
    }

    /// A box comes over the view, or another text into the one that is
    /// there.
    fn cover(&mut self) {
        self.over_scroll = 0;
        self.seen = Seen::default();
    }

    fn steer_key(&mut self, key: KeyCode) {
        let Some(steer) = &mut self.steer else {
            return;
        };
        match (&steer.stage, key) {
            // It is on its way: whoever leaves now does not hear of it.
            (Stage::Applying, _) => {}
            (_, KeyCode::Esc) => {
                self.steer = None;
                self.to_write = None;
            }
            (Stage::Shown { preview, .. }, KeyCode::Char('y')) if self.seen.end => {
                self.to_write = Some(Ask::Write {
                    project: steer.project.clone(),
                    write: Write::Apply(preview.token.clone()),
                });
                steer.stage = Stage::Applying;
            }
            (Stage::Shown { .. }, KeyCode::Char('p')) if self.layer => {
                self.steer = None;
                self.plan();
            }
            (_, KeyCode::Up) => self.move_text(-1),
            (_, KeyCode::Down) => self.move_text(1),
            (_, KeyCode::PageUp) => self.move_text(-10),
            (_, KeyCode::PageDown) => self.move_text(10),
            _ => {}
        }
    }

    // The way to a session.

    /// Has an app of the Slayer's asked to show a session. While that is on
    /// its way the same one is not asked for again.
    fn go_to(&mut self, session: SummonId) {
        let who = words::who(session.seat());
        self.message = Some(format!("{who} · asking an app to show it…"));
        if self.going.as_ref() != Some(&session) {
            let ask = Ask::Switch(WhichSession::Summon(session.clone()));
            self.to_write = Some(ask);
            self.going = Some(session);
        }
    }

    /// What came of it, unless the Slayer wants to go to another one by now.
    fn switched(&mut self, to: &WhichSession, told: Result<Box<SwitchedView>, Trouble>) {
        let wanted = |to: &WhichSession| match (to, &self.going) {
            (WhichSession::Summon(to), Some(going)) => to == going,
            _ => false,
        };
        if !wanted(to) {
            return;
        }
        self.going = None;
        let says = match told {
            Ok(switched) => {
                self.hide |= self.layer && matches!(switched.shown, ShownView::Yes { .. });
                words::shown(&switched.shown)
            }
            Err(why) if why.may_be_done() => {
                "whether an app was asked to show it is not known".to_owned()
            }
            Err(why) => format!("not shown: {why}"),
        };
        self.message = Some(format!("{} · {says}", words::who(to.seat())));
    }

    // Opening a session.

    /// Asks what can be opened. Among the Projects and the sessions it is
    /// about the Project of the line the choice stands on, elsewhere about
    /// the open one. Nothing is opened before the yes.
    fn open_session(&mut self) {
        self.planning = false;
        let on_one = self.layer && self.view == View::Beads;
        self.opening_for = self.bead().filter(|_| on_one);
        let of_the_line = match self.view {
            View::Projects => {
                let chosen = self.projects.get(self.project_at);
                chosen.map(|known| known.key.clone())
            }
            View::Sessions => self.selected().map(|row| row.seat.project.clone()),
            _ => None,
        };
        let none = if self.view == View::Projects {
            "There is no Project to open a session in."
        } else {
            "No Project is open: choose one with `p`, then open a session of it."
        };
        let project = of_the_line.or_else(|| self.open.clone());
        match project {
            Some(project) => self.ask_what_can_be_opened(project),
            None => self.message = Some(none.to_owned()),
        }
    }

    fn ask_what_can_be_opened(&mut self, project: ProjectKey) {
        self.to_write = Some(Ask::Openings(project.clone()));
        let stage = Opens::Asking;
        self.opening = Some(Opening { project, stage });
        self.cover();
    }

    /// The box that waits for it takes it, and no other.
    fn can_be_opened(&mut self, project: &ProjectKey, told: Result<Vec<OpeningView>, Trouble>) {
        if let Some(opening) = &mut self.opening
            && opening.project == *project
            && opening.stage == Opens::Asking
        {
            opening.stage = match told {
                Ok(openings) => Pick::new(openings).map_or(Opens::Nothing, |mut pick| {
                    if self.planning {
                        pick.role("pm");
                    }
                    Opens::Pick(pick)
                }),
                Err(why) => Opens::Unknown(why),
            };
            self.cover();
        }
    }

    /// What came of an opening. The box goes when an app was asked to show
    /// the session: whoever comes back finds the view, and the line at its
    /// foot. Else it stays, for it says where the session is.
    fn opened(
        &mut self,
        project: &ProjectKey,
        role: &RoleName,
        told: Result<Box<SeatOpenedView>, Trouble>,
    ) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        let Opens::Sent(pick) = &opening.stage else {
            return;
        };
        if opening.project != *project || pick.opening().role != *role {
            return;
        }
        match told {
            Ok(opened) => {
                self.message = Some(words::opened(&opened));
                self.hide |= self.layer && matches!(opened.shown, ShownView::Yes { .. });
                if let Some((project, bead)) = self.opening_for.take() {
                    let row = self.shown.iter().flat_map(|shown| &shown.beads);
                    let row = row.into_iter().find(|row| row.id == bead);
                    let assign = row.is_some_and(|row| {
                        row.owner.is_none()
                            && row
                                .assigned
                                .as_ref()
                                .is_none_or(|seat| *seat == opened.seat)
                    });
                    let write = Write::TakeUp {
                        seat: opened.seat.clone(),
                        bead,
                        assign,
                        plan: self.planning,
                        alone: (opened.started.as_ref())
                            .is_some_and(|started| !started.interactive),
                    };
                    self.to_write = Some(Ask::Write { project, write });
                    self.chat.sending = Some("tells the agent which mission it is for".to_owned());
                }
                let Some(opening) = &mut self.opening else {
                    return;
                };
                if matches!(opened.shown, ShownView::Yes { .. }) {
                    self.opening = None;
                    return;
                }
                opening.stage = Opens::Open(opened);
            }
            Err(why) => {
                self.message = Some(if why.may_be_done() {
                    format!("Whether {role} of {project} was opened is not known.")
                } else {
                    format!("{role} of {project} is not open: {why}")
                });
                opening.stage = Opens::Failed(pick.clone(), why);
            }
        }
        self.cover();
    }

    fn opening_key(&mut self, key: KeyCode) {
        let down = self.is_down();
        let Some(opening) = &mut self.opening else {
            return;
        };
        match (&mut opening.stage, key) {
            // It is on its way: whoever leaves now does not hear of it.
            (Opens::Sent(_), _) => {}
            (_, KeyCode::Esc) => {
                self.opening = None;
                self.to_write = None;
            }
            (Opens::Pick(pick), KeyCode::Char('y')) if !down && self.seen.end => {
                self.to_write = Some(pick.ask(opening.project.clone()));
                opening.stage = Opens::Sent(pick.clone());
            }
            (Opens::Pick(pick), KeyCode::Left | KeyCode::Right) => {
                if pick.change(key == KeyCode::Right) {
                    self.cover();
                }
            }
            // Past the last line the way down goes on through the text, and
            // back the same way.
            (Opens::Pick(pick), KeyCode::Down | KeyCode::Char('j'))
                if pick.line + 1 < Field::ALL.len() =>
            {
                pick.line += 1;
            }
            (Opens::Pick(pick), KeyCode::Up | KeyCode::Char('k'))
                if self.over_scroll == 0 && pick.line > 0 =>
            {
                pick.line -= 1;
            }
            // Asked again: one that is open is not opened twice, so an
            // answer that was lost costs nothing.
            (Opens::Failed(pick, _), KeyCode::Char('o')) => {
                opening.stage = Opens::Pick(pick.clone());
                self.cover();
            }
            (Opens::Unknown(_) | Opens::Nothing, KeyCode::Char('o')) if !down => {
                let project = opening.project.clone();
                self.ask_what_can_be_opened(project);
            }
            (_, KeyCode::Up | KeyCode::Char('k')) => self.move_text(-1),
            (_, KeyCode::Down | KeyCode::Char('j')) => self.move_text(1),
            (_, KeyCode::PageUp) => self.move_text(-10),
            (_, KeyCode::PageDown) => self.move_text(10),
            _ => {}
        }
    }

    // A new Project.

    fn newproject_key(&mut self, key: KeyCode) {
        let down = self.is_down();
        let Some(form) = &mut self.newproject else {
            return;
        };
        match (&form.stage, key) {
            // It is on its way: whoever leaves now does not hear of it.
            (Onboards::Sent, _) => return,
            // A look writes nothing: whoever leaves it loses nothing.
            (Onboards::Looking(_) | Onboards::Open(_), KeyCode::Esc) => {
                self.newproject = None;
                self.to_write = None;
                return;
            }
            (Onboards::Looking(_), _) => return,
            (Onboards::Open(_), _) => {
                match key {
                    KeyCode::Up | KeyCode::Char('k') => self.move_text(-1),
                    KeyCode::Down | KeyCode::Char('j') => self.move_text(1),
                    KeyCode::PageUp => self.move_text(-10),
                    KeyCode::PageDown => self.move_text(10),
                    _ => {}
                }
                return;
            }
            (Onboards::Fill, _) => {}
        }
        let entry = form.entry();
        if let Some(before) = form.typing.clone() {
            match key {
                // Nothing was found yet: there is nothing to go back to.
                KeyCode::Esc if form.found.is_none() && entry == Entry::Path => {
                    self.newproject = None;
                    self.to_write = None;
                }
                KeyCode::Esc => form.take_back(),
                KeyCode::Up | KeyCode::Down | KeyCode::Enter => {
                    let text = form.typed(entry).map(|typed| typed.text());
                    let same = text.as_deref() == Some(before.as_str());
                    if entry == Entry::Base {
                        // A base that is no name is the one that stood there.
                        let none = text.is_none_or(|text| text.trim().is_empty());
                        if none {
                            form.take_back();
                        }
                        form.typing = None;
                    } else if key == KeyCode::Enter && !(same && form.found.is_some()) {
                        // The daemon looks at the path, or at the key.
                        match form.look() {
                            Ok(ask) => {
                                form.typing = None;
                                self.to_write = Some(ask);
                            }
                            Err(why) => form.error = Some(why),
                        }
                    } else if same {
                        form.typing = None;
                    } else if entry == Entry::Path {
                        form.typing = None;
                        form.stale();
                    } else {
                        // A key nobody looked at is not chosen.
                        form.take_back();
                    }
                    if key != KeyCode::Enter && form.typing.is_none() {
                        let lines = form.entries().len();
                        let by = if key == KeyCode::Up { -1 } else { 1 };
                        form.line = stepped(form.line, by, lines);
                    }
                    self.cover();
                }
                key => {
                    if let Some(typed) = form.typed_mut()
                        && typed.key(key)
                    {
                        form.error = None;
                    }
                }
            }
            return;
        }
        let lines = form.entries().len();
        match key {
            KeyCode::Esc => {
                self.newproject = None;
                self.to_write = None;
            }
            KeyCode::Char('y')
                if !down && self.seen.end && (form.usable().is_some() || form.open().is_some()) =>
            {
                if let Some(problem) = form.problem() {
                    form.error = Some(format!("Not opened: {problem}"));
                } else {
                    self.to_write = Some(Ask::Onboard(Box::new(form.ask())));
                    form.stage = Onboards::Sent;
                    form.error = None;
                }
            }
            KeyCode::Enter if entry.typed() => form.begin(),
            KeyCode::Left | KeyCode::Right => {
                if form.change(key == KeyCode::Right) {
                    form.error = None;
                    // Another Arena is another place: the daemon looks there.
                    if entry == Entry::Arena {
                        match form.look() {
                            Ok(ask) => self.to_write = Some(ask),
                            Err(why) => form.error = Some(why),
                        }
                    }
                    self.cover();
                }
            }
            // Past the last line the way down goes on through the text, and
            // back the same way.
            KeyCode::Down | KeyCode::Char('j') if form.line + 1 < lines => form.line += 1,
            KeyCode::Up | KeyCode::Char('k') if self.over_scroll == 0 && form.line > 0 => {
                form.line -= 1;
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_text(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_text(1),
            KeyCode::PageUp => self.move_text(-10),
            KeyCode::PageDown => self.move_text(10),
            _ => {}
        }
    }

    /// What came of the opening of an onboarding session. The box goes when
    /// an app was asked to show it; else it stays, for it says where the
    /// session is. After a no everything that was chosen is still there.
    fn onboarded(&mut self, told: Result<Box<OnboardOpenedView>, Trouble>) {
        let Some(form) = &mut self.newproject else {
            return;
        };
        if form.stage != Onboards::Sent {
            return;
        }
        match told {
            Ok(opened) => {
                self.message = Some(words::onboarded(&opened));
                if matches!(opened.shown, ShownView::Yes { .. }) {
                    self.newproject = None;
                    return;
                }
                form.stage = Onboards::Open(opened);
            }
            Err(why) => {
                form.stage = Onboards::Fill;
                form.error = Some(if why.may_be_done() {
                    format!(
                        "Whether it was opened is not known. Press `y` again: one that is open \
                         is not opened twice. ({why})"
                    )
                } else {
                    format!("Not opened: {why}")
                });
            }
        }
        self.cover();
    }

    /// Asks whether the onboarding session of the line shall end. Nothing
    /// ends before the yes.
    fn end_onboarding(&mut self) {
        let Some(row) = self.selected() else {
            return;
        };
        if is_onboarding(&row.seat) {
            let key = row.seat.project.clone();
            self.ending = Some(Ending { key, sent: false });
            self.cover();
        } else {
            let seat = &row.seat;
            self.message = Some(format!(
                "`x` ends an onboarding session only. A session in a seat ends with `maykr seat \
                 leave {seat}`, or when its program is quit."
            ));
        }
    }

    fn ending_key(&mut self, key: KeyCode) {
        let down = self.is_down();
        let Some(ending) = &mut self.ending else {
            return;
        };
        match key {
            // It is on its way: whoever leaves now does not hear of it.
            _ if ending.sent => {}
            KeyCode::Esc => self.ending = None,
            KeyCode::Char('y') if !down && self.seen.end => {
                self.to_write = Some(Ask::EndOnboarding(ending.key.clone()));
                ending.sent = true;
            }
            _ => {}
        }
    }

    /// What came of the end of an onboarding session: the foot says it.
    fn ended(&mut self, key: &ProjectKey, told: Result<(bool, bool), Trouble>) {
        if !matches!(&self.ending, Some(ending) if ending.key == *key && ending.sent) {
            return;
        }
        self.ending = None;
        self.message = Some(match told {
            Ok((true, false)) => format!("The onboarding session of {key} is ended."),
            Ok((true, true)) => format!(
                "The tab of the onboarding session of {key} is closed already: the daemon lets \
                 go of it within two minutes."
            ),
            Ok((false, _)) => format!("No onboarding session of {key} was open."),
            Err(why) if why.may_be_done() => format!(
                "Whether the onboarding session of {key} was ended is not known: `r` reads the \
                 list anew."
            ),
            Err(why) => format!("The onboarding session of {key} is not ended: {why}"),
        });
    }

    /// A click on a line of the choice goes to it, one more changes it.
    fn click_choice(&mut self, line: usize) {
        if let Some(opening) = &mut self.opening
            && let Opens::Pick(pick) = &mut opening.stage
        {
            if pick.line == line {
                self.key(KeyCode::Right);
            } else {
                pick.line = line;
            }
        }
    }

    // Writing.

    fn edit(&mut self, kind: Kind) {
        let Some((project, bead)) = self.bead() else {
            return;
        };
        let Some(row) = self.row(&bead) else {
            return;
        };
        let title = row.title.clone();
        // Steering and the Inbox have ways of their own.
        let own = |label: &&String| !is_reserved_label(label) && *label != INBOX;
        let labels: Vec<String> = row.labels.iter().filter(own).cloned().collect();
        if kind == Kind::LabelRemove && labels.is_empty() {
            self.message = Some(format!("{bead} has no label to take off."));
            return;
        }
        let choices = if kind == Kind::LabelRemove {
            labels
        } else {
            Vec::new()
        };
        self.begin(Editor::new(kind, project, bead, title).choosing(choices, None));
    }

    fn begin(&mut self, editor: Editor) {
        self.editor = Some(editor);
        self.cover();
    }

    fn answer(&mut self) {
        let Some(item) = self.item() else {
            return;
        };
        if item.kind != InboxKind::Decision {
            self.message = Some("This asks for no answer: `d` takes it off the list.".to_owned());
            return;
        }
        let (project, bead) = (item.project.clone(), item.bead.clone());
        let editor = Editor::new(Kind::Answer, project, bead, item.text.clone());
        let editor = editor.choosing(item.options.clone(), item.recommendation.as_deref());
        self.begin(editor);
    }

    fn dismiss(&mut self) {
        let Some(item) = self.item_for(false) else {
            return;
        };
        let (project, bead) = (item.project.clone(), item.bead.clone());
        let inbox = self.inbox().into_iter();
        let same: Vec<&InboxView> = inbox
            .filter(|other| (&other.project, &other.bead) == (&project, &bead))
            .collect();
        let decision = same.iter().any(|item| item.kind == InboxKind::Decision);
        let notes = same.iter().map(|item| item.text.clone()).collect();
        let kind = Kind::Dismiss { notes, decision };
        let title = self.title(&bead);
        self.begin(Editor::new(kind, project, bead, title));
    }

    fn editor_key(&mut self, key: KeyCode) {
        let down = self.is_down();
        let Some(editor) = &mut self.editor else {
            return;
        };
        match (&editor.step, key) {
            (Step::Sent, _) => {}
            (_, KeyCode::Esc) => self.editor = None,
            (Step::Choose, KeyCode::Up | KeyCode::Char('k')) => {
                editor.at = stepped(editor.at, -1, editor.lines());
            }
            (Step::Choose, KeyCode::Down | KeyCode::Char('j')) => {
                editor.at = stepped(editor.at, 1, editor.lines());
            }
            (Step::Choose, KeyCode::Home) => editor.at = 0,
            (Step::Choose, KeyCode::End) => editor.at = editor.lines().saturating_sub(1),
            (Step::Type, KeyCode::Char(c)) => editor.add(&c.to_string()),
            (Step::Type, KeyCode::Backspace) => {
                editor.text.pop();
                editor.error = None;
            }
            (Step::Choose | Step::Type, KeyCode::Enter) => {
                editor.go_on();
                self.cover();
            }
            (Step::Review | Step::Failed(_), KeyCode::Backspace) => editor.go_back(),
            (Step::Review, KeyCode::Char('y')) if down => {
                editor.error = Some("Not sent: the daemon cannot be reached.".to_owned());
            }
            (Step::Review, KeyCode::Char('y')) if self.seen.end => {
                editor.error = None;
                self.to_write = Some(Ask::Write {
                    project: editor.project.clone(),
                    write: editor.write(),
                });
                editor.step = Step::Sent;
            }
            (_, KeyCode::Up) => self.move_text(-1),
            (_, KeyCode::Down) => self.move_text(1),
            (_, KeyCode::PageUp) => self.move_text(-10),
            (_, KeyCode::PageDown) => self.move_text(10),
            _ => {}
        }
    }

    // The mouse.

    /// What was drawn last at a place, the topmost first.
    fn hit(&self, x: u16, y: u16) -> Option<Hit> {
        let at = ratatui::layout::Position::new(x, y);
        let hits = self.seen.hits.iter().rev();
        hits.clone()
            .find(|(area, _)| area.contains(at))
            .map(|(_, hit)| *hit)
    }

    /// A click selects a line; one on the selected line opens it. The keys
    /// named on the screen can be clicked.
    pub fn click(&mut self, x: u16, y: u16) {
        match self.hit(x, y) {
            Some(Hit::Key(key)) => self.key(key),
            Some(Hit::Line(line)) => {
                if let Some(editor) = &mut self.editor {
                    editor.at = line;
                    return;
                }
                if self.opening.is_some() {
                    return self.click_choice(line);
                }
                if let Some(form) = &mut self.newproject {
                    // A click goes to a line, one more changes it. A line
                    // that is typed in keeps the keys.
                    if form.stage == Onboards::Fill && form.typing.is_none() {
                        if form.line == line {
                            let key = if form.entry().typed() {
                                KeyCode::Enter
                            } else {
                                KeyCode::Right
                            };
                            self.key(key);
                        } else if line < form.entries().len() {
                            form.line = line;
                        }
                    }
                    return;
                }
                if self.ending.is_some() {
                    return;
                }
                if !self.pages.is_empty() {
                    let again = self.related_at == line;
                    self.related_at = line;
                    if again {
                        self.enter();
                    }
                    return;
                }
                let before = self.line();
                self.step(isize::MIN);
                self.step(isize::try_from(line).unwrap_or(isize::MAX));
                if before == line {
                    self.enter();
                }
            }
            Some(Hit::Text) | None => {}
        }
    }

    /// The place of the selected line in the list on the screen. Behind the
    /// last one when none is selected.
    pub(crate) fn line(&self) -> usize {
        match self.view {
            View::Projects => self.project_at,
            View::Inbox => self.item_at(),
            View::Sessions => self.session_at().unwrap_or(usize::MAX),
            View::Beads if self.layer => {
                let chosen = self.known().and_then(|known| known.place.bead.as_ref());
                let beads = self.beads();
                let on = |item: &Item| match item {
                    Item::Fold { .. } => self.on_fold,
                    Item::Entry(entry) => !self.on_fold && Some(&beads[entry.at].id) == chosen,
                };
                self.board().iter().position(on).unwrap_or(0)
            }
            View::Beads | View::Work => {
                let bead = self.known().and_then(|known| known.place.bead.as_ref());
                let listed = self.listed();
                let at = listed.iter().position(|listed| Some(*listed) == bead);
                at.unwrap_or(0)
            }
            View::Briefing => 0,
        }
    }

    /// The wheel moves the text it is over, or the selection.
    pub fn wheel(&mut self, x: u16, y: u16, down: bool) {
        let by = if down { 1 } else { -1 };
        match self.hit(x, y) {
            Some(Hit::Line(_)) if !self.covered() && self.pages.is_empty() => self.step(by),
            Some(_) => self.move_text(by * 3),
            None => {}
        }
    }
}

/// A place in a list of `len`, moved and kept inside.
fn stepped(at: usize, by: isize, len: usize) -> usize {
    at.saturating_add_signed(by).min(len.saturating_sub(1))
}
