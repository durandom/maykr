//! The adapter over a real connection. It runs only when asked:
//! `MAYKR_TEST_SSH=<user>@<host>` names an account that takes a key without
//! a question and whose host key is known. The cases write nothing there.
//! An agent is used when `SSH_AUTH_SOCK` names one.

use maykr_core::{ArenaExec, ArenaName};
use maykr_exec_ssh::SshExec;
use maykr_testkit::arena_exec_contract::ArenaExecBench;

const SWITCH: &str = "MAYKR_TEST_SSH";

fn skipped() -> Option<String> {
    let unset = std::env::var(SWITCH).unwrap_or_default().is_empty();
    unset.then(|| format!("it runs only when asked: set {SWITCH}=<user>@<host>"))
}

struct Real(SshExec);

impl Real {
    fn new() -> Self {
        let target = std::env::var(SWITCH).expect("asked for");
        let (user, host) = target.split_once('@').expect("<user>@<host>");
        let arena = "real".parse().expect("an arena name");
        let mut exec = SshExec::new(arena, Some(user), host).expect("a target");
        if let Some(agent) = std::env::var_os("SSH_AUTH_SOCK") {
            exec = exec.env("SSH_AUTH_SOCK", agent);
        }
        Self(exec)
    }
}

impl ArenaExecBench for Real {
    fn exec(&self) -> &dyn ArenaExec {
        &self.0
    }

    fn arena(&self) -> ArenaName {
        "real".parse().expect("an arena name")
    }
}

maykr_testkit::arena_exec_contract!(#[ignore = "full check: needs the real ssh, and only when asked"] || Box::new(Real::new()), unless skipped);
