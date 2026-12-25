use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{BeadId, ParseError, ProjectKey, RoleName};

/// The address of a seat: `<role>@<project>`, or per bead
/// `<role>@<project>/<bead>`. Its JSON form is that text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SeatAddress {
    pub role: RoleName,
    pub project: ProjectKey,
    /// The bead a per-bead seat works on.
    pub bead: Option<BeadId>,
}

impl SeatAddress {
    /// What a person calls the seat inside its Project: `uac`,
    /// `sentinel tb-12`. For people only: nothing reads it back.
    pub fn title(&self) -> String {
        match &self.bead {
            Some(bead) => format!("{} {bead}", self.role),
            None => self.role.to_string(),
        }
    }
}

impl fmt::Display for SeatAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.role, self.project)?;
        if let Some(bead) = &self.bead {
            write!(f, "/{bead}")?;
        }
        Ok(())
    }
}

impl FromStr for SeatAddress {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (role, rest) = text.split_once('@').ok_or(ParseError::MissingSeparator {
            what: "seat address",
            missing: '@',
        })?;
        let (project, bead) = match rest.split_once('/') {
            Some((project, bead)) => (project, Some(bead)),
            None => (rest, None),
        };
        Ok(Self {
            role: role.parse()?,
            project: project.parse()?,
            bead: bead.map(str::parse).transpose()?,
        })
    }
}

impl TryFrom<String> for SeatAddress {
    type Error = ParseError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<SeatAddress> for String {
    fn from(seat: SeatAddress) -> String {
        seat.to_string()
    }
}
