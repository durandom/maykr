//! What the Slayer sets for the daemon as a whole: its rhythm and its
//! names, where its Arenas are, and the programs it runs.

mod scratch;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_api::Trust;
use maykr_daemon::arenas::{self, ARENAS, Arenas, MuxServer, Reach};
use maykr_daemon::programs::{self, APPROVALS, PROGRAMS, Placed, Programs};
use maykr_daemon::{Author, DEFAULT_RHYTHM, DaemonConfig, FilesError, Home};
use scratch::Scratch;

fn home(scratch: &Scratch) -> Home {
    let var = |name: &str| match name {
        "MAYKR_CONFIG_DIR" => Some(scratch.path().join("config").display().to_string()),
        "MAYKR_STATE_DIR" => Some(scratch.path().join("state").display().to_string()),
        _ => None,
    };
    let home = Home::from_env(var).unwrap();
    fs::create_dir_all(home.config()).unwrap();
    home
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

// daemon.toml

#[test]
fn the_daemon_beats_every_two_seconds_and_logs_no_call_unless_its_file_says_otherwise() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    let config = DaemonConfig::read(&home).unwrap();
    assert_eq!(config.rhythm, DEFAULT_RHYTHM);
    assert_eq!(config.rhythm, Duration::from_secs(2));
    assert!(!config.log_calls);
    assert_eq!(config.namespace, None);
    assert!(config.hud, "a HUD stands on the daemon's host");
    assert_eq!(config.author, Author::default());
    // Four copies a day, kept for a week, and nowhere to send them.
    let plan = config.backup.plan;
    assert_eq!((plan.every, plan.keep), (Duration::from_secs(21_600), 28));
    assert_eq!(config.backup.to, None);

    let text = "rhythm = 7\nlog_calls = true\nnamespace = \"v2\"\n\n\
                [author]\nname = \"the factory\"\nemail = \"factory@example.org\"\n";
    write(&home.config().join("daemon.toml"), text);
    let config = DaemonConfig::read(&home).unwrap();
    assert_eq!(config.rhythm, Duration::from_secs(7));
    assert!(config.log_calls);
    assert_eq!(config.namespace.as_deref(), Some("v2"));
    assert_eq!(config.author.name, "the factory");
    assert_eq!(config.author.email, "factory@example.org");
    assert_eq!(config.listen, None);

    let text = "[backup]\nevery = 3600\nkeep = 5\nto = \"dir:/mnt/backups\"\n";
    write(&home.config().join("daemon.toml"), text);
    let backup = DaemonConfig::read(&home).unwrap().backup;
    let plan = backup.plan;
    assert_eq!((plan.every, plan.keep), (Duration::from_secs(3600), 5));
    assert_eq!(backup.to.as_deref(), Some(Path::new("/mnt/backups")));
}

#[test]
fn a_daemon_file_with_a_rhythm_of_zero_an_empty_name_or_an_unknown_key_is_refused() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    for text in [
        "rhythm = 0\n",
        "namespace = \" \"\n",
        "[author]\nname = \"\"\nemail = \"a@b\"\n",
        "[author]\nname = \"maykr\"\n",
        "ryhthm = 2\n",
        "[backup]\nevery = 0\n",
        "[backup]\nkeep = 0\n",
        "[backup]\nto = \"/mnt/backups\"\n",
        "[backup]\nto = \"dir:backups\"\n",
        "[backup]\nto = \"ssh:other:/backups\"\n",
        "[backup]\noften = 1\n",
        // One label without the brackets is no list.
        "apps = \"laptop\"\n",
        "hud = \"no\"\n",
    ] {
        write(&home.config().join("daemon.toml"), text);
        let refused = DaemonConfig::read(&home);
        assert!(
            matches!(refused, Err(FilesError::Invalid { .. })),
            "{text}: {refused:?}"
        );
    }
}

#[test]
fn the_standing_hud_is_switched_off_in_the_file() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    for (text, hud) in [("hud = false\n", false), ("hud = true\n", true)] {
        write(&home.config().join("daemon.toml"), text);
        assert_eq!(DaemonConfig::read(&home).unwrap().hud, hud);
    }
}

