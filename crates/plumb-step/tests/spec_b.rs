//! Independent acceptance suite B for plumb-step (black-box, public API only).
//! Contract: docs/ARCHITECTURE.md, "Rules for every crate" and "plumb-step".
//! Derivations are given in comments where a value is not obvious.

use plumb_step::{decode_string, encode_string, format_real, Entity, StepError, StepFile, Value};

// ------------------------------------------------------------------ helpers

/// The header text written by `StepFile::new("IFC4")`, one line per entity.
const HEADER_IFC4: &str = "ISO-10303-21;\n\
HEADER;\n\
FILE_DESCRIPTION((''),'2;1');\n\
FILE_NAME('','',(''),(''),'','','');\n\
FILE_SCHEMA(('IFC4'));\n\
ENDSEC;\n";

/// Complete IFC4 file around the given DATA lines (joined with `\n`).
fn wrap(data: &str) -> String {
    format!("{HEADER_IFC4}DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n")
}

fn parse_data(data: &str) -> StepFile {
    StepFile::parse(wrap(data).as_bytes()).expect("well-formed test file must parse")
}

fn parse_err(text: &[u8]) -> StepError {
    match StepFile::parse(text) {
        Ok(_) => panic!("expected a parse error, got a file"),
        Err(e) => e,
    }
}

/// Parses `#1=IFCX(<text>);` and returns the first argument.
fn arg_of(text: &str) -> Value {
    let f = parse_data(&format!("#1=IFCX({text});"));
    f.get(1).expect("entity #1").args[0].clone()
}

fn s(text: &str) -> Value {
    Value::String(text.to_string())
}

fn typed(name: &str, v: Value) -> Value {
    Value::Typed(name.to_string(), Box::new(v))
}

fn assert_close(actual: f64, expected: f64) {
    let tol = 1e-9 * expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tol,
        "actual {actual}, expected {expected}"
    );
}

/// Decodes a string literal body given as raw bytes, through the public parser.
fn string_from_bytes(body: &[u8]) -> String {
    let mut bytes =
        b"ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX('".to_vec();
    bytes.extend_from_slice(body);
    bytes.extend_from_slice(b"');\nENDSEC;\nEND-ISO-10303-21;\n");
    let f = StepFile::parse(&bytes).expect("parse");
    f.get(1)
        .expect("entity #1")
        .str_at(0)
        .expect("string")
        .to_string()
}

/// xorshift64 generator; no external crates.
struct XorShift(u64);

impl XorShift {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    /// Random finite f64 from random bits.
    fn finite_f64(&mut self) -> f64 {
        loop {
            let x = f64::from_bits(self.next_u64());
            if x.is_finite() {
                return x;
            }
        }
    }

    /// Random Unicode scalar value (never a surrogate).
    fn char(&mut self) -> char {
        loop {
            if let Some(c) = char::from_u32((self.next_u64() % 0x11_0000) as u32) {
                return c;
            }
        }
    }
}

const TEXT_POOL: &[&str] = &[
    "a",
    "Z",
    " ",
    "'",
    "\\",
    "\n",
    "\t",
    "\r",
    "\u{1}",
    "\u{7f}",
    "\u{80}",
    "\u{e9}",
    "\u{3a9}",
    "\u{4e2d}",
    "\u{1F600}",
    "/*",
    "*/",
    ";",
    "#",
    "(",
    ")",
    "$",
    "*",
    "~",
    "\\X2\\",
    "\\S\\a",
];

fn rand_text(rng: &mut XorShift) -> String {
    let n = rng.below(12);
    let mut out = String::new();
    for _ in 0..n {
        if rng.below(3) == 0 {
            out.push(rng.char());
        } else {
            out.push_str(TEXT_POOL[rng.below(TEXT_POOL.len() as u64) as usize]);
        }
    }
    out
}

fn rand_upper(rng: &mut XorShift, min: u64, max: u64) -> String {
    let n = min + rng.below(max - min + 1);
    (0..n)
        .map(|_| (b'A' + rng.below(26) as u8) as char)
        .collect()
}

fn rand_value(rng: &mut XorShift, depth: u32) -> Value {
    let kinds = if depth == 0 { 8 } else { 10 };
    match rng.below(kinds) {
        0 => Value::Null,
        1 => Value::Derived,
        2 => Value::Integer(rng.next_u64() as i64),
        3 => Value::Real(rng.finite_f64()),
        4 => Value::String(rand_text(rng)),
        5 => Value::Enum(rand_upper(rng, 1, 5)),
        6 => Value::Ref(1 + rng.below(1000)),
        7 => {
            let n = 1 + rng.below(6);
            let hex: String = (0..n)
                .map(|_| b"0123456789ABCDEF"[rng.below(16) as usize] as char)
                .collect();
            Value::Binary(hex)
        }
        8 => {
            let n = rng.below(4);
            Value::List((0..n).map(|_| rand_value(rng, depth - 1)).collect())
        }
        _ => Value::Typed(rand_upper(rng, 1, 6), Box::new(rand_value(rng, depth - 1))),
    }
}

/// Random file with non-contiguous ids, random args and some complex instances.
fn rand_file(rng: &mut XorShift, count: u64) -> StepFile {
    let mut f = StepFile::new("IFC4");
    for i in 0..count {
        let n_args = rng.below(5);
        let args = (0..n_args).map(|_| rand_value(rng, 2)).collect();
        let mut e = Entity::new(i * 3 + 1, &rand_upper(rng, 3, 8), args);
        if rng.below(4) == 0 {
            let part_args = vec![rand_value(rng, 1)];
            e.extra_parts.push((rand_upper(rng, 3, 8), part_args));
        }
        f.insert(e).expect("ids are unique");
    }
    f
}

fn temp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "plumb_step_spec_b_{}_{}.step",
        std::process::id(),
        tag
    ))
}

// ------------------------------------------------------------ format_real

