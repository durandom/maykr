//! The program the harness runs for the status line of a Session. It says
//! nothing but the line, also when something goes wrong.

use std::io::{Read, Write};

/// The most that is read. What the harness says is a few thousand bytes.
const LIMIT: u64 = 1 << 20;

fn main() {
    let mut said = Vec::new();
    let _ = std::io::stdin().take(LIMIT).read_to_end(&mut said);
    let line = maykr_statusline::line(&said, |name| std::env::var(name).ok());
    let _ = writeln!(std::io::stdout(), "{line}");
}
