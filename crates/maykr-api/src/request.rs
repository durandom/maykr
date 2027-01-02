//! The one request type: a verb, and the Project it is about.
//!
//! No verb has a field for the actor, the seat or the session of the
//! caller. Who is calling is decided by the daemon from the token that
//! comes with the request, and from nothing else.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use maykr_core::steering::Action;
use maykr_core::{
    Actor, ArenaName, Backlog, BeadId, BeadKind, BeadState, ChangeSeq, ClaimNumber, InboxKind,
    NotLanded, ParseError, ProjectKey, Purpose, Report, Repository, RoleName, SeatAddress,
    SecretName, SummonId, Timestamp,
};
use serde::{Deserialize, Serialize};

use crate::projects::Declaration;
use crate::response::AdoptedView;
use crate::secrets::SecretValue;

/// Which part of an adoption a request carries. A request with a piece does
/// what one with all of them does, but for the comment on the tracker: that
/// is written once, by the last one, and it says what came of all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Part {
    /// All of it. Nothing went before and nothing follows.
    #[default]
    All,
    /// A piece, and a request follows.
    Piece,
    /// The last one. What came of the pieces before it, for the tracker: the
    /// daemon remembers nothing of them.
    Last { before: AdoptedView },
}

impl Part {
    pub fn is_all(&self) -> bool {
        *self == Self::All
    }
}

/// One call to the API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The Project the verb is about. A session never needs it: its seat
    /// names its Project. The Slayer needs it once there is more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectKey>,
    pub verb: Verb,
}

impl Request {
    pub fn new(verb: Verb) -> Self {
        Self {
            project: None,
            verb,
        }
    }

    pub fn in_project(mut self, project: ProjectKey) -> Self {
        self.project = Some(project);
        self
    }
}

/// Which session is meant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichSession {
    /// The one that runs in the seat or, when none does, the newest of
    /// those that ended.
    Seat(SeatAddress),
    /// The one that was started for the summon.
    Summon(SummonId),
}

impl WhichSession {
    pub fn seat(&self) -> &SeatAddress {
        match self {
            Self::Seat(seat) => seat,
            Self::Summon(summon) => summon.seat(),
        }
    }
}

impl fmt::Display for WhichSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Seat(seat) => seat.fmt(f),
            Self::Summon(summon) => summon.fmt(f),
        }
    }
}

impl FromStr for WhichSession {
    type Err = ParseError;

    /// A summon has a colon before its `@`: no name of a role holds one.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let role = text.split('@').next().unwrap_or_default();
        if role.contains(':') {
            text.parse().map(Self::Summon)
        } else {
            text.parse().map(Self::Seat)
        }
    }
}

/// From when on the history is asked for. What was done at that very
/// moment is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Since {
    /// So many milliseconds ago, by the clock of the daemon.
    Span {
        millis: u64,
    },
    Moment {
        at: Timestamp,
    },
}

impl Since {
    /// The moment that is meant at the time `now`. A span that is longer
    /// than the clock has counted begins with the clock.
    pub(crate) const fn moment(self, now: Timestamp) -> Timestamp {
        match self {
            Self::Span { millis } => {
                Timestamp::from_unix_millis(now.unix_millis().saturating_sub(millis))
            }
            Self::Moment { at } => at,
        }
    }
}

/// Who may call a verb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// No token is asked for: the health of the daemon, and the two steps
    /// by which the Slayer proves who they are.
    Anyone,
    /// A session in its seat, or the Slayer.
    Known,
    /// A session in its seat only.
    Seat,
    /// The Slayer only.
    Slayer,
}

