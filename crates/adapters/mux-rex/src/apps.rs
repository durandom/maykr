//! In which apps a session is shown, and what came of asking them.
//!
//! An app of rex is where a person looks at the server. Bringing a session
//! before them is asking an app to go to its window. Which app is asked is a
//! setting of the mux, and no guess: every app of a host is attached to
//! every session of its server, and rex has no field for what an app shows
//! or where a key was pressed.
//!
//! ```text
//! nothing set     every app that is connected
//! labels named    the apps that carry one of them, and no other
//! no label named  no app
//! ```
//!
//! The choice (`choose`) and what is said of the outcome (`answer`) are
//! worked out here, from what the script read and from what each app
//! answered. The script asks whom it is told to ask.

use maykr_core::{ArenaName, Switched};
use serde::Deserialize;

/// The most bytes rex takes for the label of a client.
pub(crate) const LABEL_MAX: usize = 64;

/// What a client that is an app says it is.
const APP: &str = "app";

/// The state of a client whose connection is down, while the server still
/// waits for it to come back. A state the server does not give, or one this
/// adapter does not know, is a connection that stands: so its documentation
/// has it.
const LOST: &str = "lost";

/// Which apps are asked to show a session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Setting {
    /// Nothing was set: every app that is connected.
    #[default]
    Every,
    /// The apps that carry one of these labels, and no other. None named:
    /// no app.
    Named(Vec<String>),
}

impl Setting {
    /// The setting that names these labels. A label is the text a person
    /// gave the app, sign for sign, as the server keeps it: without the
    /// blanks at its ends, which the server takes off. One that no app can
    /// carry is refused, because it would never be found: an empty one, one
    /// with a control character, one longer than the server takes.
    pub(crate) fn named<S: AsRef<str>>(labels: &[S]) -> Result<Self, String> {
        let mut named: Vec<String> = Vec::new();
        for label in labels {
            let label = label.as_ref().trim();
            if label.is_empty() {
                return Err("the label of an app is empty".to_owned());
            }
            if label.chars().any(char::is_control) {
                return Err(format!(
                    "the label {label:?} of an app holds a control character"
                ));
            }
            if label.len() > LABEL_MAX {
                return Err(format!(
                    "the label {label:?} of an app is {} bytes long, more than the {LABEL_MAX} an \
                     app can carry",
                    label.len()
                ));
            }
            // Each once: an app is asked once.
            if !named.iter().any(|known| known == label) {
                named.push(label.to_owned());
            }
        }
        Ok(Self::Named(named))
    }
}

/// A client of the server, as the script read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Client {
    pub id: String,
    /// What sort of client it says it is: `app` for an app.
    pub kind: Option<String>,
    /// The name a person gave it.
    pub label: Option<String>,
    /// The program, as it names itself.
    pub name: Option<String>,
    /// `lost` while its connection is down and the server still waits for
    /// it to come back.
    pub state: Option<String>,
}

impl Client {
    /// It is an app, and its connection stands.
    fn is_an_app_there(&self) -> bool {
        self.kind.as_deref() == Some(APP) && self.state.as_deref() != Some(LOST)
    }

    /// The label a person gave it, when they gave it one.
    fn label(&self) -> Option<&str> {
        self.label.as_deref().filter(|label| !label.is_empty())
    }

    /// What an answer calls it: its label, else its program and the end of
    /// the name the server gave it.
    fn called(&self) -> String {
        if let Some(label) = self.label() {
            return label.to_owned();
        }
        let program = self.name.as_deref().filter(|name| !name.is_empty());
        let signs = self.id.chars().count();
        let end: String = self.id.chars().skip(signs.saturating_sub(8)).collect();
        format!("{} {end}", program.unwrap_or(APP))
    }
}

/// An app that is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct App {
    pub id: String,
    /// What an answer calls it.
    pub name: String,
}

/// Whom a setting picks among the clients of a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Chosen {
    /// The apps to ask, in the order they are asked.
    pub ask: Vec<App>,
    /// The labels the setting names that no connected app carries.
    pub missing: Vec<String>,
    /// The connected apps the setting leaves out.
    pub others: Vec<String>,
}

