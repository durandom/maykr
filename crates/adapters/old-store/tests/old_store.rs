//! What an export of the old tool says, as old beads. Every bead, author
//! and time in here is made up. `export.jsonl` was written by the real tool
//! from made-up beads, with other times.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use maykr_core::steering::STEER_GO;
use maykr_core::{Backlog, BeadId, BeadKind, OldBead, OldComment, Timestamp};
use maykr_old_store::{HOW, is_there, read, read_file};
use serde_json::{Value, json};

/// A bead of the old store with a title and two dates, and what is given.
fn row(id: &str, more: Value) -> Value {
    let mut row = json!({
        "_type": "issue",
        "id": id,
        "title": format!("Old {id}"),
        "status": "open",
        "priority": 2,
        "issue_type": "task",
        "created_at": "2026-01-02T08:00:00Z",
        "created_by": "ada",
        "updated_at": "2026-01-03T08:00:00Z",
    });
    let fields = row.as_object_mut().expect("an object");
    fields.extend(more.as_object().expect("an object").clone());
    row
}

fn text(rows: &[Value]) -> String {
    rows.iter().map(|row| format!("{row}\n")).collect()
}

fn backlog(rows: &[Value]) -> Backlog {
    read(&text(rows)).unwrap_or_else(|error| panic!("{error}"))
}

/// The one bead that comes over.
fn bead(more: Value) -> OldBead {
    let mut read = backlog(&[row("shop-1", more)]);
    assert_eq!(read.beads.len(), 1);
    read.beads.remove(0)
}

fn left_out(backlog: &Backlog) -> BTreeMap<&str, u32> {
    let entry = |left: &'_ maykr_core::LeftOut| (left.what.clone(), left.count);
    let found: Vec<(String, u32)> = backlog.left_out.iter().map(entry).collect();
    assert!(found.is_sorted(), "{found:?}");
    let names = backlog.left_out.iter();
    names.map(|left| (left.what.as_str(), left.count)).collect()
}

fn id(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

/// A day in January 2026, at an hour.
fn at(day: u64, minutes: u64) -> Timestamp {
    // The first of January 2026.
    let year = 1_767_225_600_000;
    Timestamp::from_unix_millis(year + ((day - 1) * 24 * 60 + minutes) * 60_000)
}

fn comment(at: Timestamp, text: &str) -> OldComment {
    OldComment {
        at,
        text: text.to_owned(),
    }
}

#[test]
fn an_export_is_read_as_the_tool_writes_it() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/export.jsonl");
    let read = read_file(&path).unwrap();

    let tracker = OldBead {
        closed: true,
        description: "What is going on.".to_owned(),
        labels: ["uac-tracker".to_owned()].into(),
        was: "epic, open, priority 2, created 2026-01-02, changed 2026-01-02".to_owned(),
        ..OldBead::new(
            id("shop-0tr"),
            BeadKind::Epic,
            "Shop: board of the coordinator",
        )
    };
    let epic = OldBead {
        description: "A place to sell things.".to_owned(),
        acceptance: "Done when one thing was sold.".to_owned(),
        comments: vec![
            comment(at(10, 570), "Design: One page, one cart."),
            comment(at(10, 570), "Notes: Asked the baker."),
        ],
        was: "epic, open, priority 1, created 2026-01-02, changed 2026-01-10".to_owned(),
        ..OldBead::new(id("shop-7qd"), BeadKind::Epic, "Open the shop")
    };
    let cart = OldBead {
        closed: true,
        description: "Rows with a price.".to_owned(),
        parent: Some(id("shop-7qd")),
        labels: ["area:ui".to_owned()].into(),
        comments: vec![
            comment(at(3, 615), "ada: Which door?"),
            comment(at(3, 620), "ada: Both."),
            comment(at(11, 630), "Close reason: Sold one. Gates green."),
        ],
        was: "feature, closed, priority 2, created 2026-01-03, changed 2026-01-11, \
              closed 2026-01-11"
            .to_owned(),
        ..OldBead::new(id("shop-7qd.1"), BeadKind::Task, "Add the cart")
    };
    let bug = OldBead {
        parent: Some(id("shop-7qd")),
        dependencies: [id("shop-7qd.1")].into(),
        labels: ["risky".to_owned()].into(),
        was: "bug, open, priority 2, created 2026-01-04, changed 2026-01-04, related shop-0tr"
            .to_owned(),
        ..OldBead::new(id("shop-7qd.2"), BeadKind::Bug, "The cart loses a row")
    };
    let question = OldBead {
        was: "decision, open, priority 2, created 2026-01-05, changed 2026-01-05".to_owned(),
        ..OldBead::new(id("shop-d1"), BeadKind::Task, "Which colour?")
    };
    let chore = OldBead {
        was: "chore, deferred, priority 2, created 2026-01-06, changed 2026-01-06, \
              deferred until 2027-06-01, external reference gh-9"
            .to_owned(),
        ..OldBead::new(id("shop-c1"), BeadKind::Task, "Sweep the floor")
    };
    // The oldest first, whatever the order in the file.
    assert_eq!(read.beads, [tracker, epic, cart, bug, question, chore]);
    let expected = [
        ("agent beads", 1),
        ("event beads", 1),
        ("lines that are no bead", 1),
        ("message beads", 1),
        ("metadata entries", 2),
        ("owners and assignees", 1),
        ("steering labels", 1),
    ];
    assert_eq!(left_out(&read), BTreeMap::from(expected));
}

