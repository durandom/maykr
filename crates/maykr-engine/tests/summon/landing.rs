//! The landing: a head with a green verdict may land when the coordinating
//! role asks for it, and only when everything holds at that moment. The
//! engine puts nothing on the main line: `World::land` does, as the session
//! of that role. What comes of it is a fact on the bead.

use maykr_core::rule::{DEFAULT_RULES, RuleSet};
use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadError, BeadId, BeadStore, ChangeKind, CommitId, InboxKind, Landing, LandingResult,
    Reaction, SeatAddress, Verdict,
};
use maykr_engine::{EngineError, InboxItem, MAY_LAND_RULE, Step};
use maykr_testkit::REFUSED_BECAUSE;

use super::{EVIDENCE, World, commit, landed, parsed, sentinel, summon, t, uac, verdict, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

fn land(bead: &BeadId, head: &CommitId) -> Reaction {
    Reaction::Land {
        bead: bead.clone(),
        head: head.clone(),
    }
}

/// The landings the ledger still has in hand, each with whether who is to
/// land knows that it may.
fn in_hand(w: &World) -> Vec<(Reaction, bool)> {
    let reactions = w.ledger.state().reactions;
    let lands = reactions
        .into_iter()
        .filter(|held| matches!(held.reaction, Reaction::Land { .. }));
    lands.map(|held| (held.reaction, held.told)).collect()
}

/// Why a landing waits, as who asked for it is told.
fn waits(asked: Result<Landing, EngineError>) -> String {
    match asked {
        Ok(Landing::Waits { why, .. }) => why,
        other => panic!("it waits, got: {other:?}"),
    }
}

/// The row of `waits` about the landing of a bead: why, and what to run. It is
/// for the coordinating role exactly where the command is to land.
fn row(w: &World, bead: &BeadId) -> (String, String) {
    let waits = w.engine().waits().unwrap().waits;
    let coordinator = uac().to_string();
    let mut rows = waits.into_iter().filter(|wait| wait.bead == *bead);
    let row = rows.find(|wait| ["landing", "slayer", &coordinator].contains(&wait.on.as_str()));
    let row = row.expect("a row");
    let lands = row.next == format!("maykr land {bead}");
    assert_eq!(row.on == coordinator, lands, "{row:?}");
    (row.why, row.next)
}

/// The summons in the ledger that say a head may land.
fn may_land(w: &World) -> usize {
    let intents = w.ledger.state().intents;
    let about_it = |id: &&maykr_core::SummonId| id.rule().as_str() == MAY_LAND_RULE;
    intents.keys().filter(about_it).count()
}

/// The beads the coordinating role was told of that may land, in the order
/// of the ids.
fn told_of(w: &World) -> Vec<BeadId> {
    let intents = w.ledger.state().intents.into_iter();
    let told = intents.filter(|(id, _)| id.rule().as_str() == MAY_LAND_RULE);
    let mut beads: Vec<BeadId> = told.map(|(_, intent)| intent.bead).collect();
    beads.sort();
    beads
}

/// The daemon said that the head may land, and who asked put it there and
/// told nobody.
fn pushed_in_silence(w: &World, bead: &BeadId, at: u64) {
    let asked = (w.engine()).request_landing(&agent(&uac()), bead, None, t(at));
    let Ok(Landing::May(may)) = asked else {
        panic!("it may land, got: {asked:?}");
    };
    assert_eq!(w.put(&may), None);
}

fn result(result: LandingResult) -> ChangeKind {
    ChangeKind::LandingResult { result }
}

/// The default rules, with the landing made on the verdict alone.
fn landing_directly() -> RuleSet {
    let start = DEFAULT_RULES
        .find("[[rule]]\nid = \"landing\"")
        .expect("the landing rule is the last of the file");
    let direct = format!(
        "{}{}",
        &DEFAULT_RULES[..start],
        r#"[[rule]]
id = "landing"
on = { change = "gate_verdict", verdict = "green" }
by = ["system"]
bead = { kinds = ["epic", "task", "bug"] }
require = ["go"]
reaction = "land"
"#
    );
    RuleSet::parse(&direct).expect("a valid rule file")
}

#[test]
fn only_the_coordinating_role_and_the_slayer_ask_for_a_landing() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));

    for actor in [
        agent(&sentinel(&w.one)),
        agent(&parsed("pm@maykr")),
        agent(&parsed("uac@other")),
        agent(&parsed("uac@maykr/bead-2")),
        Actor::Daemon,
    ] {
        let asked = w.land(&actor, &w.one, t(6));
        assert_eq!(asked, Err(EngineError::NotCoordinator { actor }));
    }
    assert_eq!(in_hand(&w), []);
    assert_eq!(w.forge.landings(), []);

    for actor in [agent(&uac()), Actor::Slayer] {
        let w = world();
        let head = commit('1');
        w.judged(&w.one, "s-1", &head);
        let asked = w.land(&actor, &w.one, t(6));
        let commit = w.forge.tip();
        assert_eq!(asked, Ok(Landing::Landed { head, commit }), "{actor}");
        assert_eq!(w.forge.landings().len(), 1, "{actor}");
    }
}

