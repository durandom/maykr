//! `maykrd drift`: how the harness files of the hosts differ from what is
//! declared for every host, and which keys of them are somebody else's.
//!
//! It only looks, on this host and by commands on the others. `apply`
//! writes what stands in the table `drift` here, and nothing else.
//!
//! What is declared is read first, for every harness. One file that is
//! refused ends it there, for `apply` too: a person corrects it, and never
//! finds one half of the hosts written and the other not.
//!
//! Of a text its lines are counted, and of a key nobody declared only the
//! name is said: the file is the person's, and the value may be a login. It
//! may be one under a declared key too, so of what is found there no text
//! is shown (`without_text`). A table or a list that is written over is
//! told by how much of it goes.

use std::fmt;
use std::path::{Path, PathBuf};

use maykr_core::harness_config::{ConfigError, Differs, Drift, Host, Key, Profile, Setting};
use maykr_core::{ArenaName, HarnessConfig};
use maykr_daemon::arenas::{self, ARENAS, Arena};
use maykr_daemon::profiles::{self, ForHosts};
use maykr_daemon::programs::{self, PROGRAMS};
use maykr_daemon::{ArenaFiles, FilesError, Home, Programs};
use maykr_harness_claude::{ArenaHarness, ClaudeHarness, config as claude};
use maykr_harness_codex::CodexHarness;
use maykr_harness_files::host::{From, refused, set_up};
use maykr_harness_files::instructions;
use maykr_harness_pi::PiHarness;

use crate::arena_tools::programs_on;
use crate::check::cell;
use crate::ways::{is_here, way};

/// A harness whose files on the hosts the daemon looks after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Claude,
    Codex,
    Pi,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Pi];

    /// Its name in the configuration tree.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Claude => maykr_harness_claude::NAME,
            Self::Codex => maykr_harness_codex::NAME,
            Self::Pi => maykr_harness_pi::NAME,
        }
    }

    /// Its directory in the home of its user. Where it is not there, nobody
    /// has set the harness up.
    pub(crate) fn dir(self, host: &Host) -> PathBuf {
        host.home.join(match self {
            Self::Claude => claude::DIR,
            Self::Codex => maykr_harness_codex::config::DIR,
            Self::Pi => maykr_harness_pi::DIR,
        })
    }

    pub(crate) fn instructions_file(self, host: &Host) -> PathBuf {
        match self {
            Self::Claude => claude::instructions_file(host),
            Self::Codex => maykr_harness_codex::config::instructions_file(host),
            Self::Pi => maykr_harness_pi::instructions_file(host),
        }
    }

    /// The table of the keys that others hold, as it stands at the end of
    /// the profile maykr ships. `None`: that one has none, since no setting
    /// of a host is written for this harness.
    fn shipped_table(self) -> Option<&'static str> {
        let profile = match self {
            Self::Claude => maykr_harness_claude::PROFILE,
            Self::Codex => maykr_harness_codex::PROFILE,
            Self::Pi => maykr_harness_pi::PROFILE,
        };
        let at = profile.find("\n[held]\n")?;
        Some(&profile[at + 1..])
    }

    /// The harness on this host, or on the one that is reached with `files`.
    /// Its program is not run for this, and needs not be there.
    fn on(self, files: Option<&ArenaFiles>) -> Box<dyn HarnessConfig> {
        let (program, path) = (PathBuf::from("/"), Vec::new());
        match (self, files) {
            (Self::Claude, None) => Box::new(ClaudeHarness { program, path }),
            (Self::Claude, Some(files)) => {
                let harness = ClaudeHarness { program, path };
                Box::new(ArenaHarness::on(harness, files.clone()))
            }
            (Self::Codex, _) => Box::new(CodexHarness { program, path }),
            (Self::Pi, _) => Box::new(PiHarness { program, path }),
        }
    }

    /// The harness on this host.
    pub(crate) fn here(self) -> Box<dyn HarnessConfig> {
        self.on(None)
    }

    /// What of its files differs, on this host or on another one.
    fn drift(
        self,
        files: Option<&ArenaFiles>,
        profile: &Profile,
        host: &Host,
    ) -> Result<Vec<Drift>, ConfigError> {
        let files = match (self, files) {
            (Self::Codex | Self::Pi, Some(files)) => files,
            _ => return self.on(files).drift(profile, host),
        };
        // These two look on this host alone, so their text is compared here.
        // What of codex would have to be compared besides is said and not
        // passed over; the settings of pi are for its sessions.
        let mut settings = profile.host_settings();
        let setting = settings.find(|(_, setting)| setting.value().is_some());
        if let (Self::Codex, Some((key, _))) = (self, setting) {
            return Err(refused(format!(
                "no setting of {} on another host is compared yet, and the profile declares {key}",
                self.name()
            )));
        }
        set_up(From::There(files), &self.dir(host))?;
        let file = self.instructions_file(host);
        let differs = instructions::drift(From::There(files), &file, profile.host_text())?;
        Ok(Vec::from_iter(differs))
    }
}

