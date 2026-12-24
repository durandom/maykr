//! What the Slayer writes from the browser: a comment, a label, an answer,
//! a dismissal. Each is shown before it is sent and sent once.

use maykr_core::{Actor, BeadState, BeadStore, ChangeKind};
use ratatui::crossterm::event::KeyCode;

use super::{Fault, Mission, mission, parsed};

fn comments(m: &Mission) -> Vec<String> {
    let bead = m.desk.factory.store("maykr").show(&m.one).unwrap();
    bead.comments
        .into_iter()
        .map(|comment| comment.text)
        .collect()
}

#[test]
fn a_comment_is_reviewed_and_sent_once() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("cMind the gap.");
    let review = m.desk.enter();
    assert!(review.contains("Mind the gap."), "{review}");
    assert!(review.contains("y send"), "{review}");
    assert!(comments(&m).is_empty(), "nothing is sent before the yes");
    let screen = m.desk.press("y");
    assert!(screen.contains("The comment is on"), "{screen}");
    assert_eq!(comments(&m), ["Mind the gap."]);
    let last = m.desk.factory.changes().pop().unwrap();
    assert_eq!(last.actor, Actor::Slayer);
    // The key is an ordinary one again.
    m.desk.press("y");
    assert_eq!(comments(&m).len(), 1);
}

/// A pasted text keeps its lines, and nothing in it is taken for a key.
#[test]
fn a_paste_is_text_and_never_a_yes() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("c");
    m.desk.hud.paste("first\r\nsecond\u{1b}\ny");
    m.desk.enter();
    m.desk.hud.paste("y");
    m.desk.settle();
    assert!(comments(&m).is_empty());
    m.desk.press("y");
    assert_eq!(comments(&m), ["first\nsecond\ny"]);
}

#[test]
fn an_empty_text_is_not_sent_and_escape_sends_nothing() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("c  ");
    let screen = m.desk.enter();
    assert!(screen.contains("nothing is written yet"), "{screen}");
    m.desk.press("yes");
    m.desk.enter();
    m.desk.key(KeyCode::Esc);
    m.desk.press("y");
    assert!(comments(&m).is_empty());
}

#[test]
fn a_label_is_added_and_one_that_is_there_is_chosen_to_go() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("+parser");
    m.desk.enter();
    m.desk.press("y");
    let store = m.desk.factory.store("maykr");
    assert!(store.show(&m.one).unwrap().labels.contains("parser"));
    let choice = m.desk.press("-");
    assert!(choice.contains("parser"), "{choice}");
    m.desk.enter();
    m.desk.press("y");
    assert!(store.show(&m.one).unwrap().labels.is_empty());
    let screen = m.desk.press("-");
    assert!(screen.contains("has no label"), "{screen}");
}

/// Steering has its own way. The daemon refuses it as a label, and the
/// browser shows why; the text is still there to be changed.
#[test]
fn a_refusal_is_shown_and_the_text_is_kept() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("+steer:go");
    m.desk.enter();
    let screen = m.desk.press("y");
    assert!(
        screen.contains("it goes through preview and apply"),
        "{screen}"
    );
    let screen = m.desk.key(KeyCode::Backspace);
    assert!(screen.contains("steer:go"), "{screen}");
    let store = m.desk.factory.store("maykr");
    assert!(store.show(&m.one).unwrap().labels.is_empty());
    // And no steering label is offered for removal.
    m.desk.key(KeyCode::Esc);
    m.desk.press("gy");
    let screen = m.desk.press("-");
    assert!(screen.contains("has no label"), "{screen}");
}

/// The answer to a write is lost: it may be done or not. The browser says
/// so and does not send it again.
#[test]
fn a_write_without_an_answer_is_uncertain_and_not_repeated() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("cOnce.");
    m.desk.enter();
    m.desk.factory.fault.set(Some(Fault::AnswerLost));
    let screen = m.desk.press("y");
    assert!(
        screen.contains("Whether it was done is not known"),
        "{screen}"
    );
    m.desk.factory.fault.set(None);
    m.desk.press("y");
    m.desk.enter();
    m.desk.pass(5);
    // Nor by way of changing it.
    m.desk.key(KeyCode::Backspace);
    m.desk.enter();
    m.desk.press("y");
    assert_eq!(comments(&m), ["Once."]);
    m.desk.key(KeyCode::Esc);
    let screen = m.desk.enter();
    assert!(screen.contains("Once."), "{screen}");
}

/// A daemon that goes away while the Slayer writes takes no text along.
#[test]
fn a_draft_outlives_the_daemon() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.press("cA long thought");
    m.desk.factory.fault.set(Some(Fault::Gone));
    let screen = m.desk.pass(2);
    assert!(screen.contains("A long thought"), "{screen}");
    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    m.desk.factory.fault.set(None);
    m.desk.pass(5);
    m.desk.enter();
    m.desk.press("y");
    assert_eq!(comments(&m), ["A long thought"]);
}

/// A decision takes a text of one's own, too.
#[test]
fn an_answer_may_be_a_text_and_a_decision_may_be_dismissed() {
    for dismissed in [false, true] {
        let mut m = mission();
        let factory = m.desk.factory.clone();
        let now = factory.now();
        let mut store = factory.store("maykr");
        let new = maykr_core::NewBead::new(maykr_core::BeadKind::Decision, "Left or right?");
        let decision = store
            .create(&Actor::Slayer, new.parent(m.one.clone()), now)
            .unwrap();
        let options = maykr_core::BeadUpdate::new().set_metadata("options", "left\nright");
        store
            .update(&Actor::Slayer, &decision, options, now)
            .unwrap();
        store
            .add_label(&Actor::Slayer, &decision, "inbox", now)
            .unwrap();
        m.desk.pass(2);
        m.desk.press("i");
        if dismissed {
            let review = m.desk.press("d");
            assert!(review.contains("closes without an answer"), "{review}");
            m.desk.press("y");
        } else {
            m.desk.press("a");
            m.desk.key(KeyCode::End);
            m.desk.enter();
            m.desk.press("Straight on.");
            m.desk.enter();
            m.desk.press("y");
        }
        let held = store.show(&decision).unwrap();
        assert_eq!(held.state, BeadState::Closed);
        let answer = (!dismissed).then_some("Straight on.");
        assert_eq!(held.metadata.get("answer").map(String::as_str), answer);
        assert!(m.desk.screen().contains("Nothing waits for you"));
    }
}

/// A notice has no answer to give.
#[test]
fn a_notice_is_dismissed_and_not_answered() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let mut api = factory.api();
    api.tell(Some(&parsed("maykr")), "The backup is old.", factory.now())
        .unwrap();
    m.desk.pass(2);
    m.desk.press("i");
    let screen = m.desk.press("a");
    assert!(screen.contains("asks for no answer"), "{screen}");
    m.desk.press("dy");
    assert!(m.desk.screen().contains("Nothing waits for you"));
    let gone =
        |what: &ChangeKind| matches!(what, ChangeKind::LabelRemoved { label } if label == "inbox");
    assert!(factory.changes().iter().any(|change| gone(&change.what)));
}
