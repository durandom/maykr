//! The adapter passes the contract of the Harness facade and the contract
//! of the managed configuration of a harness, and plans the start of the
//! normal terminal program.

mod support;

use maykr_core::harness::{Ask, Conversation, ConversationId, May, Plan};
use maykr_core::harness_config::{Profile, Setting, Value};
use maykr_core::{Harness, Tier};
use maykr_harness_claude::config::from_json;
use maykr_harness_claude::{ClaudeHarness, FIRST_MESSAGE_LIMIT, PROFILE, SETTINGS};
use maykr_testkit::harness_contract::{OPENING, PROMPT, ask};
use serde_json::json;
use support::{Bench, harness, key, settings_of, text};

maykr_testkit::harness_contract!(|| Box::new(Bench::new()));
maykr_testkit::harness_guard_contract!(|| Box::new(Bench::new()));

mod configuration {
    use super::Bench;

    maykr_testkit::harness_config_contract!(|| Box::new(Bench::new()));
}

/// The plan for the contract's Sentinel, after `change` to the question.
fn planned(harness: &ClaudeHarness, change: impl FnOnce(&mut Ask)) -> (Ask, Plan) {
    let mut bench = Bench::new();
    let mut ask = ask(&mut bench);
    change(&mut ask);
    let plan = harness.plan(&ask);
    let plan = plan.unwrap_or_else(|error| panic!("no plan: {error}"));
    (ask, plan)
}

fn refused(change: impl FnOnce(&mut Ask)) -> String {
    let mut bench = Bench::new();
    let mut ask = ask(&mut bench);
    change(&mut ask);
    harness().plan(&ask).expect_err("it is refused").to_string()
}

/// Whether the words stand in the command in this order, side by side.
fn has(plan: &Plan, option: &[&str]) -> bool {
    plan.command.windows(option.len()).any(|at| at == option)
}

fn declare(ask: &mut Ask, name: &str, setting: Setting) {
    ask.profile.declare(key(name), setting).expect("a key");
}

/// The variables every plan sets, and no other.
const IN_THE_ENVIRONMENT: [&str; 4] = [
    "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
    "CLAUDE_CODE_SAFE_MODE",
    "CLAUDE_CODE_SIMPLE",
    "PATH",
];

/// What the settings say of the guard, word for word.
fn guard_entry(ask: &Ask) -> serde_json::Value {
    json!({
        "matcher": "Bash|Monitor|PowerShell",
        "hooks": [{
            "type": "command",
            "command": "/opt/maykr/bin/shim",
            "args": [
                "guard",
                "/opt/a tool/judge",
                ask.session_dir.join("guard"),
            ],
            "timeout": 10,
            "onFailure": "block",
        }],
    })
}

/// A hook that fails in any other way than exit code 2 would let the command
/// run: a program that is gone, one that hangs, one that breaks off.
#[test]
fn a_guard_that_fails_blocks() {
    for yolo in [false, true] {
        let (ask, plan) = planned(&harness(), |ask| ask.yolo = yolo);

        let hooks = &settings_of(&plan.files)["hooks"];

        assert_eq!(hooks["PreToolUse"], json!([guard_entry(&ask)]));
        let guard = &hooks["PreToolUse"][0]["hooks"][0];
        assert_eq!(guard["onFailure"], json!("block"));
        // It has a limit, and one the guard keeps to: 5 s.
        assert_eq!(guard["timeout"], json!(10));
        // In the background it could stop nothing.
        assert_eq!(guard.get("async"), None);
    }
}

