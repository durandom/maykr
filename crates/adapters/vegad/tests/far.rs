//! An Arena that is another host, over the daemon's real configuration:
//! where everything of a session is made, and what `vegad check` says.
//!
//! The first half uses the double with a file system of its own
//! (`FarArena`): the Arena's paths are not there on this host. The second
//! half uses a stand-in for `ssh`, a script that runs the command here in
//! another home. No connection is made by any of them.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vega_core::{ArenaExec, ArenaName, LaunchSpec, Mux, SessionState, Started, SummonId};
use vega_daemon::launch::session_dir;
use vega_daemon::tools::LocalExec;
use vega_daemon::{DaemonConfig, Home, arenas, files, programs};
use vega_git_lab::Lab;
use vega_harness_claude::ArenaHarness;
use vega_testkit::{FakeMux, FarArena};
use vegad::check::{Report, Status, check};
use vegad::compose;
use vegad::init::init;
use vegad::rest::{Shared, place};
use vegad::ways::Ways;

fn triton() -> ArenaName {
    "triton".parse().unwrap()
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn program(path: &Path, text: &str) {
    write(path, text);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A daemon's home and two Arenas: ganymede is this host, triton another.
struct Site {
    lab: Lab,
    home: Home,
}

impl Site {
    /// `there` turns the name of a file of triton into its path as the
    /// daemon knows it.
    fn new(there: impl Fn(&str) -> String) -> Self {
        let lab = Lab::new("far-site");
        let dir = |name: &str| lab.dir(name).display().to_string();
        let var = |name: &str| match name {
            "VEGA2_CONFIG_DIR" => Some(dir("daemon/config")),
            "VEGA2_STATE_DIR" => Some(dir("daemon/state")),
            _ => None,
        };
        let home = Home::from_env(var).unwrap();
        let far = lab.dir("far");
        for name in ["vega", "vega-shim", "harness"] {
            program(&far.join("bin").join(name), "#!/bin/false\n");
            program(&lab.dir("daemon/bin").join(name), "#!/bin/false\n");
        }
        std::os::unix::fs::symlink(lab.program(), far.join("bin/git")).unwrap();
        write(&far.join("home/agent/.claude.json"), "{}");
        write(&lab.dir("daemon/arena/home/.claude.json"), "{}");
        let arenas = format!(
            "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"daemon\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"own\"\n\n\
             [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"ssh:agent@triton.invalid\"\ndaemon = \"tcp:100.64.0.5:7411\"\n",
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
            "store = \"/bin/ls\"\nmux = \"/bin/ls\"\ngit = \"{}\"\nvega = \"{}\"\nshim = \"{}\"\nproof = \"/bin/ls\"\npath = [\"/usr/bin\", \"/bin\"]\nssh = \"{}\"\n\n[harness]\nclaude = \"{}\"\n\n",
            lab.program().display(),
            dir("daemon/bin/vega"),
            dir("daemon/bin/vega-shim"),
            dir("daemon/bin/ssh"),
            dir("daemon/bin/harness"),
        );
        let table = format!(
            "[arena.triton]\ngit = \"{}\"\nvega = \"{}\"\nshim = \"{}\"\npath = [\"/usr/bin\", \"/bin\"]\n\n[arena.triton.harness]\nclaude = \"{}\"\n",
            there("bin/git"),
            there("bin/vega"),
            there("bin/vega-shim"),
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
        Shared {
            home: self.home.clone(),
            mux: compose::mux(&daemon, &arenas, &programs).unwrap(),
            ways: Ways::default().with(triton(), exec),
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
    launching: vega_daemon::Launching<FakeMux, ArenaHarness>,
}

fn far() -> Far {
    let prefix = format!("/vega2-far-d-{}", std::process::id());
    let site = Site::new(|name| format!("{prefix}/{name}"));
    let root = site.lab.dir("far");
    let exec = LocalExec::new(triton(), root.join("home/agent"));
    let far = FarArena::new(Rc::new(exec), &root, &prefix).forbid(&site.lab.dir("daemon"));
    let shared = site.shared(Rc::new(far.clone()));
    let project = "widget".parse().unwrap();
    let files = files::load(&site.home, &project).unwrap();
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
    spec.run.token = Some(vega_core::Secret::new(TOKEN));
    (id, spec)
}

#[test]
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
        assert!(link.ends_with("bin/vega-shim"), "{link:?}");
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
        assert!(!found, "the token is in {path:?}");
    }

    // Over and forgotten: its directory and its worktree are gone.
    it.mux.end(&triton(), &id);
    it.launching.forget(&triton(), &id).unwrap();
    assert!(!there(&dir).exists() && !there(&tree).exists());
    assert!(there(&work.join("clone")).exists());
}

#[test]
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
}

#[test]
fn an_arena_without_a_program_starts_nothing_and_says_which() {
    let mut it = far();
    let shim = it.far.path("bin/vega-shim");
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
    program(&it.far.real(&shim), "#!/bin/false\n");
    it.launching.start(&triton(), &id, &spec).unwrap();
}

#[test]
fn an_arena_nobody_described_opens_no_project() {
    for (file, from, to, says) in [
        (
            "tools.toml",
            "[arena.triton]",
            "[arena.rhea]",
            "no [arena.triton]",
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
        if file == "tools.toml" {
            site.edit(file, "[arena.triton.harness]", "[arena.rhea.harness]");
        }
        let exec = LocalExec::new(triton(), site.lab.dir("far/home/agent"));
        let shared = site.shared(Rc::new(exec));
        let project = "widget".parse().unwrap();
        let files = files::load(&site.home, &project).unwrap();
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
    let bad = |f: &&vegad::check::Finding| matches!(f.status, Status::Missing | Status::Wrong);
    let line = |f: &vegad::check::Finding| format!("{}: {} -> {}", f.name, f.message, f.fix);
    report.0.iter().filter(bad).map(line).collect()
}

#[test]
fn an_arena_with_everything_there_is_ok_and_the_check_only_reads() {
    let site = checked();
    let before = (below(&site.lab.dir("far")), below(&site.lab.dir("daemon")));
    let report = check(&site.home);
    assert_eq!(about_triton(&report), Vec::<String>::new(), "{report}");
    let lines = report.about("arena triton");
    assert_eq!(lines[0].status, Status::Ok, "{report}");
    assert_eq!(lines[1].status, Status::Note, "{report}");
    let after = (below(&site.lab.dir("far")), below(&site.lab.dir("daemon")));
    assert_eq!(after, before);
}

#[test]
fn what_is_missing_on_an_arena_gets_one_line_with_what_to_do() {
    type Break = fn(&Site);
    let cases: [(&str, Break); 10] = [
        ("vega-shim is no program there", |s| {
            fs::remove_file(s.lab.dir("far").join("bin/vega-shim")).unwrap();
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

#[test]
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
