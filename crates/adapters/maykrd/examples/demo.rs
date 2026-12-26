//! The demo behind `scripts/demo.sh`: the stage of the rehearsal with one
//! Project full of example work. It runs until it is told to end, then
//! ends everything it started. The browser is not its business.
//!
//! A repository that is no Project yet lies in the home of the Arena, with
//! an old store: `~/src/depot` is a path to try in the box "New Project".
//! Its onboarding session is the stand-in, which says yes to everything.
//!
//! `demo <directory>`: the stage is made there. The file `pids` in it names
//! the processes, `as-slayer` runs a command with the Slayer's login, and
//! `ready` is there when the example work is.
//!
//! The stage plays in a process group of its own (`--stage`): a Ctrl-C at
//! the terminal would otherwise reach every program of it, in the middle
//! of whatever it does. This program gets it, and tells the stage to end.

#[path = "../tests/forge/mod.rs"]
mod forge;
#[path = "../tests/stage/mod.rs"]
mod stage;

use std::fs;
use std::os::unix::process::{CommandExt, parent_id};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use stage::{Play, Slayer, Stage, text};

const BRIEFING: &str = "\
ELI5: a small box on the screen that says how the work goes.
TLDR: the plan for the widget is there. Nobody builds it before you say go.
Evidence: one task of \"Tidy up the widget\" is closed, one is held.
Next decision: say go on \"Ship the widget\", or answer the question in the Inbox.";

/// How long one step of a session may take, on a busy host too.
const PATIENCE: Duration = Duration::from_secs(120);

/// Whether the demo is over: it was told so, or who started it is gone.
struct Over {
    told: Arc<AtomicBool>,
    parent: u32,
}

impl Over {
    fn new() -> Self {
        Self {
            told: maykr_daemon::process::stop_on_signals().expect("the signals"),
            parent: parent_id(),
        }
    }

    fn is(&self) -> bool {
        self.told.load(Ordering::Relaxed) || parent_id() != self.parent
    }
}

struct Set<'a> {
    stage: &'a Stage,
    slayer: &'a Slayer,
    over: &'a Over,
}

/// Every step gives `None` when the demo was ended before it.
impl Set<'_> {
    fn ok(&self, args: &[&str]) -> Option<Value> {
        (!self.over.is()).then(|| self.slayer.ok(args))
    }

    fn steer(&self, how: &str, bead: &str) -> Option<()> {
        (!self.over.is()).then(|| self.slayer.steer(how, bead))
    }

    /// Makes a bead and gives its name.
    fn make(&self, kind: &str, title: &str, why: &str, more: &[&str]) -> Option<String> {
        let line = ["create", kind, title, "--description", why];
        Some(text(&self.ok(&[&line[..], more].concat())?["bead"]))
    }

    /// The item of the Inbox of this kind about a bead, once it is there: a
    /// decision is a bead of its own, a reply or a notice lies on the bead
    /// it is about.
    fn item(&self, kind: &str, about: &str) -> Option<String> {
        let what = format!("a {kind} about {about} in the Inbox");
        self.stage.wait(&what, PATIENCE, || {
            if self.over.is() {
                return Some(None);
            }
            let inbox = self.slayer.ok(&["inbox"]);
            let mut items = inbox["items"].as_array()?.iter();
            let item = items.find(|item| {
                item["kind"] == kind && (item["about"] == about || item["bead"] == about)
            })?;
            Some(Some(text(&item["bead"])))
        })
    }

    /// Has a session of a role opened for the Slayer. While one of the
    /// daemon's own is there he is taken to that one, or refused once it
    /// has reported: then it is tried again.
    fn open(&self, role: &str) -> Option<()> {
        self.stage
            .wait(&format!("{role} to be open"), PATIENCE, || {
                if self.over.is() {
                    return Some(None);
                }
                let opened = self.slayer.ask(&["open", role])?;
                (opened["stays"] == true).then_some(Some(()))
            })
    }

    /// Fills the Project. What a role would have written is written by the
    /// stand-in sessions; the rest is the Slayer's.
    fn fill(&self) -> Option<()> {
        // A Mission whose children are in several states, none with a go of
        // its own but one, which waits for the one that is held.
        let tidy = self.make(
            "epic",
            "Tidy up the widget",
            "It grew. Before more is built, it is put in order.",
            &[],
        )?;
        let task = |title, why| self.make("task", title, why, &["--parent", &tidy]);
        let colours = task("Remove the old colours", "Nobody uses them.")?;
        let rename = task("Rename the settings", "Two of them mean the same.")?;
        let write = task("Write the settings down", "One line for each.")?;
        let start = task("Measure the start", "Is it slow, and since when?")?;
        self.ok(&["dep", "add", &write, &rename])?;
        self.steer("hold", &rename)?;
        self.ok(&["comment", &rename, "Held: which name stays?"])?;
        self.steer("go", &write)?;
        self.ok(&["comment", &start, "It felt slow on the old laptop."])?;
        self.ok(&["comment", &start, "Measure it cold and warm."])?;
        self.ok(&["label", "add", &start, "speed"])?;
        self.ok(&["label", "add", &rename, "settings"])?;
        self.ok(&["label", "add", &write, "settings"])?;

        // Closed with mail nobody read: the daemon gives a notice of it.
        // The hold keeps it from starting a session for the mail.
        self.steer("hold", &colours)?;
        let seat = format!("sentinel@widget/{colours}");
        let mail = "The blue one stays.";
        self.ok(&["post", &seat, mail, "--about", &colours])?;
        self.ok(&["close", &colours])?;
        self.item("notice", &colours)?;

        // An idea with a go: the planner asked, was answered, and wrote a
        // Mission, which waits for its go.
        let idea = |title, why| self.make("idea", title, why, &[]);
        let first = idea(
            "A widget for the briefing",
            "The state of the work, without asking.",
        )?;
        self.steer("go", &first)?;
        let asked = self.item("decision", &first)?;
        self.ok(&["answer", &asked, "--option", "One"])?;
        self.item("reply", &first)?;

        // A second one, whose question waits for the Slayer, and a third
        // one that waits for a go.
        let second = idea("Export the widget", "As a picture, to send it to others.")?;
        self.steer("go", &second)?;
        self.item("decision", &second)?;
        let third = idea("A dark widget", "For the evening.")?;
        self.ok(&["label", "add", &third, "later"])?;
        self.open("pm")?;

        let beads = self.ok(&["list"])?;
        let mut beads = beads["beads"].as_array().expect("beads").iter();
        let tracker = beads.find(|bead| bead["kind"] == "tracker");
        let tracker = tracker.expect("the tracker bead");
        let card = format!("briefing={BRIEFING}");
        self.ok(&["update", &text(&tracker["id"]), "--set", &card])?;
        Some(())
    }
}

