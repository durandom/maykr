//! The dispatcher: a request, who hands it in, the time, and a response.

use std::collections::BTreeMap;
use std::time::Duration;

use maykr_core::harness::Choice;
use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::steering::{
    Guarded, PreviewToken, SteeringError, is_reserved_label, is_reserved_metadata,
};
use maykr_core::{
    Actor, BY_HAND, Backlog, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore,
    BeadUpdate, ChangeKind, ChangeSeq, ForgeTokenError, ForgeTokens, InboxKind, Ledger,
    LedgerState, Mux, NewBead, OPENED, ProjectKey, Repository, RoleName, SeatAddress, Seated,
    Secret, SessionId, SessionState, SummonId, TerminalError, Timestamp, WorktreeError, field,
    tier,
};
use maykr_engine::{
    BriefError, Config, DiscardError, Engine, EngineError, NoWork, Opened, Pumped, SeatError,
    Ticked, stop_session,
};

use crate::adopt;
use crate::identity::{
    CameFrom, Credentials, Grant, Lookup, SessionGrant, SlayerProof, TokenError, Tokens,
};
use crate::mint::Minting;
use crate::projects::{Added, MayOpen, ProjectError, Projects};
use crate::request::{Part, Request, TerminalClaim, Verb, Who};
use crate::response::{
    AdoptedView, ApiError, BeadRow, BeadView, BriefView, BriefingView, ErrorCode, Home, InboxView,
    LoginView, LoneCommitView, MailView, OpeningView, PreviewView, Reply, Response, RulesView,
    SeatOpenedView, SeatTakenView, ShownView, StaysOpen, SteeringView, SummonView, WaitView,
    WorktreeView,
};
use crate::seating::Seating;
use crate::steady::Steady;

/// The metadata entry of the tracker bead that holds the Briefing.
pub const BRIEFING: &str = "briefing";

/// What the daemon configures about its API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// What the health verb names as the version of the daemon.
    pub version: String,
    /// How long a challenge may wait for its signature.
    pub challenge: Duration,
    /// Who a call without a token is.
    pub trust: Trust,
}

/// Who a call without a token is.
///
/// A token is what it stands for under both: a session is its seat, a
/// login is the Slayer, and a dead or an unknown token is nobody.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Trust {
    /// Nobody. The Slayer is whoever logged in with the Slayer's key.
    #[default]
    Login,
    /// The Slayer, as it was in vega 1.0, when it came by the socket in
    /// the daemon's home (`CameFrom::Socket`): that socket is its user's
    /// alone. That keeps an agent from steering by accident, since its
    /// session hands it a token, and keeps nobody out of that user's
    /// sessions who means to get in. Over the network it is nobody, as
    /// under `Login`: the host is trusted, and no other.
    None,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: crate::VERSION.to_owned(),
            challenge: Duration::from_secs(120),
            trust: Trust::default(),
        }
    }
}

/// The API of the daemon, over the Projects, the token store and the proof
/// of the Slayer.
///
/// It is handed the time and keeps nothing in memory between two requests
/// that an answer depends on: built anew over the same three, it answers as
/// before.
#[derive(Debug)]
pub struct Api<P, T, V> {
    /// The tools the adapters drive. None, unless `with_tools` named them.
    tools: maykr_engine::Tools,
    projects: P,
    tokens: T,
    proof: V,
    settings: Settings,
    /// The mint of forge tokens on this host, when it has one.
    forge_tokens: Option<Box<dyn ForgeTokens>>,
    /// The secrets of this daemon, when it keeps any.
    secrets: Option<Box<dyn maykr_core::Secrets>>,
    /// How long a beat goes on. Without it, until everything is done.
    pace: Option<maykr_engine::Pace>,
    /// Where the last beat of a Project stopped because its time was over.
    /// Lost with the process, and nothing is lost with it.
    stopped: BTreeMap<ProjectKey, Stopped>,
    /// By what a jump of the clock is told from time that has passed.
    steady: Option<Steady>,
    /// The upgrade of a tool that is under way, in pieces.
    upgrading: Option<Upgrading>,
}

/// What a beat had no time for.
#[derive(Debug, Default)]
struct Stopped {
    /// The pump or the tick was not through.
    engine: bool,
    /// Where the tick goes on.
    tick: Option<maykr_engine::Cut>,
    /// What is done beside the engine was not come to, or not through.
    beside: bool,
    /// The session the sweep goes on with.
    sweep: Option<SessionId>,
}

impl Stopped {
    const fn anything(&self) -> bool {
        self.engine || self.beside
    }
}

/// Who the daemon found behind a token.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Caller {
    Slayer { token: String },
    Seat { token: String, grant: SessionGrant },
}

impl Caller {
    /// The actor of every write the caller makes. This is the one place an
    /// actor comes from.
    fn actor(&self) -> Actor {
        match self {
            Self::Slayer { .. } => Actor::Slayer,
            Self::Seat { grant, .. } => Actor::Seat {
                seat: grant.seat.clone(),
                session: Some(grant.session.clone()),
            },
        }
    }

    fn token(&self) -> &str {
        match self {
            Self::Slayer { token, .. } | Self::Seat { token, .. } => token,
        }
    }
}

/// What one Project did at a tick of the daemon's clock: its pump and its
/// tick, or why neither ran.
pub type Beaten = Result<(Pumped, Ticked), ApiError>;

/// What a tick of the daemon's clock did, per Project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beat {
    pub projects: Vec<(ProjectKey, Beaten)>,
    /// How many session tokens died because their session is gone.
    pub tokens_killed: u32,
}

type EngineOf<'a, P, T> = Engine<
    <P as Projects>::Store,
    Minting<'a, Seating<<P as Projects>::Mux>, T>,
    <P as Projects>::Ledger,
    <P as Projects>::Gate,
    <P as Projects>::Forge,
>;

/// One Project, opened for one request.
struct Shop<'a, P: Projects, T> {
    project: ProjectKey,
    engine: EngineOf<'a, P, T>,
    rules: RuleSet,
    config: Config,
    /// The ledger as it was when the Project was opened.
    ledger: Option<LedgerState>,
}

fn open<'a, P: Projects, T: Tokens>(
    projects: &P,
    tokens: &'a mut T,
    project: &ProjectKey,
) -> Result<Shop<'a, P, T>, ApiError> {
    let parts = projects.open(project)?;
    let ledger = parts.ledger.load().ok();
    let (rules, config) = (parts.rules.clone(), parts.config.clone());
    let mux = seating(projects, project, parts.mux, ledger.as_ref());
    let engine = Engine::new(
        Guarded::new(parts.store, parts.steering),
        Minting::new(mux, tokens),
        parts.ledger,
        (parts.gate, parts.forge),
        parts.rules,
        parts.config,
    );
    let engine = engine.map_err(|error| {
        let message = format!("the configuration of project {project} is refused: {error}");
        ApiError::new(ErrorCode::Unavailable, message)
    })?;
    Ok(Shop {
        project: project.clone(),
        engine,
        rules,
        config,
        ledger,
    })
}

/// The mux of a Project with the seats in it that the Slayer took by hand,
/// as the ledger holds them now. The terminals are asked for only when a
/// seat is taken by hand: a session the daemon opened needs none.
fn seating<P: Projects>(
    projects: &P,
    project: &ProjectKey,
    mux: P::Mux,
    ledger: Option<&LedgerState>,
) -> Seating<P::Mux> {
    let by_hand = |ledger: &LedgerState| {
        let mut seated = ledger.seated.values();
        seated.any(|seated| seated.terminal.is_some())
    };
    let taken = ledger.is_some_and(by_hand);
    let by_hand = taken.then(|| projects.by_hand(project)).flatten();
    Seating::new(mux, by_hand.map(|by_hand| by_hand.terminals), ledger)
}

fn later(at: Timestamp, by: Duration) -> Timestamp {
    let by = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
    Timestamp::from_unix_millis(at.unix_millis().saturating_add(by))
}

/// Whether the time for one job is over.
fn is_over(pace: Option<&maykr_engine::Pace>) -> bool {
    pace.is_some_and(|pace| (pace.elapsed)() >= pace.beat)
}

/// What the Slayer has to hear of an upgrade that was begun and failed.
/// `None`: it went well, or it was not begun and nothing was changed.
fn went_wrong(upgrade: &ToolUpgradeView) -> Option<String> {
    if !matches!(
        upgrade.outcome.as_str(),
        "check_failed" | "backup_failed" | "failed"
    ) {
        return None;
    }
    let cases = upgrade.failed.iter().map(|case| case.name.clone());
    let why: Vec<String> = upgrade.reason.iter().cloned().chain(cases).collect();
    Some(format!(
        "The tool {} on {} was not upgraded ({}): {}. The version before stays in use, and the \
         work with it.",
        upgrade.name,
        upgrade.arena,
        upgrade.outcome,
        why.join("; ")
    ))
}

/// The longest name of a device that is kept, in characters.
const DEVICE_MAX: usize = 64;

