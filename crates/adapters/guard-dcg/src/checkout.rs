//! Which words of a `git checkout` name files. Then it writes over them, and
//! what is not committed in them is gone.
//!
//! The tool takes `git checkout <word>` for the switch to a branch, unless a
//! `--` says that files follow. git itself looks for a branch of that name,
//! and then for a file. The guard looks for the file, where the command runs
//! and by what the script says before it, and at the name: no branch is called
//! `src/`, and hardly one `a.rs`.

use std::collections::{HashMap, HashSet};
use std::mem::replace;
use std::path::{Path, PathBuf};

use crate::apart::{adds_words, assignment, begin, in_name, is, unquoted};

/// The longest path that is looked for.
const LONGEST_PATH: usize = 4096;

/// Where a command runs, and what the script around it said before.
#[derive(Debug, Clone)]
pub(crate) struct Here<'a> {
    dir: PathBuf,
    /// Where it was before, for `cd -`.
    before: PathBuf,
    /// Where `popd` leads.
    pushed: Vec<PathBuf>,
    /// The home of the user, for `~`.
    home: Option<&'a Path>,
    values: HashMap<String, String>,
    /// The function that began last.
    function: String,
    /// Those that run the words they are given: `f() { "$@"; }`.
    run_words: HashSet<String>,
}

impl<'a> Here<'a> {
    pub(crate) fn new(dir: &Path, home: Option<&'a Path>) -> Self {
        Self {
            dir: dir.to_owned(),
            before: dir.to_owned(),
            pushed: Vec::new(),
            home,
            values: HashMap::new(),
            function: String::new(),
            run_words: HashSet::new(),
        }
    }

    /// Takes up what a command changes for those behind it: the directory, and
    /// what the variables are. `piped` are the words of the one it reads from.
    pub(crate) fn follow(&mut self, words: &[&str], piped: &[&str]) {
        for (name, value) in words.iter().filter_map(|word| assignment(word)) {
            let value = self.filled(value);
            self.set(name, value.trim_matches(['(', ')']));
        }
        match &words[begin(words)..] {
            ["cd", "-"] => {
                let before = self.before.clone();
                self.go(before);
            }
            ["cd", .., to] => self.go(self.path(to)),
            ["pushd", .., to] => {
                self.pushed.push(self.dir.clone());
                self.go(self.path(to));
            }
            ["popd", ..] => {
                if let Some(dir) = self.pushed.pop() {
                    self.go(dir);
                }
            }
            // It is each of them, one after the other. A file is the one to
            // look at.
            ["for", name, "in", named @ ..] => {
                let file = named.iter().find(|word| self.is_file(word));
                if let Some(word) = file.or(named.first()) {
                    self.set(name, &self.filled(word));
                }
            }
            ["read", names @ ..] => {
                let said = format!("$({})", piped.join(" "));
                for name in names {
                    self.set(name, &said);
                }
            }
            ["function", name, ..] | [name, "()"] => self.function = name.replace("()", ""),
            [name] if name.ends_with("()") => self.function = name.replace("()", ""),
            command if runs_given_words(command) => {
                self.run_words.insert(self.function.clone());
            }
            _ => {}
        }
    }

    /// What the script said the variable is that names the program of a
    /// command: `git` in `G=git; $G status`. Not where a command fills it, and
    /// not for a list, whose words have lost their quotes here.
    pub(crate) fn program(&self, words: &[&str]) -> Option<&str> {
        let word = words.get(begin(words))?;
        let (name, behind) = variable(word.trim_matches('"').strip_prefix('$')?);
        let is_one = behind.is_empty() && !word.contains('[');
        let value = self.values.get(name).filter(|_| is_one)?;
        (!value.contains(['(', '`'])).then_some(value)
    }

    /// Whether the program of a command is a function that runs its words.
    pub(crate) fn runs_its_words(&self, words: &[&str]) -> bool {
        let program = words.get(begin(words));
        program.is_some_and(|name| self.run_words.contains(*name))
    }

