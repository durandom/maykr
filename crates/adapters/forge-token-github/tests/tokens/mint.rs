//! What the mint asks the forge, and what it does with every answer. The
//! cases are those of vega 1.0's mint, on the forge in memory.

use std::fs;

use maykr_core::{ForgeTokenError, ForgeTokens, Timestamp};
use maykr_forge_token_github::{
    Allowlist, ConfigError, Entry, GithubAppTokens, HttpsTransport, USERNAME,
};
use serde_json::{Value, json};

use crate::support::{
    Bench, MAYKR, NOW, NOW_SECONDS, ORRERY, Scratch, minted, pairs, project, repository, written,
};

fn reason(result: Result<maykr_core::ForgeToken, ForgeTokenError>) -> String {
    match result {
        Err(ForgeTokenError::Unavailable { reason }) => reason,
        other => panic!("not unavailable: {other:?}"),
    }
}

#[test]
fn the_forge_is_asked_with_a_jwt_of_the_projects_app_for_the_one_repository() {
    for (name, repo, (app, installation)) in [
        ("maykr", "github.com/slayer/maykr", MAYKR),
        ("orrery", "github.com/guild/orrery", ORRERY),
    ] {
        let mut bench = Bench::new();

        let token = bench.tokens.mint(&project(name), &repository(repo), NOW);

        let token = token.expect("a token");
        let [asked] = bench.forge.asked().try_into().expect("one call");
        assert_eq!(asked.installation, installation);
        assert_eq!(
            asked.body,
            json!({"repositories": [name], "permissions": {"contents": "write"}})
        );
        // The JWT is the App's, signed with its key (the forge checked
        // that), made a minute ago and at its end in ten.
        assert_eq!(asked.claims["iss"], app.to_string());
        assert_eq!(asked.claims["iat"], NOW_SECONDS - 60);
        assert_eq!(asked.claims["exp"], NOW_SECONDS + 540);
        // What git takes: the user name of an installation and the token.
        let [issued] = bench.forge.issued().try_into().expect("one token");
        assert_eq!(token.username, USERNAME);
        assert_eq!(token.secret, issued.secret);
        let hour = u64::try_from(NOW_SECONDS + 3600).unwrap() * 1000;
        assert_eq!(token.expires, Timestamp::from_unix_millis(hour));
    }
}

#[test]
fn the_key_of_one_app_proves_nothing_for_the_other() {
    // The key files are swapped: each App signs with the key of the other.
    let keys = Scratch::new("swapped");
    let [first, second] = pairs();
    let (maykr, orrery) = (
        keys.private_file("slayer.pem", &second.private),
        keys.private_file("guild.pem", &first.private),
    );
    let mut bench = Bench::with_keys(keys, maykr, orrery);

    let refused = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );

    assert_eq!(reason(refused), "the forge answered 401 and gave no token");
    assert!(bench.forge.issued().is_empty());
}

#[test]
fn what_is_not_allowed_is_refused_before_the_key_is_read() {
    let keys = Scratch::new("no-keys");
    let missing = keys.path().join("not-there.pem");
    let mut bench = Bench::with_keys(keys, missing.clone(), missing);
    let maykr = project("maykr");

    for other in [
        "github.com/slayer/dotfiles",
        "github.com/guild/orrery",
        "github.com/guild/maykr",
    ] {
        let refused = bench.tokens.mint(&maykr, &repository(other), NOW);
        let not_allowed = ForgeTokenError::NotAllowed {
            project: maykr.clone(),
            repository: repository(other),
        };
        assert_eq!(refused, Err(not_allowed));
    }
    // The Project's own repository needs the key, which is not there.
    let refused = bench
        .tokens
        .mint(&maykr, &repository("github.com/slayer/maykr"), NOW);
    assert_eq!(reason(refused), "the key file of the App cannot be opened");
    assert!(bench.forge.asked().is_empty());
}

