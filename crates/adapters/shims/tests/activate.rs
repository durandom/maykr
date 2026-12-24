//! `activate.sh`, sourced by the shells there are on this host: the shims
//! go first on PATH only in a shell that is not interactive, in a Session
//! that names them. The test of vega 1.0 (`shims/activate.test.sh`).

use std::path::{Path, PathBuf};
use std::process::Command;

use vega_git_lab::Scratch;
use vega_shims::{ACTIVATE, materialise};

const SHIMS: &str = "/state/vega/shims";

fn shells() -> Vec<PathBuf> {
    let names = ["sh", "dash", "bash", "zsh"];
    let found = names.iter().flat_map(|name| {
        let dirs = ["/bin", "/usr/bin"];
        dirs.map(|dir| Path::new(dir).join(name))
    });
    found.filter(|path| path.exists()).collect()
}

/// The PATH of a shell that sourced the script twice.
fn path_after(
    script: &Path,
    shell: &Path,
    flags: &[&str],
    path: &str,
    env: &[(&str, &str)],
) -> String {
    let mut command = Command::new(shell);
    command.args(flags);
    let run = format!(". '{0}'; . '{0}'; printf %s \"$PATH\"", script.display());
    command.args(["-c", &run]);
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", "/nowhere");
    command.envs(env.iter().copied());
    let output = command.output().expect("the shell runs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn the_shims_go_first_only_in_a_session_and_only_in_a_shell_of_commands() {
    let scratch = Scratch::new("activate");
    let dir = scratch.path().join("shims");
    materialise(&dir, Path::new(env!("CARGO_BIN_EXE_vega-shim"))).unwrap();
    let script = dir.join(ACTIVATE);
    let plain = "/usr/bin:/bin";
    let first = format!("{SHIMS}:/usr/bin:/bin");
    let session = [("VEGA2_TOKEN", "a-session-token"), ("VEGA2_SHIMS", SHIMS)];
    let shells = shells();
    assert!(!shells.is_empty());
    for shell in &shells {
        let after = |path: &str, env: &[(&str, &str)]| path_after(&script, shell, &[], path, env);
        let name = shell.display();
        // In a Session: first, and sourced again nothing changes.
        assert_eq!(after(plain, &session), first, "{name}");
        assert_eq!(after(&first, &session), first, "{name}");
        // The token in a file marks a Session as the token itself does.
        let filed = [("VEGA2_TOKEN_FILE", "/state/token"), ("VEGA2_SHIMS", SHIMS)];
        assert_eq!(after(plain, &filed), first, "{name}");
        // Present but not first, after a shell reordered the PATH: first again.
        let moved = format!("/usr/bin:{SHIMS}:/bin");
        assert_eq!(
            after(&moved, &session),
            format!("{SHIMS}:{moved}"),
            "{name}"
        );
        // No Session, an empty token, no shims named, shims named by half.
        assert_eq!(after(plain, &[]), plain, "{name}");
        assert_eq!(after(plain, &[("VEGA2_SHIMS", SHIMS)]), plain, "{name}");
        let empty = [("VEGA2_TOKEN", ""), ("VEGA2_SHIMS", SHIMS)];
        assert_eq!(after(plain, &empty), plain, "{name}");
        assert_eq!(after(plain, &[("VEGA2_TOKEN", "t")]), plain, "{name}");
        let half = [("VEGA2_TOKEN", "t"), ("VEGA2_SHIMS", "shims")];
        assert_eq!(after(plain, &half), plain, "{name}");
    }
    // An interactive shell stays as it is, even with the token of a Session.
    for shell in shells.iter().filter(|shell| shell.ends_with("zsh")) {
        let after = path_after(&script, shell, &["-f", "-i"], plain, &session);
        assert_eq!(after, plain, "{}", shell.display());
    }
}
