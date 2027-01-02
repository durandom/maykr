//! The shims as a Session finds them: first on its PATH, run under the
//! names of the tools, against the real `git` in throwaway repositories, a
//! `bd` of the test and a `maykr` of the test that answers for the daemon.
//! The environment is emptied first: nothing of the host's git
//! configuration, of its hooks or of its PATH takes part.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use maykr_git_lab::{Scratch, clean_env, git_program};
use maykr_shims::{
    ACTIVATE, ACTIVATE_SCRIPT, Commits, MARKER_ENV, MARKER_FILE_ENV, MAYKR_ENV, REFUSED, SHIMS_ENV,
    Session, TOOLS, WORKTREE_ENV, materialise, session_env,
};

/// The shim program of this crate.
const SHIM: &str = env!("CARGO_BIN_EXE_maykr-shim");

fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
    maykr_testkit::put_program(path, text);
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// What the `maykr` of the test says for the daemon.
const MAY: &str = r#"{"type":"work","allowed":true,"why":null}"#;
const NO_BRIEF: &str = r#"{"type":"work","allowed":false,"why":{"code":"no_session","message":"session s-1 has no brief to work on"}}"#;
const HELD: &str = r#"{"type":"work","allowed":false,"why":{"code":"held","message":"a hold on maykr-1 is in effect"}}"#;
const ENDED: &str = r#"{"error":{"code":"dead_token","message":"the token is dead: its session has ended"},"help":[]}"#;
const UNREACHABLE: &str = r#"{"error":{"code":"unreachable","message":"the daemon cannot be reached: unix:/nowhere/d.sock: No such file or directory"},"help":["Check MAYKR_DAEMON"]}"#;

/// A host for the tests: the shims in a directory, a `bd` of the test in
/// another, a `maykr` of the test, and three working trees: the main
/// checkout of a clone, a worktree of that clone for a seat, and a
/// repository that has nothing to do with either. The clone has a remote
/// to push to.
struct Host {
    scratch: Scratch,
    shims: PathBuf,
    tools: PathBuf,
    main: PathBuf,
    worktree: PathBuf,
    other: PathBuf,
    remote: PathBuf,
}

impl Host {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let dir = |name: &str| scratch.path().join(name);
        let host = Self {
            shims: dir("shims"),
            tools: dir("tools"),
            main: dir("main"),
            worktree: dir("seat"),
            other: dir("other"),
            remote: dir("remote.git"),
            scratch,
        };
        for dir in [&host.home(), &host.worktree, &host.other] {
            fs::create_dir_all(dir).expect("a directory");
        }
        materialise(&host.shims, Path::new(SHIM)).expect("the shims");
        // The `bd` of the host: it says what it was called with, warns,
        // leaves a mark and ends with a code of its own.
        let mark = host.mark();
        let bd = format!(
            "#!/bin/sh\necho ran >> '{}'\nprintf 'the real bd:'\n\
             for word in \"$@\"; do printf ' <%s>' \"$word\"; done\necho\n\
             echo 'a warning of bd' >&2\nexit 7\n",
            mark.display()
        );
        script(&host.tools.join("bd"), &bd);
        host.says(MAY, 0);
        host
    }

    /// The same with its repositories: the main checkout and the worktree
    /// of a seat, another one, and the remote.
    fn with_repositories(what: &str) -> Self {
        let host = Self::new(what);
        for repository in [&host.main, &host.other] {
            fs::create_dir_all(repository).expect("mkdir");
            host.real(repository, &["init", "-q", "-b", "main"]);
            fs::write(repository.join("a.txt"), "one\n").expect("a file");
            host.real(repository, &["add", "a.txt"]);
            host.real(repository, &["commit", "-q", "-m", "Begin"]);
        }
        let seat = host.worktree.to_str().expect("text").to_owned();
        host.real(
            &host.main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "maykr/sentinel/maykr-1",
                &seat,
            ],
        );
        let remote = host.remote.to_str().expect("text").to_owned();
        host.real(host.scratch.path(), &["init", "-q", "--bare", &remote]);
        host.real(&host.main, &["remote", "add", "origin", &remote]);
        host
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    /// The file the `bd` of the host leaves when it runs.
    fn mark(&self) -> PathBuf {
        self.scratch.path().join("bd-ran")
    }

    /// The `maykr` of the test, at a path a shell would have to quote.
    fn maykr(&self) -> PathBuf {
        self.scratch.path().join("it's here/maykr")
    }

    /// What the `maykr` of the test keeps: what it was asked, and by whom.
    fn kept(&self) -> PathBuf {
        self.scratch.path().join("maykr-kept")
    }

    /// From now on the `maykr` of the test prints `line` and ends with
    /// `code`. It keeps what it was called with, and the token it was
    /// called by.
    fn says(&self, line: &str, code: u8) {
        let kept = self.kept();
        fs::create_dir_all(&kept).expect("mkdir");
        let text = format!(
            "#!/bin/sh\nprintf '%s|%s\\n' \"$*\" \"${{MAYKR_TOKEN_FILE:-}}\" >> '{kept}/asked'\n\
             echo 'a hint of maykr for nobody' >&2\ncat <<'SAID'\n{line}\nSAID\nexit {code}\n",
            kept = kept.display()
        );
        script(&self.maykr(), &text);
    }

    /// What the `maykr` of the test was asked since the last look, one
    /// line a call: `<arguments>|<token>`.
    fn asked(&self) -> Vec<String> {
        let file = self.kept().join("asked");
        let text = fs::read_to_string(&file).unwrap_or_default();
        let _ = fs::remove_file(file);
        text.lines().map(str::to_owned).collect()
    }

    /// The PATH of a Session: the shims first, then the tools of the host.
    fn path(&self) -> OsString {
        let git = git_program();
        let mut path = self.shims.clone().into_os_string();
        for dir in [&self.tools, git.parent().expect("a directory")] {
            path.push(":");
            path.push(dir);
        }
        path.push(":/usr/bin:/bin");
        path
    }

    /// The clean environment with the shims on PATH. In a Session the
    /// token, the worktree of the seat and its `maykr` are in it too.
    fn env(&self, session: bool) -> Vec<(OsString, OsString)> {
        let mut env = clean_env(&self.home());
        env.retain(|(name, _)| name != "PATH");
        env.push(("PATH".into(), self.path()));
        if session {
            env.push((MARKER_FILE_ENV.into(), "a-session-token".into()));
            env.push((WORKTREE_ENV.into(), self.worktree.clone().into()));
            env.push((MAYKR_ENV.into(), self.maykr().into()));
        }
        env
    }

    /// Runs the real `git`, without any shim, and expects it to succeed.
    fn real(&self, cwd: &Path, args: &[&str]) -> String {
        let mut command = Command::new(git_program());
        command.env_clear().envs(clean_env(&self.home()));
        let output = command
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}: {}", err(&output));
        out(&output).trim().to_owned()
    }

    /// Runs a shim by its place among the shims.
    fn shim(&self, session: bool, cwd: &Path, tool: &str, args: &[&str]) -> Output {
        let mut command = Command::new(self.shims.join(tool));
        command.args(args);
        command.env_clear().envs(self.env(session));
        command.current_dir(cwd).stdin(Stdio::null());
        command.output().expect("the shim runs")
    }

    fn head(&self, tree: &Path) -> String {
        self.real(tree, &["rev-parse", "HEAD"])
    }

    /// Stages a change in a working tree, ready to be committed.
    fn stage(&self, tree: &Path, text: &str) {
        fs::write(tree.join("a.txt"), text).expect("a file");
        self.real(tree, &["add", "a.txt"]);
    }

    /// The branches the remote has.
    fn published(&self) -> String {
        self.real(&self.remote, &["for-each-ref", "--format=%(refname)"])
    }
}