#[test]
fn the_guard_stands_before_what_a_layer_declares() {
    let theirs =
        |of: &str| json!({ "matcher": of, "hooks": [{ "type": "command", "command": "theirs" }] });
    let declared = |hooks: serde_json::Value| Setting::Managed(from_json(&hooks).unwrap());

    // As one table, and by the name of the event.
    let table = json!({ "PreToolUse": [theirs("Bash"), theirs("Edit")], "Stop": [theirs("")] });
    let (ask, plan) = planned(&harness(), |ask| {
        declare(ask, "hooks", declared(table));
    });
    let hooks = &settings_of(&plan.files)["hooks"];
    let before = json!([guard_entry(&ask), theirs("Bash"), theirs("Edit")]);
    assert_eq!(hooks["PreToolUse"], before);
    assert_eq!(hooks["Stop"], json!([theirs("")]));

    let (ask, plan) = planned(&harness(), |ask| {
        declare(ask, "hooks.PreToolUse", declared(json!([theirs("Bash")])));
    });
    let hooks = &settings_of(&plan.files)["hooks"];
    assert_eq!(
        hooks["PreToolUse"],
        json!([guard_entry(&ask), theirs("Bash")])
    );
}

#[test]
fn a_profile_cannot_switch_hooks_off() {
    for setting in [
        Setting::Managed(Value::Boolean(true)),
        Setting::Fleeting(Value::Boolean(true)),
        // Nothing is to be said about it at all.
        Setting::Managed(Value::Boolean(false)),
        Setting::Secret,
    ] {
        let said = refused(|ask| declare(ask, "disableAllHooks", setting));
        assert!(said.contains("disableAllHooks"), "{said}");
        assert!(said.contains("the guard is a hook"), "{said}");
    }
    // Nor by something that is no list of hooks.
    for name in ["hooks", "hooks.PreToolUse"] {
        let said = refused(|ask| declare(ask, name, Setting::Managed(text("none"))));
        assert!(said.contains("the guard cannot be asked"), "{said}");
        assert!(said.contains(name), "{said}");
    }
}

/// In bare mode and in safe mode the program runs no hook, one of the file
/// `--settings` names as little as any other, and a variable is enough for
/// either.
#[test]
fn no_variable_switches_the_guard_off() {
    let modes = ["CLAUDE_CODE_SIMPLE", "CLAUDE_CODE_SAFE_MODE"];
    // Whatever the Arena gives every program: the plan's word replaces it.
    for yolo in [false, true] {
        let (_, plan) = planned(&harness(), |ask| ask.yolo = yolo);
        for mode in modes {
            assert_eq!(plan.env.get(mode).map(String::as_str), Some("0"), "{mode}");
        }
    }
    // And no layer says anything about them, by its name or in a table.
    for mode in modes {
        let said = refused(|ask| {
            let name = format!("env.{mode}");
            declare(ask, &name, Setting::Managed(text("1")));
        });
        assert!(said.contains(mode), "{said}");
        assert!(said.contains("the guard is a hook"), "{said}");
        let said = refused(|ask| {
            let table = from_json(&json!({ "EDITOR": "vi", mode: "1" })).unwrap();
            declare(ask, "env", Setting::Managed(table));
        });
        assert!(said.contains(mode), "{said}");
    }
}

/// A file with a value the program does not take may count for nothing as a
/// whole, and the guard is in it.
#[test]
fn hooks_the_program_would_not_read_are_refused() {
    let good = json!({ "type": "command", "command": "theirs" });
    for (hooks, says) in [
        (json!({ "Stop": "none" }), "hooks.Stop"),
        (json!({ "Stop": ["none"] }), "hooks.Stop"),
        (json!({ "Stop": [good.clone()] }), "hooks.Stop"),
        (
            json!({ "PreToolUse": [{ "hooks": good.clone() }] }),
            "hooks.PreToolUse",
        ),
        (
            json!({ "PreToolUse": [{ "hooks": ["theirs"] }] }),
            "hooks.PreToolUse",
        ),
        (
            json!({ "PreToolUse": [{ "hooks": [{ "command": "theirs" }] }] }),
            "hooks.PreToolUse",
        ),
        (
            json!({ "PreToolUse": [{ "matcher": 5, "hooks": [good.clone()] }] }),
            "hooks.PreToolUse",
        ),
    ] {
        let said = refused(|ask| {
            declare(ask, "hooks", Setting::Managed(from_json(&hooks).unwrap()));
        });
        assert!(said.contains("the guard cannot be asked"), "{said}");
        assert!(said.contains(says), "{said}");
    }
}

