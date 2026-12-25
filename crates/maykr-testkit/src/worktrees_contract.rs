//! The contract of the Worktrees facade (`maykr_core::Worktrees`): what every
//! clone with worktrees must do, the in-memory fake and a real adapter
//! alike.
//!
//! ```text
//! maykr_testkit::worktrees_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A clone answers by what its repository and its remote hold, and a
//! session works in a worktree past the facade. So the cases run on a bench
//! (`WorktreesBench`) that can commit as a session would and move the main
//! line on the remote. The expression is called once per case and must give
//! a new bench: a clone that is in step with its remote and has no worktree.

use std::path::PathBuf;

use maykr_core::{CommitId, SeatAddress, Worktree, WorktreeError, Worktrees};

/// What the contract needs besides the clone itself.
pub trait WorktreesBench {
    fn worktrees(&mut self) -> &mut dyn Worktrees;

    /// A seat of the Project.
    fn seat(&self) -> SeatAddress;

    /// Another seat of the Project.
    fn other_seat(&self) -> SeatAddress;

    /// The main checkout of the clone, when it has one.
    fn main_checkout(&self) -> Option<PathBuf>;

    /// The session of a seat commits a change in its worktree. Gives the
    /// commit.
    fn commit(&mut self, seat: &SeatAddress) -> CommitId;

    /// The session of a seat leaves a change in its worktree that it does
    /// not commit.
    fn edit(&mut self, seat: &SeatAddress);

    /// Moves the main line on the remote, as when somebody lands. Gives the
    /// new tip.
    fn advance(&mut self) -> CommitId;

    /// From now on the remote cannot be reached.
    fn cut_off(&mut self);

    /// A removal of the worktree of a seat was begun, with everything in it
    /// published, and the daemon was killed in the middle of it: some of
    /// its files are gone.
    fn half_remove(&mut self, seat: &SeatAddress);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn WorktreesBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Worktrees contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box.
        ///
        /// A second argument, `unless <expression>`, is for an adapter whose
        /// tool is not installed everywhere. The expression is called
        /// without arguments before each case; when it gives a reason, the
        /// case is not run and says so.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! worktrees_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::worktrees_contract!(#[$mark] $make, unless || None::<String>);
            };
            (#[$mark:meta] $make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            $crate::not_run(&reason);
                            return;
                        }
                        $crate::worktrees_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::worktrees_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::worktrees_contract!(#[cfg(test)] $make, unless $skip);
            };
        }
    };
}

cases![
    every_seat_gets_a_worktree_of_its_own_and_none_is_the_main_checkout,
    the_worktree_of_a_seat_is_the_same_one_again_with_the_work_in_it,
    a_new_worktree_starts_at_the_base_as_last_synced,
    sync_changes_no_worktree,
    ahead_lists_the_commits_of_the_seat_oldest_first,
    publish_puts_the_branch_on_the_remote_and_gives_its_head,
    a_change_that_is_not_committed_is_not_published,
    a_seat_without_a_worktree_has_nothing_to_publish,
    remove_takes_the_worktree_away_and_is_safe_to_repeat,
    a_worktree_with_work_that_is_not_published_is_not_removed,
    unpublished_lists_what_only_the_worktree_has,
    discard_removes_whatever_is_in_the_worktree,
    a_published_branch_is_where_a_new_worktree_of_the_seat_goes_on,
    a_remote_that_cannot_be_reached_stops_sync_and_publish_and_no_worktree,
    a_removal_that_was_cut_off_is_finished_by_the_next_one,
    a_worktree_asked_for_after_a_removal_was_cut_off_is_a_whole_one,
];

/// Runs one case of the contract on a new bench. Panics when the clone
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn WorktreesBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Worktrees contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

fn worktree(bench: &mut dyn WorktreesBench, seat: &SeatAddress) -> Worktree {
    let made = bench.worktrees().worktree(seat);
    made.unwrap_or_else(|error| panic!("the worktree of {seat}: {error}"))
}

