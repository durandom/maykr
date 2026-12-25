//! The tier of a model: its three words, and the label that asks for one on
//! a bead.

use maykr_core::protocol::TIER;
use maykr_core::tier::{self, TierError, labelled};
use maykr_core::{Bead, BeadKind, BeadState, Models, Tier};

use crate::{parsed, text_round_trip};

/// A bead with these labels.
fn bead(labels: &[&str]) -> Bead {
    Bead {
        id: parsed("maykr-12"),
        kind: BeadKind::Task,
        state: BeadState::Open,
        title: "Rename a file".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        metadata: Default::default(),
        dependencies: Default::default(),
        assigned: None,
        owner: None,
        comments: Vec::new(),
    }
}

#[test]
fn the_three_tiers_are_words() {
    for word in ["flagship", "balanced", "budget"] {
        text_round_trip::<Tier>(word);
    }
    assert!("huge".parse::<Tier>().is_err());
}

#[test]
fn a_tier_label_names_the_tier_and_a_bead_without_one_names_none() {
    assert_eq!(labelled(&bead(&[])), Ok(None));
    // A label that only looks a little like one is none.
    let others = ["parser", "tier", "frontier:budget", "tier-budget"];
    assert_eq!(labelled(&bead(&others)), Ok(None));
    for tier in Tier::ALL {
        let label = format!("{TIER}{tier}");
        assert_eq!(tier.label(), label);
        assert_eq!(labelled(&bead(&["parser", &label])), Ok(Some(*tier)));
    }
}

#[test]
fn two_tier_labels_or_an_unknown_one_are_an_error_that_names_them() {
    let two = labelled(&bead(&["parser", "tier:flagship", "tier:budget"])).unwrap_err();
    assert_eq!(
        two.to_string(),
        "it carries more than one tier label: tier:budget and tier:flagship"
    );

    let unknown = labelled(&bead(&["tier:huge"])).unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "the label \"tier:huge\" names no tier: \
         it is tier:flagship, tier:balanced or tier:budget"
    );
}

#[test]
fn another_spelling_of_the_prefix_is_an_error_and_not_no_label() {
    for spelled in [
        "Tier:flagship",
        "TIER:budget",
        " tier:balanced",
        "\ttier:balanced",
        "tier:Flagship",
        "tier: budget",
        "tier:budget ",
        "tier:",
    ] {
        let unreadable = TierError::Unreadable {
            label: spelled.to_owned(),
        };
        assert_eq!(tier::of_label(spelled), Err(unreadable.clone()));
        assert_eq!(labelled(&bead(&["parser", spelled])), Err(unreadable));
    }
}

#[test]
fn a_table_of_models_has_one_for_every_tier() {
    let models = Models {
        flagship: "large".to_owned(),
        balanced: "medium".to_owned(),
        budget: "small".to_owned(),
    };
    let named: Vec<&str> = Tier::ALL.iter().map(|tier| models.of(*tier)).collect();
    assert_eq!(named, ["large", "medium", "small"]);
}
