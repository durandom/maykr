//! Names and ids: texts that are checked once, where they enter.

use crate::ParseError;
use crate::text::{check_slug, check_token};

text_newtype!(
    /// The short key of a Project, the `<project>` of a seat address. A slug:
    /// lowercase letters, digits and dashes.
    ProjectKey,
    "project key",
    check_slug
);

text_newtype!(
    /// The name of a Role, the `<role>` of a seat address. A slug.
    RoleName,
    "role name",
    check_slug
);

text_newtype!(
    /// The name of an Arena. A slug.
    ArenaName,
    "arena name",
    check_slug
);

text_newtype!(
    /// The id of a Rule. A slug.
    RuleId,
    "rule id",
    check_slug
);

text_newtype!(
    /// The id of a Bead, as the work store gives it. A token: not empty, no
    /// whitespace, no `/`, no `@`.
    BeadId,
    "bead id",
    check_token
);

text_newtype!(
    /// The id of a Session. A token, like a bead id.
    SessionId,
    "session id",
    check_token
);

text_newtype!(
    /// The full id of a commit: 40 or 64 lowercase hex digits. A branch name or
    /// a shortened id is not one, so a head or a base always names one commit.
    CommitId,
    "commit id",
    check_commit
);

fn check_commit(what: &'static str, text: &str) -> Result<(), ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty { what });
    }
    let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    if let Some(found) = text.chars().find(|c| !hex(*c)) {
        return Err(ParseError::BadChar { what, found });
    }
    match text.len() {
        40 | 64 => Ok(()),
        len => Err(ParseError::BadLength { what, len }),
    }
}
