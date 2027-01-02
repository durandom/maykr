//! `maykrd check` and `maykrd init` over throwaway homes: what is missing or
//! wrong is said, nothing is written, no secret is shown, and nothing is
//! run but git and the harness, to say their versions, the guard's tool,
//! which runs nothing, and the mux's tool, which is a stand-in here: no
//! server is asked.

mod guard;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use maykr_api::{
    CameFrom, Credentials, Declaration, ErrorCode, Reply, Request, Response, SecretValue, Verb,
};
use maykr_core::{ProjectKey, Secret, Secrets, Timestamp};
use maykr_daemon::backups::{Backups, Carry, Copies, Done, Inline, Job, Plan};
use maykr_daemon::{DirShipping, FileSecrets, TARGET_MARK};
use maykr_daemon::{Home, evidence, files};
use maykrd::check::{Finding, Report, Status, check, check_at};
use maykrd::drift::drift;
use maykrd::init::{check_env, declare, init};
use maykrd::rest::known;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A throwaway directory, removed when the value goes.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("maykrd-check-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn home(&self) -> Home {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        Home::from_env(var).unwrap()
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// A file that is a program to whoever only looks at it. Nothing in
    /// these tests runs it: it would fail. git and the harness are asked
    /// for their version, and for nothing else; the mux's tool for the
    /// sessions of its server and for the apps that are connected.
    fn program(&self, name: &str) -> PathBuf {
        let text = match name {
            "git" => says("version", "git version 2.38.0"),
            "harness" => says("--version", "2.1.295 (Claude Code)"),
            "mux" => answers(&connected(&["laptop"])),
            "guard" => guard::TOOL.to_owned(),
            "shim" => guard::SHIM.to_owned(),
            _ => "#!/bin/false\n".to_owned(),
        };
        let path = self.path(&format!("bin/{name}"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        maykr_testkit::put_program(&path, text);
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A program that answers one question and fails at every other.
fn says(asked: &str, answer: &str) -> String {
    format!("#!/bin/sh\n[ \"$*\" = {asked} ] || exit 1\necho '{answer}'\n")
}

/// What stands for the mux's tool: it gives this answer whatever it is
/// asked, as the script of the adapter would give it.
fn answers(answer: &str) -> String {
    format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")
}

/// The answer of a server with no session and with these apps, by their
/// labels.
fn connected(apps: &[&str]) -> String {
    let app = |label: &&str| {
        format!("{{\"id\":\"client:{label}\",\"kind\":\"app\",\"label\":\"{label}\"}}")
    };
    let apps: Vec<String> = apps.iter().map(app).collect();
    format!("{{\"sessions\":{{}},\"clients\":[{}]}}", apps.join(","))
}

const MARK: &str = "THIS-IS-THE-PRIVATE-KEY-OF-THE-TEST";

/// A home in which everything is as it must be: one Arena on this host,
/// every program, the Slayer's key, one Project with a mint entry.
fn complete() -> Scratch {
    let scratch = Scratch::new();
    let home = scratch.home();
    fs::create_dir_all(scratch.path("arena/home")).unwrap();
    scratch.write("arena/home/.claude.json", "{}\n");
    let arenas = format!(
        "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"daemon\", \"build\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"socket:{}\"\n",
        scratch.path("arena/home").display(),
        scratch.path("arena/work").display(),
        scratch.path("mux.sock").display()
    );
    scratch.write("config/arenas.toml", &arenas);
    let names = ["store", "mux", "git", "maykr", "shim", "guard"];
    let mut programs: String = names
        .iter()
        .map(|name| format!("{name} = \"{}\"\n", scratch.program(name).display()))
        .collect();
    programs.push_str(&format!(
        "proof = \"{}\"\npath = [\"/usr/bin\", \"/bin\"]\n\n[harness]\nclaude = \"{}\"\n",
        scratch.program("proof").display(),
        scratch.program("harness").display()
    ));
    scratch.write("config/tools.toml", &programs);
    scratch.write(
        "config/slayer/allowed_signers",
        "slayer ssh-ed25519 AAAAC3Nza test\n",
    );
    let lines = init(&home, Some(&"widget".parse().unwrap())).unwrap();
    assert!(
        lines.iter().all(|line| line.starts_with("written")),
        "{lines:?}"
    );
    scratch.write(
        "config/projects/widget/limits.toml",
        "cap = 3\nreceipt_deadline = 60\nlease = 600\nmax_starts = 3\n",
    );
    scratch.write(
        "config/projects/widget/gate.toml",
        "command = [\"/bin/true\"]\ntime_limit = 60\n",
    );
    let forge = "remote = \"https://forge.example/acme/widget.git\"\nrepository = \"github.com/acme/widget\"\n";
    scratch.write("config/projects/widget/forge.toml", forge);
    let key = scratch.write("keys/app.pem", MARK);
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    let mint = format!(
        "[projects.widget]\nrepository = \"github.com/acme/widget\"\napp = 7\ninstallation = 9\nkey = \"{}\"\n",
        key.display()
    );
    scratch.write("config/forge-tokens.toml", &mint);
    scratch
}

fn problems(report: &Report) -> Vec<String> {
    let bad = |finding: &&maykrd::check::Finding| {
        matches!(finding.status, Status::Missing | Status::Wrong)
    };
    let line = |finding: &maykrd::check::Finding| {
        format!("{}: {} -> {}", finding.name, finding.message, finding.fix)
    };
    report.0.iter().filter(bad).map(line).collect()
}

/// Every file and directory below a path, with its size and the time of
/// its last change.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let meta = fs::symlink_metadata(entry.path()).unwrap();
            if meta.is_dir() {
                open.push(entry.path());
            }
            found.push((entry.path(), meta.len(), meta.modified().unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
fn a_home_in_which_everything_is_there_has_nothing_missing_and_nothing_wrong() {
    let scratch = complete();
    let report = check(&scratch.home());
    assert_eq!(problems(&report), Vec::<String>::new(), "{report}");
    assert_eq!(report.problems(), 0);
    // What is good to know is said all the same: the Project has no store.
    let notes: Vec<_> = report
        .0
        .iter()
        .filter(|f| f.status == Status::Note)
        .collect();
    assert!(
        notes
            .iter()
            .any(|f| f.fix.contains("maykr project add widget")),
        "{report}"
    );
    let text = report.to_string();
    assert!(text.starts_with(&format!(
        "checks[{}]{{status,name,message,fix}}:",
        report.0.len()
    )));
    assert!(text.ends_with(" ok"), "{text}");
}

/// Who the commits of its sessions are by is the Project's to say. Without a
/// word nothing is committed there, and the check says so before a session
/// finds out.
#[test]
fn a_project_that_names_no_author_is_said() {
    let scratch = complete();
    let said = |report: &Report| {
        let mut notes = report.0.iter().filter(|f| f.status == Status::Note);
        notes.any(|f| {
            f.name == "project widget"
                && f.message.contains("git refuses every commit")
                && f.fix.contains("[author]")
                && f.fix.contains("forge.toml")
        })
    };
    let report = check(&scratch.home());
    assert!(said(&report), "{report}");
    assert_eq!(problems(&report), Vec::<String>::new(), "{report}");

    // A role that acts as the Slayer is not refused, and is named. The
    // shipped one does.
    let but_the_uac = "in its sessions but those of the uac";
    assert!(report.to_string().contains(but_the_uac), "{report}");
    let role = scratch.path("config/projects/widget/roles/uac.toml");
    let text = fs::read_to_string(&role).unwrap();
    let as_all = text.replacen("acts_as = \"slayer\"\n", "", 1);
    assert_ne!(as_all, text);
    fs::write(&role, as_all).unwrap();
    let report = check(&scratch.home());
    assert!(said(&report), "{report}");
    assert!(!report.to_string().contains(but_the_uac), "{report}");

    let path = scratch.path("config/projects/widget/forge.toml");
    let forge = fs::read_to_string(&path).unwrap();
    let author = "[author]\nname = \"Widget Factory\"\nemail = \"factory@example.invalid\"\n";
    fs::write(&path, format!("{forge}\n{author}")).unwrap();
    let report = check(&scratch.home());
    assert!(!said(&report), "{report}");
}

#[test]
fn the_check_writes_nothing_makes_nothing_and_shows_no_key() {
    let scratch = complete();
    let before = listing(&scratch.0);
    let report = check(&scratch.home());
    assert_eq!(listing(&scratch.0), before);
    // The state tree was not there, and is not there now.
    assert!(!scratch.path("state").exists());
    let text = format!("{report}\n{report:?}");
    assert!(!text.contains(MARK));
    // A key that is wrong is named by its path, and still not shown.
    let key = scratch.path("keys/app.pem");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
    let report = check(&scratch.home());
    let text = format!("{report}\n{report:?}");
    assert!(
        text.contains("can be read by others") && text.contains("chmod 600"),
        "{report}"
    );
    assert!(!text.contains(MARK));
}

/// A mint that asks a stand-in in the forge's place must not go unseen.
#[test]
fn a_mint_that_asks_this_host_and_not_the_forge_is_said() {
    let scratch = complete();
    let said = |report: &Report| {
        let mut notes = report.0.iter().filter(|f| f.status == Status::Note);
        notes.any(|f| f.name == "forge-tokens.toml" && f.message.contains("not the forge"))
    };
    assert!(!said(&check(&scratch.home())));
    let path = scratch.path("config/forge-tokens.toml");
    let mint = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("api = \"http://127.0.0.1:9\"\n{mint}")).unwrap();
    let report = check(&scratch.home());
    assert!(said(&report), "{report}");
    assert_eq!(problems(&report), Vec::<String>::new(), "{report}");
}

/// What the check says after one thing was broken: the lines that say
/// missing or wrong.
fn after(scratch: &Scratch, breaks: impl FnOnce(&Scratch)) -> Vec<String> {
    breaks(scratch);
    problems(&check(&scratch.home()))
}

fn one(found: &[String], name: &str, says: &str) {
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with(&format!("{name}: ")), "{found:#?}");
    assert!(found[0].contains(says), "{found:#?}");
    let fix = found[0].split(" -> ").nth(1).unwrap_or_default();
    assert!(!fix.is_empty(), "a line says what to do: {found:#?}");
}

#[test]
fn every_thing_that_is_missing_gets_one_line_with_what_to_do() {
    let remove = |name: &'static str| move |s: &Scratch| fs::remove_file(s.path(name)).unwrap();
    let cases: [(&str, &str, &str); 9] = [
        ("config/arenas.toml", "arenas.toml", "is not there"),
        ("config/tools.toml", "tools.toml", "is not there"),
        ("bin/store", "tools.toml", "the work store's tool"),
        ("bin/harness", "tools.toml", "the harness claude"),
        (
            "config/slayer/allowed_signers",
            "slayer/allowed_signers",
            "nobody can log in",
        ),
        (
            "arena/home/.claude.json",
            "arena ganymede",
            "never ran for that user",
        ),
        (
            "config/harness/claude.toml",
            "project widget",
            "maykrd init",
        ),
        (
            "config/projects/widget/gate.toml",
            "project widget",
            "gate.toml",
        ),
        ("keys/app.pem", "project widget", "the key file"),
    ];
    for (file, name, says) in cases {
        let scratch = complete();
        let found = after(&scratch, remove(file));
        // Without the Arenas no role of a Project can be placed either,
        // and the Project says so too.
        let found: Vec<String> = found
            .into_iter()
            .filter(|line| line.starts_with(name))
            .collect();
        one(&found, name, says);
    }
    // No home at all is one line too.
    let scratch = Scratch::new();
    let report = check(&scratch.home());
    assert_eq!(report.problems(), 1);
    assert_eq!(report.0[0].name, "home");
}

#[test]
fn every_thing_that_is_wrong_gets_one_line_with_what_to_do() {
    let rewrite = |name: &'static str, from: &'static str, to: &'static str| {
        move |s: &Scratch| {
            let text = fs::read_to_string(s.path(name)).unwrap();
            assert!(text.contains(from), "{name} has no {from}");
            fs::write(s.path(name), text.replace(from, to)).unwrap();
        }
    };
    let cases: [(&str, &str, &str, &str, &str); 9] = [
        (
            "config/arenas.toml",
            "mux = \"socket:",
            "mux = \"nowhere:",
            "arenas.toml",
            "names no mux server",
        ),
        (
            "config/arenas.toml",
            "home = ",
            "# home = ",
            "arena ganymede",
            "names no home",
        ),
        (
            "config/arenas.toml",
            "work = ",
            "# work = ",
            "arena ganymede",
            "names no work directory",
        ),
        (
            "config/tools.toml",
            "[harness]",
            "[harness]\nother = \"agent\"",
            "tools.toml",
            "not an absolute path",
        ),
        (
            "config/tools.toml",
            "\"/bin\"",
            "\"/no/such/dir\"",
            "tools.toml",
            "is no directory",
        ),
        (
            "config/slayer/allowed_signers",
            "slayer ",
            "someone ",
            "slayer/allowed_signers",
            "has no line for slayer",
        ),
        (
            "config/projects/widget/limits.toml",
            "cap = 3",
            "cap = \"many\"",
            "project widget",
            "limits.toml",
        ),
        (
            "config/projects/widget/forge.toml",
            "acme/widget\"\n",
            "acme/gadget\"\n",
            "project widget",
            "name the same repository",
        ),
        (
            "config/forge-tokens.toml",
            "app = 7",
            "app = 0",
            "forge-tokens.toml",
            "correct the file",
        ),
    ];
    for (file, from, to, name, says) in cases {
        let scratch = complete();
        let found = after(&scratch, rewrite(file, from, to));
        // An Arena that lacks something is also named by the Project
        // whose roles run there.
        let found: Vec<String> = found
            .into_iter()
            .filter(|line| line.starts_with(name))
            .collect();
        one(&found, name, says);
    }
    // A program that nobody may run.
    let scratch = complete();
    let found = after(&scratch, |s| {
        fs::set_permissions(s.path("bin/git"), fs::Permissions::from_mode(0o644)).unwrap();
    });
    one(&found, "tools.toml", "is not a program anybody may run");
    // A work store without a configuration.
    let scratch = complete();
    let found = after(&scratch, |s| {
        fs::create_dir_all(s.path("state/projects/orphan/beads")).unwrap();
    });
    one(
        &found,
        "project orphan",
        "a work store and no configuration",
    );
    // A token store somebody opened.
    let scratch = complete();
    let found = after(&scratch, |s| {
        let tokens = s.write("state/tokens.json", "{}");
        fs::set_permissions(tokens, fs::Permissions::from_mode(0o644)).unwrap();
    });
    one(&found, "tokens", "can be read by others");
}

fn edit(s: &Scratch, name: &str, from: &str, to: &str) {
    let text = fs::read_to_string(s.path(name)).unwrap();
    assert!(text.contains(from), "{name} has no {from}");
    fs::write(s.path(name), text.replace(from, to)).unwrap();
}

const OWN_GUARD: &str = "state/tools/use/dcg/dcg";

/// Puts the guard's tool where the daemon keeps its own copy.
fn place_guard(s: &Scratch, text: &str) {
    let path = s.path(OWN_GUARD);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    maykr_testkit::put_program(path, text);
}

#[test]
fn a_missing_guard_is_named_with_its_fix() {
    // The daemon's own copy, which no file names.
    let scratch = complete();
    let leave_out = |s: &Scratch| {
        let named = format!("guard = \"{}\"\n", s.path("bin/guard").display());
        edit(s, "config/tools.toml", &named, "");
    };
    let found = after(&scratch, leave_out);
    let own = scratch.path(OWN_GUARD);
    one(
        &found,
        "arena ganymede",
        &format!("guard: {} is no program", own.display()),
    );
    let fix = "maykr tool upgrade dcg --arena ganymede";
    assert!(found[0].contains(fix), "{found:#?}");
    // Placed, it answers.
    place_guard(&scratch, guard::TOOL);
    let report = check(&scratch.home());
    assert_eq!(problems(&report), [""; 0], "{report}");
    let says = "the guard answers: dcg 0.18.1 lets `git status` go and stops `git reset --hard`";
    let lines = report.about("arena ganymede");
    assert!(lines.iter().any(|line| line.message == says), "{report}");

    // One a person named, and it is not there: one line, and it says so.
    let scratch = complete();
    let found = after(&scratch, |s| fs::remove_file(s.path("bin/guard")).unwrap());
    one(&found, "tools.toml", "the guard's tool (guard)");
}

/// It is there, and it is no guard: it lets everything go, stops
/// everything, is of another version, or says nothing.
#[test]
fn a_program_that_is_no_guard_is_named() {
    for (text, says) in [
        (
            guard::TOOL.replace("'git reset --hard'*)", "'no such command'*)"),
            "it lets `git reset --hard` go",
        ),
        (
            guard::TOOL.replace("'git reset --hard'*)", "git*)"),
            "it stops `git status`",
        ),
        (
            guard::TOOL.replace("0.18.1", "0.16.0"),
            "not of version 0.18.1",
        ),
        ("#!/bin/sh\n".to_owned(), "nobody can read"),
    ] {
        let scratch = complete();
        // The names of the rules cannot be asked of the last one.
        fs::write(scratch.path("bin/guard"), text).unwrap();
        let found = after(&scratch, |_| {});
        let found: Vec<String> = (found.into_iter())
            .filter(|line| line.starts_with("arena"))
            .collect();
        one(&found, "arena ganymede", says);
        assert!(found[0].contains("put version 0.18.1 there"), "{found:#?}");
    }
}

/// The program behind the shims is what a harness asks. One from before there
/// was a guard says no to everything, one that is something else may say yes
/// to everything. It is said whether the tool is there or not.
#[test]
fn a_program_behind_the_shims_that_is_no_guard_is_named() {
    let own = |s: &Scratch| {
        let named = format!("guard = \"{}\"\n", s.path("bin/guard").display());
        edit(s, "config/tools.toml", &named, "");
    };
    for (text, says) in [
        (
            guard::OLD_SHIM,
            "about `maykr brief` it ended with exit code 2",
        ),
        (
            "#!/bin/false\n",
            "about `maykr brief` it ended with exit code 1",
        ),
        (
            "#!/bin/sh\n",
            "about `git reset --hard` it ended with exit code 0",
        ),
    ] {
        let scratch = complete();
        fs::write(scratch.path("bin/shim"), text).unwrap();
        let report = check(&scratch.home());
        let found = problems(&report);
        one(&found, "arena ganymede", says);
        assert!(found[0].contains("bin/shim"), "{found:#?}");
        assert!(found[0].contains("the same release"), "{found:#?}");
        // Nothing there is called a guard that answers.
        assert!(
            !report.to_string().contains("the guard answers"),
            "{report}"
        );

        own(&scratch);
        let found = problems(&check(&scratch.home()));
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found.iter().any(|line| line.contains(says)), "{found:#?}");
    }
}

#[test]
fn a_rule_the_tool_does_not_know_is_named() {
    let slip = |name: &'static str, from: &'static str, to: &'static str| {
        let scratch = complete();
        after(&scratch, |s| edit(s, name, from, to))
    };
    let shipped = "\"core.git:branch-delete\" = \"let\"";
    let wrong = "\"core.git:branch-delet\" = \"let\"";
    // Once, although the rules of the Project have it too.
    let found = slip("config/guard.toml", shipped, wrong);
    one(
        &found,
        "guard.toml",
        "no rule is called core.git:branch-delet -> correct the name",
    );
    let found = slip("config/guard.toml", "\"system.processes\"", "\"system.x\"");
    one(&found, "guard.toml", "no group of rules is called system.x");
    // A file the daemon would not open a Project with.
    let found = slip("config/guard.toml", "clean = [", "clean = [\"a/b\", ");
    one(&found, "guard.toml", "plain names of directories");
    let found = slip(
        "config/guard.toml",
        shipped,
        "\"core.git:reset-hard\" = \"let\"",
    );
    one(
        &found,
        "guard.toml",
        "core.git:reset-hard cannot be let: before every start",
    );
    let found = slip("config/guard.toml", "packs = [", "pack = [");
    one(&found, "guard.toml", "correct guard.toml");
}

#[test]
fn what_a_project_says_about_the_guard_is_looked_at_with_what_is_said_for_all() {
    let project = "config/projects/widget/guard.toml";
    let with = |all: &str, own: &str| {
        let scratch = complete();
        scratch.write("config/guard.toml", all);
        scratch.write(project, own);
        problems(&check(&scratch.home()))
    };
    let rule = "[rules]\n\"strict_git:rebase\" = \"let\"\n";
    let group = "packs = [\"strict_git\"]\n";
    let idle = "strict_git:rebase counts for nothing: its group is not on";
    // The Project speaks of a group that is on for all, and the other way
    // round: both count for something.
    assert_eq!(with(group, rule), [""; 0]);
    assert_eq!(with(rule, group), [""; 0]);
    // Nobody turns it on.
    one(&with("", rule), "project widget", idle);
    one(&with(rule, ""), "guard.toml", idle);
    one(
        &with("", "[rule]\n"),
        "project widget",
        "correct guard.toml",
    );

    // Without the file for all the shipped rules count, and that is said.
    let scratch = complete();
    fs::remove_file(scratch.path("config/guard.toml")).unwrap();
    let report = check(&scratch.home());
    assert_eq!(problems(&report), [""; 0], "{report}");
    let said = &report.about("guard.toml")[0].message;
    assert!(said.contains("the rules maykr ships count"), "{said}");
}

/// The daemon would not open the Project, and the check says it before it
/// is started, in the words of the daemon.
#[test]
fn a_role_on_a_harness_that_may_not_run_is_said_with_what_to_do() {
    // One this daemon has no adapter for. It has no tiers either.
    let scratch = complete();
    let found = after(&scratch, |s| {
        let role = "config/projects/widget/roles/uac.toml";
        edit(s, role, "name = \"claude\"", "name = \"other\"");
        edit(s, role, "\ntier = \"flagship\"", "");
    });
    one(&found, "project widget", "the role uac: other may not run");
    assert!(found[0].contains("name one it has: claude"), "{found:#?}");

    // One without a program: every role names it.
    let scratch = complete();
    let found = after(&scratch, |s| {
        edit(s, "config/tools.toml", "\nclaude = ", "\nother = ");
    });
    assert_eq!(found.len(), 3, "{found:#?}");
    for (line, role) in found.iter().zip(["pm", "sentinel", "uac"]) {
        let says =
            format!("project widget: the role {role}: claude may not run in the arena ganymede");
        assert!(line.starts_with(&says), "{line}");
        assert!(line.contains(" -> add claude under [harness]"), "{line}");
    }
}

/// A finding is one line, and what is missing is a table with three. What
/// the line shows is typed into the file as it stands there, but for the
/// names of the models.
#[test]
fn a_table_that_is_missing_can_be_typed_from_the_line_of_the_check() {
    let scratch = complete();
    let file = scratch.path("config/harness/claude.toml");
    let shipped = fs::read_to_string(&file).unwrap();
    let (above, below) = shipped.split_once("\n[tiers]\n").unwrap();
    let (_, below) = below.split_once("\n\n").unwrap();
    let bare = format!("{above}\n{below}");
    fs::write(&file, &bare).unwrap();

    let text = check(&scratch.home()).to_string();

    let mut lines = text.lines();
    let line = lines.find(|line| line.contains("has no model for"));
    let line = line.unwrap_or_else(|| panic!("{text}"));
    let from = line.find("tiers = {").unwrap_or_else(|| panic!("{line}"));
    let to = from + line[from..].find('}').unwrap();
    let typed = line[from..=to].replace("<model>", "medium");
    fs::write(&file, format!("{typed}\n{bare}")).unwrap();
    assert_eq!(problems(&check(&scratch.home())), [""; 0], "{typed}");
}

/// The lines of the check about the Project that begin like this.
fn of_widget(scratch: &Scratch, begins: &str) -> Vec<Finding> {
    let Report(all) = check(&scratch.home());
    let about = |line: &Finding| line.name == "project widget" && line.message.starts_with(begins);
    all.into_iter().filter(about).collect()
}

/// The one line of the check about the Project that begins like this.
fn line_of_widget(scratch: &Scratch, begins: &str) -> Finding {
    let mut found = of_widget(scratch, begins);
    assert_eq!(found.len(), 1, "{begins}: {found:#?}");
    found.remove(0)
}

/// What the Slayer can open, and how it is proposed to him, without a look
/// into every role file.
#[test]
fn the_check_names_the_roles_that_are_opened_by_hand() {
    let scratch = complete();
    let begins = "opened by hand: ";
    let line = line_of_widget(&scratch, begins);
    assert_eq!(
        line.message,
        format!("{begins}pm (claude), uac (claude, yolo)")
    );
    assert_eq!((line.status, line.fix.as_str()), (Status::Ok, ""));

    // Something else that is wrong with the Project takes nothing of it.
    let pm = "config/projects/widget/roles/pm.toml";
    edit(&scratch, pm, "\nyolo = false\n", "\nyolo = true\n");
    fs::remove_file(scratch.path("config/projects/widget/gate.toml")).unwrap();
    let line = line_of_widget(&scratch, begins);
    assert_eq!(
        line.message,
        format!("{begins}pm (claude, yolo), uac (claude, yolo)")
    );

    // Without the table nobody opens a role, and the line says that too.
    for role in ["pm", "uac"] {
        let file = format!("config/projects/widget/roles/{role}.toml");
        let text = fs::read_to_string(scratch.path(&file)).unwrap();
        let (rest, _) = text.split_once("\n[open]\n").unwrap();
        fs::write(scratch.path(&file), rest).unwrap();
    }
    let line = line_of_widget(&scratch, begins);
    assert_eq!(line.message, format!("{begins}none"));
}

/// A home that was set up before there were tabs: the check says which line
/// has to go, and after the script `docs/port/tabs.md` names, it says who is
/// opened by hand. What the script does to other homes: `before_tabs.rs`.
#[test]
fn a_home_from_before_the_tabs_is_refused_and_passes_once_it_is_brought_over() {
    let s = complete();
    let cut = |name: &str, line: &str| {
        let text = fs::read_to_string(s.path(name)).unwrap();
        let at = text.find(line).unwrap_or_else(|| panic!("{name}: {line}"));
        s.write(name, &text[..at]);
    };
    let uac = "config/projects/widget/roles/uac.toml";
    let by_hand = "\n# The Slayer may have a session";
    cut(uac, by_hand);
    cut("config/projects/widget/roles/pm.toml", by_hand);
    edit(&s, uac, "\nprompt = ", "\nyolo = \"opened\"\nprompt = ");

    let said = check(&s.home()).to_string();
    assert!(said.contains("Take the line `yolo` out"), "{said}");

    let script = Command::new("/bin/sh")
        .args(["-c", include_str!("../../../../scripts/before-tabs.sh")])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", s.path("person"))
        .env("MAYKR_CONFIG_DIR", s.path("config"))
        .env("MAYKR_STATE_DIR", s.path("state"))
        .output()
        .unwrap();
    assert!(script.status.success(), "{script:?}");

    let report = check(&s.home());
    assert_eq!(problems(&report), Vec::<String>::new());
    let said = report.to_string();
    let opened = "opened by hand: pm (claude), uac (claude, yolo)";
    assert!(said.contains(opened), "{said}");
}

/// Nobody sits at such a session, and nothing it does is asked: the Slayer
/// sees where that is so without a look into every role file.
#[test]
fn the_check_names_every_role_the_daemon_starts_without_checks() {
    let begins = "without checks by itself: ";
    let sentinel = "config/projects/widget/roles/sentinel.toml";
    let scratch = complete();
    edit(&scratch, sentinel, "\nyolo = [\"codex\"]\n", "\n");
    let line = line_of_widget(&scratch, begins);
    assert_eq!(line.message, format!("{begins}none"));
    assert_eq!((line.status, line.fix.as_str()), (Status::Ok, ""));

    // In force for two roles: a line to read, and nothing is wrong.
    edit(
        &scratch,
        sentinel,
        "\n[harness]\n",
        "\n[harness]\nyolo = [\"claude\"]\n",
    );
    edit(
        &scratch,
        "config/projects/widget/roles/pm.toml",
        "\n[harness]\n",
        "\n[harness]\nyolo = [\"claude\"]\n",
    );
    let line = line_of_widget(&scratch, begins);
    assert_eq!(
        line.message,
        format!("{begins}pm on claude, sentinel on claude")
    );
    assert_eq!(line.status, Status::Note);
    assert_eq!(problems(&check(&scratch.home())), [""; 0]);
}

/// The shipped file of the Sentinel lists one this maykrd cannot run yet. A
/// word that is written wrong looks the same: it can take yolo away and
/// never bring it, and somebody has to say so.
#[test]
fn a_name_in_the_list_that_is_no_harness_counts_for_nothing_and_the_check_names_it() {
    let begins = "without checks by itself: ";
    let scratch = complete();
    let line = line_of_widget(&scratch, begins);
    assert_eq!(
        line.message,
        format!(
            "{begins}none; sentinel lists codex and runs on claude; codex is no harness this \
             maykrd has: there it counts for nothing"
        )
    );
    assert_eq!(line.status, Status::Note);
    assert!(line.fix.contains("it has: claude"), "{line:?}");
    assert_eq!(problems(&check(&scratch.home())), [""; 0]);

    // Beside one that counts, it is still named, and takes nothing of it.
    let sentinel = "config/projects/widget/roles/sentinel.toml";
    edit(&scratch, sentinel, "[\"codex\"]", "[\"claud\", \"claude\"]");
    let line = line_of_widget(&scratch, begins);
    assert_eq!(
        line.message,
        format!(
            "{begins}sentinel on claude; claud is no harness this maykrd has: there it counts for \
             nothing"
        )
    );
}

/// A Sentinel on that harness runs as vega 1.0 ran it. No other shipped
/// role has a line that could bring it there, and none runs so on the
/// harness it names.
#[test]
fn of_the_shipped_roles_only_the_sentinel_runs_without_checks_by_itself_and_only_on_codex() {
    let scratch = complete();
    let widget = "widget".parse().unwrap();
    let files = files::load(&scratch.home(), &widget, &known()).unwrap();
    let alone = files.setups.iter();
    let alone: Vec<(&str, Vec<&str>)> = alone
        .map(|(role, setup)| {
            let on = setup.yolo_alone.iter().map(String::as_str).collect();
            (role.as_str(), on)
        })
        .collect();
    assert_eq!(
        alone,
        [("pm", vec![]), ("sentinel", vec!["codex"]), ("uac", vec![])]
    );
    for (role, setup) in &files.setups {
        assert_eq!(setup.harness, "claude", "{role}");
    }
}

/// A line about the harness would send the reader to a file in which
/// nothing is wrong, or say the same thing once more for every role.
#[test]
fn what_an_arena_lacks_and_a_missing_tools_toml_are_not_said_of_the_harness_too() {
    // Without a mux nobody can say which host the Arena is.
    let scratch = complete();
    let found = after(&scratch, |s| {
        edit(s, "config/arenas.toml", "mux = ", "# mux = ");
    });
    let roles: Vec<&String> = found
        .iter()
        .filter(|line| line.starts_with("project widget: "))
        .collect();
    assert_eq!(roles.len(), 3, "{found:#?}");
    for line in roles {
        assert!(line.contains("lacks a home, a work directory"), "{line}");
    }

    let scratch = complete();
    let found = after(&scratch, |s| {
        fs::remove_file(s.path("config/tools.toml")).unwrap();
    });
    one(&found, "tools.toml", "is not there");
}

#[test]
fn a_program_below_the_oldest_version_that_works_is_said_with_what_to_do() {
    let cases = [
        (
            "harness",
            "--version",
            "2.1.294 (Claude Code)",
            "2.1.295 or newer",
        ),
        (
            "harness",
            "--version",
            "something else",
            "does not say a version",
        ),
        ("git", "version", "git version 2.37.9", "2.38 or newer"),
    ];
    for (program, asked, answer, expected) in cases {
        let scratch = complete();
        let found = after(&scratch, |s| {
            fs::write(s.path(&format!("bin/{program}")), says(asked, answer)).unwrap();
        });
        one(&found, "arena ganymede", expected);
        assert!(found[0].contains("install a newer"), "{found:?}");
    }
}

/// Which app goes to a session the Slayer opens is a setting, and an app
/// that is not connected goes nowhere: both can be seen before he waits for
/// it to jump.
#[test]
fn the_check_says_which_apps_are_asked_to_show_a_session() {
    let every = "to show a session, every connected app is asked: ";
    let named = "to show a session, the apps named are asked: ";
    let both = &["laptop", "desk"][..];
    for (setting, there, status, says) in [
        ("", both, Status::Ok, format!("{every}laptop, desk")),
        ("", &[], Status::Note, format!("{every}none is connected")),
        (
            "apps = [\"laptop\"]\n",
            both,
            Status::Ok,
            format!("{named}laptop (connected); connected and not asked: desk"),
        ),
        (
            "apps = [\"laptop\", \"tablet\"]\n",
            &["laptop"],
            Status::Note,
            format!("{named}laptop (connected), tablet (not connected)"),
        ),
        (
            "apps = []\n",
            &["laptop"],
            Status::Ok,
            "to show a session, no app is asked: the setting names none; connected and not \
             asked: laptop"
                .to_owned(),
        ),
    ] {
        let scratch = complete();
        scratch.write("config/daemon.toml", setting);
        scratch.write("bin/mux", &answers(&connected(there)));

        let report = check(&scratch.home());

        let lines = report.about("arena ganymede");
        let about = |line: &&&Finding| line.message.starts_with("to show a session");
        let found: Vec<_> = lines.iter().filter(about).collect();
        assert_eq!(found.len(), 1, "{setting}: {report}");
        assert_eq!(found[0].message, says);
        assert_eq!(found[0].status, status, "{setting}: {report}");
        // Whoever reads that nothing would be shown reads what to do.
        assert_eq!(found[0].fix.is_empty(), status == Status::Ok, "{report}");
        assert_eq!(problems(&report), [""; 0], "{setting}");
    }
}

/// The daemon does not start with it, so it is said of its file, once and
/// before it is started.
#[test]
fn a_name_the_mux_does_not_take_is_a_fault_of_the_daemons_own_file() {
    for (text, says) in [
        (
            "apps = [\"laptop\", \" \"]\n",
            "the label of an app is empty",
        ),
        ("apps = [\"lap\\u0007top\"]\n", "a control character"),
        ("namespace = \"Not One\"\n", "the namespace"),
    ] {
        let scratch = complete();
        let found = after(&scratch, |s| {
            s.write("config/daemon.toml", text);
        });
        one(&found, "daemon.toml", says);

        let refused = maykrd::compose::compose(&scratch.home());
        let refused = refused.err().expect("a daemon with such a name");
        assert!(refused.contains(says), "{text}: {refused}");
    }
}

/// As on another host: the daemon starts no server of a mux, and only its
/// log would tell why no session starts. A server that answers and will not
/// list what it has stops them as well, for another reason.
#[test]
fn the_check_says_when_the_mux_of_this_host_does_not_answer_or_does_not_list() {
    let stray =
        "{\"sessions\":{},\"strays\":[{\"label\":\"maykr@notes\",\"block_id\":\"block:7\"}]}";
    for (tool, says) in [
        (
            "#!/bin/sh\necho 'no server is running' >&2\nexit 4\n".to_owned(),
            [
                "its mux does not answer",
                "no server is running",
                "the daemon starts none",
            ],
        ),
        (
            answers(stray),
            [
                "its mux does not list its sessions",
                "maykr@notes",
                "block:7",
            ],
        ),
    ] {
        let scratch = complete();
        let found = after(&scratch, |s| {
            s.write("bin/mux", &tool);
        });
        one(&found, "arena ganymede", says[0]);
        for part in says {
            assert!(found[0].contains(part), "{found:#?}");
        }
    }
}

/// The HUD the daemon keeps on its host. The mux's tool is a stand-in that
/// gives one answer to every question.
#[test]
fn the_check_says_how_the_standing_hud_stands_and_what_to_close() {
    let taken = "{\"sessions\":{},\"clients\":[],\"beside\":[{\"label\":\"zsh\",\"block_id\":\"block:7\",\"session\":\"hud\",\"session_id\":\"session:3\"}]}";
    let silent = "#!/bin/sh\necho 'no server is running' >&2\nexit 4\n".to_owned();
    for (tool, setting, status, says) in [
        (
            answers(&connected(&["laptop"])),
            "",
            Status::Note,
            vec!["it is not there"],
        ),
        (
            answers(taken),
            "",
            Status::Wrong,
            vec!["a HUD runs in its place", "zsh", "block:7"],
        ),
        (
            silent,
            "",
            Status::Note,
            vec!["cannot be told", "no server is running"],
        ),
        (
            answers(taken),
            "hud = false\n",
            Status::Ok,
            vec!["switched off"],
        ),
        (
            answers(taken),
            "namespace = \"a-name-of-thirty-two-characters1\"\n",
            Status::Wrong,
            vec!["too long"],
        ),
    ] {
        let scratch = complete();
        scratch.write("bin/mux", &tool);
        scratch.write("config/daemon.toml", setting);
        let hud = scratch.program("maykr-hud").display().to_string();
        edit(
            &scratch,
            "config/tools.toml",
            "proof =",
            &format!("hud = \"{hud}\"\nproof ="),
        );
        let report = check(&scratch.home());
        let found = report.about("standing hud");
        assert_eq!(found.len(), 1, "{report}");
        assert_eq!(found[0].status, status, "{report}");
        for part in says {
            assert!(found[0].message.contains(part), "{part}: {report}");
        }
        assert_eq!(found[0].fix.is_empty(), status == Status::Ok, "{report}");
    }
}

/// The way out the check names for a namespace that leaves no room.
#[test]
fn a_daemon_that_keeps_no_hud_does_not_complain_that_it_cannot() {
    let scratch = complete();
    let long = "namespace = \"a-name-of-thirty-two-characters1\"\n";
    for (off, notes) in [("", 1), ("hud = false\n", 0)] {
        scratch.write("config/daemon.toml", &format!("{off}{long}"));
        let composed = maykrd::compose::compose(&scratch.home()).expect("a daemon");
        let about = |note: &&String| note.contains("no HUD stands");
        assert_eq!(composed.notes.iter().filter(about).count(), notes, "{off}");
    }
}

/// An installation without the HUD: the rest of the daemon does its work.
#[test]
fn a_hud_that_is_not_installed_beside_the_daemon_is_a_note() {
    let scratch = complete();
    let report = check(&scratch.home());
    let found = report.about("standing hud");
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0].status, Status::Note, "{report}");
    assert!(
        found[0].message.contains("maykr-hud is not there"),
        "{report}"
    );
}

