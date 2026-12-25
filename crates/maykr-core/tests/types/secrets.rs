use maykr_core::{
    Asker, Declared, ParseError, Purpose, SecretName, SecretState, SecretsError, VariableName,
    secrets_for,
};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

#[test]
fn the_name_of_a_secret_and_what_it_is_for_are_slugs() {
    for text in ["catalog", "catalog-2", "2fast"] {
        let name: SecretName = text_round_trip(text);
        assert_eq!(json_round_trip(&name), format!("{text:?}"));
        let purpose: Purpose = text_round_trip(text);
        assert_eq!(json_round_trip(&purpose), format!("{text:?}"));
    }
    // A name is a part of a path: nothing a path could be built from.
    for text in ["", "Catalog", "../key", "a/b", "a.b", "-a"] {
        assert!(text.parse::<SecretName>().is_err(), "{text:?}");
        assert!(text.parse::<Purpose>().is_err(), "{text:?}");
    }
}

#[test]
fn a_variable_name_is_capital_letters_digits_and_underscores() {
    for text in ["CATALOG_API_KEY", "X", "X9", "_X"] {
        let name: VariableName = text_round_trip(text);
        assert_eq!(json_round_trip(&name), format!("{text:?}"));
    }
    let refused = [
        "",
        "9LIVES",
        "catalog_api_key",
        "CATALOG-KEY",
        "CATALOG KEY",
        "CATALOG=1",
        "CATALOG\n",
        "SCHLÜSSEL",
        "$X",
    ];
    for text in refused {
        assert!(text.parse::<VariableName>().is_err(), "{text:?}");
    }
    json_rejected::<VariableName>(r#""catalog""#);
}

/// A command that is given a secret must not be told another daemon or
/// another token by it.
#[test]
fn a_variable_of_maykr_itself_never_holds_a_secret() {
    for text in ["MAYKR_", "MAYKR_TOKEN_FILE", "MAYKR_ANYTHING"] {
        assert_eq!(
            text.parse::<VariableName>(),
            Err(ParseError::Reserved {
                what: "variable name",
                prefix: "MAYKR_"
            })
        );
    }
    let _: VariableName = text_round_trip("MAYKR");
    let _: VariableName = text_round_trip("MY_MAYKR_KEY");
}

#[test]
fn the_state_of_a_secret_round_trips() {
    for state in SecretState::ALL {
        let _: SecretState = text_round_trip(state.as_str());
    }
    assert_eq!(json_round_trip(&SecretState::NoValue), r#""no_value""#);
}

fn declared(name: &str, purposes: &[&str], arenas: &[&str]) -> Declared {
    Declared {
        name: parsed(name),
        variable: parsed(&name.to_ascii_uppercase()),
        purposes: purposes.iter().map(|text| parsed(text)).collect(),
        arenas: arenas.iter().map(|text| parsed(text)).collect(),
    }
}

/// What a purpose is given, and what is left out for another Arena.
fn names(all: &[Declared], purpose: &str, asker: &Asker) -> Result<[Vec<String>; 2], SecretsError> {
    let (given, elsewhere) = secrets_for(all, &parsed(purpose), asker)?;
    let given = given.iter().map(|secret| secret.name.to_string());
    let elsewhere = elsewhere.iter().map(SecretName::to_string);
    Ok([given.collect(), elsewhere.collect()])
}

#[test]
fn a_session_gets_what_is_for_its_arena_and_hears_what_is_for_another() {
    let all = [
        declared("both", &["catalog"], &["main", "second"]),
        declared("mine", &["catalog", "other"], &["main"]),
        declared("theirs", &["catalog"], &["second"]),
        declared("unasked", &["other"], &["main"]),
    ];
    let main = Asker::Session {
        arena: parsed("main"),
    };
    let texts = |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
    assert_eq!(
        names(&all, "catalog", &main),
        Ok([texts(&["both", "mine"]), texts(&["theirs"])])
    );
    // The Slayer gets them wherever they are for.
    assert_eq!(
        names(&all, "catalog", &Asker::Slayer),
        Ok([texts(&["both", "mine", "theirs"]), texts(&[])])
    );
}

#[test]
fn a_secret_without_an_arena_is_for_the_slayer_alone() {
    let all = [declared("mine", &["catalog"], &[])];
    let main = Asker::Session {
        arena: parsed("main"),
    };
    assert_eq!(
        names(&all, "catalog", &main),
        Err(SecretsError::NotForArena {
            purpose: parsed("catalog"),
            arena: parsed("main"),
        })
    );
    assert!(names(&all, "catalog", &Asker::Slayer).is_ok());
    assert_eq!(
        names(&all, "nothing", &Asker::Slayer),
        Err(SecretsError::NoneFor {
            purpose: parsed("nothing"),
        })
    );
}