#[test]
fn a_session_is_the_normal_terminal_program_with_the_role_as_its_first_message() {
    let (ask, plan) = planned(&harness(), |_| {});

    assert_eq!(plan.command[0], "/opt/arena/bin/claude");
    // The message is the last word, after the mark that ends the options.
    let words = plan.command.len();
    assert_eq!(plan.command[words - 2], "--");
    assert_eq!(plan.command[words - 1], plan.initial_prompt);
    assert_eq!(plan.initial_prompt, format!("{PROMPT}\n{OPENING}"));
    // It is the program a person types into: nothing makes it run one
    // prompt and leave, and nothing puts the role where no reader of the
    // transcript finds it.
    for gone in [
        "--print",
        "-p",
        "--append-system-prompt",
        "--append-system-prompt-file",
        "--system-prompt",
        "--system-prompt-file",
        "--bare",
        "--safe-mode",
        "--dangerously-skip-permissions",
    ] {
        assert!(!plan.command.iter().any(|word| word == gone), "{gone}");
    }
    // One file: the settings. No file holds the role.
    let files: Vec<_> = plan.files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(files, [ask.session_dir.join(SETTINGS)]);
}

#[test]
fn a_session_loads_nothing_the_arena_user_has_set_up_for_themselves() {
    let (ask, plan) = planned(&harness(), |_| {});

    let file = ask.session_dir.join(SETTINGS);
    assert!(has(&plan, &["--settings", file.to_str().unwrap()]));
    assert!(has(&plan, &["--setting-sources", ""]));
    assert!(has(&plan, &["--strict-mcp-config"]));
    assert!(has(&plan, &["--no-chrome"]));
    let settings = settings_of(&plan.files);
    assert_eq!(settings["autoMemoryEnabled"], json!(false));
    assert_eq!(settings["disableClaudeAiConnectors"], json!(true));
    // No update behind the daemon's back, and nothing that asks.
    assert_eq!(settings["env"], json!({ "DISABLE_AUTOUPDATER": "1" }));
    assert_eq!(settings["feedbackSurveyRate"], json!(0));
    assert_eq!(settings["tui"], json!("default"));
    // One hook, the guard, and no other unless a layer declares one: nothing
    // asks the daemon before a tool call, at the end of a turn or at the end
    // of the program.
    let hooks = settings["hooks"].as_object().unwrap();
    assert_eq!(hooks.len(), 1, "{hooks:?}");
    assert_eq!(hooks["PreToolUse"], json!([guard_entry(&ask)]));
}

#[test]
fn the_shipped_profile_names_a_model_for_every_tier() {
    let shipped = Profile::parse(PROFILE).expect("the shipped profile");

    let models = shipped.models().expect("no tier is left out");

    let models = models.expect("it has a table");
    for tier in Tier::ALL {
        // Not the model above the account's own: the program may ask
        // before it runs that one, and nobody is there to answer.
        assert!(!models.of(*tier).contains("fable"), "{tier}");
    }
}

#[test]
fn the_path_of_a_session_is_the_one_it_is_given_and_nothing_else() {
    let (_, plan) = planned(&harness(), |_| {});

    // The shims come first, so they are what a session finds.
    assert_eq!(plan.env["PATH"], "/opt/maykr/shims:/usr/bin");
    let names: Vec<&str> = plan.env.keys().map(String::as_str).collect();
    assert_eq!(names, IN_THE_ENVIRONMENT);

    let mut relative = harness();
    relative.path.push("bin".into());
    let mut bench = Bench::new();
    let refused = relative.plan(&ask(&mut bench)).unwrap_err();
    assert!(refused.to_string().contains("absolute"), "{refused}");
}