/// What a device calls itself, as it is kept: one line of plain text.
fn label(device: &str) -> String {
    let plain: String = device.chars().filter(|c| !c.is_control()).collect();
    let short: String = plain.trim().chars().take(DEVICE_MAX).collect();
    if short.is_empty() {
        return "a device without a name".to_owned();
    }
    short
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn cut<V>(mut all: Vec<V>, limit: Option<u32>) -> (u32, Vec<V>) {
    let total = count(all.len());
    if let Some(limit) = limit {
        all.truncate(limit as usize);
    }
    (total, all)
}

fn refuse<V>(code: ErrorCode, message: impl Into<String>) -> Result<V, ApiError> {
    Err(ApiError::new(code, message))
}

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    pub fn new(projects: P, tokens: T, proof: V, settings: Settings) -> Self {
        Self {
            tools: maykr_engine::Tools::new(),
            projects,
            tokens,
            proof,
            settings,
            forge_tokens: None,
            secrets: None,
            pace: None,
            stopped: BTreeMap::new(),
            steady: None,
            upgrading: None,
        }
    }

    /// The same API with a mint of forge tokens. Without one no session
    /// gets a token for the forge.
    #[must_use]
    pub fn with_forge_tokens(mut self, mint: Box<dyn ForgeTokens>) -> Self {
        self.forge_tokens = Some(mint);
        self
    }

    /// Answers one request. `credentials` is what the client handed in and
    /// `now` the time of the daemon's clock.
    pub fn handle(
        &mut self,
        request: &Request,
        credentials: &Credentials,
        now: Timestamp,
    ) -> Response {
        match self.dispatch(request, credentials, now) {
            Ok(reply) => Response::Done(reply),
            Err(error) => Response::Refused(error),
        }
    }

    /// Who is calling. A token nobody issued and a dead token are nobody:
    /// never the Slayer and never a seat. So is no token, unless the
    /// daemon is set to trust its host (`Trust::None`) and the call came
    /// by its own socket: then it is the Slayer.
    fn identify(&self, credentials: &Credentials) -> Result<Caller, ApiError> {
        let Some(token) = &credentials.token else {
            return match (self.settings.trust, credentials.from) {
                // No login stands behind this Slayer: the empty text is
                // no token of any store, so a note that it was used and a
                // logout with it change nothing.
                (Trust::None, CameFrom::Socket) => Ok(Caller::Slayer {
                    token: String::new(),
                }),
                (Trust::Login, _) | (Trust::None, CameFrom::Network) => {
                    refuse(ErrorCode::NoToken, "the request came without a token")
                }
            };
        };
        let dead = || {
            let message = "the token is dead: its session has ended";
            refuse(ErrorCode::DeadToken, message)
        };
        match self.tokens.lookup(token)? {
            Lookup::Unknown => refuse(
                ErrorCode::UnknownToken,
                "the daemon never issued this token",
            ),
            Lookup::Dead => dead(),
            // The Slayer's login has no end of its own: it lasts until
            // the token is given back.
            Lookup::Live(Grant::Slayer) => Ok(Caller::Slayer {
                token: token.clone(),
            }),
            Lookup::Live(Grant::Session(grant)) => Ok(Caller::Seat {
                token: token.clone(),
                grant,
            }),
        }
    }

    fn dispatch(
        &mut self,
        request: &Request,
        credentials: &Credentials,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let verb = &request.verb;
        // The three verbs nobody needs to be anybody for.
        match verb {
            Verb::Health {} => {
                let version = self.settings.version.clone();
                return Ok(Reply::Health { version });
            }
            Verb::Challenge {} => {
                let until = later(now, self.settings.challenge);
                let challenge = self.tokens.challenge(until)?;
                return Ok(Reply::Challenge { challenge, until });
            }
            Verb::Login {
                challenge,
                proof,
                device,
            } => {
                let device = device.as_deref().unwrap_or_default();
                return self.login(challenge, proof, device, now);
            }
            _ => {}
        }
        // Everything else: first who, then what.
        let caller = self.identify(credentials)?;
        if let Caller::Slayer { token } = &caller {
            // A note for the list of the logins. That it cannot be made
            // refuses nobody.
            let _ = self.tokens.used(token, now);
        }
        match (verb.who(), &caller) {
            (Who::Slayer, Caller::Seat { grant, .. }) => {
                let message = format!(
                    "only the Slayer may {}; {} may not",
                    verb.name(),
                    grant.seat
                );
                return refuse(ErrorCode::NotSlayer, message);
            }
            (Who::Seat, Caller::Slayer { .. }) => {
                let message = format!("only a session in its seat may {}", verb.name());
                return refuse(ErrorCode::NotASeat, message);
            }
            _ => {}
        }
        self.closed_to(verb)?;
        match verb {
            Verb::Logout {} => {
                self.tokens.kill(caller.token())?;
                Ok(Reply::LoggedOut)
            }
            Verb::LogoutEverywhere {} => Ok(Reply::LoggedOutEverywhere {
                logins: self.tokens.end_logins()?,
            }),
            Verb::LoginList {} => {
                let logins = self.tokens.logins(caller.token())?;
                Ok(Reply::Logins {
                    logins: logins.into_iter().map(LoginView::from).collect(),
                })
            }
            Verb::Home {} => self.home(&caller),
            Verb::ToolList {} => Ok(Reply::Tools {
                tools: self.tools.list().into_iter().map(ToolView::new).collect(),
            }),
            Verb::ToolCheck { name, arena } => {
                let checks = self.tools.check(name, arena.as_ref()).map_err(no_tool)?;
                Ok(Reply::ToolChecks {
                    checks: checks.into_iter().map(ToolCheckView::new).collect(),
                })
            }
            Verb::ToolUpgrade { name, arena } => {
                let begun = self.tools.begin(name, arena.as_ref());
                self.upgrading = Some(begun.map_err(no_tool)?);
                loop {
                    if let Some(response) = self.upgrade_piece(now) {
                        return response.into_result();
                    }
                }
            }
            Verb::ProjectList {} => Ok(Reply::Projects {
                projects: self.projects.list()?,
            }),
            Verb::ProjectAdd { project } => self.project_add(project, &caller, now),
            Verb::ProjectDeclare {
                project,
                declaration,
                backlog,
                part,
            } => {
                if let Some(why) = declaration.wrong() {
                    return refuse(ErrorCode::BadRequest, why);
                }
                let files = self.projects.declare(project, declaration)?;
                match self.project_add(project, &caller, now) {
                    Ok(Reply::ProjectAdded {
                        project,
                        created,
                        tracker,
                    }) => {
                        let old = backlog.as_ref();
                        let adopted =
                            old.map(|old| self.project_adopt(&project, old, part, true, now));
                        Ok(Reply::ProjectDeclared {
                            project,
                            created,
                            tracker,
                            files,
                            adopted: adopted.transpose()?,
                            left_out: old.map_or_else(Vec::new, |old| old.left_out.clone()),
                        })
                    }
                    Ok(other) => Ok(other),
                    Err(error) => {
                        // What was declared may be why: it is not kept
                        // for the next try.
                        self.projects.undeclare(project, &files);
                        Err(error)
                    }
                }
            }
            Verb::ProjectAdopt {
                project,
                backlog,
                part,
            } => Ok(Reply::ProjectAdopted {
                project: project.clone(),
                adopted: self.project_adopt(project, backlog, part, false, now)?,
                left_out: backlog.left_out.clone(),
            }),
            Verb::WorktreeShow { seat } => self.worktree(seat, None),
            Verb::WorktreeDiscard { seat, token } => self.worktree(seat, Some(token)),
            Verb::SeatTake { terminal } => {
                let project = self.project_of(request, &caller)?;
                self.seat_take(&project, terminal.as_ref(), now)
            }
            Verb::SeatLeave { seat } => self.seat_leave(request, &caller, seat.as_ref(), now),
            Verb::Openings {} => {
                let project = self.project_of(request, &caller)?;
                self.openings(&project)
            }
            Verb::SeatOpen {
                role,
                harness,
                yolo,
                interactive,
                asked_from,
            } => {
                let project = self.project_of(request, &caller)?;
                let harness = harness.as_deref();
                let how = (harness, *yolo, *interactive);
                self.seat_open(&project, role, how, asked_from.as_deref(), now)
            }
            Verb::OnboardLook { path, arena, key } => {
                self.onboard_look(path, arena.as_ref(), key.as_ref())
            }
            Verb::OnboardOpen { ask } => self.onboard_open(ask, now),
            Verb::OnboardClose { key } => self.onboard_close(key, now),
            Verb::Sessions {} => self.sessions(request, &caller, now),
            Verb::SessionShow { session } => self.session_show(request, session, &caller, now),
            Verb::SessionSwitch {
                session,
                asked_from,
            } => self.session_switch(request, session, asked_from.as_deref(), &caller),
            Verb::ForgeCredential { repository } => {
                let project = self.project_of(request, &caller)?;
                let own = self.projects.acts_as_slayer(&project);
                if let (Caller::Seat { grant, .. }, Some(role)) = (&caller, own)
                    && grant.seat.role == role
                {
                    let message = format!(
                        "the {role} works with the login of the Slayer that git has on its host \
                         and gets no forge token. This Session was started before that was so: \
                         end it with `maykr report`, and one that is started anew has the login"
                    );
                    return refuse(ErrorCode::NoCredential, message);
                }
                self.forge_credential(&project, repository, now)
            }
            Verb::SecretList {} => self.secret_list(&caller),
            Verb::SecretEnv { purpose } => self.secret_env(&caller, purpose),
            Verb::SecretSet { name, value } => self.secret_set(name, value, now),
            Verb::Inbox {}
                if request.project.is_none() && matches!(caller, Caller::Slayer { .. }) =>
            {
                let mut items = Vec::new();
                for project in self.projects.list()? {
                    let shop = open(&self.projects, &mut self.tokens, &project)?;
                    let found = shop.engine.inbox_slayer()?;
                    items.extend(found.into_iter().map(|item| InboxView::new(&project, item)));
                }
                Ok(Reply::Inbox { items })
            }
            Verb::History {
                bead,
                who,
                since,
                limit,
            } => {
                let projects = match &caller {
                    Caller::Slayer { .. } if request.project.is_none() => self.projects.list()?,
                    _ => vec![self.project_of(request, &caller)?],
                };
                let wanted = history::Wanted {
                    bead: bead.as_ref(),
                    who: who.as_ref(),
                    since: since.map(|since| since.moment(now)),
                };
                self.history(&projects, &wanted, *limit)
            }
            _ => {
                let project = self.project_of(request, &caller)?;
                let mut shop = open(&self.projects, &mut self.tokens, &project)?;
                let seated = seated(&shop, &caller);
                let reply = in_project(&mut shop, verb, &caller, now)?;
                drop(shop);
                // The session ends with its report: its token is dead. Its
                // program is stopped by a later beat, when this answer has
                // reached it. A session the Slayer sits at stays: it ends
                // when he leaves the seat.
                if let (Verb::Report { .. }, Caller::Seat { token, .. }) = (verb, &caller)
                    && !seated
                {
                    self.tokens.kill(token)?;
                }
                Ok(reply)
            }
        }
    }

    /// The second step of the Slayer's proof. The challenge is good once,
    /// whatever comes of the proof.
    fn login(
        &mut self,
        challenge: &str,
        proof: &str,
        device: &str,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        if !self.tokens.redeem(challenge, now)? {
            let message = "the challenge is not one the daemon is waiting for: ask for a new one";
            return refuse(ErrorCode::BadProof, message);
        }
        let proven = self
            .proof
            .verify(challenge, proof)
            .map_err(|error| ApiError::new(ErrorCode::Unavailable, error.to_string()))?;
        if !proven {
            let message = "the proof is not a signature of the challenge by an allowed signer";
            return refuse(ErrorCode::BadProof, message);
        }
        let token = self.tokens.mint_slayer(&label(device), now)?;
        Ok(Reply::Session { token })
    }

    /// Mints a forge token for a repository of a Project. Which repository
    /// a Project may write to is for the mint to say: the caller only
    /// names what `git` asked it for. Nothing is kept and nothing is
    /// written; every call mints anew.
    fn forge_credential(
        &mut self,
        project: &ProjectKey,
        repository: &Repository,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let Some(mint) = &mut self.forge_tokens else {
            let message = "this daemon mints no forge tokens";
            return refuse(ErrorCode::Unavailable, message);
        };
        match mint.mint(project, repository, now) {
            Ok(token) => Ok(Reply::ForgeCredential {
                repository: repository.clone(),
                username: token.username,
                secret: token.secret,
                expires: token.expires,
            }),
            Err(error @ ForgeTokenError::NotAllowed { .. }) => {
                let message = format!(
                    "{error}. A session writes to the repository of its project alone: push the \
                     branch of your worktree to `origin`"
                );
                refuse(ErrorCode::NoCredential, message)
            }
            Err(error @ ForgeTokenError::Unavailable { .. }) => {
                refuse(ErrorCode::Unavailable, error.to_string())
            }
        }
    }

    fn home(&mut self, caller: &Caller) -> Result<Reply, ApiError> {
        let projects = self.projects.list()?;
        let mut home = Home {
            actor: caller.actor(),
            summon: None,
            projects: projects.clone(),
            mail: None,
            inbox: None,
        };
        match caller {
            Caller::Seat { grant, .. } => {
                home.summon = Some(grant.summon.clone());
                home.projects = vec![grant.seat.project.clone()];
                let shop = open(&self.projects, &mut self.tokens, &grant.seat.project)?;
                home.mail = Some(count(shop.engine.inbox(&grant.seat)?.len()));
            }
            Caller::Slayer { .. } => {
                let mut waiting = 0;
                for project in &projects {
                    let shop = open(&self.projects, &mut self.tokens, project)?;
                    waiting += shop.engine.inbox_slayer()?.len();
                }
                home.inbox = Some(count(waiting));
            }
        }
        Ok(Reply::Home(Box::new(home)))
    }

    fn project_add(
        &mut self,
        project: &ProjectKey,
        caller: &Caller,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let created = self.projects.add(project)? == Added::New;
        let mut shop = open(&self.projects, &mut self.tokens, project)?;
        // A Project has one tracker bead: mail without a subject and the
        // Briefing live there. Added again after a crash, it is still one.
        let tracker = match tracker(shop.engine.store())? {
            Some(tracker) => tracker,
            None => {
                let new = NewBead::new(BeadKind::Tracker, project.as_str());
                shop.engine.store_mut().create(&caller.actor(), new, now)?
            }
        };
        Ok(Reply::ProjectAdded {
            project: project.clone(),
            created,
            tracker,
        })
    }

    /// Copies old beads into the store of a Project and says on its tracker
    /// what came of it, unless another piece follows. `added`: the same request added the Project. It
    /// stays, whatever comes of its old beads, and the error says so.
    fn project_adopt(
        &mut self,
        project: &ProjectKey,
        backlog: &Backlog,
        part: &Part,
        added: bool,
        now: Timestamp,
    ) -> Result<AdoptedView, ApiError> {
        let mut shop = open(&self.projects, &mut self.tokens, project)?;
        let store = shop.engine.store_mut();
        let Some(tracker) = tracker(store)? else {
            return Err(EngineError::NoTracker.into());
        };
        let adopted = adopt::bring(store, backlog, now).map_err(|error| {
            let mut error = ApiError::from(error);
            if added {
                error.message = format!(
                    "project {project} is there, but its old beads are not, or not all of them: \
                     {}. Bring them with `maykr project adopt {project} <file>`, or run the same \
                     command again",
                    error.message
                );
            }
            error
        })?;
        let all = match part {
            Part::Piece => return Ok(adopted),
            Part::All => adopted.clone(),
            Part::Last { before } => before.clone().and(adopted.clone()),
        };
        adopt::tell(store, &tracker, &all, &backlog.left_out, now)?;
        Ok(adopted)
    }

    /// The Project a request is about. A session is in the Project of its
    /// seat and in no other; the Slayer names one, unless there is only one.
    fn project_of(&self, request: &Request, caller: &Caller) -> Result<ProjectKey, ApiError> {
        match caller {
            Caller::Seat { grant, .. } => {
                let own = &grant.seat.project;
                match &request.project {
                    Some(other) if other != own => {
                        let message = format!("the seat {} is in project {own}", grant.seat);
                        refuse(ErrorCode::OtherProject, message)
                    }
                    _ => Ok(own.clone()),
                }
            }
            Caller::Slayer { .. } => {
                let known = self.projects.list()?;
                match &request.project {
                    Some(project) if known.contains(project) => Ok(project.clone()),
                    Some(project) => {
                        let message = format!("there is no project {project}");
                        refuse(ErrorCode::NoProject, message)
                    }
                    None => match &known[..] {
                        [only] => Ok(only.clone()),
                        [] => refuse(ErrorCode::NoProject, "there is no project yet"),
                        many => {
                            let names: Vec<&str> = many.iter().map(ProjectKey::as_str).collect();
                            let message = format!("name the project: one of {}", names.join(", "));
                            refuse(ErrorCode::ProjectRequired, message)
                        }
                    },
                }
            }
        }
    }

    /// Makes the session in the terminal the caller runs in the session of
    /// the coordinating role's seat of a Project.
    ///
    /// The terminal is looked for in the Arena of that role, by the name
    /// the caller gives, and is taken only while the caller runs below the
    /// program in front of it. A terminal holds one seat, over all
    /// Projects; one that cannot be opened stands in the way only while a
    /// seat of it is taken by hand. The token is minted before the ledger is
    /// written, and is dead again when the seat is not taken after all.
    fn seat_take(
        &mut self,
        project: &ProjectKey,
        claim: Option<&TerminalClaim>,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let Some(claim) = claim else {
            let message = "the command runs in no terminal of the mux: start a session in one \
                           and take the seat from there";
            return refuse(ErrorCode::NoTerminal, message);
        };
        let parts = self.projects.open(project)?;
        let seat = SeatAddress {
            role: parts.rules.coordinator().clone(),
            project: project.clone(),
            bead: None,
        };
        let Some(arena) = parts.config.roles.get(&seat.role).map(|role| &role.arena) else {
            return refuse(ErrorCode::NoSeat, format!("there is no seat {seat}"));
        };
        let Some(by_hand) = self.projects.by_hand(project) else {
            let message = "this daemon has no hand on a terminal it did not start";
            return refuse(ErrorCode::NoTerminal, message);
        };
        let found = by_hand.terminals.find(arena, &claim.name, &claim.under);
        let Some(terminal) = found.map_err(not_asked)? else {
            let message = format!(
                "the arena {arena} has no terminal {:?} with a program in front that the command \
                 runs under: take the seat from the session you opened there",
                claim.name
            );
            return refuse(ErrorCode::NoTerminal, message);
        };
        // A terminal holds one seat, over all Projects: the ledger of each
        // says which seats are taken.
        for other in self.projects.list()? {
            let ledger = match self.projects.open(&other) {
                Ok(parts) => parts.ledger.load().map_err(EngineError::Ledger)?,
                // Its ledger cannot be asked. That counts only while a seat
                // of it is taken by hand, and then a token says so.
                Err(error) => match self.by_hand_in(&other)? {
                    Some(taken) => {
                        let message = format!(
                            "nobody can say whether the terminal holds the seat {taken}, which \
                             is taken by hand: {error}"
                        );
                        return refuse(ErrorCode::Unavailable, message);
                    }
                    None => continue,
                },
            };
            for (taken, held) in &ledger.seated {
                // A seat the daemon opened a session for holds no terminal.
                let Some(holds) = &held.terminal else {
                    continue;
                };
                let same = held.arena == *arena && holds.name == terminal.name;
                // A terminal that is gone holds nothing: its Project gives
                // the seat back at its next beat.
                let there = || {
                    let state = by_hand.terminals.state(&held.arena, holds);
                    state != SessionState::Absent
                };
                if *taken != seat && same && there() {
                    let message =
                        format!("the terminal holds the seat {taken}: leave that one first");
                    return refuse(ErrorCode::InUse, message);
                }
            }
        }
        let ledger = parts.ledger.load().map_err(EngineError::Ledger)?;
        let Some(tracker) = tracker(&parts.store)? else {
            let message = format!("the project {project} has no tracker bead");
            return refuse(ErrorCode::NoTracker, message);
        };
        let Ok(rule) = BY_HAND.parse() else {
            return refuse(ErrorCode::Unavailable, "the name of a seat taken by hand");
        };
        let id = SummonId::new(ledger.cursor, &rule, &seat);
        let minted = self.tokens.mint_session(&seat, &id)?;
        let view = SeatTakenView {
            seat: seat.clone(),
            summon: id.clone(),
            session: minted.session.clone(),
            token: minted.token.clone(),
            arena: arena.clone(),
            terminal: terminal.name.clone(),
            tracker: tracker.clone(),
            prompt: by_hand.prompt,
        };
        let taken = Seated {
            id,
            session: minted.session.clone(),
            arena: arena.clone(),
            terminal: Some(terminal),
            tracker,
            since: now,
            choice: None,
        };
        let done = open(&self.projects, &mut self.tokens, project)
            .and_then(|mut shop| Ok(shop.engine.take_seat(&seat, taken, now)?));
        if let Err(error) = done {
            // Should it not die here, the next beat finds a token of a
            // session by hand that the ledger does not hold.
            let _ = self.tokens.kill(&minted.token);
            return Err(error);
        }
        // A seat has one session: every older token of the seat is dead,
        // the one of the terminal that held it before among them.
        for grant in self.tokens.sessions().unwrap_or_default() {
            if grant.seat == seat && grant.session != minted.session {
                let _ = self.tokens.end_session(&grant.session);
            }
        }
        Ok(Reply::SeatTaken(Box::new(view)))
    }

    /// A seat of a Project that is taken by hand, as the tokens know it.
    fn by_hand_in(&self, project: &ProjectKey) -> Result<Option<SeatAddress>, TokenError> {
        let live = self.tokens.sessions()?.into_iter();
        let mut taken = live.filter(|grant| {
            grant.summon.rule().as_str() == BY_HAND && grant.seat.project == *project
        });
        Ok(taken.next().map(|grant| grant.seat))
    }

    /// What the Slayer can have opened in a Project. It is what the
    /// configuration says: no mux is asked, so that an Arena is away is for
    /// the opening to say.
    fn openings(&self, project: &ProjectKey) -> Result<Reply, ApiError> {
        let parts = self.projects.open(project)?;
        let found = self.may_open(project, &parts.config).into_iter();
        let mut openings: Vec<OpeningView> = found
            .filter_map(|(role, may)| {
                let arena = parts.config.roles.get(&role)?.arena.clone();
                Some(OpeningView {
                    seat: SeatAddress {
                        role: role.clone(),
                        project: project.clone(),
                        bead: None,
                    },
                    role,
                    arena,
                    harness: may.harness,
                    harnesses: may.harnesses,
                    yolo: may.yolo,
                    interactive: may.interactive,
                })
            })
            .collect();
        // It keeps the order of the names behind the first.
        openings.sort_by_key(|opening| opening.role != *parts.rules.coordinator());
        Ok(Reply::Openings { openings })
    }

    /// The roles of a Project the Slayer can have a session opened for:
    /// their role files let him, and the Project has one seat of each. The
    /// list he is shown and the opening go by the same answer.
    fn may_open(&self, project: &ProjectKey, config: &Config) -> BTreeMap<RoleName, MayOpen> {
        let mut may = self.projects.openings(project);
        may.retain(|role, _| {
            let role = config.roles.get(role);
            role.is_some_and(|role| role.scope == SeatScope::Project)
        });
        may
    }

    /// Has a session of a role of a Project opened, for the Slayer to sit
    /// at, and brings him there. `from` names the terminal he asks from.
    ///
    /// Which role and which harness is settled before anything else is
    /// done. What he chose wins, each by itself; what he left open is what
    /// the role file says.
    ///
    /// Where a session of the seat runs already, none is started and he is
    /// brought to that one. Is it one the daemon started by itself, the
    /// answer says that it does not stay: it ends with its report.
    ///
    /// Who mints, kills: the token is minted here, before the ledger is
    /// written, and handed to the engine, which hands it to the session at
    /// its start. It is dead again on every way out that is not a new
    /// session: the seat is in use, the ledger was not written, the start
    /// failed, or one runs already. After a new start every other token
    /// of the seat is dead.
    ///
    /// The answer says what the session was asked to run as. Whether the
    /// harness took it, the daemon cannot see. And it says whether an app
    /// shows it. That none does takes nothing back: the session is open.
    fn seat_open(
        &mut self,
        project: &ProjectKey,
        role: &RoleName,
        how: How<'_>,
        from: Option<&str>,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let mut parts = self.projects.open(project)?;
        let mut may = self.may_open(project, &parts.config);
        let (Some(may), Some(held)) = (may.remove(role), parts.config.roles.get(role)) else {
            let message = not_opened(project, role, &parts.config, &may);
            return refuse(ErrorCode::NoSeat, message);
        };
        let arena = held.arena.clone();
        let seat = SeatAddress {
            role: role.clone(),
            project: project.clone(),
            bead: None,
        };
        let choice = chosen(role, &may, how)?;
        let ledger = parts.ledger.load().map_err(EngineError::Ledger)?;
        let Some(tracker) = tracker(&parts.store)? else {
            let message = format!("the project {project} has no tracker bead");
            return refuse(ErrorCode::NoTracker, message);
        };
        let Ok(rule) = OPENED.parse() else {
            return refuse(ErrorCode::Unavailable, "the name of an opened seat");
        };
        let id = SummonId::new(ledger.cursor, &rule, &seat);
        let minted = self.tokens.mint_session(&seat, &id)?;
        let opened = Seated {
            id: id.clone(),
            session: minted.session.clone(),
            arena: arena.clone(),
            terminal: None,
            tracker,
            since: now,
            // The engine writes it down with the seat.
            choice: None,
        };
        let token = Secret::new(minted.token.clone());
        let asked = choice.clone();
        let done = open(&self.projects, &mut self.tokens, project)
            .and_then(|mut shop| Ok(shop.engine.open_seat(&seat, opened, asked, token, now)?));
        if done == Ok(Opened::New) {
            // A seat has one session: every older token of the seat is dead.
            for grant in self.tokens.sessions().unwrap_or_default() {
                if grant.seat == seat && grant.session != minted.session {
                    let _ = self.tokens.end_session(&grant.session);
                }
            }
        } else {
            // Should it not die here, the next beat finds that no session
            // runs under its id, or that the seat is another's.
            let _ = self.tokens.kill(&minted.token);
        }
        let (summon, arena, started, stays) = match done? {
            Opened::New => (id, arena, Some(choice), true),
            Opened::Already(open) => (open.id, open.arena, None, true),
            Opened::Runs { id } => (id, arena, None, false),
        };
        let shown = ShownView::of(parts.mux.switch_to(&arena, &summon, from));
        Ok(Reply::SeatOpened(Box::new(SeatOpenedView {
            seat,
            summon,
            arena,
            started,
            stays,
            shown,
        })))
    }

    /// Gives a seat back that the Slayer filled, and ends the token of its
    /// session. A session leaves its own seat; the Slayer any, and without
    /// a name the coordinating role's seat of the Project.
    fn seat_leave(
        &mut self,
        request: &Request,
        caller: &Caller,
        named: Option<&SeatAddress>,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let seat = match (caller, named) {
            (Caller::Seat { grant, .. }, Some(other)) if *other != grant.seat => {
                let message = format!(
                    "only the Slayer gives back the seat of another; {} may not",
                    grant.seat
                );
                return refuse(ErrorCode::NotSlayer, message);
            }
            (Caller::Seat { grant, .. }, _) => grant.seat.clone(),
            (Caller::Slayer { .. }, Some(seat)) => seat.clone(),
            (Caller::Slayer { .. }, None) => {
                let project = self.project_of(request, caller)?;
                let role = self.projects.open(&project)?.rules.coordinator().clone();
                SeatAddress {
                    role,
                    project,
                    bead: None,
                }
            }
        };
        let mut shop = open(&self.projects, &mut self.tokens, &seat.project)?;
        let left = match shop.engine.leave_seat(&seat, now) {
            Ok(left) => Some(left),
            Err(SeatError::NotTaken) => None,
            Err(error) => return Err(error.into()),
        };
        drop(shop);
        // A session the daemon started by itself in that seat is none to
        // end here: only the one the Slayer sat at.
        if let Some(left) = &left {
            self.tokens.end_session(&left.session)?;
        }
        Ok(Reply::SeatLeft {
            seat,
            was_taken: left.is_some(),
            // The engine ends the session it opened: a later beat stops it.
            stops: left.is_some_and(|left| left.terminal.is_none()),
        })
    }

    /// What the daemon does by itself, at every tick of its clock: every
    /// Project pumps and ticks, and the token of every session that is
    /// certainly gone dies.
    pub fn beat(&mut self, now: Timestamp) -> Beat {
        let mut beat = Beat {
            projects: Vec::new(),
            tokens_killed: 0,
        };
        for project in self.projects.list().unwrap_or_default() {
            let (done, killed) = self.beat_project(&project, now);
            beat.projects.push((project, done));
            beat.tokens_killed += killed;
        }
        beat
    }

    /// The beat of one Project: it pumps and ticks, removes one worktree
    /// nobody needs any more when there is one, and the token of every
    /// session of it that is certainly gone dies. Gives what was done and
    /// how many tokens died. A Project that cannot be opened says why and
    /// stands in the way of no other.
    ///
    /// With a pace, a beat whose time is over begins nothing more and the
    /// next one goes on where it stopped (`was_cut`). What had no time at
    /// all goes first then.
    pub fn beat_project(&mut self, project: &ProjectKey, now: Timestamp) -> (Beaten, u32) {
        let last = self.stopped.remove(project).unwrap_or_default();
        let mut stopped = Stopped::default();
        let mut killed = 0;
        if last.beside {
            killed += self.beside(project, now, last.sweep.as_ref(), &mut stopped);
        }
        let done = (|| {
            let mut shop = open(&self.projects, &mut self.tokens, project)?;
            if let Some(steady) = &self.steady {
                shop.engine = shop.engine.after_a_jump_ahead(steady.ahead(project, now));
            }
            if let Some(pace) = &self.pace {
                shop.engine = shop.engine.paced(pace.clone(), last.tick);
            }
            let pumped = shop.engine.pump(now)?;
            let more = shop.engine.cut().is_some();
            let ticked = shop.engine.tick(now)?;
            // A jump the ledger has not taken in is told to the next tick.
            if let Some(steady) = &mut self.steady
                && ticked.not_saved.is_none()
            {
                steady.ticked(project, now);
            }
            stopped.tick = shop.engine.cut().cloned();
            stopped.engine = more || stopped.tick.is_some();
            Ok((pumped, ticked))
        })();
        if !last.beside {
            if self.time_is_over() {
                stopped.beside = true;
            } else {
                killed += self.beside(project, now, None, &mut stopped);
            }
        }
        if stopped.anything() {
            self.stopped.insert(project.clone(), stopped);
        }
        (done, killed)
    }

    /// The same API, whose beats end in time.
    #[must_use]
    pub fn paced(mut self, pace: maykr_engine::Pace) -> Self {
        self.pace = Some(pace);
        self
    }

    /// The same API, handed beside the time of every beat a clock that
    /// counts what passes while the host is awake and that nobody sets. By
    /// it a beat knows when the time it is handed has jumped ahead.
    #[must_use]
    pub fn beside_a_steady_clock(mut self, clock: impl Fn() -> Duration + 'static) -> Self {
        self.steady = Some(Steady::new(clock));
        self
    }

    /// What the steady clock says now. `None`: none was handed over, and a
    /// clock of the wall that jumps ahead is taken at its word.
    pub fn steady_time(&self) -> Option<Duration> {
        self.steady.as_ref().map(Steady::time)
    }

    /// Whether the last beat of a Project stopped before it was through.
    pub fn was_cut(&self, project: &ProjectKey) -> bool {
        self.stopped.contains_key(project)
    }

    fn time_is_over(&self) -> bool {
        is_over(self.pace.as_ref())
    }

    /// What a beat does beside the engine: one worktree goes, and what is
    /// over ends.
    fn beside(
        &mut self,
        project: &ProjectKey,
        now: Timestamp,
        from: Option<&SessionId>,
        stopped: &mut Stopped,
    ) -> u32 {
        // One worktree per beat at most: a clone may be slow, and requests
        // wait for the beat. What goes wrong with it is written down by the
        // engine or tried again by the next beat.
        if let Ok(mut shop) = open(&self.projects, &mut self.tokens, project) {
            let due = shop.engine.worktrees_due(now).unwrap_or_default();
            let first = due.into_iter().find_map(|(arena, seat)| {
                let trees = self.projects.worktrees(project, &arena)?;
                Some((seat, trees))
            });
            if let Some((seat, mut trees)) = first {
                let _ = shop.engine.clear_worktree(&seat, trees.as_mut(), now);
            }
        }
        let (killed, left) = self.sweep(project, from);
        stopped.beside = left.is_some();
        stopped.sweep = left;
        killed
    }

    /// Shows what only the worktree of a seat holds, or, with the token of
    /// that list, discards the worktree.
    fn worktree(&mut self, seat: &SeatAddress, token: Option<&String>) -> Result<Reply, ApiError> {
        let mut shop = open(&self.projects, &mut self.tokens, &seat.project)?;
        let role = shop.config.roles.get(&seat.role);
        let Some(arena) = role.map(|role| role.arena.clone()) else {
            return refuse(ErrorCode::NoSeat, format!("there is no seat {seat}"));
        };
        let Some(mut trees) = self.projects.worktrees(&seat.project, &arena) else {
            let message = format!("the daemon has no hand on the worktrees of the arena {arena}");
            return refuse(ErrorCode::Unavailable, message);
        };
        if let Some(token) = token {
            shop.engine.discard_worktree(seat, token, trees.as_mut())?;
            return Ok(Reply::WorktreeDiscarded { seat: seat.clone() });
        }
        // What was published from elsewhere is not lost: the clone looks.
        trees.sync().map_err(DiscardError::from)?;
        let held = trees.unpublished(seat).map_err(DiscardError::from)?;
        let token = held.token(seat);
        let commits = held.commits.into_iter().map(|commit| LoneCommitView {
            id: commit.id,
            subject: commit.subject,
        });
        Ok(Reply::Worktree(Box::new(WorktreeView {
            seat: seat.clone(),
            arena,
            path: held.path.display().to_string(),
            head: held.head,
            commits: commits.collect(),
            changes: held.changes,
            token,
        })))
    }

    /// The Projects of the factory, in the order of their keys.
    pub fn projects(&self) -> Result<Vec<ProjectKey>, ApiError> {
        Ok(self.projects.list()?)
    }

    /// Puts a notice of the daemon's own into the Slayer's Inbox: on the
    /// tracker bead of this Project, or, when it is about none or that one
    /// does not take it, of the first Project that does. The same text is
    /// not put there twice while it lies there.
    pub fn tell(
        &mut self,
        about: Option<&ProjectKey>,
        text: &str,
        now: Timestamp,
    ) -> Result<(), ApiError> {
        let mut places: Vec<ProjectKey> = about.cloned().into_iter().collect();
        places.extend(self.projects.list()?);
        let mut why = "there is no project with an Inbox".to_owned();
        for project in places {
            let told = (|| {
                let mut shop = open(&self.projects, &mut self.tokens, &project)?;
                let Some(tracker) = tracker(shop.engine.store())? else {
                    let message = format!("the project {project} has no tracker bead");
                    return refuse(ErrorCode::NotFound, message);
                };
                Ok(shop.engine.notify(&tracker, InboxKind::Notice, text, now)?)
            })();
            match told {
                Ok(()) => return Ok(()),
                Err(error) => why = error.message,
            }
        }
        refuse(ErrorCode::Unavailable, why)
    }

    /// The Project a request is about, as `handle` would find it: the one
    /// of the caller's seat, or the one the Slayer names or need not name.
    /// `None`: the request is about no one Project, or nobody is calling.
    pub fn project_about(
        &self,
        request: &Request,
        credentials: &Credentials,
    ) -> Option<ProjectKey> {
        let caller = self.identify(credentials).ok()?;
        self.project_of(request, &caller).ok()
    }

    /// Ends what is over. The token of every session of the Project dies
    /// that the mux says has ended or is absent. One that is absent is
    /// forgotten before, and what it left in its Arena goes with it. And a
    /// session that still runs although the ledger no longer knows the
    /// summon it was started under is stopped, and its token dies: its
    /// report was recorded, or its bead was closed, and the daemon that did
    /// it died before it could end the session, or could not reach the mux
    /// then. A session nobody can ask about is left as it is: unknown stops.
    /// So is one that is gone and may run on (`LedgerState::ran`): the
    /// engine stops it once more when its time is over. While the ledger
    /// cannot be read, only a session that has ended is over.
    ///
    /// A session the Slayer opened by hand is no program of the daemon's,
    /// and no mux is asked about it: its token lives for as long as the
    /// ledger holds its seat as taken by it, and nothing of it is stopped.
    ///
    /// A session the daemon opened for the Slayer has no summon in the
    /// ledger either, and is not over for that. While the ledger holds its
    /// seat as filled under its id, nothing is stopped there. Its token
    /// lives when the ledger names its session, and dies when it names
    /// another: the id is made of the cursor, so a seat that is left and
    /// opened again before the next change has the same one, and a token
    /// of the session before must not end the one that runs.
    ///
    /// Begins with the session `from`, when it is still there. Gives how
    /// many tokens died and the session it had no time for any more.
    fn sweep(
        &mut self,
        project: &ProjectKey,
        from: Option<&SessionId>,
    ) -> (u32, Option<SessionId>) {
        let (Ok(mut parts), Ok(live)) = (self.projects.open(project), self.tokens.sessions())
        else {
            return (0, None);
        };
        let first = live.iter().position(|grant| Some(&grant.session) == from);
        let mut looked = false;
        let mut ledger = parts.ledger.load().ok();
        let mut mux = seating(&self.projects, project, parts.mux, ledger.as_ref());
        let mut killed = 0;
        for grant in live.into_iter().skip(first.unwrap_or(0)) {
            if grant.seat.project != *project {
                continue;
            }
            if grant.summon.rule().as_str() == BY_HAND {
                let holds = |ledger: &LedgerState| ledger.seat_taken_by(&grant.session).is_some();
                let left = ledger.as_ref().is_some_and(|ledger| !holds(ledger));
                if left && self.tokens.end_session(&grant.session).is_ok() {
                    killed += 1;
                }
                continue;
            }
            if looked && self.time_is_over() {
                return (killed, Some(grant.session));
            }
            looked = true;
            let Some(role) = parts.config.roles.get(&grant.seat.role) else {
                continue;
            };
            let (arena, id) = (&role.arena, &grant.summon);
            let gone = match (mux.state(arena, id), &mut ledger) {
                (SessionState::Ended(_), _) => true,
                (SessionState::Absent, Some(ledger)) if !ledger.ran.contains_key(id) => {
                    // What cannot be cleared away there does no harm. A
                    // token that lives on for nobody would.
                    let _ = mux.forget(arena, id);
                    true
                }
                (SessionState::Running, Some(ledger)) => {
                    let filled = ledger.seated.get(&grant.seat);
                    match filled.filter(|filled| filled.id == *id) {
                        // The Slayer sits at what runs under this id.
                        Some(filled) => filled.session != grant.session,
                        None if ledger.intents.contains_key(id) => false,
                        // A program that could not be stopped keeps its
                        // token: the next beat tries again.
                        None => {
                            let at = (&mut mux, &mut parts.ledger);
                            stop_session(at, ledger, arena, id) == Ok(true)
                        }
                    }
                }
                _ => false,
            };
            if gone && self.tokens.end_session(&grant.session).is_ok() {
                killed += 1;
            }
        }
        (killed, None)
    }
}

