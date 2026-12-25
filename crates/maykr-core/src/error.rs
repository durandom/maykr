use thiserror::Error;

/// Why a text is not the value it was meant to be.
///
/// `what` names the kind of value in plain words, for example "bead id". For a
/// value made of parts it names the part that failed: a seat address with a bad
/// role reports "role name".
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    /// Nothing was given.
    #[error("the {what} is empty")]
    Empty { what: &'static str },

    /// More bytes than the kind allows.
    #[error("the {what} is longer than {max} bytes")]
    TooLong { what: &'static str, max: usize },

    /// The first character the kind does not allow.
    #[error("the {what} holds {found:?}, which is not allowed in it")]
    BadChar { what: &'static str, found: char },

    /// A slug must start with a letter or a digit.
    #[error("the {what} starts with a dash")]
    LeadingDash { what: &'static str },

    /// A length the kind never has.
    #[error("the {what} is {len} characters long, which is not a length it can have")]
    BadLength { what: &'static str, len: usize },

    /// A character that separates the parts is not there.
    #[error("the {what} lacks {missing:?}")]
    MissingSeparator { what: &'static str, missing: char },

    /// A start that names something of maykr's own.
    #[error("the {what} starts with {prefix}, as only maykr's own do")]
    Reserved {
        what: &'static str,
        prefix: &'static str,
    },

    /// A part that must be a whole number, written the one plain way, is not.
    #[error("the number in the {what} is not a plain whole number")]
    BadNumber { what: &'static str },

    /// Not one of the fixed words of the kind.
    #[error("{input:?} is not a {what}")]
    Unknown { what: &'static str, input: String },
}
