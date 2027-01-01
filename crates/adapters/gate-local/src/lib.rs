//! The Gate facade as a local check.
//!
//! A run is the Project's check command, run once for a head on a base in
//! a clean working tree of what a landing would put on the main line: the
//! head itself when it has the base in it, else the merge of the two. A
//! head that does not merge is red without a check.
//!
//! The command, its time limit and the size of the evidence are the
//! daemon's configuration of the Project. Nothing is read from the
//! repository: an agent cannot change in a branch what its branch is
//! checked with.
//!
//! Every run has a directory named by what it is for: head, base and bead,
//! and by the configuration it was made with, so a verdict counts for that
//! one alone. A small script (`run.sh`) runs the check there, stops it when
//! its time is up, and writes the verdict with a bounded excerpt of the output.
//! The script is no child of the daemon: a run goes on while the daemon is
//! restarted, and the adapter keeps nothing in memory. All it knows is in
//! those directories.
//!
//! A check that ends with 126 or 127 could not run, and gives no verdict. It
//! is tried again every `RETRY`, for what it missed may be installed since.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maykr_bounded::{end_group, signal};
use maykr_core::{Gate, GateError, GateRun, GateStarted, GateStatus, end_of};
use maykr_forge_git::{Candidate, Identity, Repo};
use thiserror::Error;

/// The script that runs one check to its verdict.
const RUN_SCRIPT: &str = include_str!("run.sh");

/// The shell the script is run by.
const SHELL: &str = "/bin/sh";

/// How long after its time limit a run without a verdict still counts as
/// running. Past that, whatever ran it is gone.
const GRACE: Duration = Duration::from_secs(30);

/// How long after a check that could not run it is tried again.
const RETRY: Duration = Duration::from_secs(300);

/// How much of what such a check said last stands in the reason, in bytes.
const LAST_WORDS: usize = 200;

/// The file in the directory of a run that is tried again: why it could not
/// run the last time.
const NOT_RUN: &str = "not-run";

/// The variables a check finds its run in.
pub const BEAD_ENV: &str = "MAYKR_GATE_BEAD";
pub const HEAD_ENV: &str = "MAYKR_GATE_HEAD";
pub const BASE_ENV: &str = "MAYKR_GATE_BASE";

/// What a `LocalGate` is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The clone the heads are in.
    pub repo: Repo,
    /// The directory of the runs. It must be there: a gate whose directory
    /// is gone cannot be asked.
    pub runs: PathBuf,
    /// The check: a program and its arguments, run in the working tree.
    pub command: Vec<String>,
    /// How long the check may take. A check that takes longer is stopped
    /// and the run is red.
    pub time_limit: Duration,
    /// How much of the end of the output is kept as evidence, in bytes.
    pub evidence_bytes: u32,
    /// The whole environment of the check. Nothing of the daemon's own
    /// environment is added: no token reaches a check by accident.
    pub env: Vec<(OsString, OsString)>,
    /// Who the commit of a merge that is checked is by. The commit is on
    /// no branch and lands nowhere.
    pub identity: Identity,
}

/// Why a gate cannot be made as it is configured.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("the gate has no command to run")]
    NoCommand,

    #[error("the time limit of the gate is less than a second")]
    NoTime,

    #[error("the directory of the runs is {path:?}, which is not an absolute path")]
    NotAbsolute { path: PathBuf },
}

/// The local gate of one Project.
#[derive(Debug, Clone)]
pub struct LocalGate {
    config: Config,
}

/// What the directory of a run says.
enum Found {
    /// There is no such directory.
    Nothing,
    Verdict(GateStatus),
    Running,
    /// The check could not run, for this reason. It is over, and it is time
    /// to try again or not; or it is being tried again.
    NotRun {
        reason: String,
        due: bool,
    },
    /// It was started and whatever ran it is gone without a verdict.
    CutOff,
}

fn unavailable(reason: impl ToString) -> GateError {
    GateError::Unavailable {
        reason: reason.to_string(),
    }
}

