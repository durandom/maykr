//! The worktree of a seat goes when nobody needs it any more, later than a
//! person may want to look at it, never with work the remote does not have,
//! and wholly, wherever the daemon dies.

use maykr_core::{
    Actor, BeadId, BeadStore, CommitId, InboxKind, Report, SeatAddress, WorktreeError, Worktrees,
};
use maykr_engine::{Cleared, DiscardError, InboxItem, LANDED_KEPT, UNCLAIMED_KEPT, UNLANDED_KEPT};
use maykr_testkit::{Crash, FakeWorktrees};

use super::{World, commit, parsed, sentinel, summon, t, triton, uac, world};

/// A world whose Arena of the Sentinels has a clone with worktrees.
struct Arena {
    w: World,
    trees: FakeWorktrees,
}

fn arena() -> Arena {
    let w = world();
    let trees = FakeWorktrees::new().crashing(&w.crash);
    Arena { w, trees }
}

impl Arena {
    /// What the daemon does at a beat, as the API does it.
    fn beat(&self, second: u64) -> Option<Cleared> {
        let mut engine = self.w.engine();
        engine.pump(t(second)).expect("pump");
        engine.tick(t(second)).expect("tick");
        let due = engine.worktrees_due(t(second)).expect("due");
        let (arena, seat) = due.into_iter().next()?;
        assert_eq!(arena, triton());
        let mut trees = self.trees.clone();
        let cleared = engine.clear_worktree(&seat, &mut trees, t(second));
        Some(cleared.expect("cleared"))
    }

    /// The Sentinel of a bead commits in its worktree and publishes it.
    fn works(&self, bead: &BeadId) -> CommitId {
        let seat = sentinel(bead);
        let mut trees = self.trees.clone();
        trees.worktree(&seat).expect("a worktree");
        let head = self.trees.commit(&seat);
        trees.publish(&seat).expect("publish");
        head
    }

    /// What the Slayer is told of a worktree. A session of the scene that
    /// fetches no brief is told of as well, and is not what is asked here.
    fn told(&self) -> Vec<(BeadId, InboxKind)> {
        let items = self.w.engine().inbox_slayer().expect("the Inbox");
        let about_it = items.into_iter().filter_map(|item| match item {
            InboxItem::Note { bead, kind, text } => {
                text.starts_with("The worktree of").then_some((bead, kind))
            }
            InboxItem::Decision { .. } => None,
        });
        about_it.collect()
    }

    /// The work of the first task landed at second 6 and the bead closed;
    /// its worktree is still there.
    fn landed(&self) -> SeatAddress {
        self.works(&self.w.one);
        self.w.judged(&self.w.one, "s-1", &commit('1'));
        self.w
            .land(&Actor::Slayer, &self.w.one, t(6))
            .expect("landing");
        assert!(self.w.is_closed(&self.w.one));
        sentinel(&self.w.one)
    }

    fn there(&self, seat: &SeatAddress) -> bool {
        self.trees.there().contains(seat)
    }
}

const LANDED: u64 = LANDED_KEPT.as_secs();
const UNLANDED: u64 = UNLANDED_KEPT.as_secs();
const UNCLAIMED: u64 = UNCLAIMED_KEPT.as_secs();
const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

#[test]
fn the_worktree_of_work_that_landed_is_kept_for_an_hour_and_then_goes() {
    let a = arena();
    let seat = a.landed();
    assert_eq!(a.beat(10), None);

    assert_eq!(a.beat(10 + HOUR - 1), None);
    assert!(a.there(&seat));
    assert_eq!(a.beat(10 + HOUR), Some(Cleared::Removed));

    assert!(!a.there(&seat));
    assert!(a.w.ledger.state().worktrees.is_empty());
    assert_eq!(a.beat(11 + HOUR), None);
}