fn ahead(bench: &mut dyn WorktreesBench, seat: &SeatAddress) -> Vec<CommitId> {
    let ahead = bench.worktrees().ahead(seat);
    ahead.unwrap_or_else(|error| panic!("what {seat} is ahead by: {error}"))
}

fn published(bench: &mut dyn WorktreesBench, seat: &SeatAddress) -> Option<CommitId> {
    let head = bench.worktrees().published(seat);
    head.unwrap_or_else(|error| panic!("the published head of {seat}: {error}"))
}

fn no_worktree(seat: &SeatAddress) -> WorktreeError {
    WorktreeError::NoWorktree { seat: seat.clone() }
}

fn not_published(seat: &SeatAddress) -> WorktreeError {
    WorktreeError::NotPublished { seat: seat.clone() }
}

// The cases.

fn every_seat_gets_a_worktree_of_its_own_and_none_is_the_main_checkout(
    bench: &mut dyn WorktreesBench,
) {
    let (seat, other) = (bench.seat(), bench.other_seat());

    let (one, two) = (worktree(bench, &seat), worktree(bench, &other));

    assert_ne!(one.path, two.path);
    assert_ne!(one.branch, two.branch);
    assert_eq!(one.head, two.head, "both start at the base");
    assert!(!one.path.starts_with(&two.path) && !two.path.starts_with(&one.path));
    if let Some(main) = bench.main_checkout() {
        for tree in [&one, &two] {
            assert!(
                !tree.path.starts_with(&main),
                "{:?} lies in the main checkout {main:?}",
                tree.path
            );
        }
    }
}

fn the_worktree_of_a_seat_is_the_same_one_again_with_the_work_in_it(
    bench: &mut dyn WorktreesBench,
) {
    let seat = bench.seat();
    let first = worktree(bench, &seat);
    let commit = bench.commit(&seat);
    assert_ne!(commit, first.head);
    bench.edit(&seat);

    let again = worktree(bench, &seat);

    assert_eq!(again.path, first.path);
    assert_eq!(again.branch, first.branch);
    assert_eq!(again.head, commit, "it stands where the session left it");
    // The change that was not committed is still there: it cannot go.
    assert_eq!(
        bench.worktrees().remove(&seat),
        Err(not_published(&seat)),
        "the change that was not committed is still in it"
    );
}

fn a_new_worktree_starts_at_the_base_as_last_synced(bench: &mut dyn WorktreesBench) {
    let (seat, other) = (bench.seat(), bench.other_seat());
    let start = worktree(bench, &seat).head;
    let moved = bench.advance();
    assert_ne!(moved, start);

    // The remote is not asked: the clone has not seen the new tip.
    assert_eq!(worktree(bench, &other).head, start);
    bench.worktrees().remove(&other).expect("nothing is in it");

    bench.worktrees().sync().expect("sync");

    assert_eq!(worktree(bench, &other).head, moved);
}

fn sync_changes_no_worktree(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    let commit = bench.commit(&seat);
    bench.advance();

    bench.worktrees().sync().expect("sync");
    bench.worktrees().sync().expect("sync again");

    assert_eq!(worktree(bench, &seat).head, commit);
    assert_eq!(ahead(bench, &seat), [commit]);
}

fn ahead_lists_the_commits_of_the_seat_oldest_first(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    assert_eq!(ahead(bench, &seat), []);

    let first = bench.commit(&seat);
    let second = bench.commit(&seat);

    assert_eq!(ahead(bench, &seat), [first.clone(), second.clone()]);
    // Publishing lands nothing: they are still ahead of the base.
    bench.worktrees().publish(&seat).expect("publish");
    assert_eq!(ahead(bench, &seat), [first, second]);
    // And a seat without a worktree is ahead by nothing it could name.
    let other = bench.other_seat();
    assert_eq!(bench.worktrees().ahead(&other), Err(no_worktree(&other)));
}

