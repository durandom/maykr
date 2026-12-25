//! The daemon as a job of its host: `maykrd --service` and `maykrd service`,
//! over throwaway homes.

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MAYKRD: &str = env!("CARGO_BIN_EXE_maykrd");

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A throwaway user: `u` is their home directory, `c` and `s` are the two
/// trees of the daemon's home. The names are short, since the path of a
/// socket may have about a hundred characters.
struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mkd-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("u")).unwrap();
        Self(dir)
    }

    /// The least configuration a daemon starts with.
    fn configured() -> Self {
        let place = Self::new();
        place.write("c/daemon.toml", "trust = \"none\"\n");
        place.write("c/arenas.toml", "");
        let names = ["store", "mux", "git", "maykr", "shim"];
        let programs: String = names
            .iter()
            .map(|name| format!("{name} = \"/usr/bin/false\"\n"))
            .collect();
        let harness = "path = []\n\n[harness]\nclaude = \"/usr/bin/false\"\n";
        place.write("c/tools.toml", &(programs + harness));
        place
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// The daemon's program, as this user runs it. Whoever runs the tests
    /// may be a session: that is not handed on.
    fn maykrd(&self, args: &[&str]) -> Command {
        let mut command = Command::new(MAYKRD);
        command
            .args(args)
            .env("HOME", self.path("u"))
            .env("MAYKR_CONFIG_DIR", self.path("c"))
            .env("MAYKR_STATE_DIR", self.path("s"))
            .env_remove("MAYKR_TOKEN")
            .env_remove("MAYKR_TOKEN_FILE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn ran(&self, args: &[&str]) -> Output {
        self.maykrd(args).output().unwrap()
    }

    /// The daemon as its service runs it, once it listens.
    fn service(&self) -> Running {
        let daemon = Running(self.maykrd(&["--service"]).spawn().unwrap());
        self.wait_for_the_daemon();
        daemon
    }

    fn listens(&self) -> bool {
        UnixStream::connect(self.path("s/maykrd.sock")).is_ok()
    }

    fn wait_for_the_daemon(&self) {
        until("a daemon listens", || self.listens());
    }

    /// The log of the service, line by line.
    fn log(&self) -> Vec<String> {
        let text = fs::read_to_string(self.path("s/maykrd.log")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A process of the test. It ends with the value at the latest.
struct Running(Child);

impl Running {
    /// Tells it to stop and gives its exit code, and what it said on its
    /// standard error.
    fn stopped(mut self) -> (Option<i32>, String) {
        signal(self.0.id(), "TERM");
        let code = self.0.wait().unwrap().code();
        let mut said = String::new();
        if let Some(mut stderr) = self.0.stderr.take() {
            stderr.read_to_string(&mut said).unwrap();
        }
        (code, said)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn signal(process: u32, signal: &str) {
    let mut kill = Command::new("/bin/kill");
    let sent = kill.arg(format!("-{signal}")).arg(process.to_string());
    assert!(sent.status().unwrap().success(), "no process {process}");
}

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !holds() {
        assert!(begun.elapsed() < Duration::from_secs(60), "never: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn mode(path: PathBuf) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

const TEN_MB: u64 = 10 * 1024 * 1024;

#[test]
fn the_service_logs_into_the_state_tree_for_its_owner_alone() {
    let place = Place::configured();
    // Somebody made the file before, for everybody to read.
    fs::set_permissions(
        place.write("s/maykrd.log", "1 before\n"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let daemon = place.service();
    assert_eq!(mode(place.path("s/maykrd.log")), 0o600);
    let (code, said) = daemon.stopped();
    assert_eq!(code, Some(0), "told to stop is no failure");
    assert_eq!(said, "", "nobody reads the terminal of a service");
    let log = place.log();
    assert_eq!(log[0], "1 before", "what was there stays");
    assert!(log.iter().any(|line| line.contains(" listens on ")));
    assert!(log.last().unwrap().ends_with(" maykrd stops"), "{log:?}");
}

#[test]
fn a_start_that_fails_says_why_in_the_log_and_ends_with_a_failure() {
    let place = Place::new();
    let ran = place.ran(&["--service"]);
    assert_eq!(ran.status.code(), Some(1));
    let log = place.log();
    assert_eq!(log.len(), 1, "{log:?}");
    let (at, line) = log[0].split_once(' ').unwrap();
    assert!(at.parse::<u64>().is_ok_and(|at| at > 0), "{log:?}");
    assert!(line.starts_with("maykrd: "), "{log:?}");
    assert!(line.contains("arenas.toml is not there"), "{log:?}");
}

#[test]
fn a_log_above_ten_megabytes_is_moved_aside_at_a_start() {
    let place = Place::new();
    let log = fs::File::create(place.write("s/maykrd.log", "")).unwrap();
    // Not above it: the log goes on.
    log.set_len(TEN_MB).unwrap();
    place.ran(&["--service"]);
    let size = |name: &str| fs::metadata(place.path(name)).map(|meta| meta.len()).ok();
    assert!(size("s/maykrd.log") > Some(TEN_MB));
    assert_eq!(size("s/maykrd.log.1"), None);
    // Now it is.
    let before = size("s/maykrd.log");
    place.ran(&["--service"]);
    assert_eq!(size("s/maykrd.log.1"), before);
    assert_eq!(place.log().len(), 1);
    assert_eq!(mode(place.path("s/maykrd.log")), 0o600);
}

#[test]
fn the_log_of_a_daemon_that_runs_is_not_moved_away_under_it() {
    let place = Place::configured();
    let daemon = place.service();
    let log = fs::OpenOptions::new()
        .write(true)
        .open(place.path("s/maykrd.log"))
        .unwrap();
    log.set_len(TEN_MB + 1).unwrap();
    let second = place.ran(&["--service"]);
    assert_eq!(second.status.code(), Some(1));
    assert!(!place.path("s/maykrd.log.1").exists());
    // The second one says why it is not there, and the first goes on.
    let told = format!("(process {})", daemon.0.id());
    assert!(place.log().last().unwrap().contains(&told));
    assert_eq!(daemon.stopped().0, Some(0));
    assert!(place.log().last().unwrap().ends_with(" maykrd stops"));
}

/// The words of a panic go to the standard error, which nobody reads.
#[test]
fn a_daemon_that_breaks_says_so_in_its_log() {
    let place = Place::new();
    let log = fs::File::create(place.write("s/maykrd.log", "")).unwrap();
    maykrd::service::log_panics(log);
    let broken = thread::spawn(|| panic!("out of the blue")).join();
    assert!(broken.is_err());
    let log = place.log();
    let said = log.iter().find(|line| line.contains("out of the blue"));
    let said = said.unwrap_or_else(|| panic!("{log:?}"));
    assert!(said.contains(" maykrd: panicked at "), "{said}");
}
