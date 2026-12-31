//! `maykr onboard open <path>` and `maykr onboard close <key>`: the same
//! from the shell as the box "New Project" of the HUD. Without `--apply`
//! it is the look at the path with what was chosen laid over it, and
//! nothing opens. A session opens none.

use std::collections::BTreeMap;
use std::path::PathBuf;

use maykr_api::MayOpen;
use maykr_cli::{Env, Output};
use maykr_core::onboarding::{Onboardings, summon};
use maykr_testkit::{Made, MadeOld};
use serde_json::Value;

use super::{BIN, World, empty, ganymede, mission, parsed, text};

const ORIGIN: &str = "git@forge.example:acme/widget.git";
const FORK: &str = "https://forge.example/me/gadget.git";
const PATH: &str = "~/work/widget";

/// The Slayer at a shell: the login of the device is in a file. A token in
/// the environment is a session's.
struct Shell {
    w: World,
    login: PathBuf,
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.login);
    }
}

impl Shell {
    fn env(&self) -> Env {
        Env::new(BIN).with_login_file(&self.login)
    }

    fn run(&self, args: &[&str]) -> Output {
        self.w.run_in(&self.env(), args)
    }

    /// One run that must go well; gives what it printed.
    fn toon(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert_eq!(out.code, 0, "maykr {}: {}", args.join(" "), out.stdout);
        assert_eq!(out.stderr, "");
        out.stdout
    }

    /// The same, as JSON.
    fn json(&self, args: &[&str]) -> Value {
        let out = self.run(&[args, &["--json"]].concat());
        assert_eq!(out.code, 0, "maykr {}: {}", args.join(" "), out.stdout);
        serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
    }
}

/// A daemon without a Project that opens onboarding sessions on ganymede,
/// and a clone of `acme/widget` with an old store in the home there. Each
/// test names itself: its login has a file of its own.
fn field(test: &str) -> Shell {
    let w = empty();
    onboards(&w);
    let name = format!("maykr-onboarding-{}-{test}", std::process::id());
    let login = std::env::temp_dir().join(name);
    maykr_client::login::write(&login, &w.slayer).expect("a login");
    Shell { w, login }
}

fn onboards(w: &World) {
    let may = MayOpen {
        interactive: true,
        harness: "alpha".to_owned(),
        harnesses: vec!["alpha".to_owned(), "beta".to_owned()],
        yolo: true,
        refused: BTreeMap::new(),
    };
    w.projects.onboards_in(&ganymede(), may);
    let old = MadeOld {
        in_bare: false,
        prefix: Some("wd".to_owned()),
        beads: Some(41),
    };
    let made = Made {
        dir: "work/widget".to_owned(),
        remotes: vec![
            ("fork".to_owned(), FORK.to_owned()),
            ("origin".to_owned(), ORIGIN.to_owned()),
        ],
        head: Some("trunk".to_owned()),
        old: Some(old),
        ..Made::default()
    };
    w.projects.checkouts().make(&ganymede(), made);
}

fn kept(w: &World) -> Vec<String> {
    let kept = w.projects.onboardings().list().expect("the records");
    kept.into_iter()
        .map(|record| record.key.to_string())
        .collect()
}

fn help(said: &Value) -> Vec<&str> {
    said["help"]
        .as_array()
        .map_or_else(Vec::new, |help| help.iter().map(text).collect())
}

#[test]
fn without_apply_it_shows_what_would_be_opened_and_opens_nothing() {
    let shell = field("preview");

    let preview = shell.toon(&["onboard", "open", PATH]);

    let wanted = "\
onboarding: \"preview: nothing was opened\"
arena: ganymede
checkout: /home/tester/work/widget
layout: a plain clone
key: wd
remote: origin
address: \"git@forge.example:acme/widget.git\"
remotes[2]{name,address}:
  fork,\"https://forge.example/me/gadget.git\"
  origin,\"git@forge.example:acme/widget.git\"
base: trunk
old_beads: \"yes, from the old store in /home/tester/work/widget (its ids begin with `wd`, 41 beads in its last export)\"
harness: alpha
harnesses: alpha|beta
yolo: on
help[3]:
  Show this to the Slayer. On their yes run `maykr onboard open /home/tester/work/widget --apply`
  Choose otherwise with --key <key>, --remote <name>, --base <branch>, --harness <name>, --yolo on|off, --no-old-beads
  The session opens as the tab `onboard` in the session `wd` of the mux on ganymede, and follows `maykr guide onboard`
";
    assert_eq!(preview, wanted);
    assert_eq!(shell.w.projects.mux().started(), []);
    assert_eq!(kept(&shell.w), [""; 0]);
}

