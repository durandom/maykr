//! What a Session needs on an Arena that is not the daemon's host, made
//! there and nowhere else: against an Arena with a file system of its own.

mod scratch;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::harness_config::{Host, Profile};
use maykr_core::{
    ArenaExec, ArenaName, Call, CheckReport, ExecError, GuardCall, LaunchSpec, Mux, MuxError, Ran,
    Secret, SessionState, Started, SummonId, ToolVersion, env,
};
use maykr_daemon::allowed::Allowed;
use maykr_daemon::launch::{
    CONVERSATION, Ground, Place, Placing, TOKEN as TOKEN_FILE, session_dir,
};
use maykr_daemon::tools::{LocalExec, Recipe, Site};
use maykr_daemon::{ArenaFiles, Contacts, Launching, RoleSetup, Setup};
use maykr_testkit::arena_exec_contract::ArenaExecBench;
use maykr_testkit::{Crash, FakeHarness, FakeMux, FarArena};
use scratch::Scratch;

const TOKEN: &str = "launch-token-not-a-secret";

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn ganymede() -> ArenaName {
    "ganymede".parse().expect("an arena name")
}

fn id(seq: u32) -> SummonId {
    let id = format!("{seq}:r4-assign:sentinel@maykr/maykr-12");
    id.parse().expect("a summon id")
}

