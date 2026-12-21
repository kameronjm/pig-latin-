//! String literal and real-number codecs for STEP Part 21.

use std::fmt::Write as _;

/// Replacement character for invalid escape code points.
const REPLACEMENT: char = '\u{FFFD}';

/// Formats an f64 as a STEP real. See `format_real` in the crate root.
pub(crate) fn format_real(x: f64) -> String {
    if !x.is_finite() {
        return "0.".to_string();
    }
    let s = format!("{x:?}");
    if let Some(e) = s.find('e') {
        let (mantissa, exp) = (&s[..e], &s[e + 1..]);
        let mut out = String::with_capacity(s.len() + 2);
        out.push_str(mantissa);
        if !mantissa.contains('.') {
            out.push('.');
        }
        out.push('E');
        out.push_str(exp);
        out
    } else if let Some(stripped) = s.strip_suffix(".0") {
        format!("{stripped}.")
    } else {
        s
    }
}

/// Encodes a string as a full STEP literal including the quotes. Characters up to U+FFFF go into
/// `\X2\` groups and those above into `\X4\` groups (v0.5.0; until v0.4.3 they were surrogate
/// pairs in `\X2\`).
pub(crate) fn encode_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    // The pending run: its code points, and whether they are above U+FFFF.
    let mut run: Vec<u32> = Vec::new();
    let mut run_high = false;
    for ch in s.chars() {
        if (' '..='~').contains(&ch) {
            flush_run(&mut out, &mut run, run_high);
            match ch {
                '\'' => out.push_str("''"),
                '\\' => out.push_str("\\\\"),
                c => out.push(c),
            }
        } else {
            let high = u32::from(ch) > 0xFFFF;
            if high != run_high {
                flush_run(&mut out, &mut run, run_high);
                run_high = high;
            }
            run.push(u32::from(ch));
        }
    }
    flush_run(&mut out, &mut run, run_high);
    out.push('\'');
    out
}

/// Writes a pending run as a `\X2\...\X0\` group (code points up to U+FFFF) or, when `high`, as
/// a `\X4\...\X0\` group (those above), as ISO 10303-21 asks (v0.5.0).
fn flush_run(out: &mut String, run: &mut Vec<u32>, high: bool) {
    if run.is_empty() {
        return;
    }
    if high {
        out.push_str("\\X4\\");
        for code in run.drain(..) {
            let _ = write!(out, "{code:08X}");
        }
    } else {
        out.push_str("\\X2\\");
        for code in run.drain(..) {
            let _ = write!(out, "{code:04X}");
        }
    }
    out.push_str("\\X0\\");
}

/// Decodes the body of a STEP string literal (without the surrounding quotes).
pub(crate) fn decode_string(raw: &str) -> String {
    decode_bytes(raw.as_bytes())
}

/// Decodes a raw string body given as bytes: escapes, doubled quotes, and
/// non-ASCII bytes (UTF-8 where valid, ISO-8859-1 otherwise). Never fails.
pub(crate) fn decode_bytes(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        // Plain ASCII run: copy without inspection.
        let run_end = raw[i..]
            .iter()
            .position(|&b| b == b'\\' || b == b'\'' || b >= 0x80)
            .map_or(raw.len(), |p| i + p);
        // Bytes in this run are all ASCII, so the conversion cannot fail.
        out.push_str(std::str::from_utf8(&raw[i..run_end]).unwrap_or_default());
        i = run_end;
        let Some(&b) = raw.get(i) else { break };
        if b == b'\'' {
            out.push('\'');
            i += if raw.get(i + 1) == Some(&b'\'') { 2 } else { 1 };
        } else if b == b'\\' {
            i = decode_escape(raw, i, &mut out);
        } else {
            let end = raw[i..]
                .iter()
                .position(|&c| c < 0x80)
                .map_or(raw.len(), |p| i + p);
            push_high_bytes(&mut out, &raw[i..end]);
            i = end;
        }
    }
    out
}

/// Decodes a backslash sequence starting at `i`; returns the index after it.
/// Unrecognised sequences are kept literally (only the backslash is emitted).
fn decode_escape(raw: &[u8], i: usize, out: &mut String) -> usize {
    match try_escape(raw, i, out) {
        Some(end) => end,
        None => {
            out.push('\\');
            i + 1
        }
    }
}

fn try_escape(raw: &[u8], i: usize, out: &mut String) -> Option<usize> {
    let at = |k: usize| raw.get(i + k).copied();
    match at(1)? {
        b'\\' => {
            out.push('\\');
            Some(i + 2)
        }
        b'X' => match at(2)? {
            b'2' if at(3) == Some(b'\\') => {
                let (units, end) = read_groups(raw, i + 4, 4)?;
                let units: Vec<u16> = units.iter().map(|&u| u as u16).collect();
                out.extend(char::decode_utf16(units).map(|r| r.unwrap_or(REPLACEMENT)));
                Some(end)
            }
            b'4' if at(3) == Some(b'\\') => {
                let (points, end) = read_groups(raw, i + 4, 8)?;
                for cp in points {
                    out.push(char::from_u32(cp).unwrap_or(REPLACEMENT));
                }
                Some(end)
            }
            b'\\' => {
                let hi = hex_value(at(3)?)?;
                let lo = hex_value(at(4)?)?;
                out.push(char::from((hi * 16 + lo) as u8));
                Some(i + 5)
            }
            _ => None,
        },
        b'S' if at(2) == Some(b'\\') => {
            let c = at(3)?;
            if c < 0x80 {
                out.push(char::from(c + 128));
                Some(i + 4)
            } else {
                None
            }
        }
        b'P' if at(3) == Some(b'\\') && at(2).is_some_and(|c| c.is_ascii_alphabetic()) => {
            Some(i + 4)
        }
        _ => None,
    }
}

