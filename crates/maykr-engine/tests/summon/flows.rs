//! The crash harness over whole flows: a question that goes to the Slayer
//! and back (report, post, ask, answer, ack), a hold on work that runs, and
//! a head that is reported, gated, landed and closed.
//! The daemon dies after each single side effect of a flow, and is built
//! anew over the same work store, mux and ledger. Whatever the point: no
//! wake is lost, no session exists twice, no bead has two owners.
//!
//! A flow is a list of steps, each one call of a session or of the Slayer.
//! One life of the daemon: it pumps and ticks, the step is tried, it pumps
//! and ticks again. A step that is not due yet, because the session it
//! belongs to was not woken yet, is tried again in the next life; so is a
//! step the daemon died in, as a caller that got no answer calls again.
//! A step that never comes due is a lost wake.

use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, ChangeKind, ChangeSeq,
    ClaimNumber, CommitId, Report, SeatAddress, SessionEnd, Timestamp, Verdict, WaitingOn,
};
use maykr_engine::{EngineError, HOLD_TEXT, InboxItem, NoWork};
use maykr_testkit::Crash;

use super::{
    DEADLINE, HOLD_DEADLINE, TestEngine, World, commit, landed, sentinel, t, triton, uac, verdict,
    world,
};

/// One step of a flow: true when it is done, false when it is not due yet.
type Act = dyn Fn(&World, &mut TestEngine, Timestamp) -> bool;

struct Step {
    what: &'static str,
    /// The seconds from one life to the next while this step is tried;
    /// zero for the pace of the run.
    pace: u64,
    act: Box<Act>,
}

fn step(
    what: &'static str,
    act: impl Fn(&World, &mut TestEngine, Timestamp) -> bool + 'static,
) -> Step {
    Step {
        what,
        pace: 0,
        act: Box::new(act),
    }
}

/// The lives a step gets to come due. A lost wake uses them up.
const LIVES: u64 = 12;

/// What a run left behind.
struct Ran {
    w: World,
    crashes: usize,
    /// The side effects of the daemon over the whole flow.
    effects: u64,
    /// The time of the last life.
    end: u64,
}

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

/// Whether a change is a fact the daemon records from evidence.
fn is_fact(what: &ChangeKind) -> bool {
    matches!(
        what,
        ChangeKind::SessionEnded { .. }
            | ChangeKind::GateVerdict { .. }
            | ChangeKind::LandingResult { .. }
            | ChangeKind::LeaseExpired
            | ChangeKind::TimerFired
            | ChangeKind::BecameReady
    )
}

/// What must hold at every moment of every run.
fn sound(w: &World, what: &str) {
    // No session exists twice: no seat has two running sessions.
    let mut seats: Vec<SeatAddress> = Vec::new();
    for (_, id) in w.mux.running() {
        assert!(
            !seats.contains(id.seat()),
            "{what}: two sessions for {}",
            id.seat()
        );
        seats.push(id.seat().clone());
    }
    // No bead has two owners: the bead was claimed at most once, by its
    // seat, and whoever owns it now is that seat under that claim.
    let changes = w.store.changes_since(ChangeSeq(0)).expect("changes");
    let claims = changes.iter().filter_map(|change| match &change.what {
        ChangeKind::Claimed { owner, claim, .. } => Some((change.bead.clone(), owner, *claim)),
        _ => None,
    });
    let claims: Vec<_> = claims.collect();
    assert!(claims.len() <= 1, "{what}: {claims:?}");
    // No fact is recorded twice: what the daemon found at one moment is on
    // its bead once.
    let mut facts: Vec<(&BeadId, &ChangeKind, Timestamp)> = Vec::new();
    for change in changes.iter().filter(|change| is_fact(&change.what)) {
        let fact = (&change.bead, &change.what, change.at);
        assert!(!facts.contains(&fact), "{what}: recorded twice: {fact:?}");
        facts.push(fact);
    }
    for (bead, owner, claim) in claims {
        assert_eq!((owner, claim), (&sentinel(&bead), ClaimNumber(1)), "{what}");
        // A closed bead is never left owned.
        if w.is_closed(&bead) {
            assert_eq!(w.owner(&bead), None, "{what}: closed and owned");
            continue;
        }
        let now = w
            .owner(&bead)
            .unwrap_or_else(|| panic!("{what}: the owner is gone"));
        assert_eq!(
            (now.seat, now.claim),
            (sentinel(&bead), ClaimNumber(1)),
            "{what}"
        );
    }
    // Nothing lands twice, and nothing is gated twice on the same base.
    let landings = w.forge.landings();
    assert!(landings.len() <= 1, "{what}: {landings:?}");
    let mut runs = w.gate.started();
    let started = runs.len();
    runs.dedup();
    assert_eq!(runs.len(), started, "{what}: a gate run started twice");
}

