//! What a role file says: what the role needs of an Arena, the prompt,
//! the harness, what the role may do. And the three role files maykr ships.

mod scratch;

use std::collections::BTreeMap;
use std::path::Path;

use maykr_api::MayOpen;
use maykr_core::harness::May;
use maykr_core::harness_config::{Setting, Value};
use maykr_core::rule::SeatScope;
use maykr_core::{ProjectKey, RoleName, Tier, protocol, tier};
use maykr_daemon::allowed::Known;
use maykr_daemon::arenas::ARENAS;
use maykr_daemon::files::{self, DEFAULT_ROLES, FilesError, OpenByHand, ProjectFiles};
use maykr_daemon::launch::{HOUSE, OPENED, told};
use maykr_daemon::programs::PROGRAMS;
use maykr_daemon::{CONFIG_ENV, Home, RoleSetup, STATE_ENV, profiles};
use maykr_engine::{ModelChoice, Tiers};
use scratch::Scratch;

fn home(scratch: &Scratch) -> Home {
    let config = scratch.path().join("config").display().to_string();
    let state = scratch.path().join("state").display().to_string();
    Home::from_env(|name| match name {
        CONFIG_ENV => Some(config.clone()),
        STATE_ENV => Some(state.clone()),
        _ => None,
    })
    .expect("a home")
}

fn project() -> ProjectKey {
    "maykr".parse().expect("a project key")
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    std::fs::write(path, text).expect("a file");
}

/// The harnesses a daemon has an adapter for.
fn known(names: &[&str]) -> Vec<Known> {
    let known = |&name: &&str| Known {
        name: name.to_owned(),
        several: false,
        effort: Some("level".to_owned()),
    };
    names.iter().map(known).collect()
}

/// What a daemon reads there that has an adapter for the harness most
/// roles here name.
fn load(home: &Home) -> Result<ProjectFiles, FilesError> {
    files::load(home, &project(), &known(&["some-agent"]))
}

fn setup<'f>(files: &'f ProjectFiles, role: &str) -> &'f RoleSetup {
    &files.setups[&role.parse::<RoleName>().unwrap()]
}

const LIMITS: &str = "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n";

/// A home whose Project has the limits and the role files given.
fn with_roles(scratch: &Scratch, roles: &[(&str, &str)]) -> Home {
    let home = home(scratch);
    let dir = home.project_config(&project());
    write(&dir.join("limits.toml"), LIMITS);
    for (name, text) in roles {
        write(&dir.join(format!("roles/{name}.toml")), text);
    }
    home
}

/// The two Arenas of the first install, the daemon's own first.
const TWO_ARENAS: &str = r#"
[[arena]]
name = "ganymede"
capabilities = ["daemon"]

[[arena]]
name = "triton"
capabilities = ["build"]
"#;

#[test]
fn a_role_file_says_what_the_role_is_told_what_runs_it_and_what_it_may_do() {
    let scratch = Scratch::new("roles");
    let file = r#"
arena = "triton"
scope = "bead"
claims = true
needs = ["build", "gpu"]
may = ["read", "shell"]
asks = true
prompt = """
You are the test's role.
Do one thing.
"""

[harness]
name = "some-agent"
model = "large"
"#;
    let home = with_roles(&scratch, &[("sentinel", file)]);

    let files = load(&home).unwrap();

    let name = "sentinel".parse().unwrap();
    let engine = &files.config.roles[&name];
    assert_eq!((engine.scope, engine.claims), (SeatScope::Bead, true));
    assert_eq!(engine.model, ModelChoice::Named("large".to_owned()));
    let setup = &files.setups[&name];
    assert_eq!(setup.prompt, "You are the test's role.\nDo one thing.\n");
    assert_eq!(setup.needs, ["build", "gpu"]);
    assert_eq!(setup.may, [May::Read, May::Shell]);
    assert!(setup.asks);
    assert_eq!(setup.harness, "some-agent");
}

#[test]
fn a_role_may_nothing_and_asks_nobody_unless_the_file_says_so() {
    let scratch = Scratch::new("roles");
    let file = "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
                [harness]\nname = \"some-agent\"\n";
    let home = with_roles(&scratch, &[("uac", file)]);

    let files = load(&home).unwrap();

    let uac = "uac".parse().unwrap();
    let setup = &files.setups[&uac];
    assert!(!setup.asks);
    assert_eq!((setup.may.len(), setup.needs.len()), (0, 0));
    assert_eq!(files.config.roles[&uac].model, ModelChoice::Harness);
}

/// A role file that says how its role is run, with one more line.
fn with_line(more: &str) -> String {
    format!(
        "arena = \"ganymede\"\nscope = \"project\"\n{more}prompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"some-agent\"\n"
    )
}

/// The same role file with more at its end: in its `[harness]`, or in a
/// table of its own.
fn with_end(more: &str) -> String {
    format!("{}{more}", with_line(""))
}

/// What a role is run with whose file ends so.
fn ending(more: &str) -> RoleSetup {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &with_end(more))]);
    let files = load(&home).unwrap_or_else(|refused| panic!("{more}: {refused}"));
    setup(&files, "uac").clone()
}

/// Why this role file is refused. The refusal names the file.
fn refusal(file: &str) -> String {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", file)]);
    match load(&home) {
        Err(FilesError::Invalid { path, reason }) => {
            assert!(path.ends_with("roles/uac.toml"), "{path:?}");
            reason
        }
        other => panic!("{file}: {other:?}"),
    }
}

#[test]
fn a_role_file_says_whether_it_is_opened_by_hand_and_with_which_default() {
    // Without the table the Slayer cannot open the role.
    assert_eq!(ending("").open, None);
    // With it he can, and is proposed a session that asks, unless the file
    // proposes yolo.
    let asking = Some(OpenByHand {
        yolo: false,
        interactive: false,
    });
    assert_eq!(ending("\n[open]\n").open, asking);
    assert_eq!(ending("\n[open]\nyolo = false\n").open, asking);
    let yolo = Some(OpenByHand {
        yolo: true,
        interactive: false,
    });
    assert_eq!(ending("\n[open]\nyolo = true\n").open, yolo);
}

