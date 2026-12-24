//! `maykr guide`: the ways that take several commands, for a reader no role
//! file tells them.
//!
//! A guide is text of the program, as its help is. It asks the daemon
//! nothing, so it can be read when the daemon is down and before there is
//! a Project. It proves nothing and stops nobody.
//!
//! A guide is one file in `guides/` and one row here. It is added only for
//! a way that crosses several commands and that no single answer can
//! carry. What one answer can say is its next step; what a Session in its
//! seat must know is in its role file.

use crate::args::Usage;
use crate::toon::{Cell, Toon};

/// The word of the command.
pub const WORD: &str = "guide";

/// One guide.
#[derive(Debug, Clone, Copy)]
pub struct Guide {
    pub name: &'static str,
    /// When to read it.
    pub when: &'static str,
    /// Markdown.
    pub text: &'static str,
}

/// Every guide, in the order they are listed.
pub static GUIDES: &[Guide] = &[
    Guide {
        name: "onboard",
        when: "A repository shall become a Project",
        text: include_str!("../guides/onboard.md"),
    },
    Guide {
        name: "no-seat",
        when: "You are an agent and `maykr` says `you: slayer`",
        text: include_str!("../guides/no-seat.md"),
    },
];

/// The names of the guides, in one line.
pub fn names() -> String {
    let names: Vec<&str> = GUIDES.iter().map(|guide| guide.name).collect();
    names.join(", ")
}

/// What `maykr guide` prints: the list, or the guide with this name as it
/// is written. An error is a name no guide has.
pub fn show(name: Option<&str>, json: bool) -> Result<String, Usage> {
    let Some(name) = name else {
        return Ok(list(json));
    };
    let Some(guide) = GUIDES.iter().find(|guide| guide.name == name) else {
        let message = format!("unknown guide {name:?}: one of {}", names());
        let help = "Run `maykr guide` to see when to read each".to_owned();
        return Err(Usage::new(message, [help]));
    };
    if json {
        let line = serde_json::json!({
            "type": "guide",
            "name": guide.name,
            "when": guide.when,
            "text": guide.text,
        });
        return Ok(format!("{line}\n"));
    }
    Ok(guide.text.to_owned())
}

/// The guides, and when to read each.
fn list(json: bool) -> String {
    if json {
        let row = |guide: &Guide| serde_json::json!({ "name": guide.name, "when": guide.when });
        let rows: Vec<serde_json::Value> = GUIDES.iter().map(row).collect();
        let line = serde_json::json!({ "type": "guides", "guides": rows });
        return format!("{line}\n");
    }
    let row = |guide: &Guide| vec![Cell::text(guide.name), Cell::text(guide.when)];
    let rows: Vec<Vec<Cell>> = GUIDES.iter().map(row).collect();
    let mut out = Toon::new();
    out.table(0, "guides", &["name", "when"], &rows);
    out.help(&["Run `maykr guide <name>` to read one".to_owned()]);
    out.finish()
}
