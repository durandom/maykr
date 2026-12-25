//! The label of a terminal: all the adapter knows about a session of
//! maykr's lives in it, so the adapter keeps no state of its own.
//!
//! ```text
//! <namespace>@<mark>/<summon id> <bead>
//! <namespace>@<mark>/<summon id> <bead> <role> <seat> <brief>
//! ```
//!
//! The head, up to the slash, says whose the terminal is: the namespace of
//! the mux and the mark of the instance of the server that started it. Only
//! the server knows its instance, so the script puts the head in front and
//! takes it off again; what stands here is the part after the slash, the
//! tail.
//!
//! The short tail stands for the launch spec of the summon itself
//! (`LaunchSpec::for_summon`), which is the one the daemon gives. No part
//! holds a space, so the parts are split at spaces.
//!
//! The session of rex a terminal sits in carries the name of the Project,
//! and its window the name of the seat. Both are for people: nothing reads
//! them back, and a person may change them.

use maykr_core::{BeadId, LaunchSpec, Run, SeatAddress, SummonId};

/// The most characters rex takes for a label.
pub(crate) const LABEL_MAX: usize = 128;

/// The most bytes a namespace may have.
const NAMESPACE_MAX: usize = 32;

/// How many characters the script puts between the namespace and the tail:
/// `@`, the eight digits of the mark, and the slash.
const HEAD_AFTER_NAMESPACE: usize = 10;

/// The tail of the label of a session under `id` that was started with
/// `spec`. `Err` says why rex would not take the label it stands in.
pub(crate) fn tail(namespace: &str, id: &SummonId, spec: &LaunchSpec) -> Result<String, String> {
    let mut tail = format!("{id} {}", spec.bead);
    // Who the session is, and nothing of how its program is run: a label
    // can be read by anyone who can list the terminals.
    if spec.who() != LaunchSpec::for_summon(id, &spec.bead) {
        tail.push_str(&format!(" {} {} {}", spec.role, spec.seat, spec.brief));
    }
    let length = namespace.chars().count() + HEAD_AFTER_NAMESPACE + tail.chars().count();
    if length > LABEL_MAX {
        return Err(format!(
            "the label of the session would be {length} characters long, and rex takes {LABEL_MAX}"
        ));
    }
    Ok(tail)
}

/// The id and the launch spec a tail stands for. `None` when it is not one
/// this adapter wrote.
pub(crate) fn read(tail: &str) -> Option<(SummonId, LaunchSpec)> {
    let parts: Vec<&str> = tail.split(' ').collect();
    match parts.as_slice() {
        [id, bead] => {
            let id: SummonId = id.parse().ok()?;
            let bead: BeadId = bead.parse().ok()?;
            let spec = LaunchSpec::for_summon(&id, &bead);
            Some((id, spec))
        }
        [id, bead, role, seat, brief] => {
            let spec = LaunchSpec {
                role: role.parse().ok()?,
                seat: seat.parse().ok()?,
                bead: bead.parse().ok()?,
                brief: brief.parse().ok()?,
                run: Run::default(),
            };
            Some((id.parse().ok()?, spec))
        }
        _ => None,
    }
}

/// What the window of a seat is called, which is its tab in the app: what a
/// person calls the seat inside its Project. It is cut to what rex takes
/// rather than refused: nothing reads it back.
pub(crate) fn title(seat: &SeatAddress) -> String {
    seat.title().chars().take(LABEL_MAX).collect()
}

/// The mark of an instance of the server in the label of a terminal: eight
/// hex digits of a hash over the whole id of the instance.
///
/// A server that is started again brings its terminals back under their
/// labels, each with a shell in place of the program it ran. The mark tells
/// such a terminal from one this instance started. The script computes it,
/// because only the server knows its instance; this is the same sum, for
/// whoever reads a label.
///
/// The sum stays below 2^52 at every step, so the numbers of the script,
/// which are floating point, give the same digits.
pub fn mark(instance: &str) -> String {
    let mut sum: u64 = MARK_SEED;
    for byte in instance.bytes() {
        sum = (sum * MARK_STEP + u64::from(byte)) % MARK_SPAN;
    }
    format!("{sum:08x}")
}

/// Where the sum of a mark starts, what it is multiplied by for every byte,
/// and where it wraps: 32 bits. The script has the same three numbers.
const MARK_SEED: u64 = 2_166_136_261;
const MARK_STEP: u64 = 1_000_003;
const MARK_SPAN: u64 = 4_294_967_296;