#[test]
fn a_worktree_is_kept_as_long_as_its_seat_owns_an_open_bead() {
    let a = arena();
    a.works(&a.w.one);
    a.w.judged(&a.w.one, "s-1", &commit('1'));
    let gave_up = Report::GaveUp {
        reason: "It cannot be done.".to_owned(),
    };
    super::closing::woken_again(&a.w, &a.w.one, "s-2", gave_up, 10);
    let seat = sentinel(&a.w.one);

    // Given up, and open: the seat is still its owner and may be woken.
    for second in [20, UNLANDED + 100, 3 * UNLANDED] {
        assert_eq!(a.beat(second), None);
    }
    assert!(a.there(&seat));

    // The Slayer closes it: nobody goes on. A week for a look.
    let closed = 3 * UNLANDED + 10;
    a.w.store()
        .close(&Actor::Slayer, &a.w.one, t(closed))
        .unwrap();
    // The session its unread mail had woken goes with the bead.
    a.w.exit(&seat);
    assert_eq!(a.beat(closed), None);
    assert_eq!(a.beat(closed + LANDED), None, "it did not land");
    assert_eq!(UNLANDED, 7 * DAY);
    assert_eq!(a.beat(closed + UNLANDED - 1), None);
    assert_eq!(a.beat(closed + UNLANDED), Some(Cleared::Removed));
    assert!(!a.there(&seat));
}

#[test]
fn the_worktree_of_a_session_that_never_claimed_goes_after_an_hour() {
    let a = arena();
    a.w.assign(&a.w.one);
    a.beat(1);
    let seat = sentinel(&a.w.one);
    a.trees.clone().worktree(&seat).unwrap();
    // It runs: nothing is counted yet.
    a.w.store().close(&Actor::Slayer, &a.w.one, t(2)).unwrap();
    assert_eq!(a.beat(3), None);
    assert_eq!(a.w.ledger.state().worktrees[&seat].until, None);
    // The session is refused its brief, and ends.
    let (id, session) = a.w.session_of(&seat).unwrap();
    assert!(a.w.engine().brief(&id, &session, t(4)).is_err());
    a.w.exit(&seat);

    assert_eq!(a.beat(5), None);
    assert_eq!(a.beat(5 + UNCLAIMED - 1), None);
    assert_eq!(a.beat(5 + UNCLAIMED), Some(Cleared::Removed));
    assert!(!a.there(&seat));
}

#[test]
fn a_seat_that_is_woken_again_keeps_its_worktree_and_the_time_starts_anew() {
    let a = arena();
    let seat = a.landed();
    a.beat(10);
    a.w.store()
        .comment(&Actor::Slayer, &a.w.one, Some(&seat), "Look again.", t(11))
        .unwrap();
    let id = summon(a.w.last_change(), "r4-comment", &seat);
    a.beat(12);
    let (_, session) = a.w.session_of(&seat).expect("it is woken");

    // It runs when the time of the first note is over.
    assert_eq!(a.beat(20 + LANDED), None);
    assert!(a.there(&seat));

    let end = 30 + LANDED;
    let _ = a.w.engine().brief(&id, &session, t(end));
    a.w.exit(&seat);
    assert_eq!(a.beat(end + 1), None);
    assert_eq!(a.beat(end + 2 * LANDED), Some(Cleared::Removed));
}

#[test]
fn a_worktree_with_unpublished_work_is_never_removed_and_the_slayer_is_told_once() {
    let a = arena();
    let seat = a.landed();
    a.trees.edit(&seat);
    a.beat(10);

    let why = WorktreeError::NotPublished { seat: seat.clone() };
    let notices = || a.told();
    // Tried when its time is over, and once a day from then on.
    let tried = |day: u64| 10 + LANDED + (day - 1) * DAY;
    for day in 1..=5 {
        let cleared = a.beat(tried(day));
        assert_eq!(cleared, Some(Cleared::Kept { why: why.clone() }));
        // It is not tried again at every beat.
        assert_eq!(a.beat(tried(day) + 1), None);
        assert!(a.there(&seat));
        if day == 1 {
            assert_eq!(notices(), [(a.w.one.clone(), InboxKind::Notice)]);
            // The Slayer has read it.
            let mut engine = a.w.engine();
            engine
                .dismiss(&a.w.one, &Actor::Slayer, t(12 + LANDED))
                .unwrap();
        }
        assert_eq!(notices(), [], "told again on day {day}");
    }
    // What was in it is taken care of: the next try removes it.
    a.trees.settle(&seat);
    assert_eq!(a.beat(tried(6)), Some(Cleared::Removed));
}

