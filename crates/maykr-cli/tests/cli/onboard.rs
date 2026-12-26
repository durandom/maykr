//! `maykr onboard`: a Project proposed from the checkout the command is
//! run in. The preview asks the daemon nothing; `--apply` declares exactly
//! what the preview showed.

use maykr_api::Declaration;
use maykr_cli::{Env, TOKEN_ENV};
use maykr_client::checkout::{Checkout, Remote};
use maykr_core::ProjectKey;
use maykr_core::checkout::OldStore;
use serde_json::{Value, json};

use super::{BIN, World, empty, mission, nobody, parsed, text};

/// A worktree of the repository `Acme/Widget`, named after its branch.
fn checkout() -> Checkout {
    Checkout {
        name: Some("widget.fix-login".to_owned()),
        remotes: vec![Remote::origin("git@forge.example:Acme/Widget.git")],
        base: Some("trunk".to_owned()),
        signs: vec!["scripts/check.sh".to_owned(), "Cargo.toml".to_owned()],
        ..Checkout::default()
    }
}

/// One run of `maykr onboard` in a checkout, by whoever holds `token`.
fn onboard(w: &World, token: Option<&str>, here: Option<Checkout>, flags: &[&str]) -> (u8, Value) {
    let mut env = Env::new(BIN);
    if let Some(token) = token {
        env = env.with(TOKEN_ENV, token);
    }
    if let Some(here) = here {
        env = env.in_checkout(here);
    }
    let mut line = vec!["onboard"];
    line.extend(flags);
    line.push("--json");
    let out = w.run_in(&env, &line);
    let said = serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout));
    (out.code, said)
}

/// The last next step of every preview.
const WAY: &str = "Run `maykr guide onboard` for the whole way, from here to the first bead";

fn help(said: &Value) -> Vec<&str> {
    said["help"].as_array().unwrap().iter().map(text).collect()
}

