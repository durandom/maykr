//! The secrets of the daemon: what the Slayer declares of each in the
//! configuration tree, and the values, sealed, in the state tree.
//!
//! ```text
//! <config>/secrets.toml            what is declared, and no value
//! <state>/secrets/key              32 random bytes, mode 0600
//! <state>/secrets/<name>.sealed    one value, mode 0600
//! ```
//!
//! ```toml
//! [secrets.catalog]
//! env = "CATALOG_API_KEY"   # the variable a command gets it in
//! for = ["catalog"]         # the words a command may ask with
//! arenas = ["main"]         # whose Sessions get it; without it the Slayer alone
//! ```
//!
//! The file is read when the daemon starts and at every `set`, and at no
//! other time: a secret that is taken from an Arena there is given in it
//! until then. The list says what counts.
//!
//! A value is sealed with ChaCha20-Poly1305 and bound to its name: what was
//! sealed for one secret does not open as another. The key lies beside the
//! values. So `cat` and `grep` put no value into a transcript, and that is
//! all: whoever runs as the daemon's user can open them. The backups hold
//! neither the values nor the key. The Slayer has every value elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use maykr_core::{
    Asker, Declared, Given, Purpose, Secret, SecretEntry, SecretName, SecretState, Secrets,
    SecretsError, Timestamp, VariableName, secrets_for,
};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use toml::Spanned;

use crate::{FilesError, Home, private};

/// The name of the file with what is declared.
pub const SECRETS: &str = "secrets.toml";

/// The form of a sealed value this code writes. Another one is not read.
const FORMAT: u32 = 1;

const KEY_LEN: usize = 32;

/// What the name of the file of a value ends with. A secret may be called
/// `key`.
const SEALED: &str = "sealed";

/// What a file that is refused should say.
const ENTRY: &str = "an entry is [secrets.<name>] with env = \"<VARIABLE>\", for = [\"<word>\"] and, \
                     for the Sessions of an Arena, arenas = [\"<arena>\"], and nothing else. Its \
                     value is set with `maykr secret set <name>`";

/// See the head of this file.
#[derive(Debug, Clone)]
pub struct FileSecrets {
    file: PathBuf,
    dir: PathBuf,
    declared: BTreeMap<SecretName, Declared>,
    /// Whether a write waits until the disk holds it.
    to_disk: bool,
}

/// `secrets.toml`. The texts are checked by hand: an error of theirs would
/// repeat them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    secrets: BTreeMap<Spanned<String>, Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    env: String,
    #[serde(rename = "for")]
    purposes: Vec<String>,
    #[serde(default)]
    arenas: Vec<String>,
}

/// The file of one value.
#[derive(Serialize, Deserialize)]
struct Sealed {
    format: u32,
    set: Timestamp,
    /// Both in base64.
    nonce: String,
    sealed: String,
}

fn words<T: FromStr + Ord>(words: &[String]) -> Option<BTreeSet<T>> {
    words.iter().map(|word| word.parse().ok()).collect()
}

/// What the text of the file declares. A refusal names the place and never
/// what stands there: it may be a value that has no place in the file, and
/// the parser's own words quote it.
fn parse(text: &str) -> Result<BTreeMap<SecretName, Declared>, String> {
    let line = |at: usize| 1 + text.bytes().take(at).filter(|byte| *byte == b'\n').count();
    let file: File = toml::from_str(text).map_err(|error| {
        let at = error.span().map_or(0, |span| span.start);
        format!("line {} does not fit: {ENTRY}", line(at))
    })?;
    let mut declared = BTreeMap::new();
    for (name, entry) in file.secrets {
        let at = line(name.span().start);
        let name: SecretName = name.get_ref().parse().map_err(|_| {
            format!("line {at}: the name of a secret is lowercase letters, digits and dashes")
        })?;
        let refused = |what: &str| format!("[secrets.{name}]: {what}");
        let variable: VariableName = entry.env.parse().map_err(|_| {
            refused(
                "env is no name of a variable: capital letters, digits and underscores, no \
                 digit first and not MAYKR_ at the start",
            )
        })?;
        let purposes = words(&entry.purposes).ok_or_else(|| {
            refused("a word in for is not lowercase letters, digits and dashes alone")
        })?;
        if purposes.is_empty() {
            return Err(refused("for is empty, so no command could ask for it"));
        }
        let arenas = words(&entry.arenas).ok_or_else(|| {
            refused("a word in arenas is no name of an Arena: lowercase letters, digits and dashes")
        })?;
        let secret = Declared {
            name: name.clone(),
            variable,
            purposes,
            arenas,
        };
        declared.insert(name, secret);
    }
    one_value_for_a_variable(&declared)?;
    Ok(declared)
}

