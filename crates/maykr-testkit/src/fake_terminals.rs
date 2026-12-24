use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{
    ArenaName, Attached, Dialog, InputBox, Program, ProgramStatus, Seen, Sent, SessionState,
    SessionView, TerminalError, TerminalId, Terminals, Told,
};

use crate::mux_contract::Shown;
use crate::terminals_contract::{Opened, TerminalsBench};

/// Terminals in memory: the ones a person opened, which no mux of the
/// daemon started. They pass the contract in `terminals_contract`.
///
/// A clone is a second handle to the same terminals. Through its handle a
/// test does what the facade has no verb for: it opens a terminal and
/// closes it, lets its program draw a screen or quit, and starts the
/// server of an Arena again.
///
/// A terminal is opened with a program in front that is at rest before an
/// empty input box, and a shell below it.
#[derive(Debug, Clone, Default)]
pub struct FakeTerminals {
    inner: Rc<RefCell<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    terminals: BTreeMap<(ArenaName, String), FakeTerminal>,
    unreachable: BTreeSet<ArenaName>,
    /// How often the server of an Arena was started again.
    restarts: BTreeMap<ArenaName, u32>,
}

#[derive(Debug)]
struct FakeTerminal {
    instance: String,
    /// The program in front.
    program: Program,
    shown: Shown,
    /// Counts what changed the screen: what a view saw is its number.
    drawn: u64,
    /// What the program in front was handed, in order.
    sent: Vec<String>,
}

/// What the program a person starts in a terminal is called here.
const HARNESS: &str = "harness";

/// What is in front once that program is gone.
const SHELL: &str = "sh";

impl FakeTerminal {
    fn seen(&self) -> Seen {
        Seen::new(self.drawn.to_string())
    }

    fn is(&self, id: &TerminalId) -> bool {
        self.instance == id.instance
    }

    fn in_front(&self, id: &TerminalId) -> bool {
        self.program == id.program
    }
}

impl Inner {
    fn reach(&self, arena: &ArenaName) -> Result<(), TerminalError> {
        if self.unreachable.contains(arena) {
            return Err(TerminalError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it off the network".to_owned(),
            });
        }
        Ok(())
    }

    fn instance(&self, arena: &ArenaName) -> String {
        let restarts = self.restarts.get(arena).copied().unwrap_or(0);
        format!("{arena}-{restarts}")
    }

    /// The terminal `id` names, while it is the one that was found.
    fn held(&mut self, arena: &ArenaName, id: &TerminalId) -> Option<&mut FakeTerminal> {
        let terminal = self.terminals.get_mut(&(arena.clone(), id.name.clone()));
        terminal.filter(|terminal| terminal.is(id))
    }
}

impl FakeTerminals {
    /// No terminal, and every Arena can be reached.
    pub fn new() -> Self {
        Self::default()
    }

    fn with<V>(&self, arena: &ArenaName, name: &str, change: impl FnOnce(&mut FakeTerminal) -> V) {
        let mut inner = self.inner.borrow_mut();
        if let Some(terminal) = inner.terminals.get_mut(&(arena.clone(), name.to_owned())) {
            change(terminal);
        }
    }

    /// A person opens a terminal called `name` in the Arena and starts a
    /// program in it, whose process id is `pid`.
    pub fn open(&self, arena: &ArenaName, name: &str, pid: u32) {
        let mut inner = self.inner.borrow_mut();
        let terminal = FakeTerminal {
            instance: inner.instance(arena),
            program: Program {
                pid,
                name: HARNESS.to_owned(),
            },
            shown: Shown::EmptyInput,
            drawn: 0,
            sent: Vec::new(),
        };
        (inner.terminals).insert((arena.clone(), name.to_owned()), terminal);
    }

    /// The terminal is closed.
    pub fn close(&self, arena: &ArenaName, name: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.terminals.remove(&(arena.clone(), name.to_owned()));
    }

    /// The program in front of the terminal draws a screen.
    pub fn show(&self, arena: &ArenaName, name: &str, shown: Shown) {
        self.with(arena, name, |terminal| {
            terminal.shown = shown;
            terminal.drawn += 1;
        });
    }

    /// The program in front of the terminal quits. What it drew last stays
    /// on the screen, and the shell below it is in front.
    pub fn quit(&self, arena: &ArenaName, name: &str) {
        self.with(arena, name, |terminal| {
            terminal.program = Program {
                pid: terminal.program.pid.saturating_add(1),
                name: SHELL.to_owned(),
            };
        });
    }

    /// The server of the Arena is started again and brings every terminal
    /// back under its name, with a shell in it: each is another terminal.
    pub fn restart(&self, arena: &ArenaName) {
        let mut inner = self.inner.borrow_mut();
        *inner.restarts.entry(arena.clone()).or_insert(0) += 1;
        let instance = inner.instance(arena);
        for ((at, _), terminal) in &mut inner.terminals {
            if at == arena {
                terminal.instance = instance.clone();
                terminal.program = Program {
                    pid: terminal.program.pid.saturating_add(1),
                    name: SHELL.to_owned(),
                };
                terminal.shown = Shown::Output;
                terminal.drawn += 1;
            }
        }
    }

