//! How the adapter runs the `bd` command line: which binary, in which home,
//! with which environment, and how long it waits.
//!
//! Every call is a process of its own. The engine runs inside it, so there
//! is no server, no port and nothing that stays behind.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::StoreError;

/// The versions of `bd` this adapter was written and tested against. A tool
/// of any other version is refused when a store is opened.
pub const ACCEPTED_VERSIONS: &[&str] = &["1.4.2"];

/// How long a call may take before it is killed. A call takes about half a
/// second; calls of other processes on the same store queue behind one lock.
/// How long a client waits for the daemon is set against it.
pub const PATIENCE: Duration = vega_api::STORE_CALL;

/// The actor of the calls that write no bead: creating a store, its
/// settings, its backup.
pub(crate) const HOUSEKEEPING: &str = "vegad";

/// The `bd` binary and the home it may write to.
///
/// Both are named, never found: the adapter does not look on the `PATH`
/// and does not read `HOME`. `bd` keeps files of its own in its home
/// (`.dolt`), so it gets a directory that belongs to the daemon and to
/// nobody else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    program: PathBuf,
    home: PathBuf,
    patience: Duration,
    accepted: Vec<String>,
}

impl Tool {
    /// The binary at `program`, with `home` as its home directory. Both
    /// paths must be absolute. The home is created when it is missing.
    pub fn new(program: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let (program, home) = (program.into(), home.into());
        absolute("the tool", &program)?;
        absolute("the tool's home", &home)?;
        Ok(Self {
            program,
            home,
            patience: PATIENCE,
            accepted: ACCEPTED_VERSIONS.iter().map(|v| (*v).to_owned()).collect(),
        })
    }

    /// The same tool, for an adapter that accepts these versions and no
    /// others. The versions the adapter was tested against are
    /// `ACCEPTED_VERSIONS`; this is for the tests, which let a stand-in
    /// play the version after them.
    #[must_use]
    pub fn accepting(mut self, versions: &[&str]) -> Self {
        self.accepted = versions.iter().map(|v| (*v).to_owned()).collect();
        self
    }

    /// The same tool, with another limit for one call.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Where the tool puts its temporary files: inside its home.
    fn tmp(&self) -> PathBuf {
        self.home.join("tmp")
    }