#[test]
fn what_would_be_placed_elsewhere_is_looked_at_before_anybody_needs_it() {
    let with = |table: &str| {
        let scratch = complete();
        scratch.write("releases/maykr.tar.gz", "an archive");
        let from = scratch.path("releases").display().to_string();
        let tools = scratch.path("config/tools.toml");
        let text = fs::read_to_string(&tools).unwrap();
        fs::write(tools, format!("{text}\n{}", table.replace("FROM", &from))).unwrap();
        check(&scratch.home())
    };
    let table = |name: &str, file: &str, sum: &str| {
        format!(
            "[release.{name}]\nversion = \"1.0.0\"\nfrom = \"FROM\"\n[release.{name}.files]\nlinux-x64 = {{ file = \"{file}\", sha256 = \"{sum}\" }}\n"
        )
    };
    // sha256 of "an archive".
    let right = "9e691d5adacf0e102f203100842ffaba4e2a7dfe3dbd536827d3c0db8c7e88f1";
    let report = with(&table("maykr", "maykr.tar.gz", right));
    assert_eq!(problems(&report), Vec::<String>::new());
    assert!(
        report.about("release maykr")[0]
            .message
            .contains("linux-x64")
    );
    let wrong = "0".repeat(64);
    one(
        &problems(&with(&table("maykr", "maykr.tar.gz", &wrong))),
        "release maykr",
        "checksum",
    );
    one(
        &problems(&with(&table("maykr", "other.tar.gz", right))),
        "release maykr",
        "cannot be read",
    );
    one(
        &problems(&with(&table("rocket", "maykr.tar.gz", right))),
        "release rocket",
        "no tool",
    );
}

