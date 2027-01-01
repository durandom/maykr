//! What the browser asks, what it is told, and the facade between the two.
//!
//! The state of the browser (`Hud`) makes an `Ask` and takes a `Told`, and
//! never waits. Who carries an ask to the daemon is a `Source`: the real one
//! is `Daemon`, a test may put its own there.

use std::fmt;

use maykr_api::{
    ArenaRow, BeadRow, BeadView, BriefingView, InboxView, OnboardAsk, OnboardLookView,
    OnboardOpenedView, OpeningView, PreviewView, ProjectProblem, SeatOpenedView, SessionRow,
    SwitchedView, WhichSession,
};
use maykr_core::steering::Action;
use maykr_core::{ArenaName, BeadId, Change, ChangeSeq, ProjectKey, RoleName};

/// One question or one write, about one Project at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Which Projects there are.
    Projects,
    /// Everything the browser shows of the open Project, and which beads changed after the change
    /// it knows.
    Project(ProjectKey, Option<ChangeSeq>),
    /// What waits for the Slayer in a Project that is not open.
    Waiting(ProjectKey),
    /// What happened in a Project after a change.
    Since {
        project: ProjectKey,
        seen: ChangeSeq,
    },
    /// One bead in full, with its log when it is shown.
    Bead {
        project: ProjectKey,
        bead: BeadId,
        log: bool,
    },
    /// What a steering action would do.
    Preview {
        project: ProjectKey,
        action: Action,
        bead: BeadId,
    },
    Write {
        project: ProjectKey,
        write: Write,
    },
    /// Which roles of a Project the Slayer can have opened, and how.
    Openings(ProjectKey),
    /// Has the daemon open a session of a role, for the Slayer to sit at,
    /// as he chose it. Not a `Write`: what the daemon answers is what he
    /// needs, where the session is.
    Open {
        project: ProjectKey,
        role: RoleName,
        harness: String,
        yolo: bool,
        interactive: bool,
    },
    /// Every session there is, of all Projects, and what each does.
    Sessions,
    /// Sketch: the texts of a mission, for the list.
    View {
        project: ProjectKey,
        bead: BeadId,
    },
    /// Has an app of the Slayer's asked to show a session.
    Switch(WhichSession),
    /// What is at a path of an Arena, and what the daemon proposes for the
    /// onboarding of the repository there. It writes nothing.
    Look {
        path: String,
        arena: Option<ArenaName>,
        key: Option<ProjectKey>,
    },
    /// Has the daemon open an onboarding session, as the Slayer chose it.
    Onboard(Box<OnboardAsk>),
    /// Has the onboarding session of a key ended.
    EndOnboarding(ProjectKey),
}

/// What the browser writes on a bead. It has no other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    /// Does what a preview showed, named by its token.
    Apply(String),
    Comment {
        bead: BeadId,
        text: String,
    },
    /// Sketch: tells a seat the Slayer opened which mission it is for, and hands it over where
    /// nobody has it.
    TakeUp {
        seat: maykr_core::SeatAddress,
        bead: BeadId,
        assign: bool,
        /// It is to settle the objective and the tasks, and nothing else yet.
        plan: bool,
        /// The Slayer does not talk with it at its window.
        alone: bool,
    },
    /// Sketch: a message to one seat.
    Post {
        to: maykr_core::SeatAddress,
        bead: BeadId,
        text: String,
    },
    LabelAdd {
        bead: BeadId,
        label: String,
    },
    LabelRemove {
        bead: BeadId,
        label: String,
    },
    /// One of the options of a decision, or a text.
    Answer {
        decision: BeadId,
        option: Option<String>,
        text: Option<String>,
    },
    Dismiss(BeadId),
}

/// The open Project as it was at the change `seen`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The last change when the reading began. What happened meanwhile
    /// comes after it, and so is heard of.
    pub seen: ChangeSeq,
    /// The beads that changed since the reading before. `None`: every one may have.
    pub touched: Option<Vec<BeadId>>,
    pub briefing: BriefingView,
    /// Every bead, in the order they were created, each with what steering
    /// makes of it.
    pub beads: Vec<BeadRow>,
    pub inbox: Vec<InboxView>,
}

