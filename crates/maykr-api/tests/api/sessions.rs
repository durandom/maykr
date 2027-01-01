//! A session and its token: minted at the start, bound to seat, session
//! and summon, and dead when the session ends.

use maykr_api::{Credentials, ErrorCode, Grant, Lookup, Reply, Tokens, Verb};
use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadId, BeadStore, ChangeKind, ClaimNumber, Mux, Report, SessionEnd, SummonId,
    WaitingOn, Worktrees,
};
use maykr_engine::pointer;

use super::{World, sentinel, t, triton, uac, world};

fn brief(w: &World, session: &Credentials) -> maykr_api::BriefView {
    match w.call(session, Verb::Brief { summon: None }) {
        Ok(Reply::Brief(brief)) => *brief,
        other => panic!("no brief: {other:?}"),
    }
}

fn done() -> Verb {
    Verb::Report {
        report: Report::Done { head: None },
    }
}

#[test]
fn the_daemon_mints_a_token_for_the_session_it_starts() {
    let w = world();
    let seat = sentinel(&w.one);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    w.sentinel_at_work(&w.one);
    let summon = w.running(&seat).unwrap();
    let live = w.tokens.sessions().unwrap();
    let [grant] = &live[..] else {
        panic!("one session, one token: {live:?}");
    };
    assert_eq!(grant.seat, seat);
    assert_eq!(grant.summon, summon);
    let token = w.tokens.token_of(&summon).expect("its token");
    assert_eq!(
        w.tokens.lookup(&token),
        Ok(maykr_api::Lookup::Live(maykr_api::Grant::Session(
            grant.clone()
        )))
    );
}

#[test]
fn the_token_is_handed_to_the_session_in_its_launch_spec_and_the_mux_does_not_list_it() {
    let w = world();
    let seat = sentinel(&w.one);
    w.sentinel_at_work(&w.one);
    let summon = w.running(&seat).unwrap();
    let token = w.tokens.token_of(&summon).unwrap();

    let launched = w.projects.mux().launched(&triton(), &summon).unwrap();

    let handed = launched.run.token.as_ref().map(|token| token.expose());
    assert_eq!(handed, Some(token.as_str()));
    assert_eq!(launched.environment()[maykr_core::env::TOKEN], token);
    let listed = w.projects.mux().list(&triton()).unwrap();
    assert_eq!(listed[0].spec.run.token, None);
}

#[test]
fn the_brief_is_the_one_of_the_summon_the_session_was_started_under() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    let got = brief(&w, &session);
    assert_eq!(got.summon, w.running(&seat).unwrap());
    assert_eq!(got.seat, seat);
    assert_eq!(got.bead, w.one);
    assert_eq!(got.title, "Add the workspace");
    assert_eq!(got.claim, Some(ClaimNumber(1)));
    // The claim is made for the seat, by the session the daemon named.
    let grant = w.tokens.sessions().unwrap().remove(0);
    assert_eq!(got.session, grant.session);
    let claimed = w.changes().pop().unwrap();
    assert!(matches!(claimed.what, ChangeKind::Claimed { .. }));
    let own = Actor::Seat {
        seat: seat.clone(),
        session: Some(grant.session.clone()),
    };
    assert_eq!(claimed.actor, own);
    // The receipt in the ledger names that session too.
    let state = w.projects.ledger(&w.project).state();
    let receipt = state.intents[&got.summon].receipt.clone().unwrap();
    assert_eq!(receipt.session, grant.session);
    // Fetched again: the same brief.
    assert_eq!(brief(&w, &session), got);
}

#[test]
fn a_session_fetches_the_brief_of_a_summon_it_was_pointed_to() {
    let w = world();
    let slayer = w.slayer();
    // The coordinating role is started for a go on a new epic.
    let epic = Verb::Create {
        kind: maykr_core::BeadKind::Epic,
        title: "One more Mission".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
    };
    let Ok(Reply::Created { bead: epic }) = w.call(&slayer, epic) else {
        panic!("no epic");
    };
    w.steer(&slayer, Action::Go, &epic);
    w.beat(t(1));
    let session = w.session(&uac());
    let first = brief(&w, &session);
    // A post arrives while it runs: the daemon points the session to it.
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "Look at this.".to_owned(),
    };
    w.call(&slayer, post).unwrap();
    w.beat(t(2));
    let ganymede = super::ganymede();
    let sent = w.projects.mux().sent(&ganymede, &first.summon);
    let state = w.projects.ledger(&w.project).state();
    let pointed: Vec<&SummonId> = state
        .intents
        .keys()
        .filter(|id| sent.contains(&pointer(id)))
        .collect();
    let [second] = &pointed[..] else {
        panic!("one pointer: {sent:?}");
    };
    let fetch = Verb::Brief {
        summon: Some((*second).clone()),
    };
    let Ok(Reply::Brief(got)) = w.call(&session, fetch) else {
        panic!("no second brief");
    };
    assert_eq!(got.bead, w.one);
    assert_eq!(got.session, first.session);
    assert_eq!(got.mail.len(), 1);
    // A summon the daemon never made is none.
    let made_up = Verb::Brief {
        summon: Some(super::parsed("999:r3:uac@maykr")),
    };
    assert_eq!(w.refused(&session, made_up), ErrorCode::NoSummon);
}