#[test]
fn every_old_kind_becomes_one_of_ours_or_is_counted() {
    use BeadKind::{Bug, Decision, Epic, Idea, Task};
    let come = [
        ("epic", "open", Epic),
        ("task", "open", Task),
        ("bug", "open", Bug),
        ("idea", "open", Idea),
        ("decision", "closed", Decision),
        // A decision that is open here is a question in the Inbox.
        ("decision", "open", Task),
        ("decision", "in_progress", Task),
        ("feature", "open", Task),
        ("chore", "closed", Task),
        ("spike", "open", Task),
        ("story", "open", Task),
        ("milestone", "open", Task),
        // A kind nobody knows, and one that is the daemon's here.
        ("Ritual", "open", Task),
        ("tracker", "open", Task),
    ];
    for (kind, status, expected) in come {
        let bead = bead(json!({ "issue_type": kind, "status": status }));
        assert_eq!(bead.kind, expected, "{kind}");
        assert!(
            bead.was.starts_with(&format!("{kind}, {status}, ")),
            "{kind}"
        );
    }
    let stay = [
        "agent", "role", "rig", "convoy", "slot", "message", "event", "molecule", "gate",
    ];
    for kind in stay {
        let kind_of = json!({ "issue_type": kind, "labels": ["steer:go"], "assignee": "ada" });
        let read = backlog(&[row("shop-1", kind_of.clone()), row("shop-2", kind_of)]);
        assert_eq!(read.beads, []);
        // What such a bead carries is not counted once more.
        let what = format!("{kind} beads");
        assert_eq!(left_out(&read), BTreeMap::from([(what.as_str(), 2)]));
    }
    // A bead without a kind is a task there.
    let mut plain = row("shop-1", json!({}));
    plain.as_object_mut().unwrap().remove("issue_type");
    let read = backlog(&[plain]);
    assert_eq!(read.beads[0].kind, Task);
    assert!(read.beads[0].was.starts_with("task, open, "));
}

