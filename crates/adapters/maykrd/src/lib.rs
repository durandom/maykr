//! The daemon program, behind its `main`: the one place that knows every
//! adapter by name.
//!
//! It reads the daemon's configuration and makes from it what the daemon
//! loop of `maykr-daemon` runs over: the Projects over real work stores,
//! the token store, the proof of the Slayer, the mint and the managed
//! tools. It decides nothing about the work: no rule, no order of steps
//! and no memory are here.
//!
//! - [`compose`]: from the home to the API.
//! - [`rest`]: the Projects behind the work stores.
//! - [`seats`]: the place of a session, its worktree and its shims.
//! - [`ways`]: how a command is run in an Arena that is another host.
//! - [`arena_tools`]: the tools of such an Arena, placed and checked.
//! - [`check`]: `maykrd check`, which reads everything and starts nothing.
//! - [`drift`]: `maykrd drift`, which compares the harness files of the
//!   hosts with what is declared, and writes nothing.
//! - [`apply`]: `maykrd apply`, which writes what that one shows. A person
//!   starts it, and nothing else does.
//! - [`hud`]: the HUD that stands on this host, and `maykrd hud`, which
//!   goes to it.
//! - [`init`]: `maykrd init`, which puts the shipped defaults where the
//!   Slayer's configuration has none.
//! - [`ring`]: `maykrd ring`, which rings the Slayer once by hand.
//! - [`run`]: the process.
//! - [`service`]: the process as a job of its host.

pub mod apply;
pub mod arena_tools;
pub mod check;
mod check_alarms;
mod check_bell;
mod check_guard_rules;
mod check_texts;
mod check_there;
pub mod compose;
pub mod drift;
pub mod dropped;
pub mod hud;
pub mod init;
pub mod onboard;
pub mod rest;
pub mod ring;
pub mod run;
pub mod seats;
pub mod service;
pub mod ways;

/// The file of the mint in the configuration tree: which Project gets a
/// token of the forge for which repository, and with which key file.
pub const MINT: &str = "forge-tokens.toml";
