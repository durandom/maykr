//! The daemon as a job of its host's launchd. `maykrd service` writes the
//! definition of that job and takes it away. What the job runs is
//! `maykrd --service`: launchd starts it at every login, and again after a
//! failure. An end that was asked for stays one.

use std::fs;
use std::io::{self, LineWriter, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::panic;
use std::path::{Path, PathBuf};

use maykr_daemon::process::{LOCK, stop_on_signals};
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};

use crate::check::is_program;
use crate::init::place;
use crate::run::stamp;

/// The name of the job. A user has one.
const LABEL: &str = "maykrd";

/// The program that asks launchd, where every Mac has it.
const LAUNCHCTL: &str = "/bin/launchctl";

/// A log above this size is moved aside at the next start.
const LOG_MAX: u64 = 10 * 1024 * 1024;

/// The log of the service.
pub fn log_file(home: &Home) -> PathBuf {
    home.state().join("maykrd.log")
}

/// The log, open for more lines and for its owner alone.
fn open_log(home: &Home) -> Result<fs::File, String> {
    let path = log_file(home);
    let failed = |error: io::Error| format!("{} cannot be written: {error}", path.display());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(home.state())
        .map_err(failed)?;
    let large = fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_MAX);
    // A daemon that runs would write on into the file that was moved.
    let runs =
        fs::File::open(home.state().join(LOCK)).is_ok_and(|lock| lock.try_lock_shared().is_err());
    if large && !runs {
        // A log that stays where it is keeps no daemon from its work.
        let _ = fs::rename(&path, path.with_extension("log.1"));
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(failed)?;
    log.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(failed)?;
    Ok(log)
}

/// One line about a daemon that failed.
fn log_failure(log: &mut dyn Write, why: &str) {
    let _ = writeln!(log, "{} maykrd: {}", stamp(), why.replace('\n', " "));
}

/// From now on a panic of this process is a line of the log as well.
pub fn log_panics(log: fs::File) {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        log_failure(&mut LineWriter::new(&log), &panic.to_string());
        before(panic);
    }));
}

/// Runs the daemon as a job of its host. Nobody reads the terminal of a
/// job, so what the daemon says goes to a file of the state tree, and why
/// it did not start or broke goes there too.
pub fn run(home: &Home) -> Result<(), String> {
    let log = open_log(home)?;
    log_panics(log.try_clone().map_err(|error| error.to_string())?);
    // A line goes to the file as one piece: a second daemon that is
    // refused writes there too.
    let mut log = LineWriter::new(log);
    let done = stop_on_signals()
        .map_err(|error| error.to_string())
        .and_then(|stop| crate::run::run(home, &stop, &mut log));
    if let Err(why) = &done {
        log_failure(&mut log, why);
    }
    done
}

/// The daemon of a home as a job of a user.
pub struct Service {
    home: Home,
    /// The home directory of that user.
    user: PathBuf,
    manager: PathBuf,
}

/// What lies where the definition belongs.
enum Definition {
    None,
    /// What `install` writes for this home. It names this program.
    Ours(PathBuf),
    /// Anything else: written by somebody else or for another home, or
    /// changed by hand.
    Other,
}

/// A text as it stands in the definition, and back.
fn xml(text: &str) -> String {
    let text = text.replace('&', "&amp;");
    text.replace('<', "&lt;").replace('>', "&gt;")
}

fn plain(xml: &str) -> String {
    let text = xml.replace("&lt;", "<").replace("&gt;", ">");
    text.replace("&amp;", "&")
}

impl Service {
    pub fn new(home: Home, user: &Path) -> Self {
        Self {
            home,
            user: user.to_owned(),
            manager: LAUNCHCTL.into(),
        }
    }

    /// Asks this program and not the one of launchd.
    pub fn with_manager(mut self, program: &Path) -> Self {
        self.manager = program.to_owned();
        self
    }

    fn file(&self) -> PathBuf {
        let dir = self.user.join("Library/LaunchAgents");
        dir.join(format!("{LABEL}.plist"))
    }