/// What an app that was asked did, as the script gives it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Outcome {
    pub client: String,
    /// The app answered the request, and its answer was no refusal. That is
    /// all rex tells: the server hands on what the app answers, and an app
    /// answers that it performed the action. No request reads back what an
    /// app shows, so "went" is never "a person sees it".
    #[serde(default)]
    pub went: bool,
    /// What the server said instead.
    pub error: Option<String>,
}

/// The one rule for which apps follow.
///
/// Only a client that says it is an app counts, and only while its
/// connection stands. Nothing set: all of them, in the order the server
/// lists them. Labels named: for each label in its order, every app that
/// carries it, sign for sign. No other is asked.
pub(crate) fn choose(setting: &Setting, clients: &[Client]) -> Chosen {
    let apps: Vec<&Client> = clients
        .iter()
        .filter(|client| client.is_an_app_there())
        .collect();
    let asked = |client: &&Client| App {
        id: client.id.clone(),
        name: client.called(),
    };
    let Setting::Named(labels) = setting else {
        return Chosen {
            ask: apps.iter().map(asked).collect(),
            ..Chosen::default()
        };
    };
    let mut chosen = Chosen::default();
    for label in labels {
        let carry = |client: &&&Client| client.label() == Some(label.as_str());
        let before = chosen.ask.len();
        chosen.ask.extend(apps.iter().filter(carry).map(asked));
        if chosen.ask.len() == before {
            chosen.missing.push(label.clone());
        }
    }
    let named = |client: &&&Client| {
        let label = client.label();
        label.is_some_and(|label| labels.iter().any(|named| named == label))
    };
    let left_out = apps.iter().filter(|client| !named(client));
    chosen.others = left_out.map(|client| client.called()).collect();
    chosen
}

/// What a switch answers, from whom the setting picked and what each of
/// them did. `outcomes` is empty when nobody was asked.
pub(crate) fn answer(
    arena: &ArenaName,
    setting: &Setting,
    chosen: &Chosen,
    outcomes: &[Outcome],
) -> Switched {
    let outcome = |app: &App| outcomes.iter().find(|outcome| outcome.client == app.id);
    // An app went when it answered its request and did not refuse, which
    // the script saw. One that gave no answer in its time may still go
    // later: that is no yes.
    let went = |app: &&App| outcome(app).is_some_and(|outcome| outcome.went);
    let apps: Vec<String> = chosen.ask.iter().filter(went).map(name).collect();
    if !apps.is_empty() {
        return Switched::Yes { apps };
    }
    let mut why: Vec<String> = Vec::new();
    for app in &chosen.ask {
        let reason = match outcome(app) {
            None => "was not asked".to_owned(),
            Some(Outcome {
                error: Some(said), ..
            }) => refusal(said),
            Some(_) => "did not say that it went".to_owned(),
        };
        why.push(format!("the app {} {reason}", app.name));
    }
    match chosen.missing.as_slice() {
        [] => {}
        [one] => why.push(format!(
            "the app {one} is not connected to the mux of {arena}"
        )),
        [most @ .., last] => why.push(format!(
            "the apps {} and {last} are not connected to the mux of {arena}",
            most.join(", ")
        )),
    }
    if why.is_empty() {
        why.push(match setting {
            Setting::Every => format!("no app is connected to the mux of {arena}"),
            Setting::Named(_) => "no app is asked: the setting of this mux names none".to_owned(),
        });
    }
    Switched::No {
        why: why.join("; "),
    }
}

fn name(app: &App) -> String {
    app.name.clone()
}

/// Why an app did not go, in a person's words, from what the server said.
///
/// The server words a refusal as `<what failed> failed: <message>
/// (status=<number> code=<code>)`. Anything else is given as it stands.
pub(crate) fn refusal(said: &str) -> String {
    let said = said.trim();
    let coded = || {
        let (before, status) = said.strip_suffix(')')?.rsplit_once(" (status=")?;
        let (_, code) = status.split_once(" code=")?;
        let message = before.split_once(" failed: ");
        Some((message.map_or(before, |(_, message)| message).trim(), code))
    };
    match coded() {
        Some((_, "timeout")) => "did not answer in time".to_owned(),
        Some((message, "refused")) => format!("refused: {message}"),
        Some((message, "not_supported")) => format!("cannot do it: {message}"),
        Some((message, "client_unavailable")) => format!("cannot be asked now: {message}"),
        Some((_, "not_found")) => "is no longer connected".to_owned(),
        Some((message, code)) => format!("failed: {message} ({code})"),
        None if said.is_empty() => "failed: it said nothing".to_owned(),
        None => format!("failed: {said}"),
    }
}

