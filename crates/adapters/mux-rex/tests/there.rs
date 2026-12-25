//! The mux of an Arena on another host is asked over there: whoever runs
//! commands on that Arena (`ArenaExec`) runs rex there, with the script and
//! the input it gets on the daemon's host.
//!
//! This host stands in for the other one. Its rex and the sockets of its
//! servers have names that are not there on this host (`FarArena`): a call
//! that ran the daemon's own rex, or named a socket of the daemon's host,
//! would find nothing. What this does not show: a connection, another
//! system, and how rex finds the account's own server over there.
//!
//! `MAYKR_TEST_REX=skip` leaves out what needs rex.

mod support;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use maykr_bounded::Job;
use maykr_core::{
    ArenaExec, ArenaName, BeadId, Call, ExecError, LaunchSpec, Mux, MuxError, Ran, Secret,
    SessionState, Started, SummonId,
};
use maykr_daemon::tools::LocalExec;
use maykr_daemon::{Contacts, Watched};
use maykr_mux_rex::{RexMux, Server};
use maykr_testkit::FarArena;
use support::{Bench, KeptDir, PrivateServer, Reached, arena, new_namespace, skipped};

/// The rex of this host, which plays the one of the other host.
fn rex() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found = std::env::split_paths(&path).map(|dir| dir.join("rex"));
    found.find(|rex| rex.is_file()).unwrap_or_else(|| {
        panic!(
            "rex is not installed; set {}=skip to leave these tests out",
            support::SWITCH
        )
    })
}

/// The host of `name`, played by a directory: its root is known to the
/// daemon as `/on-<name>`, and its rex is `/on-<name>/bin/rex`.
fn host(name: &str, root: &Path) -> FarArena {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).expect("a directory for the tool");
    let linked = std::os::unix::fs::symlink(rex(), bin.join("rex"));
    linked
        .or_else(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => Ok(()),
            _ => Err(error),
        })
        .expect("the tool there");
    let exec = LocalExec::new(arena(name), root.join("home"));
    FarArena::new(Rc::new(exec), root, &format!("/on-{name}"))
}

/// The server that listens on `name` in `root`, the root of the host of
/// `of`, asked over there.
fn there(of: &'static str, root: &Path, name: &str) -> Reached {
    let (far, root) = (host(of, root), root.to_owned());
    let way = move || Rc::new(host(of, &root)) as Rc<dyn ArenaExec>;
    let server = socket(far.path(name));
    Reached::there(server, &arena(of), way, far.path("bin/rex"))
}

/// The two servers all cases of the contract share.
fn servers() -> &'static (PrivateServer, PrivateServer) {
    static SERVERS: OnceLock<(PrivateServer, PrivateServer)> = OnceLock::new();
    SERVERS.get_or_init(|| {
        let unlimited = ["--max-sessions", "0"];
        (
            PrivateServer::start("a", &unlimited),
            PrivateServer::start("b", &unlimited),
        )
    })
}

/// The bench of the contract with every Arena on "another host".
fn bench() -> Bench {
    let (a, b) = servers();
    Bench::stand_in(
        &there("ganymede", a.dir(), "s.sock"),
        &there("triton", b.dir(), "s.sock"),
        there("nereid", a.dir(), "nobody.sock"),
    )
}

maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex"] || Box::new(bench()), unless skipped);

fn id() -> SummonId {
    let id = "42:r4-assign:sentinel@maykr/maykr-12".parse();
    id.expect("an id")
}

fn spec() -> LaunchSpec {
    let bead: BeadId = "maykr-12".parse().expect("a bead id");
    LaunchSpec::for_summon(&id(), &bead)
}

/// A mux that knows the Arena `second`, whose server listens on a socket
/// over there. The daemon has no rex of its own.
fn second(exec: Rc<dyn ArenaExec>, server: Server, program: impl AsRef<Path>) -> RexMux {
    let mux = RexMux::new(&["cat"]).expect("a command");
    mux.with_program("/no/such/program").with_arena_over(
        arena("second"),
        server,
        exec,
        program.as_ref(),
    )
}

fn socket(path: impl Into<PathBuf>) -> Server {
    Server::socket(path).expect("an absolute socket path")
}

/// An Arena whose commands the test answers.
struct Answers<F> {
    answer: F,
    /// Every command, and how much time was left for it.
    calls: RefCell<Vec<(Call, Option<Duration>)>>,
}