/// The tool has beads of its own that live for a while, and gives them a
/// kind of work too. An export holds them only when it was asked for all
/// there is.
#[test]
fn a_short_lived_bead_is_left_out_and_counted_whatever_its_kind() {
    let short = |id: &str, kind: &str| {
        let more = json!({
            "issue_type": kind,
            "ephemeral": true,
            "labels": ["steer:go"],
            "assignee": "ada",
        });
        row(id, more)
    };
    let rows = [
        short("shop-wisp-1", "task"),
        short("shop-wisp-2", "epic"),
        // Its kind says so already.
        short("shop-wisp-3", "message"),
        row("shop-1", json!({ "ephemeral": false })),
        row("shop-2", json!({})),
    ];
    let read = backlog(&rows);
    let ids: Vec<&str> = read.beads.iter().map(|bead| bead.id.as_str()).collect();
    assert_eq!(ids, ["shop-1", "shop-2"]);
    // What such a bead carries is not counted once more.
    let expected = BTreeMap::from([("message beads", 1), ("short-lived beads", 2)]);
    assert_eq!(left_out(&read), expected);
}

#[test]
fn only_a_closed_bead_is_closed() {
    assert!(bead(json!({ "status": "closed" })).closed);
    let open = [
        "open",
        "in_progress",
        "blocked",
        "deferred",
        "pinned",
        "hooked",
        "odd",
    ];
    for status in open {
        let bead = bead(json!({ "status": status }));
        assert!(!bead.closed, "{status}");
        assert!(bead.was.contains(status), "{status}");
    }
    // What was deleted there is kept as a line with its id.
    let deleted = row("shop-1", json!({ "status": "tombstone" }));
    let read = backlog(&[deleted]);
    assert_eq!(read.beads, []);
    assert_eq!(left_out(&read), BTreeMap::from([("deleted beads", 1)]));
}

#[test]
fn no_steering_label_no_owner_and_no_metadata_comes_over() {
    let more = json!({
        "labels": ["steer:go", "steer:hold", "inbox", "docs"],
        "owner": "ada",
        "assignee": "bob",
        "metadata": { "answer": "yes", "reply-to": "uac@shop", "deep": { "a": 1 } },
    });
    let read = backlog(&[row("shop-1", more)]);

    let kept = OldBead {
        labels: ["docs".to_owned()].into(),
        was: "task, open, priority 2, created 2026-01-02, changed 2026-01-03".to_owned(),
        ..OldBead::new(id("shop-1"), BeadKind::Task, "Old shop-1")
    };
    assert_eq!(read.beads, [kept]);
    let expected = [
        ("inbox labels", 1),
        ("metadata entries", 3),
        ("owners and assignees", 2),
        ("steering labels", 2),
    ];
    assert_eq!(left_out(&read), BTreeMap::from(expected));
}

#[test]
fn a_steering_label_in_any_case_is_left_out() {
    let labels = json!([
        " Steer:GO",
        "STEER:hold ",
        "\tsteer:x",
        " docs ",
        "",
        "  ",
        "docs"
    ]);
    let read = backlog(&[row("shop-1", json!({ "labels": labels }))]);
    let kept: Vec<&String> = read.beads[0].labels.iter().collect();
    assert_eq!(kept, ["docs"], "cut at both ends, and none is empty");
    assert_eq!(left_out(&read), BTreeMap::from([("steering labels", 3)]));
    // The guard has the last word, and it finds nothing.
    assert!(!read.beads[0].labels.contains(STEER_GO));
}

/// Nobody and no host of the old store is named outside the text of a
/// comment.
#[test]
fn no_owner_assignee_or_creator_comes_over() {
    let more = json!({
        "owner": "cy@far.example",
        "assignee": "far/cy",
        "created_by": "far/cy",
        "dependencies": [{
            "issue_id": "shop-1", "depends_on_id": "shop-2", "type": "related",
            "created_by": "far/cy",
        }],
    });
    let bead = bead(more);
    let words = serde_json::to_string(&bead).unwrap();
    assert!(!words.contains("cy") && !words.contains("far"), "{words}");
}

