//! What lies over a view is a box in the middle of it: the view stays on
//! the screen around it, and no key, no click and no wheel reaches it.

use maykr_api::Verb;
use maykr_core::{Actor, BeadKind, BeadStore, BeadUpdate, NewBead};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Modifier;

use super::{Mission, at, boxed, flat, mission};

/// A Mission whose first task has a long text, on the screen beside the
/// list. The end of each line stands so far to the right that no box
/// covers it.
fn with_a_long_text() -> Mission {
    let mut m = mission();
    m.desk.size = (200, 40);
    let line = |n: u32| format!("{:.<80} end {n}.", format!("line {n} "));
    let lines: Vec<String> = (1..=60).map(line).collect();
    let text = BeadUpdate::new().description(lines.join("\n"));
    let mut store = m.desk.factory.store("maykr");
    let now = m.desk.factory.now();
    store.update(&Actor::Slayer, &m.one, text, now).unwrap();
    m.desk.pass(2);
    m.desk.select(&m.one.clone());
    m
}

#[test]
fn an_overlay_is_a_box_and_the_view_stays_visible_around_it() {
    for (key, title) in [("c", "Comment on"), ("g", "Go on"), ("o", "Open a session")] {
        let mut m = mission();
        let before = m.desk.screen();

        let screen = m.desk.press(key);

        let ((x, y), lines) = boxed(&screen, title);
        let (width, height) = (lines[0].chars().count(), lines.len());
        // In the middle, no wider than a text is read well, and no higher
        // than what is in it.
        assert_eq!((x, width), (10, 100), "{screen}");
        assert!(height < 24, "{height} lines:\n{screen}");
        let below = 40 - usize::from(y) - height;
        assert!(usize::from(y).abs_diff(below) <= 1, "{screen}");
        // Everything around it is as it was.
        let was = before.lines().zip(screen.lines()).enumerate();
        for (at, (before, now)) in was {
            let beside = !(usize::from(y)..usize::from(y) + height).contains(&at);
            if beside {
                assert_eq!(before, now, "line {at}");
            } else {
                let left = |line: &str| line.chars().take(10).collect::<String>();
                assert_eq!(left(before), left(now), "line {at}");
            }
        }
        for part in ["p Projects", "Ship the skeleton", "No Briefing"] {
            assert!(screen.contains(part), "no {part:?}:\n{screen}");
        }
    }
}

/// The eye goes to the box: what lies beneath it is dim.
#[test]
fn what_lies_beneath_a_box_is_dim_and_the_box_is_not() {
    let mut m = mission();
    let dim = |m: &mut Mission, text: &str| {
        let place = at(&m.desk.screen(), text);
        m.desk.drawn()[place].modifier.contains(Modifier::DIM)
    };
    assert!(!dim(&mut m, "Ship the skeleton"));

    m.desk.press("c");

    assert!(dim(&mut m, "Ship the skeleton"));
    assert!(!dim(&mut m, "Comment on"));
}

#[test]
fn nothing_beneath_a_box_can_be_clicked() {
    let mut m = mission();
    for key in ["o", "g", "c"] {
        let screen = m.desk.press(key);
        // A bead of the list, a tab, and a key of the view: all are
        // visible. In a box a letter may be typed, and a line chosen.
        for text in ["Add the check", "w Work", "h hold"] {
            let (x, y) = at(&screen, text);
            m.desk.hud.click(x, y);
            m.desk.hud.click(x, y);
            m.desk.hud.wheel(x, y, true);
            assert_eq!(m.desk.settle(), screen, "{key} and {text:?}");
        }
        m.desk.key(KeyCode::Esc);
    }

    // The view is the one it was, and it can be clicked again.
    m.desk.press("c");
    let screen = m.desk.key(KeyCode::Esc);
    let (x, y) = at(&screen, "Add the check");
    m.desk.hud.click(x, y);
    m.desk.settle();
    assert_eq!(m.desk.hud.bead().unwrap().1, m.two);
}

#[test]
fn the_text_beneath_a_box_does_not_move() {
    let mut m = with_a_long_text();
    let top = m.desk.screen();
    m.desk.key(KeyCode::PageDown);
    let before = m.desk.key(KeyCode::PageDown);
    assert!(!before.contains("end 1."), "it was moved:\n{before}");
    let place = at(&before, "end 20.");

    // A text that is longer than its box, moved to its end.
    m.desk.press("c");
    let long: Vec<String> = (1..=60).map(|n| format!("word {n}.")).collect();
    m.desk.hud.paste(&long.join("\n"));
    let screen = m.desk.enter();
    boxed(&screen, "Comment on");
    assert!(!screen.contains("word 60."), "{screen}");
    assert_eq!(at(&screen, "end 20."), place, "{screen}");
    for _ in 0..60 {
        m.desk.key(KeyCode::Down);
    }
    let screen = m.desk.screen();
    assert!(screen.contains("word 60."), "{screen}");
    assert_eq!(at(&screen, "end 20."), place, "{screen}");

    // It is where it was when the box is gone, and moves again.
    assert_eq!(m.desk.key(KeyCode::Esc), before);
    m.desk.key(KeyCode::PageUp);
    assert_eq!(m.desk.key(KeyCode::PageUp), top);
}

