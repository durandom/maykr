//! The journal of `bd`, and the beads and changes the adapter reads from it.
//!
//! With its journal switched on, `bd` writes one numbered record per
//! mutation, in the transaction of the mutation: the operation, the actor
//! and the whole issue as it is afterwards. The adapter keeps nothing of
//! its own on disk. What it knows it has read from these records, and it
//! reads them again from the first one when a store is opened.
//!
//! A record says what an issue is, not what changed. A label, a claim and a
//! reopening all arrive as `update`. So the changes come from comparing an
//! issue with what the record before left of it.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::{
    Bead, BeadId, BeadKind, BeadState, Change, ChangeKind, ChangeSeq, ClaimNumber, Comment, Owner,
    SeatAddress, Timestamp, field,
};
use serde::{Deserialize, Serialize};

use crate::envelope::Envelope;

/// One record of the journal stands for fewer changes than this. The number
/// of a change is the number of its record times this, plus its place among
/// the changes of the record.
pub(crate) const PER_RECORD: u64 = 1000;

/// The key of the metadata of an issue under which the adapter keeps what
/// `bd` has no field for.
pub(crate) const KEPT: &str = "maykr";

/// The key of the metadata of an issue under which the metadata of the bead
/// lies, so no entry of a bead can meet one of the adapter's.
pub(crate) const DATA: &str = "data";

/// What the adapter keeps about a bead in the issue itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<KeptOwner>,
    /// The highest claim number given out on this bead so far.
    #[serde(default)]
    pub claims: u64,
    /// The fact recorded last. Writing it is what puts a fact in the journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<KeptFact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptOwner {
    pub seat: SeatAddress,
    pub claim: u64,
    /// Milliseconds as a text: `bd` reads a number as a float.
    pub lease_until: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptFact {
    /// Rises with every fact, so the same fact twice is two writes.
    pub n: u64,
    pub what: ChangeKind,
}

impl Kept {
    /// The metadata to write so that the issue keeps this.
    pub fn metadata(&self) -> String {
        serde_json::json!({ KEPT: self }).to_string()
    }
}

/// The metadata to write so that the bead has these entries and no others.
pub(crate) fn data_metadata(data: &BTreeMap<String, String>) -> String {
    serde_json::json!({ DATA: data }).to_string()
}

#[derive(Debug, Deserialize)]
struct Record {
    seq: u64,
    op: String,
    issue_id: String,
    #[serde(default)]
    actor: Option<String>,
    #[serde(default)]
    issue: Option<Issue>,
    #[serde(default)]
    dep: Option<Dep>,
    #[serde(default)]
    comment: Option<CommentRow>,
}

