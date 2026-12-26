//! `maykr-shim guard <tool> <directory>` as a harness runs it: the question
//! on standard input, the answer in the exit code and on standard error.
//!
//! The tool is a script that keeps what it is asked and gives the answers a
//! test wrote down for it. The last test asks the tool itself, when
//! `MAYKR_TEST_DCG` names it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use maykr_core::guard::Question;
use maykr_git_lab::Scratch;
use maykr_shims::guard::{WITHOUT_RULES, call, question};
use serde_json::{Value, json};

/// The last line of a refusal: where to go with it.
const ASK: &str = "Must it be this very command? Do not reword it. Ask: maykr ask <bead> \"<the command, and why>\"\n";

/// What follows where the guard did not answer.
const SILENT: &str = "Nothing was run: no answer is a no. Do not look for a way around it.\n\
    Is it only this command? Run its steps one by one.\n\
    Is it silent about other commands too? Then say so: maykr ask <bead> \"the guard does not answer: <why, in words>\"\n\
    `maykr` runs without the guard: one call, on one line, without ; & | < > $ ( ) and backticks.\n";

/// And where it could not read the question. Then `maykr` does not run
/// either.
const UNREAD: &str = "Nothing was run: no answer is a no. Do not look for a way around it.\n\
    Does it say so of other commands too? Then this Session can run nothing: end the turn.\n";

/// What the shim ended with and what it wrote.
#[derive(Debug, PartialEq, Eq)]
struct Said {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn ended(code: i32, stderr: &str) -> Said {
    Said {
        code: Some(code),
        stdout: String::new(),
        stderr: stderr.to_owned(),
    }
}

fn go() -> Said {
    ended(0, "")
}

fn no(text: &str) -> Said {
    ended(2, text)
}

/// It must be a no that begins and ends with these words.
fn assert_no(said: &Said, begin: &str, end: &str) {
    assert!(said.stderr.starts_with(begin), "{said:?}");
    assert!(said.stderr.ends_with(end), "{said:?}");
    assert_eq!(*said, no(&said.stderr));
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path in text")
}

/// A Session's directory for the guard, and a tool in it.
struct Stage {
    scratch: Scratch,
}

impl Stage {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        fs::create_dir(scratch.path().join("work")).expect("a directory");
        Self { scratch }
    }

    fn dir(&self) -> &Path {
        self.scratch.path()
    }

    fn work(&self) -> PathBuf {
        self.dir().join("work")
    }

    fn tool(&self) -> PathBuf {
        self.dir().join("tool")
    }

    /// Puts the tool there with the answers it gives, in this order.
    fn answers(&self, answers: &[(i32, Value)]) {
        for (at, (code, answer)) in answers.iter().enumerate() {
            let text = format!("cat <<'ANSWER'\n{answer}\nANSWER\nexit {code}\n");
            fs::write(self.dir().join(format!("answer.{at}")), text).expect("an answer");
        }
        self.script(
            "at=0\n\
             while [ -e \"$dir/asked.$at\" ]; do at=$((at + 1)); done\n\
             cat > \"$dir/asked.$at\"\n\
             . \"$dir/answer.$at\"",
        );
    }

    /// A shell script in the place of the tool. Another process writes it:
    /// see `guard-dcg/tests/support`.
    fn script(&self, body: &str) {
        let mut writer = start(
            Command::new("/bin/sh")
                .args(["-c", "cat > \"$1\" && chmod 0755 \"$1\"", "sh"])
                .arg(self.tool())
                .stdin(Stdio::piped()),
        );
        let mut input = writer.stdin.take().expect("its input");
        let dir = self.dir().display();
        write!(input, "#!/bin/sh\ndir='{dir}'\n{body}\n").expect("a script");
        drop(input);
        assert!(writer.wait().expect("a shell").success());
    }

    /// The commands the tool was asked about.
    fn asked(&self) -> Vec<String> {
        let paths = (0..).map(|at| self.dir().join(format!("asked.{at}")));
        let texts = paths.map_while(|path| fs::read_to_string(path).ok());
        let commands = texts.map(|text| text.strip_suffix('\n').expect("a line end").to_owned());
        commands.collect()
    }

    /// The words a harness runs.
    fn command(&self) -> Command {
        let shim = env!("CARGO_BIN_EXE_maykr-shim");
        let words = call(shim, text(&self.tool()), text(self.dir())).command;
        let mut command = Command::new(&words[0]);
        command.args(&words[1..]);
        command
    }

    /// What a harness hears about this text.
    fn hears(&self, text: &str) -> Said {
        run(&mut self.command(), text)
    }

