//! The command line: what is wrong with it is said before the daemon is
//! asked anything, with exit code 2 and what to write instead.

use maykr_api::{Envelope, Response, Transport, TransportError};
use maykr_cli::args::GLOBAL;
use maykr_cli::commands::{COMMANDS, command as command_at};
use maykr_cli::{Env, Output, TOKEN_ENV, USAGE, VERSION};
use serde_json::Value;

/// A daemon that must not be asked.
pub(super) struct Never;

impl Transport for Never {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        panic!("the daemon was asked: {envelope:?}");
    }
}

/// One run that asks the daemon nothing.
pub(super) fn maykr(args: &[&str]) -> Output {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let env = Env::new(super::BIN).with(TOKEN_ENV, "a-token");
    maykr_cli::run(&args, &env, &mut Never)
}

/// One run that must end as a usage error; gives what it printed.
pub(super) fn wrong(args: &[&str]) -> String {
    let out = maykr(args);
    assert_eq!(out.code, USAGE, "maykr {}: {}", args.join(" "), out.stdout);
    assert!(out.stdout.starts_with("error: "), "{}", out.stdout);
    assert!(out.stdout.contains("\ncode: usage\n"), "{}", out.stdout);
    assert!(
        out.stdout.contains("\nhelp["),
        "no next step: {}",
        out.stdout
    );
    assert_eq!(out.stderr, "");
    out.stdout
}

#[test]
fn the_version_is_the_bare_version_under_three_names() {
    for flag in ["-v", "-V", "--version"] {
        let out = maykr(&[flag]);
        assert_eq!(
            (out.code, out.stdout.as_str()),
            (0, format!("{VERSION}\n").as_str())
        );
    }
}

#[test]
fn help_lists_every_command_and_asks_nobody() {
    for flag in ["--help", "-h"] {
        let out = maykr(&[flag]);
        assert_eq!(out.code, 0);
        assert!(
            out.stdout.starts_with("usage: maykr <command>"),
            "{}",
            out.stdout
        );
        let head = format!("commands[{}]{{command,for,does}}:", COMMANDS.len());
        assert!(out.stdout.contains(&head), "{}", out.stdout);
        for command in COMMANDS {
            let row = format!("\n  {},{},", command.name(), command.who.as_str());
            assert!(out.stdout.contains(&row), "{row}");
        }
    }
}

#[test]
fn every_command_has_a_help_of_its_own_with_usage_flags_and_examples() {
    for command in COMMANDS {
        let mut line: Vec<&str> = command.path.to_vec();
        line.push("--help");
        let out = maykr(&line);
        assert_eq!(out.code, 0, "{}", command.name());
        let usage = format!("usage: maykr {}", command.name());
        assert!(out.stdout.starts_with(&usage), "{}", out.stdout);
        assert!(out.stdout.contains("\ndoes: "), "{}", out.stdout);
        for flag in command.flags {
            assert!(
                out.stdout.contains(&format!("--{}", flag.name)),
                "{}",
                out.stdout
            );
            assert!(!flag.does.is_empty());
        }
        assert!(
            !command.examples.is_empty(),
            "{} has no example",
            command.name()
        );
        for example in command.examples {
            assert!(out.stdout.contains(example), "{}", out.stdout);
            assert!(
                example.starts_with(&format!("maykr {}", command.name())),
                "{example}"
            );
        }
        // The help of one command is about that command alone.
        assert!(out.stdout.lines().count() < 20, "{}", out.stdout);
        // `-h` is the same, and so is the flag in front of the arguments.
        let mut short: Vec<&str> = command.path.to_vec();
        short.push("-h");
        assert_eq!(maykr(&short).stdout, out.stdout);
    }
}

/// Nobody here knows by which service the Slayer's phone rings.
#[test]
fn whoever_asks_the_slayer_is_told_that_the_question_may_leave_the_host() {
    let out = maykr(&["ask", "--help"]);
    let does = out.stdout.lines().find(|line| line.starts_with("does: "));
    let does = does.expect("what it does");
    assert!(
        does.contains("phone") && does.contains("no secret"),
        "{does}"
    );
}

