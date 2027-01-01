//! The one response type: what was done or found, or why not.
//!
//! Everything here is plain data with a JSON form. The views are what a
//! caller gets to see of the core's values; they are made at this boundary
//! and nowhere else.

use std::collections::BTreeMap;
use std::fmt;

use maykr_core::checkout::Checkout;
use maykr_core::harness::Choice;
use maykr_core::rule::{Explanation as RuleExplanation, MatchContext, Outcome};
use maykr_core::steering::{Action, Effective, Explanation, Preview};
use maykr_core::{
    Actor, Bead, BeadId, BeadKind, BeadState, Change, ChangeSeq, ClaimNumber, CommitId, InboxKind,
    Landing, LeftOut, Link, MuxError, ProjectKey, Reaction, Repository, RoleName, RuleId,
    SeatAddress, SecretName, SessionId, SummonId, Switched, Timestamp, VariableName,
};
use maykr_engine::{Brief, InboxItem, Mail, Wait};
use serde::{Deserialize, Serialize};

use crate::identity::Login;
use crate::projects::Placed;
use crate::secrets::{SecretValue, SecretView};

/// What the API answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Done(Reply),
    Refused(ApiError),
}

impl Response {
    /// The reply, or the refusal as an error.
    pub fn into_result(self) -> Result<Reply, ApiError> {
        match self {
            Self::Done(reply) => Ok(reply),
            Self::Refused(error) => Err(error),
        }
    }
}

/// Why a request was refused: a stable code for programs and a sentence
/// for whoever reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