/// Only the coordinating role acts with the Slayer's account, and only when
/// its file says so.
#[test]
fn only_the_coordinating_role_can_act_as_the_slayer_and_only_by_its_file() {
    let read = |roles: &[(&str, &str)]| {
        let scratch = Scratch::new("roles");
        load(&with_roles(&scratch, roles))
    };
    let line = with_line("acts_as = \"slayer\"\n");

    assert_eq!(
        read(&[("uac", &with_end(""))]).unwrap().acts_as_slayer,
        None
    );
    let files = read(&[("uac", &line)]).unwrap();
    assert_eq!(files.acts_as_slayer, Some("uac".parse().unwrap()));
    let shipped = shipped().acts_as_slayer;
    assert_eq!(shipped, Some("uac".parse().unwrap()), "as it is shipped");

    let refused = read(&[("uac", &with_end("")), ("pm", &line)]).unwrap_err();
    let said = refused.to_string();
    assert!(
        said.contains("pm.toml") && said.contains("acts_as") && said.contains("uac"),
        "{said}"
    );
    let reason = refusal(&with_line("acts_as = \"sentinel\"\n"));
    assert!(reason.contains("expected `slayer`"), "{reason}");
}

#[test]
fn another_key_in_the_open_table_is_refused() {
    for (key, said) in [
        ("harness = \"some-agent\"\n", "unknown field `harness`"),
        ("yolos = true\n", "unknown field `yolos`"),
        // A yes or a no, and no word.
        ("yolo = \"opened\"\n", "expected a boolean"),
    ] {
        let reason = refusal(&with_end(&format!("\n[open]\n{key}")));
        assert!(reason.contains(said), "{key}: {reason}");
    }
}

/// The mode stood in a line of its own before there was a table for it. No
/// code reads that line any more, and it is not passed over in silence.
#[test]
fn the_old_yolo_line_is_refused_by_name() {
    for word in ["\"opened\"", "\"never\"", "true"] {
        let reason = refusal(&with_line(&format!("yolo = {word}\n")));
        assert!(reason.contains("line 3"), "{word}: {reason}");
        assert!(reason.contains("unknown field `yolo`"), "{word}: {reason}");
    }
    // A role nothing says how to run is read all the same.
    let bare = "arena = \"ganymede\"\nscope = \"project\"\nyolo = \"opened\"\n";
    assert!(refusal(bare).contains("unknown field `yolo`"));
}

/// Every home that was set up before has that line, and the refusal is what
/// its Slayer reads. So it says what comes in its place, in words: `maykrd
/// check` prints it all on one line. Whoever does what it says has a role
/// file again, and one that says what the old one said.
#[test]
fn the_refusal_of_the_old_yolo_line_prints_what_to_write_instead() {
    for (word, yolo) in [
        ("\"opened\"", true),
        ("true", true),
        ("\"never\"", false),
        ("false", false),
    ] {
        let line = format!("yolo = {word}\n");
        let old = with_line(&line);

        let reason = refusal(&old);

        let told = "Take the line `yolo` out, and write two lines at the end of the file: ";
        let (_, lines) = reason.split_once(told).unwrap_or_else(|| {
            panic!("{word}: it does not say what to write, and where: {reason}");
        });
        let lines: Vec<&str> = lines.split('`').skip(1).step_by(2).collect();
        assert_eq!(lines.len(), 2, "{word}: {reason}");
        let new = format!("{}{}\n", old.replace(&line, ""), lines.join("\n"));
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &new)]);
        let files = load(&home).unwrap_or_else(|refused| panic!("{new}: {refused}"));
        let open = setup(&files, "uac").open;
        assert_eq!(
            open,
            Some(OpenByHand {
                yolo,
                interactive: false
            }),
            "{word}"
        );
    }

    // The table is there already, or the role is none that can be opened:
    // only the line goes.
    let old = with_line("yolo = \"opened\"\n");
    let bare = "arena = \"ganymede\"\nscope = \"project\"\nyolo = \"opened\"\n";
    for file in [
        format!("{old}\n[open]\nyolo = true\n"),
        old.replace("\"project\"", "\"bead\""),
        bare.to_owned(),
    ] {
        let reason = refusal(&file);
        assert!(reason.ends_with("Take the line `yolo` out."), "{reason}");
    }
}

/// A table takes every key that stands below it. So a line that is right by
/// itself can stand in the wrong one, and then the refusal says where the
/// other goes.
#[test]
fn a_key_that_fell_into_the_wrong_table_is_refused_and_told_where_it_goes() {
    // The table was put in the place of the old line, above the prompt.
    let above = "arena = \"ganymede\"\nscope = \"project\"\n\n[open]\nyolo = true\n\n\
                 prompt = \"Coordinate.\"\n\n[harness]\nname = \"some-agent\"\n";
    let reason = refusal(above);
    assert!(reason.contains("line 7"), "{reason}");
    assert!(reason.contains("unknown field `prompt`"), "{reason}");
    assert!(
        reason.contains("Move [open] with its own line to the end of the file."),
        "{reason}"
    );

    // The line went to the end of the file without its table.
    for word in ["true", "\"opened\""] {
        let reason = refusal(&with_end(&format!("yolo = {word}\n")));
        assert!(reason.contains("expected a sequence"), "{word}: {reason}");
        assert!(
            reason.contains("Below [harness] `yolo` lists the harnesses"),
            "{word}: {reason}"
        );
        assert!(reason.contains("below [open]"), "{word}: {reason}");
    }

    // What is merely wrong gets no advice about tables.
    for file in [
        with_line("yolos = true\n"),
        with_end("\n[open]\nyolos = true\n"),
        with_end("yolo = [1]\n"),
        "scope = \n".to_owned(),
    ] {
        let reason = refusal(&file);
        assert!(!reason.contains("[open]"), "{file}: {reason}");
    }
}

