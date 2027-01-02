use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{ArenaName, Ending, LaunchSpec, Mux, MuxError, Session, SessionState, Started};
use maykr_core::{Attached, Beside, Changed, Dialog, DialogKind, Following, InputBox, Switched};
use maykr_core::{ProgramStatus, Screen, Seen, Sent, SessionChange, SessionView, Told};
use maykr_core::{ProjectKey, SummonId};

use crate::Crash;
use crate::mux_contract::{MuxBench, Shown};

/// A mux in memory. It passes the contract in `mux_contract`.
///
/// A clone is a second handle to the same sessions: a test keeps one and
/// gives the other away, and what it holds outlives whoever was given it.
/// Through its handle a test makes happen what a mux only observes: a session
/// ends, its program reports a status or draws a screen, a human looks at
/// it, an Arena drops off the network.
///
/// A session starts as a program at rest that shows an empty input box and
/// that nobody looks at: the one state in which a text may be typed into
/// it without a second thought. A test that wants another says so.
#[derive(Debug, Clone, Default)]
pub struct FakeMux {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug, Default)]
struct Inner {
    sessions: BTreeMap<(ArenaName, SummonId), FakeSession>,
    /// The sessions a person closed in an app that keeps them for a while:
    /// they run, and no request finds them.
    hidden: BTreeMap<(ArenaName, SummonId), FakeSession>,
    /// What a person keeps where the sessions of a Project would be put.
    by_hand: BTreeMap<(ArenaName, ProjectKey), Vec<Beside>>,
    unreachable: BTreeSet<ArenaName>,
    /// Every start that started a session, in order.
    started: Vec<(ArenaName, SummonId)>,
    /// Every stop that stopped a running session, in order.
    stopped: Vec<(ArenaName, SummonId)>,
    /// Every stop that got to its Arena, in order.
    told_to_stop: Vec<(ArenaName, SummonId)>,
    /// Every session that was to be forgotten, in order.
    forgotten: Vec<(ArenaName, SummonId)>,
    /// The Arenas that go away between a look and a start.
    starts_nothing: BTreeSet<ArenaName>,
    /// Why every start there is refused, for the Arenas where it is.
    refuses: BTreeMap<ArenaName, String>,
    /// The Arenas where a start is done and the mux cannot say so.
    starts_unsaid: BTreeSet<ArenaName>,
    /// The Arenas that go away before a switch.
    switches_nothing: BTreeSet<ArenaName>,
    /// The Arenas that answer and stop nothing.
    stops_nothing: BTreeSet<ArenaName>,
    /// The Arenas that answer and forget nothing.
    forgets_nothing: BTreeSet<ArenaName>,
    /// The Arenas whose sessions are listed and cannot be looked at.
    screens_hidden: BTreeSet<ArenaName>,
    /// The Arenas that are there and list no session, and what they say.
    lists_refused: BTreeMap<ArenaName, String>,
    /// Every change, in order: what a following reads from.
    changes: Vec<(ArenaName, SessionChange)>,
    /// Every question that changes nothing, in order.
    looks: Vec<Look>,
    /// Every switch to a session, in order, with where it was asked from.
    switched: Vec<(ArenaName, SummonId, Option<String>)>,
    /// The apps that show what they are asked to, by the Arena whose mux
    /// they are connected to.
    apps: BTreeMap<ArenaName, Vec<String>>,
}

/// A question to a mux that changes nothing. To a real one each is a
/// program of its own: a test counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    List(ArenaName),
    Beside(ArenaName, ProjectKey),
    State(ArenaName, SummonId),
    View(ArenaName, SummonId),
    Screen(ArenaName, SummonId),
}

#[derive(Debug)]
struct FakeSession {
    spec: LaunchSpec,
    /// How it ended; nothing while it runs.
    ended: Option<Ending>,
    sent: Vec<String>,
    status: ProgramStatus,
    /// How long the status has held.
    age: Duration,
    /// Counts the reports of the program: the stamp of the last one.
    reports: u64,
    attached: Attached,
    shown: Shown,
    /// Counts what changed the screen: what a view saw is its number.
    drawn: u64,
    /// What happens right before the next text is typed.
    interference: Option<Interference>,
}

