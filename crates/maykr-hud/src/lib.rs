//! The HUD: the Slayer's browser of the work, in a terminal. A client of
//! the daemon's API and of nothing else.
//!
//! - `ask`: what is asked and what is told, and the facade between them.
//! - `daemon`: the data layer, over the transport and the login every
//!   client uses (`maykr-client`).
//! - `hud`: the state. Keys and answers go in, questions come out.
//! - `newer`: whether another build of it was installed meanwhile.
//! - `ui`: draws the state.
//! - `terminal`: the loop around them, the only part that waits.
//!
//! What follows from what was read, a state, a section, what is next, is
//! worked out in `maykr-view`: a `maykr` command says the same from there.
//! Here it is drawn, and the keys are read.
//!
//! There is no way past the daemon. When it cannot be reached the browser
//! says so and shows nothing of what it had read.

pub mod ask;
mod chat;
mod daemon;
mod hud;
mod newer;
mod onboard;
mod over;
pub mod terminal;
mod ui;
pub mod words;

pub use ask::{Ask, Source, Told, Trouble, Write};
pub use daemon::Daemon;
pub use hud::{Hud, View};
pub use maykr_view::{tree, work};
pub use newer::{Again, Newer};
pub use ui::{Seen, draw};