#[test]
fn format_real_contract_examples() {
    assert_eq!(format_real(1.0), "1.");
    assert_eq!(format_real(0.0), "0.");
    assert_eq!(format_real(-0.0), "-0.");
    assert_eq!(format_real(123456789.0), "123456789.");
    assert_eq!(format_real(0.1), "0.1");
    assert_eq!(format_real(-2.5), "-2.5");
    assert_eq!(format_real(0.25), "0.25");
}

#[test]
fn format_real_integral_values_drop_trailing_zero() {
    // Debug gives "100.0" and "-7.0"; the final 0 is dropped.
    assert_eq!(format_real(100.0), "100.");
    assert_eq!(format_real(-7.0), "-7.");
}

#[test]
fn format_real_nonfinite_values_are_zero() {
    assert_eq!(format_real(f64::NAN), "0.");
    assert_eq!(format_real(f64::INFINITY), "0.");
    assert_eq!(format_real(f64::NEG_INFINITY), "0.");
}

#[test]
fn format_real_exponent_forms_use_capital_e() {
    assert_eq!(format_real(1e-5), "1.E-5");
    assert_eq!(format_real(1e21), "1.E21");
    assert_eq!(format_real(1.5e-7), "1.5E-7");
    // Debug gives "2e-300"; mantissa without a dot gets one.
    assert_eq!(format_real(2e-300), "2.E-300");
}

#[test]
fn format_real_extremes_max_and_subnormal() {
    assert_eq!(format_real(f64::MAX), "1.7976931348623157E308");
    assert_eq!(format_real(5e-324), "5.E-324");
}

#[test]
fn real_round_trip_random_bit_patterns_are_exact() {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    let values: Vec<f64> = (0..5000).map(|_| rng.finite_f64()).collect();
    let mut text = String::new();
    for (i, x) in values.iter().enumerate() {
        text.push_str(&format!("#{}=IFCX({});\n", i + 1, format_real(*x)));
    }
    let f = parse_data(&text);
    for (i, x) in values.iter().enumerate() {
        let e = f.get(i as u64 + 1).expect("entity");
        match &e.args[0] {
            Value::Real(r) => {
                assert_eq!(r.to_bits(), x.to_bits(), "value {x:e} did not round trip")
            }
            other => panic!("expected Real for {x:e}, got {other:?}"),
        }
    }
}

#[test]
fn real_round_trip_random_decimal_values_are_exact() {
    let mut rng = XorShift(0x0123_4567_89AB_CDEF);
    let mut text = String::new();
    let mut values = Vec::new();
    for i in 0..3000u64 {
        let m = rng.below(2_000_000_000) as f64 - 1e9;
        let e = rng.below(80) as i32 - 40;
        let x = m * 10f64.powi(e);
        values.push(x);
        text.push_str(&format!("#{}=IFCX({});\n", i + 1, format_real(x)));
    }
    let f = parse_data(&text);
    for (i, x) in values.iter().enumerate() {
        match &f.get(i as u64 + 1).expect("entity").args[0] {
            Value::Real(r) => {
                assert_eq!(r.to_bits(), x.to_bits(), "value {x:e} did not round trip")
            }
            other => panic!("expected Real for {x:e}, got {other:?}"),
        }
    }
}

#[test]
fn real_round_trip_negative_zero_keeps_sign() {
    // "-0." must parse to -0.0 exactly (sign bit preserved).
    assert_eq!(real_bits(&format_real(-0.0)), (-0.0f64).to_bits());
}

#[test]
fn real_round_trip_extremes() {
    for x in [
        f64::MAX,
        -f64::MAX,
        f64::MIN_POSITIVE,
        5e-324,
        1e21,
        1e-5,
        0.1,
    ] {
        assert_eq!(real_bits(&format_real(x)), x.to_bits(), "value {x:e}");
    }
}

fn real_bits(text: &str) -> u64 {
    match arg_of(text) {
        Value::Real(r) => r.to_bits(),
        other => panic!("expected Real from {text:?}, got {other:?}"),
    }
}

// ------------------------------------------------------- parameter values

#[test]
fn parse_null_and_derived() {
    let f = parse_data("#1=IFCX($,*);");
    let e = f.get(1).unwrap();
    assert_eq!(e.args[0], Value::Null);
    assert_eq!(e.args[1], Value::Derived);
    assert!(e.args[0].is_null() && e.args[1].is_null());
}

#[test]
fn parse_signed_integers() {
    let f = parse_data("#1=IFCX(12,-3,+7,0);");
    let e = f.get(1).unwrap();
    assert_eq!(
        e.args,
        vec![
            Value::Integer(12),
            Value::Integer(-3),
            Value::Integer(7),
            Value::Integer(0)
        ]
    );
}

#[test]
fn parse_integer_extremes() {
    assert_eq!(arg_of("-9223372036854775808"), Value::Integer(i64::MIN));
    assert_eq!(arg_of("9223372036854775807"), Value::Integer(i64::MAX));
}

#[test]
fn parse_real_forms() {
    // "1." is a Real with value 1; "1.E-05" is 1e-5; "2.5e3" is 2500; "1E5" is 100000.
    let f = parse_data("#1=IFCX(1.,-0.5,1.E-05,2.5e3,1E5,.5);");
    let args = &f.get(1).unwrap().args;
    let expected = [1.0, -0.5, 1e-5, 2500.0, 100000.0, 0.5];
    for (arg, want) in args.iter().zip(expected) {
        match arg {
            Value::Real(r) => assert_close(*r, want),
            other => panic!("expected Real, got {other:?}"),
        }
    }
    assert_eq!(args.len(), expected.len());
}

#[test]
fn parse_integer_and_real_are_distinct_variants() {
    assert_eq!(arg_of("12"), Value::Integer(12));
    assert!(matches!(arg_of("12."), Value::Real(r) if r == 12.0));
    assert!(matches!(arg_of("1E5"), Value::Real(_)));
}

