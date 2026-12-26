//! The look with the real git, on this host, in a home of the test: the
//! contract of the facade, and what only the real one can show.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use maykr_checkout_git::GitCheckouts;
use maykr_core::ArenaName;
use maykr_core::checkout::{BaseFrom, Checkout, Checkouts, Layout};
use maykr_daemon::tools::LocalExec;
use maykr_git_lab::{Scratch, clean_env, git_program};
use maykr_testkit::checkouts_contract::{CheckoutsBench, Made};

/// The name of the tree with nothing in it, which every git knows.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

struct Bench {
    scratch: Scratch,
    git: PathBuf,
    checkouts: GitCheckouts<LocalExec>,
    remotes: u32,
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena")
}

impl Bench {
    fn new() -> Self {
        Self::with_settings("")
    }

    /// A bench whose user has these settings of git.
    fn with_settings(settings: &str) -> Self {
        let scratch = Scratch::new("look");
        let git = git_program();
        let home = scratch.path().join("home");
        fs::create_dir_all(&home).expect("a home");
        let global = scratch.path().join("settings");
        fs::write(&global, settings).expect("the settings of the user");
        let exec = LocalExec::new(arena("near"), &home);
        let mut checkouts = GitCheckouts::new(exec)
            .with_program(git.to_str().expect("text"))
            .with_patience(20);
        // The git of the look knows as little of this host as the one
        // that makes the repositories.
        for (name, value) in clean_env(&home) {
            let (name, value) = (name.to_str().expect("text"), value.to_str().expect("text"));
            if name == "GIT_CONFIG_GLOBAL" {
                checkouts = checkouts.with_env(name, global.to_str().expect("text"));
            } else if name.starts_with("GIT_CONFIG") {
                checkouts = checkouts.with_env(name, value);
            }
        }
        Self {
            scratch,
            git,
            checkouts,
            remotes: 0,
        }
    }

    fn at(&self, below: &str) -> PathBuf {
        self.home().join(below)
    }