/// The tracker bead of a Project: the first bead of that kind.
fn tracker(store: &dyn BeadStore) -> Result<Option<BeadId>, BeadError> {
    let filter = BeadFilter {
        kind: Some(BeadKind::Tracker),
        ..BeadFilter::default()
    };
    Ok(store.list(&filter)?.into_iter().next().map(|bead| bead.id))
}

fn steering_view<S: BeadStore>(
    store: &Guarded<S>,
    bead: &BeadId,
) -> Result<SteeringView, BeadError> {
    Ok(store.steering().explain(store, bead)?.into())
}

/// A write to one bead: says whether it changed anything.
fn written<S: BeadStore>(
    store: &mut Guarded<S>,
    bead: &BeadId,
    write: impl FnOnce(&mut Guarded<S>) -> Result<(), BeadError>,
) -> Result<Reply, ApiError> {
    let before = store.show(bead)?;
    write(store)?;
    let changed = store.show(bead)? != before;
    Ok(Reply::Written {
        bead: bead.clone(),
        changed,
    })
}

fn reserved_label(label: &str) -> Result<(), ApiError> {
    if is_reserved_label(label) {
        let message = format!("the label {label} is steering: it goes through preview and apply");
        return refuse(ErrorCode::Reserved, message);
    }
    Ok(())
}

