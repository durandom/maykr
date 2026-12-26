//! Bringing a session before a person: `switch_to` on real rex servers, and
//! the two verbs of the script behind it.
//!
//! No app is connected to a private server, and nothing can connect as one
//! but an app. So these tests see a switch in three ways:
//!
//! - through the adapter as it is, where nothing shows the session;
//! - one layer down: the script of the adapter is run with the name of a
//!   stand-in for an app (`support::StandIn`), a client that the server asks
//!   as it asks an app, and that answers as the test says;
//! - through the adapter with a program in front of the tool that lists a
//!   stand-in which carries a label as an app (`support::as_apps`), on a
//!   server of the test's own. Then the whole of a switch is the adapter's
//!   and the server's, but for that one word in the server's list.
//!
//! That an app then shows the window is what only eyes can tell.
//!
//! No test here runs without `rex`. Set `MAYKR_TEST_REX=skip` to leave them
//! out, on a machine that does not have it.

mod support;

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use maykr_core::{ArenaName, LaunchSpec, Mux, MuxError, SessionState, Started, SummonId, Switched};
use maykr_mux_rex::RexMux;
use maykr_testkit::mux_contract::MuxBench;
use serde_json::{Value, json};
use support::{Answers, Bench, MUX_SCRIPT, PrivateServer, arena, skipped};

/// The server all tests of this process share. Each has a namespace and a
/// Project of its own on it.
fn server() -> &'static PrivateServer {
    static SERVER: OnceLock<PrivateServer> = OnceLock::new();
    SERVER.get_or_init(|| PrivateServer::start("switch", &support::UNLIMITED))
}

fn bench() -> Bench {
    Bench::new(&["cat"], server(), server(), server().no_server())
}

/// A Project no other test has, and the summon of its UAC.
fn uac() -> (String, SummonId) {
    let project = format!("p{}-{}", std::process::id(), support::next());
    let id = format!("7:r1-mail:uac@{project}");
    (project, id.parse().expect("an id"))
}

fn start(bench: &mut Bench, id: &SummonId) {
    let spec = LaunchSpec::for_summon(id, &"maykr-12".parse().unwrap());
    let started = bench.mux.start(&arena("ganymede"), id, &spec);
    assert_eq!(started, Ok(Started::New), "{id}");
}

/// A bench with one session that runs, and its Project.
fn started() -> (Bench, String, SummonId) {
    let (project, id) = uac();
    let mut bench = bench();
    start(&mut bench, &id);
    (bench, project, id)
}

/// Runs one verb of the adapter's script as the adapter does.
fn verb(bench: &Bench, op: &str, id: Option<&SummonId>, more: Value) -> Value {
    let mut arguments = json!({ "op": op, "namespace": bench.namespace });
    if let Some(id) = id {
        arguments["id"] = json!(id.to_string());
    }
    for (key, value) in more.as_object().into_iter().flatten() {
        arguments[key] = value.clone();
    }
    server().script(MUX_SCRIPT, &arguments)
}

/// The clients the script lists, each as it gives it.
fn clients(answer: &Value) -> Vec<Value> {
    answer["clients"].as_array().cloned().unwrap_or_default()
}

fn client<'a>(listed: &'a [Value], id: &str) -> Option<&'a Value> {
    listed.iter().find(|client| client["id"] == id)
}

/// Asks the clients to go to a window, as the adapter does, and gives what
/// came of each.
fn show(bench: &Bench, place: &Value, clients: &[&str], each_ms: u64) -> Vec<Value> {
    let more = json!({
        "session_id": place["session_id"], "window_id": place["window_id"],
        "clients": clients, "each_ms": each_ms,
    });
    let answer = verb(bench, "show", None, more);
    answer["asked"].as_array().cloned().unwrap_or_default()
}

/// Where the script says the terminal of the session is.
fn place(bench: &Bench, id: &SummonId) -> Value {
    verb(bench, "apps", Some(id), json!({}))["terminal"].clone()
}

