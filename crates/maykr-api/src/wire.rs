//! The wire: a request with its token as one line of JSON, the response as
//! another, and the Transport facade that carries them.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Answer, ApiError, Credentials, ErrorCode, Request, Response};

/// What goes over the wire for one call: the request, and the token the
/// client holds. There is no field for an actor or for the way the call
/// comes, and a line that has one is refused: a client never says who or
/// where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub request: Request,
}

/// Why a call got no response.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TransportError {
    /// The daemon could not be reached, or it went away before it answered.
    /// Whether the request was carried out is not known.
    #[error("the daemon cannot be reached: {reason}")]
    Unreachable { reason: String },

    /// The daemon took the request and did not answer in time. It may still
    /// be doing it, or have it before it.
    #[error("the daemon did not answer within {} s", .waited.as_secs())]
    NoAnswer { waited: Duration },

    /// What came back is not a response.
    #[error("the answer of the daemon cannot be read: {reason}")]
    Garbled { reason: String },
}

/// The Transport facade: carries one call to the daemon and brings the
/// response back. It reads neither.
pub trait Transport {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError>;

    /// The same call, with the hints the daemon added to its answer. A
    /// transport that carries none gives none; one that hands its calls
    /// to another transport hands this one on too, or the hints are lost
    /// (the Transport contract has a case for it).
    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        self.call(envelope).map(Answer::from)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        (**self).call(envelope)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        (**self).ask(envelope)
    }
}

/// The line a client sends. It holds no line break.
pub fn request_line(envelope: &Envelope) -> String {
    // A value of these types always has a JSON form.
    serde_json::to_string(envelope).unwrap_or_default()
}

/// The line the daemon answers a request line with: what `handle` gives,
/// a response alone or an answer with hints, or a refusal when the line
/// is not a request.
pub fn answer_line<A: Into<Answer>>(
    line: &str,
    handle: impl FnOnce(&Request, &Credentials) -> A,
) -> String {
    match read_line(line) {
        Ok((request, credentials)) => written(&handle(&request, &credentials).into()),
        Err(refused) => written(&Response::Refused(refused).into()),
    }
}

/// The request of a line and what came with it, or the refusal of a line
/// that is not a request. For a daemon that answers later (`written`).
/// A line does not say which way it came: whoever took it from its socket
/// sets `Credentials::from`, and until then it came over the network.
pub fn read_line(line: &str) -> Result<(Request, Credentials), ApiError> {
    let envelope: Envelope = serde_json::from_str(line).map_err(|error| {
        // The surfaces make their requests of the types here. One that was
        // open while maykr was installed is of the version before.
        let message = format!(
            "the request cannot be read: {error}. It may come from a program of another version \
             than this daemon: start it again, from the same install"
        );
        ApiError::new(ErrorCode::BadRequest, message)
    })?;
    let credentials = Credentials {
        token: envelope.token,
        ..Credentials::none()
    };
    Ok((envelope.request, credentials))
}

/// The line an answer goes over the wire as.
pub fn written(answer: &Answer) -> String {
    serde_json::to_string(answer).unwrap_or_default()
}

/// Reads the line the daemon answered with: the response and its hints.
pub fn answer_of(line: &str) -> Result<Answer, TransportError> {
    serde_json::from_str(line).map_err(|error| TransportError::Garbled {
        reason: error.to_string(),
    })
}

/// Reads the response of the line the daemon answered with.
pub fn response_of(line: &str) -> Result<Response, TransportError> {
    answer_of(line).map(|answer| answer.response)
}

/// A transport in memory: the call goes to a function, through the same
/// two lines of JSON a real transport carries.
pub struct InMemory<H> {
    handle: H,
}

impl<A: Into<Answer>, H: FnMut(&Request, &Credentials) -> A> InMemory<H> {
    pub fn new(handle: H) -> Self {
        Self { handle }
    }
}

impl<A: Into<Answer>, H: FnMut(&Request, &Credentials) -> A> Transport for InMemory<H> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        let line = request_line(envelope);
        answer_of(&answer_line(&line, &mut self.handle))
    }
}
