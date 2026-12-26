//! The hints of a Session, as the CLI says them.
//!
//! Whatever a Session asks, the daemon adds to its answer what matters to
//! the Session now (`maykr_api::Hint`). The CLI says each in one short line
//! on stderr, after everything else: stdout and the exit code are what
//! they are without them, and `--json` stays one line of JSON on stdout.
//! This is how a Session that runs is steered: by the answers to its own
//! commands.

use maykr_api::{Answer, Envelope, ErrorCode, Hint, Response, Transport, TransportError};

use crate::render::at;

/// How many hint lines one run says at most.
pub const MAX_LINES: usize = maykr_api::MAX_HINTS;

/// How much of a reason of the daemon a hint repeats, in characters.
const REASON: usize = 120;

/// A reason of the daemon as part of one short line: no line break, and
/// no more than fits.
fn reason(message: &str) -> String {
    let words: Vec<&str> = message.split_whitespace().collect();
    let flat = words.join(" ");
    if flat.chars().count() <= REASON {
        return flat;
    }
    let cut: String = flat.chars().take(REASON - 3).collect();
    format!("{cut}...")
}

/// One hint in one line.
pub fn line(hint: &Hint) -> String {
    let said = match hint {
        Hint::NoBrief {} => {
            "no brief fetched, so no claim and no work yet: run `maykr brief` first".to_owned()
        }
        Hint::Stopped { why } => {
            let then = match why.code {
                ErrorCode::Held => "the daemon wakes the seat when the hold is gone",
                _ => "this work is not the seat's any more",
            };
            format!(
                "stop working and end the turn: {}; {then}",
                reason(&why.message)
            )
        }
        Hint::LeaseEnds { bead, claim, until } => format!(
            "the claim on {bead} runs out at {}: run `maykr renew --claim {claim}` to keep it",
            at(*until)
        ),
        Hint::Mail { waiting: 1 } => "1 mail waits: run `maykr inbox`".to_owned(),
        Hint::Mail { waiting } => format!("{waiting} mails wait: run `maykr inbox`"),
        Hint::Limits {} => "this session never steers, pushes to no main line, lands only with \
                            `maykr land`, and changes a file in a repository only when its role \
                            says so"
            .to_owned(),
    };
    format!("hint: {said}\n")
}

/// The lines for stderr: at most two, as the daemon ordered them.
pub fn lines(hints: &[Hint]) -> String {
    hints.iter().take(MAX_LINES).map(line).collect()
}

/// A transport that keeps the hints of the first answer it carries: the
/// answer to what the command line asked. What the CLI sends after it on
/// its own account (a token it gives back) is no business of the Session.
pub struct Hinted<'a> {
    inner: &'a mut dyn Transport,
    kept: Option<Vec<Hint>>,
}

impl<'a> Hinted<'a> {
    pub fn new(inner: &'a mut dyn Transport) -> Self {
        Self { inner, kept: None }
    }

    /// The hints of the first answer.
    pub fn into_hints(self) -> Vec<Hint> {
        self.kept.unwrap_or_default()
    }
}

impl Transport for Hinted<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        let answer = self.inner.ask(envelope);
        if self.kept.is_none() {
            let hints = answer.as_ref().map(|answer| answer.hints.clone());
            self.kept = Some(hints.unwrap_or_default());
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use maykr_api::ApiError;

    use super::*;

    #[test]
    fn a_hint_is_one_short_line_whatever_the_daemon_says() {
        let long = format!(
            "a hold\nby \"maykr-1\"\r\n\tis in effect {}",
            "x".repeat(500)
        );
        let hints = [
            Hint::NoBrief {},
            Hint::Stopped {
                why: ApiError::new(ErrorCode::Held, long),
            },
            Hint::Stopped {
                why: ApiError::new(ErrorCode::Closed, "bead maykr-1 is closed"),
            },
            Hint::Mail { waiting: 1 },
            Hint::Mail { waiting: 40 },
            Hint::Limits {},
        ];
        for hint in &hints {
            let line = line(hint);
            assert!(line.starts_with("hint: "), "{line}");
            assert_eq!(line.matches('\n').count(), 1, "{line}");
            assert!(line.ends_with('\n') && !line.contains('\r') && !line.contains('\t'));
            assert!(line.chars().count() < 220, "{line}");
        }
        assert!(line(&hints[1]).contains("a hold by \"maykr-1\" is in effect xxx"));
        assert!(
            line(&hints[1]).ends_with("...; the daemon wakes the seat when the hold is gone\n")
        );
        assert_eq!(
            line(&hints[2]),
            "hint: stop working and end the turn: bead maykr-1 is closed; this work is not the seat's any more\n"
        );
        // Never more than two lines, however many hints arrive.
        assert_eq!(lines(&hints).lines().count(), MAX_LINES);
        assert_eq!(lines(&[]), "");
    }
}
