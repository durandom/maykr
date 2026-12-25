//! The rex adapter passes the contract of the Mux facade with one Arena on
//! this host and one on another, in both orders.
//!
//! Not run unless asked for: `MAYKR_TEST_REX_SSH` names the other host as
//! `[<user>@]<host>:<path>`. The account takes a key without a question
//! (from an agent when `SSH_AUTH_SOCK` names one), the key of the host is
//! known, and the path is that of the rex there. A rex server of the
//! account runs there already.
//!
//! ```text
//! MAYKR_TEST_REX_SSH=builder@second.example:/home/builder/.local/bin/rex \
//!     cargo test -p maykr-mux-rex --test two_hosts -- --include-ignored
//! ```
//!
//! The Arena on this host is a rex server private to the test process. On
//! the other host the tests use the account's own server, asked over there
//! as the daemon asks it: no other test shows that the rex there finds it.
//! They start sessions that run a shell script (the stand-in of `support`,
//! which writes to its terminal alone) in a namespace of their own
//! (`t<pid>-<salt>-<n>`), and as a person beside them. They take away only
//! what they made when a case is over, and neither stop nor restart nor
//! configure the server.

mod support;

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use maykr_exec_ssh::SshExec;
use maykr_mux_rex::Server;
use support::{Bench, PrivateServer, Reached, arena, skipped};

/// Names the other host: `[<user>@]<host>:<absolute path of the rex there>`.
const OTHER_HOST: &str = "MAYKR_TEST_REX_SSH";

/// The account, the host and the rex there, from what the variable says.
fn other_host(named: &str) -> Option<(Option<&str>, &str, &Path)> {
    let (target, rex) = named.split_once(':')?;
    let (user, host) = match target.split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, target),
    };
    let rex = Path::new(rex);
    rex.is_absolute().then_some((user, host, rex))
}

/// Why the cases are not run, when they are not.
fn not_asked_for() -> Option<String> {
    if let Some(reason) = skipped() {
        return Some(reason);
    }
    match std::env::var(OTHER_HOST) {
        Ok(named) if !named.is_empty() => None,
        _ => Some(format!("{OTHER_HOST} names no second host")),
    }
}

/// The server private to this test process, on this host.
fn here() -> &'static PrivateServer {
    static SERVER: OnceLock<PrivateServer> = OnceLock::new();
    SERVER.get_or_init(|| PrivateServer::start("here", &["--max-sessions", "0"]))
}

/// The account's own server on the other host, as the one of the Arena
/// `of`.
fn there(of: &str) -> Reached {
    let named = std::env::var(OTHER_HOST).expect("asked for");
    let (user, host, rex) = other_host(&named)
        .unwrap_or_else(|| panic!("{OTHER_HOST}={named:?} is not [<user>@]<host>:<path of rex>"));
    let mut exec = SshExec::new(arena(of), user, host).expect("a host for ssh");
    if let Some(agent) = std::env::var_os("SSH_AUTH_SOCK") {
        exec = exec.env("SSH_AUTH_SOCK", agent);
    }
    let way = move || Rc::new(exec.clone()) as Rc<_>;
    Reached::there(Server::own(), &arena(of), way, rex)
}

/// The Arena the cases mostly use is on this host, the other one there.
mod here_first {
    use super::*;

    fn bench() -> Bench {
        Bench::stand_in(here(), &there("triton"), here().no_server())
    }

    maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex on two hosts, and only when asked"] || Box::new(bench()), unless not_asked_for);
}

/// The Arena the cases mostly use is on the other host.
mod there_first {
    use super::*;

    fn bench() -> Bench {
        Bench::stand_in(&there("ganymede"), here(), here().no_server())
    }

    maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex on two hosts, and only when asked"] || Box::new(bench()), unless not_asked_for);
}

#[test]
fn the_other_host_is_read_from_user_host_and_the_path_of_its_tool() {
    let rex = Path::new("/home/builder/.local/bin/rex");
    assert_eq!(
        other_host("builder@second.example:/home/builder/.local/bin/rex"),
        Some((Some("builder"), "second.example", rex))
    );
    assert_eq!(
        other_host("second:/home/builder/.local/bin/rex"),
        Some((None, "second", rex))
    );
    // Nobody looks for the tool there.
    for named in ["builder@second.example", "builder@second.example:rex"] {
        assert_eq!(other_host(named), None);
    }
}
