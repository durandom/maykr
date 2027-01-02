//! Sketch: a bead as a thread of messages, and the line that writes to one seat.

use maykr_core::{BeadId, SeatAddress};

use crate::onboard::Typed;

#[derive(Debug, Clone)]
pub struct Chat {
    pub draft: Typed,
    /// The mission it is about.
    pub of: Option<BeadId>,
    /// The keys go into the line.
    pub writing: bool,
    /// Whom the Slayer chose. `None`: whoever hears it by itself.
    pub to: Option<SeatAddress>,
    /// What was sent and is not answered by the daemon yet.
    pub sending: Option<String>,
    /// The end of the thread stays on the screen.
    pub stick: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            draft: Typed::of(""),
            of: None,
            writing: false,
            to: None,
            sending: None,
            stick: true,
        }
    }
}
