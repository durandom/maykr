//! The transport over a socket, on this host only: a unix socket in a
//! throwaway directory and TCP on the loopback address. Both pass the
//! contract of the Transport facade.

mod scratch;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::thread;
use std::time::Duration;

use maykr_api::{
    Answer, CLIENT_WAIT, Envelope, Reply, Request, Response, STORE_CALL, Transport, TransportError,
    Verb,
};
use maykr_daemon::{Endpoint, Listener, SocketTransport};
use maykr_testkit::transport_contract::echo;
use scratch::Scratch;

/// A transport whose other end is a listener in a thread of its own that
/// answers with `echo`, and the directory its socket lies in.
struct Served {
    transport: SocketTransport,
    _scratch: Option<Scratch>,
}

impl Transport for Served {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.transport.call(envelope)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        self.transport.ask(envelope)
    }
}

fn serve(endpoint: &Endpoint, scratch: Option<Scratch>) -> Served {
    let listener = Listener::bind(endpoint).expect("bind");
    let local = listener.local().expect("a local endpoint");
    // The thread ends with the test process.
    thread::spawn(move || {
        loop {
            let _ = listener.serve_next(echo);
        }
    });
    Served {
        transport: SocketTransport::new(local),
        _scratch: scratch,
    }
}

fn unix() -> Served {
    let scratch = Scratch::new("sock");
    let endpoint = Endpoint::Unix(scratch.path().join("d.sock"));
    serve(&endpoint, Some(scratch))
}

fn tcp() -> Served {
    serve(&Endpoint::Tcp("127.0.0.1:0".to_owned()), None)
}

mod over_a_unix_socket {
    maykr_testkit::transport_contract!(|| Box::new(super::unix()));
}

mod over_tcp {
    maykr_testkit::transport_contract!(|| Box::new(super::tcp()));
}

fn health() -> Envelope {
    Envelope {
        token: None,
        request: Request::new(Verb::Health {}),
    }
}

#[test]
fn an_endpoint_has_a_text_that_reads_back() {
    for text in [
        "unix:/run/v/maykrd.sock",
        "tcp:ganymede:7411",
        "tcp:127.0.0.1:0",
        "tcp:[::1]:7411",
    ] {
        let endpoint: Endpoint = text.parse().expect(text);
        assert_eq!(endpoint.to_string(), text);
    }
    for text in [
        "",
        "ganymede:7411",
        "unix:relative.sock",
        "unix:",
        "tcp:ganymede",
        "tcp::7411",
        "tcp:ganymede:port",
        "http://ganymede:7411",
    ] {
        assert!(text.parse::<Endpoint>().is_err(), "{text:?}");
    }
}

#[test]
fn where_nobody_listens_the_daemon_cannot_be_reached() {
    let scratch = Scratch::new("sock");
    let nowhere = Endpoint::Unix(scratch.path().join("none.sock"));
    let unreachable = SocketTransport::new(nowhere).call(&health());
    assert!(
        matches!(unreachable, Err(TransportError::Unreachable { .. })),
        "{unreachable:?}"
    );
    // A port that was free a moment ago.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let unreachable = SocketTransport::new(Endpoint::Tcp(port.to_string())).call(&health());
    assert!(
        matches!(unreachable, Err(TransportError::Unreachable { .. })),
        "{unreachable:?}"
    );
}

/// A listener that is not the daemon: it reads the request line and
/// answers with `answer`, or closes without a word.
fn impostor(answer: Option<&'static str>) -> SocketTransport {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if let Some(answer) = answer {
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
        }
    });
    SocketTransport::new(Endpoint::Tcp(address))
}

#[test]
fn a_daemon_that_goes_away_without_an_answer_cannot_be_reached() {
    let gone = impostor(None).call(&health());
    assert!(
        matches!(gone, Err(TransportError::Unreachable { .. })),
        "{gone:?}"
    );
}