#[test]
fn what_was_chosen_is_laid_over_the_look_and_goes_into_the_command_to_run() {
    let shell = field("chosen");
    let line = [
        "onboard",
        "open",
        PATH,
        "--key",
        "gadget",
        "--remote",
        "fork",
        "--base",
        "stable",
        "--harness",
        "beta",
        "--yolo",
        "off",
        "--no-old-beads",
    ];

    let said = shell.json(&line);

    assert_eq!(said["type"], "onboarding_preview");
    assert_eq!(said["key"], "gadget");
    assert_eq!(said["remote"], "fork");
    assert_eq!(said["address"], FORK);
    assert_eq!(said["base"], "stable");
    assert_eq!(said["old_beads"], false);
    assert_eq!(said["harness"], "beta");
    assert_eq!(said["yolo"], false);
    assert_eq!(said["problems"], Value::Null);
    let run = "Show this to the Slayer. On their yes run `maykr onboard open \
               /home/tester/work/widget --key gadget --remote fork --base stable --harness beta \
               --yolo off --no-old-beads --apply`";
    assert_eq!(help(&said)[0], run);
    let toon = shell.toon(&line);
    let stays = "old_beads: \"no: the old store in /home/tester/work/widget stays as it is\"\n";
    assert!(toon.contains(stays), "{toon}");
    assert_eq!(shell.w.projects.mux().started(), []);
}

/// What the preview showed is what `--apply` opens.
#[test]
fn old_beads_that_shall_stay_are_not_named_to_the_session() {
    let shell = field("stay");
    let line = ["onboard", "open", PATH, "--no-old-beads", "--apply"];

    shell.toon(&line);

    let mux = shell.w.projects.mux();
    let launched = mux.launched(&ganymede(), &summon(&parsed("wd")));
    let first = launched.expect("launched").run.first.expect("a text");
    assert!(!first.contains("--adopt-from"), "{first}");
    let stays = "- old beads: no: the old store in /home/tester/work/widget stays as it is";
    assert!(first.contains(stays), "{first}");
}

#[test]
fn what_is_wrong_is_said_in_the_preview_and_no_command_is_offered() {
    let shell = field("wrong");
    shell.json(&["project", "add", "wd"]);
    let line = [
        "onboard",
        "open",
        PATH,
        "--remote",
        "upstream",
        "--harness",
        "gamma",
    ];

    let said = shell.json(&line);

    let problems = said["problems"].as_array().expect("problems");
    let problems: Vec<&str> = problems.iter().map(text).collect();
    assert_eq!(
        problems,
        [
            "there is a Project wd already: choose another key",
            "the checkout has no remote upstream: it has fork, origin",
            "the harness gamma may not run it there: one of alpha, beta may",
        ]
    );
    let help = help(&said);
    assert!(
        !help.iter().any(|line| line.contains("--apply")),
        "{help:?}"
    );
    assert_eq!(
        help[0],
        "Nothing opens as it is: change what the problems name, and look again"
    );

    // What the look itself refuses is a failure, with its words.
    let out = shell.run(&["onboard", "open", "~/nothing", "--json"]);
    assert_eq!(out.code, 1, "{}", out.stdout);
    let error: Value = serde_json::from_str(&out.stdout).expect("json");
    assert_eq!(error["error"]["code"], "no_checkout");
    let message = text(&error["error"]["message"]);
    assert!(message.contains("/home/tester/nothing"), "{message}");
    let way = "Name the directory of a git checkout on the Arena, by its whole path or with `~` \
               for the home there";
    assert_eq!(help_of_error(&error), [way]);
}

fn help_of_error(error: &Value) -> Vec<&str> {
    let help = error["help"].as_array();
    help.map_or_else(Vec::new, |help| help.iter().map(text).collect())
}

