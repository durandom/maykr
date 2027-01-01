//! The hand-over of a forge token to `git`: `maykr git-credential` speaks
//! the protocol of a git credential helper and asks the daemon with the
//! token of the session. The secret goes to git on stdout of the helper
//! and nowhere else.

use maykr_api::{Api, Credentials, InMemory, Request};
use maykr_cli::{Env, Output, TOKEN_ENV, TOKEN_FILE_ENV, credential};
use maykr_core::Repository;

use super::{BIN, Mission, mission, parsed};

/// What git writes to a helper for a remote of the Project.
const ASKED: &str = "protocol=https\nhost=forge.example\npath=slayer/maykr.git\n";

fn repository() -> Repository {
    parsed("forge.example/slayer/maykr")
}

/// The Mission with a Sentinel at work and a mint that knows the
/// repository of the Project.
fn at_work() -> (Mission, String) {
    let m = mission();
    m.w.mint.allow(&m.w.project, &repository());
    let session = m.w.sentinel_at_work(&m.one);
    (m, session)
}

/// One run of the helper, as git starts it.
fn helper(m: &Mission, token: Option<&str>, operation: &[&str], input: &str) -> Output {
    let mut api: Api<_, _, _> = m.w.api();
    let now = m.w.now();
    let mut transport =
        InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, now));
    let env = Env::new(BIN);
    let env = match token {
        Some(token) => env.with(TOKEN_ENV, token),
        None => env,
    };
    let operation: Vec<String> = operation.iter().map(|word| (*word).to_owned()).collect();
    credential::run(&operation, input, &env, &mut transport)
}

#[test]
fn git_gets_a_credential_for_the_repository_of_the_project() {
    let (m, session) = at_work();

    let out = helper(&m, Some(&session), &["get"], ASKED);

    assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
    let lines: Vec<&str> = out.stdout.lines().collect();
    let [username, password, expiry] = lines[..] else {
        panic!("three lines, got: {}", out.stdout);
    };
    assert!(username.starts_with("username=") && username.len() > "username=".len());
    let secret = password.strip_prefix("password=").expect(password);
    assert_eq!(m.w.mint.scope(secret), Some(repository()));
    // When it runs out, in seconds, as git wants it: within the hour.
    let expiry: u64 = expiry
        .strip_prefix("password_expiry_utc=")
        .expect(expiry)
        .parse()
        .unwrap();
    let now = m.w.now().unix_millis() / 1000;
    assert!(expiry > now && expiry <= now + 3600, "{expiry} at {now}");
}

#[test]
fn the_helper_reads_what_git_sends_whatever_else_is_in_it() {
    let (m, session) = at_work();
    // git sends more than the helper needs, and ends with an empty line.
    let asked = "capability[]=authtype\ncapability[]=state\nprotocol=https\nhost=Forge.Example\n\
                 path=slayer/maykr.git\nwwwauth[]=Basic realm=\"forge\"\nusername=someone\n\n";

    let out = helper(&m, Some(&session), &["get"], asked);

    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("\npassword="), "{}", out.stdout);
}

/// The helper gives nothing and tells git to stop asking.
fn refused(out: &Output, why: &str) {
    assert_eq!(out.stdout, "quit=true\n", "{}", out.stderr);
    assert_ne!(out.code, 0);
    assert!(
        out.stderr.contains(why),
        "{why:?} is not in: {}",
        out.stderr
    );
    assert!(
        out.stderr.starts_with("maykr git-credential: "),
        "{}",
        out.stderr
    );
}

#[test]
fn another_repository_gets_nothing_and_git_asks_nobody_else() {
    let (m, session) = at_work();
    let other = "protocol=https\nhost=forge.example\npath=slayer/other.git\n";

    let out = helper(&m, Some(&session), &["get"], other);

    refused(
        &out,
        "forge.example/slayer/other is not the repository of project maykr",
    );
    assert_eq!(m.w.mint.minted(), []);
}

#[test]
fn what_is_not_a_repository_over_https_gets_nothing() {
    let (m, session) = at_work();
    let cases = [
        // Without the path git was not told to send it: the helper cannot
        // know which repository is meant, and a token is for exactly one.
        (
            "protocol=https\nhost=forge.example\n",
            "credential.useHttpPath",
        ),
        (
            "protocol=http\nhost=forge.example\npath=slayer/maykr.git\n",
            "https",
        ),
        (
            "protocol=ssh\nhost=forge.example\npath=slayer/maykr.git\n",
            "https",
        ),
        ("host=forge.example\npath=slayer/maykr.git\n", "https"),
        (
            "protocol=https\nhost=forge.example\npath=maykr.git\n",
            "repository",
        ),
        (
            "protocol=https\nhost=forge.example\npath=slayer/../vega.git\n",
            "repository",
        ),
        ("", "https"),
    ];
    for (asked, why) in cases {
        let out = helper(&m, Some(&session), &["get"], asked);
        refused(&out, why);
    }
    assert_eq!(m.w.mint.minted(), []);
}

#[test]
fn without_a_live_session_the_helper_gives_nothing() {
    let (m, session) = at_work();

    refused(&helper(&m, None, &["get"], ASKED), "without a token");
    refused(
        &helper(&m, Some("made-up"), &["get"], ASKED),
        "never issued",
    );
    refused(
        &helper(&m, Some(&m.w.slayer), &["get"], ASKED),
        "only a session",
    );
    m.w.ok(&session, &["report", "done"]);
    refused(&helper(&m, Some(&session), &["get"], ASKED), "dead");
    assert_eq!(m.w.mint.minted(), []);
}

