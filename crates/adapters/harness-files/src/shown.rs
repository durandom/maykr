//! How a value is told in a report. A table or a list is never shown: it
//! may hold what nobody declared, a login among it. It is told by its size.
//!
//! Where one is written over, a size alone would hide what that does. A
//! table of four may be four events with twenty hooks, and an empty table
//! in its place takes all of them away. So its entries are counted, and
//! those that stay.

use serde_json::Value;

/// A value that is declared.
pub fn declared(value: &Value) -> String {
    match value {
        Value::Object(members) => format!("a table of {}", members.len()),
        Value::Array(items) => format!("a list of {}", items.len()),
        scalar => scalar.to_string(),
    }
}

/// A value that is there and that `wanted` is written over: of a table or a
/// list, how many of its entries `wanted` has as well.
pub fn found(there: &Value, wanted: &Value) -> String {
    let len = match there {
        Value::Object(members) => members.len(),
        Value::Array(items) => items.len(),
        _ => return declared(there),
    };
    let all = entries(there);
    let stay = match all - gone(there, Some(wanted)) {
        _ if len == 0 => return declared(there),
        0 => "none stays".to_owned(),
        1 => "1 stays".to_owned(),
        stay => format!("{stay} stay"),
    };
    let entries = match all {
        all if all == len => String::new(),
        1 => " with 1 entry".to_owned(),
        all => format!(" with {all} entries"),
    };
    format!("{}{entries}: {stay}", declared(there))
}

/// How many entries a value has: the items of every list in it, and what
/// stands in its tables and is neither. An item with lists of its own
/// counts for what they hold: so one of `hooks` is one command, and not
/// the group it stands in.
fn entries(value: &Value) -> usize {
    match value {
        Value::Object(members) => members.values().map(entries).sum(),
        Value::Array(items) => items.iter().map(of_item).sum(),
        _ => 1,
    }
}

/// How many entries an item of a list counts for.
fn of_item(item: &Value) -> usize {
    fn in_lists(value: &Value) -> usize {
        match value {
            Value::Object(members) => members.values().map(in_lists).sum(),
            Value::Array(_) => entries(value),
            _ => 0,
        }
    }
    in_lists(item).max(1)
}

/// How many entries of `there` are not in `wanted`, at the same place. An
/// item may have moved within its list.
fn gone(there: &Value, wanted: Option<&Value>) -> usize {
    match there {
        Value::Object(members) => {
            let inner = |name: &String| wanted.and_then(|wanted| wanted.get(name));
            let gone = members.iter().map(|(name, value)| gone(value, inner(name)));
            gone.sum()
        }
        Value::Array(items) => {
            let wanted = wanted.and_then(Value::as_array);
            let mut stay: Vec<&Value> = wanted.into_iter().flatten().collect();
            let goes = |item: &&Value| match stay.iter().position(|one| one == item) {
                Some(at) => {
                    stay.swap_remove(at);
                    false
                }
                None => true,
            };
            items.iter().filter(goes).map(of_item).sum()
        }
        value => usize::from(wanted != Some(value)),
    }
}