#[test]
fn with_apply_the_session_is_opened_and_the_first_line_says_whether_it_is_shown() {
    let shell = field("apply");
    let env = shell.env().in_terminal("terminal:4");

    let out = shell.w.run_in(&env, &["onboard", "open", PATH, "--apply"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    let id = summon(&parsed("wd"));
    let why = {
        let went = shell.json(&["session", "switch", "onboard@wd"]);
        text(&went["shown"]["why"]).to_owned()
    };
    let wanted = format!(
        "\
result: \"the onboarding session of wd is open · not shown: {why}\"
key: wd
arena: ganymede
session: \"0:onboard:onboard@wd\"
checkout: /home/tester/work/widget
opened: true
harness: alpha
yolo: on
help[3]:
  It is the tab `onboard` in the session `wd` of the mux on ganymede
  The Project comes to be when the session runs `maykr onboard --apply` on your yes: nothing is there before
  Run `maykr onboard close wd` to end it; it ends too when you quit its program
"
    );
    assert_eq!(out.stdout, wanted);
    let mux = shell.w.projects.mux();
    assert_eq!(mux.started(), [(ganymede(), id.clone())]);
    let asked = (ganymede(), id.clone(), Some("terminal:4".to_owned()));
    assert_eq!(mux.switched()[0], asked);
    assert_eq!(kept(&shell.w), ["wd"]);
    let launched = mux.launched(&ganymede(), &id).expect("launched");
    let first = launched.run.first.expect("a text");
    assert!(
        first.contains("--adopt-from /home/tester/work/widget\n"),
        "{first}"
    );

    // A second time it is the one that is open.
    let line = ["onboard", "open", PATH, "--yolo", "off", "--apply"];
    let again = shell.toon(&line);
    let was = "result: \"the onboarding session of wd was open already · ";
    assert!(again.starts_with(was), "{again}");
    let no_op = "\nopened: \"false (no-op: one was open already, and what you chose now counted \
                 for nothing)\"\n";
    assert!(again.contains(no_op), "{again}");
    assert_eq!(mux.started().len(), 1);
    // And the preview says so.
    let preview = shell.json(&["onboard", "open", PATH]);
    assert_eq!(preview["open"], "wd");
    assert_eq!(
        help(&preview)[0],
        "An onboarding session is open for this checkout, as wd. Run `maykr onboard open \
         /home/tester/work/widget --apply` to go to it"
    );
}

#[test]
fn close_ends_the_session_and_twice_is_once() {
    let shell = field("close");
    shell.json(&["onboard", "open", PATH, "--apply"]);

    let closed = shell.toon(&["onboard", "close", "wd"]);

    assert_eq!(
        closed,
        "result: \"the onboarding session of wd has ended, and nothing of it is kept\"\nkey: wd\n\
         closed: true\n"
    );
    let stopped = shell.w.projects.mux().stopped();
    assert_eq!(stopped, [(ganymede(), summon(&parsed("wd")))]);
    assert_eq!(kept(&shell.w), [""; 0]);
    let again = shell.toon(&["onboard", "close", "wd"]);
    assert_eq!(
        again,
        "result: no onboarding session of wd was open\nkey: wd\n\
         closed: \"false (no-op: none was open)\"\n"
    );
}

#[test]
fn a_session_looks_at_no_path_and_opens_and_closes_nothing() {
    let m = mission();
    onboards(&m.w);
    let session = m.w.sentinel_at_work(&m.one);

    for line in [
        &["onboard", "open", PATH][..],
        &["onboard", "open", PATH, "--apply"],
        &["onboard", "close", "wd"],
    ] {
        let refused = m.w.fails(Some(&session), line);
        assert_eq!(refused, (1, "not_slayer".to_owned()), "{line:?}");
    }
    // The daemon was not asked: a look runs a command on the Arena.
    assert_eq!(m.w.projects.checkouts().looks(), 0);
    assert_eq!(kept(&m.w), [""; 0]);
}

#[test]
fn a_line_that_cannot_be_meant_is_refused_before_the_daemon_is_asked() {
    let shell = field("usage");
    for (line, says) in [
        (&["onboard", "open"][..], "path"),
        (
            &["onboard", "open", PATH, "--yolo", "maybe"],
            "--yolo takes on or off",
        ),
        (&["onboard", "open", PATH, "--key", "No Key"], "key"),
        (&["onboard", "close"], "key"),
    ] {
        let out = shell.run(line);
        assert_eq!(out.code, 2, "{line:?}: {}", out.stdout);
        assert!(out.stdout.contains(says), "{line:?}: {}", out.stdout);
    }
    assert_eq!(shell.w.projects.checkouts().looks(), 0);
}

#[test]
fn an_address_with_a_secret_is_a_problem_of_the_preview_and_is_not_printed() {
    let shell = field("secret");
    let secret = "https://me:s3cret@forge.example/acme/gadget.git";
    let made = Made {
        dir: "work/gadget".to_owned(),
        remotes: vec![("origin".to_owned(), secret.to_owned())],
        ..Made::default()
    };
    shell.w.projects.checkouts().make(&ganymede(), made);

    let said = shell.json(&["onboard", "open", "~/work/gadget"]);

    let problem = text(&said["problems"][0]);
    assert!(
        problem.starts_with("the address of the remote origin holds a secret"),
        "{problem}"
    );
    assert!(!said.to_string().contains("s3cret"), "{said}");
    let opened = shell.run(&["onboard", "open", "~/work/gadget", "--apply"]);
    assert_eq!(opened.code, 1);
    assert!(!opened.stdout.contains("s3cret"), "{}", opened.stdout);
}
