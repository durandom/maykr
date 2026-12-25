//! What the daemon writes into its configuration: the defaults maykr
//! ships, where the configuration has none yet (`maykrd init`), and what
//! the Slayer declares of a new Project (`maykr onboard`). The
//! configuration tree is the Slayer's: both write only when the Slayer
//! asks, and neither ever changes a file that is there.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use maykr_api::{Declaration, Placed};
use maykr_core::ProjectKey;
use maykr_daemon::evidence::{FORGE, GATE};
use maykr_daemon::files::{DEFAULT_LIMITS, DEFAULT_ROLES, LIMITS, ROLES};
use maykr_daemon::{Home, profiles};
use maykr_harness_claude::{NAME as HARNESS, PROFILE};

/// Writes `text` to `path` unless something is there. Says whether it
/// wrote.
pub(crate) fn place(path: &Path, text: &str) -> Result<bool, String> {
    let failed = |error: std::io::Error| format!("{} cannot be written: {error}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(text.as_bytes()).map_err(failed)?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(failed(error)),
    }
}

/// `place`, as a line for the one who ran `maykrd init`.
fn line(path: &Path, text: &str) -> Result<String, String> {
    let how = if place(path, text)? {
        "written "
    } else {
        "kept    "
    };
    Ok(format!("{how} {}", path.display()))
}

/// Writes the shipped configuration of the harness, and for `project` the
/// shipped role files, each only where no file is. One line per file.
pub fn init(home: &Home, project: Option<&ProjectKey>) -> Result<Vec<String>, String> {
    let mut lines = vec![line(&profiles::global_file(home, HARNESS), PROFILE)?];
    if let Some(project) = project {
        let roles = home.project_config(project).join(ROLES);
        for (role, text) in DEFAULT_ROLES {
            lines.push(line(&roles.join(format!("{role}.toml")), text)?);
        }
    }
    Ok(lines)
}

/// A text as a string of a TOML file.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text of the `forge.toml` of a declaration.
fn forge_text(declaration: &Declaration) -> String {
    let mut text = String::from("# Declared with `maykr onboard`: where the repository is.\n");
    text.push_str(&format!("remote = {}\n", quoted(&declaration.remote)));
    if let Some(base) = &declaration.base {
        text.push_str(&format!("base = {}\n", quoted(base)));
    }
    if let Some(repository) = &declaration.repository {
        let repository = repository.to_string();
        text.push_str(&format!("repository = {}\n", quoted(&repository)));
    }
    text
}

/// The text of the `gate.toml` of a declaration. The check finds its
/// programs where the sessions find theirs: on `path`.
fn gate_text(declaration: &Declaration, path: &[PathBuf]) -> String {
    let command: Vec<String> = declaration.check.iter().map(|word| quoted(word)).collect();
    let mut text =
        String::from("# Declared with `maykr onboard`: what must pass before work lands.\n");
    text.push_str(&format!("command = [{}]\n", command.join(", ")));
    text.push_str(&format!("time_limit = {}\n", declaration.time_limit));
    if !path.is_empty() {
        let path: Vec<String> = path.iter().map(|dir| dir.display().to_string()).collect();
        text.push_str(&format!("\n[env]\nPATH = {}\n", quoted(&path.join(":"))));
    }
    text
}

/// Writes down what the Slayer declares of a Project, and the shipped
/// limits and roles beside it, each file only where none is. Gives every
/// file, by its name below the configuration of the Project.
pub fn declare(
    home: &Home,
    project: &ProjectKey,
    declaration: &Declaration,
    path: &[PathBuf],
) -> Result<Vec<Placed>, String> {
    let dir = home.project_config(project);
    let mut files = vec![
        (FORGE.to_owned(), forge_text(declaration)),
        (GATE.to_owned(), gate_text(declaration, path)),
        (LIMITS.to_owned(), DEFAULT_LIMITS.to_owned()),
    ];
    for (role, text) in DEFAULT_ROLES {
        files.push((format!("{ROLES}/{role}.toml"), (*text).to_owned()));
    }
    let mut placed = Vec::new();
    for (file, text) in files {
        let written = place(&dir.join(&file), &text)?;
        placed.push(Placed { file, written });
    }
    Ok(placed)
}

/// Removes the files `declare` wrote just now, and the directories that
/// are empty without them. A file it found is not touched. What cannot
/// be removed stays: the next declaration keeps it, and says so.
pub fn undeclare(home: &Home, project: &ProjectKey, files: &[Placed]) {
    let dir = home.project_config(project);
    for placed in files.iter().filter(|placed| placed.written) {
        let _ = fs::remove_file(dir.join(&placed.file));
    }
    // Only a directory that is empty goes.
    let _ = fs::remove_dir(dir.join(ROLES));
    let _ = fs::remove_dir(&dir);
}
