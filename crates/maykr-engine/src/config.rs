//! What a Project configures about its daemon.

use std::collections::BTreeMap;
use std::time::Duration;

use maykr_core::rule::SeatScope;
use maykr_core::{ArenaName, ProjectKey, RoleName};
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
}

/// Why a configuration is refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// A role with one seat for the Project has no bead of its own to claim.
    #[error("the role {role} has one seat for the Project and so no bead of its own to claim")]
    ClaimWithoutBead { role: RoleName },
}

impl Config {
    /// Checks what the types do not rule out.
    pub fn check(&self) -> Result<(), ConfigError> {
        for (name, role) in &self.roles {
            if role.claims && role.scope == SeatScope::Project {
                return Err(ConfigError::ClaimWithoutBead { role: name.clone() });
            }
        }
        Ok(())
    }
}
