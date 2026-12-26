//! What every client of the daemon shares: what it reads of its
//! surroundings, whose token it calls with, and the way to the daemon.
//!
//! A client never says who it is. It hands in a token, and there are
//! three: the one a session was given, the one of a seat the Slayer took
//! by hand in this terminal, and the Slayer's login on this device, looked
//! for in that order. Which of them goes with a call is decided here, for
//! every client the same.

pub mod checkout;
pub mod login;
pub mod seat;

use std::collections::BTreeMap;
use std::fmt;
use std::io::{IsTerminal, Read};
use std::path::Path;

use maykr_api::{Envelope, Response, Transport, TransportError};
use maykr_core::Backlog;
use maykr_core::Secret;
use maykr_daemon::{CONFIG_ENV, DAEMON_ENV, Endpoint, Home, STATE_ENV, SocketTransport};

/// What this build says it is. A release for another host is told apart by
/// it, so `scripts/release.sh` gives every one a version of its own.
pub const VERSION: &str = match option_env!("MAYKR_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// The environment variable a session finds its token in: the daemon sets
/// it at the start of the session. Where it is set, the CLI is run by a
/// session. The Slayer's login is not kept here but in a file of the
/// device (`login`).
pub const TOKEN_ENV: &str = maykr_core::env::TOKEN;

/// The environment variable that names the file a session finds its token
/// in: how the daemon hands it over. Where it is set, the CLI is run by a
/// session, and the file is the only place its token is looked for.
pub const TOKEN_FILE_ENV: &str = maykr_core::env::TOKEN_FILE;

/// The environment variable that names the Project meant.
pub const PROJECT_ENV: &str = maykr_core::env::PROJECT;

/// How a client reads the beads a project had before it came to maykr. What
/// their file looks like only an adapter knows, and only the binary knows
/// the adapter: the client is given this.
#[derive(Debug, Clone, Copy)]
pub struct OldStore {
    /// Reads the file the old beads were exported to.
    pub read: fn(&Path) -> Result<Backlog, String>,
    /// Has the tool of the old store in a directory export it, and reads
    /// that. The second path names the tool where it is not the usual one.
    pub export: fn(&Path, Option<&Path>) -> Result<Backlog, String>,
    /// How such a file is made, for whoever has none.
    pub how: &'static str,
    /// Whether the directory the client runs in has an old store.
    pub here: bool,
}

/// What a client reads of its surroundings.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// The path of the executable, the home directory written as `~`.
    pub bin: String,
    vars: BTreeMap<String, String>,
    /// Where the Slayer's login of this device is kept. `None`: nowhere.
    login: Option<std::path::PathBuf>,
    /// What this device calls itself in a login that names none.
    device: Option<String>,
    /// The checkout the client runs in, when it was asked for and is one.
    checkout: Option<checkout::Checkout>,
    /// The terminal of the mux the client runs in, when it was told one.
    terminal: Option<String>,
    /// The processes the client runs under, nearest first, when it was
    /// told.
    above: Vec<u32>,
    /// Where the tokens of the seats taken by hand are kept. `None`:
    /// nowhere.
    seats: Option<std::path::PathBuf>,
    /// What was piped in, when it was asked for.
    piped: Option<Secret>,
    /// What reads old beads. `None`: this client reads none.
    old_store: Option<OldStore>,
    /// What says how far a long command is, while it is at it.
    tells: Option<fn(&str)>,
}

/// Whose token a call goes with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// A session the daemon started: the token it was given.
    Session,
    /// The session in a seat the Slayer took by hand in this terminal:
    /// the token this file holds.
    Seat(std::path::PathBuf),
    /// Everybody else is the Slayer, with the login of this device.
    Slayer,
}

impl Env {
    pub fn new(bin: impl Into<String>) -> Self {
        Self {
            bin: bin.into(),
            vars: BTreeMap::new(),
            login: None,
            device: None,
            checkout: None,
            terminal: None,
            above: Vec::new(),
            seats: None,
            piped: None,
            old_store: None,
            tells: None,
        }
    }

    /// The same environment, in this terminal of the mux. What the
    /// environment of a process says is handed in here, and a name that
    /// could not be the name of a file is none: see `seat`.
    #[must_use]
    pub fn in_terminal(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        self.terminal = seat::is_name(&name).then_some(name);
        self
    }

    /// The same environment, run under these processes, nearest first.
    /// They are listed only when a seat is taken: it costs a process.
    #[must_use]
    pub fn run_under(mut self, above: Vec<u32>) -> Self {
        self.above = above;
        self
    }

