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
//!
//! How the files of a host are owned is as with the first adapter
//! (`docs/build/held.md`):
//!
//! - `config.toml` is merged key by key: a managed key is written, a
//!   fleeting key is written only where it is missing, everything else stays
//!   as it is, byte for byte (`toml_text`). The program, vega 1.0 and a
//!   person write into it too. The profile says who holds which key
//!   (`Profile::held`), and until it does nothing at all is written there.
//! - vega 1.0 has a lock for the file, and the daemon takes the same one.
//!   The program takes none: what it writes meanwhile is seen, and the
//!   change is worked out again (`maykr_harness_files::host::rewrite`).
//! - `AGENTS.md` is owned whole, once a text for the host is declared
//!   (`Profile::host_text`).
//! - What is trusted is in the same file and is no setting (`trust`).

use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, May};
use maykr_core::harness_config::{
    Applied, ConfigError, Differs, Drift, Host, Key, Leak, Profile, Setting, Table, Value,
};
use maykr_harness_files::host::{
    From, Lock, not_written, refused, rewrite, set_up, unreadable, with_suffix,
};
use maykr_harness_files::instructions;

use crate::toml_text::{self, Change, printed, same, table_of};
use crate::{CodexHarness, absolute};

/// The directory of the program in the home of its user.
pub const DIR: &str = ".codex";

pub fn settings_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("config.toml")
}

/// What the program reads in every session of the user.
pub fn instructions_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("AGENTS.md")
}

/// What it reads in the place of that one, when there is something in it.
fn override_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("AGENTS.override.md")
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

/// The `PATH` of the commands of a Session.
const PATH_OF_THE_COMMANDS: &str = "shell_environment_policy.set.PATH";

/// The option that takes every check away (yolo). The help knows it by this
/// name alone.
const YOLO: &str = "--dangerously-bypass-approvals-and-sandbox";

