//! The shim for `git` in a vega 2.0 Session.
//!
//! Two rails, and nothing else:
//!
//! - The guard of the main checkout. A seat works in a worktree of its own
//!   and never in the main checkout of the clone that worktree belongs to:
//!   the commands that put a commit there are refused.
//! - No work without a claim. At `commit` and at `push` the shim asks the
//!   daemon whether the Session may work (`vega may-work`). A "no" (no
//!   brief, a hold, a bead that is closed or another seat's, a Session
//!   that has ended) refuses the call with the reason and the command to
//!   use in its place.
//!
//! Both are about the clone of the Session's worktree alone: a repository
//! a test suite makes for itself is none of the shim's business. Every
//! other call, every call outside a Session, and every call the shim
//! cannot judge (no daemon, an error of its own) goes to the original
//! `git` unchanged, with its output and its exit code.
//!
//! A rail, not a wall: it catches the agent that took a wrong turn, not
//! one that calls another git on purpose. What keeps the work whole is the
//! daemon, which checks every report and every landing by itself.

use std::env;
use std::ffi::{OsStr, OsString};
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::ask::{self, Answer};
use crate::core::{self, Entered};
use crate::{MARKER_ENV, REFUSED, VEGA_ENV, WORKTREE_ENV, session_var};

const TOOL: &str = "git";

/// The commands that put a commit on the branch that is checked out:
/// refused in the main checkout.
pub const GUARDED: &[&str] = &[
    "commit",
    "merge",
    "cherry-pick",
    "revert",
    "rebase",
    "am",
    "pull",
];

/// The commands at which the daemon is asked whether the Session may work:
/// where work becomes history, and where it leaves the host. Every other
/// command that writes history only moves what a commit made, or brings in
/// the commits of others.
pub const ASKED: &[&str] = &["commit", "push"];

/// The options of git itself that take the next word as their value.
/// From vega 1.0 (`plugins/gate/src/push.rs`).
const GLOBAL_WITH_VALUE: &[&str] = &[
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--config-env",
    "--super-prefix",
    "--attr-source",
];

/// Where the command of a call is: how many words of git itself come
/// before it. `None`: the call names no command.
pub fn subcommand(args: &[OsString]) -> Option<usize> {
    let mut at = 0;
    while at < args.len() {
        let word = args[at].as_encoded_bytes();
        if GLOBAL_WITH_VALUE.iter().any(|flag| flag.as_bytes() == word) {
            at += 2;
        } else if word.starts_with(b"-") {
            at += 1;
        } else {
            return Some(at);
        }
    }
    None
}

/// What the shim does with a call.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Decision {
    /// The original runs, and the shim says nothing.
    Run,
    /// The original runs after one line on stderr.
    Open(String),
    /// Nothing runs: what stderr is told.
    Refuse(String),
}

/// The original `git`, asked something by the shim itself.
struct Real<'a> {
    program: PathBuf,
    entered: &'a Entered,
}

impl Real<'_> {
    /// What git prints for `args`, line by line. `None` when git fails.
    fn lines(&self, args: &[&OsStr], own: bool) -> Option<Vec<String>> {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        if own {
            // The question is about the worktree named, wherever the
            // environment of the call points.
            for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"] {
                command.env_remove(name);
            }
        }
        self.entered.mark(&mut command);
        let output = command.output().ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8(output.stdout).ok()?;
        Some(text.lines().map(str::to_owned).collect())
    }
}

/// Where a call of git would act.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    /// The git directory all worktrees of the clone share.
    common: String,
    /// The git directory of the working tree itself.
    git_dir: String,
    bare: bool,
}

impl Place {
    /// A main checkout is a working tree whose git directory is the one
    /// all worktrees of the clone share.
    fn is_main_checkout(&self) -> bool {
        self.git_dir == self.common && !self.bare
    }
}

fn place(real: &Real, globals: &[&OsStr], own: bool) -> Option<Place> {
    let question = [
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--absolute-git-dir",
        "--is-bare-repository",
    ];
    let mut args = globals.to_vec();
    args.extend(question.iter().map(OsStr::new));
    let lines = real.lines(&args, own)?;
    let [common, git_dir, bare] = &lines[..] else {
        return None;
    };
    Some(Place {
        common: common.clone(),
        git_dir: git_dir.clone(),
        bare: bare == "true",
    })
}

/// What stderr is told when the daemon said no.
fn refusal(command: &str, code: &str, message: &str) -> String {
    let (next, instead) = match code {
        "no_session" => (
            "Work starts with the brief: it is the receipt of the summon.",
            "vega brief",
        ),
        "held" => (
            "Stop and end the turn: the daemon wakes the seat when the hold is gone. Where it comes from:",
            "vega steering explain <bead>",
        ),
        "closed" | "not_owner" => (
            "The bead is not this seat's work any more: stop and end the turn. What became of it:",
            "vega show <bead>",
        ),
        _ => (
            "Stop working. Who the daemon takes you for, and what waits:",
            "vega",
        ),
    };
    let reason = if message.is_empty() { code } else { message };
    format!("vega: refused: git {command}: {reason}.\nNothing was run. {next}\n  {instead}\n")
}