/// What a test lets happen between a look at a session and the next typing
/// into it: the gap no mux can close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interference {
    /// The screen changes: a human begins to type, a dialog comes up.
    Shows(Shown),
    /// The session ends.
    Ends,
    /// The text is typed, and the mux fails all the same: the call was cut
    /// off and nobody knows how far it got.
    Garbles,
}

impl FakeSession {
    fn running(&self) -> bool {
        self.ended.is_none()
    }

    /// Ends the session, unless it has ended: how it ended stays.
    fn end(&mut self, how: Ending) {
        self.ended.get_or_insert(how);
    }

    fn seen(&self) -> Seen {
        Seen::new(self.drawn.to_string())
    }

    /// The text is typed and entered: the program takes it, and its screen
    /// is no longer what it was.
    fn take(&mut self, text: &str) {
        self.sent.push(text.to_owned());
        self.drawn += 1;
    }

    /// Lets happen what a test put between a look and this typing. Gives
    /// whether the typing is to fail though the text arrives.
    fn interfered(&mut self) -> bool {
        match self.interference.take() {
            None => false,
            Some(Interference::Shows(shown)) => {
                self.shown = shown;
                self.drawn += 1;
                false
            }
            Some(Interference::Ends) => {
                self.end(Ending::Exited { code: Some(0) });
                false
            }
            Some(Interference::Garbles) => true,
        }
    }

    fn dialog(&self) -> Dialog {
        match (self.status, self.shown) {
            // A dialog is looked for while the program is blocked or says
            // nothing: one that works may write what a dialog says.
            (ProgramStatus::Blocked(_) | ProgramStatus::Unknown, Shown::Dialog(kind)) => {
                Dialog::Open(kind)
            }
            // Blocked, and the screen shows nothing that is known.
            (ProgramStatus::Blocked(_), _) => Dialog::Open(DialogKind::Unrecognized),
            _ => Dialog::None,
        }
    }

    fn input(&self) -> InputBox {
        match self.shown {
            Shown::EmptyInput | Shown::Suggestion => InputBox::Empty,
            Shown::Draft => InputBox::Draft,
            Shown::Dialog(_) | Shown::Output => InputBox::Unknown,
        }
    }

    fn text(&self) -> String {
        let shown = match self.shown {
            Shown::EmptyInput => "> ".to_owned(),
            Shown::Suggestion => "> (try: what is next?)".to_owned(),
            Shown::Draft => "> half a sentence".to_owned(),
            Shown::Dialog(kind) => format!("[{kind:?}] 1. Yes  2. No"),
            Shown::Output => "output".to_owned(),
        };
        let mut lines = self.sent.clone();
        lines.push(shown);
        lines.join("\n")
    }
}

impl Inner {
    fn reach(&self, arena: &ArenaName) -> Result<(), MuxError> {
        if self.unreachable.contains(arena) {
            return Err(MuxError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it off the network".to_owned(),
            });
        }
        Ok(())
    }

    fn changed(&mut self, arena: &ArenaName, id: &SummonId, what: Changed) {
        let change = SessionChange {
            id: id.clone(),
            what,
        };
        self.changes.push((arena.clone(), change));
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        if let Err(error) = self.reach(arena) {
            return SessionState::Unknown {
                reason: error.to_string(),
            };
        }
        match self.sessions.get(&key(arena, id)) {
            None => SessionState::Absent,
            Some(session) => session
                .ended
                .map_or(SessionState::Running, SessionState::Ended),
        }
    }

    /// The session, if it runs.
    fn running(&mut self, arena: &ArenaName, id: &SummonId) -> Option<&mut FakeSession> {
        let session = self.sessions.get_mut(&key(arena, id));
        session.filter(|session| session.running())
    }
}

fn key(arena: &ArenaName, id: &SummonId) -> (ArenaName, SummonId) {
    (arena.clone(), id.clone())
}

