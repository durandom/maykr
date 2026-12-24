//! The label of a rex session: all the adapter knows about a session of
//! maykr's lives in it, so the adapter keeps no state of its own.
//!
//! ```text
//! <namespace>/<summon id> <bead>
//! <namespace>/<summon id> <bead> <role> <seat> <brief>
//! ```
//!
//! The short form stands for the launch spec of the summon itself
//! (`LaunchSpec::for_summon`), which is the one the daemon gives. No part
//! holds a space, so the parts are split at spaces.

use maykr_core::{BeadId, LaunchSpec, Run, SummonId};

/// The most characters rex takes for a label.
pub(crate) const LABEL_MAX: usize = 128;

/// The most bytes a namespace may have.
const NAMESPACE_MAX: usize = 32;

/// What every label in the namespace starts with.
pub(crate) fn namespace_prefix(namespace: &str) -> String {
    format!("{namespace}/")
}

/// What the label of every session under `id` starts with, and no label of
/// another id: an id holds no space.
pub(crate) fn id_prefix(namespace: &str, id: &SummonId) -> String {
    format!("{namespace}/{id} ")
}

/// The label of a session under `id` that was started with `spec`. `Err`
/// says why rex would not take it.
pub(crate) fn label(namespace: &str, id: &SummonId, spec: &LaunchSpec) -> Result<String, String> {
    let mut label = format!("{}{}", id_prefix(namespace, id), spec.bead);
    // Who the session is, and nothing of how its program is run: a label
    // can be read by anyone who can list the sessions.
    if spec.who() != LaunchSpec::for_summon(id, &spec.bead) {
        label.push_str(&format!(" {} {} {}", spec.role, spec.seat, spec.brief));
    }
    let length = label.chars().count();
    if length > LABEL_MAX {
        return Err(format!(
            "the label of the session would be {length} characters long, and rex takes {LABEL_MAX}"
        ));
    }
    Ok(label)
}

/// The id and the launch spec a label stands for. `None` when the label is
/// not one this adapter wrote in the namespace.
pub(crate) fn read(namespace: &str, label: &str) -> Option<(SummonId, LaunchSpec)> {
    let rest = label.strip_prefix(&namespace_prefix(namespace))?;
    let parts: Vec<&str> = rest.split(' ').collect();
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

    #[test]
    fn the_label_of_a_summons_own_launch_spec_is_its_id_and_its_bead() {
        let id = summon(ID);
        let spec = LaunchSpec::for_summon(&id, &bead("maykr-99"));

        let label = label("maykr", &id, &spec).unwrap();

        assert_eq!(label, "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-99");
        assert_eq!(read("maykr", &label), Some((id, spec)));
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

        let label = label("maykr", &id, &spec).unwrap();

        assert_eq!(
            label,
            "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-1 uac uac@maykr 7:r1-mail:uac@maykr"
        );
        assert_eq!(read("maykr", &label), Some((id, spec)));
    }

    #[test]
    fn a_label_says_nothing_of_how_the_program_is_run() {
        let id = summon(ID);
        let mut spec = LaunchSpec::for_summon(&id, &bead("maykr-99"));
        spec.run.token = Some(maykr_core::Secret::new("session-token-0042"));
        spec.run.command = vec!["agent".to_owned(), "--go".to_owned()];
        spec.run.env.insert("NOTE".to_owned(), "x".to_owned());

        let label = label("maykr", &id, &spec).unwrap();

        assert_eq!(label, "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-99");
        assert_eq!(read("maykr", &label), Some((id, spec.who())));
    }

    #[test]
    fn every_label_of_an_id_starts_with_its_prefix_and_no_label_of_another_id_does() {
        let id = summon(ID);
        let longer = summon("42:r4-assign:sentinel@maykr/maykr-123");
        let prefix = id_prefix("maykr", &id);
        let spec = |id: &SummonId| LaunchSpec::for_summon(id, &bead("maykr-12"));

        assert!(
            label("maykr", &id, &spec(&id))
                .unwrap()
                .starts_with(&prefix)
        );
        assert!(
            !label("maykr", &longer, &spec(&longer))
                .unwrap()
                .starts_with(&prefix)
        );
        assert!(prefix.starts_with(&namespace_prefix("maykr")));
    }

    #[test]
    fn a_label_of_another_namespace_is_not_read() {
        let id = summon(ID);
        let label = label(
            "maykr",
            &id,
            &LaunchSpec::for_summon(&id, &bead("maykr-12")),
        )
        .unwrap();

        assert_eq!(read("maykr-test", &label), None);
        assert_eq!(read("veg", &label), None);
        assert!(!label.starts_with(&namespace_prefix("maykr-test")));
    }

    #[test]
    fn a_label_nobody_wrote_this_way_is_not_read() {
        for label in [
            "work",
            "maykr/",
            "maykr/notes",
            "maykr/42:r4-assign:sentinel@maykr/maykr-12",
            "maykr/42:r4-assign:sentinel@maykr/maykr-12 ",
            "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12 uac",
            "maykr/not-an-id maykr-12",
            "maykr/42:r4-assign:sentinel@maykr/maykr-12 a b c d e",
        ] {
            assert_eq!(read("maykr", label), None, "{label:?}");
        }
    }

    #[test]
    fn a_label_longer_than_the_tool_takes_is_refused_with_both_lengths() {
        let id = summon(ID);
        let long = bead(&"x".repeat(LABEL_MAX));
        let spec = LaunchSpec::for_summon(&id, &long);

        let why = label("maykr", &id, &spec).unwrap_err();

        assert!(why.contains("171 characters"), "{why}");
        assert!(why.contains("128"), "{why}");
    }

    #[test]
    fn a_label_of_exactly_the_most_characters_is_taken() {
        let id = summon(ID);
        let fits = LABEL_MAX - id_prefix("maykr", &id).chars().count();
        // Counted in characters, not bytes.
        let spec = LaunchSpec::for_summon(&id, &bead(&"ü".repeat(fits)));

        let label = label("maykr", &id, &spec).unwrap();

        assert_eq!(label.chars().count(), LABEL_MAX);
        assert_eq!(read("maykr", &label), Some((id, spec)));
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