#[test]
fn a_landing_needs_a_green_verdict() {
    let w = world();
    let no_verdict = EngineError::NoGreenVerdict {
        bead: w.one.clone(),
    };
    // No verdict at all: the gate still runs.
    w.offered(&w.one, "s-1", &commit('1'));
    let asked = w.land(&agent(&uac()), &w.one, t(5));
    assert_eq!(asked, Err(no_verdict.clone()));

    // A red one.
    let w = world();
    w.gate.fail(&commit('1'), EVIDENCE);
    w.judged(&w.one, "s-1", &commit('1'));
    let asked = w.land(&agent(&uac()), &w.one, t(6));
    assert_eq!(asked, Err(no_verdict));
    assert_eq!(w.forge.landings(), []);

    // And a bead that is closed lands nothing.
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    w.store().close(&Actor::Slayer, &w.one, t(6)).unwrap();
    let asked = w.land(&agent(&uac()), &w.one, t(7));
    let closed = BeadError::Closed { id: w.one.clone() };
    assert_eq!(asked, Err(EngineError::Store(closed)));
}

#[test]
fn a_landing_records_the_commit_closes_the_bead_and_wakes_the_coordinating_role() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    let before = w.changes_to(&w.one).len();

    w.land(&agent(&uac()), &w.one, t(6)).unwrap();

    let on_main = w.forge.tip();
    assert_eq!(w.forge.landings(), [(w.one.clone(), head, on_main.clone())]);
    // The fact with the commit, then the end of the ownership and the
    // close, all the daemon's.
    let daemon = |what| (Actor::Daemon, what);
    assert_eq!(
        w.changes_to(&w.one)[before..],
        [
            daemon(landed(&on_main)),
            daemon(ChangeKind::Released),
            daemon(ChangeKind::Closed)
        ]
    );
    assert!(w.is_closed(&w.one));
    assert_eq!(w.owner(&w.one), None);
    assert_eq!(in_hand(&w), []);
    assert_eq!(w.ledger.state().closing, []);

    // The default rule for a landing wakes the coordinating role. It was
    // woken for the verdict as well: that summon is the older one.
    let pumped = w.engine().pump(t(7)).unwrap();
    let rules: Vec<&str> = pumped
        .summons
        .iter()
        .map(|(id, _)| id.rule().as_str())
        .collect();
    assert_eq!(rules, ["landing", "r9"]);
    assert_eq!(pumped.summons[0].1, Step::Started);
}

#[test]
fn the_engine_says_what_may_land_and_puts_nothing_on_the_main_line() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());
    w.judged(&w.one, "s-1", &head);

    for second in 6..9 {
        let mut engine = w.engine();
        let asked = engine.request_landing(&agent(&uac()), &w.one, None, t(second));
        let Ok(Landing::May(may)) = asked else {
            panic!("it may land, got: {asked:?}");
        };
        assert_eq!((&may.bead, &may.head), (&w.one, &head));
        assert_eq!((&may.onto, may.branch.as_str()), (&base, "main"));
        engine.pump(t(second)).unwrap();
        engine.tick(t(second)).unwrap();
    }

    assert_eq!(w.forge.tip(), base);
    assert_eq!(in_hand(&w), [(land(&w.one, &head), true)]);
    assert!(!w.is_closed(&w.one));
    // Who asked knows: nobody is woken for it a second time.
    assert_eq!(may_land(&w), 0);
    // And everybody can see that it waits for a hand.
    let (why, next) = row(&w, &w.one);
    assert!(why.contains("nobody landed it yet"), "{why}");
    assert_eq!(next, format!("maykr land {}", w.one));
}

