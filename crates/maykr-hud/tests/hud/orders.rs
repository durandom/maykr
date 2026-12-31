//! Answers come when they come: late, lost, and those of the reads and of
//! the writes in any order. Whatever happens, only a yes opens a session
//! and only Enter goes to one.

use std::collections::VecDeque;

use maykr_core::harness::Choice;
use maykr_hud::{Ask, Told};
use maykr_testkit::FakeProjects;
use ratatui::crossterm::event::KeyCode;

use super::sessions::board;
use super::{Fault, Mission, parsed};

/// Numbers that are the same in every run.
struct Dice(u64);

impl Dice {
    fn throw(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % 1_000_003).unwrap() % sides
    }
}

const KEYS: [KeyCode; 22] = [
    KeyCode::Char('o'),
    KeyCode::Char('o'),
    KeyCode::Char('o'),
    KeyCode::Char('y'),
    KeyCode::Char('y'),
    KeyCode::Char('y'),
    KeyCode::Char('S'),
    KeyCode::Char('S'),
    KeyCode::Char('p'),
    KeyCode::Char('b'),
    KeyCode::Char('i'),
    KeyCode::Char('r'),
    KeyCode::Char('g'),
    KeyCode::Esc,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Down,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Home,
    KeyCode::Enter,
    KeyCode::Enter,
];

/// The way of the loop around the state: what is to be sent goes into the
/// queue of its thread, then the screen is drawn. Gives what was written.
fn turn(
    m: &mut Mission,
    writes: &mut VecDeque<Ask>,
    reads: &mut VecDeque<Ask>,
) -> (Option<Ask>, String) {
    m.desk.hud.tick(m.desk.factory.now());
    let written = m.desk.hud.write();
    writes.extend(written.clone());
    reads.extend(m.desk.hud.read());
    assert!(reads.len() <= 1, "two reads at once: {reads:?}");
    (written, m.desk.screen())
}

#[test]
fn only_a_yes_opens_and_only_enter_goes_in_whatever_order_the_answers_come() {
    let (mut opened, mut went) = (0, 0);
    for seed in 1..=6 {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let (mut m, _) = board();
        let factory = m.desk.factory.clone();
        lets_open(&factory.projects);
        let (mut writes, mut reads) = (VecDeque::new(), VecDeque::new());
        m.desk.size = (80, 24);
        // Half of them begin where Enter goes to a session.
        let mut screen = m.desk.press(if seed % 2 == 0 { "S" } else { "b" });
        for _ in 0..100 {
            let mut key = None;
            match dice.throw(8) {
                0..=3 => {
                    key = Some(KEYS[dice.throw(KEYS.len())]);
                    m.desk.hud.key(key.unwrap());
                }
                4 => answer(&mut m, &mut reads),
                5 | 6 => answer(&mut m, &mut writes),
                _ => match dice.throw(6) {
                    0 => factory.fault.set(Some(Fault::AnswerLost)),
                    1 => factory.fault.set(Some(Fault::Gone)),
                    2 => factory
                        .clock
                        .set(factory.clock.get() + u64::try_from(dice.throw(20)).unwrap()),
                    3 => {
                        let apps: &[&str] = if dice.throw(2) == 0 { &["laptop"] } else { &[] };
                        factory.projects.mux().shows(&parsed("ganymede"), apps);
                    }
                    _ => factory.fault.set(None),
                },
            }
            let (written, now) = turn(&mut m, &mut writes, &mut reads);
            match &written {
                Some(Ask::Open {
                    project,
                    role,
                    harness,
                    yolo,
                    interactive,
                }) => {
                    opened += 1;
                    assert_eq!(key, Some(KeyCode::Char('y')), "seed {seed}:\n{screen}");
                    let yolo = if *yolo { "on" } else { "off" };
                    let title = format!("Open a session in {project} ");
                    assert!(
                        screen.contains(&title),
                        "seed {seed}: {written:?}\n{screen}"
                    );
                    let named = [
                        ("role", role.as_str()),
                        ("harness", harness),
                        ("interactive", if *interactive { "on" } else { "off" }),
                        ("yolo", yolo),
                    ];
                    for (name, chosen) in named {
                        let on_screen = chosen_on(&screen, name);
                        assert_eq!(on_screen, Some(chosen), "seed {seed}:\n{screen}");
                    }
                }
                Some(Ask::Switch(_)) => {
                    went += 1;
                    assert_eq!(key, Some(KeyCode::Enter), "seed {seed}:\n{screen}");
                }
                _ => {}
            }
            screen = now;
        }
        // Everything is answered in the end, and nothing waits for ever.
        factory.fault.set(None);
        for _ in 0..40 {
            answer(&mut m, &mut writes);
            answer(&mut m, &mut reads);
            factory.clock.set(factory.clock.get() + 1);
            (_, screen) = turn(&mut m, &mut writes, &mut reads);
        }
        for waits in [
            "On its way",
            "asking an app",
            "Asking what",
            "The daemon cannot be reached",
        ] {
            assert!(!screen.contains(waits), "seed {seed}: {waits}\n{screen}");
        }
    }
    // It was tried, and not only walked past.
    assert!(opened > 0 && went > 0, "{opened} opened, {went} went");
}

/// What the box says is chosen on a line of it, with its arrows or without.
fn chosen_on<'a>(screen: &'a str, name: &str) -> Option<&'a str> {
    screen.lines().find_map(|line| {
        let mut words = line.split(['│', ' ', '‹']).filter(|word| !word.is_empty());
        words.find(|word| *word == name)?;
        words.next()
    })
}

fn answer(m: &mut Mission, asks: &mut VecDeque<Ask>) {
    if let Some(ask) = asks.pop_front() {
        let told: Told = m.desk.source.answer(ask);
        m.desk.hud.told(told);
    }
}

/// Two roles, each on two harnesses.
fn lets_open(projects: &FakeProjects) {
    projects.configure_openings(&parsed("maykr"), |openings| {
        for (role, choice) in [("uac", ("alpha", true)), ("pm", ("beta", false))] {
            let choice = Choice {
                interactive: true,
                harness: choice.0.to_owned(),
                yolo: choice.1,
            };
            openings.insert(
                parsed(role),
                maykr_api::MayOpen {
                    interactive: true,
                    harness: choice.harness,
                    harnesses: vec!["alpha".to_owned(), "beta".to_owned()],
                    yolo: choice.yolo,
                    refused: Default::default(),
                },
            );
        }
    });
}
