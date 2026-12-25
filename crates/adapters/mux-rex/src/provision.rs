//! How `rex` gets into the home of an Arena's user, and how a version of
//! it is checked before the daemon uses it.
//!
//! - **Linux.** The makers' install script, run as the Arena's user with
//!   `--user`: it puts the binary into `~/.local/bin` without root. What
//!   it left is copied into the directory of its version, and that copy
//!   is what the daemon runs. The script installs the newest version of a
//!   channel and takes no version; it is fetched over https and has no
//!   published checksum.
//! - **macOS.** `rex` comes only inside the Rex app, which a person
//!   installs. The daemon finds the binary inside the app, checks it and
//!   records its version; `install` answers what the person must do.
//!
//! The check, on the daemon's own host: a server of its own, started from
//! the binary under check in a throwaway directory, and the verbs of the
//! Mux facade against it (`smoke`). On another host only the version is
//! asked, until commands can be run there for longer than one call.

use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{
    ArenaName, Call, CheckReport, Installed, LaunchSpec, Mux, SessionState, Started, SummonId,
    Tool, ToolError, ToolVersion, Wanted,
};
use maykr_daemon::tools::{
    InstallPlan, InstallerSource, InstallerTool, Os, PlacedSource, PlacedTool, Platform, Recipe,
    Site, fetch_call,
};

use crate::{Found, RexMux, Server};

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "rex";

/// The makers' install script for Linux.
pub const INSTALL_SCRIPT: &str = "https://pkgs.superlogical.com/rex/install.sh";

/// The channel the daemon installs from.
pub const CHANNEL: &str = "stable";

/// Where a person puts the app on macOS.
pub const APP: &str = "/Applications/Rex.app";

/// The file of the tool in the directory of a version.
const BINARY: &str = "rex";

/// Finds the binary inside the app: its place in there is not documented,
/// and one of its directories has a space in its name. `$1` is the app.
const LOCATE: &str = r#"if [ -d "$1/Contents" ]; then
    find "$1/Contents" -type f -name rex -perm -u+x 2>/dev/null | head -n 1
fi"#;

/// Reads the version out of what `rex version` writes: its first line is
/// `rex 1.0.1`.
pub fn read_version(said: &str) -> Option<String> {
    let mut words = said.lines().next()?.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("rex"), Some(version), None) => Some(version.to_owned()),
        _ => None,
    }
}

/// What the daemon needs to know to install `rex` and to check a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RexRelease {
    script: String,
    app: String,
    /// A directory on the daemon's own host for the server of the check.
    /// `None`: the Arena is another host, and only the version is asked.
    local_check: Option<PathBuf>,
    /// How long the server of the check may take to come up.
    comes_up: Duration,
}

impl Default for RexRelease {
    fn default() -> Self {
        Self::new()
    }
}

impl RexRelease {
    /// For an Arena on another host: the check asks for the version only.
    pub fn new() -> Self {
        Self {
            script: INSTALL_SCRIPT.to_owned(),
            app: APP.to_owned(),
            local_check: None,
            comes_up: COMES_UP,
        }
    }

    /// The same, giving the server of the check this long to come up.
    #[must_use]
    pub fn with_patience(mut self, comes_up: Duration) -> Self {
        self.comes_up = comes_up;
        self
    }

    /// The same, for the Arena that is the daemon's own host: the check
    /// starts a server of its own below `scratch`. The path of its socket
    /// must stay short, so `scratch` should be.
    #[must_use]
    pub fn with_local_check(mut self, scratch: impl Into<PathBuf>) -> Self {
        self.local_check = Some(scratch.into());
        self
    }

    /// The same, fetching the install script from a mirror.
    #[must_use]
    pub fn from_mirror(mut self, script: &str) -> Self {
        script.clone_into(&mut self.script);
        self
    }

    /// The same, looking for the app in another place.
    #[must_use]
    pub fn with_app(mut self, app: &str) -> Self {
        app.clone_into(&mut self.app);
        self
    }
}

impl Recipe for RexRelease {
    fn binary(&self) -> &str {
        BINARY
    }

    fn version_call(&self, binary: &str) -> Call {
        // Asking for the version must not start a server.
        Call::new(binary, &["version"]).env("REX_AUTOSTART", "0")
    }

    fn read_version(&self, said: &str) -> Option<String> {
        read_version(said)
    }

