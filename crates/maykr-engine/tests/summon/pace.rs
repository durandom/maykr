//! A beat ends in time, and what it leaves is done by the next ones.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadId, BeadKind, BeadStore, BeadUpdate, ChangeKind, Mux, SessionEnd, SummonId,
};
use maykr_engine::{Cut, Pace, Pending, Step};

use super::{TestEngine, World, parsed, sentinel, t, triton, world};

/// The time of a job by a clock that moves on by `by` with every look at
/// it: with every piece of work.
fn pace(by: u64) -> Pace {
    let looked = Rc::new(Cell::new(0));
    Pace {
        elapsed: Rc::new(move || {
            looked.set(looked.get() + by);
            Duration::from_secs(looked.get())
        }),
        changes: Duration::from_secs(5),
        beat: Duration::from_secs(10),
    }
}

/// The daemon's beats: a new engine each time, told where the last stopped.
struct Beats<'w> {
    w: &'w World,
    by: u64,
    cut: Option<Cut>,
    now: u64,
}

impl<'w> Beats<'w> {
    fn new(w: &'w World, by: u64) -> Self {
        Self {
            w,
            by,
            cut: None,
            now: 10,
        }
    }

    fn engine(&mut self) -> TestEngine {
        self.w.engine().paced(pace(self.by), self.cut.take())
    }

    /// One beat; gives the summons its tick looked after.
    fn beat(&mut self) -> Vec<(SummonId, Step)> {
        let now = t(self.now);
        self.now += 1;
        let mut engine = self.engine();
        engine.pump(now).expect("pump");
        let ticked = engine.tick(now).expect("tick");
        self.cut = engine.cut().cloned();
        ticked.summons
    }
}

/// So many tasks, each assigned to its Sentinel.
fn assigned(w: &World, tasks: usize) -> Vec<SummonId> {
    let one = |n| {
        w.add(
            maykr_core::BeadKind::Task,
            &format!("Task {n}"),
            Some(&w.mission),
        )
    };
    let beads: Vec<_> = (0..tasks).map(one).collect();
    // The assignments alone are news.
    w.catch_up();
    beads.iter().map(|bead| w.assign(bead)).collect()
}

#[test]
fn a_beat_whose_time_is_over_begins_nothing_more_and_the_next_ones_do_the_rest() {
    let mut w = world();
    w.config.cap = 20;
    let summons = assigned(&w, 8);
    // Every look finds the time over: a beat does the least there is.
    let mut beats = Beats::new(&w, 100);
    let mut most = 0;
    for _ in 0..60 {
        let before = w.mux.started().len();
        beats.beat();
        most = most.max(w.mux.started().len() - before);
        if w.mux.started().len() == summons.len() && beats.cut.is_none() {
            break;
        }
    }
    let started: BTreeSet<SummonId> = w.mux.started().into_iter().map(|(_, id)| id).collect();
    assert_eq!(started, summons.iter().cloned().collect());
    assert_eq!(
        w.mux.started().len(),
        summons.len(),
        "one was started twice"
    );
    assert!(most <= 2, "{most} starts in one beat that had no time");
    // With all the time there is, one beat does it all.
    let mut w = world();
    w.config.cap = 20;
    let summons = assigned(&w, 8);
    let mut beats = Beats::new(&w, 0);
    beats.beat();
    assert_eq!(w.mux.started().len(), summons.len());
    assert_eq!(beats.cut, None);
}

#[test]
fn the_pump_leaves_the_changes_it_has_no_time_for_and_the_tick_its_time() {
    let mut w = world();
    w.config.cap = 20;
    assigned(&w, 8);
    let last = w.last_change();
    let mut engine = w.engine().paced(pace(1), None);
    let pumped = engine.pump(t(1)).expect("pump");
    assert!(pumped.cursor < last, "it read on when its time was over");
    assert!(engine.cut().is_some());
    // The tick after it still does what it is there for.
    let ticked = engine.tick(t(1)).expect("tick");
    assert!(
        !ticked.summons.is_empty(),
        "nothing: {:?} {ticked:?} {pumped:?}",
        engine.cut()
    );
}

/// However much stays open, everything is looked after in turn: here a
/// crash of the seat that comes last, behind more open summons than a beat
/// has time for.
#[test]
fn what_stays_open_does_not_keep_a_tick_from_what_comes_after_it() {
    let mut w = world();
    w.config.cap = 20;
    let summons = assigned(&w, 6);
    w.engine().pump(t(1)).expect("pump");
    // Three work, three were started and never came for their brief.
    for (n, id) in summons.iter().enumerate().skip(3) {
        let session = parsed(&format!("session-{n}"));
        w.engine().brief(id, &session, t(2)).expect("brief");
    }
    let last = summons.last().expect("a summon");
    w.mux.end(&triton(), last);

    let mut beats = Beats::new(&w, 100);
    let mut seen = BTreeSet::new();
    for _ in 0..40 {
        seen.extend(beats.beat().into_iter().map(|(id, _)| id));
    }
    let open: BTreeSet<SummonId> = summons[..3].iter().cloned().collect();
    assert!(seen.is_superset(&open), "only {seen:?} were looked after");
    let seat = last.seat().clone();
    assert_eq!(seat, sentinel(seat.bead.as_ref().unwrap()));
    let end = SessionEnd::Crashed;
    let crashed = ChangeKind::SessionEnded { seat, end };
    let changes = maykr_core::BeadStore::changes_since(&w.store, maykr_core::ChangeSeq(0)).unwrap();
    assert_eq!(changes.iter().filter(|c| c.what == crashed).count(), 1);
}