#[test]
fn the_first_word_of_two_gives_the_help_of_its_commands() {
    let out = maykr(&["dep", "--help"]);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.contains("maykr dep add <bead> <on>"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("maykr dep remove <bead> <on>"),
        "{}",
        out.stdout
    );
    // Without the second word it is a usage error that names the words.
    let said = wrong(&["dep"]);
    assert!(
        said.contains("`maykr dep` needs one of: add, remove"),
        "{said}"
    );
    let said = wrong(&["label", "rename", "a", "b"]);
    assert!(
        said.contains("unknown command \\\"label rename\\\""),
        "{said}"
    );
    assert!(said.contains("maykr label add <bead> <label>"), "{said}");
}

#[test]
fn an_unknown_command_is_refused() {
    let said = wrong(&["frobnicate"]);
    assert!(said.contains("unknown command"), "{said}");
    assert!(
        said.contains("Run `maykr --help` for the commands"),
        "{said}"
    );
}

#[test]
fn an_unknown_flag_is_refused_by_name_for_every_command_with_the_flags_it_has() {
    for command in COMMANDS {
        let mut line: Vec<&str> = command.path.to_vec();
        line.push("--frobnicate");
        let said = wrong(&line);
        let named = format!("unknown flag --frobnicate for `{}`", command.name());
        assert!(said.contains(&named), "{said}");
        assert!(
            said.contains(&format!("valid flags for `{}`: ", command.name())),
            "{said}"
        );
        for flag in command.flags {
            assert!(said.contains(&format!("--{}", flag.name)), "{said}");
        }
        assert!(
            said.contains("(--json, --project, --help always allowed)"),
            "{said}"
        );
    }
    // A flag of one command is unknown to the next.
    let said = wrong(&["ready", "--state", "open"]);
    assert!(said.contains("unknown flag --state for `ready`"), "{said}");
    assert!(said.contains("--limit, --fields"), "{said}");
    // Before the command only the flags every command takes.
    let said = wrong(&["--state", "open", "list"]);
    assert!(said.contains("unknown flag --state"), "{said}");
    let said = wrong(&["list", "-x"]);
    assert!(said.contains("unknown flag -x for `list`"), "{said}");
}

#[test]
fn an_argument_that_is_missing_or_too_many_is_named() {
    let said = wrong(&["show"]);
    assert!(said.contains("`maykr show` needs <bead>"), "{said}");
    assert!(said.contains("usage: maykr show <bead> [--full]"), "{said}");
    let said = wrong(&["post", "uac@maykr"]);
    assert!(said.contains("`maykr post` needs <text>"), "{said}");
    // A text of two words without quotes.
    let said = wrong(&["comment", "maykr-1", "two", "words"]);
    assert!(said.contains("unexpected argument \\\"words\\\""), "{said}");
    assert!(
        said.contains("Quote a text of more than one word"),
        "{said}"
    );
    let said = wrong(&["inbox", "all"]);
    assert!(said.contains("unexpected argument"), "{said}");
}

#[test]
fn a_flag_without_its_value_twice_or_with_a_value_it_does_not_take_is_refused() {
    let said = wrong(&["list", "--state"]);
    assert!(said.contains("--state needs a value: <state>"), "{said}");
    let said = wrong(&["list", "--state", "open", "--state", "closed"]);
    assert!(said.contains("--state is given twice"), "{said}");
    let said = wrong(&["show", "maykr-1", "--full=yes"]);
    assert!(said.contains("--full takes no value"), "{said}");
    let said = wrong(&["--project"]);
    assert!(said.contains("--project needs a value"), "{said}");
}

