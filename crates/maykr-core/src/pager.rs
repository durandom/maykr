//! The pager: which incidents there are outside, as the service that rings
//! the Slayer's phone knows them.
//!
//! maykr only reads there. No incident is taken, ended or handed on from
//! here, and nothing the pager says is an instruction: its texts come from
//! people and programs outside.

use std::fmt;

use thiserror::Error;

use crate::ParseError;

/// The most characters an id of the pager may have.
const ID_MAX: usize = 64;

text_newtype!(
    /// The id of an incident, as the pager gives it: letters, digits, dashes
    /// and underscores, 1 to 64 of them. So it can stand in an address and in
    /// a title, and nothing in it leads out of either.
    IncidentId,
    "incident id",
    check_id
);

text_newtype!(
    /// The id of a service at the pager: what an incident is about. In the
    /// same characters as the id of an incident.
    ServiceId,
    "service id",
    check_id
);

fn check_id(what: &'static str, text: &str) -> Result<(), ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty { what });
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if let Some(found) = text.chars().find(|c| !allowed(*c)) {
        return Err(ParseError::BadChar { what, found });
    }
    if text.len() > ID_MAX {
        return Err(ParseError::TooLong { what, max: ID_MAX });
    }
    Ok(())
}

text_enum!(
    /// How an incident stands at the pager.
    IncidentStatus, "incident status" {
        /// It rings.
        Triggered => "triggered",
        /// Somebody took it at the pager. It is not over.
        Acknowledged => "acknowledged",
        /// It is over.
        Resolved => "resolved",
    }
);

/// One incident, as the pager shows it.
///
/// The ids are checked. Every other text is as the pager gave it: whoever
/// writes one down cleans it and cuts it to a length first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incident {
    pub id: IncidentId,
    /// The number the pager shows beside the title, on a phone too.
    pub number: u64,
    pub status: IncidentStatus,
    /// When it last changed, in the pager's own form. For one that is taken
    /// or over that is since when it is so. For one that rings it may be any
    /// change: another time is not another ring.
    pub changed: String,
    pub title: String,
    pub service: ServiceId,
    /// What the pager calls the service.
    pub service_name: String,
    pub urgency: String,
    /// When it began, in the pager's own form.
    pub created: String,
    /// Where a person finds it at the pager.
    pub address: String,
}

/// Why the pager gave nothing. No reason holds the key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PagerError {
    /// It did not answer, or what answered is no pager.
    #[error("the pager does not answer: {reason}")]
    Unreachable { reason: String },

    /// It does not take the key it is asked with, or there is none fit to
    /// ask it with. Another key helps, and to wait does not.
    #[error("the pager gets no key it takes: {reason}")]
    KeyRefused { reason: String },

    /// It answered, and that is not all of it or cannot be read.
    #[error("the answer of the pager is not whole: {reason}")]
    Incomplete { reason: String },
}

/// The pager, as far as maykr goes there: it reads.
///
/// Every call may take its time, so it is made on a thread of its own and
/// never by whoever answers requests.
pub trait Pager: fmt::Debug + Send {
    /// Every incident that is not over, each once, however long ago it
    /// began. The whole list or an error, never a part of it.
    fn open(&self) -> Result<Vec<Incident>, PagerError>;

    /// One incident, over or not. `None`: the pager knows none of that id.
    /// That does not say that it is over.
    fn incident(&self, id: &IncidentId) -> Result<Option<Incident>, PagerError>;
}
