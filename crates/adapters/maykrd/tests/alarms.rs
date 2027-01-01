//! The pager through the daemon program: what `alarms.toml` sets going, what
//! `maykrd check` says of it, and the way of an incident from the pager to a
//! bead in the real work store and to its end.
//!
//! The pager is the stand-in of its adapter, on a port of this host. The
//! programs of the home fail at everything, so no session is started and no
//! mux is asked. `MAYKR_TEST_BD` names the work store's tool by its absolute
//! path; `MAYKR_TEST_BD=skip` leaves out the test that needs it.

#[allow(dead_code)]
#[path = "../../pager-pagerduty/tests/pager/standin.rs"]
mod standin;

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::{CameFrom, Credentials, Request, Response, Verb};
use maykr_core::{Incident, IncidentStatus, Timestamp};
use maykr_daemon::alarms::ALARMS;
use maykr_daemon::{Heeded, Home};
use maykr_git_lab::{Lab, Scratch};
use maykr_testkit::FakePager;
use maykrd::check::{Status, check};
use maykrd::compose::{TheDaemon, compose};
use maykrd::init::init;
use maykrd::run::{clock, run};
use serde_json::{Value, json};
use standin::Standin;

/// A throwaway home with the Project `widget`.
struct Site {
    scratch: Scratch,
    /// What is in the key file.
    key: String,
}

impl Site {
    /// A home whose programs are these. Every other one it names is a
    /// program that says a version when it is asked as git is, and fails.
    fn new(programs: &[(&str, &Path)], remote: &Path) -> Self {
        let site = Self {
            scratch: Scratch::new("alarms"),
            key: standin::a_key(),
        };
        let at = |name: &str| site.path(name).display().to_string();
        site.write(
            "fails",
            "#!/bin/sh\necho 'git version 2.50.0'\nexit 1\n",
            0o755,
        );
        site.write("pager.key", &format!("{}\n", site.key), 0o600);
        site.write("config/daemon.toml", "trust = \"none\"\n", 0o600);
        fs::create_dir_all(site.path("arena")).unwrap();
        let arena = format!(
            "[[arena]]\nname = \"workshop\"\ncapabilities = [\"daemon\", \"build\"]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"socket:{}\"\n",
            at("arena"),
            at("work"),
            at("no-mux.sock")
        );
        site.write("config/arenas.toml", &arena, 0o600);
        let mut tools = "path = [\"/usr/bin\", \"/bin\"]\n".to_owned();
        for name in ["store", "mux", "git", "maykr", "shim", "proof"] {
            let given = programs.iter().find(|(given, _)| *given == name);
            let program = given.map_or_else(|| at("fails"), |(_, path)| path.display().to_string());
            tools.push_str(&format!("{name} = \"{program}\"\n"));
        }
        tools.push_str(&format!("\n[harness]\nclaude = \"{}\"\n", at("fails")));
        site.write("config/tools.toml", &tools, 0o600);
        init(&site.home(), Some(&"widget".parse().unwrap())).unwrap();
        let limits = "cap = 3\nreceipt_deadline = 60\nlease = 600\nmax_starts = 3\n";
        site.write("config/projects/widget/limits.toml", limits, 0o600);
        let gate = "command = [\"/bin/sh\", \"-c\", \"exit 1\"]\ntime_limit = 60\n";
        site.write("config/projects/widget/gate.toml", gate, 0o600);
        let forge = format!("remote = \"{}\"\n", remote.display());
        site.write("config/projects/widget/forge.toml", &forge, 0o600);
        site
    }