/// Copies the files of a directory, and those of the directories in it.
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let file = entry.unwrap().path();
        let to = to.join(file.file_name().unwrap());
        if file.is_dir() {
            copy_dir(&file, &to);
        } else {
            fs::copy(&file, to).unwrap();
        }
    }
}

/// A layer that is such a link would be passed over, and with it what it
/// keeps out. So whoever reads it is refused: at the next start of the
/// daemon a whole Project has no sessions, and with the global layer every
/// Project of that harness. The check says which link it is.
#[test]
fn a_layer_that_is_a_link_leading_nowhere_is_named_and_stops_the_projects_that_read_it() {
    let scratch = complete();
    let projects = scratch.path("config/projects");
    copy_dir(&projects.join("widget"), &projects.join("other"));
    assert_eq!(problems(&check(&scratch.home())), [""; 0]);
    for (link, stopped) in [
        (
            "projects/widget/harness/claude.toml",
            vec!["project widget"],
        ),
        (
            "projects/widget/harness/claude/uac.toml",
            vec!["project widget"],
        ),
        // Nobody reads it: there is no such role.
        ("projects/widget/harness/claude/nobody.toml", vec![]),
        (
            "harness/claude.toml",
            vec!["harness/claude.toml", "project other", "project widget"],
        ),
    ] {
        let link = scratch.path("config").join(link);
        let was = fs::read(&link).ok();
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&link);
        symlink("nowhere", &link).unwrap();

        let Report(all) = check(&scratch.home());

        let wrong = all.iter().filter(|line| line.status == Status::Wrong);
        let wrong: Vec<&Finding> = wrong.collect();
        let names: Vec<&str> = wrong.iter().map(|line| line.name.as_str()).collect();
        assert_eq!(names, stopped, "{link:?}");
        for line in wrong {
            let named = line.message.contains(&link.display().to_string());
            assert!(named && line.message.contains("leads nowhere"), "{line:?}");
        }
        fs::remove_file(&link).unwrap();
        if let Some(was) = was {
            fs::write(&link, was).unwrap();
        }
    }
    assert_eq!(problems(&check(&scratch.home())), [""; 0]);
}