#[test]
fn parse_enum_is_uppercased_without_dots() {
    assert_eq!(arg_of(".ELEMENT."), Value::Enum("ELEMENT".to_string()));
    assert_eq!(arg_of(".element."), Value::Enum("ELEMENT".to_string()));
}

#[test]
fn parse_booleans_are_enums_t_and_f() {
    assert_eq!(arg_of(".T."), Value::Enum("T".to_string()));
    assert_eq!(arg_of(".F."), Value::Enum("F".to_string()));
}

#[test]
fn parse_reference_ids() {
    assert_eq!(arg_of("#123"), Value::Ref(123));
    assert_eq!(arg_of("#4294967296"), Value::Ref(1u64 << 32));
}

#[test]
fn parse_binary_keeps_text_between_quotes() {
    assert_eq!(arg_of("\"0FF\""), Value::Binary("0FF".to_string()));
}

#[test]
fn parse_empty_list_and_empty_argument_list() {
    assert_eq!(arg_of("()"), Value::List(vec![]));
    let f = parse_data("#1=IFCX();");
    assert!(f.get(1).unwrap().args.is_empty());
}

#[test]
fn parse_nested_lists_keep_structure() {
    let v = arg_of("((),(()),(1,(2)))");
    assert_eq!(
        v,
        Value::List(vec![
            Value::List(vec![]),
            Value::List(vec![Value::List(vec![])]),
            Value::List(vec![
                Value::Integer(1),
                Value::List(vec![Value::Integer(2)])
            ]),
        ])
    );
}

#[test]
fn parse_typed_value_uppercases_name() {
    assert_eq!(arg_of("IFCLABEL('x')"), typed("IFCLABEL", s("x")));
    assert_eq!(arg_of("ifclabel('x')"), typed("IFCLABEL", s("x")));
}

#[test]
fn parse_nested_typed_value() {
    assert_eq!(
        arg_of("IFCA(IFCB(1.))"),
        typed("IFCA", typed("IFCB", Value::Real(1.0)))
    );
}

#[test]
fn parse_typed_value_with_spaces_inside_parens() {
    assert_eq!(arg_of("IFCX( 1 )"), typed("IFCX", Value::Integer(1)));
}

#[test]
fn parse_string_doubled_apostrophe_is_one_apostrophe() {
    assert_eq!(arg_of("'it''s'"), s("it's"));
}

#[test]
fn parse_string_keeps_comment_markers_and_semicolons_literally() {
    // Inside a string, /* */ and ; are plain text.
    assert_eq!(arg_of("'a /* b */ ; # c'"), s("a /* b */ ; # c"));
}

#[test]
fn parse_string_doubled_backslash_is_one_backslash() {
    assert_eq!(arg_of(r"'a\\b'"), s(r"a\b"));
}

#[test]
fn parse_empty_string() {
    assert_eq!(arg_of("''"), s(""));
}

#[test]
fn parse_ifcperson_instance_arguments() {
    let f = parse_data("#1=IFCPERSON($,$,'Doe',$,$,$,$,$);");
    let e = f.get(1).unwrap();
    assert_eq!(e.type_name, "IFCPERSON");
    assert_eq!(e.args.len(), 8);
    assert_eq!(e.str_at(2), Some("Doe"));
    assert!(e.arg(0).unwrap().is_null());
    assert!(e.extra_parts.is_empty());
}

// ------------------------------------------------------------ string escapes

#[test]
fn decode_plain_text_is_unchanged() {
    assert_eq!(decode_string("Hello World 123"), "Hello World 123");
}

#[test]
fn decode_doubled_apostrophe_and_backslash() {
    assert_eq!(decode_string("it''s"), "it's");
    assert_eq!(decode_string(r"a\\b"), r"a\b");
}

