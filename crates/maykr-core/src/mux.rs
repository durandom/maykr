//! The Mux facade: what maykr needs from whatever starts, observes and stops a
//! session in an Arena.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::harness::Choice;
use crate::{ArenaName, BeadId, ProjectKey, RoleName, SeatAddress, SummonId, env};

/// A terminal that is none of the mux's own (`Mux::beside`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beside {
    /// What it is called and where it is, so that a person finds it.
    pub name: String,
    /// The process it started, on the host of the Arena. `None`: the mux
    /// cannot tell.
    pub pid: Option<u32>,
}

/// What a session is started with: who it is, and how its program is run.
///
/// A mux keeps who a session is and lists it. How the program is run it
/// carries out once and keeps none of it: a token is not a thing to store
/// where a session can be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    /// The role the session plays.
    pub role: RoleName,
    /// The seat it fills.
    pub seat: SeatAddress,
    /// The bead it was woken for.
    pub bead: BeadId,
    /// What it fetches its brief with: its first call.
    pub brief: SummonId,
    /// How its program is run.
    pub run: Run,
}

/// How the program of a session is run. Everything here is handed to the
/// program at its start and is not read back from a mux.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// The program and its arguments, started as they are, without a
    /// shell. Empty means the program the mux runs when it is told none.
    pub command: Vec<String>,
    /// The directory the program starts in, in the Arena. `None` leaves it
    /// to the mux.
    pub dir: Option<PathBuf>,
    /// Variables for the program, beside the ones every session gets (see
    /// `LaunchSpec::environment`).
    pub env: BTreeMap<String, String>,
    /// The token the session calls the daemon with. A mux that is handed
    /// one gives it to the program through its environment and by no other
    /// way: not on a command line and not in a label. The launcher of the
    /// daemon hands a mux none, since a mux may keep the environment: it
    /// puts the token into a file and its path into `env`
    /// (`env::TOKEN_FILE`).
    pub token: Option<Secret>,
    /// Where the daemon listens, as the session's CLI reads it.
    pub daemon: Option<String>,
    /// `Some`: the Slayer opened the session and sits at its window, and
    /// this is what they chose for it. It is told so, and it asks them.
    /// `None`: the daemon starts it by itself, and its role file alone says
    /// how it runs.
    pub opened: Option<Choice>,
    /// The model the program is to run, as its harness names it. `None`
    /// leaves it to the harness. It is for whoever plans the command: the
    /// launcher of the daemon hands it to the harness, and hands a mux
    /// none.
    pub model: Option<String>,
    /// What the session is told first, where it is not what every session
    /// of a seat is told: an onboarding session holds no seat and fetches
    /// no brief. It is for whoever plans the command: the launcher of the
    /// daemon hands it to the harness, and hands a mux none.
    pub first: Option<String>,
}

/// A text that must not be shown: a session token. Its debug form hides
/// it, so it does not get into a log or a failed assertion by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text itself, for the one place that hands it on.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl LaunchSpec {
    /// The launch spec of a summon: seat and role are those of its id, and
    /// the id is the pointer to the brief. How the program is run is left
    /// open.
    pub fn for_summon(id: &SummonId, bead: &BeadId) -> Self {
        Self {
            role: id.seat().role.clone(),
            seat: id.seat().clone(),
            bead: bead.clone(),
            brief: id.clone(),
            run: Run::default(),
        }
    }

    /// Who the session is, without how its program is run: what a mux
    /// keeps and lists.
    pub fn who(&self) -> Self {
        Self {
            run: Run::default(),
            ..self.clone()
        }
    }

    /// The whole environment the program is handed beside what the Arena
    /// gives it anyway: the variables of `run`, then who the session is,
    /// where the daemon listens and the token. The names of maykr's own
    /// variables win over a variable of `run` with the same name.
    pub fn environment(&self) -> BTreeMap<String, String> {
        let mut all = self.run.env.clone();
        let mut set = |name: &str, value: String| all.insert(name.to_owned(), value);
        set(env::ROLE, self.role.to_string());
        set(env::SEAT, self.seat.to_string());
        set(env::BEAD, self.bead.to_string());
        set(env::BRIEF, self.brief.to_string());
        if let Some(daemon) = &self.run.daemon {
            set(env::DAEMON, daemon.clone());
        }
        if let Some(token) = &self.run.token {
            set(env::TOKEN, token.expose().to_owned());
        }
        all
    }
}