#[test]
fn init_writes_the_shipped_files_once_and_never_over_what_is_there() {
    let scratch = Scratch::new();
    let home = scratch.home();
    let widget = "widget".parse().unwrap();
    let first = init(&home, None).unwrap();
    assert_eq!(first.len(), 2);
    assert!(first[0].starts_with("written") && first[0].ends_with("harness/claude.toml"));
    assert!(first[1].starts_with("written") && first[1].ends_with("config/guard.toml"));
    let guard = fs::read_to_string(scratch.path("config/guard.toml")).unwrap();
    assert_eq!(guard, maykr_guard_dcg::SHIPPED);
    // The Slayer changes the file; a second init leaves it alone.
    let profile = scratch.path("config/harness/claude.toml");
    fs::write(&profile, "# mine\n").unwrap();
    let second = init(&home, Some(&widget)).unwrap();
    assert!(second[0].starts_with("kept"), "{second:?}");
    assert_eq!(fs::read_to_string(&profile).unwrap(), "# mine\n");
    assert_eq!(
        second
            .iter()
            .filter(|line| line.starts_with("written"))
            .count(),
        3
    );
    for role in ["pm", "sentinel", "uac"] {
        assert!(
            scratch
                .path(&format!("config/projects/widget/roles/{role}.toml"))
                .is_file()
        );
    }
    let third = init(&home, Some(&widget)).unwrap();
    assert!(
        third.iter().all(|line| line.starts_with("kept")),
        "{third:?}"
    );
    // Nothing of the state tree is touched by it.
    assert!(!scratch.path("state").exists());
}

