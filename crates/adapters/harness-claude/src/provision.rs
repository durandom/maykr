//! How `claude` gets into the home of an Arena's user, and how a version
//! of it is checked before the daemon starts a session with it.
//!
//! Read from https://code.claude.com/docs (setup, cli-reference,
//! settings), not from memory:
//!
//! - The native install is per user and needs no root:
//!   `curl -fsSL https://claude.ai/install.sh | bash`, with `stable`,
//!   `latest` or a version number as the script's one argument. It leaves
//!   a launcher at `~/.local/bin/claude`, a link to the binary of the
//!   version under `~/.local/share/claude/versions/`.
//! - `claude update` is the program's own update command; `claude install
//!   <target>` installs the native build of a version.
//! - `DISABLE_AUTOUPDATER=1` switches the background update off and
//!   leaves `claude update` working. (`DISABLE_UPDATES=1` would block the
//!   update command too, so it is not used.) The harness sets the first
//!   in the environment of every session, and so does every call here.
//!
//! The daemon first runs the script; later it runs the launcher's own
//! update command. Either way, what the launcher then points at is copied
//! into the directory of its version, and a session is started with that
//! copy: an update can no longer change the program under a session.
//!
//! The script is fetched over https as a file and then run; it is not
//! piped into a shell. The makers publish checksums and a signature per
//! version; the script and the update command check them themselves, the
//! daemon does not check them a second time.

use maykr_core::{Call, CheckReport, ToolVersion, Wanted};
use maykr_daemon::tools::{
    InstallPlan, InstallerSource, Minimum, Platform, Recipe, Site, fetch_call,
};

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "claude";

/// The makers' install script.
pub const INSTALL_SCRIPT: &str = "https://claude.ai/install.sh";

/// Switches the background update off, and leaves the update command on.
pub const NO_BACKGROUND_UPDATE: (&str, &str) = ("DISABLE_AUTOUPDATER", "1");

/// The oldest version a session is started with: from this one on the
/// program says by itself whether it works, waits or is done (PLAN.md,
/// step 10f). And from this one on it knows `onFailure` of a hook: before,
/// a guard that fails would let the command run.
pub const OLDEST: Minimum = Minimum {
    version: "2.1.295",
    needed_for: "the harness's own reports of its status and for a guard that stops a command \
                 when it fails",
};

/// The file of the tool in the directory of a version.
const BINARY: &str = "claude";

/// Runs the update command of the launcher the install left. `$1` is
/// `update`, or `install` followed by a version.
const LAUNCHER: &str = r#"exec "$HOME/.local/bin/claude" "$@""#;

/// What a session is started with (see `ClaudeHarness::plan`) and the two
/// commands the daemon upgrades with, as far as the program's help names
/// them. `--append-system-prompt-file` is used too and is not in the help
/// text, so it cannot be looked for there.
pub const NAMED_IN_HELP: &[&str] = &[
    "--settings",
    "--setting-sources",
    "--strict-mcp-config",
    "--permission-mode",
    "--session-id",
    "--resume",
    "--model",
    "--print",
    "install",
    "update",
];

/// Reads the version out of what `claude --version` writes:
/// `2.1.211 (Claude Code)`.
pub fn read_version(said: &str) -> Option<String> {
    let line = said.lines().next()?;
    let (version, rest) = line.split_once(' ')?;
    (rest.trim() == "(Claude Code)").then(|| version.to_owned())
}

/// The options and commands of `NAMED_IN_HELP` that a help text does not
/// name. A name counts when it stands there as a word of its own:
/// `--settings` is not named by `--settings-file`.
pub fn missing_in_help(help: &str) -> Vec<&'static str> {
    let named = |name: &str| {
        help.match_indices(name).any(|(at, _)| {
            let before = help[..at].chars().next_back();
            let after = help[at + name.len()..].chars().next();
            let joins = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-');
            !joins(before) && !joins(after)
        })
    };
    NAMED_IN_HELP
        .iter()
        .copied()
        .filter(|name| !named(name))
        .collect()
}

