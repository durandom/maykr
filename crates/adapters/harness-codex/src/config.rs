//! The configuration of the program: the options of one Session, and what
//! the files of a host say.
//!
//! Read from the source of codex at the tag `rust-v0.180.0`
//! (`utils/cli/src/config_override.rs`, `config/src/`, `core/src/config/`,
//! `codex-home/src/instructions/`) and from its help, not from memory:
//!
//! - `-c <key>=<value>` sets one key for one process and wins over every
//!   file but an administrator's. The key ends at the first `=` and is cut
//!   at every dot, quotes or not; the value is TOML. A table is laid over
//!   the one below it, entry by entry; everything else replaces.
//! - The keys it takes are a fixed list (`utils/cli/src/legacy_fields.rs`),
//!   which no later version adds to. A key that is not in it ends the start
//!   with an error. The help calls the option deprecated and names nothing
//!   in its place that a Session could use.
//! - `--disable <feature>` is `features.<feature>=false`, and is put after
//!   every `-c`: it wins over one of the same name.
//! - `~/.codex/config.toml` holds the settings of a user, and
//!   `~/.codex/AGENTS.md` what they tell every session. An
//!   `AGENTS.override.md` beside it, when it is not empty, is read in its
//!   place.

use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, May};
use maykr_core::harness_config::{ConfigError, Host, Key, Leak, Profile, Table, Value};
use maykr_harness_files::host::{Lock, not_written, refused, unreadable, with_suffix};

use crate::toml_text::{printed, table_of};
use crate::{CodexHarness, absolute};

/// The directory of the program in the home of its user.
pub const DIR: &str = ".codex";

pub fn settings_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("config.toml")
}

/// What the role decides, and so no profile: what runs without a question,
/// who answers one, and whether the web is there.
const OF_THE_ROLE: &[&str] = &[
    "approval_policy",
    "approvals_reviewer",
    "default_permissions",
    "permissions",
    "sandbox_mode",
    "sandbox_workspace_write",
    "web_search",
];

/// Parts of the program that no Session has unless a layer declares the
/// feature. The last four are on by default, and no role file knows them:
/// they would reach past what the role may do.
const OFF: &[&str] = &[
    "plugins",
    "apps",
    "computer_use",
    "browser_use",
    "image_generation",
    "in_app_browser",
];

/// The option that takes every check away (yolo). The help knows it by this
/// name alone.
const YOLO: &str = "--dangerously-bypass-approvals-and-sandbox";

/// The name of the permission profile a Session runs with. The plain
/// read-only sandbox (`--sandbox read-only`) closes the socket of the daemon
/// (seen by vega 1.0); a profile with a name can leave the network open.
const PERMISSIONS: &str = "maykr";

/// What of the host reaches a Session whatever the daemon declares.
const LEAKS: &[(&str, &str)] = &[
    (
        "~/.codex/AGENTS.md",
        "what the Arena user tells every session is read by this one too, or \
         ~/.codex/AGENTS.override.md in its place. No option leaves it out, and a CODEX_HOME of \
         its own would have neither the login nor the transcripts",
    ),
    (
        "~/.codex/config.toml",
        "a setting of the Arena user counts wherever no option of the session says otherwise: \
         mcp_servers, whose programs run outside the sandbox, model_providers, and \
         shell_environment_policy, whose filters may keep a variable from the commands",
    ),
    (
        "~/.codex/rules",
        "a rule of the Arena user may let a command out of the sandbox without a question",
    ),
    (
        "the .codex directory of a trusted repository",
        "its config.toml is read below the options of the session. It may start MCP servers, and \
         what it adds to permissions.maykr widens the sandbox: a table is laid over the other, \
         entry by entry",
    ),
    (
        "~/.zshenv",
        "a zsh reads it for every command, and it may put other directories before the shims, as \
         vega 1.0 does with its own",
    ),
    (
        "managed configuration",
        "the word of an administrator wins over every option or bounds it: \
         /etc/codex/managed_config.toml, /etc/codex/requirements.toml, a device profile, and what \
         the organization of the login sends",
    ),
    (
        "the environment of the mux server",
        "a variable the Arena gives every program reaches the session unless the plan sets the \
         same name: CODEX_HOME, which moves all of the above, or a login",
    ),
];