impl FakeMux {
    /// A mux without sessions, in which every Arena can be reached.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same mux, counting its side effects for `crash`: a session
    /// started, a text delivered, a session stopped.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// The session ends by itself, as when its process exits with code 0.
    /// The mux still knows it. Nothing happens when no session runs under
    /// the id.
    pub fn end(&self, arena: &ArenaName, id: &SummonId) {
        let mut inner = self.inner.borrow_mut();
        if let Some(session) = inner.running(arena, id) {
            session.end(Ending::Exited { code: Some(0) });
            inner.changed(arena, id, Changed::Ended);
        }
    }

    /// The Arena loses every trace of the session, running, hidden or
    /// ended, as after a reboot: it is certainly absent from then on. Nobody
    /// is told.
    pub fn vanish(&self, arena: &ArenaName, id: &SummonId) {
        let mut inner = self.inner.borrow_mut();
        inner.sessions.remove(&key(arena, id));
        inner.hidden.remove(&key(arena, id));
    }

    /// A person closes the terminal of the session in an app, and the app
    /// keeps it for a while so that the close can be undone. Its program
    /// runs on, and no request finds it: it is absent, a stop has nothing to
    /// stop, and a start makes a second one under the id. `vanish` is the
    /// end of that time. Nothing happens when no session runs under the id.
    pub fn close_in_app(&self, arena: &ArenaName, id: &SummonId) {
        let mut inner = self.inner.borrow_mut();
        if inner.running(arena, id).is_some()
            && let Some(session) = inner.sessions.remove(&key(arena, id))
        {
            inner.hidden.insert(key(arena, id), session);
        }
    }

    /// The person undoes the close: the session is there as it was. Nothing
    /// happens when none is hidden under the id.
    ///
    /// # Panics
    ///
    /// When another one was started under the id meanwhile: two run then,
    /// which is what nobody may let happen.
    pub fn undo_close(&self, arena: &ArenaName, id: &SummonId) {
        let mut inner = self.inner.borrow_mut();
        if let Some(session) = inner.hidden.remove(&key(arena, id)) {
            let second = inner.running(arena, id).is_some();
            assert!(!second, "two sessions run under {id} in {arena}");
            inner.sessions.insert(key(arena, id), session);
        }
    }

    /// A person opens a terminal of this name where the sessions of the
    /// Project would be put, in which this process runs.
    pub fn open_by_hand(
        &self,
        arena: &ArenaName,
        project: &ProjectKey,
        name: &str,
        pid: Option<u32>,
    ) {
        let mut inner = self.inner.borrow_mut();
        let place = (arena.clone(), project.clone());
        let there = inner.by_hand.entry(place).or_default();
        let name = format!("the terminal {name:?} in {project}");
        there.push(Beside { name, pid });
    }

    /// The person closes what they opened there.
    pub fn close_by_hand(&self, arena: &ArenaName, project: &ProjectKey) {
        let place = (arena.clone(), project.clone());
        self.inner.borrow_mut().by_hand.remove(&place);
    }

    /// The program of the session reports a status; with `Unknown` it takes
    /// its report back. Nothing happens when no session runs under the id.
    pub fn report(&self, arena: &ArenaName, id: &SummonId, status: ProgramStatus) {
        let mut inner = self.inner.borrow_mut();
        if let Some(session) = inner.running(arena, id) {
            session.status = status;
            session.age = Duration::ZERO;
            session.reports += 1;
            inner.changed(arena, id, Changed::Status);
        }
    }

    /// The program of the session reported its status so long ago.
    pub fn age(&self, arena: &ArenaName, id: &SummonId, age: Duration) {
        if let Some(session) = self.inner.borrow_mut().running(arena, id) {
            session.age = age;
        }
    }

    /// The program of the session draws a screen.
    pub fn show(&self, arena: &ArenaName, id: &SummonId, shown: Shown) {
        if let Some(session) = self.inner.borrow_mut().running(arena, id) {
            session.shown = shown;
            session.drawn += 1;
        }
    }

    /// Puts something between the next look at the session and the next
    /// typing into it. It happens once.
    pub fn interfere(&self, arena: &ArenaName, id: &SummonId, with: Interference) {
        if let Some(session) = self.inner.borrow_mut().running(arena, id) {
            session.interference = Some(with);
        }
    }

