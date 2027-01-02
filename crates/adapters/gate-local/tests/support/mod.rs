//! A local gate on a lab for the tests, and the bench of the Gate contract
//! on it. Everything is in a temporary directory; the check is a small
//! shell script of the test, and it sees nothing of the host.

#![allow(dead_code)]

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{CommitId, Gate, GateRun, GateStatus, Worktrees};
use maykr_forge_git::{
    Config as ForgeConfig, DEFAULT_NAMESPACE, Git, GitForge, Identity, UserLander,
};
use maykr_gate_local::{Config, LocalGate};
use maykr_git_lab::{Lab, MAIN};
use maykr_testkit::gate_contract::GateBench;

/// How long a test waits for a run to come to its end.
pub const PATIENCE: Duration = Duration::from_secs(60);

pub fn identity() -> Identity {
    Identity {
        name: "The Coordinator".to_owned(),
        email: "uac@example.invalid".to_owned(),
    }
}

/// A clone the adapter made on a lab, in step with its remote.
pub fn forge(lab: &Lab) -> GitForge {
    let mut forge = opened(lab);
    forge.sync().expect("the first sync");
    forge
}

/// The same before it ever asked its remote.
pub fn opened(lab: &Lab) -> GitForge {
    let config = ForgeConfig {
        git: Git::new(lab.program(), lab.home()),
        clone: lab.dir("clone"),
        worktrees: lab.dir("worktrees"),
        remote: lab.remote().to_str().expect("text").to_owned(),
        base: MAIN.to_owned(),
        namespace: DEFAULT_NAMESPACE.to_owned(),
    };
    GitForge::open(config).expect("the clone opens")
}

/// The landing of whoever coordinates, run in no repository.
pub fn lander(lab: &Lab) -> UserLander {
    let env = maykr_git_lab::clean_env(&lab.home()).into_iter();
    env.fold(
        UserLander::new(lab.program(), lab.home()),
        |lander, (name, value)| lander.env(name.to_str().expect("text"), value),
    )
}

/// The environment of a check in the tests: what a shell script needs,
/// the clean environment of the lab's `git`, and `OUT`, a directory the
/// check may write what it saw into.
pub fn check_env(lab: &Lab) -> Vec<(OsString, OsString)> {
    let mut env = maykr_git_lab::clean_env(&lab.home());
    env.push(("OUT".into(), out(lab).into()));
    env.push(("RELEASE".into(), lab.dir("release").into()));
    env
}

/// Where a check of the tests writes what it saw.
pub fn out(lab: &Lab) -> PathBuf {
    lab.dir("out")
}

/// What a check wrote into a file of `OUT`.
pub fn seen(lab: &Lab, file: &str) -> String {
    let text = fs::read_to_string(out(lab).join(file));
    text.unwrap_or_else(|error| panic!("the check wrote no {file}: {error}"))
        .trim()
        .to_owned()
}

/// The configuration of a gate on a lab that runs `script` with `sh`.
pub fn config(lab: &Lab, forge: &GitForge, script: &str) -> Config {
    for dir in ["runs", "out", "release"] {
        fs::create_dir_all(lab.dir(dir)).expect("a directory");
    }
    Config {
        repo: forge.repo().clone(),
        runs: lab.dir("runs"),
        command: vec!["sh".to_owned(), "-c".to_owned(), script.to_owned()],
        time_limit: Duration::from_secs(30),
        evidence_bytes: 4096,
        env: check_env(lab),
        identity: identity(),
    }
}

/// A gate on a lab that runs `script` with `sh`.
pub fn gate(lab: &Lab, forge: &GitForge, script: &str) -> LocalGate {
    LocalGate::new(config(lab, forge, script)).expect("a gate")
}

/// Waits until a run is over and gives its verdict.
pub fn verdict(gate: &LocalGate, run: &GateRun) -> GateStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        match gate.status(run) {
            GateStatus::Running if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            status => return status,
        }
    }
}

/// Starts a run and waits for its verdict.
pub fn judged(gate: &mut LocalGate, run: &GateRun) -> GateStatus {
    gate.start(run).expect("the run starts");
    verdict(gate, run)
}

pub fn run(bead: &str, head: &CommitId, base: &CommitId) -> GateRun {
    GateRun {
        bead: bead.parse().expect("a bead id"),
        head: head.clone(),
        base: base.clone(),
    }
}