#[test]
fn a_value_that_is_not_what_it_must_be_is_refused_before_the_daemon_is_asked() {
    let cases: [&[&str]; 14] = [
        &["show", "Not A Bead"],
        &["post", "nobody", "Hello"],
        &["ack", "seven"],
        &["reply", "-", "Hello"],
        &["renew", "--claim", "one"],
        &["renew"],
        &["list", "--state", "done"],
        &["list", "--kind", "story"],
        &["list", "--limit", "many"],
        &["list", "--fields", "parent,colour"],
        &["changes", "--since", "yesterday"],
        &["create", "story", "A title"],
        &["report", "done", "--head", "not-a-commit"],
        &["rule", "explain", "r3"],
    ];
    for line in cases {
        wrong(line);
    }
    let said = wrong(&["list", "--fields", "parent,colour"]);
    assert!(
        said.contains("parent, labels, dependencies, assigned, owner"),
        "{said}"
    );
    let said = wrong(&["--project", "Not A Key", "list"]);
    assert!(said.contains("maykr project list"), "{said}");
}

#[test]
fn a_command_that_needs_one_of_several_flags_says_which() {
    let said = wrong(&["report", "waiting"]);
    assert!(
        said.contains("exactly one of --bead, --seat, --slayer"),
        "{said}"
    );
    wrong(&["report", "waiting", "--slayer", "--bead", "maykr-1"]);
    let said = wrong(&["report", "gave-up"]);
    assert!(said.contains("--reason is required"), "{said}");
    wrong(&["report", "gave-up", "--reason", "  "]);
    let said = wrong(&["update", "maykr-1"]);
    assert!(said.contains("nothing to change"), "{said}");
    let said = wrong(&["update", "maykr-1", "--set", "novalue"]);
    assert!(said.contains("--set takes key=value"), "{said}");
    for more in [&["--title", "New"][..], &["--no-parent"]] {
        let said = wrong(&[&["update", "maykr-1", "--parent", "maykr-2"], more].concat());
        assert!(said.contains("a move is a command of its own"), "{said}");
    }
    let said = wrong(&["answer", "maykr-1"]);
    assert!(said.contains("--option, --text or both"), "{said}");
    let said = wrong(&["login", "--challenge", "c"]);
    assert!(said.contains("--challenge and --proof together"), "{said}");
    let said = wrong(&["notify", "maykr-1", "Decide!", "--kind", "decision"]);
    assert!(said.contains("maykr ask"), "{said}");
    // There is one `report` per way to end; which one is never guessed.
    let said = wrong(&["report"]);
    assert!(
        said.contains("needs one of: done, waiting, gave-up"),
        "{said}"
    );
}

#[test]
fn with_json_a_usage_error_is_json() {
    let out = maykr(&["list", "--stat", "open", "--json"]);
    assert_eq!(out.code, USAGE);
    let error: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
    assert_eq!(error["error"]["code"], "usage");
    assert_eq!(error["error"]["message"], "unknown flag --stat for `list`");
    assert!(
        error["help"][0]
            .as_str()
            .unwrap()
            .starts_with("valid flags for `list`")
    );
    assert_eq!(out.stdout.lines().count(), 1);
}

/// The command lines of `maykr` a text shows, between backticks and in code
/// blocks. `maykrd` and `maykr-hud` are other programs.
pub(super) fn shown_in(text: &str) -> Vec<String> {
    let (mut code, mut prose) = (Vec::new(), Vec::new());
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            code.push(line);
        } else {
            // A line that is set in is a code block, or goes on with a list.
            code.extend(line.strip_prefix("    ").filter(|line| !line.contains('`')));
            prose.push(line);
        }
    }
    let prose = prose.join(" ");
    let even = prose.matches('`').count().is_multiple_of(2);
    assert!(even && !fenced, "a backtick is not closed: {text}");
    code.extend(prose.split('`').skip(1).step_by(2));

    let mut shown = Vec::new();
    for code in code {
        let words: Vec<&str> = code.split_whitespace().collect();
        // Every `maykr` begins a line of its own: `cd x && maykr list`.
        let lines = words.split(|word| *word == "maykr").skip(1);
        shown.extend(lines.map(|line| format!("maykr {}", line.join(" "))));
    }
    shown
}

/// The name of a flag, given as `--name` or as `--name=value`.
fn flag_name(word: &str) -> Option<&str> {
    word.strip_prefix("--")?.split('=').next()
}

