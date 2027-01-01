//! The daemon as a job of its host: `maykrd --service` and `maykrd service`,
//! over throwaway homes.
//!
//! launchd itself is never asked for anything: a script stands in for its
//! program, and a loop of the shell for what it does when the daemon ends.
//! So these tests prove the text of the definition, which calls are made
//! and how the daemon ends, and not that launchd does as it is told.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::{Declaration, Envelope, Reply, Request, Response, Verb};
use maykr_client::{Env, connect};
use maykr_core::{BeadKind, ProjectKey};
use maykr_daemon::Home;
use maykr_git_lab::Lab;
use maykrd::check::Status;
use maykrd::service::Service;

const MAYKRD: &str = env!("CARGO_BIN_EXE_maykrd");

static NEXT: AtomicU32 = AtomicU32::new(0);

/// In the place of launchd's program. It notes every call. `loaded` is there
/// while the job is; `code`, when it is there, is the answer to everything,
/// `refuses` holds the words with which no job is taken, and `keeps` the
/// seconds until a job that is to go is gone. With `leaves` the user logs
/// out as the job is to go: every answer after that is 112.
///
/// Like launchd it reads the definition it is given, and starts the program
/// that is named there from the root directory, with the variables that
/// stand there and next to no others. It does so once: it is no launchd.
/// What it started ends when the directory of the test goes, whatever became
/// of the test and wherever that daemon has its home.
const STAND_IN: &str = r#"#!/bin/sh
echo "$*" >> "HERE/calls"
[ -e "HERE/code" ] && exit "$(cat "HERE/code")"
after() { sed -n "/$1/{n;s|.*<string>\(.*\)</string>|\1|p;}" "$2"; }
case "$1" in
print) [ -e "HERE/loaded" ] || exit 113 ;;
bootout)
    [ -e "HERE/leaves" ] && echo 112 > "HERE/code"
    [ -e "HERE/keeps" ] || { rm "HERE/loaded"; exit; }
    { sleep "$(cat "HERE/keeps")"; rm -f "HERE/loaded"; } > /dev/null 2>&1 &
    exit 36
    ;;
bootstrap)
    [ -e "HERE/refuses" ] && { cat "HERE/refuses" >&2; exit 5; }
    : > "HERE/loaded"
    cd /
    {
        env -i HOME="HERE/u" \
            MAYKR_CONFIG_DIR="$(after '<key>MAYKR_CONFIG_DIR' "$3")" \
            MAYKR_STATE_DIR="$(after '<key>MAYKR_STATE_DIR' "$3")" \
            "$(after '<array>' "$3")" --service &
        while [ -e "$0" ]; do sleep 0.2; done
        kill -KILL $!
    } < /dev/null > /dev/null 2>&1 &
    ;;
