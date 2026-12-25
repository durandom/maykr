//! The Bell facade: what rings the Slayer when something waits for them
//! and they are not looking.
//!
//! A bell only tells. No answer comes back through it: what waits lies in
//! the Inbox, and is answered there.

use thiserror::Error;

/// What the Slayer gets to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ring {
    /// One line: what a phone shows first.
    pub title: String,
    pub text: String,
}

/// Why a ring did not arrive. Both are written into the log and into the
/// Inbox: neither repeats what was to be said, nor what the channel is
/// configured with.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BellError {
    /// The channel gave no answer. Whether the ring arrived is not known.
    #[error("the channel gave no answer: {reason}")]
    Unreachable { reason: String },

    /// The channel answered that it does not take the ring.
    #[error("the channel did not take the ring: {reason}")]
    Refused { reason: String },
}

/// The Bell facade. See the head of this file.
///
/// It can be handed to another thread: a channel that does not answer must
/// not hold up whoever waits for it.
pub trait Bell: Send {
    /// The channel, by a name that may stand in a log.
    fn channel(&self) -> String;

    /// Rings once. When it comes back well, the channel has taken the
    /// ring. It comes back whatever the channel does: how long that may
    /// take is the adapter's to say.
    fn ring(&mut self, ring: &Ring) -> Result<(), BellError>;
}
