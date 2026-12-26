//! The commands the tool misreads where they stand, each by itself and in
//! words it knows.
//!
//! - Some commands (`pkill`, `mkfs`) it knows only at the beginning, and
//!   does not see one there behind the `{` of a function, behind the `)` of a
//!   `case`, and behind an array with an apostrophe in quotes.
//! - It sees no `rm -r` behind `if` and `!`, and no `eval` behind `time`.
//! - It sees no command of git behind `A=$(date) `, and none of those above
//!   behind `A=(b)`.
//! - Behind a program it does not know it lets everything go that stands
//!   behind a `--`, and every command of git.
//! - It knows the tools of GNU by the names they have on Linux.
//! - It takes `git checkout <file>` for a branch, unless a `--` says that
//!   files follow. It is the same without one.
//! - In `xargs git checkout --` it finds no file.
//! - What is typed in another terminal it takes for text.

use std::iter::{once, successors};

use crate::checkout::{Here, command_of_git, files_checked_out, variable};

/// How many programs are looked for that start each other.
const MOST_STARTED: usize = 4;

/// What to ask about a command beside the script it stands in: itself, and
/// the commands it starts, where the tool misreads them. `words` are its words
/// as they are written, and `is_alone` says that the tool finds it in no other
/// way.
pub(crate) fn by_itself(words: &[&str], is_alone: bool, here: &Here<'_>) -> Vec<String> {
    let behind = &words[(begin(words) + 1).min(words.len())..];
    // A variable may name the program, and its first words with it.
    let value = here.program(words);
    let filled = value.map(|value| value.split(' ').chain(behind.iter().copied()));
    let filled: Vec<&str> = filled.into_iter().flatten().collect();
    let started = |words| successors(started(words), |words| started(words)).take(MOST_STARTED);
    // A function may take some words for itself, and runs the others.
    let runs = |at: &usize| here.runs_its_words(words) && behind.get(*at).is_some_and(names_one);
    let handed_on = (0..MOST_STARTED).filter(runs).map(|at| &behind[at..]);
    let commands = once((words, is_alone))
        .chain(started(words).map(|words| (words, true)))
        .chain(once((&filled[..], true)))
        .chain(started(&filled).map(|words| (words, true)))
        .chain(handed_on.map(|words| (words, true)));
    let known = commands.filter_map(|(words, misread)| in_known_words(words, misread, here));
    known.map(|words| words.join(" ")).collect()
}

/// Whether words of the shell before a command hide it from the tool.
pub(crate) fn is_behind_words_of_the_shell(words: &[&str]) -> bool {
    let hide = |word: &&str| ["!", "coproc", "elif", "if", "time", "until", "while"].contains(word);
    let hidden = |word: &&str| ["eval", "rm", "trap"].iter().any(|name| is(word, name));
    let (before, command) = words.split_at(begin(words));
    before.iter().any(hide) && command.iter().any(hidden)
}

/// Where in a command a shell is named, which runs what it is handed.
pub(crate) fn shell(words: &[&str]) -> Option<usize> {
    let mut places = words.iter();
    places.position(|word| is_shell(word) || is_terminal(word))
}

/// Whether a shell takes its input for its script: only flags stand behind it,
/// or the one that says so.
pub(crate) fn reads_its_input(words: &[&str]) -> bool {
    let is_flag = |word: &&str| word.starts_with('-') && !["--version", "--help"].contains(word);
    words.iter().rposition(reads_a_script).is_some_and(|shell| {
        let behind = &words[shell + 1..];
        behind.contains(&"-s") || behind.iter().all(is_flag)
    })
}

/// Whether a command starts a shell. Others name one, as in `which bash`.
pub(crate) fn starts_a_shell(words: &[&str]) -> bool {
    from_its_program(words).first().is_some_and(is_shell)
}

