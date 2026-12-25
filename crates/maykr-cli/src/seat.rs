//! `maykr seat take` and `maykr seat leave`: a seat the Slayer takes by
//! hand, for a session he opened himself in a terminal of the mux.
//!
//! The take is the Slayer's wherever it is typed: it goes with the login
//! of the device, in a terminal a seat was taken in too. What the daemon
//! answers holds the token of the session in the seat. It is kept in the
//! file of the terminal (`maykr_client::seat`) and shown nowhere. From
//! then on every command of that terminal goes with it and none with the
//! login, until `maykr seat leave` removes the file, whatever the daemon
//! says to it.

use maykr_api::TerminalClaim;
use maykr_core::ProjectKey;

use crate::{Env, onboard};

/// The two words of the take: the binary looks for them before it asks
/// what only a take needs.
pub const TAKE: [&str; 2] = ["seat", "take"];

/// The two words that have the daemon open a session for the seat. That
/// one needs no terminal and keeps no token: the daemon starts the session
/// and hands it its token itself.
pub const OPEN: [&str; 2] = ["seat", "open"];

/// What differs in a seat taken by hand from one the daemon fills: said
/// once, when it is taken, after what the role is told.
pub const BY_HAND: [&str; 4] = [
    "The Slayer started this session, not the daemon: it ends when its terminal closes, and the seat is given back then",
    "`maykr brief` lists the summons that wait, `maykr brief <summon>` fetches one; a report finishes what was fetched and ends neither this session nor the seat",
    "The daemon types a line into this terminal when something waits for the seat, and only while its input is empty",
    "No tool is fenced here as in a session of the daemon: keep to what the role may do",
];

/// What the command says of the terminal it runs in: the name its
/// environment has for it, and the processes above. The daemon asks the
/// mux whether that is so. `None`: the command was told of no terminal.
pub fn claim(env: &Env) -> Option<TerminalClaim> {
    Some(TerminalClaim {
        name: env.terminal()?.to_owned(),
        under: env.above().to_vec(),
    })
}

/// The Project a seat is taken in when none is named: the one of the
/// checkout the command runs in, as far as the checkout says.
pub fn project(env: &Env) -> Option<ProjectKey> {
    onboard::key_of(env.checkout()?)
}

/// What leaving says when the daemon did not say that the seat is given
/// back: the file of the terminal is gone all the same.
pub const REMOVED: &str = "The token of the seat was removed from this terminal all the same: its \
                           commands are the Slayer's again";

/// What leaving says in a terminal whose file could not be used: the
/// daemon was asked nothing, for the call would not have been the seat's.
pub fn left_unasked() -> String {
    format!(
        "{REMOVED}; the daemon was not asked, and the seat stays taken there: run `maykr seat \
         leave` again to give it back"
    )
}

/// The two ways on in a terminal whose seat cannot be used any more.
pub fn ways_on(run: impl Fn(&str, &str) -> String) -> [String; 2] {
    [
        run("seat take", "to take the seat again from this terminal"),
        run(
            "seat leave",
            "to make the commands of this terminal the Slayer's again",
        ),
    ]
}
