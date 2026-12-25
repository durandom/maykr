//! What the CLI prints: TOON with few fields, counts, cut texts with a
//! way to the whole, an answer for "nothing", errors a reader can act on,
//! and the next command that makes sense.

use maykr_api::{Envelope, Response, Transport, TransportError, Verb};
use maykr_cli::again::{After, after};
use maykr_cli::{DESCRIPTION, Env, TOKEN_ENV};
use serde_json::Value;

use super::{BIN, busy, empty, mission, nobody, project, sentinel, text};

#[test]
fn without_a_command_the_cli_says_what_it_is_and_who_you_are_to_the_daemon() {
    let b = busy();
    let w = &b.m.w;
    let home = w.toon(&w.slayer, &[]);
    let head = format!("bin: {BIN}\ndescription: \"{DESCRIPTION}\"\nyou: slayer\n");
    assert!(home.starts_with(&head), "{home}");
    assert!(home.contains("\nprojects[1]: maykr\n"), "{home}");
    // A count that saves the next call, and the call it leads to.
    assert!(home.contains("\ninbox: 2 waiting\n"), "{home}");
    assert!(
        home.contains("Run `maykr inbox` to see what waits for you"),
        "{home}"
    );
    assert!(
        home.contains("Run `maykr --help` for every command"),
        "{home}"
    );

    let home = w.toon(&b.session, &[]);
    let seat = sentinel(&b.m.one);
    assert!(home.contains(&format!("\nyou: {seat}\n")), "{home}");
    assert!(home.contains("\nmail: 1 not handled\n"), "{home}");
    assert!(home.contains("Run `maykr brief`"), "{home}");
    assert!(
        home.contains("Run `maykr inbox` to read the mail"),
        "{home}"
    );
    // Nothing waits: no pointer to an empty list.
    let m = mission();
    let home = m.w.toon(&m.w.slayer, &[]);
    assert!(home.contains("\ninbox: 0 waiting\n"), "{home}");
    assert!(!home.contains("maykr inbox"), "{home}");
}

