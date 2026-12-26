//! What the daemon asks of a `codex` before it starts a session with it.
//! A person puts the program on a host; nothing here installs it.
//!
//! Read from the source of codex 0.180.0 (`cli/src/main.rs`,
//! `cli/src/login.rs`, `arg0/src/lib.rs`), not from memory:
//!
//! - `codex <options> debug prompt-input -- <message>` reads its options and
//!   its settings as a start does, prints what a model would be sent, and
//!   ends. An option or a key it does not know ends it with an error. It
//!   needs neither a login nor a network.
//! - `codex debug models --bundled` prints the models this release knows,
//!   and for each the one that takes its place, if there is one.
//! - `codex login status` says by its exit code whether there is a login.
//!   What it writes may show a part of a key.
//! - Every call makes a directory with helpers in `CODEX_HOME` before it
//!   reads a word, `--version` too.
//!
//! So a new version of the program that lost an option of ours is noticed
//! when it is checked, and not when a session does not start. What the check
//! does not cover: a login, a call of a model, the sandbox around a command,
//! and `codex resume`, whose options are the same ones. That is the real
//! test, run by a person (`tests/real.rs`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use maykr_core::guard::GuardCall;
use maykr_core::harness::{Ask, Conversation, May};
use maykr_core::harness_config::Profile;
use maykr_core::{Call, CheckReport, Harness, Ran, SummonId, Tier, ToolVersion};
use maykr_daemon::tools::{Minimum, Recipe, Site};
use serde_json::Value as Json;

use crate::CodexHarness;

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "codex";

/// The oldest version a session is started with: the one this adapter was
/// written from. Of older ones only this is known: from 0.163.0 on the
/// program says by itself whether it works, waits or is done.
pub const OLDEST: Minimum = Minimum {
    version: "0.180.0",
    needed_for: "the options a session is started with, which were read from that version",
};

/// Runs a program with a home of its own, which goes when it is done. The
/// exit code is that of the program. It makes no helpers in a home below the
/// directory for temporary files, and warns about it each time. So it is
/// told that this directory is another one.
const AWAY: &str = r#"set -eu
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$home/.codex" "$home/tmp"
cd "$home"
HOME=$home CODEX_HOME=$home/.codex TMPDIR=$home/tmp "$@""#;

fn away<S: AsRef<str>>(program: &str, words: &[S]) -> Call {
    let words = words.iter().map(AsRef::as_ref);
    let all: Vec<&str> = std::iter::once(program).chain(words).collect();
    Call::sh(AWAY, &all)
}

/// What the program said when it refused, in one short line: from the error
/// on, since a warning may stand before it.
fn words_of(ran: &Ran) -> String {
    let lines = ran.stderr.lines().map(str::trim);
    let error = lines.skip_while(|line| !line.to_lowercase().starts_with("error"));
    let error: Vec<&str> = error.filter(|line| !line.is_empty()).collect();
    let words = if error.is_empty() {
        ran.said()
    } else {
        error.join(" ")
    };
    words.chars().take(400).collect()
}

/// Why a check did not pass.
enum Failed {
    /// The program answered, or what it is asked could not be made up.
    Said(String),
    /// It gave no answer. The next call would wait as long.
    Silent(String),
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Self::Said(why)
    }
}

/// Runs the program away from the home of the user, and gives what it wrote.
fn ask_it<S: AsRef<str>>(site: &Site, program: &str, words: &[S]) -> Result<String, Failed> {
    let ran = site.run(&away(program, words));
    let ran = ran.map_err(|error| Failed::Silent(error.to_string()))?;
    if ran.ok() {
        return Ok(ran.stdout);
    }
    let code = ran.code;
    let code = code.map_or_else(|| "a signal".to_owned(), |code| format!("exit code {code}"));
    Err(format!("it ends with {code}: {}", words_of(&ran)).into())
}

