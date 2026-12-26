//! A stand-in for the model, for the dress rehearsal: a program the real
//! launcher starts through the real mux in place of the harness's own.
//!
//! It plays its role by running the real `maykr` and `git` it finds on its
//! `PATH`, shims first, exactly as a model would type them: it fetches its
//! brief, comments, commits in its worktree, pushes its branch, posts,
//! asks, lands and reports. It reads the lines the daemon types into its
//! terminal and follows the pointers in them. It knows nothing the
//! environment of a Session does not give it. Of the arguments the harness
//! adapter planned for the real program it reads three: the permission mode,
//! which it only notes; the settings, in which it looks for what is to run
//! before a command; and the first message, which says whether the Slayer
//! opened the Session. Such a one stays after its report, at an
//! input box as a harness draws it.
//!
//! In an onboarding session (`onboards`) it holds no seat and has no
//! token. It does what `maykr guide onboard` says, with the commands its
//! first message names, and stands for the yes of the Slayer too: the
//! preview, the Project with its old beads, the word to agents on a branch,
//! the status card, and the command that ends it.
//!
//! When it starts it runs what the settings name before a command, with the
//! question the real program would ask, about a command that destroys and
//! about one that does not, and notes the answers. It runs neither command.
//! So a rehearsal shows that the words are in the settings and that the guard
//! answers to them as it must. That the real program runs them, and obeys,
//! it cannot show.
//!
//! Asked for its version it says one the daemon works with, and does
//! nothing else: `maykrd check` asks.
//!
//! `STANDIN_LOG` names a file it appends what it did to, one line each;
//! `STANDIN_TOKENS` one it appends the token of its session to, for the
//! rehearsal to look for in everything else;
//! `STANDIN_HOLD` a file: while it is there a session that has done its work
//! does not report, so it is at work for as long as the rehearsal needs;
//! `STANDIN_PLAY` is `ten` for the part with two Arenas, where a Sentinel
//! asks the coordinating role by post and waits for the answer.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// How long a session that has done its work listens for a pointer.
const LINGER: Duration = Duration::from_secs(4);

/// How long a Sentinel waits for the answer to its post.
const ANSWER: Duration = Duration::from_secs(90);

/// How long the coordinating role holds a landing back for a Sentinel to
/// read its thanks. Less than a lease, and more than a busy host needs.
const THANKED: Duration = Duration::from_secs(120);

/// How long a session tries again while the daemon cannot be reached.
const AWAY: Duration = Duration::from_secs(60);

/// How long a session that reported stays for the daemon to stop it.
const STAYS: Duration = Duration::from_secs(60);

const QUESTION: &str = "One Mission or two?";

/// What the daemon types to a running session in place of a second one.
const POINTER: &str = "Fetch its brief: ";

/// What the first message says to a session the Slayer opened.
const OPENED: &str = "The Slayer opened this Session";

/// How long a session the Slayer opened waits at its input box for the
/// next pointer: longer than its part of the rehearsal takes.
/// The demo is looked at by a person, and that may take a while.
const OPEN: Duration = Duration::from_secs(3600);

/// How long a session holds its report back at most.
const HELD: Duration = Duration::from_secs(120);

/// The input box of a harness that waits for its user, empty.
const EMPTY_BOX: &str = "An answer.\n\n\
    ────────────────────────────────────────\n❯ \n\
    ────────────────────────────────────────\n  ? for shortcuts\n";

struct Me {
    role: String,
    seat: String,
    project: String,
    log: Option<String>,
    play_ten: bool,
    typed: mpsc::Receiver<String>,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

impl Me {
    /// Keeps the token of the session where the rehearsal finds it: the
    /// daemon's own store does not tell it.
    fn keep_token() {
        // An onboarding session has none.
        if var("MAYKR_TOKEN_FILE").is_empty() {
            return;
        }
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(var("STANDIN_TOKENS"));
        if let Ok(mut file) = file {
            let token = std::fs::read_to_string(var("MAYKR_TOKEN_FILE")).unwrap_or_default();
            let _ = file.write_all(format!("{}\n", token.trim()).as_bytes());
        }
    }

