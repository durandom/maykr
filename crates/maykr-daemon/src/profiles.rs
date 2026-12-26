//! The declared configuration of a harness, read from the configuration
//! tree of the daemon's home: one file per layer, and the texts of the
//! hosts.
//!
//! ```text
//! <config>/harness/<harness>.toml                              global
//! <config>/projects/<project>/harness/<harness>.toml           Project
//! <config>/projects/<project>/harness/<harness>/<role>.toml    Role
//!
//! <config>/instructions.md                the instruction file of a host's user,
//!                                         for every harness without one of its own
//! <config>/harness/<harness>.md           the same, for this harness alone
//! ```
//!
//! A layer without a file declares nothing. The format of a file is that
//! of `maykr_core::harness_config::Profile::parse`: every key is marked
//! managed, fleeting or secret, and a secret has no value.
//!
//! The adapter of a harness ships the global layer to start from: it
//! knows the keys of its harness.
//!
//! A text is what the person writes for every use of a harness, with maykr
//! or without. It is on the hosts byte for byte, so nothing in it may be
//! about a product of ours, and it is in no Session. Without a text the
//! file of the host is the person's. Nothing here writes one.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use maykr_core::harness_config::{Layers, Profile, ProfileError};
use maykr_core::{ProjectKey, RoleName};

use crate::{FilesError, Home};

/// The directory of the profiles, in the configuration tree and in the
/// configuration of a Project.
pub const HARNESS: &str = "harness";

/// Whether a text can name a harness: it names files, so it is lowercase
/// letters, digits and dashes, and starts with none of the last.
pub fn is_harness_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    !name.is_empty() && !name.starts_with('-') && name.chars().all(allowed)
}

/// The file of the global layer of a harness.
pub fn global_file(home: &Home, harness: &str) -> PathBuf {
    home.config().join(HARNESS).join(format!("{harness}.toml"))
}

/// The file of the text for every harness that has none of its own.
pub fn common_text(home: &Home) -> PathBuf {
    home.config().join("instructions.md")
}

/// The file of the text for one harness alone.
pub fn own_text(home: &Home, harness: &str) -> PathBuf {
    home.config().join(HARNESS).join(format!("{harness}.md"))
}

/// What a file of the tree holds. `None`: it is not there. A link that
/// leads nowhere is an error: something was declared, and is not found. So
/// is a pipe, which would be waited for without an end.
fn read(path: &Path) -> Result<Option<String>, FilesError> {
    let is_other = fs::metadata(path).is_ok_and(|there| !there.is_file());
    let reason = if is_other {
        "it is no file".to_owned()
    } else {
        match fs::read_to_string(path) {
            Ok(text) => return Ok(Some(text)),
            Err(error) if error.kind() != ErrorKind::NotFound => error.to_string(),
            Err(_) if path.is_symlink() => "it is a link that leads nowhere".to_owned(),
            Err(_) => return Ok(None),
        }
    };
    Err(FilesError::Unreadable {
        path: path.to_owned(),
        reason,
    })
}

fn invalid(path: &Path, reason: impl ToString) -> FilesError {
    FilesError::Invalid {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

/// The layer in a file. `None`: the file is not there.
fn layer(path: &Path) -> Result<Option<Profile>, FilesError> {
    let text = read(path)?;
    let parse = |text: String| Profile::parse(&text).map_err(|error| invalid(path, error));
    text.map(parse).transpose()
}

/// The layer in a file of a Project. What it says goes into Sessions, and
/// nothing of it to a host.
fn narrower(path: &Path) -> Result<Profile, FilesError> {
    let layer = layer(path)?.unwrap_or_default();
    match layer.held() {
        None => Ok(layer),
        // Laid over the global one it is refused too, but then nobody
        // knows which file it was.
        Some(_) => Err(invalid(path, ProfileError::NotGlobal)),
    }
}

/// The names of our products, each with the one of its daemon.
const OURS: [(&str, &str); 2] = [("vega", "vegad"), ("maykr", "maykrd")];

/// Whether nobody sees a character in a line: it has no width, or turns the
/// direction of what follows. It comes along when a text is copied from a
/// page, and at the start of a file that some editors write.
pub fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
    )
}

