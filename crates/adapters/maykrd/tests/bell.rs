//! The bell through the daemon program: what `bell.toml` sets going, what
//! `maykrd check` says of it, and `maykrd ring`, run as a person runs it.
//! The program that rings is a script of the test: nothing leaves the host.
//!
//! `MAYKR_TEST_BD` names the work store's tool by its absolute path;
//! `MAYKR_TEST_BD=skip` leaves out the tests that need it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::{CameFrom, Credentials, Request, Response, Verb};
use maykr_core::BeadKind;
use maykr_daemon::Home;
use maykr_daemon::bell::{BELL, RECORD, Rung, local_minute};
use maykr_git_lab::{Lab, Scratch};
use maykrd::check::{Finding, Status, check};
use maykrd::compose::{Composed, compose};
use maykrd::init::init;
use maykrd::run::{clock, run};
use serde_json::Value;

/// A throwaway home. The program it rings with writes what it is given into
/// `rung`, below the `HOME` it finds.
struct Site(Scratch);

const TAKE: &str = "#!/bin/sh\ncat >> \"$HOME/rung\"\n";

impl Site {
    /// A home with nothing in it but the file of the bell.
    fn ringing_with(script: &str) -> Self {
        let site = Self(Scratch::new("bell-home"));
        site.write("push", script, 0o755);
        site.rings("");
        site
    }

    /// A home the daemon starts over, with no Project. The programs it
    /// names fail at everything, but for those that are given.
    fn whole(programs: &[(&str, &Path)]) -> Self {
        let site = Self(Scratch::new("bell-home"));
        let at = |name: &str| site.path(name).display().to_string();
        site.write("fails", "#!/bin/sh\nexit 1\n", 0o755);
        site.write("config/daemon.toml", "trust = \"none\"\n", 0o600);
        let arena = format!(
            "[[arena]]\nname = \"workshop\"\ncapabilities = [\"daemon\", \"build\"]\nhome = \"{}\"\n\
             work = \"{}\"\nmux = \"socket:{}\"\n",
            at("arena"),
            at("work"),
            at("no-mux.sock")
        );
        site.write("config/arenas.toml", &arena, 0o600);
        fs::create_dir_all(site.path("arena")).unwrap();
        let mut tools = "path = [\"/usr/bin\", \"/bin\"]\n".to_owned();
        for name in ["store", "mux", "git", "maykr", "shim", "proof"] {
            let given = programs.iter().find(|(given, _)| *given == name);
            let program = given.map_or_else(|| at("fails"), |(_, path)| path.display().to_string());
            tools.push_str(&format!("{name} = \"{program}\"\n"));
        }
        tools.push_str(&format!("\n[harness]\nclaude = \"{}\"\n", at("fails")));
        site.write("config/tools.toml", &tools, 0o600);
        site
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, text: &str, mode: u32) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        if mode == 0o755 {
            return maykr_testkit::put_program(path, text);
        }
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The file of the bell: `head`, and the program of this home with an
    /// argument that nobody else may see.
    fn rings(&self, head: &str) {
        let text = format!(
            "{head}\n[channel]\nprogram = \"{}\"\nargs = [\"a-secret\"]\n",
            self.path("push").display()
        );
        self.write("config/bell.toml", &text, 0o600);
    }

    fn home(&self) -> Home {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        Home::from_env(var).unwrap()
    }

    /// The one line of the check about the bell.
    fn checked(&self) -> Finding {
        let report = check(&self.home());
        assert!(!report.to_string().contains("a-secret"), "{report}");
        let said = report.about(BELL);
        assert_eq!(said.len(), 1, "{report}");
        said[0].clone()
    }

    /// `maykrd ring`, over this home and with nothing else of the
    /// environment: its exit code, and what it said on either stream.
    fn ring_by_hand(&self) -> (Option<i32>, String, String) {
        let mut maykrd = Command::new(env!("CARGO_BIN_EXE_maykrd"));
        maykrd
            .arg("ring")
            .env_clear()
            .env("HOME", self.0.path())
            .env("MAYKR_CONFIG_DIR", self.path("config"))
            .env("MAYKR_STATE_DIR", self.path("state"));
        let Output {
            status,
            stdout,
            stderr,
        } = maykrd.output().expect("maykrd runs");
        let text = |bytes| String::from_utf8(bytes).expect("text");
        let (out, err) = (text(stdout), text(stderr));
        assert!(!format!("{out}{err}").contains("a-secret"), "{out}{err}");
        (status.code(), out, err)
    }
}

