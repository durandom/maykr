//! The adapter with a stand-in for `ssh`: a script that notes what it was
//! given on its command line and runs the command for the other host here,
//! in a home of the test. No connection is made. What it leaves unproven
//! is the wire: `tests/real.rs`, which runs only when asked.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maykr_core::{ArenaExec, ArenaName, Call, ExecError};
use maykr_exec_ssh::SshExec;
use maykr_testkit::arena_exec_contract::ArenaExecBench;

/// A throwaway directory with a stand-in in it.
struct Bench {
    dir: PathBuf,
    exec: SshExec,
}

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

/// What the stand-in does with the command line it noted: `$command` is
/// the text for the other host.
const RUN: &str = r#"exec env -i HOME="$dir/home" LEAK=1 /bin/sh -c "$command""#;

impl Bench {
    fn new() -> Self {
        Self::doing(RUN)
    }

    /// The stand-in itself is read by `bash`: two of the tests give the
    /// command a group of its own, as the ssh server does, and the `sh` of
    /// some hosts refuses that without a terminal. The command for the
    /// other host is still read by `/bin/sh`.
    fn doing(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("v2-ssh-{}-{nth}", std::process::id()));
        fs::create_dir_all(dir.join("home")).unwrap();
        let program = dir.join("ssh");
        let script = format!(
            "#!/bin/bash\ndir='{}'\nprintf '%s\\n' \"$@\" >> \"$dir/args\"\nfor command in \"$@\"; do :; done\n{what}\n",
            dir.display()
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let exec = SshExec::new(triton(), Some("agent"), "triton.example").unwrap();
        let exec = exec.with_program(program).unwrap();
        Self { dir, exec }
    }

    /// The command never began: why.
    fn refused(&self, call: &Call) -> String {
        match self.exec.run(&triton(), call) {
            Err(ExecError::Unreachable { reason, .. }) => reason,
            other => panic!("it may have begun: {other:?}"),
        }
    }

