//! The exit test of `PLAN.md` step 9, as reworked on 2026-12-23: a
//! session without a claim cannot hand anything in, and a session that
//! ends without a report is recorded as a crash.
//!
//! Everything is real but the model and the mux. A daemon over the fakes
//! listens on a socket in a throwaway directory, configured with the
//! role files and the harness profile maykr ships. The Slayer and the
//! agent call it through the CLI: CLI, API, engine. The session is
//! started by the engine through the launching mux with this adapter's
//! plan. No hook asks the daemon anything: the agent is the test, which
//! calls the CLI with the environment the mux was handed, and the end of
//! the program is what the mux reports.

mod support;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use maykr_api::{
    Added, Api, Credentials, MayOpen, OnboardParts, Parts, ProjectError, Projects, Reply, Request,
    Response, Settings, Tokens, Verb,
};
use maykr_cli::Env;
use maykr_core::harness::PlanFile;
use maykr_core::harness_config::{Host, Profile};
use maykr_core::{
    ArenaName, GuardCall, ProjectKey, RoleName, SeatAddress, SummonId, Tier, Timestamp, Worktrees,
    env,
};
use maykr_daemon::allowed::Known;
use maykr_daemon::arenas::ARENAS;
use maykr_daemon::files::{self, DEFAULT_ROLES};
use maykr_daemon::launch::{
    CONVERSATION, HOUSE, OPENING, TOKEN as TOKEN_FILE, random, session_dir,
};
use maykr_daemon::profiles;
use maykr_daemon::programs::PROGRAMS;
use maykr_daemon::{
    CONFIG_ENV, Endpoint, Home, Launching, Listener, RoleSetup, STATE_ENV, Setup, SocketTransport,
};
use maykr_harness_claude::trust::{state_file, trusts};
use maykr_harness_claude::{ClaudeHarness, NAME, PROFILE, SETTINGS};
use maykr_testkit::{
    FakeForge, FakeGate, FakeLedger, FakeMux, FakeProjects, FakeProof, FakeTokens, SharedBeadStore,
};
use serde_json::Value;
use support::{Scratch, object, settings_of};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// The token of the request that ends the daemon of a test.
const OVER: &str = "the-test-is-over";

/// The Projects of the fakes, with the launching mux in front of the
/// fake mux: what the daemon of the first install will put together.
struct Factory {
    inner: FakeProjects,
    harness: ClaudeHarness,
    roles: BTreeMap<RoleName, RoleSetup>,
    openings: BTreeMap<RoleName, MayOpen>,
    sessions: PathBuf,
    work_dir: PathBuf,
    host: Host,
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
            host: self.host.clone(),
            guard: GuardCall {
                command: vec!["/opt/maykr/bin/maykr-shim".to_owned(), "guard".to_owned()],
            },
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

    fn openings(&self, _: &ProjectKey) -> BTreeMap<RoleName, MayOpen> {
        self.openings.clone()
    }

    fn acts_as_slayer(&self, _: &ProjectKey) -> Option<RoleName> {
        None
    }

    fn onboarding(&self) -> Result<OnboardParts<Self::Mux>, String> {
        Err("this factory opens none".to_owned())
    }

    fn branch(&self, project: &ProjectKey, seat: &SeatAddress) -> Option<String> {
        self.inner.branch(project, seat)
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        self.inner.worktrees(project, arena)
    }
}

/// A session the daemon started: what the mux was handed for it.
#[derive(Debug)]
struct Launched {
    arena: ArenaName,
    id: SummonId,
    command: Vec<String>,
    env: BTreeMap<String, String>,
    /// What the file its environment names holds.
    token: String,
}

impl Launched {
    /// The value of an option of its command line.
    fn option(&self, name: &str) -> Option<&str> {
        let at = self.command.iter().position(|word| word == name)?;
        self.command.get(at + 1).map(String::as_str)
    }
}

/// The side of the test that calls the daemon: the Slayer and the agent.
struct Caller {
    daemon: String,
    slayer: String,
    launched: Receiver<Launched>,
    /// The sessions that were started and that nobody has asked for yet.
    waiting: RefCell<Vec<Launched>>,
    /// Tells the mux of the daemon that the program of a session is over.
    ending: Sender<(ArenaName, SummonId)>,
    work_dir: PathBuf,
    sessions: PathBuf,
    host: Host,
}

