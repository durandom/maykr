//! The shims as a Session finds them: first on its PATH, run by the shell
//! of the host and by `dash` where there is one, against the real `git` in
//! throwaway repositories and a `bd` of the test. The environment is
//! emptied first: nothing of the host's git configuration, of its hooks or
//! of its PATH takes part.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use vega_git_lab::{Scratch, clean_env, git_program};
use vega_shims::{MARKER_ENV, REFUSED, SHIMS, Session, WORKTREE_ENV, materialise, session_env};

/// The shells a shim is run by: the one of the host, and `dash`, which is
/// the `/bin/sh` of the CI's host, where it is there.
fn shells() -> Vec<&'static str> {
    let mut shells = vec!["/bin/sh"];
    if Path::new("/bin/dash").exists() {
        shells.push("/bin/dash");
    }
    shells
}

fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
    fs::write(path, text).expect("a script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A host for the tests: the shims in a directory, a `bd` of the test in
/// another, and three working trees: the main checkout of a clone, a
/// worktree of that clone for a seat, and a repository that has nothing to
/// do with either.
struct Host {
    scratch: Scratch,
    shims: PathBuf,
    tools: PathBuf,
    main: PathBuf,
    worktree: PathBuf,
    other: PathBuf,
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
            scratch,
        };
        fs::create_dir_all(host.home()).expect("a home");
        materialise(&host.shims).expect("the shims");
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
            &["worktree", "add", "-q", "-b", "vega/sentinel/vega-1", &seat],
        );
        host
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    /// The file the `bd` of the host leaves when it runs.
    fn mark(&self) -> PathBuf {
        self.scratch.path().join("bd-ran")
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
    /// token and the worktree of the seat are in it too.
    fn env(&self, session: bool) -> Vec<(OsString, OsString)> {
        let mut env = clean_env(&self.home());
        env.retain(|(name, _)| name != "PATH");
        env.push(("PATH".into(), self.path()));
        if session {
            env.push((MARKER_ENV.into(), "a-session-token".into()));
            env.push((WORKTREE_ENV.into(), self.worktree.clone().into()));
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

    /// Runs a shim by a shell, as `<shell> <shim> <arguments>`.
    fn shim(&self, shell: &str, session: bool, cwd: &Path, tool: &str, args: &[&str]) -> Output {
        let mut command = Command::new(shell);
        command.arg(self.shims.join(tool)).args(args);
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
}

// The shims as files.

#[test]
fn the_shims_are_written_as_executables_and_writing_them_again_changes_nothing() {
    let scratch = Scratch::new("materialise");
    let dir = scratch.path().join("deep/shims");

    materialise(&dir).unwrap();

    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["bd", "git"]);
    for shim in SHIMS {
        let path = dir.join(shim.name);
        assert_eq!(fs::read_to_string(&path).unwrap(), shim.script);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(shim.script.starts_with("#!/bin/sh\n"), "{}", shim.name);
    }
    let written = fs::metadata(dir.join("git")).unwrap().modified().unwrap();
    materialise(&dir).unwrap();
    assert_eq!(
        fs::metadata(dir.join("git")).unwrap().modified().unwrap(),
        written
    );
    // A shim somebody changed is put right.
    fs::write(dir.join("bd"), "#!/bin/sh\nexec /somewhere/bd \"$@\"\n").unwrap();
    materialise(&dir).unwrap();
    assert_eq!(fs::read_to_string(dir.join("bd")).unwrap(), SHIMS[0].script);
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        2,
        "nothing is left beside them"
    );
    // Where the shims go is said in full.
    assert!(materialise(Path::new("shims")).is_err());
}

#[test]
fn every_shell_reads_the_shims() {
    let host = Host::new("parse");
    for shell in shells() {
        for shim in SHIMS {
            let read = Command::new(shell)
                .arg("-n")
                .arg(host.shims.join(shim.name))
                .output();
            let read = read.unwrap();
            assert!(
                read.status.success(),
                "{shell} {}: {}",
                shim.name,
                err(&read)
            );
        }
    }
}

// The work store tool.

#[test]
fn in_a_session_the_work_store_tool_is_denied_and_nothing_is_run() {
    let host = Host::new("bd-denied");
    for shell in shells() {
        let denied = host.shim(shell, true, &host.worktree, "bd", &["ready", "--json"]);

        assert_eq!(denied.status.code(), Some(REFUSED), "{shell}");
        assert_eq!(out(&denied), "", "{shell}");
        let said = err(&denied);
        assert!(said.contains("Nothing was run"), "{shell}: {said}");
        assert!(said.contains("\n  vega ready\n"), "{shell}: {said}");
        assert!(!host.mark().exists(), "{shell}: the real tool ran");
    }
}

#[test]
fn the_denial_names_the_vega_command_for_what_was_asked() {
    let host = Host::new("bd-hints");
    let cases: [(&[&str], &str); 12] = [
        (&["show", "vega-7"], "vega show <bead>"),
        (&["list", "--status", "open"], "vega list"),
        (
            &["create", "--title", "x"],
            "vega create <kind> \"<title>\"",
        ),
        (&["update", "vega-7", "--claim"], "vega update <bead>"),
        (
            &["comment", "vega-7", "x"],
            "vega comment <bead> \"<text>\"",
        ),
        (
            &["label", "add", "vega-7", "x"],
            "vega label add|remove <bead> <label>",
        ),
        (&["dep", "add", "a", "b"], "vega dep add|remove <bead> <on>"),
        (&["close", "vega-7", "--reason", "x"], "vega report done"),
        (&["prime"], "vega brief"),
        // A flag before the word, a word nobody knows, and no word at all.
        (&["--json", "ready"], "vega ready"),
        (&["dolt", "push"], "vega --help"),
        (&[], "vega --help"),
    ];
    for (args, instead) in cases {
        let denied = host.shim("/bin/sh", true, &host.worktree, "bd", args);
        assert_eq!(denied.status.code(), Some(REFUSED), "{args:?}");
        assert!(err(&denied).contains(instead), "{args:?}: {}", err(&denied));
    }
    assert!(!host.mark().exists());
}

#[test]
fn outside_a_session_the_work_store_tool_is_the_one_of_the_host() {
    let host = Host::new("bd-through");
    for shell in shells() {
        let _ = fs::remove_file(host.mark());

        let through = host.shim(
            shell,
            false,
            &host.other,
            "bd",
            &["show", "a bead", "--json"],
        );

        // Its output, its warning and its exit code, and nothing added.
        assert_eq!(
            out(&through),
            "the real bd: <show> <a bead> <--json>\n",
            "{shell}"
        );
        assert_eq!(err(&through), "a warning of bd\n", "{shell}");
        assert_eq!(through.status.code(), Some(7), "{shell}");
        assert!(host.mark().exists(), "{shell}");
    }
    // An empty token is no token.
    let mut command = Command::new("/bin/sh");
    command.arg(host.shims.join("bd")).arg("ready");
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
    for shell in shells() {
        let mut command = Command::new(shell);
        command.arg(host.shims.join("bd")).arg("ready");
        command
            .env_clear()
            .envs(clean_env(&host.home()))
            .env("PATH", &path);

        let none = command.output().unwrap();

        assert_eq!(none.status.code(), Some(127), "{shell}");
        assert_eq!(err(&none), "bd: command not found\n", "{shell}");
    }
}

// The guard of the main checkout.

#[test]
fn in_a_session_a_commit_in_the_main_checkout_is_refused() {
    let host = Host::new("git-refused");
    host.stage(&host.main, "changed in the main checkout\n");
    let before = host.head(&host.main);
    for shell in shells() {
        let refused = host.shim(shell, true, &host.main, "git", &["commit", "-m", "Oops"]);

        assert_eq!(refused.status.code(), Some(REFUSED), "{shell}");
        assert_eq!(out(&refused), "", "{shell}");
        let said = err(&refused);
        assert!(
            said.contains("refused: git commit in the main checkout"),
            "{shell}: {said}"
        );
        let there = format!("cd {}", host.worktree.display());
        assert!(said.contains(&there), "{shell}: {said}");
        assert_eq!(host.head(&host.main), before, "{shell}: a commit was made");
    }
    // What was staged is still staged: the shim ran nothing.
    assert_eq!(
        host.real(&host.main, &["diff", "--cached", "--name-only"]),
        "a.txt"
    );
}

#[test]
fn the_guard_finds_the_main_checkout_however_the_call_names_it() {
    let host = Host::new("git-named");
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
        &["-C", main, "merge", "vega/sentinel/vega-1"],
        &["-C", main, "cherry-pick", "vega/sentinel/vega-1"],
    ];
    for shell in shells() {
        for call in calls {
            let refused = host.shim(shell, true, &host.worktree, "git", call);
            assert_eq!(
                refused.status.code(),
                Some(REFUSED),
                "{shell} {call:?}: {}",
                err(&refused)
            );
            assert_eq!(host.head(&host.main), before, "{shell} {call:?}");
        }
    }
    for command in ["revert", "rebase", "am", "pull"] {
        let refused = host.shim("/bin/sh", true, &host.main, "git", &[command]);
        assert_eq!(refused.status.code(), Some(REFUSED), "{command}");
    }
}

