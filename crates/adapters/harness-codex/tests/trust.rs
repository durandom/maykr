//! Trust for a directory is one entry at the end of a file that others
//! write too.

mod support;

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{ConfigError, Host, Profile, Trusted};
use maykr_harness_codex::PROFILE;
use support::{SETTINGS, Scratch, at, harness, settings_of, table, trusts};

/// A home with these settings, and a place for directories beside it.
struct Stage {
    scratch: Scratch,
    host: Host,
}

impl Stage {
    fn new(settings: &str) -> Self {
        let scratch = Scratch::new("trust");
        let host = scratch.host("home");
        std::fs::write(settings_of(&host), settings).unwrap();
        Self { scratch, host }
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.scratch.dir(name)
    }

    /// The top of a clone.
    fn repository(&self, name: &str) -> PathBuf {
        self.dir(&format!("{name}/.git"));
        self.dir(name)
    }

    /// A worktree of the clone `main`.
    fn worktree(&self, main: &Path, name: &str) -> PathBuf {
        let kept = main.join(".git/worktrees/one");
        std::fs::create_dir_all(&kept).unwrap();
        let tree = self.dir(name);
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", kept.display())).unwrap();
        tree
    }

    fn settings(&self) -> String {
        std::fs::read_to_string(settings_of(&self.host)).unwrap()
    }

    fn trust(&self, dir: &Path) -> Result<Trusted, ConfigError> {
        harness().trust(&self.host, dir)
    }

    fn trusts(&self, dir: &Path) -> bool {
        trusts(&settings_of(&self.host), dir)
    }

    /// What lies in the directory of the harness beside the settings.
    fn beside(&self) -> usize {
        let dir = self.host.home.join(".codex");
        std::fs::read_dir(dir).unwrap().count() - 1
    }
}

fn entry(dir: &Path, level: &str) -> String {
    format!(
        "[projects.\"{}\"]\ntrust_level = \"{level}\"\n",
        dir.display()
    )
}

#[test]
fn trust_is_appended_and_every_byte_before_it_stays() {
    let cut = SETTINGS.strip_suffix('\n').unwrap();
    let windows = SETTINGS.replace('\n', "\r\n");
    for (before, gap, end) in [
        (SETTINGS, "\n", "\n"),
        // The last line gets its end first.
        (cut, "\n\n", "\n"),
        (&*windows, "\r\n", "\r\n"),
        ("# only a comment", "\n\n", "\n"),
        ("", "", "\n"),
    ] {
        let stage = Stage::new(before);
        let dir = stage.repository("work");

        assert_eq!(stage.trust(&dir), Ok(Trusted::New));

        let expected = format!("{gap}{}", entry(&dir, "trusted").replace('\n', end));
        assert_eq!(stage.settings(), format!("{before}{expected}"));
        assert!(stage.trusts(&dir));
        // No lock, no copy and no half file is left.
        assert_eq!(stage.beside(), 0);
        // Asked again, nothing is written.
        let written = std::fs::metadata(settings_of(&stage.host)).unwrap();
        assert_eq!(stage.trust(&dir), Ok(Trusted::Already));
        let now = std::fs::metadata(settings_of(&stage.host)).unwrap();
        assert_eq!(now.modified().unwrap(), written.modified().unwrap());
        assert_eq!(now.len(), written.len());
    }
}

#[test]
fn a_missing_file_is_made_with_the_entry_alone() {
    let stage = Stage::new("");
    std::fs::remove_file(settings_of(&stage.host)).unwrap();
    let dir = stage.dir("work");

    assert_eq!(stage.trust(&dir), Ok(Trusted::New));

    assert_eq!(stage.settings(), entry(&dir, "trusted"));
    let mode = std::fs::metadata(settings_of(&stage.host)).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);
}

/// Every start asks for it, and most find it there.
#[test]
fn a_directory_that_is_trusted_already_needs_no_lock() {
    let stage = Stage::new("");
    let dir = stage.dir("work");
    assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    let lock = stage.dir("home/.codex/config.toml.vega.lock");

    assert_eq!(stage.trust(&dir), Ok(Trusted::Already));

    assert!(lock.is_dir(), "it is somebody else's");
}

/// vega 1.0 reads the file and writes it under its lock. An entry that came
/// in between would be gone.
#[test]
fn trust_waits_until_vega_has_written() {
    let stage = Stage::new("a = 1\n");
    let dir = stage.dir("work");
    let lock = stage.dir("home/.codex/config.toml.vega.lock");
    let file = settings_of(&stage.host);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let before = std::fs::read_to_string(&file).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(&file, format!("{before}b = 2\n")).unwrap();
            std::fs::remove_dir(&lock).unwrap();
        });
        assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    });
    let both = format!("a = 1\nb = 2\n\n{}", entry(&dir, "trusted"));
    assert_eq!(stage.settings(), both);
}

