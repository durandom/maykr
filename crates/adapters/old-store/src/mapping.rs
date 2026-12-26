//! What becomes of an old bead.
//!
//! An export holds one JSON object per line. A field that is absent is
//! empty. What maykr has no field for becomes a comment when it is a text
//! of its own, and otherwise words in `OldBead::was`. What stays behind is
//! counted. No person is named outside the text of a comment, and neither
//! is a host.
//!
//! A line that cannot be read stops all of it. The error names the line by
//! its number and says why. It never repeats what stands there.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::protocol::{ADOPTED, INBOX};
use maykr_core::steering::is_reserved_label;
use maykr_core::{Backlog, BeadId, BeadKind, LeftOut, OldBead, OldComment, Timestamp};
use serde_json::{Map, Value};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

/// The label of the bead an old coordinator kept its board on. The Project
/// has a tracker of its own, so this one comes over closed.
const BOARD: &str = "uac-tracker";

/// The kinds that are the machinery of the old store, not work.
const MACHINERY: &[&str] = &[
    "agent", "role", "rig", "convoy", "slot", "message", "event", "molecule", "gate",
];

/// The state of a bead that was deleted: a line with its id is left of it.
const DELETED: &str = "tombstone";

/// The key of a bead the tool keeps for a while and then takes away.
const SHORT_LIVED: &str = "ephemeral";

/// The dates that become words, and what each is called.
const DATES: &[(&str, &str)] = &[
    ("created", "created_at"),
    ("changed", "updated_at"),
    ("started", "started_at"),
    ("closed", "closed_at"),
    ("deferred until", "defer_until"),
    ("due", "due_at"),
];

/// How many links without a place here are named. The rest is a number.
const LINKS: usize = 3;

/// How many characters of one old word go into the words of a bead.
const WORD: usize = 100;

/// How many characters the store here holds of an id and of a label.
const NAME: usize = 255;

/// How many bytes it holds of a title.
const TITLE: usize = 500;

/// Reads an export: the beads that come over, the oldest first, and how
/// much of what stays behind.
pub fn read(text: &str) -> Result<Backlog, String> {
    let mut left = Left::default();
    let mut beads = Vec::new();
    let mut lines = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let bead = read_line(line, &mut left)
            .map_err(|error| format!("line {} cannot be read: {error}", index + 1))?;
        if let Some((_, bead)) = &bead
            && let Some(first) = lines.insert(bead.id.clone(), index + 1)
        {
            return Err(format!(
                "line {} cannot be read: its bead stands in line {first} already. An old store \
                 holds each once, so another one may be missing: export it anew",
                index + 1
            ));
        }
        beads.extend(bead);
    }
    beads.sort_by_key(|(created, _)| *created);
    Ok(Backlog {
        beads: beads.into_iter().map(|(_, bead)| bead).collect(),
        left_out: left.counted(),
    })
}

/// What does not come over, by its sort.
#[derive(Default)]
struct Left(BTreeMap<String, u32>);

impl Left {
    fn count(&mut self, what: impl Into<String>, many: usize) {
        if many > 0 {
            let many = u32::try_from(many).unwrap_or(u32::MAX);
            let count = self.0.entry(what.into()).or_default();
            *count = count.saturating_add(many);
        }
    }

    fn counted(self) -> Vec<LeftOut> {
        let entry = |(what, count)| LeftOut { what, count };
        self.0.into_iter().map(entry).collect()
    }
}

