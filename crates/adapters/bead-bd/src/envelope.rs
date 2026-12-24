//! What rides on every write: who made it, when, and for a comment to whom.
//!
//! `bd` stamps its own clock on a change and knows one free text per
//! write, the actor. The facade hands in the time and an actor that may
//! carry a session, and a comment may name an addressee. So the actor the
//! tool is given is an envelope, and it comes back with every record of
//! the journal and with every comment:
//!
//! ```text
//! at=1798000001000 by=slayer
//! at=1798000001000 by=maykrd
//! at=1798000001000 by=sentinel@maykr/maykr-12 session=s-7 to=uac@maykr
//! ```
//!
//! The words are separated by one blank. None of the values can hold one:
//! a seat address and a session id are made of slugs and tokens.

use maykr_core::{Actor, SeatAddress, Timestamp};

/// The longest actor `bd` stores, in bytes.
pub(crate) const LIMIT: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Envelope {
    pub at: Timestamp,
    pub by: Actor,
    /// The seat a comment is addressed to.
    pub to: Option<SeatAddress>,
}

impl Envelope {
    pub fn new(by: &Actor, at: Timestamp) -> Self {
        Self {
            at,
            by: by.clone(),
            to: None,
        }
    }

    pub fn to(mut self, to: Option<&SeatAddress>) -> Self {
        self.to = to.cloned();
        self
    }

    /// The text the tool is given as its actor. Fails when it is longer
    /// than the tool stores.
    pub fn text(&self) -> Result<String, String> {
        let mut text = format!("at={} by=", self.at.unix_millis());
        match &self.by {
            Actor::Slayer => text.push_str("slayer"),
            Actor::Daemon => text.push_str("maykrd"),
            Actor::Seat { seat, session } => {
                text.push_str(&seat.to_string());
                if let Some(session) = session {
                    text.push_str(&format!(" session={session}"));
                }
            }
        }
        if let Some(to) = &self.to {
            text.push_str(&format!(" to={to}"));
        }
        if text.len() > LIMIT {
            return Err(format!(
                "the tool stores an actor of at most {LIMIT} bytes, and {text:?} has {}",
                text.len()
            ));
        }
        Ok(text)
    }

    /// Reads an envelope back. Anything else is not a write of maykr's.
    pub fn parse(text: &str) -> Option<Self> {
        let (mut at, mut by, mut session, mut to) = (None, None, None, None);
        for word in text.split(' ') {
            let (key, value) = word.split_once('=')?;
            let slot = match key {
                "at" => &mut at,
                "by" => &mut by,
                "session" => &mut session,
                "to" => &mut to,
                _ => return None,
            };
            if slot.replace(value).is_some() {
                return None;
            }
        }
        let at = Timestamp::from_unix_millis(at?.parse().ok()?);
        let by = match (by?, session) {
            ("slayer", None) => Actor::Slayer,
            ("maykrd", None) => Actor::Daemon,
            (seat, session) => Actor::Seat {
                seat: seat.parse().ok()?,
                session: session.map(str::parse).transpose().ok()?,
            },
        };
        let to = to.map(str::parse).transpose().ok()?;
        Some(Self { at, by, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(text: &str) -> SeatAddress {
        text.parse().expect("a seat address")
    }

    fn at(millis: u64) -> Timestamp {
        Timestamp::from_unix_millis(millis)
    }

    #[test]
    fn an_envelope_reads_back_as_it_was_written() {
        let in_session = Actor::Seat {
            seat: seat("sentinel@maykr/maykr-12"),
            session: Some("s-7".parse().unwrap()),
        };
        let plain = Actor::Seat {
            seat: seat("uac@maykr"),
            session: None,
        };
        let cases = [
            (Envelope::new(&Actor::Slayer, at(0)), "at=0 by=slayer"),
            (
                Envelope::new(&Actor::Daemon, at(1_798_000_001_000)),
                "at=1798000001000 by=maykrd",
            ),
            (Envelope::new(&plain, at(7)), "at=7 by=uac@maykr"),
            (
                Envelope::new(&in_session, at(u64::MAX)).to(Some(&seat("uac@maykr"))),
                "at=18446744073709551615 by=sentinel@maykr/maykr-12 session=s-7 to=uac@maykr",
            ),
            (
                Envelope::new(&Actor::Slayer, at(3)).to(Some(&seat("pm@maykr"))),
                "at=3 by=slayer to=pm@maykr",
            ),
        ];
        for (envelope, text) in cases {
            assert_eq!(envelope.text().as_deref(), Ok(text));
            assert_eq!(Envelope::parse(text), Some(envelope));
        }
    }

    #[test]
    fn a_session_id_with_marks_of_its_own_reads_back() {
        let odd = Actor::Seat {
            seat: seat("sentinel@maykr/maykr-g9i.1"),
            session: Some("to=x=session=y".parse().unwrap()),
        };
        let envelope = Envelope::new(&odd, at(5));

        assert_eq!(Envelope::parse(&envelope.text().unwrap()), Some(envelope));
    }

    #[test]
    fn what_maykr_did_not_write_is_no_envelope() {
        for text in [
            "",
            "mhild",
            "slayer",
            "by=slayer",
            "at=1",
            "at=x by=slayer",
            "at=1 by=slayer by=maykrd",
            "at=1 by=slayer session=s-1",
            "at=1 by=nobody",
            "at=1 by=slayer extra=1",
            "at=1  by=slayer",
            "at=1 by=slayer to=nowhere",
        ] {
            assert_eq!(Envelope::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn an_envelope_longer_than_the_tool_stores_is_refused() {
        let long = Actor::Seat {
            seat: seat("sentinel@maykr/maykr-12"),
            session: Some("s".repeat(250).parse().unwrap()),
        };
        let refused = Envelope::new(&long, at(1)).text();

        assert!(refused.unwrap_err().contains("at most 255 bytes"));
    }
}