#[test]
fn decode_x2_basic_plane_group() {
    assert_eq!(decode_string(r"\X2\00F6\X0\"), "\u{f6}");
}

#[test]
fn decode_x2_multiple_groups_and_surrogate_pair() {
    assert_eq!(decode_string(r"\X2\00410042\X0\"), "AB");
    // U+1F600 is UTF-16 D83D DE00.
    assert_eq!(decode_string(r"\X2\D83DDE00\X0\"), "\u{1F600}");
}

#[test]
fn decode_x4_code_points() {
    assert_eq!(decode_string(r"\X4\0001F600\X0\"), "\u{1F600}");
    assert_eq!(decode_string(r"\X4\000000F6\X0\"), "\u{f6}");
}

#[test]
fn decode_x_single_latin1_byte() {
    assert_eq!(decode_string(r"\X\E9"), "\u{e9}");
    assert_eq!(decode_string(r"\X\41"), "A");
}

#[test]
fn decode_s_escape_adds_128_to_the_code() {
    // 'a' is 97; 97 + 128 = 225 = U+00E1. '0' is 48; 48 + 128 = 176 = U+00B0.
    assert_eq!(decode_string(r"\S\a"), "\u{e1}");
    assert_eq!(decode_string(r"\S\0"), "\u{b0}");
}

#[test]
fn decode_code_page_switch_is_removed() {
    assert_eq!(decode_string(r"ab\PA\cd"), "abcd");
}

#[test]
fn decode_unknown_backslash_sequence_is_kept_literally() {
    assert_eq!(decode_string(r"a\nb"), r"a\nb");
}

// ------------------------------------------------------------ encode_string

#[test]
fn encode_contract_example() {
    assert_eq!(encode_string("Gr\u{f6}\u{df}e"), r"'Gr\X2\00F600DF\X0\e'");
}

#[test]
fn encode_printable_ascii_is_unchanged_and_quoted() {
    assert_eq!(encode_string("abc XYZ~"), "'abc XYZ~'");
}

#[test]
fn encode_apostrophe_is_doubled() {
    assert_eq!(encode_string("it's"), "'it''s'");
}

#[test]
fn encode_backslash_is_doubled() {
    assert_eq!(encode_string("a\\b"), r"'a\\b'");
}

#[test]
fn encode_empty_string_is_two_quotes() {
    assert_eq!(encode_string(""), "''");
}

#[test]
fn encode_control_characters_use_x2_groups() {
    // Tab is U+0009 -> "0009"; LF is U+000A -> "000A"; DEL is U+007F -> "007F".
    assert_eq!(encode_string("\t"), r"'\X2\0009\X0\'");
    assert_eq!(encode_string("\n"), r"'\X2\000A\X0\'");
    assert_eq!(encode_string("\u{7f}"), r"'\X2\007F\X0\'");
}

#[test]
fn encode_maximal_runs_of_non_ascii_are_grouped() {
    // "a", then a run of two non-ASCII chars, then "b".
    assert_eq!(encode_string("a\u{f6}\u{f6}b"), r"'a\X2\00F600F6\X0\b'");
}

#[test]
fn encode_separate_runs_are_not_merged() {
    assert_eq!(
        encode_string("\u{f6}x\u{f6}"),
        r"'\X2\00F6\X0\x\X2\00F6\X0\'"
    );
}

#[test]
fn encode_supplementary_plane_uses_x4_uppercase_hex() {
    // (v0.5.0) Until v0.4.3 it was a surrogate pair in \X2\.
    assert_eq!(encode_string("\u{1F600}"), r"'\X4\0001F600\X0\'");
}

#[test]
fn encode_decode_round_trip_on_unicode_examples() {
    for text in [
        "Gr\u{f6}\u{df}e",
        "\u{1F600} ok",
        "\u{4e2d}\u{6587}",
        "tab\there\nline",
        "\\X2\\",
        "''",
    ] {
        let lit = encode_string(text);
        assert!(
            lit.starts_with('\'') && lit.ends_with('\''),
            "literal {lit}"
        );
        assert_eq!(decode_string(&lit[1..lit.len() - 1]), text);
    }
}

#[test]
fn encode_decode_round_trip_random_strings() {
    let mut rng = XorShift(777);
    for _ in 0..2000 {
        let text = rand_text(&mut rng);
        let lit = encode_string(&text);
        assert_eq!(decode_string(&lit[1..lit.len() - 1]), text);
    }
}

// --------------------------------------------- bytes >= 0x80 inside strings

#[test]
fn high_bytes_valid_utf8_are_decoded_as_utf8() {
    // "Gr" + UTF-8 of U+00F6 and U+00DF + "e".
    assert_eq!(string_from_bytes(b"Gr\xC3\xB6\xC3\x9Fe"), "Gr\u{f6}\u{df}e");
}

#[test]
fn high_bytes_invalid_utf8_are_latin1_per_byte() {
    // 0xE9 followed by an ASCII byte is not UTF-8; each byte becomes the Latin-1 char.
    assert_eq!(string_from_bytes(b"\xE9t\xE9"), "\u{e9}t\u{e9}");
    assert_eq!(string_from_bytes(b"\xFF"), "\u{ff}");
    assert_eq!(string_from_bytes(b"\x80"), "\u{80}");
}

#[test]
fn high_bytes_four_byte_utf8_emoji() {
    assert_eq!(string_from_bytes(b"\xF0\x9F\x98\x80"), "\u{1F600}");
}

#[test]
fn high_bytes_truncated_sequence_is_per_byte() {
    // E2 82 starts a 3-byte sequence that 'x' breaks, so both bytes are Latin-1.
    assert_eq!(string_from_bytes(b"\xE2\x82x"), "\u{e2}\u{82}x");
}

#[test]
fn high_bytes_mixed_valid_and_invalid() {
    // C3 A9 is a valid e-acute; the trailing lone C3 is Latin-1 U+00C3.
    assert_eq!(string_from_bytes(b"\xC3\xA9\xC3"), "\u{e9}\u{c3}");
}

// ----------------------------------------------------- file structure

#[test]
fn header_entities_are_parsed_with_id_zero() {
    let f = parse_data("#1=IFCX(1);");
    let h = f.header();
    assert_eq!(h.len(), 3);
    assert!(h.iter().all(|e| e.id == 0));
    assert_eq!(h[0].type_name, "FILE_DESCRIPTION");
    assert_eq!(h[1].type_name, "FILE_NAME");
    assert_eq!(h[2].type_name, "FILE_SCHEMA");
    assert_eq!(f.len(), 1);
}

#[test]
fn schema_is_first_string_uppercased() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('ifc4x3_add2'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.schema().as_deref(), Some("IFC4X3_ADD2"));
}

#[test]
fn schema_is_none_without_file_schema() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.schema(), None);
}

#[test]
fn schema_is_none_when_schema_list_has_no_string() {
    let text =
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(());\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.schema(), None);
}

#[test]
fn keywords_are_case_insensitive() {
    let text = "iso-10303-21;\nheader;\nfile_schema(('IFC4'));\nendsec;\ndata;\n#1=ifcx();\nendsec;\nend-iso-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
    assert_eq!(f.get(1).unwrap().type_name, "IFCX");
}

#[test]
fn whitespace_and_comments_between_tokens_are_ignored() {
    let text = "ISO-10303-21; /* after first token */\n\
HEADER;\n\
FILE_DESCRIPTION(/* d */('') ,'2;1');\n\
FILE_SCHEMA\t(('IFC4'))\r\n;\n\
ENDSEC;\n\
DATA;\n\
#1 /* x */ = IFCX ( 1 , /* y */ 'a /* not */ ;' ) ;\n\
ENDSEC;\n\
END-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    let e = f.get(1).unwrap();
    assert_eq!(e.args, vec![Value::Integer(1), s("a /* not */ ;")]);
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
}

#[test]
fn crlf_line_endings_parse_like_lf() {
    let lf = wrap("#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n#2=(A(1)B(2));");
    let crlf = lf.replace('\n', "\r\n");
    let a = StepFile::parse(lf.as_bytes()).unwrap();
    let b = StepFile::parse(crlf.as_bytes()).unwrap();
    assert_eq!(a, b);
}

#[test]
fn text_after_end_marker_is_ignored() {
    let text = format!("{}garbage @@@ #9=(\n", wrap("#1=IFCX(1);"));
    let f = StepFile::parse(text.as_bytes()).expect("trailing text is ignored");
    assert_eq!(f.len(), 1);
    assert!(!f.contains(9));
}

#[test]
fn multiple_data_sections_are_merged_in_order() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#2=IFCX();\nENDSEC;\nDATA;\n#1=IFCY();\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![2, 1]);
}

#[test]
fn empty_data_section_gives_empty_file() {
    let f = parse_data("");
    assert!(f.is_empty());
    assert_eq!(f.len(), 0);
}

#[test]
fn entities_keep_file_order_not_id_order() {
    let f = parse_data("#5=IFCX();\n#2=IFCX();\n#9=IFCX();");
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![5, 2, 9]);
}

#[test]
fn very_long_line_parses() {
    let items: Vec<String> = (0..100_000).map(|i| (i % 10).to_string()).collect();
    let f = parse_data(&format!("#1=IFCX(({}));", items.join(",")));
    match &f.get(1).unwrap().args[0] {
        Value::List(v) => assert_eq!(v.len(), 100_000),
        other => panic!("expected list, got {other:?}"),
    }
}

#[test]
fn large_file_with_many_entities_parses() {
    let mut text = String::new();
    for i in 1..=20_000u64 {
        text.push_str(&format!("#{i}=IFCX({i},'n{i}',#{});\n", i + 1));
    }
    let f = parse_data(text.trim_end());
    assert_eq!(f.len(), 20_000);
    assert_eq!(f.get(20_000).unwrap().ref_at(2), Some(20_001));
}

#[test]
fn missing_data_section_is_parse_error() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { .. }
    ));
}

// ------------------------------------------------------ complex instances

#[test]
fn complex_instance_first_part_is_entity_rest_are_extra_parts() {
    let f = parse_data("#2=(A(1)B(2));");
    let e = f.get(2).unwrap();
    assert_eq!(e.type_name, "A");
    assert_eq!(e.args, vec![Value::Integer(1)]);
    assert_eq!(
        e.extra_parts,
        vec![("B".to_string(), vec![Value::Integer(2)])]
    );
}

#[test]
fn complex_instance_with_three_parts_and_empty_part() {
    let f = parse_data("#3=(A(#1)B()C('x',$));");
    let e = f.get(3).unwrap();
    assert_eq!(e.type_name, "A");
    assert_eq!(e.args, vec![Value::Ref(1)]);
    assert_eq!(e.extra_parts.len(), 2);
    assert_eq!(e.extra_parts[0], ("B".to_string(), vec![]));
    assert_eq!(
        e.extra_parts[1],
        ("C".to_string(), vec![s("x"), Value::Null])
    );
}

// ---------------------------------------------------------- parse errors

#[test]
fn unterminated_string_reports_line_of_instance() {
    // Line 7 is "#2=IFCX('abc);" and the string never closes.
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX(1);\n#2=IFCX('abc);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { line: 7, .. }
    ));
}