/// Runs a flow, killing the daemon after the side effects counted in
/// `crash_after`: the first number counts from the start, each further one
/// from the restart before it.
fn run(w: World, steps: &[Step], pace: u64, crash_after: &[u64]) -> Ran {
    let before = w.crash.effects();
    let mut to_come = crash_after.iter();
    let mut arm = |crash: &Crash| {
        if let Some(n) = to_come.next() {
            crash.after(*n);
        }
    };
    arm(&w.crash);
    let mut clock = 0;
    let mut crashes = 0;
    for step in steps {
        let mut done = false;
        for _ in 0..LIVES {
            clock += if step.pace == 0 { pace } else { step.pace };
            let now = t(clock);
            let lived = Crash::catch(|| {
                let mut engine = w.engine();
                engine.pump(now).expect("pump");
                engine.tick(now).expect("tick");
                let done = (step.act)(&w, &mut engine, now);
                engine.pump(now).expect("pump");
                engine.tick(now).expect("tick");
                done
            });
            let what = format!("{crash_after:?}, pace {pace}, at {:?}", step.what);
            sound(&w, &what);
            match lived {
                Ok(true) => {
                    done = true;
                    break;
                }
                Ok(false) => {}
                Err(_) => {
                    crashes += 1;
                    arm(&w.crash);
                }
            }
        }
        assert!(
            done,
            "the wake was lost: {:?} never came due ({crash_after:?}, pace {pace})",
            step.what
        );
    }
    w.crash.disarm();
    let effects = w.crash.effects() - before;
    Ran {
        w,
        crashes,
        effects,
        end: clock,
    }
}

/// Long after the flow, with everything quiet: the daemon starts nothing
/// and tells nobody anything, and every change is dealt with.
fn quiet_afterwards(ran: &Ran, what: &str) {
    let w = &ran.w;
    let started = w.mux.started().len();
    let mut engine = w.engine();
    for later in [1, 10 * DEADLINE, 20 * DEADLINE] {
        let now = t(ran.end + later);
        engine.pump(now).expect("pump");
        engine.tick(now).expect("tick");
        sound(w, what);
    }
    assert_eq!(w.mux.started().len(), started, "{what}");
    assert_eq!(w.ledger.state().cursor, w.last_change(), "{what}");
    assert!(w.ledger.state().facts.is_empty(), "{what}");
}

/// A session makes its report and ends. A caller that got no answer
/// reports again; "no such session" then says the first one was taken.
fn report_and_exit(
    w: &World,
    engine: &mut TestEngine,
    seat: &SeatAddress,
    report: Report,
    now: Timestamp,
) {
    let Some((_, session)) = w.session_of(seat) else {
        return;
    };
    match engine.report(&session, report, now) {
        Ok(_) | Err(EngineError::NoSession { .. }) => {}
        Err(error) => panic!("the report of {seat} was refused: {error}"),
    }
    w.exit(seat);
}

/// The seat handles all its mail.
fn ack_all(engine: &mut TestEngine, seat: &SeatAddress, now: Timestamp) {
    for mail in engine.inbox(seat).expect("inbox") {
        engine.ack(seat, mail.id, now).expect("ack");
    }
}

// A question goes from the Sentinel over the coordinating role to the
// Slayer, and the answer comes back (scenario 3).

const QUESTION: &str = "Old API or new?";
const ANSWER: &str = "The Slayer says: new.";

fn decision(w: &World) -> Option<BeadId> {
    let filter = BeadFilter {
        kind: Some(BeadKind::Decision),
        ..BeadFilter::default()
    };
    let found = w.store.list(&filter).expect("list");
    assert!(found.len() <= 1, "the decision was made twice");
    found.into_iter().next().map(|bead| bead.id)
}