#[test]
fn without_a_token_the_home_view_still_says_what_answers_and_how_to_get_in() {
    let w = nobody();
    let out = w.run(None, &[]);
    assert_eq!(out.code, 1);
    let head = format!("bin: {BIN}\ndescription: \"{DESCRIPTION}\"\nerror: ");
    assert!(out.stdout.starts_with(&head), "{}", out.stdout);
    assert!(out.stdout.contains("\ncode: no_token\n"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("Run `maykr login` to prove to be the Slayer"),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("MAYKR_TOKEN"), "{}", out.stdout);
}

#[test]
fn the_two_steps_of_the_login_lead_from_one_to_the_other() {
    let w = nobody();
    let out = w.run(None, &["login"]);
    assert_eq!(out.code, 0);
    let challenge = out
        .stdout
        .lines()
        .next()
        .unwrap()
        .strip_prefix("challenge: ")
        .unwrap();
    assert!(
        out.stdout
            .contains("maykr login --challenge <challenge> --proof <signature>")
    );
    let proof = w.proof.sign(challenge);
    let out = w.run(
        None,
        &["login", "--challenge", challenge, "--proof", &proof],
    );
    assert_eq!(out.code, 0, "{}", out.stdout);
    let token = out
        .stdout
        .lines()
        .next()
        .unwrap()
        .strip_prefix("token: ")
        .unwrap();
    // This environment has no place to keep a login in: the token is
    // shown, and it says so. With a place, see `login.rs`.
    assert!(
        out.stdout.contains("The login was not kept on this device"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("until"), "{}", out.stdout);
    // The token is the Slayer's login, until it is given back.
    assert!(w.toon(token, &[]).contains("\nyou: slayer\n"));
    assert_eq!(
        w.toon(token, &["logout"]),
        "logout: done, the token is dead\n"
    );
    assert_eq!(w.fails(Some(token), &[]).1, "dead_token");
    // A wrong signature, and a challenge used twice, are no proof.
    let again = ["login", "--challenge", challenge, "--proof", &proof];
    assert_eq!(w.fails(None, &again), (1, "bad_proof".to_owned()));
    let out = w.run(None, &again);
    assert!(
        out.stdout.contains("Run `maykr login` for a new challenge"),
        "{}",
        out.stdout
    );
}

#[test]
fn a_list_has_its_count_four_fields_and_more_on_request() {
    let m = mission();
    let w = &m.w;
    let list = w.toon(&w.slayer, &["list"]);
    let (tracker, epic, one, two) = (&m.tracker, &m.mission, &m.one, &m.two);
    let wanted = format!(
        "count: 4 of 4 total\n\
         beads[4]{{id,kind,state,title}}:\n  \
         {tracker},tracker,open,maykr\n  \
         {epic},epic,open,Ship the skeleton\n  \
         {one},task,open,Add the workspace\n  \
         {two},task,open,Add the check\n\
         help[1]: Run `maykr show <id>` for one bead\n"
    );
    assert_eq!(list, wanted);

    // Cut by a limit: the total stays, and the way to all of them is said.
    let list = w.toon(&w.slayer, &["list", "--limit", "2"]);
    assert!(
        list.starts_with("count: 2 of 4 total\nbeads[2]{id,kind,state,title}:\n"),
        "{list}"
    );
    assert!(
        list.contains("Run `maykr list --limit 4` for all 4"),
        "{list}"
    );

    let seat = sentinel(one).to_string();
    w.slayer(&["assign", &one.to_string(), &seat]);
    w.slayer(&["dep", "add", &two.to_string(), &one.to_string()]);
    let fields = [
        "list",
        "--kind",
        "task",
        "--fields",
        "parent,dependencies,assigned",
    ];
    let list = w.toon(&w.slayer, &fields);
    let head = "beads[2]{id,kind,state,title,parent,dependencies,assigned}:";
    assert!(list.contains(head), "{list}");
    assert!(list.contains(&format!(
        "{one},task,open,Add the workspace,{epic},\"\",{seat}\n"
    )));
    assert!(list.contains(&format!(
        "{two},task,open,Add the check,{epic},{one},\"\"\n"
    )));
}

/// Go and hold stand side by side, with the bead each comes from.
#[test]
fn a_list_shows_what_steering_makes_of_each_bead_when_asked() {
    let m = mission();
    let w = &m.w;
    let (epic, one, two) = (&m.mission, &m.one, &m.two);
    w.steer(&["hold"], one);
    w.slayer(&["dep", "add", &two.to_string(), &one.to_string()]);
    let args = ["list", "--parent", &epic.to_string()];
    let args = [&args[..], &["--fields", "steering"]].concat();
    let list = w.toon(&w.slayer, &args);
    let head = "beads[2]{id,kind,state,title,would_run,go,hold,blocked_by}:";
    assert!(list.contains(head), "{list}");
    let held = format!("{one},task,open,Add the workspace,false,go from {epic},{one},\"\"\n");
    assert!(list.contains(&held), "{list}");
    let waits = format!("{two},task,open,Add the check,false,go from {epic},\"\",{one}\n");
    assert!(list.contains(&waits), "{list}");
    // `ready` has no such column, and says so.
    let ready = w.fails(Some(&w.slayer), &["ready", "--fields", "steering"]);
    assert_eq!(ready, (2, "usage".to_owned()));
}

#[test]
fn the_changes_of_one_bead_are_its_history() {
    let m = mission();
    let w = &m.w;
    let one = m.one.to_string();
    let shown = w.toon(&w.slayer, &["changes", "--bead", &one]);
    let own = w.changes().into_iter().filter(|c| c.bead == m.one).count();
    let head = format!("count: {own} of {own} total\n");
    assert!(shown.starts_with(&head), "{shown}");
    // The way to the next ones stays with the bead.
    w.slayer(&["label", "add", &one, "parser"]);
    let first = w.toon(&w.slayer, &["changes", "--bead", &one, "--limit", "1"]);
    assert!(
        first.contains(&format!(" --bead {one}` for the next ones")),
        "{first}"
    );
    let last = w.last_change().to_string();
    let none = w.toon(&w.slayer, &["changes", "--bead", &one, "--since", &last]);
    assert_eq!(none, format!("changes: 0 changes of {one} after {last}\n"));
}

#[test]
fn a_long_value_of_a_change_is_cut_in_its_row() {
    let m = mission();
    let w = &m.w;
    let one = m.one.to_string();
    let long = "word ".repeat(40);
    w.slayer(&["update", &one, "--description", &long]);
    let shown = w.toon(&w.slayer, &["changes", "--bead", &one]);
    let cut = format!("after={}... (truncated, 200 chars total)", &long[..60]);
    assert!(shown.contains(&cut), "{shown}");
    assert!(!shown.contains(&long), "{shown}");
    // The whole of it is in the JSON.
    let json = w.slayer(&["changes", "--bead", &one]).to_string();
    assert!(json.contains(&long), "{json}");
}

#[test]
fn nothing_found_is_said_in_words() {
    let m = mission();
    let w = &m.w;
    assert_eq!(
        w.toon(&w.slayer, &["list", "--kind", "bug"]),
        "beads: 0 beads match\n"
    );
    assert_eq!(
        w.toon(&w.slayer, &["inbox"]),
        "inbox: 0 items wait for the Slayer\n"
    );
    let notes = "notes: 0 replies and notices wait for the Slayer\n";
    assert_eq!(w.toon(&w.slayer, &["notify", "list"]), notes);
    let last = w.last_change().to_string();
    let none = format!("changes: 0 changes after {last}\n");
    assert_eq!(w.toon(&w.slayer, &["changes", "--since", &last]), none);
    let briefing = w.toon(&w.slayer, &["briefing"]);
    assert!(briefing.starts_with("briefing: no status card is written for maykr\n"));
    assert!(briefing.contains(&format!("maykr update {} --set briefing=", m.tracker)));
    let session = w.sentinel_at_work(&m.one);
    assert_eq!(
        w.toon(&session, &["inbox"]),
        "mail: 0 not handled for this seat\n"
    );
    // Nothing is ready: say so, and where to look.
    w.steer(&["hold"], &m.mission);
    w.slayer(&["close", &m.two.to_string()]);
    let (w, _) = project();
    let ready = w.toon(&w.slayer, &["ready"]);
    assert!(
        ready.starts_with("beads: 0 beads are ready to be worked on\n"),
        "{ready}"
    );
    let w = empty();
    let none = w.toon(&w.slayer, &["project", "list"]);
    assert!(
        none.starts_with("projects: 0 Projects, none was added yet\n"),
        "{none}"
    );
    assert!(
        none.contains("Run `maykr onboard` in the checkout of a Project to add one"),
        "{none}"
    );
}

#[test]
fn a_long_text_is_cut_with_its_size_and_the_way_to_the_whole() {
    let m = mission();
    let w = &m.w;
    let one = m.one.to_string();
    let long = "word ".repeat(200);
    w.slayer(&[
        "update",
        &one,
        "--description",
        &long,
        "--acceptance",
        "Green.",
    ]);
    let shown = w.toon(&w.slayer, &["show", &one]);
    assert!(
        shown.contains("... (truncated, 1000 chars total)"),
        "{shown}"
    );
    assert!(shown.contains("\n  acceptance: Green.\n"), "{shown}");
    let hint = format!("help[1]: Run `maykr show {one} --full` for the complete texts");
    assert!(shown.contains(&hint), "{shown}");
    assert!(shown.len() < 1000, "{}", shown.len());

    let whole = w.toon(&w.slayer, &["show", &one, "--full"]);
    assert!(whole.contains(long.trim_end()), "{whole}");
    assert!(!whole.contains("truncated"), "{whole}");
    assert!(!whole.contains("help["), "{whole}");
    // A short bead has nothing to point to.
    let short = w.toon(&w.slayer, &["show", &m.two.to_string()]);
    assert!(!short.contains("help["), "{short}");
}

#[test]
fn a_bead_shows_what_steering_says_and_its_last_comments() {
    let b = busy();
    let w = &b.m.w;
    let one = b.m.one.to_string();
    for n in 1..=12 {
        w.slayer(&["comment", &one, &format!("Comment {n}, with a comma.")]);
    }
    let shown = w.toon(&w.slayer, &["show", &one]);
    let seat = sentinel(&b.m.one);
    let head = format!(
        "bead:\n  id: {one}\n  kind: task\n  state: in_progress\n  title: Add the workspace\n  \
         parent: {}\n  children: 1 below, 1 not closed\n  labels[1]: inbox\n  \
         assigned: {seat}\n  owner: {seat}\n  claim: 1\n  lease_until: \"2026-12-23T05:26:41Z\"\n",
        b.m.mission
    );
    assert!(shown.starts_with(&head), "{shown}");
    assert!(shown.contains(&format!(
        "\n  go: go from {}\n  hold: no hold\n",
        b.m.mission
    )));
    assert!(shown.contains("\n  would_run: true\n"), "{shown}");
    let note = format!("\n  metadata:\n    inbox.1: \"notice: {seat}: Half way.\"\n");
    assert!(shown.contains(&note), "{shown}");
    assert!(
        shown.contains("\n  comments_shown: the last 10 of 13\n"),
        "{shown}"
    );
    assert!(
        shown.contains("\n  comments[10]{seq,author,at,to,text}:\n"),
        "{shown}"
    );
    // A text with a comma is quoted, a number is not.
    assert!(
        shown.contains(",slayer,\"2026-12-23T04:26:41Z\",\"\",\"Comment 12, with a comma.\"\n")
    );
    assert!(!shown.contains("Comment 2,"), "{shown}");
    assert!(
        shown.contains(&format!("Run `maykr show {one} --full`")),
        "{shown}"
    );
    let whole = w.toon(&w.slayer, &["show", &one, "--full"]);
    assert!(
        whole.contains("\n  comments[13]{seq,author,at,to,text}:\n"),
        "{whole}"
    );
}

#[test]
fn a_write_that_changes_nothing_is_a_no_op_with_exit_code_0() {
    let m = mission();
    let w = &m.w;
    let two = m.two.to_string();
    let done = format!("bead: {two}\nchanged: true\n");
    let no_op = format!("bead: {two}\nchanged: false (no-op: it was so already)\n");
    let lines: [&[&str]; 4] = [
        &["label", "add", &two, "parser"],
        &["dep", "add", &two, &m.one.to_string()],
        &["close", &two],
        &["reopen", &two],
    ];
    for line in lines {
        assert_eq!(w.toon(&w.slayer, line), done, "{line:?}");
        assert_eq!(w.toon(&w.slayer, line), no_op, "{line:?}");
    }
    let again = w.toon(&w.slayer, &["project", "add", "maykr"]);
    assert!(
        again.contains("created: false (no-op: it was there already)"),
        "{again}"
    );
}

#[test]
fn a_refusal_is_on_stdout_with_its_code_and_what_to_do_about_it() {
    let m = mission();
    let w = &m.w;
    let out = w.run(
        Some(&w.slayer),
        &["label", "add", &m.one.to_string(), "steer:go"],
    );
    assert_eq!((out.code, out.stderr.as_str()), (1, ""));
    assert!(out.stdout.starts_with("error: "), "{}", out.stdout);
    assert!(out.stdout.contains("\ncode: reserved\n"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("`maykr go|hold|clear go|clear hold <bead>`"),
        "{}",
        out.stdout
    );

    let out = w.run(Some(&w.slayer), &["show", "nowhere-1"]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("\ncode: not_found\n"), "{}", out.stdout);
    assert!(
        out.stdout
            .contains("Run `maykr list` to see the beads there are"),
        "{}",
        out.stdout
    );

    w.slayer(&["project", "add", "other"]);
    let out = w.run(Some(&w.slayer), &["ready"]);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.contains("\ncode: project_required\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("add `--project <key>` or set MAYKR_PROJECT"),
        "{}",
        out.stdout
    );
    // Named, it goes through, and the next steps keep the name.
    let ready = w.toon(&w.slayer, &["ready", "--project", "maykr"]);
    assert!(
        ready.contains("Run `maykr show <id> --project maykr` for one bead"),
        "{ready}"
    );
    // With `--json` a refusal is JSON with the same code.
    let out = w.run(Some(&w.slayer), &["ready", "--json"]);
    let error: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
    assert_eq!(error["error"]["code"], "project_required");
    assert!(error["help"][0].as_str().unwrap().contains("--project"));
}

#[test]
fn with_json_a_reply_is_one_line_of_json_and_nothing_else() {
    let m = mission();
    let w = &m.w;
    let out = w.run(Some(&w.slayer), &["list", "--limit", "1", "--json"]);
    assert_eq!(out.code, 0);
    assert_eq!(out.stdout.lines().count(), 1);
    let list: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
    assert_eq!(list["type"], "beads");
    assert_eq!(list["total"], 4);
    assert_eq!(list["beads"][0]["id"], m.tracker.to_string());
    // The home view too: no word that is not JSON.
    let out = w.run(Some(&w.slayer), &["--json"]);
    let home: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
    assert_eq!(home["type"], "home");
}

#[test]
fn a_preview_shows_what_it_would_do_writes_nothing_and_names_the_apply() {
    let m = mission();
    let w = &m.w;
    let before = w.changes().len();
    let preview = w.toon(&w.slayer, &["hold", &m.mission.to_string()]);
    assert_eq!(w.changes().len(), before);
    assert!(
        preview.starts_with("preview:\n  action: hold\n"),
        "{preview}"
    );
    assert!(preview.contains("\n  changes: 3 of 3 beads\n"), "{preview}");
    let head = "affected[3]{bead,title,owner,go_after,hold_after,changes}:";
    assert!(preview.contains(head), "{preview}");
    let row = format!(
        "\n  {},Add the workspace,\"\",go from {},hold from {},true\n",
        m.one, m.mission, m.mission
    );
    assert!(preview.contains(&row), "{preview}");
    assert!(preview.contains("\nwritten: nothing yet\n"), "{preview}");
    // The next step is the whole command, ready to run.
    let hint = preview.lines().last().unwrap();
    let command = hint.split('`').nth(1).unwrap();
    let apply: Vec<&str> = command.strip_prefix("maykr ").unwrap().split(' ').collect();
    let applied = w.toon(&w.slayer, &apply);
    assert!(
        applied.starts_with(&format!("applied: hold\nbead: {}\n", m.mission)),
        "{applied}"
    );
    assert_eq!(w.changes().len(), before + 1);

    // A preview that is stale is refused, with the way on.
    let go = w.slayer(&["clear", "hold", &m.mission.to_string()]);
    w.slayer(&[
        "create",
        "task",
        "One more",
        "--parent",
        &m.mission.to_string(),
    ]);
    let out = w.run(Some(&w.slayer), &["apply", text(&go["token"])]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("\ncode: stale\n"), "{}", out.stdout);
    assert!(out.stdout.contains("Preview again"), "{}", out.stdout);
}

#[test]
fn a_next_step_that_is_the_slayers_says_so_whoever_reads_it() {
    // An agent without a seat reads it too, and nothing would refuse it.
    let b = busy();
    let w = &b.m.w;
    let mission = b.m.mission.to_string();
    for (line, step) in [
        (vec!["go", &mission], "apply"),
        (vec!["hold", &mission], "apply"),
        (vec!["clear", "go", &mission], "apply"),
        (vec!["clear", "hold", &mission], "apply"),
        (vec!["inbox"], "answer"),
        (vec!["inbox"], "dismiss"),
        (vec!["notify", "list"], "dismiss"),
    ] {
        let out = w.toon(&w.slayer, &line);
        let run = format!("Run `maykr {step} ");
        let marked = |line: &str| line.contains(&run) && line.ends_with(" (Slayer only)");
        assert!(out.lines().any(marked), "{step}: {out}");
    }
}

#[test]
fn may_work_says_no_with_exit_code_1_when_a_hold_is_in_effect() {
    let m = mission();
    let w = &m.w;
    let session = w.sentinel_at_work(&m.one);
    assert_eq!(w.toon(&session, &["may-work"]), "work: allowed\n");
    w.steer(&["hold"], &m.mission);
    let out = w.run(Some(&session), &["may-work"]);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout.starts_with("work: stopped\ncode: held\nwhy: "),
        "{}",
        out.stdout
    );
    assert!(out.stdout.contains("Stop working now"), "{}", out.stdout);
}

#[test]
fn the_brief_says_that_results_leave_through_the_cli() {
    let m = mission();
    let w = &m.w;
    let session = w.sentinel_at_work(&m.one);
    // sentinel_at_work fetched the brief already: fetch it again.
    let out = w.run(Some(&session), &["brief"]);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout.contains("`maykr post|ask|notify`") && out.stdout.contains("the chat"),
        "{}",
        out.stdout
    );
}

#[test]
fn the_brief_and_the_mail_of_a_seat_and_the_inbox_of_the_slayer() {
    let b = busy();
    let w = &b.m.w;
    let (one, seat) = (b.m.one.to_string(), sentinel(&b.m.one));
    let brief = w.toon(&b.session, &["brief"]);
    let json = w.ok(&b.session, &["brief"]);
    let (summon, session) = (text(&json["summon"]), text(&json["session"]));
    assert!(summon.ends_with(&format!(":r4-assign:{seat}")), "{summon}");
    let head = format!(
        "brief:\n  summon: \"{summon}\"\n  seat: {seat}\n  session: {session}\n  bead: {one}\n  \
         title: Add the workspace\n  reason: "
    );
    assert!(brief.starts_with(&head), "{brief}");
    assert!(
        brief.contains("\n  claim: 1\n  mail[1]{id,about,from,at,text}:\n"),
        "{brief}"
    );
    let row = format!(
        "    {},{one},slayer,\"2026-12-23T04:26:41Z\",Mind the tests.\n",
        b.mail
    );
    assert!(brief.contains(&row), "{brief}");
    assert!(
        brief.contains(&format!("Run `maykr show {one}` for the bead")),
        "{brief}"
    );
    assert!(brief.contains("Run `maykr report done|waiting|gave-up` to end the session"));

    let mail = w.toon(&b.session, &["inbox"]);
    assert!(
        mail.starts_with("mail[1]{id,about,from,at,text}:\n"),
        "{mail}"
    );
    assert!(
        mail.contains("Run `maykr ack <id>` when a mail is handled"),
        "{mail}"
    );
    assert_eq!(
        w.toon(&b.session, &["ack", &b.mail]),
        format!("acked: {}\n", b.mail)
    );

    let inbox = w.toon(&w.slayer, &["inbox"]);
    let wanted = format!(
        "inbox[2]{{project,bead,kind,text,options,recommended}}:\n  \
         maykr,{one},notice,\"{seat}: Half way.\",\"\",\"\"\n  \
         maykr,{},decision,Left or right?,left|right,\"\"\n",
        b.decision
    );
    assert!(inbox.starts_with(&wanted), "{inbox}");
    assert!(inbox.contains("Run `maykr answer <bead> --option <option> --project <project>`"));
    assert!(
        inbox.contains("Run `maykr dismiss <bead> --project <project>`"),
        "{inbox}"
    );
    // The notices alone.
    let notes = w.toon(&w.slayer, &["notify", "list"]);
    assert!(
        notes.starts_with("notes[1]{project,bead,kind,text}:\n"),
        "{notes}"
    );
    assert!(!notes.contains("Left or right?"), "{notes}");
    assert_eq!(
        w.toon(&w.slayer, &["dismiss", &one]),
        format!("dismissed: {one}\n")
    );
    let answered = w.toon(&w.slayer, &["answer", &b.decision, "--option", "left"]);
    assert_eq!(answered, format!("answered: {}\n", b.decision));
    assert_eq!(
        w.toon(&w.slayer, &["inbox"]),
        "inbox: 0 items wait for the Slayer\n"
    );
}

#[test]
fn a_report_says_that_the_session_is_over() {
    let b = busy();
    let out =
        b.m.w
            .toon(&b.session, &["report", "waiting", "--bead", &b.decision]);
    let seat = sentinel(&b.m.one);
    assert!(
        out.starts_with(&format!("report: recorded\nseat: {seat}\n")),
        "{out}"
    );
    assert!(
        out.contains("\nsession: ended, its token is dead\n"),
        "{out}"
    );
}

#[test]
fn the_changes_and_what_the_rules_make_of_one() {
    let m = mission();
    let w = &m.w;
    let seat = sentinel(&m.one).to_string();
    w.slayer(&["assign", &m.one.to_string(), &seat]);
    let last = w.last_change();
    let changes = w.toon(
        &w.slayer,
        &["changes", "--since", &(last.0 - 2).to_string()],
    );
    assert!(changes.starts_with("count: 2 of 2 total\nchanges[2]{seq,bead,actor,at,what}:\n"));
    let row = format!(
        "  {last},{},slayer,\"2026-12-23T04:26:40Z\",assigned seat={seat}\n",
        m.one
    );
    assert!(changes.contains(&row), "{changes}");
    assert!(
        changes.contains("Run `maykr rule explain <seq>`"),
        "{changes}"
    );
    // More than the limit: the way to the next ones.
    let first = w.toon(&w.slayer, &["changes", "--limit", "3"]);
    assert!(
        first.contains("Run `maykr changes --since 3` for the next ones"),
        "{first}"
    );

    let why = w.toon(&w.slayer, &["rule", "explain", &last.to_string()]);
    assert!(
        why.starts_with(&format!("change:\n  seq: {last}\n  bead: {}\n", m.one)),
        "{why}"
    );
    assert!(
        why.contains("\nbead_now:\n  go: true\n  hold: false\n  ready: true\n"),
        "{why}"
    );
    assert!(why.contains("\nfired: 1 of 23 rules\n"), "{why}");
    // Only the rules that react to this kind of change, and the way to the rest.
    assert!(
        why.contains("\nrules[1]{rule,outcome,reaction,why}:\n  r4-assign,fired,"),
        "{why}"
    );
    assert!(
        why.contains(&format!("maykr rule explain {last} --full")),
        "{why}"
    );
    let all = w.toon(&w.slayer, &["rule", "explain", &last.to_string(), "--full"]);
    assert!(
        all.contains("\nrules[23]{rule,outcome,reaction,why}:\n"),
        "{all}"
    );
    assert!(!all.contains("help["), "{all}");

    let steering = w.toon(&w.slayer, &["steering", "explain", &m.two.to_string()]);
    let wanted = format!(
        "bead: {}\nstate: open\nwould_run: true\ngo: go from {}\nhold: no hold\nowner: none\n",
        m.two, m.mission
    );
    assert_eq!(steering, wanted);
}

#[test]
fn every_wait_is_a_row_with_its_age_and_what_to_do() {
    let m = mission();
    let w = &m.w;
    let (one, two) = (m.one.to_string(), m.two.to_string());
    let session = w.sentinel_at_work(&m.one);
    let ask = ["ask", &one, "Left or right?", "--option", "left"];
    let decision = text(&w.ok(&session, &ask)["decision"]).to_owned();
    w.ok(&session, &["report", "waiting", "--bead", &decision]);
    w.exit(&sentinel(&m.one));
    w.pass(7200);
    let other = w.sentinel_at_work(&m.two);
    w.ok(&other, &["report", "waiting", "--seat", "uac@maykr"]);
    w.exit(&sentinel(&m.two));
    w.beat();
    w.pass(300);

    let waits = w.toon(&w.slayer, &["waits"]);
    let rows = format!(
        "count: 2 of 2 total\n\
         waits[2]{{bead,who,for,since,why,next}}:\n  \
         {one},sentinel@maykr/{one},slayer,2h,Left or right?,maykr show {decision}\n  \
         {two},sentinel@maykr/{two},uac@maykr,5m,until it posts,\
         \"maykr post sentinel@maykr/{two} \\\"<answer>\\\" --about {two}\"\n"
    );
    assert_eq!(waits, rows);

    // Cut, it names the way to all of them. The command of a row and the
    // next step keep the name of the Project.
    let waits = w.toon(&w.slayer, &["waits", "--limit", "1", "--project", "maykr"]);
    assert!(waits.starts_with("count: 1 of 2 total\n"), "{waits}");
    let show = format!("maykr show {decision} --project maykr\n");
    assert!(waits.contains(&show), "{waits}");
    let all = "Run `maykr waits --limit 2 --project maykr` for all 2";
    assert!(waits.contains(all), "{waits}");
}

#[test]
fn a_long_question_is_cut_in_the_row_of_its_wait_and_the_row_names_the_whole() {
    let m = mission();
    let w = &m.w;
    let session = w.sentinel_at_work(&m.one);
    let question = "why ".repeat(100);
    let ask = ["ask", m.one.as_str(), question.trim(), "--option", "left"];
    let decision = text(&w.ok(&session, &ask)["decision"]).to_owned();
    w.ok(&session, &["report", "waiting", "--slayer"]);
    let waits = w.toon(&w.slayer, &["waits"]);
    assert!(!waits.contains(question.trim()), "{waits}");
    assert!(
        waits.contains("... (truncated, 399 chars total)"),
        "{waits}"
    );
    assert!(waits.contains(&format!("maykr show {decision}")), "{waits}");
}

#[test]
fn that_nothing_waits_is_said_and_an_arena_nobody_could_ask_is_named() {
    let m = mission();
    let w = &m.w;
    w.beat();
    assert_eq!(
        w.toon(&w.slayer, &["waits"]),
        "waits: 0 waits, nothing stands still\n"
    );

    // With an Arena out of reach that would say too much.
    let arena = w.arena(&sentinel(&m.one));
    w.projects.mux().make_unreachable(&arena);
    w.beat();
    let unknown = format!(
        "waits: 0 waits known\nunknown[1]: {arena}\nhelp[1]: \
         An Arena under `unknown` could not be asked: what its sessions do is not known\n"
    );
    assert_eq!(w.toon(&w.slayer, &["waits"]), unknown);
}

#[test]
fn a_wait_for_a_closed_bead_is_refused_with_the_way_to_what_came_of_it() {
    let m = mission();
    let w = &m.w;
    let two = m.two.to_string();
    let session = w.sentinel_at_work(&m.one);
    w.ok(&w.slayer, &["close", &two]);
    let out = w.run(Some(&session), &["report", "waiting", "--bead", &two]);
    let said = format!(
        "error: bead {two} is closed\ncode: closed\n\
         help[1]: Run `maykr show <bead>` to see what came of it\n"
    );
    assert_eq!((out.code, out.stdout), (1, said));
}

#[test]
fn the_briefing_has_its_age() {
    let m = mission();
    let w = &m.w;
    let card = "briefing=TLDR: two tasks open.";
    w.slayer(&["update", &m.tracker.to_string(), "--set", card]);
    w.pass(7200);
    let slayer = w.login();
    let briefing = w.toon(&slayer, &["briefing"]);
    let wanted = "briefing:\n  project: maykr\n  updated: \"2026-12-23T04:26:40Z\"\n  age: 2h\n  \
                  text: \"TLDR: two tasks open.\"\n";
    assert_eq!(briefing, wanted);
}

/// A daemon that took the request and does not answer.
struct Silent(Option<Verb>);

impl Transport for Silent {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.0 = Some(envelope.request.verb.clone());
        Err(TransportError::NoAnswer {
            waited: maykr_api::CLIENT_WAIT,
        })
    }
}

