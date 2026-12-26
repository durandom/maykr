//! Old beads that are too many for one request are cut into pieces. Whatever
//! the cut, the store ends up with what one request would have made of it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use maykr_core::pieces::{Limits, TooLong, pieces, work};
use maykr_core::{
    Adopted, Bead, BeadFilter, BeadId, BeadKind, BeadStore, Link, OldBead, OldComment, Timestamp,
};
use maykr_testkit::FakeBeadStore;

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn id(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

fn old(name: &str) -> OldBead {
    OldBead::new(id(name), BeadKind::Task, format!("Old {name}"))
}

fn below(name: &str, parent: &str) -> OldBead {
    OldBead {
        parent: Some(id(parent)),
        ..old(name)
    }
}

fn after(name: &str, on: &[&str]) -> OldBead {
    OldBead {
        dependencies: on.iter().copied().map(id).collect(),
        ..old(name)
    }
}

/// Pieces of so much work; the length is in nobody's way.
fn at_most(work: Duration) -> Limits {
    Limits {
        work,
        length: usize::MAX,
        request: usize::MAX,
    }
}

/// One bead a piece, whatever it is.
fn single() -> Limits {
    at_most(Duration::ZERO)
}

fn cut(beads: &[OldBead], limits: Limits) -> Vec<Vec<OldBead>> {
    pieces(beads.to_vec(), limits, |_| 1).expect("pieces")
}

fn names(pieces: &[Vec<OldBead>]) -> Vec<Vec<&str>> {
    pieces
        .iter()
        .map(|piece| piece.iter().map(|bead| bead.id.as_str()).collect())
        .collect()
}

/// What a store holds after these requests, and what the answers said.
fn adopt(requests: &[Vec<OldBead>]) -> (BTreeMap<BeadId, Bead>, Adopted) {
    let mut store = FakeBeadStore::new();
    let mut all = Adopted::default();
    for beads in requests {
        let done = store.adopt(beads, T0).expect("an adoption");
        all.new.extend(done.new);
        all.there.extend(done.there);
        all.taken.extend(done.taken);
        all.dropped.extend(done.dropped);
    }
    all.new.sort();
    all.taken.sort();
    all.dropped
        .sort_by_key(|link| (link.from.clone(), link.to.clone()));
    let held = store.list(&BeadFilter::default()).expect("the beads");
    let held = held.into_iter().map(|mut bead| {
        // The number of a comment is its place in the journal.
        for comment in &mut bead.comments {
            comment.seq = maykr_core::ChangeSeq(0);
        }
        (bead.id.clone(), bead)
    });
    (held.collect(), all)
}

#[test]
fn what_fits_into_one_piece_stays_as_it_was_given() {
    let beads = [below("b", "c"), after("a", &["b"]), old("c")];
    let limits = at_most(Duration::from_secs(1));
    assert_eq!(cut(&beads, limits), [beads.to_vec()]);
    // No beads are one request too: it was asked for.
    assert_eq!(cut(&[], limits), [Vec::new()]);
}

#[test]
fn a_bead_comes_after_its_parent_and_after_what_it_waits_for() {
    let beads = [
        after("e", &["d", "x"]),
        below("d", "c"),
        below("c", "a"),
        after("b", &["a"]),
        old("a"),
    ];
    let cut = cut(&beads, single());
    assert_eq!(
        names(&cut),
        [vec!["a"], vec!["c"], vec!["d"], vec!["e"], vec!["b"]]
    );
    // The link to a bead the file does not have stays: the store names it.
    assert!(cut[3][0].dependencies.contains(&id("x")));
    let (_, done) = adopt(&cut);
    let gone = Link {
        from: id("e"),
        to: id("x"),
    };
    assert_eq!(done.dropped, [gone]);
}

#[test]
fn a_piece_is_cut_by_work_and_not_by_count() {
    let said = |n: u64| OldComment {
        at: T0,
        text: format!("{n}"),
    };
    let heavy = OldBead {
        comments: (0..100).map(said).collect(),
        ..after("b", &["a"])
    };
    // A bead, a link and a comment each count.
    assert!(work(&old("a")) > Duration::ZERO);
    assert!(work(&after("b", &["a"])) > work(&old("b")));
    assert_eq!(work(&after("b", &["a"])), work(&below("b", "a")));
    assert!(work(&heavy) > 10 * work(&old("a")));
    let beads = [old("a"), heavy.clone(), old("c"), old("d"), old("e")];
    let limits = at_most(3 * work(&old("a")));
    // One that is more than a whole piece goes alone.
    assert_eq!(
        names(&cut(&beads, limits)),
        [vec!["a"], vec!["b"], vec!["c", "d", "e"]]
    );
    let exactly = at_most(work(&old("a")) + work(&heavy));
    assert_eq!(names(&cut(&beads, exactly))[0], ["a", "b"]);
}

#[test]
fn a_piece_is_cut_by_length_too_and_a_bead_no_request_holds_is_named() {
    let limits = Limits {
        work: Duration::MAX,
        length: 10,
        request: 20,
    };
    let length = |bead: &OldBead| bead.title.len();
    let long = |name: &str, length: usize| OldBead {
        title: "x".repeat(length),
        ..old(name)
    };
    let beads = vec![long("a", 5), long("b", 5), long("c", 1), long("d", 20)];
    let cut = pieces(beads, limits, length).unwrap();
    assert_eq!(names(&cut), [vec!["a", "b"], vec!["c"], vec!["d"]]);

    let refused = pieces(vec![long("a", 5), long("b", 21)], limits, length);
    let expected = TooLong {
        bead: id("b"),
        length: 21,
    };
    assert_eq!(refused, Err(expected));
}

/// The one that closes the ring is the one a single request leaves out too.
#[test]
fn a_ring_loses_the_same_link_as_in_one_request_and_no_bead() {
    let rings: [&[OldBead]; 5] = [
        &[after("a", &["b"]), after("b", &["c"]), after("c", &["a"])],
        &[after("c", &["a"]), after("a", &["b"]), after("b", &["c"])],
        &[after("a", &["b"]), after("c", &["a"]), after("b", &["c"])],
        &[below("a", "b"), below("b", "c"), below("c", "a")],
        &[after("a", &["a"]), below("b", "b")],
    ];
    for ring in rings {
        let (whole, once) = adopt(&[ring.to_vec()]);
        assert!(!once.dropped.is_empty());
        for limits in [single(), at_most(2 * work(&ring[0]))] {
            let (held, done) = adopt(&cut(ring, limits));
            assert_eq!(held, whole, "{ring:?}");
            assert_eq!(done, once, "{ring:?}");
        }
    }
}

/// An epic that waits for what lies below it: no order can have both, and
/// what lies below stays there.
#[test]
fn a_parent_goes_before_a_dependency_that_makes_a_ring_with_it() {
    let beads = [
        after("epic", &["one", "two"]),
        below("one", "epic"),
        below("two", "epic"),
    ];
    let cut = cut(&beads, single());
    assert_eq!(names(&cut), [["epic"], ["one"], ["two"]]);
    let (held, done) = adopt(&cut);
    assert_eq!((held, done), adopt(&[beads.to_vec()]));
}

/// The second is the one whose id is taken, not one that is there already.
#[test]
fn two_old_beads_with_one_id_stay_together() {
    let second = OldBead {
        title: "Second".to_owned(),
        ..old("a")
    };
    let beads = [old("a"), old("b"), second, after("c", &["a"])];
    let cut = cut(&beads, single());
    assert_eq!(names(&cut), [vec!["a", "a"], vec!["b"], vec!["c"]]);
    let (held, done) = adopt(&cut);
    assert_eq!(done.taken, [id("a")]);
    assert_eq!((held, done), adopt(&[beads.to_vec()]));
}

/// The answers of a run that was stopped are lost. So the run that brings the
/// rest names every link that is not there, also one of a bead that came
/// before the stop: nothing else would ever say so.
#[test]
fn after_a_stop_the_next_run_names_the_links_that_were_lost_before_it() {
    let beads = [
        after("a", &["gone"]),
        below("b", "nowhere"),
        after("c", &["d"]),
        after("d", &["c"]),
        after("e", &["a"]),
        after("f", &["e", "deleted"]),
    ];
    let whole = adopt(&[beads.to_vec()]).1.dropped;
    assert_eq!(whole.len(), 4);
    let cut = cut(&beads, single());
    for stop in 0..=cut.len() {
        let mut store = FakeBeadStore::new();
        for piece in &cut[..stop] {
            store.adopt(piece, T0).unwrap();
        }
        let answers = cut.iter().map(|piece| store.adopt(piece, T0).unwrap());
        let mut said: Vec<Link> = answers.flat_map(|done| done.dropped).collect();
        said.sort_by_key(|link| (link.from.clone(), link.to.clone()));
        assert_eq!(said, whole, "stopped after {stop}");
    }

    // A link somebody took away here since then was made once.
    let mut store = FakeBeadStore::new();
    store.adopt(&beads, T0).unwrap();
    let (e, a) = (id("e"), id("a"));
    store
        .remove_dependency(&maykr_core::Actor::Slayer, &e, &a, T0)
        .unwrap();
    let mut said = store.adopt(&beads, T0).unwrap().dropped;
    said.sort_by_key(|link| (link.from.clone(), link.to.clone()));
    assert_eq!(said, whole);
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// What lies behind a bead, over parents and dependencies.
fn leads_to(beads: &[OldBead], from: &BeadId, to: &BeadId) -> bool {
    let links: BTreeMap<&BeadId, Vec<&BeadId>> = beads
        .iter()
        .map(|bead| {
            let links = bead.parent.iter().chain(&bead.dependencies);
            (&bead.id, links.collect())
        })
        .collect();
    let (mut seen, mut todo) = (BTreeSet::new(), vec![from]);
    while let Some(at) = todo.pop() {
        if at == to {
            return true;
        }
        if seen.insert(at) {
            todo.extend(links.get(at).into_iter().flatten());
        }
    }
    false
}

/// Many tangled stores, each cut in several ways. No bead and no parent is
/// lost, and a dependency only where the old store had a ring over both
/// sorts of links: there something has to give.
#[test]
fn however_tangled_the_links_nothing_is_lost_by_the_cut() {
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let (mut same, mut mixed) = (0, 0);
    for _ in 0..400 {
        let many = 2 + dice.below(14);
        let mut beads = Vec::new();
        for n in 0..many {
            let mut bead = old(&format!("n{n}"));
            // One more than there are: a link that leads out of the file.
            if dice.below(3) > 0 {
                bead.parent = Some(id(&format!("n{}", dice.below(many + 1))));
            }
            for _ in 0..dice.below(3) {
                let on = id(&format!("n{}", dice.below(many + 1)));
                bead.dependencies.insert(on);
            }
            beads.push(bead);
        }
        let (whole, once) = adopt(&[beads.clone()]);
        for most in [0, 7, 20] {
            let limits = at_most(Duration::from_millis(most));
            let cut = cut(&beads, limits);
            let sent: usize = cut.iter().map(Vec::len).sum();
            assert_eq!(sent, beads.len());
            let (held, done) = adopt(&cut);
            assert_eq!((&done.new, &done.there), (&once.new, &once.there));
            for (id, bead) in &whole {
                assert_eq!(held[id].parent, bead.parent, "{beads:?}");
            }
            if done.dropped == once.dropped {
                assert_eq!(held, whole);
                same += 1;
                continue;
            }
            mixed += 1;
            let more = done.dropped.iter().filter(|l| !once.dropped.contains(l));
            for link in more {
                assert!(leads_to(&beads, &link.to, &link.from), "{link:?} {beads:?}");
            }
        }
    }
    assert!(same > 600 && mixed > 20, "{same} the same, {mixed} mixed");
}

/// Ten thousand beads in one chain, the last one first: the worst there is
/// for an order.
#[test]
fn a_long_chain_is_cut_in_no_time() {
    let name = |n: u32| format!("n{n}");
    let many = 10_000;
    let mut beads: Vec<OldBead> = (1..many)
        .rev()
        .map(|n| after(&name(n), &[&name(n - 1)]))
        .collect();
    beads.push(old("n0"));
    let begun = Instant::now();
    let cut = cut(&beads, at_most(Duration::from_secs(3)));
    assert!(
        begun.elapsed() < Duration::from_secs(20),
        "it takes too long"
    );
    assert!(cut.len() > 5, "{}", cut.len());
    let mut here = BTreeSet::new();
    for piece in &cut {
        here.extend(piece.iter().map(|bead| bead.id.clone()));
        for on in piece.iter().flat_map(|bead| &bead.dependencies) {
            assert!(here.contains(on), "{on} comes later");
        }
    }
    assert_eq!(here.len(), many as usize);
}
