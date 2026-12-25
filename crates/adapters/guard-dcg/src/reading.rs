//! What the tool is asked in the place of a command.
//!
//! The tool misreads three everyday forms, and an agent writes most of its
//! longer commands in one of them:
//!
//! - Behind a line that ends in a backslash it does not see the
//!   `git reset --hard` of the next line, and takes a harmless
//!   `git switch -c x` there for a program it cannot look into.
//! - An apostrophe in a comment opens a quote for it, and what follows is
//!   only text.
//! - So does the escaped quote in `$'it\'s'`.

/// The texts to ask about. The command may run when all of them may.
///
/// The first is the command with its lines joined. The second is what a
/// shell takes from it, as far as `read` can tell, and is asked about where
/// it differs. It never stands alone: a slip in `read` opens nothing that
/// the tool stops.
///
/// Comments before the command are certain, and are in neither.
pub(crate) fn texts(command: &str) -> Vec<String> {
    let begun = behind_comments(command);
    let mut texts = vec![joined(begun), read(begun)];
    texts.dedup();
    texts.retain(|text| !text.trim().is_empty());
    if texts.is_empty() {
        texts.push(command.to_owned());
    }
    texts
}

/// The lines of a text, each that goes on joined with the next.
fn joined(text: &str) -> String {
    let mut joined = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        joined.push_str(if goes_on(line) {
            &line[..line.len() - 2]
        } else {
            line
        });
    }
    joined
}

/// Whether a line goes on in the next: a backslash ends it. Two of them
/// stand for one.
fn goes_on(line: &str) -> bool {
    line.strip_suffix('\n').is_some_and(|line| {
        let backslashes = line.len() - line.trim_end_matches('\\').len();
        backslashes % 2 == 1
    })
}

/// The text behind the comments it begins with.
fn behind_comments(text: &str) -> &str {
    let mut text = text.trim_start_matches(BLANKS);
    while text.starts_with('#') {
        text = from_line_end(text).trim_start_matches(BLANKS);
    }
    text
}

const BLANKS: [char; 3] = [' ', '\t', '\n'];

/// What is left of a text from the end of its first line on.
fn from_line_end(text: &str) -> &str {
    &text[text.find('\n').unwrap_or(text.len())..]
}

/// The command as a shell takes it: its lines joined, without its comments,
/// and without what is escaped in `$'…'`. The rest stays as it is written.
///
/// This knows quotes, brackets and the texts behind `<<`, since an
/// apostrophe in one of those is only that. It is no shell. What it does not
/// know: a comment between backticks, and the `)` behind a word of `case`.
fn read(command: &str) -> String {
    let mut reader = Reader {
        rest: command,
        // The first word begins as one behind a line does.
        before: '\n',
        read: String::with_capacity(command.len()),
        open: Vec::new(),
        ends: Vec::new(),
    };
    while let Some(c) = reader.rest.chars().next() {
        reader.step(c);
    }
    reader.read
}

struct Reader<'a> {
    rest: &'a str,
    /// What stands before `rest`, a backslash where it is escaped.
    before: char,
    read: String,
    open: Vec<Open>,
    /// The texts that begin behind this line.
    ends: Vec<End>,
}

/// What is open and not closed yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Quotes,
    Bracket,
    /// The second one of `((`. Numbers stand there.
    Sum,
}