#[derive(Debug, Deserialize)]
struct Issue {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    acceptance_criteria: String,
    status: String,
    issue_type: String,
    #[serde(default)]
    assignee: Option<String>,
    #[serde(default)]
    labels: Option<Vec<String>>,
    #[serde(default)]
    metadata: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct Dep {
    kind: String,
    target: String,
}

#[derive(Debug, Deserialize)]
struct CommentRow {
    text: String,
}

/// An issue as the facade sees it.
struct View {
    kind: BeadKind,
    title: String,
    description: String,
    acceptance: String,
    labels: BTreeSet<String>,
    metadata: BTreeMap<String, String>,
    assigned: Option<SeatAddress>,
    owner: Option<Owner>,
    closed: bool,
    kept: Kept,
}

impl View {
    fn read(issue: Issue) -> Result<Self, String> {
        let kind = issue
            .issue_type
            .parse()
            .map_err(|_| format!("it is of the kind {:?}", issue.issue_type))?;
        let assigned = match issue.assignee.as_deref() {
            None | Some("") => None,
            Some(seat) => Some(
                seat.parse()
                    .map_err(|_| format!("it is assigned to {seat:?}, which is no seat"))?,
            ),
        };
        let mut metadata = BTreeMap::new();
        let mut kept = Kept::default();
        if let Some(serde_json::Value::Object(held)) = issue.metadata {
            if let Some(data) = held.get(DATA) {
                metadata = serde_json::from_value(data.clone())
                    .map_err(|error| format!("its metadata is not texts by key: {error}"))?;
            }
            if let Some(own) = held.get(KEPT) {
                kept = serde_json::from_value(own.clone())
                    .map_err(|error| format!("what the adapter keeps cannot be read: {error}"))?;
            }
        }
        let owner = match &kept.owner {
            None => None,
            Some(held) => {
                let until = held.lease_until.parse().map_err(|_| {
                    format!("its lease ends at {:?}, which is no time", held.lease_until)
                })?;
                Some(Owner {
                    seat: held.seat.clone(),
                    claim: ClaimNumber(held.claim),
                    lease_until: Timestamp::from_unix_millis(until),
                })
            }
        };
        Ok(Self {
            kind,
            title: issue.title,
            description: issue.description,
            acceptance: issue.acceptance_criteria,
            labels: issue.labels.unwrap_or_default().into_iter().collect(),
            metadata,
            assigned,
            owner,
            closed: issue.status == "closed",
            kept,
        })
    }
}

/// A bead as it was read from the journal, with what the adapter keeps.
#[derive(Debug, Clone)]
pub(crate) struct Held {
    pub bead: Bead,
    pub kept: Kept,
    /// Who made it and when, until the record of its first parent. `bd`
    /// writes that one apart, and it belongs to the creation when it says
    /// the same: a bead that is moved is moved later.
    made: Option<Envelope>,
}

impl Held {
    /// A bead as `create` leaves it: its kind and its texts, nothing else.
    fn new(id: &BeadId, view: &View, made: &Envelope) -> Self {
        Self {
            bead: Bead {
                id: id.clone(),
                kind: view.kind,
                state: BeadState::Open,
                title: view.title.clone(),
                description: view.description.clone(),
                acceptance: view.acceptance.clone(),
                parent: None,
                labels: BTreeSet::new(),
                metadata: BTreeMap::new(),
                dependencies: BTreeSet::new(),
                assigned: None,
                owner: None,
                comments: Vec::new(),
            },
            kept: Kept::default(),
            made: Some(made.clone()),
        }
    }

    /// Makes the bead what the issue is now, and adds to `done` what that
    /// changed, in the order the facade names: the texts, the metadata by
    /// key, labels, assignment, the claim, closing, a fact.
    fn take(&mut self, view: View, done: &mut Vec<ChangeKind>) {
        let bead = &mut self.bead;
        bead.kind = view.kind;

        let texts = [
            (field::TITLE, &mut bead.title, view.title),
            (field::DESCRIPTION, &mut bead.description, view.description),
            (field::ACCEPTANCE, &mut bead.acceptance, view.acceptance),
        ];
        for (name, held, now) in texts {
            if *held != now {
                let before = std::mem::replace(held, now.clone());
                done.push(ChangeKind::FieldSet {
                    field: name.to_owned(),
                    before: Some(before),
                    after: Some(now),
                });
            }
        }

        let keys: BTreeSet<&String> = bead.metadata.keys().chain(view.metadata.keys()).collect();
        for key in keys {
            let (before, after) = (bead.metadata.get(key), view.metadata.get(key));
            if before != after {
                done.push(ChangeKind::FieldSet {
                    field: field::metadata(key),
                    before: before.cloned(),
                    after: after.cloned(),
                });
            }
        }
        bead.metadata = view.metadata;

        for label in bead.labels.difference(&view.labels) {
            done.push(ChangeKind::LabelRemoved {
                label: label.clone(),
            });
        }
        for label in view.labels.difference(&bead.labels) {
            done.push(ChangeKind::LabelAdded {
                label: label.clone(),
            });
        }
        bead.labels = view.labels;

        // There is no change for an assignment that was taken away.
        if bead.assigned != view.assigned
            && let Some(seat) = &view.assigned
        {
            done.push(ChangeKind::Assigned { seat: seat.clone() });
        }
        bead.assigned = view.assigned;

        match (&bead.owner, &view.owner) {
            (Some(_), None) => done.push(ChangeKind::Released),
            (was, Some(now))
                if was
                    .as_ref()
                    .is_none_or(|was| was.claim != now.claim || was.seat != now.seat) =>
            {
                done.push(ChangeKind::Claimed {
                    owner: now.seat.clone(),
                    claim: now.claim,
                    lease_until: now.lease_until,
                });
            }
            (Some(was), Some(now)) if was.lease_until != now.lease_until => {
                done.push(ChangeKind::Renewed {
                    claim: now.claim,
                    lease_until: now.lease_until,
                });
            }
            _ => {}
        }
        bead.owner = view.owner;

        match (bead.state == BeadState::Closed, view.closed) {
            (false, true) => done.push(ChangeKind::Closed),
            (true, false) => done.push(ChangeKind::Reopened),
            _ => {}
        }
        bead.state = match (view.closed, &bead.owner) {
            (true, _) => BeadState::Closed,
            (false, Some(_)) => BeadState::InProgress,
            (false, None) => BeadState::Open,
        };

        let number = |kept: &Kept| kept.fact.as_ref().map_or(0, |fact| fact.n);
        if number(&view.kept) != number(&self.kept)
            && let Some(fact) = &view.kept.fact
        {
            done.push(fact.what.clone());
        }
        self.kept = view.kept;
    }
}

/// The change of a move, if it is one.
fn moved(before: Option<BeadId>, after: Option<BeadId>) -> Option<ChangeKind> {
    (before != after).then(|| ChangeKind::FieldSet {
        field: field::PARENT.to_owned(),
        before: before.map(|id| id.to_string()),
        after: after.map(|id| id.to_string()),
    })
}

/// The beads of a store and their changes, as far as the journal was read.
#[derive(Debug, Default)]
pub(crate) struct Projection {
    /// The number of the last record read.
    head: u64,
    beads: BTreeMap<BeadId, Held>,
    /// The beads in the order they were created.
    order: Vec<BeadId>,
    changes: Vec<Change>,
}

impl Projection {
    pub fn head(&self) -> u64 {
        self.head
    }