/// Reads `width`-digit hex groups starting at `p` up to and including `\X0\`.
/// Returns the code values and the index after the terminator.
fn read_groups(raw: &[u8], mut p: usize, width: usize) -> Option<(Vec<u32>, usize)> {
    let mut values = Vec::new();
    loop {
        if raw.get(p..p + 4) == Some(&b"\\X0\\"[..]) {
            return Some((values, p + 4));
        }
        let group = raw.get(p..p + width)?;
        let mut value: u32 = 0;
        for &c in group {
            value = value * 16 + hex_value(c)?;
        }
        values.push(value);
        p += width;
    }
}

fn hex_value(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'A'..=b'F' => Some(u32::from(b - b'A' + 10)),
        b'a'..=b'f' => Some(u32::from(b - b'a' + 10)),
        _ => None,
    }
}

/// Appends raw bytes to `out`: valid UTF-8 sequences as characters, every
/// other byte as the ISO-8859-1 character with the same code. Never fails.
pub(crate) fn push_high_bytes(out: &mut String, bytes: &[u8]) {
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return;
            }
            Err(e) => {
                let good = e.valid_up_to();
                if let Some(s) = rest.get(..good).and_then(|b| std::str::from_utf8(b).ok()) {
                    out.push_str(s);
                }
                let Some(&bad) = rest.get(good) else { return };
                out.push(char::from(bad));
                rest = rest.get(good + 1..).unwrap_or_default();
            }
        }
    }
}

/// Text of a `"..."` binary literal body (no escape processing).
pub(crate) fn text_from_bytes(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    push_high_bytes(&mut s, bytes);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_examples() {
        assert_eq!(format_real(1.0), "1.");
        assert_eq!(format_real(0.0), "0.");
        assert_eq!(format_real(-0.0), "-0.");
        assert_eq!(format_real(123456789.0), "123456789.");
        assert_eq!(format_real(0.1), "0.1");
        assert_eq!(format_real(-2.5), "-2.5");
        assert_eq!(format_real(1e-5), "1.E-5");
        assert_eq!(format_real(1e21), "1.E21");
        assert_eq!(format_real(1.5e-7), "1.5E-7");
        assert_eq!(format_real(f64::NAN), "0.");
        assert_eq!(format_real(f64::INFINITY), "0.");
        assert_eq!(format_real(f64::NEG_INFINITY), "0.");
    }

    #[test]
    fn encode_examples() {
        assert_eq!(encode_string("abc"), "'abc'");
        assert_eq!(encode_string("it's"), "'it''s'");
        assert_eq!(encode_string("a\\b"), "'a\\\\b'");
        assert_eq!(
            encode_string("Gr\u{f6}\u{df}e"),
            "'Gr\\X2\\00F600DF\\X0\\e'"
        );
        assert_eq!(encode_string("\n"), "'\\X2\\000A\\X0\\'");
        assert_eq!(encode_string("\u{1F600}"), "'\\X4\\0001F600\\X0\\'");
        assert_eq!(
            encode_string("\u{e9}\u{1F600}"),
            "'\\X2\\00E9\\X0\\\\X4\\0001F600\\X0\\'"
        );
    }

    #[test]
    fn decode_examples() {
        assert_eq!(decode_string("it''s"), "it's");
        assert_eq!(decode_string("a\\\\b"), "a\\b");
        assert_eq!(decode_string("Gr\\X2\\00F600DF\\X0\\e"), "Gr\u{f6}\u{df}e");
        assert_eq!(decode_string("\\X2\\D83DDE00\\X0\\"), "\u{1F600}");
        assert_eq!(decode_string("\\X4\\0001F600\\X0\\"), "\u{1F600}");
        assert_eq!(decode_string("\\X\\F6"), "\u{f6}");
        assert_eq!(decode_string("\\S\\a"), "\u{e1}");
        assert_eq!(decode_string("\\PA\\text"), "text");
        assert_eq!(decode_string("\\Q\\x"), "\\Q\\x");
        assert_eq!(decode_string("\\X2\\00G1\\X0\\"), "\\X2\\00G1\\X0\\");
        assert_eq!(decode_string("\\X2\\0041"), "\\X2\\0041");
        assert_eq!(decode_string("\\X\\G1"), "\\X\\G1");
        assert_eq!(decode_string("end\\"), "end\\");
    }

    #[test]
    fn decode_high_bytes() {
        assert_eq!(decode_bytes("\u{f6}".as_bytes()), "\u{f6}");
        assert_eq!(decode_bytes(&[0xF6]), "\u{f6}");
        assert_eq!(decode_bytes(&[b'a', 0xF6, b'b']), "a\u{f6}b");
        assert_eq!(decode_bytes(&[0xC3]), "\u{c3}");
    }

    #[test]
    fn encode_decode_inverse_on_unicode() {
        let samples = [
            "",
            "plain",
            "tab\there",
            "line\nbreak\r\n",
            "quote'and\\slash",
            "\\X2\\0041\\X0\\",
            "\u{0}\u{1}\u{7f}",
            "\u{e9}t\u{e9}",
            "\u{4e2d}\u{6587}",
            "\u{1F600}\u{1F4A9} mix",
            "''",
        ];
        for s in samples {
            let enc = encode_string(s);
            assert!(enc.starts_with('\'') && enc.ends_with('\''));
            assert_eq!(decode_string(&enc[1..enc.len() - 1]), s, "sample {s:?}");
        }
    }
}