fn decide(args: &[OsString], entered: &Entered) -> Decision {
    // A Session whose worktree is not known is none the shim can judge.
    let Some(worktree) = session_var(WORKTREE_ENV) else {
        return Decision::Run;
    };
    let Some(at) = subcommand(args) else {
        return Decision::Run;
    };
    let path = env::var_os("PATH");
    let me = core::this_executable();
    let Some(program) = core::resolve_real(TOOL, path.as_deref(), me.as_deref()) else {
        // The pass-through says that there is no git.
        return Decision::Run;
    };
    let real = Real { program, entered };
    let globals: Vec<&OsStr> = args[..at].iter().map(OsString::as_os_str).collect();
    let mut command = args[at].to_string_lossy().into_owned();
    // An alias that stands for a command of git is that command.
    let mut question = globals.clone();
    let key = format!("alias.{command}");
    question.extend(["config", "--get", &key].map(OsStr::new));
    if let Some(alias) = real
        .lines(&question, false)
        .and_then(|lines| lines.into_iter().next())
        && !alias.starts_with('!')
        && let Some(first) = alias.split_whitespace().next()
    {
        command = first.to_owned();
    }
    let guarded = GUARDED.contains(&command.as_str());
    let asked = ASKED.contains(&command.as_str());
    if !guarded && !asked {
        return Decision::Run;
    }

    // Only the clone this Session's worktree belongs to is the shim's
    // business. Where git itself would fail, it shall say so.
    let Some(there) = place(&real, &globals, false) else {
        return Decision::Run;
    };
    let own = [OsStr::new("-C"), worktree.as_os_str()];
    let Some(own) = place(&real, &own, true) else {
        return Decision::Run;
    };
    if own.common != there.common {
        return Decision::Run;
    }
    if guarded && there.is_main_checkout() {
        let main = there.common.strip_suffix("/.git").unwrap_or(&there.common);
        return Decision::Refuse(format!(
            "vega: refused: git {command} in the main checkout ({main}).\n\
             Nothing was run. A seat commits in its own worktree and nowhere else:\n  cd {}\n",
            Path::new(&worktree).display()
        ));
    }
    if !asked {
        return Decision::Run;
    }
    let Some(vega) = session_var(VEGA_ENV) else {
        return Decision::Open(format!("{VEGA_ENV} is not set"));
    };
    match ask::ask(Path::new(&vega), entered, ask::PATIENCE) {
        Answer::Yes => Decision::Run,
        Answer::No { code, message } => Decision::Refuse(refusal(&command, &code, &message)),
        Answer::Unknown { reason } => Decision::Open(reason),
    }
}

/// The shim, run under the name `git`.
pub fn main() -> ExitCode {
    let entered = match core::enter(TOOL) {
        Ok(entered) => entered,
        Err(code) => return code,
    };
    // Outside a Session the shim is not there.
    if session_var(MARKER_ENV).is_some() {
        let args: Vec<OsString> = env::args_os().skip(1).collect();
        // An error of the shim never stands in the way of work: a panic
        // lets the call through like everything else that is not known.
        panic::set_hook(Box::new(|_| {}));
        let decision = panic::catch_unwind(|| decide(&args, &entered));
        let _ = panic::take_hook();
        let decision =
            decision.unwrap_or_else(|_| Decision::Open("the shim failed in itself".to_owned()));
        match decision {
            Decision::Run => {}
            Decision::Open(reason) => {
                eprintln!("vega: the daemon was not asked ({reason}); git runs unchecked");
            }
            Decision::Refuse(told) => {
                eprint!("{told}");
                return ExitCode::from(REFUSED);
            }
        }
    }
    core::exec_real(TOOL, &entered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_command_is_found_past_the_options_of_git_itself() {
        let cases: [(&[&str], Option<usize>); 9] = [
            (&["commit", "-m", "x"], Some(0)),
            (&["-C", "/somewhere", "commit"], Some(2)),
            (&["-c", "user.name=push", "push"], Some(2)),
            (
                &["--git-dir", "push", "--work-tree", "commit", "status"],
                Some(4),
            ),
            (&["--git-dir=/x/.git", "--no-pager", "-p", "log"], Some(3)),
            (
                &[
                    "--namespace",
                    "n",
                    "--config-env",
                    "a=B",
                    "--attr-source",
                    "t",
                    "am",
                ],
                Some(6),
            ),
            (&["--version"], None),
            (&["-C"], None),
            (&[], None),
        ];
        for (args, at) in cases {
            assert_eq!(subcommand(&words(args)), at, "{args:?}");
        }
    }

    #[test]
    fn the_daemon_is_asked_at_commit_and_push_and_nowhere_else() {
        assert_eq!(ASKED, ["commit", "push"]);
        // Every command that is asked about or guarded is one word of git.
        for command in ASKED.iter().chain(GUARDED) {
            assert!(command.chars().all(|c| c.is_ascii_lowercase() || c == '-'));
        }
    }

    #[test]
    fn a_refusal_says_why_and_what_to_run_in_its_place() {
        let none = refusal("commit", "no_session", "session s1 has no brief to work on");
        assert_eq!(
            none,
            "vega: refused: git commit: session s1 has no brief to work on.\n\
             Nothing was run. Work starts with the brief: it is the receipt of the summon.\n  vega brief\n"
        );
        let held = refusal("push", "held", "a hold is in effect");
        assert!(held.starts_with("vega: refused: git push: a hold is in effect.\n"));
        assert!(
            held.ends_with("\n  vega steering explain <bead>\n"),
            "{held}"
        );
        for code in ["closed", "not_owner"] {
            assert!(refusal("commit", code, "x").ends_with("\n  vega show <bead>\n"));
        }
        let ended = refusal("commit", "dead_token", "");
        assert!(ended.starts_with("vega: refused: git commit: dead_token.\n"));
        assert!(ended.ends_with("\n  vega\n"), "{ended}");
    }
}