/// Copies an empty directory, or fails.
struct Copying(bool);

impl Copies for Copying {
    fn projects(&self) -> Result<Vec<maykr_core::ProjectKey>, String> {
        Ok(Vec::new())
    }

    fn copy(&mut self, _: &maykr_core::ProjectKey, to: &Path) -> Result<(), String> {
        if !self.0 {
            return Err("the copy does not restore".to_owned());
        }
        fs::create_dir_all(to).map_err(|error| error.to_string())
    }
}

#[test]
fn the_check_says_when_the_last_good_backup_was_made_and_shipped_and_what_is_wrong_with_it() {
    let scratch = complete();
    let home = scratch.home();
    fs::create_dir_all(home.state().join("projects/widget/beads")).unwrap();
    let mount = scratch.path("mount");
    let config = format!("[backup]\nevery = 3600\nto = \"dir:{}\"\n", mount.display());
    scratch.write("config/daemon.toml", &config);
    let at = |seconds: u64| Timestamp::from_unix_millis(1_798_000_000_000 + seconds * 1000);
    let line = |now: Timestamp| -> (Status, String) {
        let report = check_at(&home, now);
        let found = report.about("backup widget");
        assert_eq!(found.len(), 1, "{report}");
        (found[0].status, found[0].message.clone())
    };

    // Nobody mounted and marked the target yet, and nothing was made.
    let report = check_at(&home, at(0));
    let target = report.about("backups");
    assert_eq!(target[0].status, Status::Wrong);
    assert!(target[0].message.contains(TARGET_MARK), "{report}");
    assert!(target[0].fix.contains("mount it"), "{report}");
    assert_eq!(line(at(0)).0, Status::Note);
    assert!(line(at(0)).1.contains("made never and shipped never"));

    // Made, and shipped a minute later.
    let keep = |well: bool, now: Timestamp| {
        let plan = Plan {
            every: std::time::Duration::from_secs(3600),
            keep: 3,
        };
        let target = Inline::new(Box::new(DirShipping::new(&mount)));
        let mut backups = Backups::new(home.state().join("backups"), plan, Box::new(Copying(well)))
            .shipping(Box::new(target));
        while backups.turn(now, &["widget".parse().unwrap()]).is_some() {}
    };
    keep(true, at(0));
    let (status, message) = line(at(10));
    assert_eq!(status, Status::Wrong, "it did not arrive: {message}");
    assert!(message.contains("made 2026-12-23T04:26:40Z and shipped never"));
    fs::create_dir_all(&mount).unwrap();
    fs::write(mount.join(TARGET_MARK), "").unwrap();
    keep(true, at(60));
    let (status, message) = line(at(70));
    assert_eq!(status, Status::Ok, "{message}");
    assert!(
        message.contains("made 2026-12-23T04:26:40Z and shipped 2026-12-23T04:27:40Z"),
        "{message}"
    );
    let report = check_at(&home, at(70));
    assert_eq!(problems(&report), Vec::<String>::new());

    // The daemon does not run any more: two rounds were missed.
    assert_eq!(line(at(7000)).0, Status::Ok);
    assert_eq!(line(at(7300)).0, Status::Wrong);
    // It runs, and no copy restores: the last good one is still named.
    keep(false, at(7300));
    let (status, message) = line(at(7301));
    assert_eq!(status, Status::Wrong);
    assert!(message.contains("made 2026-12-23T04:26:40Z"), "{message}");
    assert!(message.contains("does not restore"), "{message}");

    // Without a target that is said, and is no fault.
    scratch.write("config/daemon.toml", "[backup]\nevery = 3600\n");
    let report = check_at(&home, at(70));
    let backups = report.about("backups");
    assert_eq!(backups[0].status, Status::Note);
    assert!(backups[0].message.contains("stay on this host"));
}

