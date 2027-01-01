//! Where the daemon listens: on the socket of its home, and over TCP only
//! on the one address its own configuration names. And who comes in there
//! without a token. Every listener in these tests is on the loopback.

mod scratch;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use maykr_api::{
    Api, CameFrom, Credentials, Envelope, ErrorCode, Projects, Reply, Request, Response, Settings,
    Tokens, Transport, Verb,
};
use maykr_core::rule::SeatScope;
use maykr_core::{Actor, ProjectKey, SeatAddress, SummonId, Timestamp};
use maykr_daemon::{
    CONFIG_ENV, DAEMON_FILE, Daemon, DaemonConfig, Endpoint, FilesError, Home, ListenAddress,
    ListenError, Listener, STATE_ENV, SocketTransport, serve,
};
use maykr_engine::{Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens};
use scratch::Scratch;

/// A home in a scratch directory, with `daemon.toml` when a text is given.
fn home(scratch: &Scratch, daemon: Option<&str>) -> Home {
    let config = scratch.path().join("config");
    let state = scratch.path().join("state");
    fs::create_dir_all(&config).unwrap();
    if let Some(text) = daemon {
        fs::write(config.join(DAEMON_FILE), text).unwrap();
    }
    let vars = [
        (CONFIG_ENV, config.to_str().unwrap().to_owned()),
        (STATE_ENV, state.to_str().unwrap().to_owned()),
    ];
    Home::from_env(|name| {
        let found = vars.iter().find(|(var, _)| *var == name);
        found.map(|(_, value)| value.clone())
    })
    .unwrap()
}

#[test]
fn an_address_of_one_interface_in_numbers_is_taken() {
    for text in [
        "127.0.0.1:7411",
        "[::1]:7411",
        "100.64.0.5:7411",
        "192.168.1.20:443",
        "[fd7a:115c:a1e0::5]:7411",
        // On the loopback the system may choose the port: for a test.
        "127.0.0.1:0",
        "[::1]:0",
    ] {
        let address: ListenAddress = text.parse().unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(address.to_string(), text);
        assert_eq!(address.endpoint(), Endpoint::Tcp(text.to_owned()));
    }
}

#[test]
fn every_interface_is_refused_however_it_is_written() {
    for text in [
        "0.0.0.0:7411",
        "[::]:7411",
        "[::ffff:0.0.0.0]:7411",
        "[0:0:0:0:0:0:0:0]:7411",
        "0.0.0.0:0",
    ] {
        let refused = text.parse::<ListenAddress>();
        assert!(
            matches!(refused, Err(ListenError::Wildcard { .. })),
            "{text}: {refused:?}"
        );
    }
}

#[test]
fn a_name_a_bare_port_and_a_missing_port_are_no_address_to_listen_on() {
    for text in [
        // What a name stands for is decided elsewhere.
        "localhost:7411",
        "ganymede:7411",
        "*:7411",
        ":7411",
        "7411",
        "127.0.0.1",
        "::1",
        "",
        "127.0.0.1:port",
        "tcp:127.0.0.1:7411",
    ] {
        let refused = text.parse::<ListenAddress>();
        assert!(
            matches!(refused, Err(ListenError::NotAnAddress { .. })),
            "{text:?}: {refused:?}"
        );
    }
    // Off the loopback a port is named, not left to the system.
    let refused = "100.64.0.5:0".parse::<ListenAddress>();
    assert!(
        matches!(refused, Err(ListenError::NoPort { .. })),
        "{refused:?}"
    );
}

#[test]
fn the_listener_itself_refuses_a_wildcard_and_a_name() {
    for address in [
        "0.0.0.0:0",
        "[::]:0",
        "0.0.0.0:7411",
        "localhost:0",
        "[::ffff:0.0.0.0]:0",
    ] {
        let refused = Listener::bind(&Endpoint::Tcp(address.to_owned()));
        let Err(error) = refused else {
            panic!("the daemon listens on {address}");
        };
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{address}: {error}");
    }
    // The loopback is an address like any other.
    let listener = Listener::bind(&Endpoint::Tcp("127.0.0.1:0".to_owned())).unwrap();
    let Endpoint::Tcp(local) = listener.local().unwrap() else {
        panic!("a TCP listener");
    };
    assert!(local.starts_with("127.0.0.1:"), "{local}");
    assert!(!local.ends_with(":0"), "{local}");
}

#[test]
fn without_its_file_the_daemon_listens_on_its_socket_and_nowhere_else() {
    let scratch = Scratch::new("listen");
    let home = home(&scratch, None);

    let config = DaemonConfig::read(&home).unwrap();

    assert_eq!(config, DaemonConfig::default());
    assert_eq!(config.endpoints(&home), [Endpoint::Unix(home.socket())]);
    // A file that names nothing says the same.
    let home = self::home(&scratch, Some("# nothing yet\n"));
    assert_eq!(DaemonConfig::read(&home).unwrap().listen, None);
}