fn spec(id: &SummonId) -> LaunchSpec {
    let mut spec = LaunchSpec::for_summon(id, &"maykr-12".parse().expect("a bead id"));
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
    let prefix = format!("/maykr-far-{}", std::process::id());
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

    maykr_testkit::arena_exec_contract!(|| {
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

    maykr_testkit::arena_exec_contract!(|| {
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
    let dir = far.path("work/maykr/sessions/one");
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

/// What reading a file there came to, when it did not go well.
struct Cut(Ran);

impl ArenaExec for Cut {
    fn run(&self, _: &ArenaName, _: &Call) -> Result<Ran, ExecError> {
        Ok(self.0.clone())
    }
}

/// What came of the file is on the standard output, and it is the person's.
/// The first line of it is not why nobody could read on.
#[test]
fn a_file_that_was_read_in_part_is_not_repeated_in_the_error() {
    let read = |code, stderr: &str| {
        let ran = Ran {
            code,
            stdout: "{\"apiKeyHelper\": \"NOT-A-REAL-LOGIN\"\n".to_owned(),
            stderr: stderr.to_owned(),
        };
        let files = ArenaFiles::new(Rc::new(Cut(ran)), triton());
        files.read(Path::new("/home/agent/settings.json"))
    };
    for (code, stderr, says) in [
        (Some(1), "", "exit code 1"),
        (Some(255), " \n", "exit code 255"),
        (None, "", "a signal"),
        (Some(1), "cat: broken\n", "cat: broken"),
    ] {
        let refused = read(code, stderr).unwrap_err();
        assert!(refused.contains(says), "{refused}");
        assert!(!refused.contains("NOT-A-REAL-LOGIN"), "{refused}");
    }
    assert!(read(Some(0), "").unwrap().is_some());
}

#[test]
fn a_program_is_looked_for_there_and_not_here() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let program = far.path("bin/maykr");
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
    /// The way to triton's files, and who says whether it is there.
    way: Rc<dyn ArenaExec>,
    contacts: Contacts,
}

/// The guard of a place, which says where it is.
fn guard(of: &str) -> GuardCall {
    GuardCall {
        command: vec![format!("/{of}/guard")],
    }
}

impl Placing for Two {
    fn place(
        &mut self,
        arena: &ArenaName,
        _: &SummonId,
        _: &LaunchSpec,
        dir: &Path,
        _: &Allowed,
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
            guard: guard(if away { "far" } else { "here" }),
            env: BTreeMap::new(),
            daemon: away.then(|| "tcp:100.64.0.5:7411".to_owned()),
        })
    }

    fn reach(&self, arena: &ArenaName) -> Result<(), String> {
        self.contacts.reach(arena)
    }

    fn ground(&self, arena: &ArenaName) -> Option<Ground> {
        (*arena == triton()).then(|| Ground {
            files: ArenaFiles::new(Rc::clone(&self.way), triton()),
            sessions: self.far.path("work/sessions"),
        })
    }
}

struct Stage {
    scratch: Scratch,
    far: FarArena,
    mux: FakeMux,
    here: FakeHarness,
    there: FakeHarness,
    launching: Launching<FakeMux, FakeHarness>,
}

fn stage() -> Stage {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let way = Rc::new(far.clone());
    stage_by(scratch, far, way, Contacts::default())
}

/// The same, reaching triton's files by this way.
fn stage_by(scratch: Scratch, far: FarArena, way: Rc<dyn ArenaExec>, contacts: Contacts) -> Stage {
    let daemon = scratch.path().join("daemon");
    let mux = FakeMux::new();
    let (here, there) = (FakeHarness::new(), FakeHarness::new());
    let role = RoleSetup {
        prompt: "You are the test's sentinel.\n".to_owned(),
        harness: "fake".to_owned(),
        may: Vec::new(),
        asks: false,
        open: None,
        yolo_alone: Vec::new(),
        needs: Vec::new(),
        profiles: BTreeMap::from([("fake".to_owned(), Profile::default())]),
        harnesses: vec![Ok("fake".parse().expect("an entry"))],
    };
    let setup = Setup {
        roles: BTreeMap::from([("sentinel".parse().unwrap(), role)]),
        sessions: daemon.join("sessions"),
        work_dir: daemon.join("nowhere"),
        host: Host {
            home: daemon.join("nobody"),
        },
        guard: guard("nobody"),
        daemon: "unix:/run/maykr/daemon.sock".to_owned(),
        salt: Box::new(|| 7),
    };
    let launching = Launching::new(mux.clone(), here.clone(), setup)
        .placing(Box::new(Two {
            far: far.clone(),
            here: daemon,
            way,
            contacts,
        }))
        .harness_on(triton(), "fake", there.clone());
    Stage {
        scratch,
        far,
        mux,
        here,
        there,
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
    for file in [FakeHarness::FILE, CONVERSATION, TOKEN_FILE] {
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
    // The token is in its one file there. The mux got the path of it, and
    // neither the mux nor the arguments or the environment of a command,
    // nor what a log would show of one, has the token.
    let run = stage.mux.launched(&triton(), &id).unwrap().run;
    assert_eq!(run.token, None);
    assert!(!format!("{run:?}").contains(TOKEN));
    let file = dir.join(TOKEN_FILE);
    assert_eq!(run.env[env::TOKEN_FILE], file.to_str().unwrap());
    let held = |path: PathBuf| fs::read_to_string(path).is_ok_and(|text| text.contains(TOKEN));
    let entries = fs::read_dir(&there).unwrap().flatten();
    let holding: Vec<_> = entries.filter(|entry| held(entry.path())).collect();
    assert_eq!(holding.len(), 1);
    assert_eq!(holding[0].path(), there.join(TOKEN_FILE));
    assert_eq!(run.dir, Some(stage.far.path("work/tree")));
    let calls = stage.far.calls();
    assert!(!calls.is_empty());
    assert!(!format!("{calls:?}").contains(TOKEN));
    for call in &calls {
        assert!(!format!("{}{:?}{:?}", call.program, call.args, call.env).contains(TOKEN));
    }
    let with_it = |call: &&Call| call.stdin.as_ref().is_some_and(|text| text.contains(TOKEN));
    assert_eq!(calls.iter().filter(with_it).count(), 1);
}

/// The file of a session's token on triton, where it really is.
fn token_there(stage: &Stage, id: &SummonId) -> PathBuf {
    let dir = session_dir(&stage.far.path("work/sessions"), id);
    stage.far.real(&dir.join(TOKEN_FILE))
}

#[test]
fn the_token_there_goes_when_the_session_is_stopped_and_when_it_is_forgotten() {
    let mut stage = stage();
    let (first, second) = (id(42), id(43));
    let (stopped, ended) = (token_there(&stage, &first), token_there(&stage, &second));
    for id in [&first, &second] {
        stage.launching.start(&triton(), id, &spec(id)).unwrap();
    }
    assert!(stopped.is_file() && ended.is_file());
    // One that runs is not forgotten, and still calls the daemon.
    stage.launching.forget(&triton(), &second).unwrap();
    assert!(ended.is_file());

    stage.launching.stop(&triton(), &first).unwrap();
    assert!(!stopped.exists() && ended.is_file());
    stage.mux.end(&triton(), &second);
    stage.launching.forget(&triton(), &second).unwrap();
    assert!(!ended.exists());

    let own = stage.scratch.path().join("daemon");
    assert_eq!(fs::read_dir(own).unwrap().count(), 0);
    assert!(!stage.far.leaked());
}

#[test]
fn a_start_there_that_fails_leaves_the_token_that_was_there_and_no_other() {
    let mut stage = stage();
    let id = id(42);
    let file = token_there(&stage, &id);
    let home = Host {
        home: stage.far.path("home/agent"),
    };
    let with = |token: &str| {
        let mut spec = spec(&id);
        spec.run.token = Some(Secret::new(token));
        spec
    };
    let beside = |file: &Path| {
        let names = fs::read_dir(file.parent().unwrap()).unwrap().flatten();
        let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with(TOKEN_FILE)).count()
    };
    stage
        .launching
        .start(&triton(), &id, &with("the-first"))
        .unwrap();
    stage.mux.end(&triton(), &id);
    stage.there.distrust(&home);

    let failed = stage.launching.start(&triton(), &id, &with("the-second"));

    assert!(failed.is_err());
    assert_eq!(fs::read_to_string(&file).unwrap().trim(), "the-first");
    assert_eq!((mode_of(&file), beside(&file)), (0o600, 1));
    // No token came back from the Arena to be put there again.
    let sent = stage.far.calls();
    let sent = sent.iter().filter_map(|call| call.stdin.as_deref());
    assert_eq!(sent.filter(|text| text.contains("the-first")).count(), 1);

    // One that never had any is left without.
    let other = SummonId::clone(&self::id(43));
    let failed = stage.launching.start(&triton(), &other, &spec(&other));
    assert!(failed.is_err());
    assert!(!token_there(&stage, &other).exists());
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
    // One that runs keeps its files, whoever wants it forgotten.
    let _ = stage.launching.forget(&ganymede(), &id);
    assert!(dir.is_dir());
    // Forgotten, its directory is gone here as on every other Arena.
    stage.mux.end(&ganymede(), &id);
    stage.launching.forget(&ganymede(), &id).unwrap();
    assert!(!dir.exists());
    assert!(sessions.is_dir());
    assert!(stage.far.calls().is_empty());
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
    // The worktree of the seat, which the launcher only names.
    let tree = stage.far.real(&stage.far.path("work/tree"));
    fs::create_dir_all(&tree).unwrap();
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

    // Only its own directory goes, and no other session's.
    stage.launching.forget(&triton(), &old).unwrap();
    assert!(!old_dir.exists() && new_dir.is_dir());
    assert_eq!(stage.mux.state(&triton(), &old), SessionState::Absent);
    stage.mux.end(&triton(), &new);
    stage.launching.forget(&triton(), &new).unwrap();
    assert!(!new_dir.exists());
    assert_eq!(stage.mux.state(&triton(), &new), SessionState::Absent);
    // The worktree is not the launcher's: the engine removes it.
    assert!(tree.is_dir());
}

#[test]
fn a_stopped_session_leaves_no_directory_behind() {
    let mut stage = stage();
    // What is not the session's: the worktree of its seat, and what a
    // person has there. A link in its directory leads to each.
    let (tree, person) = (
        stage.far.path("work/tree"),
        stage.far.path("home/agent/own"),
    );
    let (first, second) = (id(42), id(43));
    let dir = |id| session_dir(&stage.far.path("work/sessions"), id);
    let (dir, beside) = (dir(&first), dir(&second));
    for id in [&first, &second] {
        stage.launching.start(&triton(), id, &spec(id)).unwrap();
    }
    for theirs in [&tree, &person] {
        fs::create_dir_all(stage.far.real(theirs)).unwrap();
        fs::write(stage.far.real(&theirs.join("notes")), "mine").unwrap();
        let link = stage.far.real(&dir).join(theirs.file_name().unwrap());
        std::os::unix::fs::symlink(stage.far.real(theirs), link).unwrap();
    }

    stage.launching.stop(&triton(), &first).unwrap();

    assert!(!stage.far.real(&dir).exists());
    assert!(stage.far.real(&beside).join(TOKEN_FILE).is_file());
    for theirs in [&tree, &person] {
        let notes = fs::read_to_string(stage.far.real(&theirs.join("notes")));
        assert_eq!(notes.unwrap(), "mine", "{theirs:?}");
    }
    assert!(!stage.far.leaked());

    // One that ended by itself keeps its directory until it is forgotten.
    stage.mux.end(&triton(), &second);
    stage.launching.stop(&triton(), &second).unwrap();
    let kept = stage.far.real(&beside);
    assert!(kept.join(CONVERSATION).is_file() && !kept.join(TOKEN_FILE).exists());
    stage.launching.forget(&triton(), &second).unwrap();
    assert!(!kept.exists());
}

#[test]
fn a_link_in_the_place_of_the_directory_there_is_not_followed_by_a_stop() {
    let mut stage = stage();
    let id = id(42);
    stage.launching.start(&triton(), &id, &spec(&id)).unwrap();
    let dir = (stage.far).real(&session_dir(&stage.far.path("work/sessions"), &id));
    let person = stage.far.real(&stage.far.path("home/agent/own"));
    fs::create_dir_all(&person).unwrap();
    fs::write(person.join("notes"), "mine").unwrap();
    fs::rename(&dir, dir.with_extension("moved")).unwrap();
    std::os::unix::fs::symlink(&person, &dir).unwrap();

    stage.launching.stop(&triton(), &id).unwrap();

    assert!(fs::symlink_metadata(&dir).is_err());
    assert_eq!(fs::read_to_string(person.join("notes")).unwrap(), "mine");
}

/// The program is over, whatever becomes of its files. The mux has it no
/// more, so nobody would stop it a second time for them.
#[test]
fn a_stop_that_went_well_stays_one_when_the_files_there_cannot_be_reached() {
    let mut stage = stage();
    let id = id(42);
    stage.launching.start(&triton(), &id, &spec(&id)).unwrap();
    stage.far.away(true);

    assert_eq!(stage.launching.stop(&triton(), &id), Ok(()));

    assert_eq!(stage.mux.state(&triton(), &id), SessionState::Absent);
}

/// The Arena, and the daemon that may die right after each command there.
struct Counted(FarArena, Crash);

impl ArenaExec for Counted {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let ran = self.0.run(arena, call);
        self.1.effect();
        ran
    }
}

/// The files of a session on triton that hold a token, by name.
fn tokens_there(stage: &Stage, id: &SummonId) -> Vec<String> {
    let dir = token_there(stage, id);
    let entries = fs::read_dir(dir.parent().unwrap()).into_iter().flatten();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.filter(|name| name.starts_with(TOKEN_FILE)).collect();
    names.sort();
    names
}

/// A session is started once more under its summon, and the daemon killed
/// after the `n`-th command of that start. Gives the stage and whether the
/// kill came.
fn killed_in_a_second_start(n: u64) -> (Stage, bool) {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let crash = Crash::new();
    let way = Rc::new(Counted(far.clone(), crash.clone()));
    let mut stage = stage_by(scratch, far, way, Contacts::default());
    let id = id(42);
    stage.launching.start(&triton(), &id, &spec(&id)).unwrap();
    stage.mux.end(&triton(), &id);
    crash.after(n);
    let again = Crash::catch(|| stage.launching.start(&triton(), &id, &spec(&id)));
    crash.disarm();
    (stage, again.is_err())
}

#[test]
fn a_daemon_killed_in_a_start_there_leaves_no_second_token_once_the_next_one_looked() {
    let mut beside = 0;
    for n in 1.. {
        let (stage, killed) = killed_in_a_second_start(n);
        if !killed {
            assert!(n > 5, "a start has {n} commands");
            break;
        }
        let id = id(42);
        // What a write leaves whose shell was killed in the middle.
        let torn = token_there(&stage, &id).with_extension("new.4711");
        fs::write(&torn, "half").unwrap();
        beside += usize::from(
            tokens_there(&stage, &id)
                .iter()
                .any(|name| name == "token.before"),
        );

        // The daemon that starts next, before anything else it does there.
        let contacts = Contacts::default();
        let work = stage.far.path("work").parent().unwrap().to_owned();
        contacts.watch(&triton(), Rc::new(stage.far.clone()), Some(work));
        let mut said = Vec::new();
        while let Some(line) = contacts.turn() {
            said.push(line);
        }

        assert_eq!(
            tokens_there(&stage, &id),
            ["token"],
            "killed after command {n}"
        );
        assert!(said.concat().contains("that a start had left"), "{said:?}");
        // Nothing else of the session went.
        let dir = token_there(&stage, &id);
        assert!(dir.with_file_name(CONVERSATION).is_file());
    }
    assert!(beside > 1, "no kill ever left a second token: {beside}");
}

/// An Arena that goes away for good after so many commands.
struct Leaves(FarArena, std::cell::Cell<u32>);

impl ArenaExec for Leaves {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        self.0.away(self.1.get() == 0);
        self.1.set(self.1.get().saturating_sub(1));
        self.0.run(arena, call)
    }
}

#[test]
fn a_start_on_an_arena_that_is_away_or_goes_away_in_it_was_certainly_none() {
    let mut commands = Vec::new();
    for left in 0..60 {
        let scratch = Scratch::new("far");
        let far = far(&scratch);
        let contacts = Contacts::default();
        let leaves = Rc::new(Leaves(far.clone(), std::cell::Cell::new(left)));
        let way = contacts.watch(&triton(), leaves, None);
        let mut stage = stage_by(scratch, far, way, contacts);
        let id = id(42);
        let started = stage.launching.start(&triton(), &id, &spec(&id));
        if started == Ok(Started::New) {
            commands.push(left);
            break;
        }
        // It says so, and so the engine counts no start.
        assert!(
            matches!(started, Err(MuxError::Unreachable { .. })),
            "away after {left} commands: {started:?}"
        );
        assert_eq!(stage.mux.state(&triton(), &id), SessionState::Absent);
        // Nothing more is asked there, whatever is tried.
        let before = stage.far.calls().len();
        assert!(stage.launching.start(&triton(), &id, &spec(&id)).is_err());
        assert_eq!(stage.far.calls().len(), before);
    }
    assert!(commands[0] > 5, "a start has {commands:?} commands");
}

/// Not the daemon dies but the Arena goes, at any command of a start: what
/// that start had left goes once the Arena is back.
#[test]
fn an_arena_lost_in_a_start_keeps_no_second_token_once_it_is_back() {
    let mut beside = 0;
    for left in 0.. {
        let scratch = Scratch::new("far");
        let far = far(&scratch);
        let leaves = Rc::new(Leaves(far.clone(), std::cell::Cell::new(u32::MAX)));
        let time = Rc::new(std::cell::Cell::new(std::time::Duration::ZERO));
        let clock = Rc::clone(&time);
        let contacts = Contacts::by_clock(Rc::new(move || clock.get()));
        let work = far.path("work").parent().unwrap().to_owned();
        let way = contacts.watch(&triton(), Rc::clone(&leaves) as _, Some(work));
        let mut stage = stage_by(scratch, far, way, contacts.clone());
        let id = id(42);
        stage.launching.start(&triton(), &id, &spec(&id)).unwrap();
        stage.mux.end(&triton(), &id);
        while contacts.turn().is_some() {}

        leaves.1.set(left);
        let again = stage.launching.start(&triton(), &id, &spec(&id));
        if again.is_ok() {
            assert!(left >= 5, "a second start has {left} commands");
            break;
        }
        beside += usize::from(tokens_there(&stage, &id).len() > 1);

        leaves.1.set(u32::MAX);
        for _ in 0..3 {
            time.set(time.get() + maykr_api::AWAY);
            while contacts.turn().is_some() {}
        }
        assert_eq!(tokens_there(&stage, &id), ["token"], "gone after {left}");
    }
    assert!(beside > 0, "no start ever left a second token");
}

/// Notes how much time each command was given.
struct Timed(FarArena, std::cell::RefCell<Vec<std::time::Duration>>);

impl ArenaExec for Timed {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        self.1.borrow_mut().extend(maykr_bounded::Job::left());
        self.0.run(arena, call)
    }
}

/// A program that says what it is asked.
struct Echo;

impl Recipe for Echo {
    fn binary(&self) -> &'static str {
        "echo"
    }
    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["1.2"])
    }
    fn read_version(&self, said: &str) -> Option<String> {
        Some(said.trim().to_owned())
    }
    fn check(&self, _: &Site, _: &str, _: &ToolVersion) -> CheckReport {
        unreachable!("it is only asked for its version")
    }
}

#[test]
fn a_command_that_only_moves_files_there_gets_little_time() {
    let scratch = Scratch::new("far");
    let far = far(&scratch);
    let way = Rc::new(Timed(far.clone(), Default::default()));
    let files = ArenaFiles::new(Rc::clone(&way) as Rc<dyn ArenaExec>, triton());
    files.private_dir(&far.path("work")).unwrap();
    files.write_private(&far.path("work/file"), "text").unwrap();
    // A program that is asked for its version may hang.
    let said = files.new_enough(&Echo, "/bin/echo");
    assert_eq!(said, Ok("1.2".to_owned()));
    let given = way.1.take();
    assert_eq!(given.len(), 3);
    assert!(given.iter().all(|left| *left <= maykr_api::FILE_CALL));
}
