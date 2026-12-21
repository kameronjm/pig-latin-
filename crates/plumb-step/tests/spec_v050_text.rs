//! Acceptance tests for characters above U+FFFF (v0.5.0, docs/ARCHITECTURE.md, plumb-step,
//! `encode_string`).

use plumb_step::{encode_string, StepFile};

/// The name of the only wall of a file that holds `literal` as that name.
fn read(literal: &str) -> String {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCWALL('g',$,{literal});\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    let file = StepFile::parse(text.as_bytes()).expect("the file parses");
    file.get(1)
        .and_then(|e| e.str_at(2))
        .expect("a name")
        .to_string()
}

#[test]
fn characters_above_ffff_are_written_in_x4() {
    for (text, literal) in [
        ("a\u{1f600}", r"'a\X4\0001F600\X0\'"),
        ("\u{e9}\u{1f600}", r"'\X2\00E9\X0\\X4\0001F600\X0\'"),
        (
            "\u{1f600}\u{10ffff}\u{e9}b",
            r"'\X4\0001F6000010FFFF\X0\\X2\00E9\X0\b'",
        ),
        ("\u{ffff}\u{10000}", r"'\X2\FFFF\X0\\X4\00010000\X0\'"),
        (
            "\u{1f600} \u{1f600}",
            r"'\X4\0001F600\X0\ \X4\0001F600\X0\'",
        ),
        // As before.
        ("Gr\u{f6}\u{df}e", r"'Gr\X2\00F600DF\X0\e'"),
        ("it's \\ plain", r"'it''s \\ plain'"),
        ("\u{1}\n", r"'\X2\0001000A\X0\'"),
        ("", "''"),
    ] {
        assert_eq!(encode_string(text), literal, "{text:?}");
        assert_eq!(read(literal), text, "{literal}");
    }
}

#[test]
fn surrogate_pairs_are_still_read() {
    assert_eq!(read(r"'a\X2\D83DDE00\X0\b'"), "a\u{1f600}b");
}
