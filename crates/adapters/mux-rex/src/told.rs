//! What rex says about a session by itself, in maykr's words: the status its
//! program reports, and whether anybody can look at it.
//!
//! A program reports its status to the terminal it runs in with the Program
//! Status Protocol (OSC 7501); rex keeps the report as a record of the
//! terminal and hands it out with the time of the report. A terminal holds
//! one record per id; the one without an id (the root record) is the
//! program's own, and the only one read here.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maykr_core::{Attached, BlockedOn, ProgramStatus, Told};
use serde::Deserialize;

/// One record of a terminal's `program_status`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Record {
    #[serde(default)]
    id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    kind: String,
    updated_at: Option<String>,
}

/// One client attached to the session of rex a terminal is in.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Client {
    /// What sort of program it is: `app`, `cli`, `agent` or `other`; left
    /// out by a client that did not say.
    kind: Option<String>,
}

/// The status of the program, from the records of its terminal. `now` is
/// the daemon's clock: the age of a report is measured against it.
pub(crate) fn status(records: &[Record], now: SystemTime) -> Told<ProgramStatus> {
    let Some(root) = records.iter().find(|record| record.id.is_empty()) else {
        return Told::by_nobody(ProgramStatus::Unknown);
    };
    let status = match root.state.as_str() {
        "working" => ProgramStatus::Working,
        "idle" => ProgramStatus::Idle,
        "done" => ProgramStatus::Done,
        "error" => ProgramStatus::Error,
        "blocked" => ProgramStatus::Blocked(match root.kind.as_str() {
            "permission" => BlockedOn::Permission,
            "question" => BlockedOn::Question,
            "auth" => BlockedOn::Login,
            _ => BlockedOn::Unsaid,
        }),
        // A state of a newer protocol: not one to guess at.
        _ => return Told::by_nobody(ProgramStatus::Unknown),
    };
    let at = root.updated_at.as_deref();
    // The moment, and not the text: rex writes it with the offset of its
    // host, and that changes twice a year.
    let stamp = at.and_then(since_epoch).map(|at| at.as_nanos().to_string());
    Told::by_tool(status, age(at, now)).stamped(stamp)
}

/// Whether a human looks at the session, from the clients attached to the
/// session of rex its terminal is in.
///
/// A person looks through an app. But an app is attached to every session
/// of its server, the one it shows and all the others, and rex has no word
/// for what an app shows: with an app among the clients nobody can tell. So
/// this never says yes. With scripts only, nobody looks, and rex says so:
/// it hides command line clients itself when it lists who is connected, and
/// every call of this adapter is one. A client of a sort this adapter does
/// not know, or one that did not say what it is, may be a person's:
/// unknown too.
pub(crate) fn attached(clients: &[Client]) -> Told<Attached> {
    let sort = |client: &Client| client.kind.clone().unwrap_or_default();
    let scripts = |client: &Client| matches!(sort(client).as_str(), "cli" | "agent");
    if clients.iter().all(scripts) {
        // Since when nobody looks, rex does not say.
        Told::by_tool(Attached::No, None)
    } else {
        Told::by_nobody(Attached::Unknown)
    }
}

/// How long ago `at` was, a time as rex writes it. Nothing when it cannot
/// be read; zero when it lies ahead, as with a clock on another host that
/// runs fast.
fn age(at: Option<&str>, now: SystemTime) -> Option<Duration> {
    let at = UNIX_EPOCH + since_epoch(at?)?;
    Some(now.duration_since(at).unwrap_or(Duration::ZERO))
}

