//! `maykr guide`: the ways that take several commands, as text of the
//! program. It asks the daemon nothing and prints what is written.

use std::collections::BTreeMap;
use std::path::Path;

use maykr_api::{Api, CameFrom, Credentials, InMemory, Request, Settings, Trust};
use maykr_cli::args::For;
use maykr_cli::commands::command;
use maykr_cli::guide::GUIDES;
use maykr_cli::toon::value;
use maykr_cli::{Env, PROJECT_ENV, TOKEN_FILE_ENV, USAGE};
use serde_json::{Value, json};

use super::usage::{Never, maykr, problem, shown_in, wrong};
use super::{BIN, T0, empty, mission, project};

/// The guides as they are written: the name of each file and its text.
fn written() -> BTreeMap<String, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("guides");
    let files = std::fs::read_dir(dir).expect("the guides");
    let paths = files.map(|file| file.expect("a file").path());
    let guides = paths.filter(|path| path.extension().is_some_and(|end| end == "md"));
    guides
        .map(|path| {
            let name = path.file_stem().and_then(|name| name.to_str());
            let text = std::fs::read_to_string(&path).expect("a text");
            (name.expect("a name").to_owned(), text)
        })
        .collect()
}

#[test]
fn guide_lists_every_guide_with_when_to_read_it() {
    let out = maykr(&["guide"]);
    assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
    let mut wanted = format!("guides[{}]{{name,when}}:\n", GUIDES.len());
    for guide in GUIDES {
        assert!(!guide.when.is_empty(), "{}", guide.name);
        wanted.push_str(&format!("  {},{}\n", guide.name, value(guide.when)));
    }
    wanted.push_str("help[1]: Run `maykr guide <name>` to read one\n");
    assert_eq!(out.stdout, wanted);
}

#[test]
fn a_guide_is_printed_as_it_is_written() {
    for (name, text) in written() {
        let out = maykr(&["guide", &name]);
        assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
        assert_eq!(out.stdout, text);
    }
}

#[test]
fn every_guide_file_is_in_the_list() {
    let listed: Vec<&str> = GUIDES.iter().map(|guide| guide.name).collect();
    let mut sorted = listed.clone();
    sorted.sort_unstable();
    let files = written();
    let files: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(sorted, files);
}

#[test]
fn a_guide_needs_no_daemon_no_token_and_no_project() {
    // What stops another command: no login, a session whose token is gone,
    // and a Project whose key is none.
    let nobody = Env::new(BIN);
    let over = Env::new(BIN).with(TOKEN_FILE_ENV, "/nowhere/token");
    let nowhere = Env::new(BIN).with(PROJECT_ENV, "Not A Key");
    // The examples of its help are the command lines.
    let examples = command(&["guide"]).expect("the command").examples;
    for env in [nobody, over, nowhere] {
        for example in examples {
            let args: Vec<String> = example.split(' ').skip(1).map(str::to_owned).collect();
            let out = maykr_cli::run(&args, &env, &mut Never);
            assert_eq!(out.code, 0, "{example}, {env:?}: {}", out.stdout);
        }
    }
}

#[test]
fn an_unknown_guide_is_refused_with_the_names_there_are() {
    // An empty name is a name, not the wish for the list.
    for name in ["frobnicate", "Onboard", ""] {
        let said = wrong(&["guide", name]);
        for guide in GUIDES {
            assert!(said.contains(guide.name), "{said}");
        }
        assert!(said.contains("Run `maykr guide` to see"), "{said}");
    }
    let said = wrong(&["guide", "onboard", "now"]);
    assert!(said.contains("unexpected argument"), "{said}");
}

#[test]
fn with_json_the_list_and_a_guide_are_one_line() {
    let one_line = |args: &[&str]| -> Value {
        let out = maykr(args);
        assert_eq!(out.code, 0, "{}", out.stdout);
        assert_eq!(out.stdout.lines().count(), 1, "{}", out.stdout);
        serde_json::from_str(&out.stdout).expect(&out.stdout)
    };
    let listed: Vec<Value> = GUIDES
        .iter()
        .map(|guide| json!({ "name": guide.name, "when": guide.when }))
        .collect();
    let wanted = json!({ "type": "guides", "guides": listed });
    assert_eq!(one_line(&["guide", "--json"]), wanted);
    for guide in GUIDES {
        let wanted = json!({
            "type": "guide",
            "name": guide.name,
            "when": guide.when,
            "text": guide.text,
        });
        assert_eq!(one_line(&["guide", guide.name, "--json"]), wanted);
    }
}

#[test]
fn with_json_an_unknown_guide_is_refused_in_one_line_of_json() {
    // Wherever the flag stands: who asked for JSON reads no other answer.
    for line in [
        ["guide", "frobnicate", "--json"],
        ["--json", "guide", "frobnicate"],
    ] {
        let out = maykr(&line);
        assert_eq!(out.code, USAGE, "{}", out.stdout);
        assert_eq!(out.stdout.lines().count(), 1, "{}", out.stdout);
        let said: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
        assert_eq!(said["error"]["code"], "usage");
        let message = said["error"]["message"].as_str().expect("a message");
        for guide in GUIDES {
            assert!(message.contains(guide.name), "{message}");
        }
        let help = json!(["Run `maykr guide` to see when to read each"]);
        assert_eq!(said["help"], help);
    }
}

