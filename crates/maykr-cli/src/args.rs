//! The command line: which command is meant, its arguments and its flags.
//!
//! Every command declares what it takes. What it does not declare is
//! refused by name, before anything is asked of the daemon: a flag that is
//! dropped in silence gives an answer that looks scoped and is not.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::str::FromStr;

use maykr_api::Verb;

use crate::{opening, secret};

/// A flag of a command.
#[derive(Debug, Clone, Copy)]
pub struct Flag {
    /// Without the dashes.
    pub name: &'static str,
    /// What the value is called in the help; `None` for a switch.
    pub value: Option<&'static str>,
    /// Whether it may be given more than once.
    pub many: bool,
    pub does: &'static str,
}

impl Flag {
    pub const fn switch(name: &'static str, does: &'static str) -> Self {
        Self {
            name,
            value: None,
            many: false,
            does,
        }
    }

    pub const fn value(name: &'static str, value: &'static str, does: &'static str) -> Self {
        Self {
            name,
            value: Some(value),
            many: false,
            does,
        }
    }

    pub const fn many(name: &'static str, value: &'static str, does: &'static str) -> Self {
        Self {
            name,
            value: Some(value),
            many: true,
            does,
        }
    }

    /// `--name` or `--name <value>`.
    pub fn usage(&self) -> String {
        match self.value {
            Some(value) => format!("--{} <{value}>", self.name),
            None => format!("--{}", self.name),
        }
    }
}

/// The flags every command takes.
pub const GLOBAL: &[Flag] = &[
    Flag::switch("json", "Print JSON in place of TOON"),
    Flag::value(
        "project",
        "key",
        "The Project meant (default: $MAYKR_PROJECT)",
    ),
    Flag::switch("help", "Show this help"),
];

/// Who a command is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    Agent,
    Slayer,
    Both,
}

impl For {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Slayer => "slayer",
            Self::Both => "both",
        }
    }
}

/// One command of the CLI.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    /// One word or two: `show`, `dep add`.
    pub path: &'static [&'static str],
    pub who: For,
    pub does: &'static str,
    /// The arguments in order, and whether each is required. Required
    /// ones come first. One whose name ends with `...` is a command line
    /// of its own, behind `--`, and it is the only one.
    pub args: &'static [(&'static str, bool)],
    pub flags: &'static [Flag],
    pub examples: &'static [&'static str],
    /// Makes the request. A text is what is wrong with the arguments.
    pub build: fn(&Parsed) -> Result<Verb, String>,
}

impl Command {
    pub fn name(&self) -> String {
        self.path.join(" ")
    }

    /// Whether what stands behind `--` is a command line of its own.
    fn takes_a_command(&self) -> bool {
        self.args.iter().any(|(name, _)| name.ends_with("..."))
    }

    /// `maykr dep add <bead> <on> [--flag <value>]`.
    pub fn usage(&self) -> String {
        let mut usage = format!("maykr {}", self.name());
        if self.takes_a_command() {
            for flag in self.flags {
                usage.push_str(&format!(" [{}]", flag.usage()));
            }
            usage.push_str(&format!(" -- <{}>", self.args[0].0));
            return usage;
        }
        for (name, required) in self.args {
            let arg = if *required {
                format!(" <{name}>")
            } else {
                format!(" [<{name}>]")
            };
            usage.push_str(&arg);
        }
        for flag in self.flags {
            usage.push_str(&format!(" [{}]", flag.usage()));
        }
        usage
    }

    fn flag(&self, name: &str) -> Option<&'static Flag> {
        let own = self.flags.iter().find(|flag| flag.name == name);
        own.or_else(|| GLOBAL.iter().find(|flag| flag.name == name))
    }

    /// The flags of the command, for the answer to an unknown one.
    fn valid_flags(&self) -> String {
        let own: Vec<String> = self.flags.iter().map(|f| format!("--{}", f.name)).collect();
        let own = if own.is_empty() {
            "none of its own".to_owned()
        } else {
            own.join(", ")
        };
        format!(
            "valid flags for `{}`: {own} (--json, --project, --help always allowed)",
            self.name()
        )
    }
}

/// What a command line gave for one command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub args: Vec<String>,
    flags: BTreeMap<&'static str, Vec<String>>,
}

