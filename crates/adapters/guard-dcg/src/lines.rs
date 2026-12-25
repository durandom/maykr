//! The lines of a command, as a shell reads them: one that ends in a
//! backslash goes on in the next.
//!
//! Left to the tool, such a line is misread both ways. Behind `&& \` it does
//! not see the `git reset --hard` of the next line, and it takes a harmless
//! `git switch -c x` there for a program it cannot look into. An agent writes
//! most of its longer commands in this form.

/// The texts to ask about in the place of a command. It may run when all of
/// them may.
///
/// There is one, with the lines joined as the shell joins them. Only a
/// comment ends with its line, whatever stands at the end. Where one may
/// stand, the second text ends the line there. Whether it is a comment is
/// not looked at: that would take a shell.
pub(crate) fn readings(command: &str) -> Vec<String> {
    let mut joined = String::with_capacity(command.len());
    let mut ended = String::with_capacity(command.len());
    let mut lines = command.split('\n').peekable();
    while let Some(line) = lines.next() {
        let backslashes = line.len() - line.trim_end_matches('\\').len();
        let (text, end) = match lines.peek() {
            None => (line, ["", ""]),
            // Two of them stand for one, and the line ends.
            Some(_) if backslashes % 2 == 0 => (line, ["\n", "\n"]),
            Some(_) if line.contains('#') => (&line[..line.len() - 1], ["", "\n"]),
            Some(_) => (&line[..line.len() - 1], ["", ""]),
        };
        joined.extend([text, end[0]]);
        ended.extend([text, end[1]]);
    }
    if joined == ended {
        vec![joined]
    } else {
        vec![joined, ended]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_ends_in_a_backslash_goes_on_in_the_next() {
        for (command, text) in [
            ("git fetch && \\\n  git log", "git fetch &&   git log"),
            ("a \\\n b \\\n c\nd", "a  b  c\nd"),
            ("git lo\\\ng", "git log"),
            // One backslash behind another is a backslash, and a third is
            // the end of the line again.
            ("echo a\\\\\nls", "echo a\\\\\nls"),
            ("echo a\\\\\\\nls", "echo a\\\\ls"),
            // Nothing follows, or something other than a line.
            ("ls \\", "ls \\"),
            ("ls \\\r\nx", "ls \\\r\nx"),
            ("ls\nx", "ls\nx"),
        ] {
            assert_eq!(readings(command), [text], "{command:?}");
        }
    }

    #[test]
    fn a_comment_does_not_go_on_in_the_next_line() {
        for (command, joined, ended) in [
            ("ls # x \\\nrm y", "ls # x rm y", "ls # x \nrm y"),
            // Only the lines that may hold one.
            ("a \\\n '#' \\\n c", "a  '#'  c", "a  '#' \n c"),
        ] {
            assert_eq!(readings(command), [joined, ended], "{command:?}");
        }
        // Behind the last backslash it is a comment like any other.
        assert_eq!(readings("a \\\n b # c\nd"), ["a  b # c\nd"]);
    }
}