    /// Takes the Arena off the network. Its terminals stay as they are.
    pub fn make_unreachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.insert(arena.clone());
    }

    /// Brings the Arena back.
    pub fn make_reachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.remove(arena);
    }

    /// The texts that were typed into the terminal, in order. Empty when
    /// there is none of that name.
    pub fn sent(&self, arena: &ArenaName, name: &str) -> Vec<String> {
        let inner = self.inner.borrow();
        let terminal = inner.terminals.get(&(arena.clone(), name.to_owned()));
        terminal.map_or_else(Vec::new, |terminal| terminal.sent.clone())
    }
}

impl Terminals for FakeTerminals {
    fn find(
        &self,
        arena: &ArenaName,
        name: &str,
        under: &[u32],
    ) -> Result<Option<TerminalId>, TerminalError> {
        let inner = self.inner.borrow();
        inner.reach(arena)?;
        let terminal = inner.terminals.get(&(arena.clone(), name.to_owned()));
        let found = terminal.filter(|terminal| under.contains(&terminal.program.pid));
        Ok(found.map(|terminal| TerminalId {
            name: name.to_owned(),
            instance: terminal.instance.clone(),
            program: terminal.program.clone(),
        }))
    }

    fn state(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionState {
        let mut inner = self.inner.borrow_mut();
        if let Err(error) = inner.reach(arena) {
            return SessionState::Unknown {
                reason: error.to_string(),
            };
        }
        match inner.held(arena, terminal) {
            Some(_) => SessionState::Running,
            None => SessionState::Absent,
        }
    }

    fn view(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionView {
        let state = self.state(arena, terminal);
        let mut inner = self.inner.borrow_mut();
        let Some(held) = inner.held(arena, terminal) else {
            return SessionView::unknown(state);
        };
        // What stands on the screen is what the program before left there.
        if !held.in_front(terminal) {
            return SessionView::unknown(state);
        }
        let now = Some(Duration::ZERO);
        let input = match held.shown {
            Shown::EmptyInput | Shown::Suggestion => InputBox::Empty,
            Shown::Draft => InputBox::Draft,
            Shown::Dialog(_) | Shown::Output => InputBox::Unknown,
        };
        let dialog = match held.shown {
            Shown::Dialog(kind) => Dialog::Open(kind),
            _ => Dialog::None,
        };
        SessionView {
            state,
            status: Told::by_tool(ProgramStatus::Idle, now),
            // Nobody looks, as far as this mux can tell.
            attached: Told::by_tool(Attached::No, now),
            input: match input {
                InputBox::Unknown => Told::by_nobody(InputBox::Unknown),
                input => Told::by_tool(input, now),
            },
            dialog: Told::by_tool(dialog, now),
            seen: Some(held.seen()),
        }
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        terminal: &TerminalId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, TerminalError> {
        let mut inner = self.inner.borrow_mut();
        inner.reach(arena)?;
        let Some(held) = inner.held(arena, terminal) else {
            return Err(TerminalError::Gone {
                name: terminal.name.clone(),
            });
        };
        if !held.in_front(terminal) || held.seen() != *seen {
            return Ok(Sent::Changed);
        }
        held.sent.push(text.to_owned());
        held.drawn += 1;
        Ok(Sent::Typed)
    }
}

/// The fake on the bench of the Terminals contract: two Arenas, one of
/// them off the network.
#[derive(Debug)]
pub struct FakeTerminalsBench {
    terminals: FakeTerminals,
    opened: u32,
}

impl FakeTerminalsBench {
    pub fn new() -> Self {
        let bench = Self {
            terminals: FakeTerminals::new(),
            opened: 0,
        };
        bench.terminals.make_unreachable(&bench.unreachable_arena());
        bench
    }
}

impl Default for FakeTerminalsBench {
    fn default() -> Self {
        Self::new()
    }
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

impl TerminalsBench for FakeTerminalsBench {
    fn terminals(&mut self) -> &mut dyn Terminals {
        &mut self.terminals
    }

    fn arena(&self) -> ArenaName {
        arena("ganymede")
    }

    fn unreachable_arena(&self) -> ArenaName {
        arena("nereid")
    }

    fn open(&mut self) -> Opened {
        self.opened += 1;
        let opened = Opened {
            name: format!("terminal:{}", self.opened),
            program: 1000 + self.opened * 10,
        };
        (self.terminals).open(&self.arena(), &opened.name, opened.program);
        opened
    }

    fn close(&mut self, name: &str) {
        self.terminals.close(&self.arena(), name);
    }

    fn show(&mut self, name: &str, shown: Shown) {
        self.terminals.show(&self.arena(), name, shown);
    }

    fn quit(&mut self, name: &str) {
        self.terminals.quit(&self.arena(), name);
    }

    fn received(&mut self, name: &str, text: &str) -> bool {
        let sent = self.terminals.sent(&self.arena(), name);
        sent.iter().any(|sent| sent == text)
    }
}