/// One difference between a host and what is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub arena: ArenaName,
    pub harness: Kind,
    pub file: PathBuf,
    /// Whether the whole file is one text. Else the row is about a key in it.
    pub is_text: bool,
    pub key: String,
    /// `changed`; `missing`; or `default`, which is set once and is then
    /// the person's.
    pub how: &'static str,
    /// What is declared. Of a text its lines, of a table its size.
    pub declared: String,
    /// What is there, said the same way, and of a table how much of it
    /// stays. Empty: nothing is there.
    pub found: String,
}

/// A file to write that is a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub arena: ArenaName,
    pub file: PathBuf,
    pub leads_to: PathBuf,
    /// What becomes of both.
    pub then: &'static str,
}

impl Link {
    pub(crate) const CUT: &str =
        "a file takes the place of the link, and what it leads to stays as it is";
    pub(crate) const KEPT: &str = "the link stays, and the file it leads to is written";
    /// It leads to the text of another harness, which may be written first.
    const DEPENDS: &str = "the link stays if it shows the declared text once the file it leads to \
                           is written; else a file takes its place";

    /// The files of these rows that are links.
    fn among(rows: &[Row]) -> Vec<Self> {
        let mut links: Vec<Self> = Vec::new();
        for row in rows {
            let known = |link: &Self| link.arena == row.arena && link.file == row.file;
            if !row.file.is_symlink() || links.iter().any(known) {
                continue;
            }
            // One that leads nowhere has no row: it could not be looked at.
            let Ok(leads_to) = row.file.canonicalize() else {
                continue;
            };
            let is_it = |other: &Row| {
                let file = (!other.file.is_symlink()).then(|| other.file.canonicalize());
                file.is_some_and(|file| file.is_ok_and(|file| file == leads_to))
            };
            let then = match row.is_text {
                false => Self::KEPT,
                true if rows.iter().any(is_it) => Self::DEPENDS,
                true => Self::CUT,
            };
            links.push(Self {
                arena: row.arena.clone(),
                file: row.file.clone(),
                leads_to,
                then,
            });
        }
        links
    }
}

/// The key that an adapter gives to the row of a text.
const TEXT: &str = "instructions";

/// Why a row is not written.
const NO_TABLE: &str = "the profile has no [held]";
const ELSEWHERE: &str = "on another host nothing is written yet";

/// Everything that was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drifts {
    /// What `maykrd apply` writes. It writes nothing else.
    pub drift: Vec<Row>,
    /// Those files of `drift` that are links.
    pub links: Vec<Link>,
    /// What differs too and is not written, and why.
    pub left: Vec<(Row, &'static str)>,
    /// The keys of the hosts that somebody else writes, and who.
    pub held: Vec<(Kind, String, String)>,
    /// The keys nobody declared and nobody is said to hold.
    pub undeclared: Vec<(ArenaName, PathBuf, String)>,
    /// The harnesses nobody has set up on a host, by the directory that is
    /// not there. Nothing is made up for them.
    pub not_set_up: Vec<(ArenaName, Kind, PathBuf)>,
    /// What could not be looked at, and why.
    pub not_looked_at: Vec<(ArenaName, Option<Kind>, String)>,
    /// What to add to the configuration.
    pub hints: Vec<String>,
    /// The one Arena that was meant, when it was one.
    only: Option<ArenaName>,
}

