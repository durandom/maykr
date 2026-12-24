//! Setting a key in the text of a JSON file and changing no other byte.
//!
//! The files belong to a program and to a person. A parser and a printer
//! do not give a file back as it was: the order of the keys, the last
//! digits of a number, an escape, the indentation. So the text is parsed
//! only to find where a value stands, the new one is put there, and the
//! result is read again and compared with what was there, numbers and
//! strings as their text. What cannot be done that way is not done.

use serde_json::{Map, Number, Value, json};

/// A key, as the names that lead to it, and the value it gets.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: Vec<String>,
    pub value: Value,
}

/// The value in the text. A number is the one nearest to what is written:
/// `serde_json` alone may be one off in the last digit. The error says
/// where, and nothing of the text: it may hold a login.
pub fn value_of(text: &str) -> Result<Value, String> {
    parse(text)?.value()
}

/// The text with every change made, each in the object its path leads to;
/// what is missing on the way is made, in the style of the file.
pub fn set(text: &str, changes: &[Change]) -> Result<String, String> {
    let mut new = text.to_owned();
    for change in changes {
        new = set_one(&new, &change.path, &change.value)?;
    }
    checked(text, new, changes)
}

/// `new`, when it is `text` with the changes and nothing else.
fn checked(text: &str, new: String, changes: &[Change]) -> Result<String, String> {
    let all: Vec<Below> = changes.iter().map(|c| (&*c.path, &c.value)).collect();
    if only(&parse(text)?, &parse(&new)?, &all) {
        return Ok(new);
    }
    Err("the change would have touched more of it than its own keys".to_owned())
}

/// A change, seen from an object on its way.
type Below<'c> = (&'c [String], &'c Value);

/// A value and where it stands.
struct Node<'t> {
    text: &'t str,
    start: usize,
    kind: Kind<'t>,
}

enum Kind<'t> {
    Object(Vec<Member<'t>>),
    Array(Vec<Node<'t>>),
    /// A string, a number, or a word.
    Scalar,
}

struct Member<'t> {
    /// The key as it is written, and what that says.
    raw: &'t str,
    key: String,
    /// The white space before the key.
    gap: &'t str,
    /// What stands between the key and its value.
    colon: &'t str,
    value: Node<'t>,
}

impl Node<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn value(&self) -> Result<Value, String> {
        Ok(match &self.kind {
            Kind::Object(members) => {
                let members = members.iter();
                let members = members.map(|m| Ok((m.key.clone(), m.value.value()?)));
                Value::Object(members.collect::<Result<_, String>>()?)
            }
            Kind::Array(items) => {
                Value::Array(items.iter().map(Node::value).collect::<Result<_, _>>()?)
            }
            Kind::Scalar if self.text.starts_with(['"', 't', 'f', 'n']) => {
                serde_json::from_str(self.text).map_err(not_json)?
            }
            Kind::Scalar => number(self.text).ok_or("it holds a number out of range")?,
        })
    }
}

fn number(text: &str) -> Option<Value> {
    if text != "-0" {
        if let Ok(whole) = text.parse::<u64>() {
            return Some(json!(whole));
        }
        if let Ok(whole) = text.parse::<i64>() {
            return Some(json!(whole));
        }
    }
    Number::from_f64(text.parse().ok()?).map(Value::Number)
}

fn not_json(error: serde_json::Error) -> String {
    let (line, column) = (error.line(), error.column());
    format!("it is not JSON (line {line}, column {column})")
}

fn parse(text: &str) -> Result<Node<'_>, String> {
    // Whether it is JSON at all, and not too deep, is not decided here:
    // the reader below only finds its way in a text that is.
    serde_json::from_str::<Value>(text).map_err(not_json)?;
    let mut reader = Reader { text, at: 0 };
    reader.space();
    reader.node().ok_or_else(|| "it is not JSON".to_owned())
}

struct Reader<'t> {
    text: &'t str,
    at: usize,
}

