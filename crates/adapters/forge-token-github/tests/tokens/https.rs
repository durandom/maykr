//! The HTTPS transport itself, against a listener on this host alone: the
//! one request it sends, and what it passes on of every answer. Nothing
//! leaves the machine.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use maykr_forge_token_github::{Ask, HttpsTransport, Transport};

/// What the listener got: the request line, the headers in lowercase, and
/// the body.
struct Got {
    line: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Got {
    fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(key, _)| key == name);
        found.map_or("", |(_, value)| value.as_str())
    }
}

/// Listens on a port of this host for one request and answers it with a
/// status, more headers and a body. Gives the address and the thread that
/// gives what was asked.
fn listener(status: u16, more: &str, body: &str) -> (String, thread::JoinHandle<Got>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this host");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let (more, body) = (more.to_owned(), body.to_owned());
    let thread = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a call");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a limit");
        let mut bytes = Vec::new();
        let mut byte = [0];
        while !bytes.ends_with(b"\r\n\r\n") {
            stream
                .read_exact(&mut byte)
                .expect("the head of the request");
            bytes.push(byte[0]);
        }
        let head = String::from_utf8(bytes).expect("text");
        let mut lines = head.lines();
        let line = lines.next().expect("a request line").to_owned();
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key.to_ascii_lowercase(), value.trim().to_owned()))
            .collect();
        let length = headers.iter().find(|(key, _)| key == "content-length");
        let length: usize = length.expect("a length").1.parse().expect("a number");
        let mut sent = vec![0; length];
        stream
            .read_exact(&mut sent)
            .expect("the body of the request");
        write!(
            stream,
            "HTTP/1.1 {status} Fake\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("answered");
        Got {
            line,
            headers,
            body: String::from_utf8(sent).expect("text"),
        }
    });
    (address, thread)
}

const JWT: &str = "header.claims.signature";
const BODY: &str = r#"{"repositories":["maykr"],"permissions":{"contents":"write"}}"#;

fn ask() -> Ask<'static> {
    Ask {
        installation: 111,
        bearer: JWT,
        body: BODY,
    }
}

#[test]
fn the_call_is_one_post_with_the_jwt_in_a_header_and_nowhere_else() {
    let answer = r#"{"token":"ghs_fake","expires_at":"2026-12-23T12:00:00Z"}"#;
    let (address, server) = listener(201, "", answer);
    let mut transport = HttpsTransport::to(&address).expect("a transport");

    let reply = transport.ask(&ask()).expect("an answer");

    assert_eq!((reply.status, reply.body.as_str()), (201, answer));
    let got = server.join().expect("the listener");
    assert_eq!(
        got.line,
        "POST /app/installations/111/access_tokens HTTP/1.1"
    );
    assert_eq!(got.header("authorization"), format!("Bearer {JWT}"));
    assert_eq!(got.header("accept"), "application/vnd.github+json");
    assert_eq!(got.header("x-github-api-version"), "2022-11-28");
    assert_eq!(got.header("user-agent"), "maykr-forge-token");
    assert_eq!(got.header("content-type"), "application/json");
    assert_eq!(got.body, BODY);
    // The JWT is in that one header.
    let elsewhere = got.headers.iter().filter(|(key, _)| key != "authorization");
    assert!(!got.line.contains(JWT));
    assert!(elsewhere.into_iter().all(|(_, value)| !value.contains(JWT)));
    // Neither the transport nor its answer shows a secret when printed.
    assert!(!format!("{transport:?} {reply:?}").contains("ghs_fake"));
}

#[test]
fn of_an_answer_that_is_no_token_only_the_status_is_passed_on() {
    let said = r#"{"message":"fake_secret_do_not_echo"}"#;
    for status in [200, 401, 403, 404, 422, 429, 500] {
        let (address, server) = listener(status, "", said);
        let mut transport = HttpsTransport::to(&address).expect("a transport");

        let reply = transport.ask(&ask()).expect("an answer");

        assert_eq!(
            (reply.status, reply.body.as_str()),
            (status, ""),
            "{status}"
        );
        server.join().expect("the listener");
    }
}

#[test]
fn a_redirect_is_not_followed() {
    // Where it points, nobody may be asked: the JWT would go there.
    let (elsewhere, _never) = listener(201, "", r#"{"token":"ghs_elsewhere"}"#);
    let location = format!("Location: {elsewhere}/app/installations/111/access_tokens\r\n");
    for status in [301, 302, 307, 308] {
        let (address, server) = listener(status, &location, "");
        let mut transport = HttpsTransport::to(&address).expect("a transport");

        let reply = transport.ask(&ask()).expect("an answer");

        assert_eq!(
            (reply.status, reply.body.as_str()),
            (status, ""),
            "{status}"
        );
        server.join().expect("the listener");
    }
}

#[test]
fn a_forge_that_does_not_listen_is_not_reached_and_the_reason_names_no_address() {
    // A port of this host that nobody listens on: it was just given back.
    let free = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", free.local_addr().expect("an address"));
    drop(free);
    let mut transport = HttpsTransport::to(&address).expect("a transport");

    let failed = transport.ask(&ask()).expect_err("nobody answers");

    assert!(!failed.reason.is_empty());
    assert!(!failed.reason.contains("127.0.0.1"), "{}", failed.reason);
    assert!(!failed.reason.contains(JWT), "{}", failed.reason);
}

#[test]
fn an_answer_longer_than_any_token_is_not_read_to_its_end() {
    let long = format!(r#"{{"token":"{}"}}"#, "t".repeat(200 * 1024));
    let (address, server) = listener(201, "", &long);
    let mut transport = HttpsTransport::to(&address).expect("a transport");

    let failed = transport.ask(&ask()).expect_err("too long");

    assert_eq!(failed.reason, "the answer is too long");
    let _ = server.join();
}
