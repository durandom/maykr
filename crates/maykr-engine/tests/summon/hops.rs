//! The hop bound: a chain of addressed comments between agents on one bead
//! is cut after `max_hops`. The next post is stored and wakes nobody.

use maykr_core::{
    Actor, BeadStore, CommitId, Fact, InboxKind, Report, SeatAddress, Verdict, WaitingOn,
};
use maykr_engine::{DEFAULT_MAX_HOPS, InboxItem, Pending, Step};

use super::{World, parsed, sentinel, summon, t, uac, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

/// What two polite seats did to each other.
struct Thanked {
    /// How often a seat was woken by a post and thanked for it.
    wakes: u32,
    /// The most sessions that ran at once.
    most_running: usize,
    /// Every step the engine reported on the way.
    steps: Vec<Step>,
}

/// Two seats thank each other on `bead` until nobody is woken any more.
/// The first post is `a`'s. A seat that is woken acknowledges its mail,
/// thanks the sender, reports that it waits for the other and ends.
fn thank_each_other(w: &World, a: &SeatAddress, b: &SeatAddress) -> Thanked {
    let mut engine = w.engine();
    let bead = &w.one;
    engine
        .post(&agent(a), b, Some(bead), "Thanks!", t(0))
        .unwrap();
    let mut out = Thanked {
        wakes: 0,
        most_running: 0,
        steps: Vec::new(),
    };
    for second in 1..200 {
        let now = t(second);
        let pumped = engine.pump(now).unwrap();
        let ticked = engine.tick(now).unwrap();
        let steps = pumped.summons.into_iter().chain(ticked.summons);
        out.steps.extend(steps.map(|(_, step)| step));
        out.most_running = out.most_running.max(w.mux.running().len());
        if w.mux.running().is_empty() {
            return out;
        }
        for (me, other) in [(a, b), (b, a)] {
            let Some((_, session)) = w.session_of(me) else {
                continue;
            };
            let briefs = w.fetch(&mut engine, me, now);
            let mail = briefs
                .last()
                .map_or_else(Vec::new, |brief| brief.mail.clone());
            for mail in &mail {
                engine.ack(me, mail.id, now).unwrap();
            }
            if !mail.is_empty() {
                out.wakes += 1;
                engine
                    .post(&agent(me), other, Some(bead), "Thanks!", now)
                    .unwrap();
            }
            // The work is not done by a word of thanks: the seat waits.
            let waits = Report::Waiting {
                on: WaitingOn::Seat {
                    seat: other.clone(),
                },
            };
            let _ = engine.report(&session, waits, now);
            w.exit(me);
        }
    }
    panic!("two seats thank each other without end: nothing bounds the chain");
}

fn posts(w: &World) -> usize {
    w.store.show(&w.one).unwrap().comments.len()
}

#[test]
fn two_seats_thanking_each_other_are_stopped_by_the_hop_bound() {
    let w = world();
    assert_eq!(w.config.max_hops, 8);
    assert_eq!(DEFAULT_MAX_HOPS, 8);
    let (a, b) = (sentinel(&w.one), uac());

    let thanked = thank_each_other(&w, &a, &b);

    // Eight posts woke their addressee. The ninth is stored and woke nobody.
    assert_eq!(thanked.wakes, 8);
    assert_eq!(posts(&w), 9);
    // It is the bound that stopped them, not the cap: no summon ever
    // waited for a free place, and the two never filled the three places.
    assert_eq!(w.config.cap, 3);
    assert!(thanked.most_running <= 2);
    let at_cap = |step: &Step| matches!(step, Step::Pending(Pending::AtCap { .. }));
    assert!(!thanked.steps.iter().any(at_cap));
    let went_on = |step: &Step| matches!(step, Step::Started | Step::Running);
    assert!(thanked.steps.iter().all(went_on), "{:?}", thanked.steps);
    // Nor a rule's bound: the rule for addressed comments allows fifty.
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r4-comment")], 8);

    // The post that was cut off is in the inbox of its addressee, and
    // nothing is intended for it.
    let state = w.ledger.state();
    assert!(state.intents.is_empty());
    assert_eq!(state.hops[&w.one], 9);
    let cut = w.engine().inbox(&b).unwrap();
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].from, agent(&a));
    assert_eq!(w.engine().inbox(&a).unwrap(), []);
    // The Slayer gets a notice, once.
    assert!(state.reactions.is_empty(), "the notice was carried out");
    let text = format!(
        "The mail thread on {} was cut after 8 hops: the post of {a} to uac@maykr is stored and \
         wakes nobody.",
        w.one
    );
    let notice = InboxItem::Note {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
        text,
    };
    assert_eq!(w.engine().inbox_slayer().unwrap(), [notice]);
}