impl Parsed {
    /// The argument at a place. Empty when it was not given.
    pub fn arg(&self, at: usize) -> &str {
        self.args.get(at).map_or("", String::as_str)
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    /// The value of a flag that is given once.
    pub fn opt(&self, flag: &str) -> Option<&str> {
        self.flags.get(flag)?.last().map(String::as_str)
    }

    /// The values of a flag that may be given more than once.
    pub fn all(&self, flag: &str) -> &[String] {
        self.flags.get(flag).map_or(&[], Vec::as_slice)
    }

    /// The argument at a place as a value of a type.
    pub fn typed<T>(&self, at: usize) -> Result<T, String>
    where
        T: FromStr,
        T::Err: Display,
    {
        typed(self.arg(at))
    }

    /// The value of a flag as a value of a type, when it is given.
    pub fn typed_opt<T>(&self, flag: &str) -> Result<Option<T>, String>
    where
        T: FromStr,
        T::Err: Display,
    {
        self.opt(flag).map(typed).transpose()
    }

    /// A number: of a change, of a claim, a limit.
    pub fn number<T: FromStr>(&self, text: &str, what: &str) -> Result<T, String> {
        text.parse()
            .map_err(|_| format!("{what} is a number, got {text:?}"))
    }
}

/// A text as a value of a type, or what is wrong with it.
pub fn typed<T>(text: &str) -> Result<T, String>
where
    T: FromStr,
    T::Err: Display,
{
    text.parse().map_err(|error: T::Err| error.to_string())
}

/// What is wrong with a command line, and what to write instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub message: String,
    pub help: Vec<String>,
}

impl Usage {
    pub fn new(message: impl Into<String>, help: impl IntoIterator<Item = String>) -> Self {
        Self {
            message: message.into(),
            help: help.into_iter().collect(),
        }
    }

    /// A problem with the arguments of a command.
    pub fn of(command: &Command, message: impl Into<String>) -> Self {
        let usage = format!("usage: {}", command.usage());
        Self::new(message, [usage])
    }
}

/// What every command line says, whatever the command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Globals {
    pub json: bool,
    pub project: Option<String>,
    pub help: bool,
}

