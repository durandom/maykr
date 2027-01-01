//! `maykr tool list`, `maykr tool check` and `maykr tool upgrade`, through the
//! CLI against the API over fakes: what each prints, and the exit code a
//! script can go by.

use std::collections::BTreeMap;
use std::time::Duration;

use maykr_api::{Api, Credentials, InMemory, Request, Settings, Tokens};
use maykr_cli::{Env, Output, TOKEN_ENV};
use maykr_core::rule::SeatScope;
use maykr_core::{ArenaName, Timestamp, Tool, ToolVersion, Wanted};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, ManagedTool, RoleConfig, Tools};
use maykr_testkit::{FakeBackup, FakeProjects, FakeProof, FakeTokens, FakeTool};
use serde_json::Value;

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn config() -> Config {
    let role = |arena: ArenaName, scope, claims| RoleConfig {
        arena,
        scope,
        claims,
        model: Default::default(),
        tiers: None,
    };
    let name = |text: &str| text.parse().expect("a role name");
    Config {
        project: "maykr".parse().expect("a project key"),
        roles: BTreeMap::from([
            (
                name("uac"),
                role(arena("ganymede"), SeatScope::Project, false),
            ),
            (
                name("sentinel"),
                role(arena("triton"), SeatScope::Bead, true),
            ),
        ]),
        cap: 3,
        receipt_deadline: Duration::from_secs(60),
        lease: Duration::from_secs(3600),
        max_starts: 3,
        max_hops: DEFAULT_MAX_HOPS,
        hold_deadline: Duration::from_secs(120),
        silent_after: Duration::ZERO,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    }
}

/// A tool with 1.1.0 in use and 1.2.0 to be had.
fn behind() -> FakeTool {
    let mut tool = FakeTool::new();
    let old = version("1.1.0");
    tool.stock(&old);
    tool.install(&Wanted::Version(old.clone()))
        .expect("installed");
    tool.activate(&old).expect("in use");
    tool.stock(&version("1.2.0"));
    tool.offer(&version("1.2.0"));
    tool
}

/// A daemon with the work store's tool on its own host and the mux's tool
/// on two Arenas, and the Slayer logged in.
struct World {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    store: FakeTool,
    backup: FakeBackup,
    mux_near: FakeTool,
    mux_far: FakeTool,
    slayer: String,
}

impl World {
    fn new() -> Self {
        let mut tokens = FakeTokens::new();
        let slayer = tokens.mint_slayer("a device", NOW).expect("a token");
        Self {
            projects: FakeProjects::new(config()),
            tokens,
            proof: FakeProof::new("the Slayer's key"),
            store: behind(),
            backup: FakeBackup::new(),
            mux_near: behind(),
            mux_far: behind(),
            slayer,
        }
    }

    fn tools(&self) -> Tools {
        let managed = |name: &str, at: &str, tool: &FakeTool| ManagedTool {
            name: name.parse().expect("a tool name"),
            arena: arena(at),
            tool: Box::new(tool.clone()),
            backup: None,
        };
        let mut store = managed("work-store", "ganymede", &self.store);
        store.backup = Some(Box::new(self.backup.clone()));
        Tools::new()
            .with(store)
            .with(managed("mux", "ganymede", &self.mux_near))
            .with(managed("mux", "triton", &self.mux_far))
    }

    /// One run of the CLI by whoever holds `token`.
    fn run(&self, token: &str, args: &[&str]) -> Output {
        let settings = Settings::default();
        let (projects, tokens, proof) = (
            self.projects.clone(),
            self.tokens.clone(),
            self.proof.clone(),
        );
        let mut api = Api::new(projects, tokens, proof, settings).with_tools(self.tools());
        let mut transport =
            InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, NOW));
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let env = Env::new("~/.local/bin/maykr").with(TOKEN_ENV, token);
        maykr_cli::run(&args, &env, &mut transport)
    }

    fn slayer(&self, args: &[&str]) -> Output {
        self.run(&self.slayer, args)
    }
}