#[test]
fn a_daemon_that_does_not_answer_in_time_may_still_be_at_it_and_every_command_says_how_to_look() {
    let b = busy();
    let env = super::piped().with(TOKEN_ENV, "a-token");
    for line in b.lines() {
        let mut silent = Silent(None);
        let out = maykr_cli::run(&line, &env, &mut silent);
        assert_eq!(out.code, 1, "{line:?}");
        let said = &out.stdout;
        assert!(said.contains("did not answer within 110 s"), "{said}");
        assert!(said.contains("\ncode: no_answer\n"), "{said}");
        assert!(said.contains("may still be doing it"), "{said}");
        let asked = silent.0.expect("a request");
        // The command it names is one that only reads. Where it names
        // none, the request itself did, or it comes to the same when it
        // is done twice: there is no list of the seats the Slayer filled.
        let Some((_, named)) = said.split_once("Run `maykr ") else {
            assert!(said.contains("safe to ask again"), "{said}");
            let twice = ["brief", "seat_take", "seat_leave", "seat_open"];
            let twice = twice.contains(&asked.name());
            let read = !asked.writes() || twice;
            assert!(read && asked.name() != "tool_upgrade", "{line:?}: {said}");
            assert_eq!(
                said.contains("changes nothing"),
                !twice || asked.name() == "brief"
            );
            continue;
        };
        let named = named.split_once('`').expect("a whole command").0;
        let named: Vec<String> = named.split(' ').map(str::to_owned).collect();
        let mut looks = Silent(None);
        maykr_cli::run(&named, &env, &mut looks);
        let looks = looks
            .0
            .unwrap_or_else(|| panic!("{line:?}: no command {named:?}"));
        assert!(!looks.writes(), "{line:?} is answered with {named:?}");
        assert_ne!(looks.name(), asked.name(), "{line:?}");
    }
}