    pub fn get(&self, id: &BeadId) -> Option<&Held> {
        self.beads.get(id)
    }

    /// The beads in the order they were created.
    pub fn beads(&self) -> impl Iterator<Item = &Bead> {
        let held = self.order.iter().filter_map(|id| self.beads.get(id));
        held.map(|held| &held.bead)
    }

    pub fn ids(&self) -> BTreeSet<&BeadId> {
        self.beads.keys().collect()
    }

    pub fn changes_since(&self, cursor: ChangeSeq) -> Vec<Change> {
        let from = self.changes.partition_point(|change| change.seq <= cursor);
        self.changes[from..].to_vec()
    }

    /// Reads what `bd events tail --json` printed: one record per line.
    pub fn read(&mut self, lines: &str) -> Result<(), String> {
        for line in lines.lines().filter(|line| !line.trim().is_empty()) {
            let record: Record = serde_json::from_str(line).map_err(|error| {
                format!("the line after record {} is no record: {error}", self.head)
            })?;
            self.apply(record)?;
        }
        Ok(())
    }

    /// The parent a bead was taken from by the same write: `bd` records the
    /// way to another parent as two steps. They are one change, so the first
    /// one is taken back. Nobody has read it: both are of one transaction.
    fn left(&mut self, id: &BeadId, by: &Envelope) -> Option<BeadId> {
        let last = self.changes.last()?;
        if last.bead != *id || last.actor != by.by || last.at != by.at {
            return None;
        }
        let ChangeKind::FieldSet {
            field,
            before: Some(before),
            after: None,
        } = &last.what
        else {
            return None;
        };
        let before = before.parse().ok().filter(|_| field == field::PARENT)?;
        self.changes.pop();
        Some(before)
    }