/// What a mux says of the apps of an Arena, for whoever checks a setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Apps {
    /// The labels the setting names. `None`: nothing is set, and every app
    /// that is connected is asked.
    pub named: Option<Vec<String>>,
    /// The apps a switch would ask now, by the names an answer gives them.
    pub asked: Vec<String>,
    /// The labels the setting names that no connected app carries.
    pub missing: Vec<String>,
    /// The connected apps the setting leaves out.
    pub others: Vec<String>,
}

impl Apps {
    pub(crate) fn new(setting: &Setting, chosen: Chosen) -> Self {
        Self {
            named: match setting {
                Setting::Every => None,
                Setting::Named(labels) => Some(labels.clone()),
            },
            asked: chosen.ask.iter().map(name).collect(),
            missing: chosen.missing,
            others: chosen.others,
        }
    }

    /// The same in lines for a person: the setting first, then what is
    /// connected.
    pub fn lines(&self) -> Vec<String> {
        let setting = match &self.named {
            None if self.asked.is_empty() => {
                "to show a session, every connected app is asked: none is connected".to_owned()
            }
            None => format!(
                "to show a session, every connected app is asked: {}",
                self.asked.join(", ")
            ),
            Some(labels) if labels.is_empty() => {
                "to show a session, no app is asked: the setting names none".to_owned()
            }
            Some(labels) => {
                let each = |label: &String| {
                    let there = if self.missing.contains(label) {
                        "not connected"
                    } else {
                        "connected"
                    };
                    format!("{label} ({there})")
                };
                let named: Vec<String> = labels.iter().map(each).collect();
                format!(
                    "to show a session, the apps named are asked: {}",
                    named.join(", ")
                )
            }
        };
        let mut lines = vec![setting];
        if !self.others.is_empty() {
            lines.push(format!(
                "connected and not asked: {}",
                self.others.join(", ")
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arena() -> ArenaName {
        "ganymede".parse().expect("an arena name")
    }

    fn client(id: &str, kind: Option<&str>, label: Option<&str>) -> Client {
        Client {
            id: format!("client:01a2adbf-f06a-7e05-93f3-0000{id}"),
            kind: kind.map(str::to_owned),
            label: label.map(str::to_owned),
            name: Some("Rex.app".to_owned()),
            state: Some("connected".to_owned()),
        }
    }

    fn app(id: &str, label: &str) -> Client {
        client(id, Some("app"), Some(label))
    }

    fn named(labels: &[&str]) -> Setting {
        Setting::named(labels).expect("a setting")
    }

    fn names(apps: &[App]) -> Vec<&str> {
        apps.iter().map(|app| app.name.as_str()).collect()
    }

    /// The host of the daemon has an app of its own, attached to every
    /// session; the person works at the one of their laptop.
    fn two_apps() -> Vec<Client> {
        vec![app("0000aaaa", "desk"), app("0000bbbb", "laptop")]
    }

    #[test]
    fn named_apps_go_and_no_other() {
        let chosen = choose(&named(&["laptop"]), &two_apps());

        assert_eq!(names(&chosen.ask), ["laptop"]);
        assert_eq!(chosen.ask[0].id, two_apps()[1].id);
        assert!(chosen.missing.is_empty());
        assert_eq!(chosen.others, ["desk"]);
    }

    #[test]
    fn without_a_setting_every_connected_app_is_asked() {
        let chosen = choose(&Setting::Every, &two_apps());

        // In the order the server lists them.
        assert_eq!(names(&chosen.ask), ["desk", "laptop"]);
        assert!(chosen.missing.is_empty() && chosen.others.is_empty());
        // And with none connected, none.
        assert_eq!(choose(&Setting::Every, &[]), Chosen::default());
    }

    #[test]
    fn several_apps_follow_the_setting_in_its_order() {
        let mut clients = two_apps();
        clients.push(app("0000cccc", "tablet"));

        let chosen = choose(&named(&["tablet", "desk"]), &clients);

        assert_eq!(names(&chosen.ask), ["tablet", "desk"]);
        assert_eq!(chosen.others, ["laptop"]);
    }

    #[test]
    fn a_named_app_that_is_not_connected_is_missing_and_the_others_still_go() {
        let chosen = choose(&named(&["tablet", "laptop", "phone"]), &two_apps());

        assert_eq!(names(&chosen.ask), ["laptop"]);
        assert_eq!(chosen.missing, ["tablet", "phone"]);
    }

    #[test]
    fn a_setting_that_names_no_app_asks_none() {
        let chosen = choose(&named(&[]), &two_apps());

        assert!(chosen.ask.is_empty() && chosen.missing.is_empty());
        assert_eq!(chosen.others, ["desk", "laptop"]);
    }

    #[test]
    fn an_app_that_dropped_off_is_not_asked() {
        let mut clients = two_apps();
        // The server keeps it listed for a while, for it to come back.
        clients[1].state = Some("lost".to_owned());

        let every = choose(&Setting::Every, &clients);
        assert_eq!(names(&every.ask), ["desk"]);
        // Named, it is missing like one that never came.
        let named = choose(&named(&["laptop"]), &clients);
        assert!(named.ask.is_empty());
        assert_eq!(named.missing, ["laptop"]);

        // A state the server does not give, or one this adapter does not
        // know, is a connection.
        for state in [None, Some("reconnected")] {
            clients[1].state = state.map(str::to_owned);
            assert_eq!(choose(&Setting::Every, &clients).ask.len(), 2, "{state:?}");
        }
    }

    #[test]
    fn a_client_that_is_no_app_does_not_count_even_when_named() {
        let clients = vec![
            // A script, a client of a sort this adapter does not know, and
            // one that does not say what it is.
            client("0000aaaa", Some("cli"), Some("laptop")),
            client("0000bbbb", Some("other"), Some("laptop")),
            client("0000cccc", None, Some("laptop")),
            // The sort is the tool's word, sign for sign.
            client("0000dddd", Some("App"), Some("laptop")),
        ];

        let every = choose(&Setting::Every, &clients);
        assert!(every.ask.is_empty() && every.others.is_empty());
        let named = choose(&named(&["laptop"]), &clients);
        assert!(named.ask.is_empty());
        assert_eq!(named.missing, ["laptop"]);
    }

    #[test]
    fn a_label_names_every_app_that_carries_it_and_only_sign_for_sign() {
        // Labels are not unique in the tool.
        let clients = vec![
            app("0000aaaa", "laptop"),
            app("0000bbbb", "Laptop"),
            app("0000cccc", "laptop"),
            app("0000dddd", "laptop-2"),
        ];

        let chosen = choose(&named(&["laptop"]), &clients);

        let ids: Vec<&str> = chosen.ask.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, [clients[0].id.as_str(), clients[2].id.as_str()]);
        assert_eq!(chosen.others, ["Laptop", "laptop-2"]);
    }

    #[test]
    fn an_app_without_a_label_goes_by_its_program_and_the_end_of_its_id() {
        let mut clients = vec![client("0000aaaa", Some("app"), None)];
        assert_eq!(
            names(&choose(&Setting::Every, &clients).ask),
            ["Rex.app 0000aaaa"]
        );
        // One whose label is empty has none.
        clients[0].label = Some(String::new());
        clients[0].name = None;
        assert_eq!(
            names(&choose(&Setting::Every, &clients).ask),
            ["app 0000aaaa"]
        );
        // It cannot be named in a setting: it is left out by every one.
        let chosen = choose(&named(&["app 0000aaaa"]), &clients);
        assert!(chosen.ask.is_empty());
        assert_eq!(chosen.missing, ["app 0000aaaa"]);
        assert_eq!(chosen.others, ["app 0000aaaa"]);
    }

    #[test]
    fn a_setting_takes_labels_as_the_server_keeps_them_and_each_once() {
        // The server takes the blanks off both ends of a label, so no app
        // carries one with them.
        assert_eq!(
            Setting::named(&["laptop", " the one upstairs  ", "laptop", "laptop\t"]),
            Ok(Setting::Named(vec![
                "laptop".to_owned(),
                "the one upstairs".to_owned()
            ]))
        );
        assert_eq!(Setting::named::<&str>(&[]), Ok(Setting::Named(Vec::new())));
        // A label no app can carry is refused: it would never be found. The
        // most the server takes is counted in bytes.
        let long = "x".repeat(LABEL_MAX + 1);
        let wide = "ü".repeat(LABEL_MAX / 2 + 1);
        for (label, word) in [
            ("", "empty"),
            ("  ", "empty"),
            ("a\nb", "control"),
            ("a\u{1b}[0m", "control"),
            (long.as_str(), "65 bytes long, more than the 64"),
            (wide.as_str(), "66 bytes long, more than the 64"),
        ] {
            let refused = Setting::named(&[label]).unwrap_err();
            assert!(refused.contains(word), "{label:?}: {refused}");
        }
        assert!(Setting::named(&["x".repeat(LABEL_MAX)]).is_ok());
        assert!(Setting::named(&["ü".repeat(LABEL_MAX / 2)]).is_ok());
    }

    fn went(app: &App) -> Outcome {
        Outcome {
            client: app.id.clone(),
            went: true,
            error: None,
        }
    }

    fn failed(app: &App, error: &str) -> Outcome {
        Outcome {
            client: app.id.clone(),
            went: false,
            error: Some(error.to_owned()),
        }
    }

    /// What the server says of a client that did not answer in its time.
    const TIMED_OUT: &str = r#"stream response "control-9" failed: Rex.app 1.6.0 did not answer within 600ms (status=504 code=timeout)"#;

    #[test]
    fn the_answer_names_the_apps_that_went_and_only_those() {
        let setting = Setting::Every;
        let chosen = choose(&setting, &two_apps());
        let (desk, laptop) = (&chosen.ask[0], &chosen.ask[1]);

        let both = [went(desk), went(laptop)];
        assert_eq!(
            answer(&arena(), &setting, &chosen, &both),
            Switched::Yes {
                apps: vec!["desk".to_owned(), "laptop".to_owned()]
            }
        );
        let one = [failed(desk, TIMED_OUT), went(laptop)];
        assert_eq!(
            answer(&arena(), &setting, &chosen, &one),
            Switched::Yes {
                apps: vec!["laptop".to_owned()]
            }
        );
    }

    #[test]
    fn a_request_that_timed_out_is_never_a_yes() {
        let setting = Setting::Every;
        let chosen = choose(&setting, &two_apps());
        let none = [
            failed(&chosen.ask[0], TIMED_OUT),
            failed(&chosen.ask[1], TIMED_OUT),
        ];

        match answer(&arena(), &setting, &chosen, &none) {
            Switched::No { why } => assert_eq!(
                why,
                "the app desk did not answer in time; the app laptop did not answer in time"
            ),
            yes @ Switched::Yes { .. } => panic!("{yes:?}"),
        }
    }

    #[test]
    fn an_app_that_went_is_one_the_server_says_so_of() {
        let setting = Setting::Every;
        let chosen = choose(&setting, &two_apps());
        // Asked, and nothing came back for it: that is no yes.
        let silent = [Outcome {
            client: chosen.ask[0].id.clone(),
            went: false,
            error: None,
        }];

        match answer(&arena(), &setting, &chosen, &silent) {
            Switched::No { why } => {
                assert!(
                    why.contains("the app desk did not say that it went"),
                    "{why}"
                );
                // The script gave no outcome at all for the other.
                assert!(why.contains("the app laptop was not asked"), "{why}");
            }
            yes @ Switched::Yes { .. } => panic!("{yes:?}"),
        }
        // An outcome for a client nobody chose counts for nobody.
        let stranger = [Outcome {
            client: "client:01a2adbf-0000-7000-8000-00000000ffff".to_owned(),
            went: true,
            error: None,
        }];
        assert!(matches!(
            answer(&arena(), &setting, &chosen, &stranger),
            Switched::No { .. }
        ));
    }

    #[test]
    fn with_nobody_to_ask_the_answer_says_who_is_missing() {
        let no = |setting: &Setting, clients: &[Client]| {
            let chosen = choose(setting, clients);
            assert!(chosen.ask.is_empty());
            match answer(&arena(), setting, &chosen, &[]) {
                Switched::No { why } => why,
                yes @ Switched::Yes { .. } => panic!("{yes:?}"),
            }
        };

        // The words of every mux for it.
        assert_eq!(
            no(&Setting::Every, &[]),
            "no app is connected to the mux of ganymede"
        );
        assert_eq!(
            no(&named(&["laptop"]), &[app("0000aaaa", "desk")]),
            "the app laptop is not connected to the mux of ganymede"
        );
        assert_eq!(
            no(&named(&["laptop", "tablet"]), &[]),
            "the apps laptop and tablet are not connected to the mux of ganymede"
        );
        assert_eq!(
            no(&named(&[]), &two_apps()),
            "no app is asked: the setting of this mux names none"
        );
    }

    #[test]
    fn a_named_app_that_is_missing_is_said_beside_one_that_did_not_go() {
        let setting = named(&["laptop", "tablet"]);
        let chosen = choose(&setting, &two_apps());
        let refused = r#"stream response "control-4" failed: not while a dialog is open (status=403 code=refused)"#;

        match answer(
            &arena(),
            &setting,
            &chosen,
            &[failed(&chosen.ask[0], refused)],
        ) {
            Switched::No { why } => assert_eq!(
                why,
                "the app laptop refused: not while a dialog is open; \
                 the app tablet is not connected to the mux of ganymede"
            ),
            yes @ Switched::Yes { .. } => panic!("{yes:?}"),
        }
    }

    #[test]
    fn what_the_server_said_of_an_app_is_put_in_a_persons_words() {
        // Each as a private server said it, of a script in the place of an
        // app.
        for (said, wanted) in [
            (TIMED_OUT, "did not answer in time"),
            (
                r#"stream response "control-4" failed: the stand-in says refused (status=403 code=refused)"#,
                "refused: the stand-in says refused",
            ),
            (
                r#"stream response "control-5" failed: the stand-in says not_supported (status=400 code=not_supported)"#,
                "cannot do it: the stand-in says not_supported",
            ),
            (
                r#"stream response "control-2" failed: rex 1.0.1 is waiting to reconnect (status=409 code=client_unavailable)"#,
                "cannot be asked now: rex 1.0.1 is waiting to reconnect",
            ),
            (
                r#"stream response "control-3" failed: client client:01a2adbf-f06a-7e05-93f3-031b0e810794 not found (status=404 code=not_found)"#,
                "is no longer connected",
            ),
            (
                r#"stream response "control-6" failed: the stand-in says internal (status=500 code=internal)"#,
                "failed: the stand-in says internal (internal)",
            ),
            // Not in the form of the server: as it stands.
            (
                "the connection is closed",
                "failed: the connection is closed",
            ),
            ("", "failed: it said nothing"),
        ] {
            assert_eq!(refusal(said), wanted, "{said}");
        }
    }

    #[test]
    fn the_apps_of_an_arena_are_told_in_lines_for_a_person() {
        let lines = |setting: &Setting, clients: &[Client]| {
            Apps::new(setting, choose(setting, clients)).lines()
        };

        assert_eq!(
            lines(&Setting::Every, &two_apps()),
            ["to show a session, every connected app is asked: desk, laptop"]
        );
        assert_eq!(
            lines(&Setting::Every, &[]),
            ["to show a session, every connected app is asked: none is connected"]
        );
        assert_eq!(
            lines(&named(&["laptop", "tablet"]), &two_apps()),
            [
                "to show a session, the apps named are asked: laptop (connected), tablet (not connected)",
                "connected and not asked: desk",
            ]
        );
        assert_eq!(
            lines(&named(&[]), &two_apps()),
            [
                "to show a session, no app is asked: the setting names none",
                "connected and not asked: desk, laptop",
            ]
        );
        let seen = Apps::new(
            &named(&["laptop"]),
            choose(&named(&["laptop"]), &two_apps()),
        );
        assert_eq!(seen.named, Some(vec!["laptop".to_owned()]));
        assert_eq!(seen.asked, ["laptop"]);
        assert!(seen.missing.is_empty());
        assert_eq!(seen.others, ["desk"]);
        assert_eq!(Apps::new(&Setting::Every, Chosen::default()).named, None);
    }
}
