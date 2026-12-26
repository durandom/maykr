//! `maykr project adopt` and `maykr onboard --adopt`: old beads come over
//! from a file. The preview asks the daemon nothing. What the file looks
//! like is not known here: a made-up reader stands in for the adapter.

use std::path::Path;

use maykr_api::{Envelope, Response, Transport, TransportError};
use maykr_cli::{Env, OldStore, Output, TOKEN_ENV};
use maykr_client::checkout::Checkout;
use maykr_core::{Actor, Backlog, BeadKind, BeadStore, LeftOut, OldBead};
use serde_json::{Value, json};

use super::{BIN, World, empty, mission, nobody, parsed, project, text};

/// How the file is made, in the words of the adapter of these tests.
pub const HOW: &str = "Ask the old tool for a file. Keep it outside the checkout.";

fn old(id: &str, title: &str) -> OldBead {
    OldBead::new(parsed(id), BeadKind::Task, title)
}

/// The files there are, by their names.
fn read(path: &Path) -> Result<Backlog, String> {
    let done = OldBead {
        closed: true,
        parent: Some(parsed("shop-7qd")),
        ..old("shop-7qd.1", "Paint the door")
    };
    let left_out = |what: &str, count| LeftOut {
        what: what.to_owned(),
        count,
    };
    let beads = match path.to_str().unwrap_or_default() {
        "../old.jsonl" => vec![
            OldBead::new(parsed("shop-7qd"), BeadKind::Epic, "Open the shop"),
            done,
            OldBead {
                dependencies: [parsed("shop-9")].into(),
                ..old("shop-3", "Say hello, and mean it")
            },
        ],
        "odd title.jsonl" => vec![old("shop-1", "\u{1b}[31mRed\u{7}\nand\u{9b}2J more\u{0}")],
        "many.jsonl" => (0..140).map(|n| old(&format!("shop-{n}"), "One")).collect(),
        "huge.jsonl" => vec![OldBead {
            description: "x".repeat(4 * 1024 * 1024),
            ..old("shop-1", "Long")
        }],
        "wrong.jsonl" => return Err("wrong.jsonl, line 3 cannot be read: no title".to_owned()),
        other => return Err(format!("{other} cannot be read: it is not there. {HOW}")),
    };
    Ok(Backlog {
        beads,
        left_out: vec![left_out("agent beads", 2), left_out("steering labels", 1)],
    })
}

/// An environment that can read old beads.
pub fn env() -> Env {
    Env::new(BIN).with_old_store(OldStore {
        read,
        how: HOW,
        here: false,
    })
}

fn slayer(w: &World) -> Env {
    env().with(TOKEN_ENV, &w.slayer)
}

