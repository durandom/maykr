//! The wire: a request with its token as one line of JSON, the response as
//! another, and the Transport facade that carries them.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ApiError, Credentials, ErrorCode, Request, Response};

/// What goes over the wire for one call: the request, and the token the
/// client holds. There is no field for an actor, and a line that has one is
/// refused: a client never says who it is.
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

    /// What came back is not a response.
    #[error("the answer of the daemon cannot be read: {reason}")]
    Garbled { reason: String },
}

/// The Transport facade: carries one call to the daemon and brings the
/// response back. It reads neither.
pub trait Transport {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError>;
}

/// The line a client sends. It holds no line break.
pub fn request_line(envelope: &Envelope) -> String {
    // A value of these types always has a JSON form.
    serde_json::to_string(envelope).unwrap_or_default()
}

/// The line the daemon answers a request line with: the response of
/// `handle`, or a refusal when the line is not a request.
pub fn answer_line(line: &str, handle: impl FnOnce(&Request, &Credentials) -> Response) -> String {
    let response = match serde_json::from_str::<Envelope>(line) {
        Ok(envelope) => {
            let credentials = Credentials {
                token: envelope.token,
            };
            handle(&envelope.request, &credentials)
        }
        Err(error) => {
            let message = format!("the request cannot be read: {error}");
            Response::Refused(ApiError::new(ErrorCode::BadRequest, message))
        }
    };
    serde_json::to_string(&response).unwrap_or_default()
}

/// Reads the line the daemon answered with.
pub fn response_of(line: &str) -> Result<Response, TransportError> {
    serde_json::from_str(line).map_err(|error| TransportError::Garbled {
        reason: error.to_string(),
    })
}

/// A transport in memory: the call goes to a function, through the same
/// two lines of JSON a real transport carries.
pub struct InMemory<H> {
    handle: H,
}

impl<H: FnMut(&Request, &Credentials) -> Response> InMemory<H> {
    pub fn new(handle: H) -> Self {
        Self { handle }
    }
}

impl<H: FnMut(&Request, &Credentials) -> Response> Transport for InMemory<H> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        let line = request_line(envelope);
        response_of(&answer_line(&line, &mut self.handle))
    }
}