    /// A home that is read and in which nothing is run.
    fn read_only() -> Self {
        Self::new(&[], Path::new("/no/such/remote.git"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    fn home(&self) -> Home {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        Home::from_env(var).unwrap()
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

    /// The incidents of the service `PTEST01` at this pager are for the
    /// Project `widget`.
    fn asks(&self, api: &str) {
        let key = self.path("pager.key");
        let text = format!(
            "api = \"{api}\"\nkey = \"{}\"\n\n[services.PTEST01]\nproject = \"widget\"\n",
            key.display()
        );
        self.write("config/alarms.toml", &text, 0o600);
    }
}

fn incident(status: IncidentStatus) -> Incident {
    FakePager::sample("PQ7TEST00000AB", status)
}

/// Everything the intake has to do at this time: the lines for the log.
fn settle(daemon: &mut TheDaemon, now: Timestamp) -> Vec<String> {
    let mut lines = Vec::new();
    let begun = Instant::now();
    loop {
        assert!(begun.elapsed() < Duration::from_secs(120), "{lines:?}");
        match daemon.heed(now) {
            Heeded::Nothing => return lines,
            Heeded::Waits => thread::sleep(Duration::from_millis(5)),
            Heeded::Did(line) => lines.extend(line),
        }
    }
}

/// What the Slayer gets for a request about `widget`. The call comes by the
/// socket in the daemon's home.
fn ask(daemon: &mut TheDaemon, verb: Verb) -> Value {
    let request = Request::new(verb).in_project("widget".parse().unwrap());
    let by_the_socket = Credentials {
        from: CameFrom::Socket,
        ..Credentials::none()
    };
    let answer = daemon.answer(&request, &by_the_socket, clock());
    match answer.response {
        Response::Done(reply) => serde_json::to_value(reply).unwrap(),
        Response::Refused(error) => panic!("refused: {error:?}"),
    }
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

#[test]
fn without_the_file_no_pager_is_asked() {
    let site = Site::read_only();
    let now = Timestamp::from_unix_millis(1_798_000_000_000);
    let mut composed = compose(&site.home()).expect("a daemon");
    assert!(matches!(composed.daemon.heed(now), Heeded::Nothing));
    let report = check(&site.home());
    let said = report.about(ALARMS);
    assert_eq!(said.len(), 1, "{report}");
    assert_eq!(said[0].status, Status::Note);
    assert!(said[0].message.contains("no pager is asked"), "{report}");
    for entry in ["api", "key", "[services.<id>]", "project"] {
        assert!(said[0].fix.contains(entry), "{report}");
    }

    // With the file it is, with the key of the file, when a daemon starts.
    let pager = Standin::start(&site.key);
    site.asks(pager.address());
    let mut composed = compose(&site.home()).expect("a daemon");
    settle(&mut composed.daemon, now);
    let asked = pager.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].path, "/incidents");
    let key = format!("Token token={}", site.key);
    assert_eq!(asked[0].header("authorization"), key);
}

#[test]
fn a_file_of_alarms_that_is_refused_stops_the_daemon_and_is_said_by_the_check() {
    let cases = [
        ("every = 60\napi = \"https://pager.example\"", "every"),
        ("api = \"http://pager.example\"", "no address of a pager"),
    ];
    for (head, says) in cases {
        let site = Site::read_only();
        let key = site.path("pager.key").display().to_string();
        site.write(
            "config/alarms.toml",
            &format!("{head}\nkey = \"{key}\"\n"),
            0o600,
        );

        let Err(refused) = compose(&site.home()) else {
            panic!("a daemon with {head}");
        };
        assert!(refused.contains(ALARMS), "{refused}");
        assert!(refused.contains(says), "{refused}");

        let report = check(&site.home());
        let said = report.about(ALARMS);
        assert_eq!(said.len(), 1, "{report}");
        assert_eq!(said[0].status, Status::Wrong);
        assert!(said[0].message.contains(says), "{report}");
        assert_eq!(said[0].fix, "correct the file");
    }
}

/// None of this stops the daemon: it starts and tells the Slayer.
#[test]
fn what_keeps_an_alarm_from_being_heard_gets_one_line_with_what_to_do() {
    let asking = || {
        let site = Site::read_only();
        site.asks("https://pager.example");
        site
    };
    let said = |site: &Site| {
        let report = check(&site.home());
        assert!(!report.to_string().contains(&site.key), "the key is shown");
        let lines = report.about(ALARMS).into_iter().cloned();
        lines.collect::<Vec<_>>()
    };
    // Nothing is wrong: which pager is asked is there to be seen.
    let site = asking();
    let lines = said(&site);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].status, Status::Ok);
    assert!(lines[0].message.contains("https://pager.example"));

    type Breaks = fn(&Site);
    let cases: [(Breaks, Status, &str, &str); 3] = [
        (
            |site| fs::remove_file(site.path("pager.key")).unwrap(),
            Status::Missing,
            "pager.key is not there",
            "read-only key",
        ),
        (
            |site| site.write("pager.key", &site.key, 0o640),
            Status::Wrong,
            "can be read by others",
            "chmod 600",
        ),
        (
            |site| fs::remove_dir_all(site.path("config/projects/widget")).unwrap(),
            Status::Wrong,
            "the service PTEST01 is for the project widget, which is not configured",
            "alarms.toml",
        ),
    ];
    for (breaks, status, says, fix) in cases {
        let site = asking();
        breaks(&site);
        let lines = said(&site);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].status, status, "{lines:?}");
        assert!(lines[0].message.contains(says), "{lines:?}");
        assert!(lines[0].fix.contains(fix), "{lines:?}");
        assert!(compose(&site.home()).is_ok());
    }
}