#[test]
fn an_answer_that_is_no_response_is_garbled() {
    let garbled = impostor(Some("HTTP/1.1 400 Bad Request\n")).call(&health());
    assert!(
        matches!(garbled, Err(TransportError::Garbled { .. })),
        "{garbled:?}"
    );
}

#[test]
fn a_daemon_that_says_nothing_is_given_up_on() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let silent = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(400));
        drop(stream);
    });
    let transport = SocketTransport::new(Endpoint::Tcp(address));
    let waited = Duration::from_millis(50);
    let mut transport = transport.with_timeout(waited);
    // It is there and does not answer: another thing than one that cannot
    // be reached, for it may still do what it was asked.
    let gone = transport.call(&health());
    assert_eq!(gone, Err(TransportError::NoAnswer { waited }));
    silent.join().unwrap();
}

#[test]
fn a_client_waits_for_a_slow_store_call_and_for_the_one_of_the_request_ahead() {
    let transport = SocketTransport::new(Endpoint::Tcp("127.0.0.1:1".to_owned()));
    assert_eq!(transport.timeout(), CLIENT_WAIT);
    assert!(transport.timeout() > STORE_CALL * 2);
}

#[test]
fn the_unix_socket_is_for_the_daemons_user_alone_and_goes_with_the_listener() {
    let scratch = Scratch::new("sock");
    let path = scratch.path().join("d.sock");
    let listener = Listener::bind(&Endpoint::Unix(path.clone())).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    drop(listener);
    assert!(!path.exists());
}