/// The words from the program on that a command starts, behind some that only
/// start another.
fn from_its_program<'a, 'b>(words: &'b [&'a str]) -> &'b [&'a str] {
    let starters = ["env", "exec", "nohup", "sudo"];
    let starts = |word: &&str| starters.iter().any(|name| is(word, name));
    let words = &words[begin(words)..];
    let program = words
        .iter()
        .position(|word| !starts(word) && !is_assignment(word));
    &words[program.unwrap_or(words.len())..]
}

/// The words that say which file a command runs: those behind a shell, or the
/// program itself.
pub(crate) fn run_by<'a, 'b>(words: &'b [&'a str]) -> &'b [&'a str] {
    let runs = |word: &&str| reads_a_script(word) || is(word, "source");
    let from_its_program = from_its_program(words);
    match words.iter().rposition(runs) {
        Some(shell) => &words[shell + 1..],
        None if from_its_program.first() == Some(&".") => from_its_program,
        None => &from_its_program[..from_its_program.len().min(1)],
    }
}

/// Whether a command can run a text that another one writes: by a shell, by its
/// path, or by a name nobody knows before it runs.
pub(crate) fn may_run_a_text(words: &[&str]) -> bool {
    let is_path = |word: &&str| word.trim_start_matches(['\'', '"']).starts_with("./");
    let runs = |word: &&str| is_shell(word) || is_path(word);
    // A whole group is no program, and a text in a bracket is for that alone.
    let is_open = |name: &&str| {
        let is_name = !name.starts_with('(') && !name.contains("<<");
        *name == "." || (is_name && name.contains(['/', '$', '`']))
    };
    words.iter().any(runs) || from_its_program(words).first().is_some_and(is_open)
}

fn is_shell(program: &&str) -> bool {
    reads_a_script(program) || TAKE_A_SCRIPT.iter().any(|shell| is(program, shell))
}

/// Whether a word names a program that reads its input as a script. `$SHELL`
/// does so too, and `"${SHELL:-/bin/sh}"`.
fn reads_a_script(program: &&str) -> bool {
    let named = program.trim_matches('"').strip_prefix('$');
    named.is_some_and(|name| variable(name) == ("SHELL", ""))
        || READ_A_SCRIPT.iter().any(|shell| is(program, shell))
}

/// Whether a program types its words in another terminal, or opens one with
/// them.
pub(crate) fn is_terminal(program: &&str) -> bool {
    is(program, "tmux") || is(program, "screen")
}

/// What the words in quotes say.
pub(crate) fn quoted(words: &[&str]) -> impl Iterator<Item = String> {
    let quoted = words.iter().filter(|word| word.contains(['\'', '"']));
    quoted.map(|word| unquoted(word))
}

/// The names of the files that a word may hold, each without its directory. It
/// is one, or a script that names some.
pub(crate) fn file_names(word: &str) -> Vec<String> {
    let text = unquoted(word);
    let paths = text.split(|c: char| c.is_whitespace() || "\"'();&|<>=".contains(c));
    let names = paths.map(|path| path.rsplit('/').next().unwrap_or(path));
    let names = names.filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}

/// Whether a file may hold a script, by its name: that ends in `sh`, or has no
/// end.
pub(crate) fn may_be_a_script(file: &str) -> bool {
    file.ends_with("sh") || !file.contains('.')
}

/// Whether a program gives a file another name.
pub(crate) fn names_anew(program: &str) -> bool {
    let programs = ["cp", "install", "ln", "mv"];
    programs.iter().any(|name| is(program, name))
}

/// The programs that read a script as their input, or in one of their words.
const READ_A_SCRIPT: &[&str] = &[
    "bash",
    "csh",
    "dash",
    "fish",
    "ksh",
    "nix-shell",
    "parallel",
    "sh",
    "su",
    "tcsh",
    "zsh",
];

/// Those that take one in their words alone.
const TAKE_A_SCRIPT: &[&str] = &[
    "eval",
    "flock",
    "hyperfine",
    "source",
    "ssh",
    "trap",
    "watch",
];

