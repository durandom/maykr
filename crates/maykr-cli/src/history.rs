//! What `maykr history` takes for an actor and for a time.

use maykr_api::Since;
use maykr_core::{Actor, Timestamp};
use maykr_daemon::parse_utc;

/// Whose changes are looked for: an actor as it is printed. A seat stands
/// for every session of it.
pub fn who(text: &str) -> Result<Actor, String> {
    let mut named = [Actor::Slayer, Actor::Daemon].into_iter();
    if let Some(actor) = named.find(|actor| actor.to_string() == text) {
        return Ok(actor);
    }
    let Ok(seat) = text.parse() else {
        return Err(format!(
            "--who is slayer, maykrd or a seat like uac@maykr, got {text:?}"
        ));
    };
    let session = None;
    Ok(Actor::Seat { seat, session })
}

/// From when on: so long ago, or a moment as it is printed.
pub fn since(text: &str) -> Result<Since, String> {
    if let Some(millis) = span(text) {
        return Ok(Since::Span { millis });
    }
    if let Some(millis) = parse_utc(text) {
        let at = Timestamp::from_unix_millis(millis);
        return Ok(Since::Moment { at });
    }
    Err(format!(
        "--since is a span like 30m, 2h or 7d, or a time in UTC like 2026-12-23T04:26:40Z, got \
         {text:?}"
    ))
}

/// The milliseconds of `45s`, `30m`, `2h` or `7d`, the units a span is
/// printed in.
fn span(text: &str) -> Option<u64> {
    let (number, unit) = text.split_at_checked(text.len().checked_sub(1)?)?;
    let seconds: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return None,
    };
    // Digits alone: a number would read with a sign in front of it.
    if !number.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    number.parse::<u64>().ok()?.checked_mul(seconds * 1000)
}