    /// The version the binary reports, such as `1.4.2`.
    pub fn version(&self) -> Result<String, StoreError> {
        let said = self.run(None, HOUSEKEEPING, &["version"], None)?;
        // "bd version 1.4.2 (581c4b783: 581c4b783230)"
        let mut words = said.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("bd"), Some("version"), Some(version)) => Ok(version.to_owned()),
            _ => Err(StoreError::Tool {
                reason: format!(
                    "{} does not say its version: {}",
                    self.program.display(),
                    first_line(&said)
                ),
            }),
        }
    }

    /// Fails unless the binary is of a version this adapter accepts.
    pub fn check_version(&self) -> Result<(), StoreError> {
        let found = self.version()?;
        if self.accepted.contains(&found) {
            return Ok(());
        }
        Err(StoreError::Version {
            program: self.program.clone(),
            found,
            accepted: self.accepted.join(", "),
        })
    }

    /// The command of one call, before it is run: the binary, its
    /// arguments, and an environment built from nothing.
    ///
    /// Nothing is inherited, so no `BEADS_*`, `BD_*` or `HOME` of the
    /// daemon's own environment reaches the tool, and there is no `PATH`:
    /// the tool can start no other program. Usage metrics are off in every
    /// call, also in one that only prints the version. The journal is on
    /// and never pruned, whatever the store's settings file says.
    pub(crate) fn command(&self, store: Option<&Path>, actor: &str, args: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .current_dir(&self.home)
            .env_clear()
            .env("HOME", &self.home)
            .env("TMPDIR", self.tmp())
            .env("BD_DISABLE_METRICS", "1")
            .env("BD_NON_INTERACTIVE", "1")
            .env("BD_EVENTS_JOURNAL", "1")
            .env("BD_EVENTS_JOURNAL_AUTO_PRUNE", "0")
            .env("BD_EVENTS_JOURNAL_RETAIN_DAYS", "0")
            .env("BD_EVENTS_JOURNAL_RETAIN_ROWS", "0")
            .env("BEADS_ACTOR", actor);
        if let Some(store) = store {
            command.env("BEADS_DIR", store);
        }
        command
    }

    /// Runs one call and gives what it wrote to standard output.
    ///
    /// A call that does not come back within the patience is killed and has
    /// failed: nobody knows then how far it got.
    pub(crate) fn run(
        &self,
        store: Option<&Path>,
        actor: &str,
        args: &[&str],
        stdin: Option<&str>,
    ) -> Result<String, StoreError> {
        let program = self.program.display();
        let failed = |reason: String| StoreError::Tool { reason };
        std::fs::create_dir_all(self.tmp()).map_err(|error| {
            failed(format!(
                "the tool's home {} cannot be made: {error}",
                self.home.display()
            ))
        })?;

        let mut command = self.command(store, actor, args);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| failed(format!("{program} cannot be run: {error}")))?;

        // A text may be larger than a pipe takes at once, and the tool need
        // not read it: write it from a thread of its own.
        let input = child.stdin.take().map(|mut pipe| {
            let text = stdin.unwrap_or_default().to_owned();
            thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            })
        });
        let stdout = child.stdout.take().map(read_all);
        let stderr = child.stderr.take().map(read_all);

        let what = args.first().copied().unwrap_or_default();
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < self.patience => {
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failed(format!(
                        "{program} {what} gave no answer within {:?}",
                        self.patience
                    )));
                }
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failed(format!(
                        "{program} {what} could not be waited for: {error}"
                    )));
                }
            }
        };

        if let Some(input) = input {
            let _ = input.join();
        }
        let collect = |reader: Option<thread::JoinHandle<String>>| {
            reader
                .and_then(|reader| reader.join().ok())
                .unwrap_or_default()
        };
        let (stdout, stderr) = (collect(stdout), collect(stderr));
        if status.success() {
            return Ok(stdout);
        }
        // With `--json` the tool says why on either stream.
        let said = if stderr.trim().is_empty() {
            json_error(&stdout).unwrap_or_else(|| first_line(&stdout))
        } else {
            first_line(&stderr)
        };
        match status.code() {
            Some(code) => Err(failed(format!(
                "{program} {what} exited with {code}: {said}"
            ))),
            None => Err(failed(format!(
                "{program} {what} was ended by a signal: {said}"
            ))),
        }
    }

    /// The names of the variables a call is given. For the tests.
    #[cfg(test)]
    fn variables(&self, store: Option<&Path>) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        let command = self.command(store, "somebody", &["version"]);
        let set = |(name, value): (&std::ffi::OsStr, Option<&std::ffi::OsStr>)| {
            (name.to_owned(), value.unwrap_or_default().to_owned())
        };
        command.get_envs().map(set).collect()
    }
}

pub(crate) fn absolute(what: &'static str, path: &Path) -> Result<(), StoreError> {
    if path.is_absolute() {
        return Ok(());
    }
    Err(StoreError::NotAbsolute {
        what,
        path: path.to_owned(),
    })
}

