//! What a session does, in words, and for how long.

use maykr_api::SessionRow;

/// What a session does, in a few words. A dialog on its screen goes before
/// what its program says: that is what somebody has to look at. A word nobody
/// here knows is said as it came.
pub fn does(row: &SessionRow) -> String {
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
    says.to_owned()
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

/// Whether it is over.
pub fn has_ended(row: &SessionRow) -> bool {
    matches!(row.state.as_str(), "exited" | "absent")
}

/// For how long it has been so, when anybody says, in milliseconds: as long
/// as what its program says, or as the dialog that is open.
pub fn held(row: &SessionRow) -> Option<u64> {
    let open = !matches!(row.dialog.what.as_str(), "none" | "unknown");
    let dialog = row.dialog.age_ms.filter(|_| open);
    row.status.age_ms.max(dialog)
}
