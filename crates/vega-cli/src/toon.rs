//! The output boundary: TOON on stdout, the token-efficient form AXI asks
//! for. Only what this CLI prints is built here: fields, nested blocks,
//! inline lists, tables, and the help lines.

use std::fmt::Display;

/// A TOON document under construction.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Toon {
    out: String,
}

/// Whether a text must be quoted to read back as the same text.
fn needs_quotes(text: &str) -> bool {
    if text.is_empty() || text != text.trim() {
        return true;
    }
    if matches!(text, "true" | "false" | "null") || text.starts_with('-') {
        return true;
    }
    if text.parse::<f64>().is_ok() {
        return true;
    }
    // The comma is the delimiter of every list and table written here.
    let special =
        |c: char| matches!(c, ',' | ':' | '"' | '\\' | '[' | ']' | '{' | '}') || c.is_control();
    text.chars().any(special)
}

/// A text as one TOON value: bare when it can be, quoted when it must.
pub fn value(text: &str) -> String {
    if !needs_quotes(text) {
        return text.to_owned();
    }
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_control() => quoted.push(' '),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// A number is written as it is: it is no text that looks like one.
fn scalar(text: &str, number: bool) -> String {
    if number { text.to_owned() } else { value(text) }
}

/// One cell of a table, as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell(String);

impl Cell {
    /// A text: quoted where it would read back as something else.
    pub fn text(text: impl Display) -> Self {
        Self(value(&text.to_string()))
    }

    /// A number or a truth value, written as it is.
    pub fn bare(plain: impl Display) -> Self {
        Self(plain.to_string())
    }

    /// A text that may be missing: an empty text then.
    pub fn maybe(text: Option<impl Display>) -> Self {
        Self::text(text.map(|text| text.to_string()).unwrap_or_default())
    }
}

impl Toon {
    pub fn new() -> Self {
        Self::default()
    }

    fn line(&mut self, indent: usize, text: &str) {
        for _ in 0..indent {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// `key: value`, the value a text.
    pub fn text(&mut self, indent: usize, key: &str, text: impl Display) -> &mut Self {
        let text = text.to_string();
        self.line(indent, &format!("{key}: {}", scalar(&text, false)));
        self
    }

    /// `key: value`, the value a number or a fixed word.
    pub fn plain(&mut self, indent: usize, key: &str, plain: impl Display) -> &mut Self {
        self.line(indent, &format!("{key}: {plain}"));
        self
    }

    /// `key: value`, when there is a value.
    pub fn maybe(&mut self, indent: usize, key: &str, text: Option<impl Display>) -> &mut Self {
        if let Some(text) = text {
            self.text(indent, key, text);
        }
        self
    }

    /// `key:`, the head of a nested block.
    pub fn open(&mut self, indent: usize, key: &str) -> &mut Self {
        self.line(indent, &format!("{key}:"));
        self
    }

    /// `key[N]: a,b,c`.
    pub fn list<T: Display>(&mut self, indent: usize, key: &str, items: &[T]) -> &mut Self {
        let items: Vec<String> = items.iter().map(|item| value(&item.to_string())).collect();
        let head = format!("{key}[{}]:", items.len());
        if items.is_empty() {
            self.line(indent, &head);
        } else {
            self.line(indent, &format!("{head} {}", items.join(",")));
        }
        self
    }

    /// `key[N]{f1,f2}:` and one row per line.
    pub fn table(
        &mut self,
        indent: usize,
        key: &str,
        fields: &[&str],
        rows: &[Vec<Cell>],
    ) -> &mut Self {
        let head = format!("{key}[{}]{{{}}}:", rows.len(), fields.join(","));
        self.line(indent, &head);
        for row in rows {
            let cells: Vec<&str> = row.iter().map(|cell| cell.0.as_str()).collect();
            self.line(indent + 1, &cells.join(","));
        }
        self
    }

    /// `key[N]:` and one line of words each: next steps, examples. With
    /// one line it stays on the line of the key.
    pub fn lines(&mut self, key: &str, lines: &[String]) -> &mut Self {
        match lines {
            [] => {}
            [one] => self.line(0, &format!("{key}[1]: {one}")),
            many => {
                self.line(0, &format!("{key}[{}]:", many.len()));
                for line in many {
                    self.line(1, line);
                }
            }
        }
        self
    }

    /// The next steps.
    pub fn help(&mut self, hints: &[String]) -> &mut Self {
        self.lines("help", hints)
    }

    pub fn finish(self) -> String {
        self.out
    }
}

/// How much of a long text a detail view shows before it cuts.
pub const CLIP: usize = 500;

/// A text cut to `limit` characters, with what is missing said, and
/// whether it was cut. `full` cuts nothing.
pub fn clip(text: &str, limit: usize, full: bool) -> (String, bool) {
    let total = text.chars().count();
    if full || total <= limit {
        return (text.to_owned(), false);
    }
    let head: String = text.chars().take(limit).collect();
    (format!("{head}... (truncated, {total} chars total)"), true)
}

/// A time as RFC 3339 in UTC, to the second.
pub fn time(unix_millis: u64) -> String {
    let seconds = unix_millis / 1000;
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (rest / 3600, rest % 3600 / 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// A span of time in the largest unit that fits: `45s`, `12m`, `3h`, `2d`.
pub fn span(millis: u64) -> String {
    let seconds = millis / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}