#[test]
fn on_a_small_terminal_a_box_fills_the_screen() {
    for (width, height) in [(69, 40), (120, 19), (60, 16), (40, 9)] {
        let mut m = mission();
        m.desk.size = (width, height);

        let screen = m.desk.press("c");

        let ((x, y), lines) = boxed(&screen, "Comment on");
        assert_eq!((x, y), (0, 0), "{screen}");
        assert_eq!(lines[0].chars().count(), usize::from(width), "{screen}");
        assert_eq!(lines.len(), usize::from(height), "{screen}");
        assert!(!screen.contains("p Projects"), "{screen}");
    }
    // One step more, and there is room around it.
    let mut m = mission();
    m.desk.size = (80, 24);
    let screen = m.desk.press("c");
    let ((x, y), lines) = boxed(&screen, "Comment on");
    assert!(x == 2 && y >= 2, "{screen}");
    assert_eq!(lines[0].chars().count(), 76, "{screen}");
    assert!(screen.contains("p Projects"), "{screen}");
}

/// However long its text is: two lines of the view stay above it and two
/// below. What does not fit can be moved to.
#[test]
fn a_box_is_never_higher_than_the_screen() {
    let mut m = mission();
    m.desk.size = (80, 24);
    m.desk.press("c");
    let long: Vec<String> = (1..=60).map(|n| format!("word {n}.")).collect();
    m.desk.hud.paste(&long.join("\n"));

    let screen = m.desk.enter();

    let ((_, y), lines) = boxed(&screen, "Comment on");
    assert_eq!((usize::from(y), lines.len()), (2, 20), "{screen}");
    assert!(screen.contains("read to the end"), "{screen}");
    assert!(!screen.contains("y send"), "{screen}");
}

/// A box has room for a few lines from the start: it stays where it is and
/// as high as it is while they are typed, and while they are read again.
#[test]
fn a_box_stays_where_it_is_while_a_short_text_is_typed() {
    let mut m = mission();
    let place = |screen: &str| {
        let (corner, lines) = boxed(screen, "Comment on");
        (corner, lines.len())
    };
    let empty = place(&m.desk.press("c"));
    for line in 1..=5 {
        m.desk.hud.paste(if line == 1 { "word" } else { "\nword" });
        assert_eq!(place(&m.desk.settle()), empty, "at line {line}");
    }
    let screen = m.desk.enter();
    assert!(screen.contains("y send"), "{screen}");
    let ((_, y), lines) = place(&screen);
    assert!(y.abs_diff(empty.0.1) <= 1 && lines.abs_diff(empty.1) <= 1);
}

/// The title of a box is one line. What does not fit is cut, and it is seen
/// that it was.
#[test]
fn a_long_title_is_cut_cleanly() {
    let mut m = mission();
    let title = BeadUpdate::new().title("A title that goes on and on, for ever and a day or two");
    let mut store = m.desk.factory.store("maykr");
    let now = m.desk.factory.now();
    store.update(&Actor::Slayer, &m.one, title, now).unwrap();
    m.desk.pass(2);
    m.desk.select(&m.one.clone());
    m.desk.size = (80, 24);

    let screen = m.desk.press("c");

    let (_, lines) = boxed(&screen, "Comment on");
    let head = &lines[0];
    assert_eq!(head.chars().count(), 76, "{screen}");
    assert!(head.contains("· A title that goes on and on, "), "{screen}");
    assert!(head.ends_with("… ┐"), "{screen}");
}

/// Why the daemon did not do it is read to its last word, at any width.
#[test]
fn a_refusal_is_shown_whole_in_its_box() {
    let mut m = mission();
    let token = m.desk.login.borrow().clone();
    let label = "steer:go".to_owned();
    let bead = m.one.clone();
    let refused = (m.desk.factory)
        .call_as(
            token.as_deref(),
            Some("maykr"),
            Verb::LabelAdd { bead, label },
        )
        .unwrap_err();
    for width in [70, 80, 120] {
        m.desk.size = (width, 24);
        m.desk.select(&m.one.clone());
        m.desk.press("+steer:go");
        m.desk.enter();

        let screen = m.desk.press("y");

        let (_, lines) = boxed(&screen, "Add a label to");
        let says = flat(&lines);
        assert!(
            says.contains(&format!("Not done: {}", refused.message)),
            "{screen}"
        );
        m.desk.key(KeyCode::Esc);
    }
}

/// A question is longer than a title. It is there to its last word while it
/// is answered: at the choice, at a text of one's own and before the yes.
#[test]
fn the_question_is_read_whole_where_it_is_answered() {
    let question = "The parser reads the old form and the new one, and the old form costs a day \
                    each time a key is added. Nobody is known to write it any more, and nobody \
                    has asked. Shall the old form go now, or only with the next version?";
    for (width, height) in [(80, 24), (120, 40), (50, 24)] {
        let mut m = mission();
        let now = m.desk.factory.now();
        let mut store = m.desk.factory.store("maykr");
        let new = NewBead::new(BeadKind::Decision, question);
        let decision = store.create(&Actor::Slayer, new, now).unwrap();
        let options = BeadUpdate::new().set_metadata("options", "now\nlater");
        store
            .update(&Actor::Slayer, &decision, options, now)
            .unwrap();
        store
            .add_label(&Actor::Slayer, &decision, "inbox", now)
            .unwrap();
        m.desk.size = (width, height);
        m.desk.pass(2);
        m.desk.press("i");

        let whole = |screen: &str| {
            let (_, lines) = boxed(screen, "Answer");
            assert!(flat(&lines).contains(question), "{screen}");
            lines
        };
        let choice = whole(&m.desk.press("a"));
        assert!(choice.iter().any(|line| line.contains("│ later ")));
        m.desk.key(KeyCode::End);
        m.desk.enter();
        whole(&m.desk.press("With the next one."));
        let review = whole(&m.desk.enter());
        assert!(review.iter().any(|line| line.contains("y send")));
    }
}
