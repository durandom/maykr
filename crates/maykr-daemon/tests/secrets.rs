//! The secrets of the daemon's home: declared in one tree, sealed in the
//! other. They pass the contract of the Secrets facade, no file holds a
//! value in the clear, and no refusal repeats what it refuses.

mod scratch;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_core::{
    Asker, Declared, Secret, SecretName, SecretState, Secrets, SecretsError, Timestamp,
};
use maykr_daemon::{FileSecrets, Home};
use maykr_testkit::secrets_contract::SecretsBench;
use scratch::Scratch;

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// A throwaway home with a file of secrets.
struct At {
    scratch: Scratch,
}

impl At {
    fn new(file: &str) -> Self {
        let at = Self {
            scratch: Scratch::new("secrets"),
        };
        at.declare(file);
        at
    }

    fn home(&self) -> Home {
        let path = |name: &str| Some(self.scratch.path().join(name).display().to_string());
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => path("config"),
            "MAYKR_STATE_DIR" => path("state"),
            _ => None,
        };
        Home::from_env(var).expect("a home")
    }

    /// Writes the file the Slayer writes.
    fn declare(&self, file: &str) {
        let home = self.home();
        fs::create_dir_all(home.config()).unwrap();
        fs::write(home.config().join("secrets.toml"), file).unwrap();
    }

    /// The secrets, as a daemon that starts finds them.
    fn open(&self) -> FileSecrets {
        let secrets = FileSecrets::open(&self.home()).expect("the secrets");
        secrets.not_waiting_for_the_disk()
    }

    /// Why a daemon that starts finds none.
    fn refused(&self) -> String {
        let error = FileSecrets::open(&self.home()).expect_err("the file is wrong");
        error.to_string()
    }

    /// A file of the state tree the secrets are kept in.
    fn kept(&self, name: &str) -> PathBuf {
        self.home().state().join("secrets").join(name)
    }
}

/// One secret for the purpose `catalog`, for the Slayer alone.
fn entry(name: &str, variable: &str) -> String {
    format!("[secrets.{name}]\nenv = \"{variable}\"\nfor = [\"catalog\"]\n")
}

fn secret(name: &str) -> SecretName {
    name.parse().expect("the name of a secret")
}

/// A value nobody wrote down: made when the test runs.
fn value() -> Secret {
    let mut bytes = [0u8; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .expect("random bytes");
    Secret::new(bytes.map(|byte| format!("{byte:02x}")).concat())
}

fn set(secrets: &mut FileSecrets, name: &str) -> Secret {
    let value = value();
    secrets.set(&secret(name), &value, NOW).expect(name);
    value
}

/// The value the Slayer's command would find in a variable.
fn given(secrets: &FileSecrets, variable: &str) -> Result<Secret, SecretsError> {
    let given = secrets.give(&"catalog".parse().unwrap(), &Asker::Slayer)?;
    Ok(given.variables[&variable.parse().unwrap()].clone())
}

fn unavailable<T: std::fmt::Debug>(refused: Result<T, SecretsError>) -> String {
    match refused {
        Err(SecretsError::Unavailable { reason }) => reason,
        other => panic!("not said to be unavailable: {other:?}"),
    }
}

/// The bench of the contract: a home whose file says what the case
/// declares.
struct Bench {
    at: At,
    declared: BTreeMap<SecretName, Declared>,
    secrets: FileSecrets,
}

impl Bench {
    fn new() -> Self {
        let at = At::new("");
        let secrets = at.open();
        Self {
            at,
            declared: BTreeMap::new(),
            secrets,
        }
    }
}

fn words<T: ToString>(words: impl IntoIterator<Item = T>) -> String {
    let quoted = words
        .into_iter()
        .map(|word| format!("\"{}\"", word.to_string()));
    format!("[{}]", quoted.collect::<Vec<_>>().join(", "))
}

impl SecretsBench for Bench {
    fn secrets(&mut self) -> &mut dyn Secrets {
        &mut self.secrets
    }

    fn declare(&mut self, secret: Declared) {
        self.declared.insert(secret.name.clone(), secret);
        let mut file = String::new();
        for secret in self.declared.values() {
            file.push_str(&format!(
                "[secrets.{}]\nenv = \"{}\"\nfor = {}\n",
                secret.name,
                secret.variable,
                words(&secret.purposes)
            ));
            if !secret.arenas.is_empty() {
                file.push_str(&format!("arenas = {}\n", words(&secret.arenas)));
            }
        }
        self.at.declare(&file);
        self.secrets = self.at.open();
    }

    /// One sign of what is sealed is another one.
    fn spoil(&mut self, secret: &SecretName) {
        let path = self.at.kept(&format!("{secret}.sealed"));
        let text = fs::read_to_string(&path).unwrap();
        let (head, sealed) = text.split_once("\"sealed\":\"").expect("a sealed text");
        let first = if sealed.starts_with('A') { 'B' } else { 'A' };
        let spoilt = format!("{head}\"sealed\":\"{first}{}", &sealed[1..]);
        assert_ne!(spoilt, text);
        fs::write(&path, spoilt).unwrap();
    }
}

maykr_testkit::secrets_contract!(|| Box::new(Bench::new()));

#[test]
fn a_value_is_still_there_after_the_daemon_was_started_again() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let value = set(&mut at.open(), "catalog");

    let after = at.open();

    assert_eq!(given(&after, "CATALOG"), Ok(value));
    assert_eq!(after.list(&Asker::Slayer).unwrap()[0].set, Some(NOW));
}