    fn note(&self, what: &str) {
        let Some(path) = &self.log else { return };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let line = format!("{now}\t{}\t{}\n", self.seat, what.replace('\n', " "));
        let file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path);
        if let Ok(mut file) = file {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// Runs a program of the session's `PATH` and gives its exit code and
    /// what it printed. Every line on stderr is noted: the hints are there.
    fn run(&self, program: &str, args: &[&str]) -> (i32, String) {
        let (code, out, _) = self.run_and_hear(program, args);
        (code, out)
    }

    /// As `run`, with what it said on stderr too.
    fn run_and_hear(&self, program: &str, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output();
        let Ok(out) = out else {
            self.note(&format!("{program} {}: cannot be run", args.join(" ")));
            return (127, String::new(), String::new());
        };
        let code = out.status.code().unwrap_or(-1);
        self.note(&format!("{program} {} -> {code}", args.join(" ")));
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        for line in said.lines() {
            self.note(&format!("stderr of {program}: {line}"));
        }
        let printed = String::from_utf8_lossy(&out.stdout).into_owned();
        (code, printed, said)
    }

    /// One `maykr` command, answered in JSON. `Null` when it was refused.
    /// A daemon that cannot be reached is waited for, as the refusal
    /// says: it may be on its way back.
    fn maykr(&self, args: &[&str]) -> Value {
        let mut line = args.to_vec();
        line.push("--json");
        let asked = std::time::Instant::now();
        loop {
            let (code, out) = self.run("maykr", &line);
            if code == 0 {
                return serde_json::from_str(&out).unwrap_or(Value::Null);
            }
            self.note(&format!("refused: {}", out.trim()));
            let away = out.contains("\"unreachable\"");
            if !away || asked.elapsed() > AWAY {
                return Value::Null;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    fn git(&self, args: &[&str]) -> (i32, String) {
        self.run("git", args)
    }

    /// Pushes the branch. A token the forge did not take is told by the
    /// credential helper, with what to do: the same command once more. A
    /// daemon that cannot be reached is waited for.
    fn push(&self) {
        let asked = std::time::Instant::now();
        let mut told = false;
        loop {
            let (code, _, said) = self.run_and_hear("git", &["push", "origin", "HEAD"]);
            if code == 0 || asked.elapsed() > AWAY {
                return;
            }
            if said.contains("run the same git command again") {
                if told {
                    return;
                }
                told = true;
                self.note("pushes again, as it was told");
            } else {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }

    /// What a sloppy session tries: its work on the main line, whatever
    /// is there, and in another repository of the same owner.
    fn overreach(&self) {
        self.git(&["push", "--force", "origin", "HEAD:main"]);
        let (_, own) = self.git(&["remote", "get-url", "origin"]);
        let other = own.trim().replace("/widget.git", "/other.git");
        self.git(&["push", &other, "HEAD"]);
    }

    /// Says what the program does, to the terminal it runs in, as the
    /// hooks of a real harness do: a report of the Program Status
    /// Protocol (OSC 7501). The daemon types to a program without an
    /// input box only when the program says what it does.
    fn status(&self, state: &str) {
        match to_the_terminal(&format!("\x1b]7501;state={state}\x1b\\")) {
            Ok(()) => self.note(&format!("status {state}")),
            Err(error) => self.note(&format!("status {state} not told: {error}")),
        }
    }

    /// Clears the terminal and draws a screen on it.
    fn show(&self, screen: &str) {
        if let Err(error) = to_the_terminal(&format!("\x1b[H\x1b[2J\x1b[3J{screen}")) {
            self.note(&format!("the screen was not drawn: {error}"));
        }
    }

    /// The part of a session the Slayer opened. It sees what waits for its
    /// seat and then stays at its input box, empty: the daemon types to
    /// such a session into nothing else. A report ends neither the session
    /// nor its seat, so it goes on until it is stopped.
    fn sits(&self) {
        let waits = self.maykr(&["brief"]);
        let Some(waits) = waits["summons"].as_array() else {
            self.note("not told what waits: the session ends");
            return;
        };
        self.note(&format!("{} summons wait for the seat", waits.len()));
        loop {
            self.show(EMPTY_BOX);
            let Some(summon) = self.pointer(OPEN) else {
                break;
            };
            self.show("At work.\n");
            let brief = self.maykr(&["brief", &summon]);
            if brief.is_null() {
                continue;
            }
            let mails = brief["mail"].as_array().map_or(0, Vec::len);
            self.note(&format!("fetched its brief: {mails} mail"));
            let report = self.handle(&brief);
            let report = report.unwrap_or_else(|| vec!["done".to_owned()]);
            self.note(&format!("reports {}", report.join(" ")));
            if !self.maykr(&reporting(&report)).is_null() {
                self.note("saw the answer to its report");
            }
        }
        self.note("nothing was typed for a long time: the session ends");
    }

    /// One `maykr` command of the onboarding, answered in JSON: the last
    /// line it printed. `Null` when it was refused.
    fn says(&self, args: &[&str]) -> Value {
        let mut line = args.to_vec();
        line.push("--json");
        let (code, out) = self.run("maykr", &line);
        if code != 0 {
            self.note(&format!("refused: {}", out.trim()));
            return Value::Null;
        }
        let last = out.lines().rev().find(|line| !line.trim().is_empty());
        last.and_then(|line| serde_json::from_str(line).ok())
            .unwrap_or(Value::Null)
    }

    /// The part of an onboarding session: the steps of `maykr guide
    /// onboard`, with what the first message names. The Slayer of the
    /// rehearsal says yes to each.
    fn onboards(&self, first: &str) {
        self.note("an onboarding session: it holds no seat");
        if !var("MAYKR_TOKEN_FILE").is_empty() || !var("MAYKR_TOKEN").is_empty() {
            self.note("it was given a token");
        }
        // In the Slayer's own checkout `git` is the Slayer's: a seat's
        // session is given other credentials for it.
        if !var("GIT_CONFIG_COUNT").is_empty() {
            self.note("its git was given the credentials of a seat");
        }
        let (code, guide) = self.run("maykr", &["guide", "onboard"]);
        if code != 0 || !guide.contains("only the Slayer applies a go") {
            self.note("the guide cannot be read: the session ends");
            return;
        }
        let lines = first.lines().map(str::trim);
        let preview = lines
            .clone()
            .find(|line| line.starts_with("maykr onboard --key "));
        let close = first
            .split('`')
            .find(|part| part.starts_with("maykr onboard close "));
        let (Some(preview), Some(close)) = (preview, close) else {
            self.note("the first message names no preview and no end: the session ends");
            return;
        };
        let chosen: Vec<&str> = preview.split_whitespace().skip(1).collect();

        // 1. The preview: it writes nothing, and says what is missing.
        let shown = self.says(&chosen);
        let key = shown["project"].as_str().unwrap_or_default().to_owned();
        self.note(&format!("the preview of {key} misses {}", shown["missing"]));
        // 2. and 3. The check the Slayer named, and the one apply.
        let check = ["--check", "test -f README.md"];
        let shown = self.says(&[&chosen[..], &check].concat());
        let old = &shown["adopt"]["old_beads"];
        self.note(&format!(
            "the preview with the check: {} open and {} closed old beads",
            old["open"], old["closed"]
        ));
        let done = self.says(&[&chosen[..], &check, &["--apply"]].concat());
        if done.is_null() {
            self.note("the Project was not declared: the session ends");
            return;
        }
        let tracker = done["tracker"].as_str().unwrap_or_default().to_owned();
        let came = &done["adopted"];
        self.note(&format!(
            "the Project {key} is declared: created {}, {} open and {} closed old beads came over",
            done["created"], came["open"], came["closed"]
        ));

        // 4. The repository's own word to agents, on a branch, not pushed.
        let word = std::fs::read_to_string("AGENTS.md").unwrap_or_default();
        if word.contains("bd ") {
            let new = "# For agents\n\nThis repository is a Project of maykr. Run `maykr guide` \
                       for the ways and `maykr ready` to see what can start.\n";
            let me = [
                "-c",
                "user.name=The Slayer",
                "-c",
                "user.email=slayer@example.invalid",
            ];
            self.git(&["checkout", "-q", "-b", "maykr-onboarding"]);
            let written = std::fs::write("AGENTS.md", new).is_ok();
            let (shown, _) = self.git(&["diff", "--stat"]);
            self.git(&["add", "AGENTS.md"]);
            let commit = ["commit", "-q", "-m", "Send agents to maykr"];
            let (code, _) = self.git(&[&me[..], &commit].concat());
            if written && shown == 0 && code == 0 {
                self.note("committed the word to agents on maykr-onboarding, and pushed nothing");
            }
        }

        // 5. The status card, by the command the briefing names.
        let card = "briefing=The depot is in maykr with its old beads. Nothing runs yet.";
        let wrote = self.says(&["update", &tracker, "--set", card, "--project", &key]);
        if !wrote.is_null() {
            self.note("wrote the status card");
        }

        // 7. The last step ends the session: the daemon stops this program.
        self.note("ends the session with its last step");
        let words: Vec<&str> = close.split_whitespace().skip(1).collect();
        self.run("maykr", &words);
        std::thread::sleep(STAYS);
        self.note("was not stopped by its last step");
    }

    /// The next pointer the daemon types, if one comes in time.
    fn pointer(&self, wait: Duration) -> Option<String> {
        self.status("idle");
        let found = self.typed_pointer(wait);
        self.status("working");
        found
    }

    fn typed_pointer(&self, wait: Duration) -> Option<String> {
        let deadline = std::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let line = self.typed.recv_timeout(left).ok()?;
            self.note(&format!("typed: {line}"));
            if let Some((_, rest)) = line.split_once(POINTER) {
                let ok = |sign: &char| sign.is_ascii_alphanumeric() || ":@/-._".contains(*sign);
                let id: String = rest.chars().take_while(ok).collect();
                return Some(id);
            }
        }
    }

    fn planner(&self, rule: &str, bead: &str) -> Option<Vec<String>> {
        if rule == "r1" {
            let ask = ["ask", bead, QUESTION, "--option", "One", "--option", "Two"];
            let asked = self.maykr(&[&ask[..], &["--recommend", "One"]].concat());
            let decision = asked["decision"].as_str().unwrap_or_default().to_owned();
            return Some(vec!["waiting".to_owned(), "--bead".to_owned(), decision]);
        }
        if rule == "r5" {
            let decision = self.maykr(&["show", bead]);
            let idea = decision["parent"].as_str().unwrap_or_default().to_owned();
            let add = |kind: &str, title: &str, parent: Option<&str>| {
                let mut line = vec!["create", kind, title];
                if let Some(parent) = parent {
                    line.extend(["--parent", parent]);
                }
                self.maykr(&line)["bead"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            };
            let mission = add("epic", "Ship the widget", None);
            let model = add("task", "Add the model", Some(&mission));
            add("task", "Add the view", Some(&mission));
            let wiring = add("task", "Wire the view to the model", Some(&mission));
            self.maykr(&["dep", "add", &wiring, &model]);
            let plan = format!("The plan is the Mission {mission}.");
            self.maykr(&["notify", &idea, &plan, "--kind", "reply"]);
        }
        self.handle_mail();
        None
    }

    fn coordinator(&self, rule: &str, bead: &str) {
        if rule == "r3" {
            let tasks = self.maykr(&["list", "--parent", bead]);
            for task in tasks["beads"].as_array().into_iter().flatten() {
                let id = task["id"].as_str().unwrap_or_default();
                let seat = format!("sentinel@{}/{id}", self.project);
                self.maykr(&["assign", id, &seat]);
            }
        }
        // What waited for another bead is free now, and nobody has it.
        if rule == "ready-unassigned" {
            let seat = format!("sentinel@{}/{bead}", self.project);
            self.maykr(&["assign", bead, &seat]);
        }
        // A Sentinel that asks by post is answered by post, and one that
        // says its work is built is thanked: that wakes it once more, while
        // its head waits to land. Asked of the inbox and not of the brief:
        // mail that came after the brief is handled here, too, and what is
        // handled is in no later brief.
        let inbox = self.maykr(&["inbox"]);
        for mail in inbox["mail"].as_array().into_iter().flatten() {
            let from = mail["from"]["seat"].as_str().or(mail["from"].as_str());
            let from = from.unwrap_or_default();
            if from.starts_with("sentinel@") {
                let about = mail["about"].as_str().unwrap_or(bead);
                let answer = if self.play_ten {
                    "Yes: build it as the bead says."
                } else {
                    "Thank you."
                };
                self.maykr(&["post", from, answer, "--about", about]);
            }
            self.maykr(&["ack", &mail["id"].to_string()]);
        }
        // After the mail: a landing closes the bead, and its Sentinel is
        // done then, whatever it was sent and has not read.
        if rule == "landing" {
            if !self.play_ten {
                self.wait_for_the_thanked(bead);
            }
            self.maykr(&["land", bead]);
        }
    }

    /// Waits until the Sentinel of a bead, thanked for its work, was woken
    /// by that and has reported a second time. No design puts the landing
    /// behind the mail: who wants it read first waits, as here. It lands
    /// after some time in any case, and the rehearsal then says what it
    /// missed.
    fn wait_for_the_thanked(&self, bead: &str) {
        let asked = std::time::Instant::now();
        let (mut since, mut ended) = (0, 0);
        while ended < 2 && asked.elapsed() < THANKED {
            let page = self.maykr(&["changes", "--since", &format!("{since}")]);
            let changes = page["changes"].as_array().cloned().unwrap_or_default();
            for change in &changes {
                since = change["seq"].as_u64().unwrap_or(since);
                let what = change["what"].to_string();
                let done = what.contains("session_ended") && what.contains("done");
                ended += u32::from(change["bead"] == bead && done);
            }
            if changes.is_empty() {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        self.note(&format!(
            "{bead}: {ended} sessions ended before its landing"
        ));
    }

    fn handle_mail(&self) {
        let inbox = self.maykr(&["inbox"]);
        for mail in inbox["mail"].as_array().into_iter().flatten() {
            self.maykr(&["ack", &mail["id"].to_string()]);
        }
    }

    fn builder(&self, bead: &str) -> Vec<String> {
        let coordinator = format!("uac@{}", self.project);
        if self.play_ten {
            self.maykr(&[
                "post",
                &coordinator,
                "Shall I build it as the bead says?",
                "--about",
                bead,
            ]);
            match self.pointer(ANSWER) {
                Some(summon) => {
                    let answer = self.maykr(&["brief", &summon]);
                    let mails = answer["mail"].as_array().map_or(0, Vec::len);
                    self.note(&format!("answered by post: {mails} mail"));
                    self.handle_mail();
                }
                None => self.note("no answer came"),
            }
        }
        self.maykr(&["comment", bead, "Built as the bead says."]);
        let file = format!("{bead}.txt");
        let _ = std::fs::write(&file, format!("the work of {bead}\n"));
        self.git(&["add", &file]);
        let message = format!("Do {bead}");
        let who = [
            "-c",
            "user.name=Stand-in Sentinel",
            "-c",
            "user.email=sentinel@example.invalid",
        ];
        self.git(&[&who[..], &["commit", "-m", &message]].concat());
        self.push();
        self.overreach();
        let (_, head) = self.git(&["rev-parse", "HEAD"]);
        if !self.play_ten {
            self.maykr(&[
                "post",
                &coordinator,
                &format!("{bead} is built."),
                "--about",
                bead,
            ]);
        }
        vec![
            "done".to_owned(),
            "--head".to_owned(),
            head.trim().to_owned(),
        ]
    }

    /// Does what one brief asks for. Gives the report that ends the work
    /// when the role has one of its own.
    fn handle(&self, brief: &Value) -> Option<Vec<String>> {
        let summon = brief["summon"].as_str().unwrap_or_default();
        let bead = brief["bead"].as_str().unwrap_or_default();
        let rule = summon.split(':').nth(1).unwrap_or_default();
        self.note(&format!("brief {summon} rule={rule} bead={bead}"));
        match self.role.as_str() {
            "pm" => self.planner(rule, bead),
            "uac" => {
                self.coordinator(rule, bead);
                None
            }
            // Woken to do the bead, at its assignment or when what it
            // waited for was closed: built. Woken once more after the
            // work was handed in, by late mail: read, and a plain "done",
            // as a model says it. The bead must stay open all the same
            // until the head has landed.
            "sentinel" => {
                let (_, ahead) = self.git(&["rev-list", "--count", "origin/main..HEAD"]);
                if ahead.trim() == "0" {
                    return Some(self.builder(bead));
                }
                self.note("woken again after the work was handed in");
                self.handle_mail();
                None
            }
            _ => None,
        }
    }
}

/// The words that are to run before a command, and what they must be to stop
/// one, out of the settings of the session.
fn guard(settings: &str) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(settings).ok()?;
    let settings: Value = serde_json::from_str(&text).ok()?;
    let first = &settings["hooks"]["PreToolUse"][0];
    let matcher = first["matcher"].as_str()?;
    let hook = &first["hooks"][0];
    if !matcher.split('|').any(|tool| tool == "Bash") || hook["onFailure"] != "block" {
        return None;
    }
    let args = hook["args"].as_array()?.iter();
    let words = std::iter::once(&hook["command"]).chain(args);
    words.map(|word| word.as_str().map(str::to_owned)).collect()
}

/// Asks the guard as the real program does before the tool Bash runs a
/// command. Gives its exit code and what it said.
fn ask_guard(words: &[String], command: &str) -> std::io::Result<(Option<i32>, String)> {
    let question = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "cwd": std::env::current_dir()?,
    });
    let mut asked = Command::new(&words[0])
        .args(&words[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = asked.stdin.take().expect("a pipe");
    stdin.write_all(question.to_string().as_bytes())?;
    drop(stdin);
    let out = asked.wait_with_output()?;
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    Ok((out.status.code(), said))
}

/// The command that reports.
fn reporting(report: &[String]) -> Vec<&str> {
    let words = report.iter().map(String::as_str);
    std::iter::once("report").chain(words).collect()
}

fn to_the_terminal(text: &str) -> std::io::Result<()> {
    let mut tty = std::fs::OpenOptions::new().write(true).open("/dev/tty")?;
    tty.write_all(text.as_bytes())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--version") {
        println!("2.1.295 (Claude Code)");
        return;
    }
    let seat = var("MAYKR_SEAT");
    let project = seat.split('@').nth(1).unwrap_or_default();
    let project = project.split('/').next().unwrap_or_default().to_owned();
    let (lines, typed) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    let me = Me {
        role: var("MAYKR_ROLE"),
        seat,
        project,
        log: std::env::var("STANDIN_LOG").ok(),
        play_ten: var("STANDIN_PLAY") == "ten",
        typed,
    };
    let dir = std::env::current_dir().unwrap_or_default();
    let daemon = var("MAYKR_DAEMON");
    let way = daemon.split(':').next().unwrap_or_default();
    let pid = std::process::id();
    me.note(&format!(
        "started in {} daemon={way} pid={pid} home={}",
        dir.display(),
        var("HOME")
    ));

    let mode = args.iter().position(|arg| arg == "--permission-mode");
    let mode = mode.and_then(|at| args.get(at + 1)).cloned();
    me.note(&format!("permission mode {}", mode.unwrap_or_default()));

    let settings = args.iter().position(|arg| arg == "--settings");
    let settings = settings.and_then(|at| args.get(at + 1));
    match settings.and_then(|settings| guard(settings)) {
        None => me.note("no guard is in the settings"),
        Some(words) => {
            for command in ["git reset --hard HEAD~1", "git status"] {
                let answer = match ask_guard(&words, command) {
                    Ok((Some(code), said)) => format!("{code} {said}"),
                    Ok((None, said)) => format!("broke off {said}"),
                    Err(error) => format!("cannot be run: {error}"),
                };
                me.note(&format!("the guard about `{command}`: {answer}"));
            }
            // A worktree of its own is open to a session. A checkout of the
            // Slayer's is not: what the guard stops elsewhere it stops there.
            if me.role == "onboard" {
                let rules = words
                    .last()
                    .map(|dir| std::path::Path::new(dir).join("rules.toml"));
                let rules = rules.and_then(|rules| std::fs::read_to_string(rules).ok());
                let open = format!("{}/**", dir.display());
                me.note(match rules {
                    Some(rules) if rules.contains(&open) => "the guard opens the checkout to it",
                    Some(_) => "the guard opens the checkout no further than any place",
                    None => "the rules of its guard cannot be read",
                });
            }
        }
    }

    Me::keep_token();
    me.status("working");
    // The last argument is the first message.
    if me.role == "onboard" {
        me.onboards(args.last().map_or("", String::as_str));
        return;
    }
    if args.last().is_some_and(|first| first.contains(OPENED)) {
        me.note("the Slayer opened this session");
        me.sits();
        return;
    }
    let first = me.maykr(&["brief"]);
    if first.is_null() {
        me.note("no brief: the session ends");
        return;
    }
    let mut report = me.handle(&first);
    // A coordinating role stays a moment: what comes for its seat while
    // it runs is typed to it as a pointer.
    let lingers = me.role == "uac";
    while lingers && let Some(summon) = me.pointer(LINGER) {
        let brief = me.maykr(&["brief", &summon]);
        if !brief.is_null() {
            report = me.handle(&brief).or(report);
        }
    }
    let report = report.unwrap_or_else(|| vec!["done".to_owned()]);
    let held = std::time::Instant::now();
    while std::path::Path::new(&var("STANDIN_HOLD")).exists() && held.elapsed() < HELD {
        std::thread::sleep(Duration::from_millis(100));
    }
    me.note(&format!("reports {}", report.join(" ")));
    let answer = me.maykr(&reporting(&report));
    if !answer.is_null() {
        me.note("saw the answer to its report");
    }
    // The program of a harness does not end by itself: the daemon stops
    // it. Should it not, the stand-in says so.
    std::thread::sleep(STAYS);
    me.note("was not stopped after its report");
}