    /// A human begins to look at the session, stops, or the mux can no
    /// longer tell.
    pub fn attach(&self, arena: &ArenaName, id: &SummonId, attached: Attached) {
        let mut inner = self.inner.borrow_mut();
        if let Some(session) = inner.running(arena, id) {
            session.attached = attached;
            inner.changed(arena, id, Changed::Clients);
        }
    }

    /// Takes the Arena off the network. Its sessions stay as they are;
    /// nobody can ask about them or reach them.
    pub fn make_unreachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.insert(arena.clone());
    }

    /// From now on, or no longer, the Arena is reached and every stop
    /// there fails: the program goes on.
    pub fn stops_nothing(&self, arena: &ArenaName, broken: bool) {
        let mut inner = self.inner.borrow_mut();
        if broken {
            inner.stops_nothing.insert(arena.clone());
        } else {
            inner.stops_nothing.remove(arena);
        }
    }

    /// From now on, or no longer, the Arena is reached and every session
    /// there that is to be forgotten is kept, and the mux says why.
    pub fn forgets_nothing(&self, arena: &ArenaName, broken: bool) {
        let mut inner = self.inner.borrow_mut();
        if broken {
            inner.forgets_nothing.insert(arena.clone());
        } else {
            inner.forgets_nothing.remove(arena);
        }
    }

    /// From now on the Arena is reached and every start there is refused, as
    /// where the guard of the sessions is missing: the mux says why.
    pub fn refuses_to_start(&self, arena: &ArenaName, why: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.refuses.insert(arena.clone(), why.to_owned());
    }

    /// From now on, or no longer, the Arena is lost between the look at its
    /// sessions and a start: nothing is started there, for certain.
    pub fn starts_nothing(&self, arena: &ArenaName, lost: bool) {
        let mut inner = self.inner.borrow_mut();
        if lost {
            inner.starts_nothing.insert(arena.clone());
        } else {
            inner.starts_nothing.remove(arena);
        }
    }

    /// From now on, or no longer, a session is started in the Arena and the
    /// answer of the mux is lost: whether it runs is not known.
    pub fn starts_without_a_word(&self, arena: &ArenaName, lost: bool) {
        let mut inner = self.inner.borrow_mut();
        if lost {
            inner.starts_unsaid.insert(arena.clone());
        } else {
            inner.starts_unsaid.remove(arena);
        }
    }

    /// From now on, or no longer, the Arena is lost right before a switch:
    /// what was started or found there runs on, and nobody is brought to
    /// it.
    pub fn switches_nothing(&self, arena: &ArenaName, lost: bool) {
        let mut inner = self.inner.borrow_mut();
        if lost {
            inner.switches_nothing.insert(arena.clone());
        } else {
            inner.switches_nothing.remove(arena);
        }
    }

    /// From now on, or no longer, the Arena lists its sessions and answers
    /// no look at one of them.
    pub fn hides_screens(&self, arena: &ArenaName, hidden: bool) {
        let mut inner = self.inner.borrow_mut();
        if hidden {
            inner.screens_hidden.insert(arena.clone());
        } else {
            inner.screens_hidden.remove(arena);
        }
    }

    /// From now on the Arena is there and lists no session, for this reason,
    /// as when a terminal there is taken for one of the mux and is none.
    /// Every other question is answered. `None`: no longer.
    pub fn refuses_lists(&self, arena: &ArenaName, why: Option<&str>) {
        let mut inner = self.inner.borrow_mut();
        inner.lists_refused.remove(arena);
        if let Some(why) = why {
            inner.lists_refused.insert(arena.clone(), why.to_owned());
        }
    }

    /// From now on these apps, and no others, are connected to the mux of
    /// the Arena, and each shows the session it is asked to show. At the
    /// beginning there is none.
    pub fn shows(&self, arena: &ArenaName, apps: &[&str]) {
        let apps = apps.iter().map(|&app| app.to_owned()).collect();
        self.inner.borrow_mut().apps.insert(arena.clone(), apps);
    }

    /// Brings the Arena back.
    pub fn make_reachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.remove(arena);
    }

    /// What the session was started with, in full: how its program is run
    /// too, which `list` does not say. `None` when the mux has no session
    /// of this id.
    pub fn launched(&self, arena: &ArenaName, id: &SummonId) -> Option<LaunchSpec> {
        let inner = self.inner.borrow();
        let session = inner.sessions.get(&key(arena, id));
        session.map(|session| session.spec.clone())
    }

    /// The texts sent to the session since it was last started, in order.
    /// Empty when the mux has no session of this id.
    pub fn sent(&self, arena: &ArenaName, id: &SummonId) -> Vec<String> {
        let inner = self.inner.borrow();
        let session = inner.sessions.get(&key(arena, id));
        session.map_or_else(Vec::new, |session| session.sent.clone())
    }

    /// Every start that started a session, in order. A start that found the
    /// session running is not among them.
    pub fn started(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().started.clone()
    }

    /// Every stop that stopped a running session, in order. A session that
    /// ended by itself is not among them.
    pub fn stopped(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().stopped.clone()
    }

    /// Every stop that got to its Arena and was carried out there, in order:
    /// whether there was a running session to stop or not.
    pub fn told_to_stop(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().told_to_stop.clone()
    }

    /// Every session the mux was told to forget, in order: whether it had
    /// one to forget or not, and whether it could be asked or not.
    pub fn forgotten(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().forgotten.clone()
    }

    /// Every switch to a session the mux was asked for, in order, with the
    /// terminal it was asked from: whether the session was shown or not,
    /// and whether it could be asked for or not.
    pub fn switched(&self) -> Vec<(ArenaName, SummonId, Option<String>)> {
        self.inner.borrow().switched.clone()
    }

    /// Every question that changes nothing the mux was asked, in order,
    /// whether it could be answered or not.
    pub fn looks(&self) -> Vec<Look> {
        self.inner.borrow().looks.clone()
    }

    /// The sessions that run, in every Arena, reachable or not, hidden or
    /// not: what is true, not what can be known. An id under which two run is
    /// in it twice.
    pub fn running(&self) -> Vec<(ArenaName, SummonId)> {
        let inner = self.inner.borrow();
        let all = inner.sessions.iter().chain(&inner.hidden);
        let mut running: Vec<_> = all
            .filter(|(_, session)| session.running())
            .map(|(key, _)| key.clone())
            .collect();
        running.sort();
        running
    }
}