#[test]
fn the_report_ends_the_session_and_its_token_is_dead() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let report = Report::Done {
        head: Some(head.clone()),
    };
    let reported = w.call(
        &session,
        Verb::Report {
            report: report.clone(),
        },
    );
    assert_eq!(
        reported,
        Ok(Reply::Reported {
            seat: seat.clone(),
            recorded_on: Some(w.one.clone()),
            stays_open: None,
            goes_on: false,
        })
    );
    let fact = w.changes().pop().unwrap();
    let end = SessionEnd::Reported { report };
    assert_eq!(fact.what, ChangeKind::SessionEnded { seat, end });
    assert_eq!(fact.actor, Actor::Daemon);
    // The session is over: its token opens nothing, not a second report
    // and not a read.
    let token = session.token.clone().unwrap();
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(w.refused(&session, done()), ErrorCode::DeadToken);
    let bead = w.one.clone();
    assert_eq!(
        w.refused(&session, Verb::Show { bead }),
        ErrorCode::DeadToken
    );
}

#[test]
fn a_report_before_the_brief_is_refused_and_the_token_lives_on() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    assert_eq!(w.refused(&session, done()), ErrorCode::NoSession);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    brief(&w, &session);
    assert!(w.call(&session, done()).is_ok());
}

#[test]
fn a_waiting_report_says_what_the_seat_waits_on() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.call(&session, Verb::Report { report }).unwrap();
    let held = w.store().show(&w.one).unwrap();
    assert_eq!(
        held.metadata.get("waiting-on").map(String::as_str),
        Some("slayer")
    );
    assert_eq!(held.owner.unwrap().seat, sentinel(&w.one));
}

#[test]
fn a_wait_that_could_never_end_is_refused_with_its_reason_and_the_token_lives_on() {
    let w = world();
    w.store().close(&Actor::Slayer, &w.two, t(0)).unwrap();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let bead = |bead: &BeadId| WaitingOn::Bead { bead: bead.clone() };
    let ghost = WaitingOn::Seat {
        seat: super::parsed("ghost@maykr"),
    };
    for (on, code) in [
        (bead(&w.one), ErrorCode::BadRequest),
        (bead(&w.two), ErrorCode::Closed),
        (bead(&super::parsed("maykr-404")), ErrorCode::NotFound),
        (ghost, ErrorCode::NoSeat),
    ] {
        let report = Report::Waiting { on };
        assert_eq!(w.refused(&session, Verb::Report { report }), code);
    }
    assert_eq!(may_work(&w, &session), Ok(()));
    let on = WaitingOn::Seat { seat: uac() };
    let report = Report::Waiting { on };
    assert!(w.call(&session, Verb::Report { report }).is_ok());
}

fn may_work(w: &World, session: &Credentials) -> Result<(), ErrorCode> {
    match w.call(session, Verb::MayWork {}) {
        Ok(Reply::Work {
            allowed: true,
            why: None,
        }) => Ok(()),
        Ok(Reply::Work {
            allowed: false,
            why: Some(why),
        }) => Err(why.code),
        other => panic!("no answer: {other:?}"),
    }
}

#[test]
fn a_session_may_work_after_its_brief_and_not_under_a_hold() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    assert_eq!(may_work(&w, &session), Err(ErrorCode::NoSession));
    brief(&w, &session);
    assert_eq!(may_work(&w, &session), Ok(()));
    w.steer(&w.slayer(), Action::Hold, &w.mission);
    assert_eq!(may_work(&w, &session), Err(ErrorCode::Held));
    w.steer(&w.slayer(), Action::ClearHold, &w.mission);
    assert_eq!(may_work(&w, &session), Ok(()));
}

