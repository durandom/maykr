//! Old beads that are too many for one request go to the daemon in pieces,
//! one request after the other (`maykr_core::pieces` cuts them).
//!
//! Each is the request it would be with fewer beads, and the daemon keeps
//! nothing in between. So a stop anywhere leaves whole pieces, and the same
//! command again finds them there and brings the rest. The last request has
//! no beads: it has the tracker told what came of all of them.

use maykr_api::{AdoptedView, Envelope, Part, Reply, Response, Transport, TransportError, Verb};
use maykr_core::{Backlog, LeftOut, OldBead, ProjectKey};

use crate::adopt::WORDS;

/// The requests of one adoption. The first is in the hands of whoever sends
/// it: it may add the Project, too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces {
    pub(crate) project: ProjectKey,
    /// The pieces behind the first one.
    pub(crate) rest: Vec<Vec<OldBead>>,
    pub(crate) left_out: Vec<LeftOut>,
    /// How many old beads there are, the ones of the first piece included.
    pub(crate) beads: usize,
    /// The words that name where they are from, for the command that brings
    /// the rest after a stop.
    pub(crate) from: String,
}

/// What came of sending them.
pub(crate) struct Sent {
    /// The last answer, or the one of all of them when it went well.
    pub answer: Result<Response, TransportError>,
    /// How far it was when it stopped, and what to do then.
    pub stopped: Option<Stopped>,
}

pub(crate) struct Stopped {
    pub far: String,
    pub next: String,
}

impl Pieces {
    /// Sends the request in the envelope and then the rest. `tell` hears
    /// after each piece how far it is. The envelope holds the last request
    /// that was sent.
    pub(crate) fn send(
        self,
        envelope: &mut Envelope,
        transport: &mut dyn Transport,
        tell: &mut dyn FnMut(&str),
    ) -> Sent {
        let pieces = self.rest.len() + 1;
        let adds = matches!(envelope.request.verb, Verb::ProjectDeclare { .. });
        let mut sum = AdoptedView::default();
        let mut sent = 0;
        // The answer to a request that adds the Project says more than what
        // came of its old beads.
        let mut declared = None;
        let mut rest = self.rest.into_iter();
        let far = |piece: usize, sum: &AdoptedView| {
            let there = sum.came().saturating_add(sum.there);
            let of = format!("{there} of {} old beads", self.beads);
            let project = match adds && piece > 1 {
                true => format!("project {} is there, ", self.project),
                false => String::new(),
            };
            if piece > pieces {
                format!(
                    "{project}all {pieces} pieces came over, {of}, but the tracker was not told"
                )
            } else {
                format!("{project}{of} came over, and then piece {piece} of {pieces} failed")
            }
        };
        loop {
            let piece = sent + 1;
            let answer = transport.call(envelope);
            let adopted = match &answer {
                Ok(Response::Done(Reply::ProjectAdopted { adopted, .. })) => adopted.clone(),
                Ok(Response::Done(Reply::ProjectDeclared {
                    adopted: Some(adopted),
                    ..
                })) => {
                    declared = answer.as_ref().ok().cloned();
                    adopted.clone()
                }
                _ => {
                    let stopped = Stopped {
                        far: far(piece, &sum),
                        next: again(&self.project, &self.from, adds && piece == 1),
                    };
                    let stopped = Some(stopped);
                    return Sent { answer, stopped };
                }
            };
            sum = sum.and(adopted);
            sent = piece;
            if sent > pieces {
                break;
            }
            let there = sum.came().saturating_add(sum.there);
            tell(&format!(
                "adopt: piece {piece} of {pieces} is done, {there} of {} old beads are there",
                self.beads
            ));
            let (beads, left_out, part) = match rest.next() {
                Some(beads) => (beads, Vec::new(), Part::Piece),
                None => {
                    let before = sum.clone();
                    let last = Part::Last { before };
                    (Vec::new(), self.left_out.clone(), last)
                }
            };
            envelope.request.verb = Verb::ProjectAdopt {
                project: self.project.clone(),
                backlog: Backlog { beads, left_out },
                part,
            };
        }
        let reply = match declared {
            Some(Response::Done(Reply::ProjectDeclared {
                project,
                created,
                tracker,
                files,
                ..
            })) => Reply::ProjectDeclared {
                project,
                created,
                tracker,
                files,
                adopted: Some(sum),
                left_out: self.left_out,
            },
            _ => Reply::ProjectAdopted {
                project: self.project,
                adopted: sum,
                left_out: self.left_out,
            },
        };
        Sent {
            answer: Ok(Response::Done(reply)),
            stopped: None,
        }
    }
}

/// The next step after a stop.
fn again(project: &ProjectKey, from: &str, adds: bool) -> String {
    let words = WORDS.join(" ");
    let run = format!("`maykr {words} {project} {from} --apply`");
    match adds {
        // Whether the Project was added is in the error.
        true => format!("When the Project is there, {run} brings its old beads"),
        false => {
            format!("{run} brings the rest, after what the error asks for: no bead comes twice")
        }
    }
}