#[test]
fn in_a_session_a_seat_commits_in_its_own_worktree() {
    let host = Host::new("git-worktree");
    for (nth, shell) in shells().into_iter().enumerate() {
        host.stage(&host.worktree, &format!("the work of the seat, {nth}\n"));
        let before = host.head(&host.worktree);

        let made = host.shim(
            shell,
            true,
            &host.worktree,
            "git",
            &["commit", "-q", "-m", "Work"],
        );

        assert_eq!(made.status.code(), Some(0), "{shell}: {}", err(&made));
        assert_eq!(err(&made), "", "{shell}");
        assert_ne!(host.head(&host.worktree), before, "{shell}");
        // From elsewhere too, named with -C.
        host.stage(&host.worktree, &format!("more work, {nth}\n"));
        let seat = host.worktree.to_str().unwrap();
        let call = ["-C", seat, "commit", "-q", "-m", "More"];
        let made = host.shim(shell, true, &host.main, "git", &call);
        assert_eq!(made.status.code(), Some(0), "{shell}: {}", err(&made));
    }
}

#[test]
fn in_a_session_everything_else_is_the_real_git_with_its_output_and_its_exit_code() {
    let host = Host::new("git-through");
    let head = host.head(&host.main);
    for shell in shells() {
        // Reading in the main checkout is nobody's concern.
        let read = host.shim(shell, true, &host.main, "git", &["rev-parse", "HEAD"]);
        assert_eq!(
            (out(&read).trim(), err(&read).as_str()),
            (head.as_str(), ""),
            "{shell}"
        );
        assert_eq!(read.status.code(), Some(0), "{shell}");
        let log = host.shim(shell, true, &host.main, "git", &["log", "--format=%s"]);
        assert_eq!(out(&log), "Begin\n", "{shell}");
        // A failure of git is that failure: the same words, the same code.
        let call = ["rev-parse", "--verify", "no-such-branch"];
        let failed = host.shim(shell, true, &host.main, "git", &call);
        let mut real = Command::new(git_program());
        real.args(call).env_clear().envs(clean_env(&host.home()));
        let real = real.current_dir(&host.main).output().unwrap();
        assert_eq!(failed.status.code(), real.status.code(), "{shell}");
        assert_eq!(failed.status.code(), Some(128), "{shell}");
        assert_eq!(
            (out(&failed), err(&failed)),
            (out(&real), err(&real)),
            "{shell}"
        );
        // No repository at all, no command at all, a flag alone.
        let nowhere = host.shim(
            shell,
            true,
            host.scratch.path(),
            "git",
            &["commit", "-m", "x"],
        );
        assert_eq!(
            nowhere.status.code(),
            Some(128),
            "{shell}: {}",
            err(&nowhere)
        );
        let version = host.shim(shell, true, &host.main, "git", &["--version"]);
        assert!(out(&version).starts_with("git version "), "{shell}");
        let bare = host.shim(shell, true, &host.main, "git", &[]);
        assert_eq!(bare.status.code(), Some(1), "{shell}");
    }
}