#[test]
fn design_notes_and_close_reason_become_comments_with_their_time() {
    let more = json!({
        "status": "closed",
        "design": "One page.\nOne cart.",
        "notes": "Asked.",
        "close_reason": "Done.",
        "updated_at": "2026-01-09T08:00:00.250+01:00",
        "closed_at": "2026-01-08T08:00:00Z",
        "comments": [
            { "author": "bob", "text": "Later.", "created_at": "2026-01-08T09:00:00Z" },
            { "author": "", "text": "Nobody said this.", "created_at": "2026-01-05T08:00:00Z" },
        ],
    });
    let changed = Timestamp::from_unix_millis(at(9, 420).unix_millis() + 250);
    let expected = [
        comment(at(5, 480), "Nobody said this."),
        comment(at(8, 480), "Close reason: Done."),
        comment(at(8, 540), "bob: Later."),
        comment(changed, "Design: One page.\nOne cart."),
        comment(changed, "Notes: Asked."),
    ];
    assert_eq!(bead(more).comments, expected, "the oldest first");

    // A bead that was never changed was made at some time.
    let more = json!({ "notes": "Asked.", "close_reason": "Done.", "updated_at": null });
    let expected = [
        comment(at(2, 480), "Notes: Asked."),
        comment(at(2, 480), "Close reason: Done."),
    ];
    assert_eq!(bead(more).comments, expected);
}

#[test]
fn a_text_that_is_empty_makes_no_comment() {
    let more = json!({
        "design": "",
        "notes": " \n\t",
        "close_reason": null,
        "comments": [{ "author": "ada", "text": " ", "created_at": "2026-01-05T08:00:00Z" }],
    });
    assert_eq!(bead(more).comments, []);
}

#[test]
fn the_old_tracker_comes_over_closed() {
    let more = json!({ "issue_type": "epic", "labels": ["uac-tracker", "docs"] });
    let tracker = bead(more);
    assert!(tracker.closed);
    assert_eq!(tracker.kind, BeadKind::Epic);
    assert!(tracker.labels.contains("uac-tracker"));
    // It says that it was open there.
    assert!(tracker.was.starts_with("epic, open, "));
}

#[test]
fn what_has_no_place_here_is_kept_as_words() {
    let link =
        |to: &str, sort: &str| json!({ "issue_id": "shop-1", "depends_on_id": to, "type": sort });
    let more = json!({
        "issue_type": "feature",
        "status": "in_progress",
        "priority": 0,
        "started_at": "2026-01-04T23:30:00-02:00",
        "due_at": "2026-02-01T08:00:00Z",
        "external_ref": "gh-9",
        "dependencies": [
            link("shop-2", "parent-child"),
            link("shop-3", "parent-child"),
            link("shop-4", "blocks"),
            link("external:far:cap", "blocks"),
            link("far/shop-5", "blocks"),
        ],
    });
    let bead = bead(more);
    assert_eq!(bead.parent, Some(id("shop-2")), "one parent, the first");
    let waits: Vec<&BeadId> = bead.dependencies.iter().collect();
    assert_eq!(waits, [&id("external:far:cap"), &id("shop-4")]);
    assert_eq!(
        bead.was,
        "feature, in_progress, priority 0, created 2026-01-02, changed 2026-01-03, \
         started 2026-01-05, due 2026-02-01, external reference gh-9, parent-child shop-3, \
         blocks far/shop-5"
    );
}

/// It is one short line for people, whatever the old store holds.
#[test]
fn the_words_stay_one_short_line() {
    let links: Vec<Value> = (2..9)
        .map(|n| json!({ "depends_on_id": format!("shop-{n}"), "type": "related" }))
        .collect();
    let more = json!({
        "issue_type": "odd\nkind",
        "external_ref": "r".repeat(3000),
        "dependencies": links,
    });
    let was = bead(more).was;
    assert!(was.starts_with("odd kind, open, "), "{was}");
    assert!(
        was.ends_with("r…, related shop-2, related shop-3, related shop-4, 4 more links"),
        "{was}"
    );
    assert!(was.chars().count() < 300, "{was}");
    // It is the mark of an adopted bead, so it is never empty.
    let bare = json!({ "id": "shop-1", "title": "T" });
    assert_eq!(backlog(&[bare]).beads[0].was, "task, open");
}