esac
"#;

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
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        maykr_testkit::put_program(&path, text);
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

    /// The service over a home, with a stand-in for the program of launchd.
    fn managed(&self, home: Home) -> Service {
        let text = STAND_IN.replace("HERE", &self.0.display().to_string());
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

    /// What it was asked to change.
    fn changes(&self) -> Vec<String> {
        let mut calls = self.calls();
        calls.retain(|call| !call.starts_with("print "));
        calls
    }

    /// The process that holds the lock over the home, as it wrote it down.
    /// A lock that is held and names nobody has no holder to tell: this is
    /// asked when the place goes, where a failure would hide the test's own.
    fn holder(&self) -> Option<u32> {
        let path = self.path("s/maykrd.lock");
        let free = fs::File::open(&path).ok()?.try_lock_shared().is_ok();
        let text = fs::read_to_string(&path).ok()?;
        if free { None } else { text.trim().parse().ok() }
    }

    /// Where the definition belongs.
    fn definition(&self) -> PathBuf {
        self.path("u/Library/LaunchAgents/maykrd.plist")
    }

    /// The daemon's program, as this user runs it.
    fn maykrd(&self, args: &[&str]) -> Command {
        self.command(MAYKRD, args)
    }

    /// What this user runs. Whoever runs the tests may be a session: that
    /// is not handed on.
    fn command(&self, program: &str, args: &[&str]) -> Command {
        let mut command = Command::new(program);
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
        output(self.maykrd(args))
    }

    /// The daemon as its service runs it, once it has said that it listens.
    fn service(&self) -> Running {
        let daemon = Running(self.maykrd(&["--service"]).spawn().unwrap());
        let itself = format!("(process {})", daemon.0.id());
        until("the daemon says that it listens", || {
            self.log().iter().any(|line| line.ends_with(&itself))
        });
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
        // It would write on into the directory that is to go.
        if let Some(process) = self.holder() {
            let mut kill = Command::new("/bin/kill");
            let _ = kill.args(["-KILL", &process.to_string()]).status();
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The user who runs the tests, as launchd names them.
fn domain() -> String {
    let id = Command::new("/usr/bin/id").arg("-u").output().unwrap();
    format!("gui/{}", String::from_utf8(id.stdout).unwrap().trim())
}

/// A process of the test. It ends with the value at the latest.
struct Running(Child);

impl Running {
    /// Its exit code, once it has ended.
    fn ended(&mut self) -> Option<i32> {
        until("the process ends", || self.0.try_wait().unwrap().is_some());
        self.0.wait().unwrap().code()
    }

    /// Tells it to stop and gives its exit code, and what it said on its
    /// standard error.
    fn stopped(mut self) -> (Option<i32>, String) {
        signal(self.0.id(), "TERM");
        let code = self.ended();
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

/// What a program that is to end by itself says.
fn output(mut command: Command) -> Output {
    let mut child = command.spawn().unwrap();
    until("the program ends", || child.try_wait().unwrap().is_some());
    child.wait_with_output().unwrap()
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

/// A patience that ends within a test, and is long enough for a program
/// that answers on a machine that is busy.
const SHORT: Duration = Duration::from_secs(3);

/// The version of this build, told apart from the code that is tested: what
/// the build was given, or that of the workspace.
const BUILT_AS: &str = match option_env!("MAYKR_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// `scripts/version.test.sh` runs this for a build that was given a version.
#[test]
fn the_daemon_its_health_and_its_log_name_the_version_of_the_build() {
    let place = Place::configured();
    let said = place.ran(&["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&said.stdout),
        format!("maykrd {BUILT_AS}\n")
    );

    let _daemon = place.service();
    let log = place.log();
    let start = format!(" maykrd {BUILT_AS} listens on ");
    assert!(log.iter().any(|line| line.contains(&start)), "{log:?}");

    // The CLI as a library: its binary prints what this says.
    let env = Env::new("maykr")
        .with("MAYKR_CONFIG_DIR", place.path("c").display().to_string())
        .with("MAYKR_STATE_DIR", place.path("s").display().to_string());
    let maykr = |word: &str| maykr_cli::run(&[word.to_owned()], &env, &mut connect(&env)).stdout;
    assert_eq!(maykr("--version"), format!("{BUILT_AS}\n"));
    let health = maykr("health");
    let version = health
        .lines()
        .find_map(|line| line.trim().strip_prefix("version: "));
    assert_eq!(
        version.map(|text| text.trim_matches('"')),
        Some(BUILT_AS),
        "{health}"
    );
}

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

/// Whoever starts it may make every file for everybody to read and write.
#[test]
fn the_service_makes_a_state_tree_for_its_owner_alone() {
    let place = Place::new();
    let script = "umask 0; exec \"$0\" --service";
    let ran = output(place.command("/bin/sh", &["-c", script, MAYKRD]));
    assert_eq!(ran.status.code(), Some(1), "nothing is configured");
    assert_eq!(mode(place.path("s")), 0o700);
    assert_eq!(mode(place.path("s/maykrd.log")), 0o600);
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
/// This is the hook alone: no test makes the daemon itself break.
#[test]
fn a_panic_of_the_process_becomes_a_line_of_the_log() {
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
fn the_definition_asks_for_a_start_at_login_and_again_after_a_failed_end_alone() {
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
    // The last word looks like an escape of the definition, and is none.
    let program = place.program("a b & \"c\" <d> 'e' &lt;/maykrd", "");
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
fn a_moved_home_with_an_ampersand_and_a_bracket_in_its_path_arrives_as_it_is() {
    let place = Place::new();
    let program = place.program("maykrd", "");
    let (config, state) = (place.path("c & <d>"), place.path("s &gt; d"));
    let home = Home::from_env(|name| {
        let tree = match name {
            "HOME" => place.path("u"),
            "MAYKR_CONFIG_DIR" => config.clone(),
            "MAYKR_STATE_DIR" => state.clone(),
            _ => return None,
        };
        Some(tree.display().to_string())
    });
    let job = place.managed(home.unwrap());
    job.install(&program).unwrap();
    let file = place.definition();
    // As the definition holds them: not every host has a reader of its own.
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("/c &amp; &lt;d&gt;</string>"), "{text}");
    assert!(text.contains("/s &amp;gt; d</string>"), "{text}");
    for (name, tree) in [("MAYKR_CONFIG_DIR", &config), ("MAYKR_STATE_DIR", &state)] {
        let read = as_the_host_reads(&file, &format!("EnvironmentVariables.{name}"));
        assert!(read.is_none_or(|read| Path::new(&read) == *tree), "{name}");
    }
    // It is known again.
    let said = job.install(&program).unwrap();
    assert!(said.starts_with("kept "), "{said}");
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
    // A link to nothing: there is nothing to read, and still it is there.
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(place.path("nowhere"), &file).unwrap();
    let refused = place.job().install(&program).unwrap_err();
    assert!(refused.contains("by hand"), "{refused}");
    assert!(!place.path("nowhere").exists());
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
    assert!(again.starts_with("nothing is at "), "{again}");
}

#[test]
fn a_definition_somebody_else_wrote_is_not_removed() {
    let place = Place::new();
    let file = place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    let refused = place.job().remove().unwrap_err();
    assert!(refused.contains(&file.display().to_string()), "{refused}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "<plist/>\n");
}

/// A directory lies where the definition belongs. What a definition says
/// is not known then, and that is not the same as none.
#[test]
fn a_definition_that_cannot_be_read_is_not_taken_for_none() {
    let place = Place::configured();
    let job = place.job();
    let file = place.definition();
    fs::create_dir_all(&file).unwrap();
    let at = file.display().to_string();
    let asked = [
        job.status(),
        job.install(Path::new(MAYKRD)),
        job.start(),
        job.remove(),
    ];
    for refused in asked {
        let refused = refused.unwrap_err();
        assert!(refused.contains(&at), "{refused}");
        assert!(refused.contains("cannot be read"), "{refused}");
    }
    assert!(file.is_dir());
    let found = job.finding();
    assert_eq!(found.status, Status::Wrong, "{found:?}");
    assert!(found.message.contains("cannot be read"), "{found:?}");
    assert_eq!(place.changes(), Vec::<String>::new());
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
        let script = "umask 0; exec \"$0\" service install \"$@\"";
        let mut shell = place.command("/bin/sh", &["-c", script]);
        shell.arg(&link).args(more);
        said(&output(shell))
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

/// launchd reads the definitions of a user below their home directory. One
/// that lies where the command was run starts nothing at any login.
#[test]
fn a_user_whose_home_directory_is_no_absolute_path_gets_no_definition() {
    let place = Place::new();
    for home in ["", "."] {
        let mut install = place.maykrd(&["service", "install", "--program", MAYKRD]);
        install.env("HOME", home).current_dir(&place.0);
        let (code, said) = said(&output(install));
        assert_eq!(code, Some(1), "HOME={home:?}: {said}");
        assert!(said.contains("HOME is"), "HOME={home:?}: {said}");
        assert!(said.contains("not an absolute path"), "{said}");
        assert!(!place.path("Library").exists(), "HOME={home:?}");
    }
}

/// With a definition that is not maykr's: without the refusal every
/// command would end there, before it asks the launchd of whoever runs the
/// tests for a change.
#[test]
fn a_session_may_not_touch_the_service() {
    let place = Place::new();
    place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    for variable in ["MAYKR_TOKEN", "MAYKR_TOKEN_FILE"] {
        for command in ["install", "start", "stop", "status", "remove"] {
            let mut session = place.maykrd(&["service", command]);
            session.env(variable, "/x");
            let (code, said) = said(&output(session));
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

/// One line of a status, by its name.
fn told(status: &str, name: &str) -> Option<String> {
    let mut lines = status.lines();
    lines.find_map(|line| Some(line.strip_prefix(name)?.strip_prefix(": ")?.to_owned()))
}

#[test]
fn the_status_says_what_is_there_who_runs_and_what_to_do_next() {
    let place = Place::configured();
    let job = place.job();
    let file = place.definition().display().to_string();
    // Nothing yet.
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    assert_eq!(line("definition"), format!("nothing is at {file}"));
    assert_eq!(line("loaded"), "no");
    assert_eq!(line("daemon"), "none");
    let log = place.path("s/maykrd.log").display().to_string();
    assert_eq!(line("log"), log);
    assert_eq!(told(&status, "last line"), None);
    assert!(line("next").starts_with("maykrd service install"));
    let ask = format!("print {}/maykrd", domain());
    assert_eq!(place.calls(), [ask.as_str()]);
    // A definition, and nothing loaded.
    job.install(Path::new(MAYKRD)).unwrap();
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    assert_eq!(line("definition"), format!("{file} starts {MAYKRD}"));
    assert!(line("next").starts_with("maykrd service start"));
    // A daemon somebody started by hand.
    let by_hand = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    let process = by_hand.0.id();
    assert_eq!(
        line("daemon"),
        format!("process {process}, started by hand")
    );
    assert!(line("next").starts_with("maykrd service stop"));
    drop(by_hand);
    // One started as the job starts it, while launchd holds no job.
    let daemon = place.service();
    let status = job.status().unwrap();
    let next = told(&status, "next").unwrap();
    assert!(next.starts_with("maykrd service stop"), "{status}");
    drop(daemon);
    // The daemon of the job: nothing is left to do.
    place.write("loaded", "");
    let daemon = place.service();
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    let process = daemon.0.id();
    assert_eq!(line("loaded"), "yes");
    assert_eq!(
        line("daemon"),
        format!("process {process}, started as the service")
    );
    assert!(line("last line").contains(" listens on "), "{status}");
    assert_eq!(told(&status, "next"), None, "{status}");
}

#[test]
fn a_look_at_the_service_changes_nothing_and_is_in_nobodys_way() {
    let place = Place::new();
    place.write("s/other", "");
    place.job().status().unwrap();
    let there = |name: &str| place.path(name).exists();
    assert!(!there("s/maykrd.lock") && !there("s/maykrd.log") && !there("u/Library"));
    // The lock of a daemon that was killed, and another look at it.
    let path = place.write("s/maykrd.lock", "12\n");
    let look = fs::File::open(&path).unwrap();
    look.lock_shared().unwrap();
    let status = place.job().status().unwrap();
    assert_eq!(told(&status, "daemon").unwrap(), "none");
    assert_eq!(fs::read_to_string(path).unwrap(), "12\n");
}

/// A daemon holds the lock for a moment before it writes its number down.
/// Nothing is started beside it, and nobody is told that none runs.
#[test]
fn a_lock_that_is_held_and_names_nobody_is_not_taken_for_free() {
    let place = Place::new();
    let job = place.job();
    job.install(&place.program("maykrd", "")).unwrap();
    let path = place.write("s/maykrd.lock", "");
    let lock = fs::File::open(path).unwrap();
    lock.lock().unwrap();
    for unsure in [job.status(), job.start(), job.stop()] {
        let unsure = unsure.unwrap_err();
        assert!(unsure.contains("does not say by which process"), "{unsure}");
    }
    assert_eq!(place.changes(), Vec::<String>::new());
}

#[test]
fn the_status_shows_that_launchd_starts_it_again_and_again() {
    let place = Place::new();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    // It failed, and will again.
    place.ran(&["--service"]);
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    assert!(line("daemon").starts_with("none"), "{status}");
    assert!(
        line("daemon").contains("about every ten seconds"),
        "{status}"
    );
    assert!(line("last line").contains("arenas.toml is not there"));
    assert!(line("next").contains("maykrd service stop"), "{status}");
    // Behind a daemon started by hand, too.
    drop(place);
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    let by_hand = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    place.ran(&["--service"]);
    let status = job.status().unwrap();
    let line = |name: &str| told(&status, name).unwrap();
    assert!(line("daemon").contains("started by hand"), "{status}");
    assert!(
        line("daemon").contains("about every ten seconds"),
        "{status}"
    );
    drop(by_hand);
    // One that was told to stop is not started again.
    assert_eq!(place.service().stopped().0, Some(0));
    let status = job.status().unwrap();
    assert_eq!(told(&status, "loaded").unwrap(), "yes");
    assert_eq!(told(&status, "daemon").unwrap(), "none");
    let next = told(&status, "next").unwrap();
    assert!(next.starts_with("maykrd service start"), "{status}");
}

#[test]
fn a_manager_that_does_not_answer_is_unknown_and_not_stopped() {
    let place = Place::new();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    // An answer nobody knows, and none at all.
    place.write("code", "5");
    let status = job.status().unwrap();
    let loaded = told(&status, "loaded").unwrap();
    assert!(loaded.starts_with("unknown: "), "{status}");
    assert!(loaded.contains("exit code 5"), "{status}");
    // Whether it tries to start a daemon is not known either.
    assert_eq!(told(&status, "daemon").unwrap(), "none", "{status}");
    let hangs = place.program("hangs", "#!/bin/sh\nsleep 600\n");
    let job = Service::new(place.home(true), &place.path("u"))
        .with_manager(&hangs)
        .with_patience(Duration::from_millis(300));
    let begun = Instant::now();
    let status = job.status().unwrap();
    assert!(begun.elapsed() < Duration::from_secs(30));
    let loaded = told(&status, "loaded").unwrap();
    assert!(loaded.starts_with("unknown: "), "{status}");
    // What to do is not to start another one.
    let next = told(&status, "next").unwrap();
    assert!(!next.contains("start"), "{status}");
}

#[test]
fn the_status_names_a_definition_that_starts_nothing_of_ours() {
    let place = Place::new();
    let job = place.job();
    let program = place.program("maykrd", "");
    job.install(&program).unwrap();
    // The program went away.
    fs::remove_file(&program).unwrap();
    let status = job.status().unwrap();
    let definition = told(&status, "definition").unwrap();
    assert!(definition.contains("which is not there"), "{status}");
    assert!(told(&status, "next").unwrap().contains("install"));
    // Somebody else's.
    place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    let status = job.status().unwrap();
    let definition = told(&status, "definition").unwrap();
    assert!(definition.contains("is not what"), "{status}");
    assert!(told(&status, "next").unwrap().contains("by hand"));
}

fn bootstrap(place: &Place) -> String {
    format!("bootstrap {} {}", domain(), place.definition().display())
}

fn bootout() -> String {
    format!("bootout {}/maykrd", domain())
}

#[test]
fn a_start_hands_the_definition_to_launchd_and_waits_for_the_daemon() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    let said = job.start().unwrap();
    assert!(place.listens());
    let process = place.holder().unwrap();
    assert!(said.contains(&format!("(process {process})")), "{said}");
    assert_eq!(place.changes(), [bootstrap(&place)]);
    let status = job.status().unwrap();
    let daemon = told(&status, "daemon").unwrap();
    assert_eq!(daemon, format!("process {process}, started as the service"));
    // Once more is nothing to do.
    let said = job.start().unwrap();
    assert!(said.contains("runs already"), "{said}");
    assert!(said.contains(&format!("(process {process})")), "{said}");
    assert_eq!(place.changes(), [bootstrap(&place)]);
    assert_eq!(place.holder(), Some(process));
}

#[test]
fn a_start_without_a_definition_of_this_home_is_refused() {
    let place = Place::configured();
    let job = place.job();
    let refused = |why: &str| {
        let refused = job.start().unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert_eq!(place.changes(), Vec::<String>::new());
    };
    refused("maykrd service install");
    place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    refused("by hand");
    fs::remove_file(place.definition()).unwrap();
    // One that names a program that went away.
    let program = place.program("maykrd", "");
    job.install(&program).unwrap();
    fs::remove_file(program).unwrap();
    refused("is not there");
}

/// launchd would try in vain for good: one daemon runs over one home.
#[test]
fn a_start_is_refused_while_a_daemon_runs_that_launchd_did_not_start() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    for args in [&[] as &[&str], &["--service"]] {
        let daemon = Running(place.maykrd(args).spawn().unwrap());
        place.wait_for_the_daemon();
        let refused = job.start().unwrap_err();
        let process = format!("(process {})", daemon.0.id());
        assert!(refused.contains(&process), "{refused}");
        assert!(refused.contains("maykrd service stop"), "{refused}");
        assert_eq!(place.changes(), Vec::<String>::new());
        assert_eq!(daemon.stopped().0, Some(0));
    }
}

/// launchd keeps the definition it was given, whatever the file says now.
#[test]
fn a_start_replaces_the_job_launchd_holds() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    job.start().unwrap();
    assert_eq!(place.changes(), [bootout(), bootstrap(&place)]);
}

#[test]
fn a_start_that_fails_says_why_and_that_launchd_tries_again() {
    let place = Place::new();
    let job = place.job();
    // Of an earlier start, and not the reason of this one.
    place.write("s/maykrd.log", "1 maykrd: long ago\n");
    job.install(Path::new(MAYKRD)).unwrap();
    let begun = Instant::now();
    let failed = job.start().unwrap_err();
    assert!(failed.contains("arenas.toml is not there"), "{failed}");
    assert!(!failed.contains("long ago"), "{failed}");
    assert!(failed.contains("about every ten seconds"), "{failed}");
    assert!(failed.contains("maykrd service stop"), "{failed}");
    // It says so when it is so, and not when its patience ends.
    assert!(begun.elapsed() < Duration::from_secs(60));
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_start_that_leads_to_nothing_ends_too() {
    let place = Place::new();
    let program = place.program("maykrd", "#!/bin/sh\nexit 1\n");
    let job = place.job().with_patience(SHORT);
    job.install(&program).unwrap();
    let failed = job.start().unwrap_err();
    assert!(failed.contains("does not listen"), "{failed}");
    assert!(failed.contains("maykrd service status"), "{failed}");
}

#[test]
fn a_job_launchd_does_not_take_is_said_in_its_words() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("refuses", "Bootstrap failed: 5: Input/output error\n");
    let refused = job.start().unwrap_err();
    assert!(refused.contains("Bootstrap failed: 5"), "{refused}");
    assert_eq!(place.holder(), None);
}

#[test]
fn a_host_nobody_is_logged_in_at_says_what_a_person_does() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("code", "112");
    let status = job.status().unwrap();
    let loaded = told(&status, "loaded").unwrap();
    assert!(loaded.starts_with("no, nobody is logged in"), "{status}");
    let next = told(&status, "next").unwrap();
    assert!(next.starts_with("log in at the screen"), "{status}");
    let refused = job.start().unwrap_err();
    assert!(refused.contains("log in at the screen"), "{refused}");
    // Until then the daemon runs as it did before there was a service.
    assert!(refused.contains("run maykrd"), "{refused}");
    assert_eq!(place.changes(), Vec::<String>::new());
}

#[test]
fn a_launchd_that_does_not_answer_is_not_asked_for_a_start() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("code", "5");
    let refused = job.start().unwrap_err();
    assert!(refused.contains("does not say"), "{refused}");
    assert!(refused.contains("exit code 5"), "{refused}");
    assert_eq!(place.changes(), Vec::<String>::new());
}

#[test]
fn a_stop_ends_the_daemon_whoever_started_it_and_comes_back_when_it_is_gone() {
    let place = Place::configured();
    let job = place.job();
    // Without a definition, on any host.
    let mut by_hand = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    let said = job.stop().unwrap();
    assert_eq!(place.holder(), None);
    assert!(said.contains(&format!("(process {})", by_hand.0.id())));
    // No definition, so no login brings one back.
    assert!(!said.contains("next login"), "{said}");
    assert_eq!(by_hand.ended(), Some(0));
    let said = job.stop().unwrap();
    assert!(said.contains("no daemon runs"), "{said}");
    assert_eq!(place.changes(), Vec::<String>::new());
    // The one launchd started. The definition stays for the next login.
    job.install(Path::new(MAYKRD)).unwrap();
    job.start().unwrap();
    let said = job.stop().unwrap();
    assert_eq!(place.holder(), None);
    assert!(said.contains("next login"), "{said}");
    assert!(place.definition().exists());
    assert_eq!(place.changes(), [bootstrap(&place), bootout()]);
}

/// A job whose starts fail brings a daemon back as soon as one succeeds.
#[test]
fn a_stop_asks_launchd_to_let_go_of_a_job_whose_starts_fail() {
    let place = Place::new();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    job.start().unwrap_err();
    assert!(place.path("loaded").exists());
    job.stop().unwrap();
    assert!(!place.path("loaded").exists());
    assert_eq!(place.changes(), [bootstrap(&place), bootout()]);
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_stop_waits_until_launchd_has_let_go_of_the_job() {
    let place = Place::new();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    place.write("keeps", "0.5");
    job.stop().unwrap();
    assert!(!place.path("loaded").exists());
    // For as long as its patience lasts.
    place.write("loaded", "");
    place.write("keeps", "15");
    let job = job.with_patience(SHORT);
    let late = job.stop().unwrap_err();
    assert!(late.contains("still holds the job"), "{late}");
    assert!(late.contains("exit code 36"), "{late}");
}

/// Whoever logs out takes their jobs along.
#[test]
fn a_stop_takes_the_job_for_gone_when_nobody_is_logged_in_any_more() {
    let place = Place::new();
    let job = place.job().with_patience(SHORT);
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    place.write("leaves", "");
    let said = job.stop().unwrap();
    assert!(said.contains("next login"), "{said}");
    assert_eq!(place.changes(), [bootout()]);
}

/// A user has one job, and may have daemons over other homes: a
/// developer's throwaway one must not take the real one down.
#[test]
fn a_stop_leaves_a_job_alone_that_no_definition_names_for_this_home() {
    let place = Place::configured();
    let theirs = place.managed(place.home(false));
    theirs.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    let mut daemon = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    let said = place.job().stop().unwrap();
    assert_eq!(daemon.ended(), Some(0));
    assert!(said.contains("has ended"), "{said}");
    assert!(said.contains("left alone"), "{said}");
    // Nor does it know whose job it is when the definition was removed. If
    // that one fails again and again, somebody wants to be rid of it.
    theirs.remove().unwrap();
    let said = place.job().stop().unwrap();
    assert!(said.contains("no daemon runs"), "{said}");
    assert!(said.contains("left alone"), "{said}");
    assert!(said.contains("maykrd service install"), "{said}");
    assert_eq!(place.changes(), Vec::<String>::new());
    fs::remove_file(place.path("loaded")).unwrap();
    let said = place.job().stop().unwrap();
    assert!(!said.contains("left alone"), "{said}");
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_daemon_that_takes_too_long_to_end_is_told_and_not_killed() {
    let place = Place::configured();
    let mut daemon = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    // It does nothing at all until it may go on.
    let process = daemon.0.id();
    signal(process, "STOP");
    let job = place.job().with_patience(SHORT);
    let late = job.stop().unwrap_err();
    assert!(late.contains(&format!("(process {process})")), "{late}");
    assert!(late.contains("was told to stop"), "{late}");
    assert_eq!(place.holder(), Some(process));
    signal(process, "CONT");
    assert_eq!(daemon.ended(), Some(0));
}

#[test]
fn a_stop_says_when_the_process_cannot_be_told() {
    let place = Place::new();
    // Held by this test, in the name of a process no system has.
    let path = place.write("s/maykrd.lock", "99999999\n");
    let lock = fs::File::open(path).unwrap();
    lock.lock().unwrap();
    let begun = Instant::now();
    let failed = place.job().stop().unwrap_err();
    assert!(failed.contains("process 99999999"), "{failed}");
    assert!(failed.contains("cannot be told"), "{failed}");
    assert!(begun.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_stop_says_when_launchd_may_still_hold_the_job() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    let mut daemon = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    place.write("code", "5");
    let unsure = job.stop().unwrap_err();
    assert!(unsure.contains("does not say"), "{unsure}");
    // The daemon has ended all the same.
    assert!(unsure.contains("has ended"), "{unsure}");
    assert_eq!(daemon.ended(), Some(0));
}

/// Whose job launchd holds is not known then. That the daemon has ended is.
#[test]
fn a_stop_says_that_the_daemon_has_ended_when_the_definition_cannot_be_read() {
    let place = Place::configured();
    fs::create_dir_all(place.definition()).unwrap();
    let mut daemon = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    let unsure = place.job().stop().unwrap_err();
    assert!(unsure.contains("cannot be read"), "{unsure}");
    assert!(unsure.contains("has ended"), "{unsure}");
    assert_eq!(daemon.ended(), Some(0));
    assert_eq!(place.changes(), Vec::<String>::new());
}

/// launchd tries a job whose starts fail again and again, also while a
/// daemon runs that somebody started by hand. Its next try can take the lock
/// in the moment that one lets go of it.
#[test]
fn a_stop_takes_the_told_daemon_for_ended_when_another_one_holds_the_lock_by_then() {
    let place = Place::configured();
    let job = place.job();
    job.install(Path::new(MAYKRD)).unwrap();
    place.write("loaded", "");
    let mut by_hand = Running(place.maykrd(&[]).spawn().unwrap());
    place.wait_for_the_daemon();
    // In the place of that try: it waits for the lock, has it as soon as it
    // is free, and writes a process down as a daemon does.
    let path = place.path("s/maykrd.lock");
    let mut lock = fs::OpenOptions::new().write(true).open(path).unwrap();
    let next = thread::spawn(move || {
        lock.lock().unwrap();
        lock.set_len(0).unwrap();
        lock.write_all(b"99999999\n").unwrap();
        lock
    });
    // It has to wait before the daemon ends, or this test shows nothing.
    thread::sleep(Duration::from_millis(200));
    let said = job.stop().unwrap();
    let told = format!("(process {}) has ended", by_hand.0.id());
    assert!(said.contains(&told), "{said}");
    // launchd is asked to let go of the job, and what it started with it.
    assert_eq!(place.changes(), [bootout()]);
    assert_eq!(by_hand.ended(), Some(0));
    drop(next.join().unwrap());
}

/// What `maykrd check` prints about the service, and nothing else of it.
fn checked(place: &Place) -> String {
    let ran = output(place.maykrd(&["check"]));
    let text = String::from_utf8(ran.stdout).unwrap();
    let mut lines = text.lines().map(str::trim);
    let line = lines.find(|line| line.split(',').nth(1) == Some("service"));
    line.unwrap_or_else(|| panic!("{text}")).to_owned()
}

#[test]
fn the_check_says_that_a_reboot_ends_the_daemon() {
    let place = Place::configured();
    let line = checked(&place);
    assert!(line.starts_with("note,"), "{line}");
    assert!(line.contains("a reboot ends the daemon"), "{line}");
    let job = place.job();
    let found = job.finding();
    assert_eq!(found.status, Status::Note);
    assert!(found.fix.starts_with("maykrd service install"), "{found:?}");
    // A host whose jobs maykr knows nothing about.
    let other = Service::new(place.home(true), &place.path("u"));
    let found = other.with_manager(&place.path("nowhere")).finding();
    assert_eq!(found.status, Status::Note);
    assert!(found.message.contains("no launchd"), "{found:?}");
    assert!(found.message.contains("a reboot ends the daemon"));
    // The check asks launchd nothing.
    assert_eq!(place.calls(), Vec::<String>::new());
}

#[test]
fn the_check_says_what_launchd_starts_at_a_login() {
    let place = Place::configured();
    let job = place.job();
    let program = place.program("maykrd", "");
    job.install(&program).unwrap();
    let found = job.finding();
    assert_eq!(found.status, Status::Ok);
    let named = program.display().to_string();
    assert!(found.message.contains(&named), "{found:?}");
    assert_eq!(found.fix, "");
    // It would fail at the next login.
    fs::remove_file(program).unwrap();
    let found = job.finding();
    assert_eq!(found.status, Status::Missing);
    assert!(found.message.contains(&named), "{found:?}");
    assert!(found.fix.contains("maykrd service remove"), "{found:?}");
    // Nobody here knows what this one starts.
    place.write("u/Library/LaunchAgents/maykrd.plist", "<plist/>\n");
    let found = job.finding();
    assert_eq!(found.status, Status::Note);
    assert!(found.message.contains("is not what"), "{found:?}");
    assert!(found.fix.contains("by hand"), "{found:?}");
}

/// An end that is a failure is followed by another start, and a good one by
/// none. That much of launchd a loop of the shell can do: what is shown with
/// it is how the daemon ends and comes up, and nothing about launchd.
fn looped(place: &Place) -> Running {
    let script = "until \"$0\" --service; do sleep 0.1; done";
    let mut shell = place.command("/bin/sh", &["-c", script, MAYKRD]);
    shell.stdout(Stdio::null()).stderr(Stdio::null());
    Running(shell.spawn().unwrap())
}

/// The work store's tool, named as for the tests of its adapter.
fn store_tool() -> Option<String> {
    let named = std::env::var("MAYKR_TEST_BD").unwrap_or_default();
    if named == "skip" {
        maykr_testkit::not_run(&"MAYKR_TEST_BD=skip");
        return None;
    }
    assert!(
        Path::new(&named).is_absolute(),
        "MAYKR_TEST_BD must name the work store's tool by its absolute path (it is {named:?}); \
         set it to skip to leave this test out"
    );
    Some(named)
}

#[test]
#[ignore = "full check: needs the real bd and git"]
fn a_daemon_started_again_after_a_kill_has_the_work_it_had() {
    let Some(store) = store_tool() else {
        return;
    };
    let lab = Lab::new("service");
    let place = Place::configured();
    let tools = fs::read_to_string(place.path("c/tools.toml")).unwrap();
    let tools = tools
        .replace(
            "store = \"/usr/bin/false\"",
            &format!("store = \"{store}\""),
        )
        .replace(
            "git = \"/usr/bin/false\"",
            &format!("git = \"{}\"", lab.program().display()),
        );
    place.write("c/tools.toml", &tools);
    let arena = format!(
        "[[arena]]\nname = \"here\"\ncapabilities = [\"daemon\", \"build\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"socket:{}\"\n",
        place.path("u").display(),
        place.path("w").display(),
        place.path("no-mux.sock").display()
    );
    place.write("c/arenas.toml", &arena);
    // The roles of a Project name tiers: `maykrd init` writes the models
    // they stand for, and without them no Project is declared.
    let init = place.ran(&["init"]);
    assert!(init.status.success(), "{init:?}");

    let mut looped = looped(&place);
    place.wait_for_the_daemon();
    let project: ProjectKey = "widget".parse().unwrap();
    let ask = |request: Request| {
        let env = Env::new("maykr")
            .with("MAYKR_CONFIG_DIR", place.path("c").display().to_string())
            .with("MAYKR_STATE_DIR", place.path("s").display().to_string());
        let token = None;
        let answer = connect(&env).call(&Envelope { token, request }).unwrap();
        let Response::Done(reply) = answer else {
            panic!("{answer:?}");
        };
        reply
    };
    ask(Request::new(Verb::ProjectDeclare {
        project: project.clone(),
        declaration: Declaration {
            remote: lab.remote().display().to_string(),
            base: None,
            repository: None,
            check: vec!["/usr/bin/true".to_owned()],
            time_limit: 60,
        },
        backlog: None,
        part: maykr_api::Part::All,
    }));
    let create = Request::new(Verb::Create {
        kind: BeadKind::Task,
        title: "Outlive the daemon".to_owned(),
        description: String::new(),
        acceptance: "It is there after a kill.".to_owned(),
        parent: None,
    });
    let Reply::Created { bead, .. } = ask(create.in_project(project.clone())) else {
        panic!("nothing was made");
    };
    let show = Request::new(Verb::Show { bead }).in_project(project);
    let before = ask(show.clone());
    assert!(format!("{before:?}").contains("Outlive the daemon"));

    let killed = place.holder().unwrap();
    signal(killed, "KILL");
    // Another one, and not none: the one that was killed may still take a
    // call at the first look and be gone at the second.
    until("another daemon listens", || {
        place.listens() && place.holder().is_some_and(|holder| holder != killed)
    });
    assert_eq!(ask(show), before);
    // The one that came back ends as the first would have.
    place.job().stop().unwrap();
    assert_eq!(looped.ended(), Some(0));
}

#[test]
fn a_daemon_told_to_stop_ends_so_that_nothing_starts_it_again() {
    let place = Place::configured();
    let mut looped = looped(&place);
    place.wait_for_the_daemon();
    place.job().stop().unwrap();
    // The loop is over, and it is not over because it was ended.
    assert_eq!(looped.ended(), Some(0));
    assert_eq!(place.holder(), None);
    assert!(!place.listens());
}
