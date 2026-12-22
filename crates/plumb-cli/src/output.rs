//! Output and argument-parsing helpers shared by the subcommands.

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Result};
use plumb_core::{Aabb, ElementRow, PropValue, PropertyFilter};

/// Set once a write to stdout has failed with `BrokenPipe`, meaning the reader has gone away.
static STDOUT_CLOSED: AtomicBool = AtomicBool::new(false);

/// Set when the command writes its file to stdout, so that what it says goes to stderr instead.
static FILE_ON_STDOUT: AtomicBool = AtomicBool::new(false);

/// Standard output as the subcommands write it. Every write error is passed on, and a
/// `BrokenPipe` is also remembered so that `main` can end the command quietly.
pub struct Stdout(Box<dyn Write>);

/// Locks standard output for the duration of one write sequence. It is standard error when the
/// command writes its file to stdout (v0.5.0).
pub fn stdout() -> Stdout {
    if FILE_ON_STDOUT.load(Ordering::SeqCst) {
        Stdout(Box::new(io::stderr().lock()))
    } else {
        Stdout(Box::new(io::stdout().lock()))
    }
}

/// Says where the command writes its file (v0.5.0). When that is stdout, as for `-o /dev/stdout`,
/// the text or JSON about it goes to stderr, because it would spoil the file for its reader.
pub fn file_goes_to(output: &Path) {
    if plumb_core::is_stdout_path(output) {
        FILE_ON_STDOUT.store(true, Ordering::SeqCst);
    }
}

/// True when a stdout write has failed because the reader closed the pipe.
pub fn stdout_closed() -> bool {
    STDOUT_CLOSED.load(Ordering::SeqCst)
}

/// Records a `BrokenPipe` error from stdout and returns the error unchanged.
fn note_write_error(err: io::Error) -> io::Error {
    if err.kind() == io::ErrorKind::BrokenPipe {
        STDOUT_CLOSED.store(true, Ordering::SeqCst);
    }
    err
}

impl Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf).map_err(note_write_error)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().map_err(note_write_error)
    }
}

/// Writes `value` as one compact JSON document followed by a newline on stdout.
pub fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string(value)?;
    let mut out = stdout();
    writeln!(out, "{text}")?;
    out.flush()?;
    Ok(())
}

/// Splits a comma-separated list of IFC type names (v0.5.0). Every piece is a name: a blank piece,
/// as in `IfcWall,`, is an error, so `search --type` and `clash --a` or `--b` refuse the same
/// lists with the same message. A list with no names at all is the same error.
pub fn split_types(flag: &str, list: &str) -> Result<Vec<String>> {
    let types: Vec<String> = list.split(',').map(|s| s.trim().to_owned()).collect();
    if types.iter().any(String::is_empty) {
        bail!("{flag} has an empty IFC type name; separate the names with commas, and leave none blank");
    }
    Ok(types)
}