/// What can be opened is one seat of the Project, and something says how to
/// run it. A table that promises more would be offered to the Slayer and
/// then refused, with a text that says there is none.
#[test]
fn the_open_table_is_refused_on_a_role_that_cannot_be_opened() {
    let of_a_bead = with_end("\n[open]\n").replace("\"project\"", "\"bead\"");
    let reason = refusal(&of_a_bead);
    assert!(
        reason.contains("[open] is for a role with one seat per Project"),
        "{reason}"
    );

    let bare = "arena = \"ganymede\"\nscope = \"project\"\n\n[open]\nyolo = true\n";
    let reason = refusal(bare);
    assert!(
        reason.contains("nothing says how to run what is opened"),
        "{reason}"
    );
}

#[test]
fn a_role_file_lists_the_harnesses_it_runs_on_without_checks_by_itself() {
    assert_eq!(ending("").yolo_alone, Vec::<String>::new());
    // A name nobody has an adapter for counts for nothing and refuses
    // nothing: the line can stand there before the adapter does.
    let listed = ending("yolo = [\"some-agent\", \"another\"]\n").yolo_alone;
    assert_eq!(listed, ["some-agent", "another"]);

    // A list and no flag: a role that goes to another harness does not take
    // it along.
    for flag in ["yolo = true\n", "yolo = \"some-agent\"\n"] {
        let reason = refusal(&with_end(flag));
        assert!(reason.contains("expected a sequence"), "{flag}: {reason}");
    }
}

/// Who is opened by hand works alone, unless the role file says otherwise.
#[test]
fn a_role_file_proposes_whether_the_slayer_talks_with_an_opened_session() {
    for (table, interactive) in [
        ("[open]\n", false),
        ("[open]\ninteractive = true\n", true),
        ("[open]\ninteractive = false\n", false),
    ] {
        let scratch = Scratch::new("roles");
        let bare = "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"You are the UAC.\"\n[harness]\nname = \"some-agent\"\n";
        let home = with_roles(&scratch, &[("uac", &format!("{bare}{table}"))]);
        let files = load(&home).unwrap_or_else(|refused| panic!("{table}: {refused}"));

        let open = setup(&files, "uac").open.expect("it is opened by hand");

        assert_eq!(open.interactive, interactive, "{table}");
        let proposed = setup(&files, "uac").may_open().expect("it may be opened");
        assert_eq!(proposed.interactive, interactive, "{table}");
    }
}

#[test]
fn of_the_shipped_roles_uac_and_pm_are_opened_by_hand_and_only_the_uac_in_yolo() {
    let files = shipped();

    let open = |name: &str| setup(&files, name).open;
    assert_eq!(
        open("uac"),
        Some(OpenByHand {
            yolo: true,
            interactive: true
        })
    );
    assert_eq!(
        open("pm"),
        Some(OpenByHand {
            yolo: false,
            interactive: false
        })
    );
    assert_eq!(open("sentinel"), None);
    // It is the last table of a file: what a later version adds to the
    // others goes above it.
    for (name, last) in [
        ("uac", "[open]"),
        ("pm", "[open]"),
        ("sentinel", "[harness]"),
    ] {
        let mut shipped = DEFAULT_ROLES.iter();
        let (_, text) = shipped.find(|(role, _)| *role == name).expect(name);
        let tables: Vec<&str> = text.lines().filter(|line| line.starts_with('[')).collect();
        assert_eq!(tables.last(), Some(&last), "{name}");
        assert_eq!(tables[0], "[harness]", "{name}");
    }
    // In yolo the UAC has a tool for everything: its file says no longer
    // that it has none, and still that it never changes a file.
    let prompt = &setup(&files, "uac").prompt;
    assert!(!prompt.contains("You have no tool for it"), "{prompt}");
    assert!(prompt.contains("Never change files in a repository"));
}

#[test]
fn no_shipped_role_runs_without_checks_by_itself_on_the_harness_it_names() {
    let files = shipped();

    for (name, setup) in &files.setups {
        assert!(!setup.yolo_alone.contains(&setup.harness), "{name}");
        // Only the Sentinel lists one at all.
        let listed = usize::from(name.as_str() == "sentinel");
        assert_eq!(setup.yolo_alone.len(), listed, "{name}");
    }
}

/// One place makes of the role files what a surface is told and what the
/// opener goes by.
#[test]
fn what_can_be_opened_is_told_with_the_reason_for_each_harness_that_may_not_run() {
    let files = on_two_hosts("\n[open]\nyolo = true\n", "\n[open]\n");

    let openings = files.openings();

    let why = |role: &str, harness: &str| {
        let refused = setup(&files, role).allows(harness);
        (harness.to_owned(), refused.expect_err(harness).to_string())
    };
    let uac = MayOpen {
        interactive: false,
        harness: "alpha".to_owned(),
        harnesses: vec!["alpha".to_owned()],
        yolo: true,
        refused: BTreeMap::from([why("uac", "beta"), why("uac", "gamma")]),
    };
    // The one its file names may not run there: it is named all the same,
    // and what can be chosen is another.
    let pm = MayOpen {
        interactive: false,
        harness: "alpha".to_owned(),
        harnesses: vec!["beta".to_owned()],
        yolo: false,
        refused: BTreeMap::from([why("pm", "alpha"), why("pm", "gamma")]),
    };
    let role = |name: &str| name.parse::<RoleName>().unwrap();
    let wanted = BTreeMap::from([(role("uac"), uac), (role("pm"), pm)]);
    assert_eq!(openings, wanted);

    // A role whose file has no table is not there.
    assert_eq!(on_two_hosts("", "").openings(), BTreeMap::new());
}

