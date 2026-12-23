//! The vega CLI: the default channel of every session to the daemon, and
//! the first HUD of the Slayer.
//!
//! The CLI decides nothing and holds nothing. It turns a command line into
//! one request, sends it with the token of its environment, and prints the
//! response. Who is calling is for the daemon to say: no command has a way
//! to name an actor. All of it is the function `run`; the binary is a thin
//! shell around it.

pub mod args;
pub mod commands;
pub mod credential;
pub mod render;
pub mod toon;

use std::collections::BTreeMap;

use vega_api::{Envelope, Reply, Request, Response, Transport, TransportError, Verb};
use vega_core::ProjectKey;
use vega_daemon::{CONFIG_ENV, DAEMON_ENV, Endpoint, Home, STATE_ENV, SocketTransport};

use args::{Command, GLOBAL, Invocation, Usage};
use commands::COMMANDS;
use render::Ctx;
use toon::{Cell, Toon};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The environment variable a client finds its token in. The daemon sets
/// it for a session; the Slayer sets it after `vega login`.
pub const TOKEN_ENV: &str = "VEGA2_TOKEN";

/// The environment variable that names the Project meant.
pub const PROJECT_ENV: &str = "VEGA2_PROJECT";

pub const DESCRIPTION: &str =
    "The channel of every vega 2.0 session to the daemon, and the first HUD of the Slayer";

/// Everything went as asked, a no-op included.
pub const OK: u8 = 0;
/// The request was refused, or the daemon could not be asked.
pub const ERROR: u8 = 1;
/// The command line was wrong. Nothing was asked of the daemon.
pub const USAGE: u8 = 2;

/// What the CLI reads of its surroundings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// The path of the executable, the home directory written as `~`.
    pub bin: String,
    vars: BTreeMap<String, String>,
}

impl Env {
    pub fn new(bin: impl Into<String>) -> Self {
        Self {
            bin: bin.into(),
            vars: BTreeMap::new(),
        }
    }

    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.vars.insert(name.to_owned(), value.into());
        self
    }

    /// The environment of this process: the variables the CLI knows, and
    /// no others.
    pub fn from_process() -> Self {
        let names = [
            TOKEN_ENV,
            PROJECT_ENV,
            DAEMON_ENV,
            CONFIG_ENV,
            STATE_ENV,
            "HOME",
        ];
        let vars = names.iter().filter_map(|name| {
            let value = std::env::var(name).ok()?;
            Some(((*name).to_owned(), value))
        });
        let vars: BTreeMap<String, String> = vars.collect();
        let exe = std::env::current_exe().ok();
        let mut bin = exe.map_or_else(|| "vega".to_owned(), |exe| exe.display().to_string());
        if let Some(home) = vars.get("HOME").filter(|home| !home.is_empty())
            && let Some(rest) = bin.strip_prefix(home.as_str())
            && rest.starts_with('/')
        {
            bin = format!("~{rest}");
        }
        Self { bin, vars }
    }

    /// A variable that is set and not empty.
    pub fn var(&self, name: &str) -> Option<&str> {
        let value = self.vars.get(name)?;
        (!value.is_empty()).then_some(value.as_str())
    }
}

/// What one run of the CLI gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Everything a caller reads: data, errors and next steps.
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
}

impl Output {
    fn ok(stdout: String) -> Self {
        Self {
            stdout,
            stderr: String::new(),
            code: OK,
        }
    }
}

/// An error on stdout, in the form of everything else.
fn failure(json: bool, code: &str, message: &str, help: &[String], exit: u8) -> Output {
    Output {
        stdout: failure_text(json, code, message, help),
        stderr: String::new(),
        code: exit,
    }
}

fn failure_text(json: bool, code: &str, message: &str, help: &[String]) -> String {
    if json {
        let error = serde_json::json!({
            "error": { "code": code, "message": message },
            "help": help,
        });
        return format!("{error}\n");
    }
    let mut out = Toon::new();
    out.text(0, "error", message).plain(0, "code", code);
    out.help(help);
    out.finish()
}

