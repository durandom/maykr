//! The HUD the daemon keeps on its own host: when it is started, when the
//! daemon waits, and what the loop in its terminal does.

mod scratch;

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use maykr_core::{ArenaName, Mux, SessionState, SummonId, Timestamp};
use maykr_daemon::standing::{self, Standing, Stands};
use maykr_daemon::{Chore, Home};
use maykr_engine::HIDDEN_FOR;
use maykr_testkit::FakeMux;
use scratch::Scratch;

fn home(scratch: &Scratch) -> Home {
    let var = |name: &str| match name {
        "MAYKR_CONFIG_DIR" => Some(scratch.path().join("config").display().to_string()),
        "MAYKR_STATE_DIR" => Some(scratch.path().join("state").display().to_string()),
        _ => None,
    };
    let home = Home::from_env(var).unwrap();
    fs::create_dir_all(home.state()).unwrap();
    home
}

fn program(path: &Path, text: &str) {
    // As an installation does it: the new one takes the place in one step.
    let new = path.with_extension("new");
    fs::write(&new, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(&new, path).unwrap();
}

/// A daemon's home, a mux, and the time.
struct Desk {
    scratch: Scratch,
    mux: FakeMux,
    arena: ArenaName,
    standing: Standing<FakeMux>,
    now: u64,
}

impl Desk {
    fn new() -> Self {
        let scratch = Scratch::new("standing");
        program(&scratch.path().join("maykr-hud"), "exit 0");
        let (mux, arena) = (FakeMux::new(), "ganymede".parse().unwrap());
        let standing = keeper(&scratch, &mux, &arena, true);
        Self {
            scratch,
            mux,
            arena,
            standing,
            now: 1_000_000,
        }
    }

    /// Another daemon over the same home.
    fn again(&mut self, on: bool) {
        self.standing = keeper(&self.scratch, &self.mux, &self.arena, on);
    }

    fn turn(&mut self) -> Option<String> {
        self.standing.turn(Timestamp::from_unix_millis(self.now))
    }

    /// The daemon beats every two seconds for so long. Gives what it said.
    fn pass(&mut self, time: Duration) -> Vec<String> {
        let until = self.now + u64::try_from(time.as_millis()).unwrap();
        let mut said = Vec::new();
        while self.now < until {
            self.now += 2000;
            said.extend(self.turn());
        }
        said
    }

    fn starts(&self) -> usize {
        self.mux.started().len()
    }

    fn runs(&self) -> bool {
        self.mux.state(&self.arena, &standing::id()) == SessionState::Running
    }

    fn unreachable(&self) {
        self.mux.make_unreachable(&self.arena);
    }
}

fn keeper(scratch: &Scratch, mux: &FakeMux, arena: &ArenaName, on: bool) -> Standing<FakeMux> {
    let program = scratch.path().join("maykr-hud");
    Standing::new(&home(scratch), mux.clone(), arena.clone(), program, on)
}

const MINUTE: Duration = Duration::from_secs(60);

fn id() -> SummonId {
    standing::id()
}

#[test]
fn the_first_look_starts_one_and_no_later_one_a_second() {
    let mut desk = Desk::new();
    let line = desk.turn().expect("it says so");
    assert!(line.contains("the standing HUD is started"), "{line}");
    assert!(desk.runs());

    assert_eq!(desk.pass(MINUTE * 10), Vec::<String>::new());
    // Nor does a daemon that is started again.
    desk.again(true);
    assert_eq!(desk.pass(MINUTE * 10), Vec::<String>::new());

    assert_eq!(desk.starts(), 1);
}

/// It is no session: nothing of one is in what the terminal runs, but for
/// the names every terminal gets, and those the loop takes away.
#[test]
fn it_is_given_the_program_and_the_socket_and_no_token() {
    let mut desk = Desk::new();
    desk.turn();
    let spec = desk.mux.launched(&desk.arena, &id()).expect("a launch");
    assert_eq!(spec.run.token, None);
    assert_eq!(spec.run.daemon, None);
    assert!(spec.run.env.is_empty(), "{:?}", spec.run.env);
    let socket = home(&desk.scratch).socket();
    let program = desk.scratch.path().join("maykr-hud");
    let last = &spec.run.command[spec.run.command.len() - 2..];
    assert_eq!(last[0], program.display().to_string());
    assert_eq!(last[1], format!("unix:{}", socket.display()));
    assert_eq!(spec.seat.to_string(), "hud@hud");
}

#[test]
fn one_that_ended_is_started_again_at_the_next_look() {
    let mut desk = Desk::new();
    desk.turn();
    // Its shell ended, or the mux's server came back with another in its
    // place: the mux says the same of both.
    desk.mux.end(&desk.arena, &id());
    let said = desk.pass(standing::LOOK * 2);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(desk.runs());
    assert_eq!(desk.starts(), 2);
}

#[test]
fn one_whose_tab_was_closed_waits_until_nothing_can_run_on() {
    let mut desk = Desk::new();
    desk.turn();
    desk.pass(MINUTE);
    desk.mux.close_in_app(&desk.arena, &id());

    let said = desk.pass(HIDDEN_FOR - standing::LOOK);
    assert_eq!(said.len(), 1, "it says once what it waits for: {said:?}");
    assert_eq!(desk.starts(), 1, "too early");
    // The daemon is started again meanwhile, and counts anew.
    desk.again(true);
    desk.pass(HIDDEN_FOR - standing::LOOK);
    assert_eq!(desk.starts(), 1, "the new daemon forgot that one was there");

    desk.pass(standing::LOOK * 3);
    assert_eq!(desk.starts(), 2);
    assert!(desk.runs());
}

#[test]
fn a_close_that_is_undone_brings_no_second_one() {
    let mut desk = Desk::new();
    desk.turn();
    desk.mux.close_in_app(&desk.arena, &id());
    desk.pass(MINUTE);
    desk.mux.undo_close(&desk.arena, &id());
    desk.pass(MINUTE * 5);
    assert_eq!(desk.starts(), 1);
    // And the next time the whole wait begins again.
    desk.mux.close_in_app(&desk.arena, &id());
    desk.pass(HIDDEN_FOR);
    assert_eq!(desk.starts(), 1);
}

/// The state tree was put back from a copy, or another daemon started it.
#[test]
fn one_that_is_found_running_is_waited_for_like_one_that_was_started() {
    let mut desk = Desk::new();
    desk.turn();
    fs::remove_file(home(&desk.scratch).state().join("standing-hud")).unwrap();
    desk.pass(MINUTE);
    desk.mux.close_in_app(&desk.arena, &id());
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 1);
}

