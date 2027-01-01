//! Which harness may run for a role in its Arena. One function answers it,
//! for the opener, the launcher and the check alike, from values alone.

use std::collections::BTreeMap;
use std::path::PathBuf;

use maykr_core::ProjectKey;
use maykr_core::harness_config::Profile;
use maykr_daemon::allowed::{Allowed, Known, NotAllowed, harnesses};
use maykr_daemon::arenas::{Arena, Arenas};

fn arena(more: &str) -> Arena {
    let text = format!("[[arena]]\nname = \"triton\"\n{more}");
    let arenas = Arenas::parse(&text).expect("the arenas");
    arenas.list()[0].clone()
}

fn known(names: &[&str]) -> Vec<Known> {
    let known = |&name: &&str| Known {
        name: name.to_owned(),
        several: false,
        effort: None,
    };
    names.iter().map(known).collect()
}

fn programs(names: &[&str]) -> BTreeMap<String, PathBuf> {
    let program = |&name: &&str| (name.to_owned(), PathBuf::from("/opt/agent"));
    names.iter().map(program).collect()
}

fn profiles(names: &[&str]) -> BTreeMap<String, Profile> {
    let profile = |&name: &&str| (name.to_owned(), Profile::default());
    names.iter().map(profile).collect()
}

fn project() -> ProjectKey {
    "nightly".parse().expect("a project key")
}

fn entry(harness: &str) -> Allowed {
    let harness = harness.to_owned();
    Allowed {
        harness,
        provider: None,
    }
}

/// The names of those that may run, and of those that may not.
fn split(answers: &[Result<Allowed, NotAllowed>]) -> (Vec<&str>, Vec<&str>) {
    let may = answers.iter().flatten().map(|may| may.harness.as_str());
    let not = answers.iter().filter_map(|answer| answer.as_ref().err());
    (may.collect(), not.map(|not| not.harness.as_str()).collect())
}

#[test]
fn without_a_line_every_harness_with_a_program_may_run() {
    let answers = harnesses(
        &known(&["alpha", "beta", "gamma", "delta"]),
        &arena(""),
        // The last is a program nobody here has an adapter for.
        &programs(&["alpha", "delta", "gamma", "omega"]),
        &profiles(&["alpha", "beta", "delta", "omega"]),
        &project(),
        None,
    );

    // One answer for each the daemon knows: first those that may run, each
    // part in the order the daemon has them.
    assert_eq!(answers.len(), 4);
    assert_eq!(answers[..2], [Ok(entry("alpha")), Ok(entry("delta"))]);
    // The one has no program there, the other no configuration.
    let (_, not) = split(&answers);
    assert_eq!(not, ["beta", "gamma"]);

    // Nowhere is nothing: where no program is named, none may run.
    let none = harnesses(
        &known(&["alpha"]),
        &arena(""),
        &programs(&[]),
        &profiles(&["alpha"]),
        &project(),
        None,
    );
    assert_eq!(split(&none), (vec![], vec!["alpha"]));
}

#[test]
fn a_refusal_says_what_and_where_and_how_to_change_it() {
    let refused = |arena: &Arena, programs: &[&str], profiles_of: &[&str]| {
        let known = known(&["alpha"]);
        let (programs, profiles) = (self::programs(programs), profiles(profiles_of));
        let mut all = harnesses(&known, arena, &programs, &profiles, &project(), None);
        all.remove(0).expect_err("it may not run").to_string()
    };
    let far = arena("mux = \"own\"\nreach = \"ssh:second.example\"\n");
    let here = arena("mux = \"own\"\n");

    // The programs of another host have a table of their own; those of the
    // daemon's host need none.
    assert_eq!(
        refused(&far, &["beta"], &[]),
        "alpha may not run in the arena triton: tools.toml names no program for it there. Add \
         alpha under [arena.triton.harness]. It counts from the next start of maykrd."
    );
    assert_eq!(
        refused(&here, &[], &["alpha"]),
        "alpha may not run in the arena triton: tools.toml names no program for it there. Add \
         alpha under [harness], or under [arena.triton.harness] if that arena has a table of its \
         own. It counts from the next start of maykrd."
    );
    assert_eq!(
        refused(&far, &["alpha"], &[]),
        "alpha may not run: harness/alpha.toml is not there. Run `maykrd init`, which writes the \
         shipped one, and look it over. It counts from the next start of maykrd."
    );
}