/// The programs of the daemon's own host, and those of triton.
const TWO_HOSTS: &str = r#"
store = "/opt/maykr/bin/store-tool"
mux = "/opt/maykr/bin/mux-tool"
git = "/usr/bin/git"
maykr = "/opt/maykr/bin/maykr"
shim = "/opt/maykr/bin/maykr-shim"
path = ["/usr/bin", "/bin"]

[harness]
alpha = "/opt/alpha"

[arena.triton]
git = "/usr/bin/git"
maykr = "/opt/maykr/bin/maykr"
shim = "/opt/maykr/bin/maykr-shim"
path = ["/usr/bin", "/bin"]

[arena.triton.harness]
beta = "/opt/beta"
"#;

/// A UAC on the daemon's own host and a PM on another, and each names
/// alpha: that one has its program on the first, and beta on the second. The
/// files of the roles end so.
fn home_on_two_hosts(scratch: &Scratch, uac: &str, pm: &str) -> Home {
    let role = |arena: &str, end: &str| {
        let on_alpha = with_end(end).replace("some-agent", "alpha");
        on_alpha.replace("ganymede", arena)
    };
    let home = with_roles(
        scratch,
        &[("uac", &role("ganymede", uac)), ("pm", &role("triton", pm))],
    );
    let arenas = "[[arena]]\nname = \"ganymede\"\nmux = \"own\"\n\n\
                  [[arena]]\nname = \"triton\"\nmux = \"own\"\nreach = \"ssh:second.example\"\n";
    write(&home.config().join(ARENAS), arenas);
    write(&home.config().join(PROGRAMS), TWO_HOSTS);
    let level = |harness: &str| format!("[managed]\nlevel = \"of {harness}\"\n");
    for harness in ["alpha", "beta"] {
        write(&profiles::global_file(&home, harness), &level(harness));
    }
    let of_role = home
        .project_config(&project())
        .join("harness/beta/uac.toml");
    write(&of_role, "[managed]\nupdates = \"off\"\n");
    home
}

/// What a daemon reads there that has an adapter for alpha, beta and gamma.
fn on_two_hosts(uac: &str, pm: &str) -> ProjectFiles {
    let scratch = Scratch::new("roles");
    let home = home_on_two_hosts(&scratch, uac, pm);
    let known = known(&["alpha", "beta", "gamma"]);
    files::load(&home, &project(), &known).unwrap()
}

#[test]
fn what_may_run_a_role_is_asked_when_its_files_are_read_and_kept_with_it() {
    let files = on_two_hosts("", "");

    // Each harness by the programs of the Arena the role runs in.
    let runs = |role: &str| {
        let may = setup(&files, role).harnesses.iter().flatten();
        may.map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(
        (runs("uac"), runs("pm")),
        (vec!["alpha".to_owned()], vec!["beta".to_owned()])
    );
    let uac = setup(&files, "uac");
    assert_eq!(uac.harnesses.len(), 3, "each that is known has an answer");
    assert_eq!(
        uac.allows("alpha").map(ToString::to_string),
        Ok("alpha".to_owned())
    );
    let why = |harness: &str| uac.allows(harness).expect_err(harness).to_string();
    assert!(
        why("beta").contains("names no program for it"),
        "{}",
        why("beta")
    );
    // One nobody has an adapter for is not in the answer, and is refused
    // all the same.
    assert!(why("omega").contains("no adapter"), "{}", why("omega"));
    assert!(
        why("omega").contains("alpha, beta, gamma"),
        "{}",
        why("omega")
    );

    // The configuration of each that has one, in the layers of the role.
    let profiles: Vec<&String> = uac.profiles.keys().collect();
    assert_eq!(profiles, ["alpha", "beta"]);
    let says = |role: &str, harness: &str, key: &str| {
        let profile = &setup(&files, role).profiles[harness];
        profile.get(&key.parse().unwrap()).cloned()
    };
    let managed = |text: &str| Some(Setting::Managed(Value::String(text.to_owned())));
    assert_eq!(says("uac", "alpha", "level"), managed("of alpha"));
    assert_eq!(says("uac", "beta", "level"), managed("of beta"));
    assert_eq!(says("uac", "beta", "updates"), managed("off"));
    assert_eq!(says("pm", "beta", "updates"), None);
}

/// An onboarding session belongs to no Project: no role file of one says
/// how it runs. It runs as the coordinating role maykr ships is opened, and
/// is told what is its own.
#[test]
fn an_onboarding_session_runs_as_the_shipped_coordinating_role_is_opened() {
    let scratch = Scratch::new("roles");
    let home = home_on_two_hosts(&scratch, "", "");
    let known = known(&["alpha", "beta", "gamma"]);
    let arenas = maykr_daemon::arenas::load(&home).unwrap().expect("arenas");
    let on = |arena: &str| {
        let arena = arenas.get(&arena.parse().unwrap()).expect("declared");
        files::onboard(&home, arena, &known).unwrap()
    };

    let near = on("ganymede");

    let coordinator = setup(&shipped(), "uac").clone();
    assert_eq!(near.harness, coordinator.harness);
    assert_eq!(near.open, coordinator.open);
    assert_eq!(near.may, coordinator.may);
    // The Slayer sits at its window: what it may not do, it asks him.
    assert!(near.asks);
    assert_eq!(near.yolo_alone, [""; 0]);
    assert_eq!(near.prompt, files::ONBOARD_PROMPT);
    // Each harness by the programs of the Arena it runs in, with what is
    // declared for every host: no Project has a layer for it.
    let runs = |setup: &RoleSetup| {
        let may = setup.harnesses.iter().flatten();
        may.map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(runs(&near), ["alpha"]);
    assert_eq!(runs(&on("triton")), ["beta"]);
    assert_eq!(near.harnesses.len(), 3, "each that is known has an answer");
    let profiles: Vec<&String> = near.profiles.keys().collect();
    assert_eq!(profiles, ["alpha", "beta"]);
    let level = near.profiles["beta"]
        .get(&"level".parse().unwrap())
        .cloned();
    assert_eq!(
        level,
        Some(Setting::Managed(Value::String("of beta".to_owned())))
    );
    let updates = near.profiles["beta"].get(&"updates".parse().unwrap());
    assert_eq!(
        updates, None,
        "the layer of a role of a Project is not its own"
    );

    // What the box is proposed: the one of the role file where that may
    // run there, else the first that may.
    let may = near.may_open().expect("it is opened by hand");
    assert_eq!(may.yolo, coordinator.open.expect("opened").yolo);
    assert_eq!(may.harnesses, ["alpha"]);
    assert_eq!(may.refused.len(), 2);
}

#[test]
fn what_an_onboarding_session_is_told_is_its_own() {
    let prompt = files::ONBOARD_PROMPT;
    let said = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    for must in [
        "You hold no seat",
        "every `maykr` command you run is the Slayer's own",
        "`maykr guide onboard`",
        "show a preview",
        "Never push",
        "Run no program of the repository before the Slayer says so",
    ] {
        assert!(said.contains(must), "it does not say {must:?}");
    }
    // What a session in a seat is told does not hold here.
    for of_a_seat in ["maykr brief", "maykr report", HOUSE] {
        assert!(!prompt.contains(of_a_seat), "{of_a_seat:?}");
    }
    assert!(prompt.lines().all(|line| line.len() <= 100));
    assert!(prompt.ends_with('\n'));
}

/// Where an Arena on another host has no table of its own, nobody said what
/// lies there, and the programs of the daemon's own host are not meant.
#[test]
fn an_arena_on_another_host_does_not_borrow_the_programs_of_the_daemons_own() {
    let scratch = Scratch::new("roles");
    let home = home_on_two_hosts(&scratch, "", "");
    let own = TWO_HOSTS.split_once("[arena.triton]").expect("its table").0;
    write(&home.config().join(PROGRAMS), own);

    let files = files::load(&home, &project(), &known(&["alpha"])).unwrap();

    assert!(setup(&files, "uac").allows("alpha").is_ok());
    let refused = setup(&files, "pm").allows("alpha").expect_err("not there");
    assert!(
        refused.fix.contains("[arena.triton.harness]"),
        "{refused:?}"
    );
}

/// It is told what is so, and not that the file of that harness lacks the
/// table of the tiers.
#[test]
fn a_role_on_a_tier_of_a_harness_without_an_adapter_is_refused_for_the_adapter() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("tier = \"balanced\"\n"))]);
    write(&profiles::global_file(&home, "some-agent"), TIERS);

    let files = files::load(&home, &project(), &known(&["alpha"])).expect("it is read");

    let refused = setup(&files, "uac").allows("some-agent").unwrap_err();
    assert!(refused.message.contains("no adapter"), "{refused}");
}

