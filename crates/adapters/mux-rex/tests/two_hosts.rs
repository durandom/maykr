//! The rex adapter passes the contract of the Mux facade with one Arena on
//! this host and one on another, in both orders.
//!
//! Not run unless asked for: `MAYKR_TEST_REX_SSH` names the other host as
//! `[<user>@]<host>:<path>`. The account takes a key without a question
//! (from an agent when `SSH_AUTH_SOCK` names one), the key of the host is
//! known, and the path is that of the rex there. A rex server of the
//! account runs there already.
//!
//! ```text
//! MAYKR_TEST_REX_SSH=builder@second.example:/home/builder/.local/bin/rex \
//!     cargo test -p maykr-mux-rex --test two_hosts -- --include-ignored
//! ```
//!
//! The Arena on this host is a rex server private to the test process. On
//! the other host the tests use the account's own server, asked over there
//! as the daemon asks it: no other test shows that the rex there finds it.
//! They start sessions that run a shell script (the stand-in of `support`,
//! which writes to its terminal alone) in a namespace of their own
//! (`t<pid>-<salt>-<n>`), and as a person beside them. They take away only
//! what they made when a case is over, and neither stop nor restart nor
//! configure the server.
//!
//! A person works on that server. The cases of the contract name a Project,
//! `maykr`, and the adapter puts the sessions of a Project into the session
//! of rex that has its name: the person may have one. So on a server it
//! does not own a bench has every start go into a session of rex of its
//! own, labelled with its namespace, and takes that one away when the case
//! is over, by what the server called it and only when nothing is in it. And
//! its mux asks no app to show anything: an app there is the person's.
//! The two tests at the end of this file see that on a private server which
//! plays the other host, so they run without one.

mod support;

use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use maykr_core::{LaunchSpec, Mux, Started, SummonId, Switched};
use maykr_exec_ssh::SshExec;
use maykr_mux_rex::Server;
use support::{Bench, PrivateServer, Reached, UNLIMITED, arena, over_there, skipped};

/// Names the other host: `[<user>@]<host>:<absolute path of the rex there>`.
const OTHER_HOST: &str = "MAYKR_TEST_REX_SSH";

/// The account, the host and the rex there, from what the variable says.
fn other_host(named: &str) -> Option<(Option<&str>, &str, &Path)> {
    let (target, rex) = named.split_once(':')?;
    let (user, host) = match target.split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, target),
    };
    let rex = Path::new(rex);
    rex.is_absolute().then_some((user, host, rex))
}

/// Why the cases are not run, when they are not.
fn not_asked_for() -> Option<String> {
    if let Some(reason) = skipped() {
        return Some(reason);
    }
    match std::env::var(OTHER_HOST) {
        Ok(named) if !named.is_empty() => None,
        _ => Some(format!("{OTHER_HOST} names no second host")),
    }
}

/// The server private to this test process, on this host.
fn here() -> &'static PrivateServer {
    static SERVER: OnceLock<PrivateServer> = OnceLock::new();
    SERVER.get_or_init(|| PrivateServer::start("here", &UNLIMITED))
}

/// The account's own server on the other host, as the one of the Arena
/// `of`.
fn there(of: &str) -> Reached {
    let named = std::env::var(OTHER_HOST).expect("asked for");
    let (user, host, rex) = other_host(&named)
        .unwrap_or_else(|| panic!("{OTHER_HOST}={named:?} is not [<user>@]<host>:<path of rex>"));
    let mut exec = SshExec::new(arena(of), user, host).expect("a host for ssh");
    if let Some(agent) = std::env::var_os("SSH_AUTH_SOCK") {
        exec = exec.env("SSH_AUTH_SOCK", agent);
    }
    let way = move || Rc::new(exec.clone()) as Rc<_>;
    Reached::there(Server::own(), &arena(of), way, rex)
}

/// The Arena the cases mostly use is on this host, the other one there.
mod here_first {
    use super::*;

    fn bench() -> Bench {
        Bench::stand_in(here(), &there("triton"), here().no_server())
    }

    maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex on two hosts, and only when asked"] || Box::new(bench()), unless not_asked_for);
}

/// The Arena the cases mostly use is on the other host.
mod there_first {
    use super::*;

    fn bench() -> Bench {
        Bench::stand_in(&there("ganymede"), here(), here().no_server())
    }

    maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex on two hosts, and only when asked"] || Box::new(bench()), unless not_asked_for);
}

// What a bench does on a server it does not own, seen without a second host:
// a server private to the test plays the one of the account over there. It
// is asked on "its own host", and the bench is told that a person works on
// it.

/// The private server `theirs` as the server of ganymede, which is someone
/// else's.
fn someone_elses(theirs: &PrivateServer) -> Reached {
    over_there("ganymede", theirs.dir(), "s.sock").of_someone_else()
}