/// Every file below a directory.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found.sort();
    found
}

#[test]
fn no_file_holds_a_value_in_the_clear_and_each_is_for_the_daemon_alone() {
    let at = At::new(&(entry("catalog", "CATALOG") + &entry("account", "ACCOUNT")));
    let mut secrets = at.open();
    let values = [set(&mut secrets, "catalog"), set(&mut secrets, "account")];

    let state = at.home().state().to_owned();
    let kept = files(&state);

    let names = ["account.sealed", "catalog.sealed", "key"];
    assert_eq!(kept, names.map(|name| at.kept(name)));
    for path in kept {
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for value in &values {
            assert!(!text.contains(&value.expose()[..12]), "{}", path.display());
        }
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{}", path.display());
    }
    let dir = fs::metadata(at.kept("")).unwrap().permissions().mode();
    assert_eq!(dir & 0o777, 0o700);
}

#[test]
fn the_same_value_set_twice_is_sealed_in_another_way() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    let value = set(&mut secrets, "catalog");
    let first = fs::read(at.kept("catalog.sealed")).unwrap();

    secrets.set(&secret("catalog"), &value, NOW).unwrap();

    assert_ne!(fs::read(at.kept("catalog.sealed")).unwrap(), first);
    assert_eq!(given(&secrets, "CATALOG"), Ok(value));
}

#[test]
fn a_key_that_others_can_read_is_not_used() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    set(&mut secrets, "catalog");
    let key = at.kept("key");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o640)).unwrap();

    let reason = unavailable(given(&secrets, "CATALOG"));
    assert!(reason.contains(&key.display().to_string()), "{reason}");
    let list = secrets.list(&Asker::Slayer).unwrap();
    assert_eq!(list[0].state, SecretState::Unreadable);
    // And nothing new is sealed with it.
    unavailable(secrets.set(&secret("catalog"), &value(), NOW));
}

#[test]
fn a_value_sealed_for_another_secret_does_not_open() {
    let at = At::new(&(entry("catalog", "CATALOG") + &entry("account", "ACCOUNT")));
    let mut secrets = at.open();
    set(&mut secrets, "account");
    set(&mut secrets, "catalog");
    fs::copy(at.kept("account.sealed"), at.kept("catalog.sealed")).unwrap();

    let reason = unavailable(given(&secrets, "CATALOG"));

    assert!(reason.contains("maykr secret set catalog"), "{reason}");
}

#[test]
fn a_value_of_a_form_this_daemon_does_not_write_is_not_read() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    set(&mut secrets, "catalog");
    let path = at.kept("catalog.sealed");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("\"format\":1", "\"format\":2")).unwrap();

    let reason = unavailable(given(&secrets, "CATALOG"));

    assert!(reason.contains("its form is 2"), "{reason}");
}