#[test]
fn a_session_that_is_cut_off_after_its_push_is_finished_by_the_daemon() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    let asked = (w.engine()).request_landing(&agent(&uac()), &w.one, None, t(6));
    let Ok(Landing::May(may)) = asked else {
        panic!("it may land, got: {asked:?}");
    };
    assert_eq!(w.put(&may), None);
    // Nobody says so to the daemon.
    w.engine().tick(t(7)).unwrap();
    w.engine().tick(t(8)).unwrap();

    let on_main = w.forge.tip();
    assert!(w.is_closed(&w.one));
    assert_eq!(w.facts(&w.one).last(), Some(&landed(&on_main)));
    assert_eq!(w.facts(&w.one).len(), 3, "report, verdict, landing");
    let closes = w.changes_to(&w.one).into_iter();
    let closes = closes.filter(|(_, what)| *what == ChangeKind::Closed);
    assert_eq!(closes.count(), 1);
    // The command run again says what is so, and lands nothing.
    let again = w.land(&agent(&uac()), &w.one, t(9));
    let commit = on_main;
    assert_eq!(again, Ok(Landing::Landed { head, commit }));
    assert_eq!(w.forge.landings().len(), 1);
    assert_eq!(w.facts(&w.one).len(), 3);
}

#[test]
fn a_landing_asked_for_while_the_remote_is_away_waits_and_says_why() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.make_unavailable();

    for second in 7..10 {
        let why = waits(w.land(&Actor::Slayer, &w.one, t(second)));
        assert!(why.contains("the test cut it off"), "{why}");
    }
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
    assert!(row(&w, &w.one).0.contains("the test cut it off"));

    // It is back: nothing lands by itself, and the coordinating role is
    // woken, once.
    w.forge.make_available();
    w.engine().tick(t(10)).unwrap();
    w.engine().tick(t(11)).unwrap();
    assert_eq!(w.forge.landings(), []);
    assert_eq!(may_land(&w), 1);
    assert!(!row(&w, &w.one).0.contains("the test cut it off"));

    w.land(&Actor::Slayer, &w.one, t(12)).unwrap();
    assert_eq!(w.forge.landings().len(), 1);
    assert_eq!(w.facts(&w.one).len(), 3, "report, verdict, landing");
    assert!(w.is_closed(&w.one));
}

#[test]
fn a_push_that_did_not_go_through_is_said_until_it_does() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    let mut engine = w.engine();
    engine
        .request_landing(&agent(&uac()), &w.one, None, t(6))
        .unwrap();
    let failed = maykr_core::NotLanded {
        head: head.clone(),
        refused: false,
        reason: "could not read Username".to_owned(),
    };
    let asked = engine.request_landing(&agent(&uac()), &w.one, Some(&failed), t(6));
    assert!(matches!(asked, Ok(Landing::May(_))), "{asked:?}");

    engine.tick(t(7)).unwrap();

    let (why, next) = row(&w, &w.one);
    assert!(why.contains("could not read Username"), "{why}");
    assert_eq!(next, format!("maykr land {}", w.one));
    assert_eq!(w.facts(&w.one).len(), 2, "no fact: nobody refused it");
    // What is said of another head counts for nothing.
    let other = maykr_core::NotLanded {
        head: commit('2'),
        reason: "another".to_owned(),
        ..failed
    };
    let _ = engine.request_landing(&agent(&uac()), &w.one, Some(&other), t(8));
    assert!(row(&w, &w.one).0.contains("could not read Username"));
    w.land(&agent(&uac()), &w.one, t(9)).unwrap();
    assert!(w.is_closed(&w.one));
}

#[test]
fn a_project_whose_rules_say_land_has_its_coordinating_role_woken_to_land() {
    let mut w = world();
    w.rules = landing_directly();
    let head = commit('1');

    w.judged(&w.one, "s-1", &head);
    let pumped = w.engine().pump(t(6)).unwrap();

    // The rule gave the landing. The daemon has no login for it.
    assert_eq!(pumped.reactions.len(), 1);
    assert_eq!(pumped.reactions[0].1, land(&w.one, &head));
    w.engine().tick(t(7)).unwrap();
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.forge.landings(), []);
    assert_eq!(may_land(&w), 1);
    let (id, _) = w.session_of(&uac()).expect("a session of the role");
    assert_eq!(id.rule().as_str(), MAY_LAND_RULE);
    let brief = w.engine().brief(&id, &parsed("s-9"), t(9)).unwrap();
    assert!(brief.reason.contains(&format!("maykr land {}", w.one)));

    w.land(&agent(&uac()), &w.one, t(10)).unwrap();
    assert_eq!(w.forge.landings().len(), 1);
    assert!(w.is_closed(&w.one));
}

