//! `maykr secret`: a value goes from a pipe to the daemon, and from the
//! daemon into the environment of one command.
//!
//! The process becomes that command, so its output and its exit code are
//! its own. The CLI shows a value in no form, and takes none from the
//! command line, where it would stay in a history.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use maykr_api::{Answer, Envelope, Reply, Response, SecretValue, Transport, TransportError, Verb};
use maykr_core::{Secret, SecretName, VariableName};

use crate::args::{self, Invocation, Parsed};
use crate::commands::COMMANDS;
use crate::credential::NOT_SHOWN;
use crate::{Env, OK, Output};

/// The command that takes a value.
pub(crate) const SET: [&str; 2] = ["secret", "set"];

/// The command that starts another one.
const RUN: [&str; 2] = ["secret", "run"];

/// What is wrong where there is no value, or where one may stand on the
/// command line.
pub(crate) const FROM_A_PIPE: &str = "the value of a secret is a text and comes from a pipe, \
     and from there alone: `<password manager> | maykr secret set <name>`";

/// What is wrong with a command that prints its environment.
const SHOWS_IT: &str = "that would show the values in the transcript of this session: \
     `maykr secret list` shows which there are";

/// Whether a command line sets a value, which is then to be read from the
/// pipe. A wrong one and `--help` read nothing.
pub fn wants_a_value(args: &[String]) -> bool {
    let parsed = args::parse(COMMANDS, args);
    matches!(parsed, Ok((_, Invocation::Run(command, _))) if command.path == SET)
}

/// A command and the secrets it is started with. Its debug form shows
/// none of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub program: String,
    pub args: Vec<String>,
    pub secrets: BTreeMap<VariableName, SecretValue>,
    /// What is said on stderr before it starts.
    pub said: String,
}

impl Start {
    /// The process becomes the command. What comes back says why it could
    /// not be started, with the exit codes of a shell.
    pub fn exec(self) -> Output {
        let _ = std::io::stderr().write_all(self.said.as_bytes());
        let secrets = self.secrets.iter();
        let error = Command::new(&self.program)
            .args(&self.args)
            .envs(secrets.map(|(name, value)| (name.as_str(), value.expose())))
            .exec();
        Output {
            stdout: String::new(),
            stderr: format!("maykr secret run: {}: {error}\n", self.program),
            code: match error.kind() {
                ErrorKind::NotFound => 127,
                _ => 126,
            },
        }
    }
}

/// Runs the CLI once, as [`crate::run`] does. Where the daemon gave the
/// secrets for a command, that command comes back in place of an output.
pub fn run(args: &[String], env: &Env, transport: &mut dyn Transport) -> Result<Start, Output> {
    let mut keeping = Keeping {
        inner: transport,
        given: None,
    };
    let mut output = crate::run(args, env, &mut keeping);
    let Some((secrets, elsewhere)) = keeping.given else {
        // The stdout of `secret run` is the one of its command, and no
        // command wrote this.
        if args::names(args, &RUN) && output.code != OK {
            output.stderr.insert_str(0, &output.stdout);
            output.stdout.clear();
        }
        return Err(output);
    };
    let mut said = output.stderr;
    if !elsewhere.is_empty() {
        let names: Vec<&str> = elsewhere.iter().map(SecretName::as_str).collect();
        said.push_str(&format!(
            "maykr secret run: not for this Arena, and left out: {}\n",
            names.join(", ")
        ));
    }
    let mut command = args.iter().skip_while(|arg| *arg != "--").skip(1).cloned();
    Ok(Start {
        program: command.next().unwrap_or_default(),
        args: command.collect(),
        secrets,
        said,
    })
}

/// A transport that keeps the secrets the daemon gives: what the CLI
/// prints has none.
struct Keeping<'a> {
    inner: &'a mut dyn Transport,
    given: Option<(BTreeMap<VariableName, SecretValue>, Vec<SecretName>)>,
}

impl Transport for Keeping<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        let answer = self.inner.ask(envelope)?;
        if let Response::Done(Reply::SecretEnv { env, elsewhere }) = &answer.response {
            self.given = Some((env.clone(), elsewhere.clone()));
        }
        Ok(answer)
    }
}

/// The same variables without what they hold.
pub(crate) fn hidden(
    env: BTreeMap<VariableName, SecretValue>,
) -> BTreeMap<VariableName, SecretValue> {
    let hide = |name| (name, SecretValue::new(NOT_SHOWN));
    env.into_keys().map(hide).collect()
}

/// A request with what it needs from beyond the command line: a value that
/// is set comes from the pipe. A text is what is wrong with it.
pub(crate) fn complete(mut verb: Verb, parsed: &Parsed, env: &Env) -> Result<Verb, String> {
    match &mut verb {
        Verb::SecretSet { value, .. } => *value = piped(env)?,
        Verb::SecretEnv { .. } if env.in_session() => {
            let program = Path::new(parsed.arg(0)).file_name();
            if program.is_some_and(|name| name == "env" || name == "printenv") {
                return Err(SHOWS_IT.to_owned());
            }
        }
        _ => {}
    }
    Ok(verb)
}

/// The value that was piped in, without the line end a program puts after
/// what it prints.
fn piped(env: &Env) -> Result<SecretValue, String> {
    let text = env.piped().map_or("", Secret::expose);
    match text.trim_end_matches(['\n', '\r']) {
        "" => Err(FROM_A_PIPE.to_owned()),
        value => Ok(SecretValue::new(value)),
    }
}
