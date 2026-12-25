//! What `maykrd check` says about the instruction files of the hosts: which
//! of them is not the text that is declared for it, and for which none is
//! declared.
//!
//! It only looks, and shows no text: lines are counted, and those that a
//! source may not have are named by their numbers. A source is the person's
//! to write. Where there is none, the line has the command that makes one.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use maykr_core::harness_config::Host;
use maykr_daemon::arenas::Arenas;
use maykr_daemon::{ArenaFiles, FilesError, Home, Programs, profiles};
use maykr_harness_files::host::set_up;

use crate::check::{Report, Status, cell};
use crate::drift::{Kind, from, reach, read_all, shown};
use crate::ways::is_here;

/// How many lines a text has that the other has not, and the other way
/// round. A line that stands somewhere else is in both.
fn more_and_less(found: &str, wanted: &str) -> (usize, usize) {
    let mut lines: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for line in found.split_inclusive('\n') {
        lines.entry(line).or_default().0 += 1;
    }
    for line in wanted.split_inclusive('\n') {
        lines.entry(line).or_default().1 += 1;
    }
    let more = lines
        .values()
        .map(|(found, wanted)| found.saturating_sub(*wanted));
    let less = lines
        .values()
        .map(|(found, wanted)| wanted.saturating_sub(*found));
    (more.sum(), less.sum())
}

fn lines(count: usize) -> String {
    match count {
        1 => "1 line".to_owned(),
        count => format!("{count} lines"),
    }
}

/// A path as a word of the shell, as a person pastes it out of a line of the
/// check. That line changes a double quote and what nobody sees (`cell`), so
/// neither is in the word: a path that has one is written byte by byte, in
/// the quotes that bash and zsh know for it. Another shell refuses those,
/// and nothing is copied.
fn word(path: &Path) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/._-+@:".contains(&byte);
    let bytes = path.as_os_str().as_bytes();
    if bytes.iter().all(|byte| plain(*byte)) {
        return shown(path);
    }
    match path.to_str() {
        Some(text) if cell(text).trim_matches('"') == text => {
            format!("'{}'", text.replace('\'', "'\\''"))
        }
        _ => {
            let byte = |byte: &u8| match *byte {
                byte if plain(byte) => char::from(byte).to_string(),
                byte => format!("\\{byte:03o}"),
            };
            format!("$'{}'", bytes.iter().map(byte).collect::<String>())
        }
    }
}

/// The command that copies a file of a host over a source.
fn copy(file: &Path, source: &Path) -> String {
    let dir = source.parent().filter(|dir| !dir.is_dir());
    let make = dir.map_or_else(String::new, |dir| format!("mkdir -p {} && ", word(dir)));
    format!("{make}cp {} {}", word(file), word(source))
}

/// Which text every harness has once the commands of the lines so far were
/// run, and which line has the command for it. No two texts are copied to one
/// place, and a harness has one text for all hosts.
#[derive(Default)]
struct Proposed {
    /// The text for every harness without one of its own, and the line.
    common: Option<(String, String)>,
    /// The same of each harness.
    harnesses: Vec<(Kind, String, String)>,
}

impl Proposed {
    /// What makes `text`, which is that of `file`, the one of this harness.
    fn way(&mut self, home: &Home, name: &str, kind: Kind, file: &Path, text: String) -> String {
        let same_as = |line: &str| format!("it is the text of `{line}`: the command there does");
        if let Some((_, other, line)) = self.harnesses.iter().find(|(of, _, _)| *of == kind) {
            return if *other == text {
                same_as(line)
            } else {
                format!(
                    "it is another text than that of `{line}`, and there is one for all hosts: \
                     put them together by hand"
                )
            };
        }
        let (line, way) = match &self.common {
            Some((common, line)) if *common == text => (line.clone(), same_as(line)),
            Some(_) => {
                let own = profiles::own_text(home, kind.name());
                (name.to_owned(), copy(file, &own))
            }
            None => {
                self.common = Some((text.clone(), name.to_owned()));
                let common = profiles::common_text(home);
                (name.to_owned(), copy(file, &common))
            }
        };
        self.harnesses.push((kind, text, line));
        way
    }
}