/// Something is declared for that harness, and nobody can say what. That is
/// not "not there": `maykrd init` leaves a link alone, so whoever is sent to
/// it goes in a circle.
#[test]
fn a_harness_whose_file_is_a_link_that_leads_nowhere_is_named_as_that() {
    for end in ["tier = \"balanced\"\n", ""] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &with_end(end))]);
        let file = profiles::global_file(&home, "some-agent");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("nowhere", &file).unwrap();

        let refused = load(&home).expect_err("nobody can say what is declared");

        let FilesError::Unreadable { path, reason } = &refused else {
            panic!("{end:?}: {refused:?}");
        };
        assert_eq!(path, &file, "{end:?}");
        assert!(reason.contains("leads nowhere"), "{end:?}: {reason}");
    }
}

#[test]
fn a_home_without_programs_is_read_and_lets_no_harness_run() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &with_line(""))]);
    write(&profiles::global_file(&home, "some-agent"), TIERS);

    // Nor does one without Arenas: what is not there is named, one after the
    // other.
    let refused = |home: &Home| {
        let files = load(home).unwrap();
        setup(&files, "uac").allows("some-agent").unwrap_err()
    };
    assert!(
        refused(&home).message.contains(ARENAS),
        "{}",
        refused(&home)
    );
    let here = "[[arena]]\nname = \"ganymede\"\nmux = \"own\"\n";
    write(&home.config().join(ARENAS), here);
    assert!(
        refused(&home).message.contains(PROGRAMS),
        "{}",
        refused(&home)
    );

    // One that cannot be read is not one that names none.
    write(&home.config().join(PROGRAMS), "store = 1\n");
    let refused = load(&home).unwrap_err();
    let FilesError::Invalid { path, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert!(path.ends_with(PROGRAMS), "{path:?}");
}

#[test]
fn a_role_without_a_prompt_and_a_harness_is_one_no_session_can_be_started_for() {
    let scratch = Scratch::new("roles");
    let bare = "arena = \"ganymede\"\nscope = \"project\"\n";
    let home = with_roles(&scratch, &[("uac", bare)]);

    let files = load(&home).unwrap();

    // The engine knows the role; nothing says how to run it.
    assert!(files.config.roles.contains_key(&"uac".parse().unwrap()));
    assert!(files.setups.is_empty());
}

