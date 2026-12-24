use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{ChangeSeq, ParseError, RuleId, SeatAddress};

/// The id of a Summon, computed from the change, the rule and the seat.
///
/// Its text is `<change number>:<rule>:<seat>`, for example
/// `42:r3:sentinel@maykr/maykr-12`. It is spelled out, not hashed, so that a
/// restarted daemon and a later build compute the same id for the same change.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SummonId {
    seq: ChangeSeq,
    rule: RuleId,
    seat: SeatAddress,
}

impl SummonId {
    pub fn new(seq: ChangeSeq, rule: &RuleId, seat: &SeatAddress) -> Self {
        Self {
            seq,
            rule: rule.clone(),
            seat: seat.clone(),
        }
    }

    pub fn seq(&self) -> ChangeSeq {
        self.seq
    }

    pub fn rule(&self) -> &RuleId {
        &self.rule
    }

    pub fn seat(&self) -> &SeatAddress {
        &self.seat
    }
}

impl fmt::Display for SummonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.seq, self.rule, self.seat)
    }
}

impl FromStr for SummonId {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let what = "summon id";
        let no_colon = ParseError::MissingSeparator { what, missing: ':' };
        let (number, rest) = text.split_once(':').ok_or(no_colon.clone())?;
        let (rule, seat) = rest.split_once(':').ok_or(no_colon)?;
        // One id, one text: "042" and "+42" are refused, not read as 42.
        let seq: u64 = number.parse().map_err(|_| ParseError::BadNumber { what })?;
        if seq.to_string() != number {
            return Err(ParseError::BadNumber { what });
        }
        Ok(Self {
            seq: ChangeSeq(seq),
            rule: rule.parse()?,
            seat: seat.parse()?,
        })
    }
}

impl TryFrom<String> for SummonId {
    type Error = ParseError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<SummonId> for String {
    fn from(id: SummonId) -> String {
        id.to_string()
    }
}