/// A command gets one value in a variable. Two secrets for the same purpose
/// in the same variable would leave it to chance which one.
fn one_value_for_a_variable(declared: &BTreeMap<SecretName, Declared>) -> Result<(), String> {
    let mut taken: BTreeMap<(&Purpose, &VariableName), &SecretName> = BTreeMap::new();
    for secret in declared.values() {
        for purpose in &secret.purposes {
            let variable = &secret.variable;
            if let Some(other) = taken.insert((purpose, variable), &secret.name) {
                return Err(format!(
                    "[secrets.{other}] and [secrets.{}] are both for {purpose} and both name \
                     {variable}: a command gets one value in it",
                    secret.name
                ));
            }
        }
    }
    Ok(())
}

/// What the file declares. Without the file nothing is.
fn read(path: &Path) -> Result<BTreeMap<SecretName, Declared>, FilesError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path: path.to_owned(),
                reason: error.to_string(),
            });
        }
    };
    parse(&text).map_err(|reason| FilesError::Invalid {
        path: path.to_owned(),
        reason,
    })
}

fn unavailable(reason: String) -> SecretsError {
    SecretsError::Unavailable { reason }
}

fn random<const N: usize>() -> Result<[u8; N], SecretsError> {
    let mut bytes = [0u8; N];
    let filled = SystemRandom::new().fill(&mut bytes);
    filled.map_err(|_| unavailable("the system gives no random bytes".to_owned()))?;
    Ok(bytes)
}

impl FileSecrets {
    /// The secrets of this home. What is declared is read; no value is
    /// opened, and nothing is made before the first value is set.
    pub fn open(home: &Home) -> Result<Self, FilesError> {
        let file = home.config().join(SECRETS);
        Ok(Self {
            declared: read(&file)?,
            file,
            dir: home.state().join("secrets"),
            to_disk: true,
        })
    }

    /// The same store, whose writes do not wait for the disk: for the
    /// tests, as the token store's.
    #[must_use]
    pub fn not_waiting_for_the_disk(mut self) -> Self {
        self.to_disk = false;
        self
    }

    /// What is declared, in the order of the names.
    pub fn declared(&self) -> impl Iterator<Item = &Declared> {
        self.declared.values()
    }

    /// Whether a value lies there. It is not opened.
    pub fn has_value(&self, secret: &SecretName) -> bool {
        self.path_of(secret).exists()
    }

    fn path_of(&self, secret: &SecretName) -> PathBuf {
        self.dir.join(format!("{secret}.{SEALED}"))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), SecretsError> {
        private::replace(path, bytes, self.to_disk)
            .map_err(|error| unavailable(format!("{} cannot be written: {error}", path.display())))
    }

    /// The key; `None` when there is none.
    fn key(&self) -> Result<Option<LessSafeKey>, SecretsError> {
        let path = self.dir.join("key");
        let refused = |why: String| {
            let what = format!("the key of the secrets, {}, is not used", path.display());
            unavailable(format!("{what}: {why}"))
        };
        let held = match fs::symlink_metadata(&path) {
            Ok(held) => held,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(refused(error.to_string())),
        };
        if !held.is_file() {
            return Err(refused("it is not a file".to_owned()));
        }
        if held.permissions().mode() & 0o077 != 0 {
            let why = "others than the daemon's user can read it. If nobody did, take that \
                       right away with chmod 600; if somebody may have, no value it sealed is a \
                       secret any more";
            return Err(refused(why.to_owned()));
        }
        let bytes = fs::read(&path).map_err(|error| refused(error.to_string()))?;
        let key = UnboundKey::new(&CHACHA20_POLY1305, &bytes)
            .map_err(|_| refused(format!("it is not {KEY_LEN} bytes long")))?;
        Ok(Some(LessSafeKey::new(key)))
    }

    /// The key to seal a value with, made when there is none and nothing
    /// was sealed yet.
    fn key_to_seal(&self) -> Result<LessSafeKey, SecretsError> {
        if let Some(key) = self.key()? {
            return Ok(key);
        }
        if self.holds_a_value()? {
            return Err(self.lost());
        }
        self.write(&self.dir.join("key"), &random::<KEY_LEN>()?)?;
        self.key()?.ok_or_else(|| self.lost())
    }