/// What the daemon needs to know to install `claude` and to check a
/// version of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeRelease {
    script: String,
}

impl Default for ClaudeRelease {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeRelease {
    pub fn new() -> Self {
        Self {
            script: INSTALL_SCRIPT.to_owned(),
        }
    }

    /// The same, fetching the install script from a mirror.
    #[must_use]
    pub fn from_mirror(mut self, script: &str) -> Self {
        script.clone_into(&mut self.script);
        self
    }
}

fn quiet(call: Call) -> Call {
    call.env(NO_BACKGROUND_UPDATE.0, NO_BACKGROUND_UPDATE.1)
}

impl Recipe for ClaudeRelease {
    fn binary(&self) -> &str {
        BINARY
    }

    fn version_call(&self, binary: &str) -> Call {
        quiet(Call::new(binary, &["--version"]))
    }

    fn read_version(&self, said: &str) -> Option<String> {
        read_version(said)
    }

    fn minimum(&self) -> Option<Minimum> {
        Some(OLDEST)
    }

    /// One case beside the version: the help text names every option a
    /// session is started with, and the two commands of an upgrade.
    ///
    /// What it does not cover: a login, a call of a model, and that the
    /// hooks fire. Those need an account and cost money; they are the
    /// harness's own exit test, run by a person.
    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let help = site.must(
            "asking for the help text",
            &quiet(Call::new(binary, &["--help"])),
        );
        let named = help.map_err(|error| error.to_string()).and_then(|help| {
            let missing = missing_in_help(&help);
            if missing.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "the help text does not name {}",
                    missing.join(", ")
                ))
            }
        });
        report.case(
            "its help names the options and commands the daemon uses",
            named,
        );
        report
    }
}

impl InstallerSource for ClaudeRelease {
    /// The newest: the makers' script and the update command bring what
    /// the makers publish, and the check decides whether it is used.
    fn offered(&self) -> Wanted {
        Wanted::Newest
    }

    fn plan(
        &self,
        wanted: &Wanted,
        _: Platform,
        staging: &str,
        in_use: Option<&str>,
    ) -> Result<InstallPlan, String> {
        // A version is in use, so the launcher is there: its own command.
        if in_use.is_some() {
            let args = match wanted {
                Wanted::Newest => vec!["update".to_owned()],
                Wanted::Version(version) => vec!["install".to_owned(), version.to_string()],
            };
            return Ok(InstallPlan::Run(vec![quiet(Call::sh(LAUNCHER, &args))]));
        }
        let script = format!("{staging}/install.sh");
        let mut run = vec![script.clone()];
        if let Wanted::Version(version) = wanted {
            run.push(version.to_string());
        }
        Ok(InstallPlan::Run(vec![
            fetch_call(&self.script, &script)?,
            quiet(Call::new("bash", &run)),
        ]))
    }

