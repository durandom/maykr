//! Text forms: the rules for the two kinds of name, and the macros that turn a
//! rule or a word list into a type that can only hold checked values.

use crate::ParseError;

/// The most bytes a slug may have.
pub(crate) const SLUG_MAX: usize = 64;

/// A slug: lowercase letters, digits and dashes; starts with a letter or a
/// digit; 1 to 64 bytes.
pub(crate) fn check_slug(what: &'static str, text: &str) -> Result<(), ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty { what });
    }
    if text.starts_with('-') {
        return Err(ParseError::LeadingDash { what });
    }
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if let Some(found) = text.chars().find(|c| !allowed(*c)) {
        return Err(ParseError::BadChar { what, found });
    }
    if text.len() > SLUG_MAX {
        return Err(ParseError::TooLong {
            what,
            max: SLUG_MAX,
        });
    }
    Ok(())
}

/// A token: not empty, no whitespace, no control character, no `/`, no `@`.
/// The two marks separate the parts of a seat address.
pub(crate) fn check_token(what: &'static str, text: &str) -> Result<(), ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty { what });
    }
    let banned = |c: char| c.is_whitespace() || c.is_control() || c == '/' || c == '@';
    if let Some(found) = text.chars().find(|c| banned(*c)) {
        return Err(ParseError::BadChar { what, found });
    }
    Ok(())
}

/// Whether a text begins like `prefix`, whatever its case and whatever blanks
/// stand before it: some store or reader might take the one for the other.
pub(crate) fn starts_like(text: &str, prefix: &str) -> bool {
    text.trim_start()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Defines a type that wraps a text checked by `$check`. Its text form and its
/// JSON form are that text; parsing is the only way to make one.
macro_rules! text_newtype {
    ($(#[$meta:meta])* $name:ident, $what:literal, $check:path) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
        )]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The text form.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = $crate::ParseError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                $check($what, text)?;
                Ok(Self(text.to_owned()))
            }
        }

        impl TryFrom<String> for $name {
            type Error = $crate::ParseError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                $check($what, &text)?;
                Ok(Self(text))
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }
    };
}

/// Defines an enum of fixed words. Its text form and its JSON form are the word.
macro_rules! text_enum {
    (
        $(#[$meta:meta])*
        $name:ident, $what:literal {
            $( $(#[$variant_meta:meta])* $variant:ident => $text:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize,
        )]
        #[serde(try_from = "String", into = "String")]
        pub enum $name {
            $( $(#[$variant_meta])* $variant ),+
        }

        impl $name {
            /// Every value, in the order they are declared.
            pub const ALL: &'static [Self] = &[ $( Self::$variant ),+ ];

            /// The text form.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $( Self::$variant => $text ),+
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = $crate::ParseError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $( $text => Ok(Self::$variant), )+
                    _ => Err($crate::ParseError::Unknown {
                        what: $what,
                        input: text.to_owned(),
                    }),
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = $crate::ParseError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                text.parse()
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.as_str().to_owned()
            }
        }
    };
}