#[test]
fn the_daemon_listens_over_tcp_on_the_address_its_file_names() {
    let scratch = Scratch::new("listen");
    let home = home(&scratch, Some("listen = \"127.0.0.1:0\"\n"));

    let config = DaemonConfig::read(&home).unwrap();

    let endpoints = config.endpoints(&home);
    assert_eq!(
        endpoints,
        [
            Endpoint::Unix(home.socket()),
            Endpoint::Tcp("127.0.0.1:0".to_owned())
        ]
    );
    // The daemon's listeners are these two, and the second one is on
    // the loopback.
    fs::create_dir_all(home.state()).unwrap();
    let listeners = config.listeners(&home).unwrap();
    let local: Vec<Endpoint> = listeners.iter().map(|l| l.local().unwrap()).collect();
    assert_eq!(local.len(), 2);
    assert_eq!(local[0], Endpoint::Unix(home.socket()));
    assert!(matches!(&local[1], Endpoint::Tcp(address) if address.starts_with("127.0.0.1:")));
    drop(listeners);

    // Without the file: the socket alone.
    let alone = DaemonConfig::default().listeners(&home).unwrap();
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].local().unwrap(), Endpoint::Unix(home.socket()));
}

#[test]
fn a_file_that_names_every_interface_or_something_unknown_stops_the_daemon() {
    let scratch = Scratch::new("listen");
    for (text, why) in [
        ("listen = \"0.0.0.0:7411\"\n", "every interface"),
        ("listen = \"[::]:7411\"\n", "every interface"),
        ("listen = \"ganymede:7411\"\n", "no address to listen on"),
        ("listen = 7411\n", "invalid type"),
        (
            "listen = \"127.0.0.1:7411\"\nport = 7411\n",
            "unknown field",
        ),
        (
            "listen = [\"127.0.0.1:7411\", \"0.0.0.0:7411\"]\n",
            "invalid type",
        ),
    ] {
        let home = home(&scratch, Some(text));
        let refused = DaemonConfig::read(&home);
        let Err(FilesError::Invalid { path, reason }) = &refused else {
            panic!("{text:?}: {refused:?}");
        };
        assert!(path.ends_with(DAEMON_FILE));
        assert!(reason.contains(why), "{text:?}: {reason}");
    }
}

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

const SLAYERS_KEY: &str = "the Slayer's key";

/// A daemon over fakes, behind the listeners its own file names: the core
/// in its thread and one thread per client, as `maykrd` runs it.
struct Running {
    home: Home,
    /// Where it listens over TCP.
    tcp: Endpoint,
    /// The token of a session of the coordinating role.
    session: String,
    stop: Arc<AtomicBool>,
    core: Option<JoinHandle<()>>,
    _scratch: Scratch,
}

impl Running {
    fn new(file: &str) -> Self {
        let scratch = Scratch::new("listen");
        let home = home(&scratch, Some(file));
        fs::create_dir_all(home.state()).unwrap();
        let config = DaemonConfig::read(&home).unwrap();
        let listeners = config.listeners(&home).unwrap();
        let tcp = listeners[1].local().unwrap();
        let (calls, queue) = mpsc::channel();
        serve::listen(listeners, &calls);
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, told) = mpsc::channel();
        let core = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                // The fakes are built in the daemon's thread and never
                // leave it.
                let project: ProjectKey = "maykr".parse().unwrap();
                let mut projects = FakeProjects::new(factory());
                projects.add(&project).unwrap();
                // Nobody can ask about the session: no beat takes it for
                // one that has ended.
                projects.mux().make_unreachable(&"first".parse().unwrap());
                let mut tokens = FakeTokens::new();
                let seat: SeatAddress = "uac@maykr".parse().unwrap();
                let summon: SummonId = "1:r3:uac@maykr".parse().unwrap();
                let session = tokens.mint_session(&seat, &summon).unwrap().token;
                let settings = Settings {
                    trust: config.trust,
                    ..Settings::default()
                };
                let proof = FakeProof::new(SLAYERS_KEY);
                let api = Api::new(projects, tokens, proof, settings);
                tell.send(session).unwrap();
                let mut daemon = Daemon::new(api, Duration::from_secs(3600));
                serve::run(&mut daemon, &queue, || NOW, &stop, |_| {});
            })
        };
        Self {
            home,
            tcp,
            session: told.recv().unwrap(),
            stop,
            core: Some(core),
            _scratch: scratch,
        }
    }

    fn socket(&self) -> Endpoint {
        Endpoint::Unix(self.home.socket())
    }

    /// Who the daemon takes a caller for: the actor, or why it is nobody.
    fn takes(&self, by: &Endpoint, token: Option<&str>) -> Result<Actor, ErrorCode> {
        match call(by, token, Verb::Home {}) {
            Response::Done(Reply::Home(home)) => Ok(home.actor),
            Response::Refused(error) => Err(error.code),
            other => panic!("no home: {other:?}"),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let ended = self.core.take().map(JoinHandle::join);
        assert!(matches!(ended, Some(Ok(()))) || thread::panicking());
    }
}