#[test]
fn no_brief_under_a_hold() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.steer(&w.slayer(), Action::Hold, &w.mission);
    let fetch = Verb::Brief { summon: None };
    assert_eq!(w.refused(&session, fetch), ErrorCode::Held);
    assert_eq!(w.store().show(&w.one).unwrap().owner, None);
}

#[test]
fn the_owner_renews_and_releases_with_the_number_of_its_claim() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let claim = brief(&w, &session).claim.unwrap();
    let old = ClaimNumber(claim.0 + 7);
    assert_eq!(
        w.refused(&session, Verb::Renew { claim: old }),
        ErrorCode::StaleClaim
    );
    let renewed = w.call_at(&session, Verb::Renew { claim }, t(100));
    assert_eq!(
        renewed,
        Ok(Reply::Renewed {
            bead: w.one.clone(),
            claim,
            lease_until: t(3700)
        })
    );
    assert_eq!(
        w.store().show(&w.one).unwrap().owner.unwrap().lease_until,
        t(3700)
    );
    assert_eq!(
        w.refused(&session, Verb::Release { claim: old }),
        ErrorCode::StaleClaim
    );
    let released = w.call(&session, Verb::Release { claim });
    assert_eq!(
        released,
        Ok(Reply::Released {
            bead: w.one.clone()
        })
    );
    assert_eq!(w.store().show(&w.one).unwrap().owner, None);
    // Released: there is nothing left to renew.
    assert_eq!(
        w.refused(&session, Verb::Renew { claim }),
        ErrorCode::NotOwner
    );
}

#[test]
fn a_seat_renews_no_bead_but_its_own() {
    let w = world();
    let one = w.sentinel_at_work(&w.one);
    let claim = brief(&w, &one).claim.unwrap();
    // The Sentinel of the second task has fetched no brief: it owns
    // nothing, and the claim number of the first opens nothing for it.
    let two = w.sentinel_at_work(&w.two);
    assert_eq!(w.refused(&two, Verb::Renew { claim }), ErrorCode::NotOwner);
    assert_eq!(
        w.refused(&two, Verb::Release { claim }),
        ErrorCode::NotOwner
    );
    // A seat for the Project has no bead of its own at all.
    let slayer = w.slayer();
    let post = Verb::Post {
        to: uac(),
        about: None,
        text: "Hello.".to_owned(),
    };
    w.call(&slayer, post).unwrap();
    w.beat(t(2));
    let coordinator = w.session(&uac());
    assert_eq!(
        w.refused(&coordinator, Verb::Renew { claim }),
        ErrorCode::NotOwner
    );
    assert_eq!(
        w.store().show(&w.one).unwrap().owner.unwrap().seat,
        sentinel(&w.one)
    );
}

#[test]
fn a_session_that_is_gone_without_a_report_loses_its_token_at_the_next_beat() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let first = w.running(&seat).unwrap();
    // Its process dies.
    w.exit(&seat);
    // The daemon finds the crash: the token of the session is dead.
    let beat = w.api().beat(t(10));
    assert_eq!(beat.tokens_killed, 1);
    let token = session.token.clone().unwrap();
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(w.refused(&session, Verb::Home {}), ErrorCode::DeadToken);
    // Under the default rules the seat is started again, with a new token.
    let beat = w.api().beat(t(11));
    assert_eq!(beat.tokens_killed, 0);
    let again = w.session(&seat);
    assert_ne!(again, session);
    let second = brief(&w, &again);
    assert_eq!(second.claim, Some(ClaimNumber(1)), "the seat kept its bead");
    assert_ne!(second.summon, first);
}

#[test]
fn the_beat_kills_the_token_of_a_session_that_ended_and_is_not_started_again() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    // The session never fetched its brief and its process is gone. The
    // daemon starts it again under the same summon, up to three times.
    let token = session.token.clone().unwrap();
    for second in 2..6 {
        w.exit(&seat);
        w.beat(t(second));
    }
    assert_eq!(w.running(&seat), None, "the starts are spent");
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(w.tokens.sessions().unwrap(), []);
}

#[test]
fn a_session_in_an_arena_nobody_can_ask_keeps_its_token() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    w.projects.mux().make_unreachable(&triton());
    let beat = w.api().beat(t(10));
    assert_eq!(beat.tokens_killed, 0);
    let token = session.token.clone().unwrap();
    assert!(matches!(
        w.tokens.lookup(&token),
        Ok(Lookup::Live(Grant::Session(_)))
    ));
}

