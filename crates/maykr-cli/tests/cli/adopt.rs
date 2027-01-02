//! `maykr project adopt` and `maykr onboard --adopt`: old beads come over
//! from a file. The preview asks the daemon nothing. What the file looks
//! like is not known here: a made-up reader stands in for the adapter.

use std::cell::RefCell;
use std::path::Path;

use maykr_api::{
    Credentials, Envelope, InMemory, Part, Request, Response, Transport, TransportError, Verb,
};
use maykr_cli::{Env, OldStore, Output, TOKEN_ENV};
use maykr_client::checkout::{Checkout, Remote};
use maykr_core::{Actor, Backlog, Bead, BeadId, BeadKind, BeadStore, LeftOut, OldBead, OldComment};
use serde_json::{Value, json};

use super::{BIN, World, empty, mission, nobody, parsed, project, text};

/// How the file is made, in the words of the adapter of these tests.
pub const HOW: &str = "Ask the old tool for a file. Keep it outside the checkout.";

fn old(id: &str, title: &str) -> OldBead {
    OldBead::new(parsed(id), BeadKind::Task, title)
}

/// Sixty old beads with a long log each, more than one request may bring: all
/// of them below an epic that stands last. Two wait for each other, one for a
/// bead that is not there, and one has the id of the tracker here.
fn great() -> Vec<OldBead> {
    let said = |n: usize| OldComment {
        at: super::T0,
        text: format!("ada: {n}"),
    };
    let on = |n: usize| match n {
        1 => vec![parsed("shop-2")],
        2 => vec![parsed("shop-1")],
        3 => vec![parsed("gone-1")],
        _ => Vec::new(),
    };
    let bead = |n: usize| OldBead {
        closed: n.is_multiple_of(2),
        parent: Some(parsed("shop-0")),
        dependencies: on(n).into_iter().collect(),
        comments: (0..100).map(said).collect(),
        ..old(&format!("shop-{n}"), "One of many")
    };
    let mut beads: Vec<OldBead> = (1..59).map(bead).collect();
    beads.push(old("bead-1", "The id of the tracker"));
    beads.push(OldBead::new(parsed("shop-0"), BeadKind::Epic, "All of it"));
    beads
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
        "great.jsonl" => great(),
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

std::thread_local! {
    /// What the tool of an old store was run for: the directory and the tool.
    static EXPORTS: RefCell<Vec<(String, Option<String>)>> = const { RefCell::new(Vec::new()) };
}

/// The tool of an old store. In `../shop` it writes what `../old.jsonl`
/// holds, in `../great` as much as `great.jsonl`, and elsewhere it fails.
fn export(dir: &Path, tool: Option<&Path>) -> Result<Backlog, String> {
    let text = |path: &Path| path.display().to_string();
    let call = (text(dir), tool.map(text));
    EXPORTS.with_borrow_mut(|calls| calls.push(call));
    match text(dir).as_str() {
        "../shop" | "." | "../my shop" => read(Path::new("../old.jsonl")),
        "../great" => read(Path::new("great.jsonl")),
        "../huge" => read(Path::new("huge.jsonl")),
        other => Err(format!("{other} could not be exported: no store. {HOW}")),
    }
}

fn exports() -> Vec<(String, Option<String>)> {
    EXPORTS.take()
}

/// An environment that can read old beads.
pub fn env() -> Env {
    Env::new(BIN).with_old_store(OldStore {
        read,
        export,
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
         pieces: 1\n\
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
            page: None,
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
fn a_bead_too_large_for_one_request_is_named_before_anything_is_sent() {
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
        // Which one, how large it is, how much is allowed, and what to do.
        for said in [
            "old bead shop-1 from huge.jsonl takes 4097 KiB",
            "holds 4032 KiB",
            "nothing was sent",
            "take its line out",
        ] {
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
        remotes: vec![Remote::origin("git@forge.example:acme/shop.git")],
        base: Some("main".to_owned()),
        ..Checkout::default()
    }
}

#[test]
fn onboard_names_the_flag_where_the_checkout_has_an_old_store() {
    let w = nobody();
    let help = |here: bool, flags: &[&str]| -> Vec<String> {
        let store = OldStore {
            read,
            export,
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
         `--adopt-from .`, or `--adopt <file>`. {HOW}"
    );
    assert!(help(true, &["--check", "true"]).contains(&named));
    assert!(help(true, &[]).contains(&named));
    // Without one, or when it is there already, nothing is said of it.
    assert!(!help(false, &[]).contains(&named));
    // Where the look found the store, the flag names its directory, and
    // what its files say is said.
    let found = Checkout {
        old: Some(maykr_core::checkout::OldStore {
            dir: "/work/the shop/.bare".into(),
            prefix: Some("shop".to_owned()),
            beads: Some(3),
        }),
        ..shop()
    };
    let store = OldStore {
        read,
        export,
        how: HOW,
        here: false,
    };
    let env = Env::new(BIN).with_old_store(store).in_checkout(found);
    let said = json_of(&w.run_in(&env, &["onboard", "--json"]));
    let there = format!(
        "This checkout has an old store in /work/the shop/.bare (its ids begin with `shop`, 3 \
         beads in its last export). Ask the Slayer whether its beads come along: then add \
         `--adopt-from '/work/the shop/.bare'`, or `--adopt <file>`. {HOW}"
    );
    let lines = said["help"].as_array().expect("help");
    assert!(lines.iter().any(|line| text(line) == there), "{said}");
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
fn onboard_shows_the_old_beads_and_brings_them_along() {
    let w = empty();
    let env = slayer(&w).in_checkout(shop());
    let flags = ["onboard", "--check", "true", "--adopt", "../old.jsonl"];
    let out = w.run_in(&env, &flags);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let part = "time_limit: 1800 s\n\
                from: ../old.jsonl\n\
                old_beads: 3 (2 open, 1 closed)\n\
                pieces: 1\n\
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

/// The daemon, asked by a CLI that sends several requests. Before each the
/// test may do something, and it says whether the daemon is there at all.
struct Between<'a, F: FnMut(usize) -> bool> {
    w: &'a World,
    before: F,
    /// How many beads each request had, and which part it was.
    asked: Vec<(usize, Part)>,
}

impl<'a, F: FnMut(usize) -> bool> Between<'a, F> {
    fn new(w: &'a World, before: F) -> Self {
        let asked = Vec::new();
        Self { w, before, asked }
    }

    fn run(&mut self, env: &Env, line: &[&str]) -> Output {
        let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
        maykr_cli::run(&args, env, self)
    }
}

impl<F: FnMut(usize) -> bool> Transport for Between<'_, F> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        if let Verb::ProjectAdopt { backlog, part, .. }
        | Verb::ProjectDeclare {
            backlog: Some(backlog),
            part,
            ..
        } = &envelope.request.verb
        {
            self.asked.push((backlog.beads.len(), part.clone()));
        }
        if !(self.before)(self.asked.len()) {
            let waited = std::time::Duration::from_secs(110);
            return Err(TransportError::NoAnswer { waited });
        }
        let mut api = self.w.api();
        let now = self.w.now();
        InMemory::new(|request: &Request, who: &Credentials| api.answer(request, who, now))
            .call(envelope)
    }
}

const GREAT: [&str; 5] = ["project", "adopt", "maykr", "great.jsonl", "--apply"];

/// The old beads a store holds, by what an adoption says of them.
fn held(w: &World, project: &str) -> Vec<Bead> {
    let all = w.projects.store(&parsed(project)).list(&Default::default());
    let old = |bead: &Bead| bead.id.as_str().starts_with("shop-") && !bead.labels.is_empty();
    let mut beads: Vec<Bead> = all.unwrap().into_iter().filter(old).collect();
    for comment in beads.iter_mut().flat_map(|bead| &mut bead.comments) {
        comment.seq = maykr_core::ChangeSeq(0);
    }
    beads.sort_by(|one, other| one.id.cmp(&other.id));
    beads
}

/// What one request would have made of the same beads.
fn at_once() -> (Vec<Bead>, maykr_core::Adopted) {
    let (w, _) = project();
    let done = w.store().adopt(&great(), w.now()).unwrap();
    (held(&w, "maykr"), done)
}

#[test]
fn the_preview_says_how_many_pieces_there_will_be() {
    let w = nobody();
    let line = ["project", "adopt", "shop", "great.jsonl"];
    let out = w.run_in(&env(), &line);
    assert!(out.stdout.contains("\npieces: 3\n"), "{}", out.stdout);
    let help = "With --apply the old beads go to the daemon in 3 pieces, one after the other";
    assert!(out.stdout.contains(help), "{}", out.stdout);
    let line = [&line[..], &["--json"]].concat();
    assert_eq!(json_of(&w.run_in(&env(), &line))["pieces"], 3);
    let line = ["onboard", "--adopt", "great.jsonl"];
    let out = w.run_in(&env(), &line);
    assert!(out.stdout.contains("\npieces: 3\n"), "{}", out.stdout);
    assert!(out.stdout.contains(help), "{}", out.stdout);
}

#[test]
fn many_old_beads_go_in_pieces_and_the_answer_is_that_of_one_request() {
    let (w, tracker) = project();
    let mut daemon = Between::new(&w, |_| true);

    let out = daemon.run(&slayer(&w), &[&GREAT[..], &["--json"]].concat());

    assert_eq!(out.code, 0, "{}", out.stdout);
    let (whole, once) = at_once();
    assert_eq!(held(&w, "maykr"), whole);
    // The last one brings nothing: it has the tracker told.
    let [first, second, third, last] = &daemon.asked[..] else {
        panic!("{:?}", daemon.asked);
    };
    assert_eq!(first.0 + second.0 + third.0, great().len());
    for piece in [first, second, third] {
        assert_eq!(piece.1, Part::Piece);
    }
    assert!(matches!(last, (0, Part::Last { .. })));
    // One line of JSON, with the sums.
    assert_eq!(out.stdout.lines().count(), 1);
    let said = json_of(&out);
    assert_eq!(said["type"], "project_adopted");
    let adopted = &said["adopted"];
    assert_eq!(adopted["open"], 30);
    assert_eq!(adopted["closed"], 29);
    assert_eq!(adopted["there"], 0);
    assert_eq!(adopted["taken"], json!(["bead-1"]));
    let mut dropped: Vec<Value> = adopted["dropped"].as_array().unwrap().clone();
    dropped.sort_by_key(|link| text(&link["from"]).to_owned());
    let mut expected = once.dropped;
    expected.sort_by(|one, other| one.from.cmp(&other.from));
    assert_eq!(expected.len(), 2);
    assert_eq!(Value::from(dropped), json!(expected));
    assert_eq!(said["left_out"][0]["what"], "agent beads");
    // Whoever waits hears after each piece how far it is.
    let mut there = 0;
    let lines = (1..).zip([first, second, third]).map(|(n, piece)| {
        there += piece.0;
        // The one whose id is in use did not come.
        let here = there - usize::from(there == 60);
        format!("adopt: piece {n} of 3 is done, {here} of 60 old beads are there\n")
    });
    let lines: String = lines.collect();
    assert!(
        there == 60 && lines == out.stderr,
        "{lines}\n{}",
        out.stderr
    );
    // The tracker is told once, all of it.
    let comments = w.store().show(&tracker).unwrap().comments;
    let [note] = &comments[..] else {
        panic!("one comment: {comments:?}");
    };
    let start = "Old beads came over: 59 (30 open, 29 closed). There already: 0.\n\
                 Left out: 2 agent beads, 1 steering labels.\n\
                 Left out, their id is in use here: bead-1.\n\
                 Links that were not made: ";
    assert!(note.text.starts_with(start), "{}", note.text);
}

/// A daemon that ends, a cable that is pulled: what was sent is there, and
/// the same command finds it and brings the rest.
#[test]
fn a_stop_between_two_pieces_is_finished_by_the_same_command() {
    for stop in 1..=4 {
        let (w, tracker) = project();
        let out = Between::new(&w, |n| n < stop).run(&slayer(&w), &GREAT);
        assert_eq!(out.code, 1, "{}", out.stdout);
        assert_eq!(out.stderr.lines().count(), stop - 1);
        let there = held(&w, "maykr").len();
        let far = match stop {
            4 => format!(
                "all 3 pieces came over, {there} of 60 old beads, but the tracker was not told: "
            ),
            _ => format!("{there} of 60 old beads came over, and then piece {stop} of 3 failed: "),
        };
        assert!(out.stdout.contains(&far), "{far}\n{}", out.stdout);
        let next = "`maykr project adopt maykr great.jsonl --apply` brings the rest";
        assert!(out.stdout.contains(next), "{}", out.stdout);
        assert_eq!(w.store().show(&tracker).unwrap().comments, []);

        let out = Between::new(&w, |_| true).run(&slayer(&w), &GREAT);

        assert_eq!(out.code, 0, "{}", out.stdout);
        let said = format!("\nthere_already: {there}\n");
        assert!(out.stdout.contains(&said), "{said}{}", out.stdout);
        assert_eq!(held(&w, "maykr"), at_once().0);
        assert_eq!(w.store().show(&tracker).unwrap().comments.len(), 1);
    }
}

/// The Slayer looks at what came and gives a go while the rest is under way.
#[test]
fn a_go_between_two_pieces_stops_the_next_and_a_hold_lets_the_rest_come() {
    let (w, _) = project();
    let epic: BeadId = parsed("shop-0");
    let out = Between::new(&w, |n| {
        if n == 3 {
            w.steer(&["go"], &epic);
        }
        true
    })
    .run(&slayer(&w), &[&GREAT[..], &["--json"]].concat());

    assert_eq!(out.code, 1, "{}", out.stdout);
    let there = held(&w, "maykr").len();
    assert!(there > 20 && there < 50, "{there}");
    let error = json_of(&out);
    assert_eq!(error["error"]["code"], "refused");
    let message = text(&error["error"]["message"]);
    let start = format!("{there} of 60 old beads came over, and then piece 3 of 3 failed: ");
    assert!(message.starts_with(&start), "{message}");
    assert!(message.contains("put a hold on shop-0"), "{message}");
    let next = "`maykr project adopt maykr great.jsonl --apply` brings the rest, after what the \
                error asks for: no bead comes twice";
    assert_eq!(error["help"], json!([next]));

    w.steer(&["hold"], &epic);
    let out = Between::new(&w, |_| true).run(&slayer(&w), &GREAT);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(held(&w, "maykr").len(), 59);
}

const ONBOARD: [&str; 10] = [
    "onboard",
    "--key",
    "shop",
    "--remote",
    "/srv/shop.git",
    "--check",
    "true",
    "--adopt",
    "great.jsonl",
    "--apply",
];

#[test]
fn a_new_project_comes_with_the_first_piece_and_the_rest_follow() {
    let w = empty();
    let mut daemon = Between::new(&w, |_| true);
    let out = daemon.run(&slayer(&w), &ONBOARD);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(daemon.asked.len(), 4);
    // The answer is that of an onboarding, with the sums of all pieces.
    let part = "  gate.toml,written\n\
                adopted: 59 (30 open, 29 closed)\n\
                there_already: 0\n\
                left_out[2]{what,count}:\n";
    assert!(out.stdout.starts_with("project: shop\ncreated: true\n"));
    assert!(out.stdout.contains(part), "{}", out.stdout);
    assert_eq!(held(&w, "shop"), at_once().0);
}

#[test]
fn an_error_in_a_later_piece_says_that_the_project_is_there() {
    let w = empty();
    let out = Between::new(&w, |n| n < 3).run(&slayer(&w), &ONBOARD);
    assert_eq!(out.code, 1);
    let there = held(&w, "shop").len();
    let far = format!(
        "project shop is there, {there} of 60 old beads came over, and then piece 3 of 3 failed"
    );
    assert!(there > 20 && out.stdout.contains(&far), "{}", out.stdout);
    let next = "maykr project adopt shop great.jsonl --apply";
    assert!(out.stdout.contains(next), "{}", out.stdout);
    let words: Vec<&str> = next.split(' ').skip(1).collect();
    let out = Between::new(&w, |_| true).run(&slayer(&w), &words);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(held(&w, "shop"), at_once().0);

    // Before the first answer nobody knows whether the Project is there.
    let w = empty();
    let out = Between::new(&w, |_| false).run(&slayer(&w), &ONBOARD);
    assert!(!out.stdout.contains("shop is there"), "{}", out.stdout);
    let far = "0 of 60 old beads came over, and then piece 1 of 3 failed: ";
    assert!(out.stdout.contains(far), "{}", out.stdout);
    let next = "When the Project is there, `maykr project adopt shop great.jsonl --apply` brings";
    assert!(out.stdout.contains(next), "{}", out.stdout);
}

/// The beads are there: it is no error, and it is said.
#[test]
fn a_store_that_was_not_cleaned_is_named_in_the_answer() {
    let answer = maykr_api::Reply::ProjectAdopted {
        project: parsed("maykr"),
        adopted: maykr_api::AdoptedView {
            open: 1,
            not_cleaned: Some("the disk is full".to_owned()),
            ..Default::default()
        },
        left_out: Vec::new(),
    };
    let ctx = maykr_cli::render::Ctx {
        command: maykr_cli::commands::command(&["project", "adopt"]).unwrap(),
        parsed: &Default::default(),
        project: None,
        by_hand: false,
        page: None,
    };
    let said = maykr_cli::render::reply(&answer, &ctx);
    assert!(said.contains("\nnot_cleaned: the disk is full\n"), "{said}");
    assert!(
        said.contains("The beads are there. Only the clean"),
        "{said}"
    );
}

#[test]
fn from_a_directory_the_beads_come_as_from_a_file() {
    let w = nobody();
    let by_file = w.run_in(&env(), &["project", "adopt", "shop", "../old.jsonl"]);
    let line = ["project", "adopt", "shop", "--from-store", "../shop"];
    let out = w.run_in(&env(), &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(exports(), [("../shop".to_owned(), None)]);
    // Nothing is kept from the preview, and whoever says yes is told.
    let anew = "help[2]:\n  --apply has the store exported anew: what is written there after this \
                preview comes over too. The answer counts what came\n  ";
    assert!(out.stdout.contains(anew), "{}", out.stdout);
    assert_eq!(
        out.stdout.replace(anew, "help[1]: "),
        by_file
            .stdout
            .replace("from: ../old.jsonl", "from: ../shop")
            .replace(
                "shop ../old.jsonl --apply",
                "shop --from-store ../shop --apply"
            )
    );
    // The command it names is the one that was given, with every part.
    let line = [
        "project",
        "adopt",
        "shop",
        "--from-store",
        "../my shop",
        "--old-tool",
        "./tool",
    ];
    let out = w.run_in(&env(), &line);
    let next = "maykr project adopt shop --from-store '../my shop' --old-tool ./tool --apply`";
    assert!(out.stdout.contains(next), "{}", out.stdout);
    let tool = Some("./tool".to_owned());
    assert_eq!(exports(), [("../my shop".to_owned(), tool)]);

    let line = ["onboard", "--check", "true", "--adopt-from", "."];
    let out = w.run_in(&env().in_checkout(shop()), &line);
    assert!(out.stdout.contains("\nfrom: .\n"), "{}", out.stdout);
    assert!(out.stdout.contains("exported anew"), "{}", out.stdout);
    let next = "--check true --adopt-from . --apply`";
    assert!(out.stdout.contains(next), "{}", out.stdout);
    assert_eq!(exports().len(), 1);
}

/// The login of the Slayer where a shell finds it: in a file. A token in the
/// environment is a session's.
struct LoginFile(std::path::PathBuf);

impl LoginFile {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("maykr-adopt-login-{}-{n}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn of(&self, w: &World) -> Env {
        maykr_client::login::write(&self.0, &w.slayer).expect("a login");
        env().with_login_file(&self.0)
    }
}

impl Drop for LoginFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn from_a_directory_with_apply_they_come_over_in_pieces_too() {
    let login = LoginFile::new();
    let (w, _) = project();
    let line = [
        "project",
        "adopt",
        "maykr",
        "--from-store",
        "../great",
        "--apply",
    ];
    let out = Between::new(&w, |n| n < 2).run(&login.of(&w), &line);
    assert_eq!(out.code, 1);
    let next = "`maykr project adopt maykr --from-store ../great --apply` brings the rest";
    assert!(out.stdout.contains(next), "{}", out.stdout);
    let out = Between::new(&w, |_| true).run(&login.of(&w), &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(held(&w, "maykr"), at_once().0);
    assert_eq!(exports().len(), 2, "once a command");

    let w = empty();
    let mut line = ONBOARD.to_vec();
    line[7..9].copy_from_slice(&["--adopt-from", "../great"]);
    let out = Between::new(&w, |_| true).run(&login.of(&w), &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(held(&w, "shop"), at_once().0);
}

#[test]
fn an_export_that_fails_is_a_wrong_command_line_and_nothing_is_sent() {
    let nobody = nobody();
    for line in [
        &["project", "adopt", "shop", "--from-store", "/gone"][..],
        &[
            "project",
            "adopt",
            "shop",
            "--from-store",
            "/gone",
            "--apply",
        ],
        &["onboard", "--adopt-from", "/gone"],
    ] {
        let mut never = Between::new(&nobody, |_| panic!("the daemon was asked"));
        let out = never.run(&env(), line);
        assert_eq!(out.code, 2, "{}", out.stdout);
        assert!(out.stdout.contains("no store"), "{}", out.stdout);
        assert!(out.stdout.contains(HOW), "{}", out.stdout);
    }
    let line = ["project", "adopt", "shop", "--from-store", "../huge"];
    let out = nobody.run_in(&env(), &line);
    assert_eq!(out.code, 2);
    let said = "old bead shop-1 from ../huge takes 4097 KiB";
    assert!(out.stdout.contains(said), "{}", out.stdout);
    // There is no file to take a line out of. The way to one is named.
    let said = "Shorten it there, or make a file, take its line out and name the file";
    assert!(out.stdout.contains(said), "{}", out.stdout);
    assert!(out.stdout.contains(HOW), "{}", out.stdout);

    // The same when the store here does not take one.
    let login = LoginFile::new();
    let (w, _) = project();
    w.store().refuse_comments(Some("the disk is full"));
    let line = [
        "project",
        "adopt",
        "maykr",
        "--from-store",
        "../shop",
        "--apply",
    ];
    let out = w.run_in(&login.of(&w), &line);
    assert_eq!(out.code, 1, "{}", out.stdout);
    let next = "When the store does not take a bead, correct it in the old store, or make a file \
                without it and name that";
    assert!(out.stdout.contains(next), "{}", out.stdout);
}

/// Two shells at once, with the same file and with another one that has some
/// of the same ids. The daemon does one request after the other, so every
/// bead comes once, whoever brings it, and each command tells the tracker
/// once.
#[test]
fn two_adoptions_at_once_bring_every_bead_once() {
    for (other, all) in [("great.jsonl", 59), ("many.jsonl", 140)] {
        for between in 1..=4 {
            let (w, tracker) = project();
            let second = ["project", "adopt", "maykr", other, "--apply"];
            let out = Between::new(&w, |n| {
                if n == between {
                    let out = Between::new(&w, |_| true).run(&slayer(&w), &second);
                    assert_eq!(out.code, 0, "{}", out.stdout);
                }
                true
            })
            .run(&slayer(&w), &GREAT);
            assert_eq!(out.code, 0, "{}", out.stdout);
            let held = held(&w, "maykr");
            assert_eq!(held.len(), all);
            if other == GREAT[3] {
                assert_eq!(held, at_once().0);
            }
            assert_eq!(w.store().show(&tracker).unwrap().comments.len(), 2);
        }
    }
}

#[test]
fn a_directory_and_a_file_together_are_refused_and_no_tool_is_run() {
    let w = nobody();
    for (line, said) in [
        (
            &[
                "project",
                "adopt",
                "shop",
                "../old.jsonl",
                "--from-store",
                ".",
            ][..],
            "`--from-store` exclude each other",
        ),
        (
            &["onboard", "--adopt", "../old.jsonl", "--adopt-from", "."],
            "`--adopt-from` exclude each other",
        ),
        (
            &[
                "project",
                "adopt",
                "shop",
                "../old.jsonl",
                "--old-tool",
                "x",
            ],
            "`--old-tool` goes with `--from-store <directory>`",
        ),
        (
            &["onboard", "--old-tool", "x"],
            "`--old-tool` goes with `--adopt-from <directory>`",
        ),
    ] {
        let out = w.run_in(&env(), line);
        assert_eq!(out.code, 2, "{line:?}: {}", out.stdout);
        assert!(out.stdout.contains(said), "{line:?}: {}", out.stdout);
    }
    assert_eq!(exports(), []);
}

/// Without either the shorter way is named first, and the way by hand stays.
#[test]
fn without_a_file_and_a_directory_both_ways_are_named() {
    let w = nobody();
    let out = w.run_in(&env(), &["project", "adopt", "shop"]);
    assert_eq!(out.code, 2);
    let first = out
        .stdout
        .find("`maykr project adopt shop --from-store <directory>`");
    let then = out.stdout.find(HOW);
    assert!(first.is_some() && first < then, "{}", out.stdout);
}

/// An export reads everything the old project has. In a session, and in a
/// terminal a seat was taken in, nothing is run for it.
#[test]
fn a_session_has_no_old_store_exported() {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    for line in [
        &["project", "adopt", "maykr", "--from-store", "../shop"][..],
        &[
            "project",
            "adopt",
            "maykr",
            "--from-store",
            "../shop",
            "--apply",
        ],
        &["onboard", "--adopt-from", "../shop"],
    ] {
        let line = [line, &["--json"]].concat();
        let env = env().with(TOKEN_ENV, &session);
        let out = m.w.run_in(&env, &line);
        assert_eq!(out.code, 1, "{}", out.stdout);
        assert_eq!(json_of(&out)["error"]["code"], "not_slayer");
    }
    assert_eq!(exports(), []);
}

/// The daemon cannot always tell what the old ids begin with. The preview
/// reads them: whoever sits there decides before anything is written.
#[test]
fn onboard_says_first_that_the_old_ids_begin_with_another_word_than_the_key() {
    let w = nobody();
    let help = |flags: &[&str]| -> Vec<String> {
        let line = [
            &[
                "onboard",
                "--remote",
                "/srv/spellkave.git",
                "--check",
                "true",
            ][..],
            flags,
            &["--json"],
        ];
        let said = json_of(&w.run_in(&env(), &line.concat()));
        let help = said["help"].as_array().expect("help").clone();
        help.iter().map(|line| text(line).to_owned()).collect()
    };

    let said = help(&["--adopt-from", "../shop"]);
    assert_eq!(
        said[0],
        "The old ids begin with `shop-` and stay as they are, and the key is `spellkave`: new \
         beads get `spellkave-`. Ask the Slayer before any `--apply` which key it shall be: \
         `--key shop` in this line makes old and new alike. An onboarding session goes on with \
         it, and is still closed by the key it was opened with"
    );

    // With that key there is nothing to decide, nor without old beads.
    for flags in [&["--adopt-from", "../shop", "--key", "shop"][..], &[]] {
        let said = help(flags).join("\n");
        assert!(!said.contains("The old ids begin"), "{said}");
    }
}
