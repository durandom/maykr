//! `scripts/before-tabs.sh` over throwaway homes: what a home was set up with
//! before there were tabs is brought over, and nothing else of it is touched.
//! The rehearsal runs the same script before a real daemon.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::harness_config::{Profile, Table};
use maykr_daemon::Home;
use maykr_daemon::files::{self, DEFAULT_ROLES, OpenByHand};
use maykr_daemon::process::Lock;
use maykrd::rest::known;

const SCRIPT: &str = include_str!("../../../../scripts/before-tabs.sh");
const PROFILE: &str = include_str!("../../harness-claude/profile.toml");

/// What stood in the shipped role file of the UAC, as it was shipped.
const OLD_YOLO: &str = "\
# A session of the UAC that the Slayer opens (`maykr seat open`) runs with the checks of
# its harness off: it can do whatever the account it runs in can. With \"never\", or without
# the line, it asks the Slayer instead. A session the daemon starts by itself never runs so.
yolo = \"opened\"
";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// The role file maykr ships now, without its table `[open]`.
fn shipped(role: &str) -> String {
    let file = DEFAULT_ROLES.iter().find(|(name, _)| *name == role);
    let text = file.expect("a shipped role").1;
    let end = text.find("\n# The Slayer may have a session");
    text[..end.unwrap_or(text.len())].to_owned()
}

/// The one of the UAC as it was before, with these lines above its prompt.
fn uac(lines: &str) -> String {
    // As whom it acts at the forge came later, and only it may say so.
    let text = shipped("uac").replacen("acts_as = \"slayer\"\n", "", 1);
    text.replacen("\nprompt = ", &format!("{lines}\nprompt = "), 1)
}

/// The configuration of the harness as it was before.
fn profile() -> String {
    let end = PROFILE.find("\n# The model each tier stands for").unwrap();
    let lines = PROFILE[..end].lines();
    let lines = lines.filter(|line| !line.starts_with("statusLine"));
    lines.map(|line| format!("{line}\n")).collect()
}

/// A home of before, removed when the value goes. Its path has a blank.
struct Old(PathBuf);

impl Drop for Old {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Old {
    /// One with the Project `widget` and the shipped files of before.
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = format!("maykrd before tabs {}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        fs::create_dir_all(&dir).unwrap();
        let old = Self(fs::canonicalize(dir).unwrap());
        old.write("config/harness/claude.toml", &profile());
        let arena = "[[arena]]\nname = \"here\"\ncapabilities = [\"build\"]\n";
        old.write("config/arenas.toml", arena);
        old.project("widget", &uac(OLD_YOLO));
        old
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn project(&self, name: &str, uac: &str) {
        let dir = format!("config/projects/{name}");
        self.write(&format!("{dir}/limits.toml"), files::DEFAULT_LIMITS);
        self.write(&format!("{dir}/roles/uac.toml"), uac);
        for role in ["pm", "sentinel"] {
            // The list of harnesses came with the tabs.
            let text = shipped(role).replace("yolo = [\"codex\"]\n", "");
            self.write(&format!("{dir}/roles/{role}.toml"), &text);
        }
        self.write(&format!("state/projects/{name}/sessions/7-x/token"), "x");
        self.write(&format!("state/projects/{name}/ledger.json"), "{}");
    }

    /// The script as a person runs it, with these tools before the system's.
    fn script(&self, tools: &str) -> Command {
        let mut script = Command::new("/bin/sh");
        script
            .args(["-c", SCRIPT])
            .env_clear()
            .env("PATH", format!("{tools}/usr/bin:/bin"))
            .env("HOME", self.path("person"))
            .env("MAYKR_CONFIG_DIR", self.path("config"))
            .env("MAYKR_STATE_DIR", self.path("state"));
        script
    }

    fn run(&self) -> Output {
        self.script("").output().unwrap()
    }

    /// Runs it, and gives what it said. It must end well.
    fn brought_over(&self) -> String {
        let out = self.run();
        let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        assert!(out.status.success(), "{said}");
        said
    }

    /// Every file of the home, with what is in it.
    fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn below(dir: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                match entry.path() {
                    path if path.is_dir() => below(&path, found),
                    path => {
                        let bytes = fs::read(&path).unwrap_or_default();
                        found.insert(path, bytes);
                    }
                }
            }
        }
        let mut found = BTreeMap::new();
        below(&self.0, &mut found);
        found
    }

