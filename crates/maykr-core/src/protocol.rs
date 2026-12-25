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

/// The metadata entry that says what a waiting owner waits on: a bead id, a
/// seat address or `slayer`. The owner has no session and is not dead; its
/// lease does not run out while the entry is there. Only the seat that
/// owns the bead, the daemon and the Slayer set or remove it.
pub const WAITING_ON: &str = "waiting-on";
