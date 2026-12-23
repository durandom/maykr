//! The exit test of `PLAN.md` step 9: a session without a claim cannot
//! run a tool, and a session that ends without a report is recorded as a
//! crash.
//!
//! Everything is real but the model and the mux. A daemon over the fakes
//! listens on a socket in a throwaway directory, configured with the
//! role files vega ships. The Slayer and the agent call it through the
//! CLI. The session is started by the engine through the launching mux
//! with this adapter's plan; the stand-in in `support` then plays the
//! `claude` program from the command line and the environment the mux
//! was handed, and runs the hook program for every event.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use support::{Scratch, StandIn, Tool, Turn};
use vega_api::{
    Added, Api, Credentials, Parts, ProjectError, Projects, Reply, Request, Response, Settings,
    Tokens, Verb,
};
use vega_cli::Env;
use vega_core::{ArenaName, ProjectKey, Timestamp, env};
use vega_daemon::files::{self, DEFAULT_ROLES};
use vega_daemon::launch::{CONVERSATION, random, session_dir};
use vega_daemon::{
    CONFIG_ENV, Endpoint, Home, Launching, Listener, RoleSetup, STATE_ENV, Setup, SocketTransport,
};
use vega_harness_claude::{ClaudeHarness, Isolation, SETTINGS};
use vega_testkit::{
    FakeForge, FakeGate, FakeLedger, FakeMux, FakeProjects, FakeProof, FakeTokens, SharedBeadStore,
};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// The token of the request that ends the daemon of a test.
const OVER: &str = "the-test-is-over";

/// The Projects of the fakes, with the launching mux in front of the
/// fake mux: what the daemon of the first install will put together.
struct Factory {
    inner: FakeProjects,
    harness: ClaudeHarness,
    roles: BTreeMap<vega_core::RoleName, RoleSetup>,
    sessions: PathBuf,
    work_dir: PathBuf,
    daemon: String,
}

impl Projects for Factory {
    type Store = SharedBeadStore;
    type Mux = Launching<FakeMux, ClaudeHarness>;
    type Ledger = FakeLedger;
    type Gate = FakeGate;
    type Forge = FakeForge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        self.inner.add(project)
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        self.inner.list()
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<SharedBeadStore, Self::Mux, FakeLedger, FakeGate, FakeForge>, ProjectError>
    {
        let parts = self.inner.open(project)?;
        let setup = Setup {
            roles: self.roles.clone(),
            sessions: self.sessions.clone(),
            work_dir: self.work_dir.clone(),
            daemon: self.daemon.clone(),
            salt: Box::new(|| random().expect("random bytes")),
        };
        Ok(Parts {
            store: parts.store,
            mux: Launching::new(parts.mux, self.harness.clone(), setup),
            ledger: parts.ledger,
            gate: parts.gate,
            forge: parts.forge,
            rules: parts.rules,
            config: parts.config,
            steering: parts.steering,
        })
    }
}

/// A session the daemon started: what the mux was handed for it.
#[derive(Debug)]
struct Launched {
    command: Vec<String>,
    env: BTreeMap<String, String>,
}

/// The side of the test that calls the daemon: the Slayer and the agent.
struct Caller {
    daemon: String,
    slayer: String,
    launched: Receiver<Launched>,
    work_dir: PathBuf,
    sessions: PathBuf,
}

impl Caller {
    /// One run of the CLI over the socket, by whoever holds `token`.
    fn vega(&self, token: &str, args: &[&str]) -> (u8, Value) {
        let mut args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
        args.push("--json".to_owned());
        let env = Env::new("vega")
            .with(env::TOKEN, token)
            .with(env::DAEMON, self.daemon.clone());
        let mut transport = vega_cli::connect(&env);
        let out = vega_cli::run(&args, &env, &mut *transport);
        let reply = serde_json::from_str(&out.stdout);
        (
            out.code,
            reply.unwrap_or_else(|error| panic!("{error}: {}", out.stdout)),
        )
    }

    /// One run of the Slayer that must go well.
    fn slayer(&self, args: &[&str]) -> Value {
        let (code, reply) = self.vega(&self.slayer, args);
        assert_eq!(code, 0, "vega {}: {reply}", args.join(" "));
        reply
    }

    fn steer(&self, how: &[&str], bead: &str) {
        let mut line = how.to_vec();
        line.push(bead);
        let preview = self.slayer(&line);
        self.slayer(&["apply", preview["token"].as_str().expect("a token")]);
    }

