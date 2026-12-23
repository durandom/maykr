//! Where the daemon listens, as its own configuration names it.
//!
//! ```text
//! <config>/daemon.toml
//!     listen = "100.64.0.5:7411"    one address of this host, and a port
//! ```
//!
//! The daemon always listens on the socket in its home, for the clients of
//! its own host. It listens over TCP only on the address this file names:
//! no variable of the environment and no default opens a port. An address
//! that means "every interface of this host" is refused, in the file and
//! by the listener itself: which networks reach the daemon is a decision,
//! and a wildcard makes it for whoever plugs in the next cable.

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;

use serde::Deserialize;
use thiserror::Error;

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
}

/// What the daemon's own file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DaemonConfig {
    /// The address to listen on over TCP. `None`: only the socket of the
    /// daemon's host.
    pub listen: Option<ListenAddress>,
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
        Ok(Self { listen })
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