/// A new key would leave every value that is there sealed for good, and
/// nobody would be told.
#[test]
fn a_lost_key_is_said_and_never_replaced_while_values_lie_there() {
    let at = At::new(&(entry("catalog", "CATALOG") + &entry("account", "ACCOUNT")));
    let mut secrets = at.open();
    set(&mut secrets, "account");
    set(&mut secrets, "catalog");
    fs::remove_file(at.kept("key")).unwrap();

    for refused in [
        unavailable(given(&secrets, "CATALOG")),
        unavailable(secrets.set(&secret("catalog"), &value(), NOW)),
    ] {
        assert!(refused.contains("the key is gone"), "{refused}");
        let dir = at.kept("").display().to_string();
        assert!(refused.contains(dir.trim_end_matches('/')), "{refused}");
    }
    let left = [at.kept("account.sealed"), at.kept("catalog.sealed")];
    assert_eq!(files(at.home().state()), left);
    // What it says to do is the way out.
    fs::remove_dir_all(at.kept("")).unwrap();
    let value = set(&mut secrets, "catalog");
    set(&mut secrets, "account");
    assert_eq!(given(&secrets, "CATALOG"), Ok(value));
}

/// A daemon that was killed while it wrote its first key, or its first
/// value, left a file beside the place. Nothing is sealed yet, so that is
/// no value a new key would lose.
#[test]
fn what_a_write_that_was_cut_short_left_behind_keeps_no_key_from_being_made() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    fs::create_dir_all(at.kept("")).unwrap();
    fs::write(at.kept("key.new"), [0u8; 7]).unwrap();
    fs::write(at.kept("catalog.sealed.new"), "{\"format\":1,").unwrap();

    let value = set(&mut secrets, "catalog");

    assert_eq!(given(&secrets, "CATALOG"), Ok(value));
    assert_eq!(
        files(at.home().state()),
        [at.kept("catalog.sealed"), at.kept("key")]
    );
}

#[test]
fn half_a_value_never_takes_the_place_of_a_whole_one() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    let old = set(&mut secrets, "catalog");
    // A daemon was killed while it wrote the next one.
    let whole = fs::read(at.kept("catalog.sealed")).unwrap();
    fs::write(at.kept("catalog.sealed.new"), &whole[..whole.len() / 2]).unwrap();

    let mut after = at.open();

    assert_eq!(given(&after, "CATALOG"), Ok(old));
    let new = set(&mut after, "catalog");
    assert_eq!(given(&after, "CATALOG"), Ok(new));
    assert_eq!(
        files(at.home().state()),
        [at.kept("catalog.sealed"), at.kept("key")]
    );
}

#[test]
fn a_secret_may_be_called_like_the_file_of_the_key() {
    let at = At::new(&entry("key", "CATALOG"));
    let mut secrets = at.open();
    let value = set(&mut secrets, "key");
    assert_eq!(given(&secrets, "CATALOG"), Ok(value));
}

#[test]
fn a_change_of_the_file_counts_once_a_value_is_set_or_the_daemon_starts() {
    let wide = entry("catalog", "CATALOG") + "arenas = [\"main\"]\n";
    let at = At::new(&wide);
    let mut secrets = at.open();
    set(&mut secrets, "catalog");
    let purpose = "catalog".parse().unwrap();
    let main = Asker::Session {
        arena: "main".parse().unwrap(),
    };

    // The Slayer takes the Arena away and declares one more.
    at.declare(&(entry("catalog", "CATALOG") + &entry("account", "ACCOUNT")));
    assert!(secrets.give(&purpose, &main).is_ok());
    assert!(at.open().give(&purpose, &main).is_err());

    let account = set(&mut secrets, "account");
    assert!(secrets.give(&purpose, &main).is_err());
    assert_eq!(given(&secrets, "ACCOUNT"), Ok(account));

    // A file that is wrong now is said, and what counted counts on.
    at.declare("[secrets.catalog]\n");
    let reason = unavailable(secrets.set(&secret("catalog"), &value(), NOW));
    assert!(reason.contains("secrets.toml"), "{reason}");
    assert_eq!(secrets.list(&Asker::Slayer).unwrap().len(), 2);
}