/// A word as the shell hands it over.
pub(crate) fn unquoted(word: &str) -> String {
    let mut text = String::with_capacity(word.len());
    let mut quote = None;
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('\''), _) => text.push(c),
            (None, '$') if chars.as_str().starts_with(['\'', '"']) => {}
            (None, '\'' | '"') => quote = Some(c),
            (_, '\\') => match chars.next() {
                // In double quotes it escapes these alone.
                Some(next) if quote.is_some() && !"\\\"$`".contains(next) => {
                    text.extend([c, next]);
                }
                next => text.extend(next),
            },
            _ => text.push(c),
        }
    }
    text
}

/// The words another program starts: behind the first `--` with something
/// behind it that may be a program, or from a command on that may lose
/// something.
fn started<'a, 'b>(words: &'b [&'a str]) -> Option<&'b [&'a str]> {
    let begins = |at: &usize| {
        let named = words[at - 1] == "--" && names_one(&words[*at]);
        named || may_lose(&words[*at..])
    };
    let at = (begin(words) + 1..words.len()).find(begins)?;
    // Behind the `--` of git stand files, and the others only say the words or
    // look for them.
    let starts_none = |word: &&str| {
        let names = ["git", "echo", "grep", "printf", "rg"];
        names.iter().any(|name| is(word, name))
    };
    (!words[..at].iter().any(starts_none)).then_some(&words[at..])
}

/// Whether a word may name a program.
fn names_one(word: &&str) -> bool {
    word.starts_with(|c: char| c.is_alphanumeric() || "/.~$\\".contains(c))
}

/// Where the name of the program stands in a command: behind its variables,
/// and behind words of the shell.
pub(crate) fn begin(words: &[&str]) -> usize {
    let begins = |word: &&str| !is_of_the_shell(word) && !is_assignment(word);
    words.iter().position(begins).unwrap_or(words.len())
}

/// Whether a command may stand behind this word.
pub(crate) fn is_of_the_shell(word: &&str) -> bool {
    BEFORE_A_COMMAND.contains(word)
}

/// `-p` is a flag of `command` and `time`.
const BEFORE_A_COMMAND: &[&str] = &[
    "!", "-p", "builtin", "command", "coproc", "do", "elif", "else", "if", "then", "time", "until",
    "while",
];

/// The programs the tool knows only at the beginning of a command, or in a
/// script it can read whole.
const KNOWN_AT_THE_BEGINNING: &[&str] =
    &["kill", "killall", "mkfs", "pkill", "pwsh", "rimraf", "tmux"];

/// Whether this is `rm`, or a command of git that loses something in one of its
/// forms.
fn may_lose(words: &[&str]) -> bool {
    let commands = [
        "branch",
        "checkout",
        "clean",
        "filter-branch",
        "push",
        "read-tree",
        "reflog",
        "reset",
        "restore",
        "stash",
        "switch",
        "update-ref",
    ];
    let is_one = |at| commands.contains(&words[at]);
    (is(words[0], "rm") && words.len() > 1)
        || (is(words[0], "git") && command_of_git(words).is_some_and(is_one))
}

/// A command in words the tool knows. `None` where it reads the command as
/// it stands.
fn in_known_words<'a>(words: &[&'a str], misread: bool, here: &Here<'_>) -> Option<Vec<&'a str>> {
    let assigned = assigned(words);
    let mut misread = misread || assigned > 0;
    let mut itself = words[assigned.max(begin(words))..].to_vec();
    if itself.is_empty() {
        return None;
    }
    misread |= itself.iter().any(|word| {
        // As in `mkfs.ext4`.
        let name = word.split_once('.').map_or(*word, |(name, _)| name);
        KNOWN_AT_THE_BEGINNING.iter().any(|known| is(name, known))
    });
    for word in &mut itself {
        if let Some(name) = GNU.iter().find(|name| is(word, name)) {
            *word = &name[1..];
            misread = true;
        }
    }
    // They add words of their own. One stands for them.
    if itself.iter().any(adds_words) {
        itself.push("x");
        misread = true;
    }
    if let Some(at) = files_checked_out(&itself, here) {
        itself.insert(at, "--");
        misread = true;
    }
    misread.then_some(itself)
}