/// The Slayer has assigned the second task to its Sentinel seat. The
/// Project has a tracker bead, so the reports of the coordinating role are
/// recorded too.
fn question_world() -> World {
    let w = world();
    w.tracker();
    w.catch_up();
    w.assign(&w.two);
    w
}

/// The tracker bead of a world that has one.
fn tracker_of(w: &World) -> BeadId {
    let filter = BeadFilter {
        kind: Some(BeadKind::Tracker),
        ..BeadFilter::default()
    };
    let found = w.store.list(&filter).expect("list");
    found.into_iter().next().expect("a tracker bead").id
}

fn reported(seat: &SeatAddress, report: Report) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Reported { report },
    }
}

fn question_flow() -> Vec<Step> {
    vec![
        step("the Sentinel fetches its brief", |w, engine, now| {
            !w.fetch(engine, &sentinel(&w.two), now).is_empty()
        }),
        step("the Sentinel posts its question", |w, engine, now| {
            let from = agent(&sentinel(&w.two));
            engine
                .post(&from, &uac(), Some(&w.two), QUESTION, now)
                .expect("post");
            true
        }),
        step(
            "the Sentinel reports that it waits, and ends",
            |w, engine, now| {
                let waiting = Report::Waiting {
                    on: WaitingOn::Seat { seat: uac() },
                };
                report_and_exit(w, engine, &sentinel(&w.two), waiting, now);
                true
            },
        ),
        step(
            "the coordinating role is woken with the question",
            |w, engine, now| {
                let briefs = w.fetch(engine, &uac(), now);
                briefs
                    .iter()
                    .any(|brief| brief.mail.iter().any(|mail| mail.text == QUESTION))
            },
        ),
        step("the coordinating role asks the Slayer", |w, engine, now| {
            let options = ["Old".to_owned(), "New".to_owned()];
            engine
                .ask(&uac(), &w.two, QUESTION, &options, Some("New"), now)
                .expect("ask");
            true
        }),
        step(
            "the coordinating role handles its mail",
            |_, engine, now| {
                ack_all(engine, &uac(), now);
                true
            },
        ),
        step(
            "the coordinating role reports that it waits, and ends",
            |w, engine, now| {
                let bead = decision(w).expect("a decision");
                let waiting = Report::Waiting {
                    on: WaitingOn::Bead { bead },
                };
                report_and_exit(w, engine, &uac(), waiting, now);
                true
            },
        ),
        step("the Slayer answers", |w, engine, now| {
            let decision = decision(w).expect("a decision");
            engine
                .answer(&decision, Some("New"), None, &Actor::Slayer, now)
                .expect("answer");
            true
        }),
        step(
            "the coordinating role is woken with the answer",
            |w, engine, now| {
                let decision = decision(w).expect("a decision");
                let briefs = w.fetch(engine, &uac(), now);
                briefs.iter().any(|brief| brief.bead == decision)
            },
        ),
        step(
            "the coordinating role relays the answer by post",
            |w, engine, now| {
                let to = sentinel(&w.two);
                engine
                    .post(&agent(&uac()), &to, Some(&w.two), ANSWER, now)
                    .expect("post");
                true
            },
        ),
        step(
            "the coordinating role reports done, and ends",
            |w, engine, now| {
                report_and_exit(w, engine, &uac(), Report::Done { head: None }, now);
                true
            },
        ),
        step(
            "the Sentinel is woken with the answer in its mail",
            |w, engine, now| {
                let briefs = w.fetch(engine, &sentinel(&w.two), now);
                let answered = |brief: &maykr_engine::Brief| {
                    brief.claim == Some(ClaimNumber(1))
                        && brief.mail.iter().any(|mail| mail.text == ANSWER)
                };
                briefs.iter().any(answered)
            },
        ),
        step("the Sentinel handles its mail", |w, engine, now| {
            ack_all(engine, &sentinel(&w.two), now);
            true
        }),
    ]
}

