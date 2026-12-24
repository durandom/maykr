text_enum!(
    /// What a bead is. Set at creation, never changed.
    BeadKind, "bead kind" {
        Idea => "idea",
        Epic => "epic",
        Task => "task",
        Bug => "bug",
        Decision => "decision",
        Tracker => "tracker",
    }
);

impl BeadKind {
    /// Work kinds are the ones `ready` returns: epic, task and bug.
    pub const fn is_work(self) -> bool {
        matches!(self, Self::Epic | Self::Task | Self::Bug)
    }
}

text_enum!(
    /// The state of a bead. "Ready" is not a state: it is derived.
    BeadState, "bead state" {
        Open => "open",
        InProgress => "in_progress",
        Closed => "closed",
    }
);
