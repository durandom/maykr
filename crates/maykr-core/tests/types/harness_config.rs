//! The declared configuration of a harness: keys, the three kinds, the
//! file a layer is written in, and how the layers lie over one another.

use maykr_core::Tier;
use maykr_core::harness_config::{Key, Kind, Layers, Profile, ProfileError, Setting, Value};

use crate::text_round_trip;

fn key(text: &str) -> Key {
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn profile(file: &str) -> Profile {
    Profile::parse(file).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn the_three_kinds_are_words() {
    for word in ["managed", "fleeting", "secret"] {
        text_round_trip::<Kind>(word);
    }
}

#[test]
fn a_key_is_names_with_dots_between_them() {
    for good in [
        "theme",
        "permissions.defaultMode",
        "env.DISABLE_AUTOUPDATER",
        "a.b.c",
    ] {
        assert_eq!(key(good).to_string(), good);
    }
    assert_eq!(key("env.PATH").names(), ["env", "PATH"]);
    for bad in ["", ".", "a.", ".a", "a..b", "a b", "a.b\n"] {
        let refused = bad.parse::<Key>().unwrap_err();
        assert!(matches!(refused, ProfileError::BadKey { .. }), "{bad:?}");
    }
}

#[test]
fn a_key_touches_itself_what_lies_above_it_and_what_lies_below_it() {
    let env = key("env");
    assert!(env.touches(&key("env")));
    assert!(env.touches(&key("env.PATH")));
    assert!(key("env.PATH").touches(&env));
    assert!(!key("env.PATH").touches(&key("env.HOME")));
    // A name that only begins like another is another name.
    assert!(!env.touches(&key("environment")));
}

const FILE: &str = r#"
instructions = """
Write English.
"""
plugins = ["/opt/plugins/review"]
skills = ["/opt/skills/axi"]
secret = ["env.API_KEY", "login"]

[managed]
"env.NO_UPDATES" = "1"
"hooks" = {}
"permissions.deny" = ["Read(~/.ssh/**)"]
retention = 30

[fleeting]
theme = "dark"
"#;

#[test]
fn a_layer_is_a_file_that_marks_every_key_managed_fleeting_or_secret() {
    let read = profile(FILE);

    assert_eq!(
        read.get(&key("env.NO_UPDATES")),
        Some(&Setting::Managed(text("1")))
    );
    assert_eq!(
        read.get(&key("retention")),
        Some(&Setting::Managed(Value::Integer(30)))
    );
    assert_eq!(
        read.get(&key("theme")),
        Some(&Setting::Fleeting(text("dark")))
    );
    assert_eq!(read.get(&key("login")), Some(&Setting::Secret));
    assert_eq!(
        read.get(&key("env.API_KEY")).map(Setting::kind),
        Some(Kind::Secret)
    );
    assert_eq!(read.get(&key("nothing")), None);
    let kinds: Vec<(String, Kind)> = read
        .settings()
        .map(|(key, setting)| (key.to_string(), setting.kind()))
        .collect();
    assert_eq!(kinds.len(), 7, "{kinds:?}");
    assert_eq!(read.instructions(), "Write English.\n");
    assert_eq!(read.plugins(), ["/opt/plugins/review"]);
    assert_eq!(read.skills(), ["/opt/skills/axi"]);
    // An empty file declares nothing.
    assert_eq!(profile(""), Profile::default());
}

#[test]
fn a_secret_has_no_value_anywhere_in_a_profile() {
    let read = profile(FILE);
    assert_eq!(read.get(&key("login")).and_then(Setting::value), None);
    // The file cannot give one: `secret` is a list of keys.
    for with_value in [
        "[secret]\nlogin = \"hunter\"\n",
        "secret = [{ key = \"login\", value = \"hunter\" }]\n",
        "secret = \"login\"\n",
    ] {
        let refused = Profile::parse(with_value).unwrap_err();
        assert!(
            matches!(refused, ProfileError::Invalid { .. }),
            "{with_value}: {refused}"
        );
        assert!(!refused.to_string().contains("hunter"), "{refused}");
    }
}

#[test]
fn a_file_with_a_key_twice_an_unknown_table_or_keys_that_touch_is_refused() {
    for (bad, said) in [
        (
            "[managed]\ntheme = \"dark\"\n[fleeting]\ntheme = \"light\"\n",
            "theme",
        ),
        (
            "secret = [\"theme\"]\n[fleeting]\ntheme = \"light\"\n",
            "theme",
        ),
        ("[managed]\nenv = {}\n\"env.PATH\" = \"/bin\"\n", "env.PATH"),
        ("secret = [\"env.KEY\"]\n[managed]\nenv = {}\n", "env.KEY"),
        ("[managed]\n\"a..b\" = 1\n", "a..b"),
        ("[pinned]\ntheme = \"dark\"\n", "pinned"),
        ("instructions = 4\n", "instructions"),
        // What is not TOML is refused with the reason, without the text.
        ("[managed\n", "unclosed table"),
    ] {
        let refused = Profile::parse(bad).unwrap_err();
        assert!(refused.to_string().contains(said), "{bad}: {refused}");
    }
}

#[test]
fn the_narrower_layer_wins_key_by_key() {
    let layers = Layers {
        global: profile(
            "[managed]\nretention = 30\n\"env.NO_UPDATES\" = \"1\"\n[fleeting]\ntheme = \"dark\"\n",
        ),
        project: profile("[managed]\nretention = 7\n"),
        role: profile("[managed]\ntheme = \"light\"\n\"env.CI\" = \"true\"\n"),
    };

    let all = layers.effective().unwrap();

    assert_eq!(
        all.get(&key("retention")),
        Some(&Setting::Managed(Value::Integer(7)))
    );
    assert_eq!(
        all.get(&key("env.NO_UPDATES")),
        Some(&Setting::Managed(text("1")))
    );
    assert_eq!(
        all.get(&key("env.CI")),
        Some(&Setting::Managed(text("true")))
    );
    // The kind is the narrower layer's too.
    assert_eq!(
        all.get(&key("theme")),
        Some(&Setting::Managed(text("light")))
    );
}

#[test]
fn instructions_and_lists_of_the_layers_add_up_widest_first() {
    let layers = Layers {
        global: profile(
            "instructions = \"Write English.\"\nplugins = [\"/p/a\"]\nskills = [\"/s/a\"]\n",
        ),
        project: profile("instructions = \"Run the check.\"\nplugins = [\"/p/b\", \"/p/a\"]\n"),
        role: profile("skills = [\"/s/c\"]\n"),
    };

    let all = layers.effective().unwrap();

    assert_eq!(all.instructions(), "Write English.\n\nRun the check.\n");
    assert_eq!(all.plugins(), ["/p/a", "/p/b"]);
    assert_eq!(all.skills(), ["/s/a", "/s/c"]);
}

#[test]
fn no_layer_gives_a_value_to_what_a_wider_layer_calls_secret() {
    for narrower in [
        "[managed]\nlogin = \"me\"\n",
        "[fleeting]\n\"login.name\" = \"me\"\n",
    ] {
        let layers = Layers {
            global: profile("secret = [\"login\"]\n"),
            project: profile(narrower),
            role: Profile::default(),
        };
        let refused = layers.effective().unwrap_err();
        assert!(
            matches!(refused, ProfileError::SecretValued { .. }),
            "{refused}"
        );
        assert!(!refused.to_string().contains("\"me\""), "{refused}");
    }
    // A narrower layer may call secret what a wider one manages: it is
    // then left alone there.
    let layers = Layers {
        global: profile("[managed]\ntheme = \"dark\"\n"),
        project: Profile::default(),
        role: profile("secret = [\"theme\"]\n"),
    };
    assert_eq!(
        layers.effective().unwrap().get(&key("theme")),
        Some(&Setting::Secret)
    );
}

#[test]
fn keys_of_two_layers_that_touch_without_being_the_same_are_refused() {
    let layers = Layers {
        global: profile("[managed]\npermissions = { deny = [] }\n"),
        project: profile("[managed]\n\"permissions.deny\" = [\"Read\"]\n"),
        role: Profile::default(),
    };
    let refused = layers.effective().unwrap_err();
    let ProfileError::Touch { key, other } = &refused else {
        panic!("{refused}");
    };
    assert_eq!(
        (key.to_string(), other.to_string()),
        ("permissions.deny".to_owned(), "permissions".to_owned())
    );
}

const TIERS: &str = "\
[tiers]
flagship = \"large\"
balanced = \"medium\"
budget = \"small\"
";

#[test]
fn the_narrower_layer_says_what_a_tier_stands_for() {
    let layers = Layers {
        global: profile(TIERS),
        project: profile("[tiers]\nbudget = \"tiny\"\n"),
        role: profile("[tiers]\nflagship = \"largest\"\nbudget = \"dust\"\n"),
    };

    let models = layers.effective().unwrap().models().unwrap().unwrap();

    assert_eq!(models.of(Tier::Flagship), "largest");
    assert_eq!(models.of(Tier::Balanced), "medium");
    assert_eq!(models.of(Tier::Budget), "dust");
}

#[test]
fn a_profile_names_a_model_for_every_tier_or_for_none() {
    assert_eq!(profile("").models(), Ok(None));
    assert_eq!(profile(FILE).models(), Ok(None));
    assert!(matches!(profile(TIERS).models(), Ok(Some(_))));
    // A label may ask for any tier: the ones that are left out are named.
    let part = profile("[tiers]\nbalanced = \"medium\"\n");
    assert_eq!(part.models(), Err(vec![Tier::Flagship, Tier::Budget]));
}

#[test]
fn the_tiers_of_a_profile_are_no_setting_of_the_harness() {
    let read = profile(&format!("{TIERS}[managed]\nretention = 30\n"));
    let keys: Vec<String> = read.settings().map(|(key, _)| key.to_string()).collect();
    assert_eq!(keys, ["retention"]);
}

#[test]
fn a_tier_nobody_knows_and_one_that_names_no_model_are_refused_without_the_value() {
    for (bad, said) in [
        ("tiers = \"hunter\"\n", "[tiers] is a table"),
        ("[tiers]\nhuge = \"hunter\"\n", "\"huge\" is not a tier"),
        ("[tiers]\nbudget = [\"hunter\"]\n", "budget"),
        ("[tiers]\nbudget = \" \"\n", "budget"),
    ] {
        let refused = Profile::parse(bad).unwrap_err();
        assert!(refused.to_string().contains(said), "{bad}: {refused}");
        assert!(!refused.to_string().contains("hunter"), "{refused}");
    }
}

#[test]
fn a_part_nobody_knows_is_refused_with_the_parts_there_are() {
    let refused = Profile::parse("[pinned]\ntheme = \"dark\"\n").unwrap_err();
    let said = refused.to_string();
    for part in [
        "instructions",
        "skills",
        "plugins",
        "secret",
        "[managed]",
        "[fleeting]",
        "[tiers]",
        "[held]",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}