#[test]
fn multiline_instance_reports_line_where_it_starts() {
    // The instance #1 starts on line 6 and spans lines 6-8.
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX(1,\n2,\n'abc);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn missing_semicolon_reports_line_of_offending_instance() {
    // "#1=IFCX(1)" on line 6 lacks its ';'.
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX(1)\n#2=IFCX(2);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn unexpected_token_is_parse_error_with_line() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX(@);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn id_zero_in_data_is_parse_error() {
    let text = wrap("#0=IFCX();");
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { .. }
    ));
}

#[test]
fn non_numeric_id_is_parse_error() {
    let text = wrap("#A=IFCX();");
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { .. }
    ));
}

#[test]
fn negative_id_is_parse_error() {
    let text = wrap("#-1=IFCX();");
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::Parse { .. }
    ));
}

#[test]
fn duplicate_id_in_one_section_is_duplicate_error() {
    let text = wrap("#1=IFCX();\n#1=IFCY();");
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::DuplicateId(1)
    ));
}

#[test]
fn duplicate_id_across_data_sections_is_duplicate_error() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#4=IFCX();\nENDSEC;\nDATA;\n#4=IFCY();\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(text.as_bytes()),
        StepError::DuplicateId(4)
    ));
}

#[test]
fn crlf_error_line_counts_each_line_once() {
    let lf = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX(1);\n#2=IFCX('abc);\nENDSEC;\nEND-ISO-10303-21;\n";
    let crlf = lf.replace('\n', "\r\n");
    assert!(matches!(
        parse_err(crlf.as_bytes()),
        StepError::Parse { line: 7, .. }
    ));
}

// ---------------------------------------------------------- Value accessors

#[test]
fn value_numeric_accessors_look_through_typed() {
    assert_eq!(Value::Real(2.5).as_f64(), Some(2.5));
    assert_eq!(Value::Integer(3).as_f64(), Some(3.0));
    assert_eq!(s("x").as_f64(), None);
    assert_eq!(typed("IFCREAL", Value::Real(2.5)).as_f64(), Some(2.5));
    assert_eq!(Value::Integer(-4).as_i64(), Some(-4));
    assert_eq!(typed("IFCINTEGER", Value::Integer(9)).as_i64(), Some(9));
    assert_eq!(Value::Real(1.0).as_i64(), None);
}

#[test]
fn value_string_enum_accessors() {
    assert_eq!(s("a").as_str(), Some("a"));
    assert_eq!(typed("IFCLABEL", s("x")).as_str(), Some("x"));
    assert_eq!(
        Value::Enum("ELEMENT".to_string()).as_enum(),
        Some("ELEMENT")
    );
    assert_eq!(
        typed("IFCX", Value::Enum("E".to_string())).as_enum(),
        Some("E")
    );
    assert_eq!(Value::Enum("E".to_string()).as_str(), None);
    assert_eq!(s("a").as_enum(), None);
}

