//! What the tool is asked in the place of a command.
//!
//! The tool misreads some everyday forms, and an agent writes most of its
//! longer commands in one of them:
//!
//! - Behind a line that ends in a backslash it does not see the
//!   `git reset --hard` of the next line, and takes a harmless
//!   `git switch -c x` there for a program it cannot look into.
//! - An apostrophe in a comment opens a quote for it, and what follows is
//!   only text. So does the escaped one in `$'it\'s'`.
//! - So does, now and then, an apostrophe in a text behind `<<`, and one in
//!   quotes that stand in other quotes.
//! - Some commands it knows only at some places, or in some words (`apart`).

use std::ops::Range;
use std::path::Path;

use crate::apart::{Here, by_itself, is_terminal, quoted, shell};
use crate::rules::LONGEST;

/// The texts to ask about. The command may run when all of them may. `dir`
/// is the directory it would run in, and `home` the home of its user.
///
/// - The first is the command with its lines joined.
/// - The second is what a shell takes from it, as far as `read` can tell.
/// - The third is the command taken apart: the commands in it that the tool
///   misreads where they stand, each on a line of its own, and all of it once
///   more where the texts that stand in it may hide something from the tool.
///
/// The last two are asked about where they say something new, and never stand
/// alone: a slip in reading opens nothing that the tool stops.
///
/// Comments before the command are certain, and are in none of them.
pub(crate) fn texts(command: &str, dir: &Path, home: Option<&Path>) -> Vec<String> {
    let begun = behind_comments(command);
    let mut texts = vec![joined(begun), read(begun, false, 0).text];
    let apart = read(begun, true, 0);
    let mut lines = String::new();
    let here = Here {
        dir: dir.to_owned(),
        home,
    };
    misread(&apart, here, 0, &mut lines);
    if apart.text == texts[1] {
        lines.pop();
    } else {
        lines.push_str(&apart.text);
    }
    texts.dedup();
    texts.push(lines);
    texts.retain(|text| !text.trim().is_empty());
    if texts.is_empty() {
        texts.push(command.to_owned());
    }
    texts
}

/// Adds the commands of a script that the tool misreads where they stand,
/// each on a line of its own and in words it knows. `here` is where the
/// script runs.
///
/// What a shell is handed is a script as well: behind `<<`, in quotes, and in
/// quotes by the command that is piped into it. One in quotes stands there
/// once more without its comments, and one that is typed in another terminal
/// in any case. `inside` says how many scripts are around this one.
fn misread(script: &Script, here: Here<'_>, inside: usize, lines: &mut String) {
    // The directories it went to, and in how many brackets.
    let mut went = vec![(0, here)];
    let mut before = Vec::new();
    for command in &script.commands {
        while went.len() > 1 && went[went.len() - 1].0 > command.depth {
            went.pop();
        }
        let here = &went[went.len() - 1].1;
        let words = command.words(&script.text);
        for command in by_itself(&words, command.hidden, here) {
            lines.push_str(&command);
            lines.push('\n');
        }
        for script in &command.handed {
            misread(script, here.clone(), inside + 1, lines);
        }
        if let Some(shell) = shell(&words).filter(|_| inside < DEEPEST) {
            let piped = if command.fed { &before[..] } else { &[] };
            let typed = words[shell..].iter().any(is_terminal);
            for text in quoted(&words[shell..]).chain(quoted(piped)) {
                let script = read(&text, true, 0);
                misread(&script, here.clone(), inside + 1, lines);
                if script.whole && (typed || script.text != text) {
                    lines.push_str(&script.text);
                    lines.push('\n');
                }
            }
        }
        // The tool does not read as much, and that is a no.
        if lines.len() > LONGEST {
            break;
        }
        match words[..] {
            ["cd", "-"] | ["popd"] if went.len() > 1 => drop(went.pop()),
            ["cd" | "pushd", to] => {
                let dir = here.path(to);
                if dir.is_dir() {
                    let here = Here {
                        dir,
                        ..here.clone()
                    };
                    went.push((command.depth, here));
                }
            }
            _ => {}
        }
        before = words;
    }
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

/// A script as it was read.
struct Script {
    /// What a shell takes from it.
    text: String,
    commands: Vec<Command>,
    /// Every quote in it is closed. In a text that is no script one mostly
    /// is not.
    whole: bool,
}

/// One command in a script: where its words stand in the text. The file of a
/// redirection is none of them, and the text behind `<<<` is one.
struct Command {
    words: Vec<Range<usize>>,
    /// It stands where the tool misses some commands.
    hidden: bool,
    /// How many brackets are around it.
    depth: usize,
    /// It reads what the one before it says.
    fed: bool,
    /// The scripts behind `<<` that it reads, when it is a shell.
    handed: Vec<Script>,
}

impl Command {
    fn words<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.words.iter().map(|word| &text[word.clone()]).collect()
    }
}