    fn holds_a_value(&self) -> Result<bool, SecretsError> {
        let unknown = |error: std::io::Error| {
            unavailable(format!("{} cannot be read: {error}", self.dir.display()))
        };
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(unknown(error)),
        };
        for entry in entries {
            let path = entry.map_err(unknown)?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == SEALED)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Values without the key they were sealed with. A new key would open
    /// none of them, so none is made while they lie there.
    fn lost(&self) -> SecretsError {
        let dir = self.dir.display();
        unavailable(format!(
            "the key is gone that the values in {dir} are sealed with, and nothing opens them: \
             remove {dir} and set every value again"
        ))
    }

    /// The file of a value, as it was written; `None` when nobody set one.
    fn sealed(&self, secret: &SecretName) -> Result<Option<Sealed>, SecretsError> {
        let path = self.path_of(secret);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(self.unreadable(secret, &error.to_string())),
        };
        // What the file holds is never repeated.
        let sealed: Sealed = serde_json::from_str(&text)
            .map_err(|_| self.unreadable(secret, "it is not what the daemon wrote"))?;
        if sealed.format != FORMAT {
            let why = format!("its form is {}, this daemon reads {FORMAT}", sealed.format);
            return Err(self.unreadable(secret, &why));
        }
        Ok(Some(sealed))
    }

    fn unreadable(&self, secret: &SecretName, why: &str) -> SecretsError {
        let path = self.path_of(secret);
        unavailable(format!(
            "the value of the secret {secret} in {} cannot be read: {why}. Set it again with \
             `maykr secret set {secret}`",
            path.display()
        ))
    }

    fn unseal(&self, secret: &SecretName, sealed: &Sealed) -> Result<Secret, SecretsError> {
        let key = self.key()?.ok_or_else(|| self.lost())?;
        let opened = || {
            let nonce = STANDARD.decode(&sealed.nonce).ok()?;
            let nonce = Nonce::try_assume_unique_for_key(&nonce).ok()?;
            let mut bytes = STANDARD.decode(&sealed.sealed).ok()?;
            let name = Aad::from(secret.as_str());
            let value = key.open_in_place(nonce, name, &mut bytes).ok()?;
            String::from_utf8(value.to_vec()).ok()
        };
        let why = "it was not sealed for this secret with the key that is there";
        let value = opened().ok_or_else(|| self.unreadable(secret, why))?;
        Ok(Secret::new(value))
    }
}

impl Secrets for FileSecrets {
    fn list(&self, asker: &Asker) -> Result<Vec<SecretEntry>, SecretsError> {
        let entry = |secret: &Declared| {
            let held = self.sealed(&secret.name);
            let state = match &held {
                _ if !secret.is_for(asker) => SecretState::NotForArena,
                Ok(None) => SecretState::NoValue,
                Ok(Some(sealed)) if self.unseal(&secret.name, sealed).is_ok() => SecretState::Ok,
                _ => SecretState::Unreadable,
            };
            SecretEntry {
                declared: secret.clone(),
                set: held.ok().flatten().map(|sealed| sealed.set),
                state,
            }
        };
        Ok(self.declared.values().map(entry).collect())
    }

    fn give(&self, purpose: &Purpose, asker: &Asker) -> Result<Given, SecretsError> {
        let (due, elsewhere) = secrets_for(self.declared.values(), purpose, asker)?;
        let mut variables = BTreeMap::new();
        for secret in due {
            let name = &secret.name;
            let sealed = self.sealed(name)?.ok_or_else(|| SecretsError::NoValue {
                secret: name.clone(),
            })?;
            variables.insert(secret.variable.clone(), self.unseal(name, &sealed)?);
        }
        Ok(Given {
            variables,
            elsewhere,
        })
    }

    fn set(
        &mut self,
        secret: &SecretName,
        value: &Secret,
        now: Timestamp,
    ) -> Result<(), SecretsError> {
        self.declared = read(&self.file).map_err(|error| unavailable(error.to_string()))?;
        if !self.declared.contains_key(secret) {
            return Err(SecretsError::NotDeclared {
                secret: secret.clone(),
            });
        }
        let key = self.key_to_seal()?;
        let nonce: [u8; NONCE_LEN] = random()?;
        let mut bytes = value.expose().as_bytes().to_vec();
        let name = Aad::from(secret.as_str());
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), name, &mut bytes)
            .map_err(|_| unavailable(format!("the value of {secret} cannot be sealed")))?;
        let sealed = Sealed {
            format: FORMAT,
            set: now,
            nonce: STANDARD.encode(nonce),
            sealed: STANDARD.encode(bytes),
        };
        let text = serde_json::to_vec(&sealed).map_err(|error| unavailable(error.to_string()))?;
        self.write(&self.path_of(secret), &text)
    }
}