/// The tools of GNU as they are called beside the ones a Mac brings, as far
/// as they destroy something or start another program.
const GNU: &[&str] = &[
    "gchroot",
    "gdd",
    "genv",
    "gfind",
    "gkill",
    "gmv",
    "gnice",
    "gnohup",
    "grm",
    "gshred",
    "gstdbuf",
    "gtar",
    "gtime",
    "gtimeout",
    "gtruncate",
    "gunlink",
    "gxargs",
];

/// Whether a program runs another one with words from elsewhere.
pub(crate) fn adds_words(program: &&str) -> bool {
    is(program, "xargs") || is(program, "parallel")
}

/// How many words stand before the command itself where one of them is given
/// a list or what a command says, as in `A=$(date) B=1 git status`.
fn assigned(words: &[&str]) -> usize {
    let hides = |word: &&str| is_assignment(word) && word.contains(['(', '`']);
    words.iter().position(hides).map_or(0, |at| {
        let more = words[at..].iter().take_while(|word| is_assignment(word));
        at + more.count()
    })
}

fn is_assignment(word: &str) -> bool {
    assignment(word).is_some()
}

/// The name and the value in `A=…`, `A+=…` and `A[1]=…`.
pub(crate) fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let name = name.strip_suffix('+').unwrap_or(name);
    let name = name.split_once('[').map_or(name, |(name, _)| name);
    let is_name = !name.is_empty() && name.chars().all(in_name);
    is_name.then_some((name, value))
}

