//! What a Session needs on an Arena that is not the daemon's host, made
//! there and nowhere else: against an Arena with a file system of its own.

mod scratch;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use scratch::Scratch;
use vega_core::harness_config::Host;
use vega_core::{
    ArenaExec, ArenaName, Call, ExecError, LaunchSpec, Mux, MuxError, Ran, Secret, SessionState,
    Started, SummonId,
};
use vega_daemon::launch::{CONVERSATION, Ground, Place, Placing, session_dir};
use vega_daemon::tools::LocalExec;
use vega_daemon::{ArenaFiles, Launching, RoleSetup, Setup};
use vega_testkit::arena_exec_contract::ArenaExecBench;
use vega_testkit::{FakeHarness, FakeMux, FarArena};

const TOKEN: &str = "launch-token-not-a-secret";

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn ganymede() -> ArenaName {
    "ganymede".parse().expect("an arena name")
}

fn id(seq: u32) -> SummonId {
    let id = format!("{seq}:r4-assign:sentinel@vega/vega-12");
    id.parse().expect("a summon id")
}

fn spec(id: &SummonId) -> LaunchSpec {
    let mut spec = LaunchSpec::for_summon(id, &"vega-12".parse().expect("a bead id"));
    spec.run.token = Some(Secret::new(TOKEN));
    spec
}

/// An Arena below `far/` of a throwaway directory. The daemon's own files
/// lie in `daemon/` beside it, and no command may name them.
fn far(scratch: &Scratch) -> FarArena {
    let root = scratch.path().join("far");
    fs::create_dir_all(root.join("home/agent")).unwrap();
    fs::create_dir_all(scratch.path().join("daemon")).unwrap();
    let exec = LocalExec::new(triton(), root.join("home/agent"));
    let prefix = format!("/vega2-far-{}", std::process::id());
    let daemon = scratch.path().join("daemon");
    FarArena::new(Rc::new(exec), &root, &prefix).forbid(&daemon)
}

fn files(far: &FarArena) -> ArenaFiles {
    ArenaFiles::new(Rc::new(far.clone()), triton())
}

fn mode_of(path: &Path) -> u32 {
    let meta = fs::metadata(path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    meta.permissions().mode() & 0o777
}

struct Bench {
    _scratch: Scratch,
    exec: Box<dyn ArenaExec>,
}

impl ArenaExecBench for Bench {
    fn exec(&self) -> &dyn ArenaExec {
        &*self.exec
    }

    fn arena(&self) -> ArenaName {
        triton()
    }
}

mod this_host {
    use super::{Bench, LocalExec, Scratch, triton};

    vega_testkit::arena_exec_contract!(|| {
        let scratch = Scratch::new("exec");
        let exec = Box::new(LocalExec::new(triton(), scratch.path().join("home")));
        Box::new(Bench {
            _scratch: scratch,
            exec,
        })
    });
}

mod another_file_system {
    use super::{Bench, Scratch, far};

    vega_testkit::arena_exec_contract!(|| {
        let scratch = Scratch::new("exec");
        let exec = Box::new(far(&scratch));
        Box::new(Bench {
            _scratch: scratch,
            exec,
        })
    });
}

#[test]
#[should_panic(expected = "names")]
fn the_double_refuses_a_command_that_names_a_path_of_the_daemons_host() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let own = scratch.path().join("daemon/state");
    let _ = far.run(&triton(), &Call::new("ls", &[own.to_str().unwrap()]));
}

#[test]
fn a_file_is_written_there_whole_for_its_owner_alone_and_its_text_is_no_argument() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let files = files(&far);
    let dir = far.path("work/vega/sessions/one");
    let file = dir.join("settings");

    files.private_dir(&dir).unwrap();
    files.write_private(&file, "the 'first' text\n").unwrap();
    // Opened up by somebody, and written once more.
    fs::set_permissions(far.real(&file), fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(far.real(&dir), fs::Permissions::from_mode(0o755)).unwrap();
    files.private_dir(&dir).unwrap();
    files.write_private(&file, "the $second text").unwrap();

    let there = far.real(&file);
    assert_eq!(fs::read_to_string(&there).unwrap(), "the $second text");
    assert_eq!((mode_of(&far.real(&dir)), mode_of(&there)), (0o700, 0o600));
    assert_eq!(fs::read_dir(far.real(&dir)).unwrap().count(), 1);
    for call in far.calls() {
        let shown = format!("{:?}{:?}", call.args, call.env);
        assert!(
            !shown.contains("text\\n") && !shown.contains("$second"),
            "{shown}"
        );
    }
    assert!(!far.leaked());
}