impl Reader<'_> {
    /// Reads on from the character `c`.
    fn step(&mut self, c: char) {
        let place = self.open.last().copied();
        match c {
            '\\' => return self.escape(),
            _ if place == Some(Open::Quotes) => match c {
                '"' => drop(self.open.pop()),
                '(' if self.before == '$' => self.open.push(Open::Bracket),
                _ => {}
            },
            '#' if BLANKS.contains(&self.before) || "`;&|()<>".contains(self.before) => {
                self.rest = from_line_end(self.rest);
                return;
            }
            '\'' if self.before == '$' => return self.text_with_escapes(),
            '\'' => return self.text(),
            '"' => self.open.push(Open::Quotes),
            '(' if self.before == '(' => self.open.push(Open::Sum),
            '(' => self.open.push(Open::Bracket),
            ')' => drop(self.open.pop()),
            '<' if self.rest.starts_with("<<") && place != Some(Open::Sum) => {
                let (end, length) = End::read(self.rest);
                self.ends.extend(end);
                return self.keep(length);
            }
            '\n' => {
                self.keep(1);
                for end in std::mem::take(&mut self.ends) {
                    self.rest = end.text(self.rest, &mut self.read);
                }
                return;
            }
            _ => {}
        }
        self.keep(c.len_utf8());
    }

    /// Takes the next `length` bytes as they stand.
    fn keep(&mut self, length: usize) {
        let (text, rest) = self.rest.split_at(length);
        self.read.push_str(text);
        self.before = text.chars().next_back().unwrap_or(self.before);
        self.rest = rest;
    }

    /// A backslash and what it escapes. The end of a line goes with it.
    fn escape(&mut self) {
        let escaped = self.rest.chars().nth(1);
        let length = 1 + escaped.map_or(0, char::len_utf8);
        if escaped == Some('\n') {
            self.rest = &self.rest[length..];
        } else {
            self.keep(length);
            self.before = '\\';
        }
    }

    /// `'…'`. Another shell may read what stands there, and joins its lines.
    fn text(&mut self) {
        let behind = &self.rest[1..];
        let length = behind.find('\'').map_or(behind.len(), |at| at + 1);
        let (text, rest) = self.rest.split_at(1 + length);
        self.read.push_str(&joined(text));
        (self.before, self.rest) = ('\'', rest);
    }

    /// `$'…'` from its quote on, without what is escaped in it.
    fn text_with_escapes(&mut self) {
        let mut inside = self.rest[1..].chars();
        self.read.push('\'');
        while let Some(c) = inside.next() {
            if c == '\\' {
                inside.next();
                continue;
            }
            self.read.push(c);
            if c == '\'' {
                break;
            }
        }
        (self.before, self.rest) = ('\'', inside.as_str());
    }
}

/// The word that ends a text behind `<<`.
struct End {
    word: String,
    /// A part of it stands in quotes. Then no line of the text goes on in
    /// the next.
    quoted: bool,
    /// Tabs may stand before it.
    tabs: bool,
}

impl End {
    /// Reads `<<` and the word behind it, and says how long both are. There
    /// is none in `<<<`: there the text stands on the line itself.
    fn read(rest: &str) -> (Option<Self>, usize) {
        let behind = rest[2..].strip_prefix('-');
        let tabs = behind.is_some();
        let behind = behind.unwrap_or(&rest[2..]).trim_start_matches([' ', '\t']);
        let mut word = String::new();
        let mut quote = None;
        let mut length = behind.len();
        for (at, c) in behind.char_indices() {
            match quote {
                None if BLANKS.contains(&c) || ";&|()<>".contains(c) => {
                    length = at;
                    break;
                }
                None if c == '\'' || c == '"' => quote = Some(c),
                None if c == '\\' => {}
                Some(open) if c == open => quote = None,
                _ => word.push(c),
            }
        }
        let quoted = length != word.len();
        let end = (length > 0).then_some(Self { word, quoted, tabs });
        (end, rest.len() - behind.len() + length)
    }