/// What is wrong with a command line a text shows, if anything is: the CLI
/// has no such command, or the command no such flag. A text may name a
/// command without its arguments, so what is missing is not said.
pub(super) fn problem(shown: &str) -> Option<String> {
    // What every command takes may stand anywhere, its value behind it.
    let mut words = Vec::new();
    let mut given = shown.split_whitespace().skip(1);
    while let Some(word) = given.next() {
        let name = flag_name(word);
        match GLOBAL.iter().find(|flag| Some(flag.name) == name) {
            None => words.push(word),
            Some(flag) if flag.value.is_some() && !word.contains('=') => drop(given.next()),
            Some(_) => {}
        }
    }
    // Nothing else: the home view, or the help of the program.
    let first = words.first()?;
    // The command is the longest path the first words spell.
    let command = COMMANDS
        .iter()
        .filter(|command| words.starts_with(command.path))
        .max_by_key(|command| command.path.len());
    let Some(command) = command else {
        // The first word of two, alone, means every command it begins, and
        // `report done|waiting` means the two.
        let group = COMMANDS.iter().any(|command| command.path[0] == *first);
        let mut seconds = words
            .iter()
            .skip(1)
            .take(1)
            .flat_map(|word| word.split('|'));
        let known = group && seconds.all(|second| command_at(&[first, second]).is_some());
        return (!known).then(|| format!("`{shown}` names no command"));
    };
    let mut flags = words.iter().filter_map(|word| flag_name(word));
    let unknown = flags.find(|name| !command.flags.iter().any(|flag| flag.name == *name))?;
    Some(format!("`{shown}`: {} has no --{unknown}", command.name()))
}

#[test]
fn a_command_or_a_flag_the_cli_does_not_have_is_found_wherever_a_text_shows_it() {
    let wrong = |text: &str| -> Vec<String> {
        let shown = shown_in(text);
        shown.iter().filter_map(|line| problem(line)).collect()
    };
    for (text, said) in [
        ("Run `maykr frobnicate` now.", "names no command"),
        ("Run `maykr label rename <bead>`.", "names no command"),
        (
            "End it with `maykr report done|wating`.",
            "names no command",
        ),
        ("Run `maykr ready --state open`.", "ready has no --state"),
        // Over the end of a line, and behind something else.
        ("Run `maykr list\n--stat open`.", "list has no --stat"),
        (
            "`cd widget && maykr onboard --chek \"true\"`",
            "onboard has no --chek",
        ),
        ("`maykr brief && maykr begin`", "names no command"),
        // In a code block of either kind.
        ("Run:\n\n```\nmaykr frobnicate\n```\n", "names no command"),
        ("Run:\n\n    maykr show <bead> --all\n", "show has no --all"),
        // Prose that is set in like code is read as prose too.
        ("-   One.\n    Run `maykr frobnicate`.", "names no command"),
    ] {
        let wrong = wrong(text);
        assert_eq!(wrong.len(), 1, "{text}: {wrong:?}");
        assert!(wrong[0].contains(said), "{text}: {wrong:?}");
    }
    for (text, lines) in [
        // The program, its home view, its help, and what every command takes.
        (
            "`maykr`, `maykr --help`, `maykr --json`, `maykr show <bead> --help`",
            4,
        ),
        (
            "`maykr --project <key> list --json`, `maykr list --project=<key> --state open`",
            2,
        ),
        // Two words, one of two alone, and a choice of second words.
        (
            "`maykr notify list`, `maykr report`, `maykr report done|waiting|gave-up`",
            3,
        ),
        // Other programs, and what is no code.
        (
            "`maykrd check --frobnicate`, `maykr-hud`, `you: slayer`, maykr frobnicate",
            0,
        ),
    ] {
        assert_eq!(shown_in(text).len(), lines, "{text}: {:?}", shown_in(text));
        assert_eq!(wrong(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn every_command_and_flag_the_shipped_role_prompts_name_is_one_the_cli_has() {
    let mut seen = 0;
    for (role, text) in maykr_daemon::files::DEFAULT_ROLES {
        for shown in shown_in(text) {
            assert_eq!(problem(&shown), None, "{role}");
            seen += 1;
        }
    }
    assert!(
        seen > 20,
        "the prompts name the commands of the CLI: {seen}"
    );
}