/// Two verbs have no command yet, so no line above sends them.
#[test]
fn what_can_be_opened_and_the_way_to_a_session_may_be_asked_for_again() {
    let session = maykr_api::WhichSession::Seat(super::parsed("uac@maykr"));
    let there = Verb::SessionSwitch {
        session,
        asked_from: None,
    };
    for verb in [there, Verb::Openings {}] {
        assert_eq!(after(&verb), After::AskAgain, "{verb:?}");
    }
}

#[test]
fn a_daemon_that_cannot_be_reached_is_an_error_that_says_what_is_not_known() {
    struct Gone;
    impl Transport for Gone {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let reason = "unix:/nowhere/maykrd.sock: no such file".to_owned();
            Err(TransportError::Unreachable { reason })
        }
    }
    let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
    let args = ["close".to_owned(), "maykr-1".to_owned()];
    let out = maykr_cli::run(&args, &env, &mut Gone);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout
            .starts_with("error: \"the daemon cannot be reached: "),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("\ncode: unreachable\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("Whether the request was carried out is not known")
    );
    let args = [
        "close".to_owned(),
        "maykr-1".to_owned(),
        "--json".to_owned(),
    ];
    let out = maykr_cli::run(&args, &env, &mut Gone);
    let error: Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
    assert_eq!(error["error"]["code"], "unreachable");
}

