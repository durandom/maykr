//! The adapter passes the contract of the Harness facade and the contract
//! of the managed configuration of a harness, and plans the start of the
//! normal terminal program.

mod support;

use maykr_core::harness::{Ask, Conversation, ConversationId, FIRST_MESSAGE_LIMIT, May, Plan};
use maykr_core::harness_config::{Profile, Setting, Table, Value};
use maykr_core::{Harness, Tier};
use maykr_harness_codex::{CodexHarness, PROFILE};
use maykr_testkit::harness_contract::{OPENING, PROMPT, ask};
use support::{Bench, at, harness, has, key, set_by, text};

maykr_testkit::harness_contract!(|| Box::new(Bench::new()));

mod configuration {
    use super::Bench;

    maykr_testkit::harness_config_contract!(|| Box::new(Bench::new()));
}

/// The plan for the contract's Sentinel, after `change` to the question.
fn planned(harness: &CodexHarness, change: impl FnOnce(&mut Ask)) -> (Ask, Plan) {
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

fn declare(ask: &mut Ask, name: &str, setting: Setting) {
    ask.profile.declare(key(name), setting).expect("a key");
}

fn managed(value: impl Into<Value>) -> Setting {
    Setting::Managed(value.into())
}

fn shipped() -> Profile {
    Profile::parse(PROFILE).expect("the shipped profile")
}

/// The value of one `-c` option of the command, as the command has it.
fn option<'p>(plan: &'p Plan, key: &str) -> Option<&'p str> {
    let start = format!("{key}=");
    let mut options = plan.command.windows(2).filter(|two| two[0] == "-c");
    options.find_map(|two| two[1].strip_prefix(&start))
}

/// The name of the sandbox of a session, and what the command says of it.
fn sandbox(plan: &Plan) -> (String, &str) {
    let named = option(plan, "default_permissions").expect("it names a sandbox");
    let name = named.trim_matches('"').to_owned();
    let says = option(plan, &format!("permissions.{name}")).expect("it says what it is");
    (name, says)
}

const BYPASS: &str = "--dangerously-bypass-approvals-and-sandbox";

/// The coordinating role, opened by hand, with the shipped configuration:
/// every word of the command line, in its order.
#[test]
fn a_session_is_the_normal_terminal_program_with_the_role_as_its_first_message() {
    let (_, plan) = planned(&harness(), |ask| {
        ask.may = vec![May::Read];
        ask.asks = true;
        ask.model = Some("a-model".to_owned());
        ask.profile = shipped();
        ask.salt = 0x0123_4567_89ab_cdef_0011_2233_4455_6677;
    });

    let words = [
        "/opt/arena/bin/codex",
        "--no-daemon",
        "--model",
        "a-model",
        "--disable",
        "hooks",
        "--disable",
        "plugins",
        "--disable",
        "apps",
        "--disable",
        "computer_use",
        "--disable",
        "browser_use",
        "--disable",
        "image_generation",
        "--disable",
        "in_app_browser",
        "-c",
        "allow_login_shell=false",
        "-c",
        "project_doc_max_bytes=0",
        "-c",
        "skills.include_instructions=false",
        "-c",
        "shell_environment_policy.inherit=\"all\"",
        "-c",
        "shell_environment_policy.ignore_default_excludes=true",
        "-c",
        "shell_environment_policy.exclude=[]",
        "-c",
        "shell_environment_policy.include_only=[]",
        "-c",
        "shell_environment_policy.set.PATH=\"/opt/maykr/shims:/usr/bin\"",
        "-c",
        "notify=[]",
        "-c",
        "approvals_reviewer=\"user\"",
        "-c",
        "web_search=\"disabled\"",
        "-c",
        "check_for_update_on_startup=false",
        "-c",
        "default_permissions=\"maykr-0123456789abcdef0011223344556677\"",
        "-c",
        "permissions.maykr-0123456789abcdef0011223344556677={extends=\":read-only\",network={enabled=true}}",
        "-c",
        "approval_policy=\"on-request\"",
        "--",
        &format!("{PROMPT}\n{OPENING}"),
    ];
    assert_eq!(plan.command, words);
    // It is the program a person types into: no command of it that runs one
    // prompt and leaves. And the role is a message: no file, no setting.
    assert_eq!(plan.initial_prompt, format!("{PROMPT}\n{OPENING}"));
    assert_eq!(plan.files, []);
}