/// Refuses a tier label the bead would then be stuck with: one that names
/// no tier, and a second one. No session starts for a bead with either, and
/// whoever puts it on hears why here and not from the daemon's log.
fn tier_label<S: BeadStore>(
    store: &Guarded<S>,
    bead: &BeadId,
    label: &str,
) -> Result<(), ApiError> {
    match tier::of_label(label) {
        Ok(None) => return Ok(()),
        Ok(Some(_)) => {}
        Err(why) => return refuse(ErrorCode::BadRequest, why.to_string()),
    }
    let labels = store.show(bead)?.labels;
    let another = |other: &&String| *other != label && tier::of_label(other) != Ok(None);
    if let Some(other) = labels.iter().find(another) {
        // As one word for a shell, whatever is in it: it may have come past
        // this check.
        let word = other.replace('\'', r"'\''");
        let message = format!(
            "{bead} carries the tier label {other:?}, and a bead has one: take that one off \
             first with `maykr label remove {bead} '{word}'`"
        );
        return refuse(ErrorCode::BadRequest, message);
    }
    Ok(())
}

fn reserved_metadata(key: &str) -> Result<(), ApiError> {
    if is_reserved_metadata(key) {
        let message = format!(
            "the metadata entry {key} is steering: it goes through preview and apply, \
             or through an answer"
        );
        return refuse(ErrorCode::Reserved, message);
    }
    Ok(())
}