#[test]
fn a_clone_that_does_not_answer_is_asked_again_and_nobody_is_told() {
    let a = arena();
    let seat = a.landed();
    a.beat(10);
    a.trees.make_unavailable();

    let due = 10 + LANDED;
    let cleared = a.beat(due);
    let unavailable = |why: &WorktreeError| matches!(why, WorktreeError::Unavailable { .. });
    assert!(
        matches!(&cleared, Some(Cleared::Kept { why }) if unavailable(why)),
        "{cleared:?}"
    );
    assert_eq!(a.beat(due + 1), None);
    assert!(a.there(&seat));
    assert_eq!(a.told(), []);

    a.trees.make_available();
    assert_eq!(a.beat(due + 600), Some(Cleared::Removed));
}

#[test]
fn an_arena_that_cannot_be_asked_loses_no_worktree() {
    let a = arena();
    let seat = a.landed();
    a.beat(10);
    a.w.mux.make_unreachable(&triton());

    // Nobody can say whether a session runs in it.
    assert_eq!(a.beat(10 + 2 * LANDED), Some(Cleared::NotDue));

    assert!(a.there(&seat));
    a.w.mux.make_reachable(&triton());
    assert_eq!(a.beat(11 + 2 * LANDED), Some(Cleared::Removed));
}

#[test]
fn an_owner_that_came_back_is_seen_right_before_the_removal() {
    let a = arena();
    let seat = a.landed();
    a.beat(10);
    // The bead is opened and claimed again behind the back of the tick.
    let mut store = a.w.store();
    store.reopen(&Actor::Slayer, &a.w.one, t(11)).unwrap();
    let lease = t(10 * LANDED);
    store
        .claim(&Actor::Daemon, &a.w.one, &seat, lease, t(11))
        .unwrap();

    let mut trees = a.trees.clone();
    let mut engine = a.w.engine();
    let cleared = engine.clear_worktree(&seat, &mut trees, t(10 + LANDED));

    assert_eq!(cleared, Ok(Cleared::NotDue));
    assert!(a.there(&seat));
}

#[test]
fn a_seat_of_the_project_keeps_its_worktree() {
    let a = arena();
    a.w.coordinating("s-1");
    a.trees.clone().worktree(&uac()).unwrap();
    a.w.engine()
        .report(&parsed("s-1"), Report::Done { head: None }, t(3))
        .unwrap();
    a.w.exit(&uac());

    for second in [4, 10 * UNLANDED] {
        assert_eq!(a.beat(second), None);
    }
    assert!(a.there(&uac()));
    assert!(a.w.ledger.state().worktrees.is_empty());
}

#[test]
fn a_kill_at_any_point_leaves_no_worktree_that_a_later_beat_does_not_remove() {
    // From the start of the session on: the note is there before the
    // worktree is.
    let through = |point: Option<u64>| {
        let a = arena();
        let seat = sentinel(&a.w.one);
        let from = a.w.crash.effects();
        if let Some(point) = point {
            a.w.crash.after(point);
        }
        let mut crashes = 0;
        let mut second = 0;
        let mut beat = |by: u64| {
            second += by;
            crashes += u32::from(Crash::catch(|| a.beat(second)).is_err());
            // The launcher makes the worktree at the start of a session.
            if a.w.mux.running().iter().any(|(_, id)| *id.seat() == seat) && !a.there(&seat) {
                let made = a.w.crash.outside(|| a.trees.clone().worktree(&seat));
                made.expect("a worktree");
            }
            second
        };
        a.w.crash.outside(|| a.w.assign(&a.w.one));
        beat(1);
        beat(1);
        beat(100);
        let now = beat(1);
        a.w.crash.outside(|| {
            let (_, session) = a.w.session_of(&seat).expect("a session");
            let mut engine = a.w.engine();
            a.w.fetch(&mut engine, &seat, t(now));
            let done = Report::Done { head: None };
            engine.report(&session, done, t(now)).expect("the report");
        });
        // The program ends, the worktree is retired, and goes.
        for by in [10, 10, 10, UNLANDED, 1, 1, UNLANDED, 1] {
            beat(by);
        }
        let what = format!("killed after {point:?}");
        assert!(!a.there(&seat), "{what}: it is still there");
        assert!(a.w.ledger.state().worktrees.is_empty(), "{what}");
        assert_eq!(a.told(), [], "{what}");
        a.w.crash.disarm();
        (a.w.crash.effects() - from, crashes)
    };
    let (effects, _) = through(None);
    assert!(effects >= 8, "{effects} side effects");
    for point in 1..=effects {
        assert_eq!(through(Some(point)).1, 1, "after {point}");
    }
}