#[test]
fn in_a_checkout_onboard_shows_what_it_would_declare_and_asks_the_daemon_nothing() {
    // Nobody is logged in: a request would be refused.
    let w = nobody();
    let (code, said) = onboard(&w, None, Some(checkout()), &[]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(said["type"], "onboard_preview");
    // The key is the name of the repository, not of the directory.
    assert_eq!(said["project"], "widget");
    assert_eq!(said["remote"], "git@forge.example:Acme/Widget.git");
    assert_eq!(said["base"], "trunk");
    assert_eq!(said["repository"], "forge.example/Acme/Widget");
    assert_eq!(said["time_limit"], 1800);
    // The check is never guessed: the checkout only says where to look.
    assert_eq!(said["check"], Value::Null);
    assert_eq!(said["missing"], json!(["check"]));
    assert_eq!(said["signs"], json!(["scripts/check.sh", "Cargo.toml"]));
    let help = help(&said);
    assert!(help[0].contains("with the Slayer"), "{help:?}");
    assert!(help[0].contains("scripts/check.sh, Cargo.toml"), "{help:?}");
    let next = "Then run `maykr onboard --key widget --remote git@forge.example:Acme/Widget.git \
                --base trunk --check \"<command>\" --apply`";
    assert_eq!(help[1..], [next, WAY]);
    assert_eq!(w.projects.declared(&parsed("widget")), None);

    // The same for a reader: one line per part.
    let env = Env::new(BIN).in_checkout(checkout());
    let out = w.run_in(&env, &["onboard"]);
    assert_eq!(out.code, 0);
    assert!(
        out.stdout
            .starts_with("onboard: preview, nothing is written yet\nproject: widget\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("\nmissing[1]: check\n"),
        "{}",
        out.stdout
    );
}

#[test]
fn with_the_check_named_the_preview_gives_the_command_line_that_declares_exactly_that() {
    let w = nobody();
    let flags = ["--check", " mise run it's-check ", "--time-limit", "600"];
    let (code, said) = onboard(&w, None, Some(checkout()), &flags);
    assert_eq!(code, 0, "{said}");
    assert_eq!(said["check"], "mise run it's-check");
    assert_eq!(said["missing"], json!([]));
    let line = "Show this to the Slayer. On their yes run `maykr onboard --key widget --remote \
                git@forge.example:Acme/Widget.git --base trunk --check 'mise run it'\\''s-check' \
                --time-limit 600 --apply`";
    assert_eq!(help(&said), [line, WAY]);
}

#[test]
fn with_apply_the_daemon_writes_the_declaration_down_and_adds_the_project() {
    let w = empty();
    let widget: ProjectKey = parsed("widget");
    let flags = ["--check", "mise run check", "--apply"];
    let (code, said) = onboard(&w, Some(&w.slayer), Some(checkout()), &flags);
    assert_eq!(code, 0, "{said}");
    assert_eq!(said["type"], "project_declared");
    assert_eq!(
        (&said["project"], &said["created"]),
        (&json!("widget"), &json!(true))
    );
    let declared = Declaration {
        remote: "git@forge.example:Acme/Widget.git".to_owned(),
        base: Some("trunk".to_owned()),
        repository: Some(parsed("forge.example/Acme/Widget")),
        // One command line, run by the shell.
        check: ["/bin/sh", "-c", "mise run check"]
            .map(str::to_owned)
            .into(),
        time_limit: 1800,
    };
    assert_eq!(w.projects.declared(&widget), Some(declared));
    assert_eq!(
        w.slayer(&["project", "list"])["projects"],
        json!(["widget"])
    );

    // A second time nothing is written: said for every file, and what to do.
    let env = Env::new(BIN)
        .with(TOKEN_ENV, &w.slayer)
        .in_checkout(checkout());
    let out = w.run_in(&env, &["onboard", "--check", "another", "--apply"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.contains("created: false"), "{}", out.stdout);
    let files = "files[2]{file,state}:\n  forge.toml,kept\n  gate.toml,kept\n";
    assert!(out.stdout.contains(files), "{}", out.stdout);
    assert!(out.stdout.contains("was kept as it is"), "{}", out.stdout);
}

#[test]
fn onboarding_ends_with_the_command_that_opens_the_uac() {
    let w = empty();
    let env = Env::new(BIN)
        .with(TOKEN_ENV, &w.slayer)
        .in_checkout(checkout());
    let line = ["onboard", "--check", "mise run check", "--apply"];
    let out = w.run_in(&env, &line);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let last = "Run `maykr open uac --project widget` to open the UAC and talk to it about the \
                Project (Slayer only)";
    assert_eq!(out.stdout.lines().last().map(str::trim), Some(last));
    // And when the Project was there already.
    let out = w.run_in(&env, &line);
    assert_eq!(out.stdout.lines().last().map(str::trim), Some(last));
    // And that command opens it.
    let out = w.toon(&w.slayer, &["open", "uac", "--project", "widget"]);
    assert!(out.contains("\nseat: uac@widget\n"), "{out}");
}

#[test]
fn what_the_slayer_names_wins_over_what_the_checkout_says() {
    let w = empty();
    let flags = [
        "--key",
        "gadget",
        "--remote",
        "ssh://git@forge.example:2222/acme/gadget.git",
        "--base",
        "main",
        "--check",
        "make check",
        "--time-limit",
        "60",
        "--apply",
    ];
    let (code, said) = onboard(&w, Some(&w.slayer), Some(checkout()), &flags);
    assert_eq!(code, 0, "{said}");
    let declared = w.projects.declared(&parsed("gadget")).expect("declared");
    assert_eq!(
        declared.remote,
        "ssh://git@forge.example:2222/acme/gadget.git"
    );
    assert_eq!(declared.base.as_deref(), Some("main"));
    // The port of the connection is no part of the repository's name.
    assert_eq!(
        declared.repository,
        Some(parsed("forge.example/acme/gadget"))
    );
    assert_eq!(declared.time_limit, 60);
}

#[test]
fn outside_a_checkout_onboard_says_what_is_missing_and_apply_declares_nothing() {
    let w = empty();
    let (code, said) = onboard(&w, Some(&w.slayer), None, &[]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(said["missing"], json!(["key", "remote", "check"]));
    let help = help(&said);
    assert!(help[0].contains("--remote <address>"), "{help:?}");
    assert!(help[1].contains("--key <key>"), "{help:?}");
    assert_eq!(
        help[3..],
        [
            "Then run `maykr onboard --check \"<command>\" --apply`",
            WAY
        ]
    );

    // With --apply it is a command line that cannot be carried out.
    let (code, said) = onboard(&w, Some(&w.slayer), None, &["--apply"]);
    assert_eq!(code, 2, "{said}");
    assert_eq!(said["error"]["code"], "usage");
    let message = text(&said["error"]["message"]);
    assert!(
        message.contains("key and remote and check is missing"),
        "{message}"
    );
    // The check alone is missing in a checkout.
    let (code, said) = onboard(&w, Some(&w.slayer), Some(checkout()), &["--apply"]);
    assert_eq!(code, 2, "{said}");
    assert!(text(&said["error"]["message"]).contains("nothing was declared, check is missing"));
    assert_eq!(w.slayer(&["project", "list"])["projects"], json!([]));
}

#[test]
fn a_name_that_is_no_key_is_said_and_a_path_on_this_host_names_no_repository() {
    let w = nobody();
    let dotted = Checkout {
        remotes: vec![Remote::origin("https://forge.example/acme/web.site.git")],
        ..checkout()
    };
    let (_, said) = onboard(&w, None, Some(dotted), &["--check", "true"]);
    assert_eq!(said["project"], Value::Null);
    assert_eq!(said["missing"], json!(["key"]));
    assert!(help(&said)[0].starts_with("\"web.site\" is no key: name one with `--key <key>`"));

    // A key that is none is a wrong command line, whatever else is known.
    let (code, said) = onboard(&w, None, Some(checkout()), &["--key", "Web Site"]);
    assert_eq!(code, 2, "{said}");

    // A remote that is a directory: its name is the key, and no forge is named.
    let local = Checkout {
        name: Some("elsewhere".to_owned()),
        remotes: vec![Remote::origin("/srv/git/Tools.git")],
        ..Checkout::default()
    };
    let (_, said) = onboard(&w, None, Some(local), &[]);
    assert_eq!(said["project"], "tools");
    assert_eq!(said["repository"], Value::Null);
    assert_eq!(said["base"], Value::Null);
    // A checkout without a remote is named after its directory.
    let alone = Checkout {
        name: Some("Scratch".to_owned()),
        ..Checkout::default()
    };
    let (_, said) = onboard(&w, None, Some(alone), &[]);
    assert_eq!(said["project"], "scratch");
    assert_eq!(said["missing"], json!(["remote", "check"]));
}

#[test]
fn a_session_onboards_no_project() {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let flags = ["--check", "true", "--apply"];
    let (code, said) = onboard(&m.w, Some(&session), Some(checkout()), &flags);
    assert_eq!(code, 1, "{said}");
    assert_eq!(said["error"]["code"], "not_slayer");
    assert_eq!(m.w.projects.declared(&parsed("widget")), None);
}

/// The same look serves the box of the HUD: what it proposes there, it
/// proposes here.
#[test]
fn the_prefix_of_an_old_store_is_the_key_that_is_proposed() {
    let w = nobody();
    let with_old = |prefix: Option<&str>, beads| Checkout {
        old: Some(OldStore {
            dir: "/work/widget/.bare".into(),
            prefix: prefix.map(str::to_owned),
            beads,
        }),
        ..checkout()
    };

    let (_, said) = onboard(&w, None, Some(with_old(Some("wd"), Some(41))), &[]);
    assert_eq!(said["project"], "wd");
    assert_eq!(
        said["old_store"],
        json!({"dir": "/work/widget/.bare", "prefix": "wd", "beads": 41})
    );
    // A key that is named wins, and a store that does not say its prefix
    // leaves the name of the repository.
    let (_, said) = onboard(
        &w,
        None,
        Some(with_old(Some("wd"), None)),
        &["--key", "other"],
    );
    assert_eq!(said["project"], "other");
    let (_, said) = onboard(&w, None, Some(with_old(None, None)), &[]);
    assert_eq!(said["project"], "widget");
    assert_eq!(said["old_store"], json!({"dir": "/work/widget/.bare"}));
    // Without an old store nothing is said of one.
    let (_, said) = onboard(&w, None, Some(checkout()), &[]);
    assert_eq!(said.get("old_store"), None);
}

#[test]
fn origin_is_proposed_among_several_remotes_and_the_others_are_offered() {
    let w = nobody();
    let several = Checkout {
        remotes: vec![
            Remote {
                name: "fork".to_owned(),
                url: "git@forge.example:me/gadget.git".to_owned(),
            },
            Remote::origin("git@forge.example:Acme/Widget.git"),
        ],
        ..checkout()
    };

    let (_, said) = onboard(&w, None, Some(several.clone()), &["--check", "true"]);

    assert_eq!(said["remote"], "git@forge.example:Acme/Widget.git");
    assert_eq!(said["project"], "widget");
    let offered = "This checkout has 2 remotes, and `origin` is proposed. For another name its \
                   address with `--remote`: fork git@forge.example:me/gadget.git";
    assert!(help(&said).contains(&offered), "{said}");
    // The key goes with the remote that is named.
    let other = ["--remote", "git@forge.example:me/gadget.git"];
    let (_, said) = onboard(&w, None, Some(several), &other);
    assert_eq!(said["project"], "gadget");
    // One remote is not offered.
    let (_, said) = onboard(&w, None, Some(checkout()), &[]);
    assert!(
        !help(&said).iter().any(|line| line.contains("remotes")),
        "{said}"
    );
}
