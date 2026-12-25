//! The status line as the harness gets it: the program itself, with the
//! harness's JSON on its input and an environment made here.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Stdio};

use maykr_core::env::{BEAD, BRIEF, DAEMON, ROLE, SEAT, TOKEN, TOKEN_FILE};
use maykr_git_lab::{Lab, Scratch};
use maykr_statusline::{line, resolve_git_branch};
use serde_json::{Value, json};
use unicode_width::UnicodeWidthStr;

/// The program, with nothing of this host in its environment.
fn program() -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_maykr-statusline"));
    program.env_clear();
    program
}

/// What the program prints for `said` on its input. It must be one line,
/// with nothing beside it, and the program must end well.
fn run<V: AsRef<OsStr>>(said: &[u8], env: &[(&str, V)]) -> String {
    let mut child = program()
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    // It may have read enough before it has read everything.
    let _ = child.stdin.take().expect("its input").write_all(said);
    let output = child.wait_with_output().expect("the program ends");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("text");
    let shown = text.strip_suffix('\n').expect("a whole line");
    // To some readers a separator of lines or of paragraphs ends one too.
    let ends = ['\n', '\r', '\u{2028}', '\u{2029}'];
    assert!(!shown.contains(ends), "one line: {shown:?}");
    shown.to_owned()
}

/// The line as a person reads it: without its colours. They must be the
/// terminal's own, and nothing else may steer the terminal.
fn plain(line: &str) -> String {
    let mut parts = line.split("\x1b[");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (look, rest) = part.split_once('m').expect("a colour");
        for number in look.split(';') {
            let own = ["0", "1", "2", "31", "32", "33", "34", "35", "36"];
            assert!(own.contains(&number), "no colour of the terminal: {line:?}");
        }
        text.push_str(rest);
    }
    assert!(!text.contains(char::is_control), "{line:?}");
    text
}

/// A text as a terminal is told to show it with a look. No text, no look.
fn coloured(look: &str, text: &str) -> String {
    match text {
        "" => String::new(),
        text => format!("\x1b[{look}m{text}\x1b[0m"),
    }
}

/// A directory in a repository that has `head` in its `HEAD`.
struct Repository(Scratch);

impl Repository {
    fn new(head: &str) -> Self {
        let scratch = Scratch::new("statusline");
        fs::create_dir_all(scratch.path().join(".git")).expect("a repository");
        fs::write(scratch.path().join(".git/HEAD"), head).expect("a HEAD");
        Self(scratch)
    }

    /// What the harness says of a conversation in it: the sample of its
    /// page, with a window of its own for the compaction, of 400k.
    fn said(&self) -> Value {
        json!({
            "cwd": self.0.path(),
            "session_id": "a-conversation",
            "transcript_path": "/home/slayer/a-conversation.jsonl",
            "model": { "id": "claude-opus-4-6", "display_name": "Opus 4.6" },
            "workspace": { "current_dir": self.0.path(), "project_dir": "/" },
            "version": "2.1.347",
            "effort": { "level": "high" },
            "context_window": {
                "total_input_tokens": 284_000,
                "total_output_tokens": 1_200,
                "context_window_size": 1_000_000,
                "used_percentage": 71,
                "remaining_percentage": 29,
            },
        })
    }
}

fn repository() -> Repository {
    Repository::new("ref: refs/heads/feat-api\n")
}

const NOTHING: [(&str, &str); 0] = [];

const SESSION: [(&str, &str); 2] = [(ROLE, "sentinel"), (BEAD, "maykr-12")];

#[test]
fn the_line_names_model_effort_context_and_branch() {
    let shown = run(repository().said().to_string().as_bytes(), &NOTHING);
    assert_eq!(plain(&shown), "opus-4.6 high · ━━━━━╸── 71%/1M · feat-api");
}

#[test]
fn a_model_is_named_in_short_however_its_id_is_written() {
    for (id, name) in [
        ("claude-sonnet-4-6", "sonnet-4.6"),
        ("claude-opus-4-6-20260301", "opus-4.6"),
        ("claude-opus-4-6@20260301", "opus-4.6"),
        ("claude-opus-5-6[1m]", "opus-5.6"),
        ("claude-fable-5", "fable-5"),
        ("maker/claude-fable-5-2", "fable-5.2"),
        ("fable-5.2", "fable-5.2"),
        ("glm-5.3", "glm-5.3"),
        // Numbers that are no version.
        ("a-model-5-2026", "a-model-5-2026"),
        ("a-model-of-20", "a-model-of-20"),
    ] {
        let said = json!({ "model": { "id": id } }).to_string();
        assert_eq!(plain(&line(said.as_bytes(), |_| None)), name, "{id}");
    }
}

