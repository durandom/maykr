//! The commands the tool misreads where they stand, each by itself and in
//! words it knows.
//!
//! - Some commands (`pkill`, `mkfs`) it knows only at the beginning, and
//!   does not see one there behind the `{` of a function and behind the `)`
//!   of a `case`.
//! - It sees no command of git behind `A=$(date) `, and none of those above
//!   behind `A=(b)`.
//! - It lets everything go behind a program it does not know. Many of those
//!   take the command they start behind `--`.
//! - It knows the tools of GNU by the names they have on Linux.
//! - It takes `git checkout <file>` for a branch, unless a `--` says that
//!   files follow. It is the same without one.
//! - In `xargs git checkout --` it finds no file.
//! - What is typed in another terminal it takes for text.

use std::iter::{once, successors};
use std::path::{Path, PathBuf};

/// Where a command runs: what the paths in it are read from.
#[derive(Debug, Clone)]
pub(crate) struct Here<'a> {
    pub(crate) dir: PathBuf,
    /// The home of the user, for `~`.
    pub(crate) home: Option<&'a Path>,
}

impl Here<'_> {
    /// The path a word names. What only a shell can tell stays as it is, and
    /// then there is most likely nothing.
    pub(crate) fn path(&self, word: &str) -> PathBuf {
        let word = unquoted(word);
        let below = |dir: &Path, names: [&str; 3]| {
            let behind = names.iter().find_map(|name| word.strip_prefix(name))?;
            let named = behind.is_empty() || behind.starts_with('/');
            named.then(|| dir.join(behind.trim_start_matches('/')))
        };
        self.home
            .and_then(|home| below(home, ["~", "$HOME", "${HOME}"]))
            .or_else(|| below(&self.dir, ["$PWD", "${PWD}", "$(pwd)"]))
            .unwrap_or_else(|| self.dir.join(&word))
    }

    /// Where a command runs that goes to the directory a word names. Where
    /// nobody knows that one, it is where it was.
    pub(crate) fn within(&self, word: &str) -> Self {
        let dir = Some(self.path(word)).filter(|dir| dir.is_dir());
        Self {
            dir: dir.unwrap_or_else(|| self.dir.clone()),
            ..self.clone()
        }
    }
}

/// How many programs are looked for that start each other.
const MOST_STARTED: usize = 4;

/// What to ask about a command beside the script it stands in: itself, and
/// what it starts behind each `--`, where the tool misreads them. `words` are
/// its words as they are written, and `hidden` says that it stands where the
/// tool misses some commands.
pub(crate) fn by_itself(words: &[&str], hidden: bool, here: &Here<'_>) -> Vec<String> {
    let started = successors(started(words), |words| started(words)).take(MOST_STARTED);
    let commands = once((words, hidden)).chain(started.map(|words| (words, true)));
    let known = commands.filter_map(|(words, misread)| in_known_words(words, misread, here));
    known.map(|words| words.join(" ")).collect()
}

/// Where in a command a shell is named, which runs what it is handed.
pub(crate) fn shell(words: &[&str]) -> Option<usize> {
    let mut places = words.iter();
    places.position(|word| is_shell(word) || is_terminal(word))
}

/// Whether a shell takes its input for its script: only flags stand behind it,
/// or the one that says so.
pub(crate) fn reads_its_input(words: &[&str]) -> bool {
    words.iter().rposition(is_shell).is_some_and(|shell| {
        let behind = &words[shell + 1..];
        behind.contains(&"-s") || behind.iter().all(|word| word.starts_with('-'))
    })
}