    /// What the daemon reads: whether each role can be opened, and how.
    fn opens(&self, project: &str) -> BTreeMap<String, bool> {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        let home = Home::from_env(var).unwrap();
        let read = files::load(&home, &project.parse().unwrap(), &known());
        let read = read.unwrap_or_else(|refused| panic!("{refused}"));
        let open = read.setups.into_iter().filter_map(|(role, setup)| {
            let OpenByHand { yolo, .. } = setup.open?;
            Some((role.to_string(), yolo))
        });
        open.collect()
    }
}

fn opens(roles: &[(&str, bool)]) -> BTreeMap<String, bool> {
    let roles = roles.iter().map(|(role, yolo)| ((*role).to_owned(), *yolo));
    roles.collect()
}

const UAC: &str = "config/projects/widget/roles/uac.toml";
const PM: &str = "config/projects/widget/roles/pm.toml";
const CLAUDE: &str = "config/harness/claude.toml";

#[test]
fn a_home_of_before_is_read_by_the_daemon_afterwards_and_a_second_run_changes_nothing() {
    let old = Old::new();
    old.project("gadget", &uac("yolo = \"never\"\n"));
    let said = old.brought_over();
    assert_eq!(old.opens("widget"), opens(&[("pm", false), ("uac", true)]));
    assert_eq!(old.opens("gadget"), opens(&[("pm", false), ("uac", false)]));
    // It says what became of each, and from what.
    assert!(
        said.contains("widget/roles/uac.toml: [open] yolo = true, was: yolo = \"opened\""),
        "{said}"
    );
    assert!(
        said.contains("gadget/roles/uac.toml: [open] yolo = false, was: yolo = \"never\""),
        "{said}"
    );
    // The comment that was shipped above the old line goes with it.
    assert!(!old.read(UAC).contains("seat open"), "{}", old.read(UAC));
    let claude = Profile::parse(&old.read(CLAUDE)).unwrap();
    assert_eq!(claude, Profile::parse(PROFILE).unwrap());
    assert!(!old.path("state/projects/widget/sessions").exists());
    assert!(old.path("state/projects/widget/ledger.json").exists());

    // A session the new daemon has by then stays, too.
    old.write("state/projects/widget/sessions/8-new/token", "x");
    let after = old.all();
    let again = old.run();
    assert!(!again.status.success());
    let said = String::from_utf8_lossy(&again.stderr);
    assert!(said.contains("it ran already"), "{said}");
    assert_eq!(old.all(), after);
}

#[test]
fn without_the_old_line_the_uac_is_proposed_as_maykr_ships_it_and_the_script_says_so() {
    let old = Old::new();
    old.write(UAC, &uac(""));
    let said = old.brought_over();
    assert_eq!(old.opens("widget"), opens(&[("pm", false), ("uac", true)]));
    assert!(
        said.contains("[open] yolo = true, was: no line yolo"),
        "{said}"
    );
}

#[test]
fn a_no_stays_a_no_however_it_is_written() {
    for never in [
        "yolo = 'never'\n",
        "yolo=\"never\"\n",
        "yolo\t=\t\"never\" # not here\n",
        "  yolo = \"never\"\n",
        "\"yolo\" = \"never\"\n",
        "yolo = \"never\"\r\n",
    ] {
        let old = Old::new();
        old.write(UAC, &uac(never));
        old.brought_over();
        let opened = old.opens("widget");
        assert_eq!(opened, opens(&[("pm", false), ("uac", false)]), "{never:?}");
    }
}