#[test]
fn a_directory_in_a_repository_is_trusted_by_the_top_of_it() {
    let stage = Stage::new("");
    let top = stage.repository("app");
    let sub = stage.dir("app/crates/core");

    assert_eq!(stage.trust(&sub), Ok(Trusted::New));

    assert!(stage.trusts(&top) && !stage.trusts(&sub));
    // One entry for all that lies in it, and none for what lies beside it.
    assert_eq!(stage.trust(&stage.dir("app/docs")), Ok(Trusted::Already));
    assert_eq!(stage.trust(&stage.repository("other")), Ok(Trusted::New));
}

#[test]
fn a_worktree_is_trusted_by_its_main_checkout() {
    let stage = Stage::new(SETTINGS);
    let main = stage.repository("src/app");
    let tree = stage.worktree(&main, "trees/fix");

    assert_eq!(stage.trust(&tree), Ok(Trusted::New));

    // One entry for the clone and all its worktrees, however many come.
    assert!(stage.trusts(&main) && !stage.trusts(&tree));
    let other = stage.worktree(&main, "trees/feature");
    for covered in [&tree, &other, &main] {
        assert_eq!(stage.trust(covered), Ok(Trusted::Already));
    }
    // A submodule is no worktree: its `.git` names no main checkout.
    let module = stage.dir("src/app/vendor/lib");
    std::fs::write(module.join(".git"), "gitdir: ../../.git/modules/lib\n").unwrap();
    assert_eq!(stage.trust(&module), Ok(Trusted::New));
    assert!(stage.trusts(&module));
}

/// A person said no, and the program asks again at every start then.
#[test]
fn a_directory_called_untrusted_is_refused_and_left() {
    let stage = Stage::new("");
    let main = stage.repository("src/app");
    let tree = stage.worktree(&main, "trees/fix");
    let sub = stage.dir("trees/fix/docs");
    let settings = |entries: &[(&Path, &str)]| -> String {
        entries
            .iter()
            .map(|(dir, level)| entry(dir, level))
            .collect()
    };
    // The entry of the directory comes first, then the one of the worktree,
    // then the one of the clone. The first that says something counts.
    let (yes, no) = ("trusted", "untrusted");
    for (entries, dir, word) in [
        (&[(&*main, no)][..], &sub, Some(&main)),
        (&[(&*tree, no)], &sub, Some(&tree)),
        (&[(&*sub, no)], &sub, Some(&sub)),
        (&[(&*main, yes), (&*tree, no)], &sub, Some(&tree)),
        (&[(&*tree, yes), (&*sub, no)], &sub, Some(&sub)),
        (&[(&*main, no), (&*tree, yes)], &sub, None),
        (&[(&*main, no), (&*tree, no), (&*sub, yes)], &sub, None),
        // The word on a directory below is about that one alone.
        (&[(&*main, yes), (&*sub, no)], &tree, None),
    ] {
        let settings = settings(entries);
        std::fs::write(settings_of(&stage.host), &settings).unwrap();

        let said = stage.trust(dir);

        match word {
            None => assert_eq!(said, Ok(Trusted::Already), "{settings}"),
            Some(place) => {
                let Err(ConfigError::Refused { reason }) = &said else {
                    panic!("{settings}: {said:?}");
                };
                assert!(reason.contains("untrusted"), "{reason}");
                assert!(reason.contains(place.to_str().unwrap()), "{reason}");
            }
        }
        assert_eq!(stage.settings(), settings, "the word is kept");
        assert_eq!(stage.beside(), 0);
    }
}

#[test]
fn an_entry_that_says_nothing_about_trust_is_passed_over_and_never_doubled() {
    let stage = Stage::new("");
    let main = stage.repository("src/app");
    let tree = stage.worktree(&main, "trees/fix");
    let silent = |dir: &Path| format!("[projects.\"{}\"]\n", dir.display());

    // The program looks further, and so does the daemon.
    let settings = format!("{}{}", silent(&tree), entry(&main, "trusted"));
    std::fs::write(settings_of(&stage.host), &settings).unwrap();
    assert_eq!(stage.trust(&tree), Ok(Trusted::Already));
    std::fs::write(settings_of(&stage.host), silent(&tree)).unwrap();
    assert_eq!(stage.trust(&tree), Ok(Trusted::New));
    assert!(stage.trusts(&main));

    // Where the entry itself would go, a second one would break the file.
    let settings = silent(&main);
    std::fs::write(settings_of(&stage.host), &settings).unwrap();
    let refused = stage.trust(&tree).unwrap_err().to_string();
    assert!(refused.contains("does not say"), "{refused}");
    assert!(refused.contains(main.to_str().unwrap()), "{refused}");
    assert_eq!(stage.settings(), settings);
}