fn usage(json: bool, usage: &Usage) -> Output {
    failure(json, "usage", &usage.message, &usage.help, USAGE)
}

/// The help of the whole CLI: every command in one line.
fn help_all() -> String {
    let mut out = Toon::new();
    out.plain(0, "usage", "vega <command> [arguments] [flags]");
    out.text(0, "description", DESCRIPTION);
    let rows: Vec<Vec<Cell>> = COMMANDS
        .iter()
        .map(|command| {
            vec![
                Cell::text(command.name()),
                Cell::text(command.who.as_str()),
                Cell::text(command.does),
            ]
        })
        .collect();
    out.table(0, "commands", &["command", "for", "does"], &rows);
    flags(&mut out, "flags", GLOBAL);
    out.text(0, "environment", format!(
        "{TOKEN_ENV} (who is calling; the daemon decides what it stands for), {PROJECT_ENV}, {DAEMON_ENV} (unix:<path> or tcp:<host>:<port>)"
    ));
    out.plain(
        0,
        "exit",
        "0 done (a no-op too), 1 refused or unreachable, 2 wrong command line",
    );
    out.help(&[
        "Run `vega <command> --help` for one command".to_owned(),
        "Run `vega` to see who you are to the daemon and what waits".to_owned(),
    ]);
    out.finish()
}

fn flags(out: &mut Toon, key: &str, flags: &[args::Flag]) {
    if flags.is_empty() {
        return;
    }
    let rows: Vec<Vec<Cell>> = flags
        .iter()
        .map(|flag| vec![Cell::text(flag.usage()), Cell::text(flag.does)])
        .collect();
    out.table(0, key, &["flag", "does"], &rows);
}

/// The help of one command.
fn help_on(command: &Command) -> String {
    let mut out = Toon::new();
    out.plain(0, "usage", command.usage());
    out.text(0, "does", command.does);
    out.plain(0, "for", command.who.as_str());
    flags(&mut out, "flags", command.flags);
    out.plain(0, "always", "--json, --project <key>, --help");
    let examples: Vec<String> = command.examples.iter().map(|e| (*e).to_owned()).collect();
    out.lines("examples", &examples);
    out.finish()
}

/// The help of the commands that share a first word.
fn help_group(word: &str) -> String {
    let mut out = Toon::new();
    let group = COMMANDS.iter().filter(|command| command.path[0] == word);
    let rows: Vec<Vec<Cell>> = group
        .map(|command| vec![Cell::text(command.usage()), Cell::text(command.does)])
        .collect();
    out.table(0, "commands", &["usage", "does"], &rows);
    out.help(&[format!(
        "Run `vega {word} <command> --help` for one of them"
    )]);
    out.finish()
}