/// Reads one line. Gives the bead with the time it was created at, or
/// nothing when it stays behind.
fn read_line(
    line: &str,
    left: &mut Left,
) -> Result<Option<(Option<OffsetDateTime>, OldBead)>, String> {
    let value: Value = serde_json::from_str(line)
        .map_err(|error| format!("it is no JSON from column {} on", error.column()))?;
    if value.get("_type").is_some_and(|sort| sort != "issue") {
        left.count("lines that are no bead", 1);
        return Ok(None);
    }
    let old = Fields::of(&value, "the bead")?;
    if is_ours(&old) {
        return Err(
            "maykr wrote this bead. The store is one maykr keeps for a Project, and no old one"
                .to_owned(),
        );
    }
    let (kind, state) = (old.text("issue_type")?, old.text("status")?);
    let kind = if kind.is_empty() { "task" } else { kind };
    let state = if state.is_empty() { "open" } else { state };
    if MACHINERY.contains(&kind) {
        left.count(format!("{kind} beads"), 1);
        return Ok(None);
    }
    if state == DELETED {
        left.count("deleted beads", 1);
        return Ok(None);
    }
    // The tool's own, whatever its kind: mail, what an agent is at. Only an
    // export that was asked for all there is holds such a bead.
    if old.get(SHORT_LIVED).and_then(Value::as_bool) == Some(true) {
        left.count("short-lived beads", 1);
        return Ok(None);
    }

    let id = old.text("id")?.parse();
    let id: BeadId = id.map_err(|_| "id of the bead is no bead id".to_owned())?;
    let title = old.text("title")?;
    if title.trim().is_empty() {
        return Err("the bead has no title".to_owned());
    }
    if id.as_str().starts_with('-') {
        return Err(
            "the id begins with a dash, and the store here reads that as an option".to_owned(),
        );
    }
    holds(
        "the id has",
        id.as_str().chars().count(),
        "characters",
        NAME,
    )?;
    holds("the title takes", title.len(), "bytes", TITLE)?;
    for key in ["owner", "assignee"] {
        let named = !old.text(key)?.trim().is_empty();
        left.count("owners and assignees", usize::from(named));
    }
    let entries = match old.get("metadata") {
        None => 0,
        Some(entries) => entries.as_object().map_or(1, Map::len),
    };
    left.count("metadata entries", entries);

    let labels = labels(&old, left)?;
    let links = Links::of(&old)?;
    let bead = OldBead {
        id,
        kind: kind_here(kind, state),
        closed: state == "closed" || labels.contains(BOARD),
        title: title.to_owned(),
        description: old.text("description")?.to_owned(),
        acceptance: old.text("acceptance_criteria")?.to_owned(),
        comments: comments(&old)?,
        was: was(&old, kind, state, &links.others)?,
        parent: links.parent,
        dependencies: links.dependencies,
        labels,
    };
    Ok(Some((old.time("created_at")?, bead)))
}

/// Whether maykr wrote a bead: into a store it keeps for a Project. There
/// the one who made a bead, and the author of a comment, is a time and a
/// name (`Envelope` of the store adapter), and a bead that came over has
/// the mark of that among the entries.
fn is_ours(old: &Fields) -> bool {
    let wrote = |by: Option<&Value>| {
        let words = by.and_then(Value::as_str).and_then(|by| by.split_once(' '));
        words.is_some_and(|(at, by)| {
            let at = at.strip_prefix("at=");
            at.is_some_and(|at| at.parse::<u64>().is_ok()) && by.starts_with("by=")
        })
    };
    let comments = old.get("comments").and_then(Value::as_array);
    let mut authors = comments.into_iter().flatten().map(|c| c.get("author"));
    let entries = old.get("metadata").and_then(|held| held.get("data"));
    wrote(old.get("created_by"))
        || authors.any(wrote)
        || entries.is_some_and(|held| held.get(ADOPTED).is_some())
}

/// Fails when the store here has no room for a text of this length. Its
/// tool would say so itself, but only at the piece the bead is in, and the
/// pieces before that one would be there.
fn holds(what: &str, length: usize, of: &str, most: usize) -> Result<(), String> {
    if length <= most {
        return Ok(());
    }
    Err(format!(
        "{what} {length} {of}, and the store here holds {most}"
    ))
}

/// The kind a bead has here. Every kind that is not one of ours is a task.
/// So is a decision that is open: here that is a question in the Inbox with
/// a seat that waits for the answer.
fn kind_here(kind: &str, state: &str) -> BeadKind {
    match kind {
        "epic" => BeadKind::Epic,
        "bug" => BeadKind::Bug,
        "idea" => BeadKind::Idea,
        "decision" if state == "closed" => BeadKind::Decision,
        _ => BeadKind::Task,
    }
}

/// The labels, cut at both ends. Steering is said here and nowhere else,
/// and the Inbox is the daemon's.
fn labels(old: &Fields, left: &mut Left) -> Result<BTreeSet<String>, String> {
    let mut labels = BTreeSet::new();
    for label in old.list("labels")? {
        let label = label.as_str().ok_or("a label is no text")?.trim();
        if is_reserved_label(label) {
            left.count("steering labels", 1);
        } else if label == INBOX {
            left.count("inbox labels", 1);
        } else if !label.is_empty() {
            holds("a label has", label.chars().count(), "characters", NAME)?;
            labels.insert(label.to_owned());
        }
    }
    Ok(labels)
}

/// The links of a bead to others.
#[derive(Default)]
struct Links {
    /// The first one. A bead has one parent here.
    parent: Option<BeadId>,
    dependencies: BTreeSet<BeadId>,
    /// The links maykr does not have, in words.
    others: Vec<String>,
}

impl Links {
    fn of(old: &Fields) -> Result<Self, String> {
        let mut links = Self::default();
        for link in old.list("dependencies")? {
            let link = Fields::of(link, "a link")?;
            let (sort, to) = (link.text("type")?, link.text("depends_on_id")?);
            match (sort, to.parse()) {
                ("parent-child", Ok(id)) if links.parent.is_none() => links.parent = Some(id),
                ("blocks", Ok(id)) => {
                    links.dependencies.insert(id);
                }
                _ => links.others.push(short(&format!("{sort} {to}"))),
            }
        }
        Ok(links)
    }
}

