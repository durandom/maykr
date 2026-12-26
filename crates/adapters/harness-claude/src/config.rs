//! The configuration of the program: what one Session reads, and what
//! the files of a host say.
//!
//! Read from https://code.claude.com/docs (settings, settings-reference,
//! memory, cli-reference), not from memory:
//!
//! - A settings file is a JSON object. A key of a profile is a path into
//!   it: `env.DISABLE_AUTOUPDATER` is the member of that name in `env`.
//! - `--settings <file>` adds a settings file for one process and wins
//!   over every file source; `--setting-sources ""` loads none of the
//!   file sources. So the one file of a Session says everything, but for
//!   what `LEAKS` names.
//! - `~/.claude/settings.json` is the settings file of a user, and
//!   `~/.claude/CLAUDE.md` holds what they tell every session.
//! - A few keys are no settings: the program keeps them in its state
//!   file, `~/.claude.json`, beside its login, its bookkeeping and the
//!   trust for directories (`STATE_KEYS`). No file of a Session can set
//!   them.
//!
//! How the files of a host are owned is adapted from vega 1.0
//! (`docs/design/config.md`, "Ownership rules", and
//! `plugins/config/src/merge.rs`):
//!
//! - `settings.json` and the state file are merged key by key: a managed
//!   key is written, a fleeting key is written only where it is missing,
//!   everything else stays as it is, byte for byte. Others write into them
//!   too. The profile says who holds which key (`Profile::held`): such a
//!   key is neither written nor looked at, and until the profile says so
//!   nothing at all is written there.
//! - `CLAUDE.md` is owned whole, once a text for the host is declared
//!   (`Profile::host_text`). The first text it held stays beside it for
//!   good. The instructions of a profile are the Sessions' and not in it.
//! - A file that is not what the program writes is an error and stays
//!   untouched; a file is written in one step, and what it held before
//!   stays beside it as `<file>.maykr-bak`. A link in place of
//!   `settings.json` or the state file stays, and the file it leads to is
//!   written: whoever holds a key there writes it there.
//! - A host whose `~/.claude` is not there has no harness to configure:
//!   nothing is made up.
//!
//! How a file is written that way is shared with the other harnesses
//! (`maykr_harness_files`).

use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, CLI, May};
use maykr_core::harness_config::{
    Applied, ConfigError, Differs, Drift, Host, Key, Leak, Profile, Setting, Value,
};
use maykr_harness_files::host::{
    From, Lock, changed, object_of, refused, rewrite, set_up, text_of, unreadable,
};
use maykr_harness_files::json_text::Change;
use maykr_harness_files::{instructions, shown};
use serde_json::{Map, Value as Json, json};

use crate::trust::{never_ran, state_file};

/// The directory of the program in the home of its user.
pub const DIR: &str = ".claude";

pub fn settings_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("settings.json")
}

pub fn instructions_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("CLAUDE.md")
}

/// The keys the program keeps in its state file and reads from no
/// settings file (settings-reference, "Global config settings").
pub const STATE_KEYS: &[&str] = &[
    "autoConnectIde",
    "autoInstallIdeExtension",
    "claudeInChromeDefaultEnabled",
    "copyFullResponse",
    "copyOnSelect",
    "defaultToAgentsView",
    "diffTool",
    "externalEditorContext",
    "leftArrowOpensAgents",
    "permissionExplainerEnabled",
    "prStatusFooterEnabled",
    "showNotificationPreviews",
    "teammateDefaultModel",
];

fn in_state_file(key: &Key) -> bool {
    STATE_KEYS.contains(&key.names()[0].as_str())
}

/// What the role decides, and so no profile: which tools run without a
/// question, what becomes of the others, and whether the warning about
/// the mode without checks is accepted.
const OF_THE_ROLE: &[&str] = &[
    "permissions.allow",
    "permissions.defaultMode",
    "permissions.denyInsteadOfPrompting",
    "skipDangerousModePermissionPrompt",
];

/// The key that switches every hook off, the guard with them. No profile may
/// say anything about it, for a Session.
const HOOKS_OFF: &str = "disableAllHooks";