impl Mux for FakeMux {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            if let Some(why) = inner.refuses.get(arena) {
                return Err(MuxError::Failed {
                    arena: arena.clone(),
                    reason: why.clone(),
                });
            }
            if inner.starts_nothing.contains(arena) {
                return Err(MuxError::Unreachable {
                    arena: arena.clone(),
                    reason: "the test took it away before the start".to_owned(),
                });
            }
            if inner
                .sessions
                .get(&key(arena, id))
                .is_some_and(FakeSession::running)
            {
                return Ok(Started::AlreadyExists);
            }
            let session = FakeSession {
                spec: spec.clone(),
                ended: None,
                sent: Vec::new(),
                status: ProgramStatus::Idle,
                age: Duration::ZERO,
                reports: 0,
                attached: Attached::No,
                shown: Shown::EmptyInput,
                drawn: 0,
                interference: None,
            };
            inner.sessions.insert(key(arena, id), session);
            inner.started.push(key(arena, id));
            inner.changed(arena, id, Changed::Started);
            if inner.starts_unsaid.contains(arena) {
                return Err(MuxError::Failed {
                    arena: arena.clone(),
                    reason: "the test lost the answer".to_owned(),
                });
            }
        }
        self.crash.effect();
        Ok(Started::New)
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        let mut inner = self.inner.borrow_mut();
        inner.looks.push(Look::List(arena.clone()));
        inner.reach(arena)?;
        if let Some(why) = inner.lists_refused.get(arena) {
            return Err(MuxError::Failed {
                arena: arena.clone(),
                reason: why.clone(),
            });
        }
        let here = inner.sessions.iter().filter(|((at, _), _)| at == arena);
        Ok(here
            .map(|((_, id), session)| Session {
                id: id.clone(),
                spec: session.spec.who(),
                running: session.running(),
                ended: session.ended,
            })
            .collect())
    }

    fn beside(&self, arena: &ArenaName, project: &ProjectKey) -> Result<Vec<Beside>, MuxError> {
        let mut inner = self.inner.borrow_mut();
        inner
            .looks
            .push(Look::Beside(arena.clone(), project.clone()));
        inner.reach(arena)?;
        let place = (arena.clone(), project.clone());
        Ok(inner.by_hand.get(&place).cloned().unwrap_or_default())
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        let mut inner = self.inner.borrow_mut();
        inner.looks.push(Look::State(arena.clone(), id.clone()));
        inner.state(arena, id)
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            let garbled = inner
                .running(arena, id)
                .is_some_and(FakeSession::interfered);
            match inner.running(arena, id) {
                Some(session) => session.take(text),
                None => {
                    return Err(MuxError::NotRunning { id: id.clone() });
                }
            }
            if garbled {
                return Err(garbled_call(arena));
            }
        }
        self.crash.effect();
        Ok(())
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            if inner.stops_nothing.contains(arena) {
                return Err(MuxError::Failed {
                    arena: arena.clone(),
                    reason: "the test made every stop fail".to_owned(),
                });
            }
            inner.told_to_stop.push(key(arena, id));
            // One that ended by itself keeps its record: nothing is stopped.
            if inner.running(arena, id).is_none() {
                return Ok(());
            }
            inner.sessions.remove(&key(arena, id));
            inner.stopped.push(key(arena, id));
            inner.changed(arena, id, Changed::Ended);
        }
        self.crash.effect();
        Ok(())
    }

    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        let mut inner = self.inner.borrow_mut();
        inner.looks.push(Look::View(arena.clone(), id.clone()));
        let state = inner.state(arena, id);
        if inner.screens_hidden.contains(arena) {
            let reason = HIDDEN.to_owned();
            return SessionView::unknown(SessionState::Unknown { reason });
        }
        let session = inner.sessions.get(&key(arena, id));
        let Some(session) = session.filter(|_| state == SessionState::Running) else {
            return SessionView::unknown(state);
        };
        // The fake is the program and the terminal at once: it knows, and
        // what it knows holds since just now, unless a test says how long
        // the status has held.
        let now = Some(Duration::ZERO);
        SessionView {
            state,
            status: match session.status {
                ProgramStatus::Unknown => Told::by_nobody(ProgramStatus::Unknown),
                status => Told::by_tool(status, Some(session.age))
                    .stamped(Some(session.reports.to_string())),
            },
            attached: match session.attached {
                Attached::Unknown => Told::by_nobody(Attached::Unknown),
                attached => Told::by_tool(attached, now),
            },
            input: match session.input() {
                InputBox::Unknown => Told::by_nobody(InputBox::Unknown),
                input => Told::by_tool(input, now),
            },
            dialog: Told::by_tool(session.dialog(), now),
            seen: Some(session.seen()),
        }
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        let mut inner = self.inner.borrow_mut();
        inner.looks.push(Look::Screen(arena.clone(), id.clone()));
        inner.reach(arena)?;
        if inner.screens_hidden.contains(arena) {
            return Err(MuxError::Failed {
                arena: arena.clone(),
                reason: HIDDEN.to_owned(),
            });
        }
        match inner.sessions.get(&key(arena, id)) {
            // A program that ends leaves its terminal; a stop leaves none.
            Some(session) => Ok(Screen {
                text: session.text(),
                styled: false,
            }),
            None => Err(MuxError::NotRunning { id: id.clone() }),
        }
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            let garbled = inner
                .running(arena, id)
                .is_some_and(FakeSession::interfered);
            match inner.running(arena, id) {
                Some(session) if session.seen() == *seen => session.take(text),
                Some(_) => return Ok(Sent::Changed),
                None => return Err(MuxError::NotRunning { id: id.clone() }),
            }
            if garbled {
                return Err(garbled_call(arena));
            }
        }
        self.crash.effect();
        Ok(Sent::Typed)
    }

    /// No side effect: it changes nothing a daemon that died in the middle
    /// would have to find again. Who looks at the session stays what the
    /// test said with `attach`.
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        let mut inner = self.inner.borrow_mut();
        let from = from.map(str::to_owned);
        inner.switched.push((arena.clone(), id.clone(), from));
        inner.reach(arena)?;
        if inner.switches_nothing.contains(arena) {
            return Err(MuxError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it away before the switch".to_owned(),
            });
        }
        if !inner.sessions.contains_key(&key(arena, id)) {
            let why = format!("the arena {arena} has no session {id}");
            return Ok(Switched::No { why });
        }
        let apps = inner.apps.get(arena).cloned().unwrap_or_default();
        if apps.is_empty() {
            let why = format!("no app is connected to the mux of {arena}");
            return Ok(Switched::No { why });
        }
        Ok(Switched::Yes { apps })
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.forgotten.push(key(arena, id));
            inner.reach(arena)?;
            if inner.forgets_nothing.contains(arena) {
                return Err(MuxError::Failed {
                    arena: arena.clone(),
                    reason: "the test made it forget nothing".to_owned(),
                });
            }
            match inner.sessions.get(&key(arena, id)) {
                Some(session) if !session.running() => {}
                _ => return Ok(()),
            }
            inner.sessions.remove(&key(arena, id));
            inner.changed(arena, id, Changed::Forgotten);
        }
        self.crash.effect();
        Ok(())
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        let inner = self.inner.borrow();
        inner.reach(arena)?;
        Ok(Box::new(FakeFollowing {
            inner: Rc::clone(&self.inner),
            arena: arena.clone(),
            read: inner.changes.len(),
        }))
    }
}

