//! A home that was set up before there were tabs, and the script that brings
//! it over, as `docs/port/tabs.md` tells a person to. What the script does to
//! other homes is in `tests/before_tabs.rs`.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::{Stage, must, run};

const SCRIPT: &str = include_str!("../../../../../scripts/before-tabs.sh");

/// What the role file of the UAC had above its tables.
const OLD_YOLO: &str = "may = [\"read\"]\n\
    # A session of the UAC that the Slayer opens (`maykr seat open`) runs with the checks of\n\
    # its harness off: it can do whatever the account it runs in can. With \"never\", or without\n\
    # the line, it asks the Slayer instead. A session the daemon starts by itself never runs so.\n\
    yolo = \"opened\"\n";

/// Cuts a file off before a line, which must be there.
fn cut(file: &Path, line: &str) {
    let text = fs::read_to_string(file).unwrap();
    let at = text
        .find(line)
        .unwrap_or_else(|| panic!("{file:?}: {line}"));
    fs::write(file, &text[..at]).unwrap();
}

impl Stage {
    /// Makes the configuration of the play one of before, sees `maykrd
    /// check` refuse it, and does what the text says. Before the daemon is
    /// started.
    pub fn is_brought_over_from_before(&self) {
        let roles = self.config.join("projects/widget/roles");
        let harness = self.config.join("harness/claude.toml");
        let uac = roles.join("uac.toml");
        cut(&uac, "\n# The Slayer may have a session");
        cut(&roles.join("pm.toml"), "\n# The Slayer may have a session");
        let text = fs::read_to_string(&uac).unwrap();
        assert!(text.contains("may = [\"read\"]\n"));
        fs::write(&uac, text.replacen("may = [\"read\"]\n", OLD_YOLO, 1)).unwrap();
        cut(&harness, "\n# The model each tier stands for.");
        let text = fs::read_to_string(&harness).unwrap();
        let without = text.lines().filter(|line| !line.starts_with("statusLine"));
        let without: String = without.map(|line| format!("{line}\n")).collect();
        assert!(without.len() < text.len());
        fs::write(&harness, without).unwrap();
        let old = self.state.join("projects/widget/sessions/1000-opened");
        fs::create_dir_all(&old).unwrap();

        let check = run(&mut self.maykrd(&["check"]));
        let said = String::from_utf8_lossy(&check.stdout);
        assert!(!check.status.success(), "an old home passes:\n{said}");
        assert!(said.contains("Take the line `yolo` out"), "{said}");

        let steps = || {
            let mut steps = Command::new("/bin/sh");
            steps
                .args(["-c", SCRIPT])
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", self.path("daemon-home"))
                .env("MAYKR_CONFIG_DIR", &self.config)
                .env("MAYKR_STATE_DIR", &self.state);
            steps
        };
        must(&mut steps());
        assert!(!old.exists(), "a directory of an old session is left");
        // Run once more it changes nothing.
        assert!(!run(&mut steps()).status.success());

        let said = must(&mut self.maykrd(&["check"]));
        assert_eq!(
            said.matches("opened by hand: pm (claude), uac (claude, yolo)")
                .count(),
            2,
            "{said}"
        );
    }
}