macro_rules! codes {
    ($( $(#[$meta:meta])* $variant:ident => $text:literal ),+ $(,)?) => {
        /// The stable codes of a refusal. A code is never renamed and never
        /// gets another meaning; new ones may be added.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum ErrorCode {
            $( $(#[$meta])* $variant ),+
        }

        impl ErrorCode {
            pub const ALL: &'static [Self] = &[ $( Self::$variant ),+ ];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $( Self::$variant => $text ),+
                }
            }
        }
    };
}

codes! {
    /// The request came without a token.
    NoToken => "no_token",
    /// The daemon never issued this token.
    UnknownToken => "unknown_token",
    /// The token was good once: its session ended, or it was given back.
    DeadToken => "dead_token",
    /// Only the Slayer may do this.
    NotSlayer => "not_slayer",
    /// Only a session in its seat may do this.
    NotASeat => "not_a_seat",
    /// The proof was not a signature of the challenge by an allowed signer,
    /// or the challenge was not good any more.
    BadProof => "bad_proof",
    /// The request cannot be read, or asks for something that makes no sense.
    BadRequest => "bad_request",
    /// There is no such Project.
    NoProject => "no_project",
    /// There is more than one Project and the request names none.
    ProjectRequired => "project_required",
    /// A session asked about a Project that is not the one of its seat.
    OtherProject => "other_project",
    /// There is no such bead.
    NotFound => "not_found",
    /// The write guard refused: the actor may not make this write.
    Refused => "refused",
    /// A label or a metadata entry of the reserved namespace: steering goes
    /// through preview and apply, an answer through answer.
    Reserved => "reserved",
    /// The preview is stale: what it showed has changed.
    Stale => "stale",
    /// What was asked for is in use. A worktree: its seat has a session or
    /// may get one, or has its work still. A seat that was to be taken by
    /// hand: a session fills it, or another terminal holds it, or the
    /// terminal that asked holds another seat.
    InUse => "in_use",
    /// The seat has no worktree in its Arena.
    NoWorktree => "no_worktree",
    /// The bead has another owner.
    Owned => "owned",
    /// The seat is not the owner of the bead.
    NotOwner => "not_owner",
    /// The claim number is not the current one.
    StaleClaim => "stale_claim",
    /// The bead is closed.
    Closed => "closed",
    /// The bead has children that are not closed.
    OpenChildren => "open_children",
    /// The dependency would make a bead wait for itself.
    Cycle => "cycle",
    /// A hold is in effect.
    Held => "held",
    /// There is no such summon, or it is not one of the caller's seat.
    NoSummon => "no_summon",
    /// The session has fetched no brief, or its work has ended.
    NoSession => "no_session",
    /// The Arena has no session of that seat or that summon, running or
    /// ended.
    NoSuchSession => "no_such_session",
    /// No session can be started for the seat a post is addressed to, or
    /// the role is none the Slayer has a session opened for.
    NoSeat => "no_seat",
    /// The harness a session was to be opened on may not run the role: the
    /// daemon has no adapter for it, or the configuration lacks its program
    /// or its profile.
    NoHarness => "no_harness",
    /// The Project has no tracker bead.
    NoTracker => "no_tracker",
    /// The daemon manages no tool of that name, or none on that Arena.
    NoTool => "no_tool",
    /// There is no such mail for the caller.
    NoMail => "no_mail",
    /// The bead is not a decision.
    NotADecision => "not_a_decision",
    /// The decision has no such option.
    NoOption => "no_option",
    /// The decision is closed, with another answer or with none.
    Answered => "answered",
    /// The seat did not ask that question and does not coordinate.
    NotAsked => "not_asked",
    /// Only the coordinating role and the Slayer ask for a landing.
    NotCoordinator => "not_coordinator",
    /// The bead has no green verdict to land on.
    NoGreenVerdict => "no_green_verdict",
    /// Nothing is on the main line: the message says why.
    NotLanded => "not_landed",
    /// There is no change of that number.
    NoChange => "no_change",
    /// The repository is not the one of the Project: no forge token is
    /// handed out for it.
    NoCredential => "no_credential",
    /// The caller runs in no terminal the daemon can find in the Arena of
    /// the seat, below the program in front of it: no seat is taken from
    /// there.
    NoTerminal => "no_terminal",
    /// No secret can be given: none is declared for the purpose or for the
    /// Arena, or one that is due has no value.
    NoSecret => "no_secret",
    /// The path holds no repository that an onboarding session can be
    /// opened for: nothing is there, it is no git checkout, it has no
    /// remote, or it has no files to work in.
    NoCheckout => "no_checkout",
    /// Something behind the API could not be asked. Nothing is known:
    /// unknown stops. Try again.
    Unavailable => "unavailable",
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a request gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Health {
        version: String,
    },
    Challenge {
        challenge: String,
        until: Timestamp,
    },
    /// The Slayer is logged in: the token of this login. It is good until
    /// it is given back with `logout`.
    Session {
        token: String,
    },
    LoggedOut,
    /// Every login of the Slayer has ended: so many.
    LoggedOutEverywhere {
        logins: u32,
    },
    /// The logins of the Slayer that live, oldest first.
    Logins {
        logins: Vec<LoginView>,
    },
    Home(Box<Home>),
    Brief(Box<BriefView>),
    Reported {
        seat: SeatAddress,
        recorded_on: Option<BeadId>,
        /// The bead that stays open though "done" was reported, and the head
        /// it waits for: reported done before, and not landed yet.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stays_open: Option<StaysOpen>,
        /// The session goes on and its token lives: it sits in a seat the
        /// Slayer took by hand. Every other session has ended with this.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        goes_on: bool,
    },
    /// Whether the session may work, and when not, why not.
    Work {
        allowed: bool,
        why: Option<ApiError>,
    },
    Renewed {
        bead: BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
    },
    Released {
        bead: BeadId,
    },
    /// A post, a reply or a comment is on its bead under this number.
    Posted {
        mail: ChangeSeq,
    },
    Mail {
        mail: Vec<MailView>,
    },
    Acked {
        mail: ChangeSeq,
    },
    Asked {
        decision: BeadId,
    },
    Notified {
        bead: BeadId,
    },
    Inbox {
        items: Vec<InboxView>,
    },
    Answered {
        decision: BeadId,
    },
    Dismissed {
        bead: BeadId,
    },
    Bead(Box<BeadView>),
    Beads {
        /// How many beads there are, whatever the limit.
        total: u32,
        beads: Vec<BeadRow>,
    },
    /// Who waits for whom, the longest first.
    Waits {
        /// How many wait, whatever the limit.
        total: u32,
        /// The Arenas that did not say which sessions they have when the
        /// daemon last looked: what is said of the sessions there is what
        /// was known before.
        unknown: Vec<ArenaName>,
        waits: Vec<WaitView>,
    },
    Changes {
        /// How many changes there are after `since`, whatever the limit:
        /// of the bead asked about, when one was.
        total: u32,
        /// The number of the last change of the Project, whatever was asked
        /// for: where a client that has read everything now goes on.
        last: ChangeSeq,
        changes: Vec<Change>,
    },
    History {
        /// How many changes meet every filter, whatever the limit.
        total: u32,
        /// The newest of them, the oldest of those first.
        entries: Vec<EntryView>,
    },
    Briefing(Box<BriefingView>),
    Created {
        bead: BeadId,
    },
    /// A write to a bead. `changed` is false when the bead was as asked
    /// already.
    Written {
        bead: BeadId,
        changed: bool,
    },
    /// How it stands with the landing of a bead.
    Landing {
        bead: BeadId,
        landing: Landing,
    },
    /// A token for the forge, as `git` takes a credential. It may write
    /// contents to this repository and to nothing else, until `expires`.
    ForgeCredential {
        repository: Repository,
        username: String,
        secret: String,
        expires: Timestamp,
    },
    Secrets {
        secrets: Vec<SecretView>,
    },
    /// The variables of one command.
    SecretEnv {
        env: BTreeMap<VariableName, SecretValue>,
        /// The secrets for the same purpose that are for other Arenas only.
        elsewhere: Vec<SecretName>,
    },
    SecretSet {
        name: SecretName,
    },
    Preview(Box<PreviewView>),
    Applied {
        action: Action,
        bead: BeadId,
    },
    Steering(Box<SteeringView>),
    Rules(Box<RulesView>),
    ProjectAdded {
        project: ProjectKey,
        /// False when the Project was there already.
        created: bool,
        tracker: BeadId,
    },
    /// The Project was declared and added.
    ProjectDeclared {
        project: ProjectKey,
        /// False when the Project was there already.
        created: bool,
        tracker: BeadId,
        /// Every file of its configuration the declaration is for.
        files: Vec<Placed>,
        /// What came of its old beads, when some were handed in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        adopted: Option<AdoptedView>,
        /// What of the old store stays behind, as it was handed in.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left_out: Vec<LeftOut>,
    },
    /// The beads of an old store were copied into the Project.
    ProjectAdopted {
        project: ProjectKey,
        adopted: AdoptedView,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left_out: Vec<LeftOut>,
    },
    Projects {
        projects: Vec<ProjectKey>,
    },
    Worktree(Box<WorktreeView>),
    WorktreeDiscarded {
        seat: SeatAddress,
    },
    Sessions {
        /// Every Arena a role runs in, also one without a session and one
        /// that does not answer.
        arenas: Vec<ArenaRow>,
        /// What waits for somebody first, and the longest before the
        /// others; what has ended last, the newest first.
        sessions: Vec<SessionRow>,
        /// The Projects that cannot be opened. Their sessions are missing
        /// above, but for those on an Arena another Project shares. A
        /// question about one such Project alone is refused.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        problems: Vec<ProjectProblem>,
    },
    SessionShown {
        session: Box<SessionRow>,
        screen: ScreenView,
    },
    /// Which session was to be brought before the Slayer, and whether an
    /// app shows it.
    SessionSwitched(Box<SwitchedView>),
    /// Every tool the daemon manages, on every Arena.
    Tools {
        tools: Vec<ToolView>,
    },
    /// What the check of a tool gave, per Arena.
    ToolChecks {
        checks: Vec<ToolCheckView>,
    },
    /// What came of an upgrade, per Arena. Most outcomes say that nothing
    /// was changed, and why.
    ToolUpgrades {
        upgrades: Vec<ToolUpgradeView>,
    },
    /// The seat is taken: the session in the caller's terminal fills it.
    SeatTaken(Box<SeatTakenView>),
    /// The Slayer fills the seat no more. `was_taken` is false when he did
    /// not before either: nothing was changed then.
    SeatLeft {
        seat: SeatAddress,
        was_taken: bool,
        /// The daemon had opened its session, and ends it: its program is
        /// stopped in a moment. False for a seat taken by hand, whose
        /// terminal is the Slayer's.
        stops: bool,
    },
    /// What the Slayer can have opened: the coordinating role first, then
    /// by the names of the roles.
    Openings {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        openings: Vec<OpeningView>,
    },
    /// A session is there for the Slayer to sit at: the daemon started it
    /// just now, or one ran for the seat before.
    SeatOpened(Box<SeatOpenedView>),
    /// What a look at a path found, and what is proposed for it.
    OnboardLook(Box<OnboardLookView>),
    /// An onboarding session is there for the Slayer to sit at: the daemon
    /// started it just now, or it was open already.
    OnboardOpened(Box<OnboardOpenedView>),
    /// The onboarding session of a key is over.
    OnboardClosed {
        key: ProjectKey,
        /// False: none was open.
        was_open: bool,
        /// The mux does not list it though nobody stopped it: its tab may
        /// have been closed by hand, and may come back. The daemon lets go
        /// of it when the time for that is over, and opens no other for the
        /// key until then.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hidden: bool,
    },
    /// The summons of a seat taken by hand that are not finished, oldest
    /// first: the answer to a brief asked for without an id. None is no
    /// error: such a seat is filled whether a summon waits or not.
    Summons {
        summons: Vec<SummonView>,
    },
}

/// A seat that was taken by hand, and what its session needs to fill it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatTakenView {
    pub seat: SeatAddress,
    /// The id the session is listed under. No brief is behind it.
    pub summon: SummonId,
    /// What the daemon calls the session.
    pub session: SessionId,
    /// The token of the session. It is told once, here, and is for the
    /// client to keep and never to show.
    pub token: String,
    pub arena: maykr_core::ArenaName,
    /// What the mux calls the terminal that holds the seat.
    pub terminal: String,
    /// The tracker bead of the Project.
    pub tracker: BeadId,
    /// What the role is told when a session of it starts: its text. Empty
    /// when the daemon has none for it.
    pub prompt: String,
}