/// Whether the text can be a namespace: lowercase letters, digits and
/// dashes, so no label of one namespace starts like a label of another.
pub(crate) fn check_namespace(namespace: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if namespace.is_empty() || namespace.len() > NAMESPACE_MAX || !namespace.chars().all(allowed) {
        return Err(format!(
            "{namespace:?} is not a namespace: 1 to {NAMESPACE_MAX} lowercase letters, digits and dashes"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summon(text: &str) -> SummonId {
        text.parse().expect("a summon id")
    }

    fn bead(text: &str) -> BeadId {
        text.parse().expect("a bead id")
    }

    const ID: &str = "42:r4-assign:sentinel@maykr/maykr-12";

    /// The label the script makes of a tail on the instance `instance`.
    fn whole(namespace: &str, instance: &str, tail: &str) -> String {
        format!("{namespace}@{}/{tail}", mark(instance))
    }

    #[test]
    fn the_tail_of_a_summons_own_launch_spec_is_its_id_and_its_bead() {
        let id = summon(ID);
        let spec = LaunchSpec::for_summon(&id, &bead("maykr-99"));

        let tail = tail("maykr", &id, &spec).unwrap();

        assert_eq!(tail, "42:r4-assign:sentinel@maykr/maykr-12 maykr-99");
        assert_eq!(read(&tail), Some((id, spec)));
    }

    #[test]
    fn a_launch_spec_that_is_not_the_summons_own_is_written_out() {
        let id = summon(ID);
        let spec = LaunchSpec {
            role: "uac".parse().unwrap(),
            seat: "uac@maykr".parse().unwrap(),
            bead: bead("maykr-1"),
            brief: summon("7:r1-mail:uac@maykr"),
            run: Run::default(),
        };

        let tail = tail("maykr", &id, &spec).unwrap();

        assert_eq!(
            tail,
            "42:r4-assign:sentinel@maykr/maykr-12 maykr-1 uac uac@maykr 7:r1-mail:uac@maykr"
        );
        assert_eq!(read(&tail), Some((id, spec)));
    }

    #[test]
    fn a_label_says_nothing_of_how_the_program_is_run() {
        let id = summon(ID);
        let mut spec = LaunchSpec::for_summon(&id, &bead("maykr-99"));
        spec.run.token = Some(maykr_core::Secret::new("session-token-0042"));
        spec.run.command = vec!["agent".to_owned(), "--go".to_owned()];
        spec.run.env.insert("NOTE".to_owned(), "x".to_owned());

        let tail = tail("maykr", &id, &spec).unwrap();

        assert_eq!(tail, "42:r4-assign:sentinel@maykr/maykr-12 maykr-99");
        assert_eq!(read(&tail), Some((id, spec.who())));
    }

    #[test]
    fn every_tail_of_an_id_starts_with_the_id_and_a_blank_and_no_tail_of_another_id_does() {
        let id = summon(ID);
        let longer = summon("42:r4-assign:sentinel@maykr/maykr-123");
        let under = format!("{id} ");
        let spec = |id: &SummonId| LaunchSpec::for_summon(id, &bead("maykr-12"));

        assert!(tail("maykr", &id, &spec(&id)).unwrap().starts_with(&under));
        assert!(
            !tail("maykr", &longer, &spec(&longer))
                .unwrap()
                .starts_with(&under)
        );
    }

    #[test]
    fn the_head_of_one_namespace_is_not_how_a_label_of_another_begins() {
        // A namespace holds no `@`, so the sign ends it in every label.
        let instance = "87468b27-10f1-4707-8aad-603cee0951a6";
        let label = whole("maykr", instance, "1:r:uac@maykr maykr-1");

        assert_eq!(label, "maykr@bab8e825/1:r:uac@maykr maykr-1");
        for other in ["maykr-test", "mayk", "veg"] {
            assert!(!label.starts_with(&format!("{other}@")), "{other}");
            let theirs = whole(other, instance, "1:r:uac@maykr maykr-1");
            assert!(!theirs.starts_with("maykr@"), "{theirs}");
        }
        assert!(check_namespace("may@kr").is_err());
    }

    #[test]
    fn a_tail_nobody_wrote_this_way_is_not_read() {
        for tail in [
            "",
            "notes",
            "42:r4-assign:sentinel@maykr/maykr-12",
            "42:r4-assign:sentinel@maykr/maykr-12 ",
            "42:r4-assign:sentinel@maykr/maykr-12 maykr-12 uac",
            "not-an-id maykr-12",
            "42:r4-assign:sentinel@maykr/maykr-12 a b c d e",
        ] {
            assert_eq!(read(tail), None, "{tail:?}");
        }
    }

    #[test]
    fn a_label_longer_than_the_tool_takes_is_refused_with_both_lengths() {
        let id = summon(ID);
        let long = bead(&"x".repeat(LABEL_MAX));
        let spec = LaunchSpec::for_summon(&id, &long);

        let why = tail("maykr", &id, &spec).unwrap_err();

        // The namespace, the sign, the mark, the slash, the id, a blank,
        // and the bead: 5 + 1 + 8 + 1 + 36 + 1 + 128.
        assert!(why.contains("180 characters"), "{why}");
        assert!(why.contains("128"), "{why}");
    }

    #[test]
    fn a_label_counts_the_mark_of_the_server() {
        let id = summon(ID);
        let instance = "87468b27-10f1-4707-8aad-603cee0951a6";
        let fits = LABEL_MAX - whole("maykr", instance, &format!("{id} ")).chars().count();
        // Counted in characters, not bytes.
        let spec = |length: usize| LaunchSpec::for_summon(&id, &bead(&"ü".repeat(length)));

        let exact = tail("maykr", &id, &spec(fits)).unwrap();

        // With the head the script puts in front it is as long as the tool
        // takes, to the sign.
        assert_eq!(whole("maykr", instance, &exact).chars().count(), LABEL_MAX);
        assert_eq!(read(&exact), Some((id.clone(), spec(fits))));
        // One more would fit were the mark not there, and is refused.
        let why = tail("maykr", &id, &spec(fits + 1)).unwrap_err();
        assert!(why.contains("129 characters"), "{why}");
        // A longer namespace leaves less room.
        assert!(tail("maykr-test", &id, &spec(fits)).is_err());
    }

    #[test]
    fn the_title_of_a_window_is_the_seat_as_a_person_says_it() {
        let seat = |text: &str| -> SeatAddress { text.parse().expect("a seat") };

        assert_eq!(title(&seat("uac@token-burn")), "uac");
        assert_eq!(title(&seat("sentinel@token-burn/tb-12")), "sentinel tb-12");
    }

    #[test]
    fn a_title_longer_than_the_tool_takes_is_cut_and_the_start_goes_on() {
        // Counted in characters: a cut inside one would be no text.
        let long = format!("sentinel@maykr/{}", "ü".repeat(200));
        let seat: SeatAddress = long.parse().expect("a seat");
        assert!(seat.title().chars().count() > LABEL_MAX);

        let title = title(&seat);

        assert_eq!(title.chars().count(), LABEL_MAX);
        assert!(seat.title().starts_with(&title), "{title}");
    }

    #[test]
    fn the_mark_is_eight_hex_digits_of_a_hash_over_the_whole_id_of_the_instance() {
        // Worked out by hand, apart from this code: the script must give
        // the same (`tests/contract.rs` reads what it wrote).
        for (instance, wanted) in [
            ("", "811c9dc5"),
            ("a", "69b514f0"),
            ("87468b27-10f1-4707-8aad-603cee0951a6", "bab8e825"),
        ] {
            assert_eq!(mark(instance), wanted, "{instance:?}");
        }
        // Every sign of the id counts, the first as the last: two instances
        // whose ids end alike are told apart.
        let (one, first, last) = (
            mark("87468b27-10f1-4707-8aad-603cee0951a6"),
            mark("97468b27-10f1-4707-8aad-603cee0951a6"),
            mark("87468b27-10f1-4707-8aad-603cee0951a7"),
        );
        assert_ne!(one, first);
        assert_ne!(one, last);
        for mark in [one, first, last] {
            assert_eq!(mark.len(), 8, "{mark}");
            assert!(
                mark.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
        }
    }

    #[test]
    fn a_namespace_is_lowercase_letters_digits_and_dashes() {
        for good in ["maykr", "maykr-test", "t-4711-3", &"n".repeat(32)] {
            assert_eq!(check_namespace(good), Ok(()), "{good:?}");
        }
        for bad in ["", "Maykr", "ve ga", "maykr/x", "maykr:x", &"n".repeat(33)] {
            assert!(check_namespace(bad).is_err(), "{bad:?}");
        }
    }
}