/// How many texts are read that stand in each other.
const DEEPEST: usize = 4;

/// The script as a shell takes it: its lines joined, without its comments,
/// and without what is escaped in `$'…'`. The rest stays as it is written.
///
/// Taken `apart` it says less, so that nothing in it can hide a command. A
/// text behind `<<` is read as a script itself, or goes where it is none. So
/// is one of several lines in `'…'`, but that one stays. In quotes that stand
/// in quotes no apostrophe is left.
///
/// This knows quotes, brackets, `case` and the texts behind `<<`, since an
/// apostrophe in one of those is only that. It is no shell.
///
/// `inside` says in how many other texts this one stands.
fn read(text: &str, apart: bool, inside: usize) -> Script {
    let mut reader = Reader {
        rest: text,
        // The first word begins as one behind a line does.
        before: '\n',
        read: String::with_capacity(text.len()),
        open: Vec::new(),
        quotes: 0,
        ends: Vec::new(),
        line: 0,
        places: vec![Place::default()],
        commands: Vec::new(),
        whole: true,
        apart,
        inside,
    };
    while let Some(c) = reader.rest.chars().next() {
        if c.is_alphanumeric() {
            reader.letters();
        } else {
            reader.step(c);
        }
    }
    while !reader.places.is_empty() {
        reader.leave();
    }
    Script {
        text: reader.read,
        commands: reader.commands,
        whole: reader.whole && reader.quotes == 0,
    }
}

/// A text that stands in `inside` others, as a shell takes it that reads it.
/// `None` where it is no script.
fn read_inside(text: &str, inside: usize) -> Option<Script> {
    let script = (inside < DEEPEST).then(|| read(text, true, inside + 1))?;
    script.whole.then_some(script)
}

struct Reader<'a> {
    rest: &'a str,
    /// What stands before `rest`, a backslash where it is escaped.
    before: char,
    read: String,
    open: Vec<Open>,
    /// How many of those are quotes.
    quotes: usize,
    /// The texts that begin behind this line.
    ends: Vec<End>,
    /// The number of the first command on this line.
    line: usize,
    /// Where commands stand: the whole, and each bracket open in it.
    places: Vec<Place>,
    commands: Vec<Command>,
    whole: bool,
    apart: bool,
    inside: usize,
}

/// What is open and not closed yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Quotes,
    /// `${…}`. In quotes an apostrophe is only that in it, too.
    Brace {
        quoted: bool,
    },
    /// `(…)`, `$(…)` and the like. Commands stand there.
    Bracket,
    /// The same between backticks.
    Ticks,
    /// The second one of `((`. Numbers stand there.
    Sum,
    /// `case … in`, up to its `esac`. A `)` closes nothing there.
    Case,
}

/// The command that is being read at one place.
#[derive(Default)]
struct Place {
    words: Vec<Range<usize>>,
    /// Where the word begins that is being read.
    word: Option<usize>,
    /// The next word is the file of a redirection.
    is_file: bool,
    hidden: bool,
}