impl<F: Fn(&ArenaName, &Call) -> Result<Ran, ExecError>> Answers<F> {
    fn new(answer: F) -> Rc<Self> {
        let calls = RefCell::default();
        Rc::new(Self { answer, calls })
    }

    fn calls(&self) -> Vec<Call> {
        let calls = self.calls.take();
        calls.into_iter().map(|(call, _)| call).collect()
    }
}

impl<F: Fn(&ArenaName, &Call) -> Result<Ran, ExecError>> ArenaExec for Answers<F> {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        self.calls.borrow_mut().push((call.clone(), Job::left()));
        (self.answer)(arena, call)
    }
}

fn wrote(text: &str) -> Ran {
    Ran {
        code: Some(0),
        stdout: text.to_owned(),
        stderr: String::new(),
    }
}

fn broke_off(arena: &ArenaName) -> ExecError {
    ExecError::BrokeOff {
        arena: arena.clone(),
        reason: "the connection ended".to_owned(),
    }
}

/// The tool over there, where a test answers for it.
const TOOL: &str = "/opt/there/rex";

// Where the call is made.

#[test]
#[ignore = "full check: needs the real rex"]
fn the_mux_there_is_asked_there_and_no_tool_of_this_host_runs() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = PrivateServer::start("there", &[]);
    let host = host("second", server.dir());
    let namespace = new_namespace();
    let mux = second(
        Rc::new(host.clone()),
        socket(host.path("s.sock")),
        host.path("bin/rex"),
    );
    let mut mux = mux
        .with_namespace(&namespace)
        .expect("a namespace")
        .with_arena(arena("first"), server.server());

    assert_eq!(
        mux.start(&arena("second"), &id(), &spec()),
        Ok(Started::New)
    );
    assert_eq!(mux.state(&arena("second"), &id()), SessionState::Running);

    // It runs on the server over there, under its label.
    let label = format!("{namespace}/{} maykr-12", id());
    assert_eq!(server.labels(), [label]);
    // Each verb is one command there, and so one connection to that host.
    let calls = host.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    for call in &calls {
        assert_eq!(call.program, "/on-second/bin/rex");
        let named = ["-S", "unix:///on-second/s.sock", "--autostart=false"];
        assert_eq!(call.args[..3], named);
    }
    // The daemon's own tool is another matter: here there is none.
    let own = mux.list(&arena("first"));
    assert!(matches!(own, Err(MuxError::Unreachable { .. })), "{own:?}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_server_that_does_not_run_there_cannot_be_reached_and_none_is_started() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("none");
    let host = host("second", dir.path());
    let far: Rc<dyn ArenaExec> = Rc::new(host.clone());
    let mux = |program: &str| {
        let far = Rc::clone(&far);
        second(far, socket(host.path("s.sock")), host.path(program))
    };

    // The tool is there and no server is; and there is no tool either.
    for program in ["bin/rex", "bin/none"] {
        let refused = mux(program).start(&arena("second"), &id(), &spec());
        match refused {
            Err(MuxError::Unreachable { arena: of, reason }) => {
                assert_eq!(of, arena("second"));
                assert!(!reason.is_empty());
            }
            other => panic!("{program}: {other:?}"),
        }
    }

    assert!(!dir.path().join("s.sock").exists());
    for call in host.calls() {
        assert!(call.args.contains(&"--autostart=false".to_owned()));
        assert_eq!(call.env["REX_AUTOSTART"], "0");
    }
}

// What is made of the answer.

#[test]
fn what_the_tool_leaves_there_is_read_as_on_this_host() {
    let left = |code: Option<i32>| {
        let far = Answers::new(move |_: &ArenaName, _: &Call| {
            Ok(Ran {
                code,
                stdout: String::new(),
                stderr: "Error: said there\n".to_owned(),
            })
        });
        second(far, socket("/there/s.sock"), TOOL).list(&arena("second"))
    };
    // It says that it reached no server; or the shell there says that the
    // tool cannot be run, or is not there.
    for code in [4, 126, 127] {
        match left(Some(code)) {
            Err(MuxError::Unreachable { reason, .. }) => assert_eq!(reason, "said there"),
            other => panic!("{code}: {other:?}"),
        }
    }
    for code in [Some(1), Some(137), None] {
        match left(code) {
            Err(MuxError::Failed { reason, .. }) => assert!(reason.contains("said there")),
            other => panic!("{code:?}: {other:?}"),
        }
    }
}

