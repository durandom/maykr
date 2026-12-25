//! The transport over a socket: a unix socket for the clients on the
//! daemon's host, TCP for the sessions on another. One line of JSON goes
//! there, one comes back.
//!
//! The lines carry a token and are not encrypted here: between two hosts
//! the tailnet is the wire.

use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::wire::{answer_line, answer_of, request_line};
use maykr_api::{
    Answer, CLIENT_WAIT, CameFrom, Credentials, Envelope, Request, Response, Transport,
    TransportError,
};

/// The environment variable that says where the daemon listens:
/// `unix:<path>` or `tcp:<host>:<port>`.
pub const DAEMON_ENV: &str = maykr_core::env::DAEMON;

/// How long the daemon waits for the next line of a client. How long a
/// client waits for the daemon is another matter (`CLIENT_WAIT`).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Where the daemon listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// A socket in the file system of the daemon's host.
    Unix(PathBuf),
    /// `<host>:<port>`.
    Tcp(String),
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unix(path) => write!(f, "unix:{}", path.display()),
            Self::Tcp(address) => write!(f, "tcp:{address}"),
        }
    }
}

impl FromStr for Endpoint {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.split_once(':') {
            Some(("unix", path)) if path.starts_with('/') => Ok(Self::Unix(PathBuf::from(path))),
            Some(("tcp", address)) if address.rsplit_once(':').is_some_and(port) => {
                Ok(Self::Tcp(address.to_owned()))
            }
            _ => Err(format!(
                "{text:?} is no endpoint: write unix:<absolute path> or tcp:<host>:<port>"
            )),
        }
    }
}

fn port((host, port): (&str, &str)) -> bool {
    !host.is_empty() && port.parse::<u16>().is_ok()
}

/// Reader and writer over one connection.
trait Stream: io::Read + io::Write {
    fn timeout(&self, timeout: Duration) -> io::Result<()>;
}

impl Stream for UnixStream {
    fn timeout(&self, timeout: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(timeout))?;
        self.set_write_timeout(Some(timeout))
    }
}

impl Stream for TcpStream {
    fn timeout(&self, timeout: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(timeout))?;
        self.set_write_timeout(Some(timeout))
    }
}

/// The client's end: one connection per call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketTransport {
    endpoint: Endpoint,
    timeout: Duration,
}

impl SocketTransport {
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            timeout: CLIENT_WAIT,
        }
    }

    /// How long a call waits for the daemon before it gives up.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn connect(&self) -> io::Result<Box<dyn Stream>> {
        let stream: Box<dyn Stream> = match &self.endpoint {
            Endpoint::Unix(path) => Box::new(UnixStream::connect(path)?),
            Endpoint::Tcp(address) => Box::new(TcpStream::connect(address)?),
        };
        stream.timeout(self.timeout)?;
        Ok(stream)
    }

    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    fn exchange(mut stream: Box<dyn Stream>, line: &str) -> io::Result<String> {
        stream.write_all(line.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()?;
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer)?;
        Ok(answer)
    }
}

impl Transport for SocketTransport {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        let unreachable = |error: io::Error| TransportError::Unreachable {
            reason: format!("{}: {error}", self.endpoint),
        };
        let stream = self.connect().map_err(unreachable)?;
        let answer = Self::exchange(stream, &request_line(envelope));
        let answer = answer.map_err(|error| match error.kind() {
            // Connected, and then silence: it is there and at work.
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => TransportError::NoAnswer {
                waited: self.timeout,
            },
            _ => unreachable(error),
        })?;
        if answer.is_empty() {
            return Err(TransportError::Unreachable {
                reason: format!("{}: the daemon closed without an answer", self.endpoint),
            });
        }
        answer_of(answer.trim_end())
    }
}

/// The daemon's end.
#[derive(Debug)]
pub enum Listener {
    Unix(UnixListener, PathBuf),
    Tcp(TcpListener),
}