    /// Takes one record in. On an error nothing is taken: what the record
    /// means is not known, and neither is anything after it.
    fn apply(&mut self, record: Record) -> Result<(), String> {
        let Record {
            seq,
            op,
            issue_id,
            actor,
            issue,
            dep,
            comment,
        } = record;
        if seq != self.head + 1 {
            return Err(format!(
                "record {} is followed by record {seq}: the journal has a gap",
                self.head
            ));
        }
        let about = format!("record {seq}, {op} on {issue_id}");

        let Some(by) = actor.as_deref().filter(|actor| !actor.is_empty()) else {
            // `bd` writes such a record for what it derives itself, like
            // "is blocked". It names nobody, and it can come before the
            // record of the write that caused it, with the same issue. The
            // write is read from the record that says who made it.
            if op == "update" {
                self.head = seq;
                return Ok(());
            }
            return Err(format!("{about}, names no actor"));
        };
        let envelope = Envelope::parse(by)
            .ok_or_else(|| format!("{about}, was not written by maykr: its actor is {by:?}"))?;
        let id: BeadId = issue_id
            .parse()
            .map_err(|_| format!("{about}: that is no bead id"))?;

        let mut done = Vec::new();
        let mut created = false;
        let held = match op.as_str() {
            "delete" => None,
            "create" | "update" | "close" => {
                let issue = issue.ok_or_else(|| format!("{about}, carries no issue"))?;
                let view = View::read(issue).map_err(|why| format!("{about}: {why}"))?;
                let mut held = match (op == "create", self.beads.get(&id)) {
                    (true, None) => {
                        created = true;
                        done.push(ChangeKind::Created { kind: view.kind });
                        Held::new(&id, &view, &envelope)
                    }
                    (false, Some(held)) => held.clone(),
                    (true, Some(_)) => return Err(format!("{about}: the bead is there already")),
                    (false, None) => {
                        return Err(format!("{about}: the journal never created that bead"));
                    }
                };
                held.take(view, &mut done);
                Some(held)
            }
            "dep_add" | "dep_remove" => {
                let dep = dep.ok_or_else(|| format!("{about}, names no dependency"))?;
                let on: BeadId = dep
                    .target
                    .parse()
                    .map_err(|_| format!("{about}: {:?} is no bead id", dep.target))?;
                let known = self.beads.get(&id).cloned();
                let mut held =
                    known.ok_or_else(|| format!("{about}: the journal never created that bead"))?;
                let bead = &mut held.bead;
                // A second add of the same edge is recorded too, and `bd`
                // knows more kinds of edge than the facade's "waits for".
                match (dep.kind.as_str(), op == "dep_add") {
                    ("parent-child", true) => {
                        let before = bead.parent.replace(on.clone());
                        let at_creation = held.made.take().is_some_and(|made| made == envelope);
                        if !at_creation && before.as_ref() != Some(&on) {
                            let before = before.or_else(|| self.left(&id, &envelope));
                            done.extend(moved(before, Some(on)));
                        }
                    }
                    ("parent-child", false) if bead.parent.as_ref() == Some(&on) => {
                        bead.parent = None;
                        held.made = None;
                        done.extend(moved(Some(on), None));
                    }
                    ("blocks", true) if bead.dependencies.insert(on.clone()) => {
                        done.push(ChangeKind::DependencyAdded { on });
                    }
                    ("blocks", false) if bead.dependencies.remove(&on) => {
                        done.push(ChangeKind::DependencyRemoved { on });
                    }
                    _ => {}
                }
                Some(held)
            }
            "comment" => {
                let row = comment.ok_or_else(|| format!("{about}, carries no comment"))?;
                let known = self.beads.get(&id).cloned();
                let mut held =
                    known.ok_or_else(|| format!("{about}: the journal never created that bead"))?;
                held.bead.comments.push(Comment {
                    seq: ChangeSeq(seq * PER_RECORD),
                    author: envelope.by.clone(),
                    at: envelope.at,
                    to: envelope.to.clone(),
                    text: row.text,
                });
                done.push(ChangeKind::CommentAdded {
                    to: envelope.to.clone(),
                });
                Some(held)
            }
            _ => return Err(format!("{about}: the adapter does not know that operation")),
        };
        if done.len() as u64 >= PER_RECORD {
            return Err(format!(
                "{about}, changes {} things at once, more than the {} a record can stand for",
                done.len(),
                PER_RECORD - 1
            ));
        }

        match held {
            Some(held) => {
                self.beads.insert(id.clone(), held);
                if created {
                    self.order.push(id.clone());
                }
            }
            // The facade has no change for a bead that is gone.
            None => {
                self.beads.remove(&id);
                self.order.retain(|held| *held != id);
            }
        }
        for (place, what) in (0..).zip(done) {
            self.changes.push(Change {
                seq: ChangeSeq(seq * PER_RECORD + place),
                bead: id.clone(),
                actor: envelope.by.clone(),
                at: envelope.at,
                what,
            });
        }
        self.head = seq;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use maykr_core::Actor;

    use super::*;

    fn id(text: &str) -> BeadId {
        text.parse().expect("a bead id")
    }

    fn seat(text: &str) -> SeatAddress {
        text.parse().expect("a seat address")
    }

    fn at(millis: u64) -> Timestamp {
        Timestamp::from_unix_millis(millis)
    }

    /// A record as bd 1.4.2 writes it. `rest` is what follows the actor:
    /// the issue, and a dependency or a comment.
    fn record(seq: u64, op: &str, issue: &str, actor: &str, rest: &str) -> String {
        let actor = match actor {
            "" => String::new(),
            actor => format!(r#""actor":"{actor}","#),
        };
        format!(
            r#"{{"seq":{seq},"ts":"2026-12-23T19:50:27Z","op":"{op}","issue_id":"{issue}",{actor}{rest}}}"#
        )
    }

    /// An issue as a record carries it: only what is set.
    fn issue(id: &str, kind: &str, title: &str, rest: &str) -> String {
        let rest = match rest {
            "" => String::new(),
            rest => format!(",{rest}"),
        };
        format!(
            r#""issue":{{"id":"{id}","title":"{title}","status":"open","priority":2,"issue_type":"{kind}","created_at":"2026-12-23T19:50:27Z","updated_at":"2026-12-23T19:50:27Z"{rest}}}"#
        )
    }

    fn read(lines: &[String]) -> Projection {
        let mut read = Projection::default();
        read.read(&lines.join("\n")).expect("a journal");
        read
    }

    fn done(read: &Projection) -> Vec<(u64, ChangeKind)> {
        let all = read.changes_since(ChangeSeq(0));
        all.into_iter().map(|c| (c.seq.0, c.what)).collect()
    }

    fn created(seq: u64, bead: &str, title: &str) -> String {
        let issue = issue(bead, "task", title, "");
        record(seq, "create", bead, "at=1000 by=slayer", &issue)
    }

    #[test]
    fn a_created_bead_is_one_change_and_lies_below_the_parent_the_next_record_names() {
        let child = issue(
            "maykr-g9i.1",
            "bug",
            "Child",
            r#""description":"Desc","acceptance_criteria":"Acc""#,
        );
        let below = format!(
            r#"{child},"dep":{{"kind":"parent-child","target":"maykr-g9i","metadata":"{{}}"}}"#
        );
        let read = read(&[
            record(
                1,
                "create",
                "maykr-g9i",
                "at=1000 by=slayer",
                &issue("maykr-g9i", "epic", "Epic one", ""),
            ),
            record(2, "create", "maykr-g9i.1", "at=2000 by=uac@maykr", &child),
            record(3, "dep_add", "maykr-g9i.1", "at=2000 by=uac@maykr", &below),
        ]);

        let changes = read.changes_since(ChangeSeq(0));
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert_eq!(changes[1].seq, ChangeSeq(2000));
        assert_eq!(changes[1].bead, id("maykr-g9i.1"));
        assert_eq!(
            changes[1].actor,
            Actor::Seat {
                seat: seat("uac@maykr"),
                session: None
            }
        );
        assert_eq!(changes[1].at, at(2000));
        assert_eq!(
            changes[1].what,
            ChangeKind::Created {
                kind: BeadKind::Bug
            }
        );

        let bead = &read.get(&id("maykr-g9i.1")).unwrap().bead;
        assert_eq!(bead.title, "Child");
        assert_eq!(bead.description, "Desc");
        assert_eq!(bead.acceptance, "Acc");
        assert_eq!(bead.parent, Some(id("maykr-g9i")));
        assert!(bead.dependencies.is_empty());
        let order: Vec<&BeadId> = read.beads().map(|bead| &bead.id).collect();
        assert_eq!(order, [&id("maykr-g9i"), &id("maykr-g9i.1")]);
        assert_eq!(read.head(), 3);
    }

    /// As bd 1.4.2 writes `update --parent`: two steps, and between them what
    /// it derived, without an actor.
    #[test]
    fn a_move_is_one_change_and_the_first_parent_is_part_of_the_creation() {
        let one = issue("maykr-3", "task", "Three", "");
        let link = |to: &str| {
            format!(r#"{one},"dep":{{"kind":"parent-child","target":"{to}","metadata":"{{}}"}}"#)
        };
        let step = |seq, op, at: &str, to| record(seq, op, "maykr-3", at, &link(to));
        let read = read(&[
            created(1, "maykr-1", "One"),
            created(2, "maykr-2", "Two"),
            created(3, "maykr-3", "Three"),
            step(4, "dep_add", "at=1000 by=slayer", "maykr-1"),
            step(5, "dep_remove", "at=2000 by=uac@maykr", "maykr-1"),
            record(6, "update", "maykr-3", "", &one),
            step(7, "dep_add", "at=2000 by=uac@maykr", "maykr-2"),
            step(8, "dep_remove", "at=3000 by=slayer", "maykr-2"),
            step(9, "dep_add", "at=4000 by=slayer", "maykr-1"),
            // A bead made below nothing and moved later.
            created(10, "maykr-4", "Four"),
            record(
                11,
                "dep_add",
                "maykr-4",
                "at=5000 by=slayer",
                &link("maykr-1"),
            ),
        ]);

        let moved = |before: Option<&str>, after: Option<&str>| ChangeKind::FieldSet {
            field: field::PARENT.to_owned(),
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
        };
        let made = ChangeKind::Created {
            kind: BeadKind::Task,
        };
        assert_eq!(
            done(&read)[3..],
            [
                (7000, moved(Some("maykr-1"), Some("maykr-2"))),
                (8000, moved(Some("maykr-2"), None)),
                (9000, moved(None, Some("maykr-1"))),
                (10_000, made),
                (11_000, moved(None, Some("maykr-1"))),
            ]
        );
        let parent = |id_: &str| read.get(&id(id_)).unwrap().bead.parent.clone();
        assert_eq!(parent("maykr-3"), Some(id("maykr-1")));
        assert_eq!(parent("maykr-4"), Some(id("maykr-1")));
    }

    #[test]
    fn an_update_is_the_changes_between_the_issue_before_and_after() {
        let after = issue(
            "maykr-1",
            "task",
            "New",
            r#""description":"Text","assignee":"sentinel@maykr/maykr-1","metadata":{"data":{"head":"abc","branch":"b"}},"labels":["risky","docs"]"#,
        );
        let read = read(&[
            created(1, "maykr-1", "Old"),
            record(2, "update", "maykr-1", "at=2000 by=maykrd", &after),
        ]);

        let field_set = |field: &str, before: Option<&str>, after: &str| ChangeKind::FieldSet {
            field: field.to_owned(),
            before: before.map(str::to_owned),
            after: Some(after.to_owned()),
        };
        let label = |label: &str| ChangeKind::LabelAdded {
            label: label.to_owned(),
        };
        assert_eq!(
            done(&read)[1..],
            [
                (2000, field_set("title", Some("Old"), "New")),
                (2001, field_set("description", Some(""), "Text")),
                (2002, field_set("metadata.branch", None, "b")),
                (2003, field_set("metadata.head", None, "abc")),
                (2004, label("docs")),
                (2005, label("risky")),
                (
                    2006,
                    ChangeKind::Assigned {
                        seat: seat("sentinel@maykr/maykr-1")
                    }
                ),
            ]
        );
    }

    #[test]
    fn a_claim_a_renewal_a_release_and_a_close_are_read_from_what_the_issue_keeps() {
        let kept = |status: &str, kept: &str| {
            let issue = issue(
                "maykr-1",
                "task",
                "Task",
                &format!(r#""metadata":{{{kept}}}"#),
            );
            issue.replace(r#""status":"open""#, &format!(r#""status":"{status}""#))
        };
        let owner = |claim: u64, until: u64| {
            format!(
                r#""maykr":{{"claims":{claim},"owner":{{"claim":{claim},"lease_until":"{until}","seat":"sentinel@maykr/maykr-1"}}}}"#
            )
        };
        let by = "at=5000 by=sentinel@maykr/maykr-1 session=s-7";
        let read = read(&[
            created(1, "maykr-1", "Task"),
            record(
                2,
                "update",
                "maykr-1",
                by,
                &kept("in_progress", &owner(1, 600)),
            ),
            record(
                3,
                "update",
                "maykr-1",
                by,
                &kept("in_progress", &owner(1, 900)),
            ),
            record(
                4,
                "update",
                "maykr-1",
                by,
                &kept("open", r#""maykr":{"claims":1}"#),
            ),
            record(
                5,
                "update",
                "maykr-1",
                by,
                &kept("in_progress", &owner(2, 900)),
            ),
            record(
                6,
                "update",
                "maykr-1",
                by,
                &kept("closed", r#""maykr":{"claims":2}"#),
            ),
            record(
                7,
                "update",
                "maykr-1",
                by,
                &kept("open", r#""maykr":{"claims":2}"#),
            ),
        ]);

        let sentinel = seat("sentinel@maykr/maykr-1");
        let claimed = |claim: u64| ChangeKind::Claimed {
            owner: sentinel.clone(),
            claim: ClaimNumber(claim),
            lease_until: at(if claim == 1 { 600 } else { 900 }),
        };
        assert_eq!(
            done(&read)[1..],
            [
                (2000, claimed(1)),
                (
                    3000,
                    ChangeKind::Renewed {
                        claim: ClaimNumber(1),
                        lease_until: at(900)
                    }
                ),
                (4000, ChangeKind::Released),
                (5000, claimed(2)),
                (6000, ChangeKind::Released),
                (6001, ChangeKind::Closed),
                (7000, ChangeKind::Reopened),
            ]
        );
        let held = read.get(&id("maykr-1")).unwrap();
        assert_eq!(held.bead.state, BeadState::Open);
        assert_eq!(held.bead.owner, None);
        assert_eq!(held.kept.claims, 2);
        let actor = &read.changes_since(ChangeSeq(1000))[0].actor;
        assert_eq!(
            *actor,
            Actor::Seat {
                seat: sentinel,
                session: Some("s-7".parse().unwrap())
            }
        );
    }

    /// bd 1.4.2 writes the record of what it derived before the record of
    /// the write itself, without an actor and with the issue as it is after
    /// the write.
    #[test]
    fn a_record_without_an_actor_is_passed_over_and_takes_no_change_away() {
        let closed = issue("maykr-1", "task", "Task", "")
            .replace(r#""status":"open""#, r#""status":"closed""#);
        let read = read(&[
            created(1, "maykr-1", "Task"),
            record(2, "update", "maykr-1", "", &closed),
            record(3, "update", "maykr-1", "at=3000 by=maykrd", &closed),
            record(4, "update", "maykr-1", "", &closed),
        ]);

        let changes = read.changes_since(ChangeSeq(1000));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].seq, ChangeSeq(3000));
        assert_eq!(changes[0].actor, Actor::Daemon);
        assert_eq!(changes[0].what, ChangeKind::Closed);
        assert_eq!(read.head(), 4);
    }

    #[test]
    fn a_dependency_and_a_comment_are_read_from_what_the_record_carries() {
        let one = issue("maykr-1", "task", "One", "");
        let waits =
            format!(r#"{one},"dep":{{"kind":"blocks","target":"maykr-2","metadata":"{{}}"}}"#);
        let related =
            format!(r#"{one},"dep":{{"kind":"related","target":"maykr-2","metadata":"{{}}"}}"#);
        let said = format!(
            r#"{one},"comment":{{"id":"a8000b89","author":"x","text":"Which base?","created_at":"2026-12-23T19:50:36Z","source":"structured"}}"#
        );
        let by = "at=4000 by=sentinel@maykr/maykr-1 to=uac@maykr";
        let read = read(&[
            created(1, "maykr-1", "One"),
            created(2, "maykr-2", "Two"),
            record(3, "dep_add", "maykr-1", "at=3000 by=slayer", &waits),
            record(4, "dep_add", "maykr-1", "at=3000 by=slayer", &waits),
            record(5, "dep_add", "maykr-1", "at=3000 by=slayer", &related),
            record(6, "comment", "maykr-1", by, &said),
            record(7, "dep_remove", "maykr-1", "at=5000 by=slayer", &waits),
        ]);

        let to = Some(seat("uac@maykr"));
        assert_eq!(
            done(&read)[2..],
            [
                (3000, ChangeKind::DependencyAdded { on: id("maykr-2") }),
                (6000, ChangeKind::CommentAdded { to: to.clone() }),
                (7000, ChangeKind::DependencyRemoved { on: id("maykr-2") }),
            ]
        );
        let bead = &read.get(&id("maykr-1")).unwrap().bead;
        assert!(bead.dependencies.is_empty());
        assert_eq!(
            bead.comments,
            [Comment {
                seq: ChangeSeq(6000),
                author: Actor::Seat {
                    seat: seat("sentinel@maykr/maykr-1"),
                    session: None
                },
                at: at(4000),
                to,
                text: "Which base?".to_owned(),
            }]
        );
    }

    #[test]
    fn a_fact_is_a_change_each_time_its_number_rises() {
        let fact = |n: u64| {
            let kept = format!(
                r#""metadata":{{"maykr":{{"claims":0,"fact":{{"n":{n},"what":{{"type":"timer_fired"}}}}}}}}"#
            );
            issue("maykr-1", "task", "Task", &kept)
        };
        let read = read(&[
            created(1, "maykr-1", "Task"),
            record(2, "update", "maykr-1", "at=2000 by=maykrd", &fact(1)),
            record(3, "update", "maykr-1", "at=3000 by=maykrd", &fact(2)),
            record(4, "update", "maykr-1", "at=4000 by=slayer", &fact(2)),
        ]);

        assert_eq!(
            done(&read)[1..],
            [
                (2000, ChangeKind::TimerFired),
                (3000, ChangeKind::TimerFired)
            ]
        );
    }

    #[test]
    fn what_cannot_be_read_stops_the_reading_and_says_which_record() {
        let one = issue("maykr-1", "task", "One", "");
        let cases = [
            (
                record(2, "update", "maykr-1", "mhild", &one),
                "record 2, update on maykr-1, was not written by maykr: its actor is \"mhild\"",
            ),
            (
                record(3, "update", "maykr-1", "at=1 by=slayer", &one),
                "record 1 is followed by record 3: the journal has a gap",
            ),
            (
                record(2, "delete_all", "maykr-1", "at=1 by=slayer", &one),
                "record 2, delete_all on maykr-1: the adapter does not know that operation",
            ),
            (
                record(2, "update", "maykr-9", "at=1 by=slayer", &one),
                "record 2, update on maykr-9: the journal never created that bead",
            ),
            (
                record(
                    2,
                    "update",
                    "maykr-1",
                    "at=1 by=slayer",
                    &issue("maykr-1", "feature", "One", ""),
                ),
                "record 2, update on maykr-1: it is of the kind \"feature\"",
            ),
            (
                record(2, "comment", "maykr-1", "", &one),
                "record 2, comment on maykr-1, names no actor",
            ),
        ];
        for (line, why) in cases {
            let mut read = read(&[created(1, "maykr-1", "One")]);
            assert_eq!(read.read(&line), Err(why.to_owned()));
            // Nothing of the record was taken.
            assert_eq!(read.head(), 1);
            assert_eq!(read.changes_since(ChangeSeq(0)).len(), 1);
        }
    }

    #[test]
    fn a_deleted_bead_is_gone_without_a_change() {
        let mut read = read(&[created(1, "maykr-1", "One"), created(2, "maykr-2", "Two")]);
        let gone = record(3, "delete", "maykr-1", "at=1 by=slayer", r#""issue":null"#);
        read.read(&gone).unwrap();

        assert!(read.get(&id("maykr-1")).is_none());
        assert_eq!(read.beads().count(), 1);
        assert_eq!(read.changes_since(ChangeSeq(2000)), []);
    }

    #[test]
    fn what_the_adapter_keeps_is_written_as_metadata_of_its_own() {
        let kept = Kept {
            owner: Some(KeptOwner {
                seat: seat("sentinel@maykr/maykr-1"),
                claim: 3,
                lease_until: u64::MAX.to_string(),
            }),
            claims: 3,
            fact: None,
        };
        assert_eq!(
            kept.metadata(),
            r#"{"maykr":{"claims":3,"owner":{"claim":3,"lease_until":"18446744073709551615","seat":"sentinel@maykr/maykr-1"}}}"#
        );
        let data = BTreeMap::from([("head".to_owned(), "abc".to_owned())]);
        assert_eq!(data_metadata(&data), r#"{"data":{"head":"abc"}}"#);
    }
}
