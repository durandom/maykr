//! The mint of forge tokens on GitHub (`maykr_core::ForgeTokens`).
//!
//! A token is an installation token of a GitHub App: the daemon's host
//! signs a short JWT with the App's private key, in memory, and asks the
//! forge for a token that may write the contents of exactly one repository
//! and nothing else. The forge ends it within the hour.
//!
//! # What the mint is configured with
//!
//! An allowlist (`Allowlist`): for each Project its repository, the id of
//! the App, the id of the App's installation on the owner of the
//! repository, and where the App's private key lies. A repository that is
//! not the Project's gets no token, and the forge is not asked.
//!
//! ```toml
//! [projects.maykr]
//! repository = "github.com/owner/name"
//! app = 1234
//! installation = 5678
//! key = "/etc/maykr/keys/owner-app.pem"
//! ```
//!
//! For a rehearsal alone, `api = "http://127.0.0.1:<port>"` before the
//! tables names a stand-in on the daemon's own host that is asked in the
//! forge's place. No other address is taken: the JWT would go there.
//!
//! # Where the secrets are
//!
//! - The private key is a file on the daemon's host, named by its path in
//!   the daemon's configuration. It is read for one mint and kept nowhere.
//!   A key file that others than its owner can read is refused.
//! - The JWT goes to the forge in a header, the token comes back in the
//!   body. Neither is ever part of a command line, a URL or a reason.
//! - Every reason for a refusal is a fixed text: nothing the forge said
//!   and nothing out of a file is repeated in it.
//!
//! The mint takes the time from its caller and asks no clock.

mod https;

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use maykr_core::{
    FORGE_TOKEN_MAX_LIFE, ForgeToken, ForgeTokenError, ForgeTokens, ProjectKey, Repository,
    Timestamp,
};
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub use https::{API, HttpsTransport};

/// The host of the repositories this mint knows.
pub const FORGE_HOST: &str = "github.com";

/// The user name the forge wants beside an installation token.
pub const USERNAME: &str = "x-access-token";

/// How far before now the JWT says it was made, in seconds: the clock of
/// the forge may be behind.
const JWT_BACKDATED: i64 = 60;

/// How long after now the JWT ends, in seconds. The forge takes none that
/// lives longer than ten minutes.
const JWT_ENDS: i64 = 540;

/// A token that ends this soon is of no use, in seconds.
const TOO_SOON: i64 = 30;

/// How far the clock of the forge may be ahead, in seconds.
const SKEW: i64 = 120;

/// No private key is longer than this, in bytes.
const KEY_LIMIT: u64 = 16 * 1024;

/// What the mint knows of one Project.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The one repository a Session of the Project gets a token for.
    pub repository: Repository,
    /// The id of the GitHub App.
    pub app: u64,
    /// The id of the installation of the App on the owner of the
    /// repository.
    pub installation: u64,
    /// The file with the private key of the App, by its whole path on the
    /// daemon's host.
    pub key: PathBuf,
}

/// Why a configuration is no allowlist.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("the configuration of the mint cannot be read: {reason}")]
    Unreadable { reason: String },

    #[error(
        "project {project}: {repository} is not a repository on {FORGE_HOST} of the form owner/name"
    )]
    NotOnTheForge {
        project: ProjectKey,
        repository: Repository,
    },

    #[error("project {project}: the id of the App and of its installation are numbers above 0")]
    NoApp { project: ProjectKey },

    #[error("project {project}: the key file is named by its whole path")]
    KeyNotAbsolute { project: ProjectKey },

    #[error(
        "api names a stand-in for a rehearsal, and only on this host: http://127.0.0.1:<port>. Leave it out to ask the forge"
    )]
    NotThisHost,
}

/// The file of the mint: one table a Project.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    api: Option<String>,
    #[serde(default)]
    projects: BTreeMap<ProjectKey, Entry>,
}

/// Which Project gets a token for which repository, and with which App.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist {
    /// The stand-in of a rehearsal. `None`: the forge itself.
    api: Option<String>,
    projects: BTreeMap<ProjectKey, Entry>,
}

