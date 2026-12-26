//! The box "New Project": a path is typed, the daemon looks at it, and
//! what it proposes can be changed before the onboarding session is opened.
//! And the question before such a session is ended.
//!
//! Nothing is asked here but what the opening needs. The rest of the
//! onboarding happens in the session.

use maykr_api::{OnboardAsk, OnboardLookView, OnboardOpenedView, secret_in};
use maykr_core::{ArenaName, ProjectKey};
use ratatui::crossterm::event::KeyCode;

use crate::ask::{Ask, Trouble};
use crate::words;

/// One line of text that is typed, and where the next letter goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Typed {
    text: Vec<char>,
    /// How many letters stand before the cursor.
    at: usize,
}

impl Typed {
    /// A text, with the cursor behind it.
    pub fn of(text: &str) -> Self {
        let text: Vec<char> = text.chars().collect();
        let at = text.len();
        Self { text, at }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// What stands before the cursor, and what behind it.
    pub fn sides(&self) -> (String, String) {
        let (before, after) = self.text.split_at(self.at);
        (before.iter().collect(), after.iter().collect())
    }

    /// Typed or pasted text goes where the cursor is. It is one line:
    /// nothing a terminal would obey gets in.
    pub fn add(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            self.text.insert(self.at, c);
            self.at += 1;
        }
    }

    /// A key that edits. Says whether it was one.
    pub fn key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Char(c) => self.add(&c.to_string()),
            KeyCode::Left => self.at = self.at.saturating_sub(1),
            KeyCode::Right => self.at = (self.at + 1).min(self.text.len()),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = self.text.len(),
            KeyCode::Backspace if self.at > 0 => {
                self.at -= 1;
                self.text.remove(self.at);
            }
            KeyCode::Delete if self.at < self.text.len() => {
                self.text.remove(self.at);
            }
            KeyCode::Backspace | KeyCode::Delete => {}
            _ => return false,
        }
        true
    }

    /// A key that was pressed with the control key: to the ends of the
    /// line (`a`, `e`), a letter (`b`, `f`, `d`), a word back (`w`), and
    /// all of one side (`u`, `k`).
    pub fn chord(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('a') => self.at = 0,
            KeyCode::Char('e') => self.at = self.text.len(),
            KeyCode::Char('b') => self.at = self.at.saturating_sub(1),
            KeyCode::Char('f') => self.at = (self.at + 1).min(self.text.len()),
            KeyCode::Char('d') => {
                self.key(KeyCode::Delete);
            }
            KeyCode::Char('u') => {
                self.text.drain(..self.at);
                self.at = 0;
            }
            KeyCode::Char('k') => self.text.truncate(self.at),
            KeyCode::Char('w') => {
                // The blanks and the slash before the cursor go with the
                // word before them: a path loses its last part.
                let ends = |c: &char| *c == '/' || c.is_whitespace();
                let before = &self.text[..self.at];
                let word = before.iter().rposition(|c| !ends(c)).map_or(0, |at| at + 1);
                let from = before[..word].iter().rposition(ends).map_or(0, |at| at + 1);
                self.text.drain(from..self.at);
                self.at = from;
            }
            _ => {}
        }
    }
}

/// The lines of the box, from the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Path,
    Key,
    Remote,
    Base,
    Arena,
    Old,
    Harness,
    Yolo,
}

impl Entry {
    pub const ALL: [Self; 8] = [
        Self::Path,
        Self::Key,
        Self::Remote,
        Self::Base,
        Self::Arena,
        Self::Old,
        Self::Harness,
        Self::Yolo,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Key => "key",
            Self::Remote => "remote",
            Self::Base => "base",
            Self::Arena => "arena",
            Self::Old => "old beads",
            Self::Harness => "harness",
            Self::Yolo => "yolo",
        }
    }

    /// Whether what stands on the line is typed, and not chosen.
    pub const fn typed(self) -> bool {
        matches!(self, Self::Path | Self::Key | Self::Base)
    }
}

