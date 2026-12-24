use maykr_core::{ForgeToken, ParseError, Repository, Timestamp};

use crate::{json_rejected, json_round_trip, text_round_trip};

#[test]
fn a_repository_round_trips() {
    let repository: Repository = text_round_trip("forge.example/owner/name");
    assert_eq!(repository.host(), "forge.example");
    assert_eq!(repository.path(), "owner/name");
    assert_eq!(
        json_round_trip(&repository),
        r#""forge.example/owner/name""#
    );
    // A group below a group, and a port.
    let _: Repository = text_round_trip("forge.example:8443/group/sub/name");
}

#[test]
fn a_repository_is_the_same_however_a_remote_spells_it() {
    let plain = Repository::new("forge.example", "owner/name").unwrap();
    for (host, path) in [
        ("forge.example", "owner/name.git"),
        ("forge.example", "/owner/name.git"),
        ("forge.example", "owner/name/"),
        ("Forge.Example", "owner/name"),
    ] {
        assert_eq!(Repository::new(host, path).as_ref(), Ok(&plain), "{path}");
    }
    // The path keeps its case: another spelling is another repository.
    assert_ne!(Repository::new("forge.example", "Owner/name"), Ok(plain));
}

#[test]
fn a_repository_rejects_what_names_no_single_repository() {
    let refused = [
        "",
        "forge.example",
        "forge.example/",
        "forge.example/owner",
        "forge.example/owner/",
        "forge.example//name",
        "forge.example/owner/../other",
        "forge.example/owner/.hidden",
        "forge.example/owner/na me",
        "forge.example/owner/name?x=1",
        "forge.example/owner/*",
        "user@forge.example/owner/name",
        "forge.example:port/owner/name",
        "-forge.example/owner/name",
        "https://forge.example/owner/name",
    ];
    for text in refused {
        let parsed = text.parse::<Repository>();
        assert!(parsed.is_err(), "{text:?} must be refused, got {parsed:?}");
    }
    assert_eq!(
        "forge.example".parse::<Repository>(),
        Err(ParseError::MissingSeparator {
            what: "repository",
            missing: '/'
        })
    );
    json_rejected::<Repository>(r#""forge.example/owner""#);
}

#[test]
fn the_debug_form_of_a_token_does_not_show_its_secret() {
    let token = ForgeToken {
        username: "x".to_owned(),
        secret: "s3cr3t-value".to_owned(),
        expires: Timestamp::from_unix_millis(1),
    };
    let shown = format!("{token:?}");
    assert!(!shown.contains("s3cr3t"), "{shown}");
    assert!(shown.contains("username"), "{shown}");
}
