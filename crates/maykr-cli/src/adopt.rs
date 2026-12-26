//! Old beads come along: the ones a project had in another store before it
//! came to maykr, out of the file the tool of that store exported.
//!
//! `maykr project adopt` copies them into a Project that is there, `maykr
//! onboard --adopt` into the one it adds. What the file looks like is known
//! to the reader in the environment and to nobody here. Without `--apply`
//! the daemon is asked nothing: what would come over is shown.

use std::path::Path;

use maykr_api::Verb;
use maykr_client::Env;
use maykr_core::{Backlog, LeftOut, OldBead, ProjectKey};
use maykr_daemon::MAX_LINE;

use crate::Plan;
use crate::args::Parsed;
use crate::toon::{Cell, Toon};

/// The words of the command of its own.
pub const WORDS: [&str; 2] = ["project", "adopt"];

/// How much of a request old beads may take, in bytes. A request is one
/// line, and the daemon reads none that is longer than `MAX_LINE`. What is
/// left is for the rest of the request.
const ROOM: u64 = MAX_LINE - 64 * KIB;

const KIB: u64 = 1024;

/// How many open beads a preview shows before it cuts.
const SHOWN: usize = 100;

/// A word as a POSIX shell reads it back unchanged.
pub(crate) fn shell(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@=+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// Old beads, and the file they are from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Old {
    pub file: String,
    pub backlog: Backlog,
}

impl Old {
    /// Reads a file. An error is what is wrong with it, or that the daemon
    /// could not be sent what it holds.
    pub fn read(env: &Env, file: &str) -> Result<Self, String> {
        let Some(store) = env.old_store() else {
            return Err("this client reads no old store".to_owned());
        };
        let backlog = (store.read)(Path::new(file))?;
        let line = serde_json::to_string(&backlog).map_err(|error| error.to_string())?;
        let size = line.len() as u64;
        if size > ROOM {
            return Err(format!(
                "the old beads in {file} take {} KiB, and one request holds {} KiB: nothing was \
                 sent. Do not split the file by hand: a link to a bead of another piece would be \
                 lost",
                size.div_ceil(KIB),
                ROOM / KIB
            ));
        }
        let file = file.to_owned();
        Ok(Self { file, backlog })
    }

    /// The ones that were not done, and how many were.
    fn sorted(&self) -> (Vec<&OldBead>, usize) {
        let open = self.backlog.beads.iter().filter(|bead| !bead.closed);
        let open: Vec<&OldBead> = open.collect();
        let closed = self.backlog.beads.len() - open.len();
        (open, closed)
    }

    /// What would come over, and what would stay behind.
    pub fn show(&self, out: &mut Toon) {
        let (open, closed) = self.sorted();
        out.text(0, "from", &self.file);
        out.plain(0, "old_beads", count(open.len(), closed));
        if !open.is_empty() {
            let rows: Vec<Vec<Cell>> = open
                .iter()
                .take(SHOWN)
                .map(|bead| {
                    vec![
                        Cell::text(&bead.id),
                        Cell::text(bead.kind),
                        Cell::text(&bead.title),
                    ]
                })
                .collect();
            out.table(0, "open", &["bead", "kind", "title"], &rows);
        }
        if let Some(more @ 1..) = open.len().checked_sub(SHOWN) {
            out.plain(0, "more_open", format!("{more} (--json shows them all)"));
        }
        left_out(out, &self.backlog.left_out);
    }

    /// The same, for `--json`.
    pub fn json(&self) -> serde_json::Value {
        let (open, closed) = self.sorted();
        let row = |bead: &&OldBead| {
            serde_json::json!({
                "bead": bead.id,
                "kind": bead.kind,
                "title": bead.title,
            })
        };
        serde_json::json!({
            "from": self.file,
            "old_beads": { "open": open.len(), "closed": closed },
            "open": open.iter().map(row).collect::<Vec<_>>(),
            "left_out": self.backlog.left_out,
        })
    }
}

/// So many beads, and how many of them are open.
pub(crate) fn count(open: usize, closed: usize) -> String {
    format!("{} ({open} open, {closed} closed)", open + closed)
}

/// What of the old store does not come over, by its sort.
pub(crate) fn left_out(out: &mut Toon, left_out: &[LeftOut]) {
    let rows: Vec<Vec<Cell>> = left_out
        .iter()
        .map(|left| vec![Cell::text(&left.what), Cell::bare(left.count)])
        .collect();
    if !rows.is_empty() {
        out.table(0, "left_out", &["what", "count"], &rows);
    }
}

/// What `maykr project adopt` comes to. An error is a command line that
/// cannot be carried out.
pub fn plan(parsed: &Parsed, env: &Env, json: bool) -> Result<Plan, String> {
    let project: ProjectKey = parsed.typed(0)?;
    let file = parsed.arg(1);
    if let Some(store) = env.old_store().filter(|_| file.is_empty()) {
        return Err(format!(
            "`maykr {}` needs the file with the old beads. {}",
            WORDS.join(" "),
            store.how
        ));
    }
    let old = Old::read(env, file)?;
    if parsed.has("apply") {
        let backlog = old.backlog;
        return Ok(Plan::Send(Verb::ProjectAdopt {
            project,
            backlog,
            part: maykr_api::Part::All,
        }));
    }
    let help = [format!(
        "Show this to the Slayer. On their yes run `maykr {} {project} {} --apply`",
        WORDS.join(" "),
        shell(file)
    )];
    if json {
        let mut line = old.json();
        line["type"] = "adopt_preview".into();
        line["project"] = project.as_str().into();
        line["help"] = help.to_vec().into();
        return Ok(Plan::Show(format!("{line}\n")));
    }
    let mut out = Toon::new();
    out.plain(0, "adopt", "preview, nothing is written yet");
    out.text(0, "project", &project);
    old.show(&mut out);
    out.help(&help);
    Ok(Plan::Show(out.finish()))
}