/// The verbs that are about one Project.
#[allow(clippy::too_many_lines)]
fn in_project<P: Projects, T: Tokens>(
    shop: &mut Shop<'_, P, T>,
    verb: &Verb,
    caller: &Caller,
    now: Timestamp,
) -> Result<Reply, ApiError> {
    let actor = caller.actor();
    let seated = seated(shop, caller);
    let engine = &mut shop.engine;
    // `who()` was checked: a verb for a seat has a seat here.
    let seat = || match caller {
        Caller::Seat { grant, .. } => Ok(grant),
        Caller::Slayer { .. } => refuse(ErrorCode::NotASeat, "only a session in its seat may"),
    };
    match verb {
        Verb::Brief { summon } => {
            let grant = seat()?;
            // The id a session the Slayer sits at is listed under has no
            // brief behind it: asked without an id, such a session is told
            // what waits.
            let taken = shop.ledger.as_ref().filter(|_| seated);
            if let (None, Some(ledger)) = (summon, taken) {
                let of_seat = ledger
                    .intents
                    .iter()
                    .filter(|(id, intent)| *id.seat() == grant.seat && intent.refused.is_none());
                let summons = of_seat.map(|(id, intent)| SummonView {
                    summon: id.clone(),
                    bead: intent.bead.clone(),
                    reason: intent.reason.clone(),
                    received: intent.receipt.is_some(),
                });
                return Ok(Reply::Summons {
                    summons: summons.collect(),
                });
            }
            let summon = summon.as_ref().unwrap_or(&grant.summon);
            // A brief claims for the seat of its summon: nobody fetches the
            // brief of another seat.
            if summon.seat() != &grant.seat {
                let message = format!("the summon {summon} is not one of the seat {}", grant.seat);
                return refuse(ErrorCode::NoSummon, message);
            }
            let brief = engine.brief(summon, &grant.session, now)?;
            let title = engine.store().show(&brief.bead)?.title;
            let view = BriefView::new(brief, grant.session.clone(), title);
            Ok(Reply::Brief(Box::new(view)))
        }
        Verb::Report { report } => {
            let reported = engine.report(&seat()?.session, report.clone(), now)?;
            Ok(Reply::Reported {
                seat: reported.seat,
                recorded_on: reported.recorded_on,
                stays_open: (reported.not_landed).map(|(bead, head)| StaysOpen { bead, head }),
                goes_on: seated,
            })
        }
        Verb::MayWork {} => {
            let why = engine.may_work(&seat()?.session, now).err();
            Ok(Reply::Work {
                allowed: why.is_none(),
                why: why.map(ApiError::from),
            })
        }
        Verb::Renew { claim } => {
            let bead = owned(engine.store(), &seat()?.seat)?;
            let lease_until = later(now, shop.config.lease);
            let store = engine.store_mut();
            store.renew(&actor, &bead, *claim, lease_until, now)?;
            Ok(Reply::Renewed {
                bead,
                claim: *claim,
                lease_until,
            })
        }
        Verb::Release { claim } => {
            let bead = owned(engine.store(), &seat()?.seat)?;
            engine.store_mut().release(&actor, &bead, *claim, now)?;
            Ok(Reply::Released { bead })
        }
        Verb::Post { to, about, text } => {
            let mail = engine.post(&actor, to, about.as_ref(), text, now)?;
            Ok(Reply::Posted { mail })
        }
        Verb::Reply { mail, text } => {
            let mail = engine.reply(&actor, *mail, text, now)?;
            Ok(Reply::Posted { mail })
        }
        Verb::Inbox {} => match caller {
            Caller::Seat { grant, .. } => {
                let mail = engine.inbox(&grant.seat)?;
                Ok(Reply::Mail {
                    mail: mail.into_iter().map(MailView::from).collect(),
                })
            }
            Caller::Slayer { .. } => {
                let items = engine.inbox_slayer()?.into_iter();
                Ok(Reply::Inbox {
                    items: items
                        .map(|item| InboxView::new(&shop.project, item))
                        .collect(),
                })
            }
        },
        Verb::Ack { mail } => {
            engine.ack(&seat()?.seat, *mail, now)?;
            Ok(Reply::Acked { mail: *mail })
        }
        Verb::Ask {
            about,
            question,
            options,
            recommendation,
        } => {
            let grant = seat()?;
            let asked = (question.as_str(), &options[..], recommendation.as_deref());
            let session = Some(&grant.session);
            let decision = engine.ask_in(&grant.seat, session, about, asked, now)?;
            Ok(Reply::Asked { decision })
        }
        Verb::Notify { bead, kind, text } => {
            if *kind == InboxKind::Decision {
                let message = "a decision is asked for, with its options; it is not a note";
                return refuse(ErrorCode::BadRequest, message);
            }
            // The daemon writes the note; the text says whose it is.
            let text = format!("{}: {text}", seat()?.seat);
            engine.notify(bead, *kind, &text, now)?;
            Ok(Reply::Notified { bead: bead.clone() })
        }
        Verb::Answer {
            decision,
            option,
            text,
        } => {
            engine.answer(decision, option.as_deref(), text.as_deref(), &actor, now)?;
            Ok(Reply::Answered {
                decision: decision.clone(),
            })
        }
        Verb::Decided {
            decision,
            option,
            text,
            why,
        } => {
            let grant = seat()?;
            let words = (option.as_deref(), text.as_deref(), why.as_deref());
            engine.decided(&grant.seat, Some(&grant.session), decision, words, now)?;
            Ok(Reply::Answered {
                decision: decision.clone(),
            })
        }
        Verb::Dismiss { bead } => {
            engine.dismiss(bead, &actor, now)?;
            Ok(Reply::Dismissed { bead: bead.clone() })
        }
        Verb::Show { bead } => {
            let store = engine.store();
            let held = store.show(bead)?;
            let filter = BeadFilter {
                parent: Some(bead.clone()),
                ..BeadFilter::default()
            };
            let below = store.list(&filter)?;
            let open = below.iter().filter(|b| b.state != BeadState::Closed);
            let steering = steering_view(store, bead)?;
            let view = BeadView::new(held, count(below.len()), count(open.count()), steering);
            Ok(Reply::Bead(Box::new(view)))
        }
        Verb::List {
            kind,
            state,
            label,
            parent,
            assigned,
            steering,
            limit,
        } => {
            let filter = BeadFilter {
                kind: *kind,
                label: label.clone(),
                parent: parent.clone(),
                state: *state,
                assigned: assigned.clone(),
            };
            let store = engine.store();
            let (total, beads) = cut(store.list(&filter)?, *limit);
            let mut rows: Vec<BeadRow> = beads.iter().map(BeadRow::from).collect();
            if *steering {
                for row in &mut rows {
                    row.steering = Some(steering_view(store, &row.id)?);
                }
            }
            Ok(Reply::Beads { total, beads: rows })
        }
        Verb::Ready { limit } => {
            let (total, beads) = cut(engine.store().ready()?, *limit);
            Ok(Reply::Beads {
                total,
                beads: beads.iter().map(BeadRow::from).collect(),
            })
        }
        Verb::Waits { limit } => {
            let found = engine.waits()?;
            let (total, waits) = cut(found.waits, *limit);
            let view = |wait| WaitView::of(wait, now);
            Ok(Reply::Waits {
                total,
                unknown: found.unknown,
                waits: waits.into_iter().map(view).collect(),
            })
        }
        Verb::Changes { since, bead, limit } => {
            let store = engine.store();
            let mut changes = store.changes_since(*since)?;
            let last = match changes.last() {
                Some(last) => last.seq,
                // Nothing came after `since`; that need not be where the
                // Project stands.
                None => {
                    let all = store.changes_since(ChangeSeq(0))?;
                    all.last().map_or(ChangeSeq(0), |last| last.seq)
                }
            };
            if let Some(bead) = bead {
                store.show(bead)?;
                changes.retain(|change| change.bead == *bead);
            }
            let (total, changes) = cut(changes, *limit);
            Ok(Reply::Changes {
                total,
                last,
                changes,
            })
        }
        Verb::Briefing {} => {
            let store = engine.store();
            let mut view = BriefingView {
                project: shop.project.clone(),
                tracker: tracker(store)?,
                text: None,
                updated: None,
                age_ms: None,
            };
            if let Some(id) = &view.tracker {
                view.text = store.show(id)?.metadata.get(BRIEFING).cloned();
                let name = field::metadata(BRIEFING);
                let changes = store.changes_since(ChangeSeq(0))?;
                let written = changes.iter().rev().find(|change| {
                    change.bead == *id
                        && matches!(&change.what, ChangeKind::FieldSet { field, .. } if *field == name)
                });
                view.updated = written.map(|change| change.at);
                let age = |at: Timestamp| now.unix_millis().saturating_sub(at.unix_millis());
                view.age_ms = view.updated.map(age);
            }
            Ok(Reply::Briefing(Box::new(view)))
        }
        Verb::Create {
            kind,
            title,
            description,
            acceptance,
            parent,
        } => {
            let mut new = NewBead::new(*kind, title.clone())
                .description(description.clone())
                .acceptance(acceptance.clone());
            new.parent = parent.clone();
            let bead = engine.store_mut().create(&actor, new, now)?;
            Ok(Reply::Created { bead })
        }
        Verb::Update {
            bead,
            title,
            description,
            acceptance,
            set,
            unset,
        } => {
            let mut update = BeadUpdate {
                title: title.clone(),
                description: description.clone(),
                acceptance: acceptance.clone(),
                ..BeadUpdate::default()
            };
            for (key, value) in set {
                reserved_metadata(key)?;
                update = update.set_metadata(key.clone(), value.clone());
            }
            for key in unset {
                reserved_metadata(key)?;
                update = update.remove_metadata(key.clone());
            }
            written(engine.store_mut(), bead, |store| {
                store.update(&actor, bead, update, now)
            })
        }
        Verb::Move { bead, parent } => written(engine.store_mut(), bead, |store| {
            store.set_parent(&actor, bead, parent.as_ref(), now)
        }),
        Verb::Comment { bead, text } => {
            let store = engine.store_mut();
            store.comment(&actor, bead, None, text, now)?;
            let comments = store.show(bead)?.comments;
            let Some(last) = comments.last() else {
                let message = format!("the comment on {bead} is not there after it was added");
                return refuse(ErrorCode::Unavailable, message);
            };
            Ok(Reply::Posted { mail: last.seq })
        }
        Verb::LabelAdd { bead, label } => {
            reserved_label(label)?;
            tier_label(engine.store(), bead, label)?;
            written(engine.store_mut(), bead, |store| {
                store.add_label(&actor, bead, label, now)
            })
        }
        Verb::LabelRemove { bead, label } => {
            reserved_label(label)?;
            written(engine.store_mut(), bead, |store| {
                store.remove_label(&actor, bead, label, now)
            })
        }
        Verb::DepAdd { bead, on } => written(engine.store_mut(), bead, |store| {
            store.add_dependency(&actor, bead, on, now)
        }),
        Verb::DepRemove { bead, on } => written(engine.store_mut(), bead, |store| {
            store.remove_dependency(&actor, bead, on, now)
        }),
        Verb::Assign { bead, seat } => written(engine.store_mut(), bead, |store| {
            store.assign(&actor, bead, seat, now)
        }),
        Verb::Close { bead } => {
            let closed = engine.store().show(bead)?.state == BeadState::Closed;
            if !closed {
                engine.store_mut().close(&actor, bead, now)?;
            }
            Ok(Reply::Written {
                bead: bead.clone(),
                changed: !closed,
            })
        }
        Verb::Reopen { bead } => {
            let closed = engine.store().show(bead)?.state == BeadState::Closed;
            if closed {
                engine.store_mut().reopen(&actor, bead, now)?;
            }
            Ok(Reply::Written {
                bead: bead.clone(),
                changed: closed,
            })
        }
        Verb::Land { bead, failed } => {
            // No work without a claim, and a landing is work handed in: a
            // session that has fetched no brief, whose work has ended or
            // that stands under a hold asks for none.
            if let Caller::Seat { grant, .. } = caller {
                engine
                    .may_work(&grant.session, now)
                    .map_err(ApiError::from)?;
            }
            let landing = engine.request_landing(&actor, bead, failed.as_ref(), now)?;
            Ok(Reply::Landing {
                bead: bead.clone(),
                landing,
            })
        }
        Verb::Preview { action, bead } => {
            let store = engine.store();
            let preview = store.steering().preview(store, *action, bead)?;
            let title = |id: &BeadId| store.show(id).map(|b: Bead| b.title).unwrap_or_default();
            Ok(Reply::Preview(Box::new(PreviewView::new(&preview, title))))
        }
        Verb::Apply { token } => {
            let Ok(token) = token.parse::<PreviewToken>() else {
                let message = format!("{token:?} is not the token of a preview");
                return refuse(ErrorCode::BadRequest, message);
            };
            let steering = engine.store().steering().clone();
            steering.apply(engine.store_mut(), &token, &actor, now)?;
            Ok(Reply::Applied {
                action: token.action(),
                bead: token.bead().clone(),
            })
        }
        Verb::ExplainSteering { bead } => Ok(Reply::Steering(Box::new(steering_view(
            engine.store(),
            bead,
        )?))),
        Verb::ExplainRule { change } => {
            let store = engine.store();
            let before = ChangeSeq(change.0.saturating_sub(1));
            let found = store.changes_since(before)?.into_iter().next();
            let Some(found) = found.filter(|found| found.seq == *change) else {
                let message = format!("there is no change {change}");
                return refuse(ErrorCode::NoChange, message);
            };
            let bead = store.show(&found.bead)?;
            let steering = store.steering();
            let mut context = steering.match_context(store, shop.project.clone(), &bead.id)?;
            let attempts = shop.ledger.as_ref().and_then(|l| l.attempts.get(&bead.id));
            if let Some(attempts) = attempts {
                context.attempts = attempts.clone();
            }
            let explanation = shop.rules.explain(&found, &bead, &context);
            Ok(Reply::Rules(Box::new(RulesView::new(
                found,
                &context,
                explanation,
            ))))
        }
        Verb::Health {}
        | Verb::Challenge {}
        | Verb::Login { .. }
        | Verb::LogoutEverywhere {}
        | Verb::LoginList {}
        | Verb::Logout {}
        | Verb::Home {}
        | Verb::ProjectAdd { .. }
        | Verb::ProjectDeclare { .. }
        | Verb::ProjectAdopt { .. }
        | Verb::ForgeCredential { .. }
        | Verb::SecretList {}
        | Verb::SecretEnv { .. }
        | Verb::SecretSet { .. }
        | Verb::History { .. }
        | Verb::ProjectList {}
        | Verb::WorktreeShow { .. }
        | Verb::WorktreeDiscard { .. }
        | Verb::Sessions {}
        | Verb::SessionShow { .. }
        | Verb::SessionSwitch { .. }
        | Verb::ToolList {}
        | Verb::ToolCheck { .. }
        | Verb::ToolUpgrade { .. }
        | Verb::SeatTake { .. }
        | Verb::SeatLeave { .. }
        | Verb::Openings {}
        | Verb::SeatOpen { .. }
        | Verb::OnboardLook { .. }
        | Verb::OnboardOpen { .. }
        | Verb::OnboardClose { .. } => {
            let message = format!("{} is not about one project", verb.name());
            refuse(ErrorCode::BadRequest, message)
        }
    }
}

