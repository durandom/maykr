//! Old beads on their whole way, with the real tool on both ends: an old
//! store of made-up beads, its export as the CLI asks for it, the command
//! line, the socket, a daemon that runs, and the store it keeps.
//!
//! With `--nocapture` the tests say how long it took and how large the store
//! is.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::{Envelope, Part, Reply, Request, Response, Transport, TransportError, Verb};
use maykr_bead_bd::{BdStore, Tool};
use maykr_cli::{Env, OldStore, Output, connect};
use maykr_core::protocol::ADOPTED;
use maykr_core::{
    Backlog, Bead, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, ChangeSeq, OldBead,
};
use maykr_git_lab::Lab;
use serde_json::{Value, json};

/// The work store's tool, named as for the tests of its adapter.
fn store_tool() -> Option<PathBuf> {
    let named = std::env::var("MAYKR_TEST_BD").unwrap_or_default();
    if named == "skip" {
        maykr_testkit::not_run(&"MAYKR_TEST_BD=skip");
        return None;
    }
    let path = PathBuf::from(&named);
    assert!(
        path.is_absolute(),
        "MAYKR_TEST_BD must name the work store's tool by its absolute path (it is {named:?}); \
         set it to skip to leave this test out"
    );
    Some(path)
}

/// A throwaway home with a daemon in it, and an old store beside it. The
/// names are short: the path of a socket may have about a hundred
/// characters.
struct Place {
    dir: PathBuf,
    tool: PathBuf,
    lab: Lab,
    daemon: Option<Child>,
}

