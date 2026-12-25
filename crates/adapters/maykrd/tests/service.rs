//! The daemon as a job of its host: `maykrd --service` and `maykrd service`,
//! over throwaway homes.
//!
//! launchd itself is never asked for anything: a script stands in for its
//! program. So these tests prove the text of the definition, which calls
//! are made and how the daemon ends, and not that launchd does as it is
//! told.

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_daemon::Home;
use maykrd::service::Service;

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

    fn program(&self, name: &str, text: &str) -> PathBuf {
        let path = self.write(name, text);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// The home of the daemon: the two trees of this place, or the ones a
    /// user has who moved neither.
    fn home(&self, moved: bool) -> Home {
        let var = |name: &str| match name {
            "HOME" => Some(self.path("u")),
            "MAYKR_CONFIG_DIR" if moved => Some(self.path("c")),
            "MAYKR_STATE_DIR" if moved => Some(self.path("s")),
            _ => None,
        };
        Home::from_env(|name| Some(var(name)?.display().to_string())).unwrap()
    }

    /// The service over a home, with a stand-in for the program of launchd
    /// that notes every call.
    fn managed(&self, home: Home) -> Service {
        let calls = self.path("calls").display().to_string();
        let text = format!("#!/bin/sh\necho \"$*\" >> '{calls}'\n");
        let manager = self.program("launchctl", &text);
        Service::new(home, &self.path("u")).with_manager(&manager)
    }

    /// The service over the daemon's home of this place.
    fn job(&self) -> Service {
        self.managed(self.home(true))
    }

    /// What launchd was asked, call by call.
    fn calls(&self) -> Vec<String> {
        let text = fs::read_to_string(self.path("calls")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// Where the definition belongs.
    fn definition(&self) -> PathBuf {
        self.path("u/Library/LaunchAgents/maykrd.plist")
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

/// A definition as the program of the host reads it, which knows nothing
/// of maykr; on a host that has none, nothing is said.
fn as_the_host_reads(definition: &Path, key: &str) -> Option<String> {
    let reader = Path::new("/usr/bin/plutil");
    if !reader.exists() {
        return None;
    }
    let mut read = Command::new(reader);
    read.args(["-extract", key, "raw", "-n"]).arg(definition);
    let read = read.output().unwrap();
    let text = String::from_utf8(read.stdout).unwrap();
    assert!(read.status.success(), "{key}: {text}");
    Some(text)
}

#[test]
fn an_install_puts_the_definition_there_and_starts_nothing() {
    let place = Place::configured();
    let said = place.job().install(Path::new(MAYKRD)).unwrap();
    let file = place.definition();
    assert!(said.contains(&file.display().to_string()), "{said}");
    assert!(said.contains(MAYKRD), "{said}");
    assert!(said.contains("next: maykrd check"), "{said}");
    assert!(file.is_file());
    // launchd takes no definition that others may write.
    assert_eq!(mode(file) & 0o022, 0);
    assert_eq!(place.calls(), Vec::<String>::new());
    assert!(!place.path("s").exists());
}

/// Every word of it, for a user who moved neither tree.
#[test]
fn the_definition_starts_the_daemon_at_login_and_again_after_a_failure_alone() {
    let place = Place::new();
    let job = place.managed(place.home(false));
    let program = place.program("maykrd", "");
    job.install(&program).unwrap();
    let wanted = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `maykrd service install`. `maykrd service remove` takes it away. -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>maykrd</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
    <string>--service</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>ExitTimeOut</key>
  <integer>60</integer>
</dict>
</plist>
"#,
        program.display()
    );
    let file = place.definition();
    assert_eq!(fs::read_to_string(&file).unwrap(), wanted);
    let read = |key: &str| as_the_host_reads(&file, key);
    for (key, value) in [
        ("Label", "maykrd"),
        ("ProgramArguments.1", "--service"),
        ("RunAtLoad", "true"),
        ("KeepAlive.SuccessfulExit", "false"),
        ("ProcessType", "Interactive"),
        ("ExitTimeOut", "60"),
    ] {
        assert!(read(key).is_none_or(|read| read == value), "{key}");
    }
}

#[test]
fn a_path_with_a_space_an_ampersand_and_a_quote_arrives_as_it_is() {
    let place = Place::new();
    let program = place.program("a b & \"c\" <d> 'e'/maykrd", "");
    let job = place.job();
    job.install(&program).unwrap();
    let file = place.definition();
    let read = as_the_host_reads(&file, "ProgramArguments.0");
    assert!(read.is_none_or(|read| Path::new(&read) == program));
    // It is known again: nothing changes, and it can be removed.
    let before = fs::read_to_string(&file).unwrap();
    job.install(&program).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    job.remove().unwrap();
    assert!(!file.exists());
}

#[test]
fn the_definition_holds_the_two_variables_of_a_moved_home_and_no_other() {
    let place = Place::new();
    let program = place.program("maykrd", "");
    let file = place.definition();
    let variables = |home: Home| {
        let job = place.managed(home);
        job.install(&program).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        // The host's own reader takes it.
        as_the_host_reads(&file, "Label");
        job.remove().unwrap();
        let table = text.split("<key>EnvironmentVariables</key>").nth(1);
        let table = table.map(|rest| rest.split("</dict>").next().unwrap());
        let lines = table.unwrap_or_default().lines().map(str::trim);
        lines.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(variables(place.home(false)), Vec::<String>::new());
    let config = format!("<string>{}</string>", place.path("c").display());
    let state = format!("<string>{}</string>", place.path("s").display());
    let moved = [
        "",
        "<dict>",
        "<key>MAYKR_CONFIG_DIR</key>",
        &config,
        "<key>MAYKR_STATE_DIR</key>",
        &state,
        "",
    ];
    assert_eq!(variables(place.home(true)), moved);
    // One of them alone.
    let half = Home::from_env(|name| match name {
        "HOME" => Some(place.path("u").display().to_string()),
        "MAYKR_STATE_DIR" => Some(place.path("s").display().to_string()),
        _ => None,
    });
    let moved = ["", "<dict>", "<key>MAYKR_STATE_DIR</key>", &state, ""];
    assert_eq!(variables(half.unwrap()), moved);
}

#[test]
fn the_same_install_again_changes_nothing() {
    let place = Place::new();
    let program = place.program("maykrd", "");
    place.job().install(&program).unwrap();
    let seen = || {
        let meta = fs::metadata(place.definition()).unwrap();
        (meta.modified().unwrap(), meta.permissions().mode())
    };
    let before = seen();
    let said = place.job().install(&program).unwrap();
    assert!(said.starts_with("kept "), "{said}");
    assert_eq!(seen(), before);
}

/// Whoever wrote it: somebody else, or maykr for another program or
/// another home.
#[test]
fn another_definition_is_never_written_over() {
    let place = Place::new();
    let (program, other) = (place.program("maykrd", ""), place.program("other", ""));
    let file = place.definition();
    let installed = |home: Home, program: &Path| {
        place.managed(home).install(program).unwrap();
        fs::read_to_string(&file).unwrap()
    };
    let mine = installed(place.home(true), &program);
    fs::remove_file(&file).unwrap();
    let of_another_home = installed(place.home(false), &program);
    fs::remove_file(&file).unwrap();
    let of_another_program = installed(place.home(true), &other);
    let by_hand = mine.replace("Interactive", "Background");
    for (text, way_out) in [
        (of_another_program, "maykrd service remove"),
        (of_another_home, "by hand"),
        (by_hand, "by hand"),
        ("<plist/>\n".to_owned(), "by hand"),
        (String::new(), "by hand"),
    ] {
        fs::write(&file, &text).unwrap();
        let refused = place.job().install(&program).unwrap_err();
        assert!(refused.contains(&file.display().to_string()), "{refused}");
        assert!(refused.contains(way_out), "{refused}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
}

#[test]
fn a_definition_names_a_program_that_is_there_by_an_absolute_path() {
    let place = Place::new();
    let no_program = place.write("text", "");
    for (program, why) in [
        (PathBuf::from("maykrd"), "not an absolute path"),
        (place.path("nowhere/maykrd"), "is not there"),
        (place.path("u"), "is no file"),
        (no_program, "is not a program"),
    ] {
        let refused = place.job().install(&program).unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert!(!place.definition().exists());
    }
}

#[test]
fn a_host_without_launchd_gets_no_definition() {
    let place = Place::new();
    let program = place.program("maykrd", "");
    let job = Service::new(place.home(true), &place.path("u"));
    let refused = job.with_manager(&place.path("nowhere")).install(&program);
    assert!(refused.unwrap_err().contains("has no launchd"));
    assert!(!place.path("u/Library").exists());
}

#[test]
fn a_removed_definition_leaves_what_runs_alone() {
    let place = Place::configured();
    place.job().install(Path::new(MAYKRD)).unwrap();
    let daemon = place.service();
    let said = place.job().remove().unwrap();
    assert!(!place.definition().exists());
    assert_eq!(place.calls(), Vec::<String>::new());
    assert!(place.listens());
    // What that means for a job launchd has loaded.
    assert!(said.contains("until the next logout"), "{said}");
    assert!(said.contains("again after a failure"), "{said}");
    assert!(said.contains("maykrd service stop"), "{said}");
    drop(daemon);
    // Nothing there is nothing to do.
    let again = place.job().remove().unwrap();
    assert!(again.contains("no definition"), "{again}");
}

#[test]
fn a_definition_somebody_else_wrote_is_not_removed() {
    let place = Place::new();
    let file = place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    let refused = place.job().remove().unwrap_err();
    assert!(refused.contains(&file.display().to_string()), "{refused}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "<plist/>\n");
}

fn said(output: &Output) -> (Option<i32>, String) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    (output.status.code(), format!("{stdout}{stderr}"))
}

/// The program itself writes the definition, for a user whose files are
/// open to everybody. An install asks launchd nothing, so this is safe on
/// a host that has one; on every other host it is refused.
#[test]
fn an_install_names_the_program_by_the_path_it_was_started_by() {
    let place = Place::new();
    let link = place.path("u/bin/maykrd");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(MAYKRD, &link).unwrap();
    let install = |more: &[&str]| {
        let mut shell = place.maykrd(&[]);
        let environment: Vec<_> = shell
            .get_envs()
            .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
            .collect();
        shell = Command::new("/bin/sh");
        shell
            .args(["-c", "umask 0; exec \"$0\" service install \"$@\""])
            .arg(&link)
            .args(more)
            .envs(environment)
            .env_remove("MAYKR_TOKEN")
            .env_remove("MAYKR_TOKEN_FILE");
        said(&shell.output().unwrap())
    };
    let file = place.definition();
    if !Path::new("/bin/launchctl").exists() {
        let (code, said) = install(&[]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains("has no launchd"), "{said}");
        assert!(!file.exists());
        return;
    }
    let (code, said) = install(&[]);
    assert_eq!(code, Some(0), "{said}");
    let named = |program: &Path| {
        let text = fs::read_to_string(&file).unwrap();
        text.contains(&format!("<string>{}</string>", program.display()))
    };
    assert!(named(&link), "{said}");
    assert_eq!(mode(file.clone()) & 0o022, 0);
    // Or by the one the Slayer names.
    let ran = place.ran(&["service", "remove"]);
    assert!(ran.status.success(), "{ran:?}");
    let (code, said) = install(&["--program", MAYKRD]);
    assert_eq!(code, Some(0), "{said}");
    assert!(named(Path::new(MAYKRD)), "{said}");
}

/// With a definition that is not maykr's: without the refusal every
/// command would end there, before it asks the launchd of whoever runs the
/// tests for a change.
#[test]
fn a_session_may_not_touch_the_service() {
    let place = Place::new();
    place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    for variable in ["MAYKR_TOKEN", "MAYKR_TOKEN_FILE"] {
        for command in ["install", "remove"] {
            let mut session = place.maykrd(&["service", command]);
            let (code, said) = said(&session.env(variable, "/x").output().unwrap());
            assert_eq!(code, Some(1), "{command}: {said}");
            assert!(said.contains("this is a session"), "{command}: {said}");
        }
    }
}

#[test]
fn a_command_of_the_service_nobody_has_does_nothing() {
    let place = Place::new();
    for args in [
        &["service"] as &[&str],
        &["service", "restart"],
        &["service", "remove", "--program", "/x"],
        &["service", "install", "--program"],
    ] {
        let (code, said) = said(&place.ran(args));
        assert_eq!(code, Some(2), "{args:?}: {said}");
        assert!(said.contains("maykrd service install"), "{said}");
    }
}