/// The owner and the name of a repository of the forge.
fn owner_and_name(repository: &Repository) -> Option<(&str, &str)> {
    if repository.host() != FORGE_HOST {
        return None;
    }
    let (owner, name) = repository.path().split_once('/')?;
    (!name.contains('/')).then_some((owner, name))
}

impl Allowlist {
    /// An allowlist that knows no Project: nobody gets a token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the configuration of the mint.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let file: File = toml::from_str(text).map_err(|error| ConfigError::Unreadable {
            reason: error.message().to_owned(),
        })?;
        let mut list = Self::new();
        if file.api.as_deref().is_some_and(|api| !https::loopback(api)) {
            return Err(ConfigError::NotThisHost);
        }
        list.api = file.api;
        for (project, entry) in file.projects {
            list.allow(&project, entry)?;
        }
        Ok(list)
    }

    /// From now on the Project gets tokens for this repository, and for
    /// no other.
    pub fn allow(&mut self, project: &ProjectKey, entry: Entry) -> Result<(), ConfigError> {
        let project = project.clone();
        if owner_and_name(&entry.repository).is_none() {
            return Err(ConfigError::NotOnTheForge {
                project,
                repository: entry.repository,
            });
        }
        if entry.app == 0 || entry.installation == 0 {
            return Err(ConfigError::NoApp { project });
        }
        if !entry.key.is_absolute() {
            return Err(ConfigError::KeyNotAbsolute { project });
        }
        self.projects.insert(project, entry);
        Ok(())
    }

    /// The stand-in on this host that is asked in the forge's place, in a
    /// rehearsal.
    pub fn api(&self) -> Option<&str> {
        self.api.as_deref()
    }

    /// What the mint knows of a Project.
    pub fn entry(&self, project: &ProjectKey) -> Option<&Entry> {
        self.projects.get(project)
    }
}

/// One question to the forge: a token of an installation. The `Debug` form
/// shows neither the JWT nor the body.
pub struct Ask<'a> {
    pub installation: u64,
    /// The JWT of the App. It goes into a header and nowhere else.
    pub bearer: &'a str,
    /// What the token shall be for, as JSON.
    pub body: &'a str,
}

impl fmt::Debug for Ask<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask")
            .field("installation", &self.installation)
            .finish_non_exhaustive()
    }
}

/// What the forge answered. The body may hold a token: the `Debug` form
/// does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// The forge did not answer. The reason names no secret and no address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreachable {
    pub reason: String,
}

/// The way to the forge: one call, which asks for a token.
pub trait Transport: fmt::Debug {
    fn ask(&mut self, ask: &Ask<'_>) -> Result<Reply, Unreachable>;
}

fn unavailable(reason: impl Into<String>) -> ForgeTokenError {
    ForgeTokenError::Unavailable {
        reason: reason.into(),
    }
}

/// A text that no `Debug` form shows: a key or a JWT.
struct Hidden(String);

/// Reads the private key of an App. No reason says what is in the file or
/// where it lies.
fn read_key(path: &Path) -> Result<Hidden, &'static str> {
    let file = fs::File::open(path).map_err(|_| "the key file of the App cannot be opened")?;
    let meta = file
        .metadata()
        .map_err(|_| "the key file of the App cannot be read")?;
    if !meta.is_file() {
        return Err("the key of the App is no file");
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("the key file of the App can be read by others than its owner");
    }
    let mut text = String::new();
    let read = file.take(KEY_LIMIT + 1).read_to_string(&mut text);
    match read {
        Ok(_) if text.len() as u64 <= KEY_LIMIT => Ok(Hidden(text)),
        Ok(_) => Err("the key file of the App is too long to be a key"),
        Err(_) => Err("the key file of the App cannot be read"),
    }
}

/// The JWT an App proves itself with: signed with its private key, made a
/// minute ago, and at its end nine minutes from now.
fn app_jwt(app: u64, pem: &Hidden, now: i64) -> Result<Hidden, &'static str> {
    const NO_KEY: &str = "the key of the App is no RSA key in PEM";
    let key = EncodingKey::from_rsa_pem(pem.0.as_bytes()).map_err(|_| NO_KEY)?;
    let claims = json!({
        "iss": app.to_string(),
        "iat": now - JWT_BACKDATED,
        "exp": now + JWT_ENDS,
    });
    let signed = encode(&Header::new(Algorithm::RS256), &claims, &key);
    signed.map(Hidden).map_err(|_| NO_KEY)
}