/// Everything the API can be asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verb {
    /// Whether the daemon answers. The one verb that needs nobody.
    Health {},
    /// Asks for a challenge to sign: the first step of the Slayer's proof.
    Challenge {},
    /// Hands in the signed challenge: the second step. Gives a Slayer
    /// session.
    Login {
        challenge: String,
        proof: String,
        /// What the device calls itself, for the list of the logins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<String>,
    },
    /// Gives the token of the call back. It is dead afterwards.
    Logout {},
    /// Ends every login of the Slayer, on every device, this one too. The
    /// sessions go on.
    LogoutEverywhere {},
    /// The logins of the Slayer: device, since when, last used.
    LoginList {},
    /// Who the daemon takes the caller for, and what waits for them.
    Home {},

    /// Fetches a brief: the receipt of a summon. Without an id it is the
    /// summon the session was started under.
    Brief {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summon: Option<SummonId>,
    },
    /// Ends the work of the session with its report.
    Report {
        report: Report,
    },
    /// Whether the session may go on working: what a shim asks at the
    /// few moments that matter, a commit and a push.
    MayWork {},
    /// Moves the lease of the bead of the seat on. The claim number is the
    /// fence against an old owner.
    Renew {
        claim: ClaimNumber,
    },
    /// Gives the bead of the seat up.
    Release {
        claim: ClaimNumber,
    },

    /// Sends a post to a seat, about a bead or about none.
    Post {
        to: SeatAddress,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<BeadId>,
        text: String,
    },
    /// Replies to a comment, by the number of its change.
    Reply {
        mail: ChangeSeq,
        text: String,
    },
    /// For a seat its mail that is not handled; for the Slayer the Inbox.
    Inbox {},
    /// Marks a mail as handled.
    Ack {
        mail: ChangeSeq,
    },
    /// Asks the Slayer for a decision about a bead.
    Ask {
        about: BeadId,
        question: String,
        #[serde(default)]
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recommendation: Option<String>,
    },
    /// Puts a reply or a notice for the Slayer on a bead.
    Notify {
        bead: BeadId,
        kind: InboxKind,
        text: String,
    },
    /// Answers a decision: one of its options, a text, or both.
    Answer {
        decision: BeadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Writes down what the Slayer decided in this session, and why.
    Decided {
        decision: BeadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    /// Takes a bead out of the Inbox.
    Dismiss {
        bead: BeadId,
    },

    Show {
        bead: BeadId,
    },
    List {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<BeadKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BeadState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<BeadId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assigned: Option<SeatAddress>,
        /// Say of every bead what steering makes of it, as
        /// `ExplainSteering` does for one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        steering: bool,
        /// The most beads to give. The total is given whatever this says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// The beads work could start on.
    Ready {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Who waits for whom in the Project, the longest first.
    Waits {
        /// The most waits to give. The total is given whatever this says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// The changes with a number greater than `since`.
    Changes {
        since: ChangeSeq,
        /// Only the changes of this bead, without what lies below it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bead: Option<BeadId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Who did what, by time: the changes of a Project, and for the Slayer
    /// who names none those of all Projects. Every filter that is given
    /// must hold. `Changes` follows one Project by number.
    History {
        /// This bead and everything below it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bead: Option<BeadId>,
        /// Whose changes are looked for, which is not who is calling: what
        /// this one did. A seat without a session stands for all of its
        /// sessions, and for the changes that name the seat: mail to it, a
        /// bead that was handed to it, a claim of it, the end of its
        /// session.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        who: Option<Actor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<Since>,
        /// The most changes to give: the newest. The total is given
        /// whatever this says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// The status card of the Project.
    Briefing {},

    Create {
        kind: BeadKind,
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        acceptance: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<BeadId>,
    },
    Update {
        bead: BeadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        acceptance: Option<String>,
        /// Metadata entries to set.
        #[serde(default)]
        set: BTreeMap<String, String>,
        /// Metadata entries to remove.
        #[serde(default)]
        unset: Vec<String>,
    },
    /// Puts a bead with all that lies below it under another one, or under
    /// none. A verb of its own: a daemon that does not know it says so.
    Move {
        bead: BeadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<BeadId>,
    },
    /// A comment addressed to nobody.
    Comment {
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
    DepAdd {
        bead: BeadId,
        on: BeadId,
    },
    DepRemove {
        bead: BeadId,
        on: BeadId,
    },
    Assign {
        bead: BeadId,
        seat: SeatAddress,
    },
    Close {
        bead: BeadId,
    },
    Reopen {
        bead: BeadId,
    },
    /// Asks what may land of a bead, or what became of it: the head the gate
    /// judged green. Who asks puts it on the main line, and not the daemon.
    Land {
        bead: BeadId,
        /// Why it did not go through, when it was tried.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        failed: Option<NotLanded>,
    },
    /// Asks for a short-lived token that may write contents to one
    /// repository on the forge: the one of the Project of the seat. This is
    /// what `git` publishes a branch with.
    ForgeCredential {
        repository: Repository,
    },

    /// The secrets there are, and what the caller would get of each. No
    /// value is shown.
    SecretList {},
    /// Asks for the secrets of one purpose, as the variables of one
    /// command: all that are due to the caller, or none. A Session gets
    /// those for the Arena its seat runs in.
    SecretEnv {
        purpose: Purpose,
    },
    /// Sets the value of a secret that is declared.
    SecretSet {
        name: SecretName,
        value: SecretValue,
    },

    /// What a steering action would do. Writes nothing.
    Preview {
        action: Action,
        bead: BeadId,
    },
    /// Does what a preview showed. The token is the text the preview gave.
    Apply {
        token: String,
    },
    /// Why a bead would or would not run.
    ExplainSteering {
        bead: BeadId,
    },
    /// What the rules make of a change, by its number.
    ExplainRule {
        change: ChangeSeq,
    },

    /// Adds a Project and creates its work store.
    ProjectAdd {
        project: ProjectKey,
    },
    /// Writes down what the Slayer declares of a Project that is new to
    /// the factory, each file only where none is, and adds the Project.
    /// With a backlog its old beads come along, as with `ProjectAdopt`.
    ProjectDeclare {
        project: ProjectKey,
        declaration: Declaration,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backlog: Option<Backlog>,
        #[serde(default, skip_serializing_if = "Part::is_all")]
        part: Part,
    },
    /// Copies the beads of an old store into the store of a Project that is
    /// there: every one that did not come over before. Nothing starts by it.
    ProjectAdopt {
        project: ProjectKey,
        backlog: Backlog,
        #[serde(default, skip_serializing_if = "Part::is_all")]
        part: Part,
    },
    ProjectList {},

    /// What the worktree of a seat holds and the remote does not have.
    /// Changes nothing.
    WorktreeShow {
        seat: SeatAddress,
    },
    /// Removes the worktree of a seat with everything in it, also what is
    /// nowhere else. The token is the text `WorktreeShow` gave: it names
    /// what the Slayer saw. Never while the seat has work or a session.
    WorktreeDiscard {
        seat: SeatAddress,
        token: String,
    },

    /// The sessions of the Project, on every Arena a role of it runs in:
    /// what waits for somebody first. For the Slayer who names none, those
    /// of every Project. Changes nothing.
    ///
    /// Every Arena and every session that runs is asked by a program of
    /// its own, and all other requests wait meanwhile. So a client asks
    /// when somebody wants to know, and never on a timer.
    Sessions {},
    /// What one session says and shows. Changes nothing, and is no more to
    /// be asked on a timer than `Sessions`.
    SessionShow {
        session: WhichSession,
    },
    /// Brings a session before the Slayer, in the apps that are connected
    /// to the mux of its Arena. Whether one shows it is an answer and no
    /// error, and nothing about the session is changed. It is for a key
    /// the Slayer just pressed, and never for a timer.
    SessionSwitch {
        session: WhichSession,
        /// What the mux calls the terminal the caller runs in, as the
        /// environment of the caller has it: a hint which app is meant. It
        /// proves nothing, and nothing is decided by it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_from: Option<String>,
    },

    /// The tools the daemon's adapters drive, on every Arena: the version
    /// in use and the one that could be installed. Nothing is run.
    ToolList {},
    /// Runs the acceptance check of the version of a tool in use, on one
    /// Arena or on every Arena that has it. Nothing is changed.
    ToolCheck {
        name: maykr_core::ToolName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arena: Option<maykr_core::ArenaName>,
    },
    /// Brings a tool to the version that could be installed, on one Arena
    /// or on every Arena that has it. The new version is taken into use
    /// only after its check passed, and never while a session runs.
    ToolUpgrade {
        name: maykr_core::ToolName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arena: Option<maykr_core::ArenaName>,
    },

    /// Makes the session the Slayer opened by hand, in a terminal of his
    /// own, the session of the coordinating role's seat of the Project.
    /// From then on the daemon types its pointers into that terminal and
    /// starts no session for the seat. The answer holds the token of the
    /// session. Asked again from the same terminal, it gives a new token
    /// and the one before is dead.
    SeatTake {
        /// Where the caller runs. It says where, not who: who is calling
        /// is in the token, and only the Slayer takes a seat. `None`: the
        /// caller found no terminal around it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<TerminalClaim>,
    },
    /// Gives a seat back that the Slayer filled: one taken by hand, or one
    /// the daemon opened a session for. The token of its session is dead
    /// afterwards. A terminal of the Slayer's is left alone; a session the
    /// daemon opened is ended by it, and the answer says so. A session
    /// leaves its own seat and names none; the Slayer may name any, and
    /// without a name it is the coordinating role's seat of the Project. A
    /// seat he had not filled is left as it is, and the answer says so.
    SeatLeave {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<SeatAddress>,
    },
    /// What the Slayer can have opened in the Project: each role whose role
    /// file lets him, with the harnesses that may run it and what the file
    /// proposes. The coordinating role comes first. Changes nothing and
    /// asks no mux: a surface asks before it offers him the choice.
    Openings {},
    /// Has the daemon open a session of a role of the Project, for the
    /// Slayer to sit at, and brings it before him as `SessionSwitch` does.
    /// It is started through the mux of the role's Arena, as every session
    /// the daemon starts, and holds its seat until he leaves it or it is
    /// gone. A report does not end it. The answer says where it is, and
    /// holds no token. When one is open already nothing is started, and he
    /// is brought to that one.
    SeatOpen {
        /// The coordinating role of the Project: the daemon opens no other
        /// yet.
        role: RoleName,
        /// The harness that is to run it, by the name of its adapter.
        /// `None`: the one the role file names.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        harness: Option<String>,
        /// Whether the checks of that harness are to be off (yolo). `None`:
        /// as the role file proposes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        yolo: Option<bool>,
        /// Whether the Slayer talks with it at its window. `None`: as the
        /// role file proposes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interactive: Option<bool>,
        /// See `SessionSwitch`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_from: Option<String>,
    },
    /// Looks at a path on an Arena, for a repository that shall become a
    /// Project: what is there, and what the daemon proposes for it. Changes
    /// nothing, on the Arena or in the daemon, and runs no program of the
    /// repository. A surface asks before it offers the Slayer the choice.
    OnboardLook {
        /// Absolute, or with `~` for the home on the Arena.
        path: String,
        /// `None`: the first Arena an onboarding session can run in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arena: Option<ArenaName>,
        /// The key the Slayer would give the Project: the answer says
        /// whether it can be used. `None`: the one that is proposed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<ProjectKey>,
    },
    /// Has the daemon open the onboarding session of a checkout, and
    /// brings it before the Slayer as `SessionSwitch` does. The session
    /// holds no seat and gets no token: what it calls the daemon for is the
    /// Slayer's own. No Project comes of the opening. When one is open for
    /// the checkout already nothing is started, and he is brought to that
    /// one.
    OnboardOpen {
        ask: OnboardAsk,
    },
    /// Ends the onboarding session of a key. Nothing of it stays. That
    /// none is open is no error.
    OnboardClose {
        key: ProjectKey,
    },
}

/// What the Slayer chose for an onboarding session. Whatever is left open
/// is what a look at the path proposes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnboardAsk {
    /// Absolute, or with `~` for the home on the Arena.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arena: Option<ArenaName>,
    /// The key the Project is to have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<ProjectKey>,
    /// A remote of the checkout, by its name or by its address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The name of the main line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Whether the beads of the old store come along. `None`: they do
    /// where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_beads: Option<bool>,
    /// See `SeatOpen`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yolo: Option<bool>,
    /// See `SessionSwitch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_from: Option<String>,
}

/// Where a command says it runs: a terminal of the mux, and below what.
///
/// The name alone proves nothing: a program that was started from a
/// terminal keeps the name in its environment wherever it runs later. So
/// the daemon takes the terminal only while one of the processes the
/// caller runs under is the program in front of it, as the mux sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalClaim {
    /// What the mux calls the terminal, as the environment of the caller
    /// has it.
    pub name: String,
    /// The processes the caller runs under, nearest first.
    pub under: Vec<u32>,
}

impl Verb {
    /// The name of every verb, in the order they are declared: the `type`
    /// of its JSON form.
    pub const NAMES: &'static [&'static str] = &[
        "health",
        "challenge",
        "login",
        "logout",
        "logout_everywhere",
        "login_list",
        "home",
        "brief",
        "report",
        "may_work",
        "renew",
        "release",
        "post",
        "reply",
        "inbox",
        "ack",
        "ask",
        "notify",
        "answer",
        "decided",
        "dismiss",
        "show",
        "list",
        "ready",
        "waits",
        "changes",
        "history",
        "briefing",
        "create",
        "update",
        "move",
        "comment",
        "label_add",
        "label_remove",
        "dep_add",
        "dep_remove",
        "assign",
        "close",
        "reopen",
        "land",
        "forge_credential",
        "secret_list",
        "secret_env",
        "secret_set",
        "preview",
        "apply",
        "explain_steering",
        "explain_rule",
        "project_add",
        "project_declare",
        "project_adopt",
        "project_list",
        "worktree_show",
        "worktree_discard",
        "sessions",
        "session_show",
        "session_switch",
        "tool_list",
        "tool_check",
        "tool_upgrade",
        "seat_take",
        "seat_leave",
        "openings",
        "seat_open",
        "onboard_look",
        "onboard_open",
        "onboard_close",
    ];

    pub const fn name(&self) -> &'static str {
        match self {
            Self::Health {} => "health",
            Self::Challenge {} => "challenge",
            Self::Login { .. } => "login",
            Self::Logout {} => "logout",
            Self::LogoutEverywhere {} => "logout_everywhere",
            Self::LoginList {} => "login_list",
            Self::Home {} => "home",
            Self::Brief { .. } => "brief",
            Self::Report { .. } => "report",
            Self::MayWork {} => "may_work",
            Self::Renew { .. } => "renew",
            Self::Release { .. } => "release",
            Self::Post { .. } => "post",
            Self::Reply { .. } => "reply",
            Self::Inbox {} => "inbox",
            Self::Ack { .. } => "ack",
            Self::Ask { .. } => "ask",
            Self::Notify { .. } => "notify",
            Self::Answer { .. } => "answer",
            Self::Decided { .. } => "decided",
            Self::Dismiss { .. } => "dismiss",
            Self::Show { .. } => "show",
            Self::List { .. } => "list",
            Self::Ready { .. } => "ready",
            Self::Waits { .. } => "waits",
            Self::Changes { .. } => "changes",
            Self::History { .. } => "history",
            Self::Briefing {} => "briefing",
            Self::Create { .. } => "create",
            Self::Update { .. } => "update",
            Self::Move { .. } => "move",
            Self::Comment { .. } => "comment",
            Self::LabelAdd { .. } => "label_add",
            Self::LabelRemove { .. } => "label_remove",
            Self::DepAdd { .. } => "dep_add",
            Self::DepRemove { .. } => "dep_remove",
            Self::Assign { .. } => "assign",
            Self::Close { .. } => "close",
            Self::Reopen { .. } => "reopen",
            Self::Land { .. } => "land",
            Self::ForgeCredential { .. } => "forge_credential",
            Self::SecretList {} => "secret_list",
            Self::SecretEnv { .. } => "secret_env",
            Self::SecretSet { .. } => "secret_set",
            Self::Preview { .. } => "preview",
            Self::Apply { .. } => "apply",
            Self::ExplainSteering { .. } => "explain_steering",
            Self::ExplainRule { .. } => "explain_rule",
            Self::ProjectAdd { .. } => "project_add",
            Self::ProjectDeclare { .. } => "project_declare",
            Self::ProjectAdopt { .. } => "project_adopt",
            Self::ProjectList {} => "project_list",
            Self::WorktreeShow { .. } => "worktree_show",
            Self::WorktreeDiscard { .. } => "worktree_discard",
            Self::Sessions {} => "sessions",
            Self::SessionShow { .. } => "session_show",
            Self::SessionSwitch { .. } => "session_switch",
            Self::ToolList {} => "tool_list",
            Self::ToolCheck { .. } => "tool_check",
            Self::ToolUpgrade { .. } => "tool_upgrade",
            Self::SeatTake { .. } => "seat_take",
            Self::SeatLeave { .. } => "seat_leave",
            Self::Openings {} => "openings",
            Self::SeatOpen { .. } => "seat_open",
            Self::OnboardLook { .. } => "onboard_look",
            Self::OnboardOpen { .. } => "onboard_open",
            Self::OnboardClose { .. } => "onboard_close",
        }
    }

    /// Whether the verb may change what the daemon holds: the work, the
    /// ledger or a token. After such a request the daemon looks at the
    /// Project at once and does not wait for its clock. Every verb is
    /// named: a new one must say which it is.
    pub const fn writes(&self) -> bool {
        match self {
            Self::Health {}
            | Self::Challenge {}
            | Self::Login { .. }
            | Self::Logout {}
            | Self::LogoutEverywhere {}
            | Self::LoginList {}
            | Self::Home {}
            | Self::MayWork {}
            | Self::ForgeCredential { .. }
            | Self::SecretList {}
            | Self::SecretEnv { .. }
            | Self::SecretSet { .. }
            | Self::Inbox {}
            | Self::Show { .. }
            | Self::List { .. }
            | Self::Ready { .. }
            | Self::Waits { .. }
            | Self::Changes { .. }
            | Self::History { .. }
            | Self::Briefing {}
            | Self::Preview { .. }
            | Self::ExplainSteering { .. }
            | Self::ExplainRule { .. }
            | Self::ProjectList {}
            | Self::WorktreeShow { .. }
            | Self::Sessions {}
            | Self::SessionShow { .. }
            | Self::SessionSwitch { .. }
            | Self::OnboardLook { .. }
            | Self::ToolList {}
            | Self::ToolCheck { .. }
            | Self::ToolUpgrade { .. }
            | Self::Openings {} => false,
            Self::Brief { .. }
            | Self::Report { .. }
            | Self::Renew { .. }
            | Self::Release { .. }
            | Self::Ack { .. }
            | Self::Ask { .. }
            | Self::Notify { .. }
            | Self::Answer { .. }
            | Self::Decided { .. }
            | Self::Dismiss { .. }
            | Self::Apply { .. }
            | Self::ProjectAdd { .. }
            | Self::ProjectDeclare { .. }
            | Self::ProjectAdopt { .. }
            | Self::WorktreeDiscard { .. }
            | Self::Post { .. }
            | Self::Reply { .. }
            | Self::Create { .. }
            | Self::Update { .. }
            | Self::Move { .. }
            | Self::Comment { .. }
            | Self::LabelAdd { .. }
            | Self::LabelRemove { .. }
            | Self::DepAdd { .. }
            | Self::DepRemove { .. }
            | Self::Assign { .. }
            | Self::Close { .. }
            | Self::Reopen { .. }
            | Self::Land { .. }
            | Self::SeatTake { .. }
            | Self::SeatLeave { .. }
            | Self::SeatOpen { .. }
            | Self::OnboardOpen { .. }
            | Self::OnboardClose { .. } => true,
        }
    }

    /// Who may call the verb.
    pub const fn who(&self) -> Who {
        match self {
            Self::Health {} | Self::Challenge {} | Self::Login { .. } => Who::Anyone,
            Self::Brief { .. }
            | Self::Report { .. }
            | Self::MayWork {}
            | Self::Renew { .. }
            | Self::Release { .. }
            | Self::Ack { .. }
            | Self::Decided { .. }
            | Self::Ask { .. }
            | Self::Notify { .. }
            | Self::ForgeCredential { .. } => Who::Seat,
            Self::LogoutEverywhere {}
            | Self::LoginList {}
            | Self::Answer { .. }
            | Self::Dismiss { .. }
            | Self::SecretSet { .. }
            | Self::Preview { .. }
            | Self::Apply { .. }
            | Self::ProjectAdd { .. }
            | Self::ProjectDeclare { .. }
            | Self::ProjectAdopt { .. }
            | Self::WorktreeShow { .. }
            | Self::WorktreeDiscard { .. }
            | Self::ToolCheck { .. }
            | Self::ToolUpgrade { .. }
            | Self::SessionSwitch { .. }
            | Self::SeatTake { .. }
            | Self::Openings {}
            | Self::SeatOpen { .. }
            | Self::OnboardLook { .. }
            | Self::OnboardOpen { .. }
            | Self::OnboardClose { .. } => Who::Slayer,
            Self::Logout {}
            | Self::Home {}
            | Self::Post { .. }
            | Self::Reply { .. }
            | Self::Inbox {}
            | Self::Show { .. }
            | Self::List { .. }
            | Self::Ready { .. }
            | Self::Waits { .. }
            | Self::Changes { .. }
            | Self::History { .. }
            | Self::Briefing {}
            | Self::Create { .. }
            | Self::Update { .. }
            | Self::Move { .. }
            | Self::Comment { .. }
            | Self::LabelAdd { .. }
            | Self::LabelRemove { .. }
            | Self::DepAdd { .. }
            | Self::DepRemove { .. }
            | Self::Assign { .. }
            | Self::Close { .. }
            | Self::Reopen { .. }
            | Self::Land { .. }
            | Self::SecretList {}
            | Self::SecretEnv { .. }
            | Self::ExplainSteering { .. }
            | Self::ExplainRule { .. }
            | Self::ProjectList {}
            | Self::Sessions {}
            | Self::SessionShow { .. }
            | Self::ToolList {}
            | Self::SeatLeave { .. } => Who::Known,
        }
    }
}