#[test]
fn a_socket_somebody_listens_on_is_not_taken_and_a_stale_one_is_replaced() {
    let scratch = Scratch::new("sock");
    let path = scratch.path().join("d.sock");
    let endpoint = Endpoint::Unix(path.clone());
    let first = Listener::bind(&endpoint).unwrap();
    let second = Listener::bind(&endpoint);
    assert_eq!(second.unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
    assert!(
        path.exists(),
        "the refused bind took the socket of the first away"
    );
    // The daemon died and left its socket file behind.
    std::mem::forget(first);
    let stale = scratch.path().join("stale.sock");
    drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
    assert!(stale.exists());
    let again = Listener::bind(&Endpoint::Unix(stale));
    assert!(again.is_ok(), "{again:?}");
}

#[test]
fn one_connection_carries_many_calls() {
    // A client may keep its connection: the daemon answers line by line.
    let listener = Listener::bind(&Endpoint::Tcp("127.0.0.1:0".to_owned())).unwrap();
    let Endpoint::Tcp(address) = listener.local().unwrap() else {
        panic!("a TCP listener");
    };
    let server = thread::spawn(move || listener.serve_next(echo));
    let stream = std::net::TcpStream::connect(address).unwrap();
    let mut stream = BufReader::new(stream);
    for token in ["one", "two", "three"] {
        let envelope = Envelope {
            token: Some(token.to_owned()),
            ..health()
        };
        let line = maykr_api::wire::request_line(&envelope);
        stream
            .get_mut()
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
        let mut answer = String::new();
        stream.read_line(&mut answer).unwrap();
        let version = token.to_owned();
        assert_eq!(
            maykr_api::wire::response_of(answer.trim_end()),
            Ok(Response::Done(Reply::Health { version }))
        );
    }
    drop(stream);
    server.join().unwrap().unwrap();
}

/// The daemon on one host and a session on another, as far as one machine
/// can show it: the API over the fakes behind a TCP listener in a thread
/// of its own, and two clients that hold nothing but a token.
mod between_two_hosts {
    use std::collections::BTreeMap;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use maykr_api::{
        Api, Credentials, Envelope, ErrorCode, Projects, Reply, Request, Response, Settings,
        Tokens, Transport, Verb,
    };
    use maykr_core::rule::SeatScope;
    use maykr_core::{Actor, ProjectKey, SeatAddress, SummonId, Timestamp};
    use maykr_daemon::{Endpoint, Listener, SocketTransport};
    use maykr_engine::{Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, RoleConfig};
    use maykr_testkit::{FakeProjects, FakeProof, FakeTokens};

    const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

    fn config() -> Config {
        let uac = RoleConfig {
            arena: "triton".parse().unwrap(),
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

    /// Starts the daemon. Gives where it listens, the token of a Slayer
    /// session and the token of a session of the coordinating role.
    fn daemon() -> (Endpoint, String, String) {
        let (tell, told) = mpsc::channel();
        thread::spawn(move || {
            // The fakes are built in the daemon's thread and never leave it.
            let mut projects = FakeProjects::new(config());
            let mut tokens = FakeTokens::new();
            let proof = FakeProof::new("the Slayer's key");
            let project: ProjectKey = "maykr".parse().unwrap();
            projects.add(&project).unwrap();
            let slayer = tokens.mint_slayer("a device", NOW).unwrap();
            let seat: SeatAddress = "uac@maykr".parse().unwrap();
            let summon: SummonId = "1:r3:uac@maykr".parse().unwrap();
            let session = tokens.mint_session(&seat, &summon).unwrap().token;
            let settings = Settings::default();
            let mut api = Api::new(projects, tokens, proof, settings);
            let endpoint = Endpoint::Tcp("127.0.0.1:0".to_owned());
            let listener = Listener::bind(&endpoint).unwrap();
            tell.send((listener.local().unwrap(), slayer, session))
                .unwrap();
            loop {
                let _ = listener.serve_next(|request: &Request, who: &Credentials| {
                    api.handle(request, who, NOW)
                });
            }
        });
        told.recv().unwrap()
    }

    fn call(endpoint: &Endpoint, token: Option<&str>, verb: Verb) -> Response {
        let envelope = Envelope {
            token: token.map(str::to_owned),
            request: Request::new(verb),
        };
        let mut transport = SocketTransport::new(endpoint.clone());
        transport.call(&envelope).expect("an answer")
    }

    fn actor(response: Response) -> Actor {
        match response {
            Response::Done(Reply::Home(home)) => home.actor,
            other => panic!("no home: {other:?}"),
        }
    }

    #[test]
    fn each_client_is_who_its_token_says_and_nobody_without_one() {
        let (endpoint, slayer, session) = daemon();
        assert_eq!(
            actor(call(&endpoint, Some(&slayer), Verb::Home {})),
            Actor::Slayer
        );
        let seat = actor(call(&endpoint, Some(&session), Verb::Home {}));
        assert!(matches!(&seat, Actor::Seat { seat, .. } if seat.to_string() == "uac@maykr"));
        for (token, code) in [
            (None, ErrorCode::NoToken),
            (Some("guess"), ErrorCode::UnknownToken),
        ] {
            let Response::Refused(error) = call(&endpoint, token, Verb::Home {}) else {
                panic!("somebody without a token");
            };
            assert_eq!(error.code, code);
        }
        assert!(matches!(
            call(&endpoint, None, Verb::Health {}),
            Response::Done(Reply::Health { .. })
        ));
    }

    #[test]
    fn a_write_from_the_other_host_is_stamped_by_the_daemon() {
        let (endpoint, slayer, session) = daemon();
        let create = Verb::Create {
            kind: maykr_core::BeadKind::Task,
            title: "From afar".to_owned(),
            description: String::new(),
            acceptance: String::new(),
            parent: None,
        };
        let Response::Done(Reply::Created { bead }) = call(&endpoint, Some(&session), create)
        else {
            panic!("no bead");
        };
        let changes = Verb::Changes {
            since: maykr_core::ChangeSeq(0),
            bead: None,
            limit: None,
        };
        let Response::Done(Reply::Changes { changes, .. }) =
            call(&endpoint, Some(&slayer), changes)
        else {
            panic!("no changes");
        };
        let created = changes.iter().find(|change| change.bead == bead).unwrap();
        assert!(
            matches!(&created.actor, Actor::Seat { seat, session: Some(_) }
            if seat.to_string() == "uac@maykr")
        );
    }
}