/// Whether the name of a variable may hold this.
pub(crate) fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether a word names this program, by its path or in quotes too.
pub(crate) fn is(word: &str, program: &str) -> bool {
    let word = word.trim_matches(['\'', '"', '\\']);
    word.strip_suffix(program)
        .is_some_and(|path| path.is_empty() || path.ends_with('/'))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn nowhere() -> Here<'static> {
        Here::new(Path::new("/nowhere"), None)
    }

    #[test]
    fn a_word_holds_the_names_of_files() {
        assert_eq!(file_names("a/b.sh"), ["b.sh"]);
        assert_eq!(file_names("\"$D/b\""), ["b"]);
        assert_eq!(file_names("\"$D\"/b"), ["b"]);
        let script = "'a/b(c;d&e|f<g>h=i\"j\")\tk /'";
        let names = ["b", "c", "d", "e", "f", "g", "h", "i", "j", "k"];
        assert_eq!(file_names(script), names);
        assert_eq!(file_names("\"a 'b'\""), ["a", "b"]);
    }

    /// What is asked about a command, with a blank between two words and a
    /// line break between two texts.
    fn asked(command: &str) -> String {
        let words: Vec<&str> = command.split(' ').collect();
        by_itself(&words, false, &nowhere()).join("\n")
    }

    #[test]
    fn a_command_that_must_stand_alone_is_asked_about_as_it_is() {
        let asked = |is_alone| by_itself(&["a", "b"], is_alone, &nowhere());
        assert_eq!(asked(true), ["a b"]);
        assert_eq!(asked(false), [""; 0]);
        // Words of the shell before it are none of it.
        let asked = |words: &[&str]| by_itself(words, true, &nowhere());
        assert_eq!(asked(&["if", "!", "A=1", "b", "c"]), ["b c"]);
        assert_eq!(asked(&["then", "!"]), [""; 0]);
    }

    #[test]
    fn a_program_behind_words_of_the_shell_is_found() {
        for (command, hide) in [
            ("if rm -r a", true),
            ("then ! A=1 sudo rm a", true),
            ("time -p eval a", true),
            ("coproc /bin/rm a", true),
            ("until trap a", true),
            ("while rm a", true),
            ("elif rm a", true),
            // Nothing hides it, or the tool finds it all the same.
            ("rm a", false),
            ("then rm a", false),
            ("A=1 command rm a", false),
            ("if a", false),
            ("if", false),
        ] {
            let words: Vec<&str> = command.split(' ').collect();
            assert_eq!(is_behind_words_of_the_shell(&words), hide, "{command}");
        }
    }

    #[test]
    fn what_the_tool_reads_at_its_place_is_not_asked_about() {
        for command in [
            "git status",
            "A=1 git status",
            "A=$b git status",
            "A=$(b)",
            "export A=$(b)",
            "=$(b) c",
            "a-b=$(b) c",
            "$(b)=c d",
            "timeout 5 a",
            "a -- -b",
            "a -- --b",
            "a --",
            "a -- 'b'",
            "a -- \"b\"",
            "cd x",
            "agit checkout a b",
            "git",
            "git -C",
            "git log checkout a b",
            // No other program starts it, or nothing is lost.
            "A=1 git reset a",
            "do git reset a",
            "if rm a",
            "a skills/b",
            "git a git reset b",
            "a git log reset",
            "a git -C reset",
            "a git",
            "a git -c",
            "a rm",
            "a rmdir b",
            // It is said or looked for, and not done.
            "echo git reset a",
            "/bin/echo a git reset b",
            "printf git reset a",
            "grep rm a",
            "sudo rg rm a",
        ] {
            assert_eq!(asked(command), "", "{command}");
        }
    }

    #[test]
    fn a_command_is_asked_about_in_words_the_tool_knows() {
        for (command, text) in [
            // Behind a value that a command says.
            ("A=$(b) c d", "c d"),
            ("A=`b` c d", "c d"),
            ("A=\"$(b)\" B=1 C= d", "d"),
            ("A=1 B=$(b) C=$(c) d e", "d e"),
            ("A+=$(b) c", "c"),
            ("A[1]=$(b) c", "c"),
            ("A=(b) c", "c"),
            ("env A=$(b) c", "c"),
            // Behind a program that starts another one.
            ("a -- b c", "b c"),
            ("a -- ./b", "./b"),
            ("a -- /b", "/b"),
            ("a -- ~/b", "~/b"),
            ("a -- $b c", "$b c"),
            ("a -- \\b c", "\\b c"),
            ("a -b c -- /d/e --f", "/d/e --f"),
            ("a -- gtimeout 5 b", "a -- timeout 5 b\ntimeout 5 b"),
            ("a -- git log -- b", "git log -- b"),
            ("a -- b -- c d", "b -- c d\nc d"),
            ("a -- -b -- c", "c"),
            // Behind any other, where git may lose something.
            ("a b git reset c", "git reset c"),
            (
                "a -b '/c/git' -C d -c e=f --no-pager clean",
                "'/c/git' -C d -c e=f --no-pager clean",
            ),
            ("A=1 a git push", "git push"),
            ("a git branch b git push", "git branch b git push"),
            ("a -- b git stash", "b git stash\ngit stash"),
            ("a git switch b", "git switch b"),
            ("a git restore b", "git restore b"),
            ("a git checkout b", "git checkout b"),
            ("a git filter-branch", "git filter-branch"),
            ("a git read-tree b", "git read-tree b"),
            ("a git reflog b", "git reflog b"),
            ("a git update-ref b", "git update-ref b"),
            // And `rm`.
            ("a b /c/rm -r d", "/c/rm -r d"),
            ("a rm b git reset", "rm b git reset\ngit reset"),
            // Under the names of another system.
            ("gtimeout 5 a", "timeout 5 a"),
            ("gtime -v a", "time -v a"),
            ("sudo grm -rf a", "sudo rm -rf a"),
            // Known at the beginning alone.
            ("a kill b", "a kill b"),
            ("a killall b", "a killall b"),
            ("a pkill b", "a pkill b"),
            ("a pwsh b", "a pwsh b"),
            ("a rimraf b", "a rimraf b"),
            ("if tmux a", "tmux a"),
            ("sudo /sbin/mkfs.a b", "sudo /sbin/mkfs.a b"),
            // With words of `xargs`.
            ("xargs git restore", "xargs git restore x\ngit restore"),
            ("/a/xargs b", "/a/xargs b x"),
            ("/a/gxargs b", "xargs b x"),
            ("parallel git rm", "parallel git rm x"),
        ] {
            assert_eq!(asked(command), text, "{command}");
        }
    }

    #[test]
    fn a_shell_and_the_words_in_quotes_are_found() {
        for (words, at) in [
            (&["bash", "-lc", "'a b'"][..], Some(0)),
            (&["a", "/bin/sh", "bash"], Some(1)),
            (&["'eval'", "a"], Some(0)),
            (&["git", "commit", "-m", "'a sh'"], None),
            (&["push", "bash.rs", "a/sh/b"], None),
            (&["a", "tmux", "b"], Some(1)),
            (&["exec", "\"$SHELL\"", "-l"], Some(1)),
            (&["${SHELL:-sh}"], Some(0)),
            (&["$SHELLS", "$SHELL.md", "$a"], None),
            (&[], None),
        ] {
            assert_eq!(shell(words), at, "{words:?}");
        }
        for words in [
            &["bash"][..],
            &["ssh", "h", "sudo", "bash", "-e"],
            &["bash", "-s", "a"],
            &["su", "a", "bash"],
            &["$SHELL"],
        ] {
            assert!(reads_its_input(words), "{words:?}");
        }
        for words in [
            &["bash", "a", "-e"][..],
            &["bash", "-c", "a"],
            &["ssh", "-s", "bash", "a"],
            &["a", "-s"],
            &[],
        ] {
            assert!(!reads_its_input(words), "{words:?}");
        }
        for (command, starts) in [
            ("sh", true),
            ("A=1 /bin/sh a", true),
            ("if ! sudo exec env A=1 nohup sh", true),
            ("ssh a sh", true),
            // They name it.
            ("a sh", false),
            ("command -v sh", false),
            ("sudo a sh", false),
            ("env", false),
            ("", false),
        ] {
            let words: Vec<&str> = command.split_whitespace().collect();
            assert_eq!(starts_a_shell(&words), starts, "{command}");
        }
        for (command, may) in [
            ("sh a", true),
            ("a b ssh c", true),
            (". a", true),
            ("chmod +x a && ./a", true),
            ("a \"./b\" c", true),
            ("\"$A/b\" c", true),
            ("sudo env A=1 a/b", true),
            // Nobody can say what these are.
            ("$a", true),
            ("if \"${a}\" b", true),
            ("`a` b", true),
            // Here they name no program.
            ("a b/c /d", false),
            ("a $b `c`", false),
            ("\"$(a<<b)\"", false),
            ("(a/$b)", false),
            ("a sh.md .b", false),
            ("", false),
        ] {
            let words: Vec<&str> = command.split_whitespace().collect();
            assert_eq!(may_run_a_text(&words), may, "{command}");
        }
        let said = |words: &[&str]| quoted(words).collect::<Vec<_>>();
        assert_eq!(said(&["a", "-c", "\"a \\\"b\\\"\"", "c"]), ["a \"b\""]);
        assert_eq!(said(&["'h'", "a", "'b'\"'\"'c'"]), ["h", "b'c"]);
        assert_eq!(said(&["a", "b\\ c"]), [""; 0]);
    }

    #[test]
    fn a_word_is_what_the_shell_hands_over() {
        for (word, text) in [
            ("a", "a"),
            ("'a b'", "a b"),
            ("a'b'\"c\"d", "abcd"),
            ("a\\ b\\'", "a b'"),
            ("'a\\b\"'", "a\\b\""),
            ("'a\\\\b\\'", "a\\\\b\\"),
            ("\"a'b\\\"\\$\\`\\\\\\n\"", "a'b\"$`\\\\n"),
            ("a\\", "a"),
            ("'a", "a"),
            ("$'a b'", "a b"),
            ("a$\"b\"", "ab"),
            ("$a\"$'b'$\"", "$a$'b'$"),
        ] {
            assert_eq!(unquoted(word), text, "{word}");
        }
    }
}