fn the_answer_arrived(ran: &Ran, what: &str) {
    let w = &ran.w;
    quiet_afterwards(ran, what);
    let engine = w.engine();
    // The decision is answered and closed, and nothing waits anywhere.
    let decision = w.store.show(&decision(w).expect("a decision")).unwrap();
    assert_eq!(decision.state, BeadState::Closed, "{what}");
    assert_eq!(decision.metadata["answer"], "New", "{what}");
    // At the slow pace the sessions come late to their briefs: that is told.
    let late = |item: &InboxItem| matches!(item, InboxItem::Note { text, .. } if text.contains("did not fetch its brief"));
    let left = engine.inbox_slayer().unwrap();
    assert!(left.iter().all(late), "{what}: {left:?}");
    assert_eq!(engine.inbox(&uac()).unwrap(), [], "{what}");
    assert_eq!(engine.inbox(&sentinel(&w.two)).unwrap(), [], "{what}");
    // The Sentinel is at work again, as the one owner of its bead.
    let (_, session) = w.session_of(&sentinel(&w.two)).expect("a session");
    assert_eq!(engine.may_work(&session, t(ran.end)), Ok(()), "{what}");
    assert_eq!(w.mux.running().len(), 1, "{what}");
    assert_eq!(
        w.owner(&w.two).map(|owner| owner.claim),
        Some(ClaimNumber(1)),
        "{what}"
    );
    // Every report was taken once and is on its bead once, none is lost:
    // the Sentinel's on the bead it owns, those of the coordinating role
    // on the tracker bead.
    let waits_on = |on| Report::Waiting { on };
    let asked = waits_on(WaitingOn::Seat { seat: uac() });
    assert_eq!(
        w.facts(&w.two),
        [reported(&sentinel(&w.two), asked)],
        "{what}"
    );
    let on_decision = waits_on(WaitingOn::Bead {
        bead: decision.id.clone(),
    });
    let relayed = Report::Done { head: None };
    assert_eq!(
        w.facts(&tracker_of(w)),
        [reported(&uac(), on_decision), reported(&uac(), relayed)],
        "{what}"
    );
    // Mail may come twice when the daemon died while taking it, never
    // more often than it died.
    let posts = w.store.show(&w.two).unwrap().comments.len();
    assert!(
        (2..=2 + ran.crashes).contains(&posts),
        "{what}: {posts} posts"
    );
}

/// A quick restart, and one that takes longer than the receipt deadline.
const PACES: [u64; 2] = [1, DEADLINE + 10];

#[test]
fn without_a_crash_the_question_flow_runs_through() {
    for pace in PACES {
        let ran = run(question_world(), &question_flow(), pace, &[]);
        assert_eq!(ran.crashes, 0);
        // If this number falls, the loop below got shorter.
        assert!(ran.effects >= 35, "{} side effects", ran.effects);
        the_answer_arrived(&ran, "no crash");
        // Four sessions carried it.
        assert_eq!(ran.w.mux.started().len(), 4);
    }
}

#[test]
fn a_crash_after_any_side_effect_of_the_question_flow_loses_no_wake_and_doubles_nothing() {
    for pace in PACES {
        let points = run(question_world(), &question_flow(), pace, &[]).effects;
        for point in 1..=points {
            let ran = run(question_world(), &question_flow(), pace, &[point]);
            let what = format!("pace {pace}, crash after side effect {point}");
            assert_eq!(ran.crashes, 1, "{what}");
            the_answer_arrived(&ran, &what);
        }
    }
}

#[test]
fn a_daemon_that_dies_again_right_after_it_came_up_changes_nothing_about_it() {
    let pace = PACES[0];
    let points = run(question_world(), &question_flow(), pace, &[]).effects;
    let mut both = 0;
    for first in 1..=points {
        for second in 1..=3 {
            let ran = run(question_world(), &question_flow(), pace, &[first, second]);
            let what = format!("crashes after {first} and then {second}");
            both += usize::from(ran.crashes == 2);
            the_answer_arrived(&ran, &what);
        }
    }
    assert!(both >= 100, "only {both} runs died twice");
}

// A hold on the Mission while a Sentinel works below it (scenario 4).

const NEWS: &str = "Use the new API when you are back.";

fn held(w: &World) -> bool {
    w.store
        .show(&w.mission)
        .unwrap()
        .labels
        .contains("steer:hold")
}