/// Makes text from a model fit on one line of text output (v0.5.0): a line feed is printed as
/// `\n`, a carriage return as `\r`, a tab as `\t`, and any other control character as `\u{H}`,
/// where `H` is its hexadecimal code. The same goes for the two Unicode line separators, and for
/// the marks that turn the direction of a text and so show it in another order. Otherwise a name
/// with a line feed in it would print as two lines. JSON output does not use this; JSON escapes
/// control characters itself.
pub fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{61c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Prints an error on stderr, on one line whatever it quotes (v0.5.0). When stderr is closed there
/// is nobody to tell, and the exit status still says it.
pub fn complain(text: &str) {
    let _ = writeln!(io::stderr().lock(), "error: {}", escape_text(text));
}

/// Prints a warning on stderr, on one line, where it is in the way of neither text nor JSON (v0.5.0).
pub fn warn(text: &str) {
    let _ = writeln!(io::stderr().lock(), "warning: {}", escape_text(text));
}

/// A path as text output shows it: on one line, as `escape_text` makes it (v0.5.0).
pub fn shown(path: &Path) -> String {
    escape_text(&path.display().to_string())
}

/// Parses `[PSET.]NAME[=VALUE]`: the value starts after the first `=`, and the pset ends at the
/// first `.` of the part before the `=`.
pub fn parse_prop(spec: &str) -> Result<PropertyFilter> {
    let (left, value) = match spec.split_once('=') {
        Some((left, value)) => (left, Some(value.to_owned())),
        None => (spec, None),
    };
    let (pset, name) = match left.split_once('.') {
        Some((pset, name)) => {
            if pset.is_empty() {
                bail!("invalid --prop '{spec}': empty property set name before '.'");
            }
            (Some(pset.to_owned()), name)
        }
        None => (None, left),
    };
    if name.is_empty() {
        bail!("invalid --prop '{spec}': empty property name");
    }
    Ok(PropertyFilter {
        pset,
        name: name.to_owned(),
        value,
    })
}

/// Checks that a number is finite and not negative.
pub fn check_non_negative(flag: &str, value: f64) -> Result<f64> {
    if !value.is_finite() || value < 0.0 {
        bail!("{flag} must be a finite number >= 0, got {value}");
    }
    Ok(value)
}

/// One-line human form of an element row.
/// Every text that comes from the model goes through `escape_text` (v0.5.0).
pub fn describe_row(row: &ElementRow) -> String {
    format!(
        "#{} {} {} name={} storey={}",
        row.id,
        escape_text(&row.ifc_type),
        escape_text(&row.global_id),
        escape_text(row.name.as_deref().unwrap_or("-")),
        escape_text(row.storey.as_deref().unwrap_or("-")),
    )
}

/// Human form of a property value (v0.5.0): text without quotes, and `-` for null.
pub fn describe_value(value: &PropValue) -> String {
    match value {
        PropValue::Bool(b) => b.to_string(),
        PropValue::Int(i) => i.to_string(),
        PropValue::Real(r) => r.to_string(),
        PropValue::Text(text) => escape_text(text),
        PropValue::Null => "-".to_owned(),
    }
}

/// Human form of an element in a clash line: `#<id> <IfcType> '<name>'`, with the GlobalId in
/// place of the name when the element has none.
pub fn describe_element(row: &ElementRow) -> String {
    let name = row
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(&row.global_id);
    format!(
        "#{} {} '{}'",
        row.id,
        escape_text(&row.ifc_type),
        escape_text(name)
    )
}

/// Human form of an optional AABB: `min (x, y, z) max (x, y, z)` in metres, or `none`.
pub fn describe_bounds(bounds: Option<Aabb>) -> String {
    match bounds {
        Some(b) => format!(
            "min ({:.3}, {:.3}, {:.3}) max ({:.3}, {:.3}, {:.3})",
            b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]
        ),
        None => "none".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{escape_text, split_types};

    #[test]
    fn line_feed_carriage_return_and_tab_become_letters() {
        assert_eq!(escape_text("a\nb\rc\td"), "a\\nb\\rc\\td");
    }

    #[test]
    fn other_control_characters_become_hex_code_points() {
        assert_eq!(escape_text("\u{7}"), "\\u{7}");
        assert_eq!(escape_text("\u{1b}[0m"), "\\u{1b}[0m");
        assert_eq!(escape_text("\u{0}"), "\\u{0}");
        assert_eq!(escape_text("\u{7f}"), "\\u{7f}");
        assert_eq!(escape_text("\u{85}"), "\\u{85}");
    }

    #[test]
    fn ordinary_text_is_unchanged() {
        assert_eq!(escape_text(""), "");
        assert_eq!(
            escape_text("Level 2 / Wall \"A\" \\ é 漢"),
            "Level 2 / Wall \"A\" \\ é 漢"
        );
    }

    #[test]
    fn escaped_text_has_no_line_break_in_it() {
        let out = escape_text("x\u{2028}\n\r\u{b}\u{c}y");
        assert!(!out.contains('\n') && !out.contains('\r'));
        assert!(!out.chars().any(char::is_control));
    }

    #[test]
    fn type_lists_split_on_commas_and_trim_blanks() {
        let types = split_types("--a", " IfcWall , IfcDoor").expect("two names");
        assert_eq!(types, ["IfcWall", "IfcDoor"]);
    }

    #[test]
    fn a_blank_piece_is_an_error_with_the_flag_name() {
        for list in ["IfcWall,", ",IfcWall", "", " ", "IfcWall,,IfcDoor"] {
            let err = split_types("--type", list).expect_err(list);
            assert_eq!(
                err.to_string(),
                "--type has an empty IFC type name; separate the names with commas, and leave none blank"
            );
        }
    }
}