/// What a session has without a word of any layer is the same.
#[test]
fn a_session_without_a_profile_looks_for_no_new_version_and_loads_no_hook() {
    let bare = planned(&harness(), |_| {}).1;
    let with = planned(&harness(), |ask| ask.profile = shipped()).1;

    assert_eq!(bare.command, with.command);
    let set = set_by(&bare.command);
    let off = Some(&Value::Boolean(false));
    assert_eq!(at(&set, &["check_for_update_on_startup"]), off);
    // What codex switches on by itself and no role file knows.
    for feature in [
        "hooks",
        "plugins",
        "apps",
        "computer_use",
        "browser_use",
        "image_generation",
        "in_app_browser",
    ] {
        assert_eq!(at(&set, &["features", feature]), off, "{feature}");
    }
}

#[test]
fn a_reader_runs_in_the_read_only_sandbox_with_the_socket_open() {
    let (_, plan) = planned(&harness(), |ask| ask.may = vec![May::Read]);

    // The plain read-only sandbox closes the daemon's socket, so the
    // profile has a name of its own and the network on.
    let permissions = "{extends=\":read-only\",network={enabled=true}}";
    assert_eq!(sandbox(&plan).1, permissions);
    assert_eq!(option(&plan, "sandbox_mode"), None);
    assert!(!plan.command.iter().any(|word| word == "--sandbox"));
    // Nobody sits at the window: what the sandbox stops is not asked about.
    assert_eq!(option(&plan, "approval_policy"), Some("\"never\""));
}

#[test]
fn a_role_that_writes_and_has_no_shell_writes_in_its_directory_alone() {
    let (_, plan) = planned(&harness(), |ask| ask.may = vec![May::Read, May::Write]);

    let permissions = "{extends=\":workspace\",network={enabled=true}}";
    assert_eq!(sandbox(&plan).1, permissions);
    assert_eq!(option(&plan, "sandbox_mode"), None);
}

#[test]
fn a_role_that_may_nothing_sees_only_its_session_and_its_programs() {
    for may in [vec![], vec![May::Web]] {
        let (ask, plan) = planned(&harness(), |ask| ask.may = may);

        let set = set_by(&plan.command);
        let profile = at(&set, &["permissions", &sandbox(&plan).0]).expect("a profile");
        let session = ask.session_dir.to_str().unwrap();
        let sees = [":minimal", session, "/opt/maykr/shims", "/usr/bin"];
        let mut expected = Table::new();
        for place in sees {
            expected.insert(place.to_owned(), text("read"));
        }
        // It extends nothing: what is not named here it does not see.
        let network = Table::from_iter([("enabled".to_owned(), Value::Boolean(true))]);
        let whole = Table::from_iter([
            ("filesystem".to_owned(), Value::Table(expected)),
            ("network".to_owned(), Value::Table(network)),
        ]);
        assert_eq!(profile, &Value::Table(whole));
    }
}

/// The program takes a path with such a character for a pattern, and a
/// pattern cannot be read-only: it would end the start.
#[test]
fn a_directory_the_sandbox_would_take_for_a_pattern_is_refused() {
    for odd in ["*", "?", "[", "]"] {
        let mut pattern = harness();
        pattern.path.push(format!("/opt/a{odd}b").into());
        let mut bench = Bench::new();
        let mut ask = ask(&mut bench);
        // A role with a sandbox that names no directory is not concerned.
        ask.may = vec![May::Read];
        assert!(pattern.plan(&ask).is_ok());

        ask.may = Vec::new();
        let said = pattern.plan(&ask).expect_err("it is refused").to_string();

        assert!(said.contains(&format!("/opt/a{odd}b")), "{said}");
        assert!(said.contains("pattern"), "{said}");
    }
}

#[test]
fn a_role_with_a_shell_runs_without_the_sandbox() {
    let (_, plan) = planned(&harness(), |ask| ask.may = vec![May::Shell]);

    let whole = Some("\"danger-full-access\"");
    assert_eq!(option(&plan, "sandbox_mode"), whole);
    assert_eq!(option(&plan, "default_permissions"), None);
    assert!(
        !plan
            .command
            .iter()
            .any(|word| word.contains("permissions."))
    );
    assert_eq!(option(&plan, "approval_policy"), Some("\"never\""));
}

