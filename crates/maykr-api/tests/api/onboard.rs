//! A repository that shall become a Project: the look at a path, and the
//! onboarding session the daemon opens in its checkout. The session holds
//! no seat and has no token. The daemon keeps it without a Project: the mux
//! lists it, and one record by its key says what was chosen. The Project
//! comes to be by what the session does, never by the opening.

use std::collections::BTreeMap;

use maykr_api::{
    Api, ApiError, Credentials, ErrorCode, MayOpen, OnboardAsk, OnboardLookView, OnboardOpenedView,
    Reply, Request, Settings, ShownView, Tokens, Verb, WhichSession,
};
use maykr_core::checkout::Layout;
use maykr_core::harness::Choice;
use maykr_core::onboarding::{Onboardings, seat, summon};
use maykr_core::{Mux, ProjectKey, SessionState, Timestamp};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens, Made, MadeOld};

use super::{HIDDEN, T0, declaration, empty, ganymede, login, opening, parsed, t, triton};

const ORIGIN: &str = "git@forge.example:acme/widget.git";
const FORK: &str = "https://forge.example/me/gadget.git";

/// A factory without a Project, whose daemon can open onboarding sessions
/// on one Arena, with a clone of `acme/widget` in the home there.
struct Field {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    slayer: Credentials,
}

fn may() -> MayOpen {
    MayOpen {
        interactive: true,
        harness: "agent".to_owned(),
        harnesses: vec!["agent".to_owned(), "other".to_owned()],
        yolo: true,
        refused: BTreeMap::from([(
            "third".to_owned(),
            "third may not run: no program.".to_owned(),
        )]),
    }
}

fn widget() -> Made {
    Made {
        dir: "work/widget".to_owned(),
        remotes: vec![
            ("fork".to_owned(), FORK.to_owned()),
            ("origin".to_owned(), ORIGIN.to_owned()),
        ],
        head: Some("trunk".to_owned()),
        signs: vec!["Cargo.toml".to_owned()],
        ..Made::default()
    }
}

fn field() -> Field {
    let (projects, tokens, proof) = empty();
    projects.onboards_in(&ganymede(), may());
    projects.checkouts().make(&ganymede(), widget());
    let settings = Settings::default();
    let mut api = Api::new(projects.clone(), tokens.clone(), proof.clone(), settings);
    let slayer = login(&mut api, &proof, T0);
    Field {
        projects,
        tokens,
        proof,
        slayer,
    }
}

impl Field {
    fn api(&self) -> Api<FakeProjects, FakeTokens, FakeProof> {
        let (projects, tokens, proof) = (
            self.projects.clone(),
            self.tokens.clone(),
            self.proof.clone(),
        );
        Api::new(projects, tokens, proof, Settings::default())
    }

    fn call_at(&self, verb: Verb, now: Timestamp) -> Result<Reply, ApiError> {
        let request = Request::new(verb);
        self.api().handle(&request, &self.slayer, now).into_result()
    }

    fn call(&self, verb: Verb) -> Result<Reply, ApiError> {
        self.call_at(verb, t(1))
    }

    fn look(&self, path: &str) -> Result<OnboardLookView, ApiError> {
        let look = Verb::OnboardLook {
            path: path.to_owned(),
            arena: None,
            key: None,
        };
        match self.call(look)? {
            Reply::OnboardLook(looked) => Ok(*looked),
            other => panic!("no look: {other:?}"),
        }
    }

    fn open_with(&self, ask: OnboardAsk) -> Result<OnboardOpenedView, ApiError> {
        match self.call(Verb::OnboardOpen { ask })? {
            Reply::OnboardOpened(opened) => Ok(*opened),
            other => panic!("no opening: {other:?}"),
        }
    }

    fn open(&self, path: &str) -> Result<OnboardOpenedView, ApiError> {
        self.open_with(ask(path))
    }

    fn close(&self, key: &str) -> bool {
        match self.call(Verb::OnboardClose { key: parsed(key) }) {
            Ok(Reply::OnboardClosed { was_open, .. }) => was_open,
            other => panic!("not closed: {other:?}"),
        }
    }

    /// What the daemon does by itself between two beats.
    fn tend(&self, second: u64) -> Option<String> {
        self.api().tend_onboardings(t(second))
    }

    fn kept(&self) -> Vec<String> {
        let kept = self.projects.onboardings().list().expect("the records");
        kept.into_iter()
            .map(|record| record.key.to_string())
            .collect()
    }

    fn state(&self, key: &str) -> SessionState {
        self.projects
            .mux()
            .state(&ganymede(), &summon(&parsed(key)))
    }