/// One line for every instruction file: whether it is the text declared for
/// it, or what makes it one. And one for every file of the configuration
/// that is refused, since then nothing is written at all.
pub(crate) fn check(
    home: &Home,
    arenas: &Arenas,
    programs: Option<&Programs>,
    report: &mut Report,
) {
    let mut harnesses = Vec::new();
    for declared in read_all(home) {
        match declared {
            Ok(found) => harnesses.push(found),
            Err(error) => {
                let name = match &error {
                    FilesError::NoProject { path }
                    | FilesError::Unreadable { path, .. }
                    | FilesError::Invalid { path, .. } => short(home, path),
                };
                let fix = "correct the file: until then `maykrd apply` writes nothing at all";
                report.fix(Status::Wrong, name, error, fix);
            }
        }
    }
    let declared = harnesses.iter().any(|(_, found)| found.text.is_some());
    let mut proposed = Proposed::default();
    for arena in arenas.list() {
        // On another host only what is declared is looked at: its files are
        // nobody's source.
        if !is_here(arena) && !declared {
            continue;
        }
        // An Arena that is not reached, or names no home, is named already.
        let Ok((host, files)) = reach(arena, programs) else {
            continue;
        };
        for (kind, declared) in &harnesses {
            let name = format!("instructions {}@{}", kind.name(), arena.name);
            let look = Look {
                name: &name,
                kind: *kind,
                host: &host,
                files: files.as_ref(),
            };
            match (&declared.text, declared.profile.host_text()) {
                (Some(source), Some(text)) => look.declared(home, source, text, report),
                _ if files.is_none() => look.undeclared(home, &mut proposed, report),
                _ => {}
            }
        }
    }
}

/// A path of the configuration tree, as a person says it.
fn short(home: &Home, path: &Path) -> String {
    shown(path.strip_prefix(home.config()).unwrap_or(path))
}

/// The instruction file of one harness on one host.
struct Look<'a> {
    name: &'a str,
    kind: Kind,
    host: &'a Host,
    files: Option<&'a ArenaFiles>,
}

impl Look<'_> {
    /// A path below the home of the host's user, as a person says it.
    fn tilde(&self, path: &Path) -> String {
        match path.strip_prefix(&self.host.home) {
            Ok(below) => format!("~/{}", below.display()),
            Err(_) => shown(path),
        }
    }

    /// A file that has a text: whether it holds that and nothing else.
    fn declared(&self, home: &Home, source: &Path, text: &str, report: &mut Report) {
        let file = self.kind.instructions_file(self.host);
        let (there, from_file) = (self.tilde(&file), short(home, source));
        let (dir, files) = (self.kind.dir(self.host), from(self.files));
        if files.lacks(&dir) == Ok(true) {
            let message = format!(
                "{} is not there: the harness has not been set up, and {from_file} goes nowhere",
                self.tilde(&dir)
            );
            report.add(Status::Note, self.name, message);
            return;
        }
        let found = set_up(files, &dir).and_then(|()| files.text(&file));
        let (status, message) = match found {
            Ok(Some(found)) if found == text => {
                let message = format!("{there} is {from_file}");
                report.add(Status::Ok, self.name, message);
                return;
            }
            Ok(Some(found)) => {
                let how = match more_and_less(&found, text) {
                    (0, 0) => "the same lines in another order".to_owned(),
                    (more, less) => format!("{} more, {less} less", lines(more)),
                };
                (Status::Wrong, format!("{there} is not {from_file}: {how}"))
            }
            Ok(None) => (
                Status::Missing,
                format!("{there} is not there, and {from_file} is declared for it"),
            ),
            Err(error) => {
                let fix =
                    "put that right by hand: until then nothing of this harness is written there";
                report.fix(Status::Wrong, self.name, error, fix);
                return;
            }
        };
        let fix = match (self.files, status) {
            (Some(_), _) => {
                format!("copy {from_file} there by hand: on another host nothing is written yet")
            }
            (None, Status::Missing) => "maykrd apply".to_owned(),
            (None, _) => format!("maykrd apply; or, {}", self.keep(home, source, &file)),
        };
        report.fix(status, self.name, message, fix);
    }

    /// How a file that was changed on the host becomes the source.
    fn keep(&self, home: &Home, source: &Path, file: &Path) -> String {
        let over = copy(file, source);
        let own = profiles::own_text(home, self.kind.name());
        let alone = if own == source {
            String::new()
        } else {
            format!(", or for {} alone: {}", self.kind.name(), copy(file, &own))
        };
        format!("to keep the change, copy the file over the source: {over}{alone}")
    }

    /// A file nobody declared a text for. It is the person's: it is named,
    /// and left alone.
    fn undeclared(&self, home: &Home, proposed: &mut Proposed, report: &mut Report) {
        let file = self.kind.instructions_file(self.host);
        let there = self.tilde(&file);
        let found = match from(self.files).text(&file) {
            Ok(Some(found)) => found,
            Ok(None) => return,
            Err(error) => {
                let message = format!("no text is declared; {error}");
                report.add(Status::Note, self.name, message);
                return;
            }
        };
        let count = lines(found.lines().count());
        let mut message = format!("no text is declared; {there} ({count}) is left alone");
        if found.trim().is_empty() {
            report.add(Status::Note, self.name, message);
            return;
        }
        let ours: BTreeSet<usize> = (profiles::names_ours(&found).into_iter())
            .map(|(line, _)| line)
            .collect();
        if !ours.is_empty() {
            let ours: Vec<String> = ours.iter().map(usize::to_string).collect();
            message.push_str(&format!(
                ". A source names no product of ours, and this one does in line {}",
                ours.join(", ")
            ));
        }
        let fix = proposed.way(home, self.name, self.kind, &file, found);
        report.fix(Status::Note, self.name, message, fix);
    }
}