#[test]
fn under_a_hold_and_without_a_go_nothing_may_land() {
    for (stop, start, said) in [
        (Action::ClearGo, Action::Go, "no go is in effect"),
        (Action::Hold, Action::ClearHold, "a hold on"),
    ] {
        let w = world();
        let head = commit('1');
        w.judged(&w.one, "s-1", &head);
        w.engine().pump(t(6)).unwrap();
        // The head may land, and then it may not: right before the push the
        // session asks again.
        let asked = (w.engine()).request_landing(&agent(&uac()), &w.one, None, t(6));
        assert!(matches!(asked, Ok(Landing::May(_))), "{asked:?}");
        w.steer(stop, &w.mission);

        let why = waits(w.land(&agent(&uac()), &w.one, t(7)));
        assert!(why.contains(said), "{why}");
        w.engine().tick(t(8)).unwrap();
        assert_eq!(w.forge.landings(), []);
        assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
        assert_eq!(may_land(&w), 0);

        // It may again: the coordinating role is woken, and lands it.
        w.steer(start, &w.mission);
        w.engine().tick(t(9)).unwrap();
        w.engine().tick(t(10)).unwrap();
        assert_eq!(w.forge.landings(), []);
        assert_eq!(may_land(&w), 1, "{said}");
        w.land(&agent(&uac()), &w.one, t(11)).unwrap();
        assert_eq!(w.forge.landings().len(), 1);
    }
}

#[test]
fn a_base_that_moved_makes_the_gate_run_again_before_the_landing() {
    let w = world();
    let (head, first) = (commit('1'), w.forge.tip());
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let moved = w.forge.advance();

    let why = waits(w.land(&agent(&uac()), &w.one, t(7)));
    assert!(why.contains("the main line moved"), "{why}");

    // A verdict for another base is no verdict for this one.
    assert_eq!(w.forge.landings(), []);
    assert_eq!(
        w.gate.started(),
        [w.run(&w.one, &head, &first), w.run(&w.one, &head, &moved)]
    );
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.forge.landings(), [], "the gate still runs");

    w.gate.finish_all();
    w.engine().tick(t(9)).unwrap();
    assert_eq!(
        w.facts(&w.one)[1..],
        [
            verdict(&head, &first, Verdict::Green),
            verdict(&head, &moved, Verdict::Green)
        ]
    );
    // The coordinating role is woken for it once, by the daemon and not by
    // the rule for a green verdict as well.
    let pumped = w.engine().pump(t(10)).unwrap();
    assert_eq!(pumped.summons, []);
    w.engine().tick(t(11)).unwrap();
    assert_eq!(may_land(&w), 1);
    assert_eq!(w.forge.landings(), []);
    w.engine().tick(t(12)).unwrap();
    assert_eq!(may_land(&w), 1);

    w.land(&agent(&uac()), &w.one, t(13)).unwrap();
    assert_eq!(w.forge.landings().len(), 1);
    assert!(w.is_closed(&w.one));
    assert_eq!(w.gate.started().len(), 2);
}

#[test]
fn a_second_green_verdict_that_is_read_after_the_landing_wakes_nobody_to_ask_again() {
    for conflict in [false, true] {
        let w = world();
        let head = commit('1');
        w.judged(&w.one, "s-1", &head);
        w.engine().pump(t(6)).unwrap();
        w.forge.advance();
        if conflict {
            w.forge.conflict(&head);
        }
        w.land(&agent(&uac()), &w.one, t(7)).unwrap();
        w.gate.finish_all();
        // Two ticks before the next pump: the second verdict is recorded
        // and the landing is made before the verdict is read.
        w.engine().tick(t(8)).unwrap();
        if !conflict {
            w.land(&agent(&uac()), &w.one, t(9)).unwrap();
        }
        w.engine().tick(t(9)).unwrap();
        assert_eq!(in_hand(&w), [], "conflict: {conflict}");

        let pumped = w.engine().pump(t(10)).unwrap();

        let rules: Vec<&str> = pumped
            .summons
            .iter()
            .map(|(id, _)| id.rule().as_str())
            .collect();
        let wanted = if conflict { "r8-conflict" } else { "r9" };
        assert_eq!(rules, [wanted]);
        w.engine().tick(t(11)).unwrap();
        assert_eq!(w.facts(&w.one).len(), 4, "report, two verdicts, one result");
    }
}