/// The flow of a hold. A session that obeys checkpoints, reports and ends
/// when it is told; one that does not is stopped at the deadline.
fn hold_flow(obeys: bool) -> Vec<Step> {
    let mut wait = step("no session runs for the held seat", |w, engine, now| {
        // Whatever the daemon does, the session may not work.
        if let Some((_, session)) = w.session_of(&sentinel(&w.two)) {
            let by = w.mission.clone();
            assert_eq!(engine.may_work(&session, now), Err(NoWork::Held { by }));
            return false;
        }
        true
    });
    wait.pace = HOLD_DEADLINE;
    let mut still = step("under the hold nothing starts", |w, _, _| {
        assert_eq!(w.session_of(&sentinel(&w.two)), None);
        true
    });
    still.pace = HOLD_DEADLINE;
    vec![
        step("the Sentinel fetches its brief", |w, engine, now| {
            !w.fetch(engine, &sentinel(&w.two), now).is_empty()
        }),
        step("the Slayer holds the Mission", |w, _, _| {
            if !held(w) {
                w.crash.outside(|| w.steer(Action::Hold, &w.mission));
            }
            true
        }),
        step(
            "the session is told to checkpoint and stop",
            move |w, engine, now| {
                let seat = sentinel(&w.two);
                let Some((carrier, _)) = w.session_of(&seat) else {
                    return true;
                };
                if !w
                    .mux
                    .sent(&triton(), &carrier)
                    .iter()
                    .any(|text| text == HOLD_TEXT)
                {
                    return false;
                }
                if obeys {
                    let waiting = Report::Waiting {
                        on: WaitingOn::Slayer,
                    };
                    report_and_exit(w, engine, &seat, waiting, now);
                }
                true
            },
        ),
        wait,
        step("a post for the held seat arrives", |w, engine, now| {
            let to = sentinel(&w.two);
            engine
                .post(&agent(&uac()), &to, Some(&w.two), NEWS, now)
                .expect("post");
            true
        }),
        still,
        step("the Slayer clears the hold", |w, _, _| {
            if held(w) {
                w.crash.outside(|| w.steer(Action::ClearHold, &w.mission));
            }
            true
        }),
        step(
            "the Sentinel is woken again, with the post in its mail",
            |w, engine, now| {
                let briefs = w.fetch(engine, &sentinel(&w.two), now);
                let back = |brief: &maykr_engine::Brief| {
                    brief.claim == Some(ClaimNumber(1))
                        && brief.mail.iter().any(|mail| mail.text == NEWS)
                };
                briefs.iter().any(back)
            },
        ),
        step("the Sentinel handles its mail", |w, engine, now| {
            ack_all(engine, &sentinel(&w.two), now);
            true
        }),
    ]
}

fn the_work_went_on(ran: &Ran, obeys: bool, what: &str) {
    let w = &ran.w;
    quiet_afterwards(ran, what);
    let seat = sentinel(&w.two);
    // The session that did not obey was stopped, once. The one that did
    // was not, unless the daemon was down while it tried to report and it
    // still ran at the deadline.
    let stopped = w.mux.stopped().len();
    if obeys {
        assert!(stopped <= ran.crashes, "{what}: stopped {stopped} times");
    } else {
        assert_eq!(stopped, 1, "{what}");
    }
    // The seat is at work again: one session, the old claim.
    let (_, session) = w.session_of(&seat).expect("a session");
    assert_eq!(w.engine().may_work(&session, t(ran.end)), Ok(()), "{what}");
    assert_eq!(w.mux.running().len(), 1, "{what}");
    assert_eq!(
        w.owner(&w.two).map(|owner| owner.claim),
        Some(ClaimNumber(1)),
        "{what}"
    );
    assert_eq!(w.engine().reactions().unwrap(), [], "{what}");
    assert_eq!(w.engine().inbox(&seat).unwrap(), [], "{what}");
}

#[test]
fn without_a_crash_the_hold_flow_runs_through() {
    for obeys in [true, false] {
        for pace in PACES {
            let ran = run(question_world(), &hold_flow(obeys), pace, &[]);
            assert_eq!(ran.crashes, 0);
            assert!(ran.effects >= 15, "{} side effects", ran.effects);
            the_work_went_on(&ran, obeys, "no crash");
            // Two sessions: before the hold and after it.
            assert_eq!(ran.w.mux.started().len(), 2, "obeys: {obeys}");
        }
    }
}

