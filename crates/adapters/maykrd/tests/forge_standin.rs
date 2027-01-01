//! The stand-in for the forge, on its own: the real mint and the real `git`
//! against it. What the dress rehearsal shows with sessions rests on this.
//! Nothing leaves the host (see `forge`). It runs with every check; on a
//! machine without `openssl` or git's server program it says so and is
//! left out.

mod forge;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use forge::{Forge, Issued, LANDING, READING, Update};
use maykr_core::{ForgeError, ForgeToken, ForgeTokens, Lander, MayLand, Put, Timestamp};
use maykr_forge_git::UserLander;
use maykr_forge_token_github::{Allowlist, GithubAppTokens, HttpsTransport};

fn git_program() -> PathBuf {
    std::env::var_os("MAYKR_TEST_GIT").map_or_else(|| "/usr/bin/git".into(), PathBuf::from)
}

/// The stand-in with two repositories, `widget` and `other`, and a clone
/// of the first with a commit that is not on its main line.
struct Bench {
    dir: PathBuf,
    forge: Forge,
}

impl Bench {
    fn new(private: bool) -> Option<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        if let Some(why) = forge::lacking(&git_program()) {
            maykr_testkit::not_run(&why);
            return None;
        }
        let name = format!(
            "v2-forge-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(dir.join("home")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let forge = Forge::start(&dir.join("forge"), &git_program(), private);
        let bench = Self { dir, forge };
        let work = bench.dir.join("work");
        fs::create_dir_all(&work).unwrap();
        bench.git(&work, &["init", "-q", "-b", "main"]);
        bench.git(&work, &["commit", "-q", "--allow-empty", "-m", "Begin"]);
        for name in ["widget", "other"] {
            let there = bench.forge.make(name).display().to_string();
            bench.git(&work, &["push", "-q", &there, "main"]);
        }
        bench.git(&work, &["commit", "-q", "--allow-empty", "-m", "Work"]);
        Some(bench)
    }

    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let mut git = Command::new(git_program());
        for word in self.forge.git_config() {
            git.args(["-c", &word]);
        }
        git.args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null());
        git
    }

    fn git(&self, dir: &Path, args: &[&str]) {
        let out = self.command(dir, args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?}: {said}");
    }

    /// A push of the work with this credential store and no other.
    fn push(&self, store: Option<&Path>, repository: &str, to: &str) -> (bool, String) {
        let mut args = vec!["-c".to_owned(), "credential.helper=".to_owned()];
        if let Some(store) = store {
            let helper = format!("credential.helper=store --file='{}'", store.display());
            args.extend(["-c".to_owned(), helper]);
        }
        let to = format!("HEAD:refs/heads/{to}");
        args.extend(["push".to_owned(), self.forge.address(repository), to]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out: Output = self
            .command(&self.dir.join("work"), &args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// A token of the real mint for the Project `widget`.
    fn mint(&self) -> ForgeToken {
        let text = format!(
            "api = \"{}\"\n{}",
            self.forge.api(),
            self.forge.mint_table("widget", "widget")
        );
        let allow = Allowlist::from_toml(&text).unwrap();
        let transport = HttpsTransport::to(allow.api().unwrap()).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let now = Timestamp::from_unix_millis(u64::try_from(now.as_millis()).unwrap());
        let own = self.forge.repository("widget").parse().unwrap();
        GithubAppTokens::new(allow, transport)
            .mint(&"widget".parse().unwrap(), &own, now)
            .expect("a token")
    }

    /// A credential store with a token. git takes a refused one out of it,
    /// so every push gets its own.
    fn store(&self, token: &ForgeToken) -> PathBuf {
        let file = self.dir.join("store");
        let line = format!("https://{}:{}@github.com\n", token.username, token.secret);
        fs::write(&file, line).unwrap();
        file
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.forge.stop();
        let gone = self.forge.is_gone();
        let _ = fs::remove_dir_all(&self.dir);
        assert!(gone || std::thread::panicking(), "the port is still taken");
    }
}

fn update(by: &str, repository: &str, branch: &str, taken: bool) -> Update {
    Update {
        by: by.to_owned(),
        repository: repository.to_owned(),
        branch: branch.to_owned(),
        taken,
    }
}

#[test]
#[ignore = "full check: needs the real git and openssl"]
fn a_push_needs_a_token_and_the_main_line_takes_the_landing_identity_alone() {
    let Some(bench) = Bench::new(true) else {
        return;
    };
    let (taken, said) = bench.push(None, "widget", "work");
    assert!(!taken, "{said}");
    assert_eq!(bench.forge.updates(), []);

    let token = bench.mint();
    let (taken, said) = bench.push(Some(&bench.store(&token)), "widget", "work");
    assert!(taken, "{said}");
    let (taken, said) = bench.push(Some(&bench.store(&token)), "widget", "main");
    assert!(!taken && said.contains("GH013"), "{said}");
    let landing = bench.forge.landing_file();
    let (taken, said) = bench.push(Some(&landing), "widget", "main");
    assert!(taken, "{said}");
    assert_eq!(
        bench.forge.updates(),
        [
            update("token-0", "widget", "work", true),
            update("token-0", "widget", "main", false),
            update(LANDING, "widget", "main", true),
        ]
    );
    assert_eq!(bench.forge.strays(), Vec::<String>::new());
}

#[test]
#[ignore = "full check: needs the real git and openssl"]
fn a_token_of_the_mint_works_on_its_one_repository_and_until_its_end() {
    for private in [true, false] {
        let Some(bench) = Bench::new(private) else {
            return;
        };
        let token = bench.mint();
        let [Issued { repositories, .. }] = &bench.forge.issued()[..] else {
            panic!("one token");
        };
        assert_eq!(*repositories, ["widget"]);
        // The App may write to the other repository too; the token may not.
        let (taken, said) = bench.push(Some(&bench.store(&token)), "other", "work");
        assert!(!taken, "{said}");
        let why = if private {
            "Repository not found"
        } else {
            "denied"
        };
        assert!(said.contains(why), "{said}");

        bench.forge.next_token_is_dead();
        let dead = bench.mint();
        let (taken, said) = bench.push(Some(&bench.store(&dead)), "widget", "work");
        assert!(!taken && said.contains("Authentication failed"), "{said}");
        assert_eq!(bench.forge.updates(), []);
        let (taken, said) = bench.push(Some(&bench.store(&bench.mint())), "widget", "work");
        assert!(taken, "{said}");
    }
}

/// What may land is put there with the login the git of the environment has:
/// with that of the Slayer it lands, with another the forge says no, and
/// with none git says so.
#[test]
#[ignore = "full check: needs the real git and openssl"]
fn a_landing_goes_with_the_login_of_its_environment() {
    let Some(bench) = Bench::new(true) else {
        return;
    };
    let (landing, reading) = (bench.forge.landing_file(), bench.forge.reading_file());
    let (taken, said) = bench.push(Some(&landing), "widget", "work");
    assert!(taken, "{said}");
    let read = |what: &str| {
        let mut ask = bench.command(&bench.dir.join("work"), &["rev-parse", what]);
        String::from_utf8_lossy(&ask.output().unwrap().stdout)
            .trim()
            .to_owned()
    };
    let may = MayLand {
        bead: "widget-1".parse().unwrap(),
        head: read("HEAD").parse().unwrap(),
        onto: read("HEAD~1").parse().unwrap(),
        tree: read("HEAD^{tree}"),
        remote: bench.forge.address("widget"),
        branch: "main".to_owned(),
    };
    let home = bench.dir.join("home");
    let land = |store: Option<&Path>| {
        let mut words = bench.forge.git_config().to_vec();
        words.extend(store.map(|at| format!("credential.helper=store --file='{}'", at.display())));
        let mut lander = UserLander::new(git_program(), &home)
            .env("HOME", &home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_COUNT", words.len().to_string());
        for (n, word) in words.iter().enumerate() {
            let (key, value) = word.split_once('=').unwrap();
            lander = lander
                .env(&format!("GIT_CONFIG_KEY_{n}"), key)
                .env(&format!("GIT_CONFIG_VALUE_{n}"), value);
        }
        lander.land(&may, &mut || true)
    };

    let none = land(None);
    assert!(
        matches!(&none, Err(ForgeError::Unavailable { reason }) if reason.contains("Username")),
        "{none:?}"
    );
    let another = land(Some(&reading));
    assert!(
        matches!(&another, Ok(Put::Refused { reason }) if reason.contains("GH013")),
        "{another:?}"
    );
    assert_eq!(land(Some(&landing)), Ok(Put::Done));
    // Run again it finds it there.
    assert_eq!(land(Some(&landing)), Ok(Put::Done));
    assert_eq!(
        bench.forge.updates(),
        [
            update(LANDING, "widget", "work", true),
            update(READING, "widget", "main", false),
            update(LANDING, "widget", "main", true),
        ]
    );
}