/// What the old beads do when the Slayer says so.
pub const BRING: &str = "bring them";
pub const LEAVE_THEM: &str = "leave them";

/// A look as it was asked for: what came of it is of this one, or of none.
pub type Look = (String, Option<ArenaName>, Option<ProjectKey>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Onboards {
    /// The Slayer types and chooses.
    Fill,
    /// The daemon looks at the path.
    Looking(Look),
    /// The opening is on its way.
    Sent,
    /// What the daemon said, when no app was asked to show the session.
    Open(Box<OnboardOpenedView>),
}

/// A repository on its way from a path to its onboarding session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub path: Typed,
    pub key: Typed,
    pub base: Typed,
    /// What the daemon found at the path as it stands there. `None`: it
    /// has not looked, or the path or the Arena is another one since.
    pub found: Option<Box<OnboardLookView>>,
    /// Every Arena the daemon said it onboards in.
    pub arenas: Vec<ArenaName>,
    /// The one chosen. `None`: the daemon's first.
    pub arena: Option<ArenaName>,
    pub remote: String,
    /// The old beads come along.
    pub bring: bool,
    pub harness: String,
    pub yolo: bool,
    /// The line the keys act upon, by its place among those shown.
    pub line: usize,
    /// The line is being typed in: what stood there before.
    pub typing: Option<String>,
    pub stage: Onboards,
    /// What stands against going on.
    pub error: Option<String>,
    /// The path the daemon looked at last.
    looked: String,
}

impl NewProject {
    /// The box as it opens: the path is typed first.
    pub fn new() -> Self {
        Self {
            path: Typed::default(),
            key: Typed::default(),
            base: Typed::default(),
            found: None,
            arenas: Vec::new(),
            arena: None,
            remote: String::new(),
            bring: false,
            harness: String::new(),
            yolo: false,
            line: 0,
            typing: Some(String::new()),
            stage: Onboards::Fill,
            error: None,
            looked: String::new(),
        }
    }

    /// What was found, when a session can be opened for it.
    pub fn usable(&self) -> Option<&OnboardLookView> {
        let found = self.found.as_deref()?;
        (found.refused.is_none() && found.open.is_none()).then_some(found)
    }

    /// The key of the session that is open for this checkout already.
    pub fn open(&self) -> Option<&ProjectKey> {
        self.found.as_deref()?.open.as_ref()
    }

    /// The lines that are shown: the path alone until the daemon found a
    /// checkout a session can be opened in; the Arena beside it when there
    /// is another one to look at.
    pub fn entries(&self) -> Vec<Entry> {
        if self.usable().is_some() {
            return Entry::ALL.to_vec();
        }
        let mut entries = vec![Entry::Path];
        if self.arenas.len() > 1 {
            entries.push(Entry::Arena);
        }
        entries
    }

    /// The line the keys act upon.
    pub fn entry(&self) -> Entry {
        let entries = self.entries();
        entries[self.line.min(entries.len() - 1)]
    }

    pub fn typed(&self, entry: Entry) -> Option<&Typed> {
        match entry {
            Entry::Path => Some(&self.path),
            Entry::Key => Some(&self.key),
            Entry::Base => Some(&self.base),
            _ => None,
        }
    }

    /// The text of the line that is typed in.
    pub fn typed_mut(&mut self) -> Option<&mut Typed> {
        self.typing.as_ref()?;
        match self.entry() {
            Entry::Path => Some(&mut self.path),
            Entry::Key => Some(&mut self.key),
            Entry::Base => Some(&mut self.base),
            _ => None,
        }
    }

    /// Begins to type in the line, behind what stands there.
    pub fn begin(&mut self) {
        let entry = self.entry();
        let text = self.typed(entry).map(Typed::text);
        if let Some(text) = text {
            self.typing = Some(text);
            self.error = None;
            if let Some(typed) = self.typed_mut() {
                typed.key(KeyCode::End);
            }
        }
    }

