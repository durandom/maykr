//! `maykr onboard`: a Project the factory does not know yet, proposed from
//! the checkout the command is run in.
//!
//! Without `--apply` it asks the daemon nothing and writes nothing: it
//! shows what would be declared, what is still missing, and the command
//! line that declares exactly that. With `--apply` the daemon writes the
//! declaration down, each file only where none is, and adds the Project.
//!
//! One part is never guessed: the check. Which command must pass before
//! work lands is chosen with the Slayer; the checkout only says where to
//! look. Nor are old beads taken along unasked: where the checkout has an
//! old store, the preview says so.

use maykr_api::{Declaration, Part, Verb};
use maykr_client::Env;
use maykr_client::checkout::Checkout;
use maykr_core::checkout::{NoKey, OldStore, Remote, key_for, repository_of};
use maykr_core::{ProjectKey, Repository};

use crate::Plan;
use crate::adopt::{ADOPT_FROM, Old, Source, shell};
use crate::args::Parsed;
use crate::toon::Toon;

/// The word of the command.
pub const WORD: &str = "onboard";

/// The flag that names a file with old beads.
pub const ADOPT: &str = "adopt";

/// How long a check may take unless the Slayer says otherwise, in seconds.
pub const DEFAULT_TIME_LIMIT: u64 = 1800;

/// The shell a check is run by: it is given as one command line.
const SHELL: [&str; 2] = ["/bin/sh", "-c"];

/// What would be declared, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Proposal {
    key: Option<ProjectKey>,
    /// A name that was found and is no key, for the one who must name one.
    no_key: Option<String>,
    remote: Option<String>,
    base: Option<String>,
    repository: Option<Repository>,
    check: Option<String>,
    time_limit: u64,
    signs: Vec<String>,
    /// The old beads that come along.
    old: Option<Old>,
    /// How the file with them is made, where the checkout has an old store
    /// and none come along.
    how: Option<&'static str>,
    /// The old store the look found, with what its files say.
    old_store: Option<OldStore>,
    /// The remotes of the checkout, where it has several and none is named.
    offered: Vec<Remote>,
}

/// The key of the Project a checkout belongs to, as far as the checkout
/// says: what `maykr onboard` proposed for it.
pub fn key_of(checkout: &Checkout) -> Option<ProjectKey> {
    checkout.key().ok()
}

impl Proposal {
    fn new(parsed: &Parsed, env: &Env) -> Result<Self, String> {
        let checkout = env.checkout();
        // `origin` is proposed, and where none is called so, the first.
        let proposed = checkout.and_then(Checkout::remote);
        let named = parsed.opt("remote");
        let remote = named.or_else(|| proposed.map(|remote| remote.url.as_str()));
        let known = checkout.and_then(|checkout| checkout.base.as_deref());
        let base = parsed.opt("base").or(known);
        let old_store = checkout.and_then(|checkout| checkout.old.clone());
        let (key, no_key) = match parsed.typed_opt::<ProjectKey>("key")? {
            Some(key) => (Some(key), None),
            None => {
                let directory = checkout.and_then(|checkout| checkout.name.as_deref());
                let prefix = old_store.as_ref().and_then(|old| old.prefix.as_deref());
                match key_for(remote, directory, prefix) {
                    Ok(key) => (Some(key), None),
                    Err(NoKey { name }) => (None, name),
                }
            }
        };
        let offered = match (named, checkout) {
            (None, Some(checkout)) if checkout.remotes.len() > 1 => checkout.remotes.clone(),
            _ => Vec::new(),
        };
        let time_limit = match parsed.opt("time-limit") {
            Some(text) => parsed.number(text, "--time-limit")?,
            None => DEFAULT_TIME_LIMIT,
        };
        let check = parsed.opt("check").map(str::trim);
        let source = Source::of(parsed, parsed.opt(ADOPT), ADOPT_FROM)?;
        let old = source.map(|source| Old::read(env, source)).transpose()?;
        let there = |here: bool| here || old_store.is_some();
        let unasked = env.old_store();
        let unasked = unasked.filter(|store| there(store.here) && old.is_none());
        Ok(Self {
            key,
            no_key,
            repository: remote.and_then(repository_of),
            remote: remote.map(str::to_owned),
            base: base.map(str::to_owned),
            check: check.filter(|line| !line.is_empty()).map(str::to_owned),
            time_limit,
            signs: checkout.map(|c| c.signs.clone()).unwrap_or_default(),
            old,
            how: unasked.map(|store| store.how),
            old_store,
            offered,
        })
    }