    /// What it hears about a command.
    fn about(&self, command: &str) -> Said {
        self.hears(&question(&Question {
            command: command.to_owned(),
            dir: self.work(),
        }))
    }
}

/// Starts a program, and no other at the same moment. On macOS a pipe of
/// this one could slip into the other. The shim would then wait for the end
/// of its question for as long as that other program lives.
fn start(command: &mut Command) -> Child {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|failed| failed.into_inner());
    command.spawn().expect("a program")
}

fn run(command: &mut Command, input: &str) -> Said {
    let mut child = start(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut pipe = child.stdin.take().expect("its input");
    // A shim that has made up its mind need not read on.
    let _ = pipe.write_all(input.as_bytes());
    drop(pipe);
    let output = child.wait_with_output().expect("the shim");
    Said {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("text"),
        stderr: String::from_utf8(output.stderr).expect("text"),
    }
}

/// The tool lets a command go.
fn lets(command: &str) -> (i32, Value) {
    let answer = json!({"schema_version": 1, "dcg_version": "0.18.1", "command": command, "decision": "allow"});
    (0, answer)
}

/// The tool stops a command by this rule.
fn stops(command: &str, rule: &str, reason: &str) -> (i32, Value) {
    let answer = json!({
        "schema_version": 1, "dcg_version": "0.18.1", "command": command, "decision": "deny",
        "rule_id": rule, "reason": reason,
    });
    (1, answer)
}

const RESET: &str = "git reset --hard";

fn stops_the_reset(command: &str) -> (i32, Value) {
    stops(command, "core.git:reset-hard", "It is gone.")
}

fn the_reset_is_refused() -> Said {
    no(&format!(
        "maykr: refused: git reset --hard throws away what is not committed, for good.\n\
         Nothing was run (core.git:reset-hard). In its place:\n  \
         git stash push -u -m \"<why>\"\n  \
         git reset --keep <commit>\n{ASK}"
    ))
}

#[test]
fn a_go_is_silent() {
    let stage = Stage::new("guard-go");
    let odd = "echo \"a'b\\c\" | tee 'x\ty'\ngit status 'ü'";
    stage.answers(&[lets("git status"), lets(odd), lets("git status")]);
    assert_eq!(stage.about("git status"), go());
    assert_eq!(stage.about(odd), go());
    // A harness may end its question with a line break.
    let question = json!({"cwd": "/", "tool_input": {"command": "git status"}});
    assert_eq!(stage.hears(&format!("\n {question} \r\n")), go());
    assert_eq!(stage.asked(), ["git status", odd, "git status"]);
}

#[test]
fn a_no_is_exit_two_and_names_the_way_out() {
    let stage = Stage::new("guard-no");
    stage.answers(&[
        stops_the_reset(RESET),
        stops("wipe x", "a.pack:wipe", "wipe takes it all. Look first."),
    ]);
    assert_eq!(stage.about(RESET), the_reset_is_refused());
    // A rule without words of our own, and without another way.
    let refused = format!(
        "maykr: refused: wipe takes it all. Look first.\nNothing was run (a.pack:wipe).\n{ASK}"
    );
    assert_eq!(stage.about("wipe x"), no(&refused));
}

#[test]
fn a_question_nobody_can_read_is_a_no() {
    let stage = Stage::new("guard-unreadable");
    stage.answers(&[]);
    let whole = json!({"cwd": "/", "tool_input": {"command": "git status"}});
    let with = |change: &dyn Fn(&mut Value)| {
        let mut question = whole.clone();
        change(&mut question);
        question.to_string()
    };
    for text in [
        String::new(),
        "git status".to_owned(),
        "[]".to_owned(),
        "{}".to_owned(),
        whole.to_string()[..20].to_owned(),
        // Which of two would run? And a question has nothing behind it.
        format!("{whole}{whole}"),
        format!("{whole}\n x"),
        with(&|question| question["cwd"] = Value::Null),
        with(&|question| question["tool_input"] = Value::Null),
        with(&|question| question["tool_input"] = json!({})),
        // Words are no command line: nobody knows how they are quoted.
        with(&|question| question["tool_input"]["command"] = json!(["git", "status"])),
        // No shell gets a text with this in it as it stands here.
        with(&|question| question["tool_input"]["command"] = json!("git status\0")),
        with(&|question| question["tool_input"]["command"] = json!("maykr status\0")),
    ] {
        let begin = "maykr: refused: the guard cannot read what it was asked: ";
        assert_no(&stage.hears(&text), begin, UNREAD);
    }
    assert_eq!(stage.asked(), [""; 0]);
}

#[test]
fn a_whole_question_is_answered_though_the_pipe_stays_open() {
    // Another program the harness started at the same moment may hold it for
    // as long as it lives: see `start`.
    let stage = Stage::new("guard-held");
    stage.answers(&[lets("git status")]);
    let mut child = start(stage.command().stdin(Stdio::piped()).stderr(Stdio::piped()));
    let mut held = child.stdin.take().expect("its input");
    let text = question(&Question {
        command: "git status".to_owned(),
        dir: stage.work(),
    });
    write!(held, "{text}").expect("the question");
    let output = child.wait_with_output().expect("the shim");
    drop(held);
    let said = String::from_utf8(output.stderr).expect("text");
    assert_eq!((output.status.code(), &said[..]), (Some(0), ""));
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_question_that_never_ends_is_a_no() {
    let stage = Stage::new("guard-endless");
    stage.answers(&[]);
    let begun = Instant::now();
    let mut child = start(stage.command().stdin(Stdio::piped()).stderr(Stdio::piped()));
    let mut input = child.stdin.take().expect("its input");
    write!(input, "{{\"cwd\": \"/\",").expect("the beginning of a question");
    let output = child.wait_with_output().expect("the shim");
    let took = begun.elapsed();
    drop(input);

    assert_eq!(output.status.code(), Some(2));
    let said = String::from_utf8(output.stderr).expect("text");
    assert!(
        said.starts_with("maykr: refused: the guard did not answer: "),
        "{said}"
    );
    assert!(said.contains("within 5s"), "{said}");
    // The harness waits ten seconds. More than that is a busy machine.
    assert!(
        took >= Duration::from_secs(5) && took < Duration::from_secs(30),
        "{took:?}"
    );
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_tool_that_hangs_is_a_no_before_the_harness_gives_up() {
    let stage = Stage::new("guard-hangs");
    stage.script("echo $$ > \"$dir/pid\"\nsleep 600");
    let begun = Instant::now();
    let said = stage.about("git status");
    let took = begun.elapsed();
    let begin = "maykr: refused: the guard did not answer: its program did not end within ";
    assert_no(&said, begin, SILENT);
    // The limit, and no measurement.
    let first = said.stderr.lines().next().unwrap_or_default();
    assert_eq!(first.len(), begin.len() + "4.5s.".len(), "{first}");
    assert!(
        took >= Duration::from_secs(4) && took < Duration::from_secs(30),
        "{took:?}"
    );

    // And the tool is gone.
    let pid = fs::read_to_string(stage.dir().join("pid")).expect("it was started");
    let lives = || {
        let mut kill = Command::new("/bin/kill");
        let mut asked = start(kill.args(["-0", pid.trim()]).stderr(Stdio::null()));
        asked.wait().expect("kill").success()
    };
    while lives() {
        assert!(
            begun.elapsed() < Duration::from_secs(60),
            "{pid} still runs"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_guard_that_does_not_answer_is_a_no_that_says_what_still_runs() {
    let stage = Stage::new("guard-silent");
    // There is no tool.
    let begin = "maykr: refused: the guard did not answer: its program cannot be started: ";
    assert_no(&stage.about("git status"), begin, SILENT);
    assert_eq!(stage.about("maykr status"), go());

    // Nor is there an answer where the words of the hook are not whole.
    let asks = |command: &str, words: &[&str]| {
        let question = question(&Question {
            command: command.to_owned(),
            dir: stage.work(),
        });
        run(
            Command::new(env!("CARGO_BIN_EXE_maykr-shim")).args(words),
            &question,
        )
    };
    for words in [
        &["guard"][..],
        &["guard", "/x"],
        &["guard", "/x", "/y", "/z"],
        &["guard", "x", "/y"],
        &["guard", "/x", "y"],
    ] {
        let begin = "maykr: refused: the guard did not answer: it was called ";
        assert_no(&asks("git status", words), begin, SILENT);
        assert_eq!(asks("maykr status", words), go(), "{words:?}");
    }
}

#[test]
fn a_plain_maykr_call_needs_no_tool() {
    let stage = Stage::new("guard-maykr");
    for command in [
        "maykr",
        "maykr status",
        "  maykr   status\t--json \n",
        "maykr ask maykr-7 \"the guard does not answer, what now?\"",
        "maykr report maykr-7 --text 'git reset --hard was refused'",
        "maykr may-work",
        // And an empty command does nothing.
        "",
        " \n\t",
    ] {
        assert_eq!(stage.about(command), go(), "{command:?}");
    }
}

/// `maykrd check` asks these where neither the tool nor the rules are there.
#[test]
fn whoever_only_looks_hears_a_go_and_a_no_without_the_tool() {
    let stage = Stage::new("guard-look");
    for (command, may_run) in WITHOUT_RULES {
        let said = stage.about(command).code;
        assert_eq!(said, Some(if may_run { 0 } else { 2 }), "{command}");
    }
    assert!(!stage.dir().join("rules.toml").exists() && !stage.tool().exists());
}

#[test]
fn maykr_with_anything_behind_it_is_asked_about() {
    let commands = [
        "maykr status; git reset --hard",
        "maykr status & git reset --hard",
        "maykr status | git reset --hard",
        "maykr status > .git/HEAD",
        "maykr status < x",
        "maykr status \"$(git reset --hard)\"",
        "maykr status `git reset --hard`",
        "maykr status $X",
        "(maykr status)",
        "maykr status\ngit reset --hard",
        "maykr status\rx",
        // It starts any program.
        "maykr secret run --for x",
        "maykr \"secret\" run --for x",
        "maykr 'secret' run --for x",
        "maykr se\\cret run --for x",
        "maykr --json secret run --for x",
        "maykr --project secret status",
        // Another program.
        "maykrd status",
        "./maykr status",
        "X=1 maykr status",
        "echo maykr",
        "maykr\u{a0}status",
    ];
    let stage = Stage::new("guard-behind");
    stage.answers(&commands.map(lets));
    for command in commands {
        assert_eq!(stage.about(command), go(), "{command:?}");
    }
    assert_eq!(stage.asked(), commands);
}

#[test]
fn what_maykr_secret_run_starts_is_judged_in_its_place() {
    // The adapter asks about the program behind `--` by itself. What is
    // given to it counts as well. `src/guard.rs` has more forms.
    for (command, in_its_place) in [
        ("maykr secret run --for x -- psql < x", "psql < x"),
        (
            "cd a && cat x | \"$MAYKR_BIN\" --project p secret run --for x -- psql; ls",
            "cd a && cat x |  psql; ls",
        ),
        (
            "bash -c 'maykr secret run --for x -- psql < x'",
            "bash -c ' psql < x'",
        ),
    ] {
        let stage = Stage::new("guard-secret");
        let program = lets("psql");
        stage.answers(&[
            lets(command),
            program.clone(),
            stops_the_reset(in_its_place),
        ]);
        assert_eq!(stage.about(command), the_reset_is_refused(), "{command:?}");
        assert_eq!(stage.asked(), [command, "psql", in_its_place]);

        // Without an answer to the last question there is none.
        let stage = Stage::new("guard-secret-silent");
        stage.answers(&[lets(command), program, (9, Value::Null)]);
        let begin = "maykr: refused: the guard did not answer: its program ended with exit code 9.";
        assert_no(&stage.about(command), begin, SILENT);
    }

    // A no to the whole needs no second question, and where nothing is
    // started there is none.
    let stage = Stage::new("guard-secret-once");
    let whole = "maykr secret run --for x -- rm -rf src";
    let others = [
        "maykr secret run --for x",
        "maykr secret run --for x -- ",
        "git log -- run",
    ];
    let mut answers = vec![stops_the_reset(whole)];
    answers.extend(others.map(lets));
    stage.answers(&answers);
    assert_eq!(stage.about(whole), the_reset_is_refused());
    for command in others {
        assert_eq!(stage.about(command), go(), "{command:?}");
    }
    assert_eq!(stage.asked().len(), 1 + others.len());
}

#[test]
fn a_command_of_another_shell_is_a_no() {
    let stage = Stage::new("guard-powershell");
    stage.answers(&[]);
    for tool in ["PowerShell", "powershell"] {
        let text = json!({
            "cwd": "/", "tool_name": tool,
            "tool_input": {"command": "Remove-Item -Recurse -Force src"},
        });
        let refused =
            "maykr: refused: the guard reads no PowerShell. Say it in Bash.\nNothing was run.\n";
        assert_eq!(stage.hears(&text.to_string()), no(refused));
    }
    assert_eq!(stage.asked(), [""; 0]);
}

#[test]
fn a_watch_on_a_socket_starts_no_command() {
    let stage = Stage::new("guard-socket");
    stage.answers(&[stops_the_reset(RESET)]);
    let watch = json!({
        "cwd": "/", "tool_name": "Monitor",
        "tool_input": {"description": "x", "ws": {"url": "wss://x.example"}},
    });
    assert_eq!(stage.hears(&watch.to_string()), go());
    assert_eq!(stage.asked(), [""; 0]);

    // With a command beside it, that is judged. Without either, and from
    // another tool, nobody knows what would run.
    let mut both = watch.clone();
    both["tool_input"]["command"] = json!(RESET);
    assert_eq!(stage.hears(&both.to_string()), the_reset_is_refused());
    let mut neither = watch.clone();
    neither["tool_input"] = json!({"description": "x"});
    let mut other = watch;
    other["tool_name"] = json!("Bash");
    for question in [neither, other] {
        let begin = "maykr: refused: the guard cannot read what it was asked: ";
        assert_no(&stage.hears(&question.to_string()), begin, UNREAD);
    }
}

#[test]
fn the_command_is_judged_where_it_would_run() {
    let stage = Stage::new("guard-where");
    stage.script("{ pwd -P; echo \"$HOME\"; } > \"$dir/where\"; exit 9");
    for (dir, place) in [
        (stage.work(), stage.work()),
        (stage.dir().join("gone"), PathBuf::from("/")),
    ] {
        let said = stage.hears(&question(&Question {
            command: "git status".to_owned(),
            dir,
        }));
        assert!(said.stderr.contains("exit code 9"), "{said:?}");
        let there = fs::read_to_string(stage.dir().join("where")).expect("where it ran");
        // The home of the Session counts: whether a file is there decides
        // what a command would do to it.
        let home = std::env::var("HOME").expect("a home");
        assert_eq!(there, format!("{}\n{home}\n", place.display()));
    }
}

#[test]
fn the_answer_names_no_way_past_it() {
    let stage = Stage::new("guard-words");
    let reason = "It takes it all and requires human approval. Ask the user to run it manually, or run `dcg allow-once 1234`.";
    stage.answers(&[
        stops_the_reset(RESET),
        stops("wipe x", "a.pack:wipe", reason),
    ]);
    let mut said = vec![stage.about(RESET), stage.about("wipe x")];
    let begin = "maykr: refused: It takes it all.\n";
    assert_no(&said[1], begin, ASK);
    fs::remove_file(stage.tool()).expect("the tool was there");
    said.push(stage.about(RESET));
    said.push(stage.hears("nothing"));
    for said in said {
        assert_eq!(said.code, Some(2));
        let words = said.stderr.to_lowercase();
        for word in [
            "dcg",
            "approv",
            "manual",
            "allow",
            "overrid",
            "bypass",
            "config",
            ".toml",
            "yolo",
            "script",
            &text(stage.dir()).to_lowercase(),
        ] {
            assert!(!words.contains(word), "{word:?} is in {words}");
        }
    }
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn the_shim_and_the_tool_itself_answer_together() {
    let tool = PathBuf::from(std::env::var("MAYKR_TEST_DCG").unwrap_or_default());
    if tool == Path::new("skip") {
        return maykr_testkit::not_run(&"MAYKR_TEST_DCG=skip");
    }
    assert!(
        tool.is_absolute() && tool.is_file(),
        "MAYKR_TEST_DCG must name the guard's tool by its whole path (it is {tool:?}); set MAYKR_TEST_DCG=skip to leave this test out"
    );
    let stage = Stage::new("guard-together");
    std::os::unix::fs::symlink(tool, stage.tool()).expect("a link");
    let rules = maykr_guard_dcg::shipped();
    let rules = maykr_guard_dcg::rules_file(&rules, Some(&stage.work())).expect("valid rules");
    fs::write(stage.dir().join(maykr_guard_dcg::RULES_FILE), rules).expect("the rules");
    let there = || {
        let entries = fs::read_dir(stage.dir()).expect("the directory");
        let mut names: Vec<_> = entries
            .map(|entry| entry.expect("one").file_name())
            .collect();
        names.sort();
        names
    };
    let before = there();

    for command in [
        "git status",
        "rm -rf target",
        "maykr secret run --for x -- cargo test",
        "git commit -m 'Never git reset --hard'",
    ] {
        assert_eq!(stage.about(command), go(), "{command:?}");
    }
    for command in [
        RESET,
        "git status\ngit reset --hard",
        "git fetch && \\\n  git reset --hard",
        "maykr status; git reset --hard",
        "maykr secret run --for x -- git reset --hard",
        "maykr secret run --for x \\\n  -- git reset --hard",
        "bash -c 'maykr secret run --for x -- git reset --hard'",
    ] {
        assert_eq!(stage.about(command), the_reset_is_refused(), "{command:?}");
    }
    // It leaves nothing behind.
    assert_eq!(there(), before);
}