impl<'t> Reader<'t> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Goes on while `more` says so, and gives what was passed.
    fn pass(&mut self, more: impl Fn(u8) -> bool) -> &'t str {
        let start = self.at;
        while self.peek().is_some_and(&more) {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    fn space(&mut self) -> &'t str {
        self.pass(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
    }

    fn string(&mut self) -> Option<&'t str> {
        let start = self.at;
        self.at += 1;
        while self.peek()? != b'"' {
            self.at += if self.peek()? == b'\\' { 2 } else { 1 };
        }
        self.at += 1;
        self.text.get(start..self.at)
    }

    /// The next value; the reader stands on its first byte.
    fn node(&mut self) -> Option<Node<'t>> {
        let start = self.at;
        let kind = match self.peek()? {
            b'{' => Kind::Object(self.list(b'}', Self::member)?),
            b'[' => Kind::Array(self.list(b']', |reader, _| reader.node())?),
            b'"' => {
                self.string()?;
                Kind::Scalar
            }
            _ => {
                self.pass(|byte| {
                    !matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b',' | b'}' | b']')
                });
                Kind::Scalar
            }
        };
        Some(Node {
            text: self.text.get(start..self.at)?,
            start,
            kind,
        })
    }

    /// What stands between two brackets; `one` gets the white space before.
    fn list<T>(
        &mut self,
        close: u8,
        one: impl Fn(&mut Self, &'t str) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut all = Vec::new();
        loop {
            // The bracket, or the comma.
            self.at += 1;
            let gap = self.space();
            if self.peek()? != close {
                all.push(one(self, gap)?);
                self.space();
            }
            if self.peek()? == close {
                self.at += 1;
                return Some(all);
            }
        }
    }

    fn member(&mut self, gap: &'t str) -> Option<Member<'t>> {
        let raw = self.string()?;
        let start = self.at;
        self.space();
        self.at += 1;
        self.space();
        Some(Member {
            raw,
            key: serde_json::from_str(raw).ok()?,
            gap,
            colon: self.text.get(start..self.at)?,
            value: self.node()?,
        })
    }
}

/// How the file is laid out, as its first key shows it.
struct Style<'t> {
    colon: &'t str,
    /// What a level is indented by.
    unit: &'t str,
}

/// The line end and the indentation in the white space before a key.
/// `None`: the key stands on the line of what is before it.
fn line(gap: &str) -> Option<&str> {
    let at = gap.rfind('\n')?;
    let at = if gap[..at].ends_with('\r') {
        at - 1
    } else {
        at
    };
    Some(&gap[at..])
}

impl<'t> Style<'t> {
    fn of(root: &Node<'t>) -> Self {
        let first = match &root.kind {
            Kind::Object(members) => members.first(),
            _ => None,
        };
        let colon = first.map_or(":", |first| first.colon);
        let line = first.and_then(|first| line(first.gap));
        Self {
            colon: if colon.contains('\n') { ": " } else { colon },
            unit: line.map_or("", |line| line.trim_start_matches(['\r', '\n'])),
        }
    }

    /// What stands between a comma and the next key on the same line.
    fn space(&self) -> &str {
        if self.colon.ends_with(' ') { " " } else { "" }
    }

    fn member(&self, key: &str, value: &Value, at: Option<&str>) -> String {
        format!("{}{}{}", json!(key), self.colon, self.print(value, at))
    }

    /// The value as it stands after a key. `at` is the line end and the
    /// indentation of that key; `None` keeps all of it on one line.
    fn print(&self, value: &Value, at: Option<&str>) -> String {
        let inner = at.map(|at| format!("{at}{}", self.unit));
        let inner = inner.as_deref();
        let (open, items, close) = match value {
            Value::Object(members) if !members.is_empty() => {
                let members = members.iter();
                let members = members.map(|(key, value)| self.member(key, value, inner));
                ('{', members.collect::<Vec<_>>(), '}')
            }
            Value::Array(items) if !items.is_empty() => {
                let items = items.iter().map(|item| self.print(item, inner));
                ('[', items.collect(), ']')
            }
            scalar_or_empty => return scalar_or_empty.to_string(),
        };
        let comma = format!(",{}", inner.unwrap_or(self.space()));
        let (first, last) = (inner.unwrap_or(""), at.unwrap_or(""));
        format!("{open}{first}{}{last}{close}", items.join(&comma))
    }
}

/// The value at the end of `path`, with the objects on the way to it.
fn nested(path: &[String], value: &Value) -> Value {
    let wrap = |inner, name: &String| Value::Object(Map::from_iter([(name.clone(), inner)]));
    path.iter().rev().fold(value.clone(), wrap)
}

fn set_one(text: &str, path: &[String], value: &Value) -> Result<String, String> {
    let root = parse(text)?;
    let style = Style::of(&root);
    let mut node = &root;
    // Where the key of `node` stands.
    let mut at = None;
    for (depth, name) in path.iter().enumerate() {
        let Kind::Object(members) = &node.kind else {
            return Err(format!(
                "{} is there and is no table",
                path[..depth].join(".")
            ));
        };
        let mut named = members.iter().filter(|member| member.key == *name);
        if let Some(member) = named.next() {
            if named.next().is_some() {
                let why = "stands in one object twice, and nobody can say which one counts";
                return Err(format!("the key {name} {why}"));
            }
            node = &member.value;
            at = line(member.gap);
            continue;
        }
        let value = nested(&path[depth + 1..], value);
        let (place, piece) = match members.last() {
            Some(last) => {
                let at = line(last.gap);
                let before = at.unwrap_or(style.space());
                let member = style.member(name, &value, at);
                (last.value.end(), format!(",{before}{member}"))
            }
            None => {
                let inner = at.map(|at| format!("{at}{}", style.unit));
                let member = style.member(name, &value, inner.as_deref());
                // The closing bracket has a line of its own already, or
                // gets one.
                let after = at.filter(|_| !node.text.contains('\n'));
                let before = inner.as_deref().unwrap_or("");
                let after = after.unwrap_or("");
                (node.start + 1, format!("{before}{member}{after}"))
            }
        };
        return Ok(format!("{}{piece}{}", &text[..place], &text[place..]));
    }
    let new = style.print(value, at);
    Ok(format!(
        "{}{new}{}",
        &text[..node.start],
        &text[node.end()..]
    ))
}