/// Which apps are asked to show a session that is opened or gone to. A
/// list without a label is an answer, too: none. The labels are handed on
/// as they stand: what an app can be called is the mux's to say.
#[test]
fn the_apps_that_show_a_session_are_all_those_the_file_names_or_none() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    assert_eq!(DaemonConfig::read(&home).unwrap().apps, None);
    for (text, apps) in [
        ("rhythm = 2\n", None),
        ("apps = []\n", Some(vec![])),
        (
            "apps = [\"laptop\", \"The one upstairs\"]\n",
            Some(vec!["laptop", "The one upstairs"]),
        ),
    ] {
        write(&home.config().join("daemon.toml"), text);
        let read = DaemonConfig::read(&home).unwrap().apps;
        let read = read
            .as_ref()
            .map(|apps| apps.iter().map(String::as_str).collect());
        assert_eq!(read, apps, "{text}");
    }
}

#[test]
fn the_daemon_asks_for_the_login_unless_its_file_says_it_trusts_its_host() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    assert_eq!(DaemonConfig::read(&home).unwrap().trust, Trust::Login);
    for (text, trust) in [
        ("trust = \"login\"\n", Trust::Login),
        ("trust = \"none\"\n", Trust::None),
        // Who logs in may come from another host.
        (
            "trust = \"login\"\nlisten = \"127.0.0.1:7411\"\n",
            Trust::Login,
        ),
    ] {
        write(&home.config().join("daemon.toml"), text);
        assert_eq!(DaemonConfig::read(&home).unwrap().trust, trust, "{text}");
    }
}

/// Only its socket opens the daemon to whoever has no token
/// (`tests/listen.rs`), so an address beside it opens nothing.
#[test]
fn a_daemon_that_trusts_its_host_may_listen_on_an_address() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    let text = "trust = \"none\"\nlisten = \"127.0.0.1:7411\"\n";
    write(&home.config().join("daemon.toml"), text);

    let config = DaemonConfig::read(&home).unwrap();

    assert_eq!(config.trust, Trust::None);
    assert_eq!(config.listen, Some("127.0.0.1:7411".parse().unwrap()));
}

#[test]
fn a_trust_nobody_knows_is_refused() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    for (text, why) in [
        ("trust = \"open\"\n", "\"login\" or \"none\""),
        ("trust = \"\"\n", "\"login\" or \"none\""),
        ("trust = false\n", "invalid type"),
    ] {
        write(&home.config().join("daemon.toml"), text);
        match DaemonConfig::read(&home) {
            Err(FilesError::Invalid { reason, .. }) => {
                assert!(reason.contains(why), "{text}: {reason}");
            }
            other => panic!("{text}: {other:?}"),
        }
    }
}

// arenas.toml

const TWO: &str = r#"
[[arena]]
name = "ganymede"
capabilities = ["daemon"]
home = "/home/agent"
work = "/home/agent/work"
mux = "socket:/run/mux/ganymede.sock"

[[arena]]
name = "triton"
capabilities = ["build"]
home = "/home/build"
work = "/srv/work"
mux = "own"
reach = "ssh:build@triton"
daemon = "tcp:100.64.0.5:7411"

[[arena]]
name = "rhea"
mux = "socket:/run/mux/rhea.sock"
reach = "ssh:rhea"

[[arena]]
name = "proteus"
mux = "own"
"#;

#[test]
fn an_arena_says_where_its_user_its_work_its_mux_and_the_daemon_are() {
    let ssh = |user: Option<&str>, host: &str| Reach::Ssh {
        user: user.map(str::to_owned),
        host: host.to_owned(),
    };
    let arenas = Arenas::parse(TWO).unwrap();
    let ganymede = arenas.get(&"ganymede".parse().unwrap()).unwrap();
    assert_eq!(ganymede.home.as_deref(), Some(Path::new("/home/agent")));
    assert_eq!(
        ganymede.work.as_deref(),
        Some(Path::new("/home/agent/work"))
    );
    let socket = MuxServer::Socket(PathBuf::from("/run/mux/ganymede.sock"));
    assert_eq!(ganymede.mux, Some(socket));
    assert_eq!(ganymede.daemon, None);
    // Which server of that host, and which host.
    let triton = arenas.get(&"triton".parse().unwrap()).unwrap();
    assert_eq!(triton.mux, Some(MuxServer::Own));
    assert_eq!(triton.reach, Some(ssh(Some("build"), "triton")));
    assert_eq!(triton.daemon.as_deref(), Some("tcp:100.64.0.5:7411"));
    let rhea = arenas.get(&"rhea".parse().unwrap()).unwrap();
    let socket = MuxServer::Socket(PathBuf::from("/run/mux/rhea.sock"));
    assert_eq!(rhea.mux, Some(socket));
    assert_eq!(rhea.reach, Some(ssh(None, "rhea")));
    assert_eq!((rhea.home.clone(), rhea.work.clone()), (None, None));
    let proteus = arenas.get(&"proteus".parse().unwrap()).unwrap();
    assert_eq!(proteus.mux, Some(MuxServer::Own));
    assert_eq!(arenas.get(&"io".parse().unwrap()), None);
}