#[test]
fn half_a_setup_a_wrong_word_or_an_empty_prompt_refuses_the_configuration() {
    let head = "arena = \"ganymede\"\nscope = \"project\"\n";
    let harness = "\n[harness]\nname = \"some-agent\"\n";
    for (bad, said) in [
        (format!("{head}prompt = \"Coordinate.\"\n"), "harness"),
        (format!("{head}{harness}"), "prompt"),
        (format!("{head}prompt = \"  \\n\"\n{harness}"), "prompt"),
        (
            format!("{head}prompt = \"x\"\nmay = [\"everything\"]\n{harness}"),
            "everything",
        ),
        // A Session is the harness's normal program: there is no mode to
        // choose any more.
        (
            format!("{head}prompt = \"x\"\n{harness}mode = \"cli\"\n"),
            "mode",
        ),
        (
            format!("{head}prompt = \"x\"\n{harness}login = \"me\"\n"),
            "login",
        ),
        (
            format!("{head}prompt = \"x\"\n\n[harness]\nmodel = \"large\"\n"),
            "name",
        ),
        // The name of a harness names files of the configuration tree.
        (
            format!("{head}prompt = \"x\"\n\n[harness]\nname = \"../agent\"\n"),
            "harness",
        ),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &bad)]);
        let refused = load(&home).unwrap_err();
        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{bad}: {refused:?}");
        };
        assert!(path.ends_with("roles/uac.toml"), "{path:?}");
        assert!(reason.contains(said), "{bad}: {reason}");
    }
}

/// The role file of a coordinator whose `[harness]` says this about the
/// model.
fn on(says: &str) -> String {
    format!(
        "arena = \"some-arena\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"some-agent\"\n{says}"
    )
}

const TIERS: &str = "\
[tiers]
flagship = \"large\"
balanced = \"medium\"
budget = \"small\"
";

#[test]
fn a_role_names_a_model_or_a_tier_and_not_both() {
    let uac = "uac".parse().unwrap();
    for (says, model) in [
        ("tier = \"balanced\"\n", ModelChoice::Tier(Tier::Balanced)),
        (
            "model = \"special\"\n",
            ModelChoice::Named("special".to_owned()),
        ),
        ("", ModelChoice::Harness),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        write(&profiles::global_file(&home, "some-agent"), TIERS);
        let of_project = home.project_config(&project()).join("harness");
        let cheaper = "[tiers]\nbudget = \"tiny\"\n";
        write(&of_project.join("some-agent.toml"), cheaper);

        let files = load(&home).unwrap();

        let role = &files.config.roles[&uac];
        assert_eq!(role.model, model);
        // The table is there whatever the role says: a label may ask for a
        // tier. The narrower layer wins.
        let tiers = role.tiers.as_ref().expect("it names a harness");
        assert_eq!(tiers.harness, "some-agent");
        let models = &tiers.models["some-agent"];
        assert_eq!(models.of(Tier::Flagship), "large");
        assert_eq!(models.of(Tier::Budget), "tiny");
    }

    for (says, said) in [
        (
            "model = \"special\"\ntier = \"balanced\"\n",
            "a model and a tier",
        ),
        ("tier = \"huge\"\n", "\"huge\" is not a tier"),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        write(&profiles::global_file(&home, "some-agent"), TIERS);
        let refused = load(&home).unwrap_err();
        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{says}: {refused:?}");
        };
        assert!(path.ends_with("roles/uac.toml"), "{path:?}");
        assert!(reason.contains(said), "{says}: {reason}");
    }
}

#[test]
fn a_tier_without_a_model_refuses_the_configuration_and_prints_the_table_to_add() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("tier = \"balanced\"\n"))]);
    let file = profiles::global_file(&home, "some-agent");

    let refused = load(&home).unwrap_err();

    let FilesError::Invalid { path, reason } = &refused else {
        panic!("{refused:?}");
    };
    assert!(path.ends_with("roles/uac.toml"), "{path:?}");
    // Where it belongs, and who writes that file when it is not there.
    assert!(reason.contains(file.to_str().unwrap()), "{reason}");
    assert!(reason.contains("`maykrd init`"), "{reason}");
    // What it prints is all that was missing, but for the names, and it is
    // one line: so it can be typed from wherever it is shown.
    let table = &reason[reason.find("tiers = {").expect("a table")..];
    assert_eq!(table.matches("\"<model>\"").count(), 3, "{table}");
    assert!(!reason.contains('\n'), "{reason}");
    write(&file, &table.replace("<model>", "medium"));
    let files = load(&home).unwrap();
    let role = &files.config.roles[&"uac".parse().unwrap()];
    assert_eq!(role.model, ModelChoice::Tier(Tier::Balanced));
}

#[test]
fn a_table_that_leaves_a_tier_out_is_refused_whatever_the_role_says() {
    for says in ["tier = \"balanced\"\n", "model = \"special\"\n", ""] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        let part = TIERS.replace("budget = \"small\"\n", "");
        write(&profiles::global_file(&home, "some-agent"), &part);

        let refused = load(&home).unwrap_err().to_string();

        // The line to add, and none that is there. A second table would be
        // no TOML: the one there is has to get it.
        assert!(refused.contains("budget = \"<model>\""), "{refused}");
        assert!(!refused.contains("balanced = "), "{refused}");
        assert!(refused.contains("the table [tiers]"), "{refused}");
        assert!(!refused.contains('\n'), "{refused}");
    }
}

#[test]
fn a_harness_without_a_table_is_fine_for_a_role_that_names_no_tier() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("model = \"special\"\n"))]);

    let files = load(&home).unwrap();

    let role = &files.config.roles[&"uac".parse().unwrap()];
    let nothing = Tiers {
        harness: "some-agent".to_owned(),
        models: BTreeMap::new(),
        efforts: BTreeMap::new(),
    };
    assert_eq!(role.tiers, Some(nothing));
}