#[test]
fn a_green_verdict_after_a_landing_result_is_news_again() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.conflict(&head);
    w.land(&agent(&uac()), &w.one, t(7)).unwrap();
    let woken = summon(w.last_change(), "r8-conflict", &sentinel(&w.one));
    let mut engine = w.engine();
    engine.pump(t(8)).unwrap();
    engine.brief(&woken, &parsed("s-9"), t(9)).unwrap();

    // The owner reports the same head again, and the forge takes it now.
    w.forge.accept(&head);
    let report = maykr_core::Report::Done {
        head: Some(head.clone()),
    };
    engine.report(&parsed("s-9"), report, t(10)).unwrap();
    w.exit(&sentinel(&w.one));
    engine.pump(t(11)).unwrap();
    engine.tick(t(12)).unwrap();

    // Green for the same head as before, but a landing result lies
    // between: the coordinating role is asked again.
    let wake = summon(w.last_change(), "landing", &uac());
    let pumped = engine.pump(t(13)).unwrap();
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0, wake);
}

#[test]
fn a_gate_that_turns_red_on_the_new_base_lands_nothing() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let moved = w.forge.advance();
    w.land(&agent(&uac()), &w.one, t(7)).unwrap();

    w.gate.fail(&head, EVIDENCE);
    w.gate.finish_all();
    w.engine().tick(t(8)).unwrap();
    w.engine().tick(t(9)).unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&verdict(&head, &moved, Verdict::Red))
    );
    assert_eq!(w.forge.landings(), []);
    assert_eq!(in_hand(&w), [], "the landing is dropped");
    // The red verdict goes back to the owner.
    let wake = summon(w.last_change(), "r8-gate-red", &sentinel(&w.one));
    let pumped = w.engine().pump(t(10)).unwrap();
    assert_eq!(pumped.summons, [(wake, Step::Started)]);
}

#[test]
fn a_conflict_is_recorded_and_goes_back_to_the_owner() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.conflict(&head);

    w.land(&agent(&uac()), &w.one, t(7)).unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&result(LandingResult::Conflict))
    );
    assert_eq!(w.forge.landings(), []);
    assert!(!w.is_closed(&w.one));
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
    assert_eq!(in_hand(&w), []);
    let wake = summon(w.last_change(), "r8-conflict", &sentinel(&w.one));
    let pumped = w.engine().pump(t(8)).unwrap();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-9"), t(9)).unwrap();
    assert!(brief.reason.contains("met a conflict"));
    // Nothing is tried again by itself.
    w.engine().tick(t(10)).unwrap();
    assert_eq!(w.facts(&w.one).len(), 3);
}

#[test]
fn a_refused_landing_is_recorded_and_the_slayer_gets_a_notice() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.refuse(&head);

    w.land(&agent(&uac()), &w.one, t(7)).unwrap();
    w.engine().tick(t(7)).unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&result(LandingResult::Refused))
    );
    assert!(!w.is_closed(&w.one));
    let pumped = w.engine().pump(t(8)).unwrap();
    assert_eq!(pumped.summons, []);
    let notice = InboxItem::Note {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
        text: "The forge refused to land the head of this bead.".to_owned(),
    };
    assert_eq!(w.engine().inbox_slayer().unwrap(), [notice]);
    // It is still asked for, with what the remote said.
    let (why, next) = row(&w, &w.one);
    assert!(why.contains(REFUSED_BECAUSE), "{why}");
    assert_eq!(next, format!("maykr land {}", w.one));
    assert_eq!(may_land(&w), 0);
    // The remote takes it now, and the same command lands it.
    w.forge.accept(&head);
    w.land(&agent(&uac()), &w.one, t(9)).unwrap();
    assert!(w.is_closed(&w.one));
}