fn json(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

#[test]
fn list_shows_every_tool_on_every_arena_and_says_what_to_do_next() {
    let w = World::new();
    w.mux_far.drift("9.9.9");

    let out = w.slayer(&["tool", "list"]);

    assert_eq!((out.code, out.stderr.as_str()), (0, ""));
    let expected = "\
tools[3]{name,arena,in_use,available,state}:
  work-store,ganymede,1.1.0,1.2.0,behind
  mux,ganymede,1.1.0,1.2.0,behind
  mux,triton,\"\",1.2.0,unknown
problems[1]{name,arena,problem}:
  mux,triton,\"version 1.1.0 was taken into use, and what is there says \\\"9.9.9\\\"\"
help[2]:
  Run `maykr tool upgrade work-store` to install, check and take into use what is available (Slayer only)
  Run `maykr tool check work-store` to run the check of the version in use (Slayer only)
";
    assert_eq!(out.stdout, expected);
    // Listing ran nothing and changed nothing.
    assert_eq!(w.store.on_disk(), [version("1.1.0")]);
}

#[test]
fn check_exits_with_1_when_a_version_in_use_does_not_pass_and_names_the_case() {
    let w = World::new();

    let passed = w.slayer(&["tool", "check", "mux"]);
    assert_eq!(passed.code, 0, "{}", passed.stdout);
    assert!(
        passed.stdout.contains("mux,ganymede,1.1.0,true,"),
        "{}",
        passed.stdout
    );
    assert!(!passed.stdout.contains("failed["), "{}", passed.stdout);

    w.mux_far.fail(&version("1.1.0"), "no server comes up");
    let failed = w.slayer(&["tool", "check", "mux"]);
    assert_eq!(failed.code, 1, "{}", failed.stdout);
    assert!(
        failed.stdout.contains("mux,triton,1.1.0,false,"),
        "{}",
        failed.stdout
    );
    assert!(
        failed.stdout.contains("failed[1]{arena,case,failure}:"),
        "{}",
        failed.stdout
    );
    assert!(
        failed.stdout.contains("no server comes up"),
        "{}",
        failed.stdout
    );
    // On the one Arena where it passes, it passes.
    let near = w.slayer(&["tool", "check", "mux", "--arena", "ganymede"]);
    assert_eq!(near.code, 0, "{}", near.stdout);
    // The same as JSON: the reply of the daemon, and the same exit code.
    let asked = w.slayer(&["tool", "check", "mux", "--json"]);
    assert_eq!(asked.code, 1);
    let reply = json(&asked);
    assert_eq!(reply["type"], "tool_checks");
    let checks = &reply["checks"];
    assert_eq!(checks[1]["passed"], false);
    assert_eq!(checks[1]["arena"], "triton");
}

#[test]
fn upgrade_says_what_it_did_and_exits_with_0_only_when_the_tool_is_as_it_should_be() {
    let w = World::new();
    w.mux_far.fail(&version("1.2.0"), "no server comes up");

    let out = w.slayer(&["tool", "upgrade", "mux"]);

    assert_eq!(out.code, 1, "{}", out.stdout);
    let expected = "\
upgrades[2]{name,arena,outcome,from,to,backup}:
  mux,ganymede,upgraded,1.1.0,1.2.0,\"\"
  mux,triton,check_failed,1.1.0,1.2.0,\"\"
failed[1]{arena,case,failure}:
  triton,does what the adapter needs,no server comes up
help[2]:
  The version that failed lies on disk and is not in use; the one before still is
  The version before stays on disk to go back to
";
    assert_eq!(out.stdout, expected);
    assert_eq!(w.mux_far.in_use(), Some(version("1.1.0")));

    // The work store's tool: the backup that went before is named.
    let out = w.slayer(&["tool", "upgrade", "work-store"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("work-store,ganymede,upgraded,1.1.0,1.2.0,backup-1"),
        "{}",
        out.stdout
    );
    // Again: nothing to do is a good outcome.
    let again = w.slayer(&["tool", "upgrade", "work-store"]);
    assert_eq!(again.code, 0, "{}", again.stdout);
    assert!(again.stdout.contains("up_to_date"), "{}", again.stdout);
}

#[test]
fn where_the_daemon_cannot_install_upgrade_says_what_a_person_must_do() {
    let w = World::new();
    w.mux_near.human_only("Put the app into /Applications.");

    let out = w.slayer(&["tool", "upgrade", "mux", "--arena", "ganymede"]);

    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(
        out.stdout.contains("mux,ganymede,needs_human,"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("Put the app into /Applications."),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("Run `maykr tool upgrade mux` again"),
        "{}",
        out.stdout
    );
    // The version in use can still be checked.
    assert_eq!(
        w.slayer(&["tool", "check", "mux", "--arena", "ganymede"])
            .code,
        0
    );
}

#[test]
fn a_tool_nobody_manages_and_a_name_that_is_none_are_told_apart() {
    let w = World::new();

    let unknown = w.slayer(&["tool", "check", "forge", "--json"]);
    assert_eq!(unknown.code, 1);
    assert_eq!(json(&unknown)["error"]["code"], "no_tool");
    let help = json(&unknown)["help"].to_string();
    assert!(help.contains("maykr tool list"), "{help}");

    // A name that cannot be one never reaches the daemon.
    for line in [
        &["tool", "check", "No Tool"][..],
        &["tool", "check"],
        &["tool", "upgrade", "mux", "--arena", "Not An Arena"],
    ] {
        let wrong = w.slayer(line);
        assert_eq!(wrong.code, 2, "{line:?}: {}", wrong.stdout);
    }
}

#[test]
fn a_session_lists_the_tools_and_is_refused_the_rest() {
    let mut w = World::new();
    let seat = "uac@maykr".parse().expect("a seat");
    let summon = "1:r4-assign:uac@maykr".parse().expect("a summon id");
    let minted = w.tokens.mint_session(&seat, &summon).expect("a token");

    assert_eq!(w.run(&minted.token, &["tool", "list"]).code, 0);
    for line in [
        &["tool", "check", "mux", "--json"],
        &["tool", "upgrade", "mux", "--json"],
    ] {
        let out = w.run(&minted.token, line);
        assert_eq!(out.code, 1);
        assert_eq!(json(&out)["error"]["code"], "not_slayer");
    }
    assert_eq!(w.mux_near.on_disk(), [version("1.1.0")]);
}