#[test]
fn the_help_marks_the_guides_for_a_session_and_the_slayer_alike() {
    // The home view sends an agent to a guide, and that guide tells it to
    // leave a command marked `slayer` alone until the Slayer asks for it.
    assert_eq!(command(&["guide"]).expect("the command").who, For::Both);
    let help = maykr(&["--help"]).stdout;
    assert!(help.contains("\n  guide,both,"), "{help}");
}

#[test]
fn the_help_of_the_program_names_every_guide() {
    let names: Vec<&str> = GUIDES.iter().map(|guide| guide.name).collect();
    let step = format!(
        "\n  Run `maykr guide <name>` for a way that takes several commands: {}\n",
        names.join(", ")
    );
    let help = maykr(&["--help"]).stdout;
    assert!(help.contains(&step), "{help}");
}

#[test]
fn the_home_view_sends_an_agent_the_daemon_takes_for_the_slayer_to_the_guide_first() {
    let first = "Run `maykr guide no-seat` first if you are an agent: \
                 the daemon takes you for the Slayer";
    let leads = |home: &str| {
        assert!(home.contains("\nyou: slayer\n"), "{home}");
        let mut lines = home.lines().skip_while(|line| !line.starts_with("help["));
        assert_eq!(lines.nth(1).map(str::trim), Some(first), "{home}");
    };
    // An agent started by hand uses the login of the device, as the Slayer
    // does. Before the first Project, and with one.
    let w = empty();
    leads(&w.toon(&w.slayer, &[]));
    let (w, _) = project();
    leads(&w.toon(&w.slayer, &[]));
    // Where nobody has to log in it needs no token at all, by the socket
    // in the daemon's home.
    let open = Settings {
        trust: Trust::None,
        ..Settings::default()
    };
    let (projects, tokens) = (w.projects.clone(), w.tokens.clone());
    let mut api = Api::new(projects, tokens, w.proof.clone(), open);
    let mut daemon = InMemory::new(|asked: &Request, who: &Credentials| {
        let who = Credentials {
            from: CameFrom::Socket,
            ..who.clone()
        };
        api.answer(asked, &who, T0)
    });
    leads(&maykr_cli::run(&[], &Env::new(BIN), &mut daemon).stdout);
    // A Session has a seat, and a role file that says what it does.
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let home = m.w.toon(&session, &[]);
    assert!(!home.contains("maykr guide"), "{home}");
}

