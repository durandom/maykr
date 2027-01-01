//! The API: the one way in for every CLI and HUD, with proof of identity.
//!
//! A request, the credentials it came with and the time go in; a response
//! comes out. The dispatcher holds no clock and names no backend. Who is
//! calling is decided here and nowhere else: from the token, by the token
//! store, and without a token from the way the daemon's listener says the
//! call came; never from anything the client says about itself. See
//! `MANIFEST.md`, "Identities".

mod adopt;
mod answer;
mod api;
pub mod bounds;
mod identity;
mod mint;
mod projects;
mod request;
mod response;
mod seating;
mod steady;
pub mod wire;

/// What this build says it is, for every program of the workspace that says
/// it: the daemon and its clients. A release for another host is told apart by
/// it, so `scripts/release.sh` gives every one a version of its own.
pub const VERSION: &str = match option_env!("MAYKR_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

pub use answer::{Answer, Hint, MAX_HINTS};
pub use api::{Api, BRIEFING, Beat, Beaten, Settings, Trust};
pub use bounds::{
    ASK, AWAY, BEAT, CHANGES, CLIENT_WAIT, ENDED_THERE, FILE_CALL, JOB, ONE_CALL, STORE_CALL,
};
pub use identity::{
    CameFrom, Credentials, DEAD_KEPT, Grant, Login, Lookup, Minted, ProofError, SessionGrant,
    SlayerProof, TokenError, Tokens, USED_STEP,
};
pub use mint::Minting;
pub use projects::{
    Added, ByHand, Declaration, MayOpen, OnboardParts, Parts, Placed, ProjectError, Projects,
    holds_credential, secret_in, without_secret,
};
pub use request::{OnboardAsk, Part, Request, Since, TerminalClaim, Verb, WhichSession, Who};
pub use response::{
    AdoptedView, AffectedView, ApiError, BeadRow, BeadView, BriefView, BriefingView, CommentView,
    EffectiveView, EntryView, ErrorCode, Home, InboxView, LoginView, LoneCommitView, MailView,
    OpeningView, OwnerView, PreviewView, ProjectProblem, Reply, Response, RuleView, RulesView,
    SeatOpenedView, SeatTakenView, ShownView, StaysOpen, SteeringView, SummonView, SwitchedView,
    WaitView, WorktreeView,
};
pub use seating::Seating;
pub use wire::{Envelope, InMemory, Transport, TransportError};

// The keys of the tools a Session calls.
mod secrets;

pub use secrets::{SecretValue, SecretView};

// The tools the adapters drive.
pub use response::{CheckCaseView, RunningView, ToolCheckView, ToolUpgradeView, ToolView};

// The sessions, as whoever looks at them sees them.
pub use response::{ArenaRow, KnownView, ScreenView, SessionRow, ToldView};

// A repository that shall become a Project.
pub use response::{OnboardLookView, OnboardOpenedView};