#[test]
fn an_arena_with_a_relative_path_or_a_place_that_is_none_is_refused() {
    for line in [
        "home = \"agent\"",
        "work = \"work\"",
        "mux = \"socket:relative.sock\"",
        "mux = \"theirs\"",
        "mux = \"own:\"",
        "daemon = \"100.64.0.5:7411\"",
        "daemon = \"unix:relative.sock\"",
    ] {
        let text = format!("[[arena]]\nname = \"ganymede\"\n{line}\n");
        assert!(Arenas::parse(&text).is_err(), "{line}");
    }
    // The mux says which server, and not on which host.
    let old = "[[arena]]\nname = \"triton\"\nmux = \"ssh:build@triton\"\n";
    let refused = Arenas::parse(old).unwrap_err();
    assert!(refused.contains("reach"), "{refused}");
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    write(
        &home.config().join(ARENAS),
        "[[arena]]\nname = \"g\"\nhome = \"x\"\n",
    );
    assert!(matches!(
        arenas::load(&home),
        Err(FilesError::Invalid { .. })
    ));
}

// tools.toml

const PROGRAMS_TEXT: &str = r#"
store = "/opt/v/store-tool"
mux = "/opt/v/mux-tool"
git = "/usr/bin/git"
maykr = "/opt/v/maykr"
shim = "/opt/v/maykr-shim"
path = ["/usr/bin", "/bin"]

[harness]
agent = "/opt/v/agent"

[worktrees]
program = "/opt/v/worktree-tool"
hook_patience = 45
"#;

#[test]
fn the_programs_file_names_every_program_by_its_absolute_path() {
    let programs = Programs::parse(PROGRAMS_TEXT).unwrap();
    assert_eq!(programs.store, Path::new("/opt/v/store-tool"));
    assert_eq!(programs.mux, Path::new("/opt/v/mux-tool"));
    assert_eq!(programs.git, Path::new("/usr/bin/git"));
    assert_eq!(programs.maykr, Path::new("/opt/v/maykr"));
    assert_eq!(programs.shim, Path::new("/opt/v/maykr-shim"));
    // The one program with a default: the system's own.
    assert_eq!(programs.proof, Path::new("/usr/bin/ssh-keygen"));
    // The HUD is the one beside the daemon.
    assert_eq!(programs.hud, None);
    assert_eq!(programs.path, [Path::new("/usr/bin"), Path::new("/bin")]);
    assert_eq!(programs.harness["agent"], Path::new("/opt/v/agent"));
    let worktrees = programs.worktrees.clone().unwrap();
    assert_eq!(worktrees.program, Path::new("/opt/v/worktree-tool"));
    assert_eq!(worktrees.hook_patience, Some(Duration::from_secs(45)));
    // Whoever checks them gets all eight, each with what it is for.
    let all = programs.all();
    assert_eq!(all.len(), 8);
    assert!(
        all.iter()
            .all(|(what, path)| !what.is_empty() && path.is_absolute())
    );

    let named = PROGRAMS_TEXT.replace("[harness]", "hud = \"/opt/v/maykr-hud\"\n[harness]");
    let programs = Programs::parse(&named).unwrap();
    assert_eq!(programs.hud.as_deref(), Some(Path::new("/opt/v/maykr-hud")));
    assert_eq!(programs.all().len(), 9);
}

