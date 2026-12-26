//! The browser of the Slayer in the rehearsal: its state and its data
//! layer as they are, the login and the socket of the stage, and a screen
//! in memory. What the Slayer does here they do with keys, and what they
//! know they read from the screen.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maykr_client::{Env, connect};
use maykr_core::{BeadId, Timestamp};
use maykr_hud::{Daemon, Hud, Source, draw};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::KeyCode;

use super::stage::Stage;

pub struct Browser {
    hud: Hud,
    source: Box<dyn Source>,
}

fn now() -> Timestamp {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    Timestamp::from_unix_millis(u64::try_from(since.as_millis()).unwrap())
}

impl Browser {
    pub fn open(env: Env) -> Self {
        let token = env.clone();
        let source = Daemon::new(connect(&env), move || {
            token.token().map_err(|error| error.to_string())
        });
        Self {
            hud: Hud::new(None, now()),
            source: Box::new(source),
        }
    }

    /// Everything the browser asks now is answered. Gives the screen.
    pub fn look(&mut self) -> String {
        for _ in 0..50 {
            self.hud.tick(now());
            let Some(ask) = self.hud.write().or_else(|| self.hud.read()) else {
                break;
            };
            let told = self.source.answer(ask);
            self.hud.told(told);
        }
        let mut terminal = Terminal::new(TestBackend::new(200, 60)).unwrap();
        let mut seen = None;
        terminal
            .draw(|frame| seen = Some(draw(frame, &self.hud)))
            .unwrap();
        self.hud.seen(seen.unwrap());
        let buffer = terminal.backend().buffer();
        let rows = buffer.content.chunks(200);
        let rows = rows.map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>());
        rows.collect::<Vec<_>>().join("\n")
    }

    pub fn key(&mut self, key: KeyCode) -> String {
        self.hud.key(key);
        self.look()
    }

    pub fn press(&mut self, key: char) -> String {
        self.key(KeyCode::Char(key))
    }

    /// Waits until the screen shows a text, and gives the screen.
    pub fn wait(&mut self, stage: &Stage, text: &str, limit: Duration) -> String {
        stage.wait(&format!("on the screen: {text}"), limit, || {
            let screen = self.look();
            screen.contains(text).then_some(screen)
        })
    }

    /// Moves down the beads until the keys act upon this one.
    pub fn select(&mut self, bead: &str) {
        self.press('b');
        self.key(KeyCode::Home);
        for _ in 0..100 {
            if self.bead().is_some_and(|at| at.as_str() == bead) {
                return;
            }
            self.key(KeyCode::Down);
        }
        panic!("{bead} is not on the screen:\n{}", self.look());
    }

    /// Has the browser ask what can be opened in a Project: its line among
    /// the Projects, then `o`. Gives the box with its question.
    pub fn opens_in(&mut self, project: &str) -> String {
        let title = format!("Open a session in {project} ");
        self.press('p');
        self.key(KeyCode::Home);
        for _ in 0..10 {
            let screen = self.press('o');
            if screen.contains(&title) {
                assert!(screen.contains("Shall it be opened?"), "{screen}");
                return screen;
            }
            self.key(KeyCode::Esc);
            self.key(KeyCode::Down);
        }
        panic!("{project} is no line of the Projects:\n{}", self.look());
    }

    fn bead(&self) -> Option<BeadId> {
        self.hud.bead().map(|(_, bead)| bead)
    }

    /// Previews a go on the selected bead, reads it, and says yes.
    pub fn go(&mut self) {
        let preview = self.press('g');
        assert!(preview.contains("y do it"), "{preview}");
        let done = self.press('y');
        assert!(done.contains("Go is on"), "{done}");
    }
}