/// The log, the oldest first, and with it the texts maykr has no field for.
fn comments(old: &Fields) -> Result<Vec<OldComment>, String> {
    let mut comments = Vec::new();
    for entry in old.list("comments")? {
        let entry = Fields::of(entry, "a comment")?;
        let (author, text) = (entry.text("author")?.trim(), entry.text("text")?);
        if text.trim().is_empty() {
            continue;
        }
        let at = entry.time("created_at")?.ok_or("a comment has no time")?;
        let text = match author {
            "" => text.to_owned(),
            author => format!("{author}: {text}"),
        };
        comments.push((at, text));
    }
    let changed = old.time("updated_at")?.or(old.time("created_at")?);
    let closed = old.time("closed_at")?.or(changed);
    let texts = [
        ("Design", "design", changed),
        ("Notes", "notes", changed),
        ("Close reason", "close_reason", closed),
    ];
    for (name, key, at) in texts {
        let text = old.text(key)?;
        if !text.trim().is_empty() {
            comments.push((at.ok_or("the bead has no time")?, format!("{name}: {text}")));
        }
    }
    comments.sort_by_key(|(at, _)| *at);
    let made = |(at, text)| OldComment {
        at: stamp(at),
        text,
    };
    Ok(comments.into_iter().map(made).collect())
}

/// What the bead was, as one line of words.
fn was(old: &Fields, kind: &str, state: &str, links: &[String]) -> Result<String, String> {
    let mut words = vec![short(kind), short(state)];
    if let Some(priority) = old.get("priority").and_then(Value::as_i64) {
        words.push(format!("priority {priority}"));
    }
    for (name, key) in DATES {
        if let Some(at) = old.time(key)? {
            words.push(format!("{name} {}", at.date()));
        }
    }
    let reference = short(old.text("external_ref")?);
    if !reference.is_empty() {
        words.push(format!("external reference {reference}"));
    }
    words.extend(links.iter().take(LINKS).cloned());
    if let Some(more @ 1..) = links.len().checked_sub(LINKS) {
        words.push(format!("{more} more links"));
    }
    Ok(words.join(", "))
}

/// A word of the old store as part of a line: without line breaks, and cut
/// when it is long.
fn short(text: &str) -> String {
    let parts = text.split(|c: char| c.is_whitespace() || c.is_control());
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let line = parts.join(" ");
    match line.char_indices().nth(WORD) {
        None => line,
        Some((end, _)) => format!("{}…", &line[..end]),
    }
}

/// A time of an export. `Fields::time` gives none before 1970.
fn stamp(at: OffsetDateTime) -> Timestamp {
    let millis = at.unix_timestamp_nanos() / 1_000_000;
    Timestamp::from_unix_millis(u64::try_from(millis).unwrap_or_default())
}

/// The fields of one object of an export.
struct Fields<'a> {
    /// What the object is, for an error.
    what: &'static str,
    fields: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    fn of(value: &'a Value, what: &'static str) -> Result<Self, String> {
        let fields = value.as_object();
        let fields = fields.ok_or_else(|| format!("{what} is no object"))?;
        Ok(Self { what, fields })
    }

    fn get(&self, key: &str) -> Option<&'a Value> {
        self.fields.get(key).filter(|value| !value.is_null())
    }

    fn text(&self, key: &str) -> Result<&'a str, String> {
        let Some(value) = self.get(key) else {
            return Ok("");
        };
        value.as_str().ok_or_else(|| self.wrong(key, "text"))
    }

    fn list(&self, key: &str) -> Result<&'a [Value], String> {
        let Some(value) = self.get(key) else {
            return Ok(&[]);
        };
        let list = value.as_array().map(Vec::as_slice);
        list.ok_or_else(|| self.wrong(key, "list"))
    }

    fn time(&self, key: &str) -> Result<Option<OffsetDateTime>, String> {
        let text = self.text(key)?;
        if text.is_empty() {
            return Ok(None);
        }
        let time = OffsetDateTime::parse(text, &Rfc3339).ok();
        let time = time.and_then(|time| time.checked_to_offset(UtcOffset::UTC));
        let time = time.filter(|time| *time >= OffsetDateTime::UNIX_EPOCH);
        let time = time.ok_or_else(|| self.wrong(key, "time after 1970"))?;
        Ok(Some(time))
    }

    /// The error for a field that is not what it should be.
    fn wrong(&self, key: &str, wanted: &str) -> String {
        format!("{key} of {} is no {wanted}", self.what)
    }
}
