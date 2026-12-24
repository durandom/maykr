//! The rex adapter passes the contract of the Mux facade with one Arena on
//! this host and one on another, in both orders.
//!
//! Not run unless asked for: `MAYKR_TEST_REX_SSH` names the other host as
//! `[user@]host[:port]`, an ssh login that needs no password and whose
//! account has rex and a running rex server.
//!
//! ```text
//! MAYKR_TEST_REX_SSH=builder@triton sh scripts/check.sh
//! ```
//!
//! The Arena on this host is a rex server private to the test process. On
//! the other host the tests use the account's own server: they start
//! sessions that run a shell script (the stand-in of `support`, which
//! writes to its terminal alone) in a namespace of their own (`t<pid>-<salt>-<n>`), destroy
//! only what lies in it when a case is over, and neither stop nor restart
//! nor configure the server.

mod support;

use std::sync::OnceLock;
use std::time::Duration;

use maykr_mux_rex::Server;
use support::{Bench, PrivateServer, Reached, skipped};

/// Names the other host: `[user@]host[:port]`.
const OTHER_HOST: &str = "MAYKR_TEST_REX_SSH";

/// The server of the other host from what the variable says.
fn other_host(named: &str) -> Server {
    let (user, rest) = match named.split_once('@') {
        Some((user, rest)) => (Some(user), rest),
        None => (None, named),
    };
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let server = Server::ssh(user, host)
        .unwrap_or_else(|error| panic!("{OTHER_HOST}={named:?} names no host: {error}"));
    match port {
        None => server,
        Some(port) => server.port(
            port.parse()
                .unwrap_or_else(|_| panic!("{OTHER_HOST}={named:?}: the port is not a number")),
        ),
    }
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

/// This host's private server and the other host's server.
fn servers() -> &'static (PrivateServer, Reached) {
    static SERVERS: OnceLock<(PrivateServer, Reached)> = OnceLock::new();
    SERVERS.get_or_init(|| {
        let named = std::env::var(OTHER_HOST).expect("asked for");
        (
            PrivateServer::start("here", &["--max-sessions", "0"]),
            Reached::new(other_host(&named)),
        )
    })
}

/// Another host answers slower than a socket.
const PATIENCE: Duration = Duration::from_secs(4);

/// The Arena the cases mostly use is on this host, the other one there.
mod here_first {
    use super::*;

    fn bench() -> Bench {
        let (here, there) = servers();
        Bench::stand_in(here, there, here.no_server()).with_patience(PATIENCE)
    }

    maykr_testkit::mux_contract!(|| Box::new(bench()), unless not_asked_for);
}

/// The Arena the cases mostly use is on the other host.
mod there_first {
    use super::*;

    fn bench() -> Bench {
        let (here, there) = servers();
        Bench::stand_in(there, here, here.no_server()).with_patience(PATIENCE)
    }

    maykr_testkit::mux_contract!(|| Box::new(bench()), unless not_asked_for);
}

#[test]
fn the_other_host_is_read_from_user_host_and_port() {
    let address = |named| other_host(named).address();

    assert_eq!(
        address("builder@triton").as_deref(),
        Some("ssh://builder@triton")
    );
    assert_eq!(address("triton").as_deref(), Some("ssh://triton"));
    assert_eq!(
        address("builder@triton:2222").as_deref(),
        Some("ssh://builder@triton:2222")
    );
}
