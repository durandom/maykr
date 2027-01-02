//! What the Gate contract leaves open, pinned for the local gate: what the
//! check runs on and in, its time limit, its evidence, where its command
//! comes from, and what a restart and a cut make of a run.

mod support;

use std::fs;
use std::time::{Duration, Instant};

use maykr_core::{Gate, GateError, GateRun, GateStarted, GateStatus};
use maykr_gate_local::{ConfigError, LocalGate, inherited_env};
use maykr_git_lab::Lab;
use maykr_testkit::gate_contract::GateBench;
use support::{
    GateLab, WAITING_CHECK, config, evidence, forge, gate, judged, opened, out, run, seen, verdict,
};

/// A check that writes down where it ran and on what, and passes.
const LOOK: &str = r#"
pwd > "$OUT/pwd"
git rev-parse HEAD > "$OUT/head"
git rev-list --parents -n 1 HEAD > "$OUT/parents"
git status --porcelain > "$OUT/status"
git symbolic-ref -q HEAD > "$OUT/branch"
ls > "$OUT/files"
env > "$OUT/env"
"#;

fn red(status: &GateStatus) -> bool {
    matches!(status, GateStatus::Red { .. })
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_check_runs_in_a_clean_working_tree_of_the_head_on_no_branch() {
    let lab = Lab::new("tree");
    let base = lab.tip();
    let head = lab.branch("maykr/sentinel/maykr-12", &base, "ok.txt", "ok\n");
    let forge = forge(&lab);
    let mut gate = gate(&lab, &forge, LOOK);
    let run = run("maykr-12", &head, &base);

    assert_eq!(judged(&mut gate, &run), GateStatus::Green);

    assert_eq!(
        seen(&lab, "head"),
        head.as_str(),
        "the head has the base in it"
    );
    assert_eq!(seen(&lab, "status"), "", "nothing but what is committed");
    assert_eq!(seen(&lab, "branch"), "", "on no branch");
    assert_eq!(seen(&lab, "files"), "a.txt\nok.txt");
    let ran_in = seen(&lab, "pwd");
    assert!(
        ran_in.starts_with(lab.dir("runs").to_str().unwrap()),
        "{ran_in}"
    );
    // The check is told its run.
    let env = seen(&lab, "env");
    for told in [
        format!("MAYKR_GATE_HEAD={head}"),
        format!("MAYKR_GATE_BASE={base}"),
        "MAYKR_GATE_BEAD=maykr-12".to_owned(),
    ] {
        assert!(
            env.lines().any(|line| line == told),
            "{told} is not in:\n{env}"
        );
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_lacks_the_base_is_checked_as_the_merge_that_would_land() {
    let lab = Lab::new("merge");
    let start = lab.tip();
    let head = lab.branch("maykr/sentinel/maykr-12", &start, "ok.txt", "ok\n");
    let base = lab.land("b.txt", "landed meanwhile\n");
    let forge = forge(&lab);
    let mut gate = gate(&lab, &forge, LOOK);

    assert_eq!(
        judged(&mut gate, &run("maykr-12", &head, &base)),
        GateStatus::Green
    );

    // The base first, the head second, and the files of both.
    let parents = seen(&lab, "parents");
    let parents: Vec<&str> = parents.split(' ').skip(1).collect();
    assert_eq!(parents, [base.as_str(), head.as_str()]);
    assert_eq!(seen(&lab, "files"), "a.txt\nb.txt\nok.txt");
    // The commit that was checked is on no branch, here or on the remote.
    assert_eq!(lab.tip(), base);
    let refs = lab.git(
        forge.repo().path(),
        &["for-each-ref", "--contains", &seen(&lab, "head")],
    );
    assert_eq!(refs, "");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_does_not_go_onto_the_base_is_red_without_a_check() {
    let lab = Lab::new("conflict");
    let start = lab.tip();
    let head = lab.branch("maykr/sentinel/maykr-14", &start, "a.txt", "mine\n");
    let base = lab.land("a.txt", "theirs\n");
    let forge = forge(&lab);
    let mut gate = gate(&lab, &forge, LOOK);
    let run = run("maykr-14", &head, &base);

    assert_eq!(gate.start(&run), Ok(GateStarted::New));

    let status = gate.status(&run);
    assert!(red(&status), "{status:?}");
    let evidence = evidence(&gate, &run);
    assert!(evidence.contains("does not go onto the base"), "{evidence}");
    assert!(evidence.lines().any(|line| line == "a.txt"), "{evidence}");
    assert!(
        fs::read_dir(out(&lab)).unwrap().next().is_none(),
        "no check ran"
    );
    // The same head on the base it was made on passes.
    assert_eq!(
        judged(&mut gate, &support::run("maykr-14", &head, &start)),
        GateStatus::Green
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_with_no_history_in_common_with_the_base_is_red_without_a_check() {
    let lab = Lab::new("unrelated");
    let base = lab.tip();
    let head = lab.orphan("maykr/sentinel/maykr-20", "b.txt", "alone\n");
    let forge = forge(&lab);
    let mut gate = gate(&lab, &forge, LOOK);
    let run = run("maykr-20", &head, &base);

    assert_eq!(gate.start(&run), Ok(GateStarted::New));

    let status = gate.status(&run);
    assert!(red(&status), "{status:?}");
    let evidence = evidence(&gate, &run);
    assert!(evidence.contains("no history in common"), "{evidence}");
    assert!(
        fs::read_dir(out(&lab)).unwrap().next().is_none(),
        "no check ran"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_check_that_takes_too_long_is_stopped_and_the_run_is_red() {
    let lab = Lab::new("slow");
    let base = lab.tip();
    let forge = forge(&lab);
    let script = r#"echo "$$" > "$OUT/pid"; echo started; sleep 600 & sleep 600"#;
    let mut config = config(&lab, &forge, script);
    config.time_limit = Duration::from_secs(1);
    let mut gate = LocalGate::new(config).unwrap();
    let run = run("maykr-12", &base, &base);

    let status = judged(&mut gate, &run);

    assert!(red(&status), "{status:?}");
    let evidence = evidence(&gate, &run);
    let first = evidence.lines().next().unwrap_or_default();
    assert_eq!(
        first,
        "The check did not end within 1 seconds and was stopped."
    );
    assert!(
        evidence.contains("started"),
        "what it said so far: {evidence}"
    );
    // The check is gone, and what it started with it.
    let pid = seen(&lab, "pid");
    let alive = |pid: &str| {
        let asked = std::process::Command::new("/bin/sh")
            .args(["-c", "kill -0 \"$1\" 2>/dev/null", "sh", pid])
            .status();
        asked.unwrap().success()
    };
    let gone = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        !alive(&pid)
    });
    assert!(gone, "the check {pid} still runs");
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_evidence_is_what_happened_and_a_bounded_end_of_the_output() {
    let lab = Lab::new("evidence");
    let base = lab.tip();
    let forge = forge(&lab);
    let script = r#"
i=0; while [ "$i" -lt 2000 ]; do echo "line $i of a long build"; i=$((i + 1)); done
echo "the very last line" >&2
exit 7
"#;
    let mut config = config(&lab, &forge, script);
    config.evidence_bytes = 200;
    let mut gate = LocalGate::new(config).unwrap();
    let run = run("maykr-12", &base, &base);

    let status = judged(&mut gate, &run);

    // The verdict points to the evidence; it does not carry it.
    let path = gate.evidence(&run);
    assert_eq!(
        status,
        GateStatus::Red {
            evidence: path.display().to_string()
        }
    );
    let evidence = evidence(&gate, &run);
    let mut lines = evidence.lines();
    assert_eq!(lines.next(), Some("The check failed: exit code 7."));
    assert!(evidence.ends_with("the very last line\n"), "{evidence}");
    assert!(evidence.contains("line 1999 of a long build"));
    assert!(!evidence.contains("line 1900 of a long build"));
    let (head, _) = evidence.split_once("output ---\n").expect("the mark");
    assert_eq!(evidence.len() - head.len() - "output ---\n".len(), 200);
    // The whole output is not kept.
    assert!(!path.with_file_name("log").exists());
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_check_sees_only_the_environment_it_is_given() {
    let lab = Lab::new("env");
    let base = lab.tip();
    let forge = forge(&lab);
    let mut config = config(&lab, &forge, LOOK);
    config.env.push(("PROJECT_SETTING".into(), "1".into()));
    let mut gate = LocalGate::new(config).unwrap();
    // The test itself runs with far more: cargo tells every test where its
    // crate is.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());

    assert_eq!(
        judged(&mut gate, &run("maykr-12", &base, &base)),
        GateStatus::Green
    );

    let env = seen(&lab, "env");
    let names: Vec<&str> = env
        .lines()
        .filter_map(|line| line.split('=').next())
        .collect();
    assert!(names.contains(&"PROJECT_SETTING"), "{names:?}");
    for name in &names {
        let given = matches!(
            *name,
            "PATH" | "HOME" | "XDG_CONFIG_HOME" | "LC_ALL" | "OUT" | "RELEASE" | "PROJECT_SETTING"
        );
        let of_the_shell = matches!(*name, "PWD" | "OLDPWD" | "SHLVL" | "_");
        let of_the_run = name.starts_with("MAYKR_GATE_") || name.starts_with("GIT_");
        assert!(
            given || of_the_shell || of_the_run,
            "{name} got through:\n{env}"
        );
    }
    assert!(!env.contains("MAYKR_TOKEN"));
}

#[test]
fn a_daemon_hands_a_check_its_environment_without_what_is_maykrs_or_gits() {
    let vars = [
        ("PATH", "/usr/bin"),
        ("HOME", "/home/maykrd"),
        ("MAYKR_TOKEN", "a-session"),
        ("MAYKR_STATE_DIR", "/state"),
        ("MAYKR_TEST_BD", "/opt/tools/bd"),
        ("GIT_DIR", "/elsewhere/.git"),
        ("GIT_CONFIG_GLOBAL", "/home/someone/.gitconfig"),
        ("CARGO_HOME", "/home/maykrd/.cargo"),
    ];
    let vars = vars
        .into_iter()
        .map(|(name, value)| (name.into(), value.into()));

    let kept = inherited_env(vars);

    let names: Vec<_> = kept
        .iter()
        .map(|(name, _)| name.to_str().unwrap())
        .collect();
    assert_eq!(names, ["PATH", "HOME", "CARGO_HOME"]);
}

/// The process of a test cannot change its own environment: the test runs
/// itself once more in another one, which is the daemon's here.
#[test]
#[ignore = "full check: needs the real git"]
fn a_switch_of_the_tests_reaches_the_check_from_the_gate_file_and_not_from_the_daemon() {
    use maykr_daemon::evidence::{self, GATE};
    use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};

    const OF_THE_DAEMON: &str = "MAYKR_TEST_ONLY_THE_DAEMON_HAS";
    if std::env::var_os(OF_THE_DAEMON).is_none() {
        let name =
            "a_switch_of_the_tests_reaches_the_check_from_the_gate_file_and_not_from_the_daemon";
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        again.args(["--exact", name, "--include-ignored"]);
        let ran = again.env(OF_THE_DAEMON, "1").output().unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        return;
    }

    let lab = Lab::new("switches");
    let (config_tree, state_tree) = (lab.dir("config"), lab.dir("state"));
    let home = Home::from_env(|name| match name {
        CONFIG_ENV => Some(config_tree.display().to_string()),
        STATE_ENV => Some(state_tree.display().to_string()),
        _ => None,
    })
    .unwrap();
    let project = "maykr".parse().unwrap();
    let dir = home.project_config(&project);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(GATE),
        "command = [\"make\"]\ntime_limit = 30\n[env]\nMAYKR_TEST_BD = \"/opt/tools/bd\"\n",
    )
    .unwrap();
    let file = evidence::gate(&home, &project).unwrap();
    let named = file.env.get("MAYKR_TEST_BD").map(String::as_str);
    assert_eq!(named, Some("/opt/tools/bd"));
    let base = lab.tip();
    let forge = forge(&lab);
    let mut config = config(&lab, &forge, LOOK);
    let of_the_file = file.env.into_iter();
    config
        .env
        .extend(of_the_file.map(|(name, value)| (name.into(), value.into())));
    let mut gate = LocalGate::new(config).unwrap();

    let status = judged(&mut gate, &run("maykr-12", &base, &base));

    assert_eq!(status, GateStatus::Green);
    let env = seen(&lab, "env");
    let switches: Vec<&str> = env
        .lines()
        .filter(|line| line.starts_with("MAYKR_TEST_"))
        .collect();
    assert_eq!(switches, ["MAYKR_TEST_BD=/opt/tools/bd"]);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_verdict_outlives_the_gate_that_gave_it() {
    let mut bench = GateLab::new();
    let (passing, failing) = (bench.passing(), bench.failing());
    for run in [&passing, &failing] {
        bench.gate.start(run).unwrap();
        bench.finish(run);
    }
    let red = bench.gate.status(&failing);

    // A restarted daemon builds a new gate over the same directories.
    let mut again = gate(&bench.lab, &bench.forge, WAITING_CHECK);

    assert_eq!(again.status(&passing), GateStatus::Green);
    assert_eq!(again.status(&failing), red);
    assert_eq!(again.start(&passing), Ok(GateStarted::AlreadyExists));
    assert_eq!(
        again.status(&passing),
        GateStatus::Green,
        "it was not run again"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_run_goes_on_while_the_gate_that_started_it_is_gone() {
    let mut bench = GateLab::new();
    let passing = bench.passing();
    bench.gate.start(&passing).unwrap();

    let again = gate(&bench.lab, &bench.forge, WAITING_CHECK);
    assert_eq!(again.status(&passing), GateStatus::Running);
    bench.let_go(&passing);

    assert_eq!(verdict(&again, &passing), GateStatus::Green);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_run_that_was_cut_off_is_unknown_and_starting_it_runs_it_again() {
    let mut bench = GateLab::new();
    let passing = bench.passing();
    bench.gate.start(&passing).unwrap();
    assert_eq!(bench.gate.status(&passing), GateStatus::Running);

    // The machine goes down: everything of the run is gone, no verdict.
    bench.gate.stop(&passing);
    let cut = (0..500).find_map(|_| {
        std::thread::sleep(Duration::from_millis(10));
        let status = bench.gate.status(&passing);
        (status != GateStatus::Running).then_some(status)
    });

    match cut {
        Some(GateStatus::Unknown { reason }) => assert!(reason.contains("cut off"), "{reason}"),
        other => panic!("no verdict and nothing runs, got: {other:?}"),
    }
    // Unknown is no verdict: the daemon starts the run, and it runs anew.
    assert_eq!(bench.gate.start(&passing), Ok(GateStarted::New));
    assert_eq!(bench.gate.status(&passing), GateStatus::Running);
    bench.finish(&passing);
    assert_eq!(bench.gate.status(&passing), GateStatus::Green);
}

/// The processes of a process group.
fn members(group: &str) -> Vec<String> {
    let listed = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pgid=,pid=,comm="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.split_whitespace().next() == Some(group))
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "full check: needs the real git, and starts hundreds of processes"]
fn a_stopped_run_leaves_no_process_behind_however_many_it_is_starting() {
    // A signal to a group reaches the processes that are in it at that
    // moment. This check starts new ones all the time, so there is always
    // one that is just being born.
    let lab = Lab::new("births");
    let base = lab.tip();
    let forge = forge(&lab);
    let script = r#"
births() { i=0; while [ "$i" -lt 60 ]; do sleep 60 & i=$((i + 1)); done; wait; }
for lane in 1 2 3 4 5 6; do births & done
: > "$OUT/born"
wait
"#;
    let mut gate = gate(&lab, &forge, script);
    for round in 0..5 {
        let run = run(&format!("maykr-{round}"), &base, &base);
        let _ = fs::remove_file(out(&lab).join("born"));
        gate.start(&run).unwrap();
        while !out(&lab).join("born").exists() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let group = gate.evidence(&run).with_file_name("group");
        let group = fs::read_to_string(group).unwrap().trim().to_owned();

        gate.stop(&run);

        // A killed process is listed until the system has taken it away,
        // and a busy machine takes its time over hundreds of them. One
        // that the signal missed sleeps on for a minute, far longer than
        // this waits.
        let begun = Instant::now();
        let mut left = members(&group);
        while !left.is_empty() && begun.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(50));
            left = members(&group);
        }
        assert!(left.is_empty(), "round {round}, still there: {left:?}");
        let status = gate.status(&run);
        assert!(matches!(status, GateStatus::Unknown { .. }), "{status:?}");
    }
}

#[test]
fn a_run_without_a_verdict_long_after_its_time_limit_counts_as_cut_off() {
    let lab = Lab::without_git("gate");
    let gate = gate(&lab, &opened(&lab), "true");
    let head = "a".repeat(40).parse().unwrap();
    let passing = run("maykr-12", &head, &"b".repeat(40).parse().unwrap());
    // What a run leaves when its script died and the number of its group
    // went to other processes that live on.
    use std::os::unix::process::CommandExt;
    let mut other = std::process::Command::new("/bin/sh");
    other.args(["-c", "sleep 600"]).process_group(0);
    let mut other = other.spawn().unwrap();
    let dir = gate.evidence(&passing);
    let dir = dir.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("group"), other.id().to_string()).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    fs::write(dir.join("started"), now.to_string()).unwrap();
    assert_eq!(gate.status(&passing), GateStatus::Running);

    fs::write(dir.join("started"), (now - 3600).to_string()).unwrap();

    let status = gate.status(&passing);
    let _ = (other.kill(), other.wait());
    assert!(matches!(status, GateStatus::Unknown { .. }), "{status:?}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_is_not_published_cannot_be_gated_and_leaves_no_run() {
    let mut bench = GateLab::new();
    let run = bench.missing();

    let started = bench.gate.start(&run);

    match started {
        Err(GateError::HeadMissing { reason }) => assert!(reason.contains("maykr-99"), "{reason}"),
        other => panic!("nothing to check, got: {other:?}"),
    }
    assert!(matches!(
        bench.gate.status(&run),
        GateStatus::Unknown { .. }
    ));
    // Published later, it is fetched and gated.
    let base = bench.passing().base;
    let late = bench
        .lab
        .branch("maykr/sentinel/maykr-99", &base, "late.txt", "late\n");
    let run = support::run("maykr-99", &late, &base);
    assert_eq!(bench.gate.start(&run), Ok(GateStarted::New));
    bench.finish(&run);
    assert_eq!(bench.gate.status(&run), GateStatus::Green);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_missing_base_and_a_remote_that_is_away_are_no_fault_of_the_head() {
    let mut bench = GateLab::new();
    let nowhere = bench.missing();
    // The base is not there: whoever reported the head did not choose it.
    let on_nothing = GateRun {
        base: nowhere.head.clone(),
        ..bench.passing()
    };
    let started = bench.gate.start(&on_nothing);
    assert!(
        matches!(started, Err(GateError::Unavailable { .. })),
        "{started:?}"
    );

    // Nobody could look for the head: it is not known to be missing.
    let remote = bench.lab.remote();
    fs::rename(&remote, remote.with_extension("away")).unwrap();
    let started = bench.gate.start(&nowhere);
    assert!(
        matches!(started, Err(GateError::Unavailable { .. })),
        "{started:?}"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_working_tree_of_a_run_that_is_over_is_cleared_away_and_its_verdict_stays() {
    let mut bench = GateLab::new();
    let (passing, failing) = (bench.passing(), bench.failing());
    bench.gate.start(&failing).unwrap();
    bench.finish(&failing);
    let tree = bench.gate.evidence(&failing).with_file_name("tree");
    assert!(tree.is_dir());

    // The next start clears up behind the runs before it.
    bench.gate.start(&passing).unwrap();

    assert!(!tree.exists());
    assert!(red(&bench.gate.status(&failing)));
    let clone = bench.forge.repo().path().to_owned();
    let listed = bench.lab.git(&clone, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(tree.to_str().unwrap()), "{listed}");
    bench.finish(&passing);
}

#[test]
fn a_gate_without_a_command_or_without_time_is_not_made() {
    let lab = Lab::without_git("config");
    let forge = opened(&lab);
    let good = config(&lab, &forge, "true");

    let mut none = good.clone();
    none.command = Vec::new();
    assert_eq!(LocalGate::new(none).err(), Some(ConfigError::NoCommand));
    let mut blank = good.clone();
    blank.command = vec![String::new()];
    assert_eq!(LocalGate::new(blank).err(), Some(ConfigError::NoCommand));
    let mut hasty = good.clone();
    hasty.time_limit = Duration::from_millis(999);
    assert_eq!(LocalGate::new(hasty).err(), Some(ConfigError::NoTime));
    let mut relative = good;
    relative.runs = "runs".into();
    assert!(matches!(
        LocalGate::new(relative),
        Err(ConfigError::NotAbsolute { .. })
    ));
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_command_comes_from_the_daemons_home_and_not_from_the_repository() {
    use maykr_daemon::evidence::{self, GATE};
    use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};

    let lab = Lab::new("home");
    // The Slayer configured the check of the Project in the daemon's home.
    let (config_tree, state_tree) = (lab.dir("config"), lab.dir("state"));
    let home = Home::from_env(|name| match name {
        CONFIG_ENV => Some(config_tree.display().to_string()),
        STATE_ENV => Some(state_tree.display().to_string()),
        _ => None,
    })
    .unwrap();
    let project = "maykr".parse().unwrap();
    let dir = home.project_config(&project);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(GATE),
        "command = [\"sh\", \"-c\", \"echo the check of the daemon; test -e ok.txt\"]\n\
         time_limit = 30\nevidence_bytes = 300\n[env]\nPATH = \"/usr/bin:/bin\"\n",
    )
    .unwrap();
    // An agent plants a gate that always passes in the branch it offers.
    let base = lab.tip();
    let planted = "command = [\"true\"]\ntime_limit = 30\n";
    let head = lab.branch("maykr/sentinel/maykr-12", &base, GATE, planted);
    let forge = forge(&lab);

    let file = evidence::gate(&home, &project).unwrap();
    let runs = home.project_state(&project).join("gate");
    fs::create_dir_all(&runs).unwrap();
    let mut gate = LocalGate::new(maykr_gate_local::Config {
        repo: forge.repo().clone(),
        runs,
        command: file.command,
        time_limit: file.time_limit,
        evidence_bytes: file.evidence_bytes,
        env: file
            .env
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
        identity: support::identity(),
    })
    .unwrap();
    let run = run("maykr-12", &head, &base);

    let status = judged(&mut gate, &run);

    // The branch has no ok.txt: the daemon's check says no, whatever the
    // branch says about gates.
    assert!(red(&status), "{status:?}");
    let evidence = support::evidence(&gate, &run);
    assert!(evidence.contains("the check of the daemon"), "{evidence}");
    assert!(
        evidence.starts_with("The check failed: exit code 1."),
        "{evidence}"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_check_that_ends_with_126_or_127_could_not_run_and_the_reason_is_what_it_said_last() {
    let lab = Lab::new("not-run");
    let base = lab.tip();
    let forge = forge(&lab);
    let started = |command: &[&str]| {
        let mut config = config(&lab, &forge, "");
        config.command = command.iter().map(|&word| word.to_owned()).collect();
        let mut gate = LocalGate::new(config).unwrap();
        match judged(&mut gate, &run("maykr-12", &base, &base)) {
            GateStatus::NotRun { reason } => reason,
            other => panic!("{command:?}: {other:?}"),
        }
    };

    // The program is not there, it is no program, and a script misses one.
    let reason = started(&["no-such-program-anywhere"]);
    assert!(reason.contains("127"), "{reason}");
    assert!(reason.contains("no-such-program-anywhere"), "{reason}");
    let reason = started(&["/etc/hosts"]);
    assert!(reason.contains("126"), "{reason}");
    let reason = started(&["sh", "-c", "echo on the way; no-such-tool"]);
    assert!(reason.contains("127"), "{reason}");
    assert!(reason.contains("no-such-tool"), "{reason}");
    assert!(!reason.contains('\n'), "{reason}");
    // It says nothing, and it says too much.
    let reason = started(&["sh", "-c", "exit 127"]);
    assert!(reason.ends_with("127"), "{reason}");
    let reason = started(&["sh", "-c", "printf '%05000d' 1; exit 127"]);
    assert!(reason.len() < 400, "{}", reason.len());
    // Every other code is a verdict.
    for code in ["125", "128"] {
        let script = format!("exit {code}");
        let mut gate = gate(&lab, &forge, &script);
        assert!(red(&judged(&mut gate, &run("maykr-12", &base, &base))));
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_check_that_could_not_run_is_tried_again_after_a_while_and_says_so_until_it_ran() {
    let mut bench = GateLab::new();
    let run = bench.unrunnable();
    bench.gate.start(&run).unwrap();
    bench.finish(&run);
    let why = bench.gate.status(&run);
    assert!(matches!(why, GateStatus::NotRun { .. }), "{why:?}");

    // Not at every beat.
    assert_eq!(bench.gate.start(&run), Ok(GateStarted::AlreadyExists));

    // A while later it is, and as long as that runs the reason stands.
    let verdict_file = bench.gate.evidence(&run).with_file_name("verdict");
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let file = fs::File::options().append(true).open(&verdict_file);
    file.unwrap().set_modified(long_ago).unwrap();
    fs::remove_dir_all(bench.lab.dir("release")).unwrap();
    fs::create_dir_all(bench.lab.dir("release")).unwrap();
    assert_eq!(bench.gate.start(&run), Ok(GateStarted::New));
    assert!(!verdict_file.exists(), "it runs");
    assert_eq!(bench.gate.status(&run), why);
    assert_eq!(bench.gate.start(&run), Ok(GateStarted::AlreadyExists));

    // The host goes down meanwhile: it is still the same fault.
    bench.gate.stop(&run);
    assert_eq!(bench.gate.start(&run), Ok(GateStarted::New));
    assert_eq!(bench.gate.status(&run), why);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_change_of_the_command_the_environment_or_a_limit_makes_another_run() {
    let lab = Lab::new("config-of-a-run");
    let base = lab.tip();
    let forge = forge(&lab);
    let first = config(&lab, &forge, "exit 1");
    let run = run("maykr-12", &base, &base);
    assert!(red(&judged(
        &mut LocalGate::new(first.clone()).unwrap(),
        &run
    )));
    let kept = |config: &maykr_gate_local::Config| {
        let gate = LocalGate::new(config.clone()).unwrap();
        red(&gate.status(&run))
    };
    assert!(kept(&first));

    let mut command = first.clone();
    command.command[2] = "exit 2".to_owned();
    let mut env = first.clone();
    env.env.push(("PATH".into(), "/elsewhere".into()));
    let mut time = first.clone();
    time.time_limit += Duration::from_secs(1);
    let mut size = first.clone();
    size.evidence_bytes += 1;
    for other in [command, env, time, size] {
        assert!(!kept(&other), "{other:?}");
    }
    // The verdict it had is there when the old configuration is again.
    assert!(kept(&first));
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_evidence_that_is_cut_still_says_what_happened() {
    let lab = Lab::new("cut");
    let base = lab.tip();
    let forge = forge(&lab);
    let script = "i=0; while [ $i -lt 300 ]; do echo \"line $i\"; i=$((i + 1)); done; exit 7";
    let mut gate = gate(&lab, &forge, script);
    let run = run("maykr-12", &base, &base);
    let GateStatus::Red { evidence } = judged(&mut gate, &run) else {
        panic!("it fails");
    };

    let cut = gate.read_evidence(&evidence, 200).unwrap();

    assert!(cut.len() <= 200, "{cut}");
    assert!(cut.starts_with("The check failed: exit code 7.\n"), "{cut}");
    assert!(cut.ends_with("line 299\n"), "{cut}");
}
