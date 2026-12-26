//! A forge in memory that mints as the real one does, keys that are made
//! when the tests run, and the bench of the ForgeTokens contract on them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use maykr_core::{ForgeTokens, ProjectKey, Repository, Timestamp};
use maykr_forge_token_github::{
    Allowlist, Ask, Entry, GithubAppTokens, Reply, Transport, Unreachable,
};
use maykr_testkit::forge_tokens_contract::ForgeTokensBench;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// The time of the tests, as the contract has it.
pub const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// The same in seconds.
pub const NOW_SECONDS: i64 = 1_798_000_000;

/// A pair of keys: the private one and the public one, both in PEM.
pub struct Pair {
    pub private: String,
    pub public: String,
}

fn new_pair() -> Pair {
    let key = rsa::RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).expect("a key");
    let private = key.to_pkcs1_pem(LineEnding::LF).expect("PEM").to_string();
    let public = key.to_public_key().to_public_key_pem(LineEnding::LF);
    Pair {
        private,
        public: public.expect("PEM"),
    }
}

/// The keys of the two Apps of the tests. They are made once a test
/// process, live in its memory and in throwaway files, and are never in
/// the repository.
pub fn pairs() -> &'static [Pair; 2] {
    static PAIRS: OnceLock<[Pair; 2]> = OnceLock::new();
    // Side by side: finding the primes takes seconds in a debug build.
    PAIRS.get_or_init(|| {
        std::thread::scope(|scope| {
            let other = scope.spawn(new_pair);
            [new_pair(), other.join().expect("a pair of keys")]
        })
    })
}

