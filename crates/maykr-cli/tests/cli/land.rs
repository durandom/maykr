//! `maykr land`: the daemon says what may land, the git of whoever runs the
//! command puts it on the main line, and the command says what became of
//! it. Nothing else lands, and whatever does not says why.

use maykr_core::steering::{Action, Steering};
use maykr_core::{Actor, BeadId, CommitId, ForgeError, Lander, Put};
use serde_json::Value;

use super::{World, mission, parsed, sentinel, text};

/// The Mission with a green head on its first task, and that head.
fn green() -> (World, BeadId, CommitId) {
    let m = mission();
    let (w, one) = (m.w, m.one);
    let session = w.sentinel_at_work(&one);
    let head = "a".repeat(40);
    w.ok(&session, &["report", "done", "--head", &head]);
    w.exit(&sentinel(&one));
    for _ in 0..3 {
        w.pass(1);
        w.beat();
        w.projects.gate(&w.project).finish_all();
    }
    w.pass(1);
    w.beat();
    (w, one, parsed(&head))
}

/// One `maykr land` of the Slayer: what it printed and its exit code.
fn land(w: &World, bead: &BeadId) -> (String, u8) {
    let out = w.run(Some(&w.slayer), &["land", &bead.to_string()]);
    (out.stdout, out.code)
}

/// The row of `maykr waits` about a bead, as text.
fn waits(w: &World, bead: &BeadId) -> String {
    let all = w.slayer(&["waits"]);
    let rows = all["waits"].as_array().expect("rows").iter();
    let mut theirs = rows.filter(|row| row["bead"] == bead.to_string());
    theirs.next().map(Value::to_string).unwrap_or_default()
}

#[test]
fn a_green_head_lands_and_the_bead_is_closed() {
    let (w, one, head) = green();
    let forge = w.projects.forge(&w.project);

    let (said, code) = land(&w, &one);

    assert_eq!(code, 0, "{said}");
    assert!(said.starts_with("landing: landed\n"), "{said}");
    assert!(said.contains(&forge.tip().to_string()), "{said}");
    assert_eq!(forge.landings().len(), 1);
    assert_eq!(forge.landings()[0].1, head);
    assert!(w.is_closed(&one));
    // Run again it says what is so, and lands nothing.
    let again = w.slayer(&["land", &one.to_string()]);
    assert_eq!(text(&again["landing"]["state"]), "landed");
    assert_eq!(forge.landings().len(), 1);
}

#[test]
fn a_head_that_is_not_green_lands_nothing() {
    let m = mission();
    let (said, code) = land(&m.w, &m.one);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("code: no_green_verdict"), "{said}");
    assert_eq!(m.w.projects.forge(&m.w.project).landings(), []);
}

#[test]
fn only_the_coordinating_role_and_the_slayer_land() {
    let (w, one, _) = green();
    let other = w.create(&w.slayer, "task", "Another", None);
    w.steer(&["go"], &other);
    let session = w.sentinel_at_work(&other);
    *w.git.borrow_mut() = Some(Box::new(|_, _| panic!("no git is run")));
    let (code, why) = w.fails(Some(&session), &["land", &one.to_string()]);
    assert_eq!((code, why.as_str()), (1, "not_coordinator"));
    assert_eq!(w.projects.forge(&w.project).landings(), []);
}

#[test]
fn what_git_says_is_said_by_the_command_and_stays_in_waits() {
    for refused in [false, true] {
        let (w, one, _) = green();
        let reason = "could not read Username for the remote".to_owned();
        *w.git.borrow_mut() = Some(Box::new(move |_, _| match refused {
            true => Ok(Put::Refused { reason }),
            false => Err(ForgeError::Unavailable { reason }),
        }));

        let (said, code) = land(&w, &one);

        assert_eq!(code, 1, "{said}");
        assert!(said.contains("code: not_landed"), "{said}");
        assert!(said.contains("could not read Username"), "{said}");
        let row = waits(&w, &one);
        assert!(row.contains("could not read Username"), "{row}");
        assert!(row.contains(&format!("maykr land {one}")), "{row}");
        // It is put right, and the same command lands it.
        let (said, code) = land(&w, &one);
        assert_eq!(code, 0, "{said}");
        assert!(w.is_closed(&one));
    }
}