// The shims as files.

#[test]
fn the_shims_are_links_to_the_shim_program_and_making_them_again_changes_nothing() {
    let scratch = Scratch::new("materialise");
    let dir = scratch.path().join("deep/shims");
    let binary = Path::new(SHIM);

    materialise(&dir, binary).unwrap();

    let names = || {
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(), [ACTIVATE, "bd", "git"]);
    assert_eq!(TOOLS, ["bd", "git"]);
    for tool in TOOLS {
        assert_eq!(fs::read_link(dir.join(tool)).unwrap(), binary, "{tool}");
    }
    // What a shell sources is no program.
    let activate = dir.join(ACTIVATE);
    assert_eq!(fs::read_to_string(&activate).unwrap(), ACTIVATE_SCRIPT);
    assert_eq!(
        fs::metadata(&activate).unwrap().permissions().mode() & 0o777,
        0o644
    );
    let made = |name: &str| {
        fs::symlink_metadata(dir.join(name))
            .unwrap()
            .modified()
            .unwrap()
    };
    let before = (made("git"), made(ACTIVATE));
    materialise(&dir, binary).unwrap();
    assert_eq!((made("git"), made(ACTIVATE)), before);
    // A shim somebody changed is put right, be it a file or another link.
    fs::remove_file(dir.join("bd")).unwrap();
    fs::write(dir.join("bd"), "#!/bin/sh\nexec /somewhere/bd \"$@\"\n").unwrap();
    fs::remove_file(dir.join("git")).unwrap();
    std::os::unix::fs::symlink("/somewhere/git", dir.join("git")).unwrap();
    fs::write(&activate, "export PATH=/somewhere\n").unwrap();
    materialise(&dir, binary).unwrap();
    for tool in TOOLS {
        assert_eq!(fs::read_link(dir.join(tool)).unwrap(), binary, "{tool}");
    }
    assert_eq!(fs::read_to_string(&activate).unwrap(), ACTIVATE_SCRIPT);
    assert_eq!(names().len(), 3, "nothing is left beside them");
    // Where the shims go, and what they are, is said in full.
    assert!(materialise(Path::new("shims"), binary).is_err());
    assert!(materialise(&dir, Path::new("maykr-shim")).is_err());
}

#[test]
fn the_shim_program_is_a_tool_only_by_the_name_of_one() {
    let run = Command::new(SHIM)
        .arg("status")
        .env_clear()
        .output()
        .unwrap();

    assert_eq!(run.status.code(), Some(2));
    assert_eq!(out(&run), "");
    assert!(err(&run).contains("one of bd, git"), "{}", err(&run));
}

// The work store tool.