#[test]
fn the_wait_begins_anew_when_somebody_elses_hud_was_seen_meanwhile() {
    let mut desk = Desk::new();
    let place = standing::place();
    desk.turn();
    desk.mux.vanish(&desk.arena, &id());
    desk.pass(MINUTE);
    desk.mux
        .open_by_hand(&desk.arena, &place, "the old loop", None);
    desk.pass(standing::LOOK * 2);
    desk.mux.close_by_hand(&desk.arena, &place);
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 1);
}

#[test]
fn switched_off_the_terminal_of_one_that_ended_goes_too() {
    let mut desk = Desk::new();
    desk.turn();
    desk.mux.end(&desk.arena, &id());
    desk.again(false);
    desk.turn();
    let state = desk.mux.state(&desk.arena, &id());
    assert_eq!(state, SessionState::Absent);
}

#[test]
fn a_clock_that_jumps_ahead_does_not_end_the_wait_and_one_set_back_does_not_stop_the_looks() {
    let mut desk = Desk::new();
    desk.turn();
    desk.mux.vanish(&desk.arena, &id());
    desk.pass(standing::LOOK * 2);
    desk.now += 3_600_000;
    desk.pass(MINUTE / 2);
    assert_eq!(desk.starts(), 1, "an hour passed for the clock alone");

    desk.now -= 3_600_000;
    desk.pass(HIDDEN_FOR * 2);
    assert_eq!(desk.starts(), 2);
}