#[test]
fn without_the_file_nobody_is_rung_and_a_note_says_so() {
    let site = Site::whole(&[]);
    let Composed {
        mut daemon, notes, ..
    } = compose(&site.home()).expect("a daemon");
    let notes: Vec<&String> = notes.iter().filter(|note| note.contains(BELL)).collect();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("nobody is rung"), "{notes:?}");
    assert_eq!(daemon.ring(clock()), Rung::Nothing);

    let said = site.checked();
    assert_eq!(said.status, Status::Note);
    assert!(said.message.contains("nobody is rung"), "{said:?}");
    assert!(said.fix.contains("[channel]"), "{said:?}");

    let (code, out, err) = site.ring_by_hand();
    assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
    assert!(err.contains("bell.toml is not there"), "{err}");
}

#[test]
fn a_file_that_is_refused_stops_the_daemon_and_is_said_by_the_check() {
    let site = Site::whole(&[]);
    site.write("push", TAKE, 0o755);
    site.rings("quiet = \"at night\"");
    let Err(refused) = compose(&site.home()) else {
        panic!("a daemon with a bell nobody understands");
    };
    let said = site.checked();
    assert_eq!(said.status, Status::Wrong);
    assert_eq!(said.fix, "correct the file");
    let (code, _, err) = site.ring_by_hand();
    assert_eq!(code, Some(1));
    for text in [&refused, &said.message, &err] {
        assert!(text.contains(BELL) && text.contains("quiet"), "{text}");
    }
}

#[test]
fn the_check_looks_at_the_program_and_does_not_run_it() {
    let site = Site::whole(&[]);
    site.write("push", "#!/bin/sh\ntouch \"$0.ran\"\n", 0o755);
    site.rings("");
    let program = site.path("push").display().to_string();
    let said = site.checked();
    assert_eq!(said.status, Status::Ok);
    assert!(said.message.contains(&program), "{said:?}");

    site.write("push", "", 0o644);
    let no_program = site.checked();
    fs::remove_file(site.path("push")).unwrap();
    let gone = site.checked();
    for said in [no_program, gone] {
        assert_eq!(said.status, Status::Missing);
        assert!(said.message.contains(&program), "{said:?}");
        assert!(!said.fix.is_empty(), "{said:?}");
    }
    // The Slayer hears of it when a ring does not arrive: no reason not to
    // start.
    assert!(compose(&site.home()).is_ok());
    assert!(!site.path("push.ran").exists(), "the check rang");
}

#[test]
fn a_ring_by_hand_says_whether_it_arrived() {
    let site = Site::ringing_with(TAKE);
    let program = site.path("push").display().to_string();
    let (code, out, err) = site.ring_by_hand();
    assert_eq!((code, err.as_str()), (Some(0), ""), "{out}");
    assert!(out.contains(&program), "{out}");
    let rung = fs::read_to_string(site.path("rung")).unwrap();
    let (title, text) = rung.split_once('\n').expect("a title and a text");
    assert!(title.contains("test ring"), "{rung}");
    assert!(text.contains("No decision waits"), "{rung}");
    // It needs no daemon, and leaves nothing for one.
    assert!(!site.path("state").exists());

    let site = Site::ringing_with("#!/bin/sh\necho a-secret >&2\nexit 7\n");
    let (code, out, err) = site.ring_by_hand();
    assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
    assert!(err.contains("exit code 7"), "{err}");
    let program = site.path("push").display().to_string();
    assert!(err.contains(&program), "{err}");
}

/// The work store's tool to test with. `None`: the test is left out.
fn store_tool() -> Option<PathBuf> {
    let tool = std::env::var("MAYKR_TEST_BD").unwrap_or_default();
    if tool == "skip" {
        maykr_testkit::not_run(&"MAYKR_TEST_BD=skip");
        return None;
    }
    let tool = PathBuf::from(tool);
    assert!(
        tool.is_absolute(),
        "MAYKR_TEST_BD must name the work store's tool to test with by its absolute path (it is \
         {tool:?}); set MAYKR_TEST_BD=skip to leave this test out"
    );
    Some(tool)
}

/// The log of a daemon that runs. The daemon is told to stop as soon as it
/// logs `last`.
struct Log {
    text: String,
    last: &'static str,
    stop: Arc<AtomicBool>,
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.text
            .push_str(std::str::from_utf8(bytes).expect("text"));
        if self.text.contains(self.last) {
            self.stop.store(true, Ordering::SeqCst);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs the daemon over a home until it logs `last`: its whole log.
fn log_until(home: &Home, last: &'static str) -> String {
    let stop = Arc::new(AtomicBool::new(false));
    // One that never comes to it is stopped too.
    let late = Arc::clone(&stop);
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(180));
        late.store(true, Ordering::SeqCst);
    });
    let mut log = Log {
        text: String::new(),
        last,
        stop: Arc::clone(&stop),
    };
    run(home, &stop, &mut log).expect("a daemon that runs");
    assert!(log.text.contains(last), "{}", log.text);
    log.text
}