/// A courier that is still under way: it never says what came of its job.
#[derive(Debug)]
struct UnderWay;

impl Carry for UnderWay {
    fn target(&self) -> String {
        "a slow target".to_owned()
    }

    fn start(&mut self, _: Job) {}

    fn done(&mut self, _: std::time::Duration) -> Option<Done> {
        None
    }
}

/// The first copy takes its time to the target. Until it is there nothing is
/// wrong, unless it is late.
#[test]
fn a_first_backup_that_is_on_its_way_to_the_target_is_no_fault_until_it_is_late() {
    let scratch = complete();
    let home = scratch.home();
    fs::create_dir_all(home.state().join("projects/widget/beads")).unwrap();
    let mount = scratch.path("mount");
    fs::create_dir_all(&mount).unwrap();
    fs::write(mount.join(TARGET_MARK), "").unwrap();
    let config = format!("[backup]\nevery = 3600\nto = \"dir:{}\"\n", mount.display());
    scratch.write("config/daemon.toml", &config);
    let at = |seconds: u64| Timestamp::from_unix_millis(1_798_000_000_000 + seconds * 1000);
    let plan = Plan {
        every: std::time::Duration::from_secs(3600),
        keep: 3,
    };
    let mut backups = Backups::new(home.state().join("backups"), plan, Box::new(Copying(true)))
        .shipping(Box::new(UnderWay));
    backups.turn(at(0), &["widget".parse().unwrap()]);

    let line = |now: Timestamp| {
        let report = check_at(&home, now);
        let found = report.about("backup widget");
        assert_eq!(found.len(), 1, "{report}");
        (found[0].status, found[0].message.clone())
    };
    let (status, message) = line(at(10));
    assert_eq!(status, Status::Note, "{message}");
    assert!(message.contains("on its way"), "{message}");
    assert!(!message.contains("never"), "{message}");
    let (status, message) = line(at(7300));
    assert_eq!(status, Status::Wrong, "{message}");
    assert!(message.contains("shipped never"), "{message}");
}