    /// The next session the daemon starts for a seat, as the program in
    /// its window. Sessions of other seats (the go wakes the UAC) are not
    /// played: nobody is in them.
    fn next_session(&self, seat: &str) -> (StandIn, Launched) {
        let wait = Duration::from_secs(10);
        loop {
            let launched = self.launched.recv_timeout(wait);
            let launched = launched.unwrap_or_else(|_| panic!("no session is started for {seat}"));
            if launched.env[env::SEAT] == seat {
                let program = StandIn::run(&launched.command, launched.env.clone(), &self.work_dir);
                return (program, launched);
            }
        }
    }

    /// The agent runs a shell command that is a call of the CLI: the hook
    /// lets it through, then the CLI runs with the session's environment.
    fn agent(&self, program: &mut StandIn, launched: &Launched, args: &[&str]) -> (u8, Value) {
        let line = format!("vega {}", args.join(" "));
        assert_eq!(program.shell(&line), Tool::Runs, "{line}");
        assert_eq!(launched.env[env::DAEMON], self.daemon);
        self.vega(&launched.env[env::TOKEN], args)
    }

    /// How often the daemon recorded that a session of the seat ended in
    /// this way.
    fn ends(&self, seat: &str, how: &str) -> usize {
        let changes = self.slayer(&["changes", "--limit", "500"]);
        let rows = changes["changes"].as_array().expect("changes");
        let ended = |row: &&Value| {
            let what = &row["what"];
            what["type"] == "session_ended" && what["seat"] == seat && what["end"]["type"] == how
        };
        rows.iter().filter(ended).count()
    }
}

/// Runs `scenario` against a daemon over the fakes on a socket.
fn with_daemon(scenario: impl FnOnce(&Caller, &str) + Send + 'static) {
    let scratch = Scratch::new("exit");
    let root = scratch.0.clone();
    let var = |name: &str| match name {
        CONFIG_ENV => Some(root.join("config").display().to_string()),
        STATE_ENV => Some(root.join("state").display().to_string()),
        _ => None,
    };
    let home = Home::from_env(var).expect("a home");
    let project: ProjectKey = "vega".parse().expect("a project key");

    // The configuration of the Project: the role files vega ships.
    let config = home.project_config(&project);
    std::fs::create_dir_all(config.join("roles")).expect("the configuration tree");
    let limits = "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n";
    std::fs::write(config.join("limits.toml"), limits).expect("limits");
    for (name, text) in DEFAULT_ROLES {
        std::fs::write(config.join(format!("roles/{name}.toml")), text).expect("a role file");
    }
    let files = files::load(&home, &project).expect("the configuration");

    let work_dir = root.join("work");
    std::fs::create_dir_all(&work_dir).expect("a work directory");
    let endpoint = Endpoint::Unix(root.join("d.sock"));
    let listener = Listener::bind(&endpoint).expect("bind");
    let sessions = home.project_state(&project).join("sessions");
    let fakes = FakeProjects::new(files.config.clone());
    let factory = Factory {
        inner: fakes.clone(),
        harness: ClaudeHarness {
            program: PathBuf::from("/opt/arena/bin/claude"),
            hook: PathBuf::from(env!("CARGO_BIN_EXE_vega-claude-hook")),
            path: vec![PathBuf::from("/opt/vega2/bin"), PathBuf::from("/usr/bin")],
            isolation: Isolation::SharedLogin,
        },
        roles: files.setups.clone(),
        sessions: sessions.clone(),
        work_dir: work_dir.clone(),
        daemon: endpoint.to_string(),
    };
    let mut tokens = FakeTokens::new();
    let slayer = tokens
        .mint_slayer(Timestamp::from_unix_millis(T0.unix_millis() + 3_600_000))
        .expect("a Slayer session");
    let proof = FakeProof::new("the Slayer's key");
    let mut api = Api::new(factory, tokens, proof, Settings::default());

    let (tell, launched): (Sender<Launched>, _) = channel();
    let caller = Caller {
        daemon: endpoint.to_string(),
        slayer,
        launched,
        work_dir,
        sessions,
    };
    let playing = thread::spawn(move || {
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scenario(&caller, "vega");
        }));
        // Tell the daemon that the test is over, however it went.
        let over = vega_api::Envelope {
            request: Request::new(Verb::Health {}),
            token: Some(OVER.to_owned()),
        };
        let mut transport = SocketTransport::new(caller.daemon.parse().expect("an endpoint"));
        let _ = vega_api::Transport::call(&mut transport, &over);
        if let Err(panic) = played {
            std::panic::resume_unwind(panic);
        }
    });

    // The daemon: one request at a time, a second on its clock for each,
    // and a beat after it.
    let arenas: BTreeSet<ArenaName> = files
        .config
        .roles
        .values()
        .map(|r| r.arena.clone())
        .collect();
    let mux = fakes.mux();
    let (mut clock, mut seen, mut over) = (0u64, 0usize, false);
    while !over {
        let served = listener.serve_next(|request: &Request, who: &Credentials| {
            if who.token.as_deref() == Some(OVER) {
                over = true;
                let version = "over".to_owned();
                return Response::Done(Reply::Health { version });
            }
            clock += 1;
            let now = Timestamp::from_unix_millis(T0.unix_millis() + clock * 1000);
            let response = api.handle(request, who, now);
            for (project, done) in api.beat(now).projects {
                done.unwrap_or_else(|error| panic!("{project}: {error}"));
            }
            response
        });
        served.expect("a request is served");
        // Every start the mux was handed goes to the side that plays the
        // program.
        let started = mux.started();
        for (arena, id) in &started[seen..] {
            assert!(arenas.contains(arena));
            let spec = mux.launched(arena, id).expect("what it was started with");
            let _ = tell.send(Launched {
                command: spec.run.command.clone(),
                env: spec.environment(),
            });
        }
        seen = started.len();
    }
    if let Err(panic) = playing.join() {
        std::panic::resume_unwind(panic);
    }
}

