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
//! - It reads a text behind `<<` as it is written. The shell that gets it may
//!   find `$(…)` where `\$(…)` is written.
//! - It looks for that text behind the whole statement, `cat <<A && {` up to its
//!   `}`, and takes the commands it finds there for one. The shells look
//!   behind the line.
//! - It follows few scripts from the file they are written to into the shell that
//!   runs them.
//! - Some commands it knows only at some places, or in some words (`apart`).

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use crate::apart::{
    begin, by_itself, file_names, is, is_behind_words_of_the_shell, is_of_the_shell, is_terminal,
    may_be_a_script, may_run_a_text, names_anew, quoted, reads_its_input, run_by, shell,
    starts_a_shell, unquoted,
};
use crate::checkout::Here;
use crate::rules::LONGEST;

/// The texts to ask about. The command may run when all of them may. `dir`
/// is the directory it would run in, and `home` the home of its user.
///
/// - The first is the command with its lines joined.
/// - The second is what a shell takes from it, as far as `read` can tell.
/// - The third is the command taken apart: the commands in it that the tool
///   misreads where they stand, each on a line of its own, and all of it once
///   more where the texts that stand in it may hide something from the tool.
/// - The fourth is the same, with each text behind `<<` where the tool looks
///   for it.
///
/// All but the first are asked about where they say something new, and none
/// stands in the place of another: a slip in reading opens nothing that the
/// tool stops.
///
/// Comments before the command are certain, and are in none of them.
pub(crate) fn texts(command: &str, dir: &Path, home: Option<&Path>) -> Vec<String> {
    let begun = behind_comments(command);
    let mut texts = vec![joined(begun), read(begun, How::Whole, 0).text];
    for how in [How::Apart, How::Untangled] {
        let apart = read(begun, how, 0);
        let mut lines = String::new();
        let (whole, is_new) = misread(&apart, false, Here::new(dir, home), &mut lines);
        if is_new || apart.text != texts[1] {
            lines.push_str(&whole);
        } else {
            lines.pop();
        }
        texts.push(lines);
    }
    texts.dedup();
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
/// quotes by the command that is piped into it. It stands there once more where
/// that shell gets or takes something else than is written, where it can be
/// nothing but its script, and where it is typed in another terminal. A shell
/// that `waits` may be handed any text of its script. And what a command says is
/// a script where it runs later.
///
/// Gives the text of the script, and whether it says something new. A text that
/// somebody else than a shell gets behind `<<` may be run in a way that is not
/// seen here. The tool knows most. So the commands that it misreads in there
/// stand right before that text, if anything in this script, or in one around it,
/// `runs` a text at all. And where it misses a program that something before it
/// hides, it finds it behind a command of its own.
fn misread(script: &Script, runs: bool, here: Here<'_>, lines: &mut String) -> (String, bool) {
    // What stands in the place of a part of the text.
    let mut changes: Vec<(Range<usize>, String)> = Vec::new();
    // Where a text stands that is in `lines`. Twice may be too much for the tool.
    let mut handed = Vec::new();
    let mut length = 0;
    // What a bracket changes counts in it alone: one for each around a command.
    // The words are those of the commands that a pipe comes from.
    let mut places = vec![(here, Vec::new())];
    let waits = script.commands.iter().any(|it| it.waits(&script.text));
    let may_run = |command: &Command| may_run_a_text(&command.words(&script.text));
    let runs = runs || script.commands.iter().any(may_run);
    for (command, is_run) in script.commands.iter().zip(script.run_later()) {
        places.truncate(command.shared + 1);
        while places.len() <= command.depth {
            places.extend(places.last().cloned());
        }
        let (here, piped) = &mut places[command.depth];
        if !command.fed {
            piped.clear();
        }
        let words = command.words(&script.text);
        let shell = shell(&words);
        // A declaration may stay. Where the tool finds one, it takes no
        // directory of `mktemp` for one any more.
        let program = begin(&words);
        let is_program = words
            .get(program)
            .is_some_and(|word| !DECLARATIONS.contains(word));
        if is_program && (command.hidden || is_behind_words_of_the_shell(&words)) {
            let at = command.words[program].start;
            changes.push((at..at, format!("{NOTHING}; ")));
        }
        for command in by_itself(&words, command.is_alone, here) {
            add(&command, lines);
        }
        for text in &command.texts {
            misread(text, runs, here.clone(), lines);
        }
        if shell.is_some() || waits || is_run {
            let is_typed = words.iter().any(is_terminal);
            let sure = waits || is_run || is_typed || reads_its_input(&words);
            let mut hand = |script: &Script, once_more: bool| {
                let (text, is_new) = misread(script, runs, here.clone(), lines);
                let is_new = script.whole && (once_more || is_new);
                if is_new {
                    // This shell fills the bracket in. What it says is typed or
                    // written, and it is no program.
                    let is_filled = text.starts_with("$(") || text.starts_with('`');
                    if is_filled && (is_typed || is_run) {
                        lines.extend([NOTHING, " "]);
                    }
                    add(&text, lines);
                }
                is_new
            };
            for text in &command.handed {
                if hand(&text.script, sure || text.unescaped) {
                    handed.push((text.place.clone(), String::new()));
                }
            }
            let (own, said) = match shell {
                Some(shell) => (&words[shell + 1..], &piped[..]),
                None => (&[][..], &words[..]),
            };
            // `echo` and `printf` say the end of a line so.
            let said = quoted(said).map(|text| text.replace("\\n", "\n"));
            for text in quoted(own).chain(said) {
                let script = read(&text, script.how, 0);
                hand(&script, sure || script.text != text);
            }
        } else if runs {
            for written in command.handed.iter().filter(|it| it.script.whole) {
                let mut text = String::new();
                let (whole, _) = misread(&written.script, runs, here.clone(), &mut text);
                text.push_str(&whole);
                length += text.len();
                // In quotes it says the same without its backslashes.
                if written.unescaped {
                    let word = &script.text[written.end.clone()];
                    changes.push((written.end.clone(), format!("'{word}'")));
                }
                if text != script.text[written.place.clone()] {
                    changes.push((written.place.clone(), text));
                }
            }
        }
        // The tool does not read as much, and that is a no.
        if lines.len() + length > LONGEST {
            lines.extend(changes.drain(..).map(|(_, text)| text));
            break;
        }
        here.follow(&words, piped);
        piped.extend(words);
    }
    let is_new = !changes.is_empty();
    changes.append(&mut handed);
    changes.sort_by_key(|(place, _)| place.start);
    let mut whole = String::with_capacity(script.text.len() + length);
    let mut taken = 0;
    for (place, text) in changes {
        whole.push_str(&script.text[taken..place.start]);
        whole.push_str(&text);
        taken = place.end;
    }
    whole.push_str(&script.text[taken..]);
    (whole, is_new)
}

/// A command that does nothing. Beside a `:` the tool takes some documents for
/// scripts.
const NOTHING: &str = "true";

/// The words of the shell that say what a variable is, and run no program.
const DECLARATIONS: &[&str] = &["declare", "export", "local", "readonly", "typeset"];

/// Adds a text on lines of its own.
fn add(text: &str, lines: &mut String) {
    lines.push_str(text);
    if !text.ends_with('\n') {
        lines.push('\n');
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
    how: How,
    /// What a shell takes from it.
    text: String,
    commands: Vec<Command>,
    /// Every quote in it is closed. In a text that is no script one mostly
    /// is not.
    whole: bool,
}

impl Script {
    /// For each of its commands whether what it says is a script that runs
    /// later: it goes to a file, and a command that can run a text names that, or
    /// gets it through a pipe. The tool knows most of them itself, but not in a
    /// `$(…)`, in what a shell is handed, where `echo` writes them, and behind
    /// some words that have nothing to do with them.
    fn run_later(&self) -> Vec<bool> {
        let written = self.commands.iter().map(|it| it.written(&self.text));
        let written: Vec<Vec<String>> = written.collect();
        if written.iter().all(Vec::is_empty) {
            return vec![false; written.len()];
        }
        // Nobody knows which file it is by `$x` or `*.sh`.
        let is_any = |word: &str| {
            let names = file_names(word);
            names.iter().any(|name| name.contains(['$', '*', '{']))
        };
        let (mut run, mut runs_any) = (HashSet::new(), false);
        let mut piped = Vec::new();
        for command in &self.commands {
            if !command.fed {
                piped.clear();
            }
            let words = command.words(&self.text);
            let reads = command.reads.iter().map(|file| &self.text[file.clone()]);
            piped.extend(reads);
            let runs = may_run_a_text(&words) || words.iter().any(is_terminal);
            runs_any |= runs && piped.iter().chain(run_by(&words)).copied().any(is_any);
            piped.extend(words);
            if runs {
                run.extend(piped.drain(..).flat_map(file_names));
            }
        }
        let mut is_run = vec![false; written.len()];
        for (at, command) in self.commands.iter().enumerate().rev() {
            // It may have had another name before.
            let words = command.words(&self.text);
            if words.iter().any(|word| names_anew(word)) {
                let names: Vec<_> = words.iter().flat_map(|word| file_names(word)).collect();
                if names.last().is_some_and(|name| run.contains(name)) {
                    run.extend(names);
                }
            }
            let may_run = |file: &String| run.contains(file) || runs_any && may_be_a_script(file);
            is_run[at] |= written[at].iter().any(may_run);
            // What comes through a pipe goes there too, and so does what a group
            // says. That is all before its end for this.
            let before = self.commands[..at].iter().rev();
            let with_it = if !is_run[at] {
                0
            } else if command.closes(&self.text) {
                before.take_while(|it| it.depth >= command.depth).count()
            } else {
                usize::from(command.fed)
            };
            is_run[at - with_it..at].fill(true);
        }
        // Another than the one that writes it may be taken for the reader of a
        // text.
        for (at, command) in self.commands.iter().enumerate() {
            let passed = command.handed.iter().map(|text| text.passed).max();
            is_run[at] |= is_run[at - passed.unwrap_or(0)..at].contains(&true);
        }
        is_run
    }
}

/// A text behind `<<`.
struct Handed {
    /// The script it is for the command that reads it.
    script: Script,
    /// It is written with backslashes that go before that.
    unescaped: bool,
    /// Where it stands, and where the word is named that ends it.
    place: Range<usize>,
    end: Range<usize>,
    /// How many commands it went by before the one that reads it.
    passed: usize,
}

/// One command in a script: where its words stand in the text. The file of a
/// redirection is none of them, and the text behind `<<<` is one.
struct Command {
    words: Vec<Range<usize>>,
    /// It stands where the tool misses some commands.
    hidden: bool,
    /// The same, and it finds them only where they stand alone.
    is_alone: bool,
    /// How many brackets are around it.
    depth: usize,
    /// How many of those are around the command before it, too.
    shared: usize,
    /// It reads what the one before it says.
    fed: bool,
    /// The files that it reads, and those that it writes, by a redirection.
    reads: Vec<Range<usize>>,
    writes: Vec<Range<usize>>,
    /// The texts behind `<<` that it reads.
    handed: Vec<Handed>,
    /// The commands in the texts behind its line. The shell around them runs
    /// those.
    texts: Vec<Script>,
}

impl Command {
    fn words<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.words.iter().map(|word| &text[word.clone()]).collect()
    }

    /// The names of the files that it writes. A device keeps nothing.
    fn written(&self, text: &str) -> Vec<String> {
        let words = self.words(text);
        let tee = words.iter().position(|word| is(word, "tee"));
        let by_tee = tee.map_or(&[][..], |tee| &words[tee + 1..]);
        let files = self.writes.iter().map(|file| &text[file.clone()]);
        let files = files.chain(by_tee.iter().copied());
        let kept = files.filter(|file| !file.starts_with("/dev/"));
        kept.flat_map(file_names).collect()
    }

    /// Whether it is a shell that reads its script from nothing that stands with
    /// it. Then the group or the function around it gets that.
    fn waits(&self, text: &str) -> bool {
        let given = self.fed || !self.reads.is_empty() || !self.handed.is_empty();
        let words = self.words(text);
        !given && starts_a_shell(&words) && reads_its_input(&words)
    }

    /// Whether it is all of a `(…)`, or closes something else that holds
    /// commands.
    fn closes(&self, text: &str) -> bool {
        let first = &text[self.words[0].clone()];
        first.starts_with('(') || ["}", "done", "esac", "fi"].contains(&first)
    }
}

/// How many texts are read that stand in each other.
const DEEPEST: usize = 4;

/// How a script is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// As a shell takes it: its lines joined, without its comments, and
    /// without what is escaped in `$'…'`. The rest stays as it is written.
    Whole,
    /// So it says less, and nothing in it can hide a command. A text behind
    /// `<<` is read as a script itself, or goes where it is none. So is one of
    /// several lines in `'…'`, but that one stays. In quotes that stand in
    /// quotes no apostrophe is left.
    Apart,
    /// The same, and each text behind `<<` stands right behind the command that
    /// reads it.
    Untangled,
}