/// Whether `after` is `before` with the changes and nothing else: every
/// key in its place, and every value no change leads to the same text.
fn only(before: &Node, after: &Node, changes: &[Below]) -> bool {
    let holds = |node: &Node, value: &Value| node.value().as_ref() == Ok(value);
    match changes {
        [] => return before.text == after.text,
        [([], value)] => return holds(after, value),
        _ => {}
    }
    let (Kind::Object(old), Kind::Object(new)) = (&before.kind, &after.kind) else {
        return false;
    };
    let below = |key: &str| -> Vec<Below> {
        let ours = changes
            .iter()
            .filter(|(path, _)| path.first().is_some_and(|name| name == key));
        ours.map(|(path, value)| (&path[1..], *value)).collect()
    };
    let kept = old
        .iter()
        .zip(new)
        .all(|(old, new)| old.raw == new.raw && only(&old.value, &new.value, &below(&old.key)));
    let Some(added) = new.get(old.len()..) else {
        return false;
    };
    // An object that was not there holds what the changes say, all of it.
    let empty = parse("{}").expect("JSON");
    let added = added.iter().all(|member| match &*below(&member.key) {
        [] => false,
        [([], value)] => holds(&member.value, value),
        deeper => only(&empty, &member.value, deeper),
    });
    let there = |(path, _): &Below| {
        path.first()
            .is_some_and(|name| new.iter().any(|m| m.key == *name))
    };
    kept && added && changes.iter().all(there)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &[&str], value: Value) -> Change {
        Change {
            path: path.iter().map(|&name| name.to_owned()).collect(),
            value,
        }
    }

    /// The check of the result must see what the writer would get wrong.
    #[test]
    fn the_check_sees_every_change_that_is_not_ours() {
        let before = r#"{"b": 0.9817547999999999, "a": {"x": "\u00e9", "y": 1.0}, "p": {}}"#;
        let ours = change(&["p", "q", "t"], json!(true));
        let changes = std::slice::from_ref(&ours);
        let sees = |after: &str| checked(before, after.to_owned(), changes).is_err();
        let right = before.replace("{}", r#"{"q": {"t": true}}"#);
        assert!(!sees(&right));
        assert_eq!(set(before, changes).as_deref(), Ok(&*right));
        for (from, to) in [
            // A digit, a number written another way, an escape.
            ("0.9817547999999999", "0.9817548"),
            ("1.0", "1"),
            ("\\u00e9", "é"),
            // A key gone, one more, one of another name, another order.
            (r#", "y": 1.0"#, ""),
            (r#""b""#, r#""n": 1, "b""#),
            (r#"true}}"#, r#"true}}, "n": 1"#),
            (r#""a""#, r#""c""#),
            (r#""x": "\u00e9", "y": 1.0"#, r#""y": 1.0, "x": "\u00e9""#),
            // The entry is not there, says something else, or says more.
            (r#""q": {"t": true}"#, ""),
            ("true", "false"),
            ("true", r#"true, "u": 1"#),
            (r#"{"t": true}"#, r#"{"t": true}, "r": {}"#),
        ] {
            let after = right.replacen(from, to, 1);
            assert_ne!(after, right, "{from}");
            assert!(sees(&after), "{after}");
        }
    }

    #[test]
    fn a_value_has_the_number_nearest_to_its_text() {
        let text = "[0.9817547999999999, 134.77643979999993, -0, 18446744073709551615, -7, 1e2]";
        let Value::Array(all) = value_of(text).unwrap() else {
            panic!("a list");
        };
        let said: Vec<String> = all.iter().map(Value::to_string).collect();
        let expected = [
            "0.9817547999999999",
            "134.77643979999993",
            "-0.0",
            "18446744073709551615",
            "-7",
            "100.0",
        ];
        assert_eq!(said, expected);
    }

    #[test]
    fn several_changes_share_the_objects_they_make() {
        let changes = [
            change(&["a", "b", "x"], json!([1, {"k": []}])),
            change(&["a", "b", "y"], json!({})),
            change(&["z"], json!("new")),
        ];
        let new = set("{\n \"z\": \"old\"\n}", &changes).unwrap();
        assert_eq!(
            new,
            "{\n \"z\": \"new\",\n \"a\": {\n  \"b\": {\n   \"x\": [\n    1,\n    {\n     \"k\": []\n    }\n   ],\n   \"y\": {}\n  }\n }\n}"
        );
        let blocked = set(r#"{"a": 1}"#, &changes).unwrap_err();
        assert_eq!(blocked, "a is there and is no table");
    }
}