/// The evidence of a run that is over.
pub fn evidence(gate: &LocalGate, run: &GateRun) -> String {
    let path = gate.evidence(run);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"))
}

/// The check of the bench: it waits until the test lets its run go, then
/// passes unless the tree holds a file called `fail`.
pub const WAITING_CHECK: &str = r#"
while [ ! -e "$RELEASE/$MAYKR_GATE_HEAD.$MAYKR_GATE_BASE" ]; do sleep 0.05; done
echo "checked $MAYKR_GATE_BEAD"
[ ! -e broken ] || no-such-program-anywhere
[ ! -e broken ] || exit 127
[ ! -e fail ]
"#;

/// The Gate contract on a lab: a head that passes, one that fails, and a
/// base none of them was made on.
pub struct GateLab {
    pub lab: Lab,
    pub forge: GitForge,
    pub gate: LocalGate,
    base: CommitId,
    other_base: CommitId,
    passing: CommitId,
    failing: CommitId,
    broken: CommitId,
}

impl GateLab {
    pub fn new() -> Self {
        let lab = Lab::new("gate");
        let base = lab.tip();
        let passing = lab.branch("maykr/sentinel/maykr-12", &base, "ok.txt", "ok\n");
        let failing = lab.branch("maykr/sentinel/maykr-13", &base, "fail", "broken\n");
        let broken = lab.branch("maykr/sentinel/maykr-15", &base, "broken", "\n");
        let other_base = lab.advance();
        let forge = forge(&lab);
        let gate = gate(&lab, &forge, WAITING_CHECK);
        Self {
            lab,
            forge,
            gate,
            base,
            other_base,
            passing,
            failing,
            broken,
        }
    }

    /// Lets a run go without waiting for it.
    pub fn let_go(&self, run: &GateRun) {
        let name = format!("{}.{}", run.head, run.base);
        fs::write(self.lab.dir("release").join(name), "").expect("the release");
    }
}

impl GateBench for GateLab {
    fn gate(&mut self) -> &mut dyn Gate {
        &mut self.gate
    }

    fn passing(&self) -> GateRun {
        run("maykr-12", &self.passing, &self.base)
    }

    fn failing(&self) -> GateRun {
        run("maykr-13", &self.failing, &self.base)
    }

    fn other_base(&self) -> CommitId {
        self.other_base.clone()
    }

    fn missing(&self) -> GateRun {
        let nowhere = "1234567890123456789012345678901234567890";
        run(
            "maykr-99",
            &nowhere.parse().expect("a commit id"),
            &self.base,
        )
    }

    fn unrunnable(&self) -> GateRun {
        run("maykr-15", &self.broken, &self.base)
    }

    fn last_words(&self) -> &'static str {
        "checked maykr-13"
    }

    fn reconfigure(&mut self) {
        let mut other = config(&self.lab, &self.forge, WAITING_CHECK);
        other.env.push(("OTHER".into(), "1".into()));
        self.gate = LocalGate::new(other).expect("a gate");
    }

    fn finish(&mut self, run: &GateRun) {
        self.let_go(run);
        let status = verdict(&self.gate, run);
        assert_ne!(status, GateStatus::Running, "the run does not end");
    }

    fn cut_off(&mut self) {
        let gone = self.lab.dir("runs.gone");
        fs::rename(self.lab.dir("runs"), gone).expect("the runs are moved away");
    }
}

impl Drop for GateLab {
    fn drop(&mut self) {
        // No check of a test that failed waits on for its time limit.
        stop_all(&self.gate, &self.lab.dir("runs"));
    }
}

/// Ends every run under a directory that is still under way: a group is
/// signalled until nothing of it is left, since one signal misses a process
/// that is just being started.
pub fn stop_all(gate: &LocalGate, runs: &Path) {
    let _ = gate;
    let Ok(entries) = fs::read_dir(runs) else {
        return;
    };
    for entry in entries.flatten() {
        let group = fs::read_to_string(entry.path().join("group")).unwrap_or_default();
        if entry.path().join("verdict").exists() || group.trim().is_empty() {
            continue;
        }
        let _ = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "i=0; while kill -s KILL -- \"-$1\" 2>/dev/null && [ $i -lt 100 ]; \
                 do sleep 0.05; i=$((i + 1)); done",
                "sh",
                group.trim(),
            ])
            .status();
    }
}