fn publish_puts_the_branch_on_the_remote_and_gives_its_head(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    assert_eq!(published(bench, &seat), None);
    bench.commit(&seat);
    let head = bench.commit(&seat);
    assert_eq!(published(bench, &seat), None, "a commit is not published");

    assert_eq!(bench.worktrees().publish(&seat), Ok(head.clone()));

    assert_eq!(published(bench, &seat), Some(head.clone()));
    // Again, and after more work: the branch goes on.
    assert_eq!(bench.worktrees().publish(&seat), Ok(head));
    let next = bench.commit(&seat);
    assert_eq!(bench.worktrees().publish(&seat), Ok(next.clone()));
    assert_eq!(published(bench, &seat), Some(next.clone()));
    // What the remote has is what a sync finds.
    bench.worktrees().sync().expect("sync");
    assert_eq!(published(bench, &seat), Some(next));
    // The other seat published nothing.
    let other = bench.other_seat();
    assert_eq!(published(bench, &other), None);
}

fn a_change_that_is_not_committed_is_not_published(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    let head = bench.commit(&seat);
    bench.edit(&seat);

    assert_eq!(bench.worktrees().publish(&seat), Ok(head.clone()));

    assert_eq!(published(bench, &seat), Some(head));
    assert_eq!(bench.worktrees().remove(&seat), Err(not_published(&seat)));
}

fn a_seat_without_a_worktree_has_nothing_to_publish(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();

    assert_eq!(bench.worktrees().publish(&seat), Err(no_worktree(&seat)));
    assert_eq!(published(bench, &seat), None);
}

fn remove_takes_the_worktree_away_and_is_safe_to_repeat(bench: &mut dyn WorktreesBench) {
    let (seat, other) = (bench.seat(), bench.other_seat());
    // A seat that never had one has nothing to remove.
    assert_eq!(bench.worktrees().remove(&seat), Ok(()));
    worktree(bench, &seat);
    let kept = worktree(bench, &other);

    for _ in 0..2 {
        assert_eq!(bench.worktrees().remove(&seat), Ok(()));
    }

    assert_eq!(bench.worktrees().publish(&seat), Err(no_worktree(&seat)));
    assert_eq!(bench.worktrees().ahead(&seat), Err(no_worktree(&seat)));
    // The other seat's is as it was.
    assert_eq!(worktree(bench, &other), kept);
}

fn a_worktree_with_work_that_is_not_published_is_not_removed(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    let made = worktree(bench, &seat);
    let commit = bench.commit(&seat);

    for _ in 0..2 {
        assert_eq!(bench.worktrees().remove(&seat), Err(not_published(&seat)));
    }
    assert_eq!(worktree(bench, &seat).path, made.path);
    assert_eq!(ahead(bench, &seat), [commit]);

    // Published, nothing is lost by it.
    bench.worktrees().publish(&seat).expect("publish");
    assert_eq!(bench.worktrees().remove(&seat), Ok(()));
    assert_eq!(bench.worktrees().publish(&seat), Err(no_worktree(&seat)));
}

fn unpublished_lists_what_only_the_worktree_has(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    assert_eq!(
        bench.worktrees().unpublished(&seat),
        Err(no_worktree(&seat))
    );
    let tree = worktree(bench, &seat);
    let look = |bench: &mut dyn WorktreesBench| {
        let found = bench.worktrees().unpublished(&seat);
        found.expect("the clone can be asked")
    };
    let nothing = look(bench);
    assert!(nothing.is_nothing(), "{nothing:?}");
    assert_eq!((&nothing.path, &nothing.head), (&tree.path, &tree.head));

    // What was published is not lost, what came after it is.
    bench.commit(&seat);
    bench.worktrees().publish(&seat).expect("publish");
    assert!(look(bench).is_nothing());
    let (first, second) = (bench.commit(&seat), bench.commit(&seat));
    let two = look(bench);
    let ids: Vec<&CommitId> = two.commits.iter().map(|commit| &commit.id).collect();
    assert_eq!(ids, [&first, &second]);
    assert!(two.commits.iter().all(|commit| !commit.subject.is_empty()));
    assert!(two.changes.is_empty());

    bench.edit(&seat);
    let all = look(bench);
    assert_eq!((all.commits.len(), all.changes.len()), (2, 1));
    assert_eq!(all.head, second);
    // Another list is another token, and so is the same list of another
    // seat.
    assert_ne!(all.token(&seat), two.token(&seat));
    assert_ne!(all.token(&seat), all.token(&bench.other_seat()));
    assert_eq!(all.token(&seat), look(bench).token(&seat));
}