#[test]
fn a_repository_that_is_not_the_sessions_is_none_of_the_guards_business() {
    let host = Host::new("git-other");
    for (nth, shell) in shells().into_iter().enumerate() {
        // What the test suite of a Project does: a repository of its own,
        // with commits in its main checkout.
        host.stage(&host.other, &format!("a test of the project, {nth}\n"));
        let before = host.head(&host.other);

        let made = host.shim(
            shell,
            true,
            &host.other,
            "git",
            &["commit", "-q", "-m", "A test"],
        );

        assert_eq!(made.status.code(), Some(0), "{shell}: {}", err(&made));
        assert_ne!(host.head(&host.other), before, "{shell}");
    }
}

#[test]
fn outside_a_session_the_guard_is_not_there() {
    let host = Host::new("git-outside");
    for (nth, shell) in shells().into_iter().enumerate() {
        host.stage(&host.main, &format!("the Slayer's own change, {nth}\n"));
        let before = host.head(&host.main);

        let made = host.shim(
            shell,
            false,
            &host.main,
            "git",
            &["commit", "-q", "-m", "Mine"],
        );

        assert_eq!(made.status.code(), Some(0), "{shell}: {}", err(&made));
        assert_eq!(
            (out(&made).as_str(), err(&made).as_str()),
            ("", ""),
            "{shell}"
        );
        assert_ne!(host.head(&host.main), before, "{shell}");
    }
    // A token without a worktree is no Session the guard knows, and a
    // worktree without a token is no Session at all.
    let halves = [
        (MARKER_ENV, "a-token".into()),
        (WORKTREE_ENV, host.worktree.clone().into_os_string()),
    ];
    for (nth, (name, value)) in halves.into_iter().enumerate() {
        host.stage(&host.main, &format!("one more, {nth}\n"));
        let mut command = Command::new("/bin/sh");
        command
            .arg(host.shims.join("git"))
            .args(["commit", "-q", "-m", "Mine"]);
        command.env_clear().envs(host.env(false)).env(name, value);
        let made = command.current_dir(&host.main).output().unwrap();
        assert_eq!(made.status.code(), Some(0), "{name}: {}", err(&made));
    }
}