#[test]
fn every_answer_that_is_no_good_token_gives_none_and_repeats_nothing() {
    let secret = "fake_secret_do_not_echo";
    let said = json!({"message": secret});
    let mut wide = minted(secret, 3590);
    wide["repository_selection"] = json!("all");
    let mut two = minted(secret, 3590);
    two["repositories"] = json!([{"full_name": "slayer/maykr"}, {"full_name": "slayer/dotfiles"}]);
    let mut another = minted(secret, 3590);
    another["repositories"] = json!([{"full_name": "slayer/dotfiles"}]);
    let mut more = minted(secret, 3590);
    more["permissions"] = json!({"contents": "write", "metadata": "read", "issues": "write"});
    let mut admin = minted(secret, 3590);
    admin["permissions"] = json!({"contents": "admin"});
    let cases: Vec<(u16, Value, &str)> = vec![
        (
            401,
            said.clone(),
            "the forge answered 401 and gave no token",
        ),
        (
            403,
            json!({"token": secret}),
            "the forge answered 403 and gave no token",
        ),
        (
            429,
            said.clone(),
            "the forge answered 429 and gave no token",
        ),
        (
            302,
            said.clone(),
            "the forge answered 302 and gave no token",
        ),
        (
            200,
            minted(secret, 3590),
            "the forge answered 200 and gave no token",
        ),
        (
            201,
            minted(secret, -1),
            "the forge gave a token that does not end within the hour",
        ),
        (
            201,
            minted(secret, 30),
            "the forge gave a token that does not end within the hour",
        ),
        (
            201,
            minted(secret, 7200),
            "the forge gave a token that does not end within the hour",
        ),
        (
            201,
            minted("fake\npassword=injection", 3590),
            "the forge answered what is no token",
        ),
        (201, minted("", 3590), "the forge answered what is no token"),
        (
            201,
            json!({"token": secret}),
            "the forge answered what is no token",
        ),
        (201, json!([secret]), "the forge answered what is no token"),
        (
            201,
            json!({"token": secret, "expires_at": "tomorrow"}),
            "the forge did not say when the token ends",
        ),
        (
            201,
            wide,
            "the forge gave a token that is not for the one repository alone",
        ),
        (
            201,
            two,
            "the forge gave a token that is not for the one repository alone",
        ),
        (
            201,
            another,
            "the forge gave a token that is not for the one repository alone",
        ),
        (
            201,
            more,
            "the forge gave a token that may do more than write contents",
        ),
        (
            201,
            admin,
            "the forge gave a token that may do more than write contents",
        ),
    ];
    for (status, body, expected) in cases {
        let mut bench = Bench::new();
        bench.forge.answer_next(status, body.clone());

        let refused = bench.tokens.mint(
            &project("maykr"),
            &repository("github.com/slayer/maykr"),
            NOW,
        );

        let shown = format!("{refused:?}");
        assert!(
            !shown.contains("fake_secret") && !shown.contains("injection"),
            "{shown}"
        );
        assert_eq!(reason(refused), expected, "{status} {body}");
    }
}

#[test]
fn an_answer_that_says_what_the_token_is_for_is_taken_when_it_is_the_one_repository() {
    let mut bench = Bench::new();
    let mut exact = minted("ghs_exact", 3590);
    exact["repository_selection"] = json!("selected");
    // The forge writes names as their owner wrote them.
    exact["repositories"] = json!([{"id": 1, "name": "maykr", "full_name": "Slayer/Maykr"}]);
    exact["permissions"] = json!({"contents": "write", "metadata": "read"});
    bench.forge.answer_next(201, exact);

    let token = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );

    assert_eq!(token.expect("a token").secret, "ghs_exact");
}

#[test]
fn a_clock_of_the_forge_that_is_ahead_gives_no_token_past_the_hour() {
    let mut bench = Bench::new();
    // The forge's hour ends a minute after the daemon's.
    bench.forge.answer_next(201, minted("ghs_ahead", 3660));

    let token = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );

    let token = token.expect("a token");
    let hour = NOW.unix_millis() + 3_600_000;
    assert_eq!(token.expires, Timestamp::from_unix_millis(hour));
    // A token that ends sooner says so.
    bench.forge.answer_next(201, minted("ghs_short", 600));
    let token = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );
    let ends = u64::try_from(NOW_SECONDS + 600).unwrap() * 1000;
    assert_eq!(
        token.expect("a token").expires,
        Timestamp::from_unix_millis(ends)
    );
    assert_eq!(written(0), "1970-01-01T00:00:00Z");
}