impl Caller {
    /// One run of the CLI over the socket, by whoever holds `token`.
    fn maykr(&self, token: &str, args: &[&str]) -> (u8, Value) {
        let mut args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
        args.push("--json".to_owned());
        let env = Env::new("maykr")
            .with(env::TOKEN, token)
            .with(env::DAEMON, self.daemon.clone());
        let mut transport = maykr_cli::connect(&env);
        let out = maykr_cli::run(&args, &env, &mut *transport);
        let reply = serde_json::from_str(&out.stdout);
        (
            out.code,
            reply.unwrap_or_else(|error| panic!("{error}: {}", out.stdout)),
        )
    }

    /// One run of the Slayer that must go well.
    fn slayer(&self, args: &[&str]) -> Value {
        let (code, reply) = self.maykr(&self.slayer, args);
        assert_eq!(code, 0, "maykr {}: {reply}", args.join(" "));
        reply
    }

    fn steer(&self, how: &[&str], bead: &str) {
        let mut line = how.to_vec();
        line.push(bead);
        let preview = self.slayer(&line);
        self.slayer(&["apply", preview["token"].as_str().expect("a token")]);
    }

    /// The next session the daemon starts for a seat: what the mux was
    /// handed for it. Sessions of other seats wait until they are asked
    /// for.
    fn next_session(&self, seat: &str) -> Launched {
        let wait = Duration::from_secs(10);
        let mut waiting = self.waiting.borrow_mut();
        loop {
            if let Some(at) = waiting.iter().position(|one| one.env[env::SEAT] == seat) {
                return waiting.remove(at);
            }
            let launched = self.launched.recv_timeout(wait);
            waiting.push(launched.unwrap_or_else(|_| panic!("no session is started for {seat}")));
        }
    }

    /// The session the daemon started for the UAC of the Project.
    fn next_uac(&self, project: &str) -> Launched {
        self.next_session(&format!("uac@{project}"))
    }

    /// The agent of a session calls the CLI, with the environment its
    /// program was started with.
    fn agent(&self, launched: &Launched, args: &[&str]) -> (u8, Value) {
        assert_eq!(launched.env[env::DAEMON], self.daemon);
        self.maykr(&launched.token, args)
    }

    /// What the agent is refused with, by its code.
    fn refused(&self, launched: &Launched, args: &[&str]) -> String {
        let (code, reply) = self.agent(launched, args);
        assert_ne!(code, 0, "maykr {}: {reply}", args.join(" "));
        let code = reply["error"]["code"].as_str();
        code.unwrap_or_else(|| panic!("{reply}")).to_owned()
    }

    /// The check a shim makes before a commit and a push: whether the
    /// session may work, and when not, the code of the reason.
    fn may_work(&self, launched: &Launched) -> Result<(), String> {
        let (code, reply) = self.agent(launched, &["may-work"]);
        if code == 0 {
            assert_eq!(reply["allowed"], true, "{reply}");
            return Ok(());
        }
        let why = reply["why"]["code"]
            .as_str()
            .or(reply["error"]["code"].as_str());
        Err(why.unwrap_or_else(|| panic!("{reply}")).to_owned())
    }