    /// The Project comes to be, as by `maykr onboard --apply`.
    fn declare(&self, key: &str) {
        let declare = Verb::ProjectDeclare {
            project: parsed(key),
            declaration: declaration(),
            backlog: None,
            part: maykr_api::Part::All,
        };
        self.call(declare).expect("the Project is declared");
    }
}

/// An opening that chooses nothing.
fn ask(path: &str) -> OnboardAsk {
    OnboardAsk {
        path: path.to_owned(),
        ..OnboardAsk::default()
    }
}

fn code<V: std::fmt::Debug>(answer: Result<V, ApiError>) -> (ErrorCode, String) {
    match answer {
        Err(error) => (error.code, error.message),
        Ok(reply) => panic!("it must be refused, got {reply:?}"),
    }
}

#[test]
fn a_look_proposes_what_the_box_shows_and_changes_nothing() {
    let f = field();

    let looked = f.look("~/work/widget").expect("a checkout");

    assert_eq!(looked.arena, ganymede());
    assert_eq!(looked.arenas, [ganymede()]);
    assert_eq!(looked.checkout.layout, Layout::Plain);
    assert_eq!(looked.checkout.top, Some("/home/tester/work/widget".into()));
    assert_eq!(looked.checkout.remotes.len(), 2);
    assert_eq!(looked.key, Some(parsed("widget")));
    assert_eq!(looked.key_problem, None);
    // `origin` is proposed, the other is offered with the checkout.
    assert_eq!(looked.remote.as_deref(), Some("origin"));
    assert_eq!(looked.base, "trunk");
    assert_eq!(looked.repository, Some(parsed("forge.example/acme/widget")));
    // As for a session of the coordinating role that the Slayer opens.
    assert_eq!((looked.harness.as_str(), looked.yolo), ("agent", true));
    assert_eq!(looked.harnesses, ["agent", "other"]);
    assert_eq!(looked.refused, None);
    // Nothing is opened, kept or added by it.
    assert_eq!(f.projects.mux().started(), []);
    assert_eq!(f.kept(), [""; 0]);
    assert_eq!(
        f.call(Verb::ProjectList {}),
        Ok(Reply::Projects { projects: vec![] })
    );
}

#[test]
fn the_main_line_is_main_where_nobody_says_another() {
    let f = field();
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "work/quiet".to_owned(),
            remotes: vec![("origin".to_owned(), ORIGIN.to_owned())],
            ..Made::default()
        },
    );
    assert_eq!(f.look("~/work/quiet").expect("a checkout").base, "main");
}

#[test]
fn the_prefix_of_an_old_store_is_the_key_and_a_key_that_is_taken_is_said() {
    let f = field();
    let old = MadeOld {
        in_bare: false,
        prefix: Some("wd".to_owned()),
        beads: Some(41),
    };
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "work/old".to_owned(),
            old: Some(old),
            ..widget()
        },
    );

    let looked = f.look("~/work/old").expect("a checkout");
    assert_eq!(looked.key, Some(parsed("wd")));
    assert_eq!(looked.key_problem, None);
    let found = looked.checkout.old.expect("the old store");
    assert_eq!(
        (found.prefix.as_deref(), found.beads),
        (Some("wd"), Some(41))
    );

    // A key the Slayer would rather have is looked at in its place.
    let other = Verb::OnboardLook {
        path: "~/work/old".to_owned(),
        arena: None,
        key: Some(parsed("gadget")),
    };
    let Ok(Reply::OnboardLook(looked)) = f.call(other) else {
        panic!("no look");
    };
    assert_eq!(
        (looked.key.clone(), looked.key_problem.clone()),
        (Some(parsed("gadget")), None)
    );

    // The key of a Project that is there is proposed, and said to be taken.
    f.declare("wd");
    let looked = f.look("~/work/old").expect("a checkout");
    assert_eq!(looked.key, Some(parsed("wd")));
    let problem = looked.key_problem.expect("it is taken");
    assert_eq!(problem, "there is a Project wd already: choose another key");
    // And so is one another repository is being onboarded under.
    f.open("~/work/widget").expect("it opens");
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "elsewhere/widget".to_owned(),
            ..widget()
        },
    );
    let problem = f
        .look("~/elsewhere/widget")
        .expect("a checkout")
        .key_problem;
    assert_eq!(
        problem.as_deref(),
        Some(
            "an onboarding session for widget is open, for /home/tester/work/widget on the arena ganymede: choose another key"
        )
    );
}