#[test]
fn nothing_the_arena_has_set_keeps_the_program_from_reporting_its_status() {
    // With `1` in its environment the program reports nothing to its
    // terminal, and the daemon would know no status. The variable of the
    // plan replaces the Arena's. A layer cannot do it either: in a
    // settings file the variable comes too late to matter.
    let (_, plan) = planned(&harness(), |_| {});

    assert_eq!(plan.env["CLAUDE_CODE_DISABLE_TERMINAL_TITLE"], "0");
}

#[test]
fn what_the_role_may_do_is_allowed_and_everything_else_is_denied_without_a_question() {
    let (_, plan) = planned(&harness(), |ask| ask.may = vec![May::Read, May::Web]);

    assert!(has(&plan, &["--permission-mode", "dontAsk"]));
    let permissions = &settings_of(&plan.files)["permissions"];
    assert_eq!(permissions["defaultMode"], json!("dontAsk"));
    assert_eq!(permissions["denyInsteadOfPrompting"], json!(true));
    // Without checks a dialog would open all the same: the tool is not there.
    for yolo in [false, true] {
        let (_, plan) = planned(&harness(), |ask| ask.yolo = yolo);
        // The option takes a list, so another option ends it.
        let away = ["--disallowedTools", "AskUserQuestion", "--no-chrome"];
        assert!(has(&plan, &away), "yolo {yolo}");
    }
    // The CLI is every role's.
    let allow = json!([
        "Bash(maykr)",
        "Bash(maykr *)",
        "Read",
        "Glob",
        "Grep",
        "WebFetch",
        "WebSearch"
    ]);
    assert_eq!(permissions["allow"], allow);
}

#[test]
fn a_role_that_asks_waits_for_the_person_at_the_window() {
    let (_, plan) = planned(&harness(), |ask| ask.asks = true);

    assert!(has(&plan, &["--permission-mode", "default"]));
    let permissions = &settings_of(&plan.files)["permissions"];
    assert_eq!(permissions["defaultMode"], json!("default"));
    assert_eq!(permissions["denyInsteadOfPrompting"], json!(false));
    assert!(!has(&plan, &["--disallowedTools"]));
}

/// The daemon holds a seat to what its token may. A session without a seat
/// has the rights of the Slayer: `maykr … --apply` is theirs to say yes to.
#[test]
fn a_session_with_the_rights_of_the_slayer_asks_before_it_uses_them() {
    let (_, plan) = planned(&harness(), |ask| {
        ask.asks = true;
        ask.as_slayer = true;
        ask.may = vec![May::Read];
    });

    let allow = &settings_of(&plan.files)["permissions"]["allow"];
    let guides = json!([
        "Bash(maykr guide)",
        "Bash(maykr guide *)",
        "Read",
        "Glob",
        "Grep"
    ]);
    assert_eq!(*allow, guides);
}

/// The key the program counts as the acceptance of its warning about the
/// mode without checks.
const ACCEPTED: &str = "skipDangerousModePermissionPrompt";

#[test]
fn yolo_skips_the_checks_and_shows_no_warning() {
    let (_, plan) = planned(&harness(), |ask| {
        ask.may = vec![May::Read];
        ask.asks = true;
        ask.yolo = true;
    });

    assert!(has(&plan, &["--permission-mode", "bypassPermissions"]));
    let settings = settings_of(&plan.files);
    assert_eq!(settings[ACCEPTED], json!(true));
    // What the role may do is still written: it counts again when the
    // person at the window leaves the mode.
    let allow = json!(["Bash(maykr)", "Bash(maykr *)", "Read", "Glob", "Grep"]);
    assert_eq!(settings["permissions"]["allow"], allow);
    // Everything else is as in every session: nothing of the host, no
    // browser, and nothing more in the environment.
    assert!(has(&plan, &["--setting-sources", ""]));
    assert!(has(&plan, &["--strict-mcp-config"]));
    assert!(has(&plan, &["--no-chrome"]));
    let names: Vec<&str> = plan.env.keys().map(String::as_str).collect();
    assert_eq!(names, IN_THE_ENVIRONMENT);
    assert_eq!(settings["env"], json!({ "DISABLE_AUTOUPDATER": "1" }));
}