    /// The same environment, keeping the tokens of the seats taken by
    /// hand in this directory.
    #[must_use]
    pub fn with_seats_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.seats = Some(dir.into());
        self
    }

    /// The terminal of the mux the client runs in, when it was told one.
    pub fn terminal(&self) -> Option<&str> {
        self.terminal.as_deref()
    }

    /// The processes the client runs under, nearest first.
    pub fn above(&self) -> &[u32] {
        &self.above
    }

    /// Where the token of the seat taken in this terminal is kept. Never
    /// for a session the daemon started: it does not come near the file.
    pub fn seat_file(&self) -> Option<std::path::PathBuf> {
        let file = self.seats.as_ref()?.join(self.terminal.as_ref()?);
        (!self.in_session()).then_some(file)
    }

    /// Whose token a call goes with. In a terminal a seat was taken in,
    /// no call is the Slayer's while the file of the seat is there.
    pub fn caller(&self) -> Caller {
        if self.in_session() {
            return Caller::Session;
        }
        match self.seat_file() {
            Some(file) if seat::is_taken(&file) => Caller::Seat(file),
            _ => Caller::Slayer,
        }
    }

    /// The same environment, with this piped in.
    #[must_use]
    pub fn with_piped(mut self, text: Secret) -> Self {
        self.piped = Some(text);
        self
    }

    /// The same environment, with what is piped into the process. It is
    /// read only for a command that takes the value of a secret. Nothing
    /// is taken from a terminal, and nothing is kept of what is no text.
    #[must_use]
    pub fn with_stdin(self) -> Self {
        let mut stdin = std::io::stdin();
        let mut text = String::new();
        if stdin.is_terminal() || stdin.read_to_string(&mut text).is_err() {
            return self;
        }
        self.with_piped(Secret::new(text))
    }

    /// What was piped in, when it was asked for.
    pub fn piped(&self) -> Option<&Secret> {
        self.piped.as_ref()
    }

    /// The same environment, run in this checkout.
    #[must_use]
    pub fn in_checkout(mut self, checkout: checkout::Checkout) -> Self {
        self.checkout = Some(checkout);
        self
    }

    /// The same environment, with the checkout the process runs in. It is
    /// asked for only when a Project is onboarded: it costs processes.
    #[must_use]
    pub fn in_this_directory(mut self) -> Self {
        self.checkout = checkout::Checkout::here();
        self
    }

    /// The checkout the client runs in, when it was asked for and is one.
    pub fn checkout(&self) -> Option<&checkout::Checkout> {
        self.checkout.as_ref()
    }

    /// The same environment, with what reads old beads.
    #[must_use]
    pub fn with_old_store(mut self, store: OldStore) -> Self {
        self.old_store = Some(store);
        self
    }

    /// What reads old beads, when this client can.
    pub fn old_store(&self) -> Option<OldStore> {
        self.old_store
    }

    /// The same environment, in which somebody reads along: a command that
    /// takes long hands this a line now and then.
    #[must_use]
    pub fn telling(mut self, tells: fn(&str)) -> Self {
        self.tells = Some(tells);
        self
    }

    /// What says how far a long command is, when somebody reads along.
    pub fn tells(&self) -> Option<fn(&str)> {
        self.tells
    }

    /// The same environment, on a device of this name.
    #[must_use]
    pub fn on_device(mut self, name: impl Into<String>) -> Self {
        self.device = Some(name.into());
        self
    }

    /// The same environment, with the name this host gives itself. It is
    /// asked for only when somebody logs in: it costs a process.
    #[must_use]
    pub fn on_this_host(self) -> Self {
        let said = std::process::Command::new("uname").arg("-n").output();
        let name = said.ok().filter(|said| said.status.success());
        match name.and_then(|said| String::from_utf8(said.stdout).ok()) {
            Some(name) if !name.trim().is_empty() => self.on_device(name.trim()),
            _ => self,
        }
    }

    /// The same environment, keeping the Slayer's login in this file.
    #[must_use]
    pub fn with_login_file(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.login = Some(path.into());
        self
    }

    /// Whether a variable is set at all, be it to nothing.
    pub fn is_set(&self, name: &str) -> bool {
        self.vars.contains_key(name)
    }

    /// Whether the client is run by a session: the daemon gave it a token.
    pub fn in_session(&self) -> bool {
        self.is_set(TOKEN_ENV) || self.is_set(TOKEN_FILE_ENV)
    }

    /// The token of the session the client is run by. An error is a file that
    /// cannot be used: then the session is nobody, and never the Slayer.
    pub fn session_token(&self) -> Result<Option<String>, String> {
        if !self.is_set(TOKEN_FILE_ENV) {
            return Ok(self.var(TOKEN_ENV).map(str::to_owned));
        }
        let Some(file) = self.var(TOKEN_FILE_ENV) else {
            return Ok(None);
        };
        match login::read(std::path::Path::new(file)) {
            Ok(None) => Err(format!("{file} holds no token: this session is over")),
            read => read,
        }
    }

    /// What this device calls itself, when it was asked.
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// Where the Slayer's login of this device is kept. Never for a
    /// session: it does not come near the file.
    pub fn login_file(&self) -> Option<&std::path::Path> {
        self.login.as_deref().filter(|_| !self.in_session())
    }

    /// The token a call goes with. A session uses the one it was given, and
    /// only that one. In a terminal a seat was taken in by hand it is the
    /// token of that seat, and never the login, be the token dead or its
    /// file of no use. Everybody else is the Slayer, with the login of
    /// this device. `None`: there is none, and the daemon will say so.
    pub fn token(&self) -> Result<Option<String>, NoToken> {
        match self.caller() {
            Caller::Seat(file) => seat::read(&file).map(Some).map_err(NoToken::Seat),
            Caller::Session | Caller::Slayer => self.login_token(),
        }
    }

    /// The token of whoever takes a seat by hand: the login of this
    /// device, in a terminal a seat was taken in too. A session the daemon
    /// started has only its own.
    pub fn login_token(&self) -> Result<Option<String>, NoToken> {
        match self.login_file() {
            Some(file) => login::read(file).map_err(NoToken::Login),
            None => self.session_token().map_err(NoToken::Session),
        }
    }

    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.vars.insert(name.to_owned(), value.into());
        self
    }

    /// The environment of this process: the variables a client knows, and
    /// no others.
    pub fn from_process() -> Self {
        let names = [
            TOKEN_ENV,
            TOKEN_FILE_ENV,
            PROJECT_ENV,
            DAEMON_ENV,
            CONFIG_ENV,
            STATE_ENV,
            "HOME",
            "XDG_CONFIG_HOME",
        ];
        let vars = names.iter().filter_map(|name| {
            let value = std::env::var(name).ok()?;
            Some(((*name).to_owned(), value))
        });
        let vars: BTreeMap<String, String> = vars.collect();
        let exe = std::env::current_exe().ok();
        let mut bin = exe.map_or_else(|| "maykr".to_owned(), |exe| exe.display().to_string());
        if let Some(home) = vars.get("HOME").filter(|home| !home.is_empty())
            && let Some(rest) = bin.strip_prefix(home.as_str())
            && rest.starts_with('/')
        {
            bin = format!("~{rest}");
        }
        let login = login::path(|name| vars.get(name).cloned());
        let seats = seat::dir(|name| vars.get(name).cloned());
        Self {
            bin,
            vars,
            login,
            device: None,
            checkout: None,
            terminal: None,
            above: Vec::new(),
            seats,
            piped: None,
            old_store: None,
            tells: None,
        }
    }

    /// A variable that is set and not empty.
    pub fn var(&self, name: &str) -> Option<&str> {
        let value = self.vars.get(name)?;
        (!value.is_empty()).then_some(value.as_str())
    }
}