fn read_all(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// The `error` of a JSON answer, if the text is one.
fn json_error(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    Some(value.get("error")?.as_str()?.to_owned())
}

/// The first line that says something, without the tool's "Error: ".
pub(crate) fn first_line(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("it said nothing").trim();
    line.strip_prefix("Error: ").unwrap_or(line).to_owned()
}

/// The variables of an environment by name, sorted. For the tests.
#[cfg(test)]
fn names(variables: &[(std::ffi::OsString, std::ffi::OsString)]) -> Vec<String> {
    let mut names: Vec<String> = variables
        .iter()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool() -> Tool {
        Tool::new("/opt/vega2/tools/bd", "/var/lib/vega2/bd-home").unwrap()
    }

    #[test]
    fn a_tool_or_a_home_that_is_not_an_absolute_path_is_refused() {
        for (program, home, what) in [
            ("bd", "/var/lib/vega2/bd-home", "the tool"),
            ("", "/var/lib/vega2/bd-home", "the tool"),
            ("./bd", "/var/lib/vega2/bd-home", "the tool"),
            ("/opt/vega2/tools/bd", "bd-home", "the tool's home"),
            ("/opt/vega2/tools/bd", "", "the tool's home"),
        ] {
            let refused = Tool::new(program, home);
            assert!(
                matches!(&refused, Err(StoreError::NotAbsolute { what: found, .. }) if *found == what),
                "{program:?} {home:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_call_is_given_an_environment_built_from_nothing() {
        let store = Path::new("/var/lib/vega2/projects/vega/beads");
        let variables = tool().variables(Some(store));

        assert_eq!(
            names(&variables),
            [
                "BD_DISABLE_METRICS",
                "BD_EVENTS_JOURNAL",
                "BD_EVENTS_JOURNAL_AUTO_PRUNE",
                "BD_EVENTS_JOURNAL_RETAIN_DAYS",
                "BD_EVENTS_JOURNAL_RETAIN_ROWS",
                "BD_NON_INTERACTIVE",
                "BEADS_ACTOR",
                "BEADS_DIR",
                "HOME",
                "TMPDIR",
            ]
        );
        let value = |name: &str| {
            let found = variables.iter().find(|(held, _)| held == name);
            found.map(|(_, value)| value.to_string_lossy().into_owned())
        };
        assert_eq!(value("HOME").as_deref(), Some("/var/lib/vega2/bd-home"));
        assert_eq!(
            value("TMPDIR").as_deref(),
            Some("/var/lib/vega2/bd-home/tmp")
        );
        assert_eq!(
            value("BEADS_DIR").as_deref(),
            Some("/var/lib/vega2/projects/vega/beads")
        );
        assert_eq!(value("BEADS_ACTOR").as_deref(), Some("somebody"));
        assert_eq!(value("BD_DISABLE_METRICS").as_deref(), Some("1"));
        assert_eq!(value("BD_EVENTS_JOURNAL").as_deref(), Some("1"));
        assert_eq!(value("BD_EVENTS_JOURNAL_AUTO_PRUNE").as_deref(), Some("0"));
    }

    /// `env` stands in for the tool and prints what it was given. The test
    /// process itself has a `PATH` and a `HOME` of its own.
    #[test]
    fn nothing_of_the_daemons_own_environment_reaches_a_call() {
        assert!(std::env::var_os("PATH").is_some());
        let home = std::env::temp_dir().join(format!("vega-bead-env-{}", std::process::id()));
        let tool = Tool::new("/usr/bin/env", &home).unwrap();

        let said = tool.run(None, "somebody", &[], None).unwrap();
        let _ = std::fs::remove_dir_all(&home);

        let mut given: Vec<&str> = said.lines().collect();
        given.sort_unstable();
        let home = home.display();
        assert_eq!(
            given,
            [
                "BD_DISABLE_METRICS=1".to_owned(),
                "BD_EVENTS_JOURNAL=1".to_owned(),
                "BD_EVENTS_JOURNAL_AUTO_PRUNE=0".to_owned(),
                "BD_EVENTS_JOURNAL_RETAIN_DAYS=0".to_owned(),
                "BD_EVENTS_JOURNAL_RETAIN_ROWS=0".to_owned(),
                "BD_NON_INTERACTIVE=1".to_owned(),
                "BEADS_ACTOR=somebody".to_owned(),
                format!("HOME={home}"),
                format!("TMPDIR={home}/tmp"),
            ]
        );
    }

    #[test]
    fn usage_metrics_are_off_in_a_call_without_a_store_too() {
        let variables = tool().variables(None);

        assert!(names(&variables).contains(&"BD_DISABLE_METRICS".to_owned()));
        assert!(!names(&variables).contains(&"BEADS_DIR".to_owned()));
    }

    #[test]
    fn the_first_line_that_says_something_is_the_reason() {
        assert_eq!(first_line("\n  Error: no store \nUsage:\n"), "no store");
        assert_eq!(first_line("plain\n"), "plain");
        assert_eq!(first_line(" \n"), "it said nothing");
        assert_eq!(
            json_error(r#"{"error":"label cannot be empty","schema_version":1}"#).as_deref(),
            Some("label cannot be empty")
        );
        assert_eq!(json_error("not an answer"), None);
    }
}
