//! The exit test of `PLAN.md` step 2: every core type with a text or JSON form
//! round-trips, and malformed input is rejected with a typed error.

mod actor;
mod agreed;
mod bead;
mod change;
mod checkout;
mod forge_token;
mod harness;
mod harness_config;
mod ids;
mod launch;
mod old_bead;
mod onboarding;
mod pager;
mod reaction;
mod report;
mod screen;
mod seat;
mod secrets;
mod steering;
mod summon;
mod tier;
mod tool;

use std::fmt::{Debug, Display};
use std::str::FromStr;

use maykr_core::ParseError;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Parses `text`, prints it again and expects the same text and the same value.
fn text_round_trip<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError> + Display + PartialEq + Debug,
{
    let value: T = text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"));
    assert_eq!(value.to_string(), text);
    assert_eq!(value.to_string().parse::<T>().as_ref(), Ok(&value));
    value
}

/// Writes `value` as JSON, reads it back, expects the same value. Returns the JSON.
fn json_round_trip<T>(value: &T) -> String
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let json = serde_json::to_string(value).expect("serializes");
    let back: T = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{json}: {e}"));
    assert_eq!(&back, value, "{json}");
    json
}

/// Expects `json` to be refused as a `T`. Returns the error text.
fn json_rejected<T>(json: &str) -> String
where
    T: DeserializeOwned + Debug,
{
    match serde_json::from_str::<T>(json) {
        Ok(value) => panic!("{json} must be rejected, got {value:?}"),
        Err(e) => e.to_string(),
    }
}

/// Parses a value the test takes for granted.
fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const BASE: &str = "89abcdef0123456789abcdef0123456789abcdef";