/// Why a switch showed nothing, when the mux gave its answer in time. The
/// tests of a process ask one server together, and on a host with much to do
/// a run of the tool can take longer than a switch has: then the switch says
/// that, which is an answer too (`a_switch_that_is_cut_off_is_a_no`, among
/// the unit tests), and it is asked again.
fn no(mut switch: impl FnMut() -> Result<Switched, MuxError>) -> String {
    for _ in 0..20 {
        match switch() {
            Ok(Switched::No { why }) if cut_off(&why) => {}
            Ok(Switched::No { why }) => return why,
            other => panic!("{other:?}"),
        }
    }
    panic!("the mux gave no answer in time, twenty times over")
}

/// The apps a switch showed the session in, when the mux gave its answer in
/// time (see `no`).
fn yes(mut switch: impl FnMut() -> Result<Switched, MuxError>) -> Vec<String> {
    for _ in 0..20 {
        match switch() {
            Ok(Switched::Yes { apps }) => return apps,
            Ok(Switched::No { why }) if cut_off(&why) => {}
            other => panic!("{other:?}"),
        }
    }
    panic!("the mux gave no answer in time, twenty times over")
}

/// Whether a switch says that a run of the tool took longer than the switch
/// has, and not what an app did.
fn cut_off(why: &str) -> bool {
    why.starts_with("the mux of ")
        || (why.starts_with("asked ") && why.contains("no answer came in time"))
}

// Through the adapter: nothing shows the session.

#[test]
#[ignore = "full check: needs the real rex"]
fn without_an_app_a_switch_says_that_none_is_connected() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (mut bench, _, id) = started();
    let ganymede = arena("ganymede");
    // A client is connected that would say yes, were it asked. It is a
    // script, as the daemon's own calls are, and no app.
    let script = server().stand_in(Answers::Went);

    let why = no(|| bench.mux.switch_to(&ganymede, &id, None));

    assert_eq!(why, "no app is connected to the mux of ganymede");
    assert_eq!(script.heard(), Vec::<Value>::new());
    // The terminal a person asks from changes nothing about it.
    let from = Some("block:01a2aa07-231b-710d-a798-d2c572ee7520");
    let why = no(|| bench.mux.switch_to(&ganymede, &id, from));
    assert_eq!(why, "no app is connected to the mux of ganymede");
    assert_eq!(script.heard(), Vec::<Value>::new());
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_named_app_that_is_not_connected_is_named_in_the_answer() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (project, id) = uac();
    let ganymede = arena("ganymede");
    let mut bench = bench();
    start(&mut bench, &id);
    let named = |labels: &[&str]| {
        let mux = RexMux::new(&["cat"]).unwrap();
        let mux = mux.with_namespace(&bench.namespace).unwrap();
        let mux = mux.with_apps(labels).unwrap();
        server().known_to(mux, &ganymede)
    };

    let asked = |labels: &[&str]| {
        let mut mux = named(labels);
        no(|| mux.switch_to(&ganymede, &id, None))
    };
    assert_eq!(
        asked(&["laptop"]),
        "the app laptop is not connected to the mux of ganymede"
    );
    assert_eq!(
        asked(&["laptop", "tablet"]),
        "the apps laptop and tablet are not connected to the mux of ganymede"
    );
    // A mux that is told to ask no app asks none, whoever is connected.
    assert_eq!(
        asked(&[]),
        "no app is asked: the setting of this mux names none"
    );
    assert_eq!(server().tabs_of(&project).len(), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_switch_to_a_session_that_is_not_there_names_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (mut bench, _, id) = started();
    let ganymede = arena("ganymede");
    let (_, never) = uac();

    let why = no(|| bench.mux.switch_to(&ganymede, &never, None));
    assert_eq!(why, format!("the arena ganymede has no session {never}"));
    // One that was stopped has no terminal to show.
    bench.mux.stop(&ganymede, &id).unwrap();
    let why = no(|| bench.mux.switch_to(&ganymede, &id, None));
    assert_eq!(why, format!("the arena ganymede has no session {id}"));
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
    // An Arena whose server is away is not one without the session.
    let nereid: ArenaName = arena("nereid");
    let away = bench.mux.switch_to(&nereid, &id, None);
    assert!(
        matches!(&away, Err(MuxError::Unreachable { arena, .. }) if *arena == nereid),
        "{away:?}"
    );
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_apps_of_an_arena_are_told_for_a_check() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = bench();
    let ganymede = arena("ganymede");
    // A script that is connected is no app, whatever the setting.
    let _script = server().stand_in(Answers::Went);

    let every = bench.mux.apps(&ganymede).expect("an answer");
    assert_eq!(every.named, None);
    assert!(every.asked.is_empty() && every.missing.is_empty() && every.others.is_empty());
    assert_eq!(
        every.lines(),
        ["to show a session, every connected app is asked: none is connected"]
    );

    let mux = RexMux::new(&["cat"]).unwrap();
    let mux = mux.with_apps(&["laptop", "tablet"]).unwrap();
    let named = server().known_to(mux, &ganymede);
    let seen = named.apps(&ganymede).expect("an answer");
    assert_eq!(seen.missing, ["laptop", "tablet"]);
    assert_eq!(
        seen.lines(),
        [
            "to show a session, the apps named are asked: laptop (not connected), tablet (not connected)"
        ]
    );
    // It says so when the server cannot be asked, and looks for no session:
    // one that an earlier maykr left open does not stop it.
    let old = format!("{} 01a2aa07-231b-710d-a798-d2c572ee7520", bench.namespace);
    let kept = server().session_by_hand(&format!("kept-{}", bench.namespace), &old);
    assert!(bench.mux.apps(&ganymede).is_ok());
    server().take_away(&kept);
    let away = bench.mux.apps(&arena("nereid"));
    assert!(
        matches!(away, Err(MuxError::Unreachable { .. })),
        "{away:?}"
    );
}