    /// Goes to a directory. Where nobody knows that one, it stays.
    fn go(&mut self, dir: PathBuf) {
        let dir = if dir.is_dir() { dir } else { self.dir.clone() };
        self.before = replace(&mut self.dir, dir);
    }

    fn set(&mut self, name: &str, value: &str) {
        self.values.insert(name.to_owned(), value.to_owned());
    }

    /// A word as the shell hands it over, with the variables that are known.
    fn filled(&self, word: &str) -> String {
        let word = unquoted(word);
        let mut parts = word.split('$');
        let mut filled = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let (name, behind) = variable(part);
            match self.value(name) {
                Some(value) => filled.extend([value, behind]),
                None => filled.extend(["$", part]),
            }
            if filled.len() > LONGEST_PATH {
                break;
            }
        }
        filled
    }

    fn value(&self, name: &str) -> Option<&str> {
        match name {
            "PWD" => self.dir.to_str(),
            "HOME" => self.home?.to_str(),
            _ => self.values.get(name).map(String::as_str),
        }
    }

    /// The path a word names. What only a shell can tell stays as it is, and
    /// then there is most likely nothing.
    fn path(&self, word: &str) -> PathBuf {
        let word = self.filled(word);
        let word = word.strip_prefix("$(pwd)/").unwrap_or(&word);
        let at_home = word.strip_prefix('~').zip(self.home);
        match at_home.filter(|(behind, _)| behind.is_empty() || behind.starts_with('/')) {
            Some((behind, home)) => home.join(behind.trim_start_matches('/')),
            None => self.dir.join(word),
        }
    }

    /// Whether the one word of a `git checkout` names files: one that is
    /// there, or something no branch is called. Where a branch is called like
    /// a file, git takes the branch, and the guard is wrong.
    fn is_file(&self, word: &str) -> bool {
        let name = self.filled(word);
        let is_no_branch = name.starts_with(['.', '/', '~', ':'])
            || name.ends_with('/')
            || name.contains(['*', '?', '['])
            || (name.contains('{') && name.contains(','))
            // `xargs` and `find` put a file in its place.
            || name.contains("{}");
        let is_open = name.contains(['$', '`']);
        !name.is_empty()
            && (is_no_branch && !is_open
                || ends_like_a_file(&name)
                || LISTS.iter().any(|lists| name.contains(lists))
                || self.path(word).exists())
    }
}

/// Whether a command runs the words that the function around it is given. It
/// may do so by one of a few programs that start another.
fn runs_given_words(words: &[&str]) -> bool {
    let given = ["$@", "$*", "${@", "${*"];
    let is_given = |word: &&str| {
        let word = word.trim_start_matches('"');
        given.iter().any(|given| word.starts_with(given))
    };
    let starters = [
        "caffeinate",
        "env",
        "exec",
        "nice",
        "nohup",
        "sudo",
        "timeout",
    ];
    match words {
        [program, others @ ..] => {
            is_given(program)
                || starters.iter().any(|name| is(program, name)) && others.iter().any(is_given)
        }
        [] => false,
    }
}

/// In a command whose output is a list of files.
const LISTS: &[&str] = &[
    "--name-only",
    "ls-files",
    "git status ",
    "$(find ",
    "$(grep ",
    "$(ls ",
];

/// The name of the variable behind a `$`, and what stands behind it. What is
/// done with the value in `${a%/}` stays out.
pub(crate) fn variable(text: &str) -> (&str, &str) {
    let (name, behind) = match text.strip_prefix('{').and_then(|text| text.split_once('}')) {
        Some((name, behind)) => (name, Some(behind)),
        None => (text, None),
    };
    let end = name.find(|c| !in_name(c)).unwrap_or(name.len());
    (&name[..end], behind.unwrap_or(&name[end..]))
}

/// Whether a name ends in a dot and some letters, as that of a file does. One
/// of a version does not: `1.x`, `2.0.beta`.
fn ends_like_a_file(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, end)| {
        (2..=5).contains(&end.len())
            && end.bytes().all(|byte| byte.is_ascii_alphabetic())
            && stem.ends_with(char::is_alphabetic)
    })
}