/// Why a role is not one the Slayer has a session opened for, what would
/// change that, and which roles are (`may`).
fn not_opened(
    project: &ProjectKey,
    role: &RoleName,
    config: &Config,
    may: &BTreeMap<RoleName, MayOpen>,
) -> String {
    let why = match config.roles.get(role).map(|role| role.scope) {
        None => format!("the project {project} has no role {role}."),
        Some(SeatScope::Bead) => format!(
            "the role {role} of the project {project} has one seat per bead, and only a role \
             with one seat for the Project is opened by hand."
        ),
        Some(SeatScope::Project) => format!(
            "the role {role} is not opened by hand: roles/{role}.toml of the project {project} \
             has no table [open]. Add one as its last table. It counts from the next start of \
             maykrd."
        ),
    };
    let names: Vec<&str> = may.keys().map(RoleName::as_str).collect();
    match &names[..] {
        [] => format!("{why} So far no role is opened by hand there."),
        names => format!(
            "{why} These are opened by hand there: {}.",
            names.join(", ")
        ),
    }
}

/// What the Slayer chose for a session: the harness, yolo, and whether they
/// talk with it. Each may be left to the role file.
type How<'a> = (Option<&'a str>, Option<bool>, Option<bool>);

/// What a session the Slayer opens is to run as: what he chose, each by
/// itself, and what the role file says where he chose nothing. A harness
/// that may not run the role is refused, whoever named it.
fn chosen(
    role: &RoleName,
    may: &MayOpen,
    (harness, yolo, interactive): How<'_>,
) -> Result<Choice, ApiError> {
    let harness = harness.unwrap_or(&may.harness);
    if !may.harnesses.iter().any(|name| name == harness) {
        let why = may.refused.get(harness).cloned().unwrap_or_else(|| {
            format!("{harness} may not run: this maykrd has no adapter for it.")
        });
        let others = match &may.harnesses[..] {
            [] => format!("No other may run the role {role} either."),
            others => format!("The role {role} can be opened on {}.", others.join(", ")),
        };
        return refuse(ErrorCode::NoHarness, format!("{why} {others}"));
    }
    Ok(Choice {
        harness: harness.to_owned(),
        yolo: yolo.unwrap_or(may.yolo),
        interactive: interactive.unwrap_or(may.interactive),
    })
}