// The script: where the terminal is, and who is connected.

#[test]
#[ignore = "full check: needs the real rex"]
fn the_script_says_where_the_terminal_of_a_session_is_and_who_is_connected() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, project, id) = started();
    let script = server().stand_in(Answers::Never);

    let answer = verb(&bench, "apps", Some(&id), json!({}));

    // The window of the session, in the session of rex of its Project.
    let tabs = server().tabs_of(&project);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    let wanted = json!({ "session_id": tabs[0].session_id, "window_id": tabs[0].window_id });
    assert_eq!(answer["terminal"], wanted);
    // Every client, with what it says it is: which of them is an app to ask
    // is not the script's to say.
    let listed = clients(&answer);
    let seen = client(&listed, &script.id).expect("the stand-in");
    let wanted = json!({ "id": script.id, "kind": "cli", "name": "rex", "state": "connected" });
    assert_eq!(*seen, wanted);
    // One that carries a label is listed with it, as the server keeps it:
    // without the blanks at its ends.
    let named = server().stand_in_called("  the one upstairs ", Answers::Never);
    let answer = verb(&bench, "apps", Some(&id), json!({}));
    let listed = clients(&answer);
    let seen = client(&listed, &named.id).expect("the stand-in with a label");
    assert_eq!(seen["label"], "the one upstairs");
    assert_eq!(seen["kind"], "cli");
    // And none of them is an app, on a server of the tests.
    assert!(
        listed.iter().all(|client| client["kind"] != "app"),
        "{listed:?}"
    );

    // No session under the id: no terminal. Who is connected is told still.
    let (_, never) = uac();
    let answer = verb(&bench, "apps", Some(&never), json!({}));
    assert_eq!(answer["terminal"], Value::Null);
    assert!(client(&clients(&answer), &script.id).is_some());
    // Without an id nothing is looked for.
    let answer = verb(&bench, "apps", None, json!({}));
    assert_eq!(answer["terminal"], Value::Null);
    assert!(client(&clients(&answer), &script.id).is_some());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_terminal_to_show_is_the_one_that_runs_else_the_one_that_ended_by_itself() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (mut bench, project, id) = started();
    let ganymede = arena("ganymede");
    bench.end(&ganymede, &id);
    let record = server().tabs_of(&project);
    assert_eq!(record.len(), 1, "{record:?}");

    // The terminal of one that ended by itself still shows its last screen.
    let ended = place(&bench, &id);
    assert_eq!(ended["window_id"], json!(record[0].window_id));

    // Should a second one run under the id, that one is the session.
    let label = server().terminals(&bench.prefix(&id)).remove(0);
    server().tab_by_hand(&record[0].session_id, &label);
    let tabs = server().tabs_of(&project);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    let runs = place(&bench, &id);
    assert_eq!(runs["window_id"], json!(tabs[1].window_id));
    assert_ne!(runs, ended);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_client_whose_connection_dropped_is_listed_as_lost() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, project, id) = started();
    let home = server().tabs_of(&project).remove(0).session_id;
    // An app is attached to the sessions of its server, and the server
    // waits for such a client when its connection drops.
    let mut app = server().stand_in_attached(Answers::Went, &home);
    let state = |id: &str| {
        let listed = clients(&verb(&bench, "apps", None, json!({})));
        client(&listed, id).map(|client| client["state"].clone())
    };
    assert_eq!(state(&app.id), Some(json!("connected")));

    app.drop_off();

    assert_eq!(state(&app.id), Some(json!("lost")));
    // Asked all the same, it is not there to answer, and the server says so
    // without waiting for it.
    let place = place(&bench, &id);
    let outcome = show(&bench, &place, &[&app.id], 5000);
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(outcome[0]["went"], false);
    let said = outcome[0]["error"].as_str().expect("why");
    assert!(said.contains("code=client_unavailable"), "{said}");
}