#[test]
fn a_file_that_is_no_toml_is_left_and_nothing_starts() {
    for (broken, place) in [
        ("model = \"SECRET\"\n[tui\n", "line 2"),
        ("a = 1\na = \"SECRET\"\n", "line 2"),
        ("SECRET", "line 1"),
    ] {
        let stage = Stage::new(broken);
        let dir = stage.dir("work");

        let refused = stage.trust(&dir).unwrap_err();

        assert!(
            matches!(&refused, ConfigError::Unreadable { path, .. } if *path == settings_of(&stage.host)),
            "{refused:?}"
        );
        let said = refused.to_string();
        assert!(said.contains("not TOML"), "{said}");
        assert!(said.contains(place), "{said}");
        assert!(!said.contains("SECRET"), "{said}");
        assert_eq!(stage.settings(), broken);
        assert_eq!(stage.beside(), 0);
    }
    // Bytes that are no text cannot be read as TOML either.
    let stage = Stage::new("");
    std::fs::write(settings_of(&stage.host), b"a = \"\xff\"\n").unwrap();
    let refused = stage.trust(&stage.dir("work"));
    assert!(matches!(refused, Err(ConfigError::Unreadable { .. })));
}

/// TOML lets nobody add to a table that stands in one line. The program
/// would not read the file any more.
#[test]
fn an_inline_table_of_projects_is_refused() {
    let stage = Stage::new("");
    let dir = stage.repository("work");
    let here = dir.display().to_string();
    for (settings, why) in [
        ("projects = {}\n".to_owned(), "in one line"),
        (
            "projects = { \"/x\" = { trust_level = \"trusted\" } }\n".to_owned(),
            "in one line",
        ),
        ("projects = \"SECRET\"\n".to_owned(), "not shaped"),
        (
            "[projects]\n\"/x\" = 1\n".replace("/x", &here),
            "not shaped",
        ),
        (entry(&dir, "maybe"), "not shaped"),
        (
            format!("[projects.\"{here}\"]\ntrust_level = true\n"),
            "not shaped",
        ),
    ] {
        std::fs::write(settings_of(&stage.host), &settings).unwrap();

        let refused = stage.trust(&dir).unwrap_err();

        assert!(
            matches!(refused, ConfigError::Unreadable { .. }),
            "{refused:?}"
        );
        assert!(refused.to_string().contains(why), "{refused}");
        assert!(!refused.to_string().contains("SECRET"), "{refused}");
        assert_eq!(stage.settings(), settings);
    }
    // One that says so already needs no entry, wherever it stands.
    let said = format!("projects = {{ \"{here}\" = {{ trust_level = \"trusted\" }} }}\n");
    std::fs::write(settings_of(&stage.host), said).unwrap();
    assert_eq!(stage.trust(&dir), Ok(Trusted::Already));
    // And a table with lines, or names with dots, takes one more.
    for settings in [
        "[projects]\n",
        "[projects]\n\"/x\" = { trust_level = \"trusted\" }\n[tui]\n",
        "projects.\"/x\".trust_level = \"trusted\"\n",
    ] {
        std::fs::write(settings_of(&stage.host), settings).unwrap();
        assert_eq!(stage.trust(&dir), Ok(Trusted::New), "{settings}");
        assert!(stage.settings().starts_with(settings));
        assert!(stage.trusts(&dir));
    }
}

#[test]
fn a_directory_of_any_name_is_one_entry() {
    for name in [
        "two words",
        "a \"quoted\" one",
        "back\\slash",
        "dots.and]brackets[",
        "Grüße 日本語",
        "a = 1 # no",
        "line\nend",
        "bell\u{7}\u{7f}",
        "'",
    ] {
        let stage = Stage::new(SETTINGS);
        let dir = stage.repository(name);

        assert_eq!(stage.trust(&dir), Ok(Trusted::New), "{name:?}");

        assert!(stage.trusts(&dir), "{name:?}");
        let now = table(&settings_of(&stage.host));
        let projects = at(&now, &["projects"]).unwrap().as_table().unwrap();
        assert_eq!(projects.len(), 3, "{name:?}");
        assert_eq!(stage.trust(&dir), Ok(Trusted::Already));
    }
}