/// Whether the caller is a session the Slayer sits at, in the seat the
/// ledger holds as filled by it: he took the seat by hand, or the daemon
/// opened the session for him.
fn seated<P: Projects, T>(shop: &Shop<'_, P, T>, caller: &Caller) -> bool {
    let Caller::Seat { grant, .. } = caller else {
        return false;
    };
    let ledger = shop.ledger.as_ref();
    ledger.is_some_and(|ledger| ledger.seat_taken_by(&grant.session) == Some(&grant.seat))
}

/// An Arena that could not be asked about a terminal. Unknown stops.
fn not_asked(error: TerminalError) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, error.to_string())
}

/// The bead of a seat, which the seat must own to renew or release it.
fn owned(store: &dyn BeadStore, seat: &maykr_core::SeatAddress) -> Result<BeadId, ApiError> {
    let Some(bead) = &seat.bead else {
        let message = format!("the seat {seat} has no bead of its own");
        return refuse(ErrorCode::NotOwner, message);
    };
    let owner = store.show(bead)?.owner;
    if owner.is_none_or(|owner| owner.seat != *seat) {
        let message = format!("the seat {seat} does not own bead {bead}");
        return refuse(ErrorCode::NotOwner, message);
    }
    Ok(bead.clone())
}

impl From<TokenError> for ApiError {
    fn from(error: TokenError) -> Self {
        Self::new(ErrorCode::Unavailable, error.to_string())
    }
}

