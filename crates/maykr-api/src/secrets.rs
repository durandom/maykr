//! The secrets on the wire: a value that shows itself in its line and
//! nowhere else, and what a caller sees of a secret without its value.

use std::collections::BTreeSet;
use std::fmt;

use maykr_core::{
    ArenaName, Purpose, Secret, SecretEntry, SecretName, SecretState, Timestamp, VariableName,
};
use serde::{Deserialize, Deserializer, Serialize, de};

/// The value of a secret in a request or an answer. Its JSON form is the
/// text, which a client must have; its debug form hides it, and so does
/// that of the request and of the answer it is in.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text itself, for the one place that hands it on.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(..)")
    }
}

impl<'de> Deserialize<'de> for SecretValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The words of serde would repeat what is there in its place.
        String::deserialize(deserializer)
            .map(Self)
            .map_err(|_| de::Error::custom("the value of a secret is a text"))
    }
}

impl From<&SecretValue> for Secret {
    fn from(value: &SecretValue) -> Self {
        Self::new(value.expose())
    }
}

impl From<&Secret> for SecretValue {
    fn from(value: &Secret) -> Self {
        Self::new(value.expose())
    }
}

/// A secret as the Slayer declared it, in the words of the file it is
/// declared in, and what the caller would get of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretView {
    pub name: SecretName,
    /// The variable a command gets it in.
    pub env: VariableName,
    #[serde(rename = "for")]
    pub purposes: BTreeSet<Purpose>,
    /// None: it is for the Slayer alone.
    pub arenas: BTreeSet<ArenaName>,
    /// When its value was set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Timestamp>,
    pub state: SecretState,
}

impl From<SecretEntry> for SecretView {
    fn from(entry: SecretEntry) -> Self {
        let declared = entry.declared;
        Self {
            name: declared.name,
            env: declared.variable,
            purposes: declared.purposes,
            arenas: declared.arenas,
            set: entry.set,
            state: entry.state,
        }
    }
}