#[test]
fn what_the_harness_does_not_say_is_left_out() {
    let repo = repository();
    for (gone, shown) in [
        ("/model", "high · ━━━━━╸── 71%/1M · feat-api"),
        ("/effort", "opus-4.6 · ━━━━━╸── 71%/1M · feat-api"),
        // As it is before the first answer.
        (
            "/context_window/used_percentage",
            "opus-4.6 high · feat-api",
        ),
        (
            "/context_window/context_window_size",
            "opus-4.6 high · ━━━━━╸── 71% · feat-api",
        ),
        ("/workspace", "opus-4.6 high · ━━━━━╸── 71%/1M"),
    ] {
        let mut said = repo.said();
        *said.pointer_mut(gone).expect("it is there") = Value::Null;
        let without = line(said.to_string().as_bytes(), |_| None);
        assert_eq!(plain(&without), shown, "without {gone}");
    }
}

#[test]
fn the_effort_and_the_size_of_the_window_are_written_short() {
    let shown = |level: &str, size: u64| {
        let said = json!({
            "effort": { "level": level },
            "context_window": { "used_percentage": 12.6, "context_window_size": size },
        });
        plain(&line(said.to_string().as_bytes(), |_| None))
    };
    assert_eq!(shown("low", 200_000), "low · ━─────── 13%/200k");
    assert_eq!(shown("medium", 128_000), "med · ━─────── 13%/128k");
    assert_eq!(shown("xhigh", 1_500_000), "xhigh · ━─────── 13%/1.5M");
    assert_eq!(shown("max", 1_048_576), "max · ━─────── 13%/1M");
}

#[test]
fn the_bar_changes_its_colour_as_the_conversation_fills_up() {
    for (percent, look, bar, rest) in [
        (0, "32", "", "────────"),
        (4, "32", "╸", "───────"),
        (59, "32", "━━━━╸", "───"),
        (60, "33", "━━━━━", "───"),
        (79, "33", "━━━━━━╸", "─"),
        (80, "1;31", "━━━━━━╸", "─"),
        (100, "1;31", "━━━━━━━━", ""),
    ] {
        let said = json!({ "context_window": { "used_percentage": percent } });
        let expected = format!(
            "{}{} {}",
            coloured(look, bar),
            coloured("2", rest),
            coloured(look, &format!("{percent}%"))
        );
        let shown = line(said.to_string().as_bytes(), |_| None);
        assert_eq!(shown, expected, "{percent}");
    }
}

#[test]
fn the_parts_of_the_line_are_told_apart_by_their_looks() {
    // The model is bold, the branch magenta, the bead cyan, and what only
    // stands between the parts is dim.
    let expected = [
        coloured("1", "opus-4.6"),
        " ".to_owned(),
        coloured("33", "high"),
        coloured("2", " · "),
        coloured("33", "━━━━━╸"),
        coloured("2", "──"),
        " ".to_owned(),
        coloured("33", "71%"),
        coloured("2", "/1M · "),
        coloured("35", "feat-api"),
        coloured("2", " · "),
        "sentinel ".to_owned(),
        coloured("36", "maykr-12"),
    ];
    let shown = run(repository().said().to_string().as_bytes(), &SESSION);
    assert_eq!(shown, expected.concat());

    // The harder a model is asked to think, the more the effort stands out.
    for (level, look, short) in [
        ("low", "2", "low"),
        ("medium", "36", "med"),
        ("high", "33", "high"),
        ("xhigh", "1;35", "xhigh"),
        ("max", "1;35", "max"),
    ] {
        let said = json!({ "effort": { "level": level } }).to_string();
        let shown = run(said.as_bytes(), &NOTHING);
        assert_eq!(shown, coloured(look, short), "{level}");
    }

    // The mark of a line that was cut is no part of its last text.
    let said = json!({ "model": { "id": "claude-opus-4-6" } }).to_string();
    let shown = run(said.as_bytes(), &[("COLUMNS", "9")]);
    assert_eq!(shown, coloured("1", "opus") + &coloured("2", "…"));
}

