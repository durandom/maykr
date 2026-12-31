//! The marks the daemon relies on: plain labels and metadata entries that
//! are not steering and still mean something to the core. The write guard
//! reserves them, each in its own way, but for the tier: anyone who may
//! label a bead says what its work needs.

/// The label of a bead that has something for the Slayer. Anyone puts it
/// on; only the Slayer takes it off, by an answer or a dismissal.
pub const INBOX: &str = "inbox";

/// What the label of a bead starts with that says how large a model its
/// work needs: `tier:budget`. A bead carries one at most (see `tier`).
pub const TIER: &str = "tier:";

/// What the metadata entry of a reply or a notice starts with. The entries
/// of a bead are numbered: `inbox.1`, `inbox.2`. The text of an entry is
/// its kind, a colon, a blank and the text. The daemon writes them and the
/// Slayer removes them; an agent does neither.
pub const INBOX_ENTRY: &str = "inbox.";

/// The metadata entry of a decision that names the seat to wake when the
/// Slayer answers. It is set once: only the Slayer changes or removes it.
pub const REPLY_TO: &str = "reply-to";

/// The metadata entry of a decision that holds why the Slayer decided so,
/// where they said it.
pub const WHY: &str = "why";

/// The metadata entry of a decision that names the seat that wrote down what
/// the Slayer decided in its session. An answer without it is the Slayer's
/// own hand.
pub const NOTED_BY: &str = "noted-by";

/// The metadata entry that says what a waiting owner waits on: a bead id, a
/// seat address or `slayer`. The owner has no session and is not dead; its
/// lease does not run out while the entry is there. Only the seat that
/// owns the bead, the daemon and the Slayer set or remove it.
pub const WAITING_ON: &str = "waiting-on";

/// The label of a bead that stands for an incident at the pager. It is for
/// whoever lists beads: no rule and no code goes by it. The daemon puts it
/// on; an agent neither puts it on nor takes it off.
pub const ALARM: &str = "alarm";

/// What the metadata entries start with that say how the incident of a bead
/// stands at the pager. The daemon writes them, and a rule wakes the
/// coordinating role on one of them; an agent neither sets nor removes one.
pub const ALARM_ENTRY: &str = "alarm.";

/// The label and the metadata entry of a bead that was copied from an old
/// store. The label is for finding such beads, and anyone may take it off.
/// The entry is the mark: a later adoption knows the bead by it. Its text
/// says for people what the bead was over there.
pub const ADOPTED: &str = "adopted";