/// The Slayer may open the role on another harness than its file names.
/// What a tier stands for there, that one's own configuration says.
#[test]
fn the_tiers_of_every_harness_that_was_set_up_stand_beside_a_role() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("tier = \"balanced\"\n"))]);
    write(&profiles::global_file(&home, "some-agent"), TIERS);
    let other = TIERS.replace("medium", "fair");
    write(&profiles::global_file(&home, "other-agent"), &other);
    let of_role = home.project_config(&project()).join("harness/other-agent");
    let tiny = "[tiers]\nbudget = \"tiny\"\n";
    write(&of_role.join("uac.toml"), tiny);
    // One with a configuration and no table, and one nobody set up.
    let bare = "[managed]\nlevel = \"high\"\n";
    write(&profiles::global_file(&home, "third-agent"), bare);
    let known = known(&["some-agent", "other-agent", "third-agent", "fourth"]);

    let files = files::load(&home, &project(), &known).unwrap();

    let role = &files.config.roles[&"uac".parse().unwrap()];
    let tiers = role.tiers.as_ref().expect("it names a harness");
    let there: Vec<&str> = tiers.models.keys().map(String::as_str).collect();
    assert_eq!(there, ["other-agent", "some-agent"]);
    let balanced = |harness: &str| tiers.models[harness].of(Tier::Balanced);
    assert_eq!(balanced("some-agent"), "medium");
    assert_eq!(balanced("other-agent"), "fair");
    // Layer by layer, as for the one the role names.
    assert_eq!(tiers.models["other-agent"].of(Tier::Budget), "tiny");
}

/// Half a table is a mistake, on whichever harness it stands: a session
/// opened there would run on another model than was asked for, and nobody
/// would say so.
#[test]
fn a_table_of_another_harness_that_leaves_a_tier_out_is_refused_too() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("tier = \"balanced\"\n"))]);
    write(&profiles::global_file(&home, "some-agent"), TIERS);
    let file = profiles::global_file(&home, "other-agent");
    write(&file, &TIERS.replace("budget = \"small\"\n", ""));
    let known = known(&["some-agent", "other-agent"]);

    let refused = files::load(&home, &project(), &known).map(drop);

    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("other-agent"), "{refused}");
    assert!(refused.contains(file.to_str().unwrap()), "{refused}");
    assert!(refused.contains("budget = \"<model>\""), "{refused}");
    assert!(!refused.contains("some-agent"), "{refused}");
}

#[test]
fn a_role_runs_in_the_first_arena_that_has_everything_it_needs() {
    let scratch = Scratch::new("roles");
    let role = |needs: &str| format!("scope = \"project\"\nneeds = {needs}\n");
    let home = with_roles(
        &scratch,
        &[
            ("uac", &role("[]")),
            ("sentinel", &role("[\"build\"]")),
            ("pm", &role("[\"daemon\"]")),
        ],
    );
    write(&home.config().join(ARENAS), TWO_ARENAS);

    let files = load(&home).unwrap();

    let arena = |role: &str| files.config.roles[&role.parse().unwrap()].arena.to_string();
    // Nothing needed: the first Arena declared.
    assert_eq!(arena("uac"), "ganymede");
    assert_eq!(arena("sentinel"), "triton");
    assert_eq!(arena("pm"), "ganymede");
}

#[test]
fn a_role_no_arena_has_everything_for_refuses_the_configuration() {
    let scratch = Scratch::new("roles");
    let role = "scope = \"bead\"\nneeds = [\"build\", \"gpu\"]\n";
    let home = with_roles(&scratch, &[("sentinel", role)]);
    write(&home.config().join(ARENAS), TWO_ARENAS);

    let refused = load(&home).unwrap_err();

    let FilesError::Invalid { path, reason } = &refused else {
        panic!("{refused:?}");
    };
    assert!(path.ends_with("roles/sentinel.toml"), "{path:?}");
    // It says what is missing where, so the Slayer can declare it.
    assert!(reason.contains("gpu"), "{reason}");
    assert!(reason.contains("triton"), "{reason}");
}

#[test]
fn a_role_may_pin_its_arena_which_must_be_declared_and_have_what_it_needs() {
    let role =
        |arena: &str| format!("arena = \"{arena}\"\nscope = \"bead\"\nneeds = [\"build\"]\n");
    // The pin wins over the order of the Arenas.
    let both = "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"build\"]\n\n\
                [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\n";
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("sentinel", &role("triton"))]);
    write(&home.config().join(ARENAS), both);
    let files = load(&home).unwrap();
    let pinned = &files.config.roles[&"sentinel".parse().unwrap()].arena;
    assert_eq!(pinned.to_string(), "triton");

    for (arena, said) in [("proteus", "not declared"), ("ganymede", "build")] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("sentinel", &role(arena))]);
        write(&home.config().join(ARENAS), TWO_ARENAS);
        let refused = load(&home).unwrap_err();
        assert!(refused.to_string().contains(said), "{arena}: {refused}");
    }
}

#[test]
fn without_declared_arenas_a_role_must_name_its_arena() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", "scope = \"project\"\n")]);

    let refused = load(&home).unwrap_err();

    assert!(refused.to_string().contains(ARENAS), "{refused}");
}

/// The shipped roles, loaded. Their harness has a model for every tier.
fn shipped() -> ProjectFiles {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, DEFAULT_ROLES);
    write(&home.config().join(ARENAS), TWO_ARENAS);
    let mut harnesses = Vec::new();
    for (role, text) in DEFAULT_ROLES {
        let file: toml::Table = text.parse().unwrap_or_else(|e| panic!("{role}: {e}"));
        let harness = file["harness"]["name"].as_str().expect("a name").to_owned();
        write(&profiles::global_file(&home, &harness), TIERS);
        harnesses.push(harness);
    }
    let names: Vec<&str> = harnesses.iter().map(String::as_str).collect();
    files::load(&home, &project(), &known(&names)).unwrap()
}

#[test]
fn every_shipped_role_names_a_tier() {
    let files = shipped();

    let on = |name: &str| files.config.roles[&name.parse().unwrap()].model.clone();
    assert_eq!(on("pm"), ModelChoice::Tier(Tier::Flagship));
    assert_eq!(on("uac"), ModelChoice::Tier(Tier::Flagship));
    assert_eq!(on("sentinel"), ModelChoice::Tier(Tier::Balanced));
}