/// A token that is there and cannot be used. Whoever calls is nobody then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoToken {
    /// The one a session was given.
    Session(String),
    /// The one of the seat taken by hand in this terminal.
    Seat(String),
    /// The Slayer's login on this device.
    Login(String),
}

impl fmt::Display for NoToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Session(reason) | Self::Seat(reason) | Self::Login(reason)) = self;
        f.write_str(reason)
    }
}

/// A transport to nowhere: every call says why the daemon is not found.
struct Nowhere {
    reason: String,
}

impl Transport for Nowhere {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        let reason = self.reason.clone();
        Err(TransportError::Unreachable { reason })
    }
}

/// The transport to the daemon the environment names: `MAYKR_DAEMON`, or
/// the socket in the daemon's home on this host. Nothing is connected
/// before the first call.
pub fn connect(env: &Env) -> Box<dyn Transport> {
    let endpoint = match env.var(DAEMON_ENV) {
        Some(text) => text
            .parse::<Endpoint>()
            .map_err(|error| format!("{DAEMON_ENV}: {error}")),
        None => Home::from_env(|name| env.var(name).map(str::to_owned))
            .map(|home| Endpoint::Unix(home.socket()))
            .map_err(|error| error.to_string()),
    };
    match endpoint {
        Ok(endpoint) => Box::new(SocketTransport::new(endpoint)),
        Err(reason) => Box::new(Nowhere { reason }),
    }
}