/// What a command line asks for.
#[derive(Debug, Clone)]
pub enum Invocation {
    /// `-v`, `-V` or `--version`, alone.
    Version,
    /// No command: the home view.
    Home,
    /// `--help` without a command.
    Help,
    /// `--help` on a command.
    HelpOn(&'static Command),
    /// `--help` on the first word of commands of two words.
    HelpGroup(&'static str),
    Run(&'static Command, Parsed),
}

fn is_flag(arg: &str) -> bool {
    arg.len() > 1 && arg.starts_with('-')
}

/// Splits `--name=value` and `--name`.
fn split(arg: &str) -> Option<(&str, Option<&str>)> {
    let body = arg.strip_prefix("--")?;
    Some(match body.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (body, None),
    })
}

/// Reads a command line. `commands` is the table of the CLI.
pub fn parse(
    commands: &'static [Command],
    args: &[String],
) -> Result<(Globals, Invocation), Usage> {
    let mut globals = Globals::default();
    if let [only] = args
        && matches!(only.as_str(), "-v" | "-V" | "--version")
    {
        return Ok((globals, Invocation::Version));
    }

    // Before the command only the flags every command takes.
    let mut at = 0;
    while let Some(arg) = args.get(at).filter(|arg| is_flag(arg)) {
        at += 1;
        match split(arg) {
            _ if arg == "-h" => globals.help = true,
            Some(("help", None)) => globals.help = true,
            Some(("json", None)) => globals.json = true,
            Some(("project", value)) => {
                let value = value.map(str::to_owned).or_else(|| {
                    at += 1;
                    args.get(at - 1).cloned()
                });
                let Some(value) = value else {
                    return Err(Usage::new("--project needs a value", top_help()));
                };
                globals.project = Some(value);
            }
            _ => {
                let message = format!("unknown flag {arg}");
                return Err(Usage::new(message, top_help()));
            }
        }
    }
    let Some(word) = args.get(at) else {
        let invocation = if globals.help {
            Invocation::Help
        } else {
            Invocation::Home
        };
        return Ok((globals, invocation));
    };
    at += 1;

    // The command: one word, or two where the first names a group.
    let group: Vec<&'static Command> = commands.iter().filter(|c| c.path[0] == word).collect();
    if group.is_empty() {
        let message = format!("unknown command {word:?}");
        let help = "Run `maykr --help` for the commands".to_owned();
        return Err(Usage::new(message, [help]));
    }
    let second = args.get(at).filter(|arg| !is_flag(arg));
    let two = group
        .iter()
        .find(|c| c.path.len() == 2 && Some(c.path[1]) == second.map(String::as_str));
    let command = match (two, group.iter().find(|c| c.path.len() == 1)) {
        (Some(two), _) => {
            at += 1;
            *two
        }
        (None, Some(one)) => *one,
        (None, None) => {
            // The words of the version before, `--help` behind them or not:
            // the help of `seat` does not say what took their place.
            if [word.as_str(), second.map_or("", String::as_str)] == opening::BEFORE {
                let message = format!("unknown command \"{}\"", opening::BEFORE.join(" "));
                return Err(Usage::new(message, [opening::INSTEAD.to_owned()]));
            }
            let asks_help = globals.help || args[at..].iter().any(|a| a == "--help" || a == "-h");
            if asks_help {
                return Ok((globals, Invocation::HelpGroup(group[0].path[0])));
            }
            let ways: Vec<String> = group.iter().map(|c| c.usage()).collect();
            let words: Vec<&str> = group.iter().map(|c| c.path[1]).collect();
            let message = match second {
                Some(second) => format!("unknown command \"{word} {second}\""),
                None => format!("`maykr {word}` needs one of: {}", words.join(", ")),
            };
            return Err(Usage::new(message, ways));
        }
    };

    let mut parsed = Parsed::default();
    let mut literal = false;
    while let Some(arg) = args.get(at) {
        at += 1;
        if !literal && !is_flag(arg) && command.takes_a_command() {
            // Its flags would be taken for flags of maykr.
            let message = format!("unexpected argument {arg:?} for `{}`", command.name());
            let dash = "Put -- before the command to start".to_owned();
            let usage = format!("usage: {}", command.usage());
            return Err(Usage::new(message, [usage, dash]));
        }
        if literal || !is_flag(arg) {
            parsed.args.push(arg.clone());
            continue;
        }
        if arg == "--" {
            literal = true;
            continue;
        }
        if arg == "-h" {
            globals.help = true;
            continue;
        }
        let Some((name, value)) = split(arg) else {
            let message = format!("unknown flag {arg} for `{}`", command.name());
            let dash = "Put -- before a text that starts with a dash".to_owned();
            return Err(Usage::new(message, [command.valid_flags(), dash]));
        };
        let Some(flag) = command.flag(name) else {
            let message = format!("unknown flag --{name} for `{}`", command.name());
            return Err(Usage::new(message, [command.valid_flags()]));
        };
        let value = match (flag.value, value) {
            (None, None) => "true".to_owned(),
            (None, Some(_)) => {
                let message = format!("--{name} takes no value");
                return Err(Usage::of(command, message));
            }
            (Some(_), Some(value)) => value.to_owned(),
            (Some(what), None) => {
                at += 1;
                match args.get(at - 1) {
                    Some(value) => value.clone(),
                    None => {
                        let message = format!("--{name} needs a value: <{what}>");
                        return Err(Usage::of(command, message));
                    }
                }
            }
        };
        match flag.name {
            "help" => globals.help = true,
            "json" => globals.json = true,
            "project" => globals.project = Some(value),
            _ => {
                let given = parsed.flags.entry(flag.name).or_default();
                if !flag.many && !given.is_empty() {
                    let message = format!("--{name} is given twice");
                    return Err(Usage::of(command, message));
                }
                given.push(value);
            }
        }
    }
    if globals.help {
        return Ok((globals, Invocation::HelpOn(command)));
    }

    let required = command.args.iter().filter(|(_, required)| *required);
    if let Some((missing, _)) = required.into_iter().nth(parsed.args.len()) {
        let message = format!("`maykr {}` needs <{missing}>", command.name());
        return Err(Usage::of(command, message));
    }
    if let Some(extra) = parsed.args.get(command.args.len())
        && !command.takes_a_command()
    {
        if command.path == secret::SET {
            // This may be the value.
            return Err(Usage::of(command, secret::FROM_A_PIPE));
        }
        let message = format!("unexpected argument {extra:?} for `{}`", command.name());
        let quote = "Quote a text of more than one word".to_owned();
        let usage = format!("usage: {}", command.usage());
        return Err(Usage::new(message, [usage, quote]));
    }
    Ok((globals, Invocation::Run(command, parsed)))
}

/// Whether a command line names this command, be the rest of it right or
/// wrong: its words are the first behind the flags every command takes.
pub fn names(args: &[String], path: &[&str]) -> bool {
    let mut at = 0;
    while let Some(arg) = args.get(at).filter(|arg| is_flag(arg)) {
        at += 1;
        // The value of a flag that stands apart from it is no word.
        let takes_one = |name| GLOBAL.iter().any(|f| f.name == name && f.value.is_some());
        if split(arg).is_some_and(|(name, value)| value.is_none() && takes_one(name)) {
            at += 1;
        }
    }
    let words = args.iter().skip(at).map(String::as_str);
    words.take(path.len()).eq(path.iter().copied())
}

fn top_help() -> [String; 1] {
    ["valid flags before a command: --json, --project <key>, --help, --version".to_owned()]
}