/// A role the Slayer can have a session opened for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningView {
    pub role: RoleName,
    /// The seat the session fills.
    pub seat: SeatAddress,
    /// The Arena it runs in.
    pub arena: ArenaName,
    /// The harness that runs it unless he chooses another: the one the
    /// role file names.
    pub harness: String,
    /// Every harness that may run it there, the preferred one first. The
    /// one the role file names is missing here when it may not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub harnesses: Vec<String>,
    /// Whether the role file proposes that the checks of the harness are
    /// off (yolo).
    pub yolo: bool,
    /// Whether it proposes that the Slayer talks with it at its window.
    pub interactive: bool,
}

/// A session for the Slayer to sit at, and where he finds it. It holds no
/// token: the session got its own at its launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOpenedView {
    pub seat: SeatAddress,
    /// The id the session runs under: the mux lists it by this id, in a
    /// window that has the name of the seat.
    pub summon: SummonId,
    /// The Arena whose mux it runs in.
    pub arena: ArenaName,
    /// What the session was asked to run as, when it was started just now:
    /// what the Slayer chose, and what the role file says where he chose
    /// nothing. Whether the harness took it, only its own window shows.
    /// `None`: one ran already and nothing was started. How that one runs
    /// is not said: he may have chosen otherwise then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<Choice>,
    /// The session stays until he leaves the seat or it is gone. `false`:
    /// it is one the daemon started by itself, and it ends with its report.
    pub stays: bool,
    pub shown: ShownView,
}

/// What a look at a path found, and what the daemon proposes for the
/// onboarding of its repository. Every part of the proposal can be chosen
/// otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardLookView {
    /// The Arena that was looked at.
    pub arena: ArenaName,
    /// Every Arena an onboarding session can run in, the first one first.
    pub arenas: Vec<ArenaName>,
    /// What is there: the layout, the remotes, the signs, the old store.
    pub checkout: Checkout,
    /// The key that is proposed: the prefix of the old store, else the
    /// name of the repository. `None`: nothing names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<ProjectKey>,
    /// Why the key cannot be used as it is, or why there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_problem: Option<String>,
    /// The name of the remote that is proposed: `origin`, else the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The main line that is proposed: what the checkout knows, else what
    /// the remote says, else `main`.
    pub base: String,
    /// The repository on the forge the proposed remote stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
    /// What the session runs as unless the Slayer chooses otherwise: as a
    /// session of the coordinating role that he opens.
    pub harness: String,
    /// Every harness that may run it there, the preferred one first.
    pub harnesses: Vec<String>,
    pub yolo: bool,
    /// Why no onboarding session can be opened for what is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The key of the onboarding session that is open for this checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<ProjectKey>,
}