/// The program lays the table of a trusted repository below ours, entry by
/// entry: what a repository adds to a sandbox it can name stays. Nobody can
/// guess the number of a start (tried with 0.180.0: `docs/build/codex.md`).
#[test]
fn no_repository_can_name_the_sandbox_of_a_session() {
    for may in [vec![], vec![May::Read], vec![May::Read, May::Write]] {
        let name = |salt: u128| {
            let (_, plan) = planned(&harness(), |ask| {
                ask.may = may.clone();
                ask.salt = salt;
            });
            sandbox(&plan).0
        };
        assert_eq!(name(7), name(7), "the same question has the same plan");
        for (one, other) in [(0, 1), (7, 7 << 64), (7, u128::MAX)] {
            assert_ne!(name(one), name(other));
        }
        // The program cuts a key at every dot, and it is in the name of one.
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
        assert!(name(u128::MAX).chars().all(plain), "{}", name(u128::MAX));
    }
}

#[test]
fn a_role_reaches_the_web_when_its_file_says_so() {
    for (may, search) in [
        (vec![May::Read, May::Web], "\"live\""),
        (vec![May::Read, May::Write, May::Shell], "\"disabled\""),
    ] {
        let (_, plan) = planned(&harness(), |ask| ask.may = may);
        assert_eq!(option(&plan, "web_search"), Some(search));
    }
}

#[test]
fn a_role_that_asks_waits_for_the_person_and_for_no_model() {
    for may in [
        vec![],
        vec![May::Read],
        vec![May::Write],
        vec![May::Shell, May::Web],
    ] {
        for (asks, policy) in [(true, "\"on-request\""), (false, "\"never\"")] {
            let (_, plan) = planned(&harness(), |ask| {
                ask.may = may.clone();
                ask.asks = asks;
            });

            assert_eq!(option(&plan, "approval_policy"), Some(policy));
            // Set to anything else, a model answers in the person's place.
            assert_eq!(option(&plan, "approvals_reviewer"), Some("\"user\""));
        }
    }
}

#[test]
fn yolo_takes_the_place_of_sandbox_and_approval() {
    for may in [vec![], vec![May::Read], vec![May::Read, May::Shell]] {
        for asks in [false, true] {
            let (_, plan) = planned(&harness(), |ask| {
                ask.may = may.clone();
                ask.asks = asks;
                ask.yolo = true;
                ask.profile = shipped();
            });

            // One word where the lines for sandbox and approval stand.
            let words = plan.command.len();
            assert_eq!(plan.command[words - 3], BYPASS);
            assert_eq!(plan.command[words - 2], "--");
            let bypass = plan.command.iter().filter(|word| *word == BYPASS);
            assert_eq!(bypass.count(), 1);
            for gone in ["sandbox_mode", "default_permissions", "approval_policy"] {
                assert_eq!(option(&plan, gone), None, "{gone}");
            }
            let sandboxes = plan
                .command
                .iter()
                .filter(|word| word.contains("permissions."));
            assert_eq!(sandboxes.count(), 0);
            // The web is a check too, and it is off.
            assert_eq!(option(&plan, "web_search"), Some("\"live\""));
            // Everything else is as in every session.
            assert!(has(&plan.command, &["--disable", "hooks"]));
            assert!(has(&plan.command, &["--disable", "computer_use"]));
            assert_eq!(option(&plan, "allow_login_shell"), Some("false"));
        }
    }
}

#[test]
fn without_yolo_no_plan_skips_the_checks() {
    for may in [
        vec![],
        vec![May::Read],
        vec![May::Read, May::Write],
        vec![May::Read, May::Write, May::Shell, May::Web],
    ] {
        for asks in [false, true] {
            let (_, plan) = planned(&harness(), |ask| {
                ask.may = may.clone();
                ask.asks = asks;
            });

            let handed = format!("{:?}{:?}{:?}", plan.command, plan.env, plan.files);
            for gone in ["bypass", "dangerously", "--yolo", "--full-auto"] {
                assert!(!handed.contains(gone), "{gone}: {handed}");
            }
        }
    }
}

