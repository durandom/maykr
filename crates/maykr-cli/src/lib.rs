//! The maykr CLI: the default channel of every session to the daemon, and
//! the first HUD of the Slayer.
//!
//! The CLI decides nothing and holds nothing. It turns a command line into
//! one request (a few into several), sends it with the token of its environment, and prints the
//! response. Who is calling is for the daemon to say: no command has a way
//! to name its caller. All of it is the function `run`; the binary is a
//! thin shell around it.

pub mod adopt;
pub mod again;
pub mod agreed;
pub mod args;
pub mod board;
pub mod commands;
pub mod credential;
pub mod guide;
pub mod hints;
pub mod history;
pub mod land;
pub mod onboard;
pub mod onboarding;
pub mod opening;
pub mod pieces;
pub mod render;
pub mod seat;
pub mod secret;
pub mod session;
pub mod toon;

use maykr_api::{Envelope, ErrorCode, Reply, Request, Response, Transport, TransportError, Verb};
use maykr_core::ProjectKey;
use maykr_daemon::DAEMON_ENV;

// Who is calling and the way to the daemon are the same for every client.
pub use maykr_client::{
    Caller, Env, NoToken, OldStore, PROJECT_ENV, TOKEN_ENV, TOKEN_FILE_ENV, VERSION, connect, login,
};

use args::{Command, GLOBAL, Invocation, Usage};
use commands::COMMANDS;
use render::Ctx;
use toon::{Cell, Toon};

pub const DESCRIPTION: &str =
    "The channel of every maykr session to the daemon, and the first HUD of the Slayer";

/// Everything went as asked, a no-op included.
pub const OK: u8 = 0;
/// The request was refused, or the daemon could not be asked.
pub const ERROR: u8 = 1;
/// The command line was wrong. Nothing was asked of the daemon.
pub const USAGE: u8 = 2;

/// What a command line comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Nothing is asked of the daemon: this is printed.
    Show(String),
    /// The daemon is asked this.
    Send(Verb),
    /// The daemon is asked this first, and then for the rest.
    SendAll(Verb, pieces::Pieces),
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
    out.plain(0, "usage", "maykr <command> [arguments] [flags]");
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
        "{TOKEN_FILE_ENV} or {TOKEN_ENV} (who is calling; the daemon decides what it stands for), {PROJECT_ENV}, {DAEMON_ENV} (unix:<path> or tcp:<host>:<port>)"
    ));
    out.plain(
        0,
        "exit",
        "0 done (a no-op too), 1 refused or unreachable, 2 wrong command line",
    );
    out.plain(
        0,
        "stderr",
        "in a session, at most two lines `hint: ...` on what matters to it now; when many old beads come over, a line for each piece; stdout and the exit code are the same without them",
    );
    out.help(&[
        "Run `maykr <command> --help` for one command".to_owned(),
        "Run `maykr` to see who you are to the daemon and what waits".to_owned(),
        format!(
            "Run `maykr guide <name>` for a way that takes several commands: {}",
            guide::names()
        ),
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
        "Run `maykr {word} <command> --help` for one of them"
    )]);
    out.finish()
}

/// Runs the CLI once: reads the command line, asks the daemon at most
/// once, and gives what to print and the exit code. Many old beads, `agreed`, `board` and `show`
/// are the exceptions: they put together what several answers say. `args` are the arguments
/// without the name of the program.
///
/// What the daemon adds to its answer for a Session (`hints`) goes to
/// stderr, after everything else: stdout and the exit code are the same
/// with and without it.
pub fn run(args: &[String], env: &Env, transport: &mut dyn Transport) -> Output {
    let mut transport = hints::Hinted::new(transport);
    let mut said = String::new();
    let mut output = answered(args, env, &mut transport, &mut said);
    output.stderr.insert_str(0, &said);
    output
        .stderr
        .push_str(&hints::lines(&transport.into_hints()));
    output
}