#[test]
fn a_key_that_is_no_key_or_not_private_signs_nothing_and_is_not_repeated() {
    let private = &pairs()[0].private;
    let long = "x".repeat(20_000);
    let cases: [(&str, &str, u32, &str); 5] = [
        (
            "garbage",
            "fake_secret_do_not_echo",
            0o600,
            "the key of the App is no RSA key in PEM",
        ),
        (
            "empty",
            "",
            0o600,
            "the key of the App is no RSA key in PEM",
        ),
        (
            "long",
            &long,
            0o600,
            "the key file of the App is too long to be a key",
        ),
        (
            "group",
            private,
            0o640,
            "the key file of the App can be read by others than its owner",
        ),
        (
            "world",
            private,
            0o604,
            "the key file of the App can be read by others than its owner",
        ),
    ];
    for (name, text, mode, expected) in cases {
        let keys = Scratch::new(name);
        let key = keys.file("app.pem", text, mode);
        let mut bench = Bench::with_keys(keys, key.clone(), key);

        let refused = bench.tokens.mint(
            &project("maykr"),
            &repository("github.com/slayer/maykr"),
            NOW,
        );

        let shown = format!("{refused:?}");
        assert!(
            !shown.contains("fake_secret") && !shown.contains("app.pem"),
            "{shown}"
        );
        assert_eq!(reason(refused), expected, "{name}");
        assert!(
            bench.forge.asked().is_empty(),
            "{name}: the forge was asked"
        );
    }
    // A directory where the key should be is no key either.
    let keys = Scratch::new("directory");
    let dir = keys.path().join("app.pem");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let mut bench = Bench::with_keys(keys, dir.clone(), dir);
    let refused = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );
    assert_eq!(reason(refused), "the key of the App is no file");
}

#[test]
fn no_key_and_no_jwt_shows_where_the_mint_or_a_question_is_printed() {
    let mut bench = Bench::new();
    let token = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );
    let token = token.expect("a token");
    let [asked] = bench.forge.asked().try_into().expect("one call");

    // A question shows its installation, not the JWT and not the body.
    assert_eq!(asked.shown, "Ask { installation: 111, .. }");
    assert!(!format!("{token:?}").contains(&token.secret));
    // The key was not copied anywhere: its file is the only one.
    let files: Vec<_> = fs::read_dir(bench.keys.path()).unwrap().flatten().collect();
    assert_eq!(files.len(), 2, "{files:?}");

    // A mint says where its keys lie, and never what is in them. (It is
    // only printed here: the forge itself is never called by a test.)
    let mut allow = Allowlist::new();
    let entry = Entry {
        repository: repository("github.com/slayer/maykr"),
        app: MAYKR.0,
        installation: MAYKR.1,
        key: bench.keys.path().join("slayer.pem"),
    };
    allow.allow(&project("maykr"), entry).expect("an entry");
    let mint = format!("{:?}", GithubAppTokens::new(allow, HttpsTransport::new()));
    assert!(mint.contains("slayer.pem"), "{mint}");
    assert!(
        !mint.contains("PRIVATE KEY") && !mint.contains("MII"),
        "{mint}"
    );
}

#[test]
fn a_forge_that_is_not_reached_gives_its_reason_and_no_token() {
    let mut bench = Bench::new();
    bench.forge.cut_off();

    let refused = bench.tokens.mint(
        &project("maykr"),
        &repository("github.com/slayer/maykr"),
        NOW,
    );

    assert_eq!(
        reason(refused),
        "the forge was not reached: the test cut the forge off"
    );
}

