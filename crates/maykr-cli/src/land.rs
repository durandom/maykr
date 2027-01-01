//! `maykr land`: the one command that puts something on a main line.
//!
//! The daemon says what may land: the head the gate found green and the
//! base it was judged on. The command puts exactly that there, in the
//! session it runs in and with the login of its git, and then asks the
//! daemon what became of it. It decides nothing itself. It may be cut off
//! at any moment and run again: what is on the main line the daemon sees
//! there, and what is not it says again.

use maykr_api::{
    Answer, ApiError, Envelope, ErrorCode, Reply, Response, Transport, TransportError, Verb,
};
use maykr_client::Env;
use maykr_core::{BeadId, ForgeError, Lander, Landing, MayLand, NotLanded, Put};

use crate::toon::Toon;
use crate::{OK, Output, args};

/// The words of the command.
pub const LAND: [&str; 1] = ["land"];

/// What is said when the main line moved while the command was at it.
const MOVED: &str = "the main line moved just now, and nothing landed on it";

/// Runs the CLI once, as [`crate::run`] does. What the daemon says may land
/// is put on the main line by `lander`.
pub fn run(
    args: &[String],
    env: &Env,
    transport: &mut dyn Transport,
    lander: &mut dyn Lander,
) -> Output {
    let mut hands = Hands {
        inner: transport,
        lander,
        pushed: None,
    };
    let mut output = crate::run(args, env, &mut hands);
    if let Some(pushed) = hands.pushed {
        let json = args.iter().any(|arg| arg == "--json");
        output.stdout = pushed.said(json);
        output.code = OK;
    }
    output
}

/// Whether a command line is this command.
pub fn is(args: &[String]) -> bool {
    args::names(args, &LAND)
}

/// It is on the main line, and the daemon has not seen it there yet.
struct Pushed {
    may: MayLand,
    /// What the daemon said in place of that.
    unseen: String,
}

impl Pushed {
    fn said(&self, json: bool) -> String {
        let MayLand {
            bead, head, branch, ..
        } = &self.may;
        if json {
            let line = serde_json::json!({
                "type": "landing",
                "bead": bead,
                "landing": { "state": "pushed", "head": head, "unseen": self.unseen },
            });
            return format!("{line}\n");
        }
        let mut out = Toon::new();
        out.text(0, "landing", format!("put on {branch}"))
            .text(0, "bead", bead)
            .text(0, "head", head)
            .text(0, "not_seen_yet", &self.unseen);
        out.help(&[
            "The daemon sees it at the remote by itself and closes the bead then, unless a newer head waits: nothing is left to do"
                .to_owned(),
            format!("Run `maykr land {bead}` again to see whether it has: it lands nothing twice"),
        ]);
        out.finish()
    }
}

/// A transport that does what the daemon says may be done, before the
/// answer goes on to who asked.
struct Hands<'a> {
    inner: &'a mut dyn Transport,
    lander: &'a mut dyn Lander,
    pushed: Option<Pushed>,
}

impl Transport for Hands<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        let mut answer = self.inner.ask(envelope)?;
        if let Response::Done(Reply::Landing { bead, landing }) = &answer.response {
            let response = match landing {
                Landing::May(may) => Some(self.land(envelope, &may.clone())),
                Landing::Waits { why, .. } => Some(not_landed(bead, why)),
                Landing::Landed { .. } => None,
            };
            answer.response = response.unwrap_or(answer.response);
        }
        Ok(answer)
    }
}

impl Hands<'_> {
    /// Puts on the main line what may land, and asks what became of it.
    fn land(&mut self, asked: &Envelope, may: &MayLand) -> Response {
        let inner = &mut *self.inner;
        let mut taken_back = None;
        // Right before the push: a hold, a newer head or an end of the
        // session counts until then.
        let mut still = || {
            taken_back = no_more(inner.call(asked), may);
            taken_back.is_none()
        };
        let put = self.lander.land(may, &mut still);
        let failed = |refused, reason| NotLanded {
            head: may.head.clone(),
            refused,
            reason,
        };
        let failed = match &put {
            Ok(Put::Done) => None,
            Ok(Put::Moved) => taken_back.map(|why| failed(false, why)),
            Ok(Put::Refused { reason }) => Some(failed(true, reason.clone())),
            Err(ForgeError::Unavailable { reason }) => Some(failed(false, reason.clone())),
            Err(error) => Some(failed(false, error.to_string())),
        };
        let mut told = asked.clone();
        told.request.verb = Verb::Land {
            bead: may.bead.clone(),
            failed: failed.clone(),
        };
        let now = match self.inner.call(&told) {
            Ok(
                done @ Response::Done(Reply::Landing {
                    landing: Landing::Landed { .. },
                    ..
                }),
            ) => {
                return done;
            }
            Ok(Response::Done(Reply::Landing {
                landing: Landing::Waits { why, .. },
                ..
            })) => Err(why),
            Ok(Response::Done(_)) => Ok(()),
            Ok(Response::Refused(error)) if put == Ok(Put::Moved) => {
                return Response::Refused(error);
            }
            Ok(Response::Refused(error)) => Err(error.message),
            Err(error) => Err(error.to_string()),
        };
        if put == Ok(Put::Done) {
            let unseen = now.err();
            self.pushed = Some(Pushed {
                may: may.clone(),
                unseen: unseen.unwrap_or_else(|| "it does not see it there yet".to_owned()),
            });
            // `run` says this one itself.
            return not_landed(&may.bead, "");
        }
        let why = match (failed, now) {
            (Some(failed), Ok(())) => failed.reason,
            (Some(failed), Err(why)) if failed.reason.contains(&why) => failed.reason,
            (Some(failed), Err(why)) if why.contains(&failed.reason) => why,
            (Some(failed), Err(why)) => format!("{}; the daemon says: {why}", failed.reason),
            (None, Ok(())) => MOVED.to_owned(),
            (None, Err(why)) => why,
        };
        not_landed(&may.bead, &why)
    }
}

/// Why what was allowed is not any more, by what the daemon said to the
/// question right before the push. `None`: it still is.
fn no_more(again: Result<Response, TransportError>, may: &MayLand) -> Option<String> {
    let why = match again {
        Ok(Response::Done(Reply::Landing { landing, .. })) => match landing {
            Landing::May(now) if now == *may => return None,
            Landing::Waits { why, .. } => why,
            Landing::May(_) | Landing::Landed { .. } => "something else may land now".to_owned(),
        },
        Ok(Response::Done(_)) => "the daemon answered something else".to_owned(),
        Ok(Response::Refused(error)) => error.message,
        Err(error) => error.to_string(),
    };
    Some(format!("nothing was pushed: {why}"))
}

fn not_landed(bead: &BeadId, why: &str) -> Response {
    let message = format!("{bead} has not landed: {why}");
    Response::Refused(ApiError::new(ErrorCode::NotLanded, message))
}
