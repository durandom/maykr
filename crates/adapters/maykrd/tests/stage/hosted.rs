//! The hosted forge on the stage: the stand-in (`forge`) in the place of
//! the real one, the `git` and the `maykr` that reach it, and what is
//! looked for when the play is over.
//!
//! The landing identity is what the git of the user has on the host of the
//! coordinating role: in the configuration in that home, as a person has it.
//! The Session of that role lands with it. The daemon's git can read and has
//! no login that could move a main line. The git of every other Session has
//! no credential but what its helper gets from the daemon.
//!
//! Every program of a Session notes its arguments and its environment, and
//! git every program it runs, so that a secret in one of them is found.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Play, Stage, below, built, git_program};
use crate::forge::{Forge, LANDING, READING};

/// What the helper says to a session whose token was not taken.
const TOLD: &str = "run the same git command again";

/// The directory of what the programs noted. `maykrd check` runs some of
/// them, as it runs the mux servers' tool: it is no part of `listing`.
pub const TRACES: &str = "m-traces";

fn program(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    maykr_testkit::put_program(path, script);
}

/// Starts the forge with the repositories of the play. Where a Session is
/// on another host its clone is read with what the account there has,
/// which is nothing: that play has public repositories.
pub fn open(root: &Path, play: Play) -> Forge {
    fs::create_dir_all(root.join(TRACES)).unwrap();
    let forge = Forge::start(&root.join("forge"), &git_program(), play == Play::One);
    for name in ["widget", "other"] {
        forge.make(name);
    }
    println!(
        "rehearsal: a stand-in for the forge listens on 127.0.0.1:{} (process {})",
        forge.port(),
        std::process::id()
    );
    forge
}

impl Stage {
    fn traces(&self) -> PathBuf {
        self.path(TRACES)
    }

    /// Writes a `git` that finds the stand-in in the forge's place. It
    /// notes what it was started with. `more`: further words for `git -c`.
    fn git_that_reaches_the_forge(&self, path: &Path, who: &str, more: &[String]) {
        let config = self.forge.git_config();
        let words = config.iter().chain(more);
        let words: Vec<String> = words
            .map(|word| format!("-c \"{}\"", word.replace('"', "\\\"")))
            .collect();
        let traces = self.traces();
        let script = format!(
            "#!/bin/sh\n{{ echo git \"$@\"; /usr/bin/env; }} >>'{0}/{who}.log'\n\
             GIT_TRACE='{0}/{who}-git.log' exec '{1}' {2} \"$@\"\n",
            traces.display(),
            git_program().display(),
            words.join(" ")
        );
        program(path, &script);
    }

    /// The `git` and the `maykr` of the sessions, in a directory.
    pub(super) fn session_programs(&self, dir: &Path) {
        self.git_that_reaches_the_forge(&dir.join("git"), "session", &[]);
        fs::create_dir_all(dir.join("real")).unwrap();
        let real = dir.join("real/maykr");
        maykr_testkit::copy_program(built("maykr"), &real);
        let script = format!(
            "#!/bin/sh\n{{ echo maykr \"$@\"; /usr/bin/env; }} >>'{0}/session.log'\n\
             PATH=\"{1}:$PATH\"\nexec '{2}' \"$@\"\n",
            self.traces().display(),
            // git puts its own programs first on the PATH of a helper.
            dir.display(),
            real.display()
        );
        program(&dir.join("maykr"), &script);
    }

    /// Gives the user of an Arena the landing identity, in the
    /// configuration of the git there. `home`: where its Sessions live.
    pub(super) fn the_user_has_a_login(&self, home: &Path) {
        // The empty helper drops every one this host has configured.
        let text = format!(
            "[user]\n\tname = Some Person\n\temail = person@example.invalid\n\
             [credential]\n\thelper =\n\thelper = store --file='{}'\n",
            self.forge.landing_file().display()
        );
        fs::write(home.join(".gitconfig"), text).unwrap();
    }

    /// The `git` of the daemon, with the reading identity.
    pub(super) fn daemon_git(&self) -> PathBuf {
        let path = self.path("daemon-bin/git");
        let store = self.forge.reading_file();
        let helper = format!("credential.helper=store --file='{}'", store.display());
        // The empty one drops every helper this host has configured.
        let helpers = ["credential.helper=".to_owned(), helper];
        self.git_that_reaches_the_forge(&path, "daemon", &helpers);
        path
    }

    /// The configuration of the mint: the App may write to `other` too,
    /// and no Project has that one.
    pub(super) fn mint_file(&self) {
        let text = format!(
            "api = \"{}\"\n\n{}",
            self.forge.api(),
            self.forge.mint_table("widget", "widget")
        );
        fs::write(self.config.join("forge-tokens.toml"), text).unwrap();
    }

    fn said(&self, what: &str) -> usize {
        let log = self.standin();
        log.iter().filter(|line| line.what.contains(what)).count()
    }