    /// Nobody knows how far the command got: why.
    fn broke_off(&self, call: &Call) -> String {
        match self.exec.run(&triton(), call) {
            Err(ExecError::BrokeOff { reason, .. }) => reason,
            other => panic!("it did not break off: {other:?}"),
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl ArenaExecBench for Bench {
    fn exec(&self) -> &dyn ArenaExec {
        &self.exec
    }

    fn arena(&self) -> ArenaName {
        triton()
    }
}

maykr_testkit::arena_exec_contract!(|| Box::new(Bench::new()));

const NONE: &[&str] = &[];

#[test]
fn nothing_of_a_call_stands_on_the_command_line_of_ssh() {
    let bench = Bench::new();
    let script = "printf '%s' \"$SECRET$1\"; cat";
    let call = Call::sh(script, &["an-argument"]).env("SECRET", "a-variable");
    let ran = bench.exec.run(&triton(), &call.stdin("a-text")).unwrap();
    assert_eq!(ran.stdout, "a-variablean-argumenta-text");

    let args = fs::read_to_string(bench.dir.join("args")).unwrap();

    for part in ["a-variable", "an-argument", "a-text", "SECRET"] {
        assert!(!args.contains(part), "{part} stands in {args}");
    }
    // A failure does not repeat it either.
    let bench = Bench::doing("echo 'Permission denied (publickey).' >&2; exit 255");
    let reason = bench.refused(&call_with_secret());
    assert!(reason.contains("Permission denied"), "{reason}");
    assert!(!reason.contains("a-variable"), "{reason}");
}

fn call_with_secret() -> Call {
    Call::sh("true", NONE).env("SECRET", "a-variable")
}

#[test]
fn a_running_command_shows_none_of_its_variables() {
    let bench = Bench::new();
    // The command looks at its own process and at those above it.
    let script = "ps -o args= -p $$ -p $PPID";
    let call = Call::sh(script, NONE).env("SECRET", "a-variable");
    let ran = bench.exec.run(&triton(), &call).unwrap();
    assert!(ran.stdout.contains("ps -o args="), "{ran:?}");
    assert!(!ran.stdout.contains("a-variable"), "{ran:?}");
}

#[test]
fn a_shell_that_greets_does_not_get_into_the_answer() {
    let greeting = format!("echo welcome; echo motd >&2\n{RUN}");
    let bench = Bench::doing(&greeting);
    let ran = bench
        .exec
        .run(&triton(), &Call::sh("echo out; echo err >&2", NONE));
    let ran = ran.unwrap();
    assert_eq!(
        (ran.stdout.as_str(), ran.stderr.as_str()),
        ("out\n", "err\n")
    );
}

#[test]
fn half_a_call_is_never_run() {
    // Half of what was sent arrives, and then the connection is gone.
    let half = r#"head -c 60 | env -i HOME="$dir/home" /bin/sh -c "$command""#;
    let bench = Bench::doing(half);
    let reason = bench.refused(&Call::sh("touch ran", NONE));
    assert!(reason.contains("did not arrive whole"), "{reason}");
    assert_eq!(fs::read_dir(bench.dir.join("home")).unwrap().count(), 0);
}

#[test]
fn a_connection_that_ends_before_the_command_is_no_answer() {
    // The command ran, and its end was never told.
    let cut = r#"env -i HOME="$dir/home" /bin/sh -c "$command" | sed '$d'; exit 255"#;
    let bench = Bench::doing(cut);
    let reason = bench.broke_off(&Call::sh("echo done", NONE));
    assert!(reason.contains("not known"), "{reason}");
}

/// What `ssh` does when nobody answers: it waits as long as it is told,
/// says so and ends.
const NOBODY_THERE: &str = r#"for option in "$@"; do
case $option in ConnectTimeout=*) sleep "${option#*=}";; esac
done
echo 'ssh: connect to host triton.example port 22: Operation timed out' >&2
exit 255"#;

/// A command for a host that is not there never began, and that is said
/// while there is still time to say it: a call of the mux has nine
/// seconds, and one that is cut off before is one nobody knows of.
#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_host_that_does_not_answer_never_began() {
    let bench = Bench::doing(NOBODY_THERE);
    let _call_of_the_mux = maykr_bounded::Job::begin(Duration::from_secs(9));
    let reason = bench.refused(&Call::sh("touch ran", NONE));
    assert!(reason.contains("timed out"), "{reason}");
}

#[test]
fn an_ssh_that_cannot_be_run_began_nothing() {
    let mut bench = Bench::new();
    let missing = bench.dir.join("no-such-ssh");
    bench.exec = bench.exec.clone().with_program(missing).unwrap();
    let reason = bench.refused(&Call::sh("true", NONE));
    assert!(reason.contains("cannot be run"), "{reason}");
}

#[test]
fn a_host_that_says_nothing_is_given_up_on() {
    let mut bench = Bench::doing("exec sleep 30");
    bench.exec = bench.exec.clone().with_patience(Duration::from_millis(300));
    let asked = Instant::now();
    let reason = bench.broke_off(&Call::sh("true", NONE));
    assert!(reason.contains("no answer within"), "{reason}");
    assert!(asked.elapsed() < Duration::from_secs(10));
}

/// It is starting children all the time: one signal misses the newest.
const STARTS_CHILDREN: &str = "while :; do sleep 600 & sleep 0.01; done";

/// As the ssh server does it: the command runs in a session of its own,
/// and ending `ssh` ends nothing there. The number of its group is noted.
const FAR: &str = r#"set -m
env -i HOME="$dir/home" /bin/sh -c "$command" <&0 &
echo $! > "$dir/group"
wait $!"#;

fn is_left(group: u32) -> bool {
    maykr_bounded::signal(group, "0")
}

/// Waits for a process group to be gone, for as long as a machine under
/// load may need.
fn is_gone(group: u32) -> bool {
    let asked = Instant::now();
    while is_left(group) {
        if asked.elapsed() > Duration::from_secs(60) {
            maykr_bounded::end_group(group);
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

fn group_of(bench: &Bench) -> u32 {
    let asked = Instant::now();
    loop {
        let text = fs::read_to_string(bench.dir.join("group")).unwrap_or_default();
        if let Ok(group) = text.trim().parse() {
            return group;
        }
        assert!(asked.elapsed() < Duration::from_secs(60), "no far group");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_command_that_is_given_up_on_is_ended_on_the_other_host_when_the_connection_ends() {
    let mut bench = Bench::doing(FAR);
    // The limit on the far side is minutes away: what ends the command is
    // that the connection does. It starts a child of its own, too.
    let head_limit = Duration::from_secs(600);
    let exec = bench.exec.clone().with_patience(head_limit);
    let running = {
        let call = Call::sh(STARTS_CHILDREN, NONE);
        std::thread::spawn(move || {
            let _job = maykr_bounded::Job::begin(Duration::from_secs(2));
            exec.run(&triton(), &call)
        })
    };
    let group = group_of(&bench);
    assert!(is_left(group));
    assert!(running.join().unwrap().is_err());
    assert!(is_gone(group), "it still runs there");

    // One that ends in time is left alone, and so is what it left behind
    // on purpose.
    fs::remove_file(bench.dir.join("group")).unwrap();
    bench.exec = bench.exec.clone().with_patience(head_limit);
    let call = Call::sh("sleep 600 </dev/null >/dev/null 2>&1 & echo started", NONE);
    let ran = bench.exec.run(&triton(), &call).unwrap();
    assert_eq!(ran.stdout, "started\n");
    let group = group_of(&bench);
    std::thread::sleep(Duration::from_secs(2));
    assert!(is_left(group), "what it left behind was ended");
    maykr_bounded::end_group(group);
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_command_is_ended_on_the_other_host_when_its_time_is_up_and_the_connection_only_seems_to_live()
{
    // The far side sees no end of the connection: the stand-in for the
    // server's process lives on, as after a cable was pulled.
    let far = r#"set -m
( set -m; env -i HOME="$dir/home" /bin/sh -c "$command" <&0 & ps -o pgid= -p $! > "$dir/group"; wait $! ) <&0 &
wait $!"#;
    let mut bench = Bench::doing(far);
    bench.exec = bench.exec.clone().with_patience(Duration::from_secs(1));
    let reason = bench.broke_off(&Call::sh("sleep 600 & sleep 600", NONE));
    assert!(reason.contains("no answer within"), "{reason}");
    let group = group_of(&bench);
    assert!(is_gone(group), "it still runs there");
}