#[test]
fn a_start_that_starts_nothing_leaves_no_token_behind() {
    let w = world();
    w.projects.mux().make_unreachable(&triton());
    let assign = Verb::Assign {
        bead: w.one.clone(),
        seat: sentinel(&w.one),
    };
    w.call(&w.slayer(), assign).unwrap();
    w.beat(t(1));
    w.beat(t(2));
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(w.projects.mux().started(), []);
    // Back on the network: one session, one token.
    w.projects.mux().make_reachable(&triton());
    w.beat(t(3));
    assert_eq!(w.tokens.sessions().unwrap().len(), 1);
    assert_eq!(w.projects.mux().started().len(), 1);
}

#[test]
fn without_a_token_store_no_session_is_started() {
    let w = world();
    let assign = Verb::Assign {
        bead: w.one.clone(),
        seat: sentinel(&w.one),
    };
    w.call(&w.slayer(), assign).unwrap();
    w.tokens.make_unavailable();
    w.beat(t(1));
    assert_eq!(w.projects.mux().started(), []);
    w.tokens.make_available();
    w.beat(t(2));
    assert_eq!(w.projects.mux().started().len(), 1);
    assert_eq!(w.tokens.sessions().unwrap().len(), 1);
}

#[test]
fn home_tells_a_session_who_it_is_and_how_much_mail_waits() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    let post = Verb::Post {
        to: seat.clone(),
        about: Some(w.one.clone()),
        text: "Mind the tests.".to_owned(),
    };
    w.call(&w.slayer(), post).unwrap();
    let Ok(Reply::Home(home)) = w.call(&session, Verb::Home {}) else {
        panic!("no home");
    };
    let grant = w.tokens.sessions().unwrap().remove(0);
    let own = Actor::Seat {
        seat,
        session: Some(grant.session),
    };
    assert_eq!(home.actor, own);
    assert_eq!(home.summon, Some(grant.summon));
    assert_eq!(home.projects, std::slice::from_ref(&w.project));
    assert_eq!(home.mail, Some(1));
    assert_eq!(home.inbox, None);
    assert_eq!(w.projects.mux().list(&triton()).unwrap().len(), 1);
}

fn post(to: &maykr_core::SeatAddress, text: &str) -> Verb {
    Verb::Post {
        to: to.clone(),
        about: None,
        text: text.to_owned(),
    }
}

fn crashes(w: &World) -> usize {
    let crashed = |change: &maykr_core::Change| {
        matches!(
            &change.what,
            ChangeKind::SessionEnded {
                end: SessionEnd::Crashed,
                ..
            }
        )
    };
    w.changes().iter().filter(|change| crashed(change)).count()
}

#[test]
fn a_session_whose_program_ended_without_a_report_is_recorded_as_a_crash_at_the_next_beat() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let first = w.running(&seat).unwrap();
    assert_eq!(crashes(&w), 0);

    // No session says that it ended: the mux does, when it is asked.
    w.projects.mux().end(&triton(), &first);
    w.beat(t(10));

    assert_eq!(crashes(&w), 1);
    let crashed = |change: &maykr_core::Change| matches!(&change.what, ChangeKind::SessionEnded { seat: whose, .. } if *whose == seat);
    let crash = w.changes().into_iter().rev().find(crashed).unwrap();
    assert_eq!(crash.bead, w.one);
    assert_eq!(crash.actor, Actor::Daemon);
    // The session is over: its token is dead, and it may not work.
    let token = session.token.clone().unwrap();
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(w.refused(&session, Verb::MayWork {}), ErrorCode::DeadToken);
    // Later beats record no second crash. Under the default rules the
    // seat is started again: a new session, not a pointer into the one
    // that is gone.
    w.beat(t(11));
    w.beat(t(12));
    assert_eq!(crashes(&w), 1);
    let again = w.running(&seat).expect("a new session");
    assert_ne!(again, first);
}

#[test]
fn a_session_that_reported_has_ended_already_and_the_end_of_its_program_is_no_crash() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let id = w.running(&seat).unwrap();
    w.call(&session, done()).unwrap();

    w.projects.mux().end(&triton(), &id);
    w.beat(t(10));
    w.beat(t(11));

    assert_eq!(crashes(&w), 0);
    assert_eq!(w.refused(&session, Verb::MayWork {}), ErrorCode::DeadToken);
}