/// The variables that, set to `1`, start the program in bare mode and in safe
/// mode. In either it runs no hook, one of the file `--settings` names as
/// little as any other (headless, "Start faster with bare mode";
/// debug-your-config). The plan sets both to `0`, which is off (env-vars,
/// "Variables"), whatever the Arena gives every program, and no profile may
/// say anything about them.
pub(crate) const NO_HOOKS: [&str; 2] = ["CLAUDE_CODE_SIMPLE", "CLAUDE_CODE_SAFE_MODE"];

/// The event of the program before a tool runs.
const BEFORE_A_TOOL: &str = "PreToolUse";

/// The tools that run a command.
const COMMANDS: &str = "Bash|Monitor|PowerShell";

/// How long the program waits for the guard, in seconds: twice as long as
/// the guard takes at most.
const GUARD_PATIENCE: u32 = 10;

/// The hooks of a Session, one entry for each event: the guard, before every
/// command, whatever the role and in yolo too. The words are spawned as they
/// are, without a shell. Unless the hook ends with 0 the command does not
/// run: exit code 2 is a no by itself, and `onFailure` makes one of every
/// other end, of a program that is not there and of one that hangs. Without
/// it the program would go on (hooks, "Block the action when a hook fails").
fn hooks(ask: &Ask) -> Result<[(&'static str, Json); 1], String> {
    let (program, words) = ask.guard.words()?;
    let guard = json!({
        "type": "command",
        "command": program,
        "args": words,
        "timeout": GUARD_PATIENCE,
        "onFailure": "block",
    });
    let entry = json!({ "matcher": COMMANDS, "hooks": [guard] });
    Ok([(BEFORE_A_TOOL, entry)])
}

/// Whether an entry of an event is one as the program reads it: a table with
/// a list of hooks, each of a type, and a matcher that is a text.
fn is_entry(entry: &Json) -> bool {
    let matcher = entry.get("matcher").is_none_or(Json::is_string);
    let hooks = entry.get("hooks").and_then(Json::as_array);
    let typed = |hook: &Json| hook.get("type").is_some_and(Json::is_string);
    matcher && hooks.is_some_and(|hooks| hooks.iter().all(typed))
}

/// Puts the hooks of the daemon before what a layer declares. A value the
/// program does not take can cost the whole file, the guard with it
/// (settings, "Fix a broken settings file"): so what a layer declares has to
/// look like hooks. The other keys of a profile are not looked at that way.
fn put_hooks(settings: &mut Map<String, Json>, ask: &Ask) -> Result<(), String> {
    let declared = settings.get("hooks").and_then(Json::as_object);
    for (event, entries) in declared.into_iter().flatten() {
        let entries = entries.as_array();
        let entries = entries.ok_or_else(|| format!("hooks.{event} is no list"))?;
        if !entries.iter().all(is_entry) {
            return Err(format!(
                "hooks.{event} holds something that is no entry with a list of hooks, each with \
                 its type"
            ));
        }
    }
    for (event, entry) in hooks(ask)? {
        let events = settings.entry("hooks").or_insert_with(|| json!({}));
        let events = events.as_object_mut().ok_or("hooks is no table")?;
        let entries = events.entry(event).or_insert_with(|| json!([]));
        let entries = entries.as_array_mut().ok_or("the event is no list")?;
        entries.insert(0, entry);
    }
    Ok(())
}

/// The mode without checks (yolo), as `--permission-mode` names it. The
/// program calls `--dangerously-skip-permissions` its equivalent.
const YOLO: &str = "bypassPermissions";

/// What a Session has unless a layer declares the key: nothing shared
/// with the Arena user's own use of the program, no update behind the
/// daemon's back, and nothing that asks the person at the window.
fn defaults() -> Vec<(Key, Json)> {
    let key = |text: &str| text.parse().expect("a key");
    vec![
        (key("autoMemoryEnabled"), json!(false)),
        (key("disableClaudeAiConnectors"), json!(true)),
        (key("env.DISABLE_AUTOUPDATER"), json!("1")),
        // No survey about the session.
        (key("feedbackSurveyRate"), json!(0)),
        // With a renderer chosen, the program does not offer the other.
        (key("tui"), json!("default")),
    ]
}

/// What of the host reaches a Session whatever the daemon declares.
const LEAKS: &[(&str, &str)] = &[
    (
        "managed policy settings",
        "the settings of the Arena's administrator win over every other source and cannot be \
         left out: /Library/Application Support/ClaudeCode/managed-settings.json on a Mac, \
         /etc/claude-code/managed-settings.json on Linux, the managed-settings.d beside each, \
         and a device profile. With allowManagedHooksOnly or disableAllHooks there the guard is \
         not asked",
    ),
    (
        "server-managed settings",
        "the organization of the account the Arena user is logged in with may send settings; \
         they are fetched at the start and win like a policy",
    ),
    (
        "~/.claude.json",
        "the state file of the Arena user is read by every session: the login, the trust for \
         directories, and the keys the program keeps there and in no settings file",
    ),
    (
        "the environment of the mux server",
        "a variable the Arena gives every program, a login among them, reaches the session \
         unless the plan sets the same name",
    ),
];

/// The value as JSON. A date has no JSON of its own and becomes its text.
pub fn to_json(value: &Value) -> Json {
    match value {
        Value::String(text) => json!(text),
        Value::Integer(number) => json!(number),
        Value::Float(number) => json!(number),
        Value::Boolean(flag) => json!(flag),
        Value::Datetime(date) => json!(date.to_string()),
        Value::Array(items) => Json::Array(items.iter().map(to_json).collect()),
        Value::Table(table) => {
            let members = table
                .iter()
                .map(|(name, value)| (name.clone(), to_json(value)));
            Json::Object(members.collect())
        }
    }
}

/// The JSON as a value of a profile. `None`: it holds a null or a number
/// no profile can say.
pub fn from_json(json: &Json) -> Option<Value> {
    Some(match json {
        Json::Null => return None,
        Json::Bool(flag) => Value::Boolean(*flag),
        Json::Number(number) => match number.as_i64() {
            Some(whole) => Value::Integer(whole),
            None => Value::Float(number.as_f64()?),
        },
        Json::String(text) => Value::String(text.clone()),
        Json::Array(items) => Value::Array(items.iter().map(from_json).collect::<Option<_>>()?),
        Json::Object(members) => {
            let mut table = toml_table();
            for (name, value) in members {
                table.insert(name.clone(), from_json(value)?);
            }
            Value::Table(table)
        }
    })
}

fn toml_table() -> maykr_core::harness_config::Table {
    maykr_core::harness_config::Table::new()
}

/// What a JSON object holds under a key.
pub fn at<'j>(object: &'j Map<String, Json>, key: &Key) -> Option<&'j Json> {
    let (last, above) = key.names().split_last()?;
    let mut object = object;
    for name in above {
        object = object.get(name)?.as_object()?;
    }
    object.get(last)
}

