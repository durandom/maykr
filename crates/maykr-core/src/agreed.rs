//! The mark that the Slayer agreed to a bead, as an agent writes it down. It is shown to the
//! Slayer and nothing else: no rule reads it, and a go needs none. Whether a mark still fits is
//! told here and nowhere else: `maykr waits`, `maykr board` and the HUD say the same.

use crate::steering::Digest;

/// The metadata entry that holds the fingerprint of the texts the Slayer agreed to.
pub const MARK: &str = "agreed.text";

/// Of what a bead says: whoever changes one of these texts changes the fingerprint.
pub fn fingerprint(title: &str, description: &str, acceptance: &str) -> String {
    let mut digest = Digest::new();
    for text in [title, description, acceptance] {
        digest.text(text);
    }
    format!("{:016x}", digest.number())
}

/// Whether the Slayer agreed to a plan as it reads now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agreed {
    Yes,
    No,
    /// They did, and a text is another one since.
    Changed,
    /// A text was not read, so nobody can tell.
    Unread,
}

impl Agreed {
    /// What the mark on a bead says of its texts.
    pub fn of(title: &str, description: &str, acceptance: &str, mark: Option<&str>) -> Self {
        match mark {
            None => Self::No,
            Some(mark) if mark == fingerprint(title, description, acceptance) => Self::Yes,
            Some(_) => Self::Changed,
        }
    }

    /// A mission needs its own mark, and every open task below it one that still fits. A changed
    /// text comes before one that was not read, and that before a task without a mark.
    pub fn with_below(self, below: impl IntoIterator<Item = Self>) -> Self {
        if self != Self::Yes {
            return self;
        }
        let below: Vec<Self> = below.into_iter().collect();
        let worst = [Self::Changed, Self::Unread, Self::No];
        let worst = worst.into_iter().find(|says| below.contains(says));
        worst.unwrap_or(Self::Yes)
    }
}
