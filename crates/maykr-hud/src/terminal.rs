//! The loop around the state: the terminal, the clock, and two threads
//! that carry what is asked to the daemon.
//!
//! The daemon may take long to answer. Nothing here waits for it: the keys
//! go on, and the head of the screen says how old it is. Reads and writes
//! have a thread each, so a hold does not wait behind a slow read here.

use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maykr_core::Timestamp;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;

use crate::ask::{Ask, Source, Told};
use crate::{Hud, Newer, draw};

/// How long the loop waits for a key before it looks at the clock and at
/// what was told.
const LOOK: Duration = Duration::from_millis(100);

/// Sketch: names the program that hides the layer the browser runs in.
pub const HIDE: &str = "MAYKR_HUD_HIDE";

fn now() -> Timestamp {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let millis = since.unwrap_or_default().as_millis();
    Timestamp::from_unix_millis(u64::try_from(millis).unwrap_or(u64::MAX))
}

/// A thread that answers one ask after the other. It makes its own source:
/// a transport need not go from one thread to another.
fn carrier<S: Source>(
    source: impl FnOnce() -> S + Send + 'static,
    told: Sender<Told>,
) -> Sender<Ask> {
    let (asks, asked) = channel();
    thread::spawn(move || {
        let mut source = source();
        for ask in asked {
            if told.send(source.answer(ask)).is_err() {
                return;
            }
        }
    });
    asks
}

/// Runs the browser on this process's terminal until the Slayer quits.
/// `source` makes a way to the daemon; it is called once per thread.
/// `newer` watches the file the program came from, where that is known.
pub fn run<S: Source>(
    project: Option<maykr_core::ProjectKey>,
    mut newer: Option<Newer>,
    source: impl Fn() -> S + Clone + Send + 'static,
) -> io::Result<()> {
    let (tell, told) = channel();
    let reads = carrier(source.clone(), tell.clone());
    let writes = carrier(source, tell);
    let mut terminal = ratatui::try_init()?;
    let ready = execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste).and_then(|()| {
        match std::env::var_os(HIDE) {
            Some(_) => execute!(io::stdout(), event::EnableFocusChange),
            None => Ok(()),
        }
    });
    let done = ready.and_then(|()| {
        let mut hud = Hud::new(project, now());
        if std::env::var_os(HIDE).is_some() {
            let built = std::env::current_exe().and_then(std::fs::metadata);
            let built = built.and_then(|file| file.modified()).ok();
            let built = built.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
            let built = built.and_then(|at| u64::try_from(at.as_millis()).ok());
            // The Project of the session he came from, else the last one he had open.
            let from = std::env::var("MAYKR_HUD_FROM").ok();
            let last = std::env::var_os("MAYKR_HUD_LAST").map(std::fs::read_to_string);
            let last = last.and_then(Result::ok);
            let wanted = from.into_iter().chain(last);
            let wanted = wanted.map(|key| key.trim().to_owned()).collect();
            hud.in_layer(built.map(Timestamp::from_unix_millis), wanted);
        }
        let ways = (&reads, &writes, &told);
        turn(&mut terminal, hud, ways, newer.as_mut())
    });
    let left = execute!(io::stdout(), DisableBracketedPaste, DisableMouseCapture).and_then(|()| {
        match std::env::var_os(HIDE) {
            Some(_) => execute!(io::stdout(), event::DisableFocusChange),
            None => Ok(()),
        }
    });
    ratatui::try_restore()?;
    done.and(left)
}

fn turn(
    terminal: &mut DefaultTerminal,
    mut hud: Hud,
    (reads, writes, told): (&Sender<Ask>, &Sender<Ask>, &Receiver<Told>),
    mut newer: Option<&mut Newer>,
) -> io::Result<()> {
    let gone = |_| io::Error::other("a thread of the browser has ended");
    let mut last = None;
    while !hud.over() {
        if hud.opened_project() != last.as_ref()
            && let Some(file) = std::env::var_os("MAYKR_HUD_LAST")
        {
            last = hud.opened_project().cloned();
            if let Some(key) = &last {
                let _ = std::fs::write(file, key.as_str());
            }
        }
        // Sketch: a program hides the layer this terminal lies in.
        if hud.take_hide()
            && let Some(program) = std::env::var_os(HIDE)
        {
            let quiet = || std::process::Stdio::null();
            let mut hiding = std::process::Command::new(program);
            hiding.stdin(quiet()).stdout(quiet()).stderr(quiet());
            if let Ok(mut child) = hiding.spawn() {
                thread::spawn(move || child.wait());
            }
        }
        hud.tick(now());
        if let Some(newer) = &mut newer
            && newer.look(now())
        {
            hud.newer(newer.again);
        }
        for told in told.try_iter() {
            hud.told(told);
        }
        if let Some(ask) = hud.write() {
            writes.send(ask).map_err(gone)?;
        }
        if let Some(ask) = hud.read() {
            reads.send(ask).map_err(gone)?;
        }
        let mut seen = None;
        terminal.draw(|frame| seen = Some(draw(frame, &hud)))?;
        if let Some(seen) = seen {
            hud.seen(seen);
        }
        if event::poll(LOOK)? && !input(&mut hud, event::read()?) {
            return Ok(());
        }
    }
    Ok(())
}

/// Hands one event of the terminal to the state. `false`: leave at once.
fn input(hud: &mut Hud, event: Event) -> bool {
    match event {
        Event::Key(KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
            ..
        }) => {
            if (modifiers - KeyModifiers::SHIFT).is_empty() {
                hud.key(code);
            } else if modifiers == KeyModifiers::CONTROL {
                hud.chord(code);
            }
            // The way out of everything, a write that is on its way too.
            return !(modifiers == KeyModifiers::CONTROL && code == KeyCode::Char('c'));
        }
        Event::Paste(text) => hud.paste(&text),
        Event::FocusGained => hud.looks(true),
        Event::FocusLost => hud.looks(false),
        Event::Mouse(mouse) => match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => hud.click(mouse.column, mouse.row),
            MouseEventKind::ScrollUp => hud.wheel(mouse.column, mouse.row, false),
            MouseEventKind::ScrollDown => hud.wheel(mouse.column, mouse.row, true),
            _ => {}
        },
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(hud: &mut Hud, code: KeyCode, modifiers: KeyModifiers) -> bool {
        input(hud, Event::Key(KeyEvent::new(code, modifiers)))
    }

    /// With the control key a letter edits the line that is typed. It is
    /// never the letter itself.
    #[test]
    fn a_control_key_edits_the_path_and_is_no_letter_of_it() {
        let mut hud = Hud::new(None, now());
        for letter in "n~/work/old".chars() {
            assert!(press(&mut hud, KeyCode::Char(letter), KeyModifiers::NONE));
        }

        assert!(press(&mut hud, KeyCode::Char('w'), KeyModifiers::CONTROL));

        let path = |hud: &Hud| hud.newproject.as_ref().expect("the box").path.text();
        assert_eq!(path(&hud), "~/work/");
        // Another key held with it is another chord, and changes nothing.
        let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert!(press(&mut hud, KeyCode::Char('u'), both));
        assert_eq!(path(&hud), "~/work/");
        // The way out of everything.
        assert!(!press(&mut hud, KeyCode::Char('c'), KeyModifiers::CONTROL));
    }
}
