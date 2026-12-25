//! `maykr history`: who did what, by time. What it takes for a time and
//! for an actor, and what it prints.

use maykr_api::{Envelope, Response, Since, Transport, TransportError, Verb};
use maykr_cli::{Env, TOKEN_ENV};
use maykr_core::{Actor, SeatAddress};

use super::commands::verb;
use super::usage::{maykr, wrong};
use super::{BIN, T0, busy, empty, mission, parsed, sentinel, text};

/// The head of what a list of `shown` of `total` changes looks like.
fn head(shown: usize, total: u64) -> String {
    let fields = "at,project,seq,bead,actor,what,text";
    format!("count: {shown} of {total} total\nhistory[{shown}]{{{fields}}}:\n")
}

#[test]
fn a_time_is_a_span_or_a_moment_in_utc() {
    let since = |text: &str| match verb(&["history", "--since", text]) {
        Verb::History { since, .. } => since.expect("a time"),
        other => panic!("{other:?}"),
    };
    let spans = [
        ("0s", 0),
        ("45s", 45_000),
        ("30m", 1_800_000),
        ("2h", 7_200_000),
        ("7d", 604_800_000),
    ];
    for (text, millis) in spans {
        assert_eq!(since(text), Since::Span { millis }, "{text}");
    }
    // As the CLI prints a time: a look goes on where the last one ended.
    assert_eq!(since("2026-12-23T04:26:40Z"), Since::Moment { at: T0 });
}

#[test]
fn yesterday_is_a_wrong_time_and_the_daemon_is_not_asked() {
    let wrong_times = [
        "yesterday",
        "",
        "d",
        "7",
        "7w",
        "2 h",
        "-2h",
        "+2h",
        // A day alone, another zone, and times there are not.
        "2026-12-23",
        "2026-12-23T04:26:40+01:00",
        "2026-13-23T04:26:40Z",
        "2026-02-30T04:26:40Z",
        "2026-12-23T99:26:40Z",
        // The last character is longer than a byte.
        "é",
        "2é",
        // Too long for a number, and too long once it is milliseconds.
        "99999999999999999999d",
        "18446744073709551615d",
    ];
    for text in wrong_times {
        let said = wrong(&["history", "--since", text]);
        let ways = "--since is a span like 30m, 2h or 7d, or a time in UTC like \
                    2026-12-23T04:26:40Z, got ";
        assert!(said.contains(ways), "{text:?}: {said}");
    }
}

#[test]
fn who_is_an_actor_as_it_is_printed() {
    let seat = |seat: SeatAddress| Actor::Seat {
        seat,
        session: None,
    };
    let actors = [
        Actor::Slayer,
        Actor::Daemon,
        seat(parsed("uac@maykr")),
        seat(sentinel(&parsed("maykr-7"))),
    ];
    for actor in actors {
        let line = ["history", "--who", &actor.to_string()];
        let Verb::History { who, .. } = verb(&line) else {
            panic!("no history: {line:?}");
        };
        assert_eq!(who, Some(actor));
    }
    for text in ["", "Slayer", "uac", "maykr-7", "me"] {
        let said = wrong(&["history", "--who", text]);
        let ways = "--who is slayer, maykrd or a seat like uac@maykr, got ";
        assert!(said.contains(ways), "{text:?}: {said}");
    }
}

#[test]
fn a_question_and_its_answer_are_read_in_two_rows() {
    let b = busy();
    let (w, decision) = (&b.m.w, &b.decision);
    w.slayer(&["answer", decision, "--option", "left"]);
    let shown = w.toon(&w.slayer, &["history", "--bead", decision]);
    let changes = w.changes().into_iter();
    let own: Vec<_> = changes.filter(|c| c.bead.as_str() == decision).collect();
    assert!(
        shown.starts_with(&head(own.len(), own.len() as u64)),
        "{shown}"
    );
    let row = |nth: usize, actor: &str, rest: &str| {
        let seq = own[nth].seq;
        format!("\n  \"2026-12-23T04:26:41Z\",maykr,{seq},{decision},{actor},{rest}\n")
    };
    let seat = sentinel(&b.m.one).to_string();
    let asked = row(0, &seat, "created kind=decision,Left or right?");
    assert!(shown.contains(&asked), "{asked}{shown}");
    let answer = |c: &maykr_core::Change| format!("{:?}", c.what).contains("metadata.answer");
    let nth = own.iter().position(answer).expect("the answer");
    let answered = row(
        nth,
        "slayer",
        "field_set after=left field=metadata.answer,\"\"",
    );
    assert!(shown.contains(&answered), "{answered}{shown}");
}