/// Whether a text can be a token of the forge: nothing in it could end a
/// line or start another field where git reads it. The forge writes two
/// formats, `ghs_` with an opaque text and `ghs_<app id>_<JWT>` of about
/// 520 characters, and asks that no more than its alphabet is relied on.
pub fn valid_token(token: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-');
    !token.is_empty() && token.len() <= 1024 && token.bytes().all(plain)
}

/// Whether a token that ends at `expiry` is one to hand out at `now`, both
/// in seconds: not one that is as good as dead, and not one that lives
/// longer than the hour, give or take the clock of the forge.
pub fn check_expiry(expiry: i64, now: i64) -> Result<(), &'static str> {
    let life = i64::try_from(FORGE_TOKEN_MAX_LIFE.as_secs()).unwrap_or(i64::MAX);
    if expiry <= now + TOO_SOON || expiry > now + life + SKEW {
        return Err("the forge gave a token that does not end within the hour");
    }
    Ok(())
}

/// What the forge answers when it minted.
#[derive(Deserialize)]
struct Minted {
    token: String,
    expires_at: String,
    repository_selection: Option<String>,
    repositories: Option<Vec<Named>>,
    permissions: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
struct Named {
    full_name: String,
}

/// Reads the answer of the forge: the token and when it ends, in seconds.
/// Whatever the answer says about what the token is for must be the one
/// repository and the one permission that were asked for.
fn read_minted(
    body: &str,
    owner: &str,
    name: &str,
    now: i64,
) -> Result<(String, i64), &'static str> {
    const NO_TOKEN: &str = "the forge answered what is no token";
    const TOO_WIDE: &str = "the forge gave a token that is not for the one repository alone";
    let minted: Minted = serde_json::from_str(body).map_err(|_| NO_TOKEN)?;
    if minted
        .repository_selection
        .is_some_and(|which| which != "selected")
    {
        return Err(TOO_WIDE);
    }
    if let Some(repositories) = &minted.repositories {
        let wanted = format!("{owner}/{name}");
        let [only] = repositories.as_slice() else {
            return Err(TOO_WIDE);
        };
        if !only.full_name.eq_ignore_ascii_case(&wanted) {
            return Err(TOO_WIDE);
        }
    }
    if let Some(permissions) = &minted.permissions {
        // The forge adds that the token may read what a repository is.
        let asked = |(what, level): (&String, &String)| {
            matches!(
                (what.as_str(), level.as_str()),
                ("contents", "write") | ("metadata", "read")
            )
        };
        if !permissions.iter().all(asked) {
            return Err("the forge gave a token that may do more than write contents");
        }
    }
    let expiry = OffsetDateTime::parse(&minted.expires_at, &Rfc3339)
        .map_err(|_| "the forge did not say when the token ends")?
        .unix_timestamp();
    check_expiry(expiry, now)?;
    if !valid_token(&minted.token) {
        return Err(NO_TOKEN);
    }
    Ok((minted.token, expiry))
}

/// The mint: installation tokens of a GitHub App, over a transport.
#[derive(Debug)]
pub struct GithubAppTokens<T> {
    allow: Allowlist,
    transport: T,
}

impl<T: Transport> GithubAppTokens<T> {
    pub fn new(allow: Allowlist, transport: T) -> Self {
        Self { allow, transport }
    }
}