/// A guide in one line, wherever its lines end.
fn read(name: &str) -> String {
    let out = maykr(&["guide", name]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    out.stdout.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_guide_without_a_seat_says_that_an_agent_never_steers() {
    let text = read("no-seat");
    // The rule goes by the marks of the help, not by a list: more commands
    // of the Slayer will come.
    let [agent, both, slayer] = [For::Agent, For::Both, For::Slayer].map(For::as_str);
    let marks = format!("`maykr --help` marks each command `{agent}`, `{both}` or `{slayer}`");
    let asked =
        format!("One marked `{slayer}` you run only when the Slayer asks for it in this chat");
    for must in [
        // The daemon takes it for the Slayer, and it is not.
        "`you: slayer`",
        "You are not the Slayer",
        &marks,
        &asked,
        "`(Slayer only)`",
        "`maykr apply`, `maykr answer` and `maykr dismiss` you never run, even when asked",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
    for never in ["apply", "answer", "dismiss"] {
        assert_eq!(command(&[never]).expect(never).who, For::Slayer);
    }
}

#[test]
fn the_guide_to_onboard_leaves_the_go_to_the_slayer() {
    let text = read("onboard");
    for must in [
        "only the Slayer applies a go",
        "You never run `maykr apply`",
        // One yes declares the Project. It is not a yes to the work.
        "The yes of step 3 was for the Project, not for the go",
        "`maykr guide no-seat`",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
}

/// The same guide serves the onboarding session the daemon opens and an
/// agent the Slayer opened by hand in the checkout.
#[test]
fn the_guide_to_onboard_is_for_the_session_the_daemon_opens_too() {
    let text = read("onboard");
    for must in [
        // Where it is read, and what the session was told already.
        "`maykr onboard open <path> --apply`",
        "your first message names what the Slayer chose",
        "key, remote, base, old beads or not",
        "do not ask for them again",
        // The old beads go with the Project, in the one apply.
        "`--adopt-from <directory>`",
        "the one `--apply` brings the Project and its old beads",
        // The repository's own word to agents is changed with a yes, on a
        // branch, and never pushed without one.
        "`AGENTS.md`",
        "the files they include",
        "`maykr guide` for the ways, `maykr ready` for what can start",
        "Show the diff",
        "commit it on a branch of its own",
        "Never push without a yes for that one push",
        // The status card, then the UAC, then the end.
        "`maykr briefing` names the command that writes it",
        "`o` in `maykr-hud`",
        "`maykr onboard close <key>`",
        // And the rule it began with.
        "you show a preview, and only the Slayer applies a go",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
    // The steps come in this order.
    let order = [
        "Run `maykr onboard`",
        "Choose the check",
        "ends with `--apply`",
        "instruction files",
        "status card",
        "`maykr open uac`",
        "`maykr onboard close <key>`",
    ];
    let mut from = 0;
    for step in order {
        let at = text[from..].find(step);
        let at = at.unwrap_or_else(|| panic!("{step:?} does not come in its turn:\n{text}"));
        from += at;
    }
}

/// A seat can be taken by hand still. A way that is told is the one that
/// needs no terminal opened before.
/// The old ids are seen for certain only when the old tool was run, and the
/// key cannot be changed once the Project is there.
#[test]
fn the_guide_to_onboard_settles_the_key_before_the_apply() {
    let text = read("onboard");
    let asks = text
        .find("old ids that have another word than the key")
        .expect("it is said");
    let applies = text.find("On the Slayer's yes run the command line");
    assert!(Some(asks) < applies, "{text}");
    for must in [
        "the preview with the other `--key`",
        "`maykr onboard close <key>`: the key of your first message",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
}

/// The checkout is the Slayer's own, with whatever they left in it.
#[test]
fn the_guide_to_onboard_touches_nothing_of_a_checkout_that_is_being_worked_in() {
    let text = read("onboard");
    for must in [
        "`git status`",
        "Never stash, reset or clean",
        "name the files you changed in the commit",
        "has changes of the Slayer's",
        "back to the branch",
        "For a main line that takes no push, offer to push the branch",
        "the worktree of the base",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
}

#[test]
fn the_guide_to_onboard_names_the_command_that_opens_the_uac_and_whose_it_is() {
    let text = read("onboard");
    let opens = "`maykr open uac` opens the UAC to talk to; the Slayer runs it";
    assert!(text.contains(opens), "{text}");
    for guide in GUIDES {
        for old in ["maykr seat open", "maykr seat take"] {
            assert!(!guide.text.contains(old), "{} names {old}", guide.name);
        }
    }
}

#[test]
fn the_guide_to_onboard_says_what_a_try_of_the_check_in_the_chat_does_not_show() {
    let text = read("onboard");
    for must in [
        // What a check is given where the daemon runs it.
        "in a clean tree, with its own PATH and no other variable of this shell",
        // The line takes the variables away and no more. A check that passes
        // by the PATH or by the files of the chat is red at the first gate.
        "`env -i PATH=\"$PATH\" /bin/sh -c \"<command>\"`",
        "it keeps your PATH and this tree",
        "a file that is not committed",
        "a program the daemon's PATH may not have",
    ] {
        assert!(text.contains(must), "{must:?} is not in {text}");
    }
}

#[test]
fn every_command_and_flag_a_guide_names_is_one_the_cli_has() {
    for guide in GUIDES {
        let shown = shown_in(guide.text);
        // What one command does needs no guide.
        assert!(shown.len() > 1, "{} names {shown:?}", guide.name);
        for line in shown {
            assert_eq!(problem(&line), None, "{}", guide.name);
            // Another guide it sends on to is one there is.
            let other = line.strip_prefix("maykr guide ");
            if let Some(other) = other.filter(|other| !other.is_empty()) {
                assert_eq!(maykr(&["guide", other]).code, 0, "{}: {line}", guide.name);
            }
        }
    }
}

#[test]
fn a_guide_is_no_longer_than_a_role_prompt_and_holds_no_date_that_goes_stale() {
    for guide in GUIDES {
        let (name, text) = (guide.name, guide.text);
        // The limits of the role files maykr ships.
        assert!(text.lines().count() <= 40, "{name}: too long to be read");
        for line in text.lines() {
            assert!(line.len() <= 100, "{name}: {line}");
        }
        assert_eq!(time_sensitive(text), None, "{name}");
    }
}

/// Dates that will go stale: `August 2025`, `before 2026`, `as of 2026`.
/// From the guides of vega 1.0 (`crates/vega-plugin/src/lib.rs`).
fn time_sensitive(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    const MARKERS: [&str; 4] = ["before", "after", "until", "of"];
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    words.windows(2).find_map(|pair| {
        let year = pair[1].len() == 4
            && pair[1].starts_with("20")
            && pair[1].chars().all(|c| c.is_ascii_digit());
        let lead = MONTHS.contains(&pair[0].as_str()) || MARKERS.contains(&pair[0].as_str());
        (year && lead).then(|| format!("{} {}", pair[0], pair[1]))
    })
}

#[test]
fn a_date_that_goes_stale_is_found_and_one_that_does_not_is_let_be() {
    let found = |text: &str| time_sensitive(text);
    assert_eq!(found("Before 2026 use v1."), Some("before 2026".into()));
    assert_eq!(found("Changed in August 2025."), Some("august 2025".into()));
    assert_eq!(found("Escape with `\\n` or a 2026-10-08 stamp."), None);
}