#[test]
fn the_program_of_a_session_that_reported_is_stopped_through_the_mux() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let id = w.running(&seat).unwrap();

    w.call(&session, done()).unwrap();

    // The answer is on its way to the program: the beat that is due right
    // after the report leaves it alone, and it can do nothing more.
    w.beat(t(1));
    assert_eq!(w.running(&seat), Some(id.clone()));
    assert_eq!(w.projects.mux().stopped(), []);
    let token = session.token.clone().unwrap();
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    // The terminal program does not end by itself, and a seat whose mux
    // still says "running" would be pointed to its next summon instead of
    // being started for it: a later beat stops it.
    w.beat(t(1 + maykr_engine::REPORT_GRACE.as_secs()));
    assert_eq!(w.running(&seat), None);
    assert_eq!(w.projects.mux().stopped(), [(triton(), id)]);
    // That end is the daemon's doing and no crash.
    w.beat(t(20));
    assert_eq!(crashes(&w), 0);
}

#[test]
fn a_session_whose_program_ended_before_its_brief_has_nothing_to_crash_and_loses_its_token() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    let id = w.running(&seat).unwrap();

    w.projects.mux().end(&triton(), &id);
    w.beat(t(10));

    let token = session.token.clone().unwrap();
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(w.refused(&session, Verb::MayWork {}), ErrorCode::DeadToken);
}

#[test]
fn a_seat_without_its_brief_asks_for_no_landing() {
    let w = world();
    let me = uac();
    w.call(&w.slayer(), post(&me, "A report is in.")).unwrap();
    w.beat(t(1));
    let session = w.session(&me);
    let land = || Verb::Land {
        bead: w.one.clone(),
        failed: None,
    };

    // No work without a claim, and a landing is work handed in.
    assert_eq!(w.refused(&session, land()), ErrorCode::NoSession);

    // With its brief the seat gets as far as the question itself: nothing
    // was reported that could be landed.
    brief(&w, &session);
    assert_ne!(w.refused(&session, land()), ErrorCode::NoSession);
}

// A daemon that was killed between the report and the end of the session.

#[test]
fn a_session_whose_summon_the_ledger_has_finished_is_stopped_at_the_next_beat() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    let token = session.token.clone().unwrap();
    let summon = w.running(&seat).expect("it runs");
    // What a daemon leaves that died right after it had recorded the
    // report: the summon is finished in the ledger, the program still
    // runs and its token still opens the door.
    let ledger = w.projects.ledger(&w.project);
    let mut state = ledger.state();
    assert!(state.intents.remove(&summon).is_some());
    ledger.set(state);
    assert_eq!(w.running(&seat), Some(summon.clone()));

    let beat = w.api().beat(t(2));
    assert_eq!(beat.tokens_killed, 1);
    assert_eq!(w.running(&seat), None, "its program was stopped");
    assert!(w.projects.mux().stopped().contains(&(triton(), summon)));
    assert_eq!(w.tokens.lookup(&token), Ok(Lookup::Dead));
}

/// A seat waits for a session that is gone and that the daemon did not stop
/// (`maykr_engine::HIDDEN_FOR`). This one it did stop, and the ledger has to
/// say so before it does.
#[test]
fn a_seat_whose_session_a_beat_stopped_is_free_at_once() {
    let w = world();
    let seat = sentinel(&w.one);
    w.sentinel_at_work(&w.one);
    let summon = w.running(&seat).expect("it runs");
    let ledger = w.projects.ledger(&w.project);
    let mut state = ledger.state();
    assert!(state.intents.remove(&summon).is_some());
    ledger.set(state);

    // It cannot be written down: the session is left as it is.
    ledger.fail_on_save(1);
    assert_eq!(w.api().beat(t(2)).tokens_killed, 0);
    assert_eq!(w.projects.mux().stopped(), []);
    assert_eq!(w.running(&seat), Some(summon.clone()));

    assert_eq!(w.api().beat(t(3)).tokens_killed, 1);
    assert_eq!(w.projects.mux().stopped(), [(triton(), summon.clone())]);
    let mail = post(&seat, "Have a look at this again.");
    w.call_at(&w.slayer(), mail, t(4)).unwrap();
    w.beat(t(4));
    let next = w.running(&seat).expect("the seat is woken");
    assert_ne!(next, summon);
}

#[test]
fn a_session_at_work_keeps_its_program_and_its_token_through_the_beats() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    let token = session.token.clone().unwrap();
    for second in 2..6 {
        let beat = w.api().beat(t(second));
        assert_eq!(beat.tokens_killed, 0);
    }
    assert!(w.running(&seat).is_some());
    assert!(matches!(w.tokens.lookup(&token), Ok(Lookup::Live(_))));
    assert_eq!(w.projects.mux().stopped(), []);
}