    fn git(&self, cwd: &Path, args: &[&str]) -> String {
        let mut command = Command::new(&self.git);
        command.env_clear().envs(clean_env(&self.home()));
        let output = command.current_dir(cwd).args(args).output().expect("git");
        assert!(
            output.status.success(),
            "git {args:?} in {cwd:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A commit with no file in it, in the repository at `git_dir`.
    fn commit(&self, git_dir: &Path) -> String {
        let dir = git_dir.to_str().expect("text");
        let made = ["--git-dir", dir, "commit-tree", EMPTY_TREE, "-m", "First"];
        // The empty tree is known and not stored: store it.
        let stored = [
            "--git-dir",
            dir,
            "hash-object",
            "-t",
            "tree",
            "-w",
            "/dev/null",
        ];
        assert_eq!(self.git(&self.home(), &stored), EMPTY_TREE);
        self.git(&self.home(), &made)
    }

    fn look(&self, below: &str) -> Checkout {
        let path = self.at(below).display().to_string();
        let looked = self.checkouts.look(&self.arena(), &path);
        looked.unwrap_or_else(|error| panic!("{path}: {error}"))
    }
}

/// Every file and directory below `dir`, with its size and when it was
/// last written.
fn listing(dir: &Path, into: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(dir).expect("a directory").flatten().collect();
    entries.sort_by_key(fs::DirEntry::path);
    for entry in entries {
        let meta = entry.metadata().expect("its state");
        let path = entry.path();
        into.push(format!(
            "{} {} {:?}",
            path.display(),
            meta.len(),
            meta.modified().ok()
        ));
        if meta.is_dir() {
            listing(&path, into);
        }
    }
}

impl CheckoutsBench for Bench {
    fn checkouts(&self) -> &dyn Checkouts {
        &self.checkouts
    }

    fn arena(&self) -> ArenaName {
        arena("near")
    }

    fn away(&self) -> ArenaName {
        // This host is the arena `near`, and no other is reached from it.
        arena("far")
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    fn remote(&mut self, says: Option<&str>) -> String {
        self.remotes += 1;
        let dir = self
            .scratch
            .path()
            .join(format!("remote-{}.git", self.remotes));
        let path = dir.to_str().expect("text").to_owned();
        // One that is not there does not answer.
        let Some(says) = says else { return path };
        self.git(
            self.scratch.path(),
            &["init", "-q", "--bare", "-b", says, &path],
        );
        let commit = self.commit(&dir);
        let branch = format!("refs/heads/{says}");
        self.git(&dir, &["update-ref", &branch, &commit]);
        path
    }

    fn make(&mut self, made: &Made) {
        let dir = self.at(&made.dir);
        fs::create_dir_all(&dir).expect("its directory");
        let text = |path: &Path| path.to_str().expect("text").to_owned();
        let git_dir = match made.layout {
            Layout::Plain | Layout::Worktree => {
                self.git(&dir, &["init", "-q", "-b", "work"]);
                dir.join(".git")
            }
            Layout::BareWithWorktrees => {
                let bare = dir.join(".bare");
                self.git(&dir, &["init", "-q", "--bare", "-b", "work", &text(&bare)]);
                fs::write(dir.join(".git"), "gitdir: ./.bare\n")
                    .expect("the file that leads there");
                bare
            }
            Layout::Bare => {
                self.git(&dir, &["init", "-q", "--bare", "-b", "work"]);
                dir.clone()
            }
        };
        let commit = self.commit(&git_dir);
        for (name, url) in &made.remotes {
            self.git(&git_dir, &["remote", "add", name, url]);
        }
        // The one that is proposed: `origin`, else the first.
        let origin = made.remotes.iter().find(|(name, _)| name == "origin");
        let proposed = origin.or_else(|| made.remotes.first());
        if let (Some(head), Some((remote, _))) = (&made.head, proposed) {
            let branch = format!("refs/remotes/{remote}/{head}");
            self.git(&git_dir, &["update-ref", &branch, &commit]);
            let name = format!("refs/remotes/{remote}/HEAD");
            self.git(&git_dir, &["symbolic-ref", &name, &branch]);
        }
        for tree in &made.worktrees {
            let tree = self.at(tree);
            // Each on a branch that is called as its directory.
            let branch = tree
                .file_name()
                .and_then(|name| name.to_str())
                .expect("a name");
            let named = format!("refs/heads/{branch}");
            self.git(&git_dir, &["update-ref", &named, &commit]);
            self.git(&git_dir, &["worktree", "add", "-q", &text(&tree), branch]);
        }
        let files = match made.layout {
            Layout::Bare => None,
            Layout::BareWithWorktrees => {
                let main = made.head.as_deref().unwrap_or("main");
                let main = format!("{}/{main}", made.dir);
                made.worktrees.contains(&main).then(|| self.at(&main))
            }
            Layout::Plain | Layout::Worktree => Some(dir.clone()),
        };
        for sign in &made.signs {
            let files = files.as_ref().expect("somewhere to put the files");
            let file = files.join(sign);
            fs::create_dir_all(file.parent().expect("a parent")).expect("its directory");
            fs::write(file, "").expect("a sign");
        }
        if let Some(old) = &made.old {
            let store = if old.in_bare { dir.join(".bare") } else { dir };
            let store = store.join(".beads");
            fs::create_dir_all(&store).expect("the old store");
            match (&old.prefix, old.beads) {
                (None, None) => {}
                // No export: only the bead that was touched last says it.
                (Some(prefix), None) => {
                    fs::write(store.join("last-touched"), format!("{prefix}-a1b\n"))
                        .expect("a file");
                }
                (Some(prefix), Some(beads)) => {
                    let line = |n| format!("{{\"_type\":\"issue\",\"id\":\"{prefix}-a{n}\"}}\n");
                    let lines: String = (0..beads).map(line).collect();
                    fs::write(store.join("issues.jsonl"), lines).expect("an export");
                }
                (None, Some(_)) => panic!("an export names its beads, and so their prefix"),
            }
        }
    }

    fn dir(&mut self, below: &str) {
        fs::create_dir_all(self.at(below)).expect("a directory");
    }

    fn file(&mut self, below: &str) {
        fs::write(self.at(below), "").expect("a file");
    }

    fn ground(&self) -> String {
        let mut all = Vec::new();
        listing(self.scratch.path(), &mut all);
        all.join("\n")
    }
}

maykr_testkit::checkouts_contract!(
    #[ignore = "full check: needs the real git"]
    || Box::new(Bench::new())
);

fn plain(dir: &str) -> Made {
    Made {
        dir: dir.to_owned(),
        remotes: vec![(
            "origin".to_owned(),
            "git@forge.example:acme/widget.git".to_owned(),
        )],
        head: Some("main".to_owned()),
        ..Made::default()
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_prefix_of_an_old_store_is_read_from_its_settings_before_its_ids() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    let store = bench.at("work/widget/.beads");
    fs::create_dir_all(&store).expect("the old store");
    // As the tool writes it: the line is there, and it is a comment.
    fs::write(
        store.join("config.yaml"),
        "# issue-prefix: \"\"\nother: 1\n",
    )
    .expect("a file");
    fs::write(store.join("last-touched"), "shop-front-u8f.2\n").expect("a file");

    // An id ends after its last dash: the prefix may have dashes too.
    let old = bench.look("work/widget").old.expect("an old store");
    assert_eq!(
        (old.prefix.as_deref(), old.beads),
        (Some("shop-front"), None)
    );

    fs::write(store.join("config.yaml"), "issue-prefix: \"wd\" # ours\n").expect("a file");
    let old = bench.look("work/widget").old.expect("an old store");
    assert_eq!(old.prefix.as_deref(), Some("wd"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn an_export_counts_its_beads_and_nothing_else_that_is_in_it() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    let store = bench.at("work/widget/.beads");
    fs::create_dir_all(&store).expect("the old store");
    let export = concat!(
        "{\"_type\":\"issue\",\"id\":\"wd-1\",\"title\":\"One\"}\n",
        "{\"id\": \"wd-2\", \"title\": \"An older tool names no kind\"}\n",
        "{\"_type\":\"memory\",\"id\":\"wd-m\",\"title\":\"No bead\"}\n",
        "\n",
    );
    fs::write(store.join("issues.jsonl"), export).expect("an export");

    let old = bench.look("work/widget").old.expect("an old store");

    assert_eq!((old.prefix.as_deref(), old.beads), (Some("wd"), Some(2)));
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_program_the_repository_names_is_not_run_by_a_look() {
    let mut bench = Bench::new();
    let asks = bench.remote(Some("stable"));
    bench.make(&Made {
        remotes: vec![("origin".to_owned(), asks)],
        head: None,
        worktrees: vec!["work/widget-feature".to_owned()],
        ..plain("work/widget")
    });
    // Whatever a repository can name to be run: each would leave a file.
    let mark = bench.scratch.path().join("ran");
    let leaves = format!("touch {}; false", mark.display());
    let repository = bench.at("work/widget");
    for setting in [
        "core.fsmonitor",
        "core.sshCommand",
        "core.pager",
        "core.editor",
        "core.hooksPath",
        "credential.helper",
        "uploadpack.packObjectsHook",
        "alias.remote",
        "alias.rev-parse",
    ] {
        // And what would keep the remote from being asked from in here.
        bench.git(&repository, &["config", "protocol.file.allow", "never"]);
        let value = if setting == "credential.helper" {
            format!("!{leaves}")
        } else {
            leaves.clone()
        };
        bench.git(&repository, &["config", setting, &value]);
    }
    let hooks = repository.join(".git/hooks");
    fs::create_dir_all(&hooks).expect("the hooks");
    for hook in [
        "post-checkout",
        "post-index-change",
        "reference-transaction",
    ] {
        fs::write(hooks.join(hook), format!("#!/bin/sh\n{leaves}\n")).expect("a hook");
        let mut executable = Command::new("/bin/chmod");
        assert!(
            executable
                .arg("+x")
                .arg(hooks.join(hook))
                .status()
                .expect("chmod")
                .success()
        );
    }

    let found = bench.look("work/widget-feature");

    assert_eq!(
        (found.base.as_deref(), found.base_from),
        (Some("stable"), BaseFrom::Remote)
    );
    assert!(!mark.exists(), "the look ran a program of the repository");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_remote_that_is_reached_by_a_program_is_not_asked() {
    // Even where the user lets git run such a program.
    let mut bench = Bench::with_settings("[protocol \"ext\"]\n\tallow = always\n");
    let mark = bench.scratch.path().join("ran");
    let address = format!("ext::sh -c touch% {}", mark.display());
    bench.make(&Made {
        remotes: vec![("origin".to_owned(), address)],
        head: None,
        ..plain("work/widget")
    });

    let found = bench.look("work/widget");

    assert_eq!((found.base, found.base_from), (None, BaseFrom::Nobody));
    assert!(!mark.exists(), "the look ran what the address names");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_path_inside_the_repository_of_a_clone_is_the_clone() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));

    let inside = bench.look("work/widget/.git/refs");

    assert_eq!(inside.layout, Layout::Plain);
    assert_eq!(inside.top, Some(bench.at("work/widget")));
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_worktree_of_a_bare_repository_is_its_own_top() {
    let mut bench = Bench::new();
    bench.make(&Made {
        layout: Layout::Bare,
        worktrees: vec!["work/feature".to_owned()],
        ..plain("srv/widget.git")
    });

    let found = bench.look("work/feature");

    assert_eq!(found.layout, Layout::Worktree);
    assert_eq!(found.top, Some(bench.at("work/feature")));
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_remote_is_asked_from_outside_the_repository_and_without_a_question() {
    let mut bench = Bench::new();
    let asks = bench.remote(Some("stable"));
    bench.make(&Made {
        remotes: vec![("origin".to_owned(), asks.clone())],
        head: None,
        ..plain("work/widget")
    });
    // A git that notes where and how it is asked for the remote, and is
    // the real one for the rest.
    let (noting, notes) = (
        bench.scratch.path().join("noting"),
        bench.scratch.path().join("notes"),
    );
    let script = format!(
        "#!/bin/sh\nfor word in \"$@\"; do\n\tif [ \"$word\" = ls-remote ]; then\n\t\t{{ pwd; \
         printf '%s\\n' \"$GIT_ALLOW_PROTOCOL\" \"$GIT_SSH_COMMAND\" \"$GIT_TERMINAL_PROMPT\" \
         \"$*\"; }} >{notes}\n\tfi\ndone\nexec {git} \"$@\"\n",
        notes = notes.display(),
        git = bench.git.display(),
    );
    fs::write(&noting, script).expect("a script");
    let mut executable = Command::new("/bin/chmod");
    assert!(
        executable
            .arg("+x")
            .arg(&noting)
            .status()
            .expect("chmod")
            .success()
    );
    bench.checkouts = bench
        .checkouts
        .clone()
        .with_program(noting.to_str().expect("text"));

    let found = bench.look("work/widget");

    assert_eq!(found.base.as_deref(), Some("stable"));
    let noted = fs::read_to_string(&notes).expect("the remote was asked");
    let noted: Vec<&str> = noted.lines().collect();
    // In the repository its settings would count: a helper for a
    // credential, a proxy, a program that reaches the remote.
    assert_eq!(noted[0], "/");
    assert_eq!(noted[1], "file:git:http:https:ssh");
    assert!(noted[2].contains("BatchMode=yes"), "{}", noted[2]);
    assert_eq!(noted[3], "0");
    // The address stands behind `--`: it is never read as an option.
    assert_eq!(noted[4], format!("ls-remote --symref -- {asks} HEAD"));
}
