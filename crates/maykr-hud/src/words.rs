//! Words for people: an age, a change, and a text without what a terminal
//! would obey.

use maykr_api::{OnboardOpenedView, SeatOpenedView, SessionRow, ShownView};
use maykr_core::{ChangeKind, LandingResult, SeatAddress, Timestamp, Verdict};

/// How long ago something was, in its largest unit.
pub fn ago(then: Timestamp, now: Timestamp) -> String {
    format!("{} ago", span(then, now))
}

/// The time between two moments, in its largest unit. None when the first
/// is later: two clocks do not agree.
pub fn span(then: Timestamp, now: Timestamp) -> String {
    length(now.unix_millis().saturating_sub(then.unix_millis()))
}

/// So many milliseconds, in their largest unit.
fn length(millis: u64) -> String {
    let seconds = millis / 1000;
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// The lines of a text as they may be drawn: no control character, a tab
/// as blanks.
pub fn lines(text: &str) -> Vec<String> {
    let plain = |line: &str| {
        let line = line.replace('\t', "    ");
        line.chars().filter(|c| !c.is_control()).collect()
    };
    text.lines().map(plain).collect()
}

/// A text as one line.
pub fn line(text: &str) -> String {
    lines(text).join(" ")
}

/// Several names in a sentence: `one, two and three`.
pub fn names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

pub const fn on_or_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// A seat as a person calls it, with its Project.
pub fn who(seat: &SeatAddress) -> String {
    format!("{} of {}", seat.title(), seat.project)
}

/// Whether an app was asked to show a session. One that was is said to be
/// asked: that it did as it was asked, nobody can see.
pub fn shown(shown: &ShownView) -> String {
    match shown {
        ShownView::Yes { apps } => {
            let apps: Vec<String> = apps.iter().map(|app| line(app)).collect();
            let named = if apps.is_empty() {
                "an app".to_owned()
            } else {
                names(&apps)
            };
            format!("asked {named} to show it")
        }
        ShownView::No { why } => format!("not shown: {}", line(why)),
    }
}

/// What came of an opening, in one line.
pub fn opened(opened: &SeatOpenedView) -> String {
    let who = who(&opened.seat);
    let mut says = match &opened.started {
        Some(started) => {
            let yolo = on_or_off(started.yolo);
            let alone = if started.interactive {
                ""
            } else {
                ", works alone"
            };
            format!("{who} is open ({}, yolo {yolo}{alone})", started.harness)
        }
        None => format!("{who} was open already"),
    };
    if !opened.stays {
        says.push_str(", and ends with its report");
    }
    format!("{says} · {}", shown(&opened.shown))
}

/// What came of the opening of an onboarding session, in one line.
pub fn onboarded(opened: &OnboardOpenedView) -> String {
    let key = &opened.key;
    let says = match &opened.started {
        Some(started) => {
            let yolo = on_or_off(started.yolo);
            let harness = line(&started.harness);
            format!("the onboarding session of {key} is open ({harness}, yolo {yolo})")
        }
        None => format!("the onboarding session of {key} was open already"),
    };
    format!("{says} · {}", shown(&opened.shown))
}

/// What a session does, in a few words. A dialog on its screen goes before
/// what its program says: that is what somebody has to look at. A word this
/// browser does not know is said as it came.
pub fn session(row: &SessionRow) -> String {
    let says = match (row.state.as_str(), row.exit_code) {
        ("running", _) => match row.dialog.what.as_str() {
            "none" | "unknown" => program(&row.status.what),
            "unrecognized" if row.status.what == "unknown" => "shows a dialog nobody knows",
            "unrecognized" => program(&row.status.what),
            "trust" => "asks whether to trust its directory",
            "hook_review" => "wants its hooks reviewed",
            "update" => "offers an update",
            "permission" => "wants a permission",
            "question" => "asks a question",
            other => other,
        },
        ("exited", Some(code)) => return format!("exited with code {code}"),
        ("absent", _) => "gone since it was listed",
        ("unknown", _) => "nobody can tell",
        (other, _) => other,
    };
    line(says)
}

/// What the program of a session says of itself. That it says nothing is
/// not that it has nothing to do.
fn program(status: &str) -> &str {
    match status {
        "working" => "works",
        "idle" => "is idle",
        "done" => "is done",
        "error" => "has failed",
        "blocked" => "is blocked",
        "blocked_on_permission" => "wants a permission",
        "blocked_on_question" => "asks a question",
        "blocked_on_login" => "wants a login",
        "unknown" => "runs, says nothing",
        other => other,
    }
}

/// For how long it has been so, when anybody says: as long as what its
/// program says, or as the dialog that is open.
pub fn held(row: &SessionRow) -> Option<String> {
    let open = !matches!(row.dialog.what.as_str(), "none" | "unknown");
    let dialog = row.dialog.age_ms.filter(|_| open);
    row.status.age_ms.max(dialog).map(length)
}

/// How much of a value is said of a change, in characters. The bead has
/// all of it.
const LONG: usize = 60;

/// What a change did, in a few words.
pub fn change(what: &ChangeKind) -> String {
    match what {
        ChangeKind::Created { kind } => format!("created as {kind}"),
        ChangeKind::FieldSet {
            field,
            after: Some(after),
            ..
        } => {
            let after = line(after);
            let mut short: String = after.chars().take(LONG).collect();
            if short.len() < after.len() {
                short.push('…');
            }
            format!("{field} set to {short}")
        }
        ChangeKind::FieldSet { field, .. } => format!("{field} removed"),
        ChangeKind::LabelAdded { label } => format!("label {label} added"),
        ChangeKind::LabelRemoved { label } => format!("label {label} removed"),
        ChangeKind::DependencyAdded { on } => format!("waits for {on}"),
        ChangeKind::DependencyRemoved { on } => format!("waits no more for {on}"),
        ChangeKind::CommentAdded { to: None } => "comment added".to_owned(),
        ChangeKind::CommentAdded { to: Some(to) } => format!("post to {to}"),
        ChangeKind::Assigned { seat } => format!("assigned to {seat}"),
        ChangeKind::Claimed { owner, .. } => format!("claimed by {owner}"),
        ChangeKind::Renewed { .. } => "lease renewed".to_owned(),
        ChangeKind::Released => "released".to_owned(),
        ChangeKind::Closed => "closed".to_owned(),
        ChangeKind::Reopened => "opened again".to_owned(),
        ChangeKind::SessionEnded { seat, end } => {
            format!("the session of {seat} ended: {}", end.name())
        }
        ChangeKind::GateVerdict { head, verdict, .. } => match verdict {
            Verdict::Green => format!("the gate is green for {head}"),
            Verdict::Red => format!("the gate is red for {head}"),
        },
        ChangeKind::LandingResult { result } => match result {
            LandingResult::Landed { commit } => format!("landed as {commit}"),
            LandingResult::Conflict => "not landed: conflict".to_owned(),
            LandingResult::Refused => "not landed: refused".to_owned(),
        },
        ChangeKind::LeaseExpired => "lease expired".to_owned(),
        ChangeKind::TimerFired => "timer fired".to_owned(),
        ChangeKind::BecameReady => "waits for nothing any more".to_owned(),
    }
}