#[test]
fn a_session_is_not_stopped_while_the_ledger_cannot_be_read() {
    let w = world();
    let seat = sentinel(&w.one);
    w.sentinel_at_work(&w.one);
    // Unknown stops: nobody is taken for finished on a ledger that says
    // nothing.
    let summon = w.running(&seat).expect("it runs");
    w.projects.ledger(&w.project).fail_on_load();
    let beat = w.api().beat(t(2));
    assert_eq!(beat.tokens_killed, 0);
    assert!(w.running(&seat).is_some());

    // Nor is one that is gone taken for over: the ledger would say whether
    // it may run on.
    w.projects.mux().vanish(&triton(), &summon);
    assert_eq!(w.api().beat(t(3)).tokens_killed, 0);
    assert_eq!(w.projects.mux().forgotten(), []);
}

#[test]
fn a_beat_removes_the_worktree_of_a_seat_whose_bead_is_closed_when_its_time_is_over() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    let trees = w.projects.trees(&w.project, &triton());
    trees.clone().worktree(&seat).unwrap();
    w.call(&session, done()).unwrap();
    w.beat(t(20));
    w.beat(t(21));
    assert_eq!(w.running(&seat), None);

    let kept = maykr_engine::UNLANDED_KEPT.as_secs();
    w.beat(t(19 + kept));
    assert_eq!(trees.there(), std::slice::from_ref(&seat));
    w.beat(t(21 + kept));

    assert_eq!(trees.there(), []);
}

#[test]
fn a_plain_done_is_told_that_the_bead_waits_for_the_head_before() {
    let w = world();
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    // The head was reported done by an earlier session of the seat.
    let ledger = w.projects.ledger(&w.project);
    let mut state = ledger.state();
    state.offered.insert(w.one.clone(), head.clone());
    ledger.set(state);

    let reported = w.call(&session, done());

    let Ok(Reply::Reported { stays_open, .. }) = reported else {
        panic!("no report: {reported:?}");
    };
    let bead = w.one.clone();
    assert_eq!(stays_open, Some(maykr_api::StaysOpen { bead, head }));
    assert!(w.store().show(&w.one).unwrap().state != maykr_core::BeadState::Closed);
}

#[test]
fn the_slayer_sees_what_a_worktree_holds_and_discards_exactly_that() {
    use maykr_core::Worktrees;
    let w = world();
    let slayer = w.slayer();
    let seat = sentinel(&w.one);
    let arena = w.projects.config(&w.project).roles[&seat.role]
        .arena
        .clone();
    let mut trees = w.projects.trees(&w.project, &arena);
    let show = || Verb::WorktreeShow { seat: seat.clone() };
    assert_eq!(w.refused(&slayer, show()), ErrorCode::NoWorktree);
    trees.worktree(&seat).unwrap();
    let lost = trees.commit(&seat);

    let held = w.call(&slayer, show());

    let Ok(Reply::Worktree(held)) = held else {
        panic!("nothing shown: {held:?}");
    };
    assert_eq!(
        (&held.seat, &held.arena, &held.head),
        (&seat, &arena, &lost)
    );
    assert_eq!((held.commits.len(), held.changes.len()), (1, 0));
    assert_eq!(held.commits[0].id, lost);
    assert!(trees.there().contains(&seat), "showing removes nothing");

    let discard = |token: &str| Verb::WorktreeDiscard {
        seat: seat.clone(),
        token: token.to_owned(),
    };
    trees.edit(&seat);
    assert_eq!(w.refused(&slayer, discard(&held.token)), ErrorCode::Stale);
    let Ok(Reply::Worktree(held)) = w.call(&slayer, show()) else {
        panic!("nothing shown");
    };
    assert_eq!(held.changes.len(), 1);
    // The seat is at work: not by any token.
    let session = w.sentinel_at_work(&w.one);
    assert_eq!(w.refused(&slayer, discard(&held.token)), ErrorCode::InUse);
    assert_eq!(
        w.refused(&session, discard(&held.token)),
        ErrorCode::NotSlayer
    );
    w.exit(&seat);
    let bead = w.one.clone();
    let closed = w.call(&slayer, Verb::Close { bead });
    closed.unwrap();
    for second in 2..200 {
        w.beat(super::t(second));
    }

    let gone = w.call(&slayer, discard(&held.token));

    assert_eq!(gone, Ok(Reply::WorktreeDiscarded { seat: seat.clone() }));
    assert!(!trees.there().contains(&seat));
}