impl From<ProjectError> for ApiError {
    fn from(error: ProjectError) -> Self {
        let code = match &error {
            ProjectError::Unknown { .. } => ErrorCode::NoProject,
            ProjectError::Unavailable { .. } => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<BeadError> for ApiError {
    fn from(error: BeadError) -> Self {
        let code = match &error {
            BeadError::NotFound { .. } => ErrorCode::NotFound,
            BeadError::AlreadyOwned { .. } => ErrorCode::Owned,
            BeadError::StaleClaim { .. } => ErrorCode::StaleClaim,
            BeadError::NotOwned { .. } => ErrorCode::NotOwner,
            BeadError::Closed { .. } => ErrorCode::Closed,
            BeadError::OpenChildren { .. } => ErrorCode::OpenChildren,
            BeadError::DependencyCycle { .. }
            | BeadError::BelowItself { .. }
            | BeadError::WaitsAcross { .. } => ErrorCode::Cycle,
            BeadError::SecondTracker { .. } => ErrorCode::BadRequest,
            BeadError::Refused(_) => ErrorCode::Refused,
            BeadError::Unavailable { .. } => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<EngineError> for ApiError {
    fn from(error: EngineError) -> Self {
        let code = match &error {
            EngineError::Store(store) => return store.clone().into(),
            EngineError::Ledger(_) => ErrorCode::Unavailable,
            EngineError::NoSession { .. } => ErrorCode::NoSession,
            EngineError::NoSuchSeat { .. } => ErrorCode::NoSeat,
            EngineError::NoTracker => ErrorCode::NoTracker,
            EngineError::NoSuchMail { .. } | EngineError::NoAuthor { .. } => ErrorCode::NoMail,
            EngineError::NotADecision { .. } => ErrorCode::NotADecision,
            EngineError::NoAnswer { .. }
            | EngineError::NotANote
            | EngineError::WaitsForItself { .. } => ErrorCode::BadRequest,
            EngineError::NoSuchOption { .. } => ErrorCode::NoOption,
            EngineError::Answered { .. } => ErrorCode::Answered,
            EngineError::NotSlayer { .. } => ErrorCode::NotSlayer,
            EngineError::NotAsked { .. } => ErrorCode::NotAsked,
            EngineError::NotCoordinator { .. } => ErrorCode::NotCoordinator,
            EngineError::NoGreenVerdict { .. } => ErrorCode::NoGreenVerdict,
        };
        Self::new(code, error.to_string())
    }
}

impl From<SeatError> for ApiError {
    fn from(error: SeatError) -> Self {
        let code = match &error {
            SeatError::NoSuchSeat | SeatError::NotTaken => ErrorCode::NoSeat,
            SeatError::InUse(_) => ErrorCode::InUse,
            SeatError::Unknown { .. } | SeatError::Ledger(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<DiscardError> for ApiError {
    fn from(error: DiscardError) -> Self {
        let code = match &error {
            DiscardError::InUse { .. } | DiscardError::Owned { .. } => ErrorCode::InUse,
            DiscardError::Stale { .. } => ErrorCode::Stale,
            DiscardError::Unknown { .. }
            | DiscardError::Worktree(WorktreeError::Unavailable { .. }) => ErrorCode::Unavailable,
            DiscardError::Worktree(WorktreeError::NoWorktree { .. }) => ErrorCode::NoWorktree,
            DiscardError::Worktree(_) => ErrorCode::Refused,
            DiscardError::Engine(engine) => return engine.clone().into(),
        };
        Self::new(code, error.to_string())
    }
}

impl From<BriefError> for ApiError {
    fn from(error: BriefError) -> Self {
        let code = match &error {
            BriefError::UnknownSummon { .. } => ErrorCode::NoSummon,
            BriefError::OwnedByOther { .. } => ErrorCode::Owned,
            BriefError::Closed { .. } => ErrorCode::Closed,
            BriefError::Held { .. } => ErrorCode::Held,
            BriefError::Store(store) => return store.clone().into(),
            BriefError::Ledger(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

impl From<SteeringError> for ApiError {
    fn from(error: SteeringError) -> Self {
        let code = match &error {
            SteeringError::NotSlayer { .. } => ErrorCode::NotSlayer,
            SteeringError::Stale => ErrorCode::Stale,
            SteeringError::Store(store) => return store.clone().into(),
        };
        Self::new(code, error.to_string())
    }
}

impl From<NoWork> for ApiError {
    fn from(error: NoWork) -> Self {
        let code = match &error {
            NoWork::NoBrief { .. } => ErrorCode::NoSession,
            NoWork::Closed { .. } => ErrorCode::Closed,
            NoWork::NotOwner { .. } => ErrorCode::NotOwner,
            NoWork::Held { .. } => ErrorCode::Held,
            NoWork::Unknown { .. } => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

// The tools the adapters drive.

use std::collections::BTreeSet;

use maykr_core::ArenaName;
use maykr_engine::{Closed, MuxSessions, Running, Sessions, Upgrading};

use crate::response::{ToolCheckView, ToolUpgradeView, ToolView};

fn no_tool(error: maykr_engine::NoSuchTool) -> ApiError {
    ApiError::new(ErrorCode::NoTool, error.to_string())
}

/// The sessions that run, on every Arena of every Project: what stands
/// against a change of a tool. Asked anew each time, so a session that
/// started while a tool was being installed is seen before the switch.
struct EverySession<'a, P> {
    projects: &'a P,
    /// The Arenas whose tool is to be changed. They are asked also when no
    /// role runs there any more: a session from before may.
    also: Vec<ArenaName>,
}

impl<P: Projects> Sessions for EverySession<'_, P> {
    fn running(&self) -> Result<Vec<Running>, String> {
        let mut running = Vec::new();
        let projects = self.projects.list().map_err(|error| error.to_string())?;
        for project in &projects {
            let parts = self
                .projects
                .open(project)
                .map_err(|error| error.to_string())?;
            let roles = parts.config.roles.values();
            let arenas: BTreeSet<ArenaName> = roles
                .map(|role| role.arena.clone())
                .chain(self.also.iter().cloned())
                .collect();
            running.extend(MuxSessions::new(&parts.mux, arenas).running()?);
        }
        // An Arena that two Projects share is asked twice.
        let mut seen = Vec::new();
        running.retain(|one: &Running| {
            let new = !seen.contains(one);
            if new {
                seen.push(one.clone());
            }
            new
        });
        Ok(running)
    }
}

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// Begins an upgrade that is then done in pieces (`upgrade_piece`),
    /// when that is what the request asks for and whoever asks may. `None`:
    /// it is no such request, and `answer` has the answer to it, a refusal
    /// too.
    pub fn begin_upgrade(&mut self, request: &Request, credentials: &Credentials) -> Option<()> {
        let Verb::ToolUpgrade { name, arena } = &request.verb else {
            return None;
        };
        let caller = self.identify(credentials).ok()?;
        if !matches!(caller, Caller::Slayer { .. }) || self.upgrading.is_some() {
            return None;
        }
        self.upgrading = Some(self.tools.begin(name, arena.as_ref()).ok()?);
        Some(())
    }

    /// The upgrade that is under way and what it does next, for the log.
    pub fn upgrading(&self) -> Option<String> {
        let upgrading = self.upgrading.as_ref()?;
        Some(format!("{}: {}", upgrading.name(), upgrading.next()))
    }

    /// Does one piece of the upgrade that is under way. Gives what came of
    /// it with the last one.
    pub fn upgrade_piece(&mut self, now: Timestamp) -> Option<Response> {
        let upgrading = self.upgrading.as_mut()?;
        let sessions = EverySession {
            projects: &self.projects,
            also: self.tools.concerned(upgrading),
        };
        if !self.tools.go_on(upgrading, &sessions) {
            return None;
        }
        let done = self.upgrading.take()?.into_done().into_iter();
        let upgrades: Vec<_> = done.map(ToolUpgradeView::new).collect();
        for upgrade in &upgrades {
            // An upgrade takes its time, and whoever asked may have given
            // up waiting: what went wrong is in the Inbox too. The answer
            // has it in any case.
            if let Some(text) = went_wrong(upgrade) {
                let _ = self.tell(None, &text, now);
            }
        }
        Some(Response::Done(Reply::ToolUpgrades { upgrades }))
    }

    /// Refuses what an upgrade that is under way stands against. Whoever
    /// asks is told so at once, and does not wait for the end of it.
    fn closed_to(&self, verb: &Verb) -> Result<(), ApiError> {
        let Some(upgrading) = &self.upgrading else {
            return Ok(());
        };
        let of_the_caller = matches!(
            verb,
            Verb::Logout {} | Verb::LogoutEverywhere {} | Verb::LoginList {}
        );
        let closed = match self.tools.closed(upgrading) {
            Closed::Nothing => false,
            Closed::Writes => verb.writes(),
            Closed::Everything => !of_the_caller,
        };
        if closed || matches!(verb, Verb::ToolUpgrade { .. }) {
            let message = format!(
                "the tool {} is being upgraded, and the work is closed until that is done: ask \
                 again in a minute",
                upgrading.name()
            );
            return refuse(ErrorCode::Unavailable, message);
        }
        Ok(())
    }

    /// The same API, managing these tools.
    #[must_use]
    pub fn with_tools(mut self, tools: maykr_engine::Tools) -> Self {
        self.tools = tools;
        self
    }
}

// The hints of a Session: what the daemon adds to its answers.
mod hints;

// The keys of the tools a Session calls.
mod secrets;

// A look at the sessions.
mod look;

// The incidents at the pager.
mod alarms;

// The changes of every Project, by time.
mod history;

// What waits for the Slayer in one Project, for the daemon's bell.
mod waiting;

// A repository that shall become a Project.
mod onboard;