impl Drifts {
    /// Whether everything could be looked at.
    pub fn whole(&self) -> bool {
        self.not_looked_at.is_empty()
    }

    /// Whether every host is as declared.
    pub fn as_declared(&self) -> bool {
        self.whole() && self.drift.is_empty() && self.left.is_empty()
    }

    /// Puts one difference into the table it belongs to. `here`: the host is
    /// this one.
    fn add(
        &mut self,
        arena: &ArenaName,
        harness: Kind,
        host: &Host,
        here: bool,
        declared: &ForHosts,
        Drift { file, key, how }: Drift,
    ) {
        let arena = arena.clone();
        let profile = &declared.profile;
        let is_text = file == harness.instructions_file(host);
        let (how, wanted, found) = match how {
            Differs::Undeclared => {
                // Without a profile every setting would be one nobody
                // declared. A text is no setting: that one is read in place
                // of the declared one.
                if declared.has_profile || key == TEXT {
                    self.undeclared.push((arena, file, key));
                }
                return;
            }
            Differs::Changed { wanted, found } => ("changed", wanted, without_text(found)),
            Differs::Missing => {
                let (how, wanted) = missing(profile, is_text, &key);
                (how, wanted, String::new())
            }
        };
        let row = Row {
            arena,
            harness,
            file,
            is_text,
            key,
            how,
            declared: wanted,
            found,
        };
        if !here {
            self.left.push((row, ELSEWHERE));
        } else if !is_text && profile.held().is_none() {
            self.left.push((row, NO_TABLE));
        } else {
            self.drift.push(row);
        }
    }

    /// The tables about what is not as declared, without the empty ones,
    /// and what to do about it.
    pub(crate) fn open(&self) -> String {
        let mut out = String::new();
        if !self.drift.is_empty() {
            out.push_str(&self.to_write());
        }
        out + &self.not_written()
    }

    fn to_write(&self) -> String {
        let columns = ["arena", "file", "key", "how", "declared", "found"];
        let row = |row: &Row| {
            let (declared, found) = (row.declared.clone(), row.found.clone());
            let [arena, file, key, how] = place(row);
            vec![arena, file, key, how, declared, found]
        };
        table("drift", &columns, self.drift.iter().map(row)) + &links(&self.links)
    }

    fn not_written(&self) -> String {
        let mut out = String::new();
        if !self.left.is_empty() {
            let columns = ["arena", "file", "key", "how", "why"];
            let row = |(row, why): &(Row, &str)| {
                let [arena, file, key, how] = place(row);
                vec![arena, file, key, how, (*why).to_owned()]
            };
            out.push_str(&table("left", &columns, self.left.iter().map(row)));
        }
        if !self.not_set_up.is_empty() {
            let row = |(arena, harness, dir): &(ArenaName, Kind, PathBuf)| {
                vec![arena.to_string(), harness.name().to_owned(), shown(dir)]
            };
            let rows = self.not_set_up.iter().map(row);
            out.push_str(&table("not_set_up", &["arena", "harness", "missing"], rows));
        }
        if !self.not_looked_at.is_empty() {
            let row = |(arena, harness, reason): &(ArenaName, Option<Kind>, String)| {
                let harness = harness.map_or("all", Kind::name).to_owned();
                vec![arena.to_string(), harness, reason.clone()]
            };
            let rows = self.not_looked_at.iter().map(row);
            let columns = ["arena", "harness", "reason"];
            out.push_str(&table("not_looked_at", &columns, rows));
        }
        for hint in &self.hints {
            out.push_str(hint);
            out.push('\n');
        }
        out
    }