#[test]
fn an_arena_that_is_lost_before_a_start_uses_no_start_up() {
    let w = world();
    let id = w.assign(&w.one);
    w.mux.starts_nothing(&triton(), true);
    w.engine().pump(t(1)).expect("pump");
    // More often than a session is started for one summon.
    for second in 2..10 {
        let ticked = w.engine().tick(t(second)).expect("tick");
        let [(of, Step::Unknown { reason })] = &ticked.summons[..] else {
            panic!("{ticked:?}");
        };
        assert_eq!(*of, id);
        assert!(reason.contains("cannot be reached"), "{reason}");
        assert_eq!(ticked.stalled, []);
    }
    w.mux.starts_nothing(&triton(), false);
    let ticked = w.engine().tick(t(20)).expect("tick");
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert!(w.mux.state(&triton(), &id) == maykr_core::SessionState::Running);
    // A start that was made still counts.
    for second in [21, 22] {
        w.mux.end(&triton(), &id);
        w.engine().tick(t(second)).expect("tick");
    }
    w.mux.end(&triton(), &id);
    let ticked = w.engine().tick(t(23)).expect("tick");
    let spent = Step::Pending(Pending::StartsSpent { starts: 3 });
    assert_eq!(ticked.summons, [(id, spent)]);
}

// What the pump reads in parts is one thing all the same.

/// How often it was recorded on a bead that it waits for nothing any more,
/// after beats that each had time for the least there is.
fn ready_after_short_beats(w: &World, bead: &BeadId) -> usize {
    let mut beats = Beats::new(w, 100);
    for _ in 0..40 {
        beats.beat();
    }
    let facts = w.facts(bead).into_iter();
    facts
        .filter(|what| *what == ChangeKind::BecameReady)
        .count()
}

#[test]
fn a_go_that_is_read_in_two_parts_starts_the_assigned_work_once() {
    let w = world();
    let epic = w.add(BeadKind::Epic, "One more part", None);
    let task = w.add(BeadKind::Task, "Its first task", Some(&epic));
    w.steer(Action::Go, &epic);
    // The Slayer words the epic anew, title and description: the go that is
    // given for the new text is two changes.
    let update = BeadUpdate::new()
        .title("Another part")
        .description("With the new API.");
    (w.store())
        .update(&Actor::Slayer, &epic, update, t(2))
        .unwrap();
    w.assign(&task);
    w.engine().pump(t(3)).expect("pump");
    w.engine().tick(t(3)).expect("tick");
    let before = w.changes_to(&epic).len();
    w.steer(Action::Go, &epic);
    assert_eq!(w.changes_to(&epic).len(), before + 2);

    assert_eq!(ready_after_short_beats(&w, &task), 1);
    let started = w.mux.started().into_iter();
    let seats: Vec<_> = started.map(|(_, id)| id.seat().clone()).collect();
    assert!(seats.contains(&sentinel(&task)), "{seats:?}");
}

#[test]
fn two_beads_that_close_and_are_read_apart_make_what_waited_for_both_ready_once() {
    let w = world();
    let third = w.add(BeadKind::Task, "Add the docs", Some(&w.mission));
    let mut store = w.store();
    for on in [&w.one, &w.two] {
        (store.add_dependency(&Actor::Slayer, &third, on, t(1))).unwrap();
    }
    w.assign(&third);
    w.engine().pump(t(2)).expect("pump");
    w.engine().tick(t(2)).expect("tick");
    for closed in [&w.one, &w.two] {
        store.close(&Actor::Slayer, closed, t(3)).unwrap();
    }

    assert_eq!(ready_after_short_beats(&w, &third), 1);
    let started = w.mux.started().into_iter();
    let seats: Vec<_> = started.map(|(_, id)| id.seat().clone()).collect();
    assert_eq!(seats, [sentinel(&third)]);
}

#[test]
fn two_beads_that_close_and_are_read_apart_each_make_ready_what_waited_for_them() {
    let w = world();
    let third = w.add(BeadKind::Task, "Add the docs", Some(&w.mission));
    let fourth = w.add(BeadKind::Task, "Add the examples", Some(&w.mission));
    let mut store = w.store();
    for (waits, on) in [(&third, &w.one), (&fourth, &w.two)] {
        (store.add_dependency(&Actor::Slayer, waits, on, t(1))).unwrap();
        w.assign(waits);
    }
    w.engine().pump(t(2)).expect("pump");
    w.engine().tick(t(2)).expect("tick");
    for closed in [&w.one, &w.two] {
        store.close(&Actor::Slayer, closed, t(3)).unwrap();
    }

    // The fact of the one is recorded when the other is read: it does not
    // stand for the fact of the other.
    assert_eq!(ready_after_short_beats(&w, &third), 1);
    assert_eq!(ready_after_short_beats(&w, &fourth), 1);
    let started = w.mux.started().into_iter();
    let seats: BTreeSet<_> = started.map(|(_, id)| id.seat().clone()).collect();
    assert_eq!(seats, BTreeSet::from([sentinel(&third), sentinel(&fourth)]));
}