#[test]
fn value_bool_accessor_only_t_and_f() {
    assert_eq!(Value::Enum("T".to_string()).as_bool(), Some(true));
    assert_eq!(Value::Enum("F".to_string()).as_bool(), Some(false));
    assert_eq!(Value::Enum("X".to_string()).as_bool(), None);
    assert_eq!(
        typed("IFCBOOLEAN", Value::Enum("F".to_string())).as_bool(),
        Some(false)
    );
}

#[test]
fn value_list_accessor_does_not_look_through_typed() {
    let list = Value::List(vec![Value::Integer(1)]);
    assert_eq!(list.as_list().map(|l| l.len()), Some(1));
    assert_eq!(typed("IFCX", list).as_list(), None);
}

#[test]
fn value_ref_and_null_accessors() {
    assert_eq!(Value::Ref(7).as_ref_id(), Some(7));
    assert_eq!(Value::Integer(7).as_ref_id(), None);
    assert!(Value::Null.is_null());
    assert!(Value::Derived.is_null());
    assert!(!Value::Integer(0).is_null());
    assert!(!Value::Enum("T".to_string()).is_null());
}

// ------------------------------------------------------------- Entity

#[test]
fn entity_new_uppercases_type_and_has_no_extra_parts() {
    let e = Entity::new(5, "ifcWall", vec![Value::Integer(1)]);
    assert_eq!(e.id, 5);
    assert_eq!(e.type_name, "IFCWALL");
    assert!(e.extra_parts.is_empty());
    assert_eq!(e.args, vec![Value::Integer(1)]);
}

#[test]
fn entity_arg_out_of_range_is_none() {
    let e = Entity::new(1, "IFCX", vec![Value::Null]);
    assert_eq!(e.arg(0), Some(&Value::Null));
    assert_eq!(e.arg(1), None);
}

#[test]
fn entity_positional_accessors() {
    let e = Entity::new(
        1,
        "IFCX",
        vec![
            Value::Ref(4),
            Value::Real(1.5),
            s("str"),
            Value::List(vec![Value::Integer(1)]),
        ],
    );
    assert_eq!(e.ref_at(0), Some(4));
    assert_eq!(e.ref_at(1), None);
    assert_eq!(e.f64_at(1), Some(1.5));
    assert_eq!(e.f64_at(0), None);
    assert_eq!(e.str_at(2), Some("str"));
    assert_eq!(e.str_at(1), None);
    assert_eq!(e.list_at(3).map(|l| l.len()), Some(1));
    assert_eq!(e.list_at(2), None);
}

#[test]
fn entity_is_is_ascii_case_insensitive_equality() {
    let e = Entity::new(1, "IFCWALL", vec![]);
    assert!(e.is("ifcwall"));
    assert!(e.is("IfcWall"));
    assert!(!e.is("IFCWALLTYPE"));
}

#[test]
fn entity_refs_are_depth_first_with_duplicates_kept() {
    // args: #1, (#2,#1), IFCX(#4); then extra part B: #9.
    let f = parse_data("#3=(A(#1,(#2,#1),IFCX(#4))B(#9));");
    assert_eq!(f.get(3).unwrap().refs(), vec![1, 2, 1, 4, 9]);
}

#[test]
fn entity_refs_empty_when_no_references() {
    let f = parse_data("#1=IFCX(1,'a',$);");
    assert!(f.get(1).unwrap().refs().is_empty());
}

// ----------------------------------------------------- StepFile queries

#[test]
fn new_file_is_empty_with_schema_and_next_id_one() {
    let f = StepFile::new("ifc4");
    assert_eq!(f.len(), 0);
    assert!(f.is_empty());
    assert_eq!(f.max_id(), 0);
    assert_eq!(f.next_id(), 1);
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
    assert_eq!(f.iter().count(), 0);
}

#[test]
fn default_file_next_id_is_one_and_first_add_is_one() {
    // An empty file has next_id 1 (contract), so the first id is never the invalid id 0.
    let mut f = StepFile::default();
    assert_eq!(f.next_id(), 1);
    assert_eq!(f.add("IFCX", vec![]), 1);
}

#[test]
fn get_ignores_header_entities_and_missing_ids() {
    let f = parse_data("#1=IFCX(1);");
    assert!(f.get(0).is_none(), "header entities are not data entities");
    assert!(!f.contains(0));
    assert!(f.get(99).is_none());
    assert!(f.get(1).is_some() && f.contains(1));
}

#[test]
fn of_type_is_case_insensitive_and_in_iter_order() {
    let f = parse_data("#1=IFCWALL();\n#2=IFCDOOR();\n#3=ifcwall();");
    let ids: Vec<u64> = f.of_type("IfcWall").iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 3]);
    assert!(f.of_type("IFCSLAB").is_empty());
}

#[test]
fn iter_is_file_order_then_added_order() {
    let mut f = parse_data("#5=IFCX();\n#2=IFCX();");
    let added = f.add("IFCZ", vec![]);
    assert_eq!(added, 6);
    f.insert(Entity::new(3, "IFCY", vec![])).unwrap();
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![5, 2, 6, 3]);
}

#[test]
fn add_assigns_sequential_ids_and_uppercases_type() {
    let mut f = StepFile::new("IFC4");
    assert_eq!(f.add("ifcx", vec![]), 1);
    assert_eq!(f.add("IFCY", vec![Value::Integer(2)]), 2);
    assert_eq!(f.add("ifcz", vec![]), 3);
    assert_eq!(f.get(1).unwrap().type_name, "IFCX");
    assert_eq!(f.get(2).unwrap().args, vec![Value::Integer(2)]);
    assert_eq!(f.len(), 3);
}

