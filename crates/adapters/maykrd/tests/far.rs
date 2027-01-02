//! An Arena that is another host, over the daemon's real configuration:
//! where everything of a session is made, and what `maykrd check` says.
//!
//! The first half uses the double with a file system of its own
//! (`FarArena`): the Arena's paths are not there on this host. The second
//! half uses a stand-in for `ssh`, a script that runs the command here in
//! another home. No connection is made by any of them.

mod guard;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use maykr_api::{MayOpen, Projects};
use maykr_core::harness::Choice;
use maykr_core::harness_config::{Host, Profile, Setting};
use maykr_core::steering::{Action, Guarded, Steering};
use maykr_core::{
    Actor, ArenaExec, ArenaName, BeadId, BeadKind, BeadState, BeadStore, Call, ChangeSeq,
    GuardCall, LaunchSpec, LedgerState, Mux, NewBead, OPENED, ProjectKey, SeatAddress, Seated,
    Secret, SessionId, SessionState, Stall, Started, SummonId, Timestamp, WorktreeError,
};
use maykr_daemon::launch::{TOKEN as TOKEN_FILE, session_dir, told};
use maykr_daemon::programs::ArenaPrograms;
use maykr_daemon::tools::{LocalExec, Recipe, Site as ToolSite};
use maykr_daemon::{
    Chore, DaemonConfig, Home, Known, Launching, Programs, Setup, arenas, files, programs,
};
use maykr_engine::{
    Cleared, Engine, LANDED_KEPT, ManagedTool, Opened, Running, Sessions, ToolState, Tools, Upgrade,
};
use maykr_git_lab::Lab;
use maykr_harness_claude::{ArenaHarness, ClaudeHarness, PROFILE};
use maykr_testkit::{FakeForge, FakeGate, FakeLedger, FakeMux, FarArena, SharedBeadStore};
use maykrd::arena_tools::MaykrRelease;
use maykrd::check::{Report, Status, check};
use maykrd::compose;
use maykrd::dropped::{DROPPED_KEPT, Dropped, Held, NOTE};
use maykrd::init::init;
use maykrd::rest::{Rest, Shared, known, place};
use maykrd::seats::session_path;
use maykrd::ways::Ways;

/// The daemon's own host.
fn ganymede() -> ArenaName {
    "ganymede".parse().unwrap()
}

/// Another one.
fn triton() -> ArenaName {
    "triton".parse().unwrap()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn program(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    maykr_testkit::put_program(path, text);
}

/// What stands for the mux's tool over there: its server has no session.
const MUX_THERE: &str = r#"#!/bin/sh
if [ "$1" = version ]; then echo 'rex 1.0.1'; exit; fi
cat >/dev/null
echo '{"sessions":{}}'
"#;

/// What stands for the harness on either host: it says its version.
const HARNESS_THERE: &str = "#!/bin/sh\n[ \"$*\" = --version ] && echo '2.1.295 (Claude Code)'\n";

/// A daemon's home and two Arenas: ganymede is this host, triton another.
struct Site {
    lab: Lab,
    home: Home,
}

impl Site {
    /// `there` turns the name of a file of triton into its path as the
    /// daemon knows it.
    fn new(there: impl Fn(&str) -> String) -> Self {
        // A short name: the path of a socket below it must not be too long.
        let lab = Lab::new("far");
        let dir = |name: &str| lab.dir(name).display().to_string();
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(dir("daemon/config")),
            "MAYKR_STATE_DIR" => Some(dir("daemon/state")),
            _ => None,
        };
        let home = Home::from_env(var).unwrap();
        let far = lab.dir("far");
        for (name, text) in [
            ("maykr", "#!/bin/false\n"),
            ("maykr-shim", guard::SHIM),
            ("guard", guard::TOOL),
            ("harness", HARNESS_THERE),
        ] {
            program(&far.join("bin").join(name), text);
            program(&lab.dir("daemon/bin").join(name), text);
        }
        // The server of neither host is asked: this answers in its place.
        program(&far.join("bin/mux"), MUX_THERE);
        program(&lab.dir("daemon/bin/mux"), MUX_THERE);
        std::os::unix::fs::symlink(lab.program(), far.join("bin/git")).unwrap();
        write(&far.join("home/agent/.claude.json"), "{}");
        write(&lab.dir("daemon/arena/home/.claude.json"), "{}");
        let arenas = format!(
            "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"daemon\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"own\"\n\n\
             [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"own\"\nreach = \"ssh:agent@triton.invalid\"\ndaemon = \"tcp:100.64.0.5:7411\"\n",
            dir("daemon/arena/home"),
            dir("daemon/arena/work"),
            there("home/agent"),
            there("work"),
        );
        let config = lab.dir("daemon/config");
        write(&config.join("arenas.toml"), &arenas);
        write(&config.join("daemon.toml"), "listen = \"127.0.0.1:7411\"\n");
        // Without the stand-in, a call of ssh could only fail.
        let own = format!(
            "store = \"/bin/ls\"\nmux = \"{}\"\ngit = \"{}\"\nmaykr = \"{}\"\nshim = \"{}\"\nguard = \"{}\"\nproof = \"/bin/ls\"\npath = [\"/usr/bin\", \"/bin\"]\nssh = \"{}\"\n\n[harness]\nclaude = \"{}\"\n\n",
            dir("daemon/bin/mux"),
            lab.program().display(),
            dir("daemon/bin/maykr"),
            dir("daemon/bin/maykr-shim"),
            dir("daemon/bin/guard"),
            dir("daemon/bin/ssh"),
            dir("daemon/bin/harness"),
        );
        let table = format!(
            "[arena.triton]\nmux = \"{}\"\ngit = \"{}\"\nmaykr = \"{}\"\nshim = \"{}\"\nguard = \"{}\"\npath = [\"/usr/bin\", \"/bin\"]\n\n[arena.triton.harness]\nclaude = \"{}\"\n",
            there("bin/mux"),
            there("bin/git"),
            there("bin/maykr"),
            there("bin/maykr-shim"),
            there("bin/guard"),
            there("bin/harness"),
        );
        write(&config.join("tools.toml"), &format!("{own}{table}"));
        write(
            &config.join("slayer/allowed_signers"),
            "slayer ssh-ed25519 AAAAC3Nza test\n",
        );
        init(&home, Some(&"widget".parse().unwrap())).unwrap();
        let project = config.join("projects/widget");
        write(
            &project.join("limits.toml"),
            "cap = 3\nreceipt_deadline = 60\nlease = 600\nmax_starts = 3\n",
        );
        write(
            &project.join("gate.toml"),
            "command = [\"/bin/true\"]\ntime_limit = 60\n",
        );
        write(
            &project.join("forge.toml"),
            &format!("remote = \"{}\"\n", lab.remote().display()),
        );
        Self { lab, home }
    }

    fn shared(&self, exec: Rc<dyn ArenaExec>) -> Shared {
        let daemon = DaemonConfig::read(&self.home).unwrap();
        let arenas = arenas::load(&self.home).unwrap().unwrap();
        let programs = programs::load(&self.home).unwrap().unwrap();
        let ways = Ways::default().with(triton(), exec);
        Shared {
            home: self.home.clone(),
            mux: compose::mux(&daemon, &arenas, &programs, &ways).unwrap(),
            ways,
            daemon,
            arenas,
            programs,
            seed: 7,
        }
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.lab.dir("daemon/config").join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} has no {from}");
        fs::write(&path, text.replacen(from, to, 1)).unwrap();
    }
}