/// The Slayer makes a Project with one task under a go and assigns it to
/// its Sentinel seat. Gives the task and the seat.
fn task_assigned(caller: &Caller, project: &str) -> (String, String) {
    caller.slayer(&["project", "add", project]);
    let epic = caller.slayer(&["create", "epic", "Ship the skeleton"]);
    let epic = epic["bead"].as_str().expect("a bead").to_owned();
    let task = caller.slayer(&["create", "task", "Add the workspace", "--parent", &epic]);
    let task = task["bead"].as_str().expect("a bead").to_owned();
    caller.steer(&["go"], &epic);
    let seat = format!("sentinel@{project}/{task}");
    caller.slayer(&["assign", &task, &seat]);
    (task, seat)
}

fn blocked(tool: &Tool) -> &str {
    match tool {
        Tool::Blocked(told) => told,
        Tool::Runs => panic!("the tool call must not run"),
    }
}

#[test]
fn a_session_without_a_claim_cannot_run_a_tool() {
    with_daemon(|caller, project| {
        let (task, seat) = task_assigned(caller, project);
        let (mut program, launched) = caller.next_session(&seat);

        // The session was started and has claimed nothing: no tool runs,
        // whichever it is, and the agent is told what to do first.
        let told = program.shell("cargo build");
        assert!(blocked(&told).contains("no_session"), "{told:?}");
        assert!(
            blocked(&told).contains("Run `vega brief` first"),
            "{told:?}"
        );
        let told = program.read(Path::new("/etc/hosts"));
        assert!(
            blocked(&told).contains("Run `vega brief` first"),
            "{told:?}"
        );
        // Nor does a command that only begins like a call of the CLI.
        assert!(matches!(
            program.shell("vega brief && cargo build"),
            Tool::Blocked(_)
        ));
        let shown = caller.slayer(&["show", &task]);
        assert_eq!(shown["owner"], Value::Null, "{shown}");

        // The brief is the claim. With it the same tools run.
        let (code, brief) = caller.agent(&mut program, &launched, &["brief"]);
        assert_eq!(code, 0, "{brief}");
        assert_eq!(brief["claim"], 1, "{brief}");
        assert_eq!(program.shell("cargo build"), Tool::Runs);
        assert_eq!(program.read(Path::new("/etc/hosts")), Tool::Runs);

        // A hold takes the right to work away at the next tool call, and
        // clearing it gives it back.
        caller.steer(&["hold"], &task);
        let told = program.shell("cargo build");
        assert!(blocked(&told).contains("(held)"), "{told:?}");
        assert!(
            blocked(&told).contains("vega report waiting --slayer"),
            "{told:?}"
        );
        caller.steer(&["clear", "hold"], &task);
        assert_eq!(program.shell("cargo build"), Tool::Runs);

        // After its report the session has no claim to work under.
        let (code, _) = caller.agent(&mut program, &launched, &["report", "done"]);
        assert_eq!(code, 0);
        let told = program.shell("cargo build");
        assert!(blocked(&told).contains("dead_token"), "{told:?}");
    });
}

