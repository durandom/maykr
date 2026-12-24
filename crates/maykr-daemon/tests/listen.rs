//! Where the daemon listens: on the socket of its home, and over TCP only
//! on the one address its own configuration names. Every listener in
//! these tests is on the loopback.

mod scratch;

use std::fs;
use std::io::ErrorKind;

use maykr_daemon::{
    CONFIG_ENV, DAEMON_FILE, DaemonConfig, Endpoint, FilesError, Home, ListenAddress, ListenError,
    Listener, STATE_ENV,
};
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