pub(crate) fn leaks() -> Vec<Leak> {
    let leak = |(what, why): &(&str, &str)| Leak {
        what: (*what).to_owned(),
        why: (*why).to_owned(),
    };
    LEAKS.iter().map(leak).collect()
}

fn key(text: &str) -> Key {
    text.parse().expect("a key")
}

fn table<const N: usize>(entries: [(&str, Value); N]) -> Value {
    let entries = entries.map(|(name, value)| (name.to_owned(), value));
    Value::Table(Table::from_iter(entries))
}

/// Adds the words that set one key.
fn option(words: &mut Vec<String>, key: &Key, value: &Value) -> Result<(), ConfigError> {
    let name = key.to_string();
    if name.contains('=') {
        return Err(refused(format!(
            "{name} cannot be set: the program ends the name of a key at the first ="
        )));
    }
    words.extend(["-c".to_owned(), format!("{name}={}", printed(value))]);
    Ok(())
}

/// Which directories are trusted is no setting of a layer.
fn no_trust(profile: &Profile) -> Result<(), ConfigError> {
    let projects = key("projects");
    if !profile.settings().any(|(key, _)| key.touches(&projects)) {
        return Ok(());
    }
    Err(refused(
        "the profile declares projects, but trust is given to one directory at a time, before a \
         session starts there"
            .to_owned(),
    ))
}

/// How the hooks of a Session are passed: the words for them. This is the
/// only place that knows, so whoever gives a Session a hook changes this
/// function and nothing else. It gets the harness and the whole question,
/// and it may refuse.
///
/// Today no hook runs. With the feature off the program does not ask
/// whether the hooks of the user shall be trusted either, a question that
/// would stop the start. A hook a layer declares would never run: it is
/// refused and not dropped.
fn hooks(_harness: &CodexHarness, ask: &Ask) -> Result<Vec<String>, ConfigError> {
    let about = ["hooks", "features.hooks"].map(key);
    let mut settings = ask.profile.settings().map(|(key, _)| key);
    if let Some(given) = settings.find(|given| about.iter().any(|key| key.touches(given))) {
        return Err(refused(format!(
            "the profile declares {given}, but a session has no hook: they are switched off as a \
             whole. A feature is declared by its own name, features.<name>"
        )));
    }
    Ok(vec!["--disable".to_owned(), "hooks".to_owned()])
}

/// The options of one Session, in the order the program is given them.
pub(crate) fn session(harness: &CodexHarness, ask: &Ask) -> Result<Vec<String>, ConfigError> {
    let profile = &ask.profile;
    let declared = |key: &Key| profile.settings().any(|(other, _)| other.touches(key));
    for name in OF_THE_ROLE {
        let decided = key(name);
        if let Some((given, _)) = profile.settings().find(|(key, _)| key.touches(&decided)) {
            return Err(refused(format!(
                "the profile declares {given}, but {name} is what the role file says: \
                 what the role may do, whether it asks, and whether its checks are off"
            )));
        }
    }
    no_trust(profile)?;
    for (kind, list) in [("skill", profile.skills()), ("plugin", profile.plugins())] {
        if let Some(item) = list.first() {
            return Err(refused(format!(
                "the profile lists the {kind} {item:?}, and the program loads no {kind} for one \
                 session alone"
            )));
        }
    }

    let mut words = hooks(harness, ask)?;
    for feature in OFF {
        // The word wins over every declared value, so it is not said then.
        if !declared(&key(&format!("features.{feature}"))) {
            words.extend(["--disable".to_owned(), (*feature).to_owned()]);
        }
    }
    let web = ask.yolo || ask.may.contains(&May::Web);
    let no = Value::from(false);
    // What a Session has unless a layer declares the key. The two about the
    // role are declared by none.
    for (name, value) in [
        // A login shell reads the files of the user, and those may put
        // other directories before the shims.
        ("allow_login_shell", no.clone()),
        // No AGENTS.md of a repository, and none of the user's skills.
        ("project_doc_max_bytes", Value::from(0)),
        ("skills.include_instructions", no.clone()),
        // The program's own defaults, said all the same: a user may have
        // set others, and then the commands of a session would not know who
        // they are. The names of its variables hold words like TOKEN.
        ("shell_environment_policy.inherit", Value::from("all")),
        (
            "shell_environment_policy.ignore_default_excludes",
            Value::from(true),
        ),
        // No program of the user's is told at the end of a turn.
        ("notify", Value::Array(Vec::new())),
        // Else a model may answer the questions meant for the person.
        ("approvals_reviewer", Value::from("user")),
        (
            "web_search",
            Value::from(if web { "live" } else { "disabled" }),
        ),
        ("check_for_update_on_startup", no),
    ] {
        let key = key(name);
        if !declared(&key) {
            option(&mut words, &key, &value)?;
        }
    }
    for (key, setting) in profile.settings() {
        // A secret has no value, and a Session gets none from the daemon.
        if let Some(value) = setting.value() {
            option(&mut words, key, value)?;
        }
    }
    words.extend(permission(harness, ask)?);
    Ok(words)
}

