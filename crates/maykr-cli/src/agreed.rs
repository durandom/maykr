//! `maykr agreed`: marks that the Slayer agreed to a bead as it reads now. Two requests the daemon
//! has anyway: the bead is read, and a fingerprint of its texts is written on it. Texts that
//! change in between are not those that were read, and the mark does not fit them.

use std::collections::BTreeMap;

use maykr_api::{Envelope, Reply, Response, Transport, TransportError, Verb};
use maykr_core::agreed::{MARK, fingerprint};

pub const WORD: &str = "agreed";

/// Asks for the bead, as the envelope says, and writes the mark. What is asked last stays in the
/// envelope: it is what an answer that does not come is about.
pub fn mark(
    envelope: &mut Envelope,
    transport: &mut dyn Transport,
) -> Result<Response, TransportError> {
    let bead = match transport.call(envelope)? {
        Response::Done(Reply::Bead(bead)) => bead,
        other => return Ok(other),
    };
    let text = fingerprint(&bead.title, &bead.description, &bead.acceptance);
    envelope.request.verb = Verb::Update {
        bead: bead.id,
        title: None,
        description: None,
        acceptance: None,
        set: BTreeMap::from([(MARK.to_owned(), text)]),
        unset: Vec::new(),
    };
    transport.call(envelope)
}
