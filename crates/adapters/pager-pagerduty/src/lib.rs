//! The pager on PagerDuty (`maykr_core::Pager`).
//!
//! It asks two questions, each a GET, and writes nothing there:
//!
//! - `GET /incidents` for everything that is triggered or acknowledged,
//!   with `date_range=all`: unasked, the pager leaves out what is older
//!   than a month. A page holds a hundred at most, and the pager gives no
//!   more than ten thousand. Every page is read, or the list is an error.
//! - `GET /incidents/<id>` for one, over or not.
//!
//! # Where the key is
//!
//! In a file on the daemon's host, for its owner alone. It is read anew
//! for every question and kept nowhere, so another key takes effect at
//! once. It goes to the pager in a header, over TLS, and is never part of
//! a command line, an address or a reason. A redirect is not followed and
//! no proxy is taken from the environment: the key would go there.
//!
//! Every reason is a fixed text or the number of a status. Nothing the
//! pager said and nothing out of a file is repeated in one.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maykr_core::{Incident, IncidentId, IncidentStatus, Pager, PagerError, ServiceId};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// How long one question may take.
const PATIENCE: Duration = Duration::from_secs(10);

/// After how long no further page of a list is asked for.
const LIST_PATIENCE: Duration = Duration::from_secs(40);

/// How many incidents a page holds: the most the pager gives.
const PAGE: usize = 100;

/// The pager gives nothing beyond this place of a list.
const LAST: usize = 10_000;

/// No page is longer than this, in bytes.
const BODY_LIMIT: u64 = 4 * 1024 * 1024;

/// No key is longer than this, in bytes.
const KEY_LIMIT: u64 = 1024;

/// The pager, asked over HTTPS.
#[derive(Debug, Clone)]
pub struct PagerDuty {
    api: String,
    key: PathBuf,
    patience: Duration,
    list_patience: Duration,
}

impl PagerDuty {
    /// The pager at this address, asked with the key in this file. The
    /// address is `https://<host>` with nothing after it, or a port of this
    /// host by its number (`http://127.0.0.1:<port>`), for a test.
    pub fn new(api: &str, key: &Path) -> Result<Self, String> {
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        let host = api.strip_prefix("https://");
        let plain = host.is_some_and(|host| !host.is_empty() && host.chars().all(named));
        if !plain && !loopback(api) {
            return Err(format!(
                "{api:?} is no address of a pager: https://<host>, with nothing after it"
            ));
        }
        Ok(Self {
            api: api.to_owned(),
            key: key.to_owned(),
            patience: PATIENCE,
            list_patience: LIST_PATIENCE,
        })
    }

    /// The same pager with other limits: how long one question may take,
    /// and after how long no further page is asked for.
    #[must_use]
    pub const fn with_patience(mut self, question: Duration, list: Duration) -> Self {
        self.patience = question;
        self.list_patience = list;
        self
    }

    /// Asks one question. `None`: there is no such thing at the pager.
    fn get<A: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Option<A>, PagerError> {
        let key = read_key(&self.key).map_err(|reason| PagerError::KeyRefused {
            reason: reason.to_owned(),
        })?;
        let agent = ureq::AgentBuilder::new()
            .timeout(self.patience)
            .redirects(0)
            .try_proxy_from_env(false)
            .https_only(!loopback(&self.api))
            .build();
        let mut question = agent
            .get(&format!("{}{path}", self.api))
            .set("Authorization", &format!("Token token={}", key.0))
            .set("Accept", "application/vnd.pagerduty+json;version=2")
            .set("User-Agent", "maykr-pager");
        for (name, value) in query {
            question = question.query(name, value);
        }
        let (status, response) = match question.call() {
            Ok(response) => (response.status(), Some(response)),
            Err(ureq::Error::Status(status, _)) => (status, None),
            // The kind of the failure only: its text names the address.
            Err(ureq::Error::Transport(failure)) => {
                return Err(unreachable(failure.kind().to_string()));
            }
        };
        let response = match (status, response) {
            (200, Some(response)) => response,
            (401 | 403, _) => {
                let reason = format!("it refuses the one it is asked with, status {status}");
                return Err(PagerError::KeyRefused { reason });
            }
            (404, _) => return Ok(None),
            _ => return Err(unreachable(format!("it says no, status {status}"))),
        };
        let mut body = Vec::new();
        let answer = response.into_reader();
        match answer.take(BODY_LIMIT + 1).read_to_end(&mut body) {
            Ok(_) if body.len() as u64 <= BODY_LIMIT => {}
            Ok(_) => return Err(incomplete("it is too long")),
            Err(_) => return Err(incomplete("it broke off")),
        }
        let read = serde_json::from_slice(&body);
        read.map(Some)
            .map_err(|_| incomplete("it cannot be read as one"))
    }
}