#[test]
fn a_name_that_is_no_key_is_said_and_nothing_is_proposed() {
    let f = field();
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "work/site".to_owned(),
            remotes: vec![(
                "origin".to_owned(),
                "git@forge.example:acme/web.site.git".to_owned(),
            )],
            ..Made::default()
        },
    );

    let looked = f.look("~/work/site").expect("a checkout");

    assert_eq!(looked.key, None);
    let problem = looked.key_problem.expect("no key");
    assert!(
        problem.starts_with("\"web.site\" is no key: name one, short and in lowercase"),
        "{problem}"
    );
    // Without a key nothing opens, and with one it does.
    let (refused, message) = code(f.open("~/work/site"));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(message.contains("\"web.site\" is no key"), "{message}");
    let named = OnboardAsk {
        key: Some(parsed("site")),
        ..ask("~/work/site")
    };
    assert_eq!(f.open_with(named).expect("it opens").key, parsed("site"));
}

#[test]
fn a_repository_without_a_remote_and_a_bare_one_are_shown_and_not_opened() {
    let f = field();
    let checkouts = f.projects.checkouts();
    checkouts.make(
        &ganymede(),
        Made {
            dir: "work/lonely".to_owned(),
            ..Made::default()
        },
    );
    checkouts.make(
        &ganymede(),
        Made {
            dir: "srv/widget.git".to_owned(),
            layout: Layout::Bare,
            ..widget()
        },
    );

    let lonely = f.look("~/work/lonely").expect("it is a repository");
    let why = lonely.refused.expect("a Project needs a remote");
    assert_eq!(
        why,
        "this repository has no remote, and a Project needs one: its work lands there. Add one \
         with `git remote add origin <address>` and look again"
    );
    assert_eq!(lonely.remote, None);
    let bare = f.look("~/srv/widget.git").expect("it is a repository");
    let why = bare.refused.expect("there are no files");
    assert!(
        why.starts_with("this is a bare repository: it has no files to work in"),
        "{why}"
    );

    for path in ["~/work/lonely", "~/srv/widget.git"] {
        let (refused, message) = code(f.open(path));
        assert_eq!(refused, ErrorCode::NoCheckout, "{path}");
        assert!(message.starts_with("this "), "{message}");
    }
    assert_eq!(f.projects.mux().started(), []);
    assert_eq!(f.kept(), [""; 0]);
}

#[test]
fn what_is_no_checkout_is_refused_in_plain_words() {
    let f = field();
    f.projects.checkouts().dir(&ganymede(), "notes");

    let (refused, message) = code(f.look("~/notes"));
    assert_eq!(refused, ErrorCode::NoCheckout);
    assert!(
        message.contains("/home/tester/notes on the arena ganymede is no git checkout"),
        "{message}"
    );
    let (refused, message) = code(f.look("work/widget"));
    assert_eq!(refused, ErrorCode::NoCheckout);
    assert!(message.contains("no absolute path"), "{message}");
    assert_eq!(code(f.open("~/nothing")).0, ErrorCode::NoCheckout);

    // An Arena that cannot be asked is not a path that holds nothing.
    f.projects
        .checkouts()
        .away(&ganymede(), Some("the line is cut"));
    let (refused, message) = code(f.look("~/work/widget"));
    assert_eq!(refused, ErrorCode::Unavailable);
    assert!(message.contains("the line is cut"), "{message}");

    // An Arena no onboarding session runs in.
    let elsewhere = Verb::OnboardLook {
        path: "~/work/widget".to_owned(),
        arena: Some(triton()),
        key: None,
    };
    let (refused, message) = code(f.call(elsewhere));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(
        message.contains("triton") && message.contains("ganymede"),
        "{message}"
    );
}

#[test]
fn a_daemon_that_opens_no_onboarding_session_says_why() {
    let (projects, tokens, proof) = empty();
    let mut api = Api::new(projects, tokens, proof.clone(), Settings::default());
    let slayer = login(&mut api, &proof, T0);
    let look = Verb::OnboardLook {
        path: "~/work/widget".to_owned(),
        arena: None,
        key: None,
    };
    let answer = api.handle(&Request::new(look), &slayer, t(1)).into_result();
    let (refused, message) = code(answer);
    assert_eq!(refused, ErrorCode::Unavailable);
    assert!(message.contains("no arena"), "{message}");
}