/// Killed at each of its steps, one after the other.
#[test]
#[ignore = "full check: starts hundreds of processes"]
fn a_run_that_is_interrupted_leaves_no_half_file_and_the_next_one_ends_it() {
    let killed = |old: &Old, after: u32| {
        // Each tool the script may write with counts its calls, and ends the
        // script instead of the one that is asked for: once before it does
        // anything, once with half of the text written.
        let bin = old.path("bin");
        fs::create_dir_all(&bin).unwrap();
        for tool in ["awk", "cat", "cp", "mv", "rm"] {
            let system = if Path::new("/usr/bin").join(tool).exists() {
                "/usr/bin"
            } else {
                "/bin"
            };
            let text = format!(
                "#!/bin/sh\necho x >>'{0}/calls'\n\
                 if [ $(wc -l <'{0}/calls') -eq {after} ]; then\n\
                 [ {tool} != cat ] && [ {tool} != awk ] || {system}/{tool} \"$@\" | head -c 99\n\
                 kill -9 $PPID\nexit 1\nfi\nexec {system}/{tool} \"$@\"\n",
                old.0.display()
            );
            let file = bin.join(tool);
            fs::write(&file, text).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = fs::remove_file(old.path("calls"));
        let done = old.script(&format!("{}:", bin.display())).output().unwrap();
        fs::remove_dir_all(&bin).unwrap();
        fs::remove_file(old.path("calls")).unwrap();
        !done.status.success()
    };
    let names = [
        UAC,
        PM,
        CLAUDE,
        "config/projects/widget/roles/sentinel.toml",
    ];
    let set = || {
        let old = Old::new();
        old.write(UAC, &uac("yolo = \"never\"\n"));
        old
    };
    let whole = set();
    whole.brought_over();
    let mut after = 1;
    loop {
        let old = set();
        let before = names.map(|name| old.read(name));
        if !killed(&old, after) {
            break;
        }
        for (name, was) in names.iter().zip(&before) {
            let text = old.read(name);
            assert!(
                text.parse::<Table>().is_ok(),
                "call {after}: {name} is half:\n{text}"
            );
            let kept = old.path(&name.replacen("config", "config.before-tabs", 1));
            assert!(
                text == *was || fs::read_to_string(&kept).ok().as_ref() == Some(was),
                "call {after}: what {name} was is lost"
            );
        }
        old.brought_over();
        for name in names {
            assert_eq!(
                old.read(name),
                whole.read(name),
                "after call {after}: {name}"
            );
        }
        assert!(!old.path("state/projects/widget/sessions").exists());
        for left in old.all().keys() {
            let name = left.file_name().unwrap().to_str().unwrap();
            assert!(
                !name.ends_with("-new") && !name.ends_with("unfinished"),
                "{left:?}"
            );
        }
        after += 1;
    }
    assert!(after > 8, "it was interrupted {after} times only");
}

#[test]
fn what_a_person_wrote_stays_where_it_stands() {
    let old = Old::new();
    let mine = "# Mine: ask me first.\n";
    let text = uac(&format!("{mine}yolo = \"opened\"\n"));
    // A prompt may hold lines that look like a file of ours.
    let text = text.replacen(
        "Your work\n",
        "Your work\n[open]\nyolo = \"never\"\n# The end.\n",
        1,
    );
    let text = format!("{text}# At the end.\n");
    old.write(UAC, &text);
    let claude = format!("# The first line.\n{}\"env.X\" = \"1\" # mine\n", profile());
    old.write(CLAUDE, &claude);
    old.brought_over();
    let expected = text.replacen(&format!("{mine}yolo = \"opened\"\n"), mine, 1);
    assert_eq!(old.read(UAC), format!("{expected}\n[open]\nyolo = true\n"));
    assert_eq!(old.opens("widget"), opens(&[("pm", false), ("uac", true)]));
    let now = old.read(CLAUDE);
    let mut lines = now.lines();
    for line in claude.lines() {
        assert!(
            lines.any(|now| now == line),
            "{line:?} is gone or moved:\n{now}"
        );
    }
    Profile::parse(&now).unwrap();
}

#[test]
fn lines_of_another_system_and_no_last_newline_are_no_hindrance() {
    let old = Old::new();
    old.write(UAC, uac(OLD_YOLO).replace('\n', "\r\n").trim_end());
    old.write(PM, shipped("pm").trim_end());
    old.write(CLAUDE, profile().replace('\n', "\r\n").trim_end());
    old.brought_over();
    assert_eq!(old.opens("widget"), opens(&[("pm", false), ("uac", true)]));
    let claude = Profile::parse(&old.read(CLAUDE)).unwrap();
    assert_eq!(claude, Profile::parse(PROFILE).unwrap());
}

#[test]
fn a_file_that_is_as_it_should_be_is_not_touched() {
    let old = Old::new();
    for (role, text) in DEFAULT_ROLES {
        old.write(&format!("config/projects/widget/roles/{role}.toml"), text);
    }
    old.write(CLAUDE, PROFILE);
    let said = old.brought_over();
    assert!(!said.contains("changed"), "{said}");
    for (role, text) in DEFAULT_ROLES {
        let now = old.read(&format!("config/projects/widget/roles/{role}.toml"));
        assert_eq!(now, *text);
    }
    assert_eq!(old.read(CLAUDE), PROFILE);
}

/// What `maykrd check` told a person to write, and other ways to say it.
#[test]
fn a_table_that_is_there_in_other_words_is_not_written_twice() {
    let tiers = "tiers = { flagship = \"a\", balanced = \"b\", budget = \"c\" }\n";
    let line = "command = \"mine\", type = \"command\"";
    let managed = profile();
    for text in [
        format!("{tiers}{managed}"),
        managed.replacen(
            "[managed]\n",
            &format!("[managed]\n\"statusLine\" = {{ {line} }}\n"),
            1,
        ),
        format!(
            "{managed}\n[managed.statusLine]\n{}\n",
            line.replace(", ", "\n")
        ),
        format!(
            "{managed}\n [ tiers ] # mine\nflagship = \"a\"\nbalanced = \"b\"\nbudget = \"c\"\n"
        ),
        format!("held = {{}}\n{managed}"),
        "[fleeting]\ntheme = \"dark\"\n".to_owned(),
    ] {
        let old = Old::new();
        old.write(CLAUDE, &text);
        old.brought_over();
        let now = old.read(CLAUDE);
        let read = Profile::parse(&now);
        assert!(read.is_ok(), "{read:?}\n{now}");
        assert_eq!(
            now.matches("statusLine").count() - now.matches("    \"statusLine\"").count(),
            1,
            "{now}"
        );
        assert_eq!(old.opens("widget").len(), 2);
    }
}

#[test]
fn a_file_or_a_whole_configuration_that_is_a_link_stays_one_and_the_copy_holds_what_it_was() {
    let old = Old::new();
    // The files of a person lie in a repository of theirs, as many have it.
    let mine = old.path("my files");
    fs::rename(old.path("config"), &mine).unwrap();
    symlink("my files", old.path("config")).unwrap();
    let elsewhere = old.write("shared/uac.toml", &uac("yolo = \"never\"\n"));
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o640)).unwrap();
    fs::remove_file(old.path(UAC)).unwrap();
    symlink("../../../../shared/uac.toml", old.path(UAC)).unwrap();
    old.brought_over();
    assert!(old.path("config").is_symlink() && old.path(UAC).is_symlink());
    let mode = fs::metadata(&elsewhere).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    assert_eq!(old.opens("widget"), opens(&[("pm", false), ("uac", false)]));
    // The way back is a copy, not a link to what was changed.
    let kept = old.read("config.before-tabs/projects/widget/roles/uac.toml");
    assert_eq!(kept, uac("yolo = \"never\"\n"));
    assert_eq!(
        old.read("config.before-tabs/harness/claude.toml"),
        profile()
    );
}

