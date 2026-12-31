//! The program as it is started: what it refuses before it draws.

use std::process::{Command, Output, Stdio};

fn hud(args: &[&str], env: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_maykr-hud"))
        .args(args)
        .env_clear()
        .env("HOME", "/nowhere")
        .env("MAYKR_DAEMON", "unix:/nowhere/d.sock")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .output()
        .expect("maykr-hud")
}

fn says(out: &Output) -> (Option<i32>, String) {
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_session_gets_no_browser() {
    for name in ["MAYKR_TOKEN", "MAYKR_TOKEN_FILE"] {
        // Set to nothing is set: the program is run by a session.
        let (code, why) = says(&hud(&[], &[(name, "")]));
        assert_eq!(code, Some(1));
        assert!(why.contains("the browser is for the Slayer"), "{why}");
    }
}

#[test]
fn without_a_terminal_it_says_so() {
    let (code, why) = says(&hud(&[], &[]));
    assert_eq!(
        (code, why.contains("no terminal")),
        (Some(1), true),
        "{why}"
    );
}

#[test]
fn a_wrong_command_line_is_refused_by_what_is_wrong() {
    let (code, why) = says(&hud(&["--projct", "maykr"], &[]));
    assert_eq!((code, why.contains("--help")), (Some(2), true), "{why}");
    let (code, _) = says(&hud(&["--project", "Not A Key"], &[]));
    assert_eq!(code, Some(2));
}

#[test]
fn the_help_says_what_the_browser_shows() {
    let help = hud(&["--help"], &[]);
    assert!(help.status.success());
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(help.starts_with("usage: maykr-hud"), "{help}");
    assert!(help.contains("the sessions of all Projects"), "{help}");
}

#[test]
fn the_version_is_that_of_the_build() {
    let built_as = option_env!("MAYKR_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let out = hud(&["--version"], &[]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{built_as}\n")
    );
}