/// Every file below a directory.
fn below(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if entry.file_type().unwrap().is_dir() {
                open.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

struct Far {
    site: Site,
    far: FarArena,
    mux: FakeMux,
    launching: Launching<FakeMux, ArenaHarness>,
}

impl Far {
    /// Where a program of an Arena lies on this disk.
    fn program(&self, arena: &ArenaName, name: &str) -> PathBuf {
        let host = if *arena == ganymede() {
            "daemon"
        } else {
            "far"
        };
        self.site.lab.dir(host).join("bin").join(name)
    }

    /// The daemon starts anew: the files are read as they are now.
    fn again(&mut self) {
        let shared = self.site.shared(Rc::new(self.far.clone()));
        let project = "widget".parse().unwrap();
        let files = files::load(&self.site.home, &project, &known()).unwrap();
        let seats = shared.seats(&project, &files).unwrap();
        let sessions = place::sessions(&self.site.home, &project);
        let launching = shared.launching(self.mux.clone(), &files, seats, &sessions);
        self.launching = launching.unwrap();
    }
}

fn far() -> Far {
    let prefix = format!("/maykr-far-d-{}", std::process::id());
    let site = Site::new(|name| format!("{prefix}/{name}"));
    let root = site.lab.dir("far");
    let exec = LocalExec::new(triton(), root.join("home/agent"));
    let far = FarArena::new(Rc::new(exec), &root, &prefix).forbid(&site.lab.dir("daemon"));
    let shared = site.shared(Rc::new(far.clone()));
    let project = "widget".parse().unwrap();
    let files = files::load(&site.home, &project, &known()).unwrap();
    // The Project opens while triton is away: only its sessions wait.
    far.away(true);
    let seats = shared.seats(&project, &files).unwrap();
    far.away(false);
    let mux = FakeMux::new();
    let sessions = place::sessions(&site.home, &project);
    let launching = shared.launching(mux.clone(), &files, seats, &sessions);
    let launching = launching.unwrap();
    Far {
        site,
        far,
        mux,
        launching,
    }
}

const TOKEN: &str = "launch-token-not-a-secret";

fn summon(seq: u32) -> (SummonId, LaunchSpec) {
    let id: SummonId = format!("{seq}:r4-assign:sentinel@widget/widget-1")
        .parse()
        .unwrap();
    let mut spec = LaunchSpec::for_summon(&id, &"widget-1".parse().unwrap());
    spec.run.token = Some(Secret::new(TOKEN));
    (id, spec)
}

#[test]
#[ignore = "full check: needs the real git"]
fn everything_of_a_session_is_made_on_its_arena_and_removed_there() {
    let mut it = far();
    let daemon = it.site.lab.dir("daemon");
    let before = below(&daemon);
    let (id, spec) = summon(1);

    let started = it.launching.start(&triton(), &id, &spec);

    assert_eq!(started, Ok(Started::New));
    assert_eq!(below(&daemon), before, "written on the daemon's disk");
    assert!(!it.far.leaked());
    let work = it.far.path("work/widget");
    let dir = session_dir(&work.join("sessions"), &id);
    let there = |path: &Path| it.far.real(path);
    for path in below(&there(&dir)) {
        let meta = fs::symlink_metadata(&path).unwrap();
        if !meta.is_symlink() {
            let mode = meta.permissions().mode();
            assert_eq!(mode & 0o077, 0, "{path:?} can be read by others");
        }
    }
    for tool in ["bd", "git"] {
        let link = fs::read_link(there(&dir).join("shims").join(tool)).unwrap();
        assert!(link.ends_with("bin/maykr-shim"), "{link:?}");
    }
    assert!(there(&dir).join("shims/activate.sh").is_file());
    let run = it.mux.launched(&triton(), &id).unwrap().run;
    let tree = run.dir.clone().unwrap();
    assert!(tree.starts_with(work.join("worktrees")));
    assert!(there(&tree).join(".git").is_file());
    let state = fs::read_to_string(there(&it.far.path("home/agent/.claude.json"))).unwrap();
    assert!(state.contains("hasTrustDialogAccepted"));
    // What the session is given names nothing of the daemon's host.
    let given = format!(
        "{:?}{:?}{:?}{:?}",
        run.command, run.env, run.dir, run.daemon
    );
    assert!(!given.contains(daemon.to_str().unwrap()), "{given}");
    assert!(given.contains("tcp:100.64.0.5:7411"), "{given}");
    assert!(!format!("{:?}", it.far.calls()).contains(TOKEN));
    for path in below(&it.site.lab.dir("far")) {
        let text = fs::read(&path).unwrap_or_default();
        let found = text
            .windows(TOKEN.len())
            .any(|part| part == TOKEN.as_bytes());
        let its_own = path == there(&dir.join(TOKEN_FILE));
        assert_eq!(found, its_own, "the token and {path:?}");
    }
    assert_eq!(
        run.env[maykr_core::env::TOKEN_FILE],
        dir.join(TOKEN_FILE).to_str().unwrap()
    );
    assert!(run.token.is_none() && !given.contains(TOKEN));

    // Stopped, its directory is gone with all that lay in it. The worktree
    // is the engine's to remove, by its own rule.
    it.launching.stop(&triton(), &id).unwrap();
    assert!(!there(&dir).exists());
    assert!(there(&tree).join(".git").is_file());
    assert!(there(&work.join("clone")).exists());
    // Forgotten after that, there is nothing left to do.
    assert_eq!(it.launching.forget(&triton(), &id), Ok(()));
    assert!(there(&tree).join(".git").is_file());
}

/// `own` and a socket are servers of the host of the Arena. Asked from
/// here they would be the daemon's own, and its sessions would start on
/// the daemon's host.
#[test]
#[ignore = "full check: needs the real git"]
fn the_mux_of_an_arena_is_asked_over_there_whatever_its_word() {
    let it = far();
    let tool = it.far.path("bin/mux").display().to_string();
    let socket = it.far.path("s.sock").display().to_string();
    for word in ["own".to_owned(), format!("socket:{socket}")] {
        let config = it.site.lab.dir("daemon/config/arenas.toml");
        let text = fs::read_to_string(&config).unwrap();
        let (here, there) = text.split_at(text.find("\"triton\"").unwrap());
        let there = there.replacen("mux = \"own\"", &format!("mux = \"{word}\""), 1);
        fs::write(&config, format!("{here}{there}")).unwrap();
        let shared = it.site.shared(Rc::new(it.far.clone()));
        let before = it.far.calls().len();

        assert_eq!(shared.mux.list(&triton()), Ok(Vec::new()));

        let calls = it.far.calls().split_off(before);
        assert_eq!(calls.len(), 1, "{calls:?}");
        let words = std::iter::once(&calls[0].program).chain(&calls[0].args);
        let words: Vec<&String> = words.collect();
        assert!(words.contains(&&tool), "{words:?}");
        let named = words.contains(&&format!("unix://{socket}"));
        assert_eq!(named, word != "own", "{words:?}");
    }
}

/// The mux a beat works with leaves an Arena alone that did not answer a
/// command a moment ago: it says so at once and asks nobody there.
#[test]
#[ignore = "full check: needs the real git"]
fn the_mux_of_a_project_asks_nothing_of_an_arena_that_is_away() {
    let it = far();
    let way = Rc::new(it.far.clone());
    let mut shared = it.site.shared(way.clone());
    shared.ways = Ways::default().watching(triton(), way, None);
    let ways = shared.ways.clone();
    let project: ProjectKey = "widget".parse().unwrap();
    let mut rest = Rest::new(shared);
    rest.add(&project).unwrap();
    let mux = rest.open(&project).unwrap().mux;
    assert_eq!(mux.list(&triton()), Ok(Vec::new()));
    it.far.away(true);
    let call = Call::new("/bin/sh", &["-c", ":"]);
    let exec = ways.exec(&triton()).expect("a way");
    exec.run(&triton(), &call).expect_err("it is away");
    exec.run(&triton(), &call).expect_err("it is away");
    it.far.away(false);
    let before = it.far.calls().len();

    let said = mux.list(&triton()).expect_err("it is left alone");

    let said = said.to_string();
    assert!(said.contains("it did not answer lately"), "{said}");
    assert_eq!(it.far.calls().len(), before);
}

#[test]
#[ignore = "full check: needs the real git"]
fn every_session_is_given_a_browser_of_its_own_and_nothing_is_made_for_it() {
    let mut it = far();
    // The daemon's own host, and another one.
    let arenas = arenas::load(&it.site.home).unwrap().unwrap();
    assert_eq!(arenas.list().len(), 2);
    for arena in arenas.list().iter().map(|arena| &arena.name) {
        let mut names = Vec::new();
        for seq in [1, 2] {
            let (id, mut spec) = summon(seq);
            // The name is the Session's, whichever brief it fetches.
            spec.brief = summon(1).0;
            it.launching.start(arena, &id, &spec).unwrap();
            let env = it.mux.launched(arena, &id).unwrap().run.env;
            for (name, value) in maykr_browser_ab::session_env(&id) {
                assert_eq!(env.get(&name), Some(&value), "{name} on {arena}");
            }
            names.push(env[maykr_browser_ab::NAMESPACE_ENV].clone());
        }
        assert_ne!(names[0], names[1], "two sessions on {arena}");
    }
    let asked = format!("{:?}", it.far.calls());
    assert!(!asked.contains("browser"), "{asked}");
}

/// Starts a session of a seat and commits in its worktree with the
/// environment it was started with, on a host whose git has this
/// configuration. Gives who the commit is by, author and committer, or what
/// git said.
fn commits_in(it: &mut Far, id: &str, configured: &str) -> Result<String, String> {
    let id: SummonId = id.parse().unwrap();
    let mut spec = LaunchSpec::for_summon(&id, &"widget-1".parse().unwrap());
    spec.run.token = Some(Secret::new(TOKEN));
    // The shipped roles: a Sentinel needs the other host.
    let arena = match spec.role.as_str() {
        "sentinel" => triton(),
        _ => ganymede(),
    };
    it.launching.start(&arena, &id, &spec).unwrap();
    let run = it.mux.launched(&arena, &id).unwrap().run;
    let tree = on_disk(it, &arena, run.dir.as_ref().unwrap());
    let home = it.site.lab.dir("person");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join(".gitconfig"), configured).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new(it.site.lab.program());
        command
            .env_clear()
            .env("HOME", &home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(&run.env)
            .current_dir(&tree)
            .args(args);
        command.output().unwrap()
    };
    let made = git(&["commit", "-q", "--allow-empty", "-m", "Work"]);
    if !made.status.success() {
        return Err(String::from_utf8_lossy(&made.stderr).into_owned());
    }
    let by = git(&["log", "-1", "--format=%an <%ae>, %cn <%ce>"]);
    Ok(String::from_utf8_lossy(&by.stdout).trim().to_owned())
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_session_commits_as_its_project_says_and_never_as_the_person_of_the_host() {
    let mut it = far();
    let person = "[user]\n\tname = Some Person\n\temail = person@example.invalid\n";
    let uac = "2:r1-go:uac@widget";
    let sentinel = |seq: u32| format!("{seq}:r4-assign:sentinel@widget/widget-1");

    // The Project names nobody: no commit, whatever the host has.
    it.again();
    for (seq, configured) in [(1, ""), (2, person)] {
        let refused = commits_in(&mut it, &sentinel(seq), configured).unwrap_err();
        assert!(refused.contains("empty ident name"), "{refused}");
    }

    let forge = it.site.lab.dir("daemon/config/projects/widget/forge.toml");
    let text = fs::read_to_string(&forge).unwrap();
    let author =
        "[author]\nname = \"widget-factory[bot]\"\nemail = \"7+factory@example.invalid\"\n";
    write(&forge, &format!("{text}\n{author}"));
    it.again();
    let bot = "widget-factory[bot] <7+factory@example.invalid>";
    let by_bot = Ok(format!("{bot}, {bot}"));
    assert_eq!(commits_in(&mut it, &sentinel(3), ""), by_bot);
    assert_eq!(commits_in(&mut it, &sentinel(4), person), by_bot);
    // The coordinating role acts as the Slayer, as its file says.
    let slayer = "Some Person <person@example.invalid>";
    assert_eq!(
        commits_in(&mut it, uac, person),
        Ok(format!("{slayer}, {slayer}"))
    );

    it.site.edit(
        "projects/widget/roles/uac.toml",
        "acts_as = \"slayer\"\n",
        "",
    );
    it.again();
    let uac = "5:r1-go:uac@widget";
    assert_eq!(commits_in(&mut it, uac, person), by_bot);
    assert_eq!(commits_in(&mut it, &sentinel(6), person), by_bot);
}

#[test]
#[ignore = "full check: needs the real git"]
fn work_that_is_nowhere_else_is_never_removed() {
    let mut it = far();
    let (id, spec) = summon(1);
    it.launching.start(&triton(), &id, &spec).unwrap();
    let tree = it.mux.launched(&triton(), &id).unwrap().run.dir.unwrap();
    let tree = it.far.real(&tree);
    it.site.lab.commit_in(&tree, "work.txt", "not pushed\n");
    it.mux.end(&triton(), &id);

    it.launching.forget(&triton(), &id).unwrap();

    assert!(tree.join("work.txt").is_file());
    assert_eq!(it.mux.state(&triton(), &id), SessionState::Absent);
    // Nor by the way the engine removes a worktree.
    let project: ProjectKey = "widget".parse().unwrap();
    let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
    rest.add(&project).unwrap();
    let mut trees = rest.worktrees(&project, &triton()).unwrap();
    trees.sync().unwrap();
    let refused = trees.remove(id.seat());
    assert!(
        matches!(refused, Err(WorktreeError::NotPublished { .. })),
        "{refused:?}"
    );
    assert!(tree.join("work.txt").is_file());
}

/// A seat the Slayer takes by hand is handed what the daemon's own session
/// of the role would be told. Its terminal is looked for with the mux of
/// the daemon, on the server of the role's Arena.
#[test]
#[ignore = "full check: needs the real git"]
fn a_seat_taken_by_hand_is_told_what_a_session_of_the_coordinating_role_is_told() {
    let it = far();
    let project: ProjectKey = "widget".parse().unwrap();
    let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
    // A Project that is not open has no seat to take.
    assert!(rest.by_hand(&project).is_none());
    rest.add(&project).unwrap();

    let by_hand = rest.by_hand(&project).expect("a hand on terminals");

    let files = files::load(&it.site.home, &project, &known()).unwrap();
    let uac = &files.setups[files.rules.coordinator()];
    assert_eq!(by_hand.prompt, told(uac));

    // The guard is for the sessions the daemon starts. This one it does not
    // start: without the tool the seat is there to take all the same, and
    // nothing is asked of the Arena for it.
    for arena in [ganymede(), triton()] {
        fs::remove_file(it.program(&arena, "guard")).unwrap();
    }
    let before = it.far.calls().len();
    let by_hand = rest.by_hand(&project).expect("a hand on terminals");
    assert_eq!(by_hand.prompt, told(uac));
    assert_eq!(it.far.calls().len(), before);
}

/// What the Slayer can have opened, and what he is proposed, is what the
/// role files say: the shipped ones of the PM and the UAC have a table for
/// it. They are read when the daemon starts.
#[test]
#[ignore = "full check: needs the real git"]
fn what_can_be_opened_is_what_the_role_files_say_when_the_daemon_starts() {
    let it = far();
    let project: ProjectKey = "widget".parse().unwrap();
    let start = || {
        let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
        // A Project that is not open has nothing to open.
        assert!(rest.openings(&project).is_empty());
        rest.add(&project).unwrap();
        rest
    };
    let may = |yolo, interactive| MayOpen {
        interactive,
        harness: "claude".to_owned(),
        harnesses: vec!["claude".to_owned()],
        yolo,
        refused: BTreeMap::new(),
    };
    let pm = || ("pm".parse().unwrap(), may(false, false));
    let uac = |yolo| ("uac".parse().unwrap(), may(yolo, true));
    let role = "projects/widget/roles/uac.toml";
    let rest = start();

    assert_eq!(rest.openings(&project), [pm(), uac(true)].into());

    it.site.edit(role, "\nyolo = true\n", "\n");
    assert_eq!(rest.openings(&project), [pm(), uac(true)].into());
    let rest = start();
    assert_eq!(rest.openings(&project), [pm(), uac(false)].into());
    // Without the line it works alone.
    it.site.edit(role, "\ninteractive = true\n", "\n");
    let alone = ("uac".parse().unwrap(), may(false, false));
    assert_eq!(start().openings(&project), [pm(), alone].into());
    // Without the table nobody opens it.
    it.site.edit(role, "\n[open]\n", "\n");
    assert_eq!(start().openings(&project), [pm()].into());
}

/// No session of such a role could be started: the Slayer hears it when the
/// daemon starts, and not from a session that does not come.
#[test]
#[ignore = "full check: needs the real git"]
fn a_role_on_a_harness_that_may_not_run_refuses_the_project_and_says_which() {
    let project: ProjectKey = "widget".parse().unwrap();
    let refused = |change: fn(&Site)| {
        let it = far();
        change(&it.site);
        let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
        let refused = rest.add(&project).expect_err("it may not run").to_string();
        assert!(rest.openings(&project).is_empty());
        refused
    };

    // One this daemon has no adapter for. It has no tiers either.
    let foreign = refused(|site| {
        let role = "projects/widget/roles/uac.toml";
        site.edit(role, "name = \"claude\"", "name = \"other\"");
        site.edit(role, "\ntier = \"flagship\"", "");
    });
    for part in ["the role uac: other may not run", "no adapter", "claude"] {
        assert!(foreign.contains(part), "{foreign}");
    }
    // One the Arena of the role has no program for.
    let nowhere = refused(|site| {
        let there = "[arena.triton.harness]\nclaude = ";
        site.edit("tools.toml", there, "[arena.triton.harness]\nother = ");
    });
    for part in [
        "the role sentinel: claude may not run in the arena triton",
        "[arena.triton.harness]",
    ] {
        assert!(nowhere.contains(part), "{nowhere}");
    }
    // An Arena that is not described to the end is not blamed on the
    // programs: the first of the site is the one the UAC runs in.
    let vague = refused(|site| site.edit("arenas.toml", "mux = \"own\"\n", ""));
    assert!(vague.contains("arenas.toml names no mux"), "{vague}");
    assert!(!vague.contains("tools.toml"), "{vague}");
}

/// The archive a person built for a second Arena: the programs of maykr as
/// scripts, in the directory the Slayer fills, and the table that names it.
fn release(site: &Site, version: &str) -> String {
    let build = site.lab.dir(&format!("daemon/build-{version}"));
    program(
        &build.join("maykr"),
        &format!("#!/bin/sh\n[ \"$1\" = --version ] && echo {version}\n"),
    );
    program(&build.join("maykr-shim"), guard::SHIM);
    program(&build.join("maykr-statusline"), "#!/bin/sh\necho a line\n");
    let releases = site.lab.dir("daemon/releases");
    fs::create_dir_all(&releases).unwrap();
    let file = format!("maykr-{version}.tar.gz");
    let packed = std::process::Command::new("/usr/bin/tar")
        .arg("-czf")
        .arg(releases.join(&file))
        .arg("-C")
        .arg(&build)
        .args(["maykr", "maykr-shim", "maykr-statusline"])
        .status()
        .unwrap();
    assert!(packed.success());
    let here: ArenaName = "ganymede".parse().unwrap();
    let place = |name: &str| site.lab.dir(name).display().to_string();
    let own = LocalExec::new(here.clone(), place("daemon/arena/home"));
    let own = ToolSite::new(Rc::new(own), here, &place("daemon/none")).unwrap();
    let sum = own
        .sha256(&place(&format!("daemon/releases/{file}")))
        .unwrap();
    let platform = own.platform().unwrap();
    format!(
        "\n[release.maykr]\nversion = \"{version}\"\nfrom = \"{}\"\n[release.maykr.files]\n{platform} = {{ file = \"{file}\", sha256 = \"{sum}\" }}\n",
        releases.display()
    )
}

struct Nobody;

impl Sessions for Nobody {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

fn arena_tools(it: &Far) -> Tools {
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let arena = shared.arenas.get(&triton()).unwrap();
    let exec: Rc<dyn ArenaExec> = Rc::new(it.far.clone());
    let all = maykrd::arena_tools::tools(arena, &shared.programs, &exec).unwrap();
    all.into_iter().fold(Tools::new(), |tools, (name, tool)| {
        tools.with(ManagedTool {
            name: name.parse().unwrap(),
            arena: triton(),
            tool,
            backup: None,
        })
    })
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_managed_program_is_placed_there_and_a_session_then_runs_it_by_a_path_that_stays() {
    let mut it = far();
    let config = it.site.lab.dir("daemon/config/tools.toml");
    let table = release(&it.site, "1.0.0");
    for name in ["maykr", "maykr-shim"] {
        let path = it.far.path("bin").join(name).display().to_string();
        it.site.edit("tools.toml", &path, "managed");
    }
    let without = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("{without}{table}")).unwrap();
    it.again();
    let before = below(&it.site.lab.dir("daemon"));

    // Not there yet: no session, and the answer says what to do.
    let (id, spec) = summon(1);
    let refused = format!("{:?}", it.launching.start(&triton(), &id, &spec));
    assert!(
        refused.contains("maykr tool upgrade <name> --arena triton"),
        "{refused}"
    );

    let mut tools = arena_tools(&it);
    let listed: Vec<(String, ToolState)> = (tools.list().iter())
        .map(|tool| (tool.name.to_string(), tool.state))
        .collect();
    let not = |name: &str| (name.to_owned(), ToolState::NotInUse);
    let all = [not("maykr"), not("claude"), not("dcg"), not("git")];
    assert_eq!(listed, all);
    let mut upgrade = |name: &str| {
        let done = tools.upgrade(&name.parse().unwrap(), None, &Nobody);
        done.unwrap().remove(0).outcome
    };
    let maykr = upgrade("maykr");
    assert!(matches!(maykr, Upgrade::Upgraded { .. }), "{maykr:?}");
    // A person's program is taken as it is, once it passed.
    let git = upgrade("git");
    assert!(matches!(git, Upgrade::Upgraded { .. }), "{git:?}");
    // The harness there has no help that names what a session needs.
    let harness = upgrade("claude");
    assert!(
        matches!(harness, Upgrade::CheckFailed { .. }),
        "{harness:?}"
    );

    let started = it.launching.start(&triton(), &id, &spec);
    assert_eq!(started, Ok(Started::New));
    let used = it.far.path("work/.maykr/tools/use/maykr");
    let run = it.mux.launched(&triton(), &id).unwrap().run;
    let path = run.env["PATH"].clone();
    assert!(path.contains(used.to_str().unwrap()), "{path}");
    let dir = session_dir(&it.far.path("work/widget/sessions"), &id);
    let link = fs::read_link(it.far.real(&dir).join("shims/git")).unwrap();
    assert!(link.ends_with("work/.maykr/tools/use/maykr/maykr-shim"));
    // Beside the CLI, where the PATH of the session finds it by its name.
    assert!(it.far.real(&used).join("maykr-statusline").is_file());

    // The next version: the path is the same, the program another.
    let next = release(&it.site, "1.1.0");
    fs::write(&config, format!("{without}{next}")).unwrap();
    let mut tools = arena_tools(&it);
    let done = tools.upgrade(&"maykr".parse().unwrap(), None, &Nobody);
    assert!(done.unwrap()[0].outcome.good());
    let says = it.far.run(
        &triton(),
        &Call::new(used.join("maykr").to_str().unwrap(), &["--version"]),
    );
    assert_eq!(says.unwrap().stdout, "1.1.0\n");
    // On the daemon's disk is what the Slayer put there, and no more.
    let own = |path: &PathBuf| !path.to_string_lossy().contains("1.1.0");
    let after: Vec<PathBuf> = below(&it.site.lab.dir("daemon"))
        .into_iter()
        .filter(own)
        .collect();
    assert_eq!(after, before);
    assert!(!it.far.leaked());
}

/// Without the key `guard` the daemon's own copy is meant, on its own host
/// too. No archive is fetched here: the version lies there already, and the
/// daemon checks it and takes it into use.
#[test]
#[ignore = "full check: needs the real git"]
fn the_daemon_places_the_guard_where_the_sessions_look_for_it() {
    let it = far();
    for arena in [ganymede(), triton()] {
        let named = it.program(&arena, "guard");
        let named = if arena == triton() {
            it.far.path("bin/guard")
        } else {
            named
        };
        let line = format!("guard = \"{}\"\n", named.display());
        it.site.edit("tools.toml", &line, "");
    }
    let own = it.site.home.tools();
    let there = it.site.lab.dir("far/work/.maykr/tools");
    for tools in [&own, &there] {
        program(&tools.join("dcg/0.18.1/dcg"), guard::TOOL);
    }

    let shared = it.site.shared(Rc::new(it.far.clone()));
    let store = maykr_bead_bd::Tool::new("/bin/ls", it.site.home.state()).unwrap();
    let backups = compose::backups(&it.site.home, &shared.daemon, store).unwrap();
    let backups = Rc::new(std::cell::RefCell::new(backups));
    let (home, ways) = (&it.site.home, &shared.ways);
    let mut tools = compose::tools(home, &shared.arenas, &shared.programs, ways, &backups).unwrap();
    let dcg = "dcg".parse().unwrap();
    let done = tools.upgrade(&dcg, None, &Nobody).unwrap();

    let arenas: Vec<ArenaName> = done.iter().map(|done| done.arena.clone()).collect();
    assert_eq!(arenas, [ganymede(), triton()]);
    for (done, tools) in done.iter().zip([&own, &there]) {
        assert!(done.outcome.good(), "{done:?}");
        let arena = shared.arenas.get(&done.arena).unwrap();
        let programs = maykrd::arena_tools::programs_on(arena, &shared.programs, &own);
        let guard = programs.unwrap().unwrap().guard.unwrap();
        let real = if done.arena == triton() {
            it.far.real(&guard)
        } else {
            guard
        };
        assert_eq!(real, tools.join("use/dcg/dcg"));
        assert_eq!(fs::read_to_string(real).unwrap(), guard::TOOL);
    }
}

/// The harness finds the program of the shipped status line by its name,
/// so it lies beside the CLI. The script packs what the daemon looks for in
/// an archive: one that lacks a program is refused.
#[test]
fn a_release_has_the_status_line_beside_the_cli() {
    let programs = MaykrRelease.files();
    let shipped = Profile::parse(PROFILE).unwrap();
    let line = shipped.get(&"statusLine".parse().unwrap());
    let line = line.and_then(Setting::value).expect("a status line");
    let program = line["command"].as_str().expect("a command");
    assert!(programs.contains(&program), "{program}: {programs:?}");

    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/release.sh");
    let script = fs::read_to_string(script).unwrap();
    let call = |of: &str| script.lines().find(|line| line.starts_with(of)).unwrap();
    let built = call("cargo build ").split(" --bin ").skip(1);
    assert_eq!(built.collect::<Vec<_>>(), programs);
    let (_, packed) = call("tar ").split_once("/release\" ").unwrap();
    assert_eq!(packed.split(' ').collect::<Vec<_>>(), programs);
}

#[test]
#[ignore = "full check: needs the real git"]
fn on_the_daemons_own_host_no_program_is_managed_by_this_word() {
    let it = far();
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let mut programs = shared.programs.clone();
    let ganymede: ArenaName = "ganymede".parse().unwrap();
    let mut table = programs.arenas[&triton()].clone();
    table.mux = None;
    let plain = table.clone();
    table.maykr = "managed".into();
    programs.arenas.insert(ganymede.clone(), table);
    let arena = shared.arenas.get(&ganymede).unwrap();

    let refused =
        maykrd::arena_tools::programs_on(arena, &programs, &it.site.home.tools()).unwrap_err();

    assert!(
        refused.contains("own host") && refused.contains("[arena.ganymede]"),
        "{refused}"
    );
    programs.arenas.insert(ganymede, plain);
    assert!(maykrd::arena_tools::programs_on(arena, &programs, &it.site.home.tools()).is_ok());
}

/// The daemon asks the mux of its own host with its own tool, and that of
/// another host with the tool there.
#[test]
#[ignore = "full check: needs the real git"]
fn the_table_of_an_arena_names_its_mux_when_it_is_another_host_and_only_then() {
    let it = far();
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let mut programs = shared.programs.clone();
    let refused = |programs: &Programs, name: &str| {
        let arena = shared.arenas.get(&name.parse().unwrap()).unwrap();
        maykrd::arena_tools::programs_on(arena, programs, &it.site.home.tools()).unwrap_err()
    };
    let table = programs.arenas[&triton()].clone();

    programs
        .arenas
        .insert("ganymede".parse().unwrap(), table.clone());
    let here = refused(&programs, "ganymede");
    assert!(here.contains("[arena.ganymede]"), "{here}");
    assert!(here.contains("own host"), "{here}");

    let without = ArenaPrograms { mux: None, ..table };
    programs.arenas.insert(triton(), without);
    let there = refused(&programs, "triton");
    assert!(there.contains("[arena.triton]"), "{there}");
    assert!(there.contains("names no mux"), "{there}");
}

fn at(second: u64) -> Timestamp {
    Timestamp::from_unix_millis(second * 1000)
}

type TheEngine =
    Engine<SharedBeadStore, Launching<FakeMux, ArenaHarness>, FakeLedger, FakeGate, FakeForge>;

/// The engine over the launcher and the Projects of the daemon, with
/// triton as an Arena of its own file system. Work store, mux, ledger,
/// gate and landing are fakes.
struct Played {
    it: Far,
    rest: Rest,
    project: ProjectKey,
    store: SharedBeadStore,
    ledger: FakeLedger,
    gate: FakeGate,
    forge: FakeForge,
}

impl Played {
    fn new() -> Self {
        let it = far();
        let project: ProjectKey = "widget".parse().unwrap();
        let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
        rest.add(&project).unwrap();
        Self {
            it,
            rest,
            project,
            store: SharedBeadStore::new(),
            ledger: FakeLedger::new(),
            gate: FakeGate::new(),
            forge: FakeForge::new(),
        }
    }

    fn engine(&self) -> TheEngine {
        let site = &self.it.site;
        let shared = site.shared(Rc::new(self.it.far.clone()));
        let files = files::load(&site.home, &self.project, &known()).unwrap();
        let seats = shared.seats(&self.project, &files).unwrap();
        let sessions = place::sessions(&site.home, &self.project);
        let mux = shared.launching(self.it.mux.clone(), &files, seats, &sessions);
        Engine::new(
            Guarded::new(self.store.clone(), Steering::default()),
            mux.unwrap(),
            self.ledger.clone(),
            (self.gate.clone(), self.forge.clone()),
            files.rules,
            files.config,
        )
        .unwrap()
    }

    /// What the daemon does at a beat, as the API does it.
    fn beat(&self, second: u64) -> Option<Cleared> {
        let mut engine = self.engine();
        engine.pump(at(second)).unwrap();
        engine.tick(at(second)).unwrap();
        let due = engine.worktrees_due(at(second)).unwrap();
        let (arena, seat) = due.into_iter().next()?;
        assert_eq!(arena, triton());
        let mut trees = self.rest.worktrees(&self.project, &arena).unwrap();
        let cleared = engine.clear_worktree(&seat, trees.as_mut(), at(second));
        Some(cleared.unwrap())
    }

    /// A Sentinel on triton builds a task, publishes it and reports it; it
    /// lands at second 6. Gives its summon and its worktree.
    fn landed(&self) -> (SummonId, PathBuf) {
        self.landed_or(true)
    }

    /// A task with a go, handed to a Sentinel on triton; no beat came yet.
    fn assigned(&self) -> BeadId {
        let mut store = self.store.clone();
        let epic = NewBead::new(BeadKind::Epic, "Ship the widget");
        let epic = store.create(&Actor::Slayer, epic, at(0)).unwrap();
        let mut new = NewBead::new(BeadKind::Task, "Add the model");
        new.parent = Some(epic.clone());
        let bead: BeadId = store.create(&Actor::Slayer, new, at(0)).unwrap();
        let steering = Steering::default();
        let go = steering.preview(&store, Action::Go, &epic).unwrap();
        let go = steering.apply(&mut store, &go.token, &Actor::Slayer, at(0));
        go.unwrap();
        // The daemon begins here: the go wakes nobody else.
        let changes = store.changes_since(ChangeSeq(0)).unwrap();
        self.ledger.set(LedgerState {
            cursor: changes.last().unwrap().seq,
            ..LedgerState::default()
        });
        let seat: SeatAddress = format!("sentinel@widget/{bead}").parse().unwrap();
        store.assign(&Actor::Slayer, &bead, &seat, at(0)).unwrap();
        bead
    }

    /// As `landed`; without `land` the bead stays open, its work published.
    fn landed_or(&self, land: bool) -> (SummonId, PathBuf) {
        let bead = self.assigned();
        let seat: SeatAddress = format!("sentinel@widget/{bead}").parse().unwrap();
        self.beat(1);
        let running = self.it.mux.list(&triton()).unwrap();
        let running = running.into_iter().find(|session| session.running);
        let id = running.expect("a session on triton").id;
        let session: SessionId = "s-1".parse().unwrap();
        self.engine().brief(&id, &session, at(2)).unwrap();

        let tree = self.it.mux.launched(&triton(), &id).unwrap().run.dir;
        let tree = tree.unwrap();
        let real = self.it.far.real(&tree);
        self.it.site.lab.commit_in(&real, "work.txt", "work\n");
        let mut trees = self.rest.worktrees(&self.project, &triton()).unwrap();
        let head = trees.publish(&seat).unwrap();
        let report = maykr_core::Report::Done { head: Some(head) };
        self.engine().report(&session, report, at(3)).unwrap();
        self.it.mux.end(&triton(), &id);
        self.beat(4);
        self.gate.finish_all();
        self.beat(5);
        if !land {
            return (id, tree);
        }
        let ask = || {
            self.engine()
                .request_landing(&Actor::Slayer, &bead, None, at(6))
        };
        let maykr_core::Landing::May(may) = ask().unwrap() else {
            panic!("it may land");
        };
        let put = maykr_core::Lander::land(&mut self.forge.clone(), &may, &mut || true);
        assert_eq!(put, Ok(maykr_core::Put::Done));
        ask().unwrap();
        assert_eq!(self.store.show(&bead).unwrap().state, BeadState::Closed);
        (id, tree)
    }
}

/// A role of the Slayer's own: a file in the Project, and nothing in the
/// code of maykr that knows its name.
#[test]
#[ignore = "full check: needs the real git"]
fn a_role_nobody_shipped_is_opened_from_its_file_alone() {
    let mut played = Played::new();
    let roles = played.it.site.home.config().join("projects/widget/roles");
    write(
        &roles.join("scribe.toml"),
        "scope = \"project\"\nneeds = []\nmay = [\"read\"]\n\
         prompt = \"You are the Scribe: you keep the minutes.\"\n\n\
         [harness]\nname = \"claude\"\ntier = \"budget\"\n\n[open]\nyolo = true\n",
    );
    // The daemon starts anew.
    let site = &played.it.site;
    played.rest = Rest::new(site.shared(Rc::new(played.it.far.clone())));
    played.rest.add(&played.project).unwrap();
    let may = played.rest.openings(&played.project);
    let may = &may[&"scribe".parse().unwrap()];
    assert_eq!((may.harness.as_str(), may.yolo), ("claude", true));

    let seat: SeatAddress = "scribe@widget".parse().unwrap();
    let choice = Choice {
        interactive: true,
        harness: may.harness.clone(),
        yolo: may.yolo,
    };
    let summon: SummonId = format!("1:{OPENED}:{seat}").parse().unwrap();
    let opened = Seated {
        id: summon.clone(),
        session: "s-1".parse().unwrap(),
        arena: ganymede(),
        terminal: None,
        tracker: "widget-0".parse().unwrap(),
        since: at(1),
        choice: None,
    };
    let token = Secret::new(TOKEN);
    let started = (played.engine()).open_seat(&seat, opened, choice.clone(), token, at(1));

    assert_eq!(started, Ok(Opened::New));
    let run = played.it.mux.launched(&ganymede(), &summon).unwrap().run;
    let said = run.command.join(" ");
    for part in ["You are the Scribe", "bypassPermissions"] {
        assert!(said.contains(part), "{part} is not in {said}");
    }
    assert_eq!(run.opened, Some(choice));
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_worktree_of_a_landed_seat_is_removed_on_its_arena_after_its_time() {
    let played = Played::new();
    let (_, tree) = played.landed();
    let real = played.it.far.real(&tree);
    let daemon = played.it.site.lab.dir("daemon");
    let kept = LANDED_KEPT.as_secs();
    assert_eq!(played.beat(10), None);
    let before = below(&daemon);
    assert_eq!(played.beat(10 + kept - 1), None);
    assert!(real.join("work.txt").is_file());

    // An Arena that is away keeps it, and is asked again.
    played.it.far.away(true);
    let away = played.beat(10 + kept);
    assert!(!matches!(away, Some(Cleared::Removed)), "{away:?}");
    played.it.far.away(false);
    assert!(real.join("work.txt").is_file());
    let calls = played.it.far.calls().len();
    assert_eq!(played.beat(10 + kept + 3600), Some(Cleared::Removed));

    assert!(!real.exists());
    assert!(played.ledger.state().worktrees.is_empty());
    // It was done there, down to the note that it was begun.
    let asked = played.it.far.calls().split_off(calls);
    let asked = format!("{asked:?}");
    for what in [tree.to_str().unwrap(), "maykr-removing", "\"remove\""] {
        assert!(asked.contains(what), "{what} is in no command: {asked}");
    }
    let clone = played.it.far.real(&played.it.far.path("work/widget/clone"));
    let note = clone.join("maykr-removing");
    assert_eq!(fs::read_dir(note).unwrap().count(), 0, "a note was left");
    // And nothing of it here.
    assert_eq!(below(&daemon), before);
    assert!(!played.it.far.leaked());
}

#[test]
#[ignore = "full check: needs the real git"]
fn an_arena_without_a_program_starts_nothing_and_says_which() {
    let mut it = far();
    let shim = it.far.path("bin/maykr-shim");
    fs::remove_file(it.far.real(&shim)).unwrap();
    let (id, spec) = summon(1);

    let refused = it.launching.start(&triton(), &id, &spec).unwrap_err();

    let said = refused.to_string();
    assert!(said.contains(shim.to_str().unwrap()), "{said}");
    assert!(said.contains("[arena.triton]"), "{said}");
    assert!(
        !it.far.real(&it.far.path("work")).exists(),
        "nothing was begun"
    );
    // Put there, the next launch goes well.
    program(&it.far.real(&shim), guard::SHIM);
    it.launching.start(&triton(), &id, &spec).unwrap();
}

/// The words the harness runs before every command, as the settings of a
/// session on this disk say it.
fn hook_words(settings: &Path) -> Vec<String> {
    let text = fs::read_to_string(settings).unwrap();
    let settings: serde_json::Value = serde_json::from_str(&text).unwrap();
    let guard = &settings["hooks"]["PreToolUse"][0]["hooks"][0];
    let args = guard["args"].as_array().unwrap().iter();
    let words = std::iter::once(&guard["command"]).chain(args);
    words.map(|w| w.as_str().unwrap().to_owned()).collect()
}

/// The very words the harness will run are run before, where it will run
/// them, with the rules of this session.
#[test]
#[ignore = "full check: needs the real git"]
fn the_guard_is_asked_on_the_arena() {
    let mut it = far();
    let own = "clean = [\"of-the-project\"]\n";
    write(
        &it.site.home.config().join("projects/widget/guard.toml"),
        own,
    );
    it.again();
    let (id, spec) = summon(1);

    assert_eq!(it.launching.start(&triton(), &id, &spec), Ok(Started::New));

    let dir = session_dir(&it.far.path("work/widget/sessions"), &id);
    let there = it.far.path("bin");
    let words = [
        there.join("maykr-shim"),
        PathBuf::from("guard"),
        there.join("guard"),
        dir.join("guard"),
    ];
    let words = words.map(|word| word.display().to_string());
    let calls = it.far.calls();
    let asked = calls.iter().filter(|call| call.program == words[0]);
    let asked: Vec<&Call> = asked.collect();
    assert_eq!(asked.len(), 2, "{asked:?}");
    let tree = it.mux.launched(&triton(), &id).unwrap().run.dir.unwrap();
    for (call, command) in asked.iter().zip(["git status", "git reset --hard"]) {
        assert_eq!(call.args, words[1..]);
        let question = call.stdin.as_deref().unwrap();
        let question: serde_json::Value = serde_json::from_str(question).unwrap();
        assert_eq!(question["tool_input"]["command"], command);
        assert_eq!(question["cwd"], tree.to_str().unwrap());
    }
    assert_eq!(hook_words(&it.far.real(&dir.join("settings.json"))), words);

    // Its rules: the shipped ones, what the Project adds, and its worktree.
    // Nothing else lies beside them, and they are its user's alone.
    let rules = it.far.real(&dir.join("guard"));
    assert_eq!(below(&rules), [rules.join("rules.toml")]);
    let text = fs::read_to_string(rules.join("rules.toml")).unwrap();
    for says in ["containers.docker", "**/of-the-project", "**/target"] {
        assert!(text.contains(says), "{says}: {text}");
    }
    assert!(text.contains(&format!("{}/**", tree.display())), "{text}");

    // On the daemon's own host in the same way.
    assert_eq!(
        it.launching.start(&ganymede(), &id, &spec),
        Ok(Started::New)
    );
    let dir = session_dir(
        &place::sessions(&it.site.home, &"widget".parse().unwrap()),
        &id,
    );
    let own = it.site.lab.dir("daemon/bin");
    let words = [
        own.join("maykr-shim"),
        PathBuf::from("guard"),
        own.join("guard"),
        dir.join("guard"),
    ];
    let words = words.map(|word| word.display().to_string());
    assert_eq!(hook_words(&dir.join("settings.json")), words);
    let tree = it.mux.launched(&ganymede(), &id).unwrap().run.dir.unwrap();
    let text = fs::read_to_string(dir.join("guard/rules.toml")).unwrap();
    assert!(text.contains(&format!("{}/**", tree.display())), "{text}");
}

/// A start that is tried again finds the directory of the one before. What
/// lies in the place of the rules, a link or a list of exceptions, is gone
/// before they are written: the tool takes the directory for its own.
#[test]
#[ignore = "full check: needs the real git"]
fn nothing_from_before_lies_beside_the_rules_of_a_session() {
    let mut it = far();
    let own = place::sessions(&it.site.home, &"widget".parse().unwrap());
    let there = it.far.path("work/widget/sessions");
    for arena in [ganymede(), triton()] {
        let (id, spec) = summon(1);
        let dir = if arena == triton() {
            it.far.real(&session_dir(&there, &id))
        } else {
            session_dir(&own, &id)
        };
        let elsewhere = it.site.lab.dir("daemon").join(format!("elsewhere-{arena}"));
        write(&elsewhere.join("dcg/allowlist.toml"), "from before\n");
        fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join("guard")).unwrap();

        assert_eq!(it.launching.start(&arena, &id, &spec), Ok(Started::New));

        let rules = dir.join("guard");
        assert!(!rules.is_symlink(), "{arena}");
        assert_eq!(below(&rules), [rules.join("rules.toml")], "{arena}");
        // What the link led to is somebody else's, and stays.
        assert_eq!(below(&elsewhere).len(), 2, "{arena}");
    }
}

/// Before that version the program does not know what a hook that fails has to
/// stop, and lets the command run.
#[test]
#[ignore = "full check: needs the real git"]
fn nothing_starts_on_a_harness_that_goes_on_when_the_guard_fails() {
    let old = "#!/bin/sh\n[ \"$*\" = --version ] && echo '2.1.294 (Claude Code)'\n";
    for text in [old, "#!/bin/sh\nexit 1\n"] {
        for said in refused_with("harness", |path| program(path, text)) {
            assert!(said.contains("nothing is started"), "{said}");
            assert!(said.contains("bin/harness"), "{said}");
            assert!(said.contains("maykr tool upgrade claude"), "{said}");
        }
    }
}

/// Starts a session on either host after `breaks` changed its program of
/// this name, and gives what was said. Nothing may start.
fn refused_with(name: &str, breaks: impl Fn(&Path)) -> Vec<String> {
    let mut it = far();
    let mut said = Vec::new();
    for arena in [ganymede(), triton()] {
        let path = it.program(&arena, name);
        let good = fs::read_to_string(&path).unwrap();
        breaks(&path);
        let (id, spec) = summon(1);

        let refused = it.launching.start(&arena, &id, &spec);

        said.push(refused.unwrap_err().to_string());
        assert_eq!(it.mux.list(&arena), Ok(Vec::new()));
        // Put right, the next start goes well.
        program(&path, &good);
        assert_eq!(it.launching.start(&arena, &id, &spec), Ok(Started::New));
    }
    said
}

#[test]
#[ignore = "full check: needs the real git"]
fn nothing_starts_where_the_guard_does_not_answer() {
    // The tool is not there: said before anything is made.
    for said in refused_with("guard", |path| fs::remove_file(path).unwrap()) {
        assert!(said.contains("without a guard"), "{said}");
        assert!(said.contains("bin/guard is no program there"), "{said}");
        assert!(said.contains("put version 0.18.1 there"), "{said}");
    }
    // It is there and says nothing anybody can read.
    for said in refused_with("guard", |path| program(path, "#!/bin/sh\nexit 9\n")) {
        for part in [
            "`git status`",
            "ended with exit code 2 and does not let it go",
            "the guard did not answer",
            "maykrd check",
        ] {
            assert!(said.contains(part), "{said}");
        }
    }
    // A program behind the shims from before there was a guard: no to both,
    // or an end the harness would take for a failure.
    for old in [guard::OLD_SHIM, "#!/bin/false\n"] {
        for said in refused_with("maykr-shim", |path| program(path, old)) {
            assert!(said.contains("does not let it go"), "{said}");
            assert!(said.contains("the same release as this daemon"), "{said}");
        }
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn nothing_starts_where_it_lets_everything_through() {
    // The tool lets go what it must stop.
    let blind = guard::TOOL.replace("'git reset --hard'*)", "'no such command'*)");
    for said in refused_with("guard", |path| program(path, &blind)) {
        let must = "asked about `git reset --hard`";
        assert!(said.contains(must), "{said}");
        assert!(
            said.contains("ended with exit code 0 and does not stop it"),
            "{said}"
        );
    }
    // The program that asks it does, and one whose no is not the one that
    // the harness hands to the agent.
    let shims = [
        "#!/bin/true\n".replace("/bin/true", "/usr/bin/true"),
        guard::SHIM.replace("exit 2; }", "exit 1; }"),
    ];
    for shim in shims {
        for said in refused_with("maykr-shim", |path| program(path, &shim)) {
            assert!(said.contains("does not stop it"), "{said}");
        }
    }
}

/// The files of the user would count as the work of the session, and could
/// be written over by their whole path.
#[test]
#[ignore = "full check: needs the real git"]
fn a_worktree_with_the_home_in_it_opens_nothing() {
    let mut it = far();
    let tree = it.far.path("work/widget/worktrees");
    let (id, spec) = summon(1);
    it.launching.start(&triton(), &id, &spec).unwrap();
    let worktree = it.mux.launched(&triton(), &id).unwrap().run.dir.unwrap();
    assert!(worktree.starts_with(&tree));
    it.launching.stop(&triton(), &id).unwrap();

    // The user of the Arena lives in the worktree of the seat.
    let home = worktree.join("home");
    write(&it.far.real(&home).join(".claude.json"), "{}");
    let was = it.far.path("home/agent").display().to_string();
    let config = it.site.home.config().join("arenas.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace(&was, home.to_str().unwrap())).unwrap();
    it.again();
    // The harness is not made to trust such a directory either, so no
    // session comes of it. The rules were written before that.
    assert!(it.launching.start(&triton(), &id, &spec).is_err());

    let dir = session_dir(&it.far.path("work/widget/sessions"), &id);
    let rules = it.far.real(&dir.join("guard/rules.toml"));
    let rules = fs::read_to_string(rules).unwrap();
    assert!(!rules.contains(worktree.to_str().unwrap()), "{rules}");
    assert!(rules.contains("**/target"), "{rules}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_file_about_the_guard_that_is_refused_opens_no_project() {
    let it = far();
    for (text, says) in [
        ("allow = [\"rm -rf src\"]\n", "guard.toml"),
        ("clean = [\"a/b\"]\n", "plain names of directories"),
        (
            "[rules]\n\"core.git:reset-hard\" = \"let\"\n",
            "core.git:reset-hard cannot be let",
        ),
    ] {
        let file = it.site.home.config().join("projects/widget/guard.toml");
        write(&file, text);
        let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
        let refused = rest.add(&"widget".parse().unwrap()).expect_err(text);
        assert!(refused.to_string().contains(says), "{refused}");
    }
}

/// `tools.toml` names a second harness on both hosts, and it lies on
/// neither. It is asked for by nobody.
#[test]
#[ignore = "full check: needs the real git"]
fn the_one_program_of_a_start_is_asked_for_and_a_missing_other_one_stops_nothing() {
    let mut it = far();
    let gone = it.far.path("bin/gone");
    for table in ["\n[harness]\n", "\n[arena.triton.harness]\n"] {
        let more = format!("{table}other = \"{}\"\n", gone.display());
        it.site.edit("tools.toml", table, &more);
    }
    it.again();
    for arena in [ganymede(), triton()] {
        let (id, spec) = summon(1);
        assert_eq!(it.launching.start(&arena, &id, &spec), Ok(Started::New));
        // Its own is looked for at every start.
        fs::remove_file(it.program(&arena, "harness")).unwrap();
        let (id, spec) = summon(2);
        let refused = it.launching.start(&arena, &id, &spec).unwrap_err();
        let said = refused.to_string();
        assert!(said.contains("the harness claude is no program"), "{said}");
    }
    let asked = format!("{:?}", it.far.calls());
    assert!(!asked.contains(gone.to_str().unwrap()), "{asked}");
}

/// Else a terminal would show an error, and stand for a session that has
/// ended. Nothing at all is made for one that could not run, on the
/// daemon's own host or on another.
#[test]
#[ignore = "full check: needs the real git"]
fn a_harness_whose_program_is_not_there_is_not_started_and_no_tab_is_made() {
    let mut it = far();
    for (arena, host, table) in [
        (ganymede(), "daemon", "[harness]"),
        (triton(), "far", "[arena.triton]"),
    ] {
        let harness = it.program(&arena, "harness");
        fs::remove_file(&harness).unwrap();
        let before = below(&it.site.lab.dir(host));
        let (id, spec) = summon(1);

        let refused = it.launching.start(&arena, &id, &spec).unwrap_err();

        let said = refused.to_string();
        let what =
            format!("the arena {arena} lacks what a session needs: the harness claude is no");
        assert!(said.contains(&what), "{said}");
        // And where to say where it is.
        assert!(
            said.contains(table) && said.contains("tools.toml"),
            "{said}"
        );
        assert_eq!(it.mux.list(&arena), Ok(Vec::new()));
        assert_eq!(below(&it.site.lab.dir(host)), before);

        // Put there, the next start goes well.
        program(&harness, HARNESS_THERE);
        assert_eq!(it.launching.start(&arena, &id, &spec), Ok(Started::New));
    }
}

/// A daemon tries such a start as often as any other, says so once, and makes
/// nothing meanwhile.
#[test]
#[ignore = "full check: needs the real git"]
fn a_summon_whose_harness_is_not_there_is_tried_three_times_and_told_once() {
    let played = Played::new();
    fs::remove_file(played.it.program(&triton(), "harness")).unwrap();
    let bead = played.assigned();
    let before = below(&played.it.site.lab.dir("far"));

    let mut told = Vec::new();
    for second in 1..=8 {
        let mut engine = played.engine();
        engine.pump(at(second)).unwrap();
        told.extend(engine.tick(at(second)).unwrap().stalled);
    }

    let state = played.ledger.state();
    let mut intents = state.intents.values();
    let intent = intents.find(|intent| intent.bead == bead).unwrap();
    assert_eq!(intent.starts, 3);
    let why: Vec<Stall> = told.into_iter().map(|(_, why)| why).collect();
    assert_eq!(why, [Stall::StartsSpent]);
    assert_eq!(played.it.mux.started(), []);
    assert_eq!(below(&played.it.site.lab.dir("far")), before);
}

/// Two harnesses, as a daemon with a second adapter knows them.
fn two_known() -> Vec<Known> {
    let mut two = known();
    two.push(Known {
        name: "other".to_owned(),
        several: false,
        effort: None,
    });
    two
}

/// The launcher of such a daemon over both hosts. The second harness is the
/// adapter there is, under another name and with a program of its own.
fn with_two_harnesses(it: &Far) -> Launching<FakeMux, ArenaHarness> {
    let own = it.program(&ganymede(), "other");
    let there = it.far.path("bin/other");
    for (table, program) in [("[harness]", own), ("[arena.triton.harness]", there)] {
        let table = format!("\n{table}\n");
        let more = format!("{table}other = \"{}\"\n", program.display());
        it.site.edit("tools.toml", &table, &more);
    }
    let profiles = it.site.home.config().join("harness");
    fs::copy(profiles.join("claude.toml"), profiles.join("other.toml")).unwrap();
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let project = "widget".parse().unwrap();
    let files = files::load(&it.site.home, &project, &two_known()).unwrap();
    let seats = shared.seats(&project, &files).unwrap();
    let sessions = place::sessions(&it.site.home, &project);
    let setup = Setup {
        roles: files.setups,
        sessions: sessions.clone(),
        work_dir: sessions.clone(),
        host: Host { home: sessions },
        guard: GuardCall {
            command: Vec::new(),
        },
        daemon: "unix:/no/daemon.sock".to_owned(),
        salt: Box::new(|| 7),
    };
    let mut launching = Launching::by_name(it.mux.clone(), setup);
    for (arena, seats) in &seats.arenas {
        for (name, program) in &seats.programs.harness {
            let harness = ClaudeHarness {
                program: program.clone(),
                path: session_path(&seats.programs),
            };
            let harness = match &seats.ground {
                Some(ground) => ArenaHarness::on(harness, ground.files.clone()),
                None => ArenaHarness::here(harness),
            };
            launching = launching.harness_on(arena.clone(), name, harness);
        }
    }
    launching.placing(Box::new(seats))
}

/// The program of the second harness lies on neither host. What the Slayer
/// opens on it does not start; what runs on the other one does.
#[test]
#[ignore = "full check: needs the real git"]
fn a_harness_that_is_missing_stops_no_session_of_another_one() {
    let it = far();
    let mut launching = with_two_harnesses(&it);
    let chosen = |seq, harness: &str| {
        let (id, mut spec) = summon(seq);
        spec.run.opened = Some(Choice {
            interactive: true,
            harness: harness.to_owned(),
            yolo: false,
        });
        (id, spec)
    };
    for arena in [ganymede(), triton()] {
        let (id, spec) = chosen(1, "other");
        let refused = launching.start(&arena, &id, &spec).unwrap_err();
        let said = refused.to_string();
        assert!(said.contains("the harness other is no program"), "{said}");
        assert_eq!(it.mux.list(&arena), Ok(Vec::new()));

        let (beside, spec) = chosen(2, "claude");
        assert_eq!(launching.start(&arena, &beside, &spec), Ok(Started::New));

        // Once its program is there, the first one starts with that.
        program(&it.program(&arena, "other"), "#!/bin/false\n");
        let (id, spec) = chosen(1, "other");
        assert_eq!(launching.start(&arena, &id, &spec), Ok(Started::New));
        let ran = |id| it.mux.launched(&arena, id).unwrap().run.command.remove(0);
        assert!(ran(&id).ends_with("/bin/other"), "{}", ran(&id));
        assert!(ran(&beside).ends_with("/bin/harness"), "{}", ran(&beside));
    }
}

/// The daemon has its adapter and it is declared, but `tools.toml` names no
/// program for it where the role runs: the Slayer is not offered it, and
/// reads what to add.
#[test]
#[ignore = "full check: needs the real git"]
fn a_harness_without_a_program_on_the_arena_is_not_offered() {
    let it = far();
    let profiles = it.site.home.config().join("harness");
    fs::copy(profiles.join("claude.toml"), profiles.join("other.toml")).unwrap();
    let project: ProjectKey = "widget".parse().unwrap();
    let uac = || {
        let files = files::load(&it.site.home, &project, &two_known()).unwrap();
        let role = "uac".parse().unwrap();
        files.openings().remove(&role).expect("it can be opened")
    };
    // That it lies on the other host is nothing to a role that runs here.
    let line = "other = \"/no/such/program\"\n";
    let there = "\n[arena.triton.harness]\n";
    it.site.edit("tools.toml", there, &format!("{there}{line}"));

    let may = uac();

    assert_eq!(may.harnesses, ["claude"]);
    let why = &may.refused["other"];
    for part in [
        "may not run in the arena ganymede",
        "[harness]",
        "tools.toml",
    ] {
        assert!(why.contains(part), "{why}");
    }
    let here = "\n[harness]\n";
    it.site.edit("tools.toml", here, &format!("{here}{line}"));
    let may = uac();
    assert_eq!(may.harnesses, ["claude", "other"]);
    assert!(may.refused.is_empty(), "{may:?}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn an_arena_nobody_described_opens_no_project() {
    for (file, from, to, says) in [
        (
            "tools.toml",
            "[arena.triton]",
            "[arena.rhea]",
            "no [arena.triton]",
        ),
        (
            "tools.toml",
            "mux = \"/far/bin/mux\"\n",
            "",
            "[arena.triton] in tools.toml names no mux",
        ),
        (
            "arenas.toml",
            "daemon = \"tcp",
            "# daemon = \"tcp",
            "names no daemon",
        ),
    ] {
        let site = Site::new(|name| format!("/far/{name}"));
        site.edit(file, from, to);
        if from == "[arena.triton]" {
            site.edit(file, "[arena.triton.harness]", "[arena.rhea.harness]");
        }
        let exec = LocalExec::new(triton(), site.lab.dir("far/home/agent"));
        let shared = site.shared(Rc::new(exec));
        let project = "widget".parse().unwrap();
        let files = files::load(&site.home, &project, &known()).unwrap();
        let refused = shared.seats(&project, &files).unwrap_err();
        assert!(refused.contains(says), "{refused}");
    }
}

/// The site with a stand-in for ssh, which notes that it was asked.
fn checked() -> Site {
    let site = Site::new(|name| format!("@FAR@/{name}"));
    let far = site.lab.dir("far").display().to_string();
    for file in ["arenas.toml", "tools.toml"] {
        let path = site.lab.dir("daemon/config").join(file);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("@FAR@", &far)).unwrap();
    }
    write(
        &site.lab.dir("far").join("home/agent/.claude.json"),
        r#"{"oauthAccount": {}}"#,
    );
    program(
        &site.lab.dir("daemon/bin").join("ssh"),
        &format!(
            "#!/bin/sh\nfor command in \"$@\"; do :; done\nexec env -i HOME='{far}/home/agent' /bin/sh -c \"$command\"\n"
        ),
    );
    site
}

fn about_triton(report: &Report) -> Vec<String> {
    let bad = |f: &&maykrd::check::Finding| matches!(f.status, Status::Missing | Status::Wrong);
    let line = |f: &maykrd::check::Finding| format!("{}: {} -> {}", f.name, f.message, f.fix);
    report.0.iter().filter(bad).map(line).collect()
}

#[test]
#[ignore = "full check: needs the real git"]
fn an_arena_with_everything_there_is_ok_and_the_check_only_reads() {
    let site = checked();
    let before = (below(&site.lab.dir("far")), below(&site.lab.dir("daemon")));
    let report = check(&site.home);
    assert_eq!(about_triton(&report), Vec::<String>::new(), "{report}");
    let lines = report.about("arena triton");
    assert_eq!(lines[0].status, Status::Ok, "{report}");
    assert_eq!(lines[1].status, Status::Note, "{report}");
    let checked = "it checks only: maykr and claude and dcg and git and rex";
    assert!(lines[1].message.contains(checked), "{report}");
    let guard = "lets `git status` go and stops `git reset --hard`";
    assert!(lines[2].message.contains(guard), "{report}");
    let after = (below(&site.lab.dir("far")), below(&site.lab.dir("daemon")));
    assert_eq!(after, before);
}

#[test]
#[ignore = "full check: needs the real git"]
fn what_is_missing_on_an_arena_gets_one_line_with_what_to_do() {
    type Break = fn(&Site);
    let cases: [(&str, Break); 17] = [
        // From before there was a guard.
        ("bin/maykr-shim, is not the guard of this release", |s| {
            program(&s.lab.dir("far").join("bin/maykr-shim"), guard::OLD_SHIM);
        }),
        ("bin/guard is no program there", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/guard")).unwrap();
        }),
        ("the guard does not answer as one", |s| {
            program(&s.lab.dir("far").join("bin/guard"), "#!/bin/sh\n");
        }),
        // The daemon's own copy there, and what places it.
        (
            "work/.maykr/tools/use/dcg/dcg is no program there -> the daemon places it: maykr tool upgrade dcg --arena triton",
            |s| {
                let guard = s.lab.dir("far").join("bin/guard").display().to_string();
                s.edit("tools.toml", &format!("guard = \"{guard}\"\n"), "");
            },
        ),
        ("names no mux", |s| {
            let mux = s.lab.dir("far").join("bin/mux").display().to_string();
            s.edit("tools.toml", &format!("mux = \"{mux}\"\n"), "");
        }),
        ("the mux's tool (mux): ", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/mux")).unwrap();
        }),
        ("the rex there, ", |s| {
            let mux = s.lab.dir("far").join("bin/mux");
            program(&mux, &MUX_THERE.replace("rex 1.0.1", "another tool"));
        }),
        ("maykr-shim is no program there", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/maykr-shim")).unwrap();
        }),
        ("the harness claude: ", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/harness")).unwrap();
        }),
        ("bin/git is no program there", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/git")).unwrap();
        }),
        ("the git there is too old", |s| {
            let git = s.lab.dir("far").join("bin/git");
            fs::remove_file(&git).unwrap();
            program(&git, "#!/bin/sh\necho git version 2.20.1\n");
        }),
        ("never ran for that user", |s| {
            fs::remove_file(s.lab.dir("far").join("home/agent/.claude.json")).unwrap();
        }),
        ("cannot be made or written there", |s| {
            write(&s.lab.dir("far").join("work"), "a file");
        }),
        ("does not have the home", |s| {
            fs::create_dir_all(s.lab.dir("far").join("home/other")).unwrap();
            s.edit("arenas.toml", "home/agent", "home/other");
            write(&s.lab.dir("far").join("home/other/.claude.json"), "{}");
        }),
        ("cannot read main of the remote of widget", |s| {
            s.lab.cut_off()
        }),
        ("no command can be run there", |s| {
            let refuse = "#!/bin/sh\necho 'Permission denied (publickey).' >&2\nexit 255\n";
            program(&s.lab.dir("daemon/bin").join("ssh"), refuse);
        }),
        ("does not say how a session there reaches the daemon", |s| {
            s.edit("arenas.toml", "daemon = \"tcp", "# daemon = \"tcp");
        }),
    ];
    for (says, breaks) in cases {
        let site = checked();
        breaks(&site);
        let found = about_triton(&check(&site.home));
        assert_eq!(found.len(), 1, "{says}: {found:#?}");
        assert!(found[0].contains(says), "{found:#?}");
        let fix = found[0].split(" -> ").nth(1).unwrap_or_default();
        assert!(!fix.is_empty(), "{found:#?}");
    }
}

/// Nobody else would say so: a server that does not run is no absence of
/// the Arena, and only the daemon's log tells of it.
#[test]
#[ignore = "full check: needs the real git"]
fn the_check_says_when_no_mux_server_answers_there() {
    let site = checked();
    let mux = site.lab.dir("far").join("bin/mux");
    let nobody = "echo 'no server is running' >&2; exit 4\n";
    program(
        &mux,
        &MUX_THERE.replace("cat >/dev/null\n", &format!("cat >/dev/null\n{nobody}")),
    );
    let found = about_triton(&check(&site.home));
    assert_eq!(found.len(), 1, "{found:#?}");
    for says in [
        "its mux does not answer",
        "no server is running",
        "the daemon starts none",
    ] {
        assert!(found[0].contains(says), "{found:#?}");
    }
}

/// Every question is one login there. And what the check says of the mux
/// stands on the one answer about its tool: no second question, which the
/// way there might not carry, stands between that answer and the mux. It is
/// asked for its sessions, and then for the apps that are connected to it.
#[test]
#[ignore = "full check: needs the real git"]
fn the_tool_of_the_mux_says_its_version_once_and_then_the_mux_is_asked() {
    let site = checked();
    let asked = site.lab.dir("far").join("asked");
    let noted = asked.display();
    let tool = MUX_THERE
        .replace(
            "echo 'rex 1.0.1'",
            &format!("echo version >>'{noted}'; echo 'rex 1.0.1'"),
        )
        .replace(
            "cat >/dev/null\n",
            &format!("cat >>'{noted}'; echo >>'{noted}'\n"),
        );
    program(&site.lab.dir("far").join("bin/mux"), &tool);

    let report = check(&site.home);

    assert_eq!(report.problems(), 0, "{report}");
    let asked = fs::read_to_string(asked).unwrap();
    let asked: Vec<&str> = asked.lines().collect();
    assert_eq!(asked.len(), 3, "{asked:?}");
    for (question, about) in asked.iter().zip(["version", "\"survey\"", "\"apps\""]) {
        assert!(question.contains(about), "{asked:?}");
    }
    let lines = report.about("arena triton");
    let apps = "to show a session, every connected app is asked: none is connected";
    assert!(lines.iter().any(|line| line.message == apps), "{report}");
}

/// A question nobody answered is no word that the tool is not there, which
/// another line would have named: its version and its mux were not asked.
#[test]
#[ignore = "full check: needs the real git"]
fn a_tool_nobody_could_ask_about_is_said_and_the_arena_is_not_called_ok() {
    let site = checked();
    let far = site.lab.dir("far").display().to_string();
    // The way there is lost for one question: whether the mux's tool is a
    // program.
    let call = site.lab.dir("daemon").join("call");
    let losing = format!(
        "#!/bin/sh\nfor command in \"$@\"; do :; done\ncall='{}'.$$\ncat >\"$call\"\n\
         if grep -q 'test -f' \"$call\" && grep -q 'bin/mux' \"$call\"; then\n\
         rm -f \"$call\"; echo 'Connection reset by peer' >&2; exit 255\nfi\n\
         env -i HOME='{far}/home/agent' /bin/sh -c \"$command\" <\"$call\"\ncode=$?\n\
         rm -f \"$call\"\nexit \"$code\"\n",
        call.display()
    );
    program(&site.lab.dir("daemon/bin").join("ssh"), &losing);

    let report = check(&site.home);

    let found = about_triton(&report);
    assert_eq!(found.len(), 1, "{found:#?}");
    for says in ["Connection reset by peer", "run the check again"] {
        assert!(found[0].contains(says), "{found:#?}");
    }
    let lines = report.about("arena triton");
    let ok = lines.iter().find(|line| line.status == Status::Ok);
    assert_eq!(ok, None, "{report}");
}

/// Its mux was not asked, so nobody may read that it answered.
#[test]
#[ignore = "full check: needs the real git"]
fn an_arena_that_names_no_mux_is_not_said_to_be_ok() {
    let site = checked();
    site.edit("arenas.toml", "mux = \"own\"\nreach", "reach");
    let report = check(&site.home);
    let lines = report.about("arena triton");
    assert_eq!(lines[0].message, "it names no mux", "{report}");
    let ok = lines.iter().find(|line| line.status == Status::Ok);
    assert_eq!(ok, None, "{report}");
}

/// The address a session there is given is tried from there, before one is
/// started: a wrong one costs three starts. Only a daemon that runs can
/// answer.
#[test]
#[ignore = "full check: needs the real git"]
fn the_check_asks_from_there_whether_the_daemon_answers() {
    let site = checked();
    let asked = site.lab.dir("far").join("asked");
    let maykr = |code: u8| {
        let script = format!(
            "#!/bin/sh\necho \"$MAYKR_DAEMON $*\" >>'{}'\necho 'error: connection refused'\nexit {code}\n",
            asked.display()
        );
        program(&site.lab.dir("far").join("bin/maykr"), &script);
    };
    maykr(1);
    let report = check(&site.home);
    assert_eq!(report.problems(), 0, "{report}");
    assert!(!asked.exists(), "a daemon that does not run was asked");
    let note = &report.about("arena triton")[1].message;
    assert!(note.contains("no daemon runs"), "{note}");

    fs::create_dir_all(site.home.state()).unwrap();
    let _daemon = UnixListener::bind(site.home.socket()).unwrap();
    let found = about_triton(&check(&site.home));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("tcp:100.64.0.5:7411"), "{found:#?}");
    assert!(found[0].contains("connection refused"), "{found:#?}");
    let what = fs::read_to_string(&asked).unwrap();
    assert_eq!(what, "tcp:100.64.0.5:7411 health\n");

    maykr(0);
    let report = check(&site.home);
    assert_eq!(report.problems(), 0, "{report}");
    let lines = report.about("arena triton");
    assert!(lines[0].message.contains("the daemon"), "{report}");
    assert!(!lines[1].message.contains("no daemon runs"), "{report}");
}

/// The line about the programs names it. That it could not ask the daemon
/// either is no second finding.
#[test]
#[ignore = "full check: needs the real git"]
fn while_a_daemon_runs_a_maykr_that_is_no_program_there_is_named_once() {
    type Break = fn(&Path);
    let cases: [Break; 2] = [
        |maykr| fs::remove_file(maykr).unwrap(),
        |maykr| fs::set_permissions(maykr, fs::Permissions::from_mode(0o644)).unwrap(),
    ];
    for breaks in cases {
        let site = checked();
        fs::create_dir_all(site.home.state()).unwrap();
        let _daemon = UnixListener::bind(site.home.socket()).unwrap();
        breaks(&site.lab.dir("far").join("bin/maykr"));
        let found = about_triton(&check(&site.home));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].contains("bin/maykr is no program there"),
            "{found:#?}"
        );
    }
}