/// As the program knows it: with every link followed.
#[test]
fn a_directory_behind_a_link_is_trusted_by_its_real_name() {
    let stage = Stage::new("");
    let dir = stage.repository("real/work");
    let link = stage.scratch.0.join("link");
    symlink(&dir, &link).unwrap();

    assert_eq!(stage.trust(&link), Ok(Trusted::New));

    assert!(stage.trusts(&dir) && !stage.trusts(&link));
}

#[test]
fn the_home_directory_and_a_path_that_is_not_absolute_are_refused() {
    let stage = Stage::new(SETTINGS);
    // The last one is there, seen from the directory of this process.
    for dir in [
        stage.host.home.clone(),
        "work".into(),
        "".into(),
        "src".into(),
    ] {
        let refused = stage.trust(&dir).unwrap_err();
        assert!(
            matches!(refused, ConfigError::Refused { .. }),
            "{refused:?}"
        );
    }
    // A person may keep the home itself in a repository. The entry of that
    // one would cover everything in it.
    std::fs::create_dir(stage.host.home.join(".git")).unwrap();
    let refused = stage.trust(&stage.dir("home/work"));
    assert!(matches!(refused, Err(ConfigError::Refused { .. })));
    assert_eq!(stage.settings(), SETTINGS);
    // A worktree of it is trusted for itself.
    let tree = stage.worktree(&stage.host.home, "trees/fix");
    assert_eq!(stage.trust(&tree), Ok(Trusted::New));
    assert!(stage.trusts(&tree) && !stage.trusts(&stage.host.home));
    assert_eq!(stage.trust(&tree), Ok(Trusted::Already));
}

/// The same place by other names, and all that lies above the home.
#[test]
fn a_directory_is_what_it_leads_to_whatever_it_is_called() {
    let stage = Stage::new("");
    let dir = stage.repository("work");
    let link = stage.scratch.0.join("up");
    symlink(&stage.host.home, &link).unwrap();
    let home = stage.host.home.display();
    for held in [
        "/".to_owned(),
        format!("{home}/"),
        format!("{home}/.."),
        format!("{home}/.codex/.."),
        link.display().to_string(),
        format!("{}/.", link.display()),
    ] {
        let refused = stage.trust(Path::new(&held));
        assert!(
            matches!(refused, Err(ConfigError::Refused { .. })),
            "{held}: {refused:?}"
        );
    }
    assert_eq!(stage.settings(), "");

    let other = format!("{}/../work/", dir.display());
    assert_eq!(stage.trust(Path::new(&other)), Ok(Trusted::New));
    assert_eq!(stage.settings(), entry(&dir, "trusted"));
    assert_eq!(stage.trust(&dir), Ok(Trusted::Already));
}

/// A file as a tool for homes leaves it, and one nobody ever cleaned up.
#[test]
fn settings_nobody_may_write_are_left_and_large_ones_take_an_entry() {
    let stage = Stage::new(SETTINGS);
    let (file, dir) = (settings_of(&stage.host), stage.repository("work"));
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o400)).unwrap();

    let refused = stage.trust(&dir).unwrap_err();

    assert!(
        matches!(refused, ConfigError::NotWritten { .. }),
        "{refused:?}"
    );
    assert_eq!((&*stage.settings(), stage.beside()), (SETTINGS, 0));

    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    let many: String = (0..20_000)
        .map(|n| entry(Path::new(&format!("/gone/{n}")), "trusted"))
        .collect();
    std::fs::write(&file, &many).unwrap();
    assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    let written = format!("{many}\n{}", entry(&dir, "trusted"));
    assert!(stage.settings() == written, "only the entry is new");
}

/// Its entry would cover the whole home as well.
#[test]
fn a_repository_around_the_home_is_refused() {
    let stage = Stage::new(SETTINGS);
    let around = stage.scratch.0.clone();
    stage.dir(".git");
    for dir in [
        stage.host.home.clone(),
        stage.dir("home/work"),
        stage.dir("beside"),
    ] {
        let refused = stage.trust(&dir).unwrap_err();
        assert!(
            matches!(refused, ConfigError::Refused { .. }),
            "{dir:?}: {refused:?}"
        );
        // It names both: where the session is, and what would be trusted.
        for place in [&dir, &around] {
            let place = format!(" {}", place.display());
            assert!(refused.to_string().contains(&place), "{refused}");
        }
    }
    assert_eq!(stage.settings(), SETTINGS);
    // A worktree of it is trusted for itself.
    let tree = stage.worktree(&around, "trees/fix");
    assert_eq!(stage.trust(&tree), Ok(Trusted::New));
    assert!(stage.trusts(&tree) && !stage.trusts(&around));
}