#[test]
fn a_mux_that_does_not_answer_is_waited_for_and_asked_less_often() {
    let mut desk = Desk::new();
    desk.unreachable();
    let asked = desk.mux.looks().len();
    let said = desk.pass(MINUTE * 5);
    assert_eq!(said.len(), 1, "it is said once: {said:?}");
    assert!(said[0].contains("is not looked after"), "{said:?}");
    assert_eq!(desk.starts(), 0);
    let asked = desk.mux.looks().len() - asked;
    assert!((8..=11).contains(&asked), "{asked} looks in five minutes");

    desk.mux.make_reachable(&desk.arena);
    desk.pass(standing::LOOK_AGAIN * 2);
    assert!(desk.runs());
}

#[test]
fn what_a_person_keeps_in_its_place_is_left_alone_and_named() {
    let mut desk = Desk::new();
    let place = standing::place();
    desk.mux
        .open_by_hand(&desk.arena, &place, "the old loop", None);
    let said = desk.pass(MINUTE * 5);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("the old loop"), "{said:?}");
    assert_eq!(desk.starts(), 0);

    // What they close may run on for a while, like any other.
    desk.mux.close_by_hand(&desk.arena, &place);
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 0, "over a HUD that may still be there");
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 1);
    assert_eq!(desk.mux.stopped(), []);
}

/// What runs in a tab somebody opened. It ends with this value.
struct Tab(Child);

impl Tab {
    /// A shell with this program below it, as a loop somebody made has it.
    fn with(program: &str) -> Self {
        // Only the command of the one below names it.
        let mut shell = Command::new("/bin/sh");
        shell
            .args(["-c", "/bin/sh -c 'read x; :' \"$PROGRAM\"; :"])
            .env("PROGRAM", program)
            .stdin(Stdio::piped());
        let shell = shell.spawn().expect("a shell");
        // The one below it takes a moment.
        std::thread::sleep(Duration::from_millis(200));
        Self(shell)
    }

    fn pid(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        // The end of their input ends both.
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

/// A tab of a person, or an agent of a Project that is called like the
/// place: no HUD runs there, so nothing is there twice.
#[test]
fn what_is_no_hud_beside_its_place_does_not_keep_it_away() {
    let place = standing::place();
    let tab = Tab::with("notes");
    for was_there in [false, true] {
        let mut desk = Desk::new();
        if was_there {
            desk.turn();
        }
        desk.mux
            .open_by_hand(&desk.arena, &place, "notes", tab.pid());
        desk.mux.close_in_app(&desk.arena, &id());
        let before = desk.starts();
        // A loop somebody made may be between two runs of its HUD.
        desk.pass(HIDDEN_FOR - standing::LOOK);
        assert_eq!(desk.starts(), before, "too early");
        desk.pass(standing::LOOK * 3);
        assert_eq!(desk.starts(), before + 1);
        assert!(desk.runs());
        assert_eq!(desk.mux.stopped(), []);
    }
}

/// A loop somebody made, or the daemon's own under a name a person gave its
/// terminal.
#[test]
fn a_hud_that_runs_in_its_place_under_another_name_is_not_doubled() {
    let place = standing::place();
    let mut desk = Desk::new();
    desk.turn();
    desk.mux.vanish(&desk.arena, &id());
    let tab = Tab::with("/some where/maykr-hud");
    desk.mux
        .open_by_hand(&desk.arena, &place, "mine", tab.pid());
    let said = desk.pass(MINUTE * 5);
    assert_eq!(desk.starts(), 1);
    assert!(said.len() == 1 && said[0].contains("mine"), "{said:?}");

    // It ends, and in the terminal something else runs.
    drop(tab);
    let tab = Tab::with("notes");
    desk.mux.close_by_hand(&desk.arena, &place);
    desk.mux
        .open_by_hand(&desk.arena, &place, "mine", tab.pid());
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 1);
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 2);
}

