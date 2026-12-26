//! Old beads come along: the ones a project had in another store before it
//! came to maykr, out of the file the tool of that store exported.
//!
//! `maykr project adopt` copies them into a Project that is there, `maykr
//! onboard --adopt` into the one it adds. Whoever names where the store is
//! instead has the file made and taken away again, by its tool and with their
//! own rights. What the file looks like is known to the reader in the
//! environment and to nobody here. Without `--apply`
//! the daemon is asked nothing: what would come over is shown.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use maykr_api::{Part, Verb};
use maykr_client::{Env, OldStore};
use maykr_core::pieces::{Limits, pieces};
use maykr_core::{Backlog, LeftOut, OldBead, ProjectKey};
use maykr_daemon::MAX_LINE;

use crate::Plan;
use crate::args::Parsed;
use crate::onboard::WORD;
use crate::pieces::Pieces;
use crate::toon::{Cell, Toon};

/// The words of the command of its own.
pub const WORDS: [&str; 2] = ["project", "adopt"];

/// The flag of `project adopt` that names the directory of the old store.
pub const FROM: &str = "from-store";

/// The same for `onboard`.
pub const ADOPT_FROM: &str = "adopt-from";

/// The flag that names the tool of the old store.
pub const OLD_TOOL: &str = "old-tool";

/// How much of a request old beads may take, in bytes. A request is one
/// line, and the daemon reads none that is longer than `MAX_LINE`. What is
/// left is for the rest of the request.
const ROOM: u64 = MAX_LINE - 64 * KIB;

/// How much one request of several may be. The daemon has the import done
/// twice for each, once to try it, and answers nobody else meanwhile. Three
/// seconds of work are some 350 beads of the usual sort; on a machine that is
/// five times slower the import is still far from the limit of one call.
const PIECE: Limits = Limits {
    work: Duration::from_secs(3),
    length: ROOM as usize / 2,
    request: ROOM as usize,
};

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

/// Where old beads come from, as the command line names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    /// The file somebody had the old tool write.
    File(String),
    /// The directory of the old store. Its tool is asked for the file.
    Store { dir: String, tool: Option<String> },
}

impl Source {
    /// What a command line says of it, if anything. `file` names a file, and
    /// `from` is the flag that names a directory.
    pub fn of(parsed: &Parsed, file: Option<&str>, from: &str) -> Result<Option<Self>, String> {
        let tool = parsed.opt(OLD_TOOL).map(str::to_owned);
        match (file, parsed.opt(from)) {
            (Some(_), Some(_)) => Err(format!(
                "a file with old beads and `--{from}` exclude each other: name one of them"
            )),
            (_, None) if tool.is_some() => Err(format!(
                "`--{OLD_TOOL}` goes with `--{from} <directory>`: a file is read without a tool"
            )),
            (Some(file), None) => Ok(Some(Self::File(file.to_owned()))),
            (None, Some(dir)) => Ok(Some(Self::Store {
                dir: dir.to_owned(),
                tool,
            })),
            (None, None) => Ok(None),
        }
    }

    fn read(&self, store: &OldStore) -> Result<Backlog, String> {
        match self {
            Self::File(file) => (store.read)(Path::new(file)),
            Self::Store { dir, tool } => {
                (store.export)(Path::new(dir), tool.as_deref().map(Path::new))
            }
        }
    }

    /// What the beads are from, for a person.
    fn place(&self) -> &str {
        match self {
            Self::File(place) | Self::Store { dir: place, .. } => place,
        }
    }

    /// The words that name it behind `maykr project adopt <project>`.
    pub fn words(&self) -> String {
        match self {
            Self::File(file) => shell(file),
            Self::Store { .. } => self.flags("", FROM),
        }
    }

    /// The flags that name it: `file` for a file, `from` for a directory.
    pub fn flags(&self, file: &str, from: &str) -> String {
        match self {
            Self::File(name) => format!("--{file} {}", shell(name)),
            Self::Store { dir, tool } => {
                let mut words = format!("--{from} {}", shell(dir));
                if let Some(tool) = tool {
                    words.push_str(&format!(" --{OLD_TOOL} {}", shell(tool)));
                }
                words
            }
        }
    }
}

/// Whether a command line has the tool of an old store run. That is for the
/// Slayer, as what follows is: a session is refused before anything runs.
pub(crate) fn runs_the_tool(path: &[&str], parsed: &Parsed) -> bool {
    path == WORDS && parsed.has(FROM) || path == [WORD] && parsed.has(ADOPT_FROM)
}

/// Old beads, and where they are from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Old {
    pub source: Source,
    pub backlog: Backlog,
    /// The beads as they are sent, one request for each. One at least.
    pieces: Vec<Vec<OldBead>>,
}