/// What `start` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// A session was started under the id.
    New,
    /// A session already runs under the id. Nothing was done.
    AlreadyExists,
}

/// A session the mux knows of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SummonId,
    /// Who it is, as it was started. How its program was run is not
    /// kept: `spec.run` is empty.
    pub spec: LaunchSpec,
    /// Whether it runs. A session that ended by itself is still listed.
    pub running: bool,
    /// How it ended, as `Mux::state` says it: nothing while it runs.
    pub ended: Option<Ending>,
}

/// How a session ended, as far as a mux sees it. Whether the session
/// reported before it ended is not the mux's to know.
///
/// A session that was stopped has no ending: the mux has it no more
/// (`SessionState::Absent`). That it was stopped, and why, is for whoever
/// stopped it to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Its program ended by itself. `code` is the exit code it left; a
    /// program that a signal ended leaves none.
    Exited { code: Option<i32> },
}

/// What a mux can say about one session. Unknown is an answer of its own:
/// a session nobody can ask about is neither running nor gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    Running,
    /// It ran under this id and ended by itself. What it left is there
    /// until the session is forgotten.
    Ended(Ending),
    /// The Arena was asked and has no session of this id: none was started
    /// there, or it was forgotten, or stopped, by `stop` or by someone who
    /// closed it in the Arena. This is certain.
    Absent,
    /// The Arena could not be asked. Unknown stops.
    Unknown {
        reason: String,
    },
}

/// Who says a thing about a session. Every statement of a view has one, so
/// whoever reads the view can tell a report from a reading and from a gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The mux's own tool says so, by itself: the program reported it, or
    /// the tool keeps the fact.
    Tool,
    /// A bridge in the adapter worked it out, where the tool says nothing
    /// yet: it read the screen.
    Bridge,
    /// Nobody can tell. What the statement says is then "unknown".
    Nobody,
}

/// One statement of a view: what is said, who says it and how old it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told<T> {
    pub what: T,
    pub source: Source,
    /// How long the statement has held when the view was taken, by the
    /// clock of whoever said it. `None`: the source does not say since
    /// when. A reading of the screen is as old as the view: zero.
    pub age: Option<Duration>,
    /// Which statement this is, by whoever made it: it stays the same while
    /// the statement stands, however often it is looked at, and another
    /// statement has another one. It is for comparing and says nothing
    /// else. `None`: the source does not tell its statements apart.
    pub stamp: Option<String>,
}

impl<T> Told<T> {
    /// What the tool says by itself.
    pub fn by_tool(what: T, age: Option<Duration>) -> Self {
        Self {
            what,
            source: Source::Tool,
            age,
            stamp: None,
        }
    }

    /// The same statement with the stamp of whoever made it.
    pub fn stamped(self, stamp: Option<String>) -> Self {
        Self { stamp, ..self }
    }

    /// What a bridge read at the moment of the view.
    pub fn by_bridge(what: T) -> Self {
        Self {
            what,
            source: Source::Bridge,
            age: Some(Duration::ZERO),
            stamp: None,
        }
    }

    /// What nobody can tell: `what` is the "unknown" of its kind.
    pub fn by_nobody(what: T) -> Self {
        Self {
            what,
            source: Source::Nobody,
            age: None,
            stamp: None,
        }
    }
}

/// What the program of a session says it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramStatus {
    /// It runs a turn.
    Working,
    /// At rest: it waits for its next instruction.
    Idle,
    /// It finished a piece of work and is at rest.
    Done,
    /// It cannot go on until someone does something.
    Blocked(BlockedOn),
    /// It failed and stopped.
    Error,
    /// It said nothing, or nothing this mux can read. Never a guess.
    Unknown,
}

/// What a blocked program waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedOn {
    /// Approval to do something.
    Permission,
    /// An answer someone must type.
    Question,
    /// A login, a token or another credential.
    Login,
    /// It did not say.
    Unsaid,
}