#[test]
fn an_opening_starts_one_session_in_the_checkout_and_asks_the_app_to_show_it() {
    let f = field();
    f.projects.mux().shows(&ganymede(), &["the app"]);
    let asked = OnboardAsk {
        asked_from: Some("terminal:7".to_owned()),
        ..ask("~/work/widget/src")
    };

    let opened = f.open_with(asked).expect("it opens");

    let id = summon(&parsed("widget"));
    assert_eq!(opened.key, parsed("widget"));
    assert_eq!(opened.summon, id);
    assert_eq!(opened.summon.to_string(), "0:onboard:onboard@widget");
    assert_eq!(opened.arena, ganymede());
    assert_eq!(opened.path, "/home/tester/work/widget");
    let choice = Choice {
        interactive: true,
        harness: "agent".to_owned(),
        yolo: true,
    };
    assert_eq!(opened.started, Some(choice.clone()));
    assert_eq!(
        opened.shown,
        ShownView::Yes {
            apps: vec!["the app".to_owned()]
        }
    );

    let mux = f.projects.mux();
    assert_eq!(mux.started(), [(ganymede(), id.clone())]);
    let launched = mux.launched(&ganymede(), &id).expect("launched");
    assert_eq!(launched.seat, seat(&parsed("widget")));
    assert_eq!(launched.role.as_str(), "onboard");
    assert_eq!(launched.brief, id);
    // In the checkout itself, with what the Slayer would get for the
    // coordinating role, and with its first text.
    assert_eq!(launched.run.dir, Some("/home/tester/work/widget".into()));
    assert_eq!(launched.run.opened, Some(choice));
    let first = launched.run.first.expect("its first text");
    for line in [
        "- key: widget\n",
        "- remote: git@forge.example:acme/widget.git (origin)\n",
        "- base: trunk\n",
    ] {
        assert!(first.contains(line), "{line:?} is not in:\n{first}");
    }
    assert!(first.contains("`maykr guide onboard`"), "{first}");
    // It holds no seat: no token is minted, and none is handed over.
    assert!(launched.run.token.is_none());
    assert_eq!(f.tokens.sessions().expect("the sessions"), []);
    assert_eq!(
        mux.switched(),
        [(ganymede(), id, Some("terminal:7".to_owned()))]
    );
    // The daemon keeps one record of it, and no Project comes of it.
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].key.as_str(), kept[0].since), ("widget", t(1)));
    assert_eq!(
        kept[0].path,
        std::path::PathBuf::from("/home/tester/work/widget")
    );
    assert_eq!(
        (kept[0].remote.as_str(), kept[0].base.as_str()),
        (ORIGIN, "trunk")
    );
    assert_eq!(
        f.call(Verb::ProjectList {}),
        Ok(Reply::Projects { projects: vec![] })
    );
    assert_eq!(f.projects.declared(&parsed("widget")), None);
}

#[test]
fn what_the_slayer_chose_wins_each_by_itself() {
    let f = field();
    let old = MadeOld {
        in_bare: false,
        prefix: Some("wd".to_owned()),
        beads: None,
    };
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "work/old".to_owned(),
            old: Some(old),
            ..widget()
        },
    );
    let chosen = OnboardAsk {
        arena: Some(ganymede()),
        key: Some(parsed("gadget")),
        // By its name, as the box has it; an address is taken too.
        remote: Some("fork".to_owned()),
        base: Some("stable".to_owned()),
        old_beads: Some(false),
        harness: Some("other".to_owned()),
        yolo: Some(false),
        ..ask("~/work/old")
    };

    let opened = f.open_with(chosen).expect("it opens");

    assert_eq!(opened.key, parsed("gadget"));
    let other = Choice {
        interactive: true,
        harness: "other".to_owned(),
        yolo: false,
    };
    assert_eq!(opened.started, Some(other));
    let launched = f
        .projects
        .mux()
        .launched(&ganymede(), &opened.summon)
        .expect("launched");
    let first = launched.run.first.expect("its first text");
    assert!(first.contains("- key: gadget\n"), "{first}");
    assert!(
        first.contains(&format!("- remote: {FORK} (fork)\n")),
        "{first}"
    );
    assert!(first.contains("- base: stable\n"), "{first}");
    assert!(
        first.contains("- old beads: no: the old store in /home/tester/work/old stays"),
        "{first}"
    );
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].old, None);

    // Left open, the old beads come along where there is a store.
    assert!(f.close("gadget"));
    let opened = f.open("~/work/old").expect("it opens");
    assert_eq!(opened.key, parsed("wd"));
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].old, Some("/home/tester/work/old".into()));
    let launched = f
        .projects
        .mux()
        .launched(&ganymede(), &opened.summon)
        .expect("launched");
    assert!(
        launched
            .run
            .first
            .expect("its text")
            .contains("--adopt-from /home/tester/work/old\n")
    );
    // An address of a remote of the checkout names it as well.
    assert!(f.close("wd"));
    let by_address = OnboardAsk {
        remote: Some(FORK.to_owned()),
        ..ask("~/work/old")
    };
    f.open_with(by_address).expect("it opens");
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].remote, FORK);
}