/// A connection that breaks off in the middle of a text.
struct Broken(FarArena);

impl ArenaExec for Broken {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut call = call.clone();
        if let Some(text) = &mut call.stdin {
            text.truncate(text.len() / 2);
        }
        self.0.run(arena, &call)
    }
}

#[test]
fn half_a_text_never_takes_the_place_of_a_file() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let dir = far.path("work");
    let file = dir.join("settings");
    files(&far).private_dir(&dir).unwrap();
    files(&far).write_private(&file, "whole").unwrap();

    let broken = ArenaFiles::new(Rc::new(Broken(far.clone())), triton());
    let refused = broken.write_private(&file, "another text").unwrap_err();

    assert!(refused.contains("did not arrive whole"), "{refused}");
    assert_eq!(fs::read_to_string(far.real(&file)).unwrap(), "whole");
    assert_eq!(fs::read_dir(far.real(&dir)).unwrap().count(), 1);
}

#[test]
fn a_program_is_looked_for_there_and_not_here() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let program = far.path("bin/vega");
    let plain = far.path("bin/plain");
    fs::create_dir_all(far.real(&far.path("bin"))).unwrap();
    for path in [&program, &plain] {
        fs::write(far.real(path), "#!/bin/sh\n").unwrap();
    }
    fs::set_permissions(far.real(&program), fs::Permissions::from_mode(0o755)).unwrap();
    let gone = far.path("bin/git");

    let lacking = files(&far).lacking(&[&program, &gone, &plain]).unwrap();

    assert_eq!(lacking, [gone.as_path(), plain.as_path()]);
    assert_eq!(files(&far).lacking(&[]).unwrap(), Vec::<&Path>::new());
}

/// Places the sessions of `triton` on the other file system and every
/// other on this one.
struct Two {
    far: FarArena,
    here: PathBuf,
    cleared: Rc<RefCell<Vec<(SummonId, bool)>>>,
}

impl Placing for Two {
    fn place(
        &mut self,
        arena: &ArenaName,
        _: &SummonId,
        _: &LaunchSpec,
        dir: &Path,
    ) -> Result<Place, String> {
        let away = *arena == triton();
        if away {
            assert!(dir.starts_with(self.far.path("work")), "{dir:?}");
        }
        Ok(Place {
            work_dir: if away {
                self.far.path("work/tree")
            } else {
                self.here.join("tree")
            },
            host: Host {
                home: if away {
                    self.far.path("home/agent")
                } else {
                    self.here.join("home")
                },
            },
            env: BTreeMap::new(),
            daemon: away.then(|| "tcp:100.64.0.5:7411".to_owned()),
        })
    }

    fn ground(&self, arena: &ArenaName) -> Option<Ground> {
        (*arena == triton()).then(|| Ground {
            files: files(&self.far),
            sessions: self.far.path("work/sessions"),
        })
    }

    fn clear(&mut self, _: &ArenaName, id: &SummonId, seat_is_free: bool) -> Result<(), String> {
        self.cleared.borrow_mut().push((id.clone(), seat_is_free));
        Ok(())
    }
}

struct Stage {
    scratch: Scratch,
    far: FarArena,
    mux: FakeMux,
    here: FakeHarness,
    there: FakeHarness,
    cleared: Rc<RefCell<Vec<(SummonId, bool)>>>,
    launching: Launching<FakeMux, FakeHarness>,
}

fn stage() -> Stage {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let daemon = scratch.path().join("daemon");
    let mux = FakeMux::new();
    let (here, there) = (FakeHarness::new(), FakeHarness::new());
    let cleared = Rc::default();
    let role = RoleSetup {
        prompt: "You are the test's sentinel.\n".to_owned(),
        harness: "fake".to_owned(),
        model: None,
        may: Vec::new(),
        asks: false,
        needs: Vec::new(),
        profile: Default::default(),
    };
    let setup = Setup {
        roles: BTreeMap::from([("sentinel".parse().unwrap(), role)]),
        sessions: daemon.join("sessions"),
        work_dir: daemon.join("nowhere"),
        host: Host {
            home: daemon.join("nobody"),
        },
        daemon: "unix:/run/vega2/daemon.sock".to_owned(),
        salt: Box::new(|| 7),
    };
    let launching = Launching::new(mux.clone(), here.clone(), setup)
        .placing(Box::new(Two {
            far: far.clone(),
            here: daemon,
            cleared: Rc::clone(&cleared),
        }))
        .harness_on(triton(), there.clone());
    Stage {
        scratch,
        far,
        mux,
        here,
        there,
        cleared,
        launching,
    }
}