/// What an Arena says that answers no look at a session.
const HIDDEN: &str = "the test hides the screens";

/// What a mux says of a call that was cut off.
fn garbled_call(arena: &ArenaName) -> MuxError {
    MuxError::Failed {
        arena: arena.clone(),
        reason: "the test cut the call off".to_owned(),
    }
}

/// Reads the changes of one Arena from where the following began. It never
/// waits: in a fake nothing happens while someone waits.
#[derive(Debug)]
struct FakeFollowing {
    inner: Rc<RefCell<Inner>>,
    arena: ArenaName,
    read: usize,
}

impl Following for FakeFollowing {
    fn next(&mut self, _wait: Duration) -> Result<Option<SessionChange>, MuxError> {
        let inner = self.inner.borrow();
        inner.reach(&self.arena)?;
        while let Some((arena, change)) = inner.changes.get(self.read) {
            self.read += 1;
            if *arena == self.arena {
                return Ok(Some(change.clone()));
            }
        }
        Ok(None)
    }
}

/// The fake on the bench of the Mux contract: three Arenas, one of them off
/// the network.
#[derive(Debug)]
pub struct FakeMuxBench {
    mux: FakeMux,
}

impl FakeMuxBench {
    pub fn new() -> Self {
        let bench = Self {
            mux: FakeMux::new(),
        };
        bench.mux.make_unreachable(&bench.unreachable_arena());
        bench
    }
}

