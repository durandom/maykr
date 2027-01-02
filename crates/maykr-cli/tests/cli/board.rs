//! `maykr board`, and what `maykr show` says beside the texts: that nothing is left out without a
//! word, and what is said when the daemon says only half. That both say what the HUD says is
//! tested in `maykr-view`.

use std::cell::RefCell;

use maykr_api::{
    ApiError, Credentials, Envelope, ErrorCode, InMemory, Request, Response, Transport,
    TransportError,
};
use maykr_cli::{Env, Output, TOKEN_ENV};
use maykr_core::BeadStore;

use super::{BIN, World, mission, project, sentinel, text};

fn board(w: &World, more: &[&str]) -> String {
    w.toon(&w.slayer, &[&["board"], more].concat())
}

/// What becomes of a verb on its way: refused, or nobody answers.
enum Fault {
    Refused,
    Lost,
}

/// A daemon that fails for one verb, and a list of everything it was asked.
struct Faulty<'a> {
    w: &'a World,
    verb: &'static str,
    fault: Fault,
    asked: RefCell<Vec<&'static str>>,
}

impl Transport for Faulty<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        let name = envelope.request.verb.name();
        self.asked.borrow_mut().push(name);
        if name == self.verb {
            return match self.fault {
                Fault::Refused => {
                    let error = ApiError::new(ErrorCode::Unavailable, "the disk is full");
                    Ok(Response::Refused(error))
                }
                Fault::Lost => Err(TransportError::Unreachable {
                    reason: "the line was cut".to_owned(),
                }),
            };
        }
        let mut api = self.w.api();
        let now = self.w.now();
        InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, now))
            .call(envelope)
    }
}