/// Where in a `git checkout` a `--` belongs: before its words, when they
/// name files and it does not say so.
pub(crate) fn files_checked_out(words: &[&str], here: &Here<'_>) -> Option<usize> {
    let git = words.iter().position(|word| is(word, "git"))?;
    let at = git + command_of_git(&words[git..])? + 1;
    if words[at - 1] != "checkout" {
        return None;
    }
    let mut here = here.clone();
    for flag in words[git..at].windows(2).filter(|flag| flag[0] == "-C") {
        here.go(here.path(flag[1]));
    }
    let (flags, named): (Vec<&str>, Vec<&str>) =
        words[at..].iter().partition(|word| word.starts_with('-'));
    if flags.iter().any(|flag| is_about_no_file(flag)) {
        return None;
    }
    let files = match named[..] {
        [] => false,
        [word] => here.is_file(word) || words[..git].iter().any(adds_words),
        // Behind a commit stand files.
        _ => true,
    };
    // Their names may stand in another one.
    let elsewhere = flags.iter().any(|flag| flag.starts_with("--pathspec"));
    (files || elsewhere).then_some(at)
}

/// Where git is told what to do, behind its own flags. It is the first word.
pub(crate) fn command_of_git(words: &[&str]) -> Option<usize> {
    let mut at = 1;
    while words.get(at)?.starts_with('-') {
        let takes_a_word = [
            "-C",
            "-c",
            "--attr-source",
            "--config-env",
            "--git-dir",
            "--namespace",
            "--work-tree",
        ];
        at += 1 + usize::from(takes_a_word.contains(&words[at]));
    }
    Some(at)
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

#[cfg(test)]
mod tests {
    use std::fs;

    use maykr_git_lab::Scratch;

    use super::*;

    fn nowhere() -> Here<'static> {
        Here::new(Path::new("/nowhere"), None)
    }

    /// The command with its `--`, and nothing where none belongs there. A blank
    /// stands between two words.
    fn says_so(command: &str, here: &Here<'_>) -> String {
        let mut words: Vec<&str> = command.split(' ').collect();
        let at = files_checked_out(&words, here);
        at.map_or_else(String::new, |at| {
            words.insert(at, "--");
            words.join(" ")
        })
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
            // What hardly one is called.
            ("git checkout a.rs", "git checkout -- a.rs"),
            (
                "git checkout \"$a/b-c.yaml\"",
                "git checkout -- \"$a/b-c.yaml\"",
            ),
            // They stand in another file.
            (
                "git checkout --pathspec-from-file=a",
                "git checkout -- --pathspec-from-file=a",
            ),
            (
                "git checkout HEAD --pathspec-from-file a",
                "git checkout -- HEAD --pathspec-from-file a",
            ),
            (
                "git checkout HEAD --pathspec-from-file=a",
                "git checkout -- HEAD --pathspec-from-file=a",
            ),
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
            (
                "git --attr-source a --config-env b=C checkout ./d",
                "git --attr-source a --config-env b=C checkout -- ./d",
            ),
            // The words may come from elsewhere.
            ("xargs git checkout x", "xargs git checkout -- x"),
            ("parallel git checkout x", "parallel git checkout -- x"),
        ] {
            assert_eq!(says_so(command, &nowhere()), text, "{command}");
        }
        for command in [
            "git checkout",
            "git checkout -",
            "git checkout a",
            "git checkout v1.x",
            "git checkout a/2.0.beta",
            "git checkout a.b",
            "git checkout a.b1",
            "git checkout a.branch",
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
            assert_eq!(says_so(command, &nowhere()), "", "{command}");
        }
    }

    #[test]
    fn a_word_of_a_checkout_that_is_there_is_a_file() {
        let scratch = Scratch::new("guard-files");
        let dir = scratch.path();
        fs::create_dir_all(dir.join("src/deep")).expect("directories");
        for file in ["a", "src/b", "src/deep/c"] {
            fs::write(dir.join(file), "x").expect("a file");
        }
        let is_file = |here: &Here<'_>, command: &str, expected: bool| {
            let text = command.replace("checkout ", "checkout -- ");
            let text = if expected { &text } else { "" };
            assert_eq!(says_so(command, here), text, "{command}");
        };
        let here = Here::new(dir, None);
        for command in [
            "git checkout a",
            "git checkout 'a'",
            "git checkout src",
            "git checkout src/b",
            "git -C src checkout b",
            "git -C src -C .. checkout a",
            // It has names of its own for that.
            "git -C \"$PWD/src\" checkout b",
            "git checkout $PWD/a",
            "git checkout \"$(pwd)/a\"",
            // Where nobody knows, it is where it was.
            "git -C $x checkout a",
            "git -C ~ checkout a",
        ] {
            is_file(&here, command, true);
        }
        for command in [
            "git checkout b",
            "git checkout main",
            "git checkout src/a",
            "git checkout \"\"",
            "git -C src checkout a",
            "git -C ${PWD}/src checkout a",
            "git --git-dir src checkout b",
            "git checkout $(pwd)/b",
            "git checkout $PWDS/a",
            "git -C ~ checkout b",
        ] {
            is_file(&here, command, false);
        }
        // Below the home.
        let home = dir.join("src");
        let here = Here::new(Path::new("/nowhere"), Some(&home));
        for command in [
            "git -C ~ checkout b",
            "git -C ~/.. checkout src",
            "git -C \"$HOME/..\" checkout a",
            "git -C ${HOME}/../src checkout b",
            "git checkout $HOME/b",
        ] {
            is_file(&here, command, true);
        }
        for command in [
            "git -C ${HOME} checkout a",
            "git -C ~x checkout b",
            // The home of somebody else.
            "git -C ~deep checkout c",
            "git -C $HOMES checkout b",
        ] {
            is_file(&here, command, false);
        }
    }

    /// Whether the last of these commands checks out files. A blank stands
    /// between two words, and `_` for one in a word. What stands behind a `|`
    /// reads what is before it.
    fn checks_out_files(script: &[&str], dir: &Path) -> bool {
        let script = script.join("\n").replace(' ', "\0").replace('_', " ");
        let script: Vec<Vec<&str>> = script
            .lines()
            .map(|command| command.split('\0').collect())
            .collect();
        let (last, script) = script.split_last().expect("a command");
        let mut here = Here::new(dir, None);
        let mut before: &[&str] = &[];
        for words in script {
            let (words, piped) = match &words[..] {
                ["|", words @ ..] => (words, before),
                words => (words, &[][..]),
            };
            here.follow(words, piped);
            before = words;
        }
        files_checked_out(last, &here).is_some()
    }

    #[test]
    fn a_function_that_runs_its_words_is_known() {
        let runs = |script: &[&str], command: &str| {
            let words = |command: &str| command.split(' ').map(str::to_owned).collect();
            let mut here = nowhere();
            for command in script {
                let words: Vec<String> = words(command);
                here.follow(&words.iter().map(String::as_str).collect::<Vec<_>>(), &[]);
            }
            let words: Vec<String> = words(command);
            here.runs_its_words(&words.iter().map(String::as_str).collect::<Vec<_>>())
        };
        for begins in ["f()", "f ()", "function f", "function f()", "function f ()"] {
            let script = &[begins, "\"$@\"", "}", "g()", "a"];
            assert!(runs(script, "f b"), "{begins}");
            assert!(runs(script, "if ! A=1 f b"), "{begins}");
            assert!(!runs(script, "g b"), "{begins}");
        }
        for (command, does) in [
            ("$@", true),
            ("\"$*\"", true),
            ("${@:2}", true),
            ("\"${*}\" a", true),
            ("if \"$@\"", true),
            ("caffeinate -i \"$@\"", true),
            ("env A=1 $@", true),
            ("exec \"$@\"", true),
            ("nice -n 5 \"$@\"", true),
            ("nohup \"$@\"", true),
            ("/usr/bin/sudo -n $*", true),
            ("timeout 60 \"$@\"", true),
            // It says them, or starts something else.
            ("echo \"$@\"", false),
            ("env A=1 b", false),
            ("$1", false),
        ] {
            assert_eq!(runs(&["f()", command], "f b"), does, "{command}");
        }
    }

    #[test]
    fn what_a_script_says_before_a_checkout_counts_in_it() {
        let scratch = Scratch::new("guard-values");
        let dir = scratch.path();
        fs::create_dir_all(dir.join("src/deep")).expect("directories");
        for file in ["a", "src/b", "src/deep/c"] {
            fs::write(dir.join(file), "x").expect("a file");
        }
        for script in [
            // A variable that is a file, or a directory.
            &["F=a", "ls", "git checkout $F"][..],
            &["F='src/b'", "git checkout \"${F}\""],
            &["export F=src", "git checkout $F/b"],
            &["D=src F=$D/b", "git checkout $F"],
            &["F=a", "F+=x", "F=a", "git checkout $F"],
            &["D=src", "git -C $D checkout b"],
            &["D=src", "cd $D", "git checkout b"],
            &["F=a", "git checkout ${F%x}"],
            &["F=(x_a.rs)", "git checkout \"${F[@]}\""],
            // One of those a loop goes through.
            &["for f in a", "do git checkout $f"],
            &["for f in x src/b y", "do git checkout \"$f\""],
            &["for f in src/*", "git checkout $f"],
            &["for d in src x", "do cd $d", "git checkout b"],
            &["for f in b x", "do git checkout src/$f"],
            // One of a list.
            &["git checkout $(git_diff_--name-only)"],
            &["git checkout `git_ls-files_-m`"],
            &["F=$(git_status_--porcelain)", "git checkout $F"],
            &["for f in $(find_._-name_x)", "do git checkout $f"],
            &["git checkout $(grep_-l_x)"],
            &[
                "git diff --name-only",
                "| while read -r f",
                "do git checkout $f",
            ],
            &["grep -l x", "| while IFS= read -r f", "do git checkout $f"],
            // Where it went.
            &["cd src", "git checkout b"],
            &["cd -P src", "cd -- deep", "git checkout c"],
            &["cd src", "cd -", "git checkout a"],
            &["cd src", "cd -", "cd -", "git checkout b"],
            &["pushd src", "cd deep", "popd", "git checkout a"],
            &["pushd src", "pushd deep", "popd +0", "git checkout b"],
            &["cd $x", "git checkout a"],
            &["cd src", "cd $x", "cd -", "git checkout b"],
            &["popd", "cd -", "git checkout a"],
        ] {
            assert!(checks_out_files(script, dir), "{script:?}");
        }
        for script in [
            &["F=main", "git checkout $F"][..],
            &["F=", "git checkout $F"],
            &["git checkout $F"],
            &["F=a", "git checkout $FF"],
            &["F=a", "git checkout x$F"],
            &["F=a", "F=main", "git checkout $F"],
            &["for b in x y", "do git checkout $b"],
            &["for b in $(git_branch_--list)", "do git checkout $b"],
            &["git branch", "| while read -r b", "do git checkout $b"],
            &["git checkout $(git_rev-parse_HEAD~1)"],
            &["cd src", "git checkout a"],
            &["echo cd src", "git checkout b"],
            &["cd src", "cd ..", "git checkout b"],
            &["pushd src", "popd", "git checkout b"],
        ] {
            assert!(!checks_out_files(script, dir), "{script:?}");
        }
        for before in [
            "!", "builtin", "command", "do", "elif", "else", "if", "then", "time", "until", "while",
        ] {
            let cd = format!("{before} cd src");
            assert!(checks_out_files(&[&cd, "git checkout b"], dir), "{cd}");
        }
        // A value that grows and grows ends somewhere.
        let grows = [&["A=xx"][..], &["A=$A$A"; 64], &["git checkout $A"]].concat();
        assert!(!checks_out_files(&grows, dir));
    }
}