#[test]
fn a_refused_head_that_is_gated_anew_wakes_the_coordinating_role_once() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.refuse(&head);
    w.land(&agent(&uac()), &w.one, t(7)).unwrap();
    w.forge.advance();

    for second in 8..14 {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
        w.gate.finish_all();
    }

    assert_eq!(w.gate.started().len(), 2);
    assert_eq!(may_land(&w), 1);
    let intents = w.ledger.state().intents;
    let by_rule = intents.keys().filter(|id| id.rule().as_str() == "landing");
    assert_eq!(by_rule.count(), 1, "the one for the first verdict");
}

#[test]
fn two_green_heads_land_one_after_the_other_each_on_the_base_as_it_is() {
    let w = world();
    let (one, two, start) = (commit('1'), commit('2'), w.forge.tip());
    w.judged(&w.one, "s-1", &one);
    w.judged(&w.two, "s-2", &two);
    let mut engine = w.engine();

    w.land(&agent(&uac()), &w.one, t(6)).unwrap();
    let why = waits(w.land(&agent(&uac()), &w.two, t(6)));
    assert!(why.contains("the main line moved"), "{why}");

    // The first landed and moved the base: the second was judged on the
    // base before it, so the gate runs for it again.
    let first = w.forge.tip();
    assert_eq!(w.forge.landings(), [(w.one.clone(), one, first.clone())]);
    assert_eq!(in_hand(&w), [(land(&w.two, &two), false)]);
    assert_eq!(w.gate.started().len(), 3);
    assert_eq!(w.gate.started()[2], w.run(&w.two, &two, &first));

    w.gate.finish_all();
    engine.tick(t(7)).unwrap();
    engine.tick(t(8)).unwrap();
    w.land(&agent(&uac()), &w.two, t(9)).unwrap();

    let landings = w.forge.landings();
    assert_eq!(landings.len(), 2);
    assert_eq!(landings[1], (w.two.clone(), two, w.forge.tip()));
    assert_ne!(start, first);
    assert!(w.is_closed(&w.one) && w.is_closed(&w.two));
}

#[test]
fn a_landing_nobody_made_stands_in_the_way_of_no_other() {
    let w = world();
    let (one, two) = (commit('1'), commit('2'));
    w.judged(&w.one, "s-1", &one);
    w.judged(&w.two, "s-2", &two);
    // The session that asked for the first is gone.
    let asked = (w.engine()).request_landing(&agent(&uac()), &w.one, None, t(6));
    let Ok(Landing::May(first)) = asked else {
        panic!("it may land, got: {asked:?}");
    };

    w.land(&agent(&uac()), &w.two, t(7)).unwrap();

    assert_eq!(w.forge.landings().len(), 1);
    assert_eq!(w.forge.landings()[0].0, w.two);
    // What the first was allowed counts no more: the remote takes it on
    // the base it was judged on, or not at all. Its gate runs again.
    assert_eq!(w.put(&first), None);
    assert_eq!(w.forge.landings().len(), 1);
    w.engine().tick(t(8)).unwrap();
    w.gate.finish_all();
    w.engine().tick(t(9)).unwrap();
    w.engine().tick(t(10)).unwrap();
    assert_eq!(may_land(&w), 1);
    w.land(&agent(&uac()), &w.one, t(11)).unwrap();
    assert_eq!(w.forge.landings().len(), 2);
}

#[test]
fn a_head_that_may_land_when_the_base_moves_is_gated_again() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine()
        .request_landing(&Actor::Slayer, &w.one, None, t(6))
        .unwrap();
    let moved = w.forge.advance();

    w.engine().tick(t(7)).unwrap();

    assert_eq!(w.forge.landings(), []);
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
    assert_eq!(w.gate.started().last(), Some(&w.run(&w.one, &head, &moved)));
}

#[test]
fn a_newer_head_takes_back_what_the_older_one_was_allowed() {
    let w = world();
    let old = commit('1');
    w.judged(&w.one, "s-1", &old);
    w.engine()
        .request_landing(&agent(&uac()), &w.one, None, t(6))
        .unwrap();
    // The owner works on it once more, and reports another head.
    super::closing::woken_again(&w, &w.one, "s-7", super::closing::offers('2'), 7);

    let asked = w.land(&agent(&uac()), &w.one, t(9));
    let bead = w.one.clone();
    assert_eq!(asked, Err(EngineError::NoGreenVerdict { bead }));
    w.engine().tick(t(10)).unwrap();
    assert_eq!(in_hand(&w), []);
    assert_eq!(w.forge.landings(), []);
}