/// Whether a human looks at the session through a client of the mux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attached {
    Yes,
    /// The mux was asked and no human's client shows the session.
    No,
    Unknown,
}

/// What stands in the input box of the session's program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputBox {
    /// An input box was seen, and it is empty.
    Empty,
    /// Someone's text stands in it, entered or not yet.
    Draft,
    /// No input box was seen, or the screen could not be read. Never
    /// taken for empty.
    Unknown,
}

/// Whether a dialog covers the session's screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    /// The screen was read and shows none.
    None,
    Open(DialogKind),
    /// The screen could not be read.
    Unknown,
}

/// The dialogs a screen is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    /// Whether the folder is trusted.
    Trust,
    /// Hooks that changed wait for a review.
    HookReview,
    /// An update of the program waits.
    Update,
    Permission,
    Question,
    /// The program says it is blocked and the screen shows no dialog this
    /// mux knows.
    Unrecognized,
}

/// What a mux saw on a session's screen when it took a view. It says
/// nothing to anyone but the mux that made it: `Mux::send_if_unchanged`
/// takes it back and compares.
#[derive(Clone, PartialEq, Eq)]
pub struct Seen(String);

impl Seen {
    pub fn new(mark: impl Into<String>) -> Self {
        Self(mark.into())
    }

    /// What the mux put in.
    pub fn mark(&self) -> &str {
        &self.0
    }
}

/// A screen may show anything, a token for one: it is not shown.
impl fmt::Debug for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seen(..)")
    }
}

/// Everything a mux can say about one session at one moment: one view,
/// in the words of maykr, each statement with its source and its age.
///
/// It grows one statement at a time. A statement nobody can make is
/// "unknown", with `Source::Nobody`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionView {
    /// Whether it runs, has ended, is absent, or cannot be asked about.
    pub state: SessionState,
    pub status: Told<ProgramStatus>,
    pub attached: Told<Attached>,
    pub input: Told<InputBox>,
    pub dialog: Told<Dialog>,
    /// What the screen showed, for a typing that depends on it. `None`:
    /// the screen was not read.
    pub seen: Option<Seen>,
}

impl SessionView {
    /// The view of a session nothing is known about beyond `state`.
    pub fn unknown(state: SessionState) -> Self {
        Self {
            state,
            status: Told::by_nobody(ProgramStatus::Unknown),
            attached: Told::by_nobody(Attached::Unknown),
            input: Told::by_nobody(InputBox::Unknown),
            dialog: Told::by_nobody(Dialog::Unknown),
            seen: None,
        }
    }
}

/// What a session's terminal shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The visible lines, top to bottom.
    pub text: String,
    /// Whether `text` carries the terminal's own marks for styling (SGR
    /// escape sequences), so dim text can be told from plain text. A
    /// reader that needs the difference and finds `false` must not guess.
    /// Such a text may hold a step of the cursor where the terminal drew
    /// nothing: `plain` gives the blanks.
    pub styled: bool,
}

/// Where a reader of a terminal's text stands.
#[derive(Clone, Copy)]
enum Within {
    /// In what is shown.
    Text,
    /// After an escape character.
    Escape,
    /// After an escape character and what stands before its last one.
    Charset,
    /// In a control sequence (CSI): up to a letter. With the number that
    /// is all it holds so far, as long as a number is all it holds.
    Control(Option<usize>),
    /// In a command to the system (OSC), a title or a link: up to a bell
    /// or a terminator.
    Command,
    /// In any other string (DCS, SOS, PM, APC): up to a terminator.
    Payload,
}

/// The most blanks one step of the cursor stands for. No line of a terminal
/// is longer, and a number alone makes no screen big.
const WIDEST_STEP: usize = 1000;