// The script: asking.

/// Lua, put in front of the adapter's script: a request to perform an action
/// is answered here, as `rex.args.answers` says for the client it names.
/// Every other call goes to the server as it is.
const THE_SERVER_ANSWERS: &str = r#"
do
  local real = rex.call
  rex.call = function(method, args)
    if method ~= "client.perform" then return real(method, args) end
    local how = rex.args.answers[args.client_id]
    if how == "nothing" then return nil, nil end
    if how == "a yes" then return true, nil end
    if how == "what the action returned" then return { shown = true }, nil end
    if how == "who performed it" then return { performed_by = args.client_id }, nil end
    return nil, how
  end
end
"#;

#[test]
#[ignore = "full check: needs the real rex"]
fn a_request_the_server_does_not_fail_went_whatever_comes_back_with_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Written down is when a request fails: its client is not there, cannot
    // be asked, declines, or gives no answer in its time. What comes back
    // for one that was performed is not. With a stand-in it is a table that
    // names who performed it; an action of an app returns nothing, and
    // nobody has seen what the script is handed then. So every shape counts.
    let timed_out = "stream response \"control-9\" failed: Rex.app 1.6.0 did not answer within \
                     300ms (status=504 code=timeout)";
    let answers = json!({
        "client:a": "nothing",
        "client:b": "a yes",
        "client:c": "what the action returned",
        "client:d": "who performed it",
        "client:e": timed_out,
    });
    let clients = ["client:a", "client:b", "client:c", "client:d", "client:e"];
    let arguments = json!({
        "op": "show", "session_id": "session:1", "window_id": "window:7",
        "clients": clients, "each_ms": 300, "answers": answers,
    });
    let script = format!("{THE_SERVER_ANSWERS}{MUX_SCRIPT}");

    let answer = server().script(&script, &arguments);

    let went = |client: &str| json!({ "client": client, "went": true });
    assert_eq!(
        answer["asked"],
        json!([
            went("client:a"),
            went("client:b"),
            went("client:c"),
            went("client:d"),
            { "client": "client:e", "went": false, "error": timed_out },
        ])
    );
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_client_that_is_asked_is_told_the_window_and_went_when_the_server_says_so() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, _, id) = started();
    let app = server().stand_in(Answers::Went);
    let place = place(&bench, &id);

    let outcome = show(&bench, &place, &[&app.id], 1000);

    assert_eq!(outcome, [json!({ "client": app.id, "went": true })]);
    // What an app is asked for: to go to the session, and in it to the
    // window. Nothing else, and once.
    let wanted = json!({
        "action": "session.select",
        "args": { "session_id": place["session_id"], "window_id": place["window_id"] },
    });
    assert_eq!(app.heard(), [wanted]);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_client_that_refuses_did_not_go_and_its_words_come_back() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, _, id) = started();
    let app = server().stand_in(Answers::Refuses);

    let outcome = show(&bench, &place(&bench, &id), &[&app.id], 1000);

    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(outcome[0]["client"], json!(app.id));
    assert_eq!(outcome[0]["went"], false);
    let said = outcome[0]["error"].as_str().expect("why");
    assert!(said.contains("not while a dialog is open"), "{said}");
    assert!(said.ends_with("(status=403 code=refused)"), "{said}");
    assert_eq!(app.heard().len(), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_client_that_does_not_react_is_given_up_after_its_share_of_the_time() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, _, id) = started();
    let app = server().stand_in(Answers::Never);
    let place = place(&bench, &id);

    let asked = Instant::now();
    let outcome = show(&bench, &place, &[&app.id], 300);
    let took = asked.elapsed();

    // No error of the script: an outcome, and not a yes.
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(outcome[0]["went"], false);
    let said = outcome[0]["error"].as_str().expect("why");
    // It was waited for as long as it was given: the server says how long
    // that was. Left to itself the server waits ten seconds.
    assert!(
        said.ends_with("did not answer within 300ms (status=504 code=timeout)"),
        "{said}"
    );
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_secs(8), "{took:?}");
    assert_eq!(app.heard().len(), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_client_that_left_did_not_go() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, _, id) = started();
    // A name of the form the server gives, which no client of it has: as of
    // one that has left for good.
    let gone = "client:01a2adbf-0000-7000-8000-000000000000";

    let outcome = show(&bench, &place(&bench, &id), &[gone], 1000);

    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(outcome[0]["went"], false);
    let said = outcome[0]["error"].as_str().expect("why");
    assert!(said.ends_with("(status=404 code=not_found)"), "{said}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn every_client_is_asked_in_its_turn_whatever_the_one_before_did() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (bench, _, id) = started();
    let silent = server().stand_in(Answers::Never);
    let refuses = server().stand_in(Answers::Refuses);
    let goes = server().stand_in(Answers::Went);
    let place = place(&bench, &id);

    let asked = Instant::now();
    let outcome = show(&bench, &place, &[&silent.id, &refuses.id, &goes.id], 300);
    let took = asked.elapsed();

    let went: Vec<(&str, bool)> = outcome
        .iter()
        .map(|one| (one["client"].as_str().unwrap(), one["went"] == true))
        .collect();
    let wanted = [
        (silent.id.as_str(), false),
        (refuses.id.as_str(), false),
        (goes.id.as_str(), true),
    ];
    assert_eq!(went, wanted);
    // Only the one that did not react took its share, and no more than it.
    let said = outcome[0]["error"].as_str().expect("why");
    assert!(said.contains("did not answer within 300ms"), "{said}");
    assert!(took < Duration::from_secs(8), "{took:?}");
    for app in [&silent, &refuses, &goes] {
        assert_eq!(app.heard().len(), 1);
    }
    // With nobody to ask, nobody is asked.
    assert_eq!(show(&bench, &place, &[], 300), Vec::<Value>::new());
}