    /// `maykrd apply` for the Arenas that were meant.
    fn command(&self) -> String {
        let only = self.only.as_ref();
        let arena = only.map_or_else(String::new, |arena| format!(" --arena {arena}"));
        format!("`maykrd apply{arena}`")
    }
}

/// Where a difference is, and which one it is.
fn place(row: &Row) -> [String; 4] {
    let how = row.how.to_owned();
    [
        row.arena.to_string(),
        shown(&row.file),
        row.key.clone(),
        how,
    ]
}

/// The table of the files that are links. Empty without one.
pub(crate) fn links(links: &[Link]) -> String {
    if links.is_empty() {
        return String::new();
    }
    let row = |link: &Link| {
        vec![
            link.arena.to_string(),
            shown(&link.file),
            shown(&link.leads_to),
            link.then.to_owned(),
        ]
    };
    let columns = ["arena", "file", "leads_to", "then"];
    table("links", &columns, links.iter().map(row))
}

/// What was found, as an output may say it. Of a table, a list and a text
/// an adapter says how much there is. Anything else it gives as it stands
/// in the file, and a text there may be a login, whoever declared the key.
fn without_text(found: String) -> String {
    let sizes = ["a table of ", "a list of ", "a text of "];
    let is_size = sizes.iter().any(|size| found.starts_with(size));
    let is_plain = matches!(&*found, "true" | "false" | "null") || found.parse::<f64>().is_ok();
    if is_size || is_plain {
        found
    } else {
        "another text".to_owned()
    }
}

pub(crate) fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// A table of the output: its name, how many rows it has, its columns, and
/// one line per row.
pub(crate) fn table(
    name: &str,
    columns: &[&str],
    rows: impl Iterator<Item = Vec<String>>,
) -> String {
    let line = |row: Vec<String>| {
        let cells: Vec<String> = row.iter().map(|text| cell(text)).collect();
        format!("  {}\n", cells.join(","))
    };
    let rows: Vec<String> = rows.map(line).collect();
    let head = format!("{name}[{}]{{{}}}:\n", rows.len(), columns.join(","));
    head + &rows.concat()
}

impl fmt::Display for Drifts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_write())?;
        let row = |(harness, key, owner): &(Kind, String, String)| {
            vec![harness.name().to_owned(), key.clone(), owner.clone()]
        };
        let rows = self.held.iter().map(row);
        f.write_str(&table("held", &["harness", "key", "owner"], rows))?;
        let row = |(arena, file, key): &(ArenaName, PathBuf, String)| {
            vec![arena.to_string(), shown(file), key.clone()]
        };
        let rows = self.undeclared.iter().map(row);
        f.write_str(&table("undeclared", &["arena", "file", "key"], rows))?;
        f.write_str(&self.not_written())?;
        let apply = self.command();
        if self.drift.is_empty() {
            write!(f, "nothing was written, and {apply} would write nothing")
        } else {
            write!(
                f,
                "nothing was written: {apply} writes the rows of `drift`, and no other key"
            )
        }
    }
}

/// What is declared for the hosts, all of it read, and the Arenas that are
/// meant.
pub(crate) struct Declared {
    /// The harnesses that something is declared for.
    pub(crate) harnesses: Vec<(Kind, ForHosts)>,
    pub(crate) arenas: Vec<Arena>,
    programs: Option<Programs>,
    hints: Vec<String>,
    only: Option<ArenaName>,
}

/// What is declared for every harness. An error is a file that is refused,
/// each once: the common text is read for more than one harness.
pub(crate) fn read_all(home: &Home) -> Vec<Result<(Kind, ForHosts), FilesError>> {
    let mut all = Vec::new();
    for kind in Kind::ALL {
        let declared = profiles::for_hosts(home, kind.name()).map(|found| (kind, found));
        if declared.is_ok() || !all.contains(&declared) {
            all.push(declared);
        }
    }
    all
}