/// The name of the permission profile a Session runs with, new for every
/// start. The plain read-only sandbox (`--sandbox read-only`) closes the
/// socket of the daemon (seen by vega 1.0); a profile with a name can leave
/// the network open. A trusted repository may add entries to any profile it
/// can name, and those would stay beside ours: so it cannot know the name.
/// The daemon draws the number (`Ask::salt`) so that nobody can guess it.
fn sandbox(ask: &Ask) -> String {
    format!("maykr-{:032x}", ask.salt)
}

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
         shell_environment_policy.set, which may give the commands another value of any variable \
         but PATH",
    ),
    (
        "~/.codex/.env",
        "the program sets the variables in it over its own before it does anything else, \
         MAYKR_TOKEN_FILE too. The commands of the session have the PATH of the plan all the same; \
         what the program runs by itself has the one of that file. Names that begin with CODEX_ \
         are left out",
    ),
    (
        "~/.codex/rules",
        "a rule of the Arena user may let a command out of the sandbox without a question",
    ),
    (
        "the .codex directory of a trusted repository",
        "its config.toml is read below the options of the session. It may start MCP servers, \
         which run outside the sandbox, instruct the model, and give the commands another value \
         of any variable but PATH (shell_environment_policy.set). A file in its rules may let a \
         command out of the sandbox without a question",
    ),
    (
        "the network and the sockets of the Arena user",
        "the sandbox opens the socket of the daemon only with the whole network. So a command of \
         a role without the web may fetch from it, and reaches whatever listens for the Arena \
         user on this host: what that does runs outside the sandbox",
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
    let none = Value::Array(Vec::new());
    // The program refuses its two lists of variables beside this table.
    let filters = declared(&key("shell_environment_policy.filters"));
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
        // An empty list takes the place of a list of the user's, and of the
        // table that says the same.
        ("shell_environment_policy.exclude", none.clone()),
        ("shell_environment_policy.include_only", none.clone()),
        // The program puts directories of its own before those of its PATH,
        // and a file of the user (`.env`) or a repository may give another
        // one. This is laid over all of them.
        (PATH_OF_THE_COMMANDS, Value::from(path(harness)?)),
        // No program of the user's is told at the end of a turn.
        ("notify", none),
        // Else a model may answer the questions meant for the person.
        ("approvals_reviewer", Value::from("user")),
        (
            "web_search",
            Value::from(if web { "live" } else { "disabled" }),
        ),
        ("check_for_update_on_startup", no),
    ] {
        let key = key(name);
        let one_of_the_lists = name.ends_with(".exclude") || name.ends_with(".include_only");
        if !declared(&key) && !(filters && one_of_the_lists) {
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
    if ask.as_slayer {
        // Its sandbox reaches the daemon, and it asks about a command that
        // wants out of the sandbox: one of the CLI does not.
        return Err(refused(
            "without yolo it asks about no command of maykr, and in this session each one has the \
             rights of the Slayer: open it with yolo on, or on another harness"
                .to_owned(),
        ));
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
        let sandbox = sandbox(ask);
        let name = key(&format!("permissions.{sandbox}"));
        option(
            &mut words,
            &key("default_permissions"),
            &Value::from(sandbox),
        )?;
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

/// A value for a report. A table or a list is not shown: it may hold what
/// nobody declared, a login among it.
fn shown(value: &Value) -> String {
    match value {
        Value::Table(table) => format!("a table of {}", table.len()),
        Value::Array(items) => format!("a list of {}", items.len()),
        scalar => printed(scalar),
    }
}

/// How the settings of a host stand against the profile.
#[derive(Default)]
struct Merge {
    changes: Vec<Change>,
    drift: Vec<(String, Differs)>,
    set: Vec<String>,
    defaulted: Vec<String>,
}

/// What it takes to lay the keys of the profile over what the file holds,
/// but for those that somebody else holds.
fn merge(file: &Path, found: &Table, profile: &Profile) -> Result<Merge, ConfigError> {
    let mut merge = Merge::default();
    for (key, setting) in profile.host_settings() {
        // A secret is not looked at.
        let Some(wanted) = setting.value() else {
            continue;
        };
        let there = toml_text::at(found, key.names())
            .map_err(|why| unreadable(file, format!("{key} cannot be set: {why}")))?;
        let managed = matches!(setting, Setting::Managed(_));
        let how = match there {
            None => Differs::Missing,
            Some(there) if managed && !same(there, wanted) => Differs::Changed {
                wanted: shown(wanted),
                found: shown(there),
            },
            // It is as declared, or a fleeting key has the value the user
            // gave it.
            Some(_) => continue,
        };
        merge.drift.push((key.to_string(), how));
        let list = if managed {
            &mut merge.set
        } else {
            &mut merge.defaulted
        };
        list.push(key.to_string());
        merge.changes.push(Change {
            path: key.names().to_vec(),
            value: wanted.clone(),
        });
    }
    Ok(merge)
}

/// The keys of a file that nobody has a word on, outermost first: a table
/// is looked into only where a key that somebody knows lies in it.
fn strays(found: &Table, known: &[&[String]], above: &[String], out: &mut Vec<String>) {
    for (name, value) in found {
        let path: Vec<String> = above.iter().chain([name]).cloned().collect();
        if known.iter().any(|key| path.starts_with(key)) {
            continue;
        }
        match value {
            Value::Table(inner) if known.iter().any(|key| key.starts_with(&path)) => {
                strays(inner, known, &path, out);
            }
            // Something else may stand where the table would be: that is
            // nobody's either.
            _ => out.push(path.join(".")),
        }
    }
}

/// The keys the settings hold that no layer declares and nobody is said to
/// hold, in their order.
fn undeclared(found: &Table, profile: &Profile) -> Vec<String> {
    let trust = ["projects".to_owned()];
    let declared = profile.settings().map(|(key, _)| key);
    let held = profile.held().into_iter().flatten().map(|(key, _)| key);
    let mut known: Vec<&[String]> = declared.chain(held).map(Key::names).collect();
    // The daemon, the program and a person write there, each its own entry.
    known.push(&trust);
    let mut out = Vec::new();
    strays(found, &known, &[], &mut out);
    out.sort();
    out
}

/// What of a host differs from the profile. Nothing is written, there or
/// here.
pub(crate) fn drift(
    from: From<'_>,
    profile: &Profile,
    host: &Host,
) -> Result<Vec<Drift>, ConfigError> {
    no_trust(profile)?;
    set_up(from, &host.home.join(DIR))?;
    let file = settings_file(host);
    let found = table_in(&file, from.text(&file)?.as_deref())?;
    let mut rows = merge(&file, &found, profile)?.drift;
    let strays = undeclared(&found, profile).into_iter();
    rows.extend(strays.map(|key| (key, Differs::Undeclared)));
    let mut all: Vec<Drift> = (rows.into_iter())
        .map(|(key, how)| Drift {
            file: file.clone(),
            key,
            how,
        })
        .collect();
    let text = profile.host_text();
    all.extend(instructions::drift(from, &instructions_file(host), text)?);
    // The declared text would reach no session.
    let other = override_file(host);
    if text.is_some() && (from.text(&other)?).is_some_and(|text| !text.trim().is_empty()) {
        all.push(Drift {
            file: other,
            key: "instructions".to_owned(),
            how: Differs::Undeclared,
        });
    }
    Ok(all)
}

/// The text of the settings after the keys of the profile were laid over
/// what it holds, and what that changed.
fn lay(file: &Path, text: Option<&str>, profile: &Profile) -> Result<(String, Merge), ConfigError> {
    let merge = merge(file, &table_in(file, text)?, profile)?;
    let new = toml_text::set(text.unwrap_or_default(), &merge.changes);
    let unsafe_to = |why| unreadable(file, format!("it cannot be written into safely: {why}"));
    Ok((new.map_err(unsafe_to)?, merge))
}

pub(crate) fn apply(profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
    no_trust(profile)?;
    set_up(From::Here, &host.home.join(DIR))?;
    // Everything is read before anything is written: settings that cannot be
    // read or written into stop the whole of it, and so does a lock that
    // cannot be had.
    let file = settings_file(host);
    let text = From::Here.text(&file)?;
    let found = merge(&file, &table_in(&file, text.as_deref())?, profile)?;
    let may_write = profile.held().is_some();
    let differs = !found.changes.is_empty();
    let _lock = if may_write && differs {
        lay(&file, text.as_deref(), profile)?;
        Some(lock(&file)?)
    } else {
        None
    };

    // The text goes first: it can still be refused, when what it replaces
    // cannot be kept.
    let written = instructions::apply(&instructions_file(host), profile.host_text())?;
    let mut applied = Applied {
        written: Vec::from_iter(written),
        ..Applied::default()
    };
    if !may_write {
        // Nobody has said who else writes there, so any of these keys may
        // be somebody else's.
        applied.left = found.set.into_iter().chain(found.defaulted).collect();
        applied.left.sort();
    } else if differs {
        // The program knows no lock: the keys are laid over what is there
        // now.
        let merged = rewrite(&file, true, |text| {
            let (new, merge) = lay(&file, text, profile)?;
            Ok((Some(new), merge))
        })?;
        if !merged.changes.is_empty() {
            applied.written.push(file);
            applied.set = merged.set;
            applied.defaulted = merged.defaulted;
        }
    }
    Ok(applied)
}