/// Whoever does what a refusal says is a step further, and not at the next
/// error. A table of the harness alone would stop the whole daemon: the table
/// of an Arena names more than that.
#[test]
fn where_nothing_of_an_arena_is_known_the_refusal_says_that_first() {
    let refused = |arena: &Arena| {
        let (known, none) = (known(&["alpha"]), BTreeMap::new());
        let profiles = profiles(&["alpha"]);
        let mut all = harnesses(&known, arena, &none, &profiles, &project(), None);
        all.remove(0).expect_err("it may not run").to_string()
    };

    // Another host of which no program is named at all.
    assert_eq!(
        refused(&arena("mux = \"own\"\nreach = \"ssh:second.example\"\n")),
        "alpha may not run in the arena triton: tools.toml names no program for it there. Add \
         alpha under [arena.triton.harness], and above it [arena.triton] with the other programs \
         of that host, if that table is not there. It counts from the next start of maykrd."
    );
    // No mux and no way: it may be the daemon's own host or another, so
    // nobody can say whose programs are meant.
    assert_eq!(
        refused(&arena("")),
        "alpha may not run in the arena triton: arenas.toml names no mux for it, and nobody can \
         say which programs are there. Name its mux in arenas.toml, and its reach if it is \
         another host. It counts from the next start of maykrd."
    );
}

/// No file has such a line yet. Whoever reads one hands it in here, and it
/// takes away and never brings one in.
#[test]
fn a_line_of_the_project_takes_away_and_says_which_comes_first() {
    let answers = harnesses(
        &known(&["alpha", "beta", "gamma"]),
        &arena("mux = \"own\"\n"),
        &programs(&["alpha", "beta", "omega"]),
        &profiles(&["alpha", "beta", "gamma", "omega"]),
        &project(),
        Some(&[entry("omega"), entry("gamma"), entry("beta"), entry("beta")]),
    );

    assert_eq!(
        split(&answers),
        (vec!["beta"], vec!["omega", "gamma", "alpha"])
    );
    let why: Vec<String> = answers
        .into_iter()
        .filter_map(Result::err)
        .map(|not| not.to_string())
        .collect();
    let end = "It counts from the next start of maykrd.";
    assert_eq!(
        why[0],
        format!(
            "omega may not run: this maykrd has no adapter for it. Name one it has: alpha, beta, \
             gamma. {end}"
        )
    );
    assert!(why[1].contains("names no program for it"), "{}", why[1]);
    assert_eq!(
        why[2],
        format!(
            "alpha may not run for the project nightly: projects/nightly/limits.toml says \
             harnesses = [\"omega\", \"gamma\", \"beta\", \"beta\"]. Add \"alpha\" to that line. \
             {end}"
        )
    );
    // An empty line lets none run.
    let none = harnesses(
        &known(&["alpha"]),
        &arena(""),
        &programs(&["alpha"]),
        &profiles(&["alpha"]),
        &project(),
        Some(&[]),
    );
    assert_eq!(split(&none), (vec![], vec!["alpha"]));
}

#[test]
fn an_entry_is_a_harness_and_may_name_its_provider() {
    let with = |provider: &str| Allowed {
        provider: Some(provider.to_owned()),
        ..entry("multi")
    };
    for (text, entry) in [("multi", entry("multi")), ("multi:north", with("north"))] {
        assert_eq!(text.parse::<Allowed>(), Ok(entry.clone()), "{text}");
        assert_eq!(entry.to_string(), text);
    }
    for text in ["", ":", "multi:", ":north", "Multi", "multi:north:2", "a b"] {
        let refused = text.parse::<Allowed>().expect_err(text);
        assert!(refused.contains("<harness>:<provider>"), "{refused}");
    }
}
