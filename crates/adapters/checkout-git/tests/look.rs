//! The look with the real git, on this host, in a home of the test: the
//! contract of the facade, and what only the real one can show.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use maykr_checkout_git::GitCheckouts;
use maykr_core::ArenaName;
use maykr_core::checkout::{BaseFrom, Checkout, Checkouts, Layout, LookError};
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
            Layout::Plain | Layout::Worktree | Layout::LoneWorktree => {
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
            Layout::Plain | Layout::Worktree | Layout::LoneWorktree => Some(dir.clone()),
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

/// What the look refuses, in the words a person reads.
fn no(bench: &Bench, path: &Path) -> String {
    let path = path.to_str().expect("text");
    match bench.checkouts.look(&bench.arena(), path) {
        Err(LookError::Nothing { reason }) => reason,
        other => panic!("{path} must hold nothing to onboard, got {other:?}"),
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn an_address_over_two_lines_puts_no_fact_of_its_own_in_the_answer() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    bench.dir("not-named");
    let other = bench.at("not-named");
    // A setting may hold a line break, and every line of the answer is a
    // fact: this one would have the session work in another directory.
    let address = format!(
        "git@forge.example:acme/widget.git\ntop\t{}",
        other.display()
    );
    let widget = bench.at("work/widget");
    bench.git(&widget, &["config", "remote.origin.url", &address]);

    let said = no(&bench, &widget);

    assert!(said.contains("line break"), "{said}");
    assert!(!said.contains("not-named"), "{said}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_main_line_is_read_beside_a_local_branch_of_the_same_name() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    // git names the reference longer when the short name could be another.
    let widget = bench.at("work/widget");
    let commit = bench.commit(&widget.join(".git"));
    bench.git(&widget, &["update-ref", "refs/heads/origin/main", &commit]);

    let found = bench.look("work/widget");

    assert_eq!(
        (found.base.as_deref(), found.base_from),
        (Some("main"), BaseFrom::Checkout)
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_main_line_that_is_gone_from_the_checkout_is_asked_of_the_remote() {
    let mut bench = Bench::new();
    let asks = bench.remote(Some("trunk"));
    bench.make(&Made {
        remotes: vec![("origin".to_owned(), asks)],
        ..plain("work/widget")
    });
    // The remote renamed its main line, and a fetch took the old one away:
    // the checkout still points at it.
    let widget = bench.at("work/widget");
    bench.git(&widget, &["update-ref", "-d", "refs/remotes/origin/main"]);

    let found = bench.look("work/widget");

    assert_eq!(
        (found.base.as_deref(), found.base_from),
        (Some("trunk"), BaseFrom::Remote)
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_worktree_of_a_repository_that_lies_elsewhere_is_its_own_top() {
    let bench = Bench::new();
    // The files here, the repository there: beside it there is no checkout.
    fs::create_dir_all(bench.at("store")).expect("a directory");
    fs::create_dir_all(bench.at("work/widget")).expect("a directory");
    let there = bench.at("store/widget.git");
    let separate = format!("--separate-git-dir={}", there.display());
    let widget = bench.at("work/widget");
    bench.git(&widget, &["init", "-q", "-b", "work", &separate]);
    let commit = bench.commit(&there);
    bench.git(&widget, &["update-ref", "refs/heads/feature", &commit]);
    let tree = bench.at("work/feature");
    let named = tree.to_str().expect("text");
    bench.git(&widget, &["worktree", "add", "-q", named, "feature"]);

    assert_eq!(bench.look("work/widget").top, Some(widget));
    let found = bench.look("work/feature");
    assert_eq!(
        (found.layout, found.top),
        (Layout::LoneWorktree, Some(tree))
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_checkout_whose_settings_put_its_files_elsewhere_is_refused() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    bench.dir("private");
    let (widget, private) = (bench.at("work/widget"), bench.at("private"));
    let elsewhere = private.to_str().expect("text");
    bench.git(&widget, &["config", "core.worktree", elsewhere]);

    // The session would open in a directory nobody named.
    let said = no(&bench, &widget);

    assert!(said.contains("puts its files"), "{said}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_prefix_is_read_from_what_the_store_calls_its_database() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    let store = bench.at("work/widget/.beads");
    fs::create_dir_all(&store).expect("the old store");
    let calls = |name: &str| {
        let text = format!(
            "{{\n  \"database\": \"dolt\",\n  \"dolt_mode\": \"embedded\",\n  \
             \"dolt_database\": \"{name}\",\n  \"project_id\": \"x\"\n}}\n"
        );
        fs::write(store.join("metadata.json"), text).expect("a file");
        bench.look("work/widget").old.expect("an old store").prefix
    };

    assert_eq!(calls("sk").as_deref(), Some("sk"));
    // It writes a dash and a dot of the prefix as `_`: which one it was
    // the name does not say. And `beads` is what it is called by default.
    assert_eq!(calls("my_app"), None);
    assert_eq!(calls("beads"), None);
    // An id says it whole.
    fs::write(store.join("last-touched"), "my-app-u8f\n").expect("a file");
    assert_eq!(calls("my_app").as_deref(), Some("my-app"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn every_odd_path_is_taken_as_it_is() {
    let mut bench = Bench::new();
    let mark = bench.at("ran");
    for (at, name) in [
        "with blanks  in it".to_owned(),
        "it's \"quoted\"".to_owned(),
        "-rf".to_owned(),
        "a*b?[c]".to_owned(),
        "ünïcode 漢字".to_owned(),
        "back\\slash".to_owned(),
        format!("$(touch {0}) `touch {0}`;touch ran", "ran"),
    ]
    .into_iter()
    .enumerate()
    {
        let below = format!("odd-{at}/{name}");
        bench.make(&plain(&below));
        let found = bench.look(&below);
        assert_eq!(found.top, Some(bench.at(&below)));
        assert_eq!(found.name.as_deref(), Some(name.as_str()));
    }
    assert!(!mark.exists());
    assert!(!bench.at("odd-6/ran").exists());

    // A link is the place it leads to, and `..` is gone up.
    std::os::unix::fs::symlink(bench.at("odd-2/-rf"), bench.at("link")).expect("a link");
    assert_eq!(bench.look("link").top, Some(bench.at("odd-2/-rf")));
    assert_eq!(bench.look("odd-1/../link").top, Some(bench.at("odd-2/-rf")));
    // One that leads nowhere is no directory.
    std::os::unix::fs::symlink(bench.at("nowhere"), bench.at("dead")).expect("a link");
    assert!(no(&bench, &bench.at("dead")).contains("no directory"));
    // One checkout has one name, also where the disk knows it by another
    // case: else it could be onboarded twice.
    if fs::metadata(bench.at("ODD-2")).is_ok() {
        assert_eq!(bench.look("ODD-2/-RF").top, Some(bench.at("odd-2/-rf")));
        bench.make(&Made {
            layout: Layout::BareWithWorktrees,
            worktrees: vec!["bare/main".to_owned()],
            ..plain("bare")
        });
        assert_eq!(bench.look("BARE").top, Some(bench.at("bare")));
    }
    // The home and the root are no checkouts.
    assert!(no(&bench, &bench.home()).contains("no git checkout"));
    assert!(no(&bench, Path::new("/")).contains("no git checkout"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_detached_head_and_an_empty_repository_are_looked_at() {
    let mut bench = Bench::new();
    bench.make(&plain("work/widget"));
    let widget = bench.at("work/widget");
    let commit = bench.commit(&widget.join(".git"));
    bench.git(&widget, &["update-ref", "--no-deref", "HEAD", &commit]);
    assert_eq!(bench.look("work/widget").base.as_deref(), Some("main"));

    fs::create_dir_all(bench.at("empty")).expect("a directory");
    bench.git(&bench.at("empty"), &["init", "-q"]);
    let found = bench.look("empty");
    assert_eq!((found.layout, found.remotes.len()), (Layout::Plain, 0));
    assert_eq!(found.top, Some(bench.at("empty")));
}

#[test]
#[ignore = "full check: waits for a remote that says nothing"]
fn a_remote_that_never_answers_costs_its_patience_and_leaves_no_program() {
    let mut bench = Bench::new();
    // It takes the connection and never says a word.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = silent.local_addr().expect("its address").port();
    let address = format!("http://127.0.0.1:{port}/acme/widget.git");
    bench.make(&Made {
        remotes: vec![("origin".to_owned(), address.clone())],
        head: None,
        ..plain("work/widget")
    });
    bench.checkouts = bench.checkouts.clone().with_patience(2);

    let begun = std::time::Instant::now();
    let found = bench.look("work/widget");
    let took = begun.elapsed();

    assert_eq!((found.base, found.base_from), (None, BaseFrom::Nobody));
    assert!(took < std::time::Duration::from_secs(6), "it took {took:?}");
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut ps = Command::new("/bin/ps");
    let all = ps.args(["-axww", "-o", "command="]).output().expect("ps");
    let all = String::from_utf8_lossy(&all.stdout).into_owned();
    let left: Vec<&str> = all.lines().filter(|line| line.contains(&address)).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Whether a process with this number is there.
fn lives(process: &str) -> bool {
    let mut ps = Command::new("/bin/ps");
    let found = ps.args(["-p", process, "-o", "pid="]).output().expect("ps");
    !String::from_utf8_lossy(&found.stdout).trim().is_empty()
}

#[test]
#[ignore = "full check: waits for a question that is cut off"]
fn a_question_that_is_cut_off_leaves_none_of_the_programs_it_started() {
    use std::os::unix::fs::PermissionsExt;

    let mut bench = Bench::new();
    bench.make(&Made {
        remotes: vec![(
            "origin".to_owned(),
            "http://127.0.0.1:9/acme/widget.git".to_owned(),
        )],
        head: None,
        ..plain("work/widget")
    });
    // A git that asks a remote as the real one does on some systems: through
    // a helper, which has a helper of its own, and neither ends with it.
    // Like the real ones they write nothing to the one that asked.
    let started = bench.scratch.path().join("started");
    let asks = bench.scratch.path().join("git-with-helpers");
    let script = format!(
        "#!/bin/sh\n\
         [ \"$1\" = ls-remote ] || exec '{git}' \"$@\"\n\
         (\n\
         \tsleep 600 &\n\
         \techo \"$!\" >>'{started}'\n\
         \twait\n\
         ) >/dev/null 2>&1 &\n\
         echo \"$!\" >>'{started}'\n\
         wait\n",
        git = bench.git.display(),
        started = started.display(),
    );
    fs::write(&asks, script).expect("the stand-in for git");
    fs::set_permissions(&asks, fs::Permissions::from_mode(0o755)).expect("its rights");
    bench.checkouts = bench
        .checkouts
        .clone()
        .with_program(asks.to_str().expect("text"))
        .with_patience(1);

    let begun = std::time::Instant::now();
    let found = bench.look("work/widget");
    let took = begun.elapsed();
    std::thread::sleep(std::time::Duration::from_millis(500));

    let started = fs::read_to_string(&started).expect("what the stand-in started");
    let started: Vec<&str> = started.lines().collect();
    let left: Vec<&str> = started.iter().copied().filter(|one| lives(one)).collect();
    // Whatever this test finds, it leaves nothing running itself.
    for one in &left {
        let _ = Command::new("/bin/kill").arg(one).status();
    }
    assert_eq!(started.len(), 2, "{started:?}");
    assert!(left.is_empty(), "still running: {left:?}");
    assert!(took < std::time::Duration::from_secs(5), "it took {took:?}");
    assert_eq!((found.base, found.base_from), (None, BaseFrom::Nobody));
}