#[test]
fn two_heads_that_may_land_at_the_same_moment_are_both_told() {
    for remote_away in [true, false] {
        let w = world();
        w.judged(&w.one, "s-1", &commit('1'));
        w.judged(&w.two, "s-2", &commit('2'));
        w.engine().pump(t(6)).unwrap();
        match remote_away {
            true => w.forge.make_unavailable(),
            false => w.steer(Action::Hold, &w.mission),
        }
        for bead in [&w.one, &w.two] {
            waits(w.land(&agent(&uac()), bead, t(7)));
        }
        match remote_away {
            true => w.forge.make_available(),
            false => w.steer(Action::ClearHold, &w.mission),
        }

        for second in 8..11 {
            w.engine().tick(t(second)).unwrap();
        }

        let both = [w.one.clone(), w.two.clone()];
        assert_eq!(told_of(&w), both, "remote away: {remote_away}");
    }
}

#[test]
fn a_remote_that_went_away_after_the_yes_wakes_the_coordinating_role_when_it_is_back() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let asked = (w.engine()).request_landing(&agent(&uac()), &w.one, None, t(6));
    assert!(matches!(asked, Ok(Landing::May(_))), "{asked:?}");
    w.forge.make_unavailable();
    let why = waits(w.land(&agent(&uac()), &w.one, t(7)));
    assert!(why.contains("the test cut it off"), "{why}");
    w.engine().tick(t(8)).unwrap();
    assert_eq!(may_land(&w), 0);

    w.forge.make_available();
    w.engine().tick(t(9)).unwrap();
    w.engine().tick(t(10)).unwrap();

    assert_eq!(told_of(&w), std::slice::from_ref(&w.one));
    w.land(&agent(&uac()), &w.one, t(11)).unwrap();
    assert!(w.is_closed(&w.one));
}

#[test]
fn a_landing_the_daemon_before_was_at_is_told_to_who_lands_now() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    // It saved the base before its own push, and that had no login.
    let mut state = w.ledger.state();
    let mut held =
        maykr_core::ReactionIntent::new(w.last_change(), land(&w.one, &head), "asked", t(6));
    held.base = Some(base);
    state.reactions.push(held);
    w.ledger.set(state);

    w.engine().tick(t(7)).unwrap();
    w.engine().tick(t(8)).unwrap();

    assert_eq!(told_of(&w), std::slice::from_ref(&w.one));
}

#[test]
fn a_head_that_landed_is_seen_under_a_hold_and_without_a_go() {
    for stop in [Action::Hold, Action::ClearGo] {
        for asked in [true, false] {
            let w = world();
            let head = commit('1');
            w.judged(&w.one, "s-1", &head);
            pushed_in_silence(&w, &w.one, 6);
            w.forge.make_unavailable();
            w.steer(stop, &w.mission);
            let why = waits(w.land(&agent(&uac()), &w.one, t(7)));
            assert!(why.contains("in effect"), "{why}");
            w.forge.make_available();

            if asked {
                let commit = w.forge.tip();
                let said = w.land(&agent(&uac()), &w.one, t(8));
                assert_eq!(said, Ok(Landing::Landed { head, commit }));
            } else {
                w.engine().tick(t(8)).unwrap();
            }

            assert_eq!(w.facts(&w.one).last(), Some(&landed(&w.forge.tip())));
            assert!(w.is_closed(&w.one));
            assert_eq!(in_hand(&w), []);
        }
    }
}

#[test]
fn a_head_that_was_put_there_by_hand_is_seen_under_a_hold_by_who_asks() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    let may = match maykr_core::Forge::standing(&w.forge, &w.one, &head, &w.forge.tip()) {
        Ok(maykr_core::Standing::Ready(may)) => may,
        other => panic!("it may land, got: {other:?}"),
    };
    assert_eq!(w.put(&may), None);
    w.steer(Action::Hold, &w.mission);

    let commit = w.forge.tip();
    let said = w.land(&Actor::Slayer, &w.one, t(7));

    assert_eq!(said, Ok(Landing::Landed { head, commit }));
}