/// A directory that goes when it is dropped.
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("maykr-mint-{what}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir.canonicalize().expect("the scratch directory"))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file only its owner can read, as a key file is.
    pub fn private_file(&self, name: &str, text: &str) -> PathBuf {
        self.file(name, text, 0o600)
    }

    pub fn file(&self, name: &str, text: &str, mode: u32) -> PathBuf {
        let path = self.0.join(name);
        let _ = fs::remove_file(&path);
        let mut options = fs::OpenOptions::new();
        let mut file = options.write(true).create_new(true).mode(mode).open(&path);
        file.as_mut()
            .expect("a file")
            .write_all(text.as_bytes())
            .expect("written");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One App installed on one owner, as the forge knows it.
#[derive(Debug)]
struct Installation {
    app: String,
    public: String,
    owner: String,
    repositories: Vec<String>,
}

/// A token the forge gave out, and what it takes it for.
#[derive(Debug, Clone, PartialEq)]
pub struct Issued {
    pub secret: String,
    /// Every repository the token works on, as `owner/name`.
    pub repositories: Vec<String>,
    /// What it may do there.
    pub permissions: Value,
}

/// One call the forge got.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub installation: u64,
    pub body: Value,
    pub claims: Value,
    /// The `Debug` form of the question, as a log would have it.
    pub shown: String,
}

#[derive(Debug, Default)]
struct Inner {
    now: i64,
    installations: BTreeMap<u64, Installation>,
    issued: Vec<Issued>,
    asked: Vec<Asked>,
    cut: bool,
    scripted: Option<Reply>,
}

/// The forge in memory. A clone is a second handle to the same forge.
#[derive(Debug, Clone)]
pub struct FakeForge {
    inner: Rc<RefCell<Inner>>,
}

fn reply(status: u16, body: Value) -> Reply {
    Reply {
        status,
        body: body.to_string(),
    }
}

/// A time as the forge writes it.
pub fn written(seconds: i64) -> String {
    let at = OffsetDateTime::from_unix_timestamp(seconds).expect("a time");
    at.format(&Rfc3339).expect("a text")
}

/// What the forge answers with a token.
pub fn minted(token: &str, ends_in: i64) -> Value {
    json!({"token": token, "expires_at": written(NOW_SECONDS + ends_in)})
}

impl FakeForge {
    pub fn new() -> Self {
        let inner = Inner {
            now: NOW_SECONDS,
            ..Inner::default()
        };
        Self {
            inner: Rc::new(RefCell::new(inner)),
        }
    }

    /// An App with this public key is installed on an owner, for these
    /// repositories of the owner.
    pub fn install(&self, id: u64, app: u64, public: &str, owner: &str, repositories: &[&str]) {
        let installation = Installation {
            app: app.to_string(),
            public: public.to_owned(),
            owner: owner.to_owned(),
            repositories: repositories.iter().map(|name| (*name).to_owned()).collect(),
        };
        self.inner
            .borrow_mut()
            .installations
            .insert(id, installation);
    }

    /// The next question that proves itself gets this answer, whatever it
    /// asks for.
    pub fn answer_next(&self, status: u16, body: Value) {
        self.inner.borrow_mut().scripted = Some(reply(status, body));
    }

    pub fn cut_off(&self) {
        self.inner.borrow_mut().cut = true;
    }

    pub fn issued(&self) -> Vec<Issued> {
        self.inner.borrow().issued.clone()
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.inner.borrow().asked.clone()
    }
}

impl Transport for FakeForge {
    fn ask(&mut self, ask: &Ask<'_>) -> Result<Reply, Unreachable> {
        let mut inner = self.inner.borrow_mut();
        if inner.cut {
            return Err(Unreachable {
                reason: "the test cut the forge off".to_owned(),
            });
        }
        let no = |status: u16| Ok(reply(status, json!({"message": "fake_secret_do_not_echo"})));
        let now = inner.now;
        let Some(installation) = inner.installations.get(&ask.installation) else {
            return no(404);
        };

        // The JWT is the App's: signed with its key, made by now, not at
        // its end, and of no more than ten minutes.
        let key = DecodingKey::from_rsa_pem(installation.public.as_bytes()).expect("a public key");
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_exp = false;
        validation.validate_aud = false;
        let Ok(decoded) = decode::<Value>(ask.bearer, &key, &validation) else {
            return no(401);
        };
        let claims = decoded.claims;
        let (iat, exp) = (claims["iat"].as_i64(), claims["exp"].as_i64());
        let (Some(iat), Some(exp)) = (iat, exp) else {
            return no(401);
        };
        if claims["iss"] != installation.app.as_str() || iat > now || exp <= now || exp - iat > 600
        {
            return no(401);
        }

        let body: Value = serde_json::from_str(ask.body).expect("the body is JSON");
        let owner = installation.owner.clone();
        let all = installation.repositories.clone();
        inner.asked.push(Asked {
            installation: ask.installation,
            body: body.clone(),
            claims,
            shown: format!("{ask:?}"),
        });
        if let Some(scripted) = inner.scripted.take() {
            return Ok(scripted);
        }

        // Without a list of repositories the token is for all of the
        // installation; without permissions it has all of the App.
        let names: Vec<String> = match body.get("repositories").and_then(Value::as_array) {
            Some(names) => names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            None => all.clone(),
        };
        if names.iter().any(|name| !all.contains(name)) {
            return no(422);
        }
        let selected = body.get("repositories").is_some();
        let asked_for = body.get("permissions").cloned();
        let permissions = asked_for
            .clone()
            .unwrap_or_else(|| json!({"contents": "write", "issues": "write"}));
        let secret = format!("ghs_{:04}_{}", inner.issued.len() + 1, "t".repeat(28));
        let full: Vec<String> = names.iter().map(|name| format!("{owner}/{name}")).collect();
        inner.issued.push(Issued {
            secret: secret.clone(),
            repositories: full.clone(),
            permissions: permissions.clone(),
        });
        let mut may = permissions;
        may["metadata"] = json!("read");
        let mut answer = json!({
            "token": secret,
            "expires_at": written(now + 3600),
            "permissions": may,
            "repository_selection": if selected { "selected" } else { "all" },
        });
        if selected {
            let listed = names.iter().zip(&full);
            let listed: Vec<Value> = listed
                .map(|(name, full)| json!({"name": name, "full_name": full}))
                .collect();
            answer["repositories"] = json!(listed);
        }
        Ok(reply(201, answer))
    }
}

pub fn project(text: &str) -> ProjectKey {
    text.parse().expect("a project key")
}

pub fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

/// The mint on a fake forge with two Apps, each installed on one owner,
/// and two Projects, each with one repository of an owner.
pub struct Bench {
    pub forge: FakeForge,
    pub tokens: GithubAppTokens<FakeForge>,
    pub keys: Scratch,
}

/// The Apps and installations of the bench.
pub const MAYKR: (u64, u64) = (1001, 111);
pub const ORRERY: (u64, u64) = (1002, 222);

impl Bench {
    pub fn new() -> Self {
        let keys = Scratch::new("keys");
        let [first, second] = pairs();
        let entries = [
            (
                "maykr",
                "github.com/slayer/maykr",
                MAYKR,
                keys.private_file("slayer.pem", &first.private),
            ),
            (
                "orrery",
                "github.com/guild/orrery",
                ORRERY,
                keys.private_file("guild.pem", &second.private),
            ),
        ];
        Self::with(keys, entries)
    }

    /// The same with these key files in place of the real ones.
    pub fn with_keys(keys: Scratch, maykr: PathBuf, orrery: PathBuf) -> Self {
        let entries = [
            ("maykr", "github.com/slayer/maykr", MAYKR, maykr),
            ("orrery", "github.com/guild/orrery", ORRERY, orrery),
        ];
        Self::with(keys, entries)
    }

    fn with(keys: Scratch, entries: [(&str, &str, (u64, u64), PathBuf); 2]) -> Self {
        let forge = FakeForge::new();
        let [first, second] = pairs();
        // The installation of an owner covers more than the one
        // repository of the Project.
        forge.install(
            MAYKR.1,
            MAYKR.0,
            &first.public,
            "slayer",
            &["maykr", "dotfiles"],
        );
        forge.install(
            ORRERY.1,
            ORRERY.0,
            &second.public,
            "guild",
            &["orrery", "maykr"],
        );
        let mut allow = Allowlist::new();
        for (name, repo, (app, installation), key) in entries {
            let entry = Entry {
                repository: repository(repo),
                app,
                installation,
                key,
            };
            allow.allow(&project(name), entry).expect("an entry");
        }
        let tokens = GithubAppTokens::new(allow, forge.clone());
        Self {
            forge,
            tokens,
            keys,
        }
    }
}

impl ForgeTokensBench for Bench {
    fn tokens(&mut self) -> &mut dyn ForgeTokens {
        &mut self.tokens
    }

    fn project(&self) -> (ProjectKey, Repository) {
        (project("maykr"), repository("github.com/slayer/maykr"))
    }

    fn other_project(&self) -> (ProjectKey, Repository) {
        (project("orrery"), repository("github.com/guild/orrery"))
    }

    fn stranger(&self) -> Repository {
        // The App's installation covers it, and no Project has it.
        repository("github.com/slayer/dotfiles")
    }

    fn scope(&self, secret: &str) -> Option<Repository> {
        let issued = self.forge.issued();
        let token = issued.iter().find(|token| token.secret == secret)?;
        // A token for more than one repository, or for more than writing
        // contents, is for no one repository.
        let [only] = token.repositories.as_slice() else {
            return None;
        };
        (token.permissions == json!({"contents": "write"}))
            .then(|| repository(&format!("github.com/{only}")))
    }

    fn minted(&self) -> usize {
        self.forge.issued().len()
    }

    fn cut_off(&mut self) {
        self.forge.cut_off();
    }
}