impl Default for FakeMuxBench {
    fn default() -> Self {
        Self::new()
    }
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

impl MuxBench for FakeMuxBench {
    fn mux(&mut self) -> &mut dyn Mux {
        &mut self.mux
    }

    fn arena(&self) -> ArenaName {
        arena("ganymede")
    }

    fn other_arena(&self) -> ArenaName {
        arena("triton")
    }

    fn unreachable_arena(&self) -> ArenaName {
        arena("nereid")
    }

    fn end(&mut self, arena: &ArenaName, id: &SummonId) {
        self.mux.end(arena, id);
    }

    fn report(&mut self, arena: &ArenaName, id: &SummonId, status: ProgramStatus) {
        self.mux.report(arena, id, status);
    }

    fn show(&mut self, arena: &ArenaName, id: &SummonId, shown: Shown) {
        self.mux.show(arena, id, shown);
    }

    fn received(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> bool {
        self.mux.sent(arena, id).iter().any(|sent| sent == text)
    }

    fn open_by_hand(&mut self, arena: &ArenaName, project: &ProjectKey) {
        let pid = Some(std::process::id());
        self.mux.open_by_hand(arena, project, "by hand", pid);
    }

    /// The fake holds nothing but its sessions: nobody opens anything there.
    fn open_beside(&mut self, _arena: &ArenaName, _id: &SummonId) {}

    fn beside_is_open(&mut self) -> bool {
        true
    }
}