/// The daemon that starts looks at a change of the store tool the last one
/// died in before it opens a store.
#[test]
fn a_daemon_that_starts_puts_the_stores_back_when_the_new_tool_was_not_taken_into_use() {
    let scratch = complete();
    let home = scratch.home();
    let place = home.state().join("projects/widget");
    for (dir, holds) in [("beads", "the new form"), ("beads.before", "as it was")] {
        fs::create_dir_all(place.join(dir)).unwrap();
        fs::write(place.join(dir).join("work"), holds).unwrap();
    }
    let mark = home.state().join("projects/.switch.json");
    fs::write(&mark, r#"{"to":"9.9.9","projects":["widget"]}"#).unwrap();

    let composed = maykrd::compose::compose(&home).expect("a daemon");

    let held = fs::read_to_string(place.join("beads/work")).unwrap();
    assert_eq!(held, "as it was");
    assert!(!place.join("beads.before").exists() && !mark.exists());
    let said = |note: &&String| note.contains("9.9.9") && note.contains("did not come to its end");
    assert_eq!(
        composed.notes.iter().filter(said).count(),
        1,
        "{:?}",
        composed.notes
    );
    // And it waits to be told to the Slayer.
    let record = fs::read_to_string(home.state().join("backups/record.json")).unwrap();
    assert!(record.contains("9.9.9"), "{record}");
}

/// What the Slayer declares of a Project, complete.
fn declared() -> Declaration {
    Declaration {
        remote: "https://forge.example/acme/gadget.git".to_owned(),
        base: Some("trunk".to_owned()),
        repository: Some("forge.example/acme/gadget".parse().unwrap()),
        check: ["/bin/sh", "-c", "make \"check\" C:\\tmp"]
            .map(str::to_owned)
            .into(),
        time_limit: 600,
    }
}

/// The files a declaration is for, by their names in the Project.
const DECLARED: [&str; 6] = [
    "forge.toml",
    "gate.toml",
    "limits.toml",
    "roles/pm.toml",
    "roles/sentinel.toml",
    "roles/uac.toml",
];

#[test]
fn what_is_declared_of_a_project_is_read_back_as_it_was_declared_and_nothing_is_wrong_with_it() {
    let scratch = complete();
    let home = scratch.home();
    let project: ProjectKey = "gadget".parse().unwrap();
    let path = [PathBuf::from("/opt/tools/bin"), PathBuf::from("/usr/bin")];
    let env = check_env(&path, Some(Path::new("/home/agent")));

    let placed = declare(&home, &project, &declared(), &env).unwrap();

    let names: Vec<&str> = placed.iter().map(|placed| placed.file.as_str()).collect();
    assert_eq!(names, DECLARED);
    assert!(placed.iter().all(|placed| placed.written), "{placed:?}");
    let forge = evidence::forge(&home, &project).unwrap();
    assert_eq!(forge.remote, declared().remote);
    assert_eq!(forge.base, "trunk");
    assert_eq!(forge.repository, declared().repository);
    let gate = evidence::gate(&home, &project).unwrap();
    assert_eq!(gate.command, declared().check);
    assert_eq!(gate.time_limit.as_secs(), 600);
    // The check finds its programs where the sessions find theirs, and
    // has the home of the daemon's user: its whole environment.
    let given: Vec<(&str, &str)> = gate
        .env
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let whole = [("HOME", "/home/agent"), ("PATH", "/opt/tools/bin:/usr/bin")];
    assert_eq!(given, whole);
    // What is not known is left out, and nothing stands in for it.
    assert_eq!(check_env(&[], None), []);
    assert_eq!(
        check_env(&path[1..], None),
        [("PATH", "/usr/bin".to_owned())]
    );
    // The limits and the roles are the shipped ones.
    let files = files::load(&home, &project, &known()).unwrap();
    assert_eq!(files.config.cap, 2);
    let roles: Vec<&str> = files.setups.keys().map(|role| role.as_str()).collect();
    assert_eq!(roles, ["pm", "sentinel", "uac"]);
    let report = check(&home);
    assert_eq!(problems(&report), Vec::<String>::new(), "{report}");

    // The author stands there to be filled in, in the place it is read from.
    assert_eq!(forge.author, None);
    let path = scratch.path("config/projects/gadget/forge.toml");
    let filled = (fs::read_to_string(&path).unwrap())
        .replace("# [author]", "[author]")
        .replace("# name = \"\"", "name = \"Gadget Factory\"")
        .replace("# email = \"\"", "email = \"gadget@example.invalid\"");
    fs::write(&path, filled).unwrap();
    let author = evidence::forge(&home, &project).unwrap().author;
    assert_eq!(author.expect("an author").name, "Gadget Factory");
}

#[test]
fn a_declaration_writes_no_file_that_is_there_and_names_no_main_line_it_was_not_given() {
    let scratch = complete();
    let home = scratch.home();
    let project: ProjectKey = "gadget".parse().unwrap();
    // A hand wrote the gate before.
    let by_hand = "command = [\"/bin/true\"]\ntime_limit = 5\n";
    scratch.write("config/projects/gadget/gate.toml", by_hand);
    let bare = Declaration {
        base: None,
        repository: None,
        ..declared()
    };

    let placed = declare(&home, &project, &bare, &[]).unwrap();

    let kept: Vec<&str> = placed
        .iter()
        .filter(|placed| !placed.written)
        .map(|placed| placed.file.as_str())
        .collect();
    assert_eq!(kept, ["gate.toml"]);
    let gate = scratch.path("config/projects/gadget/gate.toml");
    assert_eq!(fs::read_to_string(gate).unwrap(), by_hand);
    let forge = evidence::forge(&home, &project).unwrap();
    assert_eq!((forge.base.as_str(), forge.repository), ("main", None));

    // Declared again with other words: every file is kept as it is.
    let before = listing(&scratch.path("config/projects/gadget"));
    let again = declare(&home, &project, &declared(), &[]).unwrap();
    assert!(again.iter().all(|placed| !placed.written), "{again:?}");
    assert_eq!(listing(&scratch.path("config/projects/gadget")), before);
    assert_eq!(evidence::forge(&home, &project).unwrap().base, "main");
}

/// Whoever comes by the socket in the daemon's home and holds no token.
fn by_the_socket() -> Credentials {
    Credentials {
        from: CameFrom::Socket,
        ..Credentials::none()
    }
}

/// A declaration that comes in as a request is written into the home the
/// daemon was made from, where the sessions' programs are found.
#[test]
fn the_daemon_writes_a_declared_project_into_its_own_configuration() {
    let scratch = complete();
    scratch.write("config/daemon.toml", "trust = \"none\"\n");
    let home = scratch.home();
    let mut composed = maykrd::compose::compose(&home).expect("a daemon");
    let project: ProjectKey = "gadget".parse().unwrap();
    let request = Request::new(Verb::ProjectDeclare {
        project: project.clone(),
        declaration: declared(),
        backlog: None,
        part: maykr_api::Part::All,
    });
    let now = Timestamp::from_unix_millis(1_798_000_000_000);

    let answer = composed.daemon.answer(&request, &by_the_socket(), now);

    // The stand-in for the work store makes none: the Project cannot be
    // added, the answer says why, and what was declared is taken back.
    let Response::Refused(error) = &answer.response else {
        panic!("added without a work store: {answer:?}");
    };
    assert_eq!(error.code, ErrorCode::Unavailable, "{error:?}");
    assert!(!scratch.path("config/projects/gadget").exists());

    // A file a hand wrote stays, and so does its directory. The gate that
    // was written beside it found the sessions' programs, and is gone.
    let by_hand = "remote = \"https://forge.example/acme/by-hand.git\"\n";
    let forge = scratch.write("config/projects/gadget/forge.toml", by_hand);
    let again = composed.daemon.answer(&request, &by_the_socket(), now);
    assert!(matches!(again.response, Response::Refused(_)), "{again:?}");
    assert_eq!(fs::read_to_string(forge).unwrap(), by_hand);
    assert_eq!(listing(&scratch.path("config/projects/gadget")).len(), 1);
}

/// What the daemon's own file says of the login reaches the API the
/// daemon is made with.
#[test]
fn a_daemon_takes_a_call_without_a_token_for_the_slayer_only_when_its_file_says_so() {
    let ask = |scratch: &Scratch, who: &Credentials| {
        let mut composed = maykrd::compose::compose(&scratch.home()).expect("a daemon");
        let request = Request::new(Verb::ProjectList {});
        let now = Timestamp::from_unix_millis(1_798_000_000_000);
        let answer = composed.daemon.answer(&request, who, now);
        (answer.response, composed.notes)
    };
    let said = |note: &&String| note.contains("trust = \"none\"");
    let refused = |response: Response| {
        let Response::Refused(error) = response else {
            panic!("answered without a login: {response:?}");
        };
        assert_eq!(error.code, ErrorCode::NoToken);
    };

    let scratch = complete();
    let (response, notes) = ask(&scratch, &by_the_socket());
    refused(response);
    assert!(!notes.iter().any(|note| said(&note)), "{notes:?}");

    // An address to listen on may stand beside it: it opens nothing.
    let scratch = complete();
    let file = "trust = \"none\"\nlisten = \"127.0.0.1:7411\"\n";
    scratch.write("config/daemon.toml", file);
    let (response, notes) = ask(&scratch, &by_the_socket());
    assert!(
        matches!(response, Response::Done(Reply::Projects { .. })),
        "{response:?}"
    );
    let over_the_network = Credentials::none();
    refused(ask(&scratch, &over_the_network).0);
    // Whoever starts the daemon is told both.
    let told: Vec<&String> = notes.iter().filter(said).collect();
    assert_eq!(told.len(), 1, "{notes:?}");
    for what in ["by its socket", "over the network"] {
        assert!(told[0].contains(what), "{told:?}");
    }
}

/// A key for the tool `catalog`, for the Slayer alone.
const BOOKS: &str = "[secrets.books]\nenv = \"BOOKS\"\nfor = [\"catalog\"]\n";

#[test]
fn a_secret_without_a_value_is_a_note_that_says_how_to_set_it_and_no_value_is_opened() {
    let scratch = complete();
    let home = scratch.home();
    let rare = BOOKS.replace("books", "rare").replace("BOOKS", "RARE");
    scratch.write("config/secrets.toml", &format!("{BOOKS}\n{rare}"));
    let mut secrets = FileSecrets::open(&home).unwrap();
    let now = Timestamp::from_unix_millis(1_798_000_000_000);
    let books = "books".parse().unwrap();
    secrets.set(&books, &Secret::new(MARK), now).unwrap();
    // Neither the key nor the value can be read any more, and nobody asks.
    for held in ["key", "books.sealed"] {
        let held = scratch.path(&format!("state/secrets/{held}"));
        fs::set_permissions(held, fs::Permissions::from_mode(0o000)).unwrap();
    }
    let before = listing(&scratch.0);

    let report = check(&home);

    assert_eq!(listing(&scratch.0), before);
    assert_eq!(problems(&report), Vec::<String>::new(), "{report}");
    let file = report.about("secrets.toml");
    assert_eq!((file.len(), file[0].status), (1, Status::Ok));
    assert_eq!(file[0].message, "2 secrets are declared");
    assert!(report.about("secret books").is_empty(), "{report}");
    let rare = report.about("secret rare");
    assert_eq!((rare.len(), rare[0].status), (1, Status::Note));
    assert!(rare[0].message.contains("no value"), "{report}");
    let way = "<password manager> | maykr secret set rare";
    assert!(rare[0].fix.ends_with(way), "{report}");
    assert!(!format!("{report}\n{report:?}").contains(MARK));
}

#[test]
fn a_secret_for_an_arena_nobody_declared_is_wrong() {
    let scratch = complete();
    let arenas = maykr_daemon::arenas::load(&scratch.home());
    let here = arenas.unwrap().unwrap().list()[0].name.clone();
    let file = format!("{BOOKS}arenas = [\"{here}\", \"nowhere\"]\n");
    let found = after(&scratch, |s| {
        s.write("config/secrets.toml", &file);
    });
    // The one that is there is not named.
    one(&found, "secret books", "the arena nowhere");
    // The file is in order, and what it declares is counted as it is said.
    let report = check(&scratch.home());
    let file = report.about("secrets.toml");
    assert_eq!((file.len(), file[0].status), (1, Status::Ok));
    assert_eq!(file[0].message, "1 secret is declared");
}

#[test]
fn a_secrets_file_that_is_refused_stops_the_daemon_and_is_not_repeated() {
    let scratch = complete();
    let pasted = format!("{BOOKS}value = \"{MARK}\"\n");
    let found = after(&scratch, |s| {
        s.write("config/secrets.toml", &pasted);
    });
    one(&found, "secrets.toml", "line 4");
    let refused = maykrd::compose::compose(&scratch.home());
    let refused = refused.err().expect("no daemon");
    assert!(refused.contains("secrets.toml"), "{refused}");
    assert!(!refused.contains(MARK) && !found[0].contains(MARK));
}

/// What the daemon is made with: the secrets of its own home.
#[test]
fn a_daemon_gives_the_secrets_its_home_declares_and_says_so_when_there_are_none() {
    let scratch = complete();
    scratch.write("config/daemon.toml", "trust = \"none\"\n");
    let home = scratch.home();
    let said = |notes: &[String]| {
        let said = notes.iter().filter(|note| note.contains("secrets.toml"));
        said.count()
    };
    let composed = maykrd::compose::compose(&home).expect("a daemon");
    assert_eq!(said(&composed.notes), 1, "{:?}", composed.notes);

    scratch.write("config/secrets.toml", BOOKS);
    let mut composed = maykrd::compose::compose(&home).expect("a daemon");
    assert_eq!(said(&composed.notes), 0, "{:?}", composed.notes);
    let now = Timestamp::from_unix_millis(1_798_000_000_000);
    let mut ask = |verb: Verb| {
        let request = Request::new(verb);
        let answer = composed.daemon.answer(&request, &by_the_socket(), now);
        answer.response.into_result().expect("done")
    };
    ask(Verb::SecretSet {
        name: "books".parse().unwrap(),
        value: SecretValue::new(MARK),
    });
    let given = ask(Verb::SecretEnv {
        purpose: "catalog".parse().unwrap(),
    });
    let env = [("BOOKS".parse().unwrap(), SecretValue::new(MARK))].into();
    let elsewhere = Vec::new();
    assert_eq!(given, Reply::SecretEnv { env, elsewhere });
    // In the state tree it is sealed, and for the daemon alone.
    let sealed = scratch.path("state/secrets/books.sealed");
    assert!(!fs::read_to_string(&sealed).unwrap().contains(MARK));
    let mode = fs::metadata(&sealed).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn drift_shows_what_the_users_files_hold_against_the_profile_and_writes_nothing() {
    let scratch = complete();
    let home = scratch.home();
    // The harness was never set up for this user: said, not "no drift".
    let found = drift(&home, None).unwrap();
    assert!(!found.whole());
    assert!(found.to_string().contains("not been set up"), "{found}");

    scratch.write(
        "arena/home/.claude/settings.json",
        "{\"autoMemoryEnabled\": \"by hand\", \"apiKeyHelper\": \"MARK-1\", \"mine\": \"MARK-2\"}\n",
    );
    let before = listing(&scratch.0);
    let found = drift(&home, Some(&"ganymede".parse().unwrap())).unwrap();
    assert!(found.whole());
    let text = found.to_string();
    assert!(text.starts_with("drift["), "{text}");
    assert!(text.contains(",mine\n"), "{text}");
    assert!(!text.contains("MARK"), "{text}");
    assert_eq!(listing(&scratch.0), before);

    assert!(drift(&home, Some(&"triton".parse().unwrap())).is_err());
    fs::remove_file(scratch.path("config/harness/claude.toml")).unwrap();
    let none = drift(&home, None).unwrap_err();
    assert!(none.contains("maykrd init"), "{none}");
}