/// The roles there are, as far as the command line tells them apart. Whether
/// a role asks and whether it has the web is tried for each.
const ROLES: &[(&str, &[May], bool)] = &[
    ("that may nothing", &[], false),
    ("that reads", &[May::Read], false),
    ("that writes", &[May::Read, May::Write], false),
    (
        "that runs commands",
        &[May::Read, May::Write, May::Shell],
        false,
    ),
    ("whose checks are off", &[], true),
];

/// The message of a check. It looks like an option, and must not be one.
const MESSAGE: &str = "--maykr-tries-its-command-line";

/// What the daemon needs to know to check a version of the program: the
/// settings every session is given with it.
#[derive(Debug, Clone)]
pub struct CodexRelease {
    profile: Profile,
}

impl CodexRelease {
    /// With the global layer of the configuration. What a Project or a role
    /// lays over it is not tried.
    pub fn new(profile: &Profile) -> Self {
        Self {
            profile: profile.clone(),
        }
    }

    /// The model of each tier, when the profile names them.
    fn models(&self) -> Result<Vec<(Tier, String)>, String> {
        let models = self.profile.models().map_err(|left_out| {
            let left_out: Vec<String> = left_out.iter().map(Tier::to_string).collect();
            format!("the profile names no model for {}", left_out.join(" and "))
        })?;
        let all = Tier::ALL.iter().copied();
        Ok(models.map_or_else(Vec::new, |models| {
            all.map(|tier| (tier, models.of(tier).to_owned())).collect()
        }))
    }

    /// The options a session of such a role is started with.
    fn options(
        &self,
        program: &str,
        may: &[May],
        asks: bool,
        yolo: bool,
    ) -> Result<Vec<String>, String> {
        let brief: SummonId = "1:check:check@maykr/maykr-1".parse().expect("a summon id");
        let model = self
            .models()
            .ok()
            .and_then(|models| models.first().cloned());
        let ask = Ask {
            role: brief.seat().role.clone(),
            seat: brief.seat().clone(),
            bead: "maykr-1".parse().expect("a bead id"),
            brief,
            prompt: String::new(),
            opening: String::new(),
            may: may.to_vec(),
            asks,
            as_slayer: false,
            yolo,
            // Nothing of it is in a command yet, and no session is started.
            guard: GuardCall {
                command: Vec::new(),
            },
            model: model.map(|(_, model)| model),
            conversation: Conversation::Fresh,
            profile: self.profile.clone(),
            session_dir: "/usr/share".into(),
            work_dir: "/usr/share".into(),
            salt: 0,
        };
        let harness = CodexHarness {
            program: PathBuf::from(program),
            path: vec!["/usr/bin".into()],
        };
        let command = harness
            .plan(&ask)
            .map_err(|error| error.to_string())?
            .command;
        let options = command.into_iter().skip(1);
        Ok(options.take_while(|word| word != "--").collect())
    }

    /// Tries every command line such a role can give.
    fn starts(&self, site: &Site, program: &str, may: &[May], yolo: bool) -> Result<(), Failed> {
        let mut tried = BTreeSet::new();
        for (asks, web) in [(false, false), (false, true), (true, false), (true, true)] {
            let web: &[May] = if web { &[May::Web] } else { &[] };
            let mut words = self.options(program, &[may, web].concat(), asks, yolo)?;
            words.extend(["debug", "prompt-input", "--", MESSAGE].map(str::to_owned));
            if tried.contains(&words) {
                continue;
            }
            if !ask_it(site, program, &words)?.contains(MESSAGE) {
                let why = "the message is not in what a model would be sent";
                return Err(why.to_owned().into());
            }
            tried.insert(words);
        }
        Ok(())
    }

    /// The program asks at every start whether to go over to a newer model,
    /// when it knows one that takes the place of the chosen one. No option
    /// prevents that, and a session would wait for the answer.
    fn successors(&self, site: &Site, program: &str) -> Result<(), Failed> {
        let said = ask_it(site, program, &["debug", "models", "--bundled"])?;
        let known = known_models(&said);
        let known = known.ok_or_else(|| "its list of models cannot be read".to_owned())?;
        let mut newer = Vec::new();
        for (tier, model) in self.models()? {
            let next = known.iter().find(|(name, _)| *name == model);
            if let Some((_, Some(next))) = next {
                newer.push(format!("{next} takes the place of {model} ({tier})"));
            }
        }
        if newer.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{}: every session would ask whether to go over to it. Name the newer one in the \
             table [tiers] of the profile",
            newer.join(", ")
        )
        .into())
    }
}