#[test]
fn what_cannot_be_is_said_and_nothing_opens() {
    let f = field();
    f.declare("taken");
    let wrong = |change: fn(&mut OnboardAsk)| {
        let mut asked = ask("~/work/widget");
        change(&mut asked);
        code(f.open_with(asked))
    };

    let (refused, message) = wrong(|asked| asked.key = Some(parsed("taken")));
    assert_eq!(refused, ErrorCode::InUse);
    assert_eq!(
        message,
        "there is a Project taken already: choose another key"
    );
    let (refused, message) = wrong(|asked| asked.remote = Some("upstream".to_owned()));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(
        message.contains("no remote upstream") && message.contains("fork, origin"),
        "{message}"
    );
    let (refused, message) = wrong(|asked| asked.old_beads = Some(true));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(message.contains("has no old store"), "{message}");
    let (refused, message) = wrong(|asked| asked.harness = Some("third".to_owned()));
    assert_eq!(refused, ErrorCode::NoHarness);
    assert!(
        message.contains("third may not run: no program."),
        "{message}"
    );
    assert!(message.contains("agent, other"), "{message}");
    let (refused, _) = wrong(|asked| asked.base = Some(" ".to_owned()));
    assert_eq!(refused, ErrorCode::BadRequest);

    assert_eq!(f.projects.mux().started(), []);
    assert_eq!(f.kept(), [""; 0]);
}

#[test]
fn a_second_opening_for_the_same_checkout_goes_to_the_session_that_is_open() {
    let f = field();
    let first = f.open("~/work/widget").expect("it opens");

    // From anywhere inside the checkout, and whatever is chosen this time.
    let again = OnboardAsk {
        harness: Some("other".to_owned()),
        ..ask("/home/tester/work/widget/src")
    };
    let second = f.open_with(again).expect("the one that is open");

    assert_eq!(second.summon, first.summon);
    assert_eq!(second.started, None);
    let mux = f.projects.mux();
    assert_eq!(mux.started().len(), 1);
    assert_eq!(mux.switched().len(), 2);
    assert_eq!(f.kept(), ["widget"]);
}

#[test]
fn one_checkout_has_one_session_and_one_key_has_one_checkout() {
    let f = field();
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "elsewhere/widget".to_owned(),
            ..widget()
        },
    );
    f.open("~/work/widget").expect("it opens");

    // The same checkout under another key.
    let other_key = OnboardAsk {
        key: Some(parsed("gadget")),
        ..ask("~/work/widget")
    };
    let (refused, message) = code(f.open_with(other_key));
    assert_eq!(refused, ErrorCode::InUse);
    assert_eq!(
        message,
        "/home/tester/work/widget is being onboarded as widget: go to that session, or end it \
         with `maykr onboard close widget`"
    );
    // The same key for another checkout.
    let (refused, message) = code(f.open("~/elsewhere/widget"));
    assert_eq!(refused, ErrorCode::InUse);
    assert!(
        message
            .starts_with("an onboarding session for widget is open, for /home/tester/work/widget"),
        "{message}"
    );

    assert_eq!(f.projects.mux().started().len(), 1);
    assert_eq!(f.kept(), ["widget"]);
}

#[test]
fn a_session_that_could_not_be_started_leaves_nothing_behind() {
    let f = field();
    f.projects.mux().make_unreachable(&ganymede());

    let (refused, message) = code(f.open("~/work/widget"));

    assert_eq!(refused, ErrorCode::Unavailable);
    assert!(message.contains("ganymede"), "{message}");
    assert_eq!(f.kept(), [""; 0]);
    // And it opens once the Arena is back.
    f.projects.mux().make_reachable(&ganymede());
    assert!(f.open("~/work/widget").is_ok());
}

#[test]
fn records_that_cannot_be_kept_open_nothing() {
    let f = field();
    f.projects.onboardings().fail_with(Some("the disk is full"));

    let (refused, message) = code(f.open("~/work/widget"));

    assert_eq!(refused, ErrorCode::Unavailable);
    assert!(message.contains("the disk is full"), "{message}");
    assert_eq!(f.projects.mux().started(), []);
}