// Through the adapter, with stand-ins that pass for apps.

/// A server of one test alone, and on it a bench with one session that
/// runs. The mux of the bench runs the tool through `support::as_apps`: every
/// stand-in of the test that carries a label is an app to it, and no other
/// client is.
fn with_apps_of_its_own() -> (PrivateServer, Bench, SummonId) {
    let server = PrivateServer::start("apps", &support::UNLIMITED);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    bench.mux = bench.mux.clone().with_program(support::as_apps());
    let (_, id) = uac();
    start(&mut bench, &id);
    (server, bench, id)
}

/// What an app is asked for, to show the session `id`: to go to the session
/// of rex its terminal is in, and there to its window.
fn asked_to_show(server: &PrivateServer, bench: &Bench, id: &SummonId) -> Value {
    let arguments = json!({ "op": "apps", "namespace": bench.namespace, "id": id.to_string() });
    let place = server.script(MUX_SCRIPT, &arguments)["terminal"].clone();
    assert!(place["window_id"].is_string(), "{place}");
    json!({
        "action": "session.select",
        "args": { "session_id": place["session_id"], "window_id": place["window_id"] },
    })
}

/// Whether the stand-in was asked for exactly this, and for nothing else. It
/// may have been asked more than once: a switch that was cut off is asked
/// again (`yes`, `no`).
fn heard_only(app: &support::StandIn, wanted: &Value) -> bool {
    let heard = app.heard();
    !heard.is_empty() && heard.iter().all(|request| request == wanted)
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_app_that_is_asked_goes_and_the_switch_names_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    let laptop = server.stand_in_called("laptop", Answers::Went);
    // A script is connected too, as the calls of the daemon are. It would
    // say yes, were it asked.
    let script = server.stand_in(Answers::Went);
    let wanted = asked_to_show(&server, &bench, &id);

    let shown = yes(|| bench.mux.switch_to(&ganymede, &id, None));

    assert_eq!(shown, ["laptop"]);
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
    assert_eq!(script.heard(), Vec::<Value>::new());
    // Nothing about the session changed.
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn only_the_apps_the_setting_names_are_asked() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    // The app on the host of the daemon, and the one a person works at.
    let desk = server.stand_in_called("desk", Answers::Went);
    let laptop = server.stand_in_called("laptop", Answers::Went);
    let wanted = asked_to_show(&server, &bench, &id);
    bench.mux = bench.mux.clone().with_apps(&["laptop"]).expect("a label");

    let shown = yes(|| bench.mux.switch_to(&ganymede, &id, None));

    assert_eq!(shown, ["laptop"]);
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
    assert_eq!(desk.heard(), Vec::<Value>::new());
    // What a check of the setup is told.
    let apps = bench.mux.apps(&ganymede).expect("an answer");
    assert_eq!(
        apps.lines(),
        [
            "to show a session, the apps named are asked: laptop (connected)",
            "connected and not asked: desk"
        ]
    );
    // A mux that names no app asks none, whoever is connected.
    let none = RexMux::clone(&bench.mux);
    let mut none = none.with_apps::<&str>(&[]).expect("no label");
    let (before, why) = (
        laptop.heard().len(),
        no(|| none.switch_to(&ganymede, &id, None)),
    );
    assert_eq!(why, "no app is asked: the setting of this mux names none");
    assert_eq!(laptop.heard().len(), before);
    assert_eq!(desk.heard(), Vec::<Value>::new());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn without_a_setting_every_app_goes() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    let desk = server.stand_in_called("desk", Answers::Went);
    let laptop = server.stand_in_called("laptop", Answers::Went);
    let wanted = asked_to_show(&server, &bench, &id);

    let mut shown = yes(|| bench.mux.switch_to(&ganymede, &id, None));

    shown.sort();
    assert_eq!(shown, ["desk", "laptop"]);
    assert!(heard_only(&desk, &wanted), "{:?}", desk.heard());
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_app_that_does_not_react_is_a_no_within_two_seconds_and_no_error() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    let laptop = server.stand_in_called("laptop", Answers::Never);
    let wanted = asked_to_show(&server, &bench, &id);

    // The quicker of two, as the contract of the facade measures it.
    let mut took = Duration::MAX;
    for _ in 0..2 {
        let asked = Instant::now();
        let answer = bench.mux.switch_to(&ganymede, &id, None);
        took = took.min(asked.elapsed());
        assert!(
            matches!(answer, Ok(Switched::No { .. })),
            "an app that does not react is an answer, and no error: {answer:?}"
        );
    }
    assert!(took < Duration::from_secs(2), "{took:?}");
    // What it says, when the mux itself was in time.
    let why = no(|| bench.mux.switch_to(&ganymede, &id, None));
    assert_eq!(why, "the app laptop did not answer in time");
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
    // The Arena is there for everything else.
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_app_that_declines_is_a_no_that_says_why() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    let laptop = server.stand_in_called("laptop", Answers::Refuses);
    let wanted = asked_to_show(&server, &bench, &id);

    let why = no(|| bench.mux.switch_to(&ganymede, &id, None));

    assert_eq!(why, "the app laptop refused: not while a dialog is open");
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_app_that_does_not_react_keeps_no_other_from_going() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (server, mut bench, id) = with_apps_of_its_own();
    let ganymede = arena("ganymede");
    // The one that is asked first says nothing.
    let desk = server.stand_in_called("desk", Answers::Never);
    let laptop = server.stand_in_called("laptop", Answers::Went);
    let wanted = asked_to_show(&server, &bench, &id);

    let shown = yes(|| bench.mux.switch_to(&ganymede, &id, None));

    // Only the one that went is named.
    assert_eq!(shown, ["laptop"]);
    assert!(heard_only(&desk, &wanted), "{:?}", desk.heard());
    assert!(heard_only(&laptop, &wanted), "{:?}", laptop.heard());
}