#[test]
fn in_a_session_the_line_names_its_role_and_its_bead() {
    // The rest of what the daemon sets, the way to the token too, is in
    // no line and in no error.
    let mut env = SESSION.to_vec();
    env.extend([
        (SEAT, "MARK-1"),
        (BRIEF, "MARK-2"),
        (DAEMON, "MARK-3"),
        (TOKEN_FILE, "MARK-4"),
        (TOKEN, "MARK-5"),
    ]);
    let shown = run(repository().said().to_string().as_bytes(), &env);
    assert_eq!(
        plain(&shown),
        "opus-4.6 high · ━━━━━╸── 71%/1M · feat-api · sentinel maykr-12"
    );
    assert_eq!(plain(&run(b"no JSON", &env)), "sentinel maykr-12");
    assert_eq!(plain(&run(b"{}", &env[..1])), "sentinel");
}

#[test]
fn whatever_comes_in_one_line_comes_out_and_the_program_ends_well() {
    assert_eq!(run(b"", &NOTHING), "");
    // Nothing that can be used: what the environment says is still there.
    let deep = vec![b'['; 100_000];
    // More than any harness says is not read to its end.
    let mut endless = vec![b' '; 1 << 20];
    endless.extend(br#"{"model": {"id": "claude-opus-4-6"}}"#);
    let inputs: [&[u8]; 12] = [
        b"",
        b"\n",
        b"null",
        b"[]",
        b"{}",
        b"{\"model\": ",
        b"\xff\xfe\x00",
        &deep,
        &endless,
        br#"{"model": "opus", "effort": 3, "workspace": [], "context_window": "full"}"#,
        br#"{"model": {"id": 7}, "context_window": {"used_percentage": "71"}}"#,
        br#"{"model": {"id": ""}, "effort": {"level": ""}, "workspace": {"current_dir": ""}}"#,
    ];
    for said in inputs {
        assert_eq!(plain(&run(said, &SESSION)), "sentinel maykr-12");
    }

    // Numbers no harness says.
    for (percent, size, shown) in [
        (json!(-5), json!(-1), "──────── 0%"),
        (json!(1e300), json!(0), "━━━━━━━━ 100%/0k"),
        (json!(12), json!("1M"), "━─────── 12%"),
    ] {
        let said = json!({
            "context_window": { "used_percentage": percent, "context_window_size": size },
        });
        assert_eq!(plain(&run(said.to_string().as_bytes(), &NOTHING)), shown);
    }

    // Texts that would end the line, or steer the terminal.
    let repo = Repository::new("ref: refs/heads/feat\x07-\u{202e}a\u{2028}pi\u{9b}\n");
    let mut said = repo.said();
    said["model"]["id"] = json!("claude-op\nus\r\x1b-4-6");
    said["effort"]["level"] = json!("hi\u{85}g\u{2029}h\t");
    let env = [(ROLE, "sen\ntinel"), (BEAD, "\x1b]0;maykr-12\x07")];
    assert_eq!(
        plain(&run(said.to_string().as_bytes(), &env)),
        "opus-4.6 high · ━━━━━╸── 71%/1M · feat-api · sentinel ]0;maykr-12"
    );
    let no_text = [(ROLE, OsStr::from_bytes(b"sen\xfftinel"))];
    assert_eq!(run(b"{}", &no_text), "");

    // Nobody reads the line.
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let mut unread = program();
    unread.envs(SESSION).stdin(Stdio::null()).stdout(writer);
    let output = unread.stderr(Stdio::piped()).output().expect("it runs");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn a_megabyte_of_what_the_harness_says_is_read_to_its_end() {
    // The whole sample of its page has some thousand bytes.
    let said = br#"{"model": {"id": "claude-opus-4-6"}}"#;
    let mut long = vec![b' '; (1 << 20) - said.len()];
    long.extend(said);
    assert_eq!(plain(&run(&long, &NOTHING)), "opus-4.6");
}

#[test]
fn the_line_leaves_four_columns_free() {
    let repo = repository();
    let said = repo.said().to_string();
    let mut env = SESSION.to_vec();
    env.push(("COLUMNS", "40"));
    assert_eq!(
        plain(&run(said.as_bytes(), &env)),
        "opus-4.6 high · ━━━━━╸── 71%/1M · f…"
    );

    // A character may take two columns.
    let repo = Repository::new("ref: refs/heads/枝-feat-枝枝\n");
    let said = repo.said().to_string();
    let shown = |columns: Option<usize>| {
        plain(&line(said.as_bytes(), |name| match name {
            ROLE => Some("sentinel".to_owned()),
            BEAD => Some("maykr-12".to_owned()),
            "COLUMNS" => Some(columns?.to_string()),
            _ => None,
        }))
    };
    let whole = shown(None);
    for columns in 1..whole.width() + 8 {
        let (shown, room) = (shown(Some(columns)), columns.saturating_sub(4));
        if whole.width() <= room {
            assert_eq!(shown, whole, "{columns}");
            continue;
        }
        assert!(shown.width() <= room, "{columns}: {shown}");
        // All that fits, and a mark that something is gone.
        assert!(shown.width() + 1 >= room, "{columns}: {shown}");
        if room > 0 {
            let front = shown.strip_suffix('…').expect("a mark");
            assert!(whole.starts_with(front), "{columns}: {shown}");
        }
    }
}

#[test]
fn without_a_width_the_whole_line_comes_out_for_the_harness_to_cut() {
    let branch = "a-long-name-".repeat(50);
    let repo = Repository::new(&format!("ref: refs/heads/{branch}\n"));
    let said = repo.said().to_string();
    let whole = format!("opus-4.6 high · ━━━━━╸── 71%/1M · {branch} · sentinel maykr-12");
    let mut env = SESSION.to_vec();
    assert_eq!(plain(&run(said.as_bytes(), &env)), whole);
    // A terminal without a size has none either.
    for columns in ["", "0", "-80", "wide"] {
        env.push(("COLUMNS", columns));
        assert_eq!(plain(&run(said.as_bytes(), &env)), whole, "{columns:?}");
    }
}

/// The test of the branch reader of vega 1.0, as it is.
#[test]
fn resolves_git_head_for_regular_repo_worktree_and_detached_sha() {
    let dir = Scratch::new("head");
    let repo = dir.path().join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(
        repo.join(".git/HEAD"),
        "ref: refs/heads/vega-m7q6m-statusline\n",
    )
    .unwrap();
    let nested = repo.join("src/deep");
    fs::create_dir_all(&nested).unwrap();
    assert_eq!(
        resolve_git_branch(&nested).as_deref(),
        Some("vega-m7q6m-statusline")
    );

    // Worktree with relative gitdir pointer.
    let common_wt = dir.path().join("repo/.git/worktrees/wt1");
    fs::create_dir_all(&common_wt).unwrap();
    fs::write(common_wt.join("HEAD"), "ref: refs/heads/feat/wt\n").unwrap();
    let wt = dir.path().join("wt1");
    fs::create_dir_all(&wt).unwrap();
    fs::write(wt.join(".git"), "gitdir: ../repo/.git/worktrees/wt1\n").unwrap();
    assert_eq!(resolve_git_branch(&wt).as_deref(), Some("feat/wt"));

    // Detached HEAD -> 7-char SHA.
    fs::write(
        common_wt.join("HEAD"),
        "827b9c0b1234567890abcdef1234567890abcdef\n",
    )
    .unwrap();
    assert_eq!(resolve_git_branch(&wt).as_deref(), Some("827b9c0"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_branch_of_a_seat_is_read_in_the_worktree_git_made_for_it() {
    let lab = Lab::new("statusline");
    let seat = lab.dir("seat");
    let (branch, path) = ("maykr/sentinel/maykr-12", seat.to_str().unwrap());
    lab.git(&lab.remote(), &["worktree", "add", "-b", branch, path]);
    assert_eq!(resolve_git_branch(&seat).as_deref(), Some(branch));

    lab.git(&seat, &["checkout", "--detach"]);
    let commit = lab.git(&seat, &["rev-parse", "HEAD"]);
    assert_eq!(resolve_git_branch(&seat).as_deref(), Some(&commit[..7]));
}

#[test]
fn a_repository_that_names_no_branch_has_none() {
    let branch = |head: &str| resolve_git_branch(Repository::new(head).0.path());
    assert_eq!(branch(""), None);
    assert_eq!(branch("\n"), None);
    assert_eq!(branch("ref: refs/heads/\n"), None);
    // What git writes there when it keeps its refs in tables (`reftable`).
    assert_eq!(branch("ref: refs/heads/.invalid\n"), None);
    // Not what git writes, and no reason to fall over.
    assert_eq!(branch("ééééééééé").as_deref(), Some("ééééééé"));

    // A worktree whose clone is gone, and a file that says nothing.
    let dir = Scratch::new("gone");
    let pointer = dir.path().join(".git");
    for text in ["gitdir: /nowhere/at/all\n", "", "gitdir:"] {
        fs::write(&pointer, text).unwrap();
        assert_eq!(resolve_git_branch(dir.path()), None, "{text:?}");
    }
}