impl Place {
    fn new(tool: PathBuf) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mka-{}-{n}", std::process::id()));
        for name in ["u", "c", "s", "shop"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        let lab = Lab::new("adopt");
        let write = |name: &str, text: String| fs::write(dir.join(name), text).unwrap();
        write("c/daemon.toml", "trust = \"none\"\n".to_owned());
        let path = |name: &str| dir.join(name).display().to_string();
        write(
            "c/arenas.toml",
            format!(
                "[[arena]]\nname = \"here\"\ncapabilities = [\"daemon\", \"build\"]\n\
                 home = \"{}\"\nwork = \"{}\"\nmux = \"socket:{}\"\n",
                path("u"),
                path("w"),
                path("no-mux.sock")
            ),
        );
        write(
            "c/tools.toml",
            format!(
                "store = \"{}\"\ngit = \"{}\"\nmux = \"/usr/bin/false\"\n\
                 maykr = \"/usr/bin/false\"\nshim = \"/usr/bin/false\"\npath = []\n\n\
                 [harness]\nclaude = \"/usr/bin/false\"\n",
                tool.display(),
                lab.program().display()
            ),
        );
        let place = Self {
            dir,
            tool,
            lab,
            daemon: None,
        };
        // The roles of a Project name tiers: this writes the models they
        // stand for, and without them no Project is declared.
        let init = place.maykrd(&["init"]).output().unwrap();
        assert!(init.status.success(), "{init:?}");
        place
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn maykrd(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_maykrd"));
        command
            .args(args)
            .env("HOME", self.path("u"))
            .env("MAYKR_CONFIG_DIR", self.path("c"))
            .env("MAYKR_STATE_DIR", self.path("s"))
            .env_remove("MAYKR_TOKEN")
            .env_remove("MAYKR_TOKEN_FILE")
            .stdin(Stdio::null());
        command
    }

    fn start(&mut self) {
        let mut command = self.maykrd(&["--service"]);
        command.stdout(Stdio::null()).stderr(Stdio::null());
        self.daemon = Some(command.spawn().unwrap());
        let begun = Instant::now();
        while UnixStream::connect(self.path("s/maykrd.sock")).is_err() {
            assert!(begun.elapsed() < Duration::from_secs(60), "no daemon");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ends the daemon as a power cut does.
    fn kill(&mut self) {
        if let Some(mut daemon) = self.daemon.take() {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
    }

    /// The Slayer's shell on this host.
    fn env(&self) -> Env {
        Env::new("maykr")
            .with("MAYKR_CONFIG_DIR", self.path("c").display().to_string())
            .with("MAYKR_STATE_DIR", self.path("s").display().to_string())
            .with_old_store(OldStore {
                read: maykr_old_store::read_file,
                export: maykr_old_store::export,
                how: maykr_old_store::HOW,
                here: false,
            })
    }

    /// One command that must go well.
    fn maykr(&self, line: &[&str]) -> Value {
        let out = run(line, &self.env(), &mut *connect(&self.env()));
        assert_eq!(out.code, 0, "{}", out.stdout);
        serde_json::from_str(&out.stdout).expect("JSON")
    }

    /// A new Project with nothing in it.
    fn onboard(&self, key: &str) {
        let remote = self.lab.remote().display().to_string();
        let line = ["onboard", "--key", key, "--remote", &remote];
        self.maykr(&[&line[..], &["--check", "true", "--apply"]].concat());
    }

    /// The old tool on the old store, with a home of its own.
    fn old(&self, args: &[&str], rows: Option<&str>) {
        let input = self.path("rows");
        fs::write(&input, rows.unwrap_or_default()).unwrap();
        let mut command = Command::new(&self.tool);
        command
            .args(args)
            .current_dir(self.path("shop"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.path("u"))
            .env("BD_DISABLE_METRICS", "1")
            .env("BD_NON_INTERACTIVE", "1")
            .stdin(fs::File::open(&input).unwrap());
        let out = command.output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    /// An old store with these beads.
    fn old_store(&self, rows: &str) {
        let init = "init --non-interactive --quiet --skip-hooks --skip-agents --prefix shop";
        self.old(&init.split(' ').collect::<Vec<_>>(), None);
        self.old(&["import", "-"], Some(rows));
    }

    /// The old tool as `--old-tool` names it: it writes into the home it
    /// finds, and that is not to be the one of whoever runs the test.
    fn old_tool(&self) -> PathBuf {
        let script = self.path("old-tool");
        let text = format!(
            "#!/bin/sh\nHOME='{}' BD_DISABLE_METRICS=1 exec '{}' \"$@\"\n",
            self.path("u").display(),
            self.tool.display()
        );
        fs::write(&script, text).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    /// The store the daemon keeps for a Project.
    fn store_dir(&self, project: &str) -> PathBuf {
        self.path("s/projects").join(project).join("beads")
    }

    /// Every bead of a Project, read from the store by itself. The daemon
    /// must not run.
    fn held(&self, project: &str) -> BTreeMap<BeadId, Bead> {
        assert!(self.daemon.is_none());
        let tool = Tool::new(&self.tool, self.path("tool-home")).unwrap();
        let store = BdStore::open(&tool, &self.store_dir(project)).unwrap();
        let beads = store.list(&BeadFilter::default()).unwrap().into_iter();
        let beads = beads.map(|mut bead| {
            // The number of a comment is its place in the journal.
            for comment in &mut bead.comments {
                comment.seq = ChangeSeq(0);
            }
            (bead.id.clone(), bead)
        });
        beads.collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.kill();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn run(line: &[&str], env: &Env, transport: &mut dyn Transport) -> Output {
    let line = line.iter().copied().chain(["--json"]);
    let args: Vec<String> = line.map(str::to_owned).collect();
    maykr_cli::run(&args, env, transport)
}

/// The way to the daemon, which notes how long each request took. Before the
/// one with the number `cut` the daemon is killed.
struct Watched<'a> {
    place: &'a mut Place,
    cut: usize,
    took: Vec<(usize, Duration)>,
}

impl Transport for Watched<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        if self.took.len() + 1 == self.cut {
            self.place.kill();
        }
        let beads = match &envelope.request.verb {
            Verb::ProjectAdopt { backlog, .. } => backlog.beads.len(),
            _ => 0,
        };
        let begun = Instant::now();
        let answer = connect(&self.place.env()).call(envelope);
        self.took.push((beads, begun.elapsed()));
        answer
    }
}

/// The id of an old bead. The store makes ids of up to eight letters and
/// digits by chance, the tracker's before the old beads come: with a short
/// number one of these would now and then have the same, and stay behind.
fn id(n: usize) -> String {
    format!("shop-{n:09}")
}

/// `many` old beads: a tree of epics with twenty below each, chains among
/// them, two comments and more on each. A child and what waits stand before
/// what they need, so the order of the file is of no use.
fn rows(many: usize, comments: usize) -> String {
    let mut rows = Vec::new();
    for n in 0..many {
        let mut links = Vec::new();
        let mut link = |to: usize, kind: &str| {
            links.push(json!({ "issue_id": id(n), "depends_on_id": id(to), "type": kind }));
        };
        let epic = n - n % 20;
        if n != epic {
            link(epic, "parent-child");
        }
        if n % 20 > 2 && n % 2 == 1 {
            link(n - 1, "blocks");
        }
        // Over to another epic, far away in the order.
        if n % 50 == 49 {
            link(many - 1 - n / 50, "blocks");
        }
        let said = |k: usize| {
            json!({
                "author": if k.is_multiple_of(2) { "ada" } else { "bob" },
                "text": format!("Word {k} on {n}: {}", "a door, a cart. ".repeat(9)),
                "created_at": format!("2026-01-{:02}T10:{:02}:{:02}Z", 1 + k % 28, k / 60, k % 60),
            })
        };
        let closed = n % 10 != 0;
        let mut row = json!({
            "_type": "issue",
            "id": id(n),
            "title": format!("Old bead {n}"),
            "description": format!("What {n} is about, at some length. ").repeat(30),
            "acceptance_criteria": if n % 3 == 0 { "It is seen." } else { "" },
            "issue_type": if n == epic { "epic" } else { ["task", "bug", "chore"][n % 3] },
            "priority": n % 5,
            "status": if closed { "closed" } else { "open" },
            "created_at": format!("2026-02-{:02}T08:00:00Z", 1 + (many - n) % 28),
            "updated_at": "2026-03-01T08:00:00Z",
            "labels": [format!("area-{}", n % 7)],
            "dependencies": links,
            "comments": (0..comments).map(said).collect::<Vec<_>>(),
        });
        if closed {
            row["closed_at"] = json!("2026-03-01T08:00:00Z");
        }
        rows.push(row.to_string());
    }
    // The last first.
    rows.reverse();
    rows.join("\n") + "\n"
}

/// Has three beads of an export wait for each other in a ring. The tool lets
/// nobody make one, and a store of long ago may have it.
fn tie_a_ring(file: &Path, ring: &[String; 3]) {
    let text = fs::read_to_string(file).unwrap();
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut row: Value = serde_json::from_str(line).unwrap();
        if let Some(n) = ring.iter().position(|id| row["id"] == *id) {
            let to = &ring[(n + 1) % 3];
            row["dependencies"] =
                json!([{ "issue_id": ring[n], "depends_on_id": to, "type": "blocks" }]);
        }
        lines.push(row.to_string());
    }
    fs::write(file, lines.join("\n") + "\n").unwrap();
}

/// How many bytes lie below a directory.
fn size(dir: &Path) -> u64 {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let sizes = entries.map(|entry| match entry.metadata() {
        Ok(held) if held.is_dir() => size(&entry.path()),
        Ok(held) => held.len(),
        Err(_) => 0,
    });
    sizes.sum()
}

/// Whether a bead is what the export says, but for the links to `not`.
fn is_as_exported(held: &Bead, old: &OldBead, not: Option<&BeadId>) {
    let id = &old.id;
    let mut labels = old.labels.clone();
    labels.insert(ADOPTED.to_owned());
    let mut waits = old.dependencies.clone();
    if let Some(not) = not {
        assert!(waits.remove(not), "{id} never waited for {not}");
    }
    assert_eq!((held.kind, &held.parent), (old.kind, &old.parent), "{id}");
    assert_eq!(held.state == BeadState::Closed, old.closed, "{id}");
    assert_eq!(
        (&held.title, &held.description),
        (&old.title, &old.description)
    );
    assert_eq!((&held.acceptance, &held.labels), (&old.acceptance, &labels));
    assert_eq!(held.dependencies, waits, "{id}");
    assert_eq!(
        held.metadata,
        [(ADOPTED.to_owned(), old.was.clone())].into()
    );
    let said: Vec<_> = held.comments.iter().map(|c| (c.at, &c.text)).collect();
    let wanted: Vec<_> = old.comments.iter().map(|c| (c.at, &c.text)).collect();
    assert_eq!(said, wanted, "{id}");
    assert_eq!((&held.owner, &held.assigned), (&None, &None));
}

/// The big scale. The daemon is killed before the third piece, as the power
/// goes, and the same command brings the rest.
#[test]
#[ignore = "full check: needs the real bd and git, and takes minutes"]
fn a_store_of_thousands_comes_over_in_pieces_also_when_the_daemon_is_killed() {
    let Some(tool) = store_tool() else {
        return;
    };
    // `MAYKR_ADOPT_BEADS` measures another number of them.
    let many = std::env::var("MAYKR_ADOPT_BEADS").ok();
    let many: usize = many.map_or(2500, |n| n.parse().expect("a number"));
    let mut place = Place::new(tool);
    place.old_store(&rows(many, 2));
    let file = place.path("old.jsonl");
    let words = maykr_old_store::HOW.split('`').nth(1).unwrap();
    let words = words.replace("<file>", file.to_str().unwrap());
    let words: Vec<&str> = words.split(' ').skip(1).collect();
    place.old(&words, None);
    let ring = [id(41), id(42), id(1043)];
    tie_a_ring(&file, &ring);
    let Backlog { beads: old, .. } = maykr_old_store::read_file(&file).unwrap();
    assert_eq!(old.len(), many);
    let file = file.to_str().unwrap().to_owned();
    place.start();
    place.onboard("shop");

    let shown = place.maykr(&["project", "adopt", "shop", &file]);
    let pieces = usize::try_from(shown["pieces"].as_u64().unwrap()).unwrap();
    assert!(pieces > 4, "{pieces}");
    let line = ["project", "adopt", "shop", &file, "--apply"];
    let env = place.env();
    let mut way = Watched {
        place: &mut place,
        cut: 3,
        took: Vec::new(),
    };
    let out = run(&line, &env, &mut way);
    let first = way.took;
    assert_eq!(out.code, 1, "{}", out.stdout);
    let came = first[0].0 + first[1].0;
    let far = format!("{came} of {many} old beads came over, and then piece 3 of {pieces} failed");
    assert!(out.stdout.contains(&far), "{}", out.stdout);
    let held = place.held("shop");
    assert_eq!(held.len(), came + 1, "whole pieces, and the tracker");

    place.start();
    let mut way = Watched {
        place: &mut place,
        cut: usize::MAX,
        took: Vec::new(),
    };
    let begun = Instant::now();
    let out = run(&line, &env, &mut way);
    let all = begun.elapsed();
    let took = way.took;
    assert_eq!(out.code, 0, "{}", out.stdout);
    let said: Value = serde_json::from_str(&out.stdout).unwrap();
    let adopted = &said["adopted"];
    assert_eq!(adopted["there"], came);
    let new = adopted["open"].as_u64().unwrap() + adopted["closed"].as_u64().unwrap();
    assert_eq!(new, (many - came) as u64);
    assert_eq!(adopted.get("not_cleaned"), None);
    assert_eq!(took.len(), pieces + 1);
    println!("{many} beads in {pieces} pieces; before the stop: {first:?}");
    println!("the rest: {took:?}, {all:?} in all");
    println!(
        "the store: {} MB",
        size(&place.store_dir("shop")) / 1_000_000
    );

    place.kill();
    let held = place.held("shop");
    assert_eq!(held.len(), many + 1);
    // One link of the ring is not there: the one the whole file leaves out.
    let mut open = Vec::new();
    for bead in &old {
        let lost = bead.dependencies.difference(&held[&bead.id].dependencies);
        let lost: Vec<&BeadId> = lost.collect();
        is_as_exported(&held[&bead.id], bead, lost.first().copied());
        open.extend(lost.into_iter().map(|to| (bead.id.as_str(), to.as_str())));
    }
    let whole = maykr_core::Adoption::of(&[], &old).unwrap().dropped;
    let whole: Vec<_> = whole
        .iter()
        .map(|l| (l.from.as_str(), l.to.as_str()))
        .collect();
    assert_eq!(open, whole);
    assert!(
        open.len() == 1 && ring.iter().any(|id| id == open[0].0),
        "{open:?}"
    );
    let tracker = held.values().find(|bead| bead.kind == BeadKind::Tracker);
    let comments = &tracker.expect("the tracker").comments;
    assert_eq!(comments.len(), 1, "told once, by the run that got through");
}

/// The small scale, from the directory of the old store: what the pieces make
/// is what one request makes of the same beads.
#[test]
#[ignore = "full check: needs the real bd and git, and takes minutes"]
fn what_comes_in_pieces_is_what_comes_in_one_request() {
    let Some(tool) = store_tool() else {
        return;
    };
    let mut place = Place::new(tool);
    place.old_store(&rows(60, 90));
    let (shop, tool) = (place.path("shop"), place.old_tool());
    let (shop, tool) = (shop.to_str().unwrap(), tool.to_str().unwrap());
    place.start();
    place.onboard("pieces");
    place.onboard("whole");

    let from = ["--from-store", shop, "--old-tool", tool];
    let line = [&["project", "adopt", "pieces"][..], &from].concat();
    let shown = place.maykr(&line);
    assert!(shown["pieces"].as_u64().unwrap() > 2, "{shown}");
    let in_pieces = place.maykr(&[&line[..], &["--apply"]].concat());

    let backlog = maykr_old_store::export(Path::new(shop), Some(Path::new(tool))).unwrap();
    let old = backlog.beads.clone();
    let request = Request::new(Verb::ProjectAdopt {
        project: "whole".parse().unwrap(),
        backlog,
        part: Part::All,
    });
    let token = None;
    let answer = connect(&place.env()).call(&Envelope { token, request });
    let Ok(Response::Done(Reply::ProjectAdopted { adopted, .. })) = answer else {
        panic!("{answer:?}");
    };

    assert_eq!(in_pieces["adopted"], json!(adopted));
    assert_eq!(adopted.came(), 60);
    place.kill();
    let old_only = |project: &str| {
        let mut held = place.held(project);
        held.retain(|id, _| id.as_str().starts_with("shop-"));
        held
    };
    let whole = old_only("whole");
    assert_eq!(old_only("pieces"), whole);
    for bead in &old {
        is_as_exported(&whole[&bead.id], bead, None);
    }
}

/// The daemon dies in the middle of a piece, at another moment each time: in
/// the rehearsal, in the import in earnest, in the clean. What the tool was
/// at may go on without it. The same command brings the rest every time, and
/// the store ends as after one run that nobody disturbed.
#[test]
#[ignore = "full check: needs the real bd and git, and takes minutes"]
fn a_daemon_killed_in_the_middle_of_a_piece_loses_nothing_and_doubles_nothing() {
    let Some(tool) = store_tool() else {
        return;
    };
    let mut place = Place::new(tool);
    place.old_store(&rows(700, 2));
    let file = place.path("old.jsonl");
    let words = maykr_old_store::HOW.split('`').nth(1).unwrap();
    let words = words.replace("<file>", file.to_str().unwrap());
    let words: Vec<&str> = words.split(' ').skip(1).collect();
    place.old(&words, None);
    tie_a_ring(&file, &[id(41), id(42), id(643)]);
    let old = maykr_old_store::read_file(&file).unwrap().beads;
    let file = file.to_str().unwrap().to_owned();
    let line = ["project", "adopt", "shop", &file, "--apply"];
    let env = place.env();
    place.start();
    place.onboard("shop");

    for after in [700, 1800, 2600, 3400, 4200, 5000, 6000] {
        let daemon = place.daemon.as_ref().expect("a daemon").id().to_string();
        let killer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(after));
            let killed = Command::new("/bin/kill").args(["-KILL", &daemon]).status();
            assert!(killed.unwrap().success());
        });
        let begun = Instant::now();
        let out = run(&line, &env, &mut *connect(&env));
        println!("{after} ms: {:?}, {}", begun.elapsed(), out.stdout.trim());
        killer.join().unwrap();
        place.kill();
        place.start();
    }
    // What the last daemon began may still write, to the store or to the copy
    // of the rehearsal. Then the next one writes nothing and says so.
    let mut out = run(&line, &env, &mut *connect(&env));
    for _ in 0..20 {
        if !out.stdout.contains("no old bead was written") {
            break;
        }
        thread::sleep(Duration::from_secs(1));
        out = run(&line, &env, &mut *connect(&env));
    }
    assert_eq!(out.code, 0, "{}", out.stdout);
    println!("at last: {}", out.stdout.trim());

    place.kill();
    let held = place.held("shop");
    assert_eq!(held.len(), old.len() + 1);
    let whole = maykr_core::Adoption::of(&[], &old).unwrap().dropped;
    let [lost] = &whole[..] else {
        panic!("one link of the ring: {whole:?}");
    };
    for bead in &old {
        let not = (bead.id == lost.from).then_some(&lost.to);
        is_as_exported(&held[&bead.id], bead, not);
    }
    let said: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(said["adopted"]["dropped"], json!(whole), "named to the end");
}