impl Old {
    /// Reads them. An error is what is wrong with the file or with the tool
    /// that makes it, or that the daemon could not be sent what it holds.
    pub fn read(env: &Env, source: Source) -> Result<Self, String> {
        let Some(store) = env.old_store() else {
            return Err("this client reads no old store".to_owned());
        };
        let backlog = source.read(&store)?;
        // A bead that cannot be written cannot be sent either.
        let length =
            |bead: &OldBead| serde_json::to_string(bead).map_or(usize::MAX, |s| s.len() + 1);
        let pieces = pieces(backlog.beads.clone(), PIECE, length).map_err(|long| {
            format!(
                "old bead {} from {} takes {} KiB, and one request holds {} KiB: nothing was \
                 sent. {}",
                long.bead,
                source.place(),
                (long.length as u64).div_ceil(KIB),
                ROOM / KIB,
                match &source {
                    Source::File(_) => "Shorten it in the file, or take its line out".to_owned(),
                    Source::Store { .. } => format!(
                        "Shorten it there, or make a file, take its line out and name the file. {}",
                        store.how
                    ),
                }
            )
        })?;
        Ok(Self {
            source,
            backlog,
            pieces,
        })
    }

    /// The requests that bring them. `first` makes the one with the first
    /// piece, or with all of them when that is one.
    pub fn send(self, project: ProjectKey, first: impl FnOnce(Backlog, Part) -> Verb) -> Plan {
        if self.pieces.len() < 2 {
            return Plan::Send(first(self.backlog, Part::All));
        }
        let beads = self.backlog.beads.len();
        let mut rest = self.pieces;
        let backlog = Backlog {
            beads: rest.remove(0),
            left_out: Vec::new(),
        };
        let pieces = Pieces {
            project,
            rest,
            left_out: self.backlog.left_out,
            beads,
            from: self.source.words(),
        };
        Plan::SendAll(first(backlog, Part::Piece), pieces)
    }

    /// What most of the old ids begin with, before their last dash.
    pub fn beginning(&self) -> Option<&str> {
        let mut found: BTreeMap<&str, usize> = BTreeMap::new();
        for bead in &self.backlog.beads {
            if let Some((beginning, _)) = bead.id.as_str().rsplit_once('-') {
                *found.entry(beginning).or_default() += 1;
            }
        }
        let most = found.into_iter().max_by_key(|(_, count)| *count);
        most.map(|(beginning, _)| beginning)
    }

    /// What there is to say in a preview: that nothing of it is kept where
    /// the tool is asked, and that there are several pieces.
    pub fn to_know(&self) -> Vec<String> {
        let mut help = Vec::new();
        if matches!(self.source, Source::Store { .. }) {
            help.push(
                "--apply has the store exported anew: what is written there after this preview \
                 comes over too. The answer counts what came"
                    .to_owned(),
            );
        }
        let many = self.pieces.len();
        if many > 1 {
            help.push(format!(
                "With --apply the old beads go to the daemon in {many} pieces, one after the \
                 other: give the command some minutes. A stop leaves whole pieces, and the same \
                 command brings the rest"
            ));
        }
        help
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
        out.text(0, "from", self.source.place());
        out.plain(0, "old_beads", count(open.len(), closed));
        out.plain(0, "pieces", self.pieces.len());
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
            "from": self.source.place(),
            "old_beads": { "open": open.len(), "closed": closed },
            "pieces": self.pieces.len(),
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
    let file = Some(parsed.arg(1)).filter(|file| !file.is_empty());
    let Some(source) = Source::of(parsed, file, FROM)? else {
        let how = env.old_store().map_or("", |store| store.how);
        let words = WORDS.join(" ");
        return Err(format!(
            "`maykr {words}` needs the old beads. `maykr {words} {project} --{FROM} <directory>` \
             gets them from the old store in that directory. Or name a file with them. {how}"
        ));
    };
    let old = Old::read(env, source)?;
    if parsed.has("apply") {
        let first = |backlog, part| Verb::ProjectAdopt {
            project: project.clone(),
            backlog,
            part,
        };
        return Ok(old.send(project.clone(), first));
    }
    let next = format!(
        "Show this to the Slayer. On their yes run `maykr {} {project} {} --apply`",
        WORDS.join(" "),
        old.source.words()
    );
    let mut help = old.to_know();
    help.push(next);
    if json {
        let mut line = old.json();
        line["type"] = "adopt_preview".into();
        line["project"] = project.as_str().into();
        line["help"] = help.into();
        return Ok(Plan::Show(format!("{line}\n")));
    }
    let mut out = Toon::new();
    out.plain(0, "adopt", "preview, nothing is written yet");
    out.text(0, "project", &project);
    old.show(&mut out);
    out.help(&help);
    Ok(Plan::Show(out.finish()))
}