/// The sessions the daemon knows, and what it could not look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sessions {
    pub arenas: Vec<ArenaRow>,
    /// In the order of the daemon: what waits for somebody first, what has
    /// ended last.
    pub sessions: Vec<SessionRow>,
    pub problems: Vec<ProjectProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub bead: BeadView,
    /// Sketch: what was asked about it, and what was answered. Read in a layer only.
    pub questions: Vec<BeadView>,
    /// The changes of the bead, oldest first. `None`: not asked for.
    pub log: Option<Vec<Change>>,
}

/// What came of an ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    Projects(Result<Vec<ProjectKey>, Trouble>),
    Project(ProjectKey, Result<Box<Snapshot>, Trouble>),
    Waiting(ProjectKey, Result<(ChangeSeq, Vec<InboxView>), Trouble>),
    /// The last change there is, and the latest of those not seen yet.
    Since(
        ProjectKey,
        Result<(ChangeSeq, Option<Box<Change>>), Trouble>,
    ),
    Bead(ProjectKey, BeadId, Result<Box<Detail>, Trouble>),
    View(BeadId, Result<Box<BeadView>, Trouble>),
    /// Says what it was asked for: the Slayer may have turned to another
    /// one meanwhile.
    Preview {
        project: ProjectKey,
        action: Action,
        bead: BeadId,
        preview: Result<Box<PreviewView>, Trouble>,
    },
    Written(Result<(), Trouble>),
    /// What can be opened in a Project: the role that coordinates it first,
    /// when it can.
    Openings(ProjectKey, Result<Vec<OpeningView>, Trouble>),
    /// Where the session of a role is, how it was asked to start when it
    /// was started just now, and whether an app was asked to show it.
    Opened {
        project: ProjectKey,
        role: RoleName,
        opened: Result<Box<SeatOpenedView>, Trouble>,
    },
    Sessions(Result<Box<Sessions>, Trouble>),
    /// Whether an app was asked to show the session.
    Switched(WhichSession, Result<Box<SwitchedView>, Trouble>),
    /// What a look found. Says what it was asked for: the Slayer may have
    /// typed another path meanwhile.
    Looked {
        path: String,
        arena: Option<ArenaName>,
        key: Option<ProjectKey>,
        looked: Result<Box<OnboardLookView>, Trouble>,
    },
    /// Where the onboarding session is, and whether an app was asked to
    /// show it.
    Onboarded(Result<Box<OnboardOpenedView>, Trouble>),
    /// Whether one was open, and whether its tab was closed by hand.
    OnboardingEnded(ProjectKey, Result<(bool, bool), Trouble>),
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The daemon cannot be reached. Whether a write was done is not known.
    Unreachable(String),
    /// The daemon took the request and said nothing in time. Whether a
    /// write was done is not known.
    Silent(String),
    /// What came back is no answer to what was asked.
    Garbled(String),
    /// The daemon does not take this device for the Slayer's.
    NotLoggedIn(String),
    /// The daemon answered, and the answer is no.
    Refused {
        code: maykr_api::ErrorCode,
        message: String,
    },
}

impl Trouble {
    /// Whether nothing at all is known any more, of no Project.
    pub const fn nothing_is_known(&self) -> bool {
        !matches!(self, Self::Refused { .. })
    }

    /// Whether a write that ended like this may have been done.
    pub const fn may_be_done(&self) -> bool {
        matches!(
            self,
            Self::Unreachable(_) | Self::Silent(_) | Self::Garbled(_)
        )
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) | Self::Silent(why) | Self::Garbled(why) => f.write_str(why),
            Self::NotLoggedIn(why) => write!(f, "not logged in on this device: {why}"),
            Self::Refused { message, .. } => f.write_str(message),
        }
    }
}

/// The facade of the data layer: carries one ask to the daemon and says
/// what came of it. It may take as long as the daemon does.
pub trait Source {
    fn answer(&mut self, ask: Ask) -> Told;
}
