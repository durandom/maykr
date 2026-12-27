//! The IO around the API: where the daemon's home is, what a Project's
//! configuration says, the files a session is started with, and the
//! transport that carries a call over a socket.
//!
//! Nothing here decides anything. The dispatcher is `maykr-api`; the daemon
//! that wires a clock, the adapters and a listener together comes with the
//! first install. See `MANIFEST.md`, "The daemon".

pub mod allowed;
pub mod arenas;
pub mod evidence;
pub mod files;
pub mod home;
pub mod launch;
pub mod profiles;
pub mod socket;

pub use allowed::{Allowed, Known, NotAllowed};
pub use files::{FilesError, ProjectFiles, RoleSetup};
pub use home::{CONFIG_ENV, Home, HomeError, STATE_ENV};
pub use launch::{Launching, Setup};
pub use socket::{Client, DAEMON_ENV, Endpoint, Listener, MAX_LINE, SocketTransport};

// Where the tools the adapters drive live on a host, and the steps that
// put them there.
pub mod tools;

// Where the daemon listens, as its own configuration names it.
pub mod listen;

pub use listen::{Author, BackupConfig, DAEMON_FILE, DaemonConfig, ListenAddress, ListenError};

// What the daemon keeps on its own disk: the ledger of a Project, and the
// files only it reads.
mod ledger_file;
mod private;

pub use ledger_file::FileLedger;

// What the daemon issued and has not taken back.
mod tokens_file;

pub use tokens_file::FileTokens;

// The proof of the Slayer, checked against the configuration tree.
pub mod proof;

pub use proof::SshProof;

// The daemon itself: one turn at a time, and the process around the turns.
pub mod daemon;
mod refusals;

pub use daemon::{Chore, DEFAULT_RHYTHM, Daemon, Heeded, Turn};

pub mod serve;

pub mod process;
pub use process::{Lock, LockError};

mod no_store;
pub use no_store::NoStore;

pub mod programs;
pub use programs::{Programs, WorktreeProgram};

// What the guard is told about the commands of a Session.
pub mod guard_rules;

// The files of a Session on an Arena that is not this host.
pub mod arena_files;
pub use arena_files::ArenaFiles;

// Which Arenas on other hosts answer, and what one that does not costs.
pub mod away;
pub use away::{Contacts, Watched};

// The copies of the work: made on a rhythm, kept, and shipped off the host.
pub mod backups;
mod ship_dir;
mod utc;

pub use backups::{Backups, BeforeAnUpgrade};
pub use ship_dir::{DirShipping, MARK as TARGET_MARK, copy_tree};
pub use utc::{parse_utc, utc};

// The incidents at the pager, on their way to the Projects they are for.
pub mod alarms;

pub use alarms::Alarms;

// The work stores change over to another version of their tool.
pub mod store_switch;

pub use store_switch::StoreSwitch;

// The keys of the tools a Session calls: declared in the configuration
// tree, sealed in the state tree.
mod secrets_file;

pub use secrets_file::{FileSecrets, SECRETS};

// What rings the Slayer for a decision nobody answers.
pub mod bell;

// The HUD the daemon keeps on its own host.
pub mod standing;

pub use standing::Standing;

// What the daemon keeps of the sessions that onboard a repository.
mod onboardings_file;

pub use onboardings_file::{FileOnboardings, ONBOARDING};