/// A daemon that gives one answer to everything.
struct Says(maykr_api::Reply);

impl Transport for Says {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        Ok(Response::Done(self.0.clone()))
    }
}

/// What the CLI prints of a reply.
pub fn shown(reply: maykr_api::Reply, line: &[&str]) -> String {
    let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
    let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
    let out = maykr_cli::run(&args, &env, &mut Says(reply));
    assert_eq!(out.code, 0, "{}", out.stdout);
    out.stdout
}

/// Two answers belong to verbs no command makes yet. Nothing of one that
/// comes all the same is lost.
#[test]
fn an_answer_no_command_asks_for_is_printed_as_it_came() {
    let switched = |shown| maykr_api::SwitchedView {
        seat: super::parsed("uac@maykr"),
        summon: super::parsed("7:opened:uac@maykr"),
        arena: super::parsed("ganymede"),
        shown,
    };
    let yes = maykr_api::ShownView::Yes {
        apps: vec!["laptop".to_owned(), "desk".to_owned()],
    };
    let no = maykr_api::ShownView::No {
        why: "no app is connected".to_owned(),
    };
    for (view, says) in [(yes, "laptop, desk"), (no, "no app is connected")] {
        let reply = maykr_api::Reply::SessionSwitched(Box::new(switched(view)));
        let out = shown(reply, &["health"]);
        for part in ["uac@maykr", "7:opened:uac@maykr", "ganymede", says] {
            assert!(out.contains(part), "{out}");
        }
    }

    let opening = maykr_api::OpeningView {
        role: super::parsed("uac"),
        seat: super::parsed("uac@maykr"),
        arena: super::parsed("ganymede"),
        harness: "alpha".to_owned(),
        harnesses: vec!["alpha".to_owned(), "beta".to_owned()],
        yolo: true,
    };
    let openings = vec![opening];
    let out = shown(maykr_api::Reply::Openings { openings }, &["health"]);
    let row = "openings[1]{seat,arena,harness,harnesses,yolo}:\n  uac@maykr,ganymede,alpha,alpha beta,true\n";
    assert!(out.contains(row), "{out}");
    let none = maykr_api::Reply::Openings { openings: vec![] };
    let out = shown(none, &["health"]);
    assert!(out.contains("0 roles"), "{out}");
}