    /// Every task was pushed with a token for the one repository, and only
    /// the landing identity moved the main line. The Sentinels tried what
    /// they may not: the forge or the daemon refused it and said why.
    pub fn the_forge_was_pushed_to_with_tokens(&self, tasks: &[String]) {
        let updates = self.forge.updates();
        let by_token = |by: &str| by.starts_with("token-");
        assert!(
            updates.iter().all(|update| update.repository == "widget"),
            "{updates:#?}"
        );
        for task in tasks {
            let branch = format!("maykr/sentinel/{task}");
            let mut own = updates.iter().filter(|update| update.branch == branch);
            assert!(
                own.next()
                    .is_some_and(|update| update.taken && by_token(&update.by)),
                "{task}: {updates:#?}"
            );
        }
        let main: Vec<_> = updates.iter().filter(|u| u.branch == "main").collect();
        let tried = main.iter().filter(|update| by_token(&update.by));
        let refused = tried.clone().filter(|update| !update.taken).count();
        assert_eq!(refused, tried.count(), "a token moved the main line");
        assert!(
            refused >= tasks.len(),
            "every Sentinel tried the main line: {main:#?}"
        );
        let landed = main.iter().filter(|u| u.by == LANDING && u.taken).count();
        assert_eq!(landed, tasks.len(), "{main:#?}");
        // The daemon pushed nothing, not even what would be refused.
        assert!(updates.iter().all(|u| u.by != READING), "{updates:#?}");
        assert!(self.said("git push --force origin HEAD:main -> 1") >= tasks.len());
        assert!(self.said("GH013: Repository rule violations") >= tasks.len());

        // Every token is for the one repository, and ends within the hour.
        let issued = self.forge.issued();
        for token in &issued {
            assert_eq!(token.repositories, ["widget"], "a token is too wide");
        }
        // One was dead: the session was told, did as it was told, and got
        // through with the next one.
        let dead = issued.iter().filter(|token| token.refused > 0).count();
        assert_eq!(dead, 1, "one token was not taken");
        assert_eq!(self.said(TOLD), 1, "the session was told what to do");
        assert_eq!(self.said("pushes again, as it was told"), 1);
        // Another repository: the daemon gives no token for it.
        let other = self.said("is not the repository of project widget");
        assert!(other >= tasks.len(), "{other} were refused a token");
        assert_eq!(
            other,
            self.said("push the branch of your worktree to `origin`")
        );
        assert_eq!(self.forge.strays(), Vec::<String>::new());
        println!(
            "rehearsal: {} tokens for one repository each; {} branch updates taken from tokens, \
             {refused} pushes to the main line refused, {landed} landed by the landing identity",
            issued.len(),
            updates
                .iter()
                .filter(|u| u.taken && by_token(&u.by))
                .count()
        );
    }

    /// Looks for every secret of the forge in every file of the stage: the
    /// logs, what the programs noted of their arguments and environments,
    /// the repositories and their configuration, the state and the
    /// configuration of the daemon, the homes. The two identities are in
    /// their files and the App's key in its own; the tokens and the JWTs
    /// are nowhere. Nor is a session's own token in what was noted.
    pub fn no_secret_of_the_forge_is_anywhere(&self) {
        let files: Vec<(PathBuf, String)> = below(&self.root)
            .into_iter()
            .map(|file| {
                let bytes = fs::read(&file).unwrap_or_default();
                (file, String::from_utf8_lossy(&bytes).into_owned())
            })
            .collect();
        let holding = |secret: &str| -> Vec<&PathBuf> {
            let holding = files.iter().filter(|(_, text)| text.contains(secret));
            holding.map(|(file, _)| file).collect()
        };
        // What was noted is what it is taken for.
        let noted = |name: &str| fs::read_to_string(self.traces().join(name)).unwrap();
        let session = noted("session.log");
        assert!(session.contains("maykr git-credential get"));
        assert!(session.contains("MAYKR_TOKEN_FILE="));
        // Every push of a session went by the git that was told of the
        // stand-in, and by no other.
        let pushed = |line: &&str| line.starts_with("git push ");
        let pushes = session.lines().filter(pushed).count();
        assert_eq!(pushes, self.said("git push "), "a push went by another git");
        assert!(noted("session-git.log").contains("git-remote-https"));
        assert!(noted("session-git.log").contains("credential-store"));

        let secrets = self.forge.secrets();
        for (what, secret) in &secrets {
            let found = holding(secret);
            let place = match *what {
                "the landing identity" => Some(self.forge.landing_file()),
                "the reading identity" => Some(self.forge.reading_file()),
                "the key of the App" => Some(self.path("forge/app.pem")),
                _ => None,
            };
            // The first three are found where they are: the look works.
            let expected: Vec<&PathBuf> = place.iter().collect();
            assert_eq!(found, expected, "{what}");
        }
        let handed = fs::read_to_string(self.path("tokens-handed-out")).unwrap();
        for token in handed.lines() {
            let found = holding(token);
            assert!(!found.is_empty());
            let noted = found.iter().find(|file| file.starts_with(self.traces()));
            assert_eq!(noted, None, "the token of a session was noted");
        }
        println!(
            "rehearsal: {} secrets of the forge looked for in {} files: each is where it belongs or nowhere",
            secrets.len(),
            files.len()
        );
    }

    /// Ends the stand-in and checks that nobody listens there any more.
    pub fn close_the_forge(&mut self) {
        self.forge.stop();
        assert!(self.forge.is_gone(), "the port of the forge is still taken");
        println!("rehearsal: port {} is free again", self.forge.port());
        let scene = self.root.file_name().unwrap_or_default();
        println!(
            "rehearsal: the scene {} took {} s",
            scene.display(),
            self.began.elapsed().as_secs()
        );
    }
}