impl Listener {
    /// Starts to listen. A unix socket is made for the daemon's user
    /// alone; a socket file nobody listens on any more is replaced, one
    /// somebody listens on is not. For TCP the address is one of this
    /// host in numbers, never "every interface" (`ListenAddress`); on the
    /// loopback, port 0 takes a free port: `local` says which.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        match endpoint {
            Endpoint::Unix(path) => {
                if path.exists() {
                    if UnixStream::connect(path).is_ok() {
                        let message = format!("a daemon listens on {} already", path.display());
                        return Err(io::Error::new(io::ErrorKind::AddrInUse, message));
                    }
                    fs::remove_file(path)?;
                }
                let listener = UnixListener::bind(path)?;
                fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
                Ok(Self::Unix(listener, path.clone()))
            }
            Endpoint::Tcp(address) => {
                // Not the address as a text: a name could stand for every
                // interface, and so could a wildcard.
                let address: crate::ListenAddress =
                    address.parse().map_err(|error: crate::ListenError| {
                        io::Error::new(io::ErrorKind::InvalidInput, error.to_string())
                    })?;
                Ok(Self::Tcp(TcpListener::bind(address.addr())?))
            }
        }
    }

    /// Where a client finds this listener.
    pub fn local(&self) -> io::Result<Endpoint> {
        match self {
            Self::Unix(_, path) => Ok(Endpoint::Unix(path.clone())),
            Self::Tcp(listener) => Ok(Endpoint::Tcp(listener.local_addr()?.to_string())),
        }
    }

    /// Which way a call comes that this listener takes. Its kind says so,
    /// and never the address of the client.
    pub const fn came_from(&self) -> CameFrom {
        match self {
            Self::Unix(..) => CameFrom::Socket,
            Self::Tcp(_) => CameFrom::Network,
        }
    }

    /// Waits for one client and answers every line it sends, until it
    /// closes or says nothing for the time of the timeout. `handle` is
    /// the API: it gives a response alone, or an answer with the hints for
    /// the Session that asked (`Api::answer`). An error is about this one
    /// client; the listener goes on.
    pub fn serve_next<A: Into<Answer>>(
        &self,
        mut handle: impl FnMut(&Request, &Credentials) -> A,
    ) -> io::Result<()> {
        let stream: Box<dyn Stream> = match self {
            Self::Unix(listener, _) => Box::new(listener.accept()?.0),
            Self::Tcp(listener) => Box::new(listener.accept()?.0),
        };
        stream.timeout(DEFAULT_TIMEOUT)?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        let from = self.came_from();
        loop {
            line.clear();
            if stream.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let answer = answer_line(line.trim_end(), |request: &Request, who: &Credentials| {
                let token = who.token.clone();
                handle(request, &Credentials { token, from })
            });
            let out = stream.get_mut();
            out.write_all(answer.as_bytes())?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
}

/// The longest line a client may send. A longer one ends the connection:
/// no request of the API comes near it but one that brings old beads, and
/// the client measures that one before it sends it.
pub const MAX_LINE: u64 = 4 * 1024 * 1024;

/// One client that connected, not yet listened to.
pub struct Client(Box<dyn Stream + Send>);

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Client")
    }
}

impl Listener {
    /// Waits for the next client and gives it back without reading from
    /// it, so that whoever listens can hand it to somebody else and wait
    /// for the next at once.
    pub fn accept(&self) -> io::Result<Client> {
        let stream: Box<dyn Stream + Send> = match self {
            Self::Unix(listener, _) => Box::new(listener.accept()?.0),
            Self::Tcp(listener) => Box::new(listener.accept()?.0),
        };
        stream.timeout(DEFAULT_TIMEOUT)?;
        Ok(Client(stream))
    }
}

impl Client {
    /// Answers the lines of this client, one after the other, until it
    /// closes, says nothing for too long, sends a line longer than
    /// [`MAX_LINE`], or `answer` has none to give.
    pub fn serve(self, mut answer: impl FnMut(&str) -> Option<String>) -> io::Result<()> {
        let mut stream = BufReader::new(self.0);
        let mut line = String::new();
        loop {
            line.clear();
            let read = (&mut stream).take(MAX_LINE + 1).read_line(&mut line)?;
            if read == 0 {
                return Ok(());
            }
            if !line.ends_with('\n') && read as u64 > MAX_LINE {
                let message = "the line of the client is too long";
                return Err(io::Error::new(io::ErrorKind::InvalidData, message));
            }
            let Some(answer) = answer(line.trim_end()) else {
                return Ok(());
            };
            let out = stream.get_mut();
            out.write_all(answer.as_bytes())?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Self::Unix(_, path) = self {
            let _ = fs::remove_file(path);
        }
    }
}