    fn check(&self, _: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        match &self.local_check {
            Some(scratch) => smoke(Path::new(binary), scratch, self.comes_up),
            None => CheckReport::new(),
        }
    }
}

impl InstallerSource for RexRelease {
    fn offered(&self) -> Wanted {
        Wanted::Newest
    }

    fn plan(
        &self,
        wanted: &Wanted,
        platform: Platform,
        staging: &str,
        _: Option<&str>,
    ) -> Result<InstallPlan, String> {
        if platform.os == Os::MacOs {
            return Ok(InstallPlan::NotPossible {
                human: self.human(wanted),
            });
        }
        if let Wanted::Version(version) = wanted {
            return Err(format!(
                "the install script installs the newest version of the channel {CHANNEL} and takes no version: {version} cannot be asked for"
            ));
        }
        let script = format!("{staging}/install.sh");
        Ok(InstallPlan::Run(vec![
            fetch_call(&self.script, &script)?,
            Call::new(
                "/bin/sh",
                &[script.as_str(), "--user", "--channel", CHANNEL],
            )
            .env("REX_AUTOSTART", "0"),
        ]))
    }

    fn landed(&self, home: &str) -> String {
        format!("{home}/.local/bin/{BINARY}")
    }
}

impl PlacedSource for RexRelease {
    fn locate(&self) -> Call {
        Call::sh(LOCATE, &[&self.app])
    }

    fn human(&self, wanted: &Wanted) -> String {
        let which = match wanted {
            Wanted::Version(version) => format!("version {version} of the Rex app"),
            Wanted::Newest => "the Rex app".to_owned(),
        };
        format!(
            "On macOS the daemon cannot install this tool. Put {which} into {} (the app updates itself under Settings > General > App Version), then run the check again.",
            self.app
        )
    }
}

/// `rex` on one Arena: installed by the daemon on Linux, found and
/// checked on macOS. Which of the two the Arena is, it is asked.
#[derive(Debug)]
pub struct RexTool {
    site: Site,
    installer: InstallerTool<RexRelease>,
    placed: PlacedTool<RexRelease>,
}

impl RexTool {
    pub fn new(site: Site, release: RexRelease) -> Self {
        Self {
            installer: InstallerTool::new(site.clone(), release.clone()),
            placed: PlacedTool::new(site.clone(), release),
            site,
        }
    }

    /// The binary of the version in use, for the mux to run. `None` when
    /// no version was taken into use.
    pub fn program(&self) -> Result<Option<String>, ToolError> {
        if self.site.platform()?.os == Os::MacOs {
            return match self.placed.installed()? {
                Some(_) => self.placed.located(),
                None => Ok(None),
            };
        }
        let release = RexRelease::new();
        let in_use = self.site.in_use(&release)?;
        Ok(in_use.map(|version| self.site.binary(&release, &version)))
    }

    fn by_platform(&self) -> Result<&dyn Tool, ToolError> {
        Ok(match self.site.platform()?.os {
            Os::Linux => &self.installer,
            Os::MacOs => &self.placed,
        })
    }

    fn by_platform_mut(&mut self) -> Result<&mut dyn Tool, ToolError> {
        Ok(match self.site.platform()?.os {
            Os::Linux => &mut self.installer,
            Os::MacOs => &mut self.placed,
        })
    }
}

impl Tool for RexTool {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.by_platform()?.installed()
    }

    fn available(&self) -> Result<Wanted, ToolError> {
        self.by_platform()?.available()
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        self.by_platform_mut()?.install(wanted)
    }

    fn install_piece(&mut self, wanted: &Wanted) -> Result<Option<Installed>, ToolError> {
        self.by_platform_mut()?.install_piece(wanted)
    }

    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.by_platform()?.check(version)
    }

    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        self.by_platform_mut()?.activate(version)
    }

    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        self.by_platform_mut()?.rollback()
    }
}

// The check.

const SERVER: &str = "a server of its own starts and answers";
const START: &str = "a session is started, and starting it again makes no second one";
const SEE: &str = "the session is listed and runs";
const SEND: &str = "text is delivered to the session";
const SHARE: &str = "two agents of a Project share its session, and stopping one leaves the other";
const STOP: &str = "the session is stopped and gone";

/// The cases of the check, in the order they are run. A case that fails
/// ends the check.
pub const SMOKE_CASES: &[&str] = &[SERVER, START, SEE, SEND, SHARE, STOP];