/// The models the program knows, each with the one that takes its place.
fn known_models(said: &str) -> Option<Vec<(String, Option<String>)>> {
    let said: Json = serde_json::from_str(said).ok()?;
    let model = |one: &Json| {
        let next = one["upgrade"]["model"].as_str().map(str::to_owned);
        Some((one["slug"].as_str()?.to_owned(), next))
    };
    said["models"].as_array()?.iter().map(model).collect()
}

impl Recipe for CodexRelease {
    fn binary(&self) -> &str {
        "codex"
    }

    fn minimum(&self) -> Option<Minimum> {
        Some(OLDEST)
    }

    fn version_call(&self, binary: &str) -> Call {
        away(binary, &["--version"])
    }

    /// It writes `codex-cli 0.180.0`.
    fn read_version(&self, said: &str) -> Option<String> {
        let version = said.lines().next()?.strip_prefix("codex-cli ")?.trim();
        (!version.is_empty()).then(|| version.to_owned())
    }

    /// Two things beside the version: it takes every command line a role can
    /// give, and it would ask no session about a newer model.
    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let mut silent = false;
        let mut case = |name: &str, ask: &dyn Fn() -> Result<(), Failed>| {
            let answer = if silent {
                Err("not tried: the program gave no answer before".to_owned())
            } else {
                ask().map_err(|failed| match failed {
                    Failed::Said(why) => why,
                    Failed::Silent(why) => {
                        silent = true;
                        why
                    }
                })
            };
            report.case(name, answer);
        };
        for (role, may, yolo) in ROLES {
            let name = format!("it takes the options of a role {role}");
            case(&name, &|| self.starts(site, binary, may, *yolo));
        }
        case("it knows no newer model for a tier", &|| {
            self.successors(site, binary)
        });
        report
    }
}

/// Asks the program whether the user of the Arena is logged in. It is asked
/// in the home of that user. What it writes goes nowhere: it may show a part
/// of a key.
pub fn login_call(program: &str) -> Call {
    Call::sh(r#"exec "$1" login status > /dev/null 2>&1"#, &[program])
}

/// What it answered. It says "no" as well when it cannot read its settings.
pub fn logged_in(ran: &Ran) -> Result<bool, String> {
    match ran.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        code => Err(format!(
            "whether there is a login cannot be told: the program ended with {code:?}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_models_is_read_whole_or_not_at_all() {
        let said = r#"{"models": [{"slug": "a", "upgrade": null, "more": 1}, {"slug": "b"},
            {"slug": "c", "upgrade": {"model": "a", "migration_markdown": "x"}}]}"#;
        let known = [("a", None), ("b", None), ("c", Some("a"))]
            .map(|(model, next)| (model.to_owned(), next.map(str::to_owned)));
        assert_eq!(known_models(said).unwrap(), known);
        for other in [
            "",
            "x",
            "[]",
            "{}",
            r#"{"models": [{}]}"#,
            r#"{"models": {}}"#,
        ] {
            assert_eq!(known_models(other), None, "{other}");
        }
    }

    /// A profile that names a model for some tiers alone is refused by the
    /// daemon before it starts a session. The check says so as well, and a
    /// profile that names none is fine.
    #[test]
    fn a_profile_names_a_model_for_every_tier_or_for_none() {
        let models = |text: &str| CodexRelease::new(&Profile::parse(text).unwrap()).models();
        assert_eq!(models(""), Ok(Vec::new()));
        let said = models("[tiers]\nflagship = \"a\"\n").unwrap_err();
        assert!(said.contains("balanced and budget"), "{said}");
    }
}