#[test]
fn a_project_with_other_roles_is_brought_over_too() {
    let old = Old::new();
    let roles = "config/projects/widget/roles";
    // The coordinating role may have another name, a role may lack all that
    // runs it, and a role with a seat per bead cannot be opened.
    old.write(&format!("{roles}/lead.toml"), &uac("yolo = \"opened\"\n"));
    old.write(UAC, "scope = \"project\"\nyolo = \"never\"\n");
    fs::remove_file(old.path(PM)).unwrap();
    old.write(
        &format!("{roles}/helper.toml"),
        "scope = \"bead\"\nyolo = \"never\"\n",
    );
    old.write(&format!("{roles}/notes.txt"), "yolo = \"opened\"\n");
    old.brought_over();
    assert_eq!(old.opens("widget"), opens(&[("lead", true)]));
    assert!(!old.path(PM).exists());
    assert_eq!(
        old.read(&format!("{roles}/notes.txt")),
        "yolo = \"opened\"\n"
    );
}

#[test]
fn a_home_named_with_a_slash_at_its_end_is_not_copied_into_itself() {
    let old = Old::new();
    let named = format!("{}/", old.path("config").display());
    let out = old
        .script("")
        .env("MAYKR_CONFIG_DIR", named)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(old.path("config.before-tabs").is_dir());
    assert!(!old.path("config/.before-tabs").exists());
}

#[test]
fn nothing_is_changed_while_a_daemon_runs_over_the_home() {
    let old = Old::new();
    let lock = Lock::take(&old.path("state")).unwrap();
    let before = old.all();
    let out = old.run();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success() && said.contains("stop it first"),
        "{said}"
    );
    assert_eq!(old.all(), before);
    drop(lock);
    old.brought_over();
    assert!(old.path("state/maykrd.lock").exists());
}
