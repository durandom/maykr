//! One key in the text of a TOML file, and no other byte.
//!
//! The settings of codex are a file that a person writes with comments and
//! blanks of their own, and so do the program and vega 1.0. Read and printed
//! anew, it would come back with other quotes, other numbers and other line
//! ends. So a change is a piece of text that is put where it belongs.
//!
//! `toml_edit` says where that is: it keeps the place of everything it
//! reads (`Document`). Its own printing (`DocumentMut`) is not used. Read
//! from its source at 0.25.17: it writes the line ends of other systems as
//! its own, and adds one at the end.
//!
//! What cannot be done by putting in one piece is refused: a table with
//! lines of its own does not become a value, and a list of tables gets no
//! key. In the end the new text is read again: it must hold what was wanted
//! and nothing else (`checked`).
//!
//! No error shows a piece of the text: such a file may hold a login.

use std::collections::BTreeMap;

use maykr_core::harness_config::{Table, Value};
use toml_edit::{Document, InlineTable, Item};

/// A key, by the names on the way to it, and what it shall hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: Vec<String>,
    pub value: Value,
}

/// The table a text holds. The error says where it stops being TOML.
pub fn table_of(text: &str) -> Result<Table, String> {
    text.parse::<Table>().map_err(|error| {
        let at = error.span().map_or(text.len(), |span| span.start);
        let before = text.get(..at).unwrap_or(text);
        let start = before.rfind('\n').map_or(0, |end| end + 1);
        let line = before.matches('\n').count() + 1;
        let column = before[start..].chars().count() + 1;
        format!("it is not TOML (line {line}, column {column})")
    })
}

/// Why nothing goes below a path that holds something else than a table.
fn no_table(path: &[String]) -> String {
    format!("{} is there and is no table", path.join("."))
}

/// What a table holds under a path of names. The error names what stands on
/// the way and is no table.
pub fn at<'t>(table: &'t Table, path: &[String]) -> Result<Option<&'t Value>, String> {
    let (last, above) = path.split_last().expect("a key has a name");
    let mut table = table;
    for (depth, name) in above.iter().enumerate() {
        table = match table.get(name) {
            None => return Ok(None),
            Some(Value::Table(inner)) => inner,
            Some(_) => return Err(no_table(&path[..=depth])),
        };
    }
    Ok(table.get(last))
}

/// Sets a key, and makes the tables above it that are missing.
fn put(table: &mut Table, change: &Change) -> Result<(), String> {
    let (last, above) = change.path.split_last().expect("a key has a name");
    let mut table = table;
    for (depth, name) in above.iter().enumerate() {
        let inner = table
            .entry(name.as_str())
            .or_insert_with(|| Table::new().into());
        let inner = inner.as_table_mut();
        table = inner.ok_or_else(|| no_table(&change.path[..=depth]))?;
    }
    table.insert(last.clone(), change.value.clone());
    Ok(())
}

/// A text in quotes, as TOML reads it. It is JSON's way, but for one
/// character that TOML does not take as it is.
pub fn quoted(text: &str) -> String {
    let json = serde_json::to_string(text).expect("a text has JSON");
    json.replace('\u{7f}', "\\u007F")
}

/// A name as it stands before a `=`, or between the dots of a header.
fn name(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else {
        quoted(text)
    }
}

/// The names of a path, with dots between them.
fn dotted(path: &[String]) -> String {
    let names: Vec<String> = path.iter().map(|text| name(text)).collect();
    names.join(".")
}

/// A value on one line, a table with its names in order: the same value is
/// the same text each time.
pub fn printed(value: &Value) -> String {
    match value {
        Value::String(text) => quoted(text),
        Value::Integer(number) => number.to_string(),
        Value::Float(number) if number.is_nan() => "nan".to_owned(),
        // Always with a point or an exponent, so it stays no whole number.
        Value::Float(number) => format!("{number:?}"),
        Value::Boolean(flag) => flag.to_string(),
        Value::Datetime(date) => date.to_string(),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(printed).collect();
            format!("[{}]", items.join(","))
        }
        Value::Table(table) => {
            let sorted: BTreeMap<&String, &Value> = table.iter().collect();
            let pairs = sorted.into_iter();
            let pairs: Vec<String> = pairs
                .map(|(text, value)| format!("{}={}", name(text), printed(value)))
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
    }
}

/// Whether two values are the same. Compared as text, since not every
/// number equals itself.
pub fn same(one: &Value, other: &Value) -> bool {
    printed(one) == printed(other)
}

/// The text with every change made and each other byte as it was.
pub fn set(text: &str, changes: &[Change]) -> Result<String, String> {
    let mut wanted = table_of(text)?;
    let mut new = text.to_owned();
    for change in changes {
        put(&mut wanted, change)?;
        new = set_one(&new, change)?;
    }
    checked(new, &wanted)
}