fn json_of(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

#[test]
fn without_apply_the_daemon_is_asked_nothing_and_the_open_beads_are_shown() {
    // Nobody is logged in, and there is no Project: a request would fail.
    let w = nobody();
    let out = w.run_in(&env(), &["project", "adopt", "shop", "../old.jsonl"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(
        out.stdout,
        "adopt: preview, nothing is written yet\n\
         project: shop\n\
         from: ../old.jsonl\n\
         old_beads: 3 (2 open, 1 closed)\n\
         open[2]{bead,kind,title}:\n  \
           shop-7qd,epic,Open the shop\n  \
           shop-3,task,\"Say hello, and mean it\"\n\
         left_out[2]{what,count}:\n  \
           agent beads,2\n  \
           steering labels,1\n\
         help[1]: Show this to the Slayer. On their yes run `maykr project adopt shop \
         ../old.jsonl --apply`\n"
    );

    let line = ["project", "adopt", "shop", "../old.jsonl", "--json"];
    let said = json_of(&w.run_in(&env(), &line));
    assert_eq!(said["type"], "adopt_preview");
    assert_eq!(said["project"], "shop");
    assert_eq!(said["old_beads"], json!({ "open": 2, "closed": 1 }));
    let first = json!({ "bead": "shop-7qd", "kind": "epic", "title": "Open the shop" });
    assert_eq!(said["open"][0], first);
    assert_eq!(said["left_out"][1]["what"], "steering labels");
    assert!(text(&said["help"][0]).ends_with("--apply`"));
}

#[test]
fn with_apply_the_beads_come_over_and_the_answer_says_which_did_not() {
    let (w, tracker) = project();
    let line = ["project", "adopt", "maykr", "../old.jsonl", "--apply"];
    let out = w.run_in(&slayer(&w), &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(
        out.stdout,
        "project: maykr\n\
         adopted: 3 (2 open, 1 closed)\n\
         there_already: 0\n\
         left_out[2]{what,count}:\n  \
           agent beads,2\n  \
           steering labels,1\n\
         dropped[1]{from,to}:\n  \
           shop-3,shop-9\n\
         help[2]:\n  \
           A link in `dropped` was not made: the other bead did not come over, or one of them \
         would wait for itself\n  \
           Run `maykr list --label adopted --state open --project maykr`. Nothing starts without \
         a go\n"
    );
    // What the hint names shows them, and the tracker was told.
    let list = ["list", "--label", "adopted", "--state", "open"];
    let listed = w.slayer(&list);
    assert_eq!(listed["total"], 2);
    assert_eq!(w.store().show(&tracker).unwrap().comments.len(), 1);

    // An id that is in use here is said, too.
    let mut store = w.store();
    let new = maykr_core::NewBead::new(BeadKind::Task, "Made here");
    let here = store.create(&Actor::Slayer, new, w.now()).unwrap();
    let taken = maykr_cli::render::reply(
        &maykr_api::Reply::ProjectAdopted {
            project: parsed("maykr"),
            adopted: maykr_api::AdoptedView {
                open: 0,
                closed: 0,
                there: 3,
                taken: vec![here.clone()],
                dropped: Vec::new(),
                not_cleaned: None,
            },
            left_out: Vec::new(),
        },
        &maykr_cli::render::Ctx {
            command: maykr_cli::commands::command(&["project", "adopt"]).unwrap(),
            parsed: &Default::default(),
            project: None,
            by_hand: false,
        },
    );
    let expected = format!(
        "project: maykr\nadopted: 0 (0 open, 0 closed)\nthere_already: 3\ntaken[1]: {here}\n\
         help[2]:\n  An id in `taken` belongs to another bead here: the old one did not come over\n"
    );
    assert!(taken.starts_with(&expected), "{taken}");
}

#[test]
fn a_file_that_is_missing_or_wrong_is_said_before_the_daemon_is_asked() {
    let w = nobody();
    let run = |line: &[&str]| {
        let out = w.run_in(&env(), line);
        assert_eq!(out.code, 2, "{}", out.stdout);
        let line: Vec<&str> = line.iter().copied().chain(["--json"]).collect();
        text(&json_of(&w.run_in(&env(), &line))["error"]["message"]).to_owned()
    };
    // Whoever has no file is told how one is made: by the command itself
    // when none is named, and by the reader when it is not there.
    for line in [
        &["project", "adopt", "shop"][..],
        &["project", "adopt", "shop", "--apply"],
        &["project", "adopt", "shop", "nowhere.jsonl"],
        &["onboard", "--adopt", "nowhere.jsonl"],
    ] {
        let message = run(line);
        assert!(message.ends_with(HOW), "{line:?}: {message}");
    }
    let message = run(&["project", "adopt", "shop", "wrong.jsonl", "--apply"]);
    assert_eq!(message, "wrong.jsonl, line 3 cannot be read: no title");
    // A key that is none, whatever the file.
    let message = run(&["project", "adopt", "No Key", "../old.jsonl"]);
    assert!(message.contains("project key"), "{message}");
}

#[test]
fn a_backlog_too_large_for_one_request_is_refused_before_it_is_sent() {
    struct Never;
    impl Transport for Never {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            panic!("the daemon was asked");
        }
    }
    let lines: [&[&str]; 4] = [
        &["project", "adopt", "shop", "huge.jsonl"],
        &["project", "adopt", "shop", "huge.jsonl", "--apply"],
        &["onboard", "--adopt", "huge.jsonl"],
        &[
            "onboard",
            "--key",
            "shop",
            "--remote",
            "/srv/shop.git",
            "--check",
            "true",
            "--adopt",
            "huge.jsonl",
            "--apply",
        ],
    ];
    for line in lines {
        let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
        let out = maykr_cli::run(&args, &env(), &mut Never);
        assert_eq!(out.code, 2, "{line:?}: {}", out.stdout);
        // How large it is, how much is allowed, and what not to do about it.
        for said in ["4097 KiB", "4032 KiB", "nothing was sent", "Do not split"] {
            assert!(out.stdout.contains(said), "{said}: {}", out.stdout);
        }
    }
}

/// A title is what anybody wrote into the old store. On a terminal it must
/// not do anything.
#[test]
fn an_old_title_is_printed_without_its_control_characters() {
    let w = nobody();
    let line = ["project", "adopt", "shop", "odd title.jsonl"];
    let out = w.run_in(&env(), &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let title = "  shop-1,task,\" [31mRed \\nand 2J more \"\n";
    assert!(out.stdout.contains(title), "{}", out.stdout);
    let odd = |c: char| c.is_control() && c != '\n';
    assert!(!out.stdout.contains(odd), "{:?}", out.stdout);
    // The next command names the file as a shell reads it.
    let next = "`maykr project adopt shop 'odd title.jsonl' --apply`";
    assert!(out.stdout.contains(next), "{}", out.stdout);
}

#[test]
fn a_long_list_of_open_beads_is_cut_and_the_rest_is_counted() {
    let w = nobody();
    let line = ["project", "adopt", "shop", "many.jsonl"];
    let out = w.run_in(&env(), &line);
    assert!(out.stdout.contains("\nopen[100]{"), "{}", out.stdout);
    let more = "\nmore_open: 40 (--json shows them all)\n";
    assert!(out.stdout.contains(more), "{}", out.stdout);
    let line = ["project", "adopt", "shop", "many.jsonl", "--json"];
    let said = json_of(&w.run_in(&env(), &line));
    assert_eq!(said["open"].as_array().unwrap().len(), 140);
}

#[test]
fn a_session_adopts_nothing() {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let env = env().with(TOKEN_ENV, &session);
    let line = [
        "project",
        "adopt",
        "maykr",
        "../old.jsonl",
        "--apply",
        "--json",
    ];
    let out = m.w.run_in(&env, &line);
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert_eq!(json_of(&out)["error"]["code"], "not_slayer");
}

/// A daemon that took the request and does not answer.
struct Silent;

impl Transport for Silent {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        let waited = std::time::Duration::from_secs(110);
        Err(TransportError::NoAnswer { waited })
    }
}

/// The daemon may still be at it, and it does one request after the other:
/// the second finds what the first brought.
#[test]
fn after_no_answer_the_same_command_may_be_run_again() {
    let adopt: &[&str] = &["project", "adopt", "shop", "../old.jsonl", "--apply"];
    let onboard: &[&str] = &[
        "onboard",
        "--key",
        "shop",
        "--remote",
        "/srv/shop.git",
        "--check",
        "true",
        "--adopt",
        "../old.jsonl",
        "--apply",
    ];
    for line in [adopt, onboard] {
        let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
        let out = maykr_cli::run(&args, &env(), &mut Silent);
        assert_eq!(out.code, 1);
        let look = "Run `maykr list --label adopted --project shop` to see the old beads that \
                    came over";
        assert!(out.stdout.contains(look), "{}", out.stdout);
        let again = "or run the same command again: no bead comes twice";
        assert!(out.stdout.contains(again), "{}", out.stdout);
        assert!(!out.stdout.contains("Do not repeat it blindly"));
    }
}

/// Without old beads there is nothing that comes over: what became of the
/// Project is looked up, and nobody is sent to look for old beads.
#[test]
fn after_no_answer_an_onboarding_without_old_beads_is_looked_up_and_not_repeated() {
    let line = [
        "onboard",
        "--key",
        "shop",
        "--remote",
        "/srv/shop.git",
        "--check",
        "true",
        "--apply",
    ];
    let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
    let out = maykr_cli::run(&args, &env(), &mut Silent);
    assert_eq!(out.code, 1);
    let look = "Do not repeat it blindly. Run `maykr project list` to see the Project, if it was \
                added";
    assert!(out.stdout.contains(look), "{}", out.stdout);
    assert!(!out.stdout.contains("old beads"), "{}", out.stdout);
    assert!(!out.stdout.contains("run the same command again"));
}

#[test]
fn after_a_failed_adoption_the_next_step_is_the_same_command() {
    let (w, _) = project();
    w.store().refuse_comments(Some("the disk is full"));
    let line = ["project", "adopt", "maykr", "../old.jsonl", "--apply"];
    let out = w.run_in(&slayer(&w), &line);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains("the old beads are there"),
        "{}",
        out.stdout
    );
    let next = "help[1]: The same command may be run again, no bead comes twice. When the store \
                does not take a bead, take its line out of the file first\n";
    assert!(out.stdout.ends_with(next), "{}", out.stdout);
}

/// The checkout of a project with an old store.
fn shop() -> Checkout {
    Checkout {
        name: Some("shop".to_owned()),
        remote: Some("git@forge.example:acme/shop.git".to_owned()),
        base: Some("main".to_owned()),
        signs: Vec::new(),
    }
}

#[test]
fn onboard_names_the_flag_where_the_checkout_has_an_old_store() {
    let w = nobody();
    let help = |here: bool, flags: &[&str]| -> Vec<String> {
        let store = OldStore {
            read,
            how: HOW,
            here,
        };
        let env = Env::new(BIN).with_old_store(store).in_checkout(shop());
        let line: Vec<&str> = ["onboard", "--json"].iter().chain(flags).copied().collect();
        let said = json_of(&w.run_in(&env, &line));
        let help = said["help"].as_array().expect("help").clone();
        help.iter().map(|line| text(line).to_owned()).collect()
    };
    let named = format!(
        "This checkout has an old store. Ask the Slayer whether its beads come along: then add \
         `--adopt <file>`. {HOW}"
    );
    assert!(help(true, &["--check", "true"]).contains(&named));
    assert!(help(true, &[]).contains(&named));
    // Without one, or when it is there already, nothing is said of it.
    assert!(!help(false, &[]).contains(&named));
    let along = help(true, &["--check", "true", "--adopt", "../old.jsonl"]);
    assert_eq!(
        along,
        [
            "Show this to the Slayer. On their yes run `maykr onboard --key shop --remote \
             git@forge.example:acme/shop.git --base main --check true --adopt ../old.jsonl --apply`",
            // The last next step of every preview.
            "Run `maykr guide onboard` for the whole way, from here to the first bead"
        ]
    );
}

#[test]
fn onboard_shows_the_old_beads_and_brings_them_along_in_one_request() {
    let w = empty();
    let env = slayer(&w).in_checkout(shop());
    let flags = ["onboard", "--check", "true", "--adopt", "../old.jsonl"];
    let out = w.run_in(&env, &flags);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let part = "time_limit: 1800 s\n\
                from: ../old.jsonl\n\
                old_beads: 3 (2 open, 1 closed)\n\
                open[2]{bead,kind,title}:\n";
    assert!(out.stdout.contains(part), "{}", out.stdout);
    assert_eq!(w.slayer(&["project", "list"])["projects"], json!([]));
    let json: Vec<&str> = flags.iter().copied().chain(["--json"]).collect();
    let said = json_of(&w.run_in(&env, &json));
    assert_eq!(said["adopt"]["old_beads"]["open"], 2);

    let apply: Vec<&str> = flags.iter().copied().chain(["--apply"]).collect();
    let out = w.run_in(&env, &apply);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let part = "  gate.toml,written\n\
                adopted: 3 (2 open, 1 closed)\n\
                there_already: 0\n";
    assert!(out.stdout.contains(part), "{}", out.stdout);
    assert!(out.stdout.contains("Nothing starts without a go"));
    assert_eq!(
        w.projects
            .store(&parsed("shop"))
            .list(&Default::default())
            .unwrap()
            .len(),
        4
    );
}

/// A client that was given no reader has none: it does not guess.
#[test]
fn without_a_reader_nothing_is_adopted() {
    let w = nobody();
    let line = ["project", "adopt", "shop", "../old.jsonl"];
    let out = w.run_in(&Env::new(BIN), &line);
    assert_eq!(out.code, 2);
    assert!(out.stdout.contains("reads no old store"), "{}", out.stdout);
}