#[test]
fn the_bound_is_what_the_project_configures() {
    let mut w = world();
    w.config.max_hops = 3;

    let thanked = thank_each_other(&w, &uac(), &parsed("pm@maykr"));

    assert_eq!(thanked.wakes, 3);
    assert_eq!(posts(&w), 4);
}

#[test]
fn a_post_after_the_cut_wakes_nobody_either_and_gives_no_second_notice() {
    let mut w = world();
    w.config.max_hops = 1;
    let mut engine = w.engine();
    let (a, b) = (uac(), parsed::<SeatAddress>("pm@maykr"));
    for second in 0..4 {
        engine
            .post(&agent(&a), &b, Some(&w.one), "Thanks!", t(second))
            .unwrap();
    }

    let pumped = engine.pump(t(5)).unwrap();

    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.reactions.len(), 1);
    assert_eq!(w.ledger.state().hops[&w.one], 4);
    assert_eq!(engine.inbox(&b).unwrap().len(), 4);
}

#[test]
fn a_change_by_the_slayer_starts_the_count_anew() {
    let mut w = world();
    w.config.max_hops = 1;
    let mut engine = w.engine();
    let (a, b) = (uac(), parsed::<SeatAddress>("pm@maykr"));
    engine
        .post(&agent(&a), &b, Some(&w.one), "Thanks!", t(0))
        .unwrap();
    engine
        .post(&agent(&b), &a, Some(&w.one), "Thanks!", t(1))
        .unwrap();
    assert_eq!(engine.pump(t(2)).unwrap().summons.len(), 1);

    // Anything the Slayer does to the bead: here, a label.
    w.store()
        .add_label(&Actor::Slayer, &w.one, "docs", t(3))
        .unwrap();
    let mail = engine.post(&agent(&b), &a, Some(&w.one), "Still there?", t(4));
    let pumped = engine.pump(t(5)).unwrap();

    let id = summon(mail.unwrap(), "r4-comment", &a);
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0, id);
    assert_eq!(w.ledger.state().hops[&w.one], 1);
}

#[test]
fn a_fact_from_evidence_starts_the_count_anew_and_a_session_that_ended_does_not() {
    let mut w = world();
    w.config.max_hops = 1;
    let mut engine = w.engine();
    let (a, b) = (uac(), parsed::<SeatAddress>("pm@maykr"));
    let daemon = Actor::Daemon;
    engine
        .post(&agent(&a), &b, Some(&w.one), "Thanks!", t(0))
        .unwrap();
    engine.pump(t(1)).unwrap();

    // A session ended on the bead: part of the chain, not news.
    let ended = Fact::SessionEnded {
        seat: sentinel(&w.one),
        end: maykr_core::SessionEnd::Reported {
            report: Report::Waiting {
                on: WaitingOn::Slayer,
            },
        },
    };
    engine
        .store_mut()
        .record_fact(&daemon, &w.one, ended, t(2))
        .unwrap();
    engine
        .post(&agent(&b), &a, Some(&w.one), "Thanks!", t(3))
        .unwrap();
    assert_eq!(engine.pump(t(4)).unwrap().summons, []);

    // The gate gave a verdict: that is news.
    let commit: CommitId = parsed("0123456789abcdef0123456789abcdef01234567");
    let verdict = Fact::GateVerdict {
        head: commit.clone(),
        base: commit,
        verdict: Verdict::Red,
        evidence: None,
    };
    engine
        .store_mut()
        .record_fact(&daemon, &w.one, verdict, t(5))
        .unwrap();
    engine
        .post(&agent(&b), &a, Some(&w.one), "Look at that.", t(6))
        .unwrap();
    let pumped = engine.pump(t(7)).unwrap();

    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0.seat(), &a);
}

#[test]
fn a_post_by_the_slayer_is_no_hop() {
    let mut w = world();
    w.config.max_hops = 1;
    let mut engine = w.engine();
    for second in 0..5 {
        engine
            .post(&Actor::Slayer, &uac(), Some(&w.one), "Ping.", t(second))
            .unwrap();
    }

    let pumped = engine.pump(t(6)).unwrap();

    assert_eq!(pumped.summons.len(), 5);
    assert!(w.ledger.state().hops.is_empty());
}