#[test]
fn a_start_whose_answer_is_lost_is_not_made_twice_and_one_that_failed_is_made_again() {
    let mut desk = Desk::new();
    desk.mux.starts_without_a_word(&desk.arena, true);
    let said = desk.turn().expect("it says so");
    assert!(said.contains("is not started"), "{said}");
    desk.mux.starts_without_a_word(&desk.arena, false);
    desk.pass(MINUTE * 5);
    assert_eq!(desk.starts(), 1);

    let mut desk = Desk::new();
    desk.mux.starts_nothing(&desk.arena, true);
    desk.turn();
    desk.mux.starts_nothing(&desk.arena, false);
    // The daemon dies there. The next one cannot know that it failed.
    desk.again(true);
    desk.pass(MINUTE);
    assert!(!desk.runs(), "it may run where nobody sees it");
    desk.pass(MINUTE);
    assert!(desk.runs());
}

/// Switched off within the minute in which a person can bring it back.
#[test]
fn switched_off_while_its_closed_tab_can_come_back_it_goes_when_it_does() {
    let mut desk = Desk::new();
    desk.turn();
    desk.mux.close_in_app(&desk.arena, &id());
    desk.again(false);
    desk.pass(MINUTE);
    desk.mux.undo_close(&desk.arena, &id());
    desk.pass(MINUTE);
    assert!(!desk.runs());
    let asked = desk.mux.looks().len();
    desk.pass(MINUTE * 5);
    assert_eq!(desk.mux.looks().len(), asked, "and that was all");
}

/// Somebody has opened a tab beside it: that is no reason to give it up.
#[test]
fn a_tab_beside_it_does_not_matter_while_it_is_there() {
    let mut desk = Desk::new();
    desk.turn();
    let place = standing::place();
    desk.mux.open_by_hand(&desk.arena, &place, "a shell", None);
    assert_eq!(desk.pass(MINUTE), Vec::<String>::new());
    desk.mux.end(&desk.arena, &id());
    desk.pass(MINUTE);
    assert_eq!(desk.starts(), 2);
}

#[test]
fn without_the_program_the_mux_is_not_even_asked() {
    let mut desk = Desk::new();
    fs::remove_file(desk.scratch.path().join("maykr-hud")).unwrap();
    let said = desk.pass(MINUTE);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("maykr-hud is not there"), "{said:?}");
    assert_eq!(desk.mux.looks(), []);

    program(&desk.scratch.path().join("maykr-hud"), "exit 0");
    desk.pass(standing::LOOK * 2);
    assert!(desk.runs());
}

#[test]
fn switched_off_the_one_that_was_started_goes_and_nothing_else_is_asked() {
    let mut desk = Desk::new();
    desk.again(false);
    assert_eq!(desk.pass(MINUTE), Vec::<String>::new());
    assert_eq!(desk.mux.looks(), [], "none was ever started here");

    desk.again(true);
    desk.turn();
    desk.again(false);
    // The mux is away at first: it stays, and goes later.
    desk.unreachable();
    let said = desk.pass(MINUTE);
    assert!(said[0].contains("stays"), "{said:?}");
    desk.mux.make_reachable(&desk.arena);
    let said = desk.pass(MINUTE);
    assert_eq!(said, ["the standing HUD is switched off and gone"]);
    assert!(!desk.runs());
    assert_eq!(desk.starts(), 1);

    let asked = desk.mux.looks().len();
    desk.pass(MINUTE);
    assert_eq!(desk.mux.looks().len(), asked);
}

#[test]
fn a_look_says_how_it_stands_and_changes_nothing() {
    let mut desk = Desk::new();
    let stands = |desk: &Desk| standing::stands(&desk.mux, &desk.arena, Path::new("maykr-hud"));
    assert_eq!(stands(&desk), Stands::Gone { alone: true });
    let place = standing::place();
    desk.mux.open_by_hand(&desk.arena, &place, "a shell", None);
    assert!(matches!(stands(&desk), Stands::InTheWay(others) if others.len() == 1));
    desk.mux.close_by_hand(&desk.arena, &place);
    assert_eq!(desk.starts(), 0);
    desk.turn();
    assert_eq!(stands(&desk), Stands::Runs);
    desk.mux.end(&desk.arena, &id());
    assert_eq!(stands(&desk), Stands::Ended);
    desk.unreachable();
    assert!(matches!(stands(&desk), Stands::Unknown(_)));
}