/// `run`, without the hints. How far a long command is goes to `said` where
/// nobody reads along.
fn answered(
    args: &[String],
    env: &Env,
    transport: &mut dyn Transport,
    said: &mut String,
) -> Output {
    // What stands behind `--` is no flag of maykr.
    let mut flags = args.iter().take_while(|arg| *arg != "--");
    let json_asked = flags.any(|arg| arg == "--json");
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
    let mut pieces = None;
    let mut verb = match command {
        None => Verb::Home {},
        // A guide is text of the program, as the help is.
        Some(command) if command.path == [guide::WORD] => {
            return match guide::show(parsed.args.first().map(String::as_str), json) {
                Ok(stdout) => Output::ok(stdout),
                Err(wrong) => usage(json, &wrong),
            };
        }
        Some(command)
            if adopt::runs_the_tool(command.path, &parsed) && env.caller() != Caller::Slayer =>
        {
            let message = format!(
                "only the Slayer has old beads exported, and this is a session: `maykr {}` ran \
                 nothing",
                command.name()
            );
            return failure(json, ErrorCode::NotSlayer.as_str(), &message, &[], ERROR);
        }
        Some(command) => {
            let plan = match command.path {
                // A Project is proposed from the checkout the command is
                // run in, and old beads are read from a file.
                path if path == [onboard::WORD] => onboard::plan(&parsed, env, json),
                path if path == adopt::WORDS => adopt::plan(&parsed, env, json),
                _ => (command.build)(&parsed)
                    .and_then(|verb| secret::complete(verb, &parsed, env))
                    .map(Plan::Send),
            };
            match plan {
                Ok(Plan::Send(verb)) => verb,
                Ok(Plan::SendAll(first, rest)) => {
                    pieces = Some(rest);
                    first
                }
                Ok(Plan::Show(stdout)) => return Output::ok(stdout),
                Err(message) => return usage(json, &Usage::of(command, message)),
            }
        }
    };
    // A login says which device it is made on.
    if let Verb::Login { device, .. } = &mut verb
        && device.is_none()
    {
        *device = env.device().map(str::to_owned);
    }
    // A seat is taken for the terminal the command runs in.
    let take = matches!(verb, Verb::SeatTake { .. });
    if let Verb::SeatTake { terminal } = &mut verb {
        *terminal = seat::claim(env);
    }
    // The app of that terminal is asked to show the session, where the mux
    // knows one.
    if let Verb::SeatOpen { asked_from, .. } | Verb::SessionSwitch { asked_from, .. } = &mut verb {
        *asked_from = env.terminal().map(str::to_owned);
    }
    if let Verb::OnboardOpen { ask } = &mut verb {
        ask.asked_from = env.terminal().map(str::to_owned);
    }
    let named = globals.project.as_deref();
    let project = match named.or_else(|| env.var(PROJECT_ENV)) {
        // And in the Project of the checkout, where none is named.
        None if take => seat::project(env),
        None => None,
        Some(text) => match text.parse::<ProjectKey>() {
            Ok(project) => Some(project),
            Err(error) => {
                let help = ["Name the Project by its key, as `maykr project list` shows it"];
                let wrong = Usage::new(error.to_string(), help.map(str::to_owned));
                return usage(json, &wrong);
            }
        },
    };
    // A session uses the token it was given, and only that one. In a
    // terminal a seat was taken in by hand, it is the token of that seat.
    // Everybody else is the Slayer, with the login of this device.
    let caller = env.caller();
    let by_hand = matches!(caller, Caller::Seat(_));
    // Leaving without a name leaves the seat of this terminal.
    let leaving = match (&verb, &caller) {
        (Verb::SeatLeave { seat: None }, Caller::Seat(file)) => Some(file.as_path()),
        _ => None,
    };
    // The login is neither kept nor removed where the caller is a seat.
    let kept = env.login_file().filter(|_| !by_hand);
    let logout = matches!(verb, Verb::Logout {});
    // Only taking a seat is the Slayer's wherever it is typed.
    let token = if take { env.login_token() } else { env.token() };
    let token = match token {
        Ok(token) => token,
        // A logout removes a file that cannot be used, too.
        Err(NoToken::Login(_)) if logout => None,
        Err(NoToken::Session(reason)) => {
            let help = "A session whose token is gone has ended: stop working".to_owned();
            return failure(json, "token_file", &reason, &[help], ERROR);
        }
        Err(NoToken::Seat(reason)) => {
            let run = |command: &str, why: &str| format!("Run `maykr {command}` {why}");
            let Some(file) = leaving else {
                return failure(json, "seat_file", &reason, &seat::ways_on(run), ERROR);
            };
            // Leaving removes a file that cannot be used, too, and asks
            // the daemon nothing: a call without the token is nobody's,
            // or the Slayer's where the daemon trusts its host, and never
            // the seat's.
            return match login::remove(file) {
                Ok(_) => failure(json, "seat_file", &reason, &[seat::left_unasked()], ERROR),
                Err(still) => failure(json, "seat_file", &still, &[], ERROR),
            };
        }
        Err(NoToken::Login(reason)) => {
            let help = "Run `maykr logout` to remove it, then log in again".to_owned();
            return failure(json, "login_file", &reason, &[help], ERROR);
        }
    };
    let mut envelope = Envelope {
        token,
        request: Request { project, verb },
    };

    let home = command.is_none();
    let command = command.unwrap_or(&HOME);
    let ctx = Ctx {
        command,
        parsed: &parsed,
        project: named,
        by_hand,
        page: None,
    };
    // The home view says what answers, whatever the daemon says.
    let mut head = Toon::new();
    if home && !json {
        head.text(0, "bin", &env.bin)
            .text(0, "description", DESCRIPTION);
    }
    let head = head.finish();

    let mut tell = |line: &str| match env.tells() {
        Some(tells) => tells(line),
        None => said.push_str(&format!("{line}\n")),
    };
    let mut page = None;
    let (answer, stopped) = match pieces {
        None if command.path == [board::WORD] => {
            match board::board(&mut envelope, transport, &parsed) {
                Ok(board) if json => return Output::ok(board.json()),
                Ok(board) => return Output::ok(board.toon(&ctx)),
                Err(board::Stop::Said(other)) => (Ok(*other), None),
                Err(board::Stop::Lost(why)) => (Err(why), None),
            }
        }
        None if command.path == [board::SHOW] => {
            let answer = transport.call(&envelope);
            if let Ok(Response::Done(Reply::Bead(bead))) = &answer {
                page = board::page(&mut envelope, transport, bead);
            }
            (answer, None)
        }
        None if command.path == [agreed::WORD] => (agreed::mark(&mut envelope, transport), None),
        None => (transport.call(&envelope), None),
        Some(pieces) => {
            let sent = pieces.send(&mut envelope, transport, &mut tell);
            (sent.answer, sent.stopped)
        }
    };
    // An error in one of several requests says how far it was before.
    let said_so_far = |message: String| match &stopped {
        Some(stopped) => format!("{}: {message}", stopped.far),
        None => message,
    };
    let go_on = stopped.as_ref().map(|stopped| stopped.next.clone());
    let silent = matches!(answer, Err(TransportError::NoAnswer { .. }));
    // A logout takes the login off this device, whatever the daemon says.
    let forgotten = match kept {
        Some(path) if logout => login::remove(path),
        _ => Ok(false),
    };
    let gone = match &forgotten {
        Ok(true) => Some("The login was removed from this device all the same".to_owned()),
        Ok(false) => None,
        Err(reason) => Some(format!("The login is still on this device: {reason}")),
    };
    // Leaving takes the token of the seat off this terminal, whatever the
    // daemon says.
    let unseated = leaving.map(login::remove);
    let off = match &unseated {
        Some(Ok(_)) => Some(seat::REMOVED.to_owned()),
        Some(Err(reason)) => Some(format!(
            "The token of the seat is still in this terminal: {reason}"
        )),
        None => None,
    };
    let reply = match answer {
        Ok(Response::Done(reply)) => reply,
        Ok(Response::Refused(error)) => {
            let mut help = render::advice(&error, Some(&ctx));
            help.extend(gone);
            help.extend(off);
            help.extend(go_on);
            let code = error.code.as_str();
            let message = said_so_far(error.message);
            let mut out = failure(json, code, &message, &help, ERROR);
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
                TransportError::NoAnswer { .. } => {
                    ("no_answer", ctx.no_answer(&envelope.request.verb))
                }
                TransportError::Garbled { .. } => (
                    "garbled",
                    format!("What answered is not the daemon of this version. Check {DAEMON_ENV}"),
                ),
            };
            let mut help = vec![help];
            if let Some(gone) = gone {
                help.push(if silent {
                    format!("{gone}; whether the token is dead is not known")
                } else {
                    format!("{gone}; the daemon was not told, and the token lives on there")
                });
            }
            if let Some(off) = off {
                help.push(if silent {
                    format!("{off}; whether the seat was given back is not known")
                } else {
                    format!(
                        "{off}; the daemon was not told, and the seat stays taken there: run \
                         `maykr seat leave` again when it answers"
                    )
                });
            }
            help.extend(go_on);
            let message = said_so_far(error.to_string());
            let mut out = failure(json, code, &message, &help, ERROR);
            out.stdout.insert_str(0, &head);
            return out;
        }
    };
    if let Err(reason) = &forgotten {
        return failure(json, "login_file", reason, &[], ERROR);
    }
    if let Some(Err(reason)) = &unseated {
        return failure(json, "seat_file", reason, &[], ERROR);
    }
    // Every login has ended, the one of this device too: what is kept of
    // it opens nothing any more. Where the daemon did not say so it is
    // kept, for it is what the Slayer asks again with.
    if let (Reply::LoggedOutEverywhere { .. }, Some(path)) = (&reply, kept)
        && let Err(reason) = login::remove(path)
    {
        let help = "Every login has ended all the same. Remove the file by hand".to_owned();
        return failure(json, "login_file", &reason, &[help], ERROR);
    }
    // A new login is kept on this device, and not shown.
    if let (Reply::Session { token: new }, Some(path)) = (&reply, kept) {
        let give_back = |token: &str, transport: &mut dyn Transport| {
            let token = Some(token.to_owned());
            let request = Request::new(Verb::Logout {});
            let _ = transport.call(&Envelope { token, request });
        };
        if let Err(reason) = login::write(path, new) {
            // Nobody holds the new token: it is given back.
            give_back(new, transport);
            return failure(json, "login_file", &reason, &[], ERROR);
        }
        // The login it replaces is given back too.
        if let Some(old) = envelope.token.as_deref().filter(|old| old != new) {
            give_back(old, transport);
        }
        let place = path.display().to_string();
        let stdout = if json {
            let line = serde_json::json!({ "type": "logged_in", "kept_in": place });
            format!("{line}\n")
        } else {
            let mut out = Toon::new();
            out.plain(0, "login", "done, until you log out on this device");
            out.text(0, "kept_in", &place);
            out.help(&["Run `maykr logout` to end it".to_owned()]);
            out.finish()
        };
        return Output::ok(stdout);
    }

    // The token of a seat taken by hand is kept for its terminal, and
    // not shown.
    let reply = match reply {
        Reply::SeatTaken(mut taken) => {
            let kept = match env.seat_file() {
                Some(file) => login::write(&file, &taken.token),
                None => Err("there is no place to keep the token of the seat in".to_owned()),
            };
            if let Err(reason) = kept {
                // Nobody holds the token: its session gives the seat back.
                let token = Some(taken.token.clone());
                let seat = Some(taken.seat.clone());
                let request = Request::new(Verb::SeatLeave { seat });
                let back = transport.call(&Envelope { token, request });
                let help = match back {
                    Ok(Response::Done(_)) => {
                        "The seat was given back: nobody held its token".to_owned()
                    }
                    _ => format!(
                        "The daemon still holds the seat for this terminal, and nobody holds \
                         its token. Run `maykr seat leave {}` to give it back",
                        taken.seat
                    ),
                };
                return failure(json, "seat_file", &reason, &[help], ERROR);
            }
            taken.token = credential::NOT_SHOWN.to_owned();
            Reply::SeatTaken(taken)
        }
        other => other,
    };
    // A secret goes to `git` through the credential helper, or to the
    // command that is started with it, and is shown nowhere else, in no
    // form.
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
        Reply::SecretEnv { env, elsewhere } => Reply::SecretEnv {
            env: secret::hidden(env),
            elsewhere,
        },
        other => other,
    };
    let code = match &reply {
        Reply::Work { allowed: false, .. } => ERROR,
        // A tool that is not as it should be: a check that did not pass,
        // an upgrade that changed nothing it was asked to.
        Reply::ToolChecks { checks } if checks.iter().any(|check| !check.passed) => ERROR,
        Reply::ToolUpgrades { upgrades } if upgrades.iter().any(|done| !done.good) => ERROR,
        _ => OK,
    };
    let stdout = if let Reply::OnboardLook(view) = &reply {
        // The look, with what was chosen on the command line laid over it.
        onboarding::preview(view, &parsed, json)
    } else if json {
        let mut line = serde_json::to_string(&reply).unwrap_or_default();
        // One more member of the same object.
        if let Some(page) = &page
            && line.pop() == Some('}')
        {
            line.push_str(&format!(",\"page\":{}}}", page.value()));
        }
        format!("{line}\n")
    } else {
        let page = page.as_ref();
        format!("{head}{}", render::reply(&reply, &Ctx { page, ..ctx }))
    };
    Output {
        stdout,
        stderr: String::new(),
        code,
    }
}

/// The home view as a command, for the rendering: `maykr` without a word.
static HOME: Command = Command {
    path: &[],
    who: args::For::Both,
    does: "Show who the daemon takes you for, and what waits",
    args: &[],
    flags: &[],
    examples: &["maykr"],
    build: |_| Ok(Verb::Home {}),
};