/// Sets a key, and makes the objects above it that are missing. Gives
/// the name of what stands in the way when something above it is there
/// and no object.
fn put(object: &mut Map<String, Json>, key: &Key, value: Json) -> Result<(), String> {
    let (last, above) = key.names().split_last().expect("a key has a name");
    let mut object = object;
    for (depth, name) in above.iter().enumerate() {
        let inner = object.entry(name.clone()).or_insert_with(|| json!({}));
        let Some(inner) = inner.as_object_mut() else {
            return Err(key.names()[..=depth].join("."));
        };
        object = inner;
    }
    object.insert(last.clone(), value);
    Ok(())
}

/// The settings of one Session and what of the host still reaches it.
pub(crate) fn session(ask: &Ask) -> Result<(Map<String, Json>, Vec<Leak>), ConfigError> {
    let profile = &ask.profile;
    let declared = |key: &Key| profile.settings().any(|(other, _)| other.touches(key));
    for name in OF_THE_ROLE {
        let key: Key = name.parse().expect("a key");
        if let Some((given, _)) = profile.settings().find(|(other, _)| other.touches(&key)) {
            return Err(refused(format!(
                "the profile declares {given}, but {name} is what the role file says: \
                 what the role may do, whether it asks, and whether its checks are off"
            )));
        }
    }
    let hooks_off: Key = HOOKS_OFF.parse().expect("a key");
    if declared(&hooks_off) {
        return Err(refused(format!(
            "the profile declares {HOOKS_OFF}, and the guard is a hook: no session is started \
             without it"
        )));
    }
    let in_env = |name: &str| {
        profile.settings().any(|(key, setting)| {
            let table = setting.value().map(to_json);
            match key.names() {
                [env] if env == "env" => table.is_some_and(|table| table.get(name).is_some()),
                [env, variable, ..] => env == "env" && variable == name,
                _ => false,
            }
        })
    };
    if let Some(name) = NO_HOOKS.iter().find(|name| in_env(name)) {
        return Err(refused(format!(
            "the profile declares env.{name}, which can start the program without hooks, and the \
             guard is a hook: no session is started without it"
        )));
    }
    if let Some(skill) = profile.skills().first() {
        return Err(refused(format!(
            "the profile lists the skill {skill:?}, and the program loads no skill for one \
             session alone: put it into a plugin directory and list that under plugins"
        )));
    }

    let mut settings = Map::new();
    for (key, value) in defaults() {
        if !declared(&key) {
            put(&mut settings, &key, value).expect("the defaults do not touch");
        }
    }
    let mut leaks: Vec<Leak> = LEAKS
        .iter()
        .map(|(what, why)| Leak {
            what: (*what).to_owned(),
            why: (*why).to_owned(),
        })
        .collect();
    for (key, setting) in profile.settings() {
        // A secret has no value, and a Session gets none from the daemon.
        let Some(value) = setting.value() else {
            continue;
        };
        if in_state_file(key) {
            leaks.push(Leak {
                what: format!("{key} in ~/.claude.json"),
                why: "the program keeps this key in the state file all sessions of the Arena \
                      user share: a session has what the host has, not what is declared"
                    .to_owned(),
            });
            continue;
        }
        put(&mut settings, key, to_json(value)).map_err(|inner| {
            refused(format!(
                "{key} cannot be set: {inner} is declared as a value"
            ))
        })?;
    }

    put_hooks(&mut settings, ask)
        .map_err(|why| refused(format!("the guard cannot be asked: {why}")))?;

    // The CLI is every role's. With the rights of the Slayer only what
    // reads a guide goes without a question.
    let cli = if ask.as_slayer {
        format!("{CLI} guide")
    } else {
        CLI.to_owned()
    };
    let mut allow = vec![format!("Bash({cli})"), format!("Bash({cli} *)")];
    for may in &ask.may {
        let tools: &[&str] = match may {
            May::Read => &["Read", "Glob", "Grep"],
            May::Write => &["Edit", "Write", "NotebookEdit"],
            May::Shell => &["Bash"],
            May::Web => &["WebFetch", "WebSearch"],
        };
        allow.extend(tools.iter().map(|&tool| tool.to_owned()));
    }
    let key = |at: usize| OF_THE_ROLE[at].parse().expect("a key");
    let mut role = vec![
        (key(0), json!(allow)),
        // The mode the session has without yolo. The argument wins over
        // it for this one session; where a setting of the Arena's
        // administrator switches yolo off, the session opens in this one.
        (key(1), json!(mode_without_yolo(ask.asks))),
        // Whatever would still open a question is denied, and the turn
        // goes on.
        (key(2), json!(!ask.asks)),
    ];
    if ask.yolo {
        // The program counts this key, in the file `--settings` names, as
        // the acceptance of its warning about the mode: no dialog is
        // shown, and no code answers one. Who accepts is the Slayer: by
        // the decision of 2026-12-24 for yolo, and by the yes to the
        // daemon writing this key. Where a version of the program shows
        // the warning all the same, the Slayer answers it in the opened
        // terminal, at every opening.
        role.push((key(3), json!(true)));
    }
    for (key, value) in role {
        put(&mut settings, &key, value)
            .map_err(|inner| refused(format!("{key} cannot be set: {inner} is no table")))?;
    }
    Ok((settings, leaks))
}

