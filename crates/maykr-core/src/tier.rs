//! The tier of a model: how large a model a piece of work needs, said
//! without the name of one.
//!
//! A role names the tier its sessions run on, and a label on a bead asks
//! for another one in the seat of that bead. Which model a tier stands for
//! is in the profile of the harness (`harness_config`): the name is the
//! harness's own, and it changes more often than the work does.

use thiserror::Error;

use crate::Bead;
use crate::protocol::TIER;
use crate::text::starts_like;

text_enum!(
    /// How large a model a piece of work needs.
    Tier, "tier" {
        /// For design, and to find the cause of a fault.
        Flagship => "flagship",
        /// For implementation.
        Balanced => "balanced",
        /// For mechanical work.
        Budget => "budget",
    }
);

impl Tier {
    /// The label that asks for the tier on a bead.
    pub fn label(self) -> String {
        format!("{TIER}{self}")
    }
}

/// The model every tier stands for, as the harness names it. It has one
/// for each: a label may ask for any of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Models {
    pub flagship: String,
    pub balanced: String,
    pub budget: String,
}

impl Models {
    pub fn of(&self, tier: Tier) -> &str {
        match tier {
            Tier::Flagship => &self.flagship,
            Tier::Balanced => &self.balanced,
            Tier::Budget => &self.budget,
        }
    }
}

/// Why the labels of a bead do not say which tier it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TierError {
    /// A tier nobody knows, or another spelling of a label that is one.
    #[error("the label {label:?} names no tier: it is {}", labels_there_are())]
    Unreadable { label: String },

    /// Nobody can say which of them counts.
    #[error("it carries more than one tier label: {}", labels.join(" and "))]
    Several { labels: Vec<String> },
}

fn labels_there_are() -> String {
    let [flagship, balanced, budget] =
        [Tier::Flagship, Tier::Balanced, Tier::Budget].map(Tier::label);
    format!("{flagship}, {balanced} or {budget}")
}

/// The tier a label asks for. `Ok(None)`: the label is not about a tier.
///
/// A label in another case, or with a blank before it, is about a tier too
/// and is an error: whoever wrote `Tier:budget` meant something by it, and
/// is told that it does not count.
pub fn of_label(label: &str) -> Result<Option<Tier>, TierError> {
    if !starts_like(label, TIER) {
        return Ok(None);
    }
    let tier = label.strip_prefix(TIER).and_then(|tier| tier.parse().ok());
    tier.map(Some).ok_or_else(|| TierError::Unreadable {
        label: label.to_owned(),
    })
}

/// The tier a bead asks for. `Ok(None)`: none of its labels is about one.
pub fn labelled(bead: &Bead) -> Result<Option<Tier>, TierError> {
    let mut found = Vec::new();
    for label in &bead.labels {
        found.extend(of_label(label)?);
    }
    match found[..] {
        [] => Ok(None),
        [tier] => Ok(Some(tier)),
        _ => Err(TierError::Several {
            labels: found.into_iter().map(Tier::label).collect(),
        }),
    }
}