/// An onboarding session for the Slayer to sit at, and where he finds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardOpenedView {
    /// The key the Project is to have: the mux session is called so.
    pub key: ProjectKey,
    /// The id the mux lists it by, in a tab called `onboard`.
    pub summon: SummonId,
    pub arena: ArenaName,
    /// The checkout it works in: its top directory.
    pub path: String,
    /// What it was asked to run as, when it was started just now. `None`:
    /// it was open already and nothing was started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<Choice>,
    pub shown: ShownView,
}

/// A session the Slayer was to be brought to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchedView {
    pub seat: SeatAddress,
    /// The id the mux lists it by.
    pub summon: SummonId,
    /// The Arena whose mux it is in.
    pub arena: ArenaName,
    pub shown: ShownView,
}

/// Whether an app shows a session to the Slayer. That none does is no
/// failure: the session is as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ShownView {
    /// These apps said that they show it now.
    Yes { apps: Vec<String> },
    /// None does: none is connected, none did it, the terminal is his own,
    /// or the Arena could not be asked.
    No { why: String },
}

impl ShownView {
    /// What came of a switch, as the mux says it. One that failed is an
    /// answer too: it takes nothing back.
    pub(crate) fn of(switched: Result<Switched, MuxError>) -> Self {
        match switched {
            Ok(Switched::Yes { apps }) => Self::Yes { apps },
            Ok(Switched::No { why }) => Self::No { why },
            Err(error) => Self::No {
                why: error.to_string(),
            },
        }
    }
}

/// A Project that cannot be opened, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectProblem {
    pub project: ProjectKey,
    pub problem: String,
}

/// One summon that waits for a seat or is in its work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonView {
    pub summon: SummonId,
    /// The bead of the change the seat was woken for.
    pub bead: BeadId,
    pub reason: String,
    /// The session has fetched its brief, and has not reported since.
    pub received: bool,
}

/// What came of the old beads that were handed in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdoptedView {
    /// So many came over now and are open.
    pub open: u32,
    /// So many came over now and are closed.
    pub closed: u32,
    /// So many had come over before. They were not touched.
    pub there: u32,
    /// The ones that stay behind because another bead here has their id.
    pub taken: Vec<BeadId>,
    /// The links that were not made: the other end did not come over, or a
    /// bead would lie below itself or wait for itself.
    pub dropped: Vec<Link>,
    /// Why the store could not be cleaned afterwards. The beads are there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_cleaned: Option<String>,
}

impl AdoptedView {
    /// How many beads were made.
    pub fn came(&self) -> u32 {
        self.open.saturating_add(self.closed)
    }

    /// What came of this and of the piece that was sent after it.
    #[must_use]
    pub fn and(mut self, next: Self) -> Self {
        // A store that was cleaned later is clean.
        if next.came() > 0 || next.not_cleaned.is_some() {
            self.not_cleaned = next.not_cleaned.clone();
        }
        self.open = self.open.saturating_add(next.open);
        self.closed = self.closed.saturating_add(next.closed);
        self.there = self.there.saturating_add(next.there);
        self.taken.extend(next.taken);
        self.dropped.extend(next.dropped);
        self
    }
}

/// A bead that is not closed on a report, because its head has not landed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaysOpen {
    pub bead: BeadId,
    pub head: CommitId,
}

/// What a worktree holds and the remote does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeView {
    pub seat: SeatAddress,
    pub arena: maykr_core::ArenaName,
    pub path: String,
    pub head: CommitId,
    /// Oldest first.
    pub commits: Vec<LoneCommitView>,
    /// The files with a change that is not committed.
    pub changes: Vec<String>,
    /// Names this list, for whoever wants it discarded.
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoneCommitView {
    pub id: CommitId,
    pub subject: String,
}

/// One login of the Slayer. No part of its token is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginView {
    /// What the device called itself.
    pub device: String,
    pub since: Timestamp,
    /// To about a minute.
    pub used: Timestamp,
    /// It is the login the question was asked with.
    pub this: bool,
}

impl From<Login> for LoginView {
    fn from(login: Login) -> Self {
        Self {
            device: login.device,
            since: login.since,
            used: login.used,
            this: login.this,
        }
    }
}

/// Who the daemon takes the caller for, and what waits for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    pub actor: Actor,
    /// For a session, the summon it was started under.
    pub summon: Option<SummonId>,
    pub projects: Vec<ProjectKey>,
    /// For a session: how much mail of its seat is not handled.
    pub mail: Option<u32>,
    /// For the Slayer: how much waits in the Inbox, over all Projects.
    pub inbox: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailView {
    pub id: ChangeSeq,
    pub about: BeadId,
    pub from: Actor,
    pub at: Timestamp,
    pub text: String,
}