/// The new text, when it holds what was wanted and nothing else.
pub fn checked(new: String, wanted: &Table) -> Result<String, String> {
    let wanted = Value::Table(wanted.clone());
    if table_of(&new).is_ok_and(|held| same(&Value::Table(held), &wanted)) {
        Ok(new)
    } else {
        Err("the result is not what was wanted".to_owned())
    }
}

/// The end of a line in this text.
pub fn line_end(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// What goes before a header at the end of a text: the line end that may be
/// missing there, and an empty line.
pub fn gap(text: &str) -> String {
    let ends = match text {
        "" => 0,
        _ if text.ends_with('\n') => 1,
        _ => 2,
    };
    line_end(text).repeat(ends)
}

/// The part of the text that a table is written in.
#[derive(Clone, Copy)]
enum Part<'d> {
    /// The lines below a header, or those before the first one.
    Lines(&'d toml_edit::Table),
    /// Between the braces of a value.
    Braces(&'d InlineTable),
}

fn set_one(text: &str, change: &Change) -> Result<String, String> {
    let path = &change.path;
    let (last, above) = path.split_last().expect("a key has a name");
    let document = Document::parse(text).map_err(|_| "it is not TOML".to_owned())?;
    let value = printed(&change.value);

    // Down to the innermost table that is there: `inner`, `depth` names
    // down. A table made by names with dots has no part of its own: it is
    // written in `part`, which begins `from` names down.
    let mut inner = document.as_item();
    let mut depth = 0;
    let (mut part, mut from) = (Part::Lines(document.as_table()), 0);
    let mut made_by_dots = false;
    for name in above {
        let Some(item) = inner.get(name.as_str()) else {
            break;
        };
        depth += 1;
        let own = match item {
            Item::Table(table) => (!table.is_dotted()).then_some(Part::Lines(table)),
            Item::Value(toml_edit::Value::InlineTable(table)) => {
                (!table.is_dotted()).then_some(Part::Braces(table))
            }
            _ => return Err(no_table(&path[..depth])),
        };
        made_by_dots = own.is_none();
        if let Some(own) = own {
            (part, from) = (own, depth);
        }
        inner = item;
    }

    if depth == above.len()
        && let Some(there) = inner.get(last.as_str())
    {
        let one = match there {
            Item::Value(toml_edit::Value::InlineTable(table)) if table.is_dotted() => None,
            Item::Value(value) => value.span(),
            _ => None,
        };
        let why = || format!("{} stands there as a table of its own", path.join("."));
        let span = one.ok_or_else(why)?;
        return Ok(format!(
            "{}{value}{}",
            &text[..span.start],
            &text[span.end..]
        ));
    }

    let end = line_end(text);
    let line = format!("{} = {value}", dotted(&path[from..]));
    match part {
        Part::Braces(table) => {
            let last = table.get_values().iter().filter_map(end_of).max();
            let open = table.span().map(|span| span.start + 1);
            let (at, comma) = match last {
                Some(at) => (at, ", "),
                None => (open.ok_or("a table has no place")?, ""),
            };
            Ok(format!("{}{comma}{line}{}", &text[..at], &text[at..]))
        }
        // The names are all but the last those of a table that is there.
        Part::Lines(table) if made_by_dots || (from == above.len() && !table.is_implicit()) => {
            let last = table.get_values().iter().filter_map(end_of).max();
            let header = (from > 0).then(|| table.span().map(|span| span.end));
            let Some(before) = last.or(header.flatten()) else {
                // Nothing stands before the first header but comments, and
                // the last of them may be about that table.
                let at = text.len() - text.trim_start_matches('\u{feff}').len();
                let empty = if text[at..].is_empty() { "" } else { end };
                return Ok(format!("{}{line}{end}{empty}{}", &text[..at], &text[at..]));
            };
            // After the line it ends in, with the comment that may follow.
            Ok(match text[before..].find('\n') {
                Some(more) => {
                    let at = before + more + 1;
                    format!("{}{line}{end}{}", &text[..at], &text[at..])
                }
                None => format!("{text}{end}{line}{end}"),
            })
        }
        Part::Lines(_) => {
            let line = format!("{} = {value}", name(last));
            let header = dotted(above);
            Ok(format!("{text}{}[{header}]{end}{line}{end}", gap(text)))
        }
    }
}

/// Where a value of a table ends.
fn end_of((_, value): &(Vec<&toml_edit::Key>, &toml_edit::Value)) -> Option<usize> {
    value.span().map(|span| span.end)
}