// The loop, with a stand-in for the HUD that writes down what it finds.

/// The loop in a process group of its own, as a terminal has it.
struct Loop {
    shell: Child,
    dir: PathBuf,
}

impl Loop {
    fn start(dir: &Path) -> Self {
        Self::start_in(dir, "exec \"$@\"", "/bin/sh")
    }

    /// With this shell, started so by another one.
    fn start_in(dir: &Path, how: &str, with: &str) -> Self {
        let spec = standing::spec(&dir.join("maykr-hud"), "unix:/nowhere/maykrd.sock");
        let command = &spec.run.command;
        let mut shell = Command::new("/bin/sh");
        shell
            .args(["-c", how, "sh", with])
            .args(&command[1..])
            // No text: what reads the environment must get over it.
            .env("BYTES", OsStr::from_bytes(b"\xff\xfe"))
            .envs([
                ("MAYKR_TOKEN", "no-token-at-all"),
                ("MAYKR_TOKEN_FILE", "/nowhere"),
                ("MAYKR_PROJECT", "other"),
                ("MAYKR_SOMETHING_NEW", "1"),
                ("MAYKR_DAEMON", "unix:/another.sock"),
            ])
            .envs(spec.environment())
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(fs::File::create(dir.join("screen")).unwrap())
            .stderr(Stdio::null());
        Self {
            shell: shell.spawn().expect("a shell"),
            dir: dir.to_owned(),
        }
    }

    fn screen(&self) -> String {
        fs::read_to_string(self.dir.join("screen")).unwrap_or_default()
    }

