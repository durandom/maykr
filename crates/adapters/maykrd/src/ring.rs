//! `maykrd ring`: one ring by hand, to hear whether the bell rings.

use maykr_core::{Bell, Ring};
use maykr_daemon::Home;
use maykr_daemon::bell::BELL;

use crate::compose::bell;

/// Rings once with the program `bell.toml` names, whatever the time of the
/// day, and waits for its end. Run by the daemon's user on its host, it
/// goes the way the daemon's rings go. No daemon is asked and nothing is
/// written. Gives what to say when the program took the ring.
pub fn ring(home: &Home) -> Result<String, String> {
    let Some((_, mut bell)) = bell(home)? else {
        let path = home.config().join(BELL);
        return Err(format!(
            "{} is not there: it names the program that rings",
            path.display()
        ));
    };
    let ring = Ring {
        title: "maykr: a test ring".to_owned(),
        text: "Somebody ran `maykrd ring` on the daemon's host. No decision waits for you \
               because of it.\n"
            .to_owned(),
    };
    let channel = bell.channel();
    match bell.ring(&ring) {
        Ok(()) => Ok(format!(
            "{channel} took the ring. Whether a phone rang, only the phone says."
        )),
        Err(error) => Err(format!("no ring: {channel}: {error}")),
    }
}
