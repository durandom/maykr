//! Where the daemon listens, as its own configuration names it.
//!
//! ```text
//! <config>/daemon.toml
//!     listen = "100.64.0.5:7411"    one address of this host, and a port
//!     rhythm = 2                    seconds a Project rests between two beats
//!     log_calls = true              a line per answered request in the log
//!     namespace = "maykr"            first part of session and branch names
//!     apps = ["laptop"]             the apps that are asked to show a session,
//!                                   by the labels they were given; without the
//!                                   line every one that is connected, with []
//!                                   none
//!     hud = false                   the daemon keeps no HUD on its host; without
//!                                   the line it keeps one (`standing`)
//!     trust = "none"                who a call by the socket without a token
//!                                   is: nobody ("login", the default) or the
//!                                   Slayer
//!
//!     [author]                      who the daemon's own commits are by
//!     name = "maykr"
//!     email = "maykr@localhost"
//!
//!     [backup]                      the copies of every Project's work
//!     every = 21600                 seconds between two copies of a Project
//!     keep = 28                     copies kept of each, here and at the target
//!     to = "dir:/mnt/backups"       where they are shipped: a directory a
//!                                   person marked (`maykr_daemon::TARGET_MARK`)
//! ```
//!
//! The daemon always listens on the socket in its home, for the clients of
//! its own host. It listens over TCP only on the address this file names:
//! no variable of the environment and no default opens a port. An address
//! that means "every interface of this host" is refused, in the file and
//! by the listener itself: which networks reach the daemon is a decision,
//! and a wildcard makes it for whoever plugs in the next cable.
//!
//! With `trust = "none"` whoever comes by the socket without a token is
//! the Slayer, as in vega 1.0: the socket is its user's alone. Whoever
//! comes over TCP without a token is nobody whatever `trust` says, on the
//! loopback too. So such a daemon may listen on an address as well: a
//! session on another host shows its token there, and the Slayer comes
//! through ssh as the daemon's user, or logs in.

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use maykr_api::Trust;
use serde::Deserialize;
use thiserror::Error;

use crate::backups::Plan;

use crate::{Endpoint, FilesError, Home, Listener};

/// The name of the daemon's own file in its configuration tree.
pub const DAEMON_FILE: &str = "daemon.toml";

/// One address of this host and a port, to listen on over TCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenAddress(SocketAddr);

/// Why a text is no address to listen on.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ListenError {
    /// A name is not taken: what it stands for is decided elsewhere, and
    /// may be every interface.
    #[error(
        "{text:?} is no address to listen on: write one address of this host in numbers and a port, as in 127.0.0.1:7411 or [::1]:7411"
    )]
    NotAnAddress { text: String },

    #[error(
        "{address} means every interface of this host: the daemon listens on one address that is named, never on all"
    )]
    Wildcard { address: SocketAddr },

    /// Port 0 lets the system choose. Only a test on the loopback wants that.
    #[error("{address} names no port")]
    NoPort { address: SocketAddr },
}

/// Whether an address stands for every interface: `0.0.0.0`, `::`, and
/// the first of them written as an address of the second kind.
fn is_wildcard(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_unspecified(),
        IpAddr::V6(v6) => {
            v6.is_unspecified() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_unspecified())
        }
    }
}

impl FromStr for ListenAddress {
    type Err = ListenError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Ok(address) = text.parse::<SocketAddr>() else {
            return Err(ListenError::NotAnAddress {
                text: text.to_owned(),
            });
        };
        if is_wildcard(address.ip()) {
            return Err(ListenError::Wildcard { address });
        }
        if address.port() == 0 && !address.ip().is_loopback() {
            return Err(ListenError::NoPort { address });
        }
        Ok(Self(address))
    }
}

impl fmt::Display for ListenAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl ListenAddress {
    pub const fn addr(&self) -> SocketAddr {
        self.0
    }

    /// The same address, for a listener.
    pub fn endpoint(&self) -> Endpoint {
        Endpoint::Tcp(self.0.to_string())
    }
}

/// `daemon.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    listen: Option<String>,
    rhythm: Option<u64>,
    log_calls: Option<bool>,
    namespace: Option<String>,
    apps: Option<Vec<String>>,
    hud: Option<bool>,
    trust: Option<String>,
    author: Option<Author>,
    backup: Option<BackupFile>,
}

/// The part about the backups, as it is written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupFile {
    every: Option<u64>,
    keep: Option<usize>,
    to: Option<String>,
}

/// How the work is backed up: `[backup]` in the daemon's own file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupConfig {
    pub plan: Plan,
    /// The directory every copy is shipped to. `None`: the copies stay on
    /// the daemon's host, and are lost with it.
    pub to: Option<PathBuf>,
}

