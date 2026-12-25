//! A stand-in for the pager on a port of this host. It answers the two
//! questions maykr has, a page of its list and one incident, as the
//! vendor's reference describes them, and keeps what it was asked. Nothing
//! leaves the machine.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maykr_core::Incident;
use serde_json::{Value, json};

/// One question the pager got.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub method: String,
    pub path: String,
    /// The part behind the question mark, taken apart and made plain.
    pub query: Vec<(String, String)>,
    /// The names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    pub fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(key, _)| key == name);
        found.map_or("", |(_, value)| value)
    }

    /// Every value a part of the query has.
    pub fn values(&self, name: &str) -> Vec<&str> {
        let ours = self.query.iter().filter(|(key, _)| key == name);
        ours.map(|(_, value)| value.as_str()).collect()
    }
}

/// What the pager does in place of an answer.
#[derive(Debug, Clone)]
pub enum Trouble {
    /// It ends the connection without a word.
    HangsUp,
    /// It takes the question and says nothing.
    Silent,
    /// It breaks off in the middle of the last page of its list.
    BreaksOff,
    /// It says this, whatever it is asked.
    Says(u16, String, String),
}

#[derive(Debug)]
struct Inner {
    /// The key it takes.
    key: String,
    incidents: Vec<Value>,
    /// The ones that are older than what it shows unless it is asked for
    /// all of them.
    old: Vec<String>,
    /// Goes to the head of the list once a page of it was given.
    slips_in: Option<Value>,
    trouble: Option<Trouble>,
    /// How long it thinks before it answers.
    slow: Duration,
    asked: Vec<Asked>,
}

/// The stand-in. It listens until the process ends.
#[derive(Debug, Clone)]
pub struct Standin {
    address: String,
    inner: Arc<Mutex<Inner>>,
}

/// A key made up now: none is ever in the repository.
pub fn a_key() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("made-up-{}", now.expect("a clock").as_nanos())
}

/// An incident as the pager writes it down, with much maykr has no use for.
pub fn written(incident: &Incident) -> Value {
    json!({
        "id": incident.id,
        "type": "incident",
        "summary": format!("[#{}] {}", incident.number, incident.title),
        "html_url": incident.address,
        "incident_number": incident.number,
        "title": incident.title,
        "created_at": incident.created,
        "updated_at": incident.changed,
        "status": incident.status.as_str(),
        "incident_key": null,
        "service": {
            "id": incident.service,
            "type": "service_reference",
            "summary": incident.service_name,
            "html_url": format!("https://pager.example/services/{}", incident.service),
        },
        "assignments": [{ "at": incident.created, "assignee": { "summary": "Somebody" } }],
        "last_status_change_at": incident.changed,
        "alert_counts": { "all": 1, "triggered": 1, "resolved": 0 },
        "acknowledgements": null,
        "urgency": incident.urgency,
    })
}

impl Standin {
    /// A pager without an incident that takes this key.
    pub fn start(key: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this host");
        let address = format!("http://{}", listener.local_addr().expect("an address"));
        let inner = Arc::new(Mutex::new(Inner {
            key: key.to_owned(),
            incidents: Vec::new(),
            old: Vec::new(),
            slips_in: None,
            trouble: None,
            slow: Duration::ZERO,
            asked: Vec::new(),
        }));
        let standin = Self { address, inner };
        let here = standin.clone();
        thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let here = here.clone();
                // A client that went away is no concern of the pager's.
                thread::spawn(move || here.serve(&client).ok());
            }
        });
        standin
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// Puts an incident there, in place of the one with its id.
    pub fn put(&self, incident: &Incident) {
        self.put_raw(written(incident));
    }

    /// Puts one there as the pager would write it down.
    pub fn put_raw(&self, incident: Value) {
        let mut inner = self.inner();
        let same = |held: &&mut Value| held["id"] == incident["id"];
        match inner.incidents.iter_mut().find(same) {
            Some(held) => *held = incident,
            None => inner.incidents.push(incident),
        }
    }

    /// Puts one there that is older than the pager shows unasked.
    pub fn put_old(&self, incident: &Incident) {
        self.put(incident);
        self.inner().old.push(incident.id.to_string());
    }

    /// This one comes to the head of the list as soon as a page of it was
    /// given: every later page begins with what the one before ended with.
    pub fn slips_in(&self, incident: &Incident) {
        self.inner().slips_in = Some(written(incident));
    }

    /// From now on it takes this key and no other.
    pub fn takes(&self, key: &str) {
        self.inner().key = key.to_owned();
    }

    /// From now on it does this; `None` ends it.
    pub fn trouble(&self, trouble: Option<Trouble>) {
        self.inner().trouble = trouble;
    }

    /// From now on every answer takes so long.
    pub fn slow(&self, slow: Duration) {
        self.inner().slow = slow;
    }

    /// Everything it was asked, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.inner().asked.clone()
    }

    fn serve(&self, client: &TcpStream) -> std::io::Result<()> {
        client.set_read_timeout(Some(Duration::from_secs(5)))?;
        let asked = read(client)?;
        let (trouble, slow) = {
            let mut inner = self.inner();
            inner.asked.push(asked.clone());
            (inner.trouble.clone(), inner.slow)
        };
        thread::sleep(slow);
        let (status, more, body) = match &trouble {
            Some(Trouble::HangsUp) => return Ok(()),
            Some(Trouble::Silent) => {
                thread::sleep(Duration::from_secs(20));
                return Ok(());
            }
            Some(Trouble::Says(status, more, body)) => (*status, more.clone(), body.clone()),
            Some(Trouble::BreaksOff) | None => {
                let (status, body) = self.inner().answer(&asked);
                (status, String::new(), body.to_string())
            }
        };
        let whole = body.len();
        let last = body.contains("\"more\":false");
        let sent = match trouble {
            Some(Trouble::BreaksOff) if last => &body[..whole / 2],
            _ => &body,
        };
        let mut client = client;
        write!(
            client,
            "HTTP/1.1 {status} Said\r\nContent-Type: application/json\r\n{more}Content-Length: \
             {whole}\r\nConnection: close\r\n\r\n{sent}"
        )
    }
}