/// The sessions of a Project that cannot be opened are missing in the list:
/// that is said, with the reason.
#[test]
fn a_project_whose_sessions_are_missing_is_named_with_the_list() {
    let listed = |problems| maykr_api::Reply::Sessions {
        arenas: vec![],
        sessions: vec![],
        problems,
    };
    let problem = maykr_api::ProjectProblem {
        project: super::parsed("other"),
        problem: "its rules cannot be read".to_owned(),
    };

    let out = shown(listed(vec![problem]), &["session", "list"]);
    let row = "\nnot_listed[1]{project,problem}:\n  other,its rules cannot be read\n";
    assert!(out.contains(row), "{out}");

    let out = shown(listed(vec![]), &["session", "list"]);
    assert!(!out.contains("not_listed"), "{out}");
}

#[test]
fn a_wait_on_a_bead_that_nobody_owns_says_that_nobody_waits_there() {
    let head = "a".repeat(40);
    let wait = maykr_api::WaitView {
        bead: super::parsed("maykr-7"),
        who: None,
        on: "gate".to_owned(),
        since: maykr_core::Timestamp::from_unix_millis(0),
        age_ms: 300_000,
        why: format!("the head {head}"),
        next: "maykr show maykr-7".to_owned(),
    };
    let reply = maykr_api::Reply::Waits {
        total: 1,
        unknown: Vec::new(),
        waits: vec![wait],
    };
    let rows = format!(
        "count: 1 of 1 total\n\
         waits[1]{{bead,who,for,since,why,next}}:\n  \
         maykr-7,nobody,gate,5m,the head {head},maykr show maykr-7\n"
    );
    assert_eq!(shown(reply, &["waits"]), rows);
}

