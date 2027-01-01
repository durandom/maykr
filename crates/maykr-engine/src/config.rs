//! What a Project configures about its daemon.

use std::collections::BTreeMap;
use std::time::Duration;

use maykr_core::rule::SeatScope;
use maykr_core::{ArenaName, Models, ProjectKey, RoleName, Tier};
use thiserror::Error;

/// The configuration of the engine for one Project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The Project the engine serves: the `<project>` of every seat it wakes.
    pub project: ProjectKey,
    /// The roles it can start a session for. A summon for any other role is
    /// handed back as undeliverable.
    pub roles: BTreeMap<RoleName, RoleConfig>,
    /// The most sessions of the Project that run at once.
    pub cap: u32,
    /// How long a session has to fetch its brief after it was started or
    /// pointed to a summon.
    pub receipt_deadline: Duration,
    /// How long the claim made at the brief holds.
    pub lease: Duration,
    /// How often a session is started for one summon at most.
    pub max_starts: u32,
    /// How many addressed comments by agents may follow one another on one
    /// bead and still wake their addressee. The next one is stored and
    /// wakes nobody.
    pub max_hops: u32,
    /// How long a session that was told of a hold has to checkpoint and
    /// end by itself. A session that still runs then is stopped.
    pub hold_deadline: Duration,
    /// After how long without a sign of work a running session that has not
    /// reported is silent. Zero: no session is watched.
    pub silent_after: Duration,
    /// What a seat is told whose head did not arrive at the gate. `WHAT` in
    /// it stands for what did not arrive.
    pub not_arrived: String,
    /// What is typed into the running session of a seat that a new summon
    /// waits for: one line. `COMMAND` in it stands for the command that
    /// fetches the brief.
    pub new_summon: String,
}

/// The time a session gets to stop on a hold unless a Project configures
/// another.
pub const DEFAULT_HOLD_DEADLINE: Duration = Duration::from_secs(120);

/// After how long a session at rest is silent unless a Project configures
/// another time.
pub const DEFAULT_SILENT_AFTER: Duration = Duration::from_secs(120);

/// The hop bound a Project has unless it configures another.
pub const DEFAULT_MAX_HOPS: u32 = 8;

/// What the engine knows about a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleConfig {
    /// The Arena its sessions run in.
    pub arena: ArenaName,
    /// One seat for the Project, or one per bead. A seat address that does
    /// not fit is undeliverable.
    pub scope: SeatScope,
    /// Whether the role claims its bead, the bead of its seat address, when
    /// it fetches its brief. Only a role with a seat per bead has one.
    pub claims: bool,
    /// What the role says about the model its sessions run on.
    pub model: ModelChoice,
    /// Which harness the role names, and what the tiers stand for there and
    /// on every other one. It stands beside what the role says, whatever
    /// that is: a label on a bead may ask for a tier. `None`: the role names
    /// no harness, and no tier stands for a model.
    pub tiers: Option<Tiers>,
}

/// What the tiers stand for on every harness a session of a role may run
/// on: the one the role names, or another the Slayer chose for a session
/// they open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tiers {
    /// The harness the role names. A session the daemon starts by itself
    /// runs on it.
    pub harness: String,
    /// The model every tier stands for, by harness, as the configuration of
    /// each says it. One that is not in here has no such table.
    pub models: BTreeMap<String, Models>,
    /// How hard a model thinks on a harness, by harness, in the word of its
    /// own configuration. One whose configuration does not say is not in
    /// here.
    pub efforts: BTreeMap<String, String>,
}

/// What a role says about the model its sessions run on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ModelChoice {
    /// Nothing: the harness chooses.
    #[default]
    Harness,
    /// This one, as the harness names it.
    Named(String),
    /// The one this tier stands for.
    Tier(Tier),
}

impl RoleConfig {
    /// The model a session of the role runs on: the one of the tier a label
    /// asks for, else what the role says. `chosen` is the harness the Slayer
    /// chose for a session he opens; without it the session runs on the one
    /// the role names. `Ok(None)` leaves it to the harness. An error is the
    /// tier no model is there for.
    ///
    /// The role is written for the harness it names: only there does the
    /// name of a model count, and only there does a tier need one. On
    /// another harness a tier is what that one says it is, and where it says
    /// nothing, the harness chooses.
    pub(crate) fn model_for(
        &self,
        label: Option<Tier>,
        chosen: Option<&str>,
    ) -> Result<Option<String>, Tier> {
        let own = self.tiers.as_ref().map(|tiers| tiers.harness.as_str());
        let harness = chosen.or(own);
        let tier = match (label, &self.model) {
            (Some(tier), _) => tier,
            (None, ModelChoice::Tier(tier)) => *tier,
            (None, ModelChoice::Named(model)) => {
                return Ok((harness == own).then(|| model.clone()));
            }
            (None, ModelChoice::Harness) => return Ok(None),
        };
        let tables = self.tiers.as_ref().zip(harness);
        match tables.and_then(|(tiers, harness)| tiers.models.get(harness)) {
            Some(models) => Ok(Some(models.of(tier).to_owned())),
            None if harness == own => Err(tier),
            None => Ok(None),
        }
    }
}

/// Why a configuration is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// A role with one seat for the Project has no bead of its own to claim.
    #[error("the role {role} has one seat for the Project and so no bead of its own to claim")]
    ClaimWithoutBead { role: RoleName },

    /// A role on a tier could start nothing where no model stands for one.
    #[error("the role {role} runs on the tier {tier}, and its harness has no model for a tier")]
    TierWithoutModel { role: RoleName, tier: Tier },
}

impl Config {
    /// Checks what the types do not rule out.
    pub fn check(&self) -> Result<(), ConfigError> {
        for (name, role) in &self.roles {
            if role.claims && role.scope == SeatScope::Project {
                return Err(ConfigError::ClaimWithoutBead { role: name.clone() });
            }
            role.model_for(None, None)
                .map_err(|tier| ConfigError::TierWithoutModel {
                    role: name.clone(),
                    tier,
                })?;
        }
        Ok(())
    }
}
