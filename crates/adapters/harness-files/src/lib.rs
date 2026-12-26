//! What the harness adapters share: how a file of a host is owned that
//! belongs to a program, and to the person who uses it, as well.
//!
//! - `host`: a file is replaced in one step and under a lock, and read on
//!   this host or on another one.
//! - `json_text`: a key is set in the text of a JSON file, and no other
//!   byte changes.
//! - `instructions`: one file is owned whole, and what was there first
//!   stays beside it for good.
//! - `shown`: what a report says of a value, and of one that is written over.
//! - `checkout`: which checkout a directory belongs to, since that is what
//!   a harness trusts; and the file it keeps its trust in, on another
//!   host.
//!
//! Which files, which keys and which words are the harness's own is for
//! its adapter to say.

pub mod checkout;
pub mod host;
pub mod instructions;
pub mod json_text;
pub mod shown;
