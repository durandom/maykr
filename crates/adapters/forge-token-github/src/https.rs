//! The way to the forge over HTTPS: one POST that asks for the token of an
//! installation.
//!
//! The call follows no redirect, uses no proxy out of the environment and
//! has a time limit. The JWT goes into the `Authorization` header. What
//! the forge says beside a token is not kept: of an answer that is no
//! token only its status is passed on.

use std::io::Read;
use std::time::Duration;

use crate::{Ask, Reply, Transport, Unreachable};

/// The API of the forge.
pub const API: &str = "https://api.github.com";

/// How long the forge may take to answer.
const PATIENCE: Duration = Duration::from_secs(15);

/// No answer with a token is longer than this, in bytes.
const BODY_LIMIT: u64 = 128 * 1024;

/// The forge, asked over HTTPS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsTransport {
    api: String,
}

impl Default for HttpsTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether an address is one of this host alone, by its number.
pub(crate) fn loopback(api: &str) -> bool {
    api.strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

impl HttpsTransport {
    /// The API of the forge itself.
    pub fn new() -> Self {
        Self {
            api: API.to_owned(),
        }
    }

    /// The API at another address: `https://host` with nothing after it,
    /// or a port of this host by its number (`http://127.0.0.1:<port>`),
    /// which is the one address a JWT goes to without TLS.
    pub fn to(api: &str) -> Result<Self, String> {
        let host = api.strip_prefix("https://");
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        let plain = host.is_some_and(|host| !host.is_empty() && host.chars().all(named));
        if !plain && !loopback(api) {
            return Err(format!(
                "{api:?} is no address of a forge: https://<host>, with nothing after it"
            ));
        }
        Ok(Self {
            api: api.to_owned(),
        })
    }
}

fn unreachable(reason: &str) -> Unreachable {
    Unreachable {
        reason: reason.to_owned(),
    }
}

impl Transport for HttpsTransport {
    fn ask(&mut self, ask: &Ask<'_>) -> Result<Reply, Unreachable> {
        let agent = ureq::AgentBuilder::new()
            .timeout(PATIENCE)
            .redirects(0)
            .try_proxy_from_env(false)
            .https_only(!loopback(&self.api))
            .build();
        let url = format!(
            "{}/app/installations/{}/access_tokens",
            self.api, ask.installation
        );
        let sent = agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", ask.bearer))
            .set("Accept", "application/vnd.github+json")
            .set("X-GitHub-Api-Version", "2022-11-28")
            .set("User-Agent", "maykr-forge-token")
            .set("Content-Type", "application/json")
            .send_string(ask.body);
        let response = match sent {
            Ok(response) => response,
            // An answer that says no: its status, and nothing it said.
            Err(ureq::Error::Status(status, _)) => {
                return Ok(Reply {
                    status,
                    body: String::new(),
                });
            }
            // The kind of the failure only: its text would name the
            // address.
            Err(ureq::Error::Transport(failure)) => {
                return Err(unreachable(&failure.kind().to_string()));
            }
        };
        let status = response.status();
        if status != 201 {
            return Ok(Reply {
                status,
                body: String::new(),
            });
        }
        let mut body = String::new();
        let read = response
            .into_reader()
            .take(BODY_LIMIT + 1)
            .read_to_string(&mut body);
        match read {
            Ok(_) if body.len() as u64 <= BODY_LIMIT => Ok(Reply { status, body }),
            Ok(_) => Err(unreachable("the answer is too long")),
            Err(_) => Err(unreachable("the answer broke off")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jwt_goes_out_over_tls_or_to_this_host_and_nowhere_else() {
        assert_eq!(HttpsTransport::new().api, API);
        for good in [
            "https://api.github.com",
            "https://forge.example:8443",
            "http://127.0.0.1:4821",
        ] {
            assert!(HttpsTransport::to(good).is_ok(), "{good}");
        }
        for bad in [
            "http://api.github.com",
            "http://127.0.0.1",
            "http://127.0.0.1:80/path",
            "http://127.0.0.1:80@forge.example",
            "http://localhost:80",
            "https://",
            "https://user:pass@forge.example",
            "https://forge.example/api/v3",
            "https://forge.example?x",
            "ftp://forge.example",
            "",
        ] {
            assert!(HttpsTransport::to(bad).is_err(), "{bad}");
        }
    }
}