#[test]
fn a_programs_file_with_a_missing_a_relative_or_an_unknown_entry_is_refused() {
    let without = |key: &str| -> String {
        let keep = |line: &&str| !line.starts_with(&format!("{key} ="));
        PROGRAMS_TEXT
            .lines()
            .filter(keep)
            .collect::<Vec<_>>()
            .join("\n")
    };
    for key in ["store", "mux", "git", "maykr", "shim", "path"] {
        assert!(Programs::parse(&without(key)).is_err(), "without {key}");
    }
    for (from, to) in [
        ("\"/opt/v/store-tool\"", "\"store-tool\""),
        ("\"/usr/bin/git\"", "\"git\""),
        ("\"/bin\"", "\"bin\""),
        ("\"/opt/v/agent\"", "\"agent\""),
        ("agent =", "Agent_1 ="),
        ("\"/opt/v/worktree-tool\"", "\"wt\""),
        ("hook_patience = 45", "hook_patience = 0"),
        ("hook_patience = 45", "hook_patience = 46"),
        ("hook_patience = 45", "approve_all = true"),
        ("[harness]", "proof = \"ssh-keygen\"\n[harness]"),
        ("[harness]", "hud = \"maykr-hud\"\n[harness]"),
    ] {
        assert!(PROGRAMS_TEXT.contains(from));
        let text = PROGRAMS_TEXT.replace(from, to);
        assert!(Programs::parse(&text).is_err(), "{from} -> {to}");
    }
    // No worktree tool and no harness is a file as good as any.
    let plain = PROGRAMS_TEXT.split("[harness]").next().unwrap();
    let programs = Programs::parse(plain).unwrap();
    assert_eq!(programs.worktrees, None);
    assert!(programs.harness.is_empty());
}

#[test]
fn a_refused_programs_file_is_not_repeated_in_the_refusal() {
    let text = "store = \"/s\"\nmux = 7\nsecret-looking-thing = \"hunter2\"\n";
    let refusal = Programs::parse(text).unwrap_err();
    assert!(!refusal.contains("hunter2"), "{refusal}");
}

#[test]
fn the_guard_is_named_only_where_a_person_placed_it() {
    let named = "guard = \"/opt/v/guard\"\n";
    let programs = Programs::parse(&format!("{named}{PROGRAMS_TEXT}")).unwrap();
    assert_eq!(programs.guard.as_deref(), Some(Path::new("/opt/v/guard")));
    let guards = |all: Vec<(String, &Path)>| -> Vec<PathBuf> {
        let guards = all.into_iter().filter(|(what, _)| what.contains("guard"));
        guards.map(|(_, path)| path.to_owned()).collect()
    };
    assert_eq!(guards(programs.all()), [Path::new("/opt/v/guard")]);
    // The daemon's own host has what the top of the file says.
    let here = programs.on(&"ganymede".parse().unwrap(), true).unwrap();
    assert_eq!(here.guard, programs.guard);
    assert_eq!(guards(here.all()), [Path::new("/opt/v/guard")]);

    // No word stands for the daemon's own copy, and none for no guard.
    let table =
        "[arena.triton]\nmux = \"/m\"\ngit = \"/g\"\nmaykr = \"/v\"\nshim = \"/h\"\npath = []\n";
    for word in ["managed", "guard", "none", ""] {
        let named = format!("guard = \"{word}\"\n");
        for text in [
            format!("{named}{PROGRAMS_TEXT}"),
            format!("{PROGRAMS_TEXT}{table}{named}"),
        ] {
            let refused = Programs::parse(&text).unwrap_err();
            assert!(refused.contains("Leave it out"), "{refused}");
        }
    }
}

#[test]
fn without_the_key_the_daemons_own_copy_is_meant() {
    let table =
        "[arena.triton]\nmux = \"/m\"\ngit = \"/g\"\nmaykr = \"/v\"\nshim = \"/h\"\npath = []\n";
    let (triton, ganymede) = ("triton".parse().unwrap(), "ganymede".parse().unwrap());
    let own = |which: Placed<'_>| (which == Placed::Guard).then(|| PathBuf::from("/own/guard"));

    let programs = Programs::parse(&format!("{PROGRAMS_TEXT}{table}")).unwrap();
    for (arena, here) in [(&triton, false), (&ganymede, true)] {
        let there = programs.on(arena, here).unwrap();
        assert_eq!(there.guard, None);
        let settled = there.clone().settled(own).unwrap();
        assert_eq!(settled.guard.as_deref(), Some(Path::new("/own/guard")));
        // Where the daemon has none, that is an error and never "none".
        assert!(there.settled(|_| None).unwrap_err().contains("Guard"));
    }

    // One a person placed stays, and one Arena says nothing about another.
    let table = format!("{table}guard = \"/far/guard\"\n");
    let programs = Programs::parse(&format!("{PROGRAMS_TEXT}{table}")).unwrap();
    let there = programs.on(&triton, false).unwrap().settled(own).unwrap();
    assert_eq!(there.guard.as_deref(), Some(Path::new("/far/guard")));
    let here = programs.on(&ganymede, true).unwrap().settled(own).unwrap();
    assert_eq!(here.guard.as_deref(), Some(Path::new("/own/guard")));
}