/// Nobody sits at the window as a rule: what the role may not do is
/// denied without a question. A role that asks waits for the person.
const fn mode_without_yolo(asks: bool) -> &'static str {
    if asks { "default" } else { "dontAsk" }
}

/// The mode the argument of the program asks for.
pub(crate) const fn permission_mode(ask: &Ask) -> &'static str {
    if ask.yolo {
        YOLO
    } else {
        mode_without_yolo(ask.asks)
    }
}

/// How one file of a host stands against the profile.
struct Merge {
    /// The file after the merge.
    object: Map<String, Json>,
    /// What makes it of the file before.
    changes: Vec<Change>,
    drift: Vec<(String, Differs)>,
    set: Vec<String>,
    defaulted: Vec<String>,
}

/// Lays the keys of the profile that `mine` picks over what the file
/// holds, but for those that somebody else holds.
fn merge(
    file: &Path,
    found: Map<String, Json>,
    profile: &Profile,
    mine: impl Fn(&Key) -> bool,
) -> Result<Merge, ConfigError> {
    let mut merge = Merge {
        object: found.clone(),
        changes: Vec::new(),
        drift: Vec::new(),
        set: Vec::new(),
        defaulted: Vec::new(),
    };
    let blocked = |key: &Key, inner: String| {
        let why = format!("{key} cannot be set: {inner} is there and is no table");
        unreadable(file, why)
    };
    let change = |key: &Key, value: &Json| Change {
        path: key.names().to_vec(),
        value: value.clone(),
    };
    for (key, setting) in profile.host_settings().filter(|(key, _)| mine(key)) {
        let there = at(&found, key);
        match setting {
            Setting::Managed(wanted) => {
                let wanted = to_json(wanted);
                if there == Some(&wanted) {
                    continue;
                }
                let how = match there {
                    None => Differs::Missing,
                    Some(there) => Differs::Changed {
                        wanted: shown::declared(&wanted),
                        found: shown::found(there, &wanted),
                    },
                };
                merge.drift.push((key.to_string(), how));
                merge.set.push(key.to_string());
                merge.changes.push(change(key, &wanted));
                put(&mut merge.object, key, wanted).map_err(|inner| blocked(key, inner))?;
            }
            Setting::Fleeting(default) if there.is_none() => {
                merge.drift.push((key.to_string(), Differs::Missing));
                merge.defaulted.push(key.to_string());
                let default = to_json(default);
                merge.changes.push(change(key, &default));
                put(&mut merge.object, key, default).map_err(|inner| blocked(key, inner))?;
            }
            // A fleeting key that has a value is the user's, and a secret
            // is not looked at.
            Setting::Fleeting(_) | Setting::Secret => {}
        }
    }
    Ok(merge)
}