#[test]
fn the_shims_are_found_first_on_the_path_of_a_session() {
    let host = Host::new("path");
    host.stage(&host.main, "changed\n");
    // Not `<shell> <shim>` but the name alone, as an agent types it.
    let run = |tool: &str, args: &[&str]| {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "\"$@\"", "sh", tool]).args(args);
        command.env_clear().envs(host.env(true));
        command.current_dir(&host.main).output().unwrap()
    };

    assert_eq!(run("bd", &["ready"]).status.code(), Some(REFUSED));
    assert_eq!(
        run("git", &["commit", "-m", "x"]).status.code(),
        Some(REFUSED)
    );
    assert_eq!(
        run("git", &["status", "--porcelain"]).status.code(),
        Some(0)
    );
}

// The environment of a Session.

/// A stand-in for `vega` at a path a shell must quote: it keeps what it
/// was called with and what it was sent, and answers as the helper does.
fn helper(host: &Host, answer: &str) -> PathBuf {
    let dir = host.scratch.path().join("it's here");
    let path = dir.join("vega");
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
fn credential(host: &Host, vega: &Path, operation: &str, input: &str) -> Output {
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
        vega: vega.to_owned(),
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

const ASKED: &str = "protocol=https\nhost=forge.example\npath=slayer/vega.git\n\n";

#[test]
fn the_environment_of_a_session_puts_the_shims_first_and_names_the_worktree() {
    let session = Session {
        shims: "/state/shims".into(),
        path: "/usr/local/bin:/usr/bin".into(),
        worktree: "/state/worktrees/bead/sentinel/vega-1".into(),
        vega: "/opt/vega/bin/vega".into(),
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
    assert_eq!(value(WORKTREE_ENV), "/state/worktrees/bead/sentinel/vega-1");
    assert_eq!(value("GIT_TERMINAL_PROMPT"), "0");
    assert_eq!(
        value("GIT_CONFIG_VALUE_1"),
        "!'/opt/vega/bin/vega' git-credential"
    );
    // The token of the Session is the launch's to set, and no secret and
    // no address of a remote is in what is set here.
    assert!(env.iter().all(|(name, _)| name != MARKER_ENV));
    let names: Vec<&str> = env.iter().map(|(name, _)| name.to_str().unwrap()).collect();
    assert_eq!(names.len(), 10, "{names:?}");
}

#[test]
fn the_git_of_a_session_asks_vega_for_its_credential_and_nobody_else() {
    let host = Host::new("credential");
    let vega = helper(&host, "username=x-token\\npassword=from-the-daemon\\n");
    let config = fs::read(host.main.join(".git/config")).unwrap();

    let filled = credential(&host, &vega, "fill", ASKED);

    assert!(filled.status.success(), "{}", err(&filled));
    let said = out(&filled);
    assert!(said.contains("username=x-token\n"), "{said}");
    assert!(said.contains("password=from-the-daemon\n"), "{said}");
    // The helper was asked as `vega git-credential get`, and git named the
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
        "path=slayer/vega.git",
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
    let approved = credential(&host, &vega, "approve", &said);
    assert!(approved.status.success(), "{}", err(&approved));
    assert!(!host.scratch.path().join("other-helper-asked").exists());
    assert_eq!(fs::read(host.main.join(".git/config")).unwrap(), config);
    let home: Vec<_> = fs::read_dir(host.home())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(home, ["gitconfig"], "nothing was written into the home");
    let kept_config = fs::read_to_string(host.main.join(".git/config")).unwrap();
    assert!(!kept_config.contains("credential"), "{kept_config}");
}

#[test]
fn a_helper_that_has_nothing_ends_the_asking() {
    let host = Host::new("credential-none");
    let vega = helper(&host, "quit=true\\n");

    let filled = credential(&host, &vega, "fill", ASKED);

    // No other helper, no prompt, no credential: git gives up.
    assert!(!filled.status.success());
    assert!(!out(&filled).contains("password="), "{}", out(&filled));
    assert!(!host.scratch.path().join("other-helper-asked").exists());
}