#[test]
fn it_is_listed_without_any_project_and_can_be_looked_at_and_gone_to() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");

    let Ok(Reply::Sessions {
        arenas,
        sessions,
        problems,
    }) = f.call(Verb::Sessions {})
    else {
        panic!("no sessions");
    };
    assert_eq!(problems, []);
    assert_eq!(arenas.len(), 1);
    assert_eq!(
        (arenas[0].arena.clone(), arenas[0].running),
        (ganymede(), Some(1))
    );
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].seat, seat(&parsed("widget")));
    assert_eq!(sessions[0].summon, opened.summon);

    let which = WhichSession::Seat(seat(&parsed("widget")));
    let shown = f.call(Verb::SessionShow {
        session: which.clone(),
    });
    let Ok(Reply::SessionShown { session, .. }) = shown else {
        panic!("not shown: {shown:?}");
    };
    assert_eq!(session.summon, opened.summon);
    let switch = Verb::SessionSwitch {
        session: which,
        asked_from: Some("terminal:2".to_owned()),
    };
    let Ok(Reply::SessionSwitched(switched)) = f.call(switch) else {
        panic!("not switched");
    };
    assert_eq!(
        (switched.arena.clone(), switched.summon.clone()),
        (ganymede(), opened.summon.clone())
    );
    let last = f.projects.mux().switched().pop().expect("a switch");
    assert_eq!(
        last,
        (ganymede(), opened.summon, Some("terminal:2".to_owned()))
    );
    // One that is not there is not found, and no Project is asked for.
    let none = Verb::SessionShow {
        session: WhichSession::Seat(seat(&parsed("gadget"))),
    };
    assert_eq!(code(f.call(none)).0, ErrorCode::NoSuchSession);
}

#[test]
fn closing_stops_the_session_and_nothing_of_it_stays() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");

    assert!(f.close("widget"));

    assert_eq!(f.projects.mux().stopped(), [(ganymede(), opened.summon)]);
    assert_eq!(f.state("widget"), SessionState::Absent);
    assert_eq!(f.kept(), [""; 0]);
    // Twice is once, and a key that never had one is fine.
    assert!(!f.close("widget"));
    assert!(!f.close("never"));
    assert_eq!(f.projects.mux().stopped().len(), 1);
    // The checkout and the key are free again.
    assert!(f.open("~/work/widget").expect("it opens").started.is_some());
}

#[test]
fn a_session_that_does_not_stop_keeps_its_record() {
    let f = field();
    f.open("~/work/widget").expect("it opens");
    f.projects.mux().stops_nothing(&ganymede(), true);

    let (refused, _) = code(f.call(Verb::OnboardClose {
        key: parsed("widget"),
    }));

    assert_eq!(refused, ErrorCode::Unavailable);
    assert_eq!(f.kept(), ["widget"]);
}

#[test]
fn a_session_that_ended_by_itself_is_forgotten_with_its_record() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");
    assert_eq!(f.tend(2), None);
    assert_eq!(f.kept(), ["widget"]);

    f.projects.mux().end(&ganymede(), &opened.summon);
    let line = f.tend(3).expect("something ended");

    assert_eq!(
        line,
        "the onboarding session of widget has ended: nothing of it is kept"
    );
    assert_eq!(f.projects.mux().forgotten(), [(ganymede(), opened.summon)]);
    assert_eq!(f.state("widget"), SessionState::Absent);
    assert_eq!(f.kept(), [""; 0]);
    assert_eq!(f.tend(4), None);
}

#[test]
fn a_tab_closed_by_hand_is_noticed_after_the_time_every_session_gets() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");
    let mux = f.projects.mux();

    // Gone without a stop of the daemon's: it may be back.
    mux.close_in_app(&ganymede(), &opened.summon);
    assert_eq!(f.tend(10), None);
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].gone_since, Some(t(10)));
    assert_eq!(f.tend(10 + HIDDEN - 1), None);
    assert_eq!(f.kept(), ["widget"]);
    // It is back: the time counts anew the next time.
    mux.undo_close(&ganymede(), &opened.summon);
    assert_eq!(f.tend(10 + HIDDEN), None);
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].gone_since, None);

    mux.close_in_app(&ganymede(), &opened.summon);
    assert_eq!(f.tend(200), None);
    let line = f.tend(200 + HIDDEN).expect("it is gone for good");
    assert_eq!(
        line,
        "the onboarding session of widget is gone: nothing of it is kept"
    );
    assert_eq!(f.kept(), [""; 0]);
    // Whatever was left of it is stopped, so that its directory goes.
    assert_eq!(
        mux.told_to_stop().last(),
        Some(&(ganymede(), opened.summon))
    );
}

#[test]
fn a_session_whose_tab_was_closed_is_not_opened_a_second_time_while_it_may_come_back() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");
    let mux = f.projects.mux();
    mux.close_in_app(&ganymede(), &opened.summon);

    // Its program runs on: a second one would work in the same checkout.
    let (refused, message) = code(f.open("~/work/widget"));
    assert_eq!(refused, ErrorCode::InUse);
    assert!(
        message.contains("its tab may have been closed by hand"),
        "{message}"
    );
    assert_eq!(mux.started().len(), 1);
    // A close says that it is hidden, and keeps the record for that time.
    let closed = f.call_at(
        Verb::OnboardClose {
            key: parsed("widget"),
        },
        t(20),
    );
    let hidden = Reply::OnboardClosed {
        key: parsed("widget"),
        was_open: true,
        hidden: true,
    };
    assert_eq!(closed, Ok(hidden));
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!(kept[0].gone_since, Some(t(20)));
    // When the time is over the close lets go of it, as the daemon would.
    let closed = f.call_at(
        Verb::OnboardClose {
            key: parsed("widget"),
        },
        t(20 + HIDDEN),
    );
    let gone = Reply::OnboardClosed {
        key: parsed("widget"),
        was_open: true,
        hidden: false,
    };
    assert_eq!(closed, Ok(gone));
    assert_eq!(f.kept(), [""; 0]);
}