impl Pager for PagerDuty {
    fn open(&self) -> Result<Vec<Incident>, PagerError> {
        let begun = Instant::now();
        let mut open = Vec::new();
        // The list moves while it is read: one that slips to the next page
        // is there twice.
        let mut seen = BTreeSet::new();
        let mut offset = 0;
        loop {
            let query = [
                ("date_range", "all"),
                ("statuses[]", IncidentStatus::Triggered.as_str()),
                ("statuses[]", IncidentStatus::Acknowledged.as_str()),
                ("limit", &PAGE.to_string()),
                ("offset", &offset.to_string()),
            ];
            let page: Option<Page> = self.get("/incidents", &query)?;
            let page = page.ok_or_else(|| unreachable("it knows no list of incidents"))?;
            let given = page.incidents.len();
            offset += given;
            for held in page.incidents {
                let incident = held.read()?;
                let over = incident.status == IncidentStatus::Resolved;
                if !over && seen.insert(incident.id.clone()) {
                    open.push(incident);
                }
            }
            if !page.more {
                return Ok(open);
            }
            if given == 0 || offset + PAGE > LAST {
                return Err(incomplete("the list has no end"));
            }
            if begun.elapsed() >= self.list_patience {
                return Err(incomplete("the list takes too long"));
            }
        }
    }

    fn incident(&self, id: &IncidentId) -> Result<Option<Incident>, PagerError> {
        let one: Option<One> = self.get(&format!("/incidents/{id}"), &[])?;
        let Some(One { incident }) = one else {
            return Ok(None);
        };
        let incident = incident.read()?;
        if incident.id != *id {
            return Err(incomplete("it is about another incident"));
        }
        Ok(Some(incident))
    }
}

/// Whether an address is one of this host alone, by its number.
fn loopback(api: &str) -> bool {
    api.strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

fn unreachable(reason: impl Into<String>) -> PagerError {
    PagerError::Unreachable {
        reason: reason.into(),
    }
}

fn incomplete(reason: &str) -> PagerError {
    PagerError::Incomplete {
        reason: reason.to_owned(),
    }
}

/// The key, which no `Debug` form shows.
struct Key(String);

/// Reads the key. No reason says what is in the file or where it lies.
fn read_key(path: &Path) -> Result<Key, &'static str> {
    let file = fs::File::open(path).map_err(|_| "its file cannot be opened")?;
    let meta = file.metadata().map_err(|_| "its file cannot be read")?;
    if !meta.is_file() {
        return Err("what should be its file is none");
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("its file is there for others than its owner");
    }
    let mut text = String::new();
    let read = file.take(KEY_LIMIT + 1).read_to_string(&mut text);
    let key = text.trim();
    let whole = read.is_ok() && text.len() as u64 <= KEY_LIMIT;
    if !whole || key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("its file holds no key");
    }
    Ok(Key(key.to_owned()))
}

/// A page of the list.
#[derive(Deserialize)]
struct Page {
    incidents: Vec<Held>,
    /// Whether another page follows. An answer without it is no page.
    more: bool,
}

/// The answer about one incident.
#[derive(Deserialize)]
struct One {
    incident: Held,
}

/// An incident as the pager writes it down, as far as it is read. What
/// nobody needs may be missing.
#[derive(Deserialize)]
struct Held {
    id: IncidentId,
    status: IncidentStatus,
    last_status_change_at: String,
    service: Service,
    incident_number: Option<u64>,
    title: Option<String>,
    summary: Option<String>,
    urgency: Option<String>,
    created_at: Option<String>,
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct Service {
    id: ServiceId,
    summary: Option<String>,
}

impl Held {
    fn read(self) -> Result<Incident, PagerError> {
        if self.last_status_change_at.is_empty() {
            return Err(incomplete("an incident says not when it changed"));
        }
        let title = self.title.filter(|title| !title.is_empty());
        Ok(Incident {
            id: self.id,
            number: self.incident_number.unwrap_or_default(),
            status: self.status,
            changed: self.last_status_change_at,
            title: title.or(self.summary).unwrap_or_default(),
            service: self.service.id,
            service_name: self.service.summary.unwrap_or_default(),
            urgency: self.urgency.unwrap_or_default(),
            created: self.created_at.unwrap_or_default(),
            address: self.html_url.unwrap_or_default(),
        })
    }
}