fn factory() -> Config {
    let uac = RoleConfig {
        arena: "first".parse().unwrap(),
        scope: SeatScope::Project,
        claims: false,
        model: Default::default(),
        tiers: None,
    };
    Config {
        project: "maykr".parse().unwrap(),
        roles: BTreeMap::from([("uac".parse().unwrap(), uac)]),
        cap: 3,
        receipt_deadline: Duration::from_secs(60),
        lease: Duration::from_secs(3600),
        max_starts: 3,
        max_hops: DEFAULT_MAX_HOPS,
        hold_deadline: DEFAULT_HOLD_DEADLINE,
        silent_after: Duration::ZERO,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    }
}

fn call(by: &Endpoint, token: Option<&str>, verb: Verb) -> Response {
    let envelope = Envelope {
        token: token.map(str::to_owned),
        request: Request::new(verb),
    };
    let mut transport = SocketTransport::new(by.clone());
    transport.call(&envelope).expect("an answer")
}

/// The loopback address is the network too: whatever forwards to it may
/// come from anywhere.
#[test]
fn without_a_token_the_socket_opens_a_daemon_that_trusts_its_host_and_its_address_does_not() {
    let daemon = Running::new("trust = \"none\"\nlisten = \"127.0.0.1:0\"\n");
    let (socket, tcp) = (daemon.socket(), daemon.tcp.clone());
    assert!(matches!(&tcp, Endpoint::Tcp(address) if address.starts_with("127.0.0.1:")));

    assert_eq!(daemon.takes(&socket, None), Ok(Actor::Slayer));
    assert_eq!(daemon.takes(&tcp, None), Err(ErrorCode::NoToken));
    // Whether it runs, anybody may ask.
    let health = call(&tcp, None, Verb::Health {});
    assert!(matches!(health, Response::Done(Reply::Health { .. })));

    // A token is what it stands for, whichever way it comes.
    for by in [&socket, &tcp] {
        let seat = daemon.takes(by, Some(&daemon.session)).unwrap();
        assert!(matches!(&seat, Actor::Seat { seat, .. } if seat.to_string() == "uac@maykr"));
        let guess = daemon.takes(by, Some("guess"));
        assert_eq!(guess, Err(ErrorCode::UnknownToken));
    }

    // From another host the Slayer logs in, and is the Slayer there.
    let Response::Done(Reply::Challenge { challenge, .. }) = call(&tcp, None, Verb::Challenge {})
    else {
        panic!("no challenge");
    };
    let login = Verb::Login {
        proof: FakeProof::new(SLAYERS_KEY).sign(&challenge),
        challenge,
        device: None,
    };
    let Response::Done(Reply::Session { token }) = call(&tcp, None, login) else {
        panic!("no login");
    };
    assert_eq!(daemon.takes(&tcp, Some(&token)), Ok(Actor::Slayer));
}

#[test]
fn without_a_token_neither_way_opens_a_daemon_that_asks_for_the_login() {
    let daemon = Running::new("listen = \"127.0.0.1:0\"\n");
    for by in [daemon.socket(), daemon.tcp.clone()] {
        assert_eq!(daemon.takes(&by, None), Err(ErrorCode::NoToken), "{by}");
    }
}

/// What answers one client after the other says the same as the daemon.
#[test]
fn a_listener_says_by_its_kind_where_a_call_came_from() {
    let scratch = Scratch::new("listen");
    let unix = Endpoint::Unix(scratch.path().join("d.sock"));
    let tcp = Endpoint::Tcp("127.0.0.1:0".to_owned());
    for (endpoint, from) in [(unix, CameFrom::Socket), (tcp, CameFrom::Network)] {
        let listener = Listener::bind(&endpoint).unwrap();
        let local = listener.local().unwrap();
        let (tell, told) = mpsc::channel();
        thread::spawn(move || {
            let _ = listener.serve_next(|_: &Request, who: &Credentials| {
                tell.send(who.clone()).unwrap();
                Response::Done(Reply::LoggedOut)
            });
        });
        call(&local, Some("a token"), Verb::Health {});
        let who = told.recv().unwrap();
        assert_eq!(who.from, from, "{endpoint}");
        assert_eq!(who.token.as_deref(), Some("a token"));
    }
}