    /// The variables that move the home, one for each of its two trees that
    /// does not lie where every user has it.
    fn moved(&self) -> Vec<(&'static str, &Path)> {
        let user = |name: &str| (name == "HOME").then(|| self.user.display().to_string());
        let usual = Home::from_env(user).ok();
        let usual = usual.as_ref();
        let mut moved = Vec::new();
        if usual.map(Home::config) != Some(self.home.config()) {
            moved.push((CONFIG_ENV, self.home.config()));
        }
        if usual.map(Home::state) != Some(self.home.state()) {
            moved.push((STATE_ENV, self.home.state()));
        }
        moved
    }

    /// The definition of a job that runs `program` over this home.
    fn text(&self, program: &str) -> String {
        let mut variables = String::new();
        for (name, tree) in self.moved() {
            let tree = xml(&tree.display().to_string());
            variables += &format!("    <key>{name}</key>\n    <string>{tree}</string>\n");
        }
        if !variables.is_empty() {
            let table = "  <key>EnvironmentVariables</key>\n  <dict>\n";
            variables = format!("{table}{variables}  </dict>\n");
        }
        let program = xml(program);
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `maykrd service install`. `maykrd service remove` takes it away. -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>--service</string>
  </array>
{variables}  <key>RunAtLoad</key>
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
"#
        )
    }

    fn definition(&self) -> Result<Definition, String> {
        let file = self.file();
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Definition::None),
            Err(error) => return Err(format!("{} cannot be read: {error}", file.display())),
        };
        let text = String::from_utf8_lossy(&bytes);
        let program = text.split("<array>\n    <string>").nth(1);
        let program = program.and_then(|rest| rest.split("</string>").next());
        Ok(match program.map(plain) {
            Some(program) if self.text(&program) == text => Definition::Ours(program.into()),
            _ => Definition::Other,
        })
    }

    fn not_ours(&self) -> String {
        format!(
            "{} is there and is not what `maykrd service install` writes for this home: look at \
             it, and take it away by hand if nobody needs it",
            self.file().display()
        )
    }

    /// Writes the definition of a job that runs `program`, where none is.
    /// It starts nothing.
    pub fn install(&self, program: &Path) -> Result<String, String> {
        if !self.manager.is_file() {
            return Err("this host has no launchd, and `maykrd service` knows no other".to_owned());
        }
        let named = program.display();
        if !program.is_absolute() {
            return Err(format!("{named} is not an absolute path"));
        }
        is_program(program).map_err(|why| format!("{named} {why}"))?;
        let text = program.to_str().map(|program| self.text(program));
        let text = text.ok_or_else(|| format!("{named} is no text"))?;
        let file = self.file();
        let at = file.display();
        let how = match self.definition()? {
            Definition::None if place(&file, &text)? => {
                // launchd takes none that others may write.
                fs::set_permissions(&file, fs::Permissions::from_mode(0o644))
                    .map_err(|error| format!("{at} cannot be written: {error}"))?;
                "written "
            }
            Definition::Ours(there) if there == program => "kept    ",
            Definition::Ours(there) => {
                return Err(format!(
                    "{at} is there and names {}: `maykrd service remove` takes it away",
                    there.display()
                ));
            }
            _ => return Err(self.not_ours()),
        };
        Ok(format!(
            "{how} {at}\n\
             launchd starts {named} --service at every login, and again after a failure; nothing \
             was started now\n\
             next: maykrd check, then maykrd service start"
        ))
    }

    /// Takes the definition away. It ends nothing.
    pub fn remove(&self) -> Result<String, String> {
        let file = self.file();
        let at = file.display();
        match self.definition()? {
            Definition::Ours(_) => {}
            Definition::Other => return Err(self.not_ours()),
            Definition::None => return Ok(format!("no definition is at {at}: nothing to remove")),
        }
        fs::remove_file(&file).map_err(|error| format!("{at} cannot be removed: {error}"))?;
        Ok(format!(
            "removed  {at}\n\
             a job that launchd has loaded lives until the next logout: until then the daemon \
             runs on, and launchd starts it again after a failure\n\
             next: maykrd service stop, if the daemon is to end now"
        ))
    }
}