impl Screen {
    /// The text with nothing left in it that steers a terminal: no escape
    /// sequence, and no control character but the newline. The program of
    /// a session writes on its screen what it likes, and whoever looks at
    /// it prints it on a terminal of their own. A sequence that does not
    /// end takes no more than its line.
    ///
    /// One sequence leaves something behind: a step forward of the cursor
    /// (CUF) leaves as many blanks. A terminal writes down that way what
    /// it was never told to draw in, the gap between two columns; without
    /// the blanks the words of a line would stand in a row.
    pub fn plain(&self) -> String {
        let mut plain = String::with_capacity(self.text.len());
        let mut within = Within::Text;
        for c in self.text.chars() {
            within = match (within, c) {
                (_, '\n') => {
                    plain.push(c);
                    Within::Text
                }
                (_, '\u{1b}') => Within::Escape,
                // Cancelled, or at its terminator, which an escape
                // character and a backslash are too.
                (_, '\u{18}' | '\u{1a}' | '\u{9c}') | (Within::Command, '\u{7}') => Within::Text,
                (_, '\u{9b}') | (Within::Escape, '[') => Within::Control(Some(0)),
                (_, '\u{9d}') | (Within::Escape, ']') => Within::Command,
                (_, '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}')
                | (Within::Escape, 'P' | 'X' | '^' | '_') => Within::Payload,
                (Within::Escape | Within::Charset, ' '..='/') => Within::Charset,
                (Within::Control(number), '0'..='9') => {
                    let digit = usize::from(c as u8 - b'0');
                    let longer = |number: usize| (number * 10 + digit).min(WIDEST_STEP);
                    Within::Control(number.map(longer))
                }
                (Within::Control(_), ' '..='?') => Within::Control(None),
                (Within::Command | Within::Payload, _) => within,
                // So many steps forward, and none is one.
                (Within::Control(Some(steps)), 'C') => {
                    plain.extend(std::iter::repeat_n(' ', steps.max(1)));
                    Within::Text
                }
                (Within::Escape | Within::Charset, '0'..='~') | (Within::Control(_), '@'..='~') => {
                    Within::Text
                }
                (_, c) if c.is_control() => within,
                (_, c) => {
                    plain.push(c);
                    Within::Text
                }
            };
        }
        plain
    }
}

/// What became of a typing that depended on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// The text was typed and entered.
    Typed,
    /// The screen no longer showed what was seen. Nothing was typed.
    Changed,
}

/// What came of bringing a session before the human.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    /// These apps said they show it now, by the names they are connected
    /// under. Never empty.
    Yes { apps: Vec<String> },
    /// None did, and why. Nothing about the session changed.
    No { why: String },
}

/// Something about a session changed. It is a hint to look again, with
/// `Mux::view`; it is not the new state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionChange {
    pub id: SummonId,
    pub what: Changed,
}

/// What kind of change a mux saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    /// A session was started under the id.
    Started,
    /// Its program reported another status, or took its report back.
    Status,
    /// A client that may be a human's came or went.
    Clients,
    /// Its program is over, or it was stopped.
    Ended,
    /// The mux no longer has it. A mux may tell this after a stop too.
    Forgotten,
}

/// The changes in one Arena, as they come. Dropping it ends the following.
pub trait Following {
    /// The next change, or `None` when none came within `wait`. An error
    /// means the stream is over: the Arena went away. Follow again later;
    /// what happened in between is found with `list` and `view`.
    fn next(&mut self, wait: Duration) -> Result<Option<SessionChange>, MuxError>;
}

/// Why the mux did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MuxError {
    /// The Arena could not be reached. Nothing is known about its sessions
    /// and nothing was done there.
    #[error("the arena {arena} cannot be reached: {reason}")]
    Unreachable { arena: ArenaName, reason: String },

    /// The Arena that was asked has no running session of this id to send
    /// to, and no terminal of it to read.
    #[error("no session runs under {id}")]
    NotRunning { id: SummonId },

    /// The Arena was reached and the mux could not do what it was asked, or
    /// could not read the answer. Whether anything was done there is not
    /// known. Asking again is safe: `start` and `stop` are safe to repeat.
    #[error("the mux failed in the arena {arena}: {reason}")]
    Failed { arena: ArenaName, reason: String },
}

/// The Mux facade: sessions in Arenas, as maykr sees them.
///
/// A session is known by the id of the Summon it was started for and lives in
/// the Arena it was started in. At most one session runs under an id: this is
/// what lets the daemon repeat a start after a restart without a second
/// worker. The mux holds no policy and reads no clock.
///
/// A person may open a terminal of their own where the mux keeps a session.
/// It is theirs: no verb closes it, whatever becomes of the session, and it
/// is never taken for one.
pub trait Mux {
    /// Starts a session under `id` in the Arena: the program of `spec.run`
    /// in its directory, with `spec.environment()`. When one already runs
    /// under that id, nothing happens and the answer says so: the first
    /// launch spec stays. When the session under that id has ended or was
    /// stopped, a new one is started in its place.
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError>;