/// What the person has to know of the settings of a harness that are not
/// written, and what to do about it.
fn hint(home: &Home, kind: Kind, declared: &ForHosts) -> Option<String> {
    let file = shown(&profiles::global_file(home, kind.name()));
    if !declared.has_profile {
        // `init` writes that of no other harness.
        let missing = format!(
            "{file} is not there, so no setting of a host is declared. `maykrd init` writes the \
             shipped one"
        );
        return (kind == Kind::Claude).then_some(missing);
    }
    let mut settings = declared.profile.host_settings();
    let declares = settings.any(|(_, setting)| setting.value().is_some());
    if declared.profile.held().is_some() || !declares {
        return None;
    }
    let table = kind.shipped_table()?.lines();
    let table: Vec<String> = table.map(|line| format!("  {line}")).collect();
    Some(format!(
        "{file} has no table [held]: nobody has said who else writes the settings of a host, so \
         none is written. Add the table at the end of that file, and run `maykrd drift` again \
         before `maykrd apply`: an empty one says that nobody else writes them, and then all that \
         stands under a declared key goes. This is the one maykr ships:\n{}",
        table.join("\n")
    ))
}

impl Declared {
    /// Reads what is declared, for all Arenas or for one. Everything is
    /// read before anybody looks at a host.
    pub(crate) fn read(home: &Home, only: Option<&ArenaName>) -> Result<Self, String> {
        let mut harnesses = Vec::new();
        let mut refused = Vec::new();
        for declared in read_all(home) {
            match declared {
                Ok((_, found)) if !found.has_profile && found.text.is_none() => {}
                Ok(found) => harnesses.push(found),
                Err(error) => refused.push(error.to_string()),
            }
        }
        if !refused.is_empty() {
            return Err(refused.join("\n"));
        }
        if harnesses.is_empty() {
            return Err(format!(
                "neither {} nor {} is there: nothing is declared. Run `maykrd init`, which writes \
                 the shipped profile",
                shown(&profiles::global_file(home, Kind::Claude.name())),
                shown(&profiles::common_text(home)),
            ));
        }
        let arenas = arenas::load(home).map_err(|error| error.to_string())?;
        let arenas = arenas.ok_or_else(|| format!("{ARENAS} is not there: no host is declared"))?;
        // Else every host would be as declared, and nobody has looked at one.
        if arenas.list().is_empty() {
            return Err(format!(
                "{ARENAS} declares no arena: there is no host to look at"
            ));
        }
        if let Some(name) = only.filter(|name| arenas.get(name).is_none()) {
            return Err(format!("{ARENAS} declares no arena {name}"));
        }
        let meant = |arena: &&Arena| only.is_none_or(|name| arena.name == *name);
        let hints = harnesses.iter();
        Ok(Self {
            hints: hints
                .filter_map(|(kind, declared)| hint(home, *kind, declared))
                .collect(),
            harnesses,
            arenas: arenas.list().iter().filter(meant).cloned().collect(),
            programs: programs::load(home).map_err(|error| error.to_string())?,
            only: only.cloned(),
        })
    }

    /// Looks at every host that is meant, and writes nothing.
    pub(crate) fn look(&self) -> Drifts {
        let mut found = Drifts {
            hints: self.hints.clone(),
            only: self.only.clone(),
            ..Drifts::default()
        };
        for (kind, declared) in &self.harnesses {
            for (key, owner) in declared.profile.held().into_iter().flatten() {
                found.held.push((*kind, key.to_string(), owner.clone()));
            }
        }
        for arena in &self.arenas {
            match reach(arena, self.programs.as_ref()) {
                Err(why) => found.not_looked_at.push((arena.name.clone(), None, why)),
                Ok((host, files)) => {
                    for (kind, declared) in &self.harnesses {
                        self.look_at(arena, &host, files.as_ref(), *kind, declared, &mut found);
                    }
                }
            }
        }
        found.links = Link::among(&found.drift);
        found
    }