#[test]
fn without_yolo_no_plan_skips_the_checks() {
    for asks in [false, true] {
        let (_, plan) = planned(&harness(), |ask| ask.asks = asks);

        let mut handed = plan.command.join("\n");
        for (name, value) in &plan.env {
            handed.push_str(&format!("\n{name}={value}"));
        }
        for file in &plan.files {
            handed.push_str(&format!("\n{}", file.text));
        }
        for gone in ["bypassPermissions", ACCEPTED, "DANGEROUSLY", "dangerously"] {
            assert!(!handed.contains(gone), "{gone}: {handed}");
        }
    }
}

#[test]
fn the_argument_asks_for_yolo_and_the_settings_keep_the_mode_to_fall_back_to() {
    // Yolo, whether the session asks; then the argument, the mode of the
    // settings, whether a question is denied, and the acceptance.
    let rows = [
        (false, false, "dontAsk", "dontAsk", true, None),
        (false, true, "default", "default", false, None),
        (
            true,
            false,
            "bypassPermissions",
            "dontAsk",
            true,
            Some(true),
        ),
        (
            true,
            true,
            "bypassPermissions",
            "default",
            false,
            Some(true),
        ),
    ];
    for (yolo, asks, argument, fallback, denies, accepted) in rows {
        let (_, plan) = planned(&harness(), |ask| {
            ask.yolo = yolo;
            ask.asks = asks;
        });

        let row = format!("yolo {yolo}, asks {asks}");
        assert!(has(&plan, &["--permission-mode", argument]), "{row}");
        let modes = plan
            .command
            .iter()
            .filter(|word| *word == "--permission-mode");
        assert_eq!(modes.count(), 1, "{row}");
        // Where a setting of the Arena's administrator switches the mode
        // off, the session opens in the mode of the settings: the one it
        // has without yolo.
        let settings = settings_of(&plan.files);
        let permissions = &settings["permissions"];
        assert_eq!(permissions["defaultMode"], json!(fallback), "{row}");
        assert_eq!(
            permissions["denyInsteadOfPrompting"],
            json!(denies),
            "{row}"
        );
        assert_eq!(
            settings.get(ACCEPTED),
            accepted.map(|yes| json!(yes)).as_ref()
        );
    }
}

#[test]
fn no_layer_accepts_the_warning_in_place_of_the_role_file() {
    for yolo in [false, true] {
        let accepted = Setting::Managed(Value::Boolean(true));
        let said = refused(|ask| {
            ask.yolo = yolo;
            declare(ask, ACCEPTED, accepted);
        });
        assert!(said.contains(ACCEPTED), "{said}");
        assert!(said.contains("the role file"), "{said}");
    }
}

#[test]
fn a_fresh_session_names_its_conversation_and_a_resumed_one_the_earlier() {
    let (_, fresh) = planned(&harness(), |_| {});
    let named = fresh.conversation.clone().expect("a conversation");
    assert!(has(&fresh, &["--session-id", &named.0]));
    assert!(!fresh.command.contains(&"--resume".to_owned()));

    let earlier = ConversationId("0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6".to_owned());
    let (_, resumed) = planned(&harness(), |ask| {
        ask.conversation = Conversation::Resume(earlier.clone());
    });
    assert!(has(&resumed, &["--resume", &earlier.0]));
    assert!(!resumed.command.contains(&"--session-id".to_owned()));
    // The role goes into the conversation again, as its next message.
    assert_eq!(resumed.command.last(), Some(&resumed.initial_prompt));
}