/// A file as text, whatever a check wrote; none when it cannot be read.
fn lossy(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// How long ago a file was written. One nobody can say it of is new.
fn age(path: &Path) -> Duration {
    let written = fs::metadata(path).and_then(|file| file.modified());
    let age = written.ok().and_then(|written| written.elapsed().ok());
    age.unwrap_or_default()
}

fn now_seconds() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// A number for a configuration: another one when the command, the
/// environment or a limit is another (FNV-1a, the same in every build).
fn fingerprint(config: &Config) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |part: &[u8]| {
        // The length keeps "a", "bc" and "ab", "c" apart.
        for &byte in (part.len() as u64).to_be_bytes().iter().chain(part) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    add(&config.time_limit.as_secs().to_be_bytes());
    add(&config.evidence_bytes.to_be_bytes());
    add(&config.command.len().to_be_bytes());
    for word in &config.command {
        add(word.as_bytes());
    }
    for (name, value) in &config.env {
        add(name.as_encoded_bytes());
        add(value.as_encoded_bytes());
    }
    hash
}

/// Why a check could not run, in one line: its exit code, and the last line
/// it left in its evidence, where the shell says what it did not find.
fn not_run(code: &str, evidence: &str) -> String {
    // The first two lines are what happened and the mark before the output.
    let said = evidence.lines().skip(2).map(str::trim);
    let last = said
        .filter(|line| !line.is_empty())
        .last()
        .unwrap_or_default();
    let last: String = last.chars().filter(|sign| !sign.is_control()).collect();
    // What is missing stands at the end, behind the path of the script.
    let last = end_of(&last, LAST_WORDS);
    let why = format!("the check could not run, exit code {code}");
    if last.is_empty() {
        why
    } else {
        format!("{why}: {last}")
    }
}

/// The process group a run wrote down; none when it did not get that far.
fn group_of(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

impl LocalGate {
    pub fn new(config: Config) -> Result<Self, ConfigError> {
        if config.command.is_empty() || config.command[0].is_empty() {
            return Err(ConfigError::NoCommand);
        }
        if config.time_limit < Duration::from_secs(1) {
            return Err(ConfigError::NoTime);
        }
        if !config.runs.is_absolute() {
            let path = config.runs;
            return Err(ConfigError::NotAbsolute { path });
        }
        Ok(Self { config })
    }

    /// The directory of a run. Its name starts with the head, so no bead
    /// id can make it `.` or `..`.
    fn dir(&self, run: &GateRun) -> PathBuf {
        let made_with = fingerprint(&self.config);
        let name = format!("{}-{}-{made_with:016x}-{}", run.head, run.base, run.bead);
        self.config.runs.join(name)
    }

    /// Where the evidence of a run is, once it is over: the first line
    /// says what happened, the rest is the end of the check's output.
    pub fn evidence(&self, run: &GateRun) -> PathBuf {
        self.dir(run).join("evidence")
    }

    /// Whether the directory of the runs is there.
    fn reach(&self) -> Result<(), GateError> {
        if !self.config.runs.is_dir() {
            let runs = &self.config.runs;
            return Err(unavailable(format!(
                "the directory of the runs, {runs:?}, is not there"
            )));
        }
        Ok(())
    }

    fn found(&self, run: &GateRun) -> Found {
        let dir = self.dir(run);
        if !dir.is_dir() {
            return Found::Nothing;
        }
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
        let over = || match read("verdict").trim() {
            "green" => Some(Found::Verdict(GateStatus::Green)),
            "red" => Some(Found::Verdict(GateStatus::Red {
                evidence: self.evidence(run).display().to_string(),
            })),
            other => other.strip_prefix("not-run ").map(|code| Found::NotRun {
                reason: not_run(code, &lossy(&dir.join("evidence")).unwrap_or_default()),
                due: age(&dir.join("verdict")) >= RETRY,
            }),
        };
        if let Some(over) = over() {
            return over;
        }
        // No verdict yet. It runs while a process of its group is there
        // and its time, with some to spare, is not over.
        let started: u64 = read("started").trim().parse().unwrap_or(0);
        let limit = self.config.time_limit + GRACE;
        let overdue = now_seconds() > started.saturating_add(limit.as_secs());
        if !overdue && group_of(&read("group")).is_some_and(|group| signal(group, "0")) {
            return match fs::read_to_string(dir.join(NOT_RUN)) {
                Ok(reason) => Found::NotRun { reason, due: false },
                Err(_) => Found::Running,
            };
        }
        // The script ends right after it wrote the verdict: one that ended
        // between the two looks left its verdict behind.
        over().unwrap_or(Found::CutOff)
    }

    /// Stops a run that is under way, as a machine that goes down would:
    /// everything it started is killed and no verdict is written. The run
    /// counts as cut off and can be started again. When this returns, no
    /// process of the run is left.
    pub fn stop(&self, run: &GateRun) {
        let group = fs::read_to_string(self.dir(run).join("group")).unwrap_or_default();
        if let Some(group) = group_of(&group) {
            end_group(group);
        }
    }

    /// Removes the working trees of the runs that are over. Their verdicts
    /// and their evidence stay.
    pub fn tidy(&self) {
        let Ok(entries) = fs::read_dir(&self.config.runs) else {
            return;
        };
        let mut removed = false;
        for entry in entries.flatten() {
            let dir = entry.path();
            if dir.join("verdict").is_file() && dir.join("tree").exists() {
                removed |= fs::remove_dir_all(dir.join("tree")).is_ok();
            }
        }
        if removed {
            let _ = self.config.repo.prune();
        }
    }

    /// Writes the end of a run that needs no check.
    fn settle(&self, dir: &Path, verdict: &str, evidence: &str) -> std::io::Result<()> {
        fs::write(dir.join("evidence"), evidence)?;
        fs::write(dir.join("verdict.tmp"), format!("{verdict}\n"))?;
        fs::rename(dir.join("verdict.tmp"), dir.join("verdict"))
    }

    /// Makes the directory of a run anew and starts the check in it. `again`
    /// is why it could not run the last time.
    fn launch(&self, run: &GateRun, again: Option<&str>) -> Result<(), GateError> {
        let (repo, dir) = (&self.config.repo, self.dir(run));
        // Both commits must be here. The head comes from the remote: a
        // Session published it. One that is not there after a fetch is
        // missing for certain.
        let (head, base, bead) = (&run.head, &run.base, &run.bead);
        let here = |commit| repo.has(commit).map_err(unavailable);
        if !(here(head)? && here(base)?) {
            repo.fetch().map_err(unavailable)?;
            if !here(head)? {
                return Err(GateError::HeadMissing {
                    reason: format!(
                        "the gate fetched from the remote and did not find the head {head} of \
                         {bead} there"
                    ),
                });
            }
            if !here(base)? {
                return Err(unavailable(format!("the base {base} is not on the remote")));
            }
        }
        let candidate = repo.candidate(&run.head, &run.base);
        let candidate = candidate.map_err(unavailable)?;

        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(unavailable)?;
            repo.prune().map_err(unavailable)?;
        }
        fs::create_dir(&dir).map_err(unavailable)?;
        fs::write(dir.join("started"), now_seconds().to_string()).map_err(unavailable)?;
        if let Some(reason) = again {
            fs::write(dir.join(NOT_RUN), reason).map_err(unavailable)?;
        }

        let commit = match candidate {
            Candidate::Forward => run.head.clone(),
            Candidate::Merge { tree } => {
                let message = format!("Check {} on {}", run.head, run.base);
                let parents = (&run.base, &run.head);
                let merged =
                    repo.merge_commit(&tree, parents, &message, Some(&self.config.identity));
                merged.map_err(unavailable)?
            }
            Candidate::Conflict { paths } => {
                let evidence = if paths.is_empty() {
                    "The head does not go onto the base: the two have no history in common.\n"
                        .to_owned()
                } else {
                    format!(
                        "The head does not go onto the base: both changed the same lines.\n\
                         --- the files with a conflict ---\n{}\n",
                        paths.join("\n")
                    )
                };
                return self.settle(&dir, "red", &evidence).map_err(unavailable);
            }
        };
        repo.check_out(&commit, &dir.join("tree"))
            .map_err(unavailable)?;
        fs::write(dir.join("run.sh"), RUN_SCRIPT).map_err(unavailable)?;

        // A shell of its own group writes down the group, starts the script
        // behind itself and is gone at once: the script is nobody's child, and everything the
        // check starts is in that group, to be ended with it.
        let aside = format!(
            "echo \"$$\" > \"$1/group\" || exit 1; \
             {SHELL} \"$1/run.sh\" \"$$\" \"$@\" < /dev/null > /dev/null 2>&1 &"
        );
        let mut launcher = Command::new(SHELL);
        launcher.env_clear().envs(self.config.env.iter().cloned());
        launcher
            .env(BEAD_ENV, run.bead.as_str())
            .env(HEAD_ENV, run.head.as_str())
            .env(BASE_ENV, run.base.as_str());
        launcher.args(["-c", &aside, "sh"]).arg(&dir);
        launcher.arg(self.config.time_limit.as_secs().to_string());
        launcher.arg(self.config.evidence_bytes.to_string());
        launcher.args(&self.config.command);
        launcher.current_dir(dir.join("tree"));
        launcher
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        {
            use std::os::unix::process::CommandExt;
            launcher.process_group(0);
        }
        let launched = launcher.status().map_err(unavailable)?;
        if !launched.success() {
            return Err(unavailable("the check could not be started"));
        }
        Ok(())
    }
}

impl Gate for LocalGate {
    fn start(&mut self, run: &GateRun) -> Result<GateStarted, GateError> {
        self.reach()?;
        let again = match self.found(run) {
            Found::Verdict(_) | Found::Running | Found::NotRun { due: false, .. } => {
                return Ok(GateStarted::AlreadyExists);
            }
            Found::NotRun { reason, .. } => Some(reason),
            // A try that was cut off goes on with the reason it had.
            Found::CutOff => fs::read_to_string(self.dir(run).join(NOT_RUN)).ok(),
            Found::Nothing => None,
        };
        self.tidy();
        match self.launch(run, again.as_deref()) {
            Ok(()) => Ok(GateStarted::New),
            Err(error) => {
                // Nothing was started: no directory says otherwise.
                let dir = self.dir(run);
                if dir.exists() && fs::remove_dir_all(&dir).is_ok() {
                    let _ = self.config.repo.prune();
                }
                Err(error)
            }
        }
    }

    fn status(&self, run: &GateRun) -> GateStatus {
        if let Err(error) = self.reach() {
            return GateStatus::Unknown {
                reason: error.to_string(),
            };
        }
        let (head, base, bead) = (&run.head, &run.base, &run.bead);
        match self.found(run) {
            Found::Verdict(verdict) => verdict,
            Found::Running => GateStatus::Running,
            Found::NotRun { reason, .. } => GateStatus::NotRun { reason },
            Found::Nothing => GateStatus::Unknown {
                reason: format!("the gate has no run for {head} on {base} of {bead}"),
            },
            Found::CutOff => GateStatus::Unknown {
                reason: format!(
                    "the run for {head} on {base} of {bead} was cut off before its verdict"
                ),
            },
        }
    }

    /// The first line, which says what happened, is kept where there is room
    /// for it: the end of the output does not say that the time ran out.
    fn read_evidence(&self, pointer: &str, most: usize) -> Option<String> {
        // A file called so in the directory of a run, and nothing else.
        let path = Path::new(pointer);
        let of_a_run = path.parent().and_then(Path::parent) == Some(&self.config.runs);
        let named = path.file_name().is_some_and(|name| name == "evidence");
        if !of_a_run || !named || pointer.contains("/../") {
            return None;
        }
        let text = lossy(path)?;
        if text.len() <= most {
            return Some(text);
        }
        let first = text.lines().next().unwrap_or_default();
        let head = format!("{first}\n[...]\n");
        Some(match most.checked_sub(head.len()) {
            Some(rest) => head + end_of(&text, rest),
            None => end_of(&text, most).to_owned(),
        })
    }
}

/// The environment a daemon hands a check: its own, without everything
/// that is maykr's or git's. No token of a session or of the Slayer and no
/// setting of a `git` the daemon runs under reaches the check.
pub fn inherited_env(
    vars: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let kept = |name: &OsString| {
        let name = name.as_encoded_bytes();
        !name.starts_with(b"MAYKR_") && !name.starts_with(b"GIT_")
    };
    vars.filter(|(name, _)| kept(name)).collect()
}