#[test]
fn the_check_names_a_project_whose_rules_know_no_alarm() {
    let rule = |on: &str, by: &str, kinds: &str| {
        format!(
            "coordinator = \"uac\"\n\n[[rule]]\nid = \"own\"\non = {{ change = \"field_set\"{on} }}\nby = [\"{by}\"]\nbead = {{ kinds = [{kinds}] }}\nreaction = \"summon\"\ntarget = {{ to = \"coordinator\" }}\nreason = \"See.\"\nbound = {{ max = 3, then = \"notify_slayer\" }}\n"
        )
    };
    let rang = ", field = \"metadata.alarm.rang\"";
    let cases = [
        ("coordinator = \"uac\"\n".to_owned(), false),
        (rule(rang, "human", ""), false),
        (rule(rang, "system", "\"task\""), false),
        (rule(", field = \"metadata.answer\"", "system", ""), false),
        (rule(rang, "system", "\"bug\""), true),
        (rule("", "system", ""), true),
    ];
    for (rules, hears) in cases {
        let site = Site::read_only();
        site.asks("https://pager.example");
        site.write("config/projects/widget/rules.toml", &rules, 0o600);
        let report = check(&site.home());
        let said = report.about(ALARMS);
        assert_eq!(said.len(), 1, "{report}");
        if hears {
            assert_eq!(said[0].status, Status::Ok, "{rules}\n{report}");
            continue;
        }
        assert_eq!(said[0].status, Status::Wrong, "{rules}\n{report}");
        let says = "the rules of the project widget know no alarm";
        assert!(said[0].message.contains(says), "{report}");
        // Where to copy the rule from, and where to.
        assert!(said[0].fix.contains("rule/default.toml"), "{report}");
        assert!(said[0].fix.contains("rules.toml"), "{report}");
    }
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

/// The real work store counts the bytes of a title and takes none that is
/// too long. Here every character of every text has four of them, and the
/// id is the longest there is.
#[test]
#[ignore = "full check: needs the real bd and git"]
fn the_work_store_takes_the_longest_texts_an_incident_can_have() {
    let Some(tool) = store_tool() else {
        return;
    };
    let lab = Lab::new("alarms-wide");
    let site = Site::new(&[("store", &tool), ("git", lab.program())], &lab.remote());
    let pager = Standin::start(&site.key);
    site.asks(pager.address());
    let project = "widget".parse().unwrap();
    let mut composed = compose(&site.home()).expect("a daemon");
    ask(&mut composed.daemon, Verb::ProjectAdd { project });
    let wide = |chars: usize| "\u{20000}".repeat(chars);
    pager.put(&Incident {
        changed: wide(100),
        title: wide(1000),
        service_name: wide(300),
        urgency: wide(60),
        created: wide(100),
        address: wide(600),
        ..FakePager::sample(&"Q".repeat(64), IncidentStatus::Triggered)
    });

    let lines = settle(&mut composed.daemon, clock());

    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].ends_with(" rings"), "{lines:?}");
}

/// The whole way, over the real work store. The daemon that runs files the
/// incident and wakes the coordinating role, which finds no mux here. The
/// one that is started after it finds the bead again, closes it, and opens
/// it when the incident rings again.
#[test]
#[ignore = "full check: needs the real bd and git"]
fn an_incident_wakes_the_uac_over_one_bead_for_every_daemon_and_no_log_holds_its_text() {
    let Some(tool) = store_tool() else {
        return;
    };
    let lab = Lab::new("alarms-remote");
    let site = Site::new(&[("store", &tool), ("git", lab.program())], &lab.remote());
    let pager = Standin::start(&site.key);
    site.asks(pager.address());
    let project = "widget".parse().unwrap();
    let mut composed = compose(&site.home()).expect("a daemon");
    ask(&mut composed.daemon, Verb::ProjectAdd { project });
    drop(composed);

    let ringing = incident(IncidentStatus::Triggered);
    pager.put(&ringing);
    let log = log_until(&site.home(), ":alarm:uac@widget: ");
    // Behind the time.
    let mut lines = log.lines().filter_map(|line| line.split_once(' '));
    let line = "pager: project widget: the incident of ";
    let rang = lines.find_map(|(_, said)| said.strip_prefix(line));
    let (bead, rang) = rang.expect(&log).split_once(' ').expect("a bead");
    assert!(rang.starts_with("rings took_ms="), "{log}");
    let texts = [
        &site.key,
        &ringing.title,
        &ringing.service_name,
        &ringing.address,
    ];
    for text in texts {
        assert!(!log.contains(text.as_str()), "{text:?} is in {log}");
    }

    let show = || Verb::Show {
        bead: bead.parse().unwrap(),
    };
    pager.put(&incident(IncidentStatus::Resolved));
    let mut composed = compose(&site.home()).expect("a daemon");
    let shown = ask(&mut composed.daemon, show());
    assert_eq!(shown["kind"], "bug");
    assert_eq!(shown["state"], "open");
    assert_eq!(shown["title"], "Incident PQ7TEST00000AB: disk full");
    assert_eq!(shown["labels"], json!(["alarm"]));
    let now = clock();
    let lines = settle(&mut composed.daemon, now);
    let over = format!("project widget: the incident of {bead} is over");
    assert_eq!(lines, [over]);
    let shown = ask(&mut composed.daemon, show());
    assert_eq!(shown["state"], "closed");
    let status = shown["metadata"]["alarm.status"].as_str().unwrap();
    assert!(status.starts_with("resolved as of "), "{status}");

    pager.put(&Incident {
        changed: "2026-12-25T06:00:00Z".to_owned(),
        ..ringing
    });
    let later = Timestamp::from_unix_millis(now.unix_millis() + 300_000);
    let lines = settle(&mut composed.daemon, later);
    let again = format!("project widget: the incident of {bead} rings");
    assert_eq!(lines, [again]);
    let shown = ask(&mut composed.daemon, show());
    assert_eq!(shown["state"], "open");
    assert_eq!(shown["metadata"]["alarm.rang"], "2026-12-25T06:00:00Z");
}