/// A home whose daemon rings, with a decision that waits in the real work
/// store of its one Project: the home, and the id of the decision. The
/// Slayer puts the question there: nobody else has a login here. It is quiet
/// for `long` minutes, which begin `ahead` minutes from now. `None`: the
/// test is left out.
fn a_decision_waits(ahead: u16, long: u16) -> Option<(Lab, Site, String)> {
    let tool = store_tool()?;
    let lab = Lab::new("bell-remote");
    let site = Site::whole(&[("store", &tool), ("git", lab.program())]);
    let widget = "widget".parse().unwrap();
    init(&site.home(), Some(&widget)).unwrap();
    let forge = format!("remote = \"{}\"\n", lab.remote().display());
    for (name, text) in [
        (
            "limits",
            "cap = 3\nreceipt_deadline = 60\nlease = 600\nmax_starts = 3\n",
        ),
        ("gate", "command = [\"/bin/false\"]\ntime_limit = 60\n"),
        ("forge", &forge),
    ] {
        site.write(&format!("config/projects/widget/{name}.toml"), text, 0o600);
    }
    site.write(
        "push",
        &format!("#!/bin/sh\ncat > {}\n", site.path("rung").display()),
        0o755,
    );
    let day = 24 * 60;
    let from = (local_minute().expect("the time") + ahead) % day;
    let time = |minute: u16| format!("{:02}:{:02}", minute / 60, minute % 60);
    let quiet = format!("{}-{}", time(from), time((from + long) % day));
    site.rings(&format!("after = 0\nquiet = \"{quiet}\""));

    let mut composed = compose(&site.home()).expect("a daemon");
    let mut ask = |verb: Verb| {
        let request = Request::new(verb).in_project("widget".parse().unwrap());
        // The call comes by the socket in the daemon's home.
        let by_the_socket = Credentials {
            from: CameFrom::Socket,
            ..Credentials::none()
        };
        let answer = composed.daemon.answer(&request, &by_the_socket, clock());
        match answer.response {
            Response::Done(reply) => serde_json::to_value(reply).unwrap(),
            Response::Refused(error) => panic!("refused: {error:?}"),
        }
    };
    ask(Verb::ProjectAdd { project: widget });
    let made: Value = ask(Verb::Create {
        kind: BeadKind::Decision,
        title: "Keep the old API?".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
    });
    let decision = made["bead"].as_str().expect("a bead").to_owned();
    ask(Verb::LabelAdd {
        bead: decision.parse().unwrap(),
        label: "inbox".to_owned(),
    });
    drop(composed);
    Some((lab, site, decision))
}

/// A decision in the real work store, the daemon as it runs, and the
/// program of the file.
#[test]
#[ignore = "full check: needs the real bd and git"]
fn a_decision_in_the_work_store_rings_with_the_program_of_the_file() {
    // Quiet for one minute, half a day from now.
    let Some((_lab, site, decision)) = a_decision_waits(12 * 60, 1) else {
        return;
    };

    let log = log_until(&site.home(), "bell: rang for ");

    // Behind the time of each line.
    let said = log.lines().filter_map(|line| Some(line.split_once(' ')?.1));
    let rang = format!("bell: rang for {decision} of project widget took_ms=");
    assert_eq!(
        said.filter(|line| line.starts_with(&rang)).count(),
        1,
        "{log}"
    );
    assert!(!log.contains("old API"), "a text of the work is in {log}");
    let rung = fs::read_to_string(site.path("rung")).unwrap();
    assert!(
        rung.starts_with(&format!("A decision waits: {decision}\n")),
        "{rung}"
    );
    assert!(
        rung.contains(&format!("{decision}: Keep the old API?\n")),
        "{rung}"
    );
}

/// The daemon as it runs asks its host what time it is.
#[test]
#[ignore = "full check: needs the real bd and git"]
fn in_the_quiet_hours_of_the_host_a_decision_is_seen_and_nothing_rings() {
    // Quiet since an hour ago, for an hour to come.
    let Some((_lab, site, decision)) = a_decision_waits(23 * 60, 2 * 60) else {
        return;
    };
    let record = site.home().state().join(RECORD);
    let seen = {
        let (record, decision) = (record.clone(), decision.clone());
        move || fs::read_to_string(&record).is_ok_and(|held| held.contains(&decision))
    };
    // The daemon is stopped a while after it has seen the decision: a ring
    // for it would have arrived by then.
    let stop = Arc::new(AtomicBool::new(false));
    let late = Arc::clone(&stop);
    thread::spawn(move || {
        let begun = Instant::now();
        while !seen() && begun.elapsed() < Duration::from_secs(180) {
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_secs(3));
        late.store(true, Ordering::SeqCst);
    });
    let mut log = Log {
        text: String::new(),
        last: "bell: rang for ",
        stop: Arc::clone(&stop),
    };
    run(&site.home(), &stop, &mut log).expect("a daemon that runs");

    let held = fs::read_to_string(&record).expect("a record");
    assert!(held.contains(&decision), "{held}");
    assert!(!log.text.contains("bell: rang for "), "{}", log.text);
    assert!(!site.path("rung").exists());
}