/// A start is given back, and not counted, when the mux says that the
/// Arena cannot be reached. It says so only of a command that never began.
#[test]
fn a_start_that_broke_off_is_never_said_to_be_undone() {
    let far = Answers::new(|arena: &ArenaName, _: &Call| Err(broke_off(arena)));
    let mut mux = second(Rc::clone(&far) as _, socket("/there/s.sock"), TOOL);
    match mux.start(&arena("second"), &id(), &spec()) {
        Err(MuxError::Failed { reason, .. }) => assert_eq!(reason, "the connection ended"),
        other => panic!("{other:?}"),
    }
    // It had the time a call of the mux has, and no more: the contract
    // gives a mux ten seconds to say that an Arena cannot be reached.
    let (_, left) = far.calls.take().remove(0);
    assert!(left.is_some_and(|left| left <= Duration::from_secs(9)));

    let far = Answers::new(|arena: &ArenaName, _: &Call| {
        Err(ExecError::Unreachable {
            arena: arena.clone(),
            reason: "connection refused".to_owned(),
        })
    });
    let mut mux = second(far, socket("/there/s.sock"), TOOL);
    match mux.start(&arena("second"), &id(), &spec()) {
        Err(MuxError::Unreachable { reason, .. }) => assert_eq!(reason, "connection refused"),
        other => panic!("{other:?}"),
    }
}

// What is handed over there.