/// Reads a script. `inside` says in how many other texts it stands.
///
/// This knows quotes, brackets, `case` and the texts behind `<<`, since an
/// apostrophe in one of those is only that. It is no shell.
fn read(text: &str, how: How, inside: usize) -> Script {
    read_as(None, text, how, inside)
}

/// The commands that a shell runs in a text behind `<<`, where the word that
/// ends it stands in no quotes. There no quote is one, but the tool may take
/// it for one and miss what stands behind it.
fn read_text(text: &str, how: How, inside: usize) -> Script {
    let mut script = read_as(Some(Open::Text), text, how, inside);
    script.commands.retain(|command| command.depth > 0);
    for command in &mut script.commands {
        command.is_alone = true;
    }
    script
}

fn read_as(what: Option<Open>, text: &str, how: How, inside: usize) -> Script {
    let mut text = Cow::from(text);
    while let Some(next) = untangled(what, &text).filter(|_| how == How::Untangled) {
        text = next.into();
    }
    let reader = Reader::over(what, &text, how, inside);
    Script {
        how,
        text: reader.read,
        commands: reader.commands,
        whole: reader.whole && reader.quotes == 0,
    }
}

/// The script with a text behind `<<` right behind the command that reads it,
/// and what else is on that line behind the text. `None` where the tool finds
/// every text without that.
///
/// It does not where that line has another text, or something that goes on
/// behind it. And where the line has a `;`, a `&` or a `)` behind the `<<`, it
/// cannot read the script, and leaves out some of its rules. No line begins with
/// `&&`, so `NOTHING` stands before that. A line around another that has changed
/// waits for its turn.
fn untangled(what: Option<Open>, text: &str) -> Option<String> {
    let reader = Reader::over(what, text, How::Whole, 0);
    (reader.done > 0).then(|| reader.untangled + &text[reader.done..])
}

/// A text that stands in `inside` others, as a shell takes it that reads it.
/// `None` where it is no script.
fn read_inside(text: &str, how: How, inside: usize) -> Option<Script> {
    let script = (inside < DEEPEST).then(|| read(text, how, inside + 1))?;
    script.whole.then_some(script)
}

/// A text behind `<<` as the command gets it that reads it, where the word that
/// ends it stands in no quotes.
fn unescaped(text: &str) -> String {
    let mut unescaped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.next_if(|next| c == '\\' && "\\$`".contains(*next));
        unescaped.push(next.unwrap_or(c));
    }
    unescaped
}

struct Reader<'a> {
    script: &'a str,
    /// What of the script is not read yet.
    rest: &'a str,
    /// What stands before `rest`, a backslash where it is escaped.
    before: char,
    read: String,
    open: Vec<Open>,
    /// How many of those are quotes.
    quotes: usize,
    /// Where commands stand: the whole, and each bracket open in it.
    places: Vec<Place>,
    /// How many brackets have been open since the last command.
    shared: usize,
    commands: Vec<Command>,
    /// The tool waits for a text behind `<<` that does not come.
    missing: bool,
    whole: bool,
    how: How,
    inside: usize,
    /// The script as `untangled` has it, up to the place `done` in it.
    untangled: String,
    done: usize,
}

/// What is open and not closed yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Quotes,
    /// A text behind `<<`. It is like one in quotes, but no quote ends it.
    Text,
    /// `${…}`. In quotes an apostrophe is only that in it, too.
    Brace {
        quoted: bool,
    },
    /// `(…)`. Commands stand there.
    Group,
    /// `$(…)`. They stand there too, and what they say is a part of a word.
    Bracket,
    /// The same between backticks.
    Ticks,
    /// The second one of `((`, and those in it. Numbers stand there.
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
    reads: Vec<Range<usize>>,
    writes: Vec<Range<usize>>,
    hidden: bool,
    /// The texts that begin behind this line.
    ends: Vec<End>,
    /// The number of the first command on this line.
    line: usize,
}