#[test]
fn settings_that_are_a_link_stay_one() {
    let stage = Stage::new("");
    let theirs = stage.dir("dotfiles").join("codex.toml");
    std::fs::write(&theirs, SETTINGS).unwrap();
    std::fs::remove_file(settings_of(&stage.host)).unwrap();
    symlink(&theirs, settings_of(&stage.host)).unwrap();
    let dir = stage.dir("work");

    assert_eq!(stage.trust(&dir), Ok(Trusted::New));

    assert_eq!(
        std::fs::read_link(settings_of(&stage.host)).unwrap(),
        theirs
    );
    assert!(trusts(&theirs, &dir));
    // One that leads nowhere is not made up.
    std::fs::remove_file(&theirs).unwrap();
    let refused = stage.trust(&dir).unwrap_err().to_string();
    assert!(refused.contains("leads nowhere"), "{refused}");
    assert!(!theirs.exists());
}

/// Eight of the daemon's, and one that plays vega 1.0: it takes the same
/// lock and appends as well.
#[test]
fn two_writers_at_once_lose_no_entry() {
    let stage = Stage::new(SETTINGS);
    let file = settings_of(&stage.host);
    let lock = stage.host.home.join(".codex/config.toml.vega.lock");
    let dirs: Vec<PathBuf> = (0..8)
        .map(|n| stage.repository(&format!("work-{n}")))
        .collect();

    std::thread::scope(|scope| {
        for dir in &dirs {
            scope.spawn(|| assert_eq!(stage.trust(dir), Ok(Trusted::New)));
        }
        scope.spawn(|| {
            for n in 0..8 {
                while std::fs::create_dir(&lock).is_err() {
                    std::thread::sleep(Duration::from_millis(3));
                }
                // It reads, thinks, and writes what it read and more.
                let mut text = std::fs::read_to_string(&file).unwrap();
                std::thread::sleep(Duration::from_millis(5));
                text.push_str(&format!("\n[vega.n{n}]\n"));
                std::fs::write(&file, text).unwrap();
                std::fs::remove_dir(&lock).unwrap();
            }
        });
    });

    assert!(stage.settings().starts_with(SETTINGS));
    assert!(dirs.iter().all(|dir| stage.trusts(dir)));
    let now = table(&file);
    assert_eq!(at(&now, &["vega"]).unwrap().as_table().unwrap().len(), 8);
    assert_eq!(stage.beside(), 0);
}

/// Says so when it goes, after a failed test too: nobody waits for ever.
struct Done<'t>(&'t AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// The program takes no lock and puts a new file in place of the old one.
/// What it writes is never undone, and no half entry is ever there.
#[test]
fn a_program_that_replaces_the_file_meanwhile_loses_nothing() {
    let stage = Stage::new("count = 0\n");
    let file = settings_of(&stage.host);
    let new = stage.host.home.join(".codex/new");
    let done = AtomicBool::new(false);

    std::thread::scope(|scope| {
        let program = scope.spawn(|| {
            let mut count = 0;
            while !done.load(Ordering::SeqCst) {
                let before = std::fs::read_to_string(&file).unwrap();
                let held: support::Settings = before.parse().expect("it is always TOML");
                // Nobody but the program counts, so nobody set it back.
                assert_eq!(held["count"].as_integer(), Some(count));
                count += 1;
                let line = format!("count = {}\n", count - 1);
                let after = before.replacen(&line, &format!("count = {count}\n"), 1);
                std::fs::write(&new, after).unwrap();
                std::fs::rename(&new, &file).unwrap();
            }
            count
        });
        let end = Done(&done);
        for n in 0..20 {
            // Its own read may be older than an entry, which is lost then.
            // That is said, or it is lost later: never both kept and wrong.
            let dir = stage.repository(&format!("work-{n}"));
            if let Err(error) = stage.trust(&dir) {
                assert!(error.to_string().contains("keeps writing"), "{error}");
            }
        }
        drop(end);
        assert!(program.join().unwrap() > 0);
    });

    let _ = std::fs::remove_file(&new);
    assert!(at(&table(&file), &["count"]).is_some());
    assert_eq!(stage.beside(), 0);
}

#[test]
fn trust_is_no_drift() {
    let stage = Stage::new("");
    let shipped = Profile::parse(PROFILE).unwrap();
    harness().apply(&shipped, &stage.host).unwrap();
    let dir = stage.dir("work");

    assert_eq!(stage.trust(&dir), Ok(Trusted::New));

    assert_eq!(harness().drift(&shipped, &stage.host).unwrap(), []);
    assert!(harness().apply(&shipped, &stage.host).unwrap().is_nothing());
    assert!(stage.trusts(&dir));
}