#[test]
fn a_head_that_landed_is_recorded_when_a_newer_one_is_at_the_gate_already() {
    let w = world();
    let (old, new) = (commit('1'), commit('2'));
    w.judged(&w.one, "s-1", &old);
    pushed_in_silence(&w, &w.one, 6);
    w.forge.make_unavailable();
    super::closing::woken_again(&w, &w.one, "s-7", super::closing::offers('2'), 7);
    w.engine().pump(t(9)).unwrap();
    w.engine().tick(t(10)).unwrap();
    assert!(!w.facts(&w.one).contains(&landed(&w.forge.tip())));

    w.forge.make_available();
    w.engine().tick(t(11)).unwrap();

    assert!(w.facts(&w.one).contains(&landed(&w.forge.tip())));
    // The bead waits for the newer head.
    assert!(!w.is_closed(&w.one));
    assert_eq!(in_hand(&w), []);
    let base = w.forge.tip();
    assert_eq!(w.gate.started().last(), Some(&w.run(&w.one, &new, &base)));
}

#[test]
fn an_older_head_that_landed_late_is_not_taken_for_the_newer_green_one() {
    let w = world();
    let new = commit('2');
    w.judged(&w.one, "s-1", &commit('1'));
    pushed_in_silence(&w, &w.one, 6);
    let base = w.forge.tip();
    w.forge.make_unavailable();
    super::closing::woken_again(&w, &w.one, "s-7", super::closing::offers('2'), 7);
    w.engine().pump(t(9)).unwrap();
    // The gate had started on the newer head before the remote went away.
    let mut state = w.ledger.state();
    for held in &mut state.reactions {
        if matches!(held.reaction, Reaction::RunGate { .. }) {
            held.base = Some(base.clone());
        }
    }
    w.ledger.set(state);
    w.engine().tick(t(10)).unwrap();
    w.gate.finish_all();
    w.engine().tick(t(11)).unwrap();
    w.forge.make_available();
    w.engine().tick(t(12)).unwrap();
    assert_eq!(w.facts(&w.one).last(), Some(&landed(&base)));

    let said = w.land(&agent(&uac()), &w.one, t(13));

    let commit = w.forge.tip();
    assert_eq!(said, Ok(Landing::Landed { head: new, commit }));
    assert_eq!(w.forge.landings().len(), 2);
}

#[test]
fn a_bead_that_is_closed_by_hand_has_nothing_left_to_land() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    w.engine()
        .request_landing(&agent(&uac()), &w.one, None, t(6))
        .unwrap();
    w.store().close(&Actor::Slayer, &w.one, t(7)).unwrap();

    w.engine().tick(t(8)).unwrap();

    assert_eq!(in_hand(&w), []);
    assert_eq!(w.forge.landings(), []);
}

#[test]
fn a_bead_that_landed_and_stays_open_lands_no_second_time() {
    let w = world();
    let head = commit('1');
    w.add(maykr_core::BeadKind::Task, "Below it", Some(&w.one));
    w.judged(&w.one, "s-1", &head);
    w.land(&agent(&uac()), &w.one, t(6)).unwrap();
    assert!(!w.is_closed(&w.one), "a bead below it is open");
    let before = w.facts(&w.one);
    assert_eq!(before.last(), Some(&landed(&w.forge.tip())));

    let commit = w.forge.tip();
    let again = w.land(&agent(&uac()), &w.one, t(7));

    assert_eq!(again, Ok(Landing::Landed { head, commit }));
    assert_eq!(w.facts(&w.one), before);
    assert_eq!(in_hand(&w), []);
}

#[test]
fn a_refused_head_nobody_asks_for_any_more_is_news_when_it_is_green_again() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.refuse(&head);
    w.land(&agent(&uac()), &w.one, t(7)).unwrap();
    w.engine().pump(t(8)).unwrap();
    // The daemon before this one ended the landing with the refusal.
    let mut state = w.ledger.state();
    state
        .reactions
        .retain(|held| !matches!(held.reaction, Reaction::Land { .. }));
    w.ledger.set(state);

    super::closing::woken_again(&w, &w.one, "s-7", super::closing::offers('1'), 9);
    w.engine().pump(t(12)).unwrap();
    w.gate.finish_all();
    w.engine().tick(t(13)).unwrap();
    let wake = summon(w.last_change(), "landing", &uac());
    w.engine().pump(t(14)).unwrap();

    assert!(w.ledger.state().intents.contains_key(&wake));
}

#[test]
fn a_tick_names_the_arenas_that_cannot_be_asked() {
    let w = world();
    assert_eq!(w.engine().tick(t(1)).unwrap().unreachable, []);

    w.mux.make_unreachable(&super::triton());

    assert_eq!(
        w.engine().tick(t(2)).unwrap().unreachable,
        [super::triton()]
    );
}