#[test]
fn a_crash_after_any_side_effect_of_the_hold_flow_loses_no_wake_and_doubles_nothing() {
    for obeys in [true, false] {
        for pace in PACES {
            let points = run(question_world(), &hold_flow(obeys), pace, &[]).effects;
            for point in 1..=points {
                let ran = run(question_world(), &hold_flow(obeys), pace, &[point]);
                let what = format!("obeys: {obeys}, pace {pace}, crash after side effect {point}");
                assert_eq!(ran.crashes, 1, "{what}");
                the_work_went_on(&ran, obeys, &what);
            }
        }
    }
}

// A head is reported done, gated, landed and its bead closed (scenario 1,
// steps 8 to 10).

fn head() -> CommitId {
    commit('1')
}

/// The Slayer has assigned the first task to its Sentinel seat. The
/// Project has a tracker bead.
fn landing_world() -> World {
    let w = world();
    w.tracker();
    w.catch_up();
    w.assign(&w.one);
    w
}

/// Whether the session of a seat has a brief of this rule to work on.
fn woken_by(
    w: &World,
    engine: &mut TestEngine,
    seat: &SeatAddress,
    rule: &str,
    now: Timestamp,
) -> bool {
    let briefs = w.fetch(engine, seat, now);
    briefs
        .iter()
        .any(|brief| brief.summon.rule().as_str() == rule)
}

/// The session of the coordinating role that was started for a summon of
/// this rule, or has the brief of one, reports done and ends. Tried again
/// after a crash, that session may be gone and the next one of the seat
/// running: that one is left alone.
fn coordinator_ends(w: &World, engine: &mut TestEngine, rule: &str, now: Timestamp) {
    let Some((carrier, session)) = w.session_of(&uac()) else {
        return;
    };
    let state = w.ledger.state();
    let has_the_brief = state.intents.iter().any(|(id, intent)| {
        let receipt = intent.receipt.as_ref();
        id.rule().as_str() == rule && receipt.is_some_and(|receipt| receipt.session == session)
    });
    if carrier.rule().as_str() == rule || has_the_brief {
        report_and_exit(w, engine, &uac(), Report::Done { head: None }, now);
    }
}

fn landing_flow() -> Vec<Step> {
    vec![
        step("the Sentinel fetches its brief", |w, engine, now| {
            !w.fetch(engine, &sentinel(&w.one), now).is_empty()
        }),
        step(
            "the Sentinel reports done with a head, and ends",
            |w, engine, now| {
                let done = Report::Done { head: Some(head()) };
                report_and_exit(w, engine, &sentinel(&w.one), done, now);
                true
            },
        ),
        step("the gate comes to its verdict", |w, _, _| {
            w.gate.finish_all();
            let on_bead = |what: &ChangeKind| matches!(what, ChangeKind::GateVerdict { .. });
            w.facts(&w.one).iter().any(on_bead)
        }),
        step(
            "the coordinating role is woken for the green verdict",
            |w, engine, now| woken_by(w, engine, &uac(), "landing", now),
        ),
        step(
            "the coordinating role asks for the landing",
            |w, engine, now| {
                // Asked again after a crash, the bead may have landed and
                // be closed: then there is nothing left to ask for.
                let closed = BeadError::Closed { id: w.one.clone() };
                match engine.request_landing(&agent(&uac()), &w.one, now) {
                    Ok(_) => {}
                    Err(EngineError::Store(error)) if error == closed => {}
                    Err(error) => panic!("the landing was refused: {error}"),
                }
                true
            },
        ),
        step(
            "the coordinating role reports done, and ends",
            |w, engine, now| {
                coordinator_ends(w, engine, "landing", now);
                true
            },
        ),
        step("the bead has landed and is closed", |w, _, _| {
            w.is_closed(&w.one)
        }),
        step(
            "the coordinating role is woken for the landing",
            |w, engine, now| woken_by(w, engine, &uac(), "r9", now),
        ),
        step(
            "the coordinating role reports done again, and ends",
            |w, engine, now| {
                coordinator_ends(w, engine, "r9", now);
                true
            },
        ),
    ]
}