/// Starts the server, waits until whoever started this is gone, then ends
/// the server. `$1` is the binary, `$2` the directory, `$3` the address.
const KEEPER: &str = r#"
"$1" server run --listen "$3" --state-dir "$2/state" --config "$2/init.lua" \
    --restore=false >>"$2/server.log" 2>&1 &
server=$!
cat >/dev/null
kill "$server" 2>/dev/null
wait "$server" 2>/dev/null
"#;

/// How long the server of the check may take to come up, when nobody says
/// otherwise.
pub const COMES_UP: Duration = Duration::from_secs(20);

/// A server of the check's own: its socket, state, home and empty config
/// lie in one throwaway directory. It ends when this value is dropped,
/// and also when the daemon is gone without dropping it.
struct OwnServer {
    dir: PathBuf,
    keeper: Child,
    alive: Option<ChildStdin>,
}

impl Drop for OwnServer {
    fn drop(&mut self) {
        // Closing its input tells the keeper to end the server.
        drop(self.alive.take());
        let _ = self.keeper.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn own_server(binary: &Path, scratch: &Path) -> Result<(OwnServer, Server), String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = scratch.join(format!("c{}-{n}", std::process::id()));
    let made = |error: std::io::Error| format!("{dir:?} cannot be made: {error}");
    for sub in ["home", "state"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(made)?;
    }
    std::fs::write(dir.join("init.lua"), "").map_err(made)?;
    let server = Server::socket(dir.join("s.sock")).map_err(|error| error.to_string())?;
    let listen = server.address().unwrap_or_default();

    let mut keeper = Command::new("/bin/sh");
    keeper
        .args(["-c", KEEPER, "keeper"])
        .arg(binary)
        .arg(&dir)
        .arg(&listen)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.join("home"))
        .env("REX_AUTOSTART", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut keeper = keeper
        .spawn()
        .map_err(|error| format!("the shell cannot be run: {error}"))?;
    let alive = keeper.stdin.take();
    Ok((OwnServer { dir, keeper, alive }, server))
}

fn must(holds: bool, what: &str) -> Result<(), String> {
    if holds { Ok(()) } else { Err(what.to_owned()) }
}

/// Whether the terminals the server holds are two agents of one Project as
/// they should sit: in one session of the server, each in a window of its
/// own. A terminal the server does not place counts as wrong.
fn share_a_session(found: &[Found]) -> Result<(), String> {
    let [one, two] = found else {
        return Err(format!(
            "the server holds {} terminals of the check, not the two agents",
            found.len()
        ));
    };
    must(
        one.session_id.is_some() && one.session_id == two.session_id,
        "the two agents of the Project are not in one session of the server",
    )?;
    must(
        one.window_id.is_some() && two.window_id.is_some() && one.window_id != two.window_id,
        "the two agents of the Project do not have a tab each",
    )
}

/// The verbs of the Mux facade against a server started from `binary` in
/// a new directory below `scratch`, which goes when the check ends. The
/// server is given `comes_up` to answer for the first time.
///
/// What it does not cover: a server on another host, sessions that
/// outlive a restart of the server, the service the install script sets
/// up, what a program in a session shows, and that an app goes to a
/// session it is asked to show: no app is connected to a server of the
/// check's own.
pub fn smoke(binary: &Path, scratch: &Path, comes_up: Duration) -> CheckReport {
    let mut report = CheckReport::new();
    let mut steps = SMOKE_CASES.iter();
    let mut run = |report: &mut CheckReport, result: Result<(), String>| -> bool {
        let name = steps.next().expect("a case for every step");
        let passed = result.is_ok();
        report.case(name, result);
        passed
    };
    let arena: ArenaName = "check".parse().expect("an arena name");
    let id: SummonId = "1:r4-assign:sentinel@check/check-1"
        .parse()
        .expect("a summon id");
    let bead = "check-1".parse().expect("a bead id");
    let spec = LaunchSpec::for_summon(&id, &bead);

    let (mut mux, _server) = match up(binary, scratch, &arena, comes_up) {
        Ok(up) => {
            run(&mut report, Ok(()));
            up
        }
        Err(why) => {
            run(&mut report, Err(why));
            return report;
        }
    };
    let said = |error: maykr_core::MuxError| error.to_string();
    let twice = (|| {
        let first = mux.start(&arena, &id, &spec).map_err(said)?;
        must(first == Started::New, "the first start found a session")?;
        let second = mux.start(&arena, &id, &spec).map_err(said)?;
        must(
            second == Started::AlreadyExists,
            "the second start made a second session",
        )
    })();
    if !run(&mut report, twice) {
        return report;
    }
    let seen = (|| {
        let listed = mux.list(&arena).map_err(said)?;
        must(
            listed.len() == 1 && listed[0].id == id && listed[0].running,
            "the list does not hold the one running session",
        )?;
        must(
            mux.state(&arena, &id) == SessionState::Running,
            "the session does not run",
        )
    })();
    if !run(&mut report, seen) {
        return report;
    }
    if !run(&mut report, mux.send(&arena, &id, "hello").map_err(said)) {
        return report;
    }
    // A second agent of the same Project: a tab beside the first one.
    let other: SummonId = "2:r4-assign:sentinel@check/check-2"
        .parse()
        .expect("a summon id");
    let other_bead = "check-2".parse().expect("a bead id");
    let other_spec = LaunchSpec::for_summon(&other, &other_bead);
    let shared = (|| {
        let second = mux.start(&arena, &other, &other_spec).map_err(said)?;
        must(
            second == Started::New,
            "the second agent of the Project was not started",
        )?;
        let found = mux.survey(&arena, None).map_err(said)?.sessions;
        share_a_session(&found)?;
        mux.stop(&arena, &other).map_err(said)?;
        must(
            mux.state(&arena, &other) == SessionState::Absent,
            "the agent that was stopped is still there",
        )?;
        must(
            mux.state(&arena, &id) == SessionState::Running,
            "stopping one agent of the Project did not leave the other running",
        )
    })();
    if !run(&mut report, shared) {
        return report;
    }
    let stopped = (|| {
        mux.stop(&arena, &id).map_err(said)?;
        // Nothing is kept of a session that was stopped.
        must(
            mux.state(&arena, &id) == SessionState::Absent,
            "the session is still there",
        )?;
        let listed = mux.list(&arena).map_err(said)?;
        must(listed.is_empty(), "the list still holds a session")
    })();
    run(&mut report, stopped);
    report
}

/// The server of the check, and a mux that runs `binary` against it. The
/// sessions of the check run a program that waits for its input.
fn up(
    binary: &Path,
    scratch: &Path,
    arena: &ArenaName,
    comes_up: Duration,
) -> Result<(RexMux, OwnServer), String> {
    let (server, at) = own_server(binary, scratch)?;
    let mux = RexMux::new(&["/bin/cat"])
        .map_err(|error| error.to_string())?
        .with_program(binary)
        .with_patience(Duration::from_secs(2))
        .with_arena(arena.clone(), at);
    let asked = Instant::now();
    loop {
        match mux.list(arena) {
            Ok(_) => return Ok((mux, server)),
            Err(error) if asked.elapsed() > comes_up => {
                let log = std::fs::read_to_string(server.dir.join("server.log"));
                let log = log.unwrap_or_default();
                let last = log.lines().last().unwrap_or("its log is empty");
                return Err(format!("{error}; the server said: {last}"));
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maykr_daemon::tools::Arch;

    const LINUX: Platform = Platform {
        os: Os::Linux,
        arch: Arch::X64,
    };
    const MAC: Platform = Platform {
        os: Os::MacOs,
        arch: Arch::Arm64,
    };

    #[test]
    fn on_linux_the_makers_script_is_fetched_over_https_and_run_for_the_user_alone() {
        let staging = "/home/builder/.local/share/maykr/tools/rex/.staging-installer";
        let plan = RexRelease::new().plan(&Wanted::Newest, LINUX, staging, None);

        let Ok(InstallPlan::Run(calls)) = plan else {
            panic!("on linux the daemon installs: {plan:?}");
        };
        let [fetch, run] = calls.as_slice() else {
            panic!("two commands: {calls:?}");
        };
        assert_eq!(fetch.program, "curl");
        assert!(fetch.args.windows(2).any(|w| w == ["--proto", "=https"]));
        assert_eq!(
            fetch.args[fetch.args.len() - 4..],
            [
                "--output",
                &format!("{staging}/install.sh"),
                "--",
                "https://pkgs.superlogical.com/rex/install.sh",
            ]
        );
        // The script is a file that was fetched whole, not a pipe into a
        // shell; it gets no root and no other channel than the stable one.
        assert_eq!(run.program, "/bin/sh");
        assert_eq!(
            run.args,
            [
                &format!("{staging}/install.sh"),
                "--user",
                "--channel",
                "stable"
            ]
        );
        assert_eq!(
            RexRelease::new().landed("/home/builder"),
            "/home/builder/.local/bin/rex"
        );
    }

    #[test]
    fn the_script_takes_no_version_so_none_is_asked_of_it() {
        let version = Wanted::Version("1.0.1".parse().unwrap());
        let plan = RexRelease::new().plan(&version, LINUX, "/t/staging", None);
        assert!(plan.is_err(), "{plan:?}");
        assert_eq!(RexRelease::new().offered(), Wanted::Newest);
    }

    #[test]
    fn on_macos_a_person_installs_the_app_and_the_daemon_only_looks_inside_it() {
        let plan = RexRelease::new().plan(&Wanted::Newest, MAC, "/t/staging", None);
        let Ok(InstallPlan::NotPossible { human }) = plan else {
            panic!("on macOS the daemon does not install: {plan:?}");
        };
        assert!(human.contains("/Applications/Rex.app"), "{human}");

        let locate = RexRelease::new().locate();
        assert_eq!(locate.program, "/bin/sh");
        // The app is an argument of the search, not a part of its text.
        assert_eq!(locate.args[3..], ["/Applications/Rex.app"]);
        assert!(locate.args[1].contains(r#"find "$1/Contents" -type f -name rex"#));
    }

    #[test]
    fn the_version_is_the_second_word_of_the_first_line() {
        let said = "rex 1.0.1\ncommit: fd6318a2a8b1aeb29f554dc25d55aaaa8febbdb0\nbuilt: 2026-12-03T16:21:45Z\n";
        assert_eq!(read_version(said).as_deref(), Some("1.0.1"));
        assert_eq!(read_version("rex\n"), None);
        assert_eq!(read_version("rex 1.0.1 extra\n"), None);
        assert_eq!(read_version("Error: unknown command\n"), None);
        assert_eq!(read_version(""), None);
    }

    #[test]
    fn two_agents_share_a_session_when_they_are_in_one_and_have_a_window_each() {
        let found = |json: serde_json::Value| -> Vec<Found> {
            let terminals = json.as_array().expect("a list").iter();
            let terminals = terminals.map(|at| {
                serde_json::json!({
                    "label": "", "tail": "", "state": "running",
                    "session_id": at[0], "window_id": at[1],
                })
            });
            serde_json::from_value(terminals.collect()).expect("terminals")
        };
        let json = |text: &str| serde_json::from_str::<serde_json::Value>(text).expect("json");
        let said = |text: &str| share_a_session(&found(json(text))).unwrap_err();

        assert_eq!(
            share_a_session(&found(json(r#"[["s1","w1"],["s1","w2"]]"#))),
            Ok(())
        );
        // One session of the server each, as an earlier maykr kept them.
        assert_eq!(
            said(r#"[["s1","w1"],["s2","w1"]]"#),
            "the two agents of the Project are not in one session of the server"
        );
        // Both in one window: one tab, split.
        assert_eq!(
            said(r#"[["s1","w1"],["s1","w1"]]"#),
            "the two agents of the Project do not have a tab each"
        );
        // A server that does not say where a terminal is proves nothing.
        assert_eq!(
            said(r#"[[null,"w1"],[null,"w2"]]"#),
            "the two agents of the Project are not in one session of the server"
        );
        assert_eq!(
            said(r#"[["s1",null],["s1",null]]"#),
            "the two agents of the Project do not have a tab each"
        );
        assert_eq!(
            said(r#"[["s1","w1"]]"#),
            "the server holds 1 terminals of the check, not the two agents"
        );
        assert_eq!(
            said(r#"[["s1","w1"],["s1","w2"],["s1","w3"]]"#),
            "the server holds 3 terminals of the check, not the two agents"
        );
    }

    #[test]
    fn asking_for_the_version_starts_no_server() {
        let call = RexRelease::new().version_call("/home/builder/tools/rex/1.0.1/rex");
        assert_eq!(call.args, ["version"]);
        assert_eq!(call.env.get("REX_AUTOSTART").map(String::as_str), Some("0"));
    }
}