#[test]
fn in_a_session_the_work_store_tool_is_denied_and_nothing_is_run() {
    let host = Host::new("bd-denied");

    let denied = host.shim(true, &host.worktree, "bd", &["ready", "--json"]);

    assert_eq!(denied.status.code(), Some(i32::from(REFUSED)));
    assert_eq!(out(&denied), "");
    let said = err(&denied);
    // A hint of maykr begins as every other does: the house text names it.
    assert!(said.starts_with("maykr: refused: bd: "), "{said}");
    assert!(said.contains("Nothing was run"), "{said}");
    assert!(said.contains("\n  maykr ready\n"), "{said}");
    assert!(!host.mark().exists(), "the real tool ran");
    // The daemon is not asked: the answer is always the same.
    assert_eq!(host.asked(), [""; 0]);
}

#[test]
fn the_denial_names_the_maykr_command_for_what_was_asked() {
    let host = Host::new("bd-hints");
    let cases: [(&[&str], &str); 12] = [
        (&["show", "maykr-7"], "maykr show <bead>"),
        (&["list", "--status", "open"], "maykr list"),
        (
            &["create", "--title", "x"],
            "maykr create <kind> \"<title>\"",
        ),
        (&["update", "maykr-7", "--claim"], "maykr update <bead>"),
        (
            &["comment", "maykr-7", "x"],
            "maykr comment <bead> \"<text>\"",
        ),
        (
            &["label", "add", "maykr-7", "x"],
            "maykr label add|remove <bead> <label>",
        ),
        (
            &["dep", "add", "a", "b"],
            "maykr dep add|remove <bead> <on>",
        ),
        (&["close", "maykr-7", "--reason", "x"], "maykr report done"),
        (&["prime"], "maykr brief"),
        // A flag before the word, a word nobody knows, and no word at all.
        (&["--json", "ready"], "maykr ready"),
        (&["dolt", "push"], "maykr --help"),
        (&[], "maykr --help"),
    ];
    for (args, instead) in cases {
        let denied = host.shim(true, &host.worktree, "bd", args);
        assert_eq!(denied.status.code(), Some(i32::from(REFUSED)), "{args:?}");
        assert!(err(&denied).contains(instead), "{args:?}: {}", err(&denied));
    }
    assert!(!host.mark().exists());
}

#[test]
fn outside_a_session_the_work_store_tool_is_the_one_of_the_host() {
    let host = Host::new("bd-through");

    let through = host.shim(false, &host.other, "bd", &["show", "a bead", "--json"]);

    // Its output, its warning and its exit code, and nothing added.
    assert_eq!(out(&through), "the real bd: <show> <a bead> <--json>\n");
    assert_eq!(err(&through), "a warning of bd\n");
    assert_eq!(through.status.code(), Some(7));
    assert!(host.mark().exists());
    // The token in a file marks a Session as the token itself does.
    let mut command = Command::new(host.shims.join("bd"));
    command.arg("ready");
    command
        .env_clear()
        .envs(host.env(false))
        .env(MARKER_FILE_ENV, "/state/token");
    let refused = command.output().unwrap().status.code();
    assert_eq!(refused, Some(i32::from(REFUSED)));
    // An empty token is no token.
    let mut command = Command::new(host.shims.join("bd"));
    command.arg("ready");
    command
        .env_clear()
        .envs(host.env(false))
        .env(MARKER_ENV, "");
    assert_eq!(command.output().unwrap().status.code(), Some(7));
}

#[test]
fn a_shim_never_runs_itself_and_says_when_the_tool_is_not_there() {
    let host = Host::new("bd-none");
    // The shims are on PATH twice, once by another name, and no `bd`.
    let alias = host.scratch.path().join("also-shims");
    std::os::unix::fs::symlink(&host.shims, &alias).unwrap();
    let mut path = host.shims.clone().into_os_string();
    path.push(":");
    path.push(&alias);
    path.push(":/usr/bin:/bin");
    let mut command = Command::new(host.shims.join("bd"));
    command.arg("ready");
    command
        .env_clear()
        .envs(clean_env(&host.home()))
        .env("PATH", &path);

    let none = command.output().unwrap();

    assert_eq!(none.status.code(), Some(127));
    assert_eq!(out(&none), "");
    assert!(
        err(&none).starts_with("bd: command not found ("),
        "{}",
        err(&none)
    );
    assert_eq!(err(&none).lines().count(), 1);
}

// The guard of the main checkout.