    /// Takes back what was typed in the line.
    pub fn take_back(&mut self) {
        let before = self.typing.clone();
        if let (Some(before), Some(typed)) = (before, self.typed_mut()) {
            *typed = Typed::of(&before);
        }
        self.typing = None;
        self.error = None;
    }

    /// The path is another one than the daemon looked at: what it found
    /// there is not what is at this one.
    pub fn stale(&mut self) {
        if self.path.text().trim() != self.looked {
            self.found = None;
            self.line = 0;
        }
    }

    /// The question to the daemon for what stands in the box now: the path,
    /// the Arena when one was chosen, and the key when one was typed for
    /// the checkout that was found. Says why not when nothing can be asked.
    pub fn look(&mut self) -> Result<Ask, String> {
        let path = self.path.text().trim().to_owned();
        if path.is_empty() {
            return Err("No path is typed yet.".to_owned());
        }
        let key = self.key.text().trim().to_owned();
        let same = self.usable().is_some() && path == self.looked;
        let key = if same && !key.is_empty() {
            let parsed = key.parse::<ProjectKey>();
            Some(parsed.map_err(|error| format!("`{key}` is no key: {error}"))?)
        } else {
            None
        };
        let look = (path, self.arena.clone(), key);
        self.stage = Onboards::Looking(look.clone());
        self.error = None;
        let (path, arena, key) = look;
        Ok(Ask::Look { path, arena, key })
    }

    /// What the daemon said of a look. Only the one that is waited for
    /// counts.
    pub fn looked(&mut self, asked: &Look, told: Result<Box<OnboardLookView>, Trouble>) {
        if self.stage != Onboards::Looking(asked.clone()) {
            return;
        }
        self.stage = Onboards::Fill;
        match told {
            Ok(found) => self.fill(&asked.0, found),
            Err(why) => {
                let was = self.entry();
                self.error = Some(why.to_string());
                self.found = None;
                // What is wrong is the path, unless another Arena was
                // chosen: then the choice stays where it is.
                let entries = self.entries();
                let arena = entries.iter().position(|entry| *entry == Entry::Arena);
                match arena.filter(|_| was == Entry::Arena) {
                    Some(line) => {
                        self.line = line;
                        self.typing = None;
                    }
                    None => {
                        self.line = 0;
                        self.typing = Some(self.path.text());
                    }
                }
            }
        }
    }

    /// Takes what the daemon proposes. What the Slayer chose for the same
    /// checkout stays, as far as it can still be chosen.
    fn fill(&mut self, path: &str, found: Box<OnboardLookView>) {
        let before = self.usable();
        let same = before.is_some_and(|before| {
            before.checkout.top == found.checkout.top && before.arena == found.arena
        });
        let was = self.entry();
        let remotes = &found.checkout.remotes;
        let has = |name: &str| remotes.iter().any(|remote| remote.name == name);
        if !(same && has(&self.remote)) {
            self.remote = found.remote.clone().unwrap_or_default();
        }
        if !same || self.base.text().trim().is_empty() {
            self.base = Typed::of(&found.base);
        }
        if !same {
            self.bring = found.checkout.old.is_some();
            self.yolo = found.yolo;
        }
        if !(same && found.harnesses.contains(&self.harness)) {
            let first = if found.harnesses.contains(&found.harness) {
                None
            } else {
                found.harnesses.first()
            };
            self.harness = first.unwrap_or(&found.harness).clone();
        }
        let key = found.key.as_ref().map(ToString::to_string);
        self.key = Typed::of(&key.unwrap_or_default());
        self.arenas.clone_from(&found.arenas);
        self.arena = Some(found.arena.clone());
        path.clone_into(&mut self.looked);
        let refused = found.refused.is_some();
        self.found = Some(found);
        self.error = None;
        // From the path the way goes on to what can be chosen; a line that
        // was changed stays the line.
        let entries = self.entries();
        let to = if was == Entry::Path { Entry::Key } else { was };
        self.line = entries.iter().position(|entry| *entry == to).unwrap_or(0);
        // A checkout no session can be opened in: the path is typed on.
        self.typing = (refused && self.line == 0).then(|| self.path.text());
    }