    fn look_at(
        &self,
        arena: &Arena,
        host: &Host,
        files: Option<&ArenaFiles>,
        kind: Kind,
        declared: &ForHosts,
        found: &mut Drifts,
    ) {
        let name = &arena.name;
        let dir = kind.dir(host);
        // One the daemon is to run there and cannot is no quiet matter, and
        // neither is one that something is in the way of, or that nobody may
        // look at: the adapter says it.
        if from(files).lacks(&dir) == Ok(true) && !self.runs(arena, kind) {
            found.not_set_up.push((name.clone(), kind, dir));
            return;
        }
        match kind.drift(files, &declared.profile, host) {
            Ok(rows) => {
                for row in rows {
                    found.add(name, kind, host, files.is_none(), declared, row);
                }
            }
            Err(why) => {
                let why = why.to_string();
                found.not_looked_at.push((name.clone(), Some(kind), why));
            }
        }
    }

    /// Whether the daemon has a program of the harness on the Arena, to run
    /// its sessions with.
    fn runs(&self, arena: &Arena, kind: Kind) -> bool {
        let programs = self.programs.as_ref();
        let there = programs.and_then(|programs| programs_on(arena, programs).ok().flatten());
        there.is_some_and(|there| there.harness.contains_key(kind.name()))
    }
}

/// How something that is not there is missing, and what is declared for it.
fn missing(profile: &Profile, is_text: bool, key: &str) -> (&'static str, String) {
    if is_text {
        let text = profile.host_text().unwrap_or_default();
        return (
            "missing",
            format!("a text of {} lines", text.lines().count()),
        );
    }
    let key = key.parse::<Key>().ok();
    let setting = key.and_then(|key| profile.get(&key));
    let how = match setting {
        Some(Setting::Fleeting(_)) => "default",
        _ => "missing",
    };
    let value = setting.and_then(Setting::value);
    let value = value.map(|value| maykr_harness_files::shown::declared(&claude::to_json(value)));
    (how, value.unwrap_or_default())
}

pub(crate) fn from(files: Option<&ArenaFiles>) -> From<'_> {
    files.map_or(From::Here, From::There)
}

/// The host of an Arena, and the way to its files when it is not this one.
/// An error is an Arena of which nothing can be looked at. A host that does
/// not answer is waited for here, and once.
pub(crate) fn reach(
    arena: &Arena,
    programs: Option<&Programs>,
) -> Result<(Host, Option<ArenaFiles>), String> {
    let home = (arena.home.clone()).ok_or_else(|| format!("it names no home in {ARENAS}"))?;
    let files = if is_here(arena) {
        None
    } else {
        let programs = programs.ok_or_else(|| format!("{PROGRAMS} is not there"))?;
        let exec = way(arena, programs)?.ok_or("it does not say how it is reached")?;
        Some(ArenaFiles::new(exec, arena.name.clone()))
    };
    let there = match &files {
        None => home.is_dir(),
        Some(files) => files.is_dir(&home)?,
    };
    if !there {
        return Err(format!("its home {} is no directory", home.display()));
    }
    Ok((Host { home }, files))
}

/// Compares the harness files of every declared Arena, or of one, with what
/// is declared for the hosts.
pub fn drift(home: &Home, only: Option<&ArenaName>) -> Result<Drifts, String> {
    Ok(Declared::read(home, only)?.look())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// codex reads such a file in place of the one that is written, and the
    /// text reaches no session. Its settings nobody declared either.
    #[test]
    fn a_file_that_is_read_in_place_of_a_text_is_named_without_a_profile_too() {
        let home = PathBuf::from("/home/agent");
        let row = |file: &str, key: &str| Drift {
            file: home.join(file),
            key: key.to_owned(),
            how: Differs::Undeclared,
        };
        let setting = row(".codex/config.toml", "model");
        let other = row(".codex/AGENTS.override.md", "instructions");
        let (arena, host) = ("orchard".parse().unwrap(), Host { home: home.clone() });
        let mut declared = ForHosts::default();
        declared.profile.set_host_text("Be brief.\n");

        let mut found = Drifts::default();
        for row in [setting, other.clone()] {
            found.add(&arena, Kind::Codex, &host, true, &declared, row);
        }

        assert_eq!(found.undeclared, [(arena, other.file, other.key)]);
        assert!(found.as_declared(), "what is declared is there");
    }
}
