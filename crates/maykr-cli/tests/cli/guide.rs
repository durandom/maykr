//! `maykr guide`: the ways that take several commands, as text of the
//! program. It asks the daemon nothing and prints what is written.

use std::collections::BTreeMap;
use std::path::Path;

use maykr_cli::commands::command;
use maykr_cli::guide::GUIDES;
use maykr_cli::toon::value;
use maykr_cli::{Env, PROJECT_ENV, TOKEN_FILE_ENV};
use serde_json::{Value, json};

use super::BIN;
use super::usage::{Never, maykr, wrong};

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
    // Nobody at all, a session whose token is gone, and a Project that is
    // none: each of them stops every other command.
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