#[test]
fn what_the_layers_declare_lies_over_what_a_session_has_by_itself() {
    let (ask, plan) = planned(&harness(), |ask| {
        declare(ask, "env.DISABLE_AUTOUPDATER", Setting::Managed(text("0")));
        declare(ask, "env.EDITOR", Setting::Managed(text("vi")));
        declare(
            ask,
            "autoMemoryEnabled",
            Setting::Managed(Value::Boolean(true)),
        );
        declare(
            ask,
            "hooks",
            Setting::Managed(Value::Table(Default::default())),
        );
        declare(
            ask,
            "permissions.deny",
            Setting::Managed(Value::Array(vec![text("Read(.env)")])),
        );
        declare(ask, "theme", Setting::Fleeting(text("dark")));
        declare(ask, "apiKeyHelper", Setting::Secret);
    });

    let settings = settings_of(&plan.files);
    assert_eq!(
        settings["env"],
        json!({ "DISABLE_AUTOUPDATER": "0", "EDITOR": "vi" })
    );
    assert_eq!(settings["autoMemoryEnabled"], json!(true));
    assert_eq!(
        settings["hooks"],
        json!({ "PreToolUse": [guard_entry(&ask)] })
    );
    assert_eq!(settings["theme"], json!("dark"));
    // A declared rule of the permissions stands beside the role's.
    assert_eq!(settings["permissions"]["deny"], json!(["Read(.env)"]));
    assert_eq!(settings["permissions"]["defaultMode"], json!("dontAsk"));
    assert_eq!(settings.get("apiKeyHelper"), None);
}

#[test]
fn a_profile_that_declares_what_the_role_file_decides_is_refused() {
    for name in [
        "permissions",
        "permissions.allow",
        "permissions.defaultMode",
        "permissions.denyInsteadOfPrompting",
    ] {
        let managed = Setting::Managed(Value::Table(Default::default()));
        let said = refused(|ask| declare(ask, name, managed));
        assert!(said.contains(name), "{said}");
        assert!(said.contains("the role file"), "{said}");
    }
}

#[test]
fn a_plugin_is_a_directory_loaded_for_the_session_and_a_bare_skill_is_refused() {
    let mut profile = Profile::parse("plugins = [\"/opt/maykr/plugins/beads\"]\n").unwrap();
    let (_, plan) = planned(&harness(), |ask| ask.profile = profile.clone());
    assert!(has(&plan, &["--plugin-dir", "/opt/maykr/plugins/beads"]));

    profile = Profile::parse("plugins = [\"plugins/beads\"]\n").unwrap();
    let said = refused(|ask| ask.profile = profile.clone());
    assert!(said.contains("absolute"), "{said}");

    profile = Profile::parse("skills = [\"review\"]\n").unwrap();
    let said = refused(|ask| ask.profile = profile.clone());
    assert!(said.contains("review") && said.contains("plugin"), "{said}");
}

#[test]
fn what_cannot_be_kept_out_of_a_session_is_named() {
    let (_, plan) = planned(&harness(), |ask| {
        // A key the program keeps in its state file, not in any settings.
        declare(
            ask,
            "autoConnectIde",
            Setting::Managed(Value::Boolean(false)),
        );
    });

    let names: Vec<&str> = plan.leaks.iter().map(|leak| leak.what.as_str()).collect();
    for must in [
        "managed policy settings",
        "server-managed settings",
        "~/.claude.json",
        "the environment of the mux server",
        "autoConnectIde in ~/.claude.json",
    ] {
        assert!(names.contains(&must), "{must}: {names:?}");
    }
    let policy = &plan.leaks[0].why;
    assert!(
        policy.contains("/etc/claude-code/managed-settings.json"),
        "{policy}"
    );
    // The key is not written where the program would not read it.
    assert_eq!(settings_of(&plan.files).get("autoConnectIde"), None);
}

#[test]
fn a_first_message_too_long_for_one_argument_is_refused() {
    let said = refused(|ask| ask.prompt = "x".repeat(FIRST_MESSAGE_LIMIT));
    assert!(said.contains("the first message"), "{said}");
}

#[test]
fn a_first_message_that_begins_like_an_option_is_still_the_message() {
    let (_, plan) = planned(&harness(), |ask| ask.profile.instruct("--print everything"));

    let words = plan.command.len();
    assert_eq!(plan.command[words - 2], "--");
    assert!(plan.command[words - 1].starts_with("--print everything\n"));
}
