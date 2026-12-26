//! The rule file: a list of rules in TOML.

use serde::Deserialize;

use super::validate::{self, RuleError};
use crate::{
    ActorKind, BeadKind, ChangeName, EndName, LandingName, ReactionName, RoleName, RuleId, Verdict,
};

/// A rule set that passed validation.
///
/// `parse` is the only way to make one, so the matcher never runs a rule that
/// validation would have refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSet {
    coordinator: RoleName,
    rules: Vec<Rule>,
}

impl RuleSet {
    /// Reads and validates a rule file. The first problem found is the one
    /// reported; nothing of a refused file is used.
    pub fn parse(text: &str) -> Result<Self, RuleError> {
        let file: RuleFile = toml::from_str(text).map_err(|error| RuleError::Syntax {
            message: error.to_string(),
        })?;
        validate::check(&file.rules)?;
        Ok(Self {
            coordinator: file.coordinator,
            rules: file.rules,
        })
    }

    /// The default rule set maykr ships.
    pub fn default_set() -> Self {
        Self::parse(super::DEFAULT_RULES).expect("the default rule set is valid; a test reads it")
    }

    /// The role that coordinates the Project. Its seat is `<role>@<project>`.
    pub fn coordinator(&self) -> &RoleName {
        &self.coordinator
    }

    /// The rules, in the order of the file.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }
}

/// The file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    coordinator: RoleName,
    #[serde(default, rename = "rule")]
    rules: Vec<Rule>,
}

/// One rule: when it applies, and what it then asks for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: RuleId,
    /// The change it reacts to.
    pub on: Trigger,
    /// The kinds of actor whose change it reacts to. At least one.
    pub by: Vec<ActorKind>,
    /// The role the acting agent must have. Without it any role will do.
    pub role: Option<RoleName>,
    /// The beads it applies to. Without it, all.
    #[serde(default)]
    pub bead: BeadPattern,
    /// What must hold besides, checked in this order.
    #[serde(default)]
    pub require: Vec<Precondition>,
    pub reaction: ReactionName,
    /// The seat a summon wakes. Only a summon has one.
    pub target: Option<Target>,
    /// Why the seat was woken. It goes into the brief.
    pub reason: Option<String>,
    pub bound: Option<Bound>,
}

/// The change a rule reacts to: its name, narrowed where the kind of change
/// carries something to narrow by.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub change: ChangeName,
    /// Label added or removed: this label.
    pub label: Option<String>,
    /// Field set: this field, named as a `FieldSet` change names it.
    pub field: Option<String>,
    /// Comment added: with an addressee, or without one.
    pub addressed: Option<bool>,
    /// Session ended: in this way.
    pub end: Option<EndName>,
    /// Session ended: with a head to land, or without one.
    pub head: Option<bool>,
    /// Gate verdict: this verdict.
    pub verdict: Option<Verdict>,
    /// Landing result: this result.
    pub result: Option<LandingName>,
}

/// Which beads a rule applies to. Every condition given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BeadPattern {
    /// One of these kinds. Empty: any kind.
    pub kinds: Vec<BeadKind>,
    /// The bead carries every one of these labels.
    pub labels: Vec<String>,
    /// The bead carries none of these labels.
    pub without_labels: Vec<String>,
    /// The bead has an owner, or has none.
    pub owned: Option<bool>,
    /// The bead is assigned to a seat, or to none.
    pub assigned: Option<bool>,
}

text_enum!(
    /// A fact a rule can require. The matcher checks it; no rule computes it.
    Precondition, "precondition" {
        /// Go is in effect for the bead.
        Go => "go",
        /// No hold is in effect for the bead.
        NoHold => "no_hold",
        /// The bead waits for no other bead.
        Ready => "ready",
        /// The bead has no owner.
        NotOwned => "not_owned",
    }
);

/// The seat a summon wakes. In the file `to` names the form, and each form
/// takes its own fields and no others.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "TargetFields")]
pub enum Target {
    /// The seat of a named role.
    Role { role: RoleName, scope: SeatScope },
    /// The seat that owns the bead.
    Owner,
    /// The seat the change is addressed to: the addressee of a comment, or
    /// the seat a bead was assigned to.
    Addressee,
    /// The seat named in this metadata entry of the bead.
    Metadata { key: String },
    /// The seat of the role that coordinates the Project.
    Coordinator,
    /// The seat whose session ended: only a session that ended names one.
    Seat,
    /// The seat the bead is assigned to.
    Assigned,
}

text_enum!(
    /// The forms of a target, as `to` names them.
    TargetName, "target" {
        Role => "role",
        Owner => "owner",
        Addressee => "addressee",
        Metadata => "metadata",
        Coordinator => "coordinator",
        Seat => "seat",
        Assigned => "assigned",
    }
);

/// A target as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetFields {
    to: TargetName,
    role: Option<RoleName>,
    scope: Option<SeatScope>,
    key: Option<String>,
}

impl TryFrom<TargetFields> for Target {
    type Error = String;

    fn try_from(fields: TargetFields) -> Result<Self, Self::Error> {
        let TargetFields {
            to,
            role,
            scope,
            key,
        } = fields;
        let takes: &[&str] = match to {
            TargetName::Role => &["role", "scope"],
            TargetName::Metadata => &["key"],
            TargetName::Owner
            | TargetName::Addressee
            | TargetName::Coordinator
            | TargetName::Seat
            | TargetName::Assigned => &[],
        };
        let given = [
            ("role", role.is_some()),
            ("scope", scope.is_some()),
            ("key", key.is_some()),
        ];
        for (field, is_given) in given {
            if is_given && !takes.contains(&field) {
                return Err(format!("the target `{to}` takes no `{field}`"));
            }
            if !is_given && takes.contains(&field) {
                return Err(format!("the target `{to}` needs a `{field}`"));
            }
        }
        match (to, role, scope, key) {
            (TargetName::Role, Some(role), Some(scope), _) => Ok(Self::Role { role, scope }),
            (TargetName::Metadata, _, _, Some(key)) => Ok(Self::Metadata { key }),
            (TargetName::Owner, ..) => Ok(Self::Owner),
            (TargetName::Addressee, ..) => Ok(Self::Addressee),
            (TargetName::Coordinator, ..) => Ok(Self::Coordinator),
            (TargetName::Seat, ..) => Ok(Self::Seat),
            (TargetName::Assigned, ..) => Ok(Self::Assigned),
            // The loop above has refused every other mix.
            (to, ..) => Err(format!("the target `{to}` lacks a field")),
        }
    }
}

text_enum!(
    /// How many seats a role has: one for the Project, or one per bead.
    SeatScope, "seat scope" {
        Project => "project",
        Bead => "bead",
    }
);

/// How often a rule may fire for one bead, and what happens then.
///
/// With `max` attempts behind it the rule gives what is named here, once, and
/// nothing after that.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "then", rename_all = "snake_case", deny_unknown_fields)]
pub enum Bound {
    /// Then another seat is woken.
    Summon { max: u32, target: Target },
    /// Then the Slayer gets a notice.
    NotifySlayer { max: u32 },
}

impl Bound {
    /// The most attempts per bead.
    pub const fn max(&self) -> u32 {
        match self {
            Self::Summon { max, .. } | Self::NotifySlayer { max } => *max,
        }
    }

    /// The seat woken after the last attempt, if one is.
    pub const fn target(&self) -> Option<&Target> {
        match self {
            Self::Summon { target, .. } => Some(target),
            Self::NotifySlayer { .. } => None,
        }
    }
}