    /// The sessions of the Arena, those that run and those that ended by
    /// themselves, in no promised order, each with who it is
    /// (`LaunchSpec::who`) and how it ended. One that was stopped is not
    /// among them.
    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError>;

    /// What stands in the place where the sessions of a Project are put and
    /// is none of this mux's: each terminal there in which somebody else's
    /// program runs. For whoever starts something only where the like of it
    /// does not run already. A place that is not there yet holds nothing.
    fn beside(&self, arena: &ArenaName, project: &ProjectKey) -> Result<Vec<Beside>, MuxError> {
        let _ = project;
        Err(MuxError::Failed {
            arena: arena.clone(),
            reason: "this mux does not tell what is not its own".to_owned(),
        })
    }

    /// What is known about one session.
    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState;

    /// Hands a text to a running session.
    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError>;

    /// Stops the session: its program is over, and the mux has it no more.
    /// It is absent from then on and takes no room in the Arena. No other
    /// session is touched by it, also none of the same Project. Safe to
    /// repeat: stopping a session the Arena does not have does nothing, and
    /// one that ended by itself stays listed, as it ended, until it is
    /// forgotten.
    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError>;

    /// Everything this mux can say about one session now, as one view.
    /// It never fails: what cannot be told is "unknown" and says so. A mux
    /// that tells nothing gives the state and unknowns.
    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        SessionView::unknown(self.state(arena, id))
    }

    /// What the terminal of a session shows, and of one whose program
    /// ended by itself what it showed last. A session that was stopped or
    /// forgotten has no terminal any more: `MuxError::NotRunning`.
    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        let _ = id;
        Err(MuxError::Failed {
            arena: arena.clone(),
            reason: "this mux reads no screen".to_owned(),
        })
    }

    /// Hands a text to a running session only if its screen still shows
    /// what `seen` saw: a look and a typing with as little time between
    /// them as the mux can manage. The gap that is left is the mux's to
    /// state; it is never zero unless the mux says so.
    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        let _ = (id, text, seen);
        Err(MuxError::Failed {
            arena: arena.clone(),
            reason: "this mux cannot look at a screen before it types".to_owned(),
        })
    }

    /// Brings the terminal of a session before the human, in an app they
    /// look at this mux with. It works while there is a terminal: of a
    /// session that runs, and of one that ended by itself. `from` is the
    /// terminal the human sits at, by the name their mux gave it, where it
    /// is known. It can tell a mux which app they look with; one that does
    /// not know it goes on without.
    ///
    /// Only for an action a person just took. Not shown is an answer, no
    /// error, and comes within two seconds: no app is there, none did it,
    /// or the Arena has no such session.
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        let _ = (arena, id, from);
        Ok(Switched::No {
            why: "this mux shows no session by itself".to_owned(),
        })
    }

    /// Forgets a session that ended by itself: it is absent from then on,
    /// and takes no room in the Arena. A session that runs is left alone and
    /// stays listed; one the Arena does not have is fine. Safe to repeat.
    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        let _ = id;
        Err(MuxError::Failed {
            arena: arena.clone(),
            reason: "this mux forgets no session".to_owned(),
        })
    }

    /// The command a program of a session, or a hook of it, runs to tell
    /// this mux its status: one line for a shell. With
    /// `ProgramStatus::Unknown` it takes the report back. It is for a
    /// program that does not report by itself; a harness that does needs
    /// none of it, and two reporters would overwrite one another. The
    /// adapter says where the line works. `None`: this mux takes no
    /// reports, and the status of its sessions stays unknown.
    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        let _ = status;
        None
    }

    /// Follows what changes in the sessions of an Arena, in place of
    /// asking again and again.
    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        Err(MuxError::Failed {
            arena: arena.clone(),
            reason: "this mux cannot be followed".to_owned(),
        })
    }
}
