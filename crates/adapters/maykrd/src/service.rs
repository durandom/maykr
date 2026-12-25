//! The daemon as a job of its host's launchd. `maykrd service` writes the
//! definition of that job, starts and stops the daemon by it, says how it
//! stands and takes the definition away. What the job runs is
//! `maykrd --service`: launchd starts it at every login, and again after a
//! failure. An end that was asked for stays one.

use std::fs;
use std::io::{self, LineWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{panic, thread};

use maykr_bounded::{Failure, Limit, Ran};
use maykr_daemon::process::{LOCK, stop_on_signals};
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};

use crate::check::{Finding, Status, is_program};
use crate::init::place;
use crate::run::stamp;

/// The name of the job. A user has one.
const LABEL: &str = "maykrd";

/// The program that asks launchd, where every Mac has it.
const LAUNCHCTL: &str = "/bin/launchctl";

/// Its exit code when launchd has no such job. What a code means is said
/// by `launchctl error <code>`; what else it prints is no API.
const NO_JOB: i32 = 113;

/// Its exit code when launchd has no place for the jobs of a user, which
/// is there as long as they are logged in at the screen.
const NO_LOGIN: i32 = 112;

/// How long a program that is asked something may take.
const ANSWER: Duration = Duration::from_secs(10);

/// How long a daemon may take to come up, or to finish the job it has in
/// hand and end. That is longer than launchd waits (`ExitTimeOut`), and
/// after it nothing is killed.
const PATIENCE: Duration = Duration::from_secs(90);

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
    if large && matches!(holder(home), Ok(None)) {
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

/// The process that holds the lock over a home. This is only a look: it
/// makes no file, and the lock it gets when nobody holds it goes with it.
fn holder(home: &Home) -> Result<Option<u32>, String> {
    let path = home.state().join(LOCK);
    let failed = |error: io::Error| format!("{} cannot be read: {error}", path.display());
    let mut lock = match fs::File::open(&path) {
        Ok(lock) => lock,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    match lock.try_lock_shared() {
        Ok(()) => return Ok(None),
        Err(fs::TryLockError::WouldBlock) => {}
        Err(fs::TryLockError::Error(error)) => return Err(failed(error)),
    }
    let mut text = String::new();
    lock.read_to_string(&mut text).map_err(failed)?;
    let process = text.trim().parse();
    process.map(Some).map_err(|_| {
        let path = path.display();
        format!("{path} is held, and does not say by which process: ask again")
    })
}

/// What a program said that was asked and ended.
fn words(ran: &Ran) -> String {
    let code = (ran.code).map_or("no exit code".to_owned(), |code| {
        format!("exit code {code}")
    });
    let text = ran.stderr.trim().replace('\n', " ");
    if text.is_empty() {
        code
    } else {
        format!("{code}, {text}")
    }
}

/// The daemon of a home as a job of a user.
pub struct Service {
    home: Home,
    /// The home directory of that user.
    user: PathBuf,
    manager: PathBuf,
    patience: Duration,
}

/// Whether launchd holds the job.
enum Loaded {
    Yes,
    No,
    /// There is no place for it: nobody is logged in at the screen.
    NoLogin,
    /// It did not say. That is not a no.
    Unknown(String),
}

/// The daemon that runs over the home.
struct Daemon {
    process: u32,
    /// Whether it was started as the job starts it. Nothing else does.
    as_service: bool,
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

impl Definition {
    /// What a person does about one that does not start the daemon.
    fn mend(&self) -> Option<&'static str> {
        match self {
            Self::None => Some("maykrd service install, then maykrd service start"),
            Self::Other => Some("look at it, and take it away by hand if nobody needs it"),
            Self::Ours(program) => is_program(program)
                .err()
                .map(|_| "put the program there, or maykrd service remove and then install"),
        }
    }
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
            patience: PATIENCE,
        }
    }

    /// Asks this program and not the one of launchd.
    pub fn with_manager(mut self, program: &Path) -> Self {
        self.manager = program.to_owned();
        self
    }

    /// Waits so long for a daemon, and no longer for an answer.
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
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

    /// What lies where the definition belongs, in words.
    fn defined(&self, definition: &Definition) -> String {
        let file = self.file();
        let file = file.display();
        match definition {
            Definition::None => format!("nothing is at {file}"),
            Definition::Other => {
                format!("{file} is not what `maykrd service install` writes for this home")
            }
            Definition::Ours(program) => {
                let gone = is_program(program).err();
                let gone = gone.map_or(String::new(), |why| format!(", which {why}"));
                format!("{file} starts {}{gone}", program.display())
            }
        }
    }

    /// Why nothing is done by a definition, and what to do about it.
    fn refused(&self, definition: &Definition) -> String {
        let mend = definition.mend().unwrap_or_default();
        format!("{}: {mend}", self.defined(definition))
    }

    /// The line of `maykrd check` about the service. The daemon runs without
    /// one as well, so only a start that would fail is a problem.
    pub fn finding(&self) -> Finding {
        let found = |status, message, fix: &str| Finding {
            status,
            name: "service".to_owned(),
            message,
            fix: fix.to_owned(),
        };
        let lost = "so a reboot ends the daemon";
        if !self.manager.is_file() {
            let message = format!("this host has no launchd, {lost}");
            let fix = "have maykrd started by what starts the programs of this host";
            return found(Status::Note, message, fix);
        }
        let definition = match self.definition() {
            Ok(definition) => definition,
            Err(why) => return found(Status::Wrong, why, "make it readable"),
        };
        let fix = definition.mend().unwrap_or_default();
        let said = self.defined(&definition);
        match definition {
            Definition::None => found(Status::Note, format!("{said}, {lost}"), fix),
            Definition::Other => found(Status::Note, said, fix),
            Definition::Ours(_) if fix.is_empty() => {
                found(Status::Ok, format!("{said} at every login"), fix)
            }
            Definition::Ours(_) => found(Status::Missing, said, fix),
        }
    }

    /// Runs a program to its end. An exit code that says no is an answer.
    fn ask(&self, program: &Path, args: &[&str]) -> Result<Ran, String> {
        let limit = Limit::Own(self.patience.min(ANSWER));
        let mut command = Command::new(program);
        maykr_bounded::run(command.args(args), None, limit).map_err(|failure| match failure {
            Failure::NotRun(error) => format!("{} cannot be run: {error}", program.display()),
            Failure::GaveUp(_) => format!("{} did not answer", program.display()),
            Failure::Lost(error) => format!("{} was lost: {error}", program.display()),
        })
    }

    /// Where launchd has the jobs of this user.
    fn domain(&self) -> Result<String, String> {
        let user = fs::metadata(&self.user);
        let user = user.map_err(|error| format!("{}: {error}", self.user.display()))?;
        Ok(format!("gui/{}", user.uid()))
    }

    fn loaded(&self) -> Loaded {
        let asked = self.domain().and_then(|domain| {
            let job = format!("{domain}/{LABEL}");
            self.ask(&self.manager, &["print", &job])
        });
        match asked {
            Ok(ran) if ran.code == Some(0) => Loaded::Yes,
            Ok(ran) if ran.code == Some(NO_JOB) => Loaded::No,
            Ok(ran) if ran.code == Some(NO_LOGIN) => Loaded::NoLogin,
            Ok(ran) => Loaded::Unknown(words(&ran)),
            Err(why) => Loaded::Unknown(why),
        }
    }

    fn daemon(&self) -> Result<Option<Daemon>, String> {
        let Some(process) = holder(&self.home)? else {
            return Ok(None);
        };
        let asked = process.to_string();
        let shown = self.ask(Path::new("/bin/ps"), &["-ww", "-o", "args=", "-p", &asked]);
        let as_service = shown.is_ok_and(|ran| ran.stdout.trim_end().ends_with(" --service"));
        Ok(Some(Daemon {
            process,
            as_service,
        }))
    }

    /// The last line of the log, when it has one.
    fn last_line(&self) -> Option<String> {
        let mut log = fs::File::open(log_file(&self.home)).ok()?;
        let size = log.metadata().ok()?.len();
        // No line is longer than this.
        log.seek(SeekFrom::Start(size.saturating_sub(16 * 1024)))
            .ok()?;
        let mut end = Vec::new();
        log.read_to_end(&mut end).ok()?;
        let end = String::from_utf8_lossy(&end);
        end.lines().last().map(str::to_owned)
    }

    /// How the service stands, and what to do next. It changes nothing.
    pub fn status(&self) -> Result<String, String> {
        let (definition, loaded, daemon) = (self.definition()?, self.loaded(), self.daemon()?);
        let last = self.last_line();
        let is_loaded = matches!(loaded, Loaded::Yes);
        let served = is_loaded && daemon.as_ref().is_some_and(|daemon| daemon.as_service);
        // The one end after which launchd leaves it at that.
        let ended = (last.as_ref()).is_some_and(|line| line.ends_with(" maykrd stops"));
        let tries = is_loaded && !served && !ended;

        let held = match &loaded {
            Loaded::Yes => "yes".to_owned(),
            Loaded::No => "no".to_owned(),
            Loaded::NoLogin => "no, nobody is logged in at the screen of this host".to_owned(),
            Loaded::Unknown(why) => format!("unknown: {why}"),
        };
        let runs = match &daemon {
            None => "none".to_owned(),
            Some(Daemon {
                process,
                as_service,
            }) => {
                let how = if *as_service {
                    "as the service"
                } else {
                    "by hand"
                };
                format!("process {process}, started {how}")
            }
        };
        let tried = if tries {
            "; launchd tries to start one about every ten seconds"
        } else {
            ""
        };
        let next = match (definition.mend(), &loaded) {
            (Some(mend), _) => mend,
            (_, Loaded::Unknown(_)) => "maykrd service status, until launchd answers",
            (_, Loaded::NoLogin) => "log in at the screen: launchd starts the daemon then",
            _ if served => "",
            _ if daemon.is_some() => "maykrd service stop, then maykrd service start",
            _ if tries => {
                "do what the last line says, and the next try succeeds; maykrd service stop ends \
                 the tries"
            }
            _ => "maykrd service start",
        };
        let mut lines = vec![
            format!("definition: {}", self.defined(&definition)),
            format!("loaded: {held}"),
            format!("daemon: {runs}{tried}"),
            format!("log: {}", log_file(&self.home).display()),
        ];
        lines.extend(last.map(|line| format!("last line: {line}")));
        if !next.is_empty() {
            lines.push(format!("next: {next}"));
        }
        Ok(lines.join("\n"))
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
            // Something is there, if only a link to nothing.
            _ => return Err(self.refused(&Definition::Other)),
        };
        Ok(format!(
            "{how} {at}\n\
             launchd starts {named} --service at every login, and again after a failure; nothing \
             was started now\n\
             next: maykrd check, then maykrd service start"
        ))
    }

    /// Waits until something is so, and says whether it came to that.
    fn wait(&self, mut so: impl FnMut() -> bool) -> bool {
        let begun = Instant::now();
        while !so() {
            if begun.elapsed() >= self.patience {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
        true
    }

    /// Takes the job out of launchd. The definition stays, and with it the
    /// start at the next login.
    fn unload(&self) -> Result<(), String> {
        let job = format!("{}/{LABEL}", self.domain()?);
        let asked = self.ask(&self.manager, &["bootout", &job]);
        if self.wait(|| matches!(self.loaded(), Loaded::No | Loaded::NoLogin)) {
            return Ok(());
        }
        let said = asked.map_or_else(|why| why, |ran| words(&ran));
        Err(format!("launchd still holds the job: {said}"))
    }

    /// Why a start failed that was no earlier than `since`, from the log.
    fn failed(&self, since: u64) -> Option<String> {
        let line = self.last_line()?;
        let (at, said) = line.split_once(' ')?;
        let why = said.strip_prefix("maykrd: ")?;
        (at.parse::<u64>().ok()? >= since).then(|| why.to_owned())
    }

    /// Has launchd start the daemon, by the definition that lies there.
    pub fn start(&self) -> Result<String, String> {
        let definition = self.definition()?;
        if definition.mend().is_some() {
            return Err(self.refused(&definition));
        }
        let is_loaded = match self.loaded() {
            Loaded::Yes => true,
            Loaded::No => false,
            Loaded::NoLogin => {
                return Err(
                    "nobody is logged in at the screen of this host, and only there launchd starts \
                     the jobs of a user: log in at the screen. Until then run maykrd in a terminal \
                     that stays open"
                        .to_owned(),
                );
            }
            Loaded::Unknown(why) => {
                return Err(format!(
                    "launchd does not say whether it holds the job: {why}"
                ));
            }
        };
        if let Some(daemon) = self.daemon()? {
            let process = daemon.process;
            if is_loaded && daemon.as_service {
                return Ok(format!("the daemon runs already (process {process})"));
            }
            return Err(format!(
                "a daemon that launchd did not start runs over this home (process {process}), and \
                 there can be only one: maykrd service stop ends it, then start again"
            ));
        }
        // launchd goes by the definition it was given when it took the job,
        // whatever the file says by now.
        if is_loaded {
            self.unload()?;
        }
        let since = stamp();
        let file = self.file().display().to_string();
        let given = ["bootstrap", &self.domain()?, &file];
        let taken = self.ask(&self.manager, &given)?;
        if taken.code != Some(0) {
            return Err(format!("launchd does not take the job: {}", words(&taken)));
        }
        // Not by a look at the lock: that is in the way of a daemon that
        // takes it.
        let listens = || UnixStream::connect(self.home.socket()).is_ok();
        let mut failed = None;
        let known = self.wait(|| {
            failed = self.failed(since);
            failed.is_some() || listens()
        });
        if let Some(why) = failed {
            return Err(format!(
                "the daemon did not start: {why}. launchd tries again about every ten seconds, \
                 and maykrd service stop ends that"
            ));
        }
        if !known {
            return Err(
                "launchd took the job, and the daemon does not listen yet: maykrd service status"
                    .to_owned(),
            );
        }
        let process =
            holder(&self.home)?.map_or(String::new(), |process| format!(" (process {process})"));
        Ok(format!(
            "the daemon runs{process}; launchd starts it again after a failure and at every login\n\
             log: {}",
            log_file(&self.home).display()
        ))
    }

    /// Ends the daemon that runs over this home, whoever started it, and
    /// comes back when it is gone. It first finishes the job it has in hand.
    pub fn stop(&self) -> Result<String, String> {
        let ended = match holder(&self.home)? {
            None => "no daemon runs over this home".to_owned(),
            Some(process) => {
                let told = self.ask(Path::new("/bin/kill"), &["-TERM", &process.to_string()])?;
                if told.code != Some(0) && !matches!(holder(&self.home), Ok(None)) {
                    return Err(format!(
                        "process {process} holds the lock of this home and cannot be told to \
                         stop: {}",
                        words(&told)
                    ));
                }
                // Not until the lock is free: the next try of a job whose
                // starts fail may have it by then, and goes with the job.
                let gone = || matches!(holder(&self.home), Ok(now) if now != Some(process));
                if !self.wait(gone) {
                    return Err(format!(
                        "the daemon (process {process}) was told to stop and still has a job in \
                         hand. It ends after that: maykrd service status"
                    ));
                }
                format!("the daemon (process {process}) has ended")
            }
        };
        // After an end like this one launchd starts none. After a failure it
        // does, so a job whose starts fail goes too, if it is known to be
        // the one of this home.
        let definition = self.definition();
        let definition = definition.map_err(|why| format!("{ended}, but {why}"))?;
        let ours = matches!(definition, Definition::Ours(_));
        match self.loaded() {
            Loaded::Yes if ours => self.unload().map_err(|why| format!("{ended}, but {why}"))?,
            Loaded::Yes => {
                return Ok(format!(
                    "{ended}\nlaunchd holds a job {LABEL} that no definition names for this home: \
                     it is left alone, and lives until the next logout. If it is the one of this \
                     home, maykrd service install and then stop takes it out"
                ));
            }
            Loaded::Unknown(why) if ours => {
                return Err(format!(
                    "{ended}, but launchd does not say whether it holds the job: {why}"
                ));
            }
            _ => {}
        }
        if !ours {
            return Ok(ended);
        }
        Ok(format!(
            "{ended}; launchd starts one at the next login\nnext: maykrd service start, if it is to \
             run before"
        ))
    }

    /// Takes the definition away. It ends nothing.
    pub fn remove(&self) -> Result<String, String> {
        let file = self.file();
        let at = file.display();
        match self.definition()? {
            Definition::Ours(_) => {}
            Definition::Other => return Err(self.refused(&Definition::Other)),
            none => return Ok(format!("{}, and so it stays", self.defined(&none))),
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