#[test]
fn add_after_parse_uses_largest_id_plus_one() {
    let mut f = parse_data("#1=IFCX();\n#2=IFCX();\n#7=IFCX();");
    assert_eq!(f.max_id(), 7);
    assert_eq!(f.next_id(), 8);
    assert_eq!(f.add("IFCQ", vec![]), 8);
}

#[test]
fn next_id_is_not_reused_after_removing_largest() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCX", vec![]);
    f.add("IFCX", vec![]);
    f.add("IFCX", vec![]);
    assert!(f.remove(3).is_some());
    assert_eq!(f.max_id(), 2);
    assert_eq!(f.next_id(), 4, "removed id 3 must not be reissued");
    assert_eq!(f.add("IFCX", vec![]), 4);
}

#[test]
fn next_id_is_not_reused_after_removing_everything() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(5, "IFCX", vec![])).unwrap();
    assert!(f.remove(5).is_some());
    assert!(f.is_empty());
    assert_eq!(f.max_id(), 0);
    assert_eq!(f.next_id(), 6);
    assert_eq!(f.add("IFCX", vec![]), 6);
}

#[test]
fn insert_duplicate_id_is_error() {
    let mut f = parse_data("#2=IFCX();");
    let err = f.insert(Entity::new(2, "IFCY", vec![])).unwrap_err();
    assert!(matches!(err, StepError::DuplicateId(2)));
    assert_eq!(f.get(2).unwrap().type_name, "IFCX");
}

#[test]
fn insert_id_zero_is_parse_error_with_line_zero() {
    let mut f = StepFile::new("IFC4");
    let err = f.insert(Entity::new(0, "IFCX", vec![])).unwrap_err();
    assert!(matches!(err, StepError::Parse { line: 0, .. }));
    assert!(f.is_empty());
}

#[test]
fn insert_advances_next_id_past_inserted_id() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(50, "IFCX", vec![])).unwrap();
    assert_eq!(f.next_id(), 51);
    assert_eq!(f.add("IFCX", vec![]), 51);
}

#[test]
fn remove_returns_entity_then_none_and_keeps_order() {
    let mut f = parse_data("#1=IFCX();\n#2=IFCY();\n#3=IFCZ();");
    let removed = f.remove(2).expect("entity 2 exists");
    assert_eq!(removed.type_name, "IFCY");
    assert!(f.remove(2).is_none());
    assert!(f.remove(42).is_none());
    assert!(!f.contains(2));
    assert_eq!(f.len(), 2);
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 3]);
}

#[test]
fn replace_existing_id_keeps_position_and_returns_old() {
    let mut f = parse_data("#1=IFCX();\n#2=IFCY();\n#3=IFCZ();");
    let old = f
        .replace(Entity::new(2, "IFCNEW", vec![Value::Integer(5)]))
        .expect("old entity");
    assert_eq!(old.type_name, "IFCY");
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
    assert_eq!(f.get(2).unwrap().type_name, "IFCNEW");
    assert_eq!(f.len(), 3);
}

#[test]
fn replace_new_id_appends_and_advances_next_id() {
    let mut f = parse_data("#1=IFCX();");
    assert!(f.replace(Entity::new(9, "IFCNEW", vec![])).is_none());
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 9]);
    assert_eq!(f.next_id(), 10);
}

#[test]
fn get_mut_changes_are_visible_in_output() {
    let mut f = parse_data("#1=IFCX(1);");
    f.get_mut(1).unwrap().args[0] = Value::Integer(42);
    assert!(f.get_mut(99).is_none());
    assert!(f.to_step_string().contains("\n#1=IFCX(42);\n"));
}

// ------------------------------------------------------------ inverse_refs

#[test]
fn inverse_refs_lists_referrers_in_iter_order_once_each() {
    // #2 references #1 twice; it must be listed once. Order is file order (5 before 2).
    let f = parse_data("#5=IFCX(#1);\n#2=IFCY(#1,#1,#9);");
    let inv = f.inverse_refs();
    assert_eq!(inv.get(&1), Some(&vec![5, 2]));
    assert_eq!(inv.get(&9), Some(&vec![2]));
    assert!(!inv.contains_key(&5));
    assert!(!inv.contains_key(&2));
}

#[test]
fn inverse_refs_nested_references_are_found() {
    let f = parse_data("#3=IFCX((#1,(#1)),IFCL(#2));");
    let inv = f.inverse_refs();
    assert_eq!(inv.get(&1), Some(&vec![3]));
    assert_eq!(inv.get(&2), Some(&vec![3]));
}

#[test]
fn inverse_refs_follows_added_entities_at_the_end() {
    let mut f = parse_data("#1=IFCX();\n#2=IFCY(#1);");
    f.add("IFCZ", vec![Value::Ref(1)]);
    let inv = f.inverse_refs();
    assert_eq!(inv.get(&1), Some(&vec![2, 3]));
}

#[test]
fn inverse_refs_empty_when_nothing_is_referenced() {
    let f = parse_data("#1=IFCX(1,'a');");
    assert!(f.inverse_refs().is_empty());
}

// ----------------------------------------------------------------- equality

#[test]
fn equality_ignores_whitespace_and_comments_in_source() {
    let a = parse_data("#1=IFCX(1,'a');\n#2=IFCY(#1);");
    let b = parse_data("#1 = IFCX( 1 , 'a' ) ; /* c */\n#2=IFCY(\t#1\t);");
    assert_eq!(a, b);
}

#[test]
fn equality_depends_on_entity_order() {
    let a = parse_data("#1=IFCX();\n#2=IFCY();");
    let b = parse_data("#2=IFCY();\n#1=IFCX();");
    assert_ne!(a, b);
}

#[test]
fn equality_depends_on_header() {
    assert_eq!(StepFile::new("IFC4"), StepFile::new("ifc4"));
    assert_ne!(StepFile::new("IFC4"), StepFile::new("IFC2X3"));
}