#[test]
fn the_programs_and_the_approvals_are_read_from_the_home_or_are_not_there() {
    let scratch = Scratch::new("settings");
    let home = home(&scratch);
    assert_eq!(programs::load(&home), Ok(None));
    write(&home.config().join(PROGRAMS), PROGRAMS_TEXT);
    assert!(programs::load(&home).unwrap().is_some());
    write(&home.config().join(PROGRAMS), "store = 1\n");
    assert!(matches!(
        programs::load(&home),
        Err(FilesError::Invalid { .. })
    ));

    let maykr = "maykr".parse().unwrap();
    assert_eq!(programs::approvals(&home, &maykr), Ok(Vec::new()));
    let file = home.project_config(&maykr).join(APPROVALS);
    write(&file, "approved = [\"mise install\", \"npm ci\"]\n");
    assert_eq!(
        programs::approvals(&home, &maykr).unwrap(),
        ["mise install", "npm ci"]
    );
    write(&file, "approve = [\"everything\"]\n");
    assert!(matches!(
        programs::approvals(&home, &maykr),
        Err(FilesError::Invalid { .. })
    ));
}

/// How a command is run in an Arena, and its mux asked: what the file
/// says. One that names a mux and no way is the daemon's own host.
#[test]
fn an_arena_says_how_it_is_reached_and_one_with_a_mux_alone_is_this_host() {
    let reached = |lines: &str| {
        let text = format!("[[arena]]\nname = \"triton\"\n{lines}");
        Arenas::parse(&text).map(|arenas| arenas.list()[0].reached())
    };
    let agent = || Reach::Ssh {
        user: Some("agent".to_owned()),
        host: "triton".to_owned(),
    };
    assert_eq!(reached(""), Ok(None));
    assert_eq!(reached("reach = \"here\""), Ok(Some(Reach::Here)));
    for mux in ["own", "socket:/run/s"] {
        let mux = format!("mux = \"{mux}\"\n");
        assert_eq!(reached(&mux), Ok(Some(Reach::Here)));
        let there = format!("{mux}reach = \"ssh:agent@triton\"");
        assert_eq!(reached(&there), Ok(Some(agent())));
    }
    for wrong in ["", "ssh:", "ssh:@triton", "ssh:agent@", "there"] {
        assert!(
            reached(&format!("reach = \"{wrong}\"")).is_err(),
            "{wrong:?}"
        );
    }
}

/// An Arena that is another host has nothing of the daemon's.
#[test]
fn the_programs_of_another_host_are_never_guessed_from_this_one() {
    use maykr_daemon::Programs;
    use std::path::Path;
    let own = "store = \"/s\"\nmux = \"/m\"\ngit = \"/g\"\nmaykr = \"/v\"\nshim = \"/h\"\npath = [\"/bin\"]\n";
    let triton = "triton".parse().unwrap();
    let programs = Programs::parse(own).unwrap();
    assert_eq!(programs.ssh, Path::new("/usr/bin/ssh"));
    assert_eq!(programs.on(&triton, false), None);
    assert_eq!(programs.on(&triton, true).unwrap().git, Path::new("/g"));

    let table = "[arena.triton]\nmux = \"/far/m\"\ngit = \"/far/g\"\nmaykr = \"/far/v\"\nshim = \"/far/h\"\npath = []\n[arena.triton.harness]\nsome = \"/far/c\"\n";
    let programs = Programs::parse(&format!("{own}{table}")).unwrap();
    let there = programs.on(&triton, false).unwrap();
    assert_eq!(there.git, Path::new("/far/g"));
    assert_eq!(there.mux.as_deref(), Some(Path::new("/far/m")));
    assert_eq!((there.worktrees.is_none(), there.all().len()), (true, 5));
    // Left out, it is not the daemon's own.
    let without = Programs::parse(&format!("{own}{}", table.replace("mux = \"/far/m\"\n", "")));
    let there = without.unwrap().on(&triton, false).unwrap();
    assert_eq!((there.mux.clone(), there.all().len()), (None, 4));
    // Not the harness of the daemon's host, and not half a table.
    let refused = Programs::parse(&format!("{own}{}", table.replace("/far/g", "g")));
    assert!(refused.unwrap_err().contains("[arena.triton]"));
    let half = Programs::parse(&format!("{own}[arena.triton]\ngit = \"/far/g\"\n"));
    assert!(half.is_err());
}

