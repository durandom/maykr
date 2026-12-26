//! How long who waits for whom. The bounds hang together, so they stand
//! together.
//!
//! The daemon does one job after the other: a request, the beat of one
//! Project, one piece of a backup or of an upgrade, a look at an Arena or
//! into an Inbox, or one incident of the pager. A request waits for the job
//! in hand and for the requests ahead of it, and for nothing else. So the
//! bound of a job is the bound of a wait:
//!
//! - A beat begins nothing more after `BEAT`. What it began last may take
//!   as long as one command may take: `ONE_CALL`.
//! - Every program a job runs but the one that keeps the work gets no more
//!   than what is left of `JOB`, however many there are. That holds for a
//!   start with its thirty commands on another host too.
//! - A call of the tool that keeps the work has a limit of its own,
//!   `STORE_CALL`: a write is not cut short because the job took long
//!   elsewhere. A call that reaches it has failed, and a beat ends there.
//! - An Arena that did not answer is away for `AWAY`: nothing is asked
//!   there, and everything that would need it is told so at once. So a host
//!   that is gone costs one `ASK` in `AWAY`, not one per command.
//!
//! What is not bounded: how many requests wait. A client gives up after
//! `CLIENT_WAIT` and says that the daemon may still do what was asked.

use std::time::Duration;

/// How long one call of the tool that keeps the work may take before it is
/// killed. The slowest one measured took five seconds. The import of old
/// beads may be slower, and it is done twice, on a copy first. So the command
/// line sends many of them in pieces of about three seconds each. Only a bead
/// that is larger than a piece by itself may take longer.
pub const STORE_CALL: Duration = Duration::from_secs(45);

/// How long one command may take at most that is no call of that tool: on
/// another host, of git, or a hook of a Project in a new worktree.
pub const ONE_CALL: Duration = Duration::from_secs(45);

/// How long one command may take that only looks after the files of a
/// session on another host. Most of what a start does there is that.
pub const FILE_CALL: Duration = Duration::from_secs(15);

/// How long a beat goes on before it begins nothing more.
pub const BEAT: Duration = Duration::from_secs(10);

/// How much of that the pump may use for reading changes: the tick after
/// it always has time of its own.
pub const CHANGES: Duration = Duration::from_secs(5);

/// How long the programs of one job may take together.
pub const JOB: Duration = Duration::from_secs(55);

/// How long an Arena that was not heard from lately has to say that it is
/// there, before anything is done on it.
pub const ASK: Duration = Duration::from_secs(5);

/// How long an Arena that did not answer is left alone before it is asked
/// again. By then a command that was given up on there has been ended.
pub const AWAY: Duration = Duration::from_secs(60);

/// How long a client waits for the answer of the daemon: for the job in
/// hand, one slow store call of its own, and what it does besides. Less
/// than the two minutes after which a harness gives a command up, or nobody
/// would read what the client says then.
pub const CLIENT_WAIT: Duration = Duration::from_secs(110);

/// What a client's wait holds beyond the job in hand and its store call.
pub const BESIDES: Duration = Duration::from_secs(10);

/// How long a command that was given up on may run on there: the limit the
/// Arena is told is that much longer, and what ends it looks once a second.
pub const ENDED_THERE: Duration = Duration::from_secs(5);

const _: () = assert!(
    JOB.as_secs() >= BEAT.as_secs() + ONE_CALL.as_secs()
        && JOB.as_secs() >= BEAT.as_secs() + STORE_CALL.as_secs()
        && CLIENT_WAIT.as_secs() >= JOB.as_secs() + STORE_CALL.as_secs() + BESIDES.as_secs()
        && CLIENT_WAIT.as_secs() < 120
        && CHANGES.as_secs() < BEAT.as_secs()
        && ASK.as_secs() < BEAT.as_secs()
        && ASK.as_secs() < FILE_CALL.as_secs()
        && FILE_CALL.as_secs() <= ONE_CALL.as_secs()
        && AWAY.as_secs() >= ONE_CALL.as_secs() + ENDED_THERE.as_secs()
);