/// The lines of a text that name a product of ours, counted from 1, each
/// with the product. A name is a whole word in any case, also one that a
/// longer name is made of: `VEGA_HOME` and `vegaMux` name one, and `vegan`
/// does not.
///
/// It keeps a person from a mistake, and nobody from hiding a name: letters
/// that only look like these are others.
pub fn names_ours(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let words = words(&line.replace(unseen, ""));
        for (product, daemon) in OURS {
            if words.iter().any(|word| word == product || word == daemon) {
                found.push((at + 1, product));
            }
        }
    }
    found
}

/// The words of a line in small letters. One in which a capital follows a
/// small letter, or that has digits, is there whole and in its parts.
fn words(line: &str) -> Vec<String> {
    let mut all = Vec::new();
    for word in line.split(|c: char| !c.is_alphanumeric()) {
        all.push(word.to_lowercase());
        let mut part = String::new();
        for c in word.chars() {
            let ends = part.chars().next_back().is_some_and(|last| {
                last.is_lowercase() && c.is_uppercase() || last.is_numeric() != c.is_numeric()
            });
            if ends {
                all.push(std::mem::take(&mut part).to_lowercase());
            }
            part.push(c);
        }
        all.push(part.to_lowercase());
    }
    all
}

/// How many lines a refusal names.
const NAMED: usize = 5;

/// A text for the hosts. `None`: its file is not there.
fn host_text(path: &Path) -> Result<Option<String>, FilesError> {
    let Some(text) = read(path)? else {
        return Ok(None);
    };
    // A disk leaves zeros where a text was not written to its end.
    if (text.chars()).all(|c| c.is_whitespace() || c.is_control() || unseen(c)) {
        let why = "it is empty, and so would be the file of every host. Without this file theirs \
                   are left alone";
        return Err(invalid(path, why));
    }
    let ours = names_ours(&text);
    if ours.is_empty() {
        return Ok(Some(text));
    }
    // The lines by their numbers alone: what they say is the person's.
    let line = |(line, product): &(usize, &str)| format!("line {line} names {product}");
    let mut lines: Vec<String> = ours.iter().take(NAMED).map(line).collect();
    if ours.len() > NAMED {
        lines.push(format!("and {} more", ours.len() - NAMED));
    }
    let lines = lines.join(", ");
    let why = "This text is read in every session of the person, also where neither runs, so it \
               names no product of ours";
    Err(invalid(path, format!("{lines}. {why}")))
}

/// What is declared for the files that a harness keeps in the home of a
/// host's user.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ForHosts {
    /// The global layer, with the text for the instruction file. Never what
    /// the layers of a Session give together: that has nothing for a host.
    pub profile: Profile,
    /// Whether the global layer has a file. Without one no setting is
    /// declared, and the text is declared all the same.
    pub has_profile: bool,
    /// The file the text is from. `None`: there is no text, and the
    /// instruction file is the person's.
    pub text: Option<PathBuf>,
}

/// Reads what is declared for the files of a harness on the hosts: its
/// global layer, and its own text or the common one. A text of its own
/// that is refused is not replaced by the common one.
pub fn for_hosts(home: &Home, harness: &str) -> Result<ForHosts, FilesError> {
    let layer = layer(&global_file(home, harness))?;
    let mut declared = ForHosts {
        has_profile: layer.is_some(),
        profile: layer.unwrap_or_default(),
        text: None,
    };
    for file in [own_text(home, harness), common_text(home)] {
        if let Some(text) = host_text(&file)? {
            declared.profile.set_host_text(&text);
            declared.text = Some(file);
            break;
        }
    }
    Ok(declared)
}

/// What is declared for `harness` for every host and every Session, and
/// nothing narrower: for a Session that belongs to no Project. `None`: its
/// file is not there.
pub fn global(home: &Home, harness: &str) -> Result<Option<Profile>, FilesError> {
    layer(&global_file(home, harness))
}

/// The three layers of the configuration of `harness` for the Sessions of
/// one role of one Project.
pub fn layers(
    home: &Home,
    project: &ProjectKey,
    role: &RoleName,
    harness: &str,
) -> Result<Layers, FilesError> {
    let of_project = home.project_config(project).join(HARNESS);
    if !is_harness_name(harness) {
        let reason = format!("{harness:?} is not the name of a harness");
        return Err(invalid(&of_project, reason));
    }
    Ok(Layers {
        global: layer(&global_file(home, harness))?.unwrap_or_default(),
        project: narrower(&of_project.join(format!("{harness}.toml")))?,
        role: narrower(&of_project.join(harness).join(format!("{role}.toml")))?,
    })
}