#[test]
fn the_launch_spec_stands_in_no_argument_there() {
    const TOKEN: &str = "handed-token-not-a-secret";
    let far = Answers::new(|_: &ArenaName, _: &Call| Ok(wrote(r#"{"started":true}"#)));
    let mut mux = second(Rc::clone(&far) as _, socket("/there/s.sock"), TOOL);
    let mut spec = spec();
    spec.run.command = vec!["/there/harness".to_owned(), "its-argument".to_owned()];
    spec.run.token = Some(Secret::new(TOKEN));

    assert_eq!(mux.start(&arena("second"), &id(), &spec), Ok(Started::New));

    // Every user of a host can read a command line, and an account its
    // own environment.
    let call = far.calls().remove(0);
    let words = call.args.iter().chain(call.env.values());
    for word in words {
        for part in [TOKEN, "its-argument", "maykr-12"] {
            assert!(!word.contains(part), "{part} stands in {word:?}");
        }
    }
    let input = call.stdin.expect("the launch spec goes in");
    assert!(input.contains(TOKEN) && input.contains("its-argument"));
}

#[test]
fn the_tool_there_is_told_where_its_server_is() {
    // A stand-in for the tool that says what it was told.
    let dir = KeptDir::new("told");
    let tool = dir.path().join("tool");
    let says = r#"#!/bin/sh
cat >/dev/null
echo "run=${XDG_RUNTIME_DIR-none} start=$REX_AUTOSTART first=$1 second=$2" >&2
exit 1
"#;
    std::fs::write(&tool, says).unwrap();
    let mut executable = std::fs::metadata(&tool).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut executable, 0o755);
    std::fs::set_permissions(&tool, executable).unwrap();
    let told = |server: Server| {
        let exec = LocalExec::new(arena("second"), dir.path().join("home"));
        let listed = second(Rc::new(exec), server, &tool).list(&arena("second"));
        listed.expect_err("it says what it was told").to_string()
    };

    // A socket is named, and nothing else is needed.
    let of_a_socket = told(socket("/there/s.sock"));
    let wanted = "run=none start=0 first=-S second=unix:///there/s.sock";
    assert!(of_a_socket.contains(wanted), "{of_a_socket}");

    // The account's own server is not named. The tool looks for it itself,
    // told what a login of the account is told, where there is such a
    // thing.
    let id = std::process::Command::new("id").arg("-u").output().unwrap();
    let id = String::from_utf8(id.stdout).unwrap();
    let own = format!("/run/user/{}", id.trim());
    let run = if Path::new(&own).is_dir() {
        &own
    } else {
        "none"
    };
    let of_its_own = told(Server::own());
    let wanted = format!("run={run} start=0 first=--autostart=false second=--timeout");
    assert!(of_its_own.contains(&wanted), "{of_its_own}");
}

// What it cannot do.

#[test]
fn an_arena_asked_there_is_not_followed_and_no_server_of_this_host_is_in_its_place() {
    // A stand-in for the daemon's own tool that leaves a trace.
    let dir = KeptDir::new("traced");
    let (tool, trace) = (dir.path().join("tool"), dir.path().join("trace"));
    std::fs::write(&tool, format!("#!/bin/sh\ntouch {}\n", trace.display())).unwrap();
    let mut executable = std::fs::metadata(&tool).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut executable, 0o755);
    std::fs::set_permissions(&tool, executable).unwrap();
    let far = Answers::new(|_: &ArenaName, _: &Call| Ok(wrote("{}")));
    let mux = second(Rc::clone(&far) as _, Server::own(), TOOL).with_program(&tool);

    match mux.follow(&arena("second")).map(drop) {
        Err(MuxError::Failed { arena: of, reason }) => {
            assert_eq!(of, arena("second"));
            assert!(reason.contains("followed"), "{reason}");
        }
        other => panic!("{other:?}"),
    }

    assert!(!trace.exists(), "the daemon's own tool ran");
    assert_eq!(far.calls(), []);
}

// What the daemon puts around it.

/// The daemon counts absences for commands and for the mux (`Contacts`,
/// `Watched`), and the calls of this mux are commands. So one that hangs is
/// seen twice, and that is meant: as a mux that did not answer, for which
/// the whole Arena is left alone, and as a command that broke off, for
/// which the Arena is tidied when it is asked again.
#[test]
fn a_mux_call_that_hangs_there_leaves_the_arena_alone_for_a_minute_and_then_it_is_tidied() {
    let s = Duration::from_secs;
    let (clock, hangs) = (Rc::new(Cell::new(s(0))), Rc::new(Cell::new(false)));
    let (time, hang) = (Rc::clone(&clock), Rc::clone(&hangs));
    let far = Answers::new(move |arena: &ArenaName, call: &Call| {
        if call.program != TOOL {
            return Ok(wrote(""));
        }
        if hang.get() {
            time.set(time.get() + s(9));
            return Err(broke_off(arena));
        }
        Ok(wrote(r#"{"sessions":{}}"#))
    });
    let commands = || -> Vec<&str> {
        let calls = far.calls();
        let what = |call: &Call| match call.args.last().map(String::as_str) {
            _ if call.program == TOOL => "mux",
            Some(":") => "ask",
            Some("/work") => "tidy",
            _ => "other",
        };
        calls.iter().map(what).collect()
    };
    let time = Rc::clone(&clock);
    let contacts = Contacts::by_clock(Rc::new(move || time.get()));
    let second_arena = arena("second");
    let way: Rc<dyn ArenaExec> = Rc::clone(&far) as _;
    let way = contacts.watch(&second_arena, way, Some("/work".into()));
    let mux = second(Rc::clone(&way), socket("/there/s.sock"), TOOL);
    let mut mux = Watched::new(mux, contacts.clone());
    assert_eq!(mux.list(&second_arena), Ok(Vec::new()));
    contacts.turn();
    assert_eq!(commands(), ["ask", "mux", "tidy"]);

    hangs.set(true);
    let started = mux.start(&second_arena, &id(), &spec());
    // Nobody knows whether the session runs: the start is not given back.
    assert!(
        matches!(started, Err(MuxError::Failed { .. })),
        "{started:?}"
    );
    assert_eq!(commands(), ["mux"]);

    // For a minute nothing goes there, of the mux or any other command.
    clock.set(clock.get() + s(59));
    let list = mux.list(&second_arena);
    assert!(
        matches!(list, Err(MuxError::Unreachable { .. })),
        "{list:?}"
    );
    let other = way.run(&second_arena, &Call::new("/bin/ls", &["/"]));
    assert!(
        matches!(other, Err(ExecError::Unreachable { .. })),
        "{other:?}"
    );
    contacts.turn();
    assert_eq!(commands(), Vec::<&str>::new());

    // Then what the start may have left is tidied, and the mux is asked
    // again: only its own answer says that it is back.
    clock.set(clock.get() + s(1));
    hangs.set(false);
    assert_eq!(contacts.turn(), None);
    assert_eq!(commands(), ["ask", "tidy"]);
    assert_eq!(mux.list(&second_arena), Ok(Vec::new()));
    let said = contacts.turn().expect("a line for the log");
    assert!(said.contains("answers again"), "{said}");
}