/// The head landed once, its verdict and its landing are on the bead once,
/// and the bead is closed and owned by nobody. The Mission above it stays
/// open: its other task is.
fn landed_once(ran: &Ran, what: &str) {
    let w = &ran.w;
    quiet_afterwards(ran, what);
    let landings = w.forge.landings();
    assert_eq!(landings.len(), 1, "{what}");
    let (bead, landed_head, on_main) = landings[0].clone();
    assert_eq!((bead, landed_head), (w.one.clone(), head()), "{what}");
    assert_eq!(w.forge.tip(), on_main, "{what}");
    // No verdict is lost and none is there twice.
    let done = Report::Done { head: Some(head()) };
    let base = w.gate.started()[0].base.clone();
    assert_eq!(
        w.facts(&w.one),
        [
            reported(&sentinel(&w.one), done),
            verdict(&head(), &base, Verdict::Green),
            landed(&on_main)
        ],
        "{what}"
    );
    assert_eq!(w.gate.started().len(), 1, "{what}");
    assert!(w.is_closed(&w.one), "{what}");
    assert_eq!(w.owner(&w.one), None, "{what}");
    assert!(!w.is_closed(&w.mission), "{what}");
    // One session of the Sentinel did the work.
    let started = w.mux.started();
    let sentinels = started.iter().filter(|(arena, _)| *arena == triton());
    assert_eq!(sentinels.count(), 1, "{what}");
    let state = w.ledger.state();
    assert_eq!(state.reactions, [], "{what}");
    assert_eq!(state.closing, [], "{what}");
    assert!(state.intents.is_empty(), "{what}: {:?}", state.intents);
}

#[test]
fn without_a_crash_the_landing_flow_runs_through() {
    for pace in PACES {
        let ran = run(landing_world(), &landing_flow(), pace, &[]);
        assert_eq!(ran.crashes, 0);
        // If this number falls, the loop below got shorter.
        assert!(ran.effects >= 30, "{} side effects", ran.effects);
        landed_once(&ran, "no crash");
        // The Sentinel, and the coordinating role twice.
        assert_eq!(ran.w.mux.started().len(), 3);
    }
}

#[test]
fn a_crash_after_any_side_effect_of_the_landing_flow_lands_once_and_loses_no_verdict() {
    for pace in PACES {
        let points = run(landing_world(), &landing_flow(), pace, &[]).effects;
        for point in 1..=points {
            let ran = run(landing_world(), &landing_flow(), pace, &[point]);
            let what = format!("pace {pace}, crash after side effect {point}");
            assert_eq!(ran.crashes, 1, "{what}");
            landed_once(&ran, &what);
        }
    }
}

#[test]
fn two_crashes_in_the_landing_flow_change_nothing_about_it() {
    let pace = PACES[0];
    let points = run(landing_world(), &landing_flow(), pace, &[]).effects;
    let mut both = 0;
    for first in 1..=points {
        for second in 1..=3 {
            let ran = run(landing_world(), &landing_flow(), pace, &[first, second]);
            let what = format!("crashes after {first} and then {second}");
            both += usize::from(ran.crashes == 2);
            landed_once(&ran, &what);
        }
    }
    assert!(both >= 80, "only {both} runs died twice");
}

// Late mail between the report and the landing (found by the dress
// rehearsal): the Sentinel is woken again and reports a plain "done", while
// the head it reported before still waits to land.

fn late_mail_flow() -> Vec<Step> {
    const LATE: &str = "Thank you, that is all.";
    let mut steps = landing_flow();
    // Before the coordinating role is woken for the verdict and asks.
    let mut rest = steps.split_off(3);
    // The plain "done" brings the coordinating role as well, so a session of
    // it may run when the head lands. A pointer the daemon died over is typed
    // into that one again when its time is over.
    for step in &mut rest {
        if step.what == "the coordinating role is woken for the landing" {
            step.pace = DEADLINE;
        }
    }
    steps.push(step(
        "late mail for the Sentinel arrives",
        |w, engine, now| {
            let to = sentinel(&w.one);
            engine
                .post(&agent(&uac()), &to, Some(&w.one), LATE, now)
                .expect("post");
            true
        },
    ));
    steps.push(step("the Sentinel is woken again", |w, engine, now| {
        !w.fetch(engine, &sentinel(&w.one), now).is_empty()
    }));
    steps.push(step(
        "the Sentinel handles its mail, reports a plain done, and ends",
        |w, engine, now| {
            let seat = sentinel(&w.one);
            ack_all(engine, &seat, now);
            report_and_exit(w, engine, &seat, Report::Done { head: None }, now);
            true
        },
    ));
    steps.push(step("the bead is still open", |w, _, _| {
        assert!(!w.is_closed(&w.one), "closed under a head that waits");
        true
    }));
    steps.extend(rest);
    steps
}

