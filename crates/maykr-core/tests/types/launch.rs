//! The launch spec: who a session is, how its program is run, and the
//! environment that hands both over.

use std::collections::BTreeMap;
use std::path::PathBuf;

use maykr_core::harness::Choice;
use maykr_core::{LaunchSpec, Run, Secret, SummonId, env};

use crate::parsed;

fn spec() -> LaunchSpec {
    let id: SummonId = parsed("42:r4-assign:sentinel@maykr/maykr-12");
    LaunchSpec::for_summon(&id, &parsed("maykr-99"))
}

#[test]
fn the_launch_spec_of_a_summon_says_who_and_leaves_open_how() {
    let spec = spec();

    assert_eq!(spec.role, parsed("sentinel"));
    assert_eq!(spec.seat, parsed("sentinel@maykr/maykr-12"));
    assert_eq!(spec.bead, parsed("maykr-99"));
    assert_eq!(spec.brief, parsed("42:r4-assign:sentinel@maykr/maykr-12"));
    assert_eq!(spec.run, Run::default());
    assert_eq!(spec.who(), spec);
}

#[test]
fn the_environment_names_who_the_session_is_under_names_of_maykr_2() {
    let env = spec().environment();

    let wanted = BTreeMap::from([
        ("MAYKR_BEAD".to_owned(), "maykr-99".to_owned()),
        (
            "MAYKR_BRIEF".to_owned(),
            "42:r4-assign:sentinel@maykr/maykr-12".to_owned(),
        ),
        ("MAYKR_ROLE".to_owned(), "sentinel".to_owned()),
        (
            "MAYKR_SEAT".to_owned(),
            "sentinel@maykr/maykr-12".to_owned(),
        ),
    ]);
    assert_eq!(env, wanted);
    // No name of vega 1.0 among them.
    assert!(env.keys().all(|name| name.starts_with("MAYKR_")));
}

#[test]
fn token_and_daemon_are_handed_over_in_the_environment_and_win_over_a_variable_of_the_run() {
    let mut spec = spec();
    spec.run = Run {
        command: vec!["agent".to_owned(), "--go".to_owned()],
        dir: Some(PathBuf::from("/work/maykr-12")),
        env: BTreeMap::from([
            ("PATH".to_owned(), "/opt/maykr/bin:/usr/bin".to_owned()),
            (env::TOKEN.to_owned(), "not-this-one".to_owned()),
            (env::SEAT.to_owned(), "slayer".to_owned()),
        ]),
        token: Some(Secret::new("session-token-0042")),
        daemon: Some("tcp:ganymede:7411".to_owned()),
        opened: None,
        model: Some("large".to_owned()),
        first: None,
    };

    let env = spec.environment();

    assert_eq!(env[env::TOKEN], "session-token-0042");
    assert_eq!(env[env::DAEMON], "tcp:ganymede:7411");
    assert_eq!(env[env::SEAT], "sentinel@maykr/maykr-12");
    assert_eq!(env["PATH"], "/opt/maykr/bin:/usr/bin");
    // Nothing else: the model is for whoever plans the program.
    assert_eq!(env.len(), 7);
}

#[test]
fn who_a_session_is_carries_nothing_of_how_it_is_run() {
    let mut spec = spec();
    spec.run.token = Some(Secret::new("session-token-0042"));
    spec.run.command = vec!["agent".to_owned()];

    let who = spec.who();

    assert_eq!(who.run, Run::default());
    assert_eq!((who.seat, who.bead), (spec.seat, spec.bead));
}

#[test]
fn a_session_the_daemon_starts_by_itself_names_no_choice() {
    // Nobody chose anything: its role file alone says how it runs.
    let mut spec = spec();
    assert_eq!(spec.run.opened, None);

    // The Slayer opens one, and chooses. That says how it is run and not
    // who it is: no mux keeps it, and its program is not told.
    let without = spec.environment();
    spec.run.opened = Some(Choice {
        interactive: true,
        harness: "some-agent".to_owned(),
        yolo: true,
    });
    assert_eq!(spec.who().run.opened, None);
    assert_eq!(spec.environment(), without);
}

#[test]
fn a_secret_does_not_show_in_a_debug_text() {
    let mut spec = spec();
    spec.run.token = Some(Secret::new("session-token-0042"));

    let shown = format!("{spec:?}");

    assert!(!shown.contains("session-token-0042"), "{shown}");
    assert!(shown.contains("Secret(..)"), "{shown}");
    assert_eq!(
        spec.run.token.as_ref().map(Secret::expose),
        Some("session-token-0042")
    );
}