impl From<Mail> for MailView {
    fn from(mail: Mail) -> Self {
        Self {
            id: mail.id,
            about: mail.about,
            from: mail.from,
            at: mail.at,
            text: mail.text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefView {
    pub summon: SummonId,
    pub seat: SeatAddress,
    /// What the daemon calls this session.
    pub session: SessionId,
    /// The bead of the change the seat was woken for.
    pub bead: BeadId,
    pub title: String,
    pub reason: String,
    pub claim: Option<ClaimNumber>,
    pub mail: Vec<MailView>,
}

impl BriefView {
    pub fn new(brief: Brief, session: SessionId, title: String) -> Self {
        Self {
            summon: brief.summon,
            seat: brief.seat,
            session,
            bead: brief.bead,
            title,
            reason: brief.reason,
            claim: brief.claim,
            mail: brief.mail.into_iter().map(MailView::from).collect(),
        }
    }
}

/// One thing that waits for the Slayer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxView {
    pub project: ProjectKey,
    /// The bead that carries the mark: what to answer or dismiss.
    pub bead: BeadId,
    pub kind: InboxKind,
    /// The question of a decision, or the text of a reply or notice.
    pub text: String,
    /// For a decision: the bead it concerns.
    pub about: Option<BeadId>,
    pub options: Vec<String>,
    pub recommendation: Option<String>,
    pub asked_by: Option<SeatAddress>,
}

impl InboxView {
    pub fn new(project: &ProjectKey, item: InboxItem) -> Self {
        let project = project.clone();
        match item {
            InboxItem::Decision {
                bead,
                about,
                question,
                options,
                recommendation,
                asked_by,
            } => Self {
                project,
                bead,
                kind: InboxKind::Decision,
                text: question,
                about,
                options,
                recommendation,
                asked_by,
            },
            InboxItem::Note { bead, kind, text } => Self {
                project,
                bead,
                kind,
                text,
                about: None,
                options: Vec::new(),
                recommendation: None,
                asked_by: None,
            },
        }
    }
}

/// A bead in a list: what tells it apart and what state it is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeadRow {
    pub id: BeadId,
    pub kind: BeadKind,
    pub state: BeadState,
    pub title: String,
    pub parent: Option<BeadId>,
    pub labels: Vec<String>,
    pub dependencies: Vec<BeadId>,
    pub assigned: Option<SeatAddress>,
    /// The seat that owns the bead.
    pub owner: Option<SeatAddress>,
    /// What steering makes of the bead. Only where the list was asked for
    /// with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steering: Option<SteeringView>,
}

impl From<&Bead> for BeadRow {
    fn from(bead: &Bead) -> Self {
        Self {
            id: bead.id.clone(),
            kind: bead.kind,
            state: bead.state,
            title: bead.title.clone(),
            parent: bead.parent.clone(),
            labels: bead.labels.iter().cloned().collect(),
            dependencies: bead.dependencies.iter().cloned().collect(),
            assigned: bead.assigned.clone(),
            owner: bead.owner.as_ref().map(|owner| owner.seat.clone()),
            steering: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerView {
    pub seat: SeatAddress,
    pub claim: ClaimNumber,
    pub lease_until: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentView {
    pub seq: ChangeSeq,
    pub author: Actor,
    pub at: Timestamp,
    pub to: Option<SeatAddress>,
    pub text: String,
}

/// A bead in full, with what steering says about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeadView {
    pub id: BeadId,
    pub kind: BeadKind,
    pub state: BeadState,
    pub title: String,
    pub description: String,
    pub acceptance: String,
    pub parent: Option<BeadId>,
    /// How many beads lie directly below, and how many of them are open.
    pub children: u32,
    pub children_open: u32,
    pub labels: Vec<String>,
    pub metadata: BTreeMap<String, String>,
    pub dependencies: Vec<BeadId>,
    pub assigned: Option<SeatAddress>,
    pub owner: Option<OwnerView>,
    pub steering: SteeringView,
    pub comments: Vec<CommentView>,
}

impl BeadView {
    pub fn new(bead: Bead, children: u32, children_open: u32, steering: SteeringView) -> Self {
        Self {
            id: bead.id,
            kind: bead.kind,
            state: bead.state,
            title: bead.title,
            description: bead.description,
            acceptance: bead.acceptance,
            parent: bead.parent,
            children,
            children_open,
            labels: bead.labels.into_iter().collect(),
            metadata: bead.metadata,
            dependencies: bead.dependencies.into_iter().collect(),
            assigned: bead.assigned,
            owner: bead.owner.map(|owner| OwnerView {
                seat: owner.seat,
                claim: owner.claim,
                lease_until: owner.lease_until,
            }),
            steering,
            comments: bead.comments.into_iter().map(comment).collect(),
        }
    }
}

fn comment(comment: maykr_core::Comment) -> CommentView {
    CommentView {
        seq: comment.seq,
        author: comment.author,
        at: comment.at,
        to: comment.to,
        text: comment.text,
    }
}

/// What steering says about one bead: go and hold, two facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveView {
    pub go_in_effect: bool,
    /// In words: no go, go from which bead, or why the go does not count.
    pub go: String,
    /// The bead a hold in effect comes from.
    pub hold: Option<BeadId>,
}

impl From<&Effective> for EffectiveView {
    fn from(effective: &Effective) -> Self {
        Self {
            go_in_effect: effective.go_in_effect(),
            go: effective.go.to_string(),
            hold: effective.hold.clone(),
        }
    }
}

/// Why a bead would or would not run: intent, readiness and ownership,
/// side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteeringView {
    pub bead: BeadId,
    pub state: BeadState,
    pub would_run: bool,
    pub go_in_effect: bool,
    pub go: String,
    pub hold: Option<BeadId>,
    /// The beads this one waits for that are not closed.
    pub blocked_by: Vec<BeadId>,
    pub owner: Option<SeatAddress>,
}

impl From<Explanation> for SteeringView {
    fn from(explanation: Explanation) -> Self {
        let effective = EffectiveView::from(&explanation.steering);
        Self {
            would_run: explanation.would_run(),
            bead: explanation.bead,
            state: explanation.state,
            go_in_effect: effective.go_in_effect,
            go: effective.go,
            hold: effective.hold,
            blocked_by: explanation.blocked_by,
            owner: explanation.owner.map(|owner| owner.seat),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AffectedView {
    pub bead: BeadId,
    pub title: String,
    pub owner: Option<SeatAddress>,
    pub before: EffectiveView,
    pub after: EffectiveView,
    /// Whether the action changes what is in effect on this bead.
    pub changes: bool,
}

/// What a steering action would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewView {
    pub action: Action,
    pub bead: BeadId,
    pub narrow: bool,
    /// What `apply` takes.
    pub token: String,
    /// How many of the affected beads the action changes.
    pub changed: u32,
    pub affected: Vec<AffectedView>,
}

impl PreviewView {
    /// `title` gives the title of an affected bead.
    pub fn new(preview: &Preview, title: impl Fn(&BeadId) -> String) -> Self {
        let affected: Vec<AffectedView> = preview
            .affected
            .iter()
            .map(|row| AffectedView {
                bead: row.bead.clone(),
                title: title(&row.bead),
                owner: row.owner.clone(),
                before: EffectiveView::from(&row.before),
                after: EffectiveView::from(&row.after),
                changes: row.before != row.after,
            })
            .collect();
        let changed = affected.iter().filter(|row| row.changes).count();
        Self {
            action: preview.action,
            bead: preview.bead.clone(),
            narrow: preview.narrow,
            token: preview.token.to_string(),
            changed: u32::try_from(changed).unwrap_or(u32::MAX),
            affected,
        }
    }
}

/// What one rule makes of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleView {
    pub rule: RuleId,
    /// `fired`, `after_bound` or `not_fired`.
    pub outcome: String,
    pub reaction: Option<Reaction>,
    /// Why it did not fire: the first reason that stood in the way.
    pub why: Option<String>,
}

/// What the rules make of a change, with the bead as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesView {
    pub change: Change,
    pub go: bool,
    pub hold: bool,
    pub ready: bool,
    /// What the core decides by itself, whatever the rules say.
    pub core: Vec<Reaction>,
    pub rules: Vec<RuleView>,
    /// How many rules give a reaction.
    pub fired: u32,
}

impl RulesView {
    pub fn new(change: Change, context: &MatchContext, explanation: RuleExplanation) -> Self {
        let rules: Vec<RuleView> = explanation
            .rules
            .into_iter()
            .map(|rule| {
                let (outcome, reaction, why) = match rule.outcome {
                    Outcome::Fired(reaction) => ("fired", Some(reaction), None),
                    Outcome::AfterBound(reaction) => ("after_bound", Some(reaction), None),
                    Outcome::NotFired(why) => ("not_fired", None, Some(why.to_string())),
                };
                RuleView {
                    rule: rule.rule,
                    outcome: outcome.to_owned(),
                    reaction,
                    why,
                }
            })
            .collect();
        let fired = rules.iter().filter(|rule| rule.reaction.is_some()).count();
        Self {
            change,
            go: context.go,
            hold: context.hold,
            ready: context.ready,
            core: explanation.core,
            fired: u32::try_from(fired).unwrap_or(u32::MAX),
            rules,
        }
    }
}

/// One change in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryView {
    /// The Project it was made in: a number is of one Project alone.
    pub project: ProjectKey,
    pub change: Change,
    /// The words that came with the change and that it does not hold
    /// itself: the text of a comment, the title a bead was made with.
    pub text: Option<String>,
}

/// The status card of a Project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefingView {
    pub project: ProjectKey,
    /// The tracker bead that carries the card. `None`: the Project has no
    /// tracker bead.
    pub tracker: Option<BeadId>,
    pub text: Option<String>,
    /// When the card was last written.
    pub updated: Option<Timestamp>,
    /// How old the card is, in milliseconds.
    pub age_ms: Option<u64>,
}