fn landed_in_spite_of_late_mail(ran: &Ran, what: &str) {
    let w = &ran.w;
    quiet_afterwards(ran, what);
    assert_eq!(w.forge.landings().len(), 1, "{what}");
    assert!(w.is_closed(&w.one), "{what}");
    let state = w.ledger.state();
    assert_eq!(state.closing, [], "{what}");
    assert!(state.offered.is_empty(), "{what}");
    assert!(state.intents.is_empty(), "{what}: {:?}", state.intents);
}

#[test]
fn a_crash_after_any_side_effect_never_closes_a_bead_under_the_head_it_waits_for() {
    for pace in PACES {
        let ran = run(landing_world(), &late_mail_flow(), pace, &[]);
        assert!(ran.effects >= 40, "{} side effects", ran.effects);
        landed_in_spite_of_late_mail(&ran, "no crash");
        for point in 1..=ran.effects {
            let ran = run(landing_world(), &late_mail_flow(), pace, &[point]);
            let what = format!("pace {pace}, crash after side effect {point}");
            assert_eq!(ran.crashes, 1, "{what}");
            landed_in_spite_of_late_mail(&ran, &what);
        }
    }
}

// A program that does not end by itself after its report, as the terminal
// program of a harness does not: the daemon stops it, and mail that comes
// meanwhile wakes the seat again, in a session of its own.

fn staying_flow() -> Vec<Step> {
    const ANSWERED: &str = "The new one.";
    vec![
        step("the Sentinel fetches its brief", |w, engine, now| {
            !w.fetch(engine, &sentinel(&w.two), now).is_empty()
        }),
        step("the Sentinel reports, and stays", |w, engine, now| {
            let seat = sentinel(&w.two);
            // Tried again after a crash, its program may be stopped: then
            // the report was taken, as its one fact shows at the end.
            let Some((_, session)) = w.session_of(&seat) else {
                return true;
            };
            let waiting = Report::Waiting {
                on: WaitingOn::Seat { seat: uac() },
            };
            match engine.report(&session, waiting, now) {
                Ok(_) | Err(EngineError::NoSession { .. }) => true,
                Err(error) => panic!("the report was refused: {error}"),
            }
        }),
        step("mail for the Sentinel arrives", |w, engine, now| {
            let to = sentinel(&w.two);
            engine
                .post(&agent(&uac()), &to, Some(&w.two), ANSWERED, now)
                .expect("post");
            true
        }),
        step("a new session has the mail", |w, engine, now| {
            let briefs = w.fetch(engine, &sentinel(&w.two), now);
            let has =
                |brief: &maykr_engine::Brief| brief.mail.iter().any(|mail| mail.text == ANSWERED);
            briefs.iter().any(has)
        }),
        step("the Sentinel handles its mail", |w, engine, now| {
            ack_all(engine, &sentinel(&w.two), now);
            true
        }),
    ]
}

fn the_first_program_is_gone(ran: &Ran, what: &str) {
    let w = &ran.w;
    quiet_afterwards(ran, what);
    let started = w.mux.started();
    assert_eq!(started.len(), 2, "{what}: {started:?}");
    assert_eq!(w.mux.stopped(), started[..1], "{what}: the first, once");
    assert_eq!(w.mux.running().len(), 1, "{what}");
    let waiting = Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    };
    let seat = sentinel(&w.two);
    assert_eq!(w.facts(&w.two), [reported(&seat, waiting)], "{what}");
    assert!(w.ledger.state().ending.is_empty(), "{what}");
}

#[test]
fn a_crash_after_any_side_effect_loses_no_report_and_leaves_no_program_behind() {
    for pace in PACES {
        let ran = run(question_world(), &staying_flow(), pace, &[]);
        assert!(ran.effects >= 15, "{} side effects", ran.effects);
        the_first_program_is_gone(&ran, "no crash");
        for point in 1..=ran.effects {
            let ran = run(question_world(), &staying_flow(), pace, &[point]);
            let what = format!("pace {pace}, crash after side effect {point}");
            assert_eq!(ran.crashes, 1, "{what}");
            the_first_program_is_gone(&ran, &what);
        }
    }
}