#[test]
fn a_main_line_that_moves_while_the_command_is_at_it_lands_nothing() {
    let (w, one, _) = green();
    let mut forge = w.projects.forge(&w.project);
    let other = forge.clone();
    *w.git.borrow_mut() = Some(Box::new(move |may, still| {
        assert!(still());
        other.advance();
        forge.land(may, &mut || true)
    }));

    let (said, code) = land(&w, &one);

    assert_eq!(code, 1, "{said}");
    assert!(said.contains("the main line moved"), "{said}");
    assert!(said.contains("the gate runs again"), "{said}");
    assert_eq!(w.projects.forge(&w.project).landings(), []);
}

#[test]
fn a_hold_that_comes_while_the_command_is_at_it_lands_nothing() {
    let (w, one, _) = green();
    let mut store = w.store();
    let mut forge = w.projects.forge(&w.project);
    let bead = one.clone();
    *w.git.borrow_mut() = Some(Box::new(move |may, still| {
        let steering = Steering::default();
        let preview = steering.preview(&store, Action::Hold, &bead);
        let token = preview.expect("preview").token;
        let applied = steering.apply(&mut store, &token, &Actor::Slayer, super::T0);
        applied.expect("a hold");
        forge.land(may, still)
    }));

    let (said, code) = land(&w, &one);

    assert_eq!(code, 1, "{said}");
    assert!(said.contains("a hold on"), "{said}");
    assert_eq!(w.projects.forge(&w.project).landings(), []);
}

#[test]
fn a_push_the_daemon_cannot_see_yet_is_no_error_and_is_seen_later() {
    let (w, one, _) = green();
    let mut forge = w.projects.forge(&w.project);
    let away = forge.clone();
    *w.git.borrow_mut() = Some(Box::new(move |may, still| {
        let put = forge.land(may, still);
        away.make_unavailable();
        put
    }));

    let (said, code) = land(&w, &one);

    assert_eq!(code, 0, "{said}");
    assert!(said.starts_with("landing: put on main\n"), "{said}");
    assert!(said.contains("the test cut it off"), "{said}");
    assert!(!w.is_closed(&one));
    let forge = w.projects.forge(&w.project);
    forge.make_available();
    w.pass(1);
    w.beat();
    assert!(w.is_closed(&one));
    assert_eq!(forge.landings().len(), 1);
}

#[test]
fn a_question_before_the_push_that_gets_no_answer_is_no_main_line_that_moved() {
    for of_daemon in [true, false] {
        let (w, one, _) = green();
        let forge = w.projects.forge(&w.project);
        let (cut, remote) = (w.cut.clone(), forge.clone());
        // It is gone for the moment of that question only.
        *w.git.borrow_mut() = Some(Box::new(move |_, still| {
            match of_daemon {
                true => cut.set(true),
                false => remote.make_unavailable(),
            }
            assert!(!still());
            cut.set(false);
            remote.make_available();
            Ok(Put::Moved)
        }));

        let (said, code) = land(&w, &one);

        assert_eq!(code, 1, "{said}");
        let reason = match of_daemon {
            true => "the test cut the line",
            false => "the test cut it off",
        };
        assert!(said.contains(reason), "{said}");
        assert!(said.contains("nothing was pushed"), "{said}");
        assert!(!said.contains("the main line moved just now"), "{said}");
        // Everybody can see why, and the same command lands it.
        let row = waits(&w, &one);
        assert!(row.contains(reason), "{row}");
        assert_eq!(land(&w, &one).1, 0);
        assert_eq!(forge.landings().len(), 1);
    }
}

#[test]
fn a_command_that_is_cut_off_from_the_daemon_after_the_push_says_it_is_there() {
    let (w, one, _) = green();
    let mut forge = w.projects.forge(&w.project);
    let cut = w.cut.clone();
    *w.git.borrow_mut() = Some(Box::new(move |may, still| {
        let put = forge.land(may, still);
        cut.set(true);
        put
    }));

    let (said, code) = land(&w, &one);

    assert_eq!(code, 0, "{said}");
    assert!(said.starts_with("landing: put on main\n"), "{said}");
    w.cut.set(false);
    w.pass(1);
    w.beat();
    assert!(w.is_closed(&one));
    assert_eq!(w.projects.forge(&w.project).landings().len(), 1);
}
