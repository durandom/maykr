//! The adapter with a stand-in for `ssh`: a script that notes what it was
//! given on its command line and runs the command for the other host here,
//! in a home of the test. No connection is made. What it leaves unproven
//! is the wire: `tests/real.rs`, which runs only when asked.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use vega_core::{ArenaExec, ArenaName, Call, ExecError};
use vega_exec_ssh::SshExec;
use vega_testkit::arena_exec_contract::ArenaExecBench;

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

    fn doing(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("v2-ssh-{}-{nth}", std::process::id()));
        fs::create_dir_all(dir.join("home")).unwrap();
        let program = dir.join("ssh");
        let script = format!(
            "#!/bin/sh\ndir='{}'\nprintf '%s\\n' \"$@\" >> \"$dir/args\"\nfor command in \"$@\"; do :; done\n{what}\n",
            dir.display()
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let exec = SshExec::new(triton(), Some("agent"), "triton.example").unwrap();
        let exec = exec.with_program(program).unwrap();
        Self { dir, exec }
    }

    fn refused(&self, call: &Call) -> String {
        match self.exec.run(&triton(), call) {
            Err(ExecError::Unreachable { reason, .. }) => reason,
            other => panic!("it answered: {other:?}"),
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

vega_testkit::arena_exec_contract!(|| Box::new(Bench::new()));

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
    let reason = bench.refused(&Call::sh("echo done", NONE));
    assert!(reason.contains("not known"), "{reason}");
}

#[test]
fn a_host_that_says_nothing_is_given_up_on() {
    let mut bench = Bench::doing("exec sleep 30");
    bench.exec = bench.exec.clone().with_patience(Duration::from_millis(300));
    let asked = Instant::now();
    let reason = bench.refused(&Call::sh("true", NONE));
    assert!(reason.contains("no answer within"), "{reason}");
    assert!(asked.elapsed() < Duration::from_secs(10));
}