#[test]
fn equality_depends_on_argument_values() {
    let a = parse_data("#1=IFCX(1.);");
    let b = parse_data("#1=IFCX(2.);");
    assert_ne!(a, b);
}

// ------------------------------------------------------------------ writer

#[test]
fn to_step_string_of_empty_file_is_exact() {
    let expected = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    assert_eq!(StepFile::new("IFC4").to_step_string(), expected);
}

#[test]
fn to_step_string_of_canonical_snippet_is_exact_and_lf_only() {
    // Canonical text as the writer produces it: one instance per line, no spaces,
    // 0.0 written as "0.", 1e-5 written as "1.E-5", '\u{d6}' written as \X2\00D6\X0\.
    let canonical = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'Project',$,$,$,$,(#2),#3);\n\
#2=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#4,$);\n\
#3=IFCUNITASSIGNMENT((#5,#6));\n\
#4=IFCAXIS2PLACEMENT3D(#7,$,$);\n\
#5=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
#6=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#7=IFCCARTESIANPOINT((0.,0.,0.));\n\
#8=IFCWALL('2O2Fr$t4X7Zf8NOew3FLKG',$,'W\\X2\\00D6\\X0\\',$,$,#9,$,$,$);\n\
#9=IFCLOCALPLACEMENT($,#4);\n\
ENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(canonical.as_bytes()).unwrap();
    let out = f.to_step_string();
    assert_eq!(out, canonical);
    assert!(!out.contains('\r'));
}

#[test]
fn write_each_value_variant_in_canonical_form() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "t",
        vec![
            Value::Null,
            Value::Derived,
            Value::Integer(-3),
            Value::Real(1.0),
            s("a"),
            Value::Enum("T".to_string()),
            Value::Ref(2),
            Value::Binary("0FF".to_string()),
            Value::List(vec![]),
        ],
    );
    assert!(f
        .to_step_string()
        .contains("\n#1=T($,*,-3,1.,'a',.T.,#2,\"0FF\",());\n"));
}

#[test]
fn write_nested_lists_and_typed_values() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "IFCX",
        vec![
            Value::List(vec![Value::Integer(1), Value::List(vec![Value::Ref(2)])]),
            typed("IFCLABEL", s("x")),
            typed("IFCREAL", Value::Real(2.5)),
        ],
    );
    assert!(f
        .to_step_string()
        .contains("\n#1=IFCX((1,(#2)),IFCLABEL('x'),IFCREAL(2.5));\n"));
}

#[test]
fn write_empty_argument_list() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCX", vec![]);
    assert!(f.to_step_string().contains("\n#1=IFCX();\n"));
}

#[test]
fn write_non_finite_reals_as_zero() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCX", vec![Value::Real(f64::NAN)]);
    f.add("IFCY", vec![Value::Real(f64::INFINITY)]);
    let out = f.to_step_string();
    assert!(out.contains("\n#1=IFCX(0.);\n"));
    assert!(out.contains("\n#2=IFCY(0.);\n"));
}

#[test]
fn write_string_values_use_encode_string() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCX", vec![s("Gr\u{f6}")]);
    assert!(f
        .to_step_string()
        .contains("\n#1=IFCX('Gr\\X2\\00F6\\X0\\');\n"));
}

#[test]
fn write_complex_instance_as_parenthesised_parts() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity {
        id: 2,
        type_name: "A".to_string(),
        args: vec![Value::Integer(1)],
        extra_parts: vec![("B".to_string(), vec![Value::Integer(2)])],
    })
    .unwrap();
    assert!(f.to_step_string().contains("\n#2=(A(1)B(2));\n"));
}

#[test]
fn write_to_writer_matches_to_step_string() {
    let f = parse_data("#1=IFCX(1.,'a');\n#2=IFCY(#1);");
    let mut buf: Vec<u8> = Vec::new();
    f.write_to(&mut buf).unwrap();
    assert_eq!(String::from_utf8(buf).unwrap(), f.to_step_string());
}

#[test]
fn write_then_read_file_round_trip() {
    let path = temp_path("write_read");
    let f = parse_data("#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n#2=(A(1)B(2));");
    f.write(&path).expect("write");
    let back = StepFile::read(&path).expect("read");
    std::fs::remove_file(&path).ok();
    assert_eq!(back, f);
}

#[test]
fn read_missing_file_is_io_error() {
    let path = temp_path("does_not_exist_anywhere");
    std::fs::remove_file(&path).ok();
    assert!(matches!(StepFile::read(&path), Err(StepError::Io(_))));
}

// ------------------------------------------------------------- round trips

#[test]
fn round_trip_realistic_ifc_parse_write_parse_is_equal() {
    let original = wrap(
        "#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n\
#2=IFCCARTESIANPOINT((1.5,-2.,0.));\n\
#3=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2400.),$);\n\
#4=IFCWALL('0YvctVUKr0kugbFTf53O9L',#1,'Wall \\X2\\00E9\\X0\\',$,$,#2,*,.NOTDEFINED.,$);\n\
#5=(IFCCOLOURRGB($,0.5,0.5,0.5)IFCPRESENTATIONSTYLE((#6)));",
    );
    let a = StepFile::parse(original.as_bytes()).unwrap();
    let text = a.to_step_string();
    let b = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(a, b);
    assert_eq!(b.to_step_string(), text);
    assert_eq!(b.get(4).unwrap().str_at(2), Some("Wall \u{e9}"));
}

#[test]
fn round_trip_random_files_are_equal() {
    let mut rng = XorShift(0xDEAD_BEEF_1234_5678);
    for _ in 0..40 {
        let f = rand_file(&mut rng, 60);
        let text = f.to_step_string();
        let back = StepFile::parse(text.as_bytes()).expect("writer output must parse");
        assert_eq!(back, f, "round trip failed for:\n{text}");
        assert_eq!(back.to_step_string(), text);
    }
}