fn faulty(
    w: &World,
    (verb, fault): (&'static str, Fault),
    line: &[&str],
) -> (Output, Vec<&'static str>) {
    let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
    let env = Env::new(BIN).with(TOKEN_ENV, &w.slayer);
    let mut daemon = Faulty {
        w,
        verb,
        fault,
        asked: RefCell::default(),
    };
    let out = maykr_cli::run(&args, &env, &mut daemon);
    (out, daemon.asked.into_inner())
}

#[test]
fn what_is_folded_away_is_counted_and_the_flag_that_shows_it_is_named() {
    let m = mission();
    m.w.create(&m.w.slayer, "task", "Alone", None);
    let done = m.w.create(&m.w.slayer, "task", "Done", None);
    m.w.slayer(&["close", done.as_str()]);
    let said = board(&m.w, &[]);
    let expected = "project: maykr\nwaits_for_you: 0\nagents_at_work: 0\n\
        missions[1]{section,state,id,title,done,who,next,notice,agreed}:\n  \
        ENGAGED,ready,\"2\",Ship the skeleton,0/2,\"\",ready,\"\",\"\"\n\
        single_tasks: 1 open, 0 at work\nfolded: cleared 1, single tasks 1\nhelp[3]:\n  \
        Run `maykr board --cleared` for the cleared ones too\n  \
        Run `maykr board --single` for the single tasks too\n  \
        Run `maykr show bead-<id>` for one of them\n";
    assert_eq!(said, expected);
    let all = board(&m.w, &["--cleared", "--single"]);
    assert!(all.contains(",Alone,") && all.contains(",Done,"), "{all}");
    assert!(!all.contains("folded"), "{all}");
}

/// The roadmap that could not be put in: the tasks were there before the
/// Mission they belong to, and wait for tasks of another one.
#[test]
fn a_session_puts_tasks_below_their_mission_and_the_board_counts_them() {
    let m = mission();
    let slayer = &m.w.slayer;
    let roadmap = m.w.create(slayer, "epic", "Roadmap", None);
    let first = m.w.create(slayer, "task", "First", Some(&roadmap));
    let loose = m.w.create(slayer, "task", "Loose", None);
    let session = m.w.sentinel_at_work(&m.one);
    let (roadmap, loose) = (roadmap.as_str(), loose.as_str());
    assert!(board(&m.w, &[]).contains("Roadmap,0/1,"));

    m.w.ok(&session, &["update", loose, "--parent", roadmap]);
    let moved = m.w.last_change().to_string();
    m.w.ok(&session, &["dep", "add", roadmap, m.mission.as_str()]);
    let said = board(&m.w, &[]);
    assert!(said.contains("Roadmap,0/2,"), "{said}");
    let since = (m.w.last_change().0 - 2).to_string();
    let said = m.w.toon(&session, &["changes", "--since", &since]);
    assert!(said.contains(&moved) && said.contains("parent"), "{said}");

    // Into the approved Mission and out of it only the Slayer moves one.
    let into = ["update", first.as_str(), "--parent", m.mission.as_str()];
    let said = m.w.run(Some(&session), &into).stdout;
    let why = format!("the go on {} covers {}", m.mission, m.mission);
    let how = format!("`maykr {}`", into.join(" "));
    assert!(said.contains(&why) && said.contains(&how), "{said}");
    m.w.slayer(&into);
    assert!(board(&m.w, &[]).contains("Roadmap,0/1,"));
}

#[test]
fn a_text_finds_missions_by_their_tasks_too() {
    let m = mission();
    m.w.create(&m.w.slayer, "epic", "Another", None);
    let said = board(&m.w, &["--find", "add the CHECK"]);
    assert!(said.contains("Ship the skeleton"), "{said}");
    assert!(!said.contains("Another"), "{said}");
    let none = board(&m.w, &["--find", "nowhere"]);
    assert!(none.contains("missions: 0 missions to show\n"), "{none}");
}

#[test]
fn an_empty_project_has_an_empty_board() {
    let (w, _) = project();
    let said = board(&w, &[]);
    assert!(said.contains("missions: 0 missions to show\n"), "{said}");
}

#[test]
fn a_session_reads_who_you_is_and_finds_what_waits_without_the_inbox_of_the_slayer() {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let ask = ["ask", m.one.as_str(), "Left or right?"];
    let options = ["--option", "left", "--option", "right"];
    m.w.ok(&session, &[&ask[..], &options].concat());
    let said = m.w.toon(&session, &["board"]);
    assert!(said.contains("\nyou: \"in these words is the Slayer, not this session\"\n"));
    assert!(said.contains("\nwaits_for_you: 1\n"), "{said}");
    let shown = m.w.toon(&session, &["show", m.one.as_str()]);
    let asks = format!("next: \"{} asks: Left or right?\"", sentinel(&m.one));
    assert!(shown.contains(&asks), "{shown}");
    // With no text read, that it was asked is known, and not by whom.
    let said = m.w.toon(&session, &["board", "--texts", "0"]);
    assert!(said.contains("waits for you"), "{said}");
    assert!(said.contains("\ntexts_not_read[1]: "), "{said}");
    assert!(!said.contains("maykrd asks"), "{said}");
}

#[test]
fn texts_that_are_not_read_are_named_and_so_is_the_way_to_read_them() {
    let m = mission();
    for title in ["First", "Second", "Third"] {
        m.w.create(&m.w.slayer, "task", title, None);
    }
    let said = board(&m.w, &["--single", "--texts", "1"]);
    assert_eq!(
        said.matches(",not read,\"\",not read\n").count(),
        2,
        "{said}"
    );
    assert!(said.contains("\ntexts_not_read[2]: "), "{said}");
    let again = "Run `maykr board --single --texts 3` to read them too";
    assert!(said.contains(again), "{said}");
    let all = board(&m.w, &["--single", "--texts", "3"]);
    assert!(!all.contains("not read"), "{all}");
    let out = m.w.run(Some(&m.w.slayer), &["board", "--texts", "many"]);
    assert_eq!(out.code, 2, "{}", out.stdout);
}

#[test]
fn sessions_that_are_not_known_are_no_sessions_at_rest() {
    let m = mission();
    let (out, _) = faulty(&m.w, ("sessions", Fault::Refused), &["board"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let said = out.stdout;
    assert!(said.contains("\nagents_at_work: not known\n"), "{said}");
    assert!(said.contains("the sessions: the disk is full"), "{said}");
    // Without the beads there is no board.
    let (out, asked) = faulty(&m.w, ("list", Fault::Refused), &["board"]);
    assert_eq!((out.code, &asked[..]), (1, &["list"][..]), "{}", out.stdout);
    let (out, _) = faulty(&m.w, ("inbox", Fault::Lost), &["board"]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("code: unreachable"), "{}", out.stdout);
}

#[test]
fn show_says_the_bead_also_when_the_rest_cannot_be_asked() {
    let m = mission();
    let line = ["show", m.mission.as_str()];
    for fault in [Fault::Refused, Fault::Lost] {
        let (out, _) = faulty(&m.w, ("list", fault), &line);
        assert_eq!(out.code, 0, "{}", out.stdout);
        assert!(out.stdout.starts_with("bead:\n"), "{}", out.stdout);
        let why = "\nnot_known[1]: \"what the HUD says of it: ";
        assert!(out.stdout.contains(why), "{}", out.stdout);
    }
    let (out, _) = faulty(&m.w, ("show", Fault::Refused), &line);
    assert_eq!(out.code, 1, "{}", out.stdout);
}

/// A look at the sessions costs every Arena its time.
#[test]
fn show_asks_for_the_sessions_only_where_somebody_may_be_at_it() {
    let m = mission();
    let asks = |bead: &str| {
        let (out, asked) = faulty(&m.w, ("none", Fault::Lost), &["show", bead]);
        assert_eq!(out.code, 0, "{}", out.stdout);
        asked.contains(&"sessions")
    };
    assert!(!asks(m.mission.as_str()));
    let seat = sentinel(&m.one).to_string();
    m.w.slayer(&["assign", m.one.as_str(), &seat]);
    assert!(asks(m.mission.as_str()));
    // The card of the Project has no page.
    let (_, asked) = faulty(&m.w, ("none", Fault::Lost), &["show", m.tracker.as_str()]);
    assert_eq!(asked, ["show"]);
}

#[test]
fn show_says_where_a_mission_stands() {
    let m = mission();
    m.w.slayer(&["close", m.one.as_str()]);
    let shown = m.w.toon(&m.w.slayer, &["show", m.mission.as_str()]);
    let expected = format!(
        "mission:\n  phase: ENGAGED\n  state: ready\n  next: ready\n  done: 1 of 2 tasks\n  \
         tasks[2]{{state,id,title,done,who,next,notice}}:\n    \
         done,{},Add the workspace,\"\",\"\",done,\"\"\n    \
         ready,{},Add the check,\"\",\"\",ready,\"\"\n",
        m.one, m.two
    );
    assert!(shown.contains(&expected), "{shown}");
}

/// What the HUD has in its other views: who is at it, the groups of the work, what hangs
/// together with a bead and an order nobody answered.
#[test]
fn what_the_other_views_show_is_said_too() {
    let m = mission();
    m.w.sentinel_at_work(&m.one);
    let (one, two) = (m.one.as_str(), m.two.as_str());
    m.w.slayer(&["dep", "add", two, one]);
    let said = board(&m.w, &[]);
    let agent = format!(
        "agents[1]{{state,seat,says,for,arena}}:\n  ready,{},is idle,0s,triton\n",
        sentinel(&m.one)
    );
    assert!(said.contains(&agent), "{said}");

    let listed = m.w.toon(&m.w.slayer, &["list", "--fields", "work"]);
    assert!(listed.contains("{id,kind,state,title,work}"), "{listed}");
    assert!(listed.contains("Add the workspace,At work\n"), "{listed}");
    let waits = "Add the check,Waits for another bead\n";
    assert!(listed.contains(waits), "{listed}");

    m.w.slayer(&[
        "post",
        &sentinel(&m.one).to_string(),
        "How far?",
        "--about",
        one,
    ]);
    let shown = m.w.toon(&m.w.slayer, &["show", one]);
    assert!(
        shown.contains(&format!("\n  waited_for_by[1]: {two}\n")),
        "{shown}"
    );
    let open = format!("\n  no_answer_from: {}\n", sentinel(&m.one));
    assert!(shown.contains(&open), "{shown}");
}

/// What stands still has a line, and only then nothing is said to stand still.
#[test]
fn waits_names_what_lacks_only_the_go() {
    let (w, _) = project();
    let nothing = "waits: 0 waits, nothing stands still\n";
    assert_eq!(w.toon(&w.slayer, &["waits"]), nothing);
    let bead = text(&w.slayer(&["create", "task", "Add the docs"])["bead"]).to_owned();
    let seat = format!("sentinel@maykr/{bead}");
    w.slayer(&["assign", &bead, &seat]);
    assert_eq!(w.toon(&w.slayer, &["waits"]), nothing);
    w.slayer(&["agreed", &bead]);
    let said = w.toon(&w.slayer, &["waits"]);
    assert!(!said.contains("nothing stands still"), "{said}");
    assert!(said.contains(&format!("maykr go {bead}")), "{said}");
    assert!(w.store().show(&super::parsed(&bead)).is_ok());
}
