//! The Slayer's phone: a script the daemon rings with, and a shell for what
//! the ring brings.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use maykr_daemon::bell::{BELL, local_minute};

use super::{Stage, must};

impl Stage {
    /// The daemon rings for a decision as soon as it sees it. Before the
    /// daemon is started.
    pub fn gives_the_slayer_a_phone(&self) {
        let rings = self.path("phone");
        fs::create_dir_all(&rings).unwrap();
        let program = self.path("bin/phone");
        // A ring has its number as its name once it is whole.
        let script = format!(
            "#!/bin/sh\ncd '{}' && cat >coming && mv coming \"$(($(ls | wc -l)))\"\n",
            rings.display()
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        // Quiet for one minute, half a day from now.
        let time = |minute: u16| {
            let minute = minute % (24 * 60);
            format!("{:02}:{:02}", minute / 60, minute % 60)
        };
        let far = local_minute().expect("the time") + 12 * 60;
        let bell = format!(
            "after = 0\nquiet = \"{}-{}\"\n\n[channel]\nprogram = \"{}\"\n",
            time(far),
            time(far + 1),
            program.display()
        );
        fs::write(self.config.join(BELL), bell).unwrap();
    }

    /// What rang the phone, in order.
    pub fn rung(&self) -> Vec<String> {
        let ring = |n: usize| fs::read_to_string(self.path(&format!("phone/{n}"))).ok();
        (1..).map_while(ring).collect()
    }

    /// Runs a line in a shell with the Slayer's login. It must go well.
    pub fn the_slayer_types(&self, line: &str) {
        let shell = self.path("as-slayer");
        self.slayers_shell(&shell);
        must(Command::new(&shell).args(["/bin/sh", "-c", line]));
    }
}