/// A time of RFC 3339 (`2026-12-23T23:20:19.636314+01:00`, or with `Z`), as
/// the time since 1970 in UTC. Nothing for a text that is not one, and for
/// a time before 1970.
fn since_epoch(text: &str) -> Option<Duration> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || !text.is_ascii() {
        return None;
    }
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<u64>().ok();
    let marks = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
    if marks.iter().any(|(at, mark)| bytes[*at] != *mark)
        || !matches!(bytes[10], b'T' | b't' | b' ')
    {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let mut rest = &text[19..];
    let mut nanos = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let padded = format!("{:0<9}", &fraction[..digits.min(9)]);
        nanos = padded.parse::<u32>().ok()?;
        rest = &fraction[digits..];
    }
    // The offset says how far the written time is ahead of UTC.
    let ahead = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            if rest.len() != 6 || rest.as_bytes()[3] != b':' {
                return None;
            }
            let hours: i64 = rest[1..3].parse().ok()?;
            let minutes: i64 = rest[4..6].parse().ok()?;
            sign * (hours * 3600 + minutes * 60)
        }
    };
    // Days since 1970-01-01 (the civil calendar, after Howard Hinnant).
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted / 400;
    let year_of_era = shifted - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = (era * 146_097 + day_of_era).checked_sub(719_468)?;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second;
    let seconds = i64::try_from(seconds).ok()? - ahead;
    Some(Duration::new(u64::try_from(seconds).ok()?, nanos))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(json: &str) -> Vec<Record> {
        serde_json::from_str(json).expect("records")
    }

    fn clients(json: &str) -> Vec<Client> {
        serde_json::from_str(json).expect("clients")
    }

    /// 2026-12-23T22:20:30Z.
    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_798_064_430)
    }

    #[test]
    fn a_time_is_read_with_its_offset_and_its_fraction() {
        let secs = |text: &str| since_epoch(text).map(|at| at.as_secs());
        assert_eq!(secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(secs("2026-12-23T22:20:30Z"), Some(1_798_064_430));
        // The same moment, written an hour ahead and five and a half behind.
        assert_eq!(
            secs("2026-12-23T23:20:30.636314+01:00"),
            Some(1_798_064_430)
        );
        assert_eq!(secs("2026-12-23T16:50:30-05:30"), Some(1_798_064_430));
        // A leap day, and the day after February in a year without one.
        assert_eq!(secs("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(secs("2025-03-01T00:00:00Z"), Some(1_740_787_200));
        let fraction = since_epoch("2026-12-23T22:20:30.5Z").unwrap();
        assert_eq!(fraction.subsec_millis(), 500);
        let long = since_epoch("2026-12-23T22:20:30.1234567891234Z").unwrap();
        assert_eq!(long.subsec_nanos(), 123_456_789);
    }

    #[test]
    fn what_is_no_time_is_none() {
        for text in [
            "",
            "yesterday",
            "2026-12-23",
            "2026-12-23T22:20:30",
            "2026-12-23T22:20:30+0100",
            "2026-13-23T22:20:30Z",
            "2026-12-23T24:20:30Z",
            "2026-12-23T22:20:30.Z",
            "2026-12-23T22:20:30 UTC",
            "1969-12-31T23:59:59Z",
            "2026-12-23T22:20:30Zü",
        ] {
            assert_eq!(since_epoch(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_root_record_is_the_status_and_its_time_the_age() {
        let said = |state: &str| {
            let json = format!(
                r#"[{{"id":"build","state":"error"}},
                    {{"state":{state},"app":"x","updated_at":"2026-12-23T23:20:00+01:00"}}]"#
            );
            status(&records(&json), now())
        };
        let half_a_minute = Some(Duration::from_secs(30));
        let stamp = Some("1798064400000000000".to_owned());
        for (state, status) in [
            (r#""working""#, ProgramStatus::Working),
            (r#""idle""#, ProgramStatus::Idle),
            (r#""done""#, ProgramStatus::Done),
            (r#""error""#, ProgramStatus::Error),
            (
                r#""blocked","kind":"permission""#,
                ProgramStatus::Blocked(BlockedOn::Permission),
            ),
            (
                r#""blocked","kind":"question""#,
                ProgramStatus::Blocked(BlockedOn::Question),
            ),
            (
                r#""blocked","kind":"auth""#,
                ProgramStatus::Blocked(BlockedOn::Login),
            ),
            (
                r#""blocked","kind":"later""#,
                ProgramStatus::Blocked(BlockedOn::Unsaid),
            ),
            (r#""blocked""#, ProgramStatus::Blocked(BlockedOn::Unsaid)),
        ] {
            let wanted = Told::by_tool(status, half_a_minute).stamped(stamp.clone());
            assert_eq!(said(state), wanted, "{state}");
        }
    }

    #[test]
    fn a_report_is_known_by_its_own_time_whoever_looks_and_whenever() {
        let stamp = |at: &str, now: SystemTime| {
            let json = format!(r#"[{{"state":"idle","updated_at":"{at}"}}]"#);
            status(&records(&json), now).stamp
        };
        let first = stamp("2026-12-23T23:20:00.25+01:00", now());
        assert!(first.is_some());
        // Looked at later, and written with another offset: the same report.
        let later = now() + Duration::from_millis(60_007);
        assert_eq!(stamp("2026-12-23T23:20:00.25+01:00", later), first);
        assert_eq!(stamp("2026-12-23T22:20:00.250Z", later), first);
        assert_ne!(stamp("2026-12-23T22:20:00.251Z", later), first);
        // A time nobody can read names no report.
        assert_eq!(stamp("soon", now()), None);
    }

    #[test]
    fn no_root_record_and_a_state_nobody_knows_are_unknown() {
        let unknown = Told::by_nobody(ProgramStatus::Unknown);
        assert_eq!(status(&[], now()), unknown);
        // A record of a part of the program is not the program's.
        let part = records(r#"[{"id":"build/test","state":"working"}]"#);
        assert_eq!(status(&part, now()), unknown);
        let newer = records(r#"[{"state":"napping","updated_at":"2026-12-23T22:20:00Z"}]"#);
        assert_eq!(status(&newer, now()), unknown);
    }

    #[test]
    fn a_report_from_a_clock_that_runs_ahead_is_new_not_negative() {
        let ahead = records(r#"[{"state":"idle","updated_at":"2026-12-23T22:25:00Z"}]"#);
        let told = status(&ahead, now());
        assert_eq!(told.age, Some(Duration::ZERO));
        let unread = records(r#"[{"state":"idle","updated_at":"soon"}]"#);
        assert_eq!(status(&unread, now()).age, None);
    }

    #[test]
    fn an_open_app_may_show_any_session_so_nobody_can_tell() {
        let told = |json: &str| attached(&clients(json));
        // An app is attached to every session of its server, the one it
        // shows and all the others, and rex has no word for which that is.
        let unknown = Told::by_nobody(Attached::Unknown);
        assert_eq!(told(r#"[{"kind":"app"}]"#), unknown);
        let apps = r#"[{"kind":"cli"},
            {"kind":"app","since":"2026-12-23T22:20:20Z"},
            {"kind":"app","since":"2026-12-23T22:19:30Z"}]"#;
        assert_eq!(told(apps), unknown);
        // Nobody says it, so nothing says since when.
        assert_eq!(told(apps).age, None);
    }

    #[test]
    fn with_scripts_alone_nobody_looks_and_the_tool_says_so() {
        let told = |json: &str| attached(&clients(json));
        // Nobody at all, and only scripts: this adapter's own calls among them.
        assert_eq!(told("[]"), Told::by_tool(Attached::No, None));
        assert_eq!(
            told(r#"[{"kind":"cli"},{"kind":"agent"}]"#),
            Told::by_tool(Attached::No, None)
        );
    }

    #[test]
    fn a_client_of_no_known_sort_may_be_a_human() {
        let told = |json: &str| attached(&clients(json));
        let unknown = Told::by_nobody(Attached::Unknown);
        assert_eq!(told(r#"[{"kind":"cli"},{"kind":"other"}]"#), unknown);
        assert_eq!(told(r#"[{"kind":"cli"},{}]"#), unknown);
        assert_eq!(told(r#"[{"kind":"tablet"}]"#), unknown);
        // An app beside it makes nothing surer.
        assert_eq!(told(r#"[{"kind":"other"},{"kind":"app"}]"#), unknown);
    }
}