#[test]
fn a_session_that_ends_without_a_report_is_recorded_as_a_crash() {
    with_daemon(|caller, project| {
        let (task, seat) = task_assigned(caller, project);
        let (mut program, launched) = caller.next_session(&seat);
        let (code, _) = caller.agent(&mut program, &launched, &["brief"]);
        assert_eq!(code, 0);
        assert_eq!(program.shell("cargo build"), Tool::Runs);
        assert_eq!(caller.ends(&seat, "crashed"), 0);

        // The model stops. It is told once to report, and does not.
        let Turn::GoesOn(told) = program.turn_ends(false) else {
            panic!("a session that owes its report is told so");
        };
        assert!(told.contains("vega report done"), "{told}");
        assert_eq!(program.turn_ends(true), Turn::Stops);
        // The program ends.
        program.ends("other");

        assert_eq!(caller.ends(&seat, "crashed"), 1);
        // The seat keeps its bead: the next session goes on with it.
        let shown = caller.slayer(&["show", &task]);
        assert_eq!(shown["owner"]["seat"], seat.as_str(), "{shown}");
        // Its token is dead.
        let (code, refused) = caller.vega(&launched.env[env::TOKEN], &["may-work"]);
        assert_eq!(
            (code, refused["error"]["code"].as_str()),
            (1, Some("dead_token"))
        );

        // The other way round: the session the daemon starts for the seat
        // next reports, and its end is no crash.
        let (mut second, again) = caller.next_session(&seat);
        assert_ne!(again.env[env::TOKEN], launched.env[env::TOKEN]);
        assert_ne!(second.session_id, program.session_id);
        let (code, _) = caller.agent(&mut second, &again, &["brief"]);
        assert_eq!(code, 0);
        let (code, _) = caller.agent(&mut second, &again, &["report", "done"]);
        assert_eq!(code, 0);
        assert_eq!(second.turn_ends(false), Turn::Stops);
        second.ends("other");

        assert_eq!(caller.ends(&seat, "crashed"), 1);
        assert_eq!(caller.ends(&seat, "reported"), 1);
    });
}

#[test]
fn a_session_is_started_with_its_token_in_the_environment_and_in_no_file_and_no_argument() {
    with_daemon(|caller, project| {
        let (_, seat) = task_assigned(caller, project);
        let (program, launched) = caller.next_session(&seat);
        let token = &launched.env[env::TOKEN];
        let id = &launched.env[env::BRIEF];

        assert!(token.len() > 8);
        assert!(
            launched
                .command
                .iter()
                .all(|word| !word.contains(token.as_str()))
        );
        assert_eq!(launched.env[env::SEAT], seat);
        assert_eq!(launched.env[env::ROLE], "sentinel");
        // The session's files: its own directory in the state tree.
        let dir = session_dir(&caller.sessions, &id.parse().expect("a summon id"));
        let settings = dir.join(SETTINGS);
        let named = launched
            .command
            .windows(2)
            .any(|pair| pair[0] == "--settings" && Path::new(&pair[1]) == settings);
        assert!(named, "{:?}", launched.command);
        for entry in std::fs::read_dir(&dir)
            .expect("the session's directory")
            .flatten()
        {
            let text = std::fs::read_to_string(entry.path()).expect("a text");
            assert!(!text.contains(token.as_str()), "{:?}", entry.path());
        }
        // The conversation it was started with is kept beside them.
        let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
        assert_eq!(conversation.trim(), program.session_id);
        // The role is the shipped Sentinel: one prompt, in mode cli.
        let role = std::fs::read_to_string(dir.join(vega_harness_claude::ROLE)).unwrap();
        assert!(role.contains("You are a Sentinel of vega"), "{role}");
        assert!(role.contains("never through this chat"), "{role}");
        assert!(launched.command.contains(&"--print".to_owned()));
        assert_eq!(program.permission_mode, "dontAsk");
        // Nothing was written into the directory it works in.
        assert_eq!(std::fs::read_dir(&caller.work_dir).unwrap().count(), 0);
    });
}