    /// What there is to choose from on a line, and what is chosen.
    pub fn choices(&self, entry: Entry) -> (Vec<String>, String) {
        let found = self.found.as_deref();
        match entry {
            Entry::Path | Entry::Key | Entry::Base => {
                let text = self.typed(entry).map(Typed::text);
                (Vec::new(), text.unwrap_or_default())
            }
            Entry::Remote => {
                let remotes = found.map(|found| found.checkout.remotes.as_slice());
                let names = remotes.unwrap_or_default().iter();
                let names = names.map(|remote| remote.name.clone());
                (names.collect(), self.remote.clone())
            }
            Entry::Arena => {
                let arenas = self.arenas.iter().map(ToString::to_string).collect();
                let chosen = self.arena.as_ref().or(self.arenas.first());
                (arenas, chosen.map(ToString::to_string).unwrap_or_default())
            }
            Entry::Old if found.is_some_and(|found| found.checkout.old.is_some()) => {
                let chosen = if self.bring { BRING } else { LEAVE_THEM };
                let both = vec![BRING.to_owned(), LEAVE_THEM.to_owned()];
                (both, chosen.to_owned())
            }
            Entry::Old => (Vec::new(), "none".to_owned()),
            Entry::Harness => {
                let harnesses = found.map(|found| found.harnesses.clone());
                (harnesses.unwrap_or_default(), self.harness.clone())
            }
            Entry::Yolo => {
                let both = vec!["off".to_owned(), "on".to_owned()];
                (both, words::on_or_off(self.yolo).to_owned())
            }
        }
    }

    /// Takes the next choice of the line, or the one before; behind the
    /// last comes the first. Says whether anything is another one now.
    pub fn change(&mut self, forward: bool) -> bool {
        let entry = self.entry();
        let (choices, chosen) = self.choices(entry);
        let of = choices.len();
        let at = choices.iter().position(|choice| *choice == chosen);
        let next = match at {
            Some(at) if forward => (at + 1) % of,
            Some(at) => (at + of - 1) % of,
            None => 0,
        };
        if of == 0 || at == Some(next) {
            return false;
        }
        match entry {
            Entry::Remote => self.remote.clone_from(&choices[next]),
            Entry::Arena => self.arena = self.arenas.get(next).cloned(),
            Entry::Old => self.bring = !self.bring,
            Entry::Harness => self.harness.clone_from(&choices[next]),
            Entry::Yolo => self.yolo = !self.yolo,
            Entry::Path | Entry::Key | Entry::Base => return false,
        }
        true
    }

    /// Why a yes would not count, in the daemon's words.
    pub fn problem(&self) -> Option<String> {
        let found = self.usable()?;
        let mut remotes = found.checkout.remotes.iter();
        let chosen = remotes.find(|remote| remote.name == self.remote);
        let key = found.key_problem.clone();
        key.or_else(|| chosen.and_then(secret_in))
    }

    /// What is sent for it: everything as it is on the screen. For a
    /// checkout that is being onboarded only the path: nothing is chosen
    /// for a session that is open.
    pub fn ask(&self) -> OnboardAsk {
        let path = self.path.text().trim().to_owned();
        let Some(found) = self.usable() else {
            return OnboardAsk {
                path,
                arena: self.arena.clone(),
                ..OnboardAsk::default()
            };
        };
        OnboardAsk {
            path,
            arena: self.arena.clone(),
            key: found.key.clone(),
            remote: Some(self.remote.clone()),
            base: Some(self.base.text().trim().to_owned()),
            old_beads: found.checkout.old.as_ref().map(|_| self.bring),
            harness: Some(self.harness.clone()),
            yolo: Some(self.yolo),
            asked_from: None,
        }
    }
}

impl Default for NewProject {
    fn default() -> Self {
        Self::new()
    }
}

/// An onboarding session on its way from `x` to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    pub key: ProjectKey,
    /// It is on its way.
    pub sent: bool,
}