    /// The program of a session is over: its window closed, it crashed,
    /// somebody typed `/exit`. Nothing tells the daemon but its mux, at
    /// the next beat.
    fn program_ends(&self, launched: &Launched) {
        let over = (launched.arena.clone(), launched.id.clone());
        self.ending.send(over).expect("the daemon runs");
        self.slayer(&["health"]);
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
    let project: ProjectKey = "maykr".parse().expect("a project key");

    // The configuration of the Project: the role files maykr ships.
    let config = home.project_config(&project);
    std::fs::create_dir_all(config.join("roles")).expect("the configuration tree");
    let limits = "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n";
    std::fs::write(config.join("limits.toml"), limits).expect("limits");
    for (name, text) in DEFAULT_ROLES {
        std::fs::write(config.join(format!("roles/{name}.toml")), text).expect("a role file");
    }
    // The Arenas, and what each can do: no shipped role names its own.
    let arenas = "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"daemon\"]\n\n\
                  [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\n";
    std::fs::write(home.config().join(ARENAS), arenas).expect("the arenas");
    // The configuration of the harness: the global layer maykr ships.
    let file = profiles::global_file(&home, NAME);
    std::fs::create_dir_all(file.parent().expect("a directory")).expect("the profiles");
    std::fs::write(file, PROFILE).expect("a profile");
    // Both have the harness. Nothing here runs what the file names.
    let none = "\"/bin/false\"";
    let own = format!("git = {none}\nmaykr = {none}\nshim = {none}\npath = []\n");
    let mut programs = format!("store = {none}\nmux = {none}\n{own}");
    for arena in ["ganymede", "triton"] {
        let there = format!("[arena.{arena}]\n{own}[arena.{arena}.harness]\n{NAME} = {none}\n");
        programs.push_str(&there);
    }
    std::fs::write(home.config().join(PROGRAMS), programs).expect("the programs");
    let known = [Known {
        name: NAME.to_owned(),
        several: false,
        effort: None,
    }];
    let files = files::load(&home, &project, &known).expect("the configuration");

    let work_dir = root.join("work");
    std::fs::create_dir_all(&work_dir).expect("a work directory");
    // The home of the Arena user, where the harness has run once.
    let host = scratch.host("home");
    let endpoint = Endpoint::Unix(root.join("d.sock"));
    let listener = Listener::bind(&endpoint).expect("bind");
    let sessions = home.project_state(&project).join("sessions");
    let fakes = FakeProjects::new(files.config.clone());
    let factory = Factory {
        inner: fakes.clone(),
        harness: support::harness(),
        roles: files.setups.clone(),
        openings: files.openings(),
        sessions: sessions.clone(),
        work_dir: work_dir.clone(),
        host: host.clone(),
        daemon: endpoint.to_string(),
    };
    let mut tokens = FakeTokens::new();
    let slayer = tokens.mint_slayer("a device", T0).expect("a Slayer login");
    let proof = FakeProof::new("the Slayer's key");
    let mut api = Api::new(factory, tokens, proof, Settings::default());

    let (tell, launched): (Sender<Launched>, _) = channel();
    let (ending, ended): (Sender<(ArenaName, SummonId)>, _) = channel();
    let caller = Caller {
        daemon: endpoint.to_string(),
        slayer,
        launched,
        waiting: RefCell::new(Vec::new()),
        ending,
        work_dir,
        sessions,
        host,
    };
    let playing = thread::spawn(move || {
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scenario(&caller, "maykr");
        }));
        // Tell the daemon that the test is over, however it went.
        let over = maykr_api::Envelope {
            request: Request::new(Verb::Health {}),
            token: Some(OVER.to_owned()),
        };
        let mut transport = SocketTransport::new(caller.daemon.parse().expect("an endpoint"));
        let _ = maykr_api::Transport::call(&mut transport, &over);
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
            // A program that is over is what the mux says from now on.
            for (arena, id) in ended.try_iter() {
                mux.end(&arena, &id);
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
                arena: arena.clone(),
                id: id.clone(),
                command: spec.run.command.clone(),
                // Read when the program starts: the file goes with it.
                token: std::fs::read_to_string(&spec.run.env[env::TOKEN_FILE])
                    .expect("the file of the token")
                    .trim()
                    .to_owned(),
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

#[test]
fn a_session_without_a_claim_cannot_hand_anything_in() {
    with_daemon(|caller, project| {
        let (task, seat) = task_assigned(caller, project);
        let sentinel = caller.next_session(&seat);

        // The session was started and has fetched no brief: it has no
        // claim. Nothing stops its tools any more, and nothing it could
        // hand in is taken: not its report, and not the commit or the
        // push its shim asks about.
        assert_eq!(caller.refused(&sentinel, &["report", "done"]), "no_session");
        assert_eq!(caller.may_work(&sentinel), Err("no_session".to_owned()));
        let shown = caller.slayer(&["show", &task]);
        assert_eq!(shown["owner"], Value::Null, "{shown}");

        // Nor is a landing: the seat that may ask for one is the UAC,
        // which the go woke. Without its brief it asks for none.
        let uac = caller.next_uac(project);
        assert_eq!(caller.refused(&uac, &["land", &task]), "no_session");
        // With its brief the same call gets as far as the question
        // itself: there is nothing reported to land yet.
        let (code, brief) = caller.agent(&uac, &["brief"]);
        assert_eq!(code, 0, "{brief}");
        assert_ne!(caller.refused(&uac, &["land", &task]), "no_session");

        // The brief is the claim. With it the shim's check passes.
        let (code, brief) = caller.agent(&sentinel, &["brief"]);
        assert_eq!(code, 0, "{brief}");
        assert_eq!(brief["claim"], 1, "{brief}");
        assert_eq!(caller.may_work(&sentinel), Ok(()));

        // A hold takes the right to hand in away, and clearing it gives
        // it back.
        caller.steer(&["hold"], &task);
        assert_eq!(caller.may_work(&sentinel), Err("held".to_owned()));
        caller.steer(&["clear", "hold"], &task);
        assert_eq!(caller.may_work(&sentinel), Ok(()));

        // The report is handed in once. After it the session has no claim
        // to hand anything in under: its token is dead.
        let (code, reported) = caller.agent(&sentinel, &["report", "done"]);
        assert_eq!(code, 0, "{reported}");
        assert_eq!(caller.refused(&sentinel, &["report", "done"]), "dead_token");
        assert_eq!(caller.may_work(&sentinel), Err("dead_token".to_owned()));
    });
}

#[test]
fn a_session_that_ends_without_a_report_is_recorded_as_a_crash() {
    with_daemon(|caller, project| {
        let (task, seat) = task_assigned(caller, project);
        let first = caller.next_session(&seat);
        let (code, _) = caller.agent(&first, &["brief"]);
        assert_eq!(code, 0);
        assert_eq!(caller.may_work(&first), Ok(()));
        assert_eq!(caller.ends(&seat, "crashed"), 0);

        // The program ends, and the session has not reported. No hook
        // says so: the mux does, when the daemon next asks it.
        caller.program_ends(&first);

        assert_eq!(caller.ends(&seat, "crashed"), 1);
        // The seat keeps its bead: the next session goes on with it.
        let shown = caller.slayer(&["show", &task]);
        assert_eq!(shown["owner"]["seat"], seat.as_str(), "{shown}");
        // Its token is dead.
        assert_eq!(caller.may_work(&first), Err("dead_token".to_owned()));

        // The other way round: the session the daemon starts for the seat
        // next reports, and the end of its program is no crash.
        let second = caller.next_session(&seat);
        assert_ne!(second.token, first.token);
        assert_ne!(second.option("--session-id"), first.option("--session-id"));
        let (code, _) = caller.agent(&second, &["brief"]);
        assert_eq!(code, 0);
        let (code, _) = caller.agent(&second, &["report", "done"]);
        assert_eq!(code, 0);
        caller.program_ends(&second);

        assert_eq!(caller.ends(&seat, "crashed"), 1);
        assert_eq!(caller.ends(&seat, "reported"), 1);
    });
}

#[test]
fn a_session_runs_on_the_model_of_its_tier_and_a_label_on_its_bead_changes_the_next_one() {
    with_daemon(|caller, project| {
        let shipped = Profile::parse(PROFILE).expect("the shipped profile");
        let models = shipped.models().expect("every tier").expect("a table");
        let model = |of: &Launched| of.option("--model").map(str::to_owned);
        let (task, seat) = task_assigned(caller, project);

        // Each on the tier its shipped role file names.
        let (uac, first) = (caller.next_uac(project), caller.next_session(&seat));
        assert_eq!(model(&uac).as_deref(), Some(models.of(Tier::Flagship)));
        assert_eq!(model(&first).as_deref(), Some(models.of(Tier::Balanced)));

        // The UAC labels the bead with the command its prompt names. A
        // second tier is refused.
        assert_eq!(caller.agent(&uac, &["brief"]).0, 0);
        let budget = ["label", "add", &task, "tier:budget"];
        assert_eq!(caller.agent(&uac, &budget).0, 0);
        let second = ["label", "add", &task, "tier:flagship"];
        assert_eq!(caller.refused(&uac, &second), "bad_request");

        // The session that ran was left alone. It ends, and the next one
        // is on the tier of the label.
        caller.program_ends(&first);
        let next = caller.next_session(&seat);
        assert_eq!(model(&next).as_deref(), Some(models.of(Tier::Budget)));
    });
}

#[test]
fn a_session_the_slayer_opens_runs_on_the_model_of_the_tier_its_role_file_names() {
    with_daemon(|caller, project| {
        let shipped = Profile::parse(PROFILE).expect("the shipped profile");
        let models = shipped.models().expect("every tier").expect("a table");
        caller.slayer(&["project", "add", project]);

        let opened = caller.slayer(&["open", "uac"]);

        // The one session of the seat is the one that was opened, and the
        // shipped role file of the UAC names its tier.
        let uac = caller.next_uac(project);
        assert_eq!(opened["summon"], uac.id.to_string(), "{opened}");
        assert_eq!(uac.option("--model"), Some(models.of(Tier::Flagship)));
        // That file proposes yolo for it, and nobody chose otherwise.
        assert_eq!(uac.option("--permission-mode"), Some("bypassPermissions"));
    });
}

#[test]
fn a_session_is_started_as_the_terminal_program_with_its_role_as_the_first_message() {
    with_daemon(|caller, project| {
        let (_, seat) = task_assigned(caller, project);
        let launched = caller.next_session(&seat);
        let token = &launched.token;
        let id = &launched.env[env::BRIEF];

        // The token is in the file the environment names: not in the
        // environment itself, not in an argument and in no other file.
        assert!(token.len() > 8);
        assert!(launched.env.values().all(|value| !value.contains(token)));
        let in_command = launched
            .command
            .iter()
            .any(|word| word.contains(token.as_str()));
        assert!(!in_command);
        assert_eq!(launched.env[env::SEAT], seat);
        assert_eq!(launched.env[env::ROLE], "sentinel");
        // The Sentinel needs an Arena that builds, and runs in the one
        // that does.
        assert_eq!(launched.arena.to_string(), "triton");

        // The first message: what every session is told, the shipped
        // prompt of the Sentinel, and the first task.
        let first = launched.command.last().expect("a first message");
        assert!(first.starts_with(HOUSE), "{first}");
        assert!(first.contains("You are a Sentinel of maykr"), "{first}");
        assert!(first.ends_with(OPENING), "{first}");
        assert_eq!(launched.option("--permission-mode"), Some("dontAsk"));
        for gone in ["--print", "--append-system-prompt-file"] {
            assert!(!launched.command.iter().any(|word| word == gone), "{gone}");
        }

        // The session's files: its own directory in the state tree.
        let dir = session_dir(&caller.sessions, &id.parse().expect("a summon id"));
        let settings = dir.join(SETTINGS);
        assert_eq!(
            launched.option("--settings").map(Path::new),
            Some(&*settings)
        );
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&dir)
            .expect("the session's directory")
            .flatten()
        {
            let text = std::fs::read_to_string(entry.path()).expect("a text");
            // The token has a file of its own.
            let holds = entry.file_name() == TOKEN_FILE;
            assert_eq!(text.contains(token.as_str()), holds, "{:?}", entry.path());
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        assert_eq!(names, [CONVERSATION, SETTINGS, TOKEN_FILE]);
        // The conversation it was started with is kept beside them.
        let conversation = std::fs::read_to_string(dir.join(CONVERSATION)).unwrap();
        assert_eq!(Some(conversation.trim()), launched.option("--session-id"));

        // The settings are what the layers declare (here the shipped
        // global one) and what the role may do. The one hook in them is the
        // guard.
        let file = PlanFile {
            text: std::fs::read_to_string(&settings).unwrap(),
            path: settings,
        };
        let settings = settings_of(&[file]);
        let hooks = settings["hooks"].as_object().expect("the hooks");
        assert_eq!(hooks.len(), 1, "{hooks:?}");
        let guard = &hooks["PreToolUse"][0]["hooks"][0];
        assert_eq!(guard["command"], "/opt/maykr/bin/maykr-shim");
        assert_eq!(settings["env"]["DISABLE_AUTOUPDATER"], "1");
        assert_eq!(settings["statusLine"]["command"], "maykr-statusline");
        assert_eq!(settings["theme"], "dark");
        let allow = settings["permissions"]["allow"].as_array().expect("rules");
        assert!(allow.contains(&serde_json::json!("Edit")), "{allow:?}");
        assert!(!allow.contains(&serde_json::json!("WebFetch")), "{allow:?}");

        // The directory it works in was trusted before the start, in the
        // state file of the Arena user, and nothing was written into it.
        let state = object(&state_file(&caller.host));
        assert!(
            trusts(&state, caller.work_dir.to_str().unwrap()),
            "{state:?}"
        );
        assert_eq!(std::fs::read_dir(&caller.work_dir).unwrap().count(), 0);
    });
}