fn is_shell(program: &&str) -> bool {
    SHELLS.iter().any(|shell| is(program, shell))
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

/// The programs that read a script, in one of their words or as their input.
const SHELLS: &[&str] = &[
    "bash",
    "csh",
    "dash",
    "eval",
    "fish",
    "flock",
    "hyperfine",
    "ksh",
    "nix-shell",
    "parallel",
    "sh",
    "source",
    "ssh",
    "su",
    "tcsh",
    "trap",
    "watch",
    "zsh",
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

/// The words behind the first `--` with something behind it that may be a
/// program. A flag is none, and behind the `--` of git stand files.
fn started<'a, 'b>(words: &'b [&'a str]) -> Option<&'b [&'a str]> {
    let is_name = |c: char| c.is_alphanumeric() || "/.~$\\".contains(c);
    let mut pairs = words.windows(2);
    let dashes = pairs.position(|pair| pair[0] == "--" && pair[1].starts_with(is_name))?;
    let of_git = words[..dashes].iter().any(|word| is(word, "git"));
    (!of_git).then_some(&words[dashes + 1..])
}

/// A command in words the tool knows. `None` where it reads the command as
/// it stands.
fn in_known_words<'a>(words: &[&'a str], misread: bool, here: &Here<'_>) -> Option<Vec<&'a str>> {
    let assigned = assigned(words);
    let mut misread = misread || assigned > 0;
    let mut itself = words[assigned..].to_vec();
    if itself.is_empty() {
        return None;
    }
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
fn adds_words(program: &&str) -> bool {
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

/// `A=…`, `A+=…` and `A[1]=…`.
fn is_assignment(word: &str) -> bool {
    let name = word.split_once('=').map_or("", |(name, _)| name);
    let name = name.strip_suffix('+').unwrap_or(name);
    let name = name.split_once('[').map_or(name, |(name, _)| name);
    let named = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.is_empty() && name.chars().all(named)
}

/// Whether a word names this program, by its path or in quotes too.
fn is(word: &str, program: &str) -> bool {
    let word = word.trim_matches(['\'', '"', '\\']);
    word.strip_suffix(program)
        .is_some_and(|path| path.is_empty() || path.ends_with('/'))
}

/// Where in a `git checkout` a `--` belongs: before its words, when they
/// name files and it does not say so.
fn files_checked_out(words: &[&str], here: &Here<'_>) -> Option<usize> {
    let git = words.iter().position(|word| is(word, "git"))?;
    let mut here = here.clone();
    let mut at = git + 1;
    // What git itself takes before the name of its command.
    loop {
        match *words.get(at)? {
            "checkout" => break,
            "-C" => {
                here = here.within(words.get(at + 1)?);
                at += 2;
            }
            "-c" | "--git-dir" | "--work-tree" | "--namespace" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            _ => return None,
        }
    }
    let at = at + 1;
    let (flags, named): (Vec<&str>, Vec<&str>) =
        words[at..].iter().partition(|word| word.starts_with('-'));
    if flags.iter().any(|flag| is_about_no_file(flag)) {
        return None;
    }
    let files = match named[..] {
        [] => false,
        [word] => is_file(word, &here) || words[..git].iter().any(adds_words),
        // Behind a commit stand files.
        _ => true,
    };
    files.then_some(at)
}

/// Whether `git checkout` makes a branch with this flag, or takes a commit
/// alone. With the side of a merge it does take files, but what is lost
/// there git can make again. Behind `--` the tool knows them itself.
fn is_about_no_file(flag: &str) -> bool {
    match flag.strip_prefix("--") {
        Some(name) => {
            name.is_empty()
                || ["detach", "orphan", "track", "ours", "theirs"]
                    .iter()
                    .any(|known| name.starts_with(known))
        }
        None => flag.contains(['b', 'B', 'd', 't', '2', '3']),
    }
}

/// Whether the one word of a `git checkout` names files: one that is there, or
/// something no branch is called. Where a branch is called like a file, git
/// takes the branch, and the guard is wrong.
fn is_file(word: &str, here: &Here<'_>) -> bool {
    let name = unquoted(word);
    let is_no_branch = name.starts_with(['.', '/', '~', ':'])
        || name.ends_with('/')
        || name.contains(['*', '?', '['])
        || (name.contains('{') && name.contains(','))
        // `xargs` and `find` put a file in its place.
        || name.contains("{}");
    (is_no_branch && !name.contains(['$', '`'])) || here.path(word).exists()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use maykr_git_lab::Scratch;

    use super::*;

    fn here(dir: &Path) -> Here<'_> {
        Here {
            dir: dir.to_owned(),
            home: None,
        }
    }

    /// What is asked about a command, with a blank between two words and a
    /// line break between two texts.
    fn asked(command: &str, here: &Here<'_>) -> String {
        let words: Vec<&str> = command.split(' ').collect();
        by_itself(&words, false, here).join("\n")
    }

    fn at_nowhere(command: &str) -> String {
        asked(command, &here(Path::new("/nowhere")))
    }

    #[test]
    fn a_hidden_command_is_asked_about_as_it_is() {
        let asked = |hidden| by_itself(&["a", "b"], hidden, &here(Path::new("/nowhere")));
        assert_eq!(asked(true), ["a b"]);
        assert_eq!(asked(false), [""; 0]);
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
        ] {
            assert_eq!(at_nowhere(command), "", "{command}");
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
            ("a -b c -- /d/e --f", "/d/e --f"),
            ("a -- gtimeout 5 b", "a -- timeout 5 b\ntimeout 5 b"),
            ("a -- git log -- b", "git log -- b"),
            ("a -- b -- c d", "b -- c d\nc d"),
            ("a -- -b -- c", "c"),
            // Under the names of another system.
            ("gtimeout 5 a", "timeout 5 a"),
            ("gtime -v a", "time -v a"),
            ("sudo grm -rf a", "sudo rm -rf a"),
            // With words of `xargs`.
            ("xargs git restore", "xargs git restore x"),
            ("/a/xargs b", "/a/xargs b x"),
            ("/a/gxargs b", "xargs b x"),
            ("parallel git restore", "parallel git restore x"),
        ] {
            assert_eq!(at_nowhere(command), text, "{command}");
        }
    }

    #[test]
    fn a_checkout_of_files_says_so() {
        for (command, text) in [
            // Behind a commit.
            ("git checkout HEAD a", "git checkout -- HEAD a"),
            ("git checkout a b c", "git checkout -- a b c"),
            ("git checkout -q a b", "git checkout -- -q a b"),
            // What no branch is called.
            ("git checkout ./a", "git checkout -- ./a"),
            ("git checkout ../a", "git checkout -- ../a"),
            ("git checkout /a", "git checkout -- /a"),
            ("git checkout ~/a", "git checkout -- ~/a"),
            ("git checkout :/a", "git checkout -- :/a"),
            ("git checkout a/", "git checkout -- a/"),
            ("git checkout *", "git checkout -- *"),
            ("git checkout a/?", "git checkout -- a/?"),
            ("git checkout [ab]", "git checkout -- [ab]"),
            ("git checkout {a,b}", "git checkout -- {a,b}"),
            ("git checkout {}", "git checkout -- {}"),
            // However git is called.
            ("/a/git checkout ./b", "/a/git checkout -- ./b"),
            ("sudo 'git' checkout ./b", "sudo 'git' checkout -- ./b"),
            (
                "git -C a -c b=c --no-pager checkout ./d",
                "git -C a -c b=c --no-pager checkout -- ./d",
            ),
            (
                "git --git-dir a --work-tree b --namespace c checkout ./d",
                "git --git-dir a --work-tree b --namespace c checkout -- ./d",
            ),
            // The words may come from elsewhere.
            ("xargs git checkout", "xargs git checkout -- x"),
            ("xargs git checkout HEAD", "xargs git checkout -- HEAD x"),
            (
                "xargs -I{} git checkout {}",
                "xargs -I{} git checkout -- {} x",
            ),
            ("xargs git checkout --", "xargs git checkout -- x"),
        ] {
            assert_eq!(at_nowhere(command), text, "{command}");
        }
        for command in [
            "git checkout",
            "git checkout -",
            "git checkout a",
            "git checkout a.rs",
            "git checkout HEAD~1",
            "git checkout HEAD@{1}",
            "git checkout @{-1}",
            "git checkout \"$a\"",
            "git checkout $(a|*)",
            "git checkout `a/`",
            // It makes a branch, or takes a commit alone.
            "git checkout -b a b",
            "git checkout -B a b",
            "git checkout -qb a b",
            "git checkout --orphan a b",
            "git checkout -t a/b c",
            "git checkout --track=direct a/b c",
            "git checkout --detach a b",
            "git checkout -d a b",
            // One side of a merge.
            "git checkout --ours a b",
            "git checkout --theirs ./a",
            "git checkout -2 a b",
            "git checkout -3 a b",
            // The tool reads these.
            "git checkout HEAD -- a",
            "git checkout -- a -q",
            // Behind this one stand files, and no program.
            "git add -- a",
        ] {
            assert_eq!(at_nowhere(command), "", "{command}");
        }
    }

    #[test]
    fn a_word_of_a_checkout_that_is_there_is_a_file() {
        let scratch = Scratch::new("guard-files");
        let dir = scratch.path();
        fs::create_dir(dir.join("src")).expect("a directory");
        for file in ["a.rs", "src/b.rs"] {
            fs::write(dir.join(file), "x").expect("a file");
        }
        for (command, text) in [
            ("git checkout a.rs", "git checkout -- a.rs"),
            ("git checkout 'a.rs'", "git checkout -- 'a.rs'"),
            ("git checkout src", "git checkout -- src"),
            ("git checkout src/b.rs", "git checkout -- src/b.rs"),
            ("git -C src checkout b.rs", "git -C src checkout -- b.rs"),
            ("git -C src checkout a.rs", ""),
            ("git checkout b.rs", ""),
            ("git checkout main", ""),
            // Where nobody knows, it is where it was.
            ("git -C $x checkout a.rs", "git -C $x checkout -- a.rs"),
            ("git -C ~ checkout a.rs", "git -C ~ checkout -- a.rs"),
            ("git -C ~ checkout b.rs", ""),
            // It has names of its own for that.
            (
                "git -C \"$PWD/src\" checkout b.rs",
                "git -C \"$PWD/src\" checkout -- b.rs",
            ),
            ("git -C ${PWD}/src checkout a.rs", ""),
            ("git checkout $PWD/a.rs", "git checkout -- $PWD/a.rs"),
            (
                "git checkout \"$(pwd)/a.rs\"",
                "git checkout -- \"$(pwd)/a.rs\"",
            ),
            ("git checkout $PWD/b.rs", ""),
            ("git checkout $PWDS/a.rs", ""),
        ] {
            assert_eq!(asked(command, &here(dir)), text, "{command}");
        }
        // Below the home.
        let home = dir.join("src");
        let here = Here {
            home: Some(&home),
            ..here(Path::new("/nowhere"))
        };
        for (command, text) in [
            ("git -C ~ checkout b.rs", "git -C ~ checkout -- b.rs"),
            ("git -C ~/.. checkout src", "git -C ~/.. checkout -- src"),
            (
                "git -C \"$HOME/..\" checkout a.rs",
                "git -C \"$HOME/..\" checkout -- a.rs",
            ),
            (
                "git -C ${HOME}/../src checkout b.rs",
                "git -C ${HOME}/../src checkout -- b.rs",
            ),
            ("git checkout $HOME/b.rs", "git checkout -- $HOME/b.rs"),
            ("git -C ${HOME} checkout a.rs", ""),
            ("git -C ~x checkout b.rs", ""),
            ("git -C $HOMES checkout b.rs", ""),
        ] {
            assert_eq!(asked(command, &here), text, "{command}");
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
            (&[], None),
        ] {
            assert_eq!(shell(words), at, "{words:?}");
        }
        for words in [
            &["bash"][..],
            &["ssh", "h", "sudo", "bash", "-e"],
            &["bash", "-s", "a"],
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