#[test]
fn no_layer_declares_what_the_role_file_decides() {
    for name in [
        "sandbox_mode",
        "sandbox_workspace_write",
        "sandbox_workspace_write.network_access",
        "approval_policy",
        "approvals_reviewer",
        "default_permissions",
        "permissions",
        "permissions.maykr.network.enabled",
        "permissions.another",
        "web_search",
    ] {
        for yolo in [false, true] {
            let said = refused(|ask| {
                ask.yolo = yolo;
                declare(ask, name, managed("x"));
            });
            assert!(said.contains(name), "{said}");
            assert!(said.contains("the role file"), "{said}");
        }
    }
    // Nor a secret or a default: whoever names the key has a word on it.
    for setting in [Setting::Secret, Setting::Fleeting(text("x"))] {
        let said = refused(|ask| declare(ask, "sandbox_mode", setting));
        assert!(said.contains("the role file"), "{said}");
    }
}

/// Which directory is trusted is no word of a profile: the daemon trusts
/// the directory of the session alone.
#[test]
fn no_layer_declares_trust() {
    let entry = Table::from_iter([("trust_level".to_owned(), text("trusted"))]);
    let all = Table::from_iter([("/".to_owned(), Value::Table(entry))]);
    let said = refused(|ask| declare(ask, "projects", managed(all)));
    assert!(said.contains("projects"), "{said}");
    assert!(said.contains("directory"), "{said}");
}

#[test]
fn variables_named_key_or_token_reach_the_commands() {
    let (_, plan) = planned(&harness(), |_| {});

    // A user may have told the program to keep such variables from what it
    // runs, or all of them. The path of the session's own token is in one.
    let set = set_by(&plan.command);
    let policy = |name| at(&set, &["shell_environment_policy", name]);
    assert_eq!(policy("inherit"), Some(&text("all")));
    let kept = policy("ignore_default_excludes");
    assert_eq!(kept, Some(&Value::Boolean(true)));
    // Or by a list of names, or of patterns. An empty list takes the place of
    // either.
    let none = Value::Array(Vec::new());
    assert_eq!(policy("exclude"), Some(&none));
    assert_eq!(policy("include_only"), Some(&none));

    // The program refuses the two lists beside the patterns, so where a layer
    // declares those it gets no list.
    for (name, left) in [
        ("shell_environment_policy.filters", 0),
        ("shell_environment_policy.exclude", 1),
    ] {
        let (_, plan) = planned(&harness(), |ask| {
            let value = if left == 0 {
                Value::Table(Table::new())
            } else {
                none.clone()
            };
            declare(ask, name, managed(value));
        });
        let lists = ["exclude", "include_only"].map(|list| {
            let start = format!("shell_environment_policy.{list}=");
            let words = plan.command.iter().filter(|word| word.starts_with(&start));
            words.count()
        });
        assert_eq!(lists, [left, left], "{name}");
    }
}

#[test]
fn no_login_shell_moves_the_shims() {
    let (_, plan) = planned(&harness(), |_| {});

    // The shims come first, so they are what a session finds. A login
    // shell would read the files of the user and put others before them.
    assert_eq!(plan.env["PATH"], "/opt/maykr/shims:/usr/bin");
    assert_eq!(option(&plan, "allow_login_shell"), Some("false"));
    // The input box can be read after a change between light and dark too.
    assert_eq!(plan.env["FORCE_COLOR"], "1");
    assert_eq!(plan.env.len(), 2, "{:?}", plan.env);
    // The program sets its own variables anew from a file of the user, and
    // the user or a trusted repository may set a PATH for the commands. Ours
    // is laid over all of them.
    let set = set_by(&plan.command);
    let path = at(&set, &["shell_environment_policy", "set", "PATH"]);
    assert_eq!(path, Some(&text("/opt/maykr/shims:/usr/bin")));

    let mut relative = harness();
    relative.path.push("bin".into());
    let mut bench = Bench::new();
    let refused = relative.plan(&ask(&mut bench)).unwrap_err();
    assert!(refused.to_string().contains("absolute"), "{refused}");
    let nowhere = CodexHarness {
        program: "codex".into(),
        ..harness()
    };
    let refused = nowhere.plan(&ask(&mut bench)).unwrap_err();
    assert!(refused.to_string().contains("absolute"), "{refused}");
}

#[test]
fn a_fresh_session_has_no_name_until_the_program_gives_one() {
    let (_, plan) = planned(&harness(), |_| {});

    // The program has no option that names a new conversation.
    assert_eq!(plan.conversation, None);
    assert!(!plan.command.iter().any(|word| word == "resume"));
}