#[test]
fn a_mint_that_cannot_be_asked_gives_nothing() {
    let (m, session) = at_work();
    m.w.mint.make_unavailable();

    let out = helper(&m, Some(&session), &["get"], ASKED);

    refused(&out, "no forge token could be minted");
}

#[test]
fn the_helper_stores_nothing_and_erases_nothing() {
    let (m, session) = at_work();
    let told = format!("{ASKED}username=x\npassword=a-secret\n");
    /// A daemon that must not be asked.
    struct Never;
    impl maykr_api::Transport for Never {
        fn call(
            &mut self,
            envelope: &maykr_api::Envelope,
        ) -> Result<maykr_api::Response, maykr_api::TransportError> {
            panic!("the daemon was asked: {:?}", envelope.request);
        }
    }
    let env = Env::new(BIN).with(TOKEN_ENV, &session);
    // A session whose file of the token is gone is refused here.
    let gone = Env::new(BIN).with(TOKEN_FILE_ENV, "/no/such/token");
    let out = credential::run(&["get".to_owned()], ASKED, &gone, &mut Never);
    assert_eq!((out.code, out.stdout.as_str()), (1, "quit=true\n"));

    let out = credential::run(&["store".to_owned()], &told, &env, &mut Never);
    assert_eq!(
        (out.code, out.stdout.as_str(), out.stderr.as_str()),
        (0, "", "")
    );
    // git says "erase" when the forge did not take the token.
    let out = credential::run(&["erase".to_owned()], &told, &env, &mut Never);
    assert_eq!((out.code, out.stdout.as_str()), (0, ""));
    // An operation git does not have is a wrong command line.
    for operation in [vec![], vec!["fetch"], vec!["get", "more"]] {
        let operation: Vec<String> = operation.into_iter().map(str::to_owned).collect();
        let out = credential::run(&operation, ASKED, &env, &mut Never);
        assert_eq!(out.code, 2, "{operation:?}");
        assert_eq!(out.stdout, "");
        assert!(
            out.stderr
                .contains("usage: maykr git-credential <get|store|erase>")
        );
    }
    let _ = m;
}

/// git asks a helper to erase what the remote did not take, and says to
/// the session only that authentication failed.
#[test]
fn a_token_the_forge_did_not_take_tells_the_session_what_to_do_and_not_the_token() {
    let (m, session) = at_work();
    let told = format!("{ASKED}username=x\npassword=a-secret\npassword_expiry_utc=1\n");

    let out = helper(&m, Some(&session), &["erase"], &told);

    assert_eq!((out.code, out.stdout.as_str()), (0, ""));
    let said = out.stderr;
    assert!(said.starts_with("maykr git-credential: "), "{said}");
    for part in [
        "forge.example/slayer/maykr",
        "did not take",
        "run the same git command again",
        "maykr report waiting --slayer",
    ] {
        assert!(said.contains(part), "{part:?} is not in: {said}");
    }
    assert!(!said.contains("a-secret"), "{said}");
    assert_eq!(m.w.mint.minted(), []);
    // What names no repository is not guessed at.
    let out = helper(&m, Some(&session), &["erase"], "password=a-secret\n");
    assert_eq!((out.code, out.stdout.as_str()), (0, ""));
    assert!(!out.stderr.contains("a-secret"), "{}", out.stderr);
}

#[test]
fn a_session_that_gets_no_token_is_told_what_to_do() {
    let (m, session) = at_work();
    let other = "protocol=https\nhost=forge.example\npath=slayer/other.git\n";
    let out = helper(&m, Some(&session), &["get"], other);
    refused(&out, "push the branch of your worktree to `origin`");

    m.w.mint.make_unavailable();
    let out = helper(&m, Some(&session), &["get"], ASKED);
    refused(&out, "maykr report waiting --slayer");
}

/// A Session that was started before its role got the login of the Slayer
/// still has maykr for its helper.
#[test]
fn an_older_session_of_a_role_that_acts_as_the_slayer_is_told_to_start_anew() {
    let (m, session) = at_work();
    m.w.projects
        .act_as_slayer(&m.w.project, &super::parsed("sentinel"));

    let out = helper(&m, Some(&session), &["get"], ASKED);

    refused(&out, "started anew");
    assert!(!out.stderr.contains("push the branch"), "{}", out.stderr);
    assert_eq!(out.stderr.lines().count(), 1, "git passes on one line");
}

#[test]
fn the_command_shows_that_a_credential_is_there_and_never_the_secret() {
    let (m, session) = at_work();
    let line = ["forge", "credential", "forge.example/slayer/maykr"];

    let toon = m.w.toon(&session, &line);
    let json = m.w.ok(&session, &line);

    assert_eq!(m.w.mint.minted().len(), 2);
    for (secret, _, _) in m.w.mint.minted() {
        assert!(!toon.contains(&secret), "{toon}");
        assert!(!json.to_string().contains(&secret), "{json}");
    }
    assert!(
        toon.starts_with("repository: forge.example/slayer/maykr\n"),
        "{toon}"
    );
    assert!(toon.contains("secret: not shown"), "{toon}");
    assert!(toon.contains("maykr git-credential"), "{toon}");
    assert_eq!(json["repository"], "forge.example/slayer/maykr");
    assert_eq!(json["secret"], "not shown");
    // Another repository is refused by its code, with a next step.
    let (code, error) = m.w.fails(
        Some(&session),
        &["forge", "credential", "forge.example/a/b"],
    );
    assert_eq!((code, error.as_str()), (1, "no_credential"));
}