impl Inner {
    /// What the pager says to a question it can answer.
    fn answer(&mut self, asked: &Asked) -> (u16, Value) {
        let refused = |status, message: &str| (status, json!({ "error": { "message": message } }));
        if asked.header("authorization") != format!("Token token={}", self.key) {
            return refused(401, "Invalid Token");
        }
        if let Some(id) = asked.path.strip_prefix("/incidents/") {
            return match self.incidents.iter().find(|held| held["id"] == id) {
                Some(incident) => (200, json!({ "incident": incident })),
                None => refused(404, "Not Found"),
            };
        }
        if asked.path != "/incidents" {
            return refused(404, "Not Found");
        }
        let number = |name: &str, unless: usize| {
            let given = asked.values(name).first().map(|value| value.parse());
            given.map_or(unless, |number| number.expect("a number"))
        };
        let (limit, offset) = (number("limit", 25), number("offset", 0));
        if limit > 100 || limit + offset > 10_000 {
            return refused(400, "Invalid Input Provided");
        }
        let (every, statuses) = (asked.values("date_range"), asked.values("statuses[]"));
        let shown = |held: &&Value| {
            let has = |list: &[String]| list.iter().any(|id| held["id"] == id.as_str());
            let status = held["status"].as_str().unwrap_or_default();
            (every == ["all"] || !has(&self.old))
                && (statuses.is_empty() || statuses.contains(&status))
        };
        let shown: Vec<&Value> = self.incidents.iter().filter(shown).collect();
        let page: Vec<&&Value> = shown.iter().skip(offset).take(limit).collect();
        let more = offset + page.len() < shown.len();
        let answer = json!({
            "incidents": page, "limit": limit, "offset": offset, "total": null, "more": more,
        });
        if let Some(incident) = self.slips_in.take() {
            self.incidents.insert(0, incident);
        }
        (200, answer)
    }
}

/// Reads one question to its end.
fn read(client: &TcpStream) -> std::io::Result<Asked> {
    let mut reader = BufReader::new(client);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split(' ');
    let method = words.next().unwrap_or_default().to_owned();
    let target = words.next().unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut asked = Asked {
        method,
        path: path.to_owned(),
        ..Asked::default()
    };
    for part in query.split('&').filter(|part| !part.is_empty()) {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        asked.query.push((plain(name), plain(value)));
    }
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.split_once(':') else {
            break;
        };
        let value = value.trim().to_owned();
        asked.headers.push((name.to_ascii_lowercase(), value));
    }
    let length = asked.header("content-length").parse().unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    asked.body = String::from_utf8_lossy(&body).into_owned();
    Ok(asked)
}

/// A part of an address without its percent signs.
fn plain(text: &str) -> String {
    let mut parts = text.split('%');
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (code, rest) = part.split_at(2);
        let code = u8::from_str_radix(code, 16).expect("two digits");
        plain.push(char::from(code));
        plain.push_str(rest);
    }
    plain
}