#[test]
fn a_resumed_session_names_its_conversation_before_the_message() {
    let earlier = ConversationId("0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6".to_owned());
    let fresh = planned(&harness(), |ask| ask.model = Some("m".to_owned())).1;
    let (_, resumed) = planned(&harness(), |ask| {
        ask.model = Some("m".to_owned());
        ask.conversation = Conversation::Resume(earlier.clone());
    });

    // The same line, after the command that resumes; the name is the first
    // word that is no option, the message the second.
    let mut words = fresh.command.clone();
    words.insert(1, "resume".to_owned());
    words.insert(words.len() - 1, earlier.0.clone());
    assert_eq!(resumed.command, words);
    assert_eq!(resumed.command.last(), Some(&resumed.initial_prompt));
    assert_eq!(resumed.conversation, Some(earlier));
}

/// Every kind of value a profile can hold, as the program reads it back.
#[test]
fn a_declared_key_is_one_option_with_its_value_in_toml() {
    let values = "string = \"a \\\"b\\\" = \\\\ \\u0007 \\u007F # \u{fc}\"\nliteral = '''one\ntwo'''\n\
         whole = -7\nwide = 1.5\nhuge = 1e300\nyes = true\nday = 2026-12-24T18:30:00Z\n\
         list = [1, [\"a\", \"b\"], {}]\n\
         table = { \"a.b\" = 1, plain = \"x\", \"\" = false, \"\u{fc}\" = { deep = [] } }\n";
    let values: Table = values.parse().unwrap();
    for (name, value) in &values {
        let (_, plan) = planned(&harness(), |ask| {
            declare(ask, "tui.declared", managed(value.clone()));
        });

        let set = set_by(&plan.command);
        assert_eq!(at(&set, &["tui", "declared"]), Some(value), "{name}");
        // One option, and one line.
        let words = plan.command.iter();
        let named: Vec<_> = words
            .filter(|word| word.starts_with("tui.declared="))
            .collect();
        assert_eq!(named.len(), 1, "{named:?}");
        assert!(!named[0].contains('\n'), "{named:?}");
    }

    // A fleeting key has its default, since a session is new. A secret has
    // no value, so there is no word about it.
    let (_, plan) = planned(&harness(), |ask| {
        declare(ask, "tui.theme", Setting::Fleeting(text("dracula")));
        declare(ask, "model_providers", Setting::Secret);
    });
    assert!(has(&plan.command, &["-c", "tui.theme=\"dracula\""]));
    let said = format!("{:?}{:?}", plan.command, plan.env);
    assert!(!said.contains("model_providers"), "{said}");
}

#[test]
fn what_the_layers_declare_takes_the_place_of_what_a_session_has_by_itself() {
    let (_, plan) = planned(&harness(), |ask| {
        declare(ask, "project_doc_max_bytes", managed(4096));
        declare(ask, "allow_login_shell", managed(true));
        declare(ask, "features.apps", managed(true));
        // A table above two of them.
        let policy = Table::from_iter([("inherit".to_owned(), text("core"))]);
        declare(ask, "shell_environment_policy", managed(policy));
    });

    for (name, value) in [
        ("project_doc_max_bytes", "4096"),
        ("allow_login_shell", "true"),
        ("shell_environment_policy", "{inherit=\"core\"}"),
    ] {
        assert_eq!(option(&plan, name), Some(value), "{name}");
        let start = format!("{name}=");
        let words = plan.command.iter().filter(|word| word.starts_with(&start));
        assert_eq!(words.count(), 1, "{name}");
    }
    let above = option(&plan, "shell_environment_policy.inherit");
    assert_eq!(above, None);
    // `--disable` wins over every `-c`, so that word must not be there.
    let set = set_by(&plan.command);
    assert_eq!(at(&set, &["features", "apps"]), Some(&Value::Boolean(true)));
    assert_eq!(
        at(&set, &["features", "plugins"]),
        Some(&Value::Boolean(false))
    );
}

/// The hooks of a session are switched off as a whole, so a declared one
/// would never run. It is refused and not dropped.
#[test]
fn a_declared_hook_is_refused_while_a_session_has_none() {
    for name in ["hooks", "hooks.PreToolUse", "features.hooks", "features"] {
        let said = refused(|ask| declare(ask, name, managed(Table::new())));
        assert!(said.contains(name), "{said}");
        assert!(said.contains("hook"), "{said}");
    }
}