    /// What is not known yet, in the words of the flags that name it.
    fn missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.key.is_none() {
            missing.push("key");
        }
        if self.remote.is_none() {
            missing.push("remote");
        }
        if self.check.is_none() {
            missing.push("check");
        }
        missing
    }

    /// The command line that declares exactly this, every part named.
    fn command(&self) -> String {
        let flag = |name: &str, value: &str| format!(" --{name} {}", shell(value));
        let mut line = format!("maykr {WORD}");
        if let Some(key) = &self.key {
            line.push_str(&flag("key", key.as_str()));
        }
        if let Some(remote) = &self.remote {
            line.push_str(&flag("remote", remote));
        }
        if let Some(base) = &self.base {
            line.push_str(&flag("base", base));
        }
        match &self.check {
            Some(check) => line.push_str(&flag("check", check)),
            None => line.push_str(" --check \"<command>\""),
        }
        if self.time_limit != DEFAULT_TIME_LIMIT {
            line.push_str(&flag("time-limit", &self.time_limit.to_string()));
        }
        if let Some(old) = &self.old {
            line.push(' ');
            line.push_str(&old.source.flags(ADOPT, ADOPT_FROM));
        }
        line.push_str(" --apply");
        line
    }

    /// What there is to decide before the Project is there, when the old ids
    /// begin with something else than its key.
    fn other_beginning(&self) -> Option<String> {
        let key = self.key.as_ref()?;
        let old = self.old.as_ref()?.beginning()?;
        if old == key.as_str() {
            return None;
        }
        let other = match old.parse::<ProjectKey>() {
            Ok(old) => format!(
                "Ask the Slayer before any `--apply` which key it shall be: `--key {old}` in this \
                 line makes old and new alike. An onboarding session goes on with it, and is still \
                 closed by the key it was opened with"
            ),
            Err(_) => {
                "That is no key a Project can have: tell the Slayer before any `--apply`".to_owned()
            }
        };
        Some(format!(
            "The old ids begin with `{old}-` and stay as they are, and the key is `{key}`: new \
             beads get `{key}-`. {other}"
        ))
    }

    /// What to do next, most pressing first.
    fn help(&self) -> Vec<String> {
        let mut help = Vec::new();
        help.extend(self.other_beginning());
        if self.remote.is_none() {
            help.push(
                "Run it in the checkout of the Project, or name where its repository is with \
                 `--remote <address>`"
                    .to_owned(),
            );
        }
        if self.key.is_none() {
            let why = match &self.no_key {
                Some(name) => format!("{name:?} is no key: name one"),
                None => "Name the key".to_owned(),
            };
            help.push(format!(
                "{why} with `--key <key>`, short and in lowercase: the beads of the Project \
                 are numbered `<key>-1`, `<key>-2`"
            ));
        }
        if self.check.is_none() {
            let found = if self.signs.is_empty() {
                String::new()
            } else {
                format!(" (look at: {})", self.signs.join(", "))
            };
            help.push(format!(
                "Choose the check with the Slayer: the one command that must pass before work \
                 lands, run by /bin/sh in a clean tree{found}"
            ));
        }
        if let Some(remote) = self
            .offered
            .iter()
            .find(|remote| Some(&remote.url) == self.remote.as_ref())
        {
            let others = self.offered.iter().filter(|other| *other != remote);
            let others: Vec<String> = others
                .map(|other| format!("{} {}", other.name, other.url))
                .collect();
            help.push(format!(
                "This checkout has {} remotes, and `{}` is proposed. For another name its \
                 address with `--remote`: {}",
                self.offered.len(),
                remote.name,
                others.join(", ")
            ));
        }
        if let Some(how) = self.how {
            // Where the look found it, its directory is the one to name.
            let (found, dir) = match &self.old_store {
                None => (String::new(), ".".to_owned()),
                Some(old) => {
                    let dir = old.dir.display().to_string();
                    (format!(" in {dir}{}", old.says()), shell(&dir))
                }
            };
            help.push(format!(
                "This checkout has an old store{found}. Ask the Slayer whether its beads come \
                 along: then add `--{ADOPT_FROM} {dir}`, or `--{ADOPT} <file>`. {how}"
            ));
        }
        help.extend(self.old.iter().flat_map(Old::to_know));
        if self.missing().is_empty() {
            help.push(format!(
                "Show this to the Slayer. On their yes run `{}`",
                self.command()
            ));
        } else {
            help.push(format!("Then run `{}`", self.command()));
        }
        help.push(
            "Run `maykr guide onboard` for the whole way, from here to the first bead".to_owned(),
        );
        help
    }

    /// The preview: what would be declared, and what to do next.
    fn show(&self, json: bool) -> String {
        let missing = self.missing();
        let help = self.help();
        let key = self.key.as_ref().map(ProjectKey::as_str);
        let repository = self.repository.as_ref().map(ToString::to_string);
        if json {
            let mut line = serde_json::json!({
                "type": "onboard_preview",
                "project": key,
                "remote": self.remote,
                "base": self.base,
                "repository": repository,
                "check": self.check,
                "time_limit": self.time_limit,
                "signs": self.signs,
                "missing": missing,
                "help": help,
            });
            if let Some(old) = &self.old {
                line["adopt"] = old.json();
            }
            if let Some(old) = &self.old_store {
                line["old_store"] = serde_json::json!(old);
            }
            return format!("{line}\n");
        }
        let mut out = Toon::new();
        out.plain(0, "onboard", "preview, nothing is written yet");
        out.maybe(0, "project", key);
        out.maybe(0, "remote", self.remote.as_deref());
        match &self.base {
            Some(base) => out.text(0, "base", base),
            None => out.plain(0, "base", "main (the daemon's default)"),
        };
        out.maybe(0, "repository", repository);
        out.maybe(0, "check", self.check.as_deref());
        out.plain(0, "time_limit", format!("{} s", self.time_limit));
        if let Some(old) = &self.old {
            old.show(&mut out);
        }
        if let Some(old) = &self.old_store {
            let prefix = old
                .prefix
                .as_ref()
                .map(|prefix| format!(", ids begin with {prefix}"));
            let beads = old
                .beads
                .map(|beads| format!(", {beads} beads in its last export"));
            let says = format!(
                "{}{}{}",
                old.dir.display(),
                prefix.unwrap_or_default(),
                beads.unwrap_or_default()
            );
            out.text(0, "old_store", &says);
        }
        if !self.signs.is_empty() {
            out.list(0, "signs", &self.signs);
        }
        if !missing.is_empty() {
            out.list(0, "missing", &missing);
        }
        out.help(&help);
        out.finish()
    }

    /// The request that declares it, and the ones behind it when many old
    /// beads come along. An error says what is missing.
    fn declare(self) -> Result<Plan, String> {
        let missing = self.missing();
        let (Some(project), Some(remote), Some(check)) = (self.key, self.remote, self.check) else {
            return Err(format!(
                "nothing was declared, {} is missing: run `maykr {WORD}` without --apply to \
                 see what is known",
                missing.join(" and ")
            ));
        };
        let mut command: Vec<String> = SHELL.map(str::to_owned).into();
        command.push(check);
        let declaration = Declaration {
            remote,
            base: self.base,
            repository: self.repository,
            check: command,
            time_limit: self.time_limit,
        };
        let key = project.clone();
        let declare = |backlog, part| Verb::ProjectDeclare {
            project,
            declaration,
            backlog,
            part,
        };
        Ok(match self.old {
            None => Plan::Send(declare(None, Part::All)),
            Some(old) => old.send(key, |backlog, part| declare(Some(backlog), part)),
        })
    }
}

/// What `maykr onboard` comes to, with these flags, in this environment.
/// An error is a command line that cannot be carried out.
pub fn plan(parsed: &Parsed, env: &Env, json: bool) -> Result<Plan, String> {
    let proposal = Proposal::new(parsed, env)?;
    if parsed.has("apply") {
        return proposal.declare();
    }
    Ok(Plan::Show(proposal.show(json)))
}