#[test]
fn an_arena_that_does_not_answer_ends_no_session() {
    let f = field();
    f.open("~/work/widget").expect("it opens");
    f.projects
        .mux()
        .refuses_lists(&ganymede(), Some("the server is away"));

    assert_eq!(f.tend(10), None);
    assert_eq!(f.tend(10 + 2 * HIDDEN), None);

    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!((kept.len(), kept[0].gone_since), (1, None));
}

#[test]
fn a_record_without_a_session_goes_like_one_whose_tab_was_closed() {
    // The daemon died between the record and the start.
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");
    f.projects.mux().vanish(&ganymede(), &opened.summon);

    assert_eq!(f.tend(10), None);
    assert!(f.tend(10 + HIDDEN).is_some());
    assert_eq!(f.kept(), [""; 0]);
}

#[test]
fn when_the_project_is_there_the_session_goes_on_and_is_listed_with_it() {
    let f = field();
    let opened = f.open("~/work/widget").expect("it opens");

    // What `maykr onboard --apply` does, from inside the session.
    f.declare("widget");
    for second in 2..6 {
        let beat = f.api().beat(t(second));
        for (project, done) in beat.projects {
            done.unwrap_or_else(|error| panic!("{project}: {error}"));
        }
        assert_eq!(f.tend(second), None);
    }

    // The engine of the Project leaves it alone.
    assert_eq!(f.state("widget"), SessionState::Running);
    assert_eq!(f.projects.mux().stopped(), []);
    assert_eq!(f.kept(), ["widget"]);
    let about = Request::new(Verb::Sessions {}).in_project(parsed("widget"));
    let listed = f.api().handle(&about, &f.slayer, t(6)).into_result();
    let Ok(Reply::Sessions { sessions, .. }) = listed else {
        panic!("no sessions");
    };
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].summon, opened.summon);
    // The Slayer goes to it as before, and has the coordinating role
    // opened beside it.
    let switch = Verb::SessionSwitch {
        session: WhichSession::Summon(opened.summon.clone()),
        asked_from: None,
    };
    assert!(matches!(f.call(switch), Ok(Reply::SessionSwitched(_))));
    let about = Request::new(opening("uac")).in_project(parsed("widget"));
    let uac = f.api().handle(&about, &f.slayer, t(7)).into_result();
    assert!(matches!(uac, Ok(Reply::SeatOpened(_))), "{uac:?}");
    assert_eq!(f.state("widget"), SessionState::Running);
    // And it ends as before.
    assert!(f.close("widget"));
    assert_eq!(f.kept(), [""; 0]);
}

#[test]
fn a_session_of_a_seat_opens_and_closes_no_onboarding_session() {
    let w = super::world();
    w.projects.onboards_in(&ganymede(), may());
    w.projects.checkouts().make(&ganymede(), widget());
    let session = w.sentinel_at_work(&w.one);
    let key: ProjectKey = parsed("widget");
    for verb in [
        Verb::OnboardLook {
            path: "~/work/widget".to_owned(),
            arena: None,
            key: None,
        },
        Verb::OnboardOpen {
            ask: ask("~/work/widget"),
        },
        Verb::OnboardClose { key },
    ] {
        assert_eq!(w.refused(&session, verb), ErrorCode::NotSlayer);
    }
    assert_eq!(w.projects.checkouts().looks(), 0);
}

#[test]
fn a_session_of_a_seat_does_not_read_the_screen_of_an_onboarding_session() {
    let w = super::world();
    w.projects.onboards_in(&ganymede(), may());
    w.projects.checkouts().make(&ganymede(), widget());
    let open = Verb::OnboardOpen {
        ask: ask("~/work/widget"),
    };
    w.call(&w.slayer(), open).expect("it opens");
    let session = w.sentinel_at_work(&w.one);

    // It works for the Slayer, in no Project: what stands there is not for
    // a seat of another one.
    let show = |which| Verb::SessionShow { session: which };
    let by_seat = WhichSession::Seat(seat(&parsed("widget")));
    let by_summon = WhichSession::Summon(summon(&parsed("widget")));
    for which in [by_seat, by_summon] {
        assert_eq!(
            w.refused(&session, show(which.clone())),
            ErrorCode::OtherProject
        );
        w.call(&w.slayer(), show(which)).expect("the Slayer looks");
    }
}

