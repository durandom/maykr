//! The adapter with a stand-in for the Slayer's program: a script that puts
//! what it is given into a directory of the test. Nothing leaves the host.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maykr_bell_program::ProgramBell;
use maykr_core::{Bell, BellError, Ring};
use maykr_testkit::bell_contract::BellBench;

/// Longer than any script here takes on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// Takes a ring, unless the test said that it does not. `$1` is the
/// directory of the test.
const TAKE: &str = r#"[ ! -e "$1/refuse" ] || exit 1
n=$(ls "$1/rings" | wc -l)
cat > "$1/rings/$((n + 1))""#;

/// A throwaway directory and a bell that runs a script over it.
struct Bench {
    dir: PathBuf,
    bell: ProgramBell,
}

impl Bench {
    fn doing(script: &str) -> Self {
        Self::with(script, &[], PATIENCE)
    }

    fn with(script: &str, args: &[&str], patience: Duration) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("v2-bell-{}-{nth}", std::process::id()));
        fs::create_dir_all(dir.join("rings")).unwrap();
        let mut all = vec!["-c", script, "sh", dir.to_str().unwrap()];
        all.extend(args);
        let args = all.into_iter().map(str::to_owned).collect();
        let bell = ProgramBell::new("/bin/sh", args, patience).at_home(dir.join("home"));
        Self { dir, bell }
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap()
    }

    fn refused(&mut self) -> BellError {
        self.bell.ring(&ring()).unwrap_err()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl BellBench for Bench {
    fn bell(&mut self) -> &mut dyn Bell {
        &mut self.bell
    }

    fn arrived(&self) -> Vec<Ring> {
        let count = fs::read_dir(self.dir.join("rings")).unwrap().count();
        let rings = (1..=count).map(|n| self.read(&format!("rings/{n}")));
        let ring = |given: String| {
            let (title, text) = given.split_once('\n').expect("a line for the title");
            Ring {
                title: title.to_owned(),
                text: text.to_owned(),
            }
        };
        rings.map(ring).collect()
    }

    fn refuse(&mut self) {
        fs::write(self.dir.join("refuse"), "").unwrap();
    }

    fn cut_off(&mut self) {
        self.bell = ProgramBell::new(self.dir.join("not-there"), Vec::new(), PATIENCE);
    }
}

maykr_testkit::bell_contract!(|| Box::new(Bench::doing(TAKE)));

fn ring() -> Ring {
    Ring {
        title: "A decision waits".to_owned(),
        text: "Which one?\n".to_owned(),
    }
}

#[test]
fn the_channel_is_named_by_the_path_of_its_program() {
    assert_eq!(Bench::doing(TAKE).bell.channel(), "/bin/sh");
}

#[test]
fn a_program_that_ends_with_another_code_took_no_ring_and_the_code_is_told() {
    let refused = Bench::doing("cat > /dev/null; exit 7").refused();
    let BellError::Refused { reason } = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("exit code 7"), "{reason}");
}

#[test]
fn a_program_that_is_not_there_takes_too_long_or_is_killed_gave_no_answer() {
    let mut gone = Bench::doing(TAKE);
    gone.cut_off();
    let mut slow = Bench::with("sleep 600", &[], Duration::from_millis(200));
    let mut killed = Bench::doing("kill -KILL $$");
    let begun = Instant::now();
    for (bench, why) in [
        (&mut gone, "not started"),
        (&mut slow, "200ms"),
        (&mut killed, "signal"),
    ] {
        let silent = bench.refused();
        let BellError::Unreachable { reason } = &silent else {
            panic!("{silent:?}");
        };
        assert!(reason.contains(why), "{reason}");
    }
    assert!(begun.elapsed() < PATIENCE, "it was waited for");
}

#[test]
fn no_error_repeats_an_argument_or_what_the_program_printed() {
    let says = "echo a-secret; echo a-secret >&2;";
    let mut gone = Bench::doing(TAKE);
    let args = vec!["--token".to_owned(), "a-secret".to_owned()];
    gone.bell = ProgramBell::new(gone.dir.join("not-there"), args, PATIENCE);
    let of = |rest: &str, patience| {
        let script = format!("{says} {rest}");
        Bench::with(&script, &["--token", "a-secret"], patience)
    };
    let refuses = of("exit 7", PATIENCE);
    let killed = of("kill -KILL $$", PATIENCE);
    let slow = of("sleep 600", Duration::from_millis(500));
    for mut bench in [gone, refuses, killed, slow] {
        let error = bench.refused();
        let said = format!("{error} {error:?} {}", bench.bell.channel());
        assert!(
            !said.contains("secret") && !said.contains("token"),
            "{said}"
        );
    }
}

#[test]
fn every_argument_reaches_the_program_as_it_is_written() {
    let script = r#"dir=$1; shift; for arg in "$@"; do printf '<%s>\n' "$arg"; done > "$dir/args""#;
    let args = ["two words", "$HOME", "it's", "", "--strict"];
    let mut bench = Bench::with(script, &args, PATIENCE);
    bench.bell.ring(&ring()).unwrap();
    let given: String = args.iter().map(|arg| format!("<{arg}>\n")).collect();
    assert_eq!(bench.read("args"), given);
}

#[test]
fn the_program_finds_a_home_and_the_system_and_nothing_of_the_daemon() {
    let mut bench = Bench::doing(r#"env > "$1/env"; pwd > "$1/pwd""#);
    bench.bell.ring(&ring()).unwrap();
    let env = bench.read("env");
    let names: BTreeSet<&str> = env
        .lines()
        .filter_map(|line| Some(line.split_once('=')?.0))
        // What a shell sets by itself.
        .filter(|name| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name))
        .collect();
    assert_eq!(names, BTreeSet::from(["HOME", "PATH"]), "{env}");
    let home = format!("HOME={}", bench.dir.join("home").display());
    assert!(env.lines().any(|line| line == home), "{env}");
    assert!(
        env.lines().any(|line| line == "PATH=/usr/bin:/bin"),
        "{env}"
    );
    // The same place whoever runs it, so that a relative path in an
    // argument fails for the one who tries it by hand too.
    assert_eq!(bench.read("pwd"), "/\n");
}