/// Runs the CLI once: reads the command line, asks the daemon at most
/// once, and gives what to print and the exit code. `args` are the
/// arguments without the name of the program.
pub fn run(args: &[String], env: &Env, transport: &mut dyn Transport) -> Output {
    let json_asked = args.iter().any(|arg| arg == "--json");
    let (globals, invocation) = match args::parse(COMMANDS, args) {
        Ok(parsed) => parsed,
        Err(wrong) => return usage(json_asked, &wrong),
    };
    let json = globals.json;
    let (command, parsed) = match invocation {
        Invocation::Version => return Output::ok(format!("{VERSION}\n")),
        Invocation::Help => return Output::ok(help_all()),
        Invocation::HelpOn(command) => return Output::ok(help_on(command)),
        Invocation::HelpGroup(word) => return Output::ok(help_group(word)),
        Invocation::Home => (None, args::Parsed::default()),
        Invocation::Run(command, parsed) => (Some(command), parsed),
    };

    // The request, checked before the daemon is asked anything.
    let verb = match command {
        None => Verb::Home {},
        Some(command) => match (command.build)(&parsed) {
            Ok(verb) => verb,
            Err(message) => return usage(json, &Usage::of(command, message)),
        },
    };
    let named = globals.project.as_deref();
    let project = match named.or_else(|| env.var(PROJECT_ENV)) {
        None => None,
        Some(text) => match text.parse::<ProjectKey>() {
            Ok(project) => Some(project),
            Err(error) => {
                let help = ["Name the Project by its key, as `vega project list` shows it"];
                let wrong = Usage::new(error.to_string(), help.map(str::to_owned));
                return usage(json, &wrong);
            }
        },
    };
    let envelope = Envelope {
        token: env.var(TOKEN_ENV).map(str::to_owned),
        request: Request { project, verb },
    };

    let home = command.is_none();
    let command = command.unwrap_or(&HOME);
    let ctx = Ctx {
        command,
        parsed: &parsed,
        project: named,
    };
    // The home view says what answers, whatever the daemon says.
    let mut head = Toon::new();
    if home && !json {
        head.text(0, "bin", &env.bin)
            .text(0, "description", DESCRIPTION);
    }
    let head = head.finish();

    let reply = match transport.call(&envelope) {
        Ok(Response::Done(reply)) => reply,
        Ok(Response::Refused(error)) => {
            let help = render::advice(&error, Some(&ctx));
            let code = error.code.as_str();
            let mut out = failure(json, code, &error.message, &help, ERROR);
            out.stdout.insert_str(0, &head);
            return out;
        }
        Err(error) => {
            let (code, help) = match &error {
                TransportError::Unreachable { .. } => (
                    "unreachable",
                    format!(
                        "Whether the request was carried out is not known. Check {DAEMON_ENV} and that the daemon runs, then look before you repeat a write"
                    ),
                ),
                TransportError::Garbled { .. } => (
                    "garbled",
                    format!("What answered is not the daemon of this version. Check {DAEMON_ENV}"),
                ),
            };
            let mut out = failure(json, code, &error.to_string(), &[help], ERROR);
            out.stdout.insert_str(0, &head);
            return out;
        }
    };

    // A secret goes to `git` through the credential helper and is shown
    // nowhere else, in no form.
    let reply = match reply {
        Reply::ForgeCredential {
            repository,
            username,
            expires,
            ..
        } => Reply::ForgeCredential {
            repository,
            username,
            secret: credential::NOT_SHOWN.to_owned(),
            expires,
        },
        other => other,
    };
    let code = match &reply {
        Reply::Work { allowed: false, .. } => ERROR,
        _ => OK,
    };
    let stdout = if json {
        let line = serde_json::to_string(&reply).unwrap_or_default();
        format!("{line}\n")
    } else {
        format!("{head}{}", render::reply(&reply, &ctx))
    };
    Output {
        stdout,
        stderr: String::new(),
        code,
    }
}

/// The home view as a command, for the rendering: `vega` without a word.
static HOME: Command = Command {
    path: &[],
    who: args::For::Both,
    does: "Show who the daemon takes you for, and what waits",
    args: &[],
    flags: &[],
    examples: &["vega"],
    build: |_| Ok(Verb::Home {}),
};

/// A transport to nowhere: every call says why the daemon is not found.
struct Nowhere {
    reason: String,
}

impl Transport for Nowhere {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        let reason = self.reason.clone();
        Err(TransportError::Unreachable { reason })
    }
}

/// The transport to the daemon the environment names: `VEGA2_DAEMON`, or
/// the socket in the daemon's home on this host. Nothing is connected
/// before the first call.
pub fn connect(env: &Env) -> Box<dyn Transport> {
    let endpoint = match env.var(DAEMON_ENV) {
        Some(text) => text
            .parse::<Endpoint>()
            .map_err(|error| format!("{DAEMON_ENV}: {error}")),
        None => Home::from_env(|name| env.var(name).map(str::to_owned))
            .map(|home| Endpoint::Unix(home.socket()))
            .map_err(|error| error.to_string()),
    };
    match endpoint {
        Ok(endpoint) => Box::new(SocketTransport::new(endpoint)),
        Err(reason) => Box::new(Nowhere { reason }),
    }
}