impl<'a> Reader<'a> {
    /// Reads a script to its end.
    fn over(what: Option<Open>, script: &'a str, how: How, inside: usize) -> Self {
        let mut reader = Self {
            script,
            rest: script,
            // The first word begins as one behind a line does.
            before: '\n',
            read: String::with_capacity(script.len()),
            open: what.into_iter().collect(),
            quotes: 0,
            places: vec![Place::default()],
            shared: 0,
            commands: Vec::new(),
            missing: false,
            whole: true,
            how,
            inside,
            untangled: String::new(),
            done: 0,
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
        reader
    }

    /// The place in the script where the reader is.
    fn at(&self) -> usize {
        self.script.len() - self.rest.len()
    }

    fn is_apart(&self) -> bool {
        self.how != How::Whole
    }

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
        let quoted = matches!(
            open,
            Some(Open::Quotes | Open::Text | Open::Brace { quoted: true })
        );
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
                if self.is_apart() && self.quotes > 1 {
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
            // It opens what a function does, as in `f(){ a; }`.
            '{' if self.read.ends_with("()") => {
                self.end_word();
                self.place().word = Some(self.read.len());
            }
            '#' if BLANKS.contains(&self.before) || "`;&|()<>".contains(self.before) => {
                return self.comment();
            }
            '(' if open == Some(Open::Sum) || self.begins_a_sum() => self.open.push(Open::Sum),
            '(' => {
                let hidden = self.hides_a_group();
                self.tangle();
                self.enter(Open::Group, hidden);
            }
            ')' => self.close(),
            '<' if self.rest.starts_with("<<<") => {
                self.end_word();
                return self.keep(3);
            }
            '<' if self.rest.starts_with("<<") && open != Some(Open::Sum) => {
                self.end_word();
                let (mut end, length) = End::read(self.rest);
                let mut begin = joined(&self.rest[..length]);
                if let Some(end) = &mut end {
                    let mut word = end.word.len();
                    if self.is_apart() && end.is_odd() {
                        begin = if end.quoted { "<<'E'" } else { "<<E" }.to_owned();
                        word = 1;
                    }
                    let behind = self.read.len() + begin.len();
                    end.at = behind - word..behind;
                }
                self.tangle();
                self.place().ends.extend(end);
                return self.put(&begin, length);
            }
            '<' | '>' => self.redirect(),
            ' ' | '\t' => self.end_word(),
            // `>&`, `>|` and `&>` are redirections.
            '&' | '|' if "<>".contains(self.before) => {}
            '&' if self.rest.starts_with("&>") => self.end_word(),
            ';' | '&' | '|' => {
                self.end_command();
                self.mark();
                if c == ';' || (c == '&' && self.before != '&' && !self.rest.starts_with("&&")) {
                    self.tangle();
                }
            }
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
        self.put(&self.rest[..length], length);
    }

    /// Takes this text in the place of the next `length` bytes.
    fn put(&mut self, text: &str, length: usize) {
        self.read.push_str(text);
        self.before = text.chars().next_back().unwrap_or(self.before);
        self.rest = &self.rest[length..];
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
        let script = (self.is_apart() && text.contains('\n'))
            .then(|| read_inside(text, self.how, self.inside))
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

    /// Takes the texts that begin behind a line. The command that has one reads
    /// it, or a shell that it is piped into.
    fn texts_behind_the_line(&mut self) {
        let ends = std::mem::take(&mut self.place().ends);
        let is_its_turn = ends.first().is_none_or(|end| end.cut >= Some(self.done));
        let (line, mut behind) = (self.at(), None);
        let mut texts = Vec::new();
        for end in ends {
            let begin = self.at();
            let cut = end.cut.filter(|_| end.is_tangled && is_its_turn);
            texts.push(self.text_up_to(end));
            let Some(cut) = cut else { continue };
            // The one before it may be a text of the same command.
            if behind.is_none() || cut > self.done {
                self.up_to(cut, behind.is_some());
                self.untangled.push('\n');
            }
            add(&self.script[begin..self.at()], &mut self.untangled);
            behind = Some(self.at());
        }
        if let Some(behind) = behind {
            self.up_to(line, true);
            self.done = behind;
        }
        let commands = self.commands.len();
        let first = std::mem::replace(&mut self.place().line, commands);
        if !self.is_apart() || self.inside >= DEEPEST {
            return;
        }
        let (whole, how, inside) = (&self.read, self.how, self.inside + 1);
        let line = &mut self.commands[first..];
        if let Some(last) = line.last_mut() {
            let run = texts.iter().filter(|(end, ..)| !end.quoted);
            last.texts
                .extend(run.map(|(_, _, text)| read_text(text, how, inside)));
        }
        for (end, place, text) in &texts {
            let owner = end.command.flatten();
            let line = &mut self.commands[owner.unwrap_or(first)..];
            let Some(reader) = reader(line, owner.is_none(), whole) else {
                continue;
            };
            let got = unescaped(text);
            let unescaped = !end.quoted && got != *text;
            line[reader].handed.push(Handed {
                script: read(if unescaped { &got } else { text }, how, inside),
                unescaped,
                place: place.clone(),
                end: end.at.clone(),
                passed: reader,
            });
        }
    }

    /// Takes the script into `untangled` up to this place, where it goes on
    /// behind a text or for the first time.
    fn up_to(&mut self, place: usize, is_behind_text: bool) {
        if is_behind_text {
            self.untangled.extend([NOTHING, " "]);
        }
        self.untangled.push_str(&self.script[self.done..place]);
        self.done = place;
    }

    /// Takes the text up to its end, and that. Gives where it stands now, and
    /// the text as it was.
    fn text_up_to(&mut self, end: End) -> (End, Range<usize>, String) {
        let (text, rest) = self.rest.split_at(end.find(self.rest));
        // Without quotes around the word the lines are joined before anybody
        // reads the text.
        let lines = joined(text);
        let text = if end.quoted { text } else { &lines };
        let is_apart = self.is_apart();
        let script = is_apart
            .then(|| read_inside(text, self.how, self.inside))
            .flatten();
        let read = match &script {
            Some(script) => &script.text,
            None if is_apart => "",
            None => &lines,
        };
        let place = self.read.len()..self.read.len() + read.len();
        self.read.push_str(read);
        // The end stays a line of its own.
        if !read.is_empty() && !read.ends_with('\n') && !rest.is_empty() {
            self.read.push('\n');
        }
        self.rest = rest;
        let line = rest.split_inclusive('\n').next().unwrap_or_default();
        let word = line.trim_end_matches('\n');
        let plain = match word {
            _ if !is_apart || word.is_empty() => word,
            _ if end.is_odd() => "E",
            // The tool may not find it behind these, and they may go.
            _ => word.trim_start_matches('\t'),
        };
        self.put(plain, word.len());
        self.keep(line.len() - word.len());
        (end, place, text.to_owned())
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
        let (mut ends, mut line) = (Vec::new(), self.commands.len());
        // The texts of a line stand behind it, in brackets or not. It is
        // another shell that reads `$(…)` or `<(…)`, and it knows none of them.
        if open == Open::Group && !"<>".contains(self.before) {
            ends.append(&mut self.place().ends);
            line = self.place().line;
        }
        self.open.push(open);
        self.places.push(Place {
            hidden,
            ends,
            line,
            ..Place::default()
        });
    }

    /// Whether the tool misses some commands in a `(…)` that begins here. So it
    /// does behind `f()` and behind words of the shell. At the beginning of a
    /// command, what is hidden there is so in it.
    fn hides_a_group(&mut self) -> bool {
        let end = self.read.len();
        let begun = self.place().word.filter(|begin| *begin < end);
        let mut words = self.place().words.clone();
        words.extend(begun.map(|begin| begin..end));
        let words: Vec<&str> = words.into_iter().map(|word| &self.read[word]).collect();
        !self.rest.strip_prefix('(').is_some_and(is_a_sum)
            && match words.last() {
                Some(last) => last.ends_with("()") || words.iter().all(is_of_the_shell),
                None => self.places.last().is_some_and(|place| place.hidden),
            }
    }

    /// Whether the second `(` of a sum comes next. Both of `<((a))` are for
    /// commands.
    fn begins_a_sum(&self) -> bool {
        let before = self.read.strip_suffix('(');
        before.is_some_and(|it| !it.ends_with(['<', '>', '='])) && is_a_sum(self.rest)
    }

    /// Notes where a command ends whose line goes on. The second half of `&&`
    /// is no end of its own.
    fn mark(&mut self) {
        if ";&|".contains(self.before) {
            return;
        }
        let at = self.at();
        for end in self.place().ends.iter_mut().filter(|end| !end.is_tangled) {
            end.cut = Some(at);
        }
    }

    /// Something stands here behind which the tool looks for the texts of the
    /// commands before it, or cannot read them.
    fn tangle(&mut self) {
        for end in &mut self.place().ends {
            end.is_tangled = end.cut.is_some();
        }
    }

    fn leave(&mut self) {
        self.end_command();
        let Some(place) = self.places.pop() else {
            return;
        };
        self.shared = self.shared.min(self.places.len().saturating_sub(1));
        let open = self.open.pop();
        let Some(around) = self.places.last_mut() else {
            return;
        };
        if open == Some(Open::Group) {
            around.ends.extend(place.ends);
            return;
        }
        // Behind `$(cat <<E)` most shells look for no text any more.
        self.missing |= !place.ends.is_empty();
    }

    /// A `)`. Where no bracket is open it stands behind a word of `case`.
    fn close(&mut self) {
        // It may stand right behind `esac`.
        self.end_word();
        match self.open.last() {
            Some(Open::Group) => {
                self.mark();
                self.tangle();
                self.leave();
                // It may stand around a word of `case`, too.
                if self.open.last() == Some(&Open::Case) && self.place().words.is_empty() {
                    self.place().word = None;
                    self.place().hidden = true;
                }
            }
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
        let words = self.place().words.clone();
        let words: Vec<&str> = words.into_iter().map(|word| &self.read[word]).collect();
        let is_before = begin(&words) == words.len();
        self.place().hidden |= is_before;
        self.place().is_file = true;
    }

    fn end_word(&mut self) {
        let end = self.read.len();
        let place = self.places.last_mut().expect("a place to read at");
        let Some(begin) = place.word.take().filter(|begin| *begin < end) else {
            return;
        };
        if std::mem::take(&mut place.is_file) {
            let before = self.read[..begin].trim_end();
            let files = if before.ends_with('<') {
                &mut place.reads
            } else {
                &mut place.writes
            };
            // `2>&1` names none, and in `<(…)` stand commands.
            if !before.ends_with('&') && !self.read[begin..].starts_with('(') {
                files.push(begin..end);
            }
            return;
        }
        let words = &mut place.words;
        match &self.read[begin..end] {
            // Behind it stands what a function does, or a group.
            "{" => {
                self.end_command();
                self.tangle();
                self.place().hidden = true;
                return;
            }
            "if" | "while" | "until" | "for" | "case" | "select" if words.is_empty() => {
                self.tangle();
            }
            "in" if words.len() > 1 && self.read[words[words.len() - 2].clone()] == *"case" => {
                words.clear();
                self.open.push(Open::Case);
                return;
            }
            "esac" if self.open.last() == Some(&Open::Case) => drop(self.open.pop()),
            _ => {}
        }
        self.place().words.push(begin..end);
    }

    fn end_command(&mut self) {
        self.end_word();
        let depth = self.places.len() - 1;
        let place = self.place();
        let hidden = std::mem::take(&mut place.hidden);
        let reads = std::mem::take(&mut place.reads);
        let writes = std::mem::take(&mut place.writes);
        let words = std::mem::take(&mut place.words);
        let Some(first) = words.first() else {
            return;
        };
        // In `(…)` the tool may not see the last flag of a command of git.
        let is_git = |word: &Range<usize>| is(&self.read[word.clone()], "git");
        let in_group = self.open.last() == Some(&Open::Group) && words.iter().any(is_git);
        let is_alone = in_group || self.missing;
        // The first one in a bracket reads what the bracket gets.
        let before = self.read[..first.start].trim_end_matches([' ', '\t', '\n', '(', '{']);
        // From a text that has moved away it gets nothing.
        let fed = before
            .strip_suffix('|')
            .is_some_and(|before| !before.ends_with('|') && !before.trim_end().ends_with(NOTHING));
        let command = Command {
            words,
            hidden,
            is_alone,
            depth,
            shared: std::mem::replace(&mut self.shared, depth),
            fed,
            reads,
            writes,
            handed: Vec::new(),
            texts: Vec::new(),
        };
        // What stands behind a bracket belongs to the commands in it.
        let owner = (!command.closes(&self.read)).then_some(self.commands.len());
        for end in &mut self.place().ends {
            end.command.get_or_insert(owner);
        }
        self.commands.push(command);
    }
}

/// Which of these commands reads a text behind `<<`: the first, which has it, or
/// one that it is piped into. A text behind a bracket is there `for_all` of them.
/// Best is a shell that can take it for its script. Their words stand in `text`.
fn reader(commands: &[Command], for_all: bool, text: &str) -> Option<usize> {
    let behind_pipe = |at: usize| {
        // What stands in a bracket goes before the bracket itself.
        let mut before = commands[..at].iter().enumerate().rev();
        let (feeds, before) = before.find(|(_, it)| it.depth <= commands[at].depth)?;
        let is_piped = commands[at].fed && (feeds == 0 || before.closes(text));
        is_piped.then_some(feeds + 1)
    };
    let piped = || (1..commands.len()).find_map(behind_pipe);
    let others = if for_all { Some(1) } else { piped() };
    let may_read = |at: &usize| *at == 0 || others.is_some_and(|others| *at >= others);
    let best = |at: &usize| {
        let words = commands[*at].words(text);
        shell(&words).map(|_| reads_its_input(&words))
    };
    (0..commands.len()).filter(may_read).max_by_key(best)
}

/// Whether the second `(` of `((` stands here, and numbers behind it. A shell
/// tells it by the end of that one, which has another `)` right behind it.
fn is_a_sum(text: &str) -> bool {
    let mut depth = 0;
    let end = text.find(|c: char| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    });
    text.starts_with('(') && end.is_none_or(|at| text[at + 1..].starts_with(')'))
}

/// The word that ends a text behind `<<`.
struct End {
    word: String,
    /// Where it is named in what is read, if it stands in no quotes.
    at: Range<usize>,
    /// A part of it stands in quotes. Then no line of the text goes on in
    /// the next.
    quoted: bool,
    /// Tabs may stand before it.
    tabs: bool,
    /// The number of the command that has it, once that is read. A bracket has
    /// none.
    command: Option<Option<usize>>,
    /// Where the line goes on behind the command that reads the text.
    cut: Option<usize>,
    /// The tool looks for the text behind what stands there.
    is_tangled: bool,
}

impl End {
    /// Reads `<<` and the word behind it, and says how long both are. There
    /// is none in `<<<`: there the text stands on the line itself.
    fn read(rest: &str) -> (Option<Self>, usize) {
        let behind = rest[2..].strip_prefix('-');
        let tabs = behind.is_some();
        let behind = behind.unwrap_or(&rest[2..]).trim_start_matches([' ', '\t']);
        let mut quote = None;
        let mut length = behind.len();
        let mut chars = behind.char_indices();
        while let Some((at, c)) = chars.next() {
            match quote {
                None if BLANKS.contains(&c) || ";&|()<>`".contains(c) => {
                    length = at;
                    break;
                }
                None if c == '\'' || c == '"' => quote = Some(c),
                Some(open) if c == open => quote = None,
                None | Some('"') if c == '\\' => drop(chars.next()),
                _ => {}
            }
        }
        let written = joined(&behind[..length]);
        let word = unquoted(&written);
        let quoted = word != written;
        let end = (length > 0).then_some(Self {
            word,
            at: 0..0,
            quoted,
            tabs,
            command: None,
            cut: None,
            is_tangled: false,
        });
        (end, rest.len() - behind.len() + length)
    }

    /// Whether the tool may not find it.
    fn is_odd(&self) -> bool {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || " _-".contains(c);
        !self.word.chars().all(is_plain)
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
        // The tool finds a command behind the word of a `case` where it is
        // not the first there.
        for word in ["a", "(a"] {
            let script = |b| format!("x=$(case y in {word}) {b} ;; esac; c) ");
            let texts = asked(&(script("b") + "# d"));
            assert_eq!(texts[1..], [script("b"), script("true; b")]);
        }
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
            ("cat <<$'E'", "E"),
            ("cat <<$\"E\"", "E"),
            ("cat <<E\\ F", "E F"),
            ("cat <<E", "E"),
            ("cat <<-E", "\t\tE"),
            ("cat <<'' > a", ""),
            ("cat <<< \"it's\" <<E", "E"),
            ("echo $((1<<2)) <<E", "E"),
            ("echo $(((1<<2) + 1)) <<E", "E"),
            ("((a = (1<<2))) <<E", "E"),
            ("git commit -m \"$(cat <<'E'", "E"),
        ] {
            let text = format!("{head}\nit's \"it\n# x (#1)\n E\n{end}\n");
            let command = format!("{text}ls # don't");
            // Behind tabs the tool may not find the end.
            let end = end.trim_start_matches('\t');
            let taken_out = format!("{head}\n{end}\nls ");
            let texts = asked(&command);
            assert_eq!(texts[..3], [command, format!("{text}ls "), taken_out]);
        }
        // Two of them, one behind the other.
        let command = "cat <<A <<-'B' # c\n1'\nA\n2\"\n\tB\nx # y";
        assert_eq!(
            asked(command),
            [
                command,
                "cat <<A <<-'B' \n1'\nA\n2\"\n\tB\nx ",
                "cat <<A <<-'B' \nA\nB\nx ",
            ]
        );
        // In a bracket begin the ones that stand there, and the others behind
        // the line around it.
        apart(
            "sh a <<'A' \"$(cat <<'B'\n1'\nB\n)\" 'x\ny'\ngfind 2\nA\nb",
            "find 2\nsh a <<'A' \"$(cat <<'B'\nB\n)\" 'x\ny'\ngfind 2\nA\nb",
        );
        assert_eq!(
            asked("(cat <<'A') && b\n1'\nA\nc")[1..],
            ["(cat <<'A') && b\nA\nc", "(cat <<'A'\nA\ntrue ) && b\nc"],
        );
        apart("a <<'A' <(b\nc)\n1'\nA\nd", "a <<'A' <(b\nc)\nA\nd");
        // Behind this bracket most shells look for no text. They run it.
        apart("x=$(cat <<'A')\na b\nA", "a b\nA");
        apart("x=`cat <<A`\na b", "a b");
        two(
            "cat <<'E'\\\nF\n1'\nEF\nb",
            "cat <<'E'F\n1'\nEF\nb",
            "cat <<'E'F\nEF\nb",
        );
        // One the tool may not find has a plain name in the last text.
        for (word, end, plain) in [
            ("'É'", "É", "'E'"),
            ("-@E", "\t@E", "E"),
            ("\"E\\\"\"", "E\"", "'E'"),
        ] {
            apart(
                &format!("a <<{word} b\nit's\n{end}\nc"),
                &format!("a <<{plain} b\nE\nc"),
            );
        }
        assert_eq!(
            asked("a <<'E\\'\nit's\nE\\\nb"),
            [
                "a <<'E\\'\nit's\nEb",
                "a <<'E\\'\nit's\nE\\\nb",
                "a <<'E'\nE\nb",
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
    fn a_text_stands_behind_the_command_that_reads_it() {
        for (script, text) in [
            // Another text on the line, behind any other command.
            (
                "a <<A && b <<B\n1\nA\n2\nB\nc\n",
                "a <<A \n1\nA\ntrue && b <<B\n2\nB\nc\n",
            ),
            (
                "a <<'A' > d | b <<-\"B\"\n1\nA\n\t2\n\tB",
                "a <<'A' > d \n1\nA\ntrue | b <<-\"B\"\n\t2\n\tB",
            ),
            (
                "a <<A; b <<B & c <<C\n1\nA\n2\nB\n3\nC\nd",
                "a <<A\n1\nA\ntrue ; b <<B \n2\nB\ntrue & c <<C\n3\nC\nd",
            ),
            (
                "(a <<A) && b <<B\n1\nA\n2\nB",
                "(a <<A\n1\nA\ntrue ) && b <<B\n2\nB",
            ),
            (
                "(a <<A; b <<B)\n1\nA\n2\nB",
                "(a <<A\n1\nA\ntrue ; b <<B\n2\nB\ntrue )\n",
            ),
            // Something that goes on behind the line.
            (
                "a <<A || {\n1\nA\nb\n}\nc",
                "a <<A \n1\nA\ntrue || {\nb\n}\nc",
            ),
            (
                "a <<A | (\n1\nA\nb\n)\nc",
                "a <<A \n1\nA\ntrue | (\nb\n)\nc",
            ),
            (
                "a <<A && if b; then\n1\nA\nc\nfi\nd",
                "a <<A \n1\nA\ntrue && if b; then\nc\nfi\nd",
            ),
            (
                "a <<A && (b <<B\n1\nA\n2\nB\nc)",
                "a <<A \n1\nA\ntrue && (b <<B\n2\nB\nc)",
            ),
            // What takes no harm stays with the command.
            (
                "a <<A | b && c 2>&1 && {\n1\nA\nd\n}",
                "a <<A | b && c 2>&1 \n1\nA\ntrue && {\nd\n}",
            ),
            // Behind these it cannot read the script.
            (
                "a <<A && b; c | d\n1\nA\ne",
                "a <<A && b\n1\nA\ntrue ; c | d\ne",
            ),
            ("a <<A &\n1\nA\nb", "a <<A \n1\nA\ntrue &\nb"),
            ("(a <<A) > b\n1\nA\nc", "(a <<A\n1\nA\ntrue ) > b\nc"),
            (
                "(a <<A) <<B\n1\nA\n2\nB\nc",
                "(a <<A\n1\nA\ntrue ) <<B\n2\nB\nc",
            ),
            // Two texts of one command stand together.
            (
                "a <<A <<B && c <<C || d <<D\n1\nA\n2\nB\n3\nC\n4\nD",
                "a <<A <<B \n1\nA\n2\nB\ntrue && c <<C \n3\nC\ntrue || d <<D\n4\nD",
            ),
            // In a bracket, and behind an earlier line.
            (
                "a\nx=$(b <<A && c <<B\n1\nA\n2\nB\n) && d <<D\n4\nD",
                "a\nx=$(b <<A \n1\nA\ntrue && c <<B\n2\nB\n) && d <<D\n4\nD",
            ),
            // Where an end does not come, the text is all there is.
            ("a <<A && b <<B\n1", "a <<A \n1\ntrue && b <<B\n"),
        ] {
            assert_eq!(untangled(None, script).as_deref(), Some(text), "{script:?}");
        }
        for word in ["if", "while", "until", "for", "case", "select"] {
            assert_eq!(
                untangled(None, &format!("a <<A && {word} b\n1\nA\nc")),
                Some(format!("a <<A \n1\nA\ntrue && {word} b\nc")),
            );
            assert_eq!(
                untangled(None, &format!("a <<A && b {word}\n1\nA\nc")),
                None
            );
        }
        for script in [
            "a && b",
            "a <<A && b 2>&1 | c &> d\n1\nA\ne",
            "a <<A <<B\n1\nA\n2\nB\nc",
            "a && b | c <<A\n1\nA\nd",
            "{ a; } && (b) && if c; then d <<A\n1\nA\nfi",
            "a <<A\n1\nA\nb && c <<B\n2\nB",
            "a <<<A && b <<B\n2\nB",
            // Most shells look for this one behind the line that closes it.
            "a <<A && x=$(\nb\n)\n1\nA\nc",
            "a <<A && b \"\n{ \"\n1\nA\nc",
            // What stands in a text is none.
            "a <<A\nb <<B && c <<C\nA\nd",
        ] {
            assert_eq!(untangled(None, script), None, "{script:?}");
        }
        // A line goes before the one around it.
        let script = "a <<A && { x=$(b <<B && c <<C\n1\nB\n2\nC\n)\n3\nA\n}";
        let once = "a <<A && { x=$(b <<B \n1\nB\ntrue && c <<C\n2\nC\n)\n3\nA\n}";
        let twice = "a <<A \n3\nA\ntrue && { x=$(b <<B \n1\nB\ntrue && c <<C\n2\nC\n)\n}";
        assert_eq!(untangled(None, script).as_deref(), Some(once));
        assert_eq!(untangled(None, once).as_deref(), Some(twice));
        assert_eq!(untangled(None, twice), None);
        assert_eq!(read(script, How::Untangled, 0).text, twice);
        // The commands in there are found as in any other script. That is the
        // last text, and takes the place of none.
        assert_eq!(
            asked("a <<'A' && b <<'B' || (\ngfind 1\nA\nit's\nB\ngfind c\n)\n./d\n"),
            [
                "a <<'A' && b <<'B' || (\ngfind 1\nA\nit's\nB\ngfind c\n)\n./d\n",
                "find c\na <<'A' && b <<'B' || (\nfind 1\ngfind 1\nA\nB\ngfind c\n)\n./d\n",
                "find c\na <<'A' \nfind 1\ngfind 1\nA\ntrue && b <<'B' \nB\ntrue || (\ngfind c\n)\n./d\n",
            ],
        );
        // So it is in every script that stands in another.
        let commands = "a <<A && b <<B\n1\nA\nB\n";
        let untangled = "a <<A \n1\nA\ntrue && b <<B\nB\n";
        for command in [
            format!("sh <<'E'\n{commands}E"),
            format!("sh -c '{commands}'"),
            format!("sh -c \"{commands}\""),
        ] {
            let texts = asked(&command);
            let holds = |text: &String| text.contains(untangled.trim());
            assert!(texts.iter().any(holds), "{texts:?}");
        }
    }

    #[test]
    fn a_text_goes_to_its_command_and_through_a_pipe() {
        for line in [
            "sh <<'E'",
            "sh <<'E' && b sh",
            "b <<'E' | sh",
            "b <<'E' | (c; sh)",
            "(b <<'E'; c) | sh",
            "(c; sh) <<'E'",
            "{ c; sh; } <<'E'",
            "if c; then sh; fi <<'E'",
            "(c; sh) <<'E' && d",
            "b <<'E' | c $(d) | b sh",
            "{ b <<'E'; } | c; { sh; }",
            "b <<'E' | (c sh)",
            "b <<'E' | { (c; d sh); }",
            "b <<'E' | $(c sh) d",
            // One that is written to a file goes to what runs that.
            "b <<'E' > c && sh c",
            "b >> d/c <<'E'; sudo ./c",
            "b <<'E' | d | tee -a c; sh c",
            "b <<'E' > c; sh < c",
            "(b <<'E'; d) > \"$D/c\"; cat \"$D/c\" | sh",
        ] {
            let texts = asked(&format!("{line}\ngfind a\nE"));
            assert!(texts[1].starts_with("find a\n"), "{texts:?}");
        }
        for line in [
            "b sh; b <<'E'",
            "c | sh\n(b) <<'E'",
            "b <<'E' && c sh",
            "(b; c) && b <<'E'; sh c",
            "b <<'E' && c | b sh",
            "b <<'E' > c && d c; sh d",
            "b <<'E' | c > d; b <<< c; ./c",
            "b <<'E' > /dev/tty; . /dev/tty",
            ". ./d; b <<'E'",
            "sudo /c/d; b <<'E'",
        ] {
            let texts = asked(&format!("{line}\ngfind a\nE"));
            assert_eq!(texts[1], format!("{line}\nfind a\ngfind a\nE"));
        }
        // Where nothing can run a text, it is none that is run.
        for line in ["b <<'E'", "b <<'E' && [ c/d ]", "x=$(b <<'E'"] {
            one(
                &format!("{line}\ngfind a\nE\n"),
                &format!("{line}\ngfind a\nE\n"),
            );
        }
        // What runs one may stand in the script around it, behind it too.
        let inner = "b <<'E'\nc <<'F'\ngfind a\nF\nE\n";
        let [.., asked] = &asked(&format!("{inner}./d"))[..] else {
            panic!("nothing is asked");
        };
        assert!(asked.contains("\nfind a\ngfind a\nF"), "{asked:?}");
    }

    #[test]
    fn what_a_command_says_is_a_script_where_that_runs_later() {
        for command in [
            "echo 'gfind a' > c; sh c",
            "printf 'gfind a\\n' | b | tee /d/c && . c",
            "{ b; echo 'gfind a'; } >> c; ./c",
        ] {
            let [_, asked] = &asked(command)[..] else {
                panic!("not two texts for {command:?}");
            };
            assert!(asked.starts_with("find a\ngfind a"), "{asked:?}");
        }
        // Nobody knows which one this is. And this shell fills the bracket in.
        for run in [
            "sh $d",
            "sh d/*",
            "find -exec sh {} +",
            "sudo . $d",
            "source $d",
            "$d a",
            "sh < $d",
            "a $d | sh",
        ] {
            apart(&format!("echo \"$(a) b\" > c; {run}"), "true $(a) b");
        }
        for file in ["c.sh", "c.bash", "e/c", "e.f/c", "$c", "\"$c/c.sh\""] {
            apart(&format!("echo \"$(a) b\" > {file}; $d"), "true $(a) b");
        }
        // It may be named in what a shell is handed, or somebody types, and have
        // another name by then.
        for run in [
            "sh -c './c d'",
            "ssh d \"cd e; sh c\"",
            "tmux new 'e/c'",
            "cp e/c /f/d && sh /f/d",
            "install -m 755 e/c d && ./d",
            "ln -s e/c d; mv d f; ./f",
        ] {
            let texts = asked(&format!("b > e/c <<'E'\nd\nE\n{run}"));
            assert!(texts[1].starts_with('d'), "{texts:?}");
        }
        for command in [
            "echo 'gfind a' > c; sh d",
            "echo 'gfind a' > c; cat c",
            "echo 'gfind a' > c; mv c d; sh e",
            "echo 'gfind a' > c; diff c d; sh d",
            "echo 'gfind a'; sh c > c",
            "(b) > c; echo 'gfind a'; sh c",
            "echo 'gfind a'; x=$( (b) > c; sh c)",
            "echo 'gfind a' >&2; sh 2",
            "echo 'gfind a' > c; a . c",
            // They run something else than this.
            "echo 'gfind a' > c; echo $SHELL",
            "echo 'gfind a' > c; a . '*' {}",
            "echo 'gfind a' > c; a $d ./e",
            "echo 'gfind a' > c; ssh $d e",
            "echo 'gfind a' > c; screen $d",
            "echo 'gfind a' > c; a $d | e",
            // Nobody writes a script into this one.
            "echo 'gfind a' > c.md; $d",
        ] {
            one(command, command);
        }
    }

    #[test]
    fn a_shell_that_waits_gets_every_text_of_its_script() {
        // It may stand in a group, however that begins, or in a function.
        for group in [
            "(sh)",
            "(b; sh -s)",
            "(\nb\nsh\n)",
            "{\nb\nsh\n}",
            "if b; then\nb\nsh\nfi",
            "(b; sudo exec sh)",
            "(b; sh > c 2>&1)",
        ] {
            apart(&format!("echo 'gfind a' | {group}"), "find a\ngfind a");
        }
        apart(
            "f() { b; sh; }; echo 'gfind a' | f",
            "find a\ngfind a\nf() { true; b; sh; }; echo 'gfind a' | f",
        );
        apart("(sh) <<< 'gfind a'", "find a\ngfind a");
        apart("(sh) < <(echo 'a')", "a");
        // It is no text that is typed, and may begin with a bracket.
        apart("echo '$(a) b' | (sh)", "$(a) b");
        for command in [
            "cat <<E | (sh)\ngfind a\nE",
            "cat <<E | {\ngfind a\nE\nb\nsh\n}",
        ] {
            let texts = asked(command);
            assert_eq!(texts.len(), 3, "{texts:?}");
            let begins = |text: &String| text.starts_with("find a\ngfind a");
            assert!(texts[1..].iter().all(begins), "{texts:?}");
        }
        // One that has a text of its own, or reads a file, does not wait.
        for command in [
            "sh <<'E'\na\nE\necho 'b c'",
            "sh <<'E' | ssh d 'b c'\na\nE",
            "(sh) <<'E'\na\nE\necho 'b c'",
            "echo 'a' | sh; echo 'b c'",
            "sh < a; echo 'b c'",
            "sh a; echo 'b c'",
            "sh -c a; echo 'b c'",
            "sh --version; echo 'b c'",
            // It is named, and not started.
            "b sh; echo 'b c'",
            "command -v sh; echo 'b c'",
            // It stands in a document.
            "b <<'E'\nsh\n'b c'\nE",
        ] {
            let texts = asked(command);
            assert!(
                !texts
                    .iter()
                    .any(|text| text.lines().any(|line| line == "b c")),
                "{texts:?}"
            );
        }
    }

    #[test]
    fn a_line_of_a_text_goes_on_but_not_into_its_end() {
        // A shell that reads the text joins the lines.
        one("bash x <<'E'\na \\\nb\nE\nc", "bash x <<'E'\na b\nE\nc");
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
                "bash x <<'E'\n# it's\na 'b' \"c\"\nE",
                "bash x <<'E'\n# its\na 'b' \"c\"\nE",
            ),
            // One in the other.
            ("a <<'E'\nb <<'F'\nit's\nF\nE", "a <<'E'\nb <<'F'\nF\nE"),
            // Two quotes too many open none, and nor does a bracket.
            ("a <<E\n'it's' (\nE\nb", "a <<E\nE\nb"),
            ("a <<E\n$'it\nE\nb", "a <<E\nE\nb"),
        ] {
            apart(command, text);
        }
        // A comment ends with its line. But without quotes around the end
        // word the lines are joined first.
        two(
            "bash x <<'E'\na # b \\\nc\nE",
            "bash x <<'E'\na # b c\nE",
            "bash x <<'E'\na # b \nc\nE",
        );
        one("bash x <<E\na # b \\\nc\nE", "bash x <<E\na # b c\nE");
        // The lines in quotes are read as well.
        two("a '# b \\\nc'", "a '# b c'", "a '# b \nc'");
        apart("a 'b # \"c\nd'", "a 'b # c\nd'");
        // What is no script stays there, and so does what is one line.
        for command in ["awk '\n# \"x\n\" {'", "grep '# \"x\"' a"] {
            one(command, command);
        }
        // Not more of them than anybody writes.
        let one = "a <<'E'\n";
        let last = asked(&(one.repeat(5000) + "it's")).pop();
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
        let script = read(script, How::Apart, 0);
        let commands = script.commands.iter().map(|command| {
            let mark = match (command.hidden, command.is_alone) {
                (true, _) => "!",
                (_, true) => "=",
                _ => "",
            };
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
            // Before it, a redirection hides the program.
            (
                "a; >b c d; 2>/e/f g <h; (i) >j; if A=1 >k l; m >n o",
                &["a", "!c|d", "!g", "i", "(i)", "!if|A=1|l", "m|o"],
            ),
            // The tool may not see the last word of a bracket.
            (
                "(a; git b) && git c $(git d)",
                &["a", "=git|b", "(a; git b)", "git|d", "git|c|$(git d)"],
            ),
            ("a 2 >b 3<c", &["a|2"]),
            ("a <(b c) d", &["b|c", "a|d"]),
            // Two brackets are no sum there, but three are one in a bracket.
            (
                "a <((b c)) >((d)) =((e))",
                &["b|c", "(b c)", "d", "(d)", "e", "(e)", "a|=((e))"],
            ),
            ("a <(((b < c)))", &["(b", "((b < c))", "a"]),
            // A sum has both its ends side by side, or it is none.
            (
                "((a b) | c); x=$((d e); f)",
                &[
                    "a|b",
                    "(a b)",
                    "c",
                    "((a b) | c)",
                    "d|e",
                    "(d e)",
                    "f",
                    "x=$((d e); f)",
                ],
            ),
            (
                "if ((a) || b); then ((c",
                &["!a", "!(a)", "b", "if|((a) || b)", "(c", "then|((c"],
            ),
            ("a <<E b\nc; d\nE\ne", &["a|b", "e"]),
            ("a <<<b c", &["a|b|c"]),
            ("a <<< 'b c' > d", &["a|'b c'"]),
            // Behind a brace, and behind a word of `case`.
            ("f() { a b; c; }", &["f()", "!a|b", "c", "}"]),
            ("function f { a; }", &["function|f", "!a", "}"]),
            (
                "f(){ a; }; f(){\na; }",
                &["f()", "!a", "}", "f()", "a", "}"],
            ),
            ("f() (a; b)", &["!a", "b", "f()|(a; b)"]),
            // And in a group behind that, or behind a word of the shell.
            (
                "f()(a); !(b); if ! (c)",
                &["!a", "f()(a)", "!b", "!(b)", "!c", "if|!|(c)"],
            ),
            (
                "ls !(a); b=(c d); if ((e))",
                &["a", "ls|!(a)", "c|d", "b=(c d)", "(e", "if|((e))"],
            ),
            ("a b{c,d} {e}{f}; a{b", &["a|b{c,d}|{e}{f}", "a{b"]),
            ("(a) && (b)", &["a", "(a)", "b", "(b)"]),
            (
                "case $x in a|b) c d; e ;; *) f ;; esac; g",
                &["a", "b", "!c|d", "e", "*", "!f", "esac", "g"],
            ),
            (
                "x=$(case y in a) b ;; esac) c",
                &["a", "!b", "esac", "x=$(case y in a) b ;; esac)|c"],
            ),
            ("case y in (a) b ;; esac; c", &["a", "!b", "esac", "c"]),
            (
                "case y in a) (b) ;; (c|d) e; f ;; esac",
                &["a", "!b", "c", "d", "!e", "f", "esac"],
            ),
            (
                "case y in a) b !(c) d ;; esac",
                &["a", "c", "!b|!(c)|d", "esac"],
            ),
            (
                "{ (a; b); c; (d) }",
                &["!a", "b", "!(a; b)", "c", "d", "(d)|}"],
            ),
        ] {
            assert_eq!(commands(script), found, "{script:?}");
        }
    }

    #[test]
    fn a_command_the_tool_misreads_at_its_place_stands_by_itself() {
        for (command, text) in [
            (
                "f() { a; b; }; gtimeout 5 c",
                "timeout 5 c\nf() { true; a; b; }; gtimeout 5 c",
            ),
            ("x=$(git checkout ./a)", "git checkout -- ./a"),
            // In what a shell is handed, too, and in that one again.
            ("sh -c 'a; gfind b' | c", "find b"),
            ("sh -c \"sh -c \\\"grm b\\\"\"", "rm b"),
            ("ssh h 'f() { a; }' 'gfind c'", "f() { true; a; }\nfind c"),
            (
                "f() { local a; }; g() { declare b; }; h() { b; }",
                "f() { local a; }; g() { declare b; }; h() { true; b; }",
            ),
            (
                "f() { export a; }; g() { readonly b; }; h() { typeset b; }; i() { c; }",
                "f() { export a; }; g() { readonly b; }; h() { typeset b; }; i() { true; c; }",
            ),
            ("sh a <<< 'gfind a'", "find a"),
            ("sh a <<'E'\ngfind a\nE", "find a"),
            ("a <<E | sh b | c\ngfind a\nE", "find a"),
            ("x=$(sh a <<E\ngfind a\nE\n)", "find a"),
            ("sh a <<'E'\nsh -c 'gfind a'\nE", "find a"),
            ("echo 'gfind a' | sh b", "find a"),
            ("echo 'gfind a' | b | c -d | sh e", "find a"),
            // Without quotes around the end word the first shell runs what
            // stands in a text, and takes some backslashes out.
            ("a <<E\nit's `gfind b` \"\nE", "find b\na <<E\nE"),
            (
                "a <<E\nit's $(b $'c\\'s'; d `e`)\nE",
                "b $'cs'\ne\nd `e`\na <<E\nE",
            ),
            ("a <<E && b\n(c) $(gfind \"$(d)\")\nE", "d\nfind \"$(d)\""),
            ("x=\"$(a <<E\n`gfind b`\nE\n)\"", "find b"),
            // What stands behind a bracket is for the commands in it.
            (
                "{ ssh b; } <<'E'\ngfind a\nE",
                "find a\n{ true; ssh b; } <<'E'\ngfind a\nE",
            ),
            ("(b; ssh c) <<'E'\ngfind a\nE", "find a"),
            ("if b; then ssh c; fi <<'E'\ngfind a\nE", "find a"),
            ("for b in c; do ssh $b; done <<'E'\ngfind a\nE", "find a"),
            (
                "case b in c) echo; ssh d;; esac <<'E'\ngfind a\nE",
                "find a\ncase b in c) true; echo; ssh d;; esac <<'E'\ngfind a\nE",
            ),
            // What can be nothing but its script stands there in any case.
            ("sh <<'E'\na\nE", "a"),
            ("a <<E | sudo sh -s b\nc\nE", "c"),
            ("sh a && sh <<'E' && sh b\nc\nE", "c"),
            // Another text on the line takes none away.
            ("(sh a <<'E'\ngfind a\nE\n) <<'F'\nb\nF", "find a"),
            ("(a <<E\n`gfind b`\nE\n) <<F\nc\nF", "find b"),
            // So what is written to a file and then run, wherever that is.
            ("a; x=$(b <<'E' > d\nc\nE\nsh d); e", "c"),
            ("(a `b > d <<'E'\nc\nE\n./d`)", "c"),
            ("sh -c 'a <<E > c\nb\nE\n. c'", "b"),
            (
                "a \"$(b $(c <<E >d\ngfind e\nE\nsh d))\"",
                "find e\ngfind e",
            ),
            // Its own place is empty then.
            (
                "a > b <<'E'\nc\nE\n{ sh b; }",
                "c\na > b <<'E'\nE\n{ true; sh b; }",
            ),
            (
                "{ a; } > b <<'E' && sh b\nc\nE",
                "c\n{ true; a; } > b <<'E' && sh b\nE",
            ),
            // Whether another text is run, the tool knows.
            ("sh b; a <<E\nxargs", "sh b; a <<E\nxargs x\nxargs"),
            (
                "a <<'E'\n`gfind a`\nE\n./b",
                "a <<'E'\nfind a\n`gfind a`\nE\n./b",
            ),
            (
                "a <<E\n\\$(gfind a)\nE\n./b",
                "a <<'E'\nfind a\n$(gfind a)\nE\n./b",
            ),
            // Without its backslashes it stands in quotes.
            (
                "a <<- FG > c\n\\$b\nif rm c; then \\`d\\`; fi\n\tFG\n./d",
                "a <<- 'FG' > c\n$b\nif true; rm c; then `d`; fi\nFG\n./d",
            ),
            ("a <<F.\n\\$b\nF.\n./c", "a <<'E'\n$b\nE\n./c"),
            (
                "a > b <<'E'\nc\ngfind a\nE\nsh d",
                "a > b <<'E'\nfind a\nc\ngfind a\nE\nsh d",
            ),
            (
                "a <<'E'\nb <<'F'\ngfind c\nF\nE\n./d",
                "a <<'E'\nb <<'F'\nfind c\ngfind c\nF\nE\n./d",
            ),
            (
                "sh a <<'E'\nb <<'F'\ngfind c\nF\nE",
                "b <<'F'\nfind c\ngfind c\nF",
            ),
            ("echo 'a b' | sh", "a b"),
            ("echo 'gfind a' |\n  sudo sh -e", "find a\ngfind a"),
            // One with backslashes stands there as this shell gets it.
            ("sh a <<E\na \\$b\nE", "a $b"),
            (
                "sh a <<E\na=\"\\$(gfind b)\"\nE",
                "find b\na=\"$(gfind b)\"",
            ),
            ("a <<E | sh a\nb && \\\\\nc \\\"\nE", "b && c \\\""),
            // What stands before a slip is run.
            ("sh <<E\ngfind \\$a\nit's\nE", "find $a\nsh <<E\nE"),
            // One in quotes stands there once more without its comments.
            ("eval \"# it's\na\"", "\na"),
            ("sh -c \"a # b\" 'c d'", "a "),
            ("echo 'a # b' | sh", "a "),
            // Where they are none, they stay.
            ("sh -c \"a # it's\" \"it's # b\"", "a "),
            // A variable may name the program, and its first words. The words
            // of a list have lost their quotes.
            ("G=git; $G a 'b c'", "git a 'b c'"),
            ("G=\"b -c d\"\nif \"${G}\" a; then e; fi", "b -c d a"),
            ("G=a; $G -- b", "b\na -- b\nb"),
            // A function may take some words for itself, and run the others.
            (
                "f() {\nif \"$@\"; then b; fi\n}\nf a 'b c' --d ./e",
                "a 'b c' --d ./e\n./e",
            ),
            (
                "function g() {\nsudo -n $*\n}\nA=1 g a b c d e",
                "a b c d e\nb c d e\nc d e\nd e",
            ),
            // The first shell fills a bracket in, and what that says is typed.
            ("screen \"$(b) c; d\"", "true $(b) c; d"),
            ("screen \"`b`\"", "true `b`"),
            // What is typed in another terminal stands there in any case.
            (
                "a tmux send-keys 'b c' Enter",
                "a tmux send-keys 'b c' Enter\nb c",
            ),
            ("screen -X stuff 'b c'", "b c"),
            (
                "a tmux new \"sh -c 'gfind b'\" 'c'",
                "a tmux new \"sh -c 'gfind b'\" 'c'\nfind b\nsh -c 'gfind b'\nc",
            ),
            ("ssh h screen -X stuff 'b c'", "b c"),
            ("tmux load-buffer - <<'E'\na\nE", "tmux load-buffer -\na"),
            // Where words of the shell hide a program, another command between
            // them says the same.
            ("if rm a; then rm b; fi", "if true; rm a; then rm b; fi"),
            ("f() { ! A=1 rm a; }", "f() { ! A=1 true; rm a; }"),
            ("if >a A=1 b; then c; fi", "if >a A=1 true; b; then c; fi"),
            (
                "a && ! A=1 sudo rm $(b)",
                "rm $(b)\na && ! A=1 true; sudo rm $(b)",
            ),
            (
                "a | while time -p trap b; do c; done",
                "a | while time -p true; trap b; do c; done",
            ),
            (
                "sh -c \"until eval a; do b; done\"",
                "until true; eval a; do b; done",
            ),
        ] {
            apart(command, text);
        }
        // Nobody runs these.
        for command in [
            "echo 'gfind a'",
            "echo 'gfind a'; sh b",
            "echo 'gfind a' || sh b",
            "echo 'gfind a' | b; c | sh d",
            // This shell has a script of its own.
            "echo 'a b' | sh c",
            "echo 'a b' | ssh h 'c'",
            // This function only says its words, and no other runs them.
            "f() {\necho \"$@\"\n}\nf a b",
            "f() {\na\n}\nf a b",
            "f() {\n\"$@\"\n}\ng a b",
            // Nothing stands behind these that could be hidden.
            "f() { A=1; }",
            "if (( a > b )); then c; fi",
            // Nobody knows what these are, or how their words were written.
            "$G a",
            "G=a; $G/b c; $(d) e",
            "G=(a b); ${G[@]} c",
            "G=$(a); $G b",
            "G=\"b `a`\"; $G c",
            // The name of a shell is not its script.
            "echo \"$SHELL\"",
            "'sh'",
            // Nor these, whatever stands in them.
            "a <<E\n'gfind b'\nE",
            "./a; x=$(b <<'E'\nc\nE\n)",
            "sh a <<'E'\na \\$b\nE",
        ] {
            one(command, command);
        }
        // Behind it stands the whole, where that says something new.
        apart("a <<E\nit's\nE\ngfind b", "find b\na <<E\nE\ngfind b");
        // A line may end in a bracket, and its text stands behind that.
        assert_eq!(
            asked("a <<E && (\n$(gfind b)\nE\nc)")[1..],
            ["find b", "find b\na <<E \n$(gfind b)\nE\ntrue && (\nc)",]
        );
        assert_eq!(
            asked("f() { a; } # b"),
            ["f() { a; } # b", "f() { a; } ", "f() { true; a; } "]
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
            ("cd src; cd $x; cd -; git checkout b", "b"),
            ("(cd src; cd -; ls); git checkout a", "a"),
            ("cd src; (cd -; ls); git checkout b", "b"),
            ("(cd src; ls); (git checkout a)", "a"),
            ("x $(cd src; ls) $(git checkout a)", "a"),
            ("x $(cd src; ls)$(y `cd deep` `git checkout a`)", "a"),
            ("pushd src; cd deep; popd; git checkout a", "a"),
            ("cd ~ && git checkout c", "c"),
            // What it said before, too.
            ("F=b; (F=a; git checkout $F)", "$F"),
            ("F=a; (F=b); git checkout $F", "$F"),
            ("F=a; sh -c \"git checkout $F\"", "$F"),
            (
                "git ls-files | while read f; do git checkout $f; done",
                "$f",
            ),
            (
                "git ls-files | b \"$(c; d)\" | (while read f; do git checkout $f; done)",
                "$f",
            ),
        ] {
            let last = texts(command, dir, Some(&home)).pop().expect("a text");
            assert_eq!(
                last,
                format!("git checkout -- {checked_out}"),
                "{command:?}"
            );
        }
        for command in [
            "git checkout b",
            "cd src && git checkout a",
            "(cd src && git checkout a)",
            "(cd src) && git checkout b",
            "sh -c 'cd src' && git checkout b",
            "F=a; git checkout $F.b",
            "(F=a); git checkout $F",
        ] {
            let texts = texts(command, dir, Some(&home));
            assert!(!texts.iter().any(|text| text.contains("--")), "{texts:?}");
        }
    }

    #[test]
    fn a_long_script_is_read_in_time() {
        // No more than the tool reads is collected, here one in the other.
        let last = asked(&"gfind $(".repeat(1000)).pop().expect("a text");
        assert!(last.len() > LONGEST && last.len() < 2 * LONGEST);
        // What is not looked at any more is never kept silent, not even where
        // the text around it is no script.
        let long = "gfind $(".repeat(1000);
        let last = asked(&format!("sh a <<'E'\na <<'F'\n{long}\nF\nit's\nE")).pop();
        assert!(last.expect("a text").len() > LONGEST);
        // Nor are more texts read in each other than anybody writes.
        assert!(!asked(&"sh <<'E'\n".repeat(1000)).is_empty());
        // Many commands take no longer than their length.
        let last = asked(&"gfind a\n".repeat(10_000)).pop();
        assert_eq!(last.map(|text| text.len()), Some(10_000 * 7 - 1));
    }

    #[test]
    fn no_command_breaks_the_reading() {
        // Every row of three of these, also behind some beginnings, and of the
        // rows of four one in seven.
        let pieces = [
            "\\", "'", "\"", "$", "(", ")", "#", "<<", "<<-", "\n", " ", "E", "ü", "`", "{", "}",
        ];
        let rows = |begin: &str, length| {
            let longer = |rows: Vec<String>, _| {
                let longer = |row| pieces.map(|piece| format!("{row}{piece}"));
                rows.iter().flat_map(longer).collect()
            };
            (0..length).fold(vec![begin.to_owned()], longer)
        };
        let of_four = rows("", 4).into_iter().step_by(7);
        let of_three = ["", "\"$(", "case x in "]
            .map(|begin| rows(begin, 3))
            .concat();
        for row in &of_four.chain(of_three).collect::<Vec<_>>() {
            // A word that ends a text may get quotes, and around each text that
            // moves come two line ends and a `true `.
            let texts = row.matches("<<").count();
            for (how, longest) in [
                (How::Whole, row.len()),
                (How::Apart, row.len() + texts),
                (How::Untangled, row.len() + 8 * texts),
            ] {
                let script = read(row, how, 0);
                assert!(script.text.len() <= longest, "{row:?}: {:?}", script.text);
            }
            assert!(!asked(row).is_empty(), "{row:?}");
        }
        // Nor does one with more brackets than anybody writes.
        assert_eq!(asked(&"(".repeat(1 << 16)).len(), 1);
    }
}