#[test]
fn the_uac_is_told_of_the_tier_labels_and_every_one_it_is_told_of_counts() {
    let (_, uac) = DEFAULT_ROLES
        .iter()
        .find(|(name, _)| *name == "uac")
        .expect("the UAC's file");
    // What a role is told to put on a bead is what the daemon reads there.
    let words = uac.split('`').flat_map(str::split_whitespace);
    let labels = words.filter(|word| word.starts_with(protocol::TIER));
    let named: Vec<Tier> = labels
        .map(|label| tier::of_label(label).expect("a tier").expect("a label"))
        .collect();
    assert_eq!(named, [Tier::Flagship, Tier::Budget]);
}

#[test]
fn maykr_ships_a_role_file_for_pm_uac_and_sentinel_that_the_daemon_loads() {
    let names: Vec<&str> = DEFAULT_ROLES.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["pm", "sentinel", "uac"]);

    let files = shipped();

    assert_eq!(files.setups.len(), 3);
    for (name, setup) in &files.setups {
        let prompt = &setup.prompt;
        // Short, and written for a reader who knows nothing else: how the
        // work comes, how it goes back, and what is never done.
        assert!(prompt.lines().count() <= 40, "{name}: too long to be read");
        assert!(prompt.lines().all(|line| line.len() <= 100), "{name}");
        for must in [
            "`maykr brief`",
            "maykr report",
            "Report once",
            "Never",
            "counts as crashed",
            "a hint or a refusal",
        ] {
            assert!(prompt.contains(must), "{name} does not say {must:?}");
        }
        // No tool call is refused before the brief any more: only the guard
        // is asked before one, and it knows nothing of briefs.
        for gone in ["tool call", "is refused", "Until you have fetched"] {
            assert!(!prompt.contains(gone), "{name} still says {gone:?}");
        }
        // Nobody sits at the window as a rule: what a shipped role may
        // not do is denied, not asked.
        assert!(!setup.asks, "{name}");
        assert!(!setup.harness.is_empty(), "{name}");
    }
    let role = |name: &str| name.parse().unwrap();
    // No shipped role names its Arena: what it needs decides.
    assert!(
        DEFAULT_ROLES
            .iter()
            .all(|(_, text)| !text.contains("\narena ="))
    );
    assert_eq!(files.setups[&role("sentinel")].needs, ["build"]);
    assert_eq!(
        files.config.roles[&role("sentinel")].arena.to_string(),
        "triton"
    );
    assert_eq!(
        files.config.roles[&role("uac")].arena.to_string(),
        "ganymede"
    );
    // Only the Sentinel claims a bead and changes files.
    assert!(files.config.roles[&role("sentinel")].claims);
    assert!(files.setups[&role("sentinel")].may.contains(&May::Write));
    for coordinating in ["pm", "uac"] {
        assert!(!files.config.roles[&role(coordinating)].claims);
        let may = &files.setups[&role(coordinating)].may;
        assert!(!may.contains(&May::Write) && !may.contains(&May::Shell));
    }
}

#[test]
fn a_role_is_told_what_every_session_is_told_and_then_what_its_file_says() {
    let files = shipped();
    let uac = &files.setups[files.rules.coordinator()];

    let text = told(uac);

    assert_eq!(text, format!("{HOUSE}\n{}", uac.prompt));
    assert!(
        text.contains("You are the UAC of a maykr Project"),
        "{text}"
    );
}

#[test]
fn the_coordinating_role_is_told_where_it_sees_what_stands_still() {
    let uac = DEFAULT_ROLES.iter().find(|(name, _)| *name == "uac");
    let (_, uac) = uac.expect("the role file of the coordinating role");
    assert!(uac.contains("Look at `maykr waits` on every wake"));
}

#[test]
fn every_session_is_told_of_hints_on_stderr_and_that_the_chat_is_no_channel() {
    for must in [
        "never through this chat",
        "stderr",
        "`maykr:`",
        "Do what the hint says",
        "If a person types to you here",
    ] {
        assert!(HOUSE.contains(must), "the house text does not say {must:?}");
    }
    assert!(HOUSE.lines().all(|line| line.len() <= 100));
    assert!(!HOUSE.contains("tool call"), "{HOUSE}");
}

#[test]
fn every_command_a_shipped_prompt_names_is_one_the_cli_has() {
    // The words after `maykr` in the prompts. A prompt that names a command
    // nobody has sends its reader into a wall.
    let known = [
        "brief", "show", "report", "ask", "post", "notify", "briefing", "ready", "list", "create",
        "assign", "land", "update", "comment", "inbox", "seat", "waits", "label", "decided", "dep",
    ];
    let house = ("the house text", HOUSE);
    let opened = ("the first instruction of an opened session", OPENED);
    for (name, text) in DEFAULT_ROLES.iter().chain([&house, &opened]) {
        for (at, _) in text.match_indices("`maykr ") {
            let rest = &text[at + 7..];
            if rest.starts_with("--help`") {
                continue;
            }
            let word: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
            assert!(known.contains(&word.as_str()), "{name}: `maykr {word}`");
        }
    }
}

/// How hard a model thinks is a key of the harness's own, and only its
/// adapter knows which. Where no layer says it, nobody knows.
#[test]
fn how_hard_a_model_thinks_is_read_from_the_configuration_of_its_harness() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("model = \"special\"\n"))]);
    let high = "[managed]\nlevel = \"high\"\n";
    write(&profiles::global_file(&home, "some-agent"), high);
    write(&profiles::global_file(&home, "other-agent"), TIERS);
    let efforts = |known: &[Known]| {
        let files = files::load(&home, &project(), known).unwrap();
        let role = &files.config.roles[&"uac".parse().unwrap()];
        role.tiers.clone().expect("it names a harness").efforts
    };
    let mut known = known(&["some-agent", "other-agent"]);

    let wanted = BTreeMap::from([("some-agent".to_owned(), "high".to_owned())]);
    assert_eq!(efforts(&known), wanted);

    for known in &mut known {
        known.effort = None;
    }
    assert_eq!(efforts(&known), BTreeMap::new());
}
