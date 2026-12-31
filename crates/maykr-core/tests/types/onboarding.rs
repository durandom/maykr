use std::path::PathBuf;

use maykr_core::checkout::{Checkout, Layout, OldStore, Remote};
use maykr_core::harness::Choice;
use maykr_core::onboarding::{Chosen, Onboarding, is_onboarding, seat, summon};
use maykr_core::{ProjectKey, SeatAddress, Timestamp};

use crate::{json_round_trip, parsed};

fn key() -> ProjectKey {
    parsed("wd")
}

#[test]
fn the_session_of_a_key_has_one_id_and_a_tab_called_onboard() {
    let seat = seat(&key());
    assert_eq!(seat.to_string(), "onboard@wd");
    // The mux session is called as the key, and the tab as the role.
    assert_eq!(seat.title(), "onboard");
    assert_eq!(summon(&key()).to_string(), "0:onboard:onboard@wd");
    // The same key, the same id: a second start finds the first.
    assert_eq!(summon(&key()), summon(&key()));
    assert_ne!(summon(&key()), summon(&parsed("other")));
}

#[test]
fn only_the_address_of_an_onboarding_session_is_one() {
    assert!(is_onboarding(&seat(&key())));
    let uac: SeatAddress = parsed("uac@wd");
    assert!(!is_onboarding(&uac));
    // A role of that name with a bead is a seat of a Project.
    let with_bead: SeatAddress = parsed("onboard@wd/wd-1");
    assert!(!is_onboarding(&with_bead));
}

#[test]
fn a_record_goes_into_a_file_and_comes_back() {
    let kept = Onboarding {
        key: key(),
        arena: parsed("near"),
        path: PathBuf::from("/work/widget"),
        remote: "git@forge.example:acme/widget.git".to_owned(),
        base: "main".to_owned(),
        old: Some(PathBuf::from("/work/widget/.bare")),
        choice: Choice {
            interactive: true,
            harness: "agent".to_owned(),
            yolo: true,
        },
        id: summon(&key()),
        since: Timestamp::from_unix_millis(1_000),
        gone_since: None,
    };
    let json = json_round_trip(&kept);
    assert!(json.contains(r#""id":"0:onboard:onboard@wd""#), "{json}");
    assert!(!json.contains("gone_since"), "{json}");
    let gone = Onboarding {
        old: None,
        gone_since: Some(Timestamp::from_unix_millis(2_000)),
        ..kept
    };
    assert!(json_round_trip(&gone).contains(r#""gone_since":2000"#));
}

fn checkout(old: Option<OldStore>) -> Checkout {
    Checkout {
        layout: Layout::BareWithWorktrees,
        top: Some(PathBuf::from("/work/the widget")),
        name: Some("the widget".to_owned()),
        remotes: vec![Remote::origin("git@forge.example:acme/widget.git")],
        base: Some("trunk".to_owned()),
        old,
        ..Checkout::default()
    }
}

fn old() -> OldStore {
    OldStore {
        dir: PathBuf::from("/work/the widget/.bare"),
        prefix: Some("wd".to_owned()),
        beads: Some(41),
    }
}

#[test]
fn the_first_text_names_what_was_chosen_and_sends_the_session_to_the_guide() {
    let (key, checkout) = (key(), checkout(Some(old())));
    let chosen = Chosen {
        key: &key,
        remote: ("origin", "git@forge.example:acme/widget.git"),
        base: "trunk",
        old_beads: true,
        checkout: &checkout,
    };

    let first = chosen.first();

    for line in [
        "- key: wd\n",
        "- remote: git@forge.example:acme/widget.git (origin)\n",
        "- base: trunk\n",
        "- old beads: yes, from the old store in /work/the widget/.bare (its ids begin with \
         `wd`, 41 beads in its last export)\n",
        "- checkout: /work/the widget (a bare repository (`.bare`) with its worktrees beside \
         it)\n",
        "Run `maykr guide onboard` now and follow it",
        // The preview, as a shell reads it: a blank in a path is quoted.
        "\nmaykr onboard --key wd --remote git@forge.example:acme/widget.git --base trunk \
         --adopt-from '/work/the widget/.bare'\n",
        "You hold no seat: every `maykr` command you run is the Slayer's own",
        "run `maykr onboard close wd`: it ends this session",
    ] {
        assert!(first.contains(line), "{line:?} is not in:\n{first}");
    }
    // No command in it applies anything.
    let applies = |line: &str| line.starts_with("maykr") && line.contains("--apply");
    assert!(!first.lines().any(applies), "{first}");
}

#[test]
fn old_beads_that_stay_and_a_checkout_without_an_old_store_are_said() {
    let (key, with, without) = (key(), checkout(Some(old())), checkout(None));
    let chosen = |old_beads, checkout| Chosen {
        key: &key,
        remote: ("origin", "git@forge.example:acme/widget.git"),
        base: "trunk",
        old_beads,
        checkout,
    };

    let stays = chosen(false, &with);
    assert!(stays.first().contains(
        "- old beads: no: the old store in /work/the widget/.bare stays as it is, and none of \
         its beads come along\n"
    ));
    assert!(
        !stays.preview().contains("--adopt-from"),
        "{}",
        stays.preview()
    );
    // A yes without a store brings nothing along.
    let none = chosen(true, &without);
    assert!(
        none.first()
            .contains("- old beads: none: the checkout has no old store\n")
    );
    assert!(
        !none.preview().contains("--adopt-from"),
        "{}",
        none.preview()
    );
}