#[test]
fn a_long_text_is_cut_and_whole_with_full_and_in_json() {
    let b = busy();
    let (w, decision) = (&b.m.w, b.decision.as_str());
    let long = "word ".repeat(200);
    // The words of a comment stand beside the change, an answer in it.
    let comment = ["comment", decision, &long];
    let answer = ["answer", decision, "--text", &long];
    for write in [&comment[..], &answer] {
        w.pass(60);
        w.slayer(write);
        let line = format!("history --bead {decision} --since 0s --limit 50");
        let words: Vec<&str> = line.split(' ').collect();
        let shown = w.toon(&w.slayer, &words);
        let cut = "... (truncated, 1000 chars total)";
        assert_eq!(shown.matches(cut).count(), 1, "{shown}");
        let hint = format!("\nhelp[1]: Run `maykr {line} --full` for the complete texts\n");
        assert!(shown.ends_with(&hint), "{shown}");

        let whole = w.toon(&w.slayer, &[&words[..], &["--full"]].concat());
        assert_eq!(whole.matches(long.trim_end()).count(), 1, "{whole}");
        assert!(!whole.contains("truncated"), "{whole}");
        assert!(!whole.contains("help["), "{whole}");
        // In JSON nothing is cut, asked for or not.
        let json = w.slayer(&words).to_string();
        assert_eq!(json.matches(&long).count(), 1, "{json}");
    }
}

#[test]
fn a_list_that_is_cut_names_the_command_for_all() {
    let m = mission();
    let w = &m.w;
    let top = m.mission.to_string();
    let line = ["history", "--bead", &top, "--who", "slayer", "--since"];
    let line = [&line[..], &["2026-12-23T04:26:40Z"]].concat();
    let project = ["--project", "maykr"];
    let all = w.slayer(&line);
    let total = all["total"].as_u64().expect("a total");
    assert!(total > 2, "{all}");

    // The newest, and the way to all of them with what was asked for.
    let few = [&line[..], &["--limit", "2", "--full"], &project].concat();
    let few = w.toon(&w.slayer, &few);
    assert!(few.starts_with(&head(2, total)), "{few}");
    let last = w.last_change().to_string();
    let newest = few.lines().nth(3).expect("a second row");
    assert!(newest.contains(&format!(",maykr,{last},")), "{few}");
    let (_, named) = few.split_once("Run `maykr ").expect("a next step");
    let (named, why) = named.split_once('`').expect("a whole command");
    assert_eq!(why, format!(" for all {total}\n"));
    let limit = total.to_string();
    let whole = [&line[..], &["--limit", &limit, "--full"]].concat();
    let whole = [&whole[..], &project].concat();
    assert_eq!(named, whole.join(" "));
    // It is a command that gives them, and with nothing left to name.
    let shown = w.toon(&w.slayer, &whole);
    assert!(shown.starts_with(&head(total as usize, total)), "{shown}");
    assert!(!shown.contains("help["), "{shown}");
    // Which is how all of it is taken away for a look elsewhere.
    let export = w.slayer(&whole);
    assert_eq!(export, all);
    let entries = export["entries"].as_array().expect("entries");
    assert_eq!(entries.len() as u64, total);
    assert_eq!(text(&entries[0]["project"]), "maykr");
}

#[test]
fn a_limit_of_zero_shows_none_and_still_says_how_many_there_are() {
    let m = mission();
    let w = &m.w;
    let total = w.changes().len();
    let shown = w.toon(&w.slayer, &["history", "--limit", "0"]);
    let all = format!("help[1]: Run `maykr history --limit {total}` for all {total}\n");
    assert_eq!(shown, format!("{}{all}", head(0, total as u64)));
}

#[test]
fn nothing_found_is_said_and_exits_0() {
    let none = "history: 0 changes match\n";
    let w = empty();
    assert_eq!(w.toon(&w.slayer, &["history"]), none);
    let m = mission();
    let w = &m.w;
    w.pass(60);
    let line = ["history", "--since", "59s"];
    assert_eq!(w.toon(&w.slayer, &line), none);
    let json = w.slayer(&line);
    assert_eq!(json["total"], 0);
    assert_eq!(json["entries"], serde_json::json!([]));
}

#[test]
fn a_look_back_nobody_answered_is_safe_to_ask_again() {
    /// A daemon that took the request and does not answer.
    struct Silent;
    impl Transport for Silent {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let waited = maykr_api::CLIENT_WAIT;
            Err(TransportError::NoAnswer { waited })
        }
    }
    let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
    let line = ["history", "--since", "2h"].map(str::to_owned);
    let out = maykr_cli::run(&line, &env, &mut Silent);
    assert_eq!(out.code, 1, "{}", out.stdout);
    // It changed nothing, so there is nothing to look at first.
    let safe = "The request changes nothing: it is safe to ask again";
    assert!(out.stdout.contains(safe), "{}", out.stdout);
    assert!(!out.stdout.contains("Run `maykr "), "{}", out.stdout);
}

#[test]
fn the_help_tells_history_from_changes() {
    let help = |command: &str| maykr(&[command, "--help"]).stdout;
    let (history, changes) = (help("history"), help("changes"));
    assert!(history.contains("`maykr changes`"), "{history}");
    assert!(changes.contains("`maykr history`"), "{changes}");
    // Which end of a long list a limit keeps is not the same.
    assert!(history.contains("The most to show, the newest"));
    assert!(changes.contains("The most to show, the oldest"));
}