impl Reader<'_> {
    /// Letters and digits are most of a text, and mean nothing by themselves.
    fn letters(&mut self) {
        let begin = self.read.len();
        self.place().word.get_or_insert(begin);
        let end = self.rest.find(|c: char| !c.is_alphanumeric());
        self.keep(end.unwrap_or(self.rest.len()));
    }

    /// Reads on from any other character `c`.
    fn step(&mut self, c: char) {
        let open = self.open.last().copied();
        let quoted = matches!(open, Some(Open::Quotes | Open::Brace { quoted: true }));
        // Here a blank ends no word.
        let in_word = quoted || matches!(open, Some(Open::Brace { .. }));
        if !in_word && !" \t\n;&|<>)#".contains(c) {
            let begin = self.read.len();
            self.place().word.get_or_insert(begin);
        }
        match c {
            '\\' => return self.escape(),
            '`' if open == Some(Open::Ticks) => self.leave(),
            '`' => self.enter(Open::Ticks, false),
            '"' if open == Some(Open::Quotes) => {
                self.open.pop();
                self.quotes -= 1;
            }
            '"' => {
                self.open.push(Open::Quotes);
                self.quotes += 1;
            }
            '\'' if quoted => {
                if self.apart && self.quotes > 1 {
                    self.rest = &self.rest[1..];
                    return;
                }
            }
            '\'' if self.before == '$' => return self.text_with_escapes(),
            '\'' => return self.text(),
            '{' if self.before == '$' => self.open.push(Open::Brace { quoted }),
            '}' if matches!(open, Some(Open::Brace { .. })) => drop(self.open.pop()),
            '(' if self.before == '$' => self.enter(Open::Bracket, false),
            _ if in_word => {}
            '#' if BLANKS.contains(&self.before) || "`;&|()<>".contains(self.before) => {
                return self.comment();
            }
            '(' if self.before == '(' => self.open.push(Open::Sum),
            '(' => {
                // Behind `f() ` it holds what the function does.
                let Place { words, word, .. } = self.place();
                let last = words
                    .last()
                    .cloned()
                    .filter(|last| *word != Some(last.start));
                let hidden = last.is_some_and(|last| self.read[last].ends_with("()"));
                self.enter(Open::Bracket, hidden);
            }
            ')' => self.close(),
            '<' if self.rest.starts_with("<<<") => {
                self.end_word();
                return self.keep(3);
            }
            '<' if self.rest.starts_with("<<") && open != Some(Open::Sum) => {
                self.end_word();
                let (end, length) = End::read(self.rest);
                self.ends.extend(end);
                return self.keep(length);
            }
            '<' | '>' => self.redirect(),
            ' ' | '\t' => self.end_word(),
            // `>&`, `>|` and `&>` are redirections.
            '&' | '|' if "<>".contains(self.before) => {}
            '&' if self.rest.starts_with("&>") => self.end_word(),
            ';' | '&' | '|' => self.end_command(),
            '\n' => {
                self.end_command();
                self.keep(1);
                return self.texts_behind_the_line();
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
        let end = behind.find('\'');
        self.whole &= end.is_some();
        let (text, rest) = behind.split_at(end.unwrap_or(behind.len()));
        let (end, rest) = rest.split_at(rest.len().min(1));
        let script = (self.apart && text.contains('\n'))
            .then(|| read_inside(text, self.inside))
            .flatten();
        self.read.push('\'');
        self.read
            .push_str(&script.map_or_else(|| joined(text), |script| script.text));
        self.read.push_str(end);
        (self.before, self.rest) = ('\'', rest);
    }

    /// `$'…'` from its quote on, without what is escaped in it. The end of a
    /// line stays one.
    fn text_with_escapes(&mut self) {
        let mut inside = self.rest[1..].chars();
        self.read.push('\'');
        let mut ended = false;
        while let Some(c) = inside.next() {
            if c == '\\' {
                if inside.next() == Some('n') {
                    self.read.push('\n');
                }
                continue;
            }
            self.read.push(c);
            if c == '\'' {
                ended = true;
                break;
            }
        }
        self.whole &= ended;
        (self.before, self.rest) = ('\'', inside.as_str());
    }

    /// Takes the texts that begin behind a line. A shell on the line reads
    /// them, whatever stands before it.
    fn texts_behind_the_line(&mut self) {
        let texts = std::mem::take(&mut self.ends);
        let scripts: Vec<Script> = texts
            .iter()
            .filter_map(|end| self.text_up_to(end))
            .collect();
        let read = &self.read;
        let mut line = self.commands[self.line..].iter_mut().rev();
        if !scripts.is_empty()
            && let Some(reader) = line.find(|command| shell(&command.words(read)).is_some())
        {
            reader.handed = scripts;
        }
        self.line = self.commands.len();
    }

    /// Takes the text up to its end word, and that word. Gives the script it
    /// was read as.
    fn text_up_to(&mut self, end: &End) -> Option<Script> {
        let (text, rest) = self.rest.split_at(end.find(self.rest));
        // Without quotes around the word the lines are joined before anybody
        // reads the text.
        let lines = joined(text);
        let text = if end.quoted { text } else { &lines };
        let script = self.apart.then(|| read_inside(text, self.inside)).flatten();
        let text = match &script {
            Some(script) => &script.text,
            None if self.apart => "",
            None => &lines,
        };
        self.read.push_str(text);
        // The end stays a line of its own.
        if !text.is_empty() && !text.ends_with('\n') && !rest.is_empty() {
            self.read.push('\n');
        }
        self.rest = rest;
        let end = rest.split_inclusive('\n').next().unwrap_or_default();
        self.keep(end.len());
        script
    }

    /// A comment goes, up to the end of its line or of its backticks. In a
    /// text it stays without its quotes, since the shell around that text
    /// may run what a `$(…)` in it says.
    fn comment(&mut self) {
        let in_ticks = self.open.last() == Some(&Open::Ticks);
        let is_end = |c: char| c == '\n' || (c == '`' && in_ticks);
        let length = self.rest.find(is_end).unwrap_or(self.rest.len());
        let (comment, rest) = self.rest.split_at(length);
        if self.inside > 0 {
            let comment = comment.replace(['\'', '"'], "");
            self.read.push_str(comment.trim_end_matches('\\'));
        }
        self.rest = rest;
    }

    /// The place where commands are being read. The outermost is left at
    /// the end alone.
    fn place(&mut self) -> &mut Place {
        self.places.last_mut().expect("a place to read at")
    }

    fn enter(&mut self, open: Open, hidden: bool) {
        self.open.push(open);
        self.places.push(Place {
            hidden,
            ..Place::default()
        });
    }

    fn leave(&mut self) {
        self.end_command();
        self.places.pop();
        self.open.pop();
    }

    /// A `)`. Where no bracket is open it stands behind a word of `case`.
    fn close(&mut self) {
        // It may stand right behind `esac`.
        self.end_word();
        match self.open.last() {
            Some(Open::Bracket) => self.leave(),
            Some(Open::Sum) => drop(self.open.pop()),
            _ => {
                self.end_command();
                self.place().hidden = true;
            }
        }
    }

    /// A `<` or `>`. A number right before it is no word.
    fn redirect(&mut self) {
        if let Some(begin) = self.place().word {
            let word = &self.read[begin..];
            if word.bytes().all(|byte| byte.is_ascii_digit()) {
                self.place().word = None;
            }
        }
        self.end_word();
        self.place().is_file = true;
    }

    fn end_word(&mut self) {
        let end = self.read.len();
        let place = self.places.last_mut().expect("a place to read at");
        let Some(begin) = place.word.take().filter(|begin| *begin < end) else {
            return;
        };
        if std::mem::take(&mut place.is_file) {
            return;
        }
        let words = &mut place.words;
        match &self.read[begin..end] {
            // Behind it stands what a function does, or a group.
            "{" => {
                self.end_command();
                self.place().hidden = true;
                return;
            }
            "in" if words.len() > 1 && self.read[words[words.len() - 2].clone()] == *"case" => {
                words.clear();
                self.open.push(Open::Case);
                return;
            }
            "esac" if self.open.last() == Some(&Open::Case) => drop(self.open.pop()),
            _ => {}
        }
        words.push(begin..end);
    }

    fn end_command(&mut self) {
        self.end_word();
        let depth = self.places.len() - 1;
        let Place { words, hidden, .. } = std::mem::take(self.place());
        let Some(first) = words.first() else {
            return;
        };
        let before = self.read[..first.start].trim_end();
        let fed = before.ends_with('|') && !before.ends_with("||");
        self.commands.push(Command {
            words,
            hidden,
            depth,
            fed,
            handed: Vec::new(),
        });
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

    /// How long the text is up to this word. Where the word does not come,
    /// all is text.
    fn find(&self, rest: &str) -> usize {
        let mut length = 0;
        let mut goes = false;
        for line in rest.split_inclusive('\n') {
            let text = line.strip_suffix('\n').unwrap_or(line);
            let text = if self.tabs {
                text.trim_start_matches('\t')
            } else {
                text
            };
            if text == self.word && !goes {
                break;
            }
            goes = !self.quoted && goes_on(line);
            length += line.len();
        }
        length
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use maykr_git_lab::Scratch;

    use super::*;

    /// Asks from a directory that is not there.
    fn asked(command: &str) -> Vec<String> {
        texts(command, Path::new("/nowhere"), None)
    }

    /// One text is asked about.
    fn one(command: &str, text: &str) {
        assert_eq!(asked(command), [text], "{command:?}");
    }

    /// Two are.
    fn two(command: &str, first: &str, second: &str) {
        assert_eq!(asked(command), [first, second], "{command:?}");
    }

    /// The command is asked about as it is, and then this text.
    fn apart(command: &str, text: &str) {
        two(command, command, text);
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
            "x=$(case y in (a) b ;; esac; c) # d",
            "x=$(case y in (a) b ;; esac; c) # d",
            "x=$(case y in (a) b ;; esac; c) ",
        );
        // What stands behind the word of a `case` is asked about by itself.
        assert_eq!(
            asked("x=$(case y in a) b ;; esac; c) # d"),
            [
                "x=$(case y in a) b ;; esac; c) # d",
                "x=$(case y in a) b ;; esac; c) ",
                "b",
            ]
        );
        // One in `${…}` ends none, and one between backticks ends with them.
        two(
            "x=${y:-\"a )\"} # c",
            "x=${y:-\"a )\"} # c",
            "x=${y:-\"a )\"} ",
        );
        two("x=`ls # it's`; a", "x=`ls # it's`; a", "x=`ls `; a");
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
        two("echo $'a\\nb\\tc'", "echo $'a\\nb\\tc'", "echo $'a\nbc'");
        // In plain quotes, and behind an escaped dollar, a backslash is one.
        two("echo 'a\\' # b'", "echo 'a\\' # b'", "echo 'a\\' ");
        two("echo \\$'a\\' # b'", "echo \\$'a\\' # b'", "echo \\$'a\\' ");
        one("echo \"$'a\\\" # b'\"", "echo \"$'a\\\" # b'\"");
    }

    #[test]
    fn a_text_behind_its_end_word_is_left_as_it_is_and_then_taken_out() {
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
            let text = format!("{head}\nit's \"it\n# x (#1)\n E\n{end}\n");
            let command = format!("{text}ls # don't");
            let taken_out = format!("{head}\n{end}\nls ");
            assert_eq!(asked(&command), [command, format!("{text}ls "), taken_out]);
        }
        // Two of them, one behind the other.
        let command = "cat <<A <<-'B' # c\n1'\nA\n2\"\n\tB\nx # y";
        assert_eq!(
            asked(command),
            [
                command,
                "cat <<A <<-'B' \n1'\nA\n2\"\n\tB\nx ",
                "cat <<A <<-'B' \nA\n\tB\nx ",
            ]
        );
        // Without its end it goes on to the end of the command.
        apart("cat <<'E'\nit's\n E\n\tE\nE F\nls # x", "cat <<'E'\n");
        for command in ["cat <<'E'\nls # x", "cat <<E", "cat <<"] {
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
    fn a_text_a_shell_can_read_is_read_as_a_script() {
        for (command, text) in [
            // Its comments stay without their quotes: the shell around it may
            // run what stands in one.
            (
                "bash <<'E'\n# it's\na 'b' \"c\"\nE",
                "bash <<'E'\n# its\na 'b' \"c\"\nE",
            ),
            // One in the other.
            ("a <<'E'\nb <<'F'\nit's\nF\nE", "a <<'E'\nb <<'F'\nF\nE"),
            // Two quotes too many open none, and nor does a bracket.
            ("a <<E\n'it's' (\nE\nb", "a <<E\nE\nb"),
        ] {
            apart(command, text);
        }
        // A comment ends with its line. But without quotes around the end
        // word the lines are joined first.
        two(
            "bash <<'E'\na # b \\\nc\nE",
            "bash <<'E'\na # b c\nE",
            "bash <<'E'\na # b \nc\nE",
        );
        one("bash <<E\na # b \\\nc\nE", "bash <<E\na # b c\nE");
        // The lines in quotes are read as well.
        two("a '# b \\\nc'", "a '# b c'", "a '# b \nc'");
        apart("a 'b # \"c\nd'", "a 'b # c\nd'");
        // What is no script stays there, and so does what is one line.
        for command in ["awk '\n# \"x\n\" {'", "grep '# \"x\"' a"] {
            one(command, command);
        }
        // Not more of them than anybody writes.
        let one = "a <<'E'\n";
        let last = asked(&(one.repeat(100_000) + "it's")).pop();
        assert!(last == Some(one.repeat(DEEPEST + 1)), "it is another");
    }

    #[test]
    fn an_apostrophe_in_quotes_in_quotes_goes() {
        for (command, text) in [
            ("a \"$(b \"it's\")\" 'c'", "a \"$(b \"its\")\" 'c'"),
            ("a \"${b:-\"it's\"}\" && c", "a \"${b:-\"its\"}\" && c"),
            ("a \"`b \"it's\"`\"", "a \"`b \"its\"`\""),
        ] {
            apart(command, text);
        }
        // The tool reads these.
        for command in [
            "a \"it's\" 'b'",
            "a \"${b:-it's}\" 'c'",
            "a \"$(b 'c d')\"",
            "a ${b:-'c }'} 'd'",
            "a \"$(b \"c\")\" 'd'",
        ] {
            one(command, command);
        }
    }

    /// The commands in a script, their words with a `|` between them. A `!`
    /// marks a hidden one.
    fn commands(script: &str) -> Vec<String> {
        let script = read(script, true, 0);
        let commands = script.commands.iter().map(|command| {
            let mark = if command.hidden { "!" } else { "" };
            format!("{mark}{}", command.words(&script.text).join("|"))
        });
        commands.collect()
    }

    #[test]
    fn the_commands_of_a_script_are_found() {
        for (script, found) in [
            (
                "a b; c && d|e & f\ng",
                &["a|b", "c", "d", "e", "f", "g"][..],
            ),
            ("  a\t'b c' \"d e\"f \\ g ", &["a|'b c'|\"d e\"f|\\ g"]),
            (
                "a ${b:-c d} ${#e} \"${f}g\"",
                &["a|${b:-c d}|${#e}|\"${f}g\""],
            ),
            ("a $((1 + 2))b", &["(1|+|2", "a|$((1 + 2))b"]),
            ("a \\\nb # c\nd", &["a|b", "d"]),
            // In brackets and in quotes.
            ("a $(b; c d) e", &["b", "c|d", "a|$(b; c d)|e"]),
            (
                "a \"$(b \"c d\")\" e",
                &["b|\"c d\"", "a|\"$(b \"c d\")\"|e"],
            ),
            ("a `b c` d", &["b|c", "a|`b c`|d"]),
            ("(a b) && c", &["a|b", "(a b)", "c"]),
            ("a $(b", &["b", "a|$(b"]),
            ("a \"b; c", &["a|\"b; c"]),
            // The file of a redirection is no word, and its number is none.
            ("a > b 2>&1 c >&2 | d", &["a|c", "d"]),
            ("a &>b c >| d <e f", &["a|c|f"]),
            ("a 2 >b 3<c", &["a|2"]),
            ("a <(b c) d", &["b|c", "a|d"]),
            ("a <<E b\nc; d\nE\ne", &["a|b", "e"]),
            ("a <<<b c", &["a|b|c"]),
            ("a <<< 'b c' > d", &["a|'b c'"]),
            // Behind a brace, and behind a word of `case`.
            ("f() { a b; c; }", &["f()", "!a|b", "c", "}"]),
            ("function f { a; }", &["function|f", "!a", "}"]),
            ("f() (a; b)", &["!a", "b", "f()|(a; b)"]),
            ("(a) && (b)", &["a", "(a)", "b", "(b)"]),
            (
                "case $x in a|b) c d; e ;; *) f ;; esac; g",
                &["a", "b", "!c|d", "e", "*", "!f", "esac", "g"],
            ),
            (
                "x=$(case y in a) b ;; esac) c",
                &["a", "!b", "esac", "x=$(case y in a) b ;; esac)|c"],
            ),
            ("case y in (a) b ;; esac; c", &["a", "(a)|b", "esac", "c"]),
        ] {
            assert_eq!(commands(script), found, "{script:?}");
        }
    }

    #[test]
    fn a_command_the_tool_misreads_at_its_place_stands_by_itself() {
        for (command, text) in [
            ("f() { a; b; }; gtimeout 5 c", "a\ntimeout 5 c"),
            ("x=$(git checkout ./a)", "git checkout -- ./a"),
            // In what a shell is handed, too, and in that one again.
            ("sh -c 'a; gfind b' | c", "find b"),
            ("sh -c \"sh -c \\\"grm b\\\"\"", "rm b"),
            ("ssh h 'f() { a; }' 'gfind c'", "a\nfind c"),
            ("sh <<< 'gfind a'", "find a"),
            ("sh <<'E'\ngfind a\nE", "find a"),
            ("a <<E | sh | b\ngfind a\nE", "find a"),
            ("x=$(sh <<E\ngfind a\nE\n)", "find a"),
            ("sh <<'E'\nsh -c 'gfind a'\nE", "find a"),
            ("echo 'gfind a' | sh", "find a"),
            ("echo 'gfind a' |\n  sudo sh -s", "find a"),
            // One in quotes stands there once more without its comments.
            ("eval \"# it's\na\"", "\na"),
            ("sh -c \"a # b\" 'c d'", "a "),
            ("echo 'a # b' | sh", "a "),
            // Where they are none, they stay.
            ("sh -c \"a # it's\" \"it's # b\"", "a "),
            // What is typed in another terminal stands there in any case.
            ("tmux send-keys -t a 'b c' Enter", "b c"),
            (
                "a tmux new \"sh -c 'gfind b'\" 'c'",
                "find b\nsh -c 'gfind b'\nc",
            ),
        ] {
            apart(command, text);
        }
        // Nobody runs these.
        for command in [
            "a <<'E'\ngfind a\nE",
            "a <<'E' > b\ngfind a\nE\nsh b",
            "sh a\nb <<'E'\ngfind a\nE",
            "echo 'gfind a'",
            "echo 'gfind a'; sh",
            "echo 'gfind a' || sh",
        ] {
            one(command, command);
        }
        // Behind it stands the whole, where that says something new.
        apart("a <<E\nit's\nE\ngfind b", "find b\na <<E\nE\ngfind b");
        assert_eq!(
            asked("f() { a; } # b"),
            ["f() { a; } # b", "f() { a; } ", "a"]
        );
    }

    #[test]
    fn a_command_runs_where_the_ones_before_it_went() {
        let scratch = Scratch::new("guard-places");
        let dir = scratch.path();
        let home = dir.join("src/deep");
        fs::create_dir_all(&home).expect("a directory");
        for file in ["a", "src/b", "src/deep/c"] {
            fs::write(dir.join(file), "x").expect("a file");
        }
        for (command, checked_out) in [
            ("git checkout a", "a"),
            ("cd src && git checkout b", "b"),
            ("cd src; cd deep; git checkout c", "c"),
            ("pushd \"src\" && ls && git checkout b", "b"),
            ("sh -c 'cd src && git checkout b'", "b"),
            // Where nobody knows, it is where it was.
            ("cd $x && git checkout a", "a"),
            // Out of brackets, and back.
            ("(cd src; cd deep; ls); git checkout a", "a"),
            ("cd src && (cd deep) && git checkout b", "b"),
            ("x=$(cd src && git checkout b)", "b"),
            ("cd src; ls; cd -; git checkout a", "a"),
            ("pushd src; cd deep; popd; git checkout b", "b"),
            ("popd; git checkout a", "a"),
            ("cd ~ && git checkout c", "c"),
        ] {
            let last = texts(command, dir, Some(&home)).pop();
            let asked = format!("git checkout -- {checked_out}");
            assert_eq!(last, Some(asked), "{command:?}");
        }
        for command in [
            "git checkout b",
            "cd src && git checkout a",
            "(cd src && git checkout a)",
            "(cd src) && git checkout b",
            "sh -c 'cd src' && git checkout b",
        ] {
            assert_eq!(texts(command, dir, Some(&home)), [command]);
        }
    }

    #[test]
    fn a_long_script_is_read_in_time() {
        // No more than the tool reads is collected, here one in the other.
        let last = asked(&"gfind $(".repeat(5000)).pop().expect("a text");
        assert!(last.len() > LONGEST && last.len() < 2 * LONGEST);
        // Many commands take no longer than their length.
        let last = asked(&"gfind a\n".repeat(50_000)).pop();
        assert_eq!(last.map(|text| text.len()), Some(50_000 * 7 - 1));
    }

    #[test]
    fn no_command_breaks_the_reading() {
        // Every row of four of these, by itself and behind some beginnings.
        let pieces = [
            "\\", "'", "\"", "$", "(", ")", "#", "<<", "<<-", "\n", " ", "E", "ü", "`", "{", "}",
        ];
        let mut rows = ["", "\"$(", "case x in "].map(str::to_owned).to_vec();
        for _ in 0..4 {
            let longer = rows
                .iter()
                .flat_map(|row| pieces.map(|piece| format!("{row}{piece}")));
            rows = longer.collect();
        }
        for row in &rows {
            for apart in [false, true] {
                let script = read(row, apart, 0);
                assert!(script.text.len() <= row.len(), "{row:?}: {:?}", script.text);
            }
            assert!(!asked(row).is_empty(), "{row:?}");
        }
        // Nor does one with more brackets than anybody writes.
        assert_eq!(asked(&"(".repeat(1 << 20)).len(), 1);
    }
}