/// One thing that stands still: who waits for whom, since when, why, and
/// what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitView {
    /// The bead it is about.
    pub bead: BeadId,
    /// The seat that waits, or that is to be woken. `None`: nobody owns the
    /// bead.
    pub who: Option<SeatAddress>,
    /// `slayer`, a seat, a bead, an Arena, `a place`, `its Session`, `gate`
    /// or `landing`.
    #[serde(rename = "for")]
    pub on: String,
    pub since: Timestamp,
    /// How long that is, in milliseconds.
    pub age_ms: u64,
    pub why: String,
    /// The command that ends the wait, or that shows more of it.
    pub next: String,
}

impl WaitView {
    pub(crate) fn of(wait: Wait, now: Timestamp) -> Self {
        Self {
            bead: wait.bead,
            who: wait.who,
            on: wait.on,
            since: wait.since,
            age_ms: now.unix_millis().saturating_sub(wait.since.unix_millis()),
            why: wait.why,
            next: wait.next,
        }
    }
}

// The tools the adapters drive.

use maykr_core::{ArenaName, CheckCase, ToolName, ToolVersion};
use maykr_engine::{ToolCheck, ToolStatus, ToolUpgrade, Upgrade};

/// One tool on one Arena.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolView {
    pub name: ToolName,
    pub arena: ArenaName,
    /// The version in use. `None`: none was taken into use yet.
    pub in_use: Option<ToolVersion>,
    /// What could be installed: a version, or `newest` when the tool's
    /// maker offers only that. `None`: it could not be asked.
    pub available: Option<String>,
    /// `up_to_date`, `behind`, `not_in_use` or `unknown`.
    pub state: String,
    /// Why the state is unknown, or what is wrong with what is there.
    pub problem: Option<String>,
}