/// It asked nobody, so nobody may read that the daemon answered.
#[test]
#[ignore = "full check: needs the real git"]
fn a_maykr_that_cannot_be_run_there_is_not_said_to_reach_the_daemon() {
    let site = checked();
    fs::create_dir_all(site.home.state()).unwrap();
    let _daemon = UnixListener::bind(site.home.socket()).unwrap();
    let maykr = site.lab.dir("far").join("bin/maykr");
    program(&maykr, "#!/no/such/interpreter\n");
    let report = check(&site.home);
    let found = about_triton(&report);
    assert_eq!(found.len(), 1, "{found:#?}");
    for says in [
        "bin/maykr cannot be run there",
        "whether the daemon answers from there was not asked",
        "[arena.triton]",
    ] {
        assert!(found[0].contains(says), "{found:#?}");
    }
    let lines = report.about("arena triton");
    let ok = lines.iter().find(|line| line.status == Status::Ok);
    assert_eq!(ok, None, "{report}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_login_that_is_not_seen_is_a_note_and_what_is_in_the_state_is_not_shown() {
    let site = checked();
    let state = site.lab.dir("far").join("home/agent/.claude.json");
    write(&state, r#"{"other": "SHOWN-BY-NOBODY"}"#);
    let report = check(&site.home);
    assert_eq!(report.problems(), 0, "{report}");
    let text = report.to_string();
    assert!(text.contains("no sign of a login"), "{text}");
    assert!(!text.contains("SHOWN-BY-NOBODY"), "{text}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_table_for_an_arena_nobody_declared_is_named() {
    let site = checked();
    let path = site.lab.dir("daemon/config/tools.toml");
    let text = fs::read_to_string(&path).unwrap();
    let table = text[text.find("[arena.triton]").unwrap()..].replace("triton", "rhea");
    fs::write(&path, format!("{text}\n{table}")).unwrap();
    let found = about_triton(&check(&site.home));
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("[arena.rhea]"), "{found:#?}");
}

/// As many sessions of other seats as are kept came and went: the mux is told to forget
/// the oldest ended one, which is the one of the seat looked at.
fn others_came_and_went(played: &Played) {
    let mut mux = played.it.mux.clone();
    for seq in 1000..1000 + maykr_engine::ENDED_KEPT as u32 {
        let id: SummonId = format!("{seq}:r4-assign:sentinel@widget/other-{seq}")
            .parse()
            .unwrap();
        let spec = LaunchSpec::for_summon(&id, &format!("other-{seq}").parse().unwrap());
        mux.start(&triton(), &id, &spec).unwrap();
        mux.end(&triton(), &id);
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_worktree_of_a_landed_seat_outlives_the_session_the_mux_forgets() {
    let played = Played::new();
    let (id, tree) = played.landed();
    let real = played.it.far.real(&tree);
    others_came_and_went(&played);
    assert!(real.is_dir());
    assert_eq!(played.beat(10), None);
    assert_eq!(played.it.mux.state(&triton(), &id), SessionState::Absent);
    assert!(
        real.is_dir(),
        "gone 4 seconds after the landing, not after a day"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_worktree_of_an_open_bead_outlives_the_session_the_mux_forgets() {
    let played = Played::new();
    let (id, tree) = played.landed_or(false);
    let real = played.it.far.real(&tree);
    others_came_and_went(&played);
    assert!(real.is_dir());
    played.beat(10);
    assert_eq!(played.it.mux.state(&triton(), &id), SessionState::Absent);
    assert!(
        real.is_dir(),
        "gone while its bead is open and its seat's own"
    );
}

/// A Project that worked on triton and was taken out of the configuration.
struct Left {
    it: Far,
    id: SummonId,
    tree: PathBuf,
    state: PathBuf,
    held: Held,
}

const WEEK: u64 = DROPPED_KEPT.as_secs();

impl Left {
    fn new() -> Self {
        let mut it = far();
        let (id, spec) = summon(1);
        it.launching.start(&triton(), &id, &spec).unwrap();
        let tree = it.mux.launched(&triton(), &id).unwrap().run.dir.unwrap();
        let tree = it.far.real(&tree);
        // The daemon's own part, as an open Project has it.
        let project: ProjectKey = "widget".parse().unwrap();
        let mut rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
        rest.add(&project).unwrap();
        let state = it.site.home.project_state(&project);
        for kept in ["store/work", "ledger.json", "gate/run"] {
            write(&state.join(kept), "the record of the work");
        }
        write(&state.join("sessions/1/plan"), "a file of a session");
        Self {
            it,
            id,
            tree,
            state,
            held: Held::default(),
        }
    }

    fn drop_it(&self) {
        let config = self.it.site.lab.dir("daemon/config");
        fs::rename(config.join("projects/widget"), config.join("widget.away")).unwrap();
    }

    fn put_back(&self) {
        let config = self.it.site.lab.dir("daemon/config");
        fs::rename(config.join("widget.away"), config.join("projects/widget")).unwrap();
    }

    /// The chore of a daemon that has just started.
    fn chore(&self) -> Dropped<FakeMux> {
        let shared = self.it.site.shared(Rc::new(self.it.far.clone()));
        Dropped::new(
            shared.home,
            (shared.arenas, shared.programs, shared.ways),
            self.it.mux.clone(),
            Rc::clone(&self.held),
        )
    }

    /// Whether everything is there: on the Arena, and here.
    fn whole(&self) -> bool {
        let there = self.it.site.lab.dir("far/work/widget");
        let all = [
            self.tree.join(".git"),
            there.join("clone/HEAD"),
            there.join("sessions"),
            self.state.join("repo/HEAD"),
            self.state.join("sessions/1/plan"),
        ];
        all.iter().all(|path| path.exists())
    }

    fn gone(&self) -> bool {
        let there = self.it.site.lab.dir("far/work");
        let all = [
            there.join("widget"),
            there.join(".maykr/dropped/widget"),
            self.state.join("repo"),
            self.state.join("sessions"),
            self.state.join("repo.part"),
            self.state.join(".removing"),
        ];
        all.iter().all(|path| !path.exists())
    }

    fn record_is_kept(&self) -> bool {
        let kept = ["store/work", "ledger.json", "gate/run"];
        kept.iter().all(|path| self.state.join(path).is_file())
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn what_a_dropped_project_left_goes_after_a_week_and_its_record_stays() {
    let left = Left::new();
    left.it.mux.end(&triton(), &left.id);
    let mut chore = left.chore();
    // It is not dropped: no time makes it so.
    assert_eq!(chore.turn(at(0)), None);
    assert_eq!(chore.turn(at(9 * WEEK)), None);
    assert!(!left.state.join(NOTE).exists());

    left.drop_it();
    let from = 10 * WEEK;
    assert_eq!(chore.turn(at(from)), None);
    // Another daemon knows since when.
    let mut chore = left.chore();
    assert_eq!(chore.turn(at(from + WEEK - 1)), None);
    assert!(left.whole());
    let said = chore.turn(at(from + WEEK + 3600)).expect("a line");

    assert!(said.contains("widget is dropped"), "{said}");
    assert!(said.contains("are removed"), "{said}");
    assert!(left.gone());
    assert!(left.record_is_kept());
    assert!(!left.it.far.leaked());
    // Once: nobody asks the Arena again.
    let calls = left.it.far.calls().len();
    assert_eq!(left.chore().turn(at(from + 3 * WEEK)), None);
    assert_eq!(left.it.far.calls().len(), calls);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_dropped_project_loses_nothing_that_is_nowhere_else() {
    type Do = fn(&Left);
    let cases: [(&str, Do, Do, &str); 5] = [
        (
            "a commit nobody published",
            |left| {
                let lab = &left.it.site.lab;
                lab.commit_in(&left.tree, "work.txt", "not pushed\n");
            },
            |left| {
                let lab = &left.it.site.lab;
                lab.git(&left.tree, &["push", "origin", "HEAD:refs/heads/kept"]);
                lab.git(&left.tree, &["fetch", "origin"]);
            },
            "not published",
        ),
        (
            "a change nobody committed",
            |left| write(&left.tree.join("note.txt"), "a thought\n"),
            |left| fs::remove_file(left.tree.join("note.txt")).unwrap(),
            "not committed",
        ),
        (
            "an arena that is away",
            |left| left.it.far.away(true),
            |left| left.it.far.away(false),
            "cannot be asked",
        ),
        (
            "a mux that does not answer",
            |left| left.it.mux.make_unreachable(&triton()),
            |left| left.it.mux.make_reachable(&triton()),
            "cannot be asked",
        ),
        (
            "worktrees without their clone",
            |left| {
                let there = left.it.site.lab.dir("far/work/widget");
                fs::rename(there.join("clone"), there.join("elsewhere")).unwrap();
            },
            |left| {
                let there = left.it.site.lab.dir("far/work/widget");
                fs::rename(there.join("elsewhere"), there.join("clone")).unwrap();
            },
            "not their clone",
        ),
    ];
    for (what, make, settle, why) in cases {
        let left = Left::new();
        left.it.mux.end(&triton(), &left.id);
        left.drop_it();
        left.chore().turn(at(0));
        make(&left);
        let mut chore = left.chore();

        let said = chore.turn(at(WEEK)).expect(what);

        assert!(
            said.contains("is kept") && said.contains(why),
            "{what}: {said}"
        );
        assert!(left.tree.join(".git").exists(), "{what}");
        assert!(left.state.join("repo/HEAD").exists(), "{what}");
        // The same is not said again at every look.
        assert_eq!(chore.turn(at(WEEK + 3600)), None, "{what}");
        settle(&left);
        assert!(left.whole(), "{what}");
        let said = chore.turn(at(WEEK + 7200)).expect(what);
        assert!(said.contains("are removed"), "{what}: {said}");
        assert!(left.gone() && left.record_is_kept(), "{what}");
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_project_somebody_may_need_is_not_taken_for_dropped() {
    // Its session runs on.
    let left = Left::new();
    left.drop_it();
    left.chore().turn(at(0));
    let said = left.chore().turn(at(WEEK)).unwrap();
    assert!(said.contains("a session of it runs"), "{said}");
    left.it.mux.end(&triton(), &left.id);

    // This daemon has it open: it was dropped while the daemon ran.
    let project: ProjectKey = "widget".parse().unwrap();
    left.held.borrow_mut().insert(project.clone());
    assert_eq!(left.chore().turn(at(WEEK)), None);
    left.held.borrow_mut().clear();

    // The configuration tree cannot be read as a whole.
    let config = left.it.site.lab.dir("daemon/config");
    fs::rename(config.join("projects"), config.join("elsewhere")).unwrap();
    assert_eq!(left.chore().turn(at(WEEK)), None);
    fs::rename(config.join("elsewhere"), config.join("projects")).unwrap();

    // It comes back, and is dropped again: the time begins anew.
    left.put_back();
    assert_eq!(left.chore().turn(at(WEEK)), None);
    left.drop_it();
    assert_eq!(left.chore().turn(at(WEEK + 1)), None);
    assert_eq!(left.chore().turn(at(WEEK + 2)), None);
    // A clock that was set back starts it anew too.
    assert_eq!(left.chore().turn(at(1)), None);
    assert_eq!(left.chore().turn(at(WEEK)), None);
    assert!(left.whole());
    assert!(left.chore().turn(at(WEEK + 1)).is_some());
    assert!(left.gone());
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_removal_the_daemon_died_in_is_finished_by_the_next_one() {
    let left = Left::new();
    left.it.mux.end(&triton(), &left.id);
    left.drop_it();
    left.chore().turn(at(0));
    // An earlier one died while it made its clone, before it had a name.
    write(&left.state.join("repo.part/HEAD"), "half a clone");
    // It was moved aside whole, half of it was removed, and no more.
    let work = left.it.site.lab.dir("far/work");
    fs::create_dir_all(work.join(".maykr/dropped")).unwrap();
    fs::rename(work.join("widget"), work.join(".maykr/dropped/widget")).unwrap();
    fs::remove_file(work.join(".maykr/dropped/widget/clone/HEAD")).unwrap();

    let said = left.chore().turn(at(WEEK)).unwrap();

    assert!(said.contains("are removed"), "{said}");
    assert!(left.gone() && left.record_is_kept());
}

/// The onboarding sessions of `it`, over the double of the mux.
fn onboarding(it: &Far) -> Launching<FakeMux, ArenaHarness> {
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let held = shared.onboard().expect("it opens onboarding sessions");
    shared
        .onboard_launching(&held, it.mux.clone())
        .expect("what starts them")
}

/// An onboarding session in `dir`, as the daemon has one started.
fn onboards(dir: &Path, yolo: bool) -> (SummonId, LaunchSpec) {
    let key: ProjectKey = "gadget".parse().unwrap();
    let id = maykr_core::onboarding::summon(&key);
    let bead: BeadId = maykr_core::onboarding::NO_BEAD.parse().unwrap();
    let mut spec = LaunchSpec::for_summon(&id, &bead);
    spec.run.dir = Some(dir.to_owned());
    spec.run.first = Some("Run `maykr guide onboard`".to_owned());
    spec.run.opened = Some(Choice {
        interactive: true,
        harness: maykr_harness_claude::NAME.to_owned(),
        yolo,
    });
    (id, spec)
}

/// Where a path of an Arena lies on this disk.
fn on_disk(it: &Far, arena: &ArenaName, path: &Path) -> PathBuf {
    if *arena == ganymede() {
        path.to_owned()
    } else {
        it.far.real(path)
    }
}

/// A clone a person has in the home of an Arena, as that Arena names it.
fn a_clone(it: &Far, arena: &ArenaName) -> PathBuf {
    let clone = if *arena == ganymede() {
        it.site.lab.dir("daemon/arena/home").join("gadget")
    } else {
        it.far.path("home/agent/gadget")
    };
    let real = on_disk(it, arena, &clone);
    fs::create_dir_all(&real).unwrap();
    it.site.lab.git(&real, &["init", "-q", "-b", "main"]);
    clone
}

/// It works in the clone itself, and is given nothing a seat has: no token,
/// no credentials for git, no worktree. What it is given beside it is what
/// every session is: the shims, the guard.
#[test]
#[ignore = "full check: needs the real git"]
fn an_onboarding_session_works_in_the_clone_with_the_guard_and_without_a_seat() {
    let it = far();
    for arena in [ganymede(), triton()] {
        let clone = a_clone(&it, &arena);
        let real = |path: &Path| on_disk(&it, &arena, path);
        let before = below(&real(&clone));
        let mut launching = onboarding(&it);
        let (id, spec) = onboards(&clone, true);

        assert_eq!(launching.start(&arena, &id, &spec), Ok(Started::New));

        let run = it.mux.launched(&arena, &id).unwrap().run;
        assert_eq!(run.dir.as_ref(), Some(&clone));
        assert_eq!(below(&real(&clone)), before, "written into the clone");
        assert!(run.token.is_none());
        for name in run.env.keys() {
            let seat = name.starts_with("GIT_") || name.contains("TOKEN");
            assert!(!seat, "{name} on {arena}");
        }
        // Its files lie with the daemon's, and not with the user's.
        let sessions = if arena == ganymede() {
            it.site.home.state().join("onboarding/sessions")
        } else {
            it.far.path("work/.maykr/onboarding/sessions")
        };
        let dir = session_dir(&sessions, &id);
        assert!(real(&dir.join("shims/git")).is_symlink(), "{dir:?}");
        // The guard stands before its commands, and the clone is no
        // worktree of its own in which it may delete what it likes.
        let words = hook_words(&real(&dir.join("settings.json")));
        let guard = words.last().expect("the directory of its guard");
        let rules = fs::read_to_string(real(&Path::new(guard).join("rules.toml"))).unwrap();
        assert!(!rules.contains(clone.to_str().unwrap()), "{rules}");
        assert!(format!("{:?}", run.command).contains("maykr guide onboard"));
        // Its harness asks no question about the directory: the daemon has
        // answered it in the state of the user, as for every session.
        let state = if arena == ganymede() {
            it.site.lab.dir("daemon/arena/home").join(".claude.json")
        } else {
            it.far.real(&it.far.path("home/agent/.claude.json"))
        };
        let trusted = fs::read_to_string(state).unwrap();
        assert!(trusted.contains("hasTrustDialogAccepted"), "{trusted}");

        launching.stop(&arena, &id).unwrap();
        assert!(!real(&dir).exists());
        assert_eq!(below(&real(&clone)), before);
    }
}

/// The tool of an old store stands last on the PATH of the daemon's own
/// host, behind every shim. Another host has only its own directories.
#[test]
#[ignore = "full check: needs the real git"]
fn the_old_tool_stands_behind_everything_else_an_onboarding_session_finds() {
    let it = far();
    let tool = it.site.lab.dir("daemon/tools").join("store");
    program(&tool, "#!/bin/false\n");
    it.site.edit(
        "tools.toml",
        "store = \"/bin/ls\"",
        &format!("store = \"{}\"", tool.display()),
    );
    for arena in [ganymede(), triton()] {
        let clone = a_clone(&it, &arena);
        let mut launching = onboarding(&it);
        let (id, spec) = onboards(&clone, true);
        launching.start(&arena, &id, &spec).unwrap();
        let run = it.mux.launched(&arena, &id).unwrap().run;
        let beside = tool.parent().unwrap().to_str().unwrap();
        let with = run.env.iter().filter(|(_, value)| value.contains(beside));
        let with: Vec<_> = with.collect();
        if arena == ganymede() {
            assert_eq!(with.len(), 1, "{:?}", run.env);
            assert!(with[0].1.ends_with(&format!(":{beside}")), "{with:?}");
        } else {
            assert!(with.is_empty(), "{with:?}");
        }
    }
}

/// The trial of the guard goes before its start too.
#[test]
#[ignore = "full check: needs the real git"]
fn no_onboarding_session_starts_where_the_guard_does_not_answer() {
    let it = far();
    let clone = a_clone(&it, &ganymede());
    program(&it.program(&ganymede(), "guard"), "#!/bin/sh\nexit 0\n");
    let mut launching = onboarding(&it);
    let (id, spec) = onboards(&clone, true);

    let refused = launching.start(&ganymede(), &id, &spec).unwrap_err();

    assert!(refused.to_string().contains("guard"), "{refused}");
    assert_eq!(it.mux.started(), []);
}

/// With yolo off it reads, and asks the Slayer for everything else.
#[test]
#[ignore = "full check: needs the real git"]
fn an_onboarding_session_without_yolo_asks_for_everything_but_reading() {
    let it = far();
    let clone = a_clone(&it, &ganymede());
    let mut launching = onboarding(&it);
    let (id, spec) = onboards(&clone, false);
    launching.start(&ganymede(), &id, &spec).unwrap();
    let run = it.mux.launched(&ganymede(), &id).unwrap().run;
    let mode = ["--permission-mode", "default"];
    assert!(
        run.command.windows(2).any(|at| at == mode),
        "{:?}",
        run.command
    );
    let dir = session_dir(&it.site.home.state().join("onboarding/sessions"), &id);
    let settings = fs::read_to_string(dir.join("settings.json")).unwrap();
    let settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
    // Its CLI has the rights of the Slayer: only the guide goes unasked.
    let guide = ["Bash(maykr guide)", "Bash(maykr guide *)"];
    let allow = serde_json::json!([guide[0], guide[1], "Read", "Glob", "Grep"]);
    assert_eq!(settings["permissions"]["allow"], allow);
}

/// What the daemon looks at with, and what it does not take for a clone of
/// a person's.
#[test]
#[ignore = "full check: needs the real git"]
fn an_onboarding_takes_the_clone_of_a_person_and_none_of_the_daemons_own() {
    let it = far();
    // Declared through a link, as a directory on another disk often is.
    let work = it.site.lab.dir("daemon/arena/work");
    let link = it.site.lab.dir("daemon/arena").join("linked");
    std::os::unix::fs::symlink(&work, &link).unwrap();
    let declared = |dir: &Path| format!("work = \"{}\"", dir.display());
    it.site
        .edit("arenas.toml", &declared(&work), &declared(&link));
    let rest = Rest::new(it.site.shared(Rc::new(it.far.clone())));
    let parts = rest.onboarding().expect("it opens onboarding sessions");
    let names: Vec<&ArenaName> = parts.arenas.iter().map(|(arena, _)| arena).collect();
    assert_eq!(names, [&ganymede(), &triton()]);
    let look = |arena: &ArenaName, dir: &Path| parts.checkouts.look(arena, dir.to_str().unwrap());
    let made = |arena: &ArenaName, dir: &Path| {
        let real = on_disk(&it, arena, dir);
        fs::create_dir_all(&real).unwrap();
        it.site.lab.git(&real, &["init", "-q", "-b", "main"]);
    };
    let found = look(&ganymede(), &a_clone(&it, &ganymede())).unwrap();
    assert_eq!(found.name.as_deref(), Some("gadget"));
    // On another host it is asked over there, and with the git of there.
    let gone = look(&triton(), &it.far.path("home/agent/nothing")).unwrap_err();
    assert!(gone.to_string().contains("there is no"), "{gone}");
    let asked = format!("{:?}", it.far.calls().last());
    let git = it.far.path("bin/git").display().to_string();
    assert!(asked.contains(&git), "{asked}");

    // A worktree of a session, and what lies in the daemon's own tree.
    let state = it.site.home.state().to_owned();
    for dir in [
        work.join("widget/worktrees/sentinel"),
        work.join("widget/clone"),
        state.join("projects/widget/repo"),
        it.site.lab.dir("daemon/config"),
    ] {
        made(&ganymede(), &dir);
        let refused = look(&ganymede(), &dir);
        let said = refused.expect_err("it is the daemon's own").to_string();
        assert!(said.contains("maykr keeps"), "{said}");
    }
    // What only begins with the same letters is a person's.
    let beside = it.site.lab.dir("daemon/arena/work-of-mine");
    made(&ganymede(), &beside);
    assert!(look(&ganymede(), &beside).is_ok());
}

/// An Arena that lacks what a session needs is left out, and a daemon that
/// has none says of each what it lacks.
#[test]
#[ignore = "full check: needs the real git"]
fn an_arena_without_a_mux_onboards_nothing_and_the_daemon_says_why() {
    let it = far();
    it.site.edit("arenas.toml", "mux = \"own\"\n", "");
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let parts = shared.onboard_parts(&shared.onboard().unwrap()).unwrap();
    let names: Vec<&ArenaName> = parts.arenas.iter().map(|(arena, _)| arena).collect();
    assert_eq!(names, [&triton()]);
    let said = parts.checkouts.look(&ganymede(), "~/gadget").unwrap_err();
    assert!(
        said.to_string()
            .contains("no onboarding session runs there")
    );

    it.site.edit("arenas.toml", "mux = \"own\"\n", "");
    let shared = it.site.shared(Rc::new(it.far.clone()));
    let why = shared.onboard().unwrap_err();
    for arena in ["ganymede", "triton"] {
        let says = format!("the arena {arena}: it names no mux in arenas.toml");
        assert!(why.contains(&says), "{why}");
    }
}
