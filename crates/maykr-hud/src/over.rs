//! What lies over a view and takes every key: a text or a choice of the
//! Slayer's on its way to the daemon, the preview of a steering action,
//! and the opening of a session of the UAC.
//!
//! All go the same way: it is shown whole, `y` sends it, once.

use maykr_api::{PreviewView, SeatOpenedView};
use maykr_core::steering::Action;
use maykr_core::{BeadId, ProjectKey};

use crate::ask::{Trouble, Write};

/// What is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Comment,
    LabelAdd,
    LabelRemove,
    Answer,
    /// Takes the bead out of the Inbox, with all of these notes.
    Dismiss {
        notes: Vec<String>,
        decision: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// One of the choices is picked.
    Choose,
    /// A text is typed.
    Type,
    /// It is shown as it would be sent.
    Review,
    /// It is on its way.
    Sent,
    /// It was refused, or nobody knows.
    Failed(Trouble),
}

/// Something the Slayer writes on a bead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub kind: Kind,
    pub project: ProjectKey,
    pub bead: BeadId,
    /// What the bead is called, or what is asked.
    pub title: String,
    pub choices: Vec<String>,
    /// The place of the choice an agent recommends.
    pub recommended: Option<usize>,
    /// The choice picked. For an answer the place after the last choice
    /// is a text of one's own.
    pub at: usize,
    pub text: String,
    pub step: Step,
    /// What stands against going on.
    pub error: Option<String>,
}

impl Editor {
    pub fn new(kind: Kind, project: ProjectKey, bead: BeadId, title: String) -> Self {
        let step = match kind {
            Kind::Dismiss { .. } => Step::Review,
            _ => Step::Type,
        };
        Self {
            kind,
            project,
            bead,
            title,
            choices: Vec::new(),
            recommended: None,
            at: 0,
            text: String::new(),
            step,
            error: None,
        }
    }

    /// The same, with choices to pick from first.
    pub fn choosing(mut self, choices: Vec<String>, recommended: Option<&str>) -> Self {
        if !choices.is_empty() {
            self.recommended =
                recommended.and_then(|text| choices.iter().position(|choice| choice == text));
            self.at = self.recommended.unwrap_or(0);
            self.choices = choices;
            self.step = Step::Choose;
        }
        self
    }

    /// The lines to choose from.
    pub fn lines(&self) -> usize {
        self.choices.len() + usize::from(self.kind == Kind::Answer)
    }

    /// The choice picked, when it is one of those offered.
    pub fn picked(&self) -> Option<&String> {
        self.choices.get(self.at)
    }

    /// Adds typed or pasted text. Only a comment and an answer have more
    /// than one line.
    pub fn add(&mut self, text: &str) {
        let many = matches!(self.kind, Kind::Comment | Kind::Answer);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        for c in text.chars() {
            match c {
                '\n' if many => self.text.push(c),
                '\t' | '\n' => self.text.push(' '),
                c if c.is_control() => {}
                c => self.text.push(c),
            }
        }
        self.error = None;
    }

    /// Goes on from a choice or a text to the review.
    pub fn go_on(&mut self) {
        match self.step {
            Step::Choose if self.picked().is_none() => self.step = Step::Type,
            Step::Choose => self.step = Step::Review,
            Step::Type if self.text.trim().is_empty() => {
                self.error = Some("There is nothing to send: nothing is written yet.".to_owned());
            }
            Step::Type => self.step = Step::Review,
            Step::Review | Step::Sent | Step::Failed(_) => {}
        }
    }

    /// Goes back to where it can be changed. Not from a write that may
    /// have been done.
    pub fn go_back(&mut self) {
        let may_be_done = matches!(&self.step, Step::Failed(why) if why.may_be_done());
        if may_be_done || self.step == Step::Sent || matches!(self.kind, Kind::Dismiss { .. }) {
            return;
        }
        self.error = None;
        self.step = if self.picked().is_some() {
            Step::Choose
        } else {
            Step::Type
        };
    }

    pub fn write(&self) -> Write {
        let bead = self.bead.clone();
        let text = || self.text.trim().to_owned();
        match self.kind {
            Kind::Comment => Write::Comment { bead, text: text() },
            Kind::LabelAdd => Write::LabelAdd {
                bead,
                label: text(),
            },
            Kind::LabelRemove => Write::LabelRemove {
                bead,
                label: self.picked().cloned().unwrap_or_default(),
            },
            Kind::Answer => Write::Answer {
                decision: bead,
                option: self.picked().cloned(),
                text: self.picked().is_none().then(text),
            },
            Kind::Dismiss { .. } => Write::Dismiss(bead),
        }
    }

    /// What is said when it is done.
    pub fn done(&self) -> String {
        let bead = &self.bead;
        match self.kind {
            Kind::Comment => format!("The comment is on {bead}."),
            Kind::LabelAdd => format!("The label {} is on {bead}.", self.text.trim()),
            Kind::LabelRemove => format!("The label is off {bead}."),
            Kind::Answer => format!("{bead} is answered."),
            Kind::Dismiss { .. } => format!("{bead} is out of the Inbox."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// The daemon is asked what the action would do. `again`: what was
    /// shown before had changed when the Slayer said yes.
    Asking {
        again: bool,
    },
    Shown {
        preview: Box<PreviewView>,
        again: bool,
    },
    Applying,
    Failed(Trouble),
}

/// A steering action on its way from the key to the yes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Steer {
    pub action: Action,
    pub project: ProjectKey,
    pub bead: BeadId,
    pub title: String,
    pub stage: Stage,
}

impl Steer {
    pub const fn name(&self) -> &'static str {
        match self.action {
            Action::Go => "Go",
            Action::Hold => "Hold",
            Action::ClearGo => "Take back the go",
            Action::ClearHold => "Take off the hold",
        }
    }

    pub fn done(&self) -> String {
        let what = match self.action {
            Action::Go => "Go is on",
            Action::Hold => "Hold is on",
            Action::ClearGo => "The go is off",
            Action::ClearHold => "The hold is off",
        };
        format!("{what} {} · {}", self.bead, self.title)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// What it means is on the screen.
    Review,
    /// It is on its way.
    Sent,
    /// What the daemon said: where the session is. It stays on the screen
    /// until the Slayer leaves it, for the name to switch to is in it.
    Open(Box<SeatOpenedView>),
    /// It was refused, or nobody knows.
    Failed(Trouble),
}

/// A session of the UAC of a Project, for the Slayer to sit at, on its
/// way from the key to the yes and to what the daemon said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub project: ProjectKey,
    pub stage: Opens,
}