impl ToolView {
    pub fn new(status: ToolStatus) -> Self {
        Self {
            name: status.name,
            arena: status.arena,
            in_use: status.in_use,
            available: status.available.map(|wanted| match wanted {
                maykr_core::Wanted::Version(version) => version.to_string(),
                maykr_core::Wanted::Newest => "newest".to_owned(),
            }),
            state: status.state.as_str().to_owned(),
            problem: status.problem,
        }
    }
}

/// One case of a check: its name, and why it failed when it did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckCaseView {
    pub name: String,
    pub failure: Option<String>,
}

impl From<CheckCase> for CheckCaseView {
    fn from(case: CheckCase) -> Self {
        Self {
            name: case.name,
            failure: case.failure,
        }
    }
}

/// The check of one tool on one Arena.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCheckView {
    pub name: ToolName,
    pub arena: ArenaName,
    /// The version that was checked: the one in use.
    pub version: Option<ToolVersion>,
    /// True only when every case ran and none failed.
    pub passed: bool,
    pub cases: Vec<CheckCaseView>,
    /// Why there was nothing to check, or why the check could not run.
    pub problem: Option<String>,
}

impl ToolCheckView {
    pub fn new(check: ToolCheck) -> Self {
        let passed = check.passed();
        let cases = check.report.map(|report| report.cases).unwrap_or_default();
        Self {
            name: check.name,
            arena: check.arena,
            version: check.version,
            passed,
            cases: cases.into_iter().map(CheckCaseView::from).collect(),
            problem: check.problem,
        }
    }
}

/// A session that runs, and so stands against a change of a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningView {
    pub arena: ArenaName,
    pub session: SummonId,
}

/// What came of the upgrade of one tool on one Arena.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolUpgradeView {
    pub name: ToolName,
    pub arena: ArenaName,
    /// `up_to_date`, `upgraded`, `rolled_back`, `check_failed`,
    /// `sessions_running`, `sessions_unknown`, `needs_human`,
    /// `backup_failed` or `failed`.
    pub outcome: String,
    /// True when the tool is as it should be: up to date, or changed.
    pub good: bool,
    /// The version in use before, when something was or would be changed.
    pub from: Option<ToolVersion>,
    /// The version in use now (`upgraded`, `rolled_back`, `up_to_date`),
    /// or the one that failed its check.
    pub to: Option<ToolVersion>,
    /// The backup of the work that was made and restored once before the
    /// change.
    pub backup: Option<String>,
    /// The cases a version failed at.
    pub failed: Vec<CheckCaseView>,
    /// The sessions that stand against the change.
    pub sessions: Vec<RunningView>,
    /// Why nothing was changed, in a sentence. For `needs_human`: what
    /// the person must do.
    pub reason: Option<String>,
}

impl ToolUpgradeView {
    pub fn new(upgrade: ToolUpgrade) -> Self {
        let mut view = Self {
            name: upgrade.name,
            arena: upgrade.arena,
            outcome: upgrade.outcome.as_str().to_owned(),
            good: upgrade.outcome.good(),
            from: None,
            to: None,
            backup: None,
            failed: Vec::new(),
            sessions: Vec::new(),
            reason: None,
        };
        match upgrade.outcome {
            Upgrade::UpToDate { version } => view.to = Some(version),
            Upgrade::Upgraded { from, to, backup } => {
                (view.from, view.to, view.backup) = (from, Some(to), backup);
            }
            Upgrade::RolledBack { from, to, backup } => {
                (view.from, view.to, view.backup) = (Some(from), Some(to), backup);
            }
            Upgrade::CheckFailed {
                version,
                failed,
                in_use,
            } => {
                (view.from, view.to) = (in_use, Some(version));
                view.failed = failed.into_iter().map(CheckCaseView::from).collect();
            }
            Upgrade::SessionsRunning { sessions } => {
                let seen = |running: maykr_engine::Running| RunningView {
                    arena: running.arena,
                    session: running.session,
                };
                view.sessions = sessions.into_iter().map(seen).collect();
            }
            Upgrade::SessionsUnknown { reason } | Upgrade::BackupFailed { reason } => {
                view.reason = Some(reason);
            }
            Upgrade::NeedsHuman { human } => view.reason = Some(human),
            Upgrade::Failed { step, reason } => view.reason = Some(format!("{step}: {reason}")),
        }
        view
    }
}

// The sessions, as whoever looks at them sees them.

use maykr_core::{
    Attached, BlockedOn, Dialog, DialogKind, Ending, InputBox, ProgramStatus, Session,
    SessionState, SessionView, Source, Told,
};

/// An Arena in the list of the sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArenaRow {
    pub arena: ArenaName,
    /// How many of the sessions asked for run there. `None`: not known,
    /// and `problem` says why.
    pub running: Option<u32>,
    /// How many of them have ended and are still there to look at.
    pub ended: Option<u32>,
    pub problem: Option<String>,
}

/// One statement about a session: what is said, who says it, and for how
/// long it had held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldView {
    /// The word for it. `unknown`: nobody can tell. Never a guess.
    pub what: String,
    /// `tool`: the mux says so by itself. `bridge`: it was read off the
    /// screen. `nobody`.
    pub source: String,
    /// In milliseconds. `None`: since when is not said. What was read off
    /// the screen is as old as the look: zero.
    pub age_ms: Option<u64>,
}

impl ToldView {
    fn new<V: Copy>(told: &Told<V>, word: fn(V) -> &'static str) -> Self {
        let source = match told.source {
            Source::Tool => "tool",
            Source::Bridge => "bridge",
            Source::Nobody => "nobody",
        };
        Self {
            what: word(told.what).to_owned(),
            source: source.to_owned(),
            age_ms: (told.age).map(|age| u64::try_from(age.as_millis()).unwrap_or(u64::MAX)),
        }
    }
}