/// The stage and its Project, until the demo is over.
fn play(root: &Path) {
    let over = Over::new();
    let mut stage = Stage::at(root, Play::One);
    // A repository to bring in: `~/src/depot`, with three old beads.
    stage.a_clone_with_an_old_store("depot", "dp", 3);
    stage.start_daemon();
    let mut pids = vec![std::process::id()];
    pids.extend(stage.pids());
    let pids: String = pids.iter().map(|pid| format!("{pid}\n")).collect();
    fs::write(root.join("pids.new"), pids).unwrap();
    fs::rename(root.join("pids.new"), root.join("pids")).unwrap();

    let slayer = stage.login();
    // An onboarding session is the Slayer by their login on the device.
    stage.the_slayer_is_logged_in_where_the_sessions_run();
    slayer.ok(&["project", "add", "widget"]);
    stage.slayers_shell(&root.join("as-slayer"));
    let set = Set {
        stage: &stage,
        slayer: &slayer,
        over: &over,
    };
    if set.fill().is_some() {
        fs::write(root.join("ready"), "").unwrap();
    }
    while !over.is() {
        std::thread::sleep(Duration::from_millis(100));
    }
    stage.stop_daemon();
    stage.close_the_forge();
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = match args[..] {
        ["--stage", root] => {
            play(Path::new(root));
            return ExitCode::SUCCESS;
        }
        [root] if !root.starts_with('-') => root,
        _ => {
            eprintln!("usage: demo <directory>: run sh scripts/demo.sh");
            return ExitCode::from(2);
        }
    };
    let over = Over::new();
    let own = std::env::current_exe().expect("the path of this program");
    let mut stage = Command::new(own);
    stage.args(["--stage", root]).process_group(0);
    let mut stage = stage.spawn().expect("the stage");
    let mut told = false;
    loop {
        if let Some(ended) = stage.try_wait().expect("the stage") {
            return ExitCode::from(u8::from(!ended.success()));
        }
        if over.is() && !told {
            let pid = stage.id().to_string();
            let _ = Command::new("/bin/kill").args(["-TERM", &pid]).status();
            told = true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