#[test]
fn without_a_file_nothing_is_declared_and_nothing_is_made() {
    let scratch = Scratch::new("secrets");
    let at = At { scratch };
    let mut secrets = at.open();

    assert_eq!(secrets.list(&Asker::Slayer), Ok(Vec::new()));
    let refused = secrets.set(&secret("catalog"), &value(), NOW);
    let secret = secret("catalog");
    assert_eq!(refused, Err(SecretsError::NotDeclared { secret }));
    assert_eq!(files(at.scratch.path()), [] as [PathBuf; 0]);
}

/// The one mistake the file invites: the value is written where only its
/// name belongs.
#[test]
fn a_value_in_the_file_is_refused_by_its_place_and_not_repeated() {
    let value = value();
    let value = value.expose();
    let cases = [
        // As a key of its own, which no entry has.
        (
            entry("catalog", "CATALOG") + &format!("value = \"{value}\"\n"),
            "line 4",
        ),
        (
            entry("catalog", "CATALOG") + &format!("\"{value}\" = 1\n"),
            "line 4",
        ),
        (format!("key = \"{value}\"\n"), "line 1"),
        // In the place of the variable, of what it is for, of an Arena.
        (entry("catalog", value), "[secrets.catalog]"),
        (
            format!("[secrets.catalog]\nenv = \"CATALOG\"\nfor = \"{value}\"\n"),
            "line 3",
        ),
        (
            format!("[secrets.catalog]\nenv = \"CATALOG\"\nfor = [\"{value}=\"]\n"),
            "[secrets.catalog]",
        ),
        (
            entry("catalog", "CATALOG") + &format!("arenas = [\"{value}=\"]\n"),
            "[secrets.catalog]",
        ),
        // In the place of the entry, and of its name.
        (format!("[secrets]\ncatalog = \"{value}\"\n"), "line 2"),
        (
            format!("\n[secrets.\"{value}=\"]\nenv = \"X\"\nfor = [\"x\"]\n"),
            "line 2",
        ),
        // In a file that is no TOML at all.
        (format!("[secrets.catalog]\nenv = {value}\n"), "line 2"),
        (value.to_owned(), "line 1"),
    ];
    for (file, place) in cases {
        let refused = At::new(&file).refused();
        let hidden = file.replace(value, "<value>");
        assert!(!refused.contains(&value[..12]), "{hidden}");
        assert!(refused.contains(place), "{refused}: {hidden}");
        assert!(refused.contains("secrets.toml"), "{refused}: {hidden}");
        assert_eq!(refused.lines().count(), 1, "{refused}: {hidden}");
    }
}

#[test]
fn an_entry_that_could_give_nothing_or_two_things_at_once_is_refused() {
    let nothing = "[secrets.catalog]\nenv = \"CATALOG\"\nfor = []\n";
    let refused = At::new(nothing).refused();
    assert!(refused.contains("[secrets.catalog]"), "{refused}");
    assert!(refused.contains("for"), "{refused}");

    // One command cannot get two values in one variable.
    let refused = At::new(&(entry("one", "CATALOG") + &entry("two", "CATALOG"))).refused();
    for part in ["[secrets.one]", "[secrets.two]", "CATALOG", "catalog"] {
        assert!(refused.contains(part), "{refused}");
    }
    // Two commands can.
    let other = "[secrets.two]\nenv = \"CATALOG\"\nfor = [\"other\"]\n";
    At::new(&(entry("one", "CATALOG") + other)).open();
}

#[test]
fn no_error_and_no_debug_form_shows_a_value_or_the_key() {
    let at = At::new(&entry("catalog", "CATALOG"));
    let mut secrets = at.open();
    let value = set(&mut secrets, "catalog");
    assert!(!format!("{secrets:?}").contains(value.expose()));

    // Somebody put the value itself where the sealed one was.
    let sealed = at.kept("catalog.sealed");
    for text in [
        value.expose().to_owned(),
        format!("\"{}\"", value.expose()),
        format!("{{\"format\":\"{}\"}}", value.expose()),
    ] {
        fs::write(&sealed, text).unwrap();
        let reason = unavailable(given(&secrets, "CATALOG"));
        assert!(!reason.contains(&value.expose()[..12]), "not repeated");
        assert!(reason.contains("catalog.sealed"), "{reason}");
    }
}