#[test]
fn what_the_program_cannot_be_given_is_refused_and_not_dropped() {
    // The word ends its key at the first `=`.
    let said = refused(|ask| declare(ask, "tui.a=b", managed(1)));
    assert!(said.contains("tui.a=b"), "{said}");

    let lists = [
        ("skills = [\"review\"]\n", "review"),
        ("plugins = [\"/opt/p\"]\n", "/opt/p"),
    ];
    for (profile, item) in lists {
        let profile = Profile::parse(profile).unwrap();
        let said = refused(|ask| ask.profile = profile);
        assert!(said.contains(item), "{said}");
    }
}

#[test]
fn what_cannot_be_kept_out_is_named() {
    let (_, plan) = planned(&harness(), |_| {});

    let names: Vec<&str> = plan.leaks.iter().map(|leak| &*leak.what).collect();
    for must in [
        "~/.codex/AGENTS.md",
        "~/.codex/config.toml",
        "~/.codex/.env",
        "~/.codex/rules",
        "the .codex directory of a trusted repository",
        "the network and the sockets of the Arena user",
        "~/.zshenv",
        "managed configuration",
        "the environment of the mux server",
    ] {
        assert!(names.contains(&must), "{must}: {names:?}");
    }
    let why = |what: &str| {
        let leak = plan.leaks.iter().find(|leak| leak.what == what);
        &*leak.expect("it is named").why
    };
    assert!(why("~/.codex/config.toml").contains("mcp_servers"));
    assert!(why("~/.codex/config.toml").contains("model_providers"));
    assert!(why("~/.codex/.env").contains("MAYKR_TOKEN_FILE"));
    // Three ways out of the sandbox, and a word to the commands.
    let theirs = why("the .codex directory of a trusted repository");
    for way in ["MCP", "rules", "shell_environment_policy.set"] {
        assert!(theirs.contains(way), "{theirs}");
    }
    assert!(why("the network and the sockets of the Arena user").contains("web"));
    assert!(why("the environment of the mux server").contains("CODEX_HOME"));
}

#[test]
fn a_first_message_that_begins_like_an_option_is_still_the_message() {
    let (_, plan) = planned(&harness(), |ask| ask.profile.instruct("--yolo everything"));

    let words = plan.command.len();
    assert_eq!(plan.command[words - 2], "--");
    assert!(plan.command[words - 1].starts_with("--yolo everything\n"));
}

#[test]
fn a_first_message_too_long_for_one_argument_is_refused() {
    let said = refused(|ask| ask.prompt = "x".repeat(FIRST_MESSAGE_LIMIT));
    assert!(said.contains("the first message"), "{said}");
}

/// Its tokens stay out of every answer, upgrades are the daemon's, and what
/// others write on a host has their name.
#[test]
fn the_shipped_profile_says_who_writes_what() {
    let profile = shipped();
    let declared: Vec<(String, &Setting)> = (profile.settings())
        .map(|(key, setting)| (key.to_string(), setting))
        .collect();
    assert_eq!(
        declared,
        [
            ("check_for_update_on_startup".to_owned(), &managed(false)),
            ("mcp_servers".to_owned(), &Setting::Secret),
            ("model_providers".to_owned(), &Setting::Secret),
        ]
    );
    let held = profile.held().expect("a table of held keys");
    let held: Vec<(String, &str)> = held
        .iter()
        .map(|(key, owner)| (key.to_string(), &**owner))
        .collect();
    let row = |key: &str, owner: &'static str| (key.to_owned(), owner);
    assert_eq!(
        held,
        [
            row("hooks.state", "codex"),
            row("tui.status_line", "vega 1.0"),
            row("tui.status_line_use_colors", "vega 1.0"),
            row("tui.theme", "vega 1.0"),
        ]
    );
    let models = profile.models().expect("no tier is left out");
    let models = models.expect("it has a table");
    let named: Vec<&str> = Tier::ALL.iter().map(|tier| models.of(*tier)).collect();
    assert_eq!(named, ["gpt-6.3-astra", "gpt-6.1-sol", "gpt-6.1-terra"]);
}

/// Its sandbox lets the CLI reach the daemon without a question.
#[test]
fn without_yolo_it_is_given_no_session_with_the_rights_of_the_slayer() {
    let why = refused(|ask| {
        ask.asks = true;
        ask.as_slayer = true;
    });
    assert!(why.contains("open it with yolo on"), "{why}");
    let (_, plan) = planned(&harness(), |ask| {
        ask.as_slayer = true;
        ask.yolo = true;
    });
    assert!(!plan.command.is_empty());
}