/// What the role may do, as the program holds it to it: the sandbox of the
/// operating system around every command, and what becomes of a command that
/// wants out of it.
fn permission(harness: &CodexHarness, ask: &Ask) -> Result<Vec<String>, ConfigError> {
    if ask.yolo {
        return Ok(vec![YOLO.to_owned()]);
    }
    let mut words = Vec::new();
    if ask.may.contains(&May::Shell) {
        // Inside a sandbox a worktree cannot commit, since its git
        // directory lies in the main checkout, and no build could write its
        // caches. A role that may run commands runs them as the user does.
        let whole = Value::from("danger-full-access");
        option(&mut words, &key("sandbox_mode"), &whole)?;
    } else {
        let what = if ask.may.contains(&May::Write) {
            ("extends", Value::from(":workspace"))
        } else if ask.may.contains(&May::Read) {
            ("extends", Value::from(":read-only"))
        } else {
            ("filesystem", files_of_a_bare_role(harness, ask)?)
        };
        // The network is on, for the socket of the daemon: the program
        // cannot open the one without the other.
        let network = table([("enabled", Value::from(true))]);
        let permissions = table([what, ("network", network)]);
        let named = Value::from(PERMISSIONS);
        option(&mut words, &key("default_permissions"), &named)?;
        let name = key(&format!("permissions.{PERMISSIONS}"));
        option(&mut words, &name, &permissions)?;
    }
    // Nobody sits at the window as a rule: what the sandbox stops has
    // failed, and the turn goes on. A role that asks waits for the person.
    let policy = if ask.asks { "on-request" } else { "never" };
    option(&mut words, &key("approval_policy"), &Value::from(policy))?;
    Ok(words)
}

/// The files of a role that may nothing but call the CLI: what every
/// program needs to run (`:minimal`), the directory of its session, where
/// its token lies, and the directories of its programs. All to read.
fn files_of_a_bare_role(harness: &CodexHarness, ask: &Ask) -> Result<Value, ConfigError> {
    let mut seen = Table::from_iter([(":minimal".to_owned(), Value::from("read"))]);
    let dirs = harness.path.iter().map(PathBuf::as_path);
    for dir in dirs.chain([&*ask.session_dir]) {
        let dir = absolute(dir)?;
        if dir.contains(['*', '?', '[', ']']) {
            return Err(refused(format!(
                "{dir} cannot be opened to a role that may nothing: the program takes the name \
                 for a pattern"
            )));
        }
        seen.insert(dir, Value::from("read"));
    }
    Ok(Value::Table(seen))
}

/// The `PATH` of a Session.
pub(crate) fn path(harness: &CodexHarness) -> Result<String, ConfigError> {
    let dirs = harness.path.iter().map(|dir| absolute(dir));
    Ok(dirs.collect::<Result<Vec<_>, _>>()?.join(":"))
}

/// The table the settings of a host hold. A file that is not there holds
/// nothing.
pub(crate) fn table_in(file: &Path, text: Option<&str>) -> Result<Table, ConfigError> {
    table_of(text.unwrap_or_default()).map_err(|why| unreadable(file, why))
}

/// The lock vega 1.0 takes on the settings: `config.toml.vega.lock`. An
/// error is about the settings, which are what nobody could write.
pub(crate) fn lock(file: &Path) -> Result<Lock, ConfigError> {
    Lock::take(&with_suffix(file, ".vega")).map_err(|error| match error {
        ConfigError::NotWritten { reason, .. } => not_written(file, reason),
        other => other,
    })
}