    /// Adds the text up to this word to `read`, with the word, and gives
    /// what stands behind. Where the word does not come, all is text.
    fn text<'a>(&self, rest: &'a str, read: &mut String) -> &'a str {
        let mut length = 0;
        let mut inside = false;
        for line in rest.split_inclusive('\n') {
            let text = line.strip_suffix('\n').unwrap_or(line);
            let text = if self.tabs {
                text.trim_start_matches('\t')
            } else {
                text
            };
            if text == self.word && !inside {
                break;
            }
            inside = !self.quoted && goes_on(line);
            length += line.len();
        }
        let (text, rest) = rest.split_at(length);
        // A shell that reads the text joins its lines. The end stays a line
        // of its own.
        read.push_str(&joined(text));
        if goes_on(text) && !rest.is_empty() {
            read.push('\n');
        }
        let end = rest.split_inclusive('\n').next().unwrap_or_default();
        read.push_str(end);
        &rest[end.len()..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One text is asked about.
    fn one(command: &str, text: &str) {
        assert_eq!(texts(command), [text], "{command:?}");
    }

    /// Two are.
    fn two(command: &str, first: &str, second: &str) {
        assert_eq!(texts(command), [first, second], "{command:?}");
    }

    #[test]
    fn a_line_that_ends_in_a_backslash_goes_on_in_the_next() {
        one("git fetch && \\\n  git log", "git fetch &&   git log");
        one("a \\\n b \\\n c\nd", "a  b  c\nd");
        one("git lo\\\ng", "git log");
        // One backslash behind another is a backslash, and a third is the
        // end of the line again.
        one("echo a\\\\\nls", "echo a\\\\\nls");
        one("echo a\\\\\\\nls", "echo a\\\\ls");
        // Nothing follows, or something other than a line.
        one("ls \\", "ls \\");
        one("ls \\\r\nx", "ls \\\r\nx");
        one("ls\nx", "ls\nx");
        // Another shell reads what stands in quotes, and joins it too.
        one("bash -c 'a \\\n b'", "bash -c 'a  b'");
        one("bash -c \"a \\\n b\"", "bash -c \"a  b\"");
    }

    #[test]
    fn the_second_text_is_without_comments() {
        two("cd x\n# it's\nls", "cd x\n# it's\nls", "cd x\n\nls");
        two("ls # it's\nls", "ls # it's\nls", "ls \nls");
        two("ls;# it's\nls", "ls;# it's\nls", "ls;\nls");
        two("(# it's\nls)", "(# it's\nls)", "(\nls)");
        two("ls 'a' \"b\" # c", "ls 'a' \"b\" # c", "ls 'a' \"b\" ");
        // It ends with its line, whatever stands there.
        two("ls # x \\\nrm y", "ls # x rm y", "ls \nrm y");
        two("ls \\\n# x\nrm y", "ls # x\nrm y", "ls \nrm y");
        // No comment begins in a word or in quotes.
        for command in [
            "echo a#b",
            "echo $# ${#a} ${a#b}",
            "echo '# a' \"# b\"",
            "echo 'a'#b",
            "echo \\# a",
            "echo \"a \\\" # b\"",
            "git commit -m \"Fix #12\"",
        ] {
            one(command, command);
        }
    }

    #[test]
    fn a_command_in_quotes_is_read_as_one() {
        two(
            "x=\"$(ls # y \\\nrm z)\"",
            "x=\"$(ls # y rm z)\"",
            "x=\"$(ls \nrm z)\"",
        );
        two(
            "x=\"$(\n# it's\nls (a) \"b\")\" # c",
            "x=\"$(\n# it's\nls (a) \"b\")\" # c",
            "x=\"$(\n\nls (a) \"b\")\" ",
        );
        two(
            "x=\"$(ls (a) # it's\nb)\"",
            "x=\"$(ls (a) # it's\nb)\"",
            "x=\"$(ls (a) \nb)\"",
        );
        // Brackets alone are none, and one too many ends nothing.
        one("x=\"(# y\"", "x=\"(# y\"");
        two(
            "case x in a) b ;; esac # c",
            "case x in a) b ;; esac # c",
            "case x in a) b ;; esac ",
        );
    }

    #[test]
    fn a_comment_before_the_command_is_in_no_text() {
        one("# it's\ngit x", "git x");
        one("#!/bin/sh\n\n  # it's\n\t git x\nls", "git x\nls");
        // It ends with its line, and so the first text has all the rest.
        one("# it's \\\ngit x", "git x");
        two("# it's \\\ngit x # y", "git x # y", "git x ");
        // Where there is nothing else, it is asked about.
        one("# it's\n# it's", "# it's\n# it's");
        one("", "");
        one("\\\n# x", "# x");
        one("\\\n", "\\\n");
    }

    #[test]
    fn an_escaped_quote_ends_no_quotes() {
        two(
            "echo $'it\\'s' && ls # x",
            "echo $'it\\'s' && ls # x",
            "echo $'its' && ls ",
        );
        two("echo $'\\\\' # x'", "echo $'\\\\' # x'", "echo $'' ");
        // In plain quotes, and behind an escaped dollar, a backslash is one.
        two("echo 'a\\' # b'", "echo 'a\\' # b'", "echo 'a\\' ");
        two("echo \\$'a\\' # b'", "echo \\$'a\\' # b'", "echo \\$'a\\' ");
        one("echo \"$'a\\\" # b'\"", "echo \"$'a\\\" # b'\"");
    }

    #[test]
    fn a_text_behind_its_end_word_is_left_as_it_is() {
        for (head, end) in [
            ("cat <<'E' > a", "E"),
            ("cat << \"E F\" | sort", "E F"),
            ("cat <<\\E", "E"),
            ("cat <<E'F'G;", "EFG"),
            ("cat <<E", "E"),
            ("cat <<-E", "\t\tE"),
            ("cat <<'' > a", ""),
            ("cat <<< \"it's\" <<E", "E"),
            ("echo $((1<<2)) <<E", "E"),
            ("git commit -m \"$(cat <<'E'", "E"),
        ] {
            let text = format!("{head}\nit's \"it\n# x's (#1)\n E\n{end}\n");
            let command = format!("{text}ls # don't");
            two(&command, &command, &format!("{text}ls "));
        }
        // Two of them, one behind the other.
        two(
            "cat <<A <<-'B' # c\n1'\nA\n2\"\n\tB\nx # y",
            "cat <<A <<-'B' # c\n1'\nA\n2\"\n\tB\nx # y",
            "cat <<A <<-'B' \n1'\nA\n2\"\n\tB\nx ",
        );
        // Without its end it goes on to the end of the command.
        for command in ["cat <<'E'\nit's\n E\n\tE\nE F\nls # x", "cat <<E", "cat <<"] {
            one(command, command);
        }
        // There is no such text behind the word of `<<<`.
        two(
            "cat <<<a\nls # it's\n\nb",
            "cat <<<a\nls # it's\n\nb",
            "cat <<<a\nls \n\nb",
        );
    }

    #[test]
    fn a_line_of_a_text_goes_on_but_not_into_its_end() {
        // A shell that reads the text joins the lines.
        one("bash <<'E'\na \\\nb\nE\nc", "bash <<'E'\na b\nE\nc");
        two(
            "cat <<'E'\nb \\\nE\nc",
            "cat <<'E'\nb E\nc",
            "cat <<'E'\nb \nE\nc",
        );
        // Without quotes around its end word this line does not end it.
        two(
            "cat <<E\nb \\\nE\nc # d\nE\nf # g",
            "cat <<E\nb E\nc # d\nE\nf # g",
            "cat <<E\nb E\nc # d\nE\nf ",
        );
    }

    #[test]
    fn no_command_breaks_the_reading() {
        // Every row of five of these.
        let pieces = [
            "\\", "'", "\"", "$", "(", ")", "#", "<<", "<<-", "\n", " ", "E", "ü",
        ];
        let mut rows = vec![String::new()];
        for _ in 0..5 {
            let longer = rows
                .iter()
                .flat_map(|row| pieces.map(|piece| format!("{row}{piece}")));
            rows = longer.collect();
        }
        for row in &rows {
            let texts = texts(row);
            let shorter = |text: &String| text.len() <= row.len();
            assert!(texts.iter().all(shorter), "{row:?}: {texts:?}");
        }
        // Nor does one with more brackets than anybody writes.
        assert_eq!(texts(&"(".repeat(1 << 20)).len(), 1);
    }
}