    fn wait(&self, what: &str, limit: Duration, done: impl Fn(&str) -> bool) -> Duration {
        let asked = Instant::now();
        loop {
            let screen = self.screen();
            if done(&screen) {
                return asked.elapsed();
            }
            assert!(asked.elapsed() < limit, "waited for {what}:\n{screen}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        let _ = self.shell.kill();
        let _ = self.shell.wait();
    }
}

/// What /bin/sh is on one host or another, where it is on this one.
fn shells() -> impl Iterator<Item = &'static str> {
    let all = ["/bin/sh", "/bin/dash", "/bin/bash"].into_iter();
    all.filter(|shell| Path::new(shell).exists())
}

#[test]
fn nothing_of_a_session_reaches_the_hud() {
    let scratch = Scratch::new("loop");
    for with in shells() {
        let dir = scratch.path().join(format!("a b'c$ {}", with.len()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("maykr-hud");
        program(
            &path,
            "env | LC_ALL=C grep -a MAYKR_ | sort; echo done; exec sleep 5",
        );
        let shell = Loop::start_in(&dir, "exec \"$@\"", with);
        shell.wait("the HUD", Duration::from_secs(10), |s| s.contains("done"));
        assert_eq!(
            shell.screen(),
            format!(
                "MAYKR_DAEMON=unix:/nowhere/maykrd.sock\nMAYKR_HUD_PROGRAM={}\ndone\n",
                path.display()
            ),
            "{with}"
        );
    }
}

/// A server of the mux that ignores the hang-up hands that on: then nothing
/// but its writing tells the loop that its terminal is gone.
#[test]
fn a_loop_whose_terminal_is_gone_ends() {
    let scratch = Scratch::new("loop");
    program(&scratch.path().join("maykr-hud"), "exit 1");
    let gone = "trap '' PIPE; \"$@\" | :";
    for with in shells() {
        let mut shell = Loop::start_in(scratch.path(), gone, with);
        let asked = Instant::now();
        while shell.shell.try_wait().unwrap().is_none() {
            assert!(asked.elapsed() < Duration::from_secs(10), "{with} goes on");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
#[ignore = "full check: waits for seconds"]
fn after_its_end_the_program_that_is_installed_then_starts_within_two_seconds() {
    let scratch = Scratch::new("loop");
    let path = scratch.path().join("maykr-hud");
    let quits = format!(
        "echo old; while [ ! -e '{}/q' ]; do sleep 0.05; done",
        scratch.path().display()
    );
    program(&path, &quits);
    let shell = Loop::start(scratch.path());
    let limit = Duration::from_secs(10);
    shell.wait("the old one", limit, |screen| screen == "old\n");
    program(&path, "echo new; exec sleep 30");
    fs::write(scratch.path().join("q"), "").unwrap();
    let took = shell.wait("the new one", limit, |screen| screen == "old\nnew\n");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
#[ignore = "full check: waits for seconds"]
fn one_that_fails_at_once_is_tried_less_and_less_and_its_error_stays() {
    let scratch = Scratch::new("loop");
    program(
        &scratch.path().join("maykr-hud"),
        "echo 'the config is broken'; exit 3",
    );
    let shell = Loop::start(scratch.path());
    let fails = |n| move |s: &str| s.matches("ended with 3").count() == n;
    let limit = Duration::from_secs(20);
    shell.wait("a failure", limit, fails(1));
    let second = shell.wait("a second one", limit, fails(2));
    let third = shell.wait("a third one", limit, fails(3));
    assert!(second >= Duration::from_millis(1800), "{second:?}");
    assert!(third >= Duration::from_millis(3800), "{third:?}");
    let screen = shell.screen();
    assert_eq!(screen.matches("the config is broken").count(), 3);
    for pause in ["again in 2 s", "again in 4 s", "again in 8 s"] {
        assert!(screen.contains(pause), "{screen}");
    }
    // Nothing clears the screen the error is on.
    assert!(!screen.contains("\x1b[2J") && !screen.contains("\x1bc"));
}

/// The waits, with a clock and a sleep that take no time.
#[test]
fn the_wait_doubles_up_to_half_a_minute_and_begins_anew_after_a_run_that_was_none_of_those() {
    let scratch = Scratch::new("loop");
    let dir = scratch.path();
    fs::write(dir.join("runs"), "").unwrap();
    fs::write(dir.join("clock"), "1000").unwrap();
    program(&dir.join("sleep"), ":");
    program(&dir.join("date"), &format!("cat '{}/clock'", dir.display()));
    // Six failures, a quit, two failures, and one after ten seconds.
    let runs = format!(
        "cd '{}'; echo >>runs; case $(($(wc -l <runs))) in 7) exit 0;; 10) echo 1010 >clock; exit 1;; \
         11) echo done; exec /bin/sleep 30;; esac; exit 1",
        dir.display()
    );
    program(&dir.join("maykr-hud"), &runs);
    let path = format!("PATH='{}':$PATH exec \"$@\"", dir.display());
    let shell = Loop::start_in(dir, &path, "/bin/sh");
    shell.wait("the last run", Duration::from_secs(20), |s| {
        s.contains("done")
    });
    let screen = shell.screen();
    let waits = screen.split("again in ").skip(1);
    let waits: Vec<_> = waits.map(|rest| rest.split(' ').next().unwrap()).collect();
    assert_eq!(waits, ["2", "4", "8", "16", "30", "30", "2", "4", "2"]);
}

#[test]
fn ctrl_c_in_a_wait_does_not_end_the_loop() {
    let scratch = Scratch::new("loop");
    program(&scratch.path().join("maykr-hud"), "exit 3");
    for with in shells() {
        let shell = Loop::start_in(scratch.path(), "exec \"$@\"", with);
        let fails = |n| move |s: &str| s.matches("ended with 3").count() >= n;
        let limit = Duration::from_secs(20);
        shell.wait("a failure", limit, fails(1));
        let group = format!("-{}", shell.shell.id());
        let sent = Command::new("/bin/kill")
            .args(["-INT", "--", &group])
            .status();
        assert!(sent.unwrap().success());
        shell.wait("another run", limit, fails(2));
    }
}

#[test]
fn the_loop_is_a_script_every_shell_can_read() {
    let mut check = Command::new("/bin/sh")
        .args([
            "-n",
            "-c",
            &standing::spec(Path::new("/x"), "y").run.command[2],
        ])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    check
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut said)
        .unwrap();
    assert!(check.wait().unwrap().success(), "{said}");
}
