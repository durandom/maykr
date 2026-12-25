//! A shim never runs itself, however the PATH is laid out: the tests of
//! vega 1.0 (`shims/git/tests/recursion.rs`, `shims/bd/tests/recursion.rs`)
//! against the shim program of 2.0. Each run has a deadline of its own:
//! what these tests guard against is a loop that never ends.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use maykr_git_lab::{Scratch, clean_env, git_program};

const SHIM: &str = env!("CARGO_BIN_EXE_maykr-shim");

/// A hang, not a slow start: a host may look a new program over before
/// its first run.
const HUNG_AFTER: Duration = Duration::from_secs(30);

fn bounded_output(command: &mut Command, scratch: &Scratch) -> Output {
    let said = scratch.path().join("stdout");
    let warned = scratch.path().join("stderr");
    let mut child = command
        .stdin(Stdio::null())
        .stdout(fs::File::create(&said).unwrap())
        .stderr(fs::File::create(&warned).unwrap())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > HUNG_AFTER {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("the shim did not end");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    Output {
        status,
        stdout: fs::read(said).unwrap(),
        stderr: fs::read(warned).unwrap(),
    }
}

/// The shim under a name, in a clean environment with this PATH.
fn shim(program: &Path, scratch: &Scratch, path: &std::ffi::OsStr) -> Command {
    let home = scratch.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let mut command = Command::new(program);
    command.env_clear().envs(clean_env(&home)).env("PATH", path);
    command
}

/// Two builds of the shim under the name of a tool, in two directories:
/// copies, the second with other bytes, as a build of another day has.
fn two_builds(scratch: &Scratch, tool: &str) -> [std::path::PathBuf; 2] {
    let dirs = [scratch.path().join("a"), scratch.path().join("b")];
    for dir in &dirs {
        fs::create_dir(dir).unwrap();
        fs::copy(SHIM, dir.join(tool)).unwrap();
    }
    let other = fs::OpenOptions::new().append(true).open(dirs[1].join(tool));
    other.unwrap().write_all(b"another build").unwrap();
    dirs
}

#[test]
#[ignore = "full check: needs the real git"]
fn two_separate_shims_on_path_pass_through_to_real_git() {
    let scratch = Scratch::new("recursion-two");
    let [a, b] = two_builds(&scratch, "git");
    let git = git_program();
    let real_dir = git.parent().unwrap();
    let home = scratch.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let real = Command::new(&git)
        .arg("--version")
        .env_clear()
        .envs(clean_env(&home))
        .output()
        .unwrap();
    assert!(real.status.success(), "{real:?}");
    let path = std::env::join_paths([a.as_path(), b.as_path(), real_dir]).unwrap();

    let out = bounded_output(
        shim(&a.join("git"), &scratch, &path).arg("--version"),
        &scratch,
    );

    assert_eq!(out.status, real.status, "{out:?}");
    assert_eq!(out.stdout, real.stdout);
    assert_eq!(out.stderr, real.stderr);
    // In a Session too, where the shim asks git itself before it decides.
    let mut command = shim(&a.join("git"), &scratch, &path);
    command
        .arg("--version")
        .env("MAYKR_TOKEN", "a-session-token")
        .env("MAYKR_WORKTREE", scratch.path());
    let out = bounded_output(&mut command, &scratch);
    assert_eq!(out.stdout, real.stdout, "{out:?}");

    // A legitimate git subprocess, such as a shell alias or hook, still works.
    let mut command = shim(&a.join("git"), &scratch, &path);
    command
        .current_dir(scratch.path())
        .args(["-c", "alias.nested=!git --version", "nested"]);
    let out = bounded_output(&mut command, &scratch);
    assert_eq!(out.status, real.status, "{out:?}");
    assert_eq!(out.stdout, real.stdout);
    assert_eq!(out.stderr, real.stderr);
}

#[test]
fn wrapper_loops_stop_at_the_marker_or_hop_limit() {
    for (tool, marker) in [
        ("git", "MAYKR_GIT_SHIM_ACTIVE"),
        ("bd", "MAYKR_BD_SHIM_ACTIVE"),
    ] {
        let scratch = Scratch::new("recursion-loop");
        // The shim under its name, and on PATH a wrapper of that name that
        // calls the shim again.
        let shims = scratch.path().join("shims");
        fs::create_dir(&shims).unwrap();
        let program = shims.join(tool);
        fs::copy(SHIM, &program).unwrap();
        let wrappers = scratch.path().join("wrappers");
        fs::create_dir(&wrappers).unwrap();
        let wrapper = wrappers.join(tool);
        for (body, reason) in [
            (
                "exec \"$TEST_SHIM\" \"$@\"".to_owned(),
                "re-entered the same shim",
            ),
            (
                format!("unset {marker}\nexec \"$TEST_SHIM\" \"$@\""),
                "hop limit reached",
            ),
        ] {
            fs::write(&wrapper, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
            let mut command = shim(&program, &scratch, wrappers.as_os_str());
            command.arg("--version").env("TEST_SHIM", &program);

            let out = bounded_output(&mut command, &scratch);

            assert_eq!(out.status.code(), Some(126), "{tool}: {out:?}");
            assert!(out.stdout.is_empty(), "{tool}");
            let stderr = String::from_utf8(out.stderr).unwrap();
            assert!(
                stderr.contains(&format!("{tool} shim: recursive invocation blocked")),
                "{stderr}"
            );
            assert!(stderr.contains(reason), "{stderr}");
        }
    }
}

#[test]
fn in_a_session_a_loop_of_wrappers_ends_too() {
    // In a Session the shim asks the original git before it hands over. A
    // wrapper that leads back to the shim must not make it ask for ever.
    let scratch = Scratch::new("recursion-session");
    let shims = scratch.path().join("shims");
    fs::create_dir(&shims).unwrap();
    let program = shims.join("git");
    fs::copy(SHIM, &program).unwrap();
    let wrappers = scratch.path().join("wrappers");
    fs::create_dir(&wrappers).unwrap();
    let wrapper = wrappers.join("git");
    let body = "#!/bin/sh\nunset MAYKR_GIT_SHIM_ACTIVE\nexec \"$TEST_SHIM\" \"$@\"\n";
    fs::write(&wrapper, body).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = shim(&program, &scratch, wrappers.as_os_str());
    command
        .args(["commit", "-m", "x"])
        .env("TEST_SHIM", &program)
        .env("MAYKR_TOKEN", "a-session-token")
        .env("MAYKR_WORKTREE", scratch.path());

    let out = bounded_output(&mut command, &scratch);

    assert_eq!(out.status.code(), Some(126), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("hop limit reached"), "{stderr}");
}

#[test]
fn links_to_the_shim_and_other_builds_are_no_original() {
    let scratch = Scratch::new("recursion-none");
    let [a, b] = two_builds(&scratch, "bd");
    // A third directory holds a link to the first build.
    let c = scratch.path().join("c");
    fs::create_dir(&c).unwrap();
    std::os::unix::fs::symlink(a.join("bd"), c.join("bd")).unwrap();
    let path = std::env::join_paths([c.as_path(), a.as_path(), b.as_path()]).unwrap();

    let out = bounded_output(shim(&c.join("bd"), &scratch, &path).arg("ready"), &scratch);

    assert_eq!(out.status.code(), Some(127), "{out:?}");
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("bd: command not found ("), "{stderr}");
}