#[test]
fn a_line_that_is_no_bead_is_left_out_and_counted() {
    let good = row("shop-1", json!({})).to_string();
    let lines = [
        r#"{"_type":"memory","key":"k","value":"remembered"}"#,
        "",
        r#"{"_type":"config","id":7,"title":[1],"labels":"none"}"#,
        &good,
        r#"{"_type":7}"#,
        "  ",
    ];
    let read = read(&lines.join("\r\n")).unwrap();
    assert_eq!(read.beads.len(), 1);
    let expected = BTreeMap::from([("lines that are no bead", 3)]);
    assert_eq!(left_out(&read), expected);
    // A bead need not say that it is one.
    let mut plain = row("shop-1", json!({}));
    plain.as_object_mut().unwrap().remove("_type");
    assert_eq!(backlog(&[plain]).beads.len(), 1);
}

/// The error says which line it is and what is wrong with it. What stands
/// in the line may be anything, so it is not repeated.
#[test]
fn a_line_that_cannot_be_read_is_named_and_nothing_comes_over() {
    let wrong = |more: Value| row("shop-2", more).to_string();
    let cases = [
        (
            r#"{"id":"private","title":"#.to_owned(),
            "it is no JSON from column 24 on",
        ),
        ("private".to_owned(), "it is no JSON from column 1 on"),
        (r#"["private"]"#.to_owned(), "the bead is no object"),
        (
            r#"{"title":"private"}"#.to_owned(),
            "id of the bead is no bead id",
        ),
        (
            wrong(json!({ "id": "private/2" })),
            "id of the bead is no bead id",
        ),
        (wrong(json!({ "title": " " })), "the bead has no title"),
        (
            wrong(json!({ "title": ["private"] })),
            "title of the bead is no text",
        ),
        (
            wrong(json!({ "labels": "private" })),
            "labels of the bead is no list",
        ),
        (
            wrong(json!({ "labels": [["private"]] })),
            "a label is no text",
        ),
        (
            wrong(json!({ "created_at": "private" })),
            "created_at of the bead is no time after 1970",
        ),
        (
            wrong(json!({ "closed_at": "1960-01-01T00:00:00Z" })),
            "closed_at of the bead is no time after 1970",
        ),
        (
            wrong(json!({ "comments": ["private"] })),
            "a comment is no object",
        ),
        (
            wrong(json!({ "comments": [{ "text": "private" }] })),
            "a comment has no time",
        ),
        (
            wrong(json!({ "dependencies": [{ "depends_on_id": 1 }] })),
            "depends_on_id of a link is no text",
        ),
        // What the store here does not take. It would stop the adoption
        // only at the piece the bead is in, with others there already.
        (
            wrong(json!({ "id": "-private" })),
            "the id begins with a dash, and the store here reads that as an option",
        ),
        (
            wrong(json!({ "id": "\u{fc}".repeat(256) })),
            "the id has 256 characters, and the store here holds 255",
        ),
        (
            wrong(json!({ "title": "\u{fc}".repeat(251) })),
            "the title takes 502 bytes, and the store here holds 500",
        ),
        (
            wrong(json!({ "labels": ["fits", "\u{fc}".repeat(256)] })),
            "a label has 256 characters, and the store here holds 255",
        ),
    ];
    for (line, why) in cases {
        let good = row("shop-1", json!({}));
        let error = read(&format!("{good}\n\n{line}\n{good}\n")).unwrap_err();
        assert_eq!(error, format!("line 3 cannot be read: {why}"));
    }
    // Notes stand at the time of the last change. Without one there is none.
    let bare = json!({ "id": "shop-1", "title": "T", "notes": "private" });
    let error = read(&text(&[bare])).unwrap_err();
    assert_eq!(error, "line 1 cannot be read: the bead has no time");
}

/// An old store holds an id once. A file that has it twice is not all of the
/// store: as many lines as beads, and another bead is missing.
#[test]
fn a_file_that_names_a_bead_twice_is_refused() {
    let rows = ["shop-1", "shop-2", "shop-1"].map(|id| row(id, json!({})));
    assert_eq!(
        read(&text(&rows)).unwrap_err(),
        "line 3 cannot be read: its bead stands in line 1 already. An old store holds each once, \
         so another one may be missing: export it anew"
    );
}

/// The longest there may be of each: the real tool took these.
#[test]
fn what_the_store_here_just_holds_comes_over() {
    let (id, title, label) = ("i".repeat(255), "t".repeat(500), "\u{fc}".repeat(255));
    let bead = bead(json!({ "id": id, "title": title, "labels": [label] }));
    assert_eq!((bead.id.as_str(), &bead.title), (&*id, &title));
    assert!(bead.labels.contains(&label));
}

/// A store of maykr's own is no old store. Its tracker would come over as a
/// task, and what is steered, owned and answered there as plain words.
#[test]
fn an_export_of_a_store_maykr_keeps_is_refused() {
    let made = json!({ "created_by": "at=1798000001000 by=slayer" });
    let adopted = json!({ "metadata": { "data": { "adopted": "task, closed" } } });
    let wrote = json!({ "comments": [{
        "author": "at=1798000001000 by=maykrd", "text": "private", "created_at": "2026-01-02T08:00:00Z",
    }] });
    for more in [made, adopted, wrote] {
        let error = read(&text(&[row("shop-1", json!({})), row("shop-2", more)])).unwrap_err();
        assert_eq!(
            error,
            "line 2 cannot be read: maykr wrote this bead. The store is one maykr keeps for a \
             Project, and no old one"
        );
    }
    // Somebody may be called so, and keep entries of any name.
    let more =
        json!({ "created_by": "by=ada", "metadata": { "data": { "x": 1 }, "adopted": "y" } });
    assert_eq!(backlog(&[row("shop-1", more)]).beads.len(), 1);
}

#[test]
fn a_file_that_cannot_be_read_says_how_one_is_made() {
    let scratch = Scratch::new("file");
    let nowhere = scratch.0.join("nowhere.jsonl");
    let error = read_file(&nowhere).unwrap_err();
    let start = format!("{} cannot be read: ", nowhere.display());
    assert!(error.starts_with(&start), "{error}");
    assert!(error.ends_with(HOW), "{error}");
    assert_eq!(
        HOW,
        "Make the file where the old store is: `bd --readonly export --include-infra -o <file>`. \
         Keep it outside the checkout: it holds every old bead."
    );

    // One that is there and says something wrong is named with the line.
    let file = scratch.0.join("old.jsonl");
    fs::write(&file, "{}\n").unwrap();
    let error = read_file(&file).unwrap_err();
    let expected = format!(
        "{}, line 1 cannot be read: id of the bead is no bead id",
        file.display()
    );
    assert_eq!(error, expected);
    // An old store without a bead is an empty file.
    fs::write(&file, "").unwrap();
    assert_eq!(read_file(&file), Ok(Backlog::default()));
}

#[test]
fn an_old_store_is_found_from_everywhere_in_its_checkout() {
    let scratch = Scratch::new("checkout");
    let top = &scratch.0;
    let deep = top.join("crates/one");
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir(top.join(".git")).unwrap();
    assert!(!is_there(top) && !is_there(&deep));
    fs::create_dir(top.join(".beads")).unwrap();
    assert!(is_there(top) && is_there(&deep));
    // Another checkout inside is another project.
    let inner = top.join("vendor/other");
    fs::create_dir_all(inner.join("src")).unwrap();
    fs::write(inner.join(".git"), "gitdir: elsewhere\n").unwrap();
    assert!(!is_there(&inner.join("src")));
}

/// A throwaway directory, removed when the value is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let name = format!("maykr-old-store-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