const RELEASE: &str = "\n[release.maykr]\nversion = \"0.1.0\"\nfrom = \"/srv/releases\"\n[release.maykr.files]\nlinux-x64 = { file = \"maykr.tar.gz\", sha256 = \"SUM\" }\n";

#[test]
fn a_release_names_a_version_a_source_and_a_checksum_per_platform() {
    let own = "store = \"/s\"\nmux = \"/m\"\ngit = \"/g\"\nmaykr = \"/v\"\nshim = \"/v-shim\"\npath = [\"/bin\"]\n";
    let text = format!("{own}{}", RELEASE.replace("SUM", &"A".repeat(64)));
    let programs = Programs::parse(&text).unwrap();
    let release = &programs.releases["maykr"];
    assert_eq!(release.version.as_str(), "0.1.0");
    assert_eq!(release.files[0].0.to_string(), "linux-x64");
    assert_eq!(release.files[0].1.sha256, "a".repeat(64));

    for (from, to) in [
        ("version = \"0.1.0\"", ""),
        ("0.1.0", "../0.1.0"),
        ("/srv/releases", "releases"),
        ("/srv/releases", "http://releases.example"),
        ("linux-x64", "plan9-x64"),
        ("maykr.tar.gz", "../vega.tar.gz"),
        ("maykr.tar.gz", "-x"),
        (&"A".repeat(64), "none"),
        ("[release.maykr.files]", "sums = 1\n[release.maykr.files]"),
    ] {
        assert!(text.contains(from), "{from}");
        assert!(
            Programs::parse(&text.replacen(from, to, 1)).is_err(),
            "{from} -> {to}"
        );
    }
}

#[test]
fn only_the_table_of_an_arena_may_leave_a_program_to_the_daemon() {
    let own = "store = \"/s\"\nmux = \"/m\"\ngit = \"/g\"\nmaykr = \"/v\"\nshim = \"/v-shim\"\npath = [\"/bin\"]\n";
    let table = "[arena.triton]\ngit = \"/g\"\nmaykr = \"managed\"\nshim = \"managed\"\nmux = \"/m\"\npath = [\"/bin\"]\nharness = { some = \"managed\" }\nworktrees = { program = \"managed\" }\n";
    let programs = Programs::parse(&format!("{own}{table}")).unwrap();
    let triton = "triton".parse().unwrap();
    let there = programs.on(&triton, false).unwrap();
    let settled = there
        .clone()
        .settled(|which| Some(PathBuf::from(format!("/t/{which:?}").replace(' ', ""))));
    let settled = settled.unwrap();
    assert_eq!(settled.maykr, Path::new("/t/Maykr"));
    assert_eq!(settled.shim, Path::new("/t/Shim"));
    assert_eq!(settled.harness["some"], Path::new("/t/Harness(\"some\")"));
    assert_eq!(
        settled.worktrees.unwrap().program,
        Path::new("/t/Worktrees")
    );
    assert_eq!(settled.git, Path::new("/g"));
    assert!(there.settled(|_| None).is_err());

    // The two programs of maykr come together, git and the mux's tool are
    // never placed, and the daemon's own programs are paths.
    for (from, to) in [
        ("shim = \"managed\"", "shim = \"/v-shim\""),
        ("git = \"/g\"", "git = \"managed\""),
        ("mux = \"/m\"", "mux = \"managed\""),
        ("mux = \"/m\"", "mux = \"m\""),
    ] {
        let text = format!("{own}{}", table.replacen(from, to, 1));
        assert!(Programs::parse(&text).is_err(), "{to}");
    }
    let text = format!("{}{table}", own.replace("\"/v\"", "\"managed\""));
    assert!(Programs::parse(&text).is_err());
}