    fn landed(&self, home: &str) -> String {
        format!("{home}/.local/bin/{BINARY}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maykr_daemon::tools::{Arch, Os};

    const LINUX: Platform = Platform {
        os: Os::Linux,
        arch: Arch::Arm64,
    };
    const STAGING: &str = "/home/builder/.local/share/maykr/tools/claude/.staging-installer";

    fn update_is_off(call: &Call) -> bool {
        call.env.get("DISABLE_AUTOUPDATER").map(String::as_str) == Some("1")
            && !call.env.contains_key("DISABLE_UPDATES")
    }

    #[test]
    fn the_first_install_fetches_the_makers_script_as_a_file_and_runs_it_for_the_user() {
        let plan = ClaudeRelease::new().plan(&Wanted::Newest, LINUX, STAGING, None);

        let Ok(InstallPlan::Run(calls)) = plan else {
            panic!("the daemon installs: {plan:?}");
        };
        let [fetch, run] = calls.as_slice() else {
            panic!("two commands: {calls:?}");
        };
        assert_eq!(fetch.program, "curl");
        assert!(fetch.args.windows(2).any(|w| w == ["--proto", "=https"]));
        assert_eq!(
            fetch.args[fetch.args.len() - 4..],
            [
                "--output",
                &format!("{STAGING}/install.sh"),
                "--",
                "https://claude.ai/install.sh",
            ]
        );
        assert_eq!(run.program, "bash");
        assert_eq!(run.args, [format!("{STAGING}/install.sh")]);
        assert!(update_is_off(run));
        assert_eq!(
            ClaudeRelease::new().landed("/home/builder"),
            "/home/builder/.local/bin/claude"
        );
    }

    #[test]
    fn a_version_is_the_scripts_one_argument() {
        let version = Wanted::Version("2.1.89".parse().unwrap());
        let plan = ClaudeRelease::new().plan(&version, LINUX, STAGING, None);
        let Ok(InstallPlan::Run(calls)) = plan else {
            panic!("the daemon installs: {plan:?}");
        };
        assert_eq!(
            calls[1].args,
            [format!("{STAGING}/install.sh"), "2.1.89".to_owned()]
        );
    }

    #[test]
    fn once_a_version_is_in_use_the_programs_own_update_command_is_run() {
        let in_use = Some("/home/builder/.local/share/maykr/tools/claude/2.1.89/claude");
        let release = ClaudeRelease::new();

        let newest = release.plan(&Wanted::Newest, LINUX, STAGING, in_use);
        let Ok(InstallPlan::Run(calls)) = newest else {
            panic!("the daemon updates: {newest:?}");
        };
        let [update] = calls.as_slice() else {
            panic!("one command: {calls:?}");
        };
        // The launcher in the user's home, found by the shell there; the
        // word `update` is its argument, not a part of the script.
        assert_eq!(update.program, "/bin/sh");
        assert_eq!(update.args[1], r#"exec "$HOME/.local/bin/claude" "$@""#);
        assert_eq!(update.args[3..], ["update"]);
        // The background update is off; the update command itself is not.
        assert!(update_is_off(update));

        let version = Wanted::Version("2.1.211".parse().unwrap());
        let plan = release.plan(&version, LINUX, STAGING, in_use);
        let Ok(InstallPlan::Run(calls)) = plan else {
            panic!("the daemon installs: {plan:?}");
        };
        assert_eq!(calls[0].args[3..], ["install", "2.1.211"]);
    }

    #[test]
    fn the_version_is_the_first_word_of_what_the_program_says() {
        assert_eq!(
            read_version("2.1.211 (Claude Code)\n").as_deref(),
            Some("2.1.211")
        );
        assert_eq!(read_version("2.1.211\n"), None);
        assert_eq!(read_version("2.1.211 (Something Else)\n"), None);
        assert_eq!(read_version("error: unknown option\n"), None);
        assert_eq!(read_version(""), None);
    }

    #[test]
    fn asking_for_the_version_does_not_start_a_background_update() {
        let call = ClaudeRelease::new().version_call("/t/claude");
        assert_eq!(call.args, ["--version"]);
        assert!(update_is_off(&call));
    }

    #[test]
    fn a_help_text_must_name_each_option_as_a_word_of_its_own() {
        let all: String = NAMED_IN_HELP
            .iter()
            .map(|name| format!("  {name} <value>   What it does.\n"))
            .collect();
        assert_eq!(missing_in_help(&all), Vec::<&str>::new());

        // An option that only starts alike does not count, and a command
        // inside another word does not either.
        let alike = all
            .replace("--settings <value>", "--settings-file <value>")
            .replace("  update <value>", "  updates <value>");
        assert_eq!(missing_in_help(&alike), ["--settings", "update"]);
        assert_eq!(missing_in_help("").len(), NAMED_IN_HELP.len());
    }
}