/// The keys the settings file holds that no layer declares and nobody is
/// said to hold, outermost first: a table is looked into only where such a
/// key lies in it. A declared key of the state file is not declared here.
fn undeclared(
    found: &Map<String, Json>,
    profile: &Profile,
    above: &[String],
    out: &mut Vec<String>,
) {
    for (name, value) in found {
        let path: Vec<&String> = above.iter().chain([name]).collect();
        let lies_in = |key: &Key, deeper: bool| {
            let names = key.names();
            let shared = names.len().min(path.len());
            let same = names[..shared].iter().eq(path[..shared].iter().copied());
            same && (names.len() > path.len()) == deeper
        };
        // Whether somebody has a word on this key, or on one deeper in it.
        let known = |deeper| {
            let declared = profile.settings().map(|(key, _)| key);
            let held = profile.held().into_iter().flatten().map(|(key, _)| key);
            let mut all = declared.filter(|key| !in_state_file(key)).chain(held);
            all.any(|key| lies_in(key, deeper))
        };
        if known(false) {
            continue;
        }
        match value.as_object() {
            Some(inner) if known(true) => {
                let above: Vec<String> = path.into_iter().cloned().collect();
                undeclared(inner, profile, &above, out);
            }
            // Something else may stand where the table would be: that is
            // nobody's either.
            _ => out.push(
                path.iter()
                    .map(|name| name.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
            ),
        }
    }
}

/// Whether the profile has a key for a host that the program keeps in its
/// state file.
fn declares_state(profile: &Profile) -> bool {
    profile.host_settings().any(|(key, _)| in_state_file(key))
}

/// The text of a file after the declared keys were laid over what it holds,
/// and what that changed. No text: it is not there and need not be.
type Laid = (Option<String>, Merge);

/// Lays the keys of the profile that belong into a file over its text.
/// `None`: the file is not there.
type Lay = fn(&Path, Option<&str>, &Profile) -> Result<Laid, ConfigError>;

/// `Lay` for the settings of a host. A file that is not there is made.
fn lay_settings(file: &Path, text: Option<&str>, profile: &Profile) -> Result<Laid, ConfigError> {
    let found = text.map(|text| object_of(file, text)).transpose()?;
    let mine = |key: &Key| !in_state_file(key);
    let merged = merge(file, found.unwrap_or_default(), profile, mine)?;
    let new = match text {
        Some(text) => Some(changed(file, text, &merged.changes, &merged.object)?),
        None if merged.changes.is_empty() => None,
        // A file that was not there has no other bytes.
        None => Some(text_of(&merged.object)),
    };
    Ok((new, merged))
}

/// `Lay` for the state file: the keys the program keeps there. It is never
/// made up.
fn lay_state(file: &Path, text: Option<&str>, profile: &Profile) -> Result<Laid, ConfigError> {
    let text = text.ok_or_else(|| never_ran(file))?;
    let merged = merge(file, object_of(file, text)?, profile, in_state_file)?;
    let new = changed(file, text, &merged.changes, &merged.object)?;
    Ok((Some(new), merged))
}

/// What of a host differs from the profile. Nothing is written, there or
/// here. It is worked out as `apply` does it: a file that cannot be written
/// into has no row that says it will be.
pub(crate) fn drift(
    from: From<'_>,
    profile: &Profile,
    host: &Host,
) -> Result<Vec<Drift>, ConfigError> {
    set_up(from, &host.home.join(DIR))?;
    let mut all = Vec::new();
    let file = settings_file(host);
    let (_, merged) = lay_settings(&file, from.text(&file)?.as_deref(), profile)?;
    let mut strays = Vec::new();
    undeclared(&merged.object, profile, &[], &mut strays);
    let strays = strays.into_iter().map(|key| (key, Differs::Undeclared));
    for (key, how) in merged.drift.into_iter().chain(strays) {
        all.push(Drift {
            file: file.clone(),
            key,
            how,
        });
    }
    let text = profile.host_text();
    all.extend(instructions::drift(from, &instructions_file(host), text)?);
    if declares_state(profile) {
        // The rest of the state file is the program's own bookkeeping:
        // only the declared keys are looked at.
        let file = state_file(host);
        let (_, merged) = lay_state(&file, from.text(&file)?.as_deref(), profile)?;
        for (key, how) in merged.drift {
            all.push(Drift {
                file: file.clone(),
                key,
                how,
            });
        }
    }
    Ok(all)
}

pub(crate) fn apply(profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
    set_up(From::Here, &host.home.join(DIR))?;
    let mut files: Vec<(PathBuf, Lay)> = vec![(settings_file(host), lay_settings)];
    let state = declares_state(profile).then(|| state_file(host));
    files.extend(state.iter().map(|file| (file.clone(), lay_state as Lay)));

    // Everything is read before anything is written: a file that cannot
    // be read stops the whole of it.
    let mut differs = Vec::new();
    for (file, lay) in &files {
        let text = From::Here.text(file)?;
        let (_, merged) = lay(file, text.as_deref(), profile)?;
        differs.extend(merged.set.into_iter().chain(merged.defaulted));
    }
    // So does a lock that cannot be had: the program rewrites its state file
    // whenever it likes, but not while somebody else holds the lock of it.
    let may_write = profile.held().is_some();
    let state = state.filter(|_| may_write);
    let _lock = state.map(|file| Lock::take(&file)).transpose()?;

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
        differs.sort();
        applied.left = differs;
        return Ok(applied);
    }
    // Others write into the settings too, and no lock is common to all of
    // them: the keys are laid over what is there now.
    for (file, lay) in files {
        let merged = rewrite(&file, true, |text| lay(&file, text, profile))?;
        if !merged.changes.is_empty() {
            applied.written.push(file);
            applied.set.extend(merged.set);
            applied.defaulted.extend(merged.defaulted);
        }
    }
    applied.set.sort();
    applied.defaulted.sort();
    Ok(applied)
}