fn sentinel() -> (SummonId, LaunchSpec) {
    let id: SummonId = "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("an id");
    let bead = "maykr-12".parse().expect("a bead id");
    let spec = LaunchSpec::for_summon(&id, &bead);
    (id, spec)
}

/// Why the session is not shown. A host with much to do may cut the look
/// off before the answer: asked again then.
fn not_shown(bench: &mut Bench, id: &SummonId) -> String {
    let ganymede = arena("ganymede");
    for _ in 0..20 {
        match bench.mux.switch_to(&ganymede, id, None) {
            Ok(Switched::No { why }) if why.contains(" in time") => {}
            Ok(Switched::No { why }) => return why,
            other => panic!("no app is asked there: {other:?}"),
        }
    }
    panic!("the mux never said in time where {id} is");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn no_test_takes_a_session_away_on_a_server_that_is_someone_elses() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let theirs = PrivateServer::start("kept", &UNLIMITED);
    // A person works there, and a test has the id of a session of theirs:
    // it looked one up by the name of a Project, and theirs has that name.
    let session = theirs.session_by_hand("maykr", "notes of a person");
    let before = theirs.tabs();

    // The helper that takes a session away is for the servers the tests
    // start. On any other it refuses, whatever it is handed: a session
    // there goes with every tab in it, and none comes back.
    let reached = someone_elses(&theirs);
    let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reached.take_away(&session);
    }));
    assert!(taken.is_err(), "it took a session of someone else's away");
    assert_eq!(theirs.labels(), ["maykr"]);
    assert_eq!(theirs.tabs(), before);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_bench_on_a_server_it_does_not_own_uses_a_project_of_its_own_and_takes_its_session_away() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let theirs = PrivateServer::start("theirs", &UNLIMITED);
    // A person works there, on the very Project the cases of the contract
    // name.
    theirs.session_by_hand("maykr", "notes of a person");
    let before = theirs.tabs();
    let ganymede = arena("ganymede");
    let (id, spec) = sentinel();

    let mut bench = Bench::stand_in(&someone_elses(&theirs), here(), here().no_server());
    let own = bench.namespace.clone();
    assert_eq!(bench.mux.start(&ganymede, &id, &spec), Ok(Started::New));

    // Its tab is in a session of rex that no Project has the name of, and
    // the session of the person is as it was.
    assert_eq!(theirs.tabs_of("maykr"), before);
    let tabs = theirs.tabs_of(&own);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    assert_eq!(tabs[0].title, "sentinel maykr-12");
    // The session of maykr's is the one that was started: its seat is still
    // of the Project the contract named.
    let listed = bench.mux.list(&ganymede).expect("a list");
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].spec, spec);
    // No app of that server is asked to show anything, whoever is connected.
    assert_eq!(
        not_shown(&mut bench, &id),
        "no app is asked: the setting of this mux names none"
    );
    // On a server of the tests' own, a session goes where its Project is.
    let triton = arena("triton");
    assert_eq!(bench.mux.start(&triton, &id, &spec), Ok(Started::New));
    let at_home = here().tabs_of("maykr");
    let prefix = bench.prefix(&id);
    assert!(
        at_home.iter().any(|tab| tab
            .panes
            .iter()
            .any(|pane| pane.contains(&prefix[own.len() + 2..]))),
        "{at_home:?}"
    );
    assert_eq!(here().tabs_of(&own), []);

    drop(bench);

    // The session it made went with it. The person's stayed, with what is
    // in it.
    assert_eq!(theirs.labels(), ["maykr"]);
    assert_eq!(theirs.tabs(), before);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_of_a_bench_in_which_a_person_keeps_something_is_left_where_it_is() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let theirs = PrivateServer::start("kept", &UNLIMITED);
    let ganymede = arena("ganymede");
    let (id, spec) = sentinel();
    let mut bench = Bench::stand_in(&someone_elses(&theirs), here(), here().no_server());
    let own = bench.namespace.clone();
    assert_eq!(bench.mux.start(&ganymede, &id, &spec), Ok(Started::New));
    let tabs = theirs.tabs_of(&own);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    // A person opens a tab of their own in the session of the bench.
    theirs.tab_by_hand(&tabs[0].session_id, "notes of a person");

    drop(bench);

    // The terminal of the bench is gone, the session and the person's tab
    // are not.
    let left = theirs.tabs_of(&own);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].panes, ["notes of a person"]);
}

#[test]
fn the_other_host_is_read_from_user_host_and_the_path_of_its_tool() {
    let rex = Path::new("/home/builder/.local/bin/rex");
    assert_eq!(
        other_host("builder@second.example:/home/builder/.local/bin/rex"),
        Some((Some("builder"), "second.example", rex))
    );
    assert_eq!(
        other_host("second:/home/builder/.local/bin/rex"),
        Some((None, "second", rex))
    );
    // Nobody looks for the tool there.
    for named in ["builder@second.example", "builder@second.example:rex"] {
        assert_eq!(other_host(named), None);
    }
}