fn discard_removes_whatever_is_in_the_worktree(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    let start = worktree(bench, &seat).head;
    bench.commit(&seat);
    bench.edit(&seat);

    for _ in 0..2 {
        assert_eq!(bench.worktrees().discard(&seat), Ok(()));
    }

    assert_eq!(bench.worktrees().publish(&seat), Err(no_worktree(&seat)));
    // The commit is gone with the branch: a new worktree starts over.
    let again = worktree(bench, &seat);
    assert_eq!(again.head, start);
    assert_eq!(ahead(bench, &seat), []);
}

fn a_published_branch_is_where_a_new_worktree_of_the_seat_goes_on(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    let first = worktree(bench, &seat);
    let commit = bench.commit(&seat);
    bench.worktrees().publish(&seat).expect("publish");
    bench.worktrees().remove(&seat).expect("it is published");
    // The base moves on meanwhile.
    bench.advance();
    bench.worktrees().sync().expect("sync");

    let again = worktree(bench, &seat);

    assert_eq!(again.branch, first.branch);
    assert_eq!(
        again.head, commit,
        "the work goes on where it was published"
    );
    assert_eq!(ahead(bench, &seat), [commit]);
    // Even what was discarded here is still on the remote.
    bench.worktrees().discard(&seat).expect("discard");
    assert_eq!(worktree(bench, &seat).head, again.head);
}

fn a_remote_that_cannot_be_reached_stops_sync_and_publish_and_no_worktree(
    bench: &mut dyn WorktreesBench,
) {
    let (seat, other) = (bench.seat(), bench.other_seat());
    let made = worktree(bench, &seat);
    let commit = bench.commit(&seat);

    bench.cut_off();

    let unavailable = |error: &WorktreeError| matches!(error, WorktreeError::Unavailable { .. });
    let synced = bench.worktrees().sync();
    assert!(synced.as_ref().is_err_and(unavailable), "{synced:?}");
    let pushed = bench.worktrees().publish(&seat);
    assert!(pushed.as_ref().is_err_and(unavailable), "{pushed:?}");
    assert_eq!(published(bench, &seat), None, "nothing was published");
    // The clone goes on by itself: the worktree is there, and a new one is
    // made from what was last synced.
    let again = worktree(bench, &seat);
    assert_eq!((again.path, again.head), (made.path, commit));
    assert_eq!(worktree(bench, &other).head, made.head);
}

fn a_removal_that_was_cut_off_is_finished_by_the_next_one(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    let commit = bench.commit(&seat);
    bench.worktrees().publish(&seat).expect("publish");
    bench.half_remove(&seat);

    // Its missing files are no work that is lost.
    for _ in 0..2 {
        assert_eq!(bench.worktrees().remove(&seat), Ok(()));
    }

    assert_eq!(bench.worktrees().ahead(&seat), Err(no_worktree(&seat)));
    // Nothing of it stands in the way of a new one.
    assert_eq!(worktree(bench, &seat).head, commit);
    bench.edit(&seat);
    assert_eq!(bench.worktrees().remove(&seat), Err(not_published(&seat)));
}

fn a_worktree_asked_for_after_a_removal_was_cut_off_is_a_whole_one(bench: &mut dyn WorktreesBench) {
    let seat = bench.seat();
    worktree(bench, &seat);
    let commit = bench.commit(&seat);
    bench.worktrees().publish(&seat).expect("publish");
    bench.half_remove(&seat);

    assert_eq!(worktree(bench, &seat).head, commit);

    // Every file is there again: nothing in it counts as changed, and what
    // is done in it now counts as work.
    assert_eq!(ahead(bench, &seat), std::slice::from_ref(&commit));
    let next = bench.commit(&seat);
    assert_eq!(bench.worktrees().remove(&seat), Err(not_published(&seat)));
    assert_eq!(ahead(bench, &seat), [commit, next]);
}