impl Arena {
    /// What the Slayer is shown of a worktree, by its token.
    fn shown(&self, seat: &SeatAddress) -> String {
        let held = self.trees.unpublished(seat).expect("a worktree");
        held.token(seat)
    }

    fn discard(&self, seat: &SeatAddress, token: &str) -> Result<(), DiscardError> {
        let mut trees = self.trees.clone();
        self.w.engine().discard_worktree(seat, token, &mut trees)
    }
}

#[test]
fn unpublished_work_goes_by_a_word_of_the_slayer_who_saw_what_is_lost() {
    let a = arena();
    let seat = a.landed();
    let lost = a.trees.commit(&seat);
    a.trees.edit(&seat);
    a.beat(10);
    a.beat(10 + LANDED);
    let held = a.trees.unpublished(&seat).unwrap();
    assert_eq!(held.commits.len(), 1);
    assert_eq!((&held.commits[0].id, held.changes.len()), (&lost, 1));

    assert_eq!(a.discard(&seat, &held.token(&seat)), Ok(()));

    assert!(!a.there(&seat));
    assert!(a.w.ledger.state().worktrees.is_empty());
    assert_eq!(a.beat(10 + 9 * LANDED), None);
    let gone = a.discard(&seat, &held.token(&seat));
    let seat = seat.clone();
    let none = WorktreeError::NoWorktree { seat };
    assert_eq!(gone, Err(DiscardError::Worktree(none)));
}

#[test]
fn nothing_is_discarded_that_was_not_shown() {
    let a = arena();
    let seat = a.landed();
    a.trees.commit(&seat);
    a.beat(10);
    let shown = a.shown(&seat);
    let stale = Err(DiscardError::Stale { seat: seat.clone() });
    assert_eq!(a.discard(&seat, "0000000000000000"), stale);
    assert_eq!(a.discard(&seat, ""), stale);

    // One commit more than the Slayer saw.
    a.trees.commit(&seat);
    assert_eq!(a.discard(&seat, &shown), stale);
    let shown = a.shown(&seat);
    a.trees.edit(&seat);
    assert_eq!(a.discard(&seat, &shown), stale);
    assert!(a.there(&seat));
}

#[test]
fn a_worktree_somebody_may_need_is_discarded_by_no_word() {
    // Its session runs.
    let a = arena();
    let seat = sentinel(&a.w.one);
    a.trees.clone().worktree(&seat).unwrap();
    a.w.at_work(&a.w.one, "s-1");
    let in_use = Err(DiscardError::InUse { seat: seat.clone() });
    assert_eq!(a.discard(&seat, &a.shown(&seat)), in_use);

    // It ended, and the seat owns its bead, which is open.
    a.works(&a.w.one);
    let a = arena();
    a.works(&a.w.one);
    a.w.judged(&a.w.one, "s-1", &commit('1'));
    a.beat(20);
    let owned = Err(DiscardError::Owned { seat: seat.clone() });
    assert_eq!(a.discard(&seat, &a.shown(&seat)), owned);
    // The seat of the Project has its work for as long as there is one.
    let a = arena();
    a.trees.clone().worktree(&uac()).unwrap();
    let owned = Err(DiscardError::Owned { seat: uac() });
    assert_eq!(a.discard(&uac(), &a.shown(&uac())), owned);

    // Nobody can say whether a session runs in it.
    let a = arena();
    let seat = a.landed();
    a.beat(10);
    a.w.mux.make_unreachable(&triton());
    let unknown = Err(DiscardError::Unknown { seat: seat.clone() });
    assert_eq!(a.discard(&seat, &a.shown(&seat)), unknown);
    assert!(a.there(&seat));
}