impl BackupFile {
    fn read(self) -> Result<BackupConfig, String> {
        let default = Plan::default();
        if self.every == Some(0) {
            return Err("[backup] every is zero: a backup would follow the other".to_owned());
        }
        if self.keep == Some(0) {
            return Err("[backup] keep is zero: no backup would be left".to_owned());
        }
        let to = match self.to.as_deref() {
            None => None,
            Some(text) => match text.strip_prefix("dir:") {
                Some(path) if Path::new(path).is_absolute() => Some(PathBuf::from(path)),
                _ => {
                    return Err(format!(
                        "[backup] to = {text:?} is no target: write dir:<absolute path>, the \
                         directory of another host where it is mounted"
                    ));
                }
            },
        };
        Ok(BackupConfig {
            plan: Plan {
                every: self.every.map_or(default.every, Duration::from_secs),
                keep: self.keep.unwrap_or(default.keep),
            },
            to,
        })
    }
}

/// Who the commits the daemon itself makes are by: the merge of a
/// landing, and the merge a check runs on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
    pub email: String,
}

impl Default for Author {
    fn default() -> Self {
        Self {
            name: "maykr".to_owned(),
            email: "maykr@localhost".to_owned(),
        }
    }
}

/// What the daemon's own file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonConfig {
    /// The address to listen on over TCP. `None`: only the socket of the
    /// daemon's host.
    pub listen: Option<ListenAddress>,
    /// How long a Project rests between two beats when nothing stirs it.
    pub rhythm: Duration,
    /// Whether every answered request gets a line in the daemon's log:
    /// its verb, how long it waited and how long it took, and nothing of
    /// what it held.
    pub log_calls: bool,
    /// The first part of the names the daemon gives: of its sessions in
    /// the mux and of the branches of the seats. `None`: what each tool's
    /// adapter uses when told nothing.
    pub namespace: Option<String>,
    /// The apps that are asked to show a session which is opened or gone
    /// to, by the labels a person gave them. `None`: every app that is
    /// connected to the mux. A list with nothing in it: no app.
    pub apps: Option<Vec<String>>,
    /// Whether the daemon keeps a HUD on its own host.
    pub hud: bool,
    /// Who a call by the socket without a token is. Unless the file says
    /// otherwise, nobody: the Slayer logs in.
    pub trust: Trust,
    pub author: Author,
    /// How often the work is copied, how many copies are kept, and where
    /// they go.
    pub backup: BackupConfig,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            listen: None,
            rhythm: crate::DEFAULT_RHYTHM,
            log_calls: false,
            namespace: None,
            apps: None,
            hud: true,
            trust: Trust::default(),
            author: Author::default(),
            backup: BackupConfig::default(),
        }
    }
}

impl DaemonConfig {
    /// Reads `daemon.toml` from the configuration tree of the home.
    /// Without the file the daemon listens on its socket and nowhere else.
    pub fn read(home: &Home) -> Result<Self, FilesError> {
        let path = home.config().join(DAEMON_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                let reason = error.to_string();
                return Err(FilesError::Unreadable { path, reason });
            }
        };
        let invalid = |reason: String| FilesError::Invalid {
            path: path.clone(),
            reason,
        };
        let file: File = toml::from_str(&text).map_err(|error| invalid(error.to_string()))?;
        let listen = match file.listen {
            Some(text) => Some(
                text.parse()
                    .map_err(|e: ListenError| invalid(e.to_string()))?,
            ),
            None => None,
        };
        if file.rhythm == Some(0) {
            return Err(invalid(
                "the rhythm is zero: the beats would never rest".to_owned(),
            ));
        }
        let author = file.author.unwrap_or_default();
        if author.name.trim().is_empty() || author.email.trim().is_empty() {
            return Err(invalid("[author] needs a name and an email".to_owned()));
        }
        if file
            .namespace
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
        {
            return Err(invalid("the namespace is empty".to_owned()));
        }
        let trust = match file.trust.as_deref() {
            None | Some("login") => Trust::Login,
            Some("none") => Trust::None,
            Some(other) => {
                return Err(invalid(format!(
                    "trust is {other:?}: write \"login\" or \"none\""
                )));
            }
        };
        let default = Self::default();
        let backup = match file.backup {
            Some(backup) => backup.read().map_err(invalid)?,
            None => default.backup,
        };
        Ok(Self {
            backup,
            listen,
            rhythm: file.rhythm.map_or(default.rhythm, Duration::from_secs),
            log_calls: file.log_calls.unwrap_or(default.log_calls),
            namespace: file.namespace,
            apps: file.apps,
            hud: file.hud.unwrap_or(default.hud),
            trust,
            author,
        })
    }

    /// Every place the daemon listens: the socket in its home, and the
    /// address the file names when it names one. Nothing else.
    pub fn endpoints(&self, home: &Home) -> Vec<Endpoint> {
        let mut endpoints = vec![Endpoint::Unix(home.socket())];
        endpoints.extend(self.listen.map(|address| address.endpoint()));
        endpoints
    }

    /// Starts to listen, on every one of these places and on no other.
    /// The daemon takes its listeners from here: an address that this
    /// file does not name is never listened on.
    pub fn listeners(&self, home: &Home) -> io::Result<Vec<Listener>> {
        let endpoints = self.endpoints(home);
        endpoints.iter().map(Listener::bind).collect()
    }
}