#[test]
#[ignore = "full check: needs the real git"]
fn in_a_session_a_commit_in_the_main_checkout_is_refused() {
    let host = Host::with_repositories("git-refused");
    host.stage(&host.main, "changed in the main checkout\n");
    let before = host.head(&host.main);

    let refused = host.shim(true, &host.main, "git", &["commit", "-m", "Oops"]);

    assert_eq!(refused.status.code(), Some(i32::from(REFUSED)));
    assert_eq!(out(&refused), "");
    let said = err(&refused);
    assert!(
        said.contains("refused: git commit in the main checkout"),
        "{said}"
    );
    let there = format!("cd {}", host.worktree.display());
    assert!(said.contains(&there), "{said}");
    assert_eq!(host.head(&host.main), before, "a commit was made");
    // What was staged is still staged: the shim ran nothing.
    assert_eq!(
        host.real(&host.main, &["diff", "--cached", "--name-only"]),
        "a.txt"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_guard_finds_the_main_checkout_however_the_call_names_it() {
    let host = Host::with_repositories("git-named");
    host.stage(&host.main, "changed\n");
    let before = host.head(&host.main);
    let main = host.main.to_str().unwrap();
    let git_dir = format!("--git-dir={main}/.git");
    let work_tree = format!("--work-tree={main}");
    let calls: [&[&str]; 9] = [
        // From the seat's own worktree, with the options of git itself.
        &["-C", main, "commit", "-m", "x"],
        &["-c", "user.name=Somebody", "-C", main, "commit", "-m", "x"],
        &[&git_dir, &work_tree, "commit", "-m", "x"],
        &[
            "--git-dir",
            &git_dir[10..],
            "--work-tree",
            main,
            "commit",
            "-m",
            "x",
        ],
        &["--no-pager", "-C", main, "commit", "-m", "x"],
        // An alias for a command that commits.
        &["-c", "alias.ci=commit", "-C", main, "ci", "-m", "x"],
        &["-c", "alias.ci=commit -v", "-C", main, "ci", "-m", "x"],
        // Other commands that put commits on the branch that is out.
        &["-C", main, "merge", "maykr/sentinel/maykr-1"],
        &["-C", main, "cherry-pick", "maykr/sentinel/maykr-1"],
    ];
    for call in calls {
        let refused = host.shim(true, &host.worktree, "git", call);
        assert_eq!(
            refused.status.code(),
            Some(i32::from(REFUSED)),
            "{call:?}: {}",
            err(&refused)
        );
        assert_eq!(host.head(&host.main), before, "{call:?}");
    }
    for command in ["revert", "rebase", "am", "pull"] {
        let refused = host.shim(true, &host.main, "git", &[command]);
        assert_eq!(refused.status.code(), Some(i32::from(REFUSED)), "{command}");
    }
    // The environment of the call may name the main checkout too.
    let mut command = Command::new(host.shims.join("git"));
    command.args(["commit", "-m", "x"]);
    command.env_clear().envs(host.env(true));
    command
        .env("GIT_DIR", host.main.join(".git"))
        .env("GIT_WORK_TREE", &host.main);
    let refused = command.current_dir(&host.worktree).output().unwrap();
    assert_eq!(
        refused.status.code(),
        Some(i32::from(REFUSED)),
        "{}",
        err(&refused)
    );
    assert_eq!(host.head(&host.main), before);
}

// No work without a claim.

#[test]
#[ignore = "full check: needs the real git"]
fn in_a_session_that_may_work_a_seat_commits_in_its_own_worktree() {
    let host = Host::with_repositories("git-worktree");
    host.stage(&host.worktree, "the work of the seat\n");
    let before = host.head(&host.worktree);

    let made = host.shim(true, &host.worktree, "git", &["commit", "-q", "-m", "Work"]);

    assert_eq!(made.status.code(), Some(0), "{}", err(&made));
    // The original ran untouched: the shim added nothing, and what `maykr`
    // says beside its answer reaches nobody.
    assert_eq!((out(&made).as_str(), err(&made).as_str()), ("", ""));
    assert_ne!(host.head(&host.worktree), before);
    // The daemon was asked once, by the token of the Session.
    assert_eq!(host.asked(), ["may-work --json|a-session-token"]);
    // From elsewhere too, named with -C, and by an alias.
    host.stage(&host.worktree, "more work\n");
    let seat = host.worktree.to_str().unwrap();
    let call = ["-C", seat, "-c", "alias.ci=commit -q", "ci", "-m", "More"];
    let made = host.shim(true, &host.main, "git", &call);
    assert_eq!(made.status.code(), Some(0), "{}", err(&made));
    assert_eq!(host.asked().len(), 1);
}

#[test]
#[ignore = "full check: needs the real git"]
fn without_a_claim_a_commit_is_refused_with_the_reason_and_the_command_to_use() {
    let host = Host::with_repositories("git-no-claim");
    host.stage(&host.worktree, "work nobody asked for\n");
    let before = host.head(&host.worktree);
    // The CLI ends with 1 when the daemon says no.
    host.says(NO_BRIEF, 1);
    let seat = host.worktree.to_str().unwrap();
    let calls: [&[&str]; 4] = [
        &["commit", "-m", "Work"],
        &["commit", "--amend", "--no-edit", "--no-verify"],
        &["-C", seat, "commit", "-m", "Work"],
        &["-c", "alias.ci=commit", "ci", "-m", "Work"],
    ];
    for call in calls {
        let refused = host.shim(true, &host.worktree, "git", call);

        assert_eq!(refused.status.code(), Some(i32::from(REFUSED)), "{call:?}");
        assert_eq!(out(&refused), "", "{call:?}");
        assert_eq!(
            err(&refused),
            "maykr: refused: git commit: session s-1 has no brief to work on.\n\
             Nothing was run. Work starts with the brief: it is the receipt of the summon.\n  maykr brief\n",
            "{call:?}"
        );
        assert_eq!(host.head(&host.worktree), before, "{call:?}: a commit");
        assert_eq!(host.asked(), ["may-work --json|a-session-token"]);
    }
    // What was staged is still staged: the shim ran nothing.
    assert_eq!(
        host.real(&host.worktree, &["diff", "--cached", "--name-only"]),
        "a.txt"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn under_a_hold_nothing_is_published_and_after_it_the_push_is_the_real_one() {
    let host = Host::with_repositories("git-push");
    let push = [
        "push",
        "-q",
        "origin",
        "HEAD:refs/heads/maykr/sentinel/maykr-1",
    ];
    host.says(HELD, 1);

    let refused = host.shim(true, &host.worktree, "git", &push);

    assert_eq!(refused.status.code(), Some(i32::from(REFUSED)));
    assert_eq!(out(&refused), "");
    let said = err(&refused);
    assert!(
        said.starts_with(
            "maykr: refused: git push: a hold on maykr-1 is in effect.\nNothing was run. "
        ),
        "{said}"
    );
    assert!(
        said.ends_with("\n  maykr steering explain <bead>\n"),
        "{said}"
    );
    assert_eq!(host.published(), "", "the remote was written to");
    // A commit is refused for the same reason, and a Session that has
    // ended is told so.
    host.stage(&host.worktree, "work under a hold\n");
    let refused = host.shim(true, &host.worktree, "git", &["commit", "-m", "Work"]);
    assert_eq!(refused.status.code(), Some(i32::from(REFUSED)));
    host.says(ENDED, 1);
    let refused = host.shim(true, &host.worktree, "git", &push);
    assert_eq!(refused.status.code(), Some(i32::from(REFUSED)));
    assert!(
        err(&refused).contains("the token is dead: its session has ended"),
        "{}",
        err(&refused)
    );
    assert_eq!(host.published(), "");

    // The hold is gone.
    host.says(MAY, 0);
    let _ = host.asked();
    let pushed = host.shim(true, &host.worktree, "git", &push);
    assert_eq!(pushed.status.code(), Some(0), "{}", err(&pushed));
    assert_eq!(err(&pushed), "");
    assert_eq!(host.published(), "refs/heads/maykr/sentinel/maykr-1");
    assert_eq!(host.asked(), ["may-work --json|a-session-token"]);
    // A push from the main checkout is the Session's clone too.
    host.says(HELD, 1);
    let refused = host.shim(true, &host.main, "git", &["push", "origin", "main"]);
    assert_eq!(refused.status.code(), Some(i32::from(REFUSED)));
    assert_eq!(host.published(), "refs/heads/maykr/sentinel/maykr-1");
}

#[test]
#[ignore = "full check: needs the real git"]
fn when_the_daemon_cannot_be_asked_the_call_goes_through_with_one_line() {
    let host = Host::with_repositories("git-open");
    let commit = |host: &Host, env: &[(&str, &str)], nth: usize| {
        host.stage(&host.worktree, &format!("work, {nth}\n"));
        let before = host.head(&host.worktree);
        let mut command = Command::new(host.shims.join("git"));
        command.args(["commit", "-q", "-m", "Work"]);
        command.env_clear().envs(host.env(true));
        for (name, value) in env {
            command.env(name, value);
        }
        let made = command.current_dir(&host.worktree).output().unwrap();
        assert_eq!(made.status.code(), Some(0), "{nth}: {}", err(&made));
        assert_eq!(out(&made), "", "{nth}");
        assert_ne!(host.head(&host.worktree), before, "{nth}: no commit");
        let said = err(&made);
        assert_eq!(said.lines().count(), 1, "{nth}: {said}");
        assert!(
            said.starts_with("maykr: the daemon was not asked (")
                && said.ends_with("); git runs unchecked\n"),
            "{nth}: {said}"
        );
        said
    };

    // The daemon is not there: the CLI says so and ends with 1.
    host.says(UNREACHABLE, 1);
    let said = commit(&host, &[], 0);
    assert!(said.contains("the daemon cannot be reached"), "{said}");
    // The daemon could not find out.
    host.says(
        r#"{"type":"work","allowed":false,"why":{"code":"unavailable","message":"the work store is away"}}"#,
        1,
    );
    assert!(commit(&host, &[], 1).contains("the work store is away"));
    // What answers is no `maykr` a shim can read, or ends without a word.
    host.says("work: allowed", 0);
    commit(&host, &[], 2);
    script(&host.maykr(), "#!/bin/sh\nexit 3\n");
    commit(&host, &[], 3);
    // There is no `maykr`, the Session names none, or names it by half.
    fs::remove_file(host.maykr()).unwrap();
    assert!(commit(&host, &[], 4).contains("cannot be run"));
    assert!(commit(&host, &[(MAYKR_ENV, "")], 5).contains("MAYKR_BIN is not set"));
    assert!(commit(&host, &[(MAYKR_ENV, "maykr")], 6).contains("not an absolute path"));
}

#[test]
fn a_maykr_that_does_not_answer_is_waited_for_only_so_long() {
    use maykr_shims::ask::{Answer, ask};
    use std::time::{Duration, Instant};

    let host = Host::new("git-slow");
    script(&host.maykr(), "#!/bin/sh\nexec /bin/sleep 20\n");
    let entered = maykr_shims::core::enter("git").expect("no shim is in the way");
    let asked = Instant::now();

    let answer = ask(&host.maykr(), &entered, Duration::from_millis(300));

    assert!(asked.elapsed() < Duration::from_secs(10));
    let Answer::Unknown { reason } = answer else {
        panic!("an answer nobody gave: {answer:?}");
    };
    assert!(reason.contains("no answer within"), "{reason}");
    // And an answer in time is read.
    host.says(HELD, 1);
    let answer = ask(&host.maykr(), &entered, Duration::from_secs(20));
    assert!(matches!(answer, Answer::No { code, .. } if code == "held"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn in_a_session_everything_else_is_the_real_git_with_its_output_and_its_exit_code() {
    let host = Host::with_repositories("git-through");
    // Nothing here is the daemon's concern: a "no" changes nothing.
    host.says(HELD, 1);
    let head = host.head(&host.main);
    // Reading in the main checkout is nobody's concern.
    let read = host.shim(true, &host.main, "git", &["rev-parse", "HEAD"]);
    assert_eq!(
        (out(&read).trim(), err(&read).as_str()),
        (head.as_str(), "")
    );
    assert_eq!(read.status.code(), Some(0));
    let log = host.shim(true, &host.main, "git", &["log", "--format=%s"]);
    assert_eq!(out(&log), "Begin\n");
    // A failure of git is that failure: the same words, the same code.
    let call = ["rev-parse", "--verify", "no-such-branch"];
    let failed = host.shim(true, &host.main, "git", &call);
    let mut real = Command::new(git_program());
    real.args(call).env_clear().envs(clean_env(&host.home()));
    let real = real.current_dir(&host.main).output().unwrap();
    assert_eq!(failed.status.code(), real.status.code());
    assert_eq!(failed.status.code(), Some(128));
    assert_eq!((out(&failed), err(&failed)), (out(&real), err(&real)));
    // No repository at all, no command at all, a flag alone.
    let nowhere = host.shim(true, host.scratch.path(), "git", &["commit", "-m", "x"]);
    assert_eq!(nowhere.status.code(), Some(128), "{}", err(&nowhere));
    let version = host.shim(true, &host.main, "git", &["--version"]);
    assert!(out(&version).starts_with("git version "));
    let bare = host.shim(true, &host.main, "git", &[]);
    assert_eq!(bare.status.code(), Some(1));
    // Work in the seat's worktree that is neither a commit nor a push.
    fs::write(host.worktree.join("b.txt"), "new\n").unwrap();
    for call in [
        &["add", "b.txt"][..],
        &["status", "--porcelain"],
        &["stash"],
        &["fetch", "origin"],
        &["merge", "main"],
        &["rebase", "main"],
        &["stash", "pop"],
        &["branch", "aside"],
        &["tag", "v1"],
    ] {
        let ran = host.shim(true, &host.worktree, "git", call);
        assert_eq!(ran.status.code(), Some(0), "{call:?}: {}", err(&ran));
    }
    assert_eq!(host.asked(), [""; 0], "the daemon was asked");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_repository_that_is_not_the_sessions_is_none_of_the_shims_business() {
    let host = Host::with_repositories("git-other");
    // What the test suite of a Project does: a repository of its own, with
    // commits in its main checkout and pushes to a remote of its own. No
    // claim is needed for it, and the daemon is not asked.
    host.says(NO_BRIEF, 1);
    host.stage(&host.other, "a test of the project\n");
    let before = host.head(&host.other);

    let made = host.shim(true, &host.other, "git", &["commit", "-q", "-m", "A test"]);

    assert_eq!(made.status.code(), Some(0), "{}", err(&made));
    assert_eq!(err(&made), "");
    assert_ne!(host.head(&host.other), before);
    let remote = host.remote.to_str().unwrap();
    let pushed = host.shim(
        true,
        &host.other,
        "git",
        &["push", "-q", remote, "main:refs/heads/a-test"],
    );
    assert_eq!(pushed.status.code(), Some(0), "{}", err(&pushed));
    assert_eq!(host.asked(), [""; 0]);
}

#[test]
#[ignore = "full check: needs the real git"]
fn outside_a_session_the_shim_is_not_there() {
    let host = Host::with_repositories("git-outside");
    host.says(NO_BRIEF, 1);
    host.stage(&host.main, "the Slayer's own change\n");
    let before = host.head(&host.main);

    let made = host.shim(false, &host.main, "git", &["commit", "-q", "-m", "Mine"]);

    assert_eq!(made.status.code(), Some(0), "{}", err(&made));
    assert_eq!((out(&made).as_str(), err(&made).as_str()), ("", ""));
    assert_ne!(host.head(&host.main), before);
    // A token without a worktree is no Session the shim can judge, and a
    // worktree without a token is no Session at all.
    let halves = [
        (MARKER_ENV, "a-token".into()),
        (WORKTREE_ENV, host.worktree.clone().into_os_string()),
    ];
    for (nth, (name, value)) in halves.into_iter().enumerate() {
        host.stage(&host.main, &format!("one more, {nth}\n"));
        let mut command = Command::new(host.shims.join("git"));
        command.args(["commit", "-q", "-m", "Mine"]);
        command
            .env_clear()
            .envs(host.env(false))
            .env(MAYKR_ENV, host.maykr())
            .env(name, value);
        let made = command.current_dir(&host.main).output().unwrap();
        assert_eq!(made.status.code(), Some(0), "{name}: {}", err(&made));
    }
    assert_eq!(host.asked(), [""; 0]);
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_shims_are_found_first_on_the_path_of_a_session() {
    let host = Host::with_repositories("path");
    host.stage(&host.main, "changed\n");
    // Not the shim by its place but the name alone, as an agent types it.
    let run = |tool: &str, args: &[&str]| {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "\"$@\"", "sh", tool]).args(args);
        command.env_clear().envs(host.env(true));
        command.current_dir(&host.main).output().unwrap()
    };

    assert_eq!(
        run("bd", &["ready"]).status.code(),
        Some(i32::from(REFUSED))
    );
    assert_eq!(
        run("git", &["commit", "-m", "x"]).status.code(),
        Some(i32::from(REFUSED))
    );
    assert_eq!(
        run("git", &["status", "--porcelain"]).status.code(),
        Some(0)
    );
}

// The environment of a Session.

/// A stand-in for `maykr` at a path a shell must quote: it keeps what it
/// was called with and what it was sent, and answers as the helper does.
fn helper(host: &Host, answer: &str) -> PathBuf {
    let path = host.maykr();
    let kept = host.scratch.path().join("helper");
    fs::create_dir_all(&kept).unwrap();
    let text = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{kept}/argv'\ncat >> '{kept}/stdin'\nprintf '{answer}'\n",
        kept = kept.display()
    );
    script(&path, &text);
    path
}

/// Runs `git credential <operation>` in the seat's worktree with the
/// environment of a Session, and a helper of the host's own configured
/// that must never be asked.
fn credential(host: &Host, maykr: &Path, operation: &str, input: &str) -> Output {
    let other = host.tools.join("other-helper");
    let asked = host.scratch.path().join("other-helper-asked");
    script(
        &other,
        &format!("#!/bin/sh\necho asked >> '{}'\n", asked.display()),
    );
    let global = host.home().join("gitconfig");
    let text = format!("[credential]\n\thelper = {}\n", other.display());
    fs::write(&global, text).unwrap();

    let session = Session {
        shims: host.shims.clone(),
        path: host.path(),
        worktree: host.worktree.clone(),
        maykr: maykr.to_owned(),
        commits: Commits::Nobody,
    };
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "\"$@\"", "sh", "git", "credential", operation]);
    command.env_clear().envs(clean_env(&host.home()));
    command
        .env("GIT_CONFIG_GLOBAL", &global)
        .env(MARKER_ENV, "a-session-token");
    command.envs(session_env(&session));
    command.current_dir(&host.worktree);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

const ASKED: &str = "protocol=https\nhost=forge.example\npath=slayer/maykr.git\n\n";

#[test]
fn the_environment_of_a_session_puts_the_shims_first_and_names_the_worktree() {
    let session = Session {
        shims: "/state/shims".into(),
        path: "/usr/local/bin:/usr/bin".into(),
        worktree: "/state/worktrees/bead/sentinel/maykr-1".into(),
        maykr: "/opt/maykr/bin/maykr".into(),
        commits: Commits::Nobody,
    };

    let env = session_env(&session);

    let value = |name: &str| {
        let found = env.iter().find(|(key, _)| key == name);
        found
            .unwrap_or_else(|| panic!("no {name}"))
            .1
            .to_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(value("PATH"), "/state/shims:/usr/local/bin:/usr/bin");
    assert_eq!(value(SHIMS_ENV), "/state/shims");
    assert_eq!(
        value(WORKTREE_ENV),
        "/state/worktrees/bead/sentinel/maykr-1"
    );
    assert_eq!(value(MAYKR_ENV), "/opt/maykr/bin/maykr");
    assert_eq!(value("GIT_TERMINAL_PROMPT"), "0");
    assert_eq!(
        value("GIT_CONFIG_VALUE_1"),
        "!'/opt/maykr/bin/maykr' git-credential"
    );
    // The token of the Session is the launch's to set, and no secret and
    // no address of a remote is in what is set here.
    let markers = [MARKER_ENV, MARKER_FILE_ENV];
    assert!(
        env.iter()
            .all(|(name, _)| markers.iter().all(|marker| name != marker))
    );
    let names: Vec<&str> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
    assert_eq!(names.len(), 20, "{names:?}");
    // git counts from nought: an entry past the count would not be read.
    assert_eq!(value("GIT_CONFIG_COUNT"), "5");
    assert_eq!(value("GIT_CONFIG_KEY_3"), "user.useConfigOnly");
    assert_eq!(value("GIT_CONFIG_VALUE_3"), "true");
}

/// The Session that acts as the user of its host has the name and the login
/// its git has there: nothing set for it touches either.
#[test]
fn the_environment_of_a_session_that_acts_as_its_user_leaves_name_and_login_alone() {
    let session = Session {
        shims: "/state/shims".into(),
        path: "/usr/bin".into(),
        worktree: "/state/worktrees/uac".into(),
        maykr: "/opt/maykr/bin/maykr".into(),
        commits: Commits::User,
    };

    let env = session_env(&session);

    let of_git = env.iter().filter_map(|(name, value)| {
        let (name, value) = (name.to_str().unwrap(), value.to_str().unwrap());
        name.starts_with("GIT_").then_some((name, value))
    });
    assert_eq!(
        of_git.collect::<Vec<_>>(),
        [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "user.useConfigOnly"),
            ("GIT_CONFIG_VALUE_0", "true"),
        ]
    );
}

/// What `git commit` in the seat's worktree does in a Session whose commits
/// are by `commits`, on a host whose git has this configuration. Gives who
/// the commit is by, author and committer, or what git said.
fn commits(host: &Host, commits: Commits, configured: &str) -> Result<String, String> {
    let global = host.home().join("gitconfig");
    fs::write(&global, configured).unwrap();
    let session = Session {
        shims: host.shims.clone(),
        path: host.path(),
        worktree: host.worktree.clone(),
        maykr: host.maykr(),
        commits,
    };
    let git = |args: &[&str]| {
        let mut command = Command::new(git_program());
        command.env_clear().envs(clean_env(&host.home()));
        for role in ["AUTHOR", "COMMITTER"] {
            for what in ["NAME", "EMAIL"] {
                command.env_remove(format!("GIT_{role}_{what}"));
            }
        }
        command.env("GIT_CONFIG_GLOBAL", &global);
        command.envs(session_env(&session));
        command.current_dir(&host.worktree).args(args);
        command.output().unwrap()
    };
    let made = git(&["commit", "-q", "--allow-empty", "-m", "Work"]);
    if !made.status.success() {
        return Err(err(&made));
    }
    let by = git(&["log", "-1", "--format=%an <%ae>, %cn <%ce>"]);
    Ok(out(&by).trim().to_owned())
}

/// A git that has the name and the address of a person in every place it
/// looks for one.
const PERSON: &str = "[user]\n\tname = Some Person\n\temail = person@example.invalid\n\
                      [author]\n\tname = Some Person\n\temail = person@example.invalid\n\
                      [committer]\n\tname = Some Person\n\temail = person@example.invalid\n";

/// A host that signs every commit looks for the key of the committer, or has
/// that of the person: a commit of the Project's name needs neither.
#[test]
#[ignore = "full check: needs the real git"]
fn a_commit_in_the_name_of_the_project_is_not_signed_by_the_person_of_the_host() {
    let host = Host::with_repositories("signed");
    let signs = format!("{PERSON}[commit]\n\tgpgSign = true\n[gpg]\n\tprogram = /usr/bin/false\n");
    let bot = Commits::By {
        name: "Widget Factory".to_owned(),
        email: "factory@example.invalid".to_owned(),
    };
    let by = "Widget Factory <factory@example.invalid>";
    assert_eq!(commits(&host, bot, &signs), Ok(format!("{by}, {by}")));

    // Who commits as the person signs as the person, too.
    let refused = commits(&host, Commits::User, &signs).unwrap_err();
    assert!(refused.contains("failed to sign"), "{refused}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_commit_of_a_session_is_by_whom_it_was_given_and_else_by_nobody() {
    let host = Host::with_repositories("author");
    let name = "widget-factory[bot]";
    let email = "7+widget-factory[bot]@example.invalid";
    let bot = || Commits::By {
        name: name.to_owned(),
        email: email.to_owned(),
    };

    for configured in ["", PERSON] {
        let by = commits(&host, bot(), configured);
        assert_eq!(by, Ok(format!("{name} <{email}>, {name} <{email}>")));
        // Nobody was named: no guess, and not the person whose host it is.
        let refused = commits(&host, Commits::Nobody, configured).unwrap_err();
        assert!(refused.contains("empty ident name"), "{refused}");
        assert!(!refused.contains("git config"), "{refused}");
    }

    // The user of the host: what its git has, and no guess where it has none.
    let person = "Some Person <person@example.invalid>";
    assert_eq!(
        commits(&host, Commits::User, PERSON),
        Ok(format!("{person}, {person}"))
    );
    let refused = commits(&host, Commits::User, "").unwrap_err();
    assert!(refused.contains("auto-detection is disabled"), "{refused}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_git_of_a_session_asks_maykr_for_its_credential_and_nobody_else() {
    let host = Host::with_repositories("credential");
    let maykr = helper(&host, "username=x-token\\npassword=from-the-daemon\\n");
    let config = fs::read(host.main.join(".git/config")).unwrap();

    let filled = credential(&host, &maykr, "fill", ASKED);

    assert!(filled.status.success(), "{}", err(&filled));
    let said = out(&filled);
    assert!(said.contains("username=x-token\n"), "{said}");
    assert!(said.contains("password=from-the-daemon\n"), "{said}");
    // The helper was asked as `maykr git-credential get`, and git named the
    // repository, as the helper needs it.
    let kept = host.scratch.path().join("helper");
    assert_eq!(
        fs::read_to_string(kept.join("argv")).unwrap(),
        "git-credential\nget\n"
    );
    let sent = fs::read_to_string(kept.join("stdin")).unwrap();
    for line in [
        "protocol=https",
        "host=forge.example",
        "path=slayer/maykr.git",
    ] {
        assert!(
            sent.lines().any(|sent| sent == line),
            "{line} is not in:\n{sent}"
        );
    }
    // The helper of the host's own configuration was not asked.
    assert!(!host.scratch.path().join("other-helper-asked").exists());

    // After a push that went well git tells its helpers to keep the
    // credential. Nothing keeps it.
    let approved = credential(&host, &maykr, "approve", &said);
    assert!(approved.status.success(), "{}", err(&approved));
    assert!(!host.scratch.path().join("other-helper-asked").exists());
    assert_eq!(fs::read(host.main.join(".git/config")).unwrap(), config);
    let home: Vec<_> = fs::read_dir(host.home())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(home, ["gitconfig"], "nothing was written into the home");
    let kept_config = fs::read_to_string(host.main.join(".git/config")).unwrap();
    assert!(!kept_config.contains("[credential"), "{kept_config}");
    assert!(!kept_config.contains("helper"), "{kept_config}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_helper_that_has_nothing_ends_the_asking() {
    let host = Host::with_repositories("credential-none");
    let maykr = helper(&host, "quit=true\\n");

    let filled = credential(&host, &maykr, "fill", ASKED);

    // No other helper, no prompt, no credential: git gives up.
    assert!(!filled.status.success());
    assert!(!out(&filled).contains("password="), "{}", out(&filled));
    assert!(!host.scratch.path().join("other-helper-asked").exists());
}