/// A session: who it is, whether it runs, and what is said about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRow {
    /// The summon it was started for: its name.
    pub summon: SummonId,
    pub seat: SeatAddress,
    /// The bead it was woken for.
    pub bead: BeadId,
    pub arena: ArenaName,
    /// `running`; `exited`: its program ended by itself; `absent`: it was
    /// listed, and gone when it was looked at; or `unknown`. A session that
    /// was stopped is in no list.
    pub state: String,
    /// What a program that ended by itself left. `None`: nothing.
    pub exit_code: Option<i32>,
    /// It is seen to wait for somebody: its program says it is blocked or
    /// has failed, or a dialog covers its screen. Where status and dialog
    /// are unknown, `false` says nothing.
    pub waits: bool,
    /// What its program says: `working`, `idle`, `done`, `error`,
    /// `blocked`, `blocked_on_permission`, `blocked_on_question`,
    /// `blocked_on_login` or `unknown`. Of a session that does not run
    /// everything from here on is unknown.
    pub status: ToldView,
    /// The dialog on its screen: `none`, `trust`, `hook_review`, `update`,
    /// `permission`, `question`, `unrecognized` or `unknown`.
    pub dialog: ToldView,
    /// What stands in its input box: `empty`, `draft` or `unknown`.
    pub input: ToldView,
    /// Whether a human looks at it: `yes`, `no` or `unknown`.
    pub attached: ToldView,
    /// Why nothing more is known about it.
    pub problem: Option<String>,
    /// What the daemon knows of it beside what its Arena says.
    #[serde(flatten)]
    pub known: KnownView,
}

/// What the daemon knows of a session from its beads and its ledger. `None`
/// is not known, everywhere here: it is said so and never guessed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownView {
    /// The title of its bead.
    pub title: Option<String>,
    /// The owner of the nearest bead above the one of its seat, at last the
    /// coordinating role. `nobody`: it is the coordinating role itself.
    pub parent: Option<String>,
    /// Since when it runs. Of a seat taken by hand: since it was taken.
    pub since: Option<Timestamp>,
    /// What it was started as: the harness, the model, and how hard that
    /// thinks, each in the word of the harness. What was left to the harness
    /// is not known.
    pub harness: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The branch of its seat.
    pub branch: Option<String>,
    /// The head it last reported for its bead. `None` also when that has
    /// landed or was given up, or when it reported none.
    pub head: Option<CommitId>,
    /// When it last gave a sign of work: now, while its program says that it
    /// works, else when that began to say that it does not.
    pub worked_at: Option<Timestamp>,
    /// What its seat waits for, as `maykr waits` says it. Empty: nothing.
    pub waits_for: Option<Vec<WaitView>>,
    /// How full its context is, in percent. No way brings it here yet.
    pub context: Option<u8>,
}

impl SessionRow {
    pub fn new(arena: ArenaName, session: Session, view: &SessionView, waits: bool) -> Self {
        let (state, exit_code, problem) = match &view.state {
            SessionState::Running => ("running", None, None),
            SessionState::Ended(Ending::Exited { code }) => ("exited", *code, None),
            SessionState::Absent => ("absent", None, None),
            SessionState::Unknown { reason } => ("unknown", None, Some(reason.clone())),
        };
        Self {
            summon: session.id,
            seat: session.spec.seat,
            bead: session.spec.bead,
            arena,
            state: state.to_owned(),
            exit_code,
            waits,
            status: ToldView::new(&view.status, |status| match status {
                ProgramStatus::Working => "working",
                ProgramStatus::Idle => "idle",
                ProgramStatus::Done => "done",
                ProgramStatus::Blocked(BlockedOn::Permission) => "blocked_on_permission",
                ProgramStatus::Blocked(BlockedOn::Question) => "blocked_on_question",
                ProgramStatus::Blocked(BlockedOn::Login) => "blocked_on_login",
                ProgramStatus::Blocked(BlockedOn::Unsaid) => "blocked",
                ProgramStatus::Error => "error",
                ProgramStatus::Unknown => "unknown",
            }),
            dialog: ToldView::new(&view.dialog, |dialog| match dialog {
                Dialog::None => "none",
                Dialog::Open(DialogKind::Trust) => "trust",
                Dialog::Open(DialogKind::HookReview) => "hook_review",
                Dialog::Open(DialogKind::Update) => "update",
                Dialog::Open(DialogKind::Permission) => "permission",
                Dialog::Open(DialogKind::Question) => "question",
                Dialog::Open(DialogKind::Unrecognized) => "unrecognized",
                Dialog::Unknown => "unknown",
            }),
            input: ToldView::new(&view.input, |input| match input {
                InputBox::Empty => "empty",
                InputBox::Draft => "draft",
                InputBox::Unknown => "unknown",
            }),
            attached: ToldView::new(&view.attached, |attached| match attached {
                Attached::Yes => "yes",
                Attached::No => "no",
                Attached::Unknown => "unknown",
            }),
            problem,
            known: KnownView::default(),
        }
    }
}

/// The screen of a session, or why there is none to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ScreenView {
    /// What its terminal shows: plain text, without any escape sequence.
    Shown { text: String },
    /// Its terminal is gone, with the session or with the mux it ran in.
    /// There is nothing left to read, and no reading failed.
    Gone {},
    /// It could not be read. Nothing is known about it.
    Unknown { reason: String },
}