#[test]
fn one_key_has_one_checkout_on_all_arenas() {
    let f = field();
    f.projects.onboards_in(&triton(), may());
    f.projects.checkouts().make(&triton(), widget());
    f.open("~/work/widget").expect("it opens");

    // The same path on another host is another checkout.
    let there = OnboardAsk {
        arena: Some(triton()),
        ..ask("~/work/widget")
    };
    let (refused, message) = code(f.open_with(there));

    assert_eq!(refused, ErrorCode::InUse);
    assert_eq!(
        message,
        "an onboarding session for widget is open, for /home/tester/work/widget on the arena \
         ganymede: choose another key"
    );
    let kept = f.projects.onboardings().list().expect("the records");
    assert_eq!((kept.len(), &kept[0].arena), (1, &ganymede()));
    assert_eq!(f.projects.mux().started().len(), 1);
}

#[test]
fn an_address_with_a_secret_in_it_is_not_shown_and_not_taken() {
    let f = field();
    let secret = "https://me:s3cret@forge.example/acme/gadget.git";
    f.projects.checkouts().make(
        &ganymede(),
        Made {
            dir: "work/gadget".to_owned(),
            remotes: vec![
                ("fork".to_owned(), FORK.to_owned()),
                ("origin".to_owned(), secret.to_owned()),
            ],
            ..widget()
        },
    );

    let looked = f.look("~/work/gadget").expect("a checkout");

    let shown = format!("{looked:?}");
    assert!(!shown.contains("s3cret"), "{shown}");
    let origin = &looked.checkout.remotes[1];
    assert_eq!(origin.url, "https://me:***@forge.example/acme/gadget.git");
    assert_eq!(looked.key, Some(parsed("gadget")));
    // It would stand in the first message of the session, where every
    // program of the host reads it, and in the files of the Project.
    let (refused, message) = code(f.open("~/work/gadget"));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(
        message.contains("the address of the remote origin holds a secret")
            && message.contains("git remote set-url origin")
            && !message.contains("s3cret"),
        "{message}"
    );
    assert_eq!(f.kept(), [""; 0]);
    // The other remote has none.
    let fork = OnboardAsk {
        remote: Some("fork".to_owned()),
        ..ask("~/work/gadget")
    };
    assert!(f.open_with(fork).is_ok());
}

#[test]
fn a_main_line_that_reads_as_a_flag_is_refused() {
    let f = field();
    let flag = OnboardAsk {
        base: Some("--apply".to_owned()),
        ..ask("~/work/widget")
    };
    let (refused, message) = code(f.open_with(flag));
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(message.contains("begins with a dash"), "{message}");
}

#[test]
fn a_start_nobody_can_tell_of_keeps_its_record_when_the_session_runs() {
    let f = field();
    let mux = f.projects.mux();
    mux.starts_without_a_word(&ganymede(), true);

    let (refused, message) = code(f.open("~/work/widget"));

    assert_eq!(refused, ErrorCode::Unavailable);
    assert!(message.contains("open it again to go there"), "{message}");
    assert_eq!(f.kept(), ["widget"]);
    // The same again goes there, and nothing is started twice.
    mux.starts_without_a_word(&ganymede(), false);
    let again = f.open("~/work/widget").expect("the one that runs");
    assert_eq!(again.started, None);
    assert_eq!(mux.started().len(), 1);
}

#[test]
fn a_start_that_failed_leaves_no_directory_behind() {
    let f = field();
    let mux = f.projects.mux();
    mux.starts_nothing(&ganymede(), true);

    assert_eq!(code(f.open("~/work/widget")).0, ErrorCode::Unavailable);

    assert_eq!(f.kept(), [""; 0]);
    // What was laid out for the start goes with a stop.
    assert_eq!(
        mux.told_to_stop(),
        [(ganymede(), summon(&parsed("widget")))]
    );
}

#[test]
fn the_project_may_get_another_key_than_the_session_has() {
    // The old ids turned out to begin with another word than the key that
    // was chosen, and the Slayer takes that word.
    let f = field();
    f.open("~/work/widget").expect("it opens");

    f.declare("wd");

    assert_eq!(f.tend(2), None);
    assert_eq!(f.kept(), ["widget"]);
    let about = Request::new(opening("uac")).in_project(parsed("wd"));
    let uac = f.api().handle(&about, &f.slayer, t(3)).into_result();
    assert!(matches!(uac, Ok(Reply::SeatOpened(_))), "{uac:?}");
    assert!(f.close("widget"));
    assert_eq!(f.kept(), [""; 0]);
    assert_eq!(f.projects.mux().running().len(), 1);
}