#[test]
fn the_allowlist_is_read_from_the_configuration_of_the_mint() {
    let text = r#"
[projects.maykr]
repository = "github.com/slayer/maykr"
app = 1001
installation = 111
key = "/etc/maykr/keys/slayer-app.pem"

[projects.orrery]
repository = "GitHub.com/guild/orrery.git"
app = 1002
installation = 222
key = "/etc/maykr/keys/guild-app.pem"
"#;

    let list = Allowlist::from_toml(text).expect("an allowlist");

    let maykr = list.entry(&project("maykr")).expect("an entry");
    assert_eq!(maykr.repository, repository("github.com/slayer/maykr"));
    assert_eq!((maykr.app, maykr.installation), (1001, 111));
    assert_eq!(maykr.key.to_str(), Some("/etc/maykr/keys/slayer-app.pem"));
    let orrery = list.entry(&project("orrery")).expect("an entry");
    assert_eq!(orrery.repository, repository("github.com/guild/orrery"));
    assert_eq!(list.entry(&project("dotfiles")), None);
    assert_eq!(Allowlist::from_toml(""), Ok(Allowlist::new()));
}

#[test]
fn a_rehearsal_names_a_port_of_this_host_and_nothing_else_is_asked_in_the_forges_place() {
    assert_eq!(Allowlist::from_toml("").expect("an allowlist").api(), None);
    let list = Allowlist::from_toml("api = \"http://127.0.0.1:4821\"\n");
    let list = list.expect("an allowlist");
    assert_eq!(list.api(), Some("http://127.0.0.1:4821"));
    // The JWT of the App would go there.
    for other in [
        "https://forge.example",
        "https://api.github.com",
        "http://api.github.com",
        "http://localhost:4821",
        "http://127.0.0.1:4821/path",
        "http://127.0.0.1:80@forge.example",
        "",
    ] {
        let refused = Allowlist::from_toml(&format!("api = \"{other}\"\n"));
        assert_eq!(refused, Err(ConfigError::NotThisHost), "{other}");
    }
}

#[test]
fn a_configuration_that_could_widen_a_token_is_no_allowlist() {
    let entry =
        |repo: &str, rest: &str| format!("[projects.maykr]\nrepository = \"{repo}\"\n{rest}\n");
    let good = "app = 1001\ninstallation = 111\nkey = \"/keys/app.pem\"";
    let maykr = project("maykr");
    let cases = [
        // Another forge, and a path that is no owner and name.
        (
            entry("forge.example/slayer/maykr", good),
            ConfigError::NotOnTheForge {
                project: maykr.clone(),
                repository: repository("forge.example/slayer/maykr"),
            },
        ),
        (
            entry("github.com/slayer/group/maykr", good),
            ConfigError::NotOnTheForge {
                project: maykr.clone(),
                repository: repository("github.com/slayer/group/maykr"),
            },
        ),
        (
            entry(
                "github.com/slayer/maykr",
                "app = 0\ninstallation = 111\nkey = \"/keys/app.pem\"",
            ),
            ConfigError::NoApp {
                project: maykr.clone(),
            },
        ),
        (
            entry(
                "github.com/slayer/maykr",
                "app = 1001\ninstallation = 0\nkey = \"/keys/app.pem\"",
            ),
            ConfigError::NoApp {
                project: maykr.clone(),
            },
        ),
        (
            entry(
                "github.com/slayer/maykr",
                "app = 1001\ninstallation = 111\nkey = \"keys/app.pem\"",
            ),
            ConfigError::KeyNotAbsolute {
                project: maykr.clone(),
            },
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(Allowlist::from_toml(&text), Err(expected), "{text}");
    }
    // A key nobody knows, a wildcard and a missing field are no entry.
    for text in [
        entry(
            "github.com/slayer/maykr",
            &format!("{good}\nrepositories = [\"*\"]"),
        ),
        entry("github.com/slayer/*", good),
        entry("github.com/slayer/maykr", "app = 1001\ninstallation = 111"),
        "[callers]\nmaykr = []\n".to_owned(),
    ] {
        let refused = Allowlist::from_toml(&text);
        assert!(
            matches!(refused, Err(ConfigError::Unreadable { .. })),
            "{text}: {refused:?}"
        );
    }
}