#[test]
fn everything_of_a_session_on_another_arena_is_made_there_and_nothing_here() {
    let mut stage = stage();
    let id = id(42);

    let started = stage.launching.start(&triton(), &id, &spec(&id));

    assert_eq!(started, Ok(Started::New));
    let dir = session_dir(&stage.far.path("work/sessions"), &id);
    let there = stage.far.real(&dir);
    assert_eq!(mode_of(&there), 0o700);
    for file in [FakeHarness::FILE, CONVERSATION] {
        assert_eq!(mode_of(&there.join(file)), 0o600, "{file}");
    }
    // The daemon's own disk has nothing of it: not a file, not a directory.
    let own = stage.scratch.path().join("daemon");
    assert_eq!(fs::read_dir(own).unwrap().count(), 0);
    assert!(!stage.far.leaked());
    // The harness of that Arena trusts the directory there.
    let home = Host {
        home: stage.far.path("home/agent"),
    };
    assert_eq!(stage.there.trusted(&home), [stage.far.path("work/tree")]);
    assert!(stage.here.trusted(&home).is_empty());
    // The token went to the mux, and to no command, no file and no log.
    let run = stage.mux.launched(&triton(), &id).unwrap().run;
    assert_eq!(run.token.as_ref().map(Secret::expose), Some(TOKEN));
    assert_eq!(run.dir, Some(stage.far.path("work/tree")));
    let calls = stage.far.calls();
    assert!(!calls.is_empty());
    assert!(!format!("{calls:?}").contains(TOKEN));
}

#[test]
fn a_session_on_the_daemons_own_host_is_made_here_as_ever() {
    let mut stage = stage();
    let id = id(42);

    stage.launching.start(&ganymede(), &id, &spec(&id)).unwrap();

    let sessions = stage.scratch.path().join("daemon/sessions");
    let dir = session_dir(&sessions, &id);
    assert_eq!(mode_of(&dir.join(FakeHarness::FILE)), 0o600);
    assert!(stage.far.calls().is_empty(), "no command was run for it");
    // Forgotten, its files stay as they always did.
    stage.mux.end(&ganymede(), &id);
    stage.launching.forget(&ganymede(), &id).unwrap();
    assert!(dir.is_dir());
    assert!(stage.cleared.borrow().is_empty());
}

#[test]
fn an_arena_that_cannot_be_reached_starts_nothing() {
    let mut stage = stage();
    stage.far.away(true);
    let id = id(42);

    let refused = stage.launching.start(&triton(), &id, &spec(&id));

    assert!(
        matches!(&refused, Err(MuxError::Failed { reason, .. }) if reason.contains("off the network")),
        "{refused:?}"
    );
    assert_eq!(stage.mux.state(&triton(), &id), SessionState::Absent);
}

#[test]
fn a_session_that_is_forgotten_leaves_nothing_there() {
    let mut stage = stage();
    let (old, new) = (id(42), id(43));
    let dir = |id| {
        stage
            .far
            .real(&session_dir(&stage.far.path("work/sessions"), id))
    };
    let (old_dir, new_dir) = (dir(&old), dir(&new));
    stage.launching.start(&triton(), &old, &spec(&old)).unwrap();
    // One that runs is not forgotten, and keeps what it has.
    stage.launching.forget(&triton(), &old).unwrap();
    assert!(old_dir.is_dir());
    stage.mux.end(&triton(), &old);
    stage.launching.start(&triton(), &new, &spec(&new)).unwrap();

    // An Arena that is away: nothing is forgotten, so it is tried again.
    stage.far.away(true);
    assert!(stage.launching.forget(&triton(), &old).is_err());
    assert_ne!(stage.mux.state(&triton(), &old), SessionState::Absent);
    stage.far.away(false);

    // A later session of the seat still uses its worktree.
    stage.launching.forget(&triton(), &old).unwrap();
    assert!(!old_dir.exists() && new_dir.is_dir());
    assert_eq!(stage.mux.state(&triton(), &old), SessionState::Absent);
    stage.mux.end(&triton(), &new);
    stage.launching.forget(&triton(), &new).unwrap();
    assert!(!new_dir.exists());
    // The first try, the one that was repeated, and the last session.
    let cleared = [(old.clone(), false), (old, false), (new, true)];
    assert_eq!(*stage.cleared.borrow(), cleared);
}
