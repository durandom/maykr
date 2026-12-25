//! What a Session is given for its browser, looked at without the tool.
//! What the tool makes of it is in `real.rs`.

use maykr_browser_ab::{IDLE_ENV, NAMESPACE_ENV, session_env};

/// The value the Session of a summon finds in a variable.
fn given(variable: &str, summon: &str) -> String {
    let env = session_env(&summon.parse().expect("a summon id"));
    let mut found = env.into_iter().filter(|(name, _)| name == variable);
    let (_, value) = found.next().expect("the variable is set");
    assert!(found.next().is_none(), "{variable} is set twice");
    value
}

fn name(summon: &str) -> String {
    given(NAMESPACE_ENV, summon)
}

/// The names of the two variables are the tool's, spelled out here. One it
/// does not know it says nothing to, and the Session is where everybody
/// meets. `real.rs` tries them on the tool, but only when asked.
#[test]
fn a_session_is_given_two_variables_by_the_names_the_tool_reads() {
    let env = session_env(&"1:r:a@b".parse().expect("a summon id"));
    let names = env.each_ref().map(|(name, _)| name.as_str());
    assert_eq!(
        names,
        ["AGENT_BROWSER_NAMESPACE", "AGENT_BROWSER_IDLE_TIMEOUT_MS"]
    );
}

/// Written down as text: were it another in a later build, a Session that is
/// started again after an upgrade would not find what it saved.
#[test]
fn a_summon_has_one_name_in_every_build() {
    assert_eq!(name("42:r3:sentinel@maykr/maykr-12"), "b17b73fe9800ed57");
    // One that begins with a zero keeps it: all sixteen digits are written.
    assert_eq!(name("3:r4:sentinel@shop/shop-1"), "0f8f73e83e237bb7");
}

/// The tool makes the letters of a name small, and one dash or underscore of
/// a run of other signs. It must find nothing to change.
#[test]
fn summons_the_tool_would_read_as_one_have_names_it_tells_apart() {
    let alike = [
        "7:r4:sentinel@shop/ui-1",
        "7:r4:sentinel@shop/ui.1",
        "7:r4:sentinel@shop/UI-1",
        "7:r4:sentinel@shop-ui/1",
        "7:r4-sentinel:shop@ui/1",
    ];
    let mut names = alike.map(name);
    for name in &names {
        assert!(
            name.bytes()
                .all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f')),
            "{name}"
        );
    }
    names.sort();
    assert!(names.windows(2).all(|two| two[0] != two[1]), "{names:?}");
}

/// The name is a part of the path of a socket, which has room for 103 bytes.
#[test]
fn a_summon_of_any_length_counts_whole_and_its_name_stays_short() {
    let long = |last: char| format!("7:r4:sentinel@shop/{}{last}", "x".repeat(400));
    let (one, other) = (name(&long('1')), name(&long('2')));
    assert_ne!(one, other);
    for name in [one, other, name("1:r:a@b")] {
        assert_eq!(name.len(), 16, "{name}");
    }
}

/// The tool's own hour, said aloud: only a time that is set ends a browser
/// with a window too.
#[test]
fn a_browser_nobody_uses_ends_after_an_hour() {
    assert_eq!(given(IDLE_ENV, "1:r:a@b"), "3600000");
}