#[test]
fn a_plain_done_says_that_the_bead_stays_open_and_why() {
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let reply = maykr_api::Reply::Reported {
        seat: super::parsed("sentinel@maykr/maykr-7"),
        recorded_on: Some(super::parsed("maykr-7")),
        stays_open: Some(maykr_api::StaysOpen {
            bead: super::parsed("maykr-7"),
            head: head.clone(),
        }),
        goes_on: false,
    };
    let out = shown(reply, &["report", "done"]);
    assert!(out.contains("\nbead: maykr-7 stays open\n"), "{out}");
    let why = format!("its head {head} was reported done and has not landed");
    assert!(out.contains(&why), "{out}");
}

#[test]
fn a_worktree_shows_what_would_be_lost_and_the_way_to_discard_it() {
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let mut held = maykr_api::WorktreeView {
        seat: super::parsed("sentinel@maykr/maykr-7"),
        arena: super::parsed("triton"),
        path: "/work/maykr/worktrees/sentinel-maykr-7".to_owned(),
        head: head.clone(),
        commits: vec![maykr_api::LoneCommitView {
            id: head.clone(),
            subject: "Try the other way".to_owned(),
        }],
        changes: vec!["?? note.txt".to_owned()],
        token: "00c0ffee00c0ffee".to_owned(),
    };
    let line = ["worktree", "show", "sentinel@maykr/maykr-7"];
    let reply = |held: &maykr_api::WorktreeView| maykr_api::Reply::Worktree(Box::new(held.clone()));
    let out = shown(reply(&held), &line);
    for part in [
        "unpublished[1]{commit,subject}:",
        "Try the other way",
        "uncommitted[1]:",
        "?? note.txt",
        "Run `maykr worktree discard sentinel@maykr/maykr-7 00c0ffee00c0ffee` to remove it and \
         lose all of the above (Slayer only)\n",
    ] {
        assert!(out.contains(part), "{part} is not in {out}");
    }
    held.commits.clear();
    held.changes.clear();
    let out = shown(reply(&held), &line);
    assert!(out.contains("\nunpublished: 0 commits\n"), "{out}");
    assert!(out.contains("\nuncommitted: 0 files\n"), "{out}");
}
