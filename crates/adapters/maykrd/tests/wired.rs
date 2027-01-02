//! What `compose` hands the daemon, where nothing but a daemon that is
//! composed can show that it was handed over: the Arenas it looks after, and
//! the clock nobody sets. What the daemon does with them is proved on fakes,
//! in `maykr-daemon` and `maykr-api`.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use maykr_daemon::Home;
use maykr_git_lab::Scratch;
use maykrd::compose::compose;
use maykrd::init::init;
use maykrd::run::clock;

/// A home with no Project, whose Arena triton is another host. The program
/// that goes there writes a line into `asked` and comes back with nothing.
struct Site(Scratch);

impl Site {
    fn new() -> Self {
        let site = Self(Scratch::new("wired"));
        let at = |name: &str| site.path(name).display().to_string();
        fs::create_dir_all(site.path("config")).unwrap();
        fs::create_dir_all(site.path("arena")).unwrap();
        for (name, text) in [
            ("fails", "#!/bin/sh\nexit 1\n".to_owned()),
            (
                "ssh",
                format!(
                    "#!/bin/sh\necho asked >>'{}'\necho 'no route' >&2\nexit 255\n",
                    at("asked")
                ),
            ),
        ] {
            maykr_testkit::put_program(site.path(name), text);
        }
        let arenas = format!(
            "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"daemon\"]\nhome = \"{0}\"\nwork = \"{1}\"\nmux = \"own\"\n\n\
             [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\nhome = \"/home/agent\"\nwork = \"/work\"\nmux = \"own\"\nreach = \"ssh:agent@triton.invalid\"\ndaemon = \"tcp:100.64.0.5:7411\"\n",
            at("arena"),
            at("work"),
        );
        let fails = at("fails");
        let tools = format!(
            "store = \"{fails}\"\nmux = \"{fails}\"\ngit = \"{fails}\"\nmaykr = \"{fails}\"\nshim = \"{fails}\"\nguard = \"{fails}\"\nproof = \"{fails}\"\npath = [\"/usr/bin\", \"/bin\"]\nssh = \"{}\"\n\n[harness]\nclaude = \"{fails}\"\n\n\
             [arena.triton]\nmux = \"/bin/mux\"\ngit = \"/bin/git\"\nmaykr = \"/bin/maykr\"\nshim = \"/bin/maykr-shim\"\nguard = \"/bin/guard\"\npath = [\"/usr/bin\", \"/bin\"]\n\n[arena.triton.harness]\nclaude = \"/bin/harness\"\n",
            at("ssh"),
        );
        for (name, text) in [
            ("arenas.toml", arenas.as_str()),
            ("tools.toml", &tools),
            ("daemon.toml", "listen = \"127.0.0.1:7411\"\nhud = false\n"),
        ] {
            fs::write(site.path("config").join(name), text).unwrap();
        }
        init(&site.home(), None).unwrap();
        site
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn home(&self) -> Home {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        Home::from_env(var).unwrap()
    }
}

fn lines(path: &Path) -> usize {
    fs::read_to_string(path).unwrap_or_default().lines().count()
}

/// The way to an Arena on another host is the one the configuration names,
/// and it is watched: one that does not answer is said once, and is then
/// left alone and not asked at every look.
#[test]
fn an_arena_on_another_host_that_does_not_answer_is_said_and_left_alone() {
    let site = Site::new();
    let mut daemon = compose(&site.home()).expect("a daemon").daemon;

    let said = daemon.look(clock()).expect("a line for the log");

    let away = "arena triton: it does not answer and is left alone for ";
    assert!(said.contains(away), "{said}");
    let asked = lines(&site.path("asked"));
    assert_eq!(asked, 1);
    for _ in 0..3 {
        assert_eq!(daemon.look(clock()), None);
    }
    assert_eq!(lines(&site.path("asked")), asked);
}

/// By it a beat knows that a clock that jumped ahead did not wait: without
/// it a tab a person just closed would count as gone for long, and its
/// session would be started a second time.
#[test]
fn the_daemon_has_a_clock_beside_the_one_of_the_wall_and_it_goes_on() {
    let site = Site::new();
    let daemon = compose(&site.home()).expect("a daemon").daemon;
    let time = || daemon.api().steady_time().expect("a steady clock");

    let before = time();
    thread::sleep(Duration::from_millis(5));

    assert!(time() >= before + Duration::from_millis(5));
}
