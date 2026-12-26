//! The onboarding session: the Session the daemon opens in a checkout to
//! bring its repository into the factory as a Project, and the Onboardings
//! facade, which keeps what the daemon knows of each.
//!
//! Such a session belongs to no Project: there is none yet. It is a
//! session of the mux like every other, in the mux session that is called
//! as the key, so it is listed and looked at like every other. Beside it
//! the daemon keeps one record for each, by the key: what the Slayer chose
//! for it, and since when the mux does not list it. The record is all the
//! daemon keeps, and it goes with the session.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::checkout::{Checkout, Layout, OldStore};
use crate::harness::Choice;
use crate::{ArenaName, ChangeSeq, ProjectKey, RoleName, RuleId, SeatAddress, SummonId, Timestamp};

/// The name of the role an onboarding session plays, and of the rule its
/// summon is named after. No Project has a role of this name.
pub const ONBOARD: &str = "onboard";

/// What stands where a session names the bead it was woken for: an
/// onboarding session was woken for none.
pub const NO_BEAD: &str = "onboarding";

/// The seat-shaped address of the onboarding session of a key. It is no
/// seat: no ledger holds it and no token is minted for it.
pub fn seat(key: &ProjectKey) -> SeatAddress {
    let role: RoleName = ONBOARD.parse().expect("the name is a slug");
    SeatAddress {
        role,
        project: key.clone(),
        bead: None,
    }
}

/// The id of the onboarding session of a key. There is one for a key, so
/// the same key gives the same id: a second start finds the first.
pub fn summon(key: &ProjectKey) -> SummonId {
    let rule: RuleId = ONBOARD.parse().expect("the name is a slug");
    SummonId::new(ChangeSeq(0), &rule, &seat(key))
}

/// Whether a seat-shaped address is the one of an onboarding session.
pub fn is_onboarding(seat: &SeatAddress) -> bool {
    seat.role.as_str() == ONBOARD && seat.bead.is_none()
}

/// One onboarding session, as the daemon keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Onboarding {
    /// The key the Project is to have.
    pub key: ProjectKey,
    pub arena: ArenaName,
    /// The checkout it works in: its top directory.
    pub path: PathBuf,
    /// The address of the remote that was chosen.
    pub remote: String,
    /// The main line that was chosen.
    pub base: String,
    /// The directory of the old store whose beads come along. `None`: none
    /// do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<PathBuf>,
    /// What it was asked to run as.
    pub choice: Choice,
    pub id: SummonId,
    pub since: Timestamp,
    /// Since when the mux does not list it though nobody stopped it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_since: Option<Timestamp>,
}

/// The Onboardings facade: the records of the onboarding sessions, one for
/// a key. What is put is there for every later handle, until it is removed.
pub trait Onboardings {
    /// Every record, in the order of the keys.
    fn list(&self) -> Result<Vec<Onboarding>, String>;

    /// Keeps a record. One of the same key is replaced.
    fn put(&mut self, onboarding: &Onboarding) -> Result<(), String>;

    /// Removes the record of a key. One that is not there is fine.
    fn remove(&mut self, key: &ProjectKey) -> Result<(), String>;
}

/// What the Slayer chose for an onboarding session, as it is told first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen<'a> {
    pub key: &'a ProjectKey,
    /// The name and the address of the remote.
    pub remote: (&'a str, &'a str),
    pub base: &'a str,
    /// The old beads come along.
    pub old_beads: bool,
    pub checkout: &'a Checkout,
}

/// A word as a POSIX shell reads it back unchanged.
fn shell(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@=+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// What an old store says of itself, in words.
fn says(old: &OldStore) -> String {
    let ids = old.prefix.as_ref();
    let ids = ids.map(|prefix| format!("its ids begin with `{prefix}`"));
    let beads = old.beads;
    let beads = beads.map(|beads| format!("{beads} beads in its last export"));
    let said: Vec<String> = ids.into_iter().chain(beads).collect();
    if said.is_empty() {
        String::new()
    } else {
        format!(" ({})", said.join(", "))
    }
}

impl Chosen<'_> {
    /// The preview the session begins with: `maykr onboard` with what was
    /// chosen. The check is not among it: it is found with the Slayer.
    pub fn preview(&self) -> String {
        let mut line = format!(
            "maykr onboard --key {} --remote {} --base {}",
            self.key,
            shell(self.remote.1),
            shell(self.base)
        );
        if let (true, Some(old)) = (self.old_beads, &self.checkout.old) {
            line.push_str(" --adopt-from ");
            line.push_str(&shell(&old.dir.display().to_string()));
        }
        line
    }

    /// The command that ends the session.
    pub fn close(&self) -> String {
        format!("maykr onboard close {}", self.key)
    }

    /// The first text of the session: what was chosen, and what to do.
    pub fn first(&self) -> String {
        let top = self.checkout.top.as_ref();
        let top = top.map(|top| top.display().to_string()).unwrap_or_default();
        let layout = match self.checkout.layout {
            Layout::Plain => String::new(),
            other => format!(" ({})", other.says()),
        };
        let old = match (&self.checkout.old, self.old_beads) {
            (Some(old), true) => {
                format!(
                    "yes, from the old store in {}{}",
                    old.dir.display(),
                    says(old)
                )
            }
            (Some(old), false) => format!(
                "no: the old store in {} stays as it is, and none of its beads come along",
                old.dir.display()
            ),
            (None, _) => "none: the checkout has no old store".to_owned(),
        };
        format!(
            "The Slayer wants the repository of this checkout in maykr as a Project, and sits at \
             this window. This is what they chose:\n\
             \n\
             - key: {key}\n\
             - remote: {address} ({name})\n\
             - base: {base}\n\
             - old beads: {old}\n\
             - checkout: {top}{layout}\n\
             \n\
             Run `maykr guide onboard` now and follow it with these values. Its first step is the \
             preview:\n\
             \n\
             {preview}\n\
             \n\
             You hold no seat: every `maykr` command you run is the Slayer's own. So you show a \
             preview and they say yes before anything with `--apply` runs. When the Project is \
             there and the guide is done, run `{close}`: it ends this session.",
            key = self.key,
            address = self.remote.1,
            name = self.remote.0,
            base = self.base,
            preview = self.preview(),
            close = self.close(),
        )
    }
}