impl<T: Transport> ForgeTokens for GithubAppTokens<T> {
    fn mint(
        &mut self,
        project: &ProjectKey,
        repository: &Repository,
        now: Timestamp,
    ) -> Result<ForgeToken, ForgeTokenError> {
        let entry = self.allow.entry(project);
        let Some(entry) = entry.filter(|entry| entry.repository == *repository) else {
            return Err(ForgeTokenError::NotAllowed {
                project: project.clone(),
                repository: repository.clone(),
            });
        };
        let (owner, name) = owner_and_name(&entry.repository)
            .ok_or_else(|| unavailable("the repository of the Project is not on the forge"))?;
        let seconds = i64::try_from(now.unix_millis() / 1000)
            .map_err(|_| unavailable("the time is out of range"))?;

        let jwt = app_jwt(
            entry.app,
            &read_key(&entry.key).map_err(unavailable)?,
            seconds,
        )
        .map_err(unavailable)?;
        // The token is for this repository alone, and may write its
        // contents: nothing else is asked for.
        let body = json!({
            "repositories": [name],
            "permissions": {"contents": "write"},
        })
        .to_string();
        let ask = Ask {
            installation: entry.installation,
            bearer: &jwt.0,
            body: &body,
        };
        let reply = self.transport.ask(&ask).map_err(|unreachable| {
            unavailable(format!("the forge was not reached: {}", unreachable.reason))
        })?;
        if reply.status != 201 {
            return Err(unavailable(format!(
                "the forge answered {} and gave no token",
                reply.status
            )));
        }
        let (secret, expiry) =
            read_minted(&reply.body, owner, name, seconds).map_err(unavailable)?;

        // Never later than the hour the facade promises, whatever the
        // clock of the forge says.
        let life = u64::try_from(FORGE_TOKEN_MAX_LIFE.as_millis()).unwrap_or(u64::MAX);
        let latest = now.unix_millis().saturating_add(life);
        let ends = u64::try_from(expiry).unwrap_or(0).saturating_mul(1000);
        Ok(ForgeToken {
            username: USERNAME.to_owned(),
            secret,
            expires: Timestamp::from_unix_millis(ends.min(latest)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_tolerates_small_clock_skew_without_accepting_long_lived_tokens() {
        let now = 1000;
        assert!(check_expiry(now + 31, now).is_ok());
        assert!(check_expiry(now + 30, now).is_err());
        assert!(check_expiry(now + 3600, now).is_ok());
        assert!(check_expiry(now + 3601, now).is_ok());
        assert!(check_expiry(now + 3720, now).is_ok());
        assert!(check_expiry(now + 3721, now).is_err());
        assert!(check_expiry(now + 7200, now).is_err());
    }

    #[test]
    fn a_token_is_letters_digits_and_underscores_and_nothing_that_ends_a_line() {
        assert!(valid_token("ghs_Not_A_Token_0123"));
        for other in ["", "a b", "fake\npassword=injection", "a=b", "a\r", "ä"] {
            assert!(!valid_token(other), "{other:?}");
        }
        assert!(valid_token(&"a".repeat(1024)));
        assert!(!valid_token(&"a".repeat(1025)));
    }

    #[test]
    fn a_token_of_both_formats_the_forge_writes_is_one() {
        // The forge's documentation (2026-05-26) names both: an opaque text
        // without a dot, and `ghs_<app id>_<JWT>` of about 520 characters
        // with two dots. The pattern it recommends is
        // `ghs_[A-Za-z0-9\.\-_]{36,}`.
        let opaque = format!("ghs_{}", "a1B2".repeat(9));
        let jwt = format!(
            "ghs_1234_{}.{}-_x.{}",
            "e".repeat(36),
            "p".repeat(100),
            "s-_9".repeat(85)
        );
        assert_eq!(jwt.matches('.').count(), 2);
        assert!(jwt.len() > 480, "{}", jwt.len());
        for token in [opaque, jwt] {
            assert!(valid_token(&token), "{}", token.len());
        }
    }

    #[test]
    fn what_is_no_key_signs_nothing_and_is_not_repeated() {
        let error = app_jwt(1234, &Hidden("fake_secret_do_not_echo".to_owned()), 1000);
        let reason = error.err().expect("no JWT");
        assert_eq!(reason, "the key of the App is no RSA key in PEM");
    }

    #[test]
    fn only_a_repository_of_the_forge_with_an_owner_and_a_name_is_one() {
        let repository = |text: &str| text.parse::<Repository>().expect("a repository");
        assert_eq!(
            owner_and_name(&repository("github.com/owner/name")),
            Some(("owner", "name"))
        );
        assert_eq!(
            owner_and_name(&repository("GitHub.com/owner/name.git")),
            Some(("owner", "name"))
        );
        assert_eq!(
            owner_and_name(&repository("forge.example/owner/name")),
            None
        );
        assert_eq!(
            owner_and_name(&repository("github.com/owner/group/name")),
            None
        );
    }
}
