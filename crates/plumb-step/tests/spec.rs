//! Independent acceptance suite for plumb-step, written from docs/ARCHITECTURE.md
//! section "plumb-step". Black-box: only the public API is used.
//! Expected values are derived from the contract text; derivations are given in
//! comments where they are not obvious.

use plumb_step::{decode_string, encode_string, format_real, Entity, StepError, StepFile, Value};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

const HDR: &[u8] = b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n";

/// A complete file with the standard header and the given DATA body.
fn doc(data: &[u8]) -> Vec<u8> {
    let mut v = HDR.to_vec();
    v.extend_from_slice(b"DATA;\n");
    v.extend_from_slice(data);
    v.extend_from_slice(b"\nENDSEC;\nEND-ISO-10303-21;\n");
    v
}

fn parse(input: &[u8]) -> StepFile {
    StepFile::parse(input).expect("input should parse")
}

fn parse_err(input: &[u8]) -> StepError {
    match StepFile::parse(input) {
        Ok(_) => panic!("input should be rejected"),
        Err(e) => e,
    }
}

/// Arguments of `#1=X(<params>);` inside a standard file.
fn args_of(params: &[u8]) -> Vec<Value> {
    let mut data = b"#1=X(".to_vec();
    data.extend_from_slice(params);
    data.extend_from_slice(b");");
    parse(&doc(&data)).get(1).expect("#1 present").args.clone()
}

/// The single parameter of `#1=X(<params>);`.
fn value_of(params: &[u8]) -> Value {
    let mut a = args_of(params);
    assert_eq!(a.len(), 1, "expected exactly one parameter");
    a.remove(0)
}

fn real_of(text: &str) -> f64 {
    match value_of(text.as_bytes()) {
        Value::Real(x) => x,
        other => panic!("expected Real, got {other:?}"),
    }
}

fn st(s: &str) -> Value {
    Value::String(s.to_string())
}

fn typed(name: &str, v: Value) -> Value {
    Value::Typed(name.to_string(), Box::new(v))
}

fn near(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * b.abs()
}

/// The spec's realistic snippet, with a string containing an escaped non-ASCII char.
fn ifc_snippet() -> Vec<u8> {
    br#"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [CoordinationView]'),'2;1');
FILE_NAME('wall.ifc','2026-01-01T00:00:00',('Doe'),('Org'),'PreProc','App','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCPERSON($,$,'Doe',$,$,$,$,$);
#2=IFCCARTESIANPOINT((0.,0.,0.));
#3=IFCDIRECTION((1.,0.,0.));
#4=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#5,'Wall A',$,$,#6,$,$,.NOTDEFINED.);
#5=IFCOWNERHISTORY(#1,$,$,$,$,$,$,0);
#6=IFCLOCALPLACEMENT($,#7);
#7=IFCAXIS2PLACEMENT3D(#2,#3,$);
#8=IFCPROPERTYSINGLEVALUE('Name',$,IFCLABEL('caf\X2\00E9\X0\'),$);
ENDSEC;
END-ISO-10303-21;
"#
    .to_vec()
}

/// Deterministic xorshift64 generator (no rand crate).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// A random finite f64 from random bits.
    fn finite(&mut self) -> f64 {
        loop {
            let x = f64::from_bits(self.next());
            if x.is_finite() {
                return x;
            }
        }
    }
    /// A random Unicode scalar value (surrogates rejected).
    fn ch(&mut self) -> char {
        loop {
            if let Some(c) = char::from_u32((self.next() % 0x110000) as u32) {
                return c;
            }
        }
    }
}

fn rand_upper(r: &mut Rng, max: u64) -> String {
    let n = 1 + r.below(max) as usize;
    (0..n).map(|_| (b'A' + r.below(26) as u8) as char).collect()
}

fn rand_hex(r: &mut Rng) -> String {
    let n = 1 + r.below(6) as usize;
    let digits = b"0123456789ABCDEF";
    (0..n)
        .map(|_| digits[r.below(16) as usize] as char)
        .collect()
}

fn rand_string(r: &mut Rng) -> String {
    let n = r.below(12) as usize;
    (0..n).map(|_| r.ch()).collect()
}

fn rand_value(r: &mut Rng, depth: u32) -> Value {
    let kind = if depth >= 3 { r.below(9) } else { r.below(13) };
    match kind {
        0 => Value::Null,
        1 => Value::Derived,
        2 | 8 => Value::Integer(r.next() as i64),
        3 => Value::Real(r.finite()),
        4 => Value::String(rand_string(r)),
        5 => Value::Enum(rand_upper(r, 6)),
        6 => Value::Ref(1 + r.below(5000)),
        7 => Value::Binary(rand_hex(r)),
        9 | 10 => {
            let n = r.below(4);
            Value::List((0..n).map(|_| rand_value(r, depth + 1)).collect())
        }
        _ => {
            let name = rand_upper(r, 8);
            Value::Typed(name, Box::new(rand_value(r, depth + 1)))
        }
    }
}

fn rand_entity(r: &mut Rng, id: u64) -> Entity {
    let n = 1 + r.below(4);
    let args: Vec<Value> = (0..n).map(|_| rand_value(r, 0)).collect();
    let name = rand_upper(r, 8);
    let mut e = Entity::new(id, &name, args);
    if r.below(4) == 0 {
        for _ in 0..1 + r.below(2) {
            let part_name = rand_upper(r, 8);
            let m = 1 + r.below(3);
            let part_args: Vec<Value> = (0..m).map(|_| rand_value(r, 0)).collect();
            e.extra_parts.push((part_name, part_args));
        }
    }
    e
}

/// Data-section wrapper for error tests: data starts on line 6.
const P5: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";

fn data_lines(body: &str) -> String {
    format!("{P5}{body}\nENDSEC;\nEND-ISO-10303-21;\n")
}

// ---------------------------------------------------------------------------
// Value accessors
// ---------------------------------------------------------------------------

#[test]
fn value_as_ref_id_only_for_refs() {
    assert_eq!(Value::Ref(42).as_ref_id(), Some(42));
    assert_eq!(Value::Integer(42).as_ref_id(), None);
    assert_eq!(Value::String("#42".into()).as_ref_id(), None);
}

#[test]
fn value_as_f64_accepts_real_and_integer() {
    assert_eq!(Value::Real(2.5).as_f64(), Some(2.5));
    assert_eq!(Value::Integer(-3).as_f64(), Some(-3.0));
}

#[test]
fn value_as_f64_looks_through_typed() {
    let t = typed("IFCLENGTHMEASURE", Value::Real(1.5));
    assert_eq!(t.as_f64(), Some(1.5));
    let i = typed("IFCINTEGER", Value::Integer(3));
    assert_eq!(i.as_f64(), Some(3.0));
}

#[test]
fn value_as_f64_none_for_non_numeric() {
    assert_eq!(Value::String("1.0".into()).as_f64(), None);
    assert_eq!(Value::Enum("T".into()).as_f64(), None);
    assert_eq!(Value::Null.as_f64(), None);
    assert_eq!(Value::Ref(1).as_f64(), None);
}

#[test]
fn value_as_i64_only_for_integer() {
    assert_eq!(Value::Integer(7).as_i64(), Some(7));
    assert_eq!(Value::Real(7.0).as_i64(), None);
    assert_eq!(Value::String("7".into()).as_i64(), None);
}

#[test]
fn value_as_i64_looks_through_typed() {
    assert_eq!(
        typed("IFCCOUNTMEASURE", Value::Integer(9)).as_i64(),
        Some(9)
    );
}

#[test]
fn value_as_str_and_through_typed() {
    assert_eq!(Value::String("abc".into()).as_str(), Some("abc"));
    assert_eq!(typed("IFCLABEL", st("x")).as_str(), Some("x"));
    assert_eq!(Value::Enum("X".into()).as_str(), None);
}

#[test]
fn value_as_enum_and_through_typed() {
    assert_eq!(Value::Enum("T".into()).as_enum(), Some("T"));
    assert_eq!(
        typed("IFCLOGICAL", Value::Enum("U".into())).as_enum(),
        Some("U")
    );
    assert_eq!(st("T").as_enum(), None);
}

#[test]
fn value_as_bool_for_t_and_f() {
    assert_eq!(Value::Enum("T".into()).as_bool(), Some(true));
    assert_eq!(Value::Enum("F".into()).as_bool(), Some(false));
    assert_eq!(
        typed("IFCBOOLEAN", Value::Enum("F".into())).as_bool(),
        Some(false)
    );
    assert_eq!(Value::Integer(1).as_bool(), None);
    assert_eq!(st("T").as_bool(), None);
}

#[test]
fn value_as_list_does_not_look_through_typed() {
    let l = Value::List(vec![Value::Integer(1)]);
    assert_eq!(l.as_list().map(|s| s.len()), Some(1));
    let t = typed("IFCLIST", Value::List(vec![Value::Integer(1)]));
    assert!(t.as_list().is_none());
}

#[test]
fn value_is_null_for_null_and_derived_only() {
    assert!(Value::Null.is_null());
    assert!(Value::Derived.is_null());
    assert!(!Value::Integer(0).is_null());
    assert!(!st("").is_null());
    assert!(!Value::Enum("F".into()).is_null());
}

// ---------------------------------------------------------------------------
// Entity
// ---------------------------------------------------------------------------

#[test]
fn entity_new_uppercases_type_and_sets_fields() {
    let e = Entity::new(3, "ifcWall", vec![]);
    assert_eq!(e.id, 3);
    assert_eq!(e.type_name, "IFCWALL");
    assert!(e.args.is_empty());
    assert!(e.extra_parts.is_empty());
}

#[test]
fn entity_arg_by_index() {
    let e = Entity::new(1, "X", vec![Value::Integer(1), Value::Null]);
    assert_eq!(e.arg(0), Some(&Value::Integer(1)));
    assert_eq!(e.arg(1), Some(&Value::Null));
    assert_eq!(e.arg(2), None);
}

#[test]
fn entity_ref_at_only_for_refs() {
    let e = Entity::new(1, "X", vec![Value::Ref(5), Value::Integer(5)]);
    assert_eq!(e.ref_at(0), Some(5));
    assert_eq!(e.ref_at(1), None);
    assert_eq!(e.ref_at(9), None);
}

#[test]
fn entity_f64_at_accepts_integer_and_real() {
    let e = Entity::new(1, "X", vec![Value::Real(0.25), Value::Integer(2), st("x")]);
    assert_eq!(e.f64_at(0), Some(0.25));
    assert_eq!(e.f64_at(1), Some(2.0));
    assert_eq!(e.f64_at(2), None);
}

#[test]
fn entity_str_at_and_list_at() {
    let e = Entity::new(
        1,
        "X",
        vec![
            st("hi"),
            Value::Null,
            Value::List(vec![Value::Integer(1), Value::Integer(2)]),
        ],
    );
    assert_eq!(e.str_at(0), Some("hi"));
    assert_eq!(e.str_at(1), None);
    assert_eq!(e.list_at(2).map(|l| l.len()), Some(2));
    assert_eq!(e.list_at(1), None);
    assert_eq!(e.list_at(7), None);
}

#[test]
fn entity_is_ascii_case_insensitive_equality() {
    let e = Entity::new(1, "IFCWALL", vec![]);
    assert!(e.is("IFCWALL"));
    assert!(e.is("ifcwall"));
    assert!(e.is("IfcWall"));
    assert!(!e.is("IFCWALLSTANDARDCASE"));
    assert!(!e.is("IFCWAL"));
}

#[test]
fn entity_refs_args_then_extra_parts_depth_first() {
    let e = Entity {
        id: 1,
        type_name: "A".into(),
        args: vec![
            Value::Ref(5),
            Value::List(vec![Value::Ref(2), typed("T", Value::Ref(3))]),
            Value::Ref(5),
        ],
        extra_parts: vec![(
            "B".into(),
            vec![Value::List(vec![Value::Ref(9)]), Value::Ref(4)],
        )],
    };
    // duplicates kept: 5 appears twice
    assert_eq!(e.refs(), vec![5, 2, 3, 5, 9, 4]);
}

#[test]
fn entity_refs_empty_without_refs() {
    let e = Entity::new(1, "X", vec![Value::Integer(1), st("#2")]);
    assert!(e.refs().is_empty());
}

// ---------------------------------------------------------------------------
// Structure, header, schema
// ---------------------------------------------------------------------------

#[test]
fn parse_minimal_empty_data_section() {
    let f = parse(&doc(b""));
    assert_eq!(f.len(), 0);
    assert!(f.is_empty());
    assert_eq!(f.iter().count(), 0);
}

#[test]
fn parse_header_has_three_entities_with_id_zero_in_order() {
    let f = parse(&doc(b""));
    let h = f.header();
    assert_eq!(h.len(), 3);
    assert!(h.iter().all(|e| e.id == 0));
    assert_eq!(h[0].type_name, "FILE_DESCRIPTION");
    assert_eq!(h[1].type_name, "FILE_NAME");
    assert_eq!(h[2].type_name, "FILE_SCHEMA");
}

#[test]
fn parse_header_arguments_exact() {
    let f = parse(&doc(b""));
    let h = f.header();
    assert_eq!(h[0].args, vec![Value::List(vec![st("")]), st("2;1")]);
    assert_eq!(
        h[1].args,
        vec![
            st(""),
            st(""),
            Value::List(vec![st("")]),
            Value::List(vec![st("")]),
            st(""),
            st(""),
            st("")
        ]
    );
    assert_eq!(h[2].args, vec![Value::List(vec![st("IFC4")])]);
}

#[test]
fn schema_returns_first_string_uppercased() {
    let input = br#"ISO-10303-21;
HEADER;
FILE_SCHEMA(('ifc4x3','IFC4'));
ENDSEC;
DATA;
ENDSEC;
END-ISO-10303-21;
"#;
    assert_eq!(parse(input).schema().as_deref(), Some("IFC4X3"));
}

#[test]
fn schema_none_without_file_schema() {
    let input = br#"ISO-10303-21;
HEADER;
ENDSEC;
DATA;
ENDSEC;
END-ISO-10303-21;
"#;
    assert_eq!(parse(input).schema(), None);
}

#[test]
fn new_builds_standard_three_entity_header() {
    let f = StepFile::new("ifc4x3");
    assert_eq!(f.schema().as_deref(), Some("IFC4X3"));
    assert_eq!(f.header().len(), 3);
    assert!(f.header().iter().all(|e| e.id == 0));
    assert_eq!(f.header()[2].args, vec![Value::List(vec![st("IFC4X3")])]);
    assert_eq!(
        f.header()[0].args,
        vec![Value::List(vec![st("")]), st("2;1")]
    );
    assert!(f.to_step_string().contains("FILE_SCHEMA(('IFC4X3'));\n"));
}

#[test]
fn new_file_is_empty_with_next_id_one() {
    let f = StepFile::new("IFC4");
    assert_eq!(f.len(), 0);
    assert!(f.is_empty());
    assert_eq!(f.iter().count(), 0);
    assert_eq!(f.next_id(), 1);
    assert_eq!(f.max_id(), 0);
}

#[test]
fn parse_keywords_are_case_insensitive() {
    let input = br#"iso-10303-21;
header;
file_schema(('IFC2X3'));
endsec;
data;
#1=ifcx(1);
endsec;
end-iso-10303-21;
"#;
    let f = parse(input);
    assert_eq!(f.schema().as_deref(), Some("IFC2X3"));
    assert_eq!(f.get(1).expect("#1").type_name, "IFCX");
}

#[test]
fn parse_whitespace_and_comments_between_tokens() {
    let input = br#"ISO-10303-21 ;
/* header comment */ HEADER;
FILE_SCHEMA(('IFC4')) ;
ENDSEC ;
DATA ;
#1 = IFCX ( 1 , /* two */ 2 ) ;
ENDSEC ;
END-ISO-10303-21 ;
"#;
    let f = parse(input);
    let e = f.get(1).expect("#1");
    assert_eq!(e.args, vec![Value::Integer(1), Value::Integer(2)]);
}

#[test]
fn parse_tabs_and_crlf_are_whitespace() {
    let input = "ISO-10303-21;\r\n\tHEADER;\r\n\tFILE_SCHEMA(('IFC4'));\r\n\tENDSEC;\r\n\tDATA;\r\n\t#1=\tIFCX(\t1\t);\r\n\tENDSEC;\r\n\tEND-ISO-10303-21;\r\n";
    let f = parse(input.as_bytes());
    assert_eq!(f.get(1).expect("#1").args, vec![Value::Integer(1)]);
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
}

#[test]
fn parse_crlf_file_equals_lf_file() {
    let lf = doc(b"#1=IFCX(1,'a');\n#2=IFCY(#1);");
    let crlf: Vec<u8> = lf
        .iter()
        .flat_map(|&b| {
            if b == b'\n' {
                vec![b'\r', b'\n']
            } else {
                vec![b]
            }
        })
        .collect();
    assert_eq!(parse(&lf), parse(&crlf));
}

#[test]
fn parse_ignores_text_after_end_marker() {
    let mut v = doc(b"#1=IFCX(1);");
    v.extend_from_slice(b"trailing ((( ' garbage #9=(");
    let f = parse(&v);
    assert_eq!(f.len(), 1);
    assert!(!f.contains(9));
}

#[test]
fn parse_merges_multiple_data_sections_in_order() {
    let input = br#"ISO-10303-21;
HEADER;
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=A(0);
ENDSEC;
DATA;
#2=B(0);
ENDSEC;
END-ISO-10303-21;
"#;
    let f = parse(input);
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 2]);
}

#[test]
fn parse_rejects_missing_data_section() {
    let input = br#"ISO-10303-21;
HEADER;
ENDSEC;
END-ISO-10303-21;
"#;
    assert!(matches!(parse_err(input), StepError::Parse { .. }));
}

#[test]
fn parse_rejects_empty_input() {
    assert!(matches!(parse_err(b""), StepError::Parse { .. }));
}

// ---------------------------------------------------------------------------
// Instances and complex instances
// ---------------------------------------------------------------------------

#[test]
fn parse_simple_instance_arguments() {
    let f = parse(&doc(b"#1=IFCPERSON($,$,'Doe',$,$,$,$,$);"));
    let e = f.get(1).expect("#1");
    assert_eq!(e.type_name, "IFCPERSON");
    assert_eq!(e.args.len(), 8);
    assert_eq!(e.args[0], Value::Null);
    assert_eq!(e.args[2], st("Doe"));
    assert_eq!(e.args[7], Value::Null);
    assert!(e.extra_parts.is_empty());
}

#[test]
fn parse_instance_type_name_uppercased() {
    let f = parse(&doc(b"#1=ifcwall(1);"));
    assert_eq!(f.get(1).expect("#1").type_name, "IFCWALL");
}

#[test]
fn parse_complex_instance_parts() {
    let f = parse(&doc(b"#2=(A(1)B(2,'x'));"));
    let e = f.get(2).expect("#2");
    assert_eq!(e.type_name, "A");
    assert_eq!(e.args, vec![Value::Integer(1)]);
    assert_eq!(
        e.extra_parts,
        vec![("B".to_string(), vec![Value::Integer(2), st("x")])]
    );
}

#[test]
fn parse_complex_instance_three_parts() {
    let f = parse(&doc(b"#2=(A(1)B(2)C(3));"));
    let e = f.get(2).expect("#2");
    assert_eq!(e.type_name, "A");
    let names: Vec<&str> = e.extra_parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["B", "C"]);
    assert_eq!(e.extra_parts[1].1, vec![Value::Integer(3)]);
}

#[test]
fn parse_instance_ids_are_stored_as_given() {
    let f = parse(&doc(b"#7=A(1);\n#100=B(2);"));
    assert!(f.get(7).is_some());
    assert!(f.get(100).is_some());
    assert!(f.get(8).is_none());
    assert_eq!(f.len(), 2);
}

#[test]
fn parse_nested_lists() {
    // ((1,2),(),((3))) -> [ [1,2], [], [ [3] ] ]
    let v = value_of(b"((1,2),(),((3)))");
    let expected = Value::List(vec![
        Value::List(vec![Value::Integer(1), Value::Integer(2)]),
        Value::List(vec![]),
        Value::List(vec![Value::List(vec![Value::Integer(3)])]),
    ]);
    assert_eq!(v, expected);
}

#[test]
fn parse_empty_list_parameter() {
    assert_eq!(value_of(b"()"), Value::List(vec![]));
}

#[test]
fn parse_mixed_parameter_positions() {
    let args = args_of(br##"1,$,*,'s',.T.,#2,(1.5),"AB""##);
    assert_eq!(
        args,
        vec![
            Value::Integer(1),
            Value::Null,
            Value::Derived,
            st("s"),
            Value::Enum("T".into()),
            Value::Ref(2),
            Value::List(vec![Value::Real(1.5)]),
            Value::Binary("AB".into()),
        ]
    );
}

#[test]
fn parse_rejects_unbalanced_parentheses() {
    let input = data_lines("#1=X((1,2);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
    let input = data_lines("#1=X(1,2));");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

// ---------------------------------------------------------------------------
// Parameter tokens
// ---------------------------------------------------------------------------

#[test]
fn parse_integer_forms() {
    assert_eq!(value_of(b"12"), Value::Integer(12));
    assert_eq!(value_of(b"-3"), Value::Integer(-3));
    assert_eq!(value_of(b"+7"), Value::Integer(7));
}

#[test]
fn parse_integer_extremes() {
    assert_eq!(value_of(b"-9223372036854775808"), Value::Integer(i64::MIN));
    assert_eq!(value_of(b"9223372036854775807"), Value::Integer(i64::MAX));
}

#[test]
fn parse_real_with_trailing_dot_is_real_not_integer() {
    assert!(matches!(value_of(b"1."), Value::Real(x) if x == 1.0));
    assert!(matches!(value_of(b"3."), Value::Real(x) if x == 3.0));
}

#[test]
fn parse_real_forms() {
    assert_eq!(real_of("-0.5"), -0.5);
    assert!(near(real_of("1.E-05"), 1e-5));
    assert_eq!(real_of("2.5e3"), 2500.0);
    assert_eq!(real_of(".5"), 0.5);
}

#[test]
fn parse_real_exponent_without_dot_is_real() {
    // "1E5" has an exponent, so it is a Real even without a dot
    assert!(matches!(value_of(b"1E5"), Value::Real(x) if x == 100000.0));
}

#[test]
fn parse_null_and_derived() {
    assert_eq!(value_of(b"$"), Value::Null);
    assert_eq!(value_of(b"*"), Value::Derived);
}

#[test]
fn parse_enum_uppercased_without_dots() {
    assert_eq!(value_of(b".abc."), Value::Enum("ABC".into()));
    assert_eq!(value_of(b".t."), Value::Enum("T".into()));
    assert_eq!(value_of(b".F."), Value::Enum("F".into()));
}

#[test]
fn parse_reference() {
    assert_eq!(value_of(b"#123"), Value::Ref(123));
}

#[test]
fn parse_binary_keeps_text_between_quotes() {
    assert_eq!(value_of(br#""0FF""#), Value::Binary("0FF".into()));
    assert_eq!(value_of(br#""1A2B""#), Value::Binary("1A2B".into()));
}

#[test]
fn parse_typed_parameter_name_uppercased() {
    assert_eq!(value_of(b"ifclabel('x')"), typed("IFCLABEL", st("x")));
}

#[test]
fn parse_typed_nested_typed() {
    assert_eq!(
        value_of(b"IFCA(IFCB(IFCC(1)))"),
        typed("IFCA", typed("IFCB", typed("IFCC", Value::Integer(1))))
    );
}

#[test]
fn parse_typed_with_list_parameter() {
    assert_eq!(
        value_of(b"IFCLIST((1,2))"),
        typed(
            "IFCLIST",
            Value::List(vec![Value::Integer(1), Value::Integer(2)])
        )
    );
}

#[test]
fn parse_typed_with_whitespace_inside_parens() {
    assert_eq!(value_of(b"IFCLABEL( 'x' )"), typed("IFCLABEL", st("x")));
}

#[test]
fn parse_string_empty_and_doubled_quote() {
    assert_eq!(value_of(b"''"), st(""));
    assert_eq!(value_of(b"'it''s'"), st("it's"));
}

#[test]
fn parse_string_contents_not_interpreted() {
    assert_eq!(value_of(b"'a;b(c),#1'"), st("a;b(c),#1"));
    assert_eq!(
        value_of(b"'/* not a comment */'"),
        st("/* not a comment */")
    );
    assert_eq!(value_of(b"'$*.T.'"), st("$*.T."));
}

#[test]
fn parse_string_escapes_decoded_through_parse() {
    assert_eq!(value_of(br"'Gr\X2\00F600DF\X0\e'"), st("Gr\u{f6}\u{df}e"));
}

#[test]
fn parse_string_with_double_backslash() {
    assert_eq!(value_of(br"'a\\b'"), st(r"a\b"));
}

// ---------------------------------------------------------------------------
// Byte >= 0x80 inside strings
// ---------------------------------------------------------------------------

#[test]
fn bytes_high_valid_utf8_decoded_as_utf8() {
    assert_eq!(value_of(b"'\xC3\xB6'"), st("\u{f6}"));
}

#[test]
fn bytes_high_invalid_utf8_decoded_as_latin1() {
    // 0xE9 followed by 't' is not valid UTF-8: each byte is ISO-8859-1
    assert_eq!(value_of(b"'\xE9t\xE9'"), st("\u{e9}t\u{e9}"));
}

#[test]
fn bytes_high_mixed_valid_and_invalid() {
    assert_eq!(
        value_of(b"'\xC3\xB6\xFF\xC3\xB6'"),
        st("\u{f6}\u{ff}\u{f6}")
    );
}

// ---------------------------------------------------------------------------
// decode_string
// ---------------------------------------------------------------------------

#[test]
fn decode_plain_text_unchanged() {
    assert_eq!(decode_string("abc 123"), "abc 123");
}

#[test]
fn decode_doubled_quote() {
    assert_eq!(decode_string("it''s"), "it's");
}

#[test]
fn decode_backslash_pair() {
    assert_eq!(decode_string(r"a\\b"), r"a\b");
}

#[test]
fn decode_x2_utf16_bmp_groups() {
    assert_eq!(decode_string(r"Gr\X2\00F600DF\X0\e"), "Gr\u{f6}\u{df}e");
    assert_eq!(decode_string(r"x\X2\00E9\X0\y"), "x\u{e9}y");
}

#[test]
fn decode_x2_surrogate_pair_combined() {
    // D83D DE00 is U+1F600
    assert_eq!(decode_string(r"\X2\D83DDE00\X0\"), "\u{1F600}");
}

#[test]
fn decode_x4_codepoint_groups() {
    assert_eq!(decode_string(r"\X4\0001F600\X0\"), "\u{1F600}");
    assert_eq!(decode_string(r"\X4\000000E9\X0\"), "\u{e9}");
}

#[test]
fn decode_x_single_byte_escape() {
    assert_eq!(decode_string(r"\X\E9"), "\u{e9}");
    assert_eq!(decode_string(r"\X\41"), "A");
}

#[test]
fn decode_s_iso8859_escape_adds_128() {
    // 'a' = 0x61, 0x61 + 128 = 0xE1 (a-acute); '0' = 0x30, 0x30 + 128 = 0xB0 (degree sign)
    assert_eq!(decode_string(r"\S\a"), "\u{e1}");
    assert_eq!(decode_string(r"\S\0"), "\u{b0}");
}

#[test]
fn decode_code_page_switch_removed() {
    assert_eq!(decode_string(r"ab\PA\cd"), "abcd");
}

#[test]
fn decode_other_backslash_sequence_kept_literally() {
    assert_eq!(decode_string(r"a\nb"), r"a\nb");
    assert_eq!(decode_string(r"\Q"), r"\Q");
}

// ---------------------------------------------------------------------------
// encode_string
// ---------------------------------------------------------------------------

#[test]
fn encode_plain_ascii_is_quoted() {
    assert_eq!(encode_string("abc"), "'abc'");
    assert_eq!(encode_string(""), "''");
}

#[test]
fn encode_quote_is_doubled() {
    assert_eq!(encode_string("it's"), "'it''s'");
}

#[test]
fn encode_backslash_is_doubled() {
    assert_eq!(encode_string(r"a\b"), r"'a\\b'");
}

#[test]
fn encode_spec_example_latin_letters() {
    assert_eq!(encode_string("Gr\u{f6}\u{df}e"), r"'Gr\X2\00F600DF\X0\e'");
}

#[test]
fn encode_control_char_uses_hex_group() {
    assert_eq!(encode_string("a\nb"), r"'a\X2\000A\X0\b'");
}

#[test]
fn encode_del_char_uses_hex_group() {
    assert_eq!(encode_string("\u{7f}"), r"'\X2\007F\X0\'");
}

#[test]
fn encode_separate_runs_get_separate_groups() {
    assert_eq!(
        encode_string("\u{e9}a\u{e9}"),
        r"'\X2\00E9\X0\a\X2\00E9\X0\'"
    );
}

#[test]
fn encode_supplementary_char_uses_x4() {
    // (v0.5.0) Until v0.4.3 it was a surrogate pair in \X2\.
    assert_eq!(encode_string("\u{1F600}"), r"'\X4\0001F600\X0\'");
}

#[test]
fn encode_then_decode_is_identity_on_unicode_samples() {
    let samples = [
        "",
        "plain",
        "Gr\u{f6}\u{df}e",
        "\u{1F600} smile",
        "\u{6f22}\u{5b57}",
        "a'b\\c",
        "tab\there\nnewline",
        "\\X2\\00E9\\X0\\",
        "\u{0}\u{1}\u{7f}",
    ];
    for s in samples {
        let e = encode_string(s);
        assert!(
            e.starts_with('\'') && e.ends_with('\''),
            "literal must be quoted: {e}"
        );
        let body = &e[1..e.len() - 1];
        assert_eq!(decode_string(body), s, "round trip of {s:?}");
    }
}

#[test]
fn encode_random_strings_round_trip() {
    let mut r = Rng::new(0x9E37_79B9_7F4A_7C15);
    for _ in 0..2000 {
        let s = rand_string(&mut r);
        let e = encode_string(&s);
        let body = &e[1..e.len() - 1];
        assert_eq!(decode_string(body), s);
    }
}

// ---------------------------------------------------------------------------
// format_real
// ---------------------------------------------------------------------------

#[test]
fn format_real_spec_examples() {
    assert_eq!(format_real(1.0), "1.");
    assert_eq!(format_real(0.0), "0.");
    assert_eq!(format_real(-0.0), "-0.");
    assert_eq!(format_real(0.1), "0.1");
    assert_eq!(format_real(-2.5), "-2.5");
    assert_eq!(format_real(123456789.0), "123456789.");
}

#[test]
fn format_real_exponent_forms() {
    assert_eq!(format_real(1e-5), "1.E-5");
    assert_eq!(format_real(1e21), "1.E21");
    assert_eq!(format_real(1.5e-7), "1.5E-7");
    assert_eq!(format_real(1e100), "1.E100");
}

#[test]
fn format_real_non_finite_becomes_zero() {
    assert_eq!(format_real(f64::NAN), "0.");
    assert_eq!(format_real(f64::INFINITY), "0.");
    assert_eq!(format_real(f64::NEG_INFINITY), "0.");
}

#[test]
fn format_real_spec_examples_parse_back_exactly() {
    assert_eq!(real_of("1.").to_bits(), 1.0f64.to_bits());
    assert_eq!(real_of("0.1").to_bits(), 0.1f64.to_bits());
    assert_eq!(real_of("-0.").to_bits(), (-0.0f64).to_bits());
    assert_eq!(real_of("1.E-5").to_bits(), 1e-5f64.to_bits());
    assert_eq!(real_of("1.E21").to_bits(), 1e21f64.to_bits());
    assert_eq!(real_of("1.5E-7").to_bits(), 1.5e-7f64.to_bits());
}

#[test]
fn format_real_round_trip_random_bit_patterns() {
    let mut r = Rng::new(0x1234_5678_9abc_def1);
    for _ in 0..10_000 {
        let x = r.finite();
        let s = format_real(x);
        let y = real_of(&s);
        assert_eq!(y.to_bits(), x.to_bits(), "x = {x:e}, text = {s}");
    }
}

#[test]
fn format_real_round_trip_random_decimal_values() {
    let mut r = Rng::new(0xDEAD_BEEF_CAFE_F00D);
    for _ in 0..5_000 {
        let mantissa = (r.next() % 2_000_000) as f64 - 1_000_000.0;
        let exp = r.below(60) as i32 - 30;
        let x = mantissa * 10f64.powi(exp);
        let s = format_real(x);
        assert_eq!(real_of(&s).to_bits(), x.to_bits(), "x = {x:e}, text = {s}");
    }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

#[test]
fn write_exact_layout_of_spec_example() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "IFCPERSON",
        vec![
            Value::Null,
            Value::Null,
            st("Doe"),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
        ],
    ))
    .unwrap();
    let mut c = Entity::new(2, "A", vec![Value::Integer(1)]);
    c.extra_parts.push(("B".into(), vec![Value::Integer(2)]));
    f.insert(c).unwrap();
    let expected = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n#2=(A(1)B(2));\nENDSEC;\nEND-ISO-10303-21;\n";
    assert_eq!(f.to_step_string(), expected);
}

#[test]
fn write_every_line_ends_with_newline_and_one_instance_per_line() {
    let mut f = StepFile::new("IFC4");
    f.add("A", vec![Value::Integer(1)]);
    f.add("B", vec![Value::Integer(2)]);
    f.add("C", vec![Value::Integer(3)]);
    let s = f.to_step_string();
    assert!(s.ends_with("END-ISO-10303-21;\n"));
    assert!(!s.contains('\r'));
    let instance_lines = s.lines().filter(|l| l.starts_with('#')).count();
    assert_eq!(instance_lines, f.len());
}

#[test]
fn write_null_derived_integer_enum_ref() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "X",
        vec![
            Value::Null,
            Value::Derived,
            Value::Integer(-3),
            Value::Enum("T".into()),
            Value::Ref(7),
        ],
    );
    assert!(f.to_step_string().contains("#1=X($,*,-3,.T.,#7);\n"));
}

#[test]
fn write_real_uses_format_real() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "X",
        vec![Value::Real(1.0), Value::Real(0.1), Value::Real(f64::NAN)],
    );
    assert!(f.to_step_string().contains("#1=X(1.,0.1,0.);\n"));
}

#[test]
fn write_string_is_encoded() {
    let mut f = StepFile::new("IFC4");
    f.add("X", vec![st("a'b"), st("\u{e9}")]);
    assert!(f
        .to_step_string()
        .contains("#1=X('a''b','\\X2\\00E9\\X0\\');\n"));
}

#[test]
fn write_binary_is_double_quoted() {
    let mut f = StepFile::new("IFC4");
    f.add("X", vec![Value::Binary("0FF".into())]);
    assert!(f.to_step_string().contains("#1=X(\"0FF\");\n"));
}

#[test]
fn write_list_typed_and_nested_lists() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "X",
        vec![
            typed("IFCLABEL", st("x")),
            Value::List(vec![]),
            Value::List(vec![
                Value::Integer(1),
                Value::List(vec![Value::Integer(2)]),
            ]),
            typed(
                "IFCLIST",
                Value::List(vec![Value::Integer(1), Value::Integer(2)]),
            ),
        ],
    );
    assert!(f
        .to_step_string()
        .contains("#1=X(IFCLABEL('x'),(),(1,(2)),IFCLIST((1,2)));\n"));
}

#[test]
fn write_complex_instance_form() {
    let mut f = StepFile::new("IFC4");
    let mut e = Entity::new(4, "A", vec![Value::Integer(1)]);
    e.extra_parts.push(("B".into(), vec![Value::Integer(2)]));
    f.insert(e).unwrap();
    assert!(f.to_step_string().contains("#4=(A(1)B(2));\n"));
}

#[test]
fn write_i64_extremes() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "X",
        vec![Value::Integer(i64::MIN), Value::Integer(i64::MAX)],
    );
    assert!(f
        .to_step_string()
        .contains("#1=X(-9223372036854775808,9223372036854775807);\n"));
}

#[test]
fn write_to_matches_to_step_string() {
    let mut f = StepFile::new("IFC4");
    f.add("X", vec![st("hello")]);
    let mut buf: Vec<u8> = Vec::new();
    f.write_to(&mut buf).unwrap();
    assert_eq!(buf, f.to_step_string().into_bytes());
}

#[test]
fn write_then_read_file_round_trip() {
    let mut f = StepFile::new("IFC4");
    f.add(
        "IFCPERSON",
        vec![st("Doe"), Value::Real(2.5), Value::Ref(1)],
    );
    let mut path = std::env::temp_dir();
    path.push(format!("plumb_step_spec_{}.ifc", std::process::id()));
    f.write(&path).unwrap();
    let back = StepFile::read(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(back, f);
}

#[test]
fn read_missing_file_is_io_error() {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "plumb_step_spec_missing_{}.ifc",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    assert!(matches!(StepFile::read(&path), Err(StepError::Io(_))));
}

#[test]
fn write_preserves_file_order_then_insertion_order() {
    let mut f = parse(&doc(b"#3=A(1);\n#1=B(2);"));
    f.insert(Entity::new(9, "C", vec![Value::Integer(3)]))
        .unwrap();
    let s = f.to_step_string();
    let p3 = s.find("#3=A(1);").expect("#3");
    let p1 = s.find("#1=B(2);").expect("#1");
    let p9 = s.find("#9=C(3);").expect("#9");
    assert!(p3 < p1 && p1 < p9);
}

#[test]
fn round_trip_every_value_variant() {
    let mut f = StepFile::new("IFC4");
    let mut e = Entity::new(
        1,
        "ALL",
        vec![
            Value::Null,
            Value::Derived,
            Value::Integer(-42),
            Value::Real(-1.25e-7),
            st("q'uo\\te \u{1F600}"),
            Value::Enum("NOTDEFINED".into()),
            Value::Ref(77),
            Value::Binary("ABC".into()),
            Value::List(vec![Value::List(vec![]), Value::Integer(1)]),
            typed("IFCLABEL", typed("IFCINNER", Value::Real(3.0))),
        ],
    );
    e.extra_parts
        .push(("PART".into(), vec![Value::Enum("T".into()), Value::Ref(1)]));
    f.insert(e).unwrap();
    let back = parse(f.to_step_string().as_bytes());
    assert_eq!(back, f);
}

#[test]
fn round_trip_realistic_ifc_snippet_is_stable() {
    let f = parse(&ifc_snippet());
    let s1 = f.to_step_string();
    let g = parse(s1.as_bytes());
    assert_eq!(g, f);
    assert_eq!(g.to_step_string(), s1);
    assert_eq!(
        f.get(8).expect("#8").args[2],
        typed("IFCLABEL", st("caf\u{e9}"))
    );
}

#[test]
fn round_trip_random_files() {
    let mut r = Rng::new(0x0BAD_F00D_1234_5678);
    for _ in 0..200 {
        let mut f = StepFile::new("IFC4");
        let n = 1 + r.below(25);
        for k in 0..n {
            let id = 1 + 2 * k + r.below(2);
            let e = rand_entity(&mut r, id);
            f.insert(e).unwrap();
        }
        let text = f.to_step_string();
        let back = StepFile::parse(text.as_bytes()).expect("written file must parse");
        assert_eq!(back, f, "round trip failed for:\n{text}");
    }
}

// ---------------------------------------------------------------------------
// Parse errors and line numbers
// ---------------------------------------------------------------------------

#[test]
fn error_unterminated_string_reports_instance_start_line() {
    // #1 is on line 6, #2 (the unterminated string) starts on line 7
    let input = data_lines("#1=IFCX(1,2);\n#2=IFCY('abc);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 7, .. }
    ));
}

#[test]
fn error_unterminated_string_at_end_of_input() {
    let input = data_lines("#1=X('abc");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn error_missing_semicolon_reports_instance_start_line() {
    let input = data_lines("#1=IFCX(1)\n#2=IFCY(2);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn error_unexpected_token_reports_line() {
    let input = data_lines("#1=IFCX(1,?);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn error_multiline_instance_reports_its_start_line() {
    // instance starts on line 6, the bad string is on line 8
    let input = data_lines("#1=IFCX(1,\n2,\n'abc);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn error_line_counts_newlines_inside_comments() {
    let input = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n/* first\n   second */\n#1=IFCX(1,?);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 8, .. }
    ));
}

#[test]
fn error_line_is_correct_with_crlf_endings() {
    let input = data_lines("#1=IFCX(1,2);\n#2=IFCY(?);").replace('\n', "\r\n");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 7, .. }
    ));
}

#[test]
fn error_instance_id_zero_rejected() {
    let input = data_lines("#0=IFCX(1);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn error_instance_id_negative_rejected() {
    let input = data_lines("#-1=IFCX(1);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { .. }
    ));
}

#[test]
fn error_instance_id_not_a_number_rejected() {
    let input = data_lines("#abc=IFCX(1);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { .. }
    ));
}

#[test]
fn error_duplicate_id_in_one_section() {
    let input = doc(b"#5=A(1);\n#5=B(2);");
    assert!(matches!(parse_err(&input), StepError::DuplicateId(5)));
}

#[test]
fn error_duplicate_id_across_data_sections() {
    let input = br#"ISO-10303-21;
HEADER;
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#5=A(1);
ENDSEC;
DATA;
#5=B(2);
ENDSEC;
END-ISO-10303-21;
"#;
    assert!(matches!(parse_err(input), StepError::DuplicateId(5)));
}

#[test]
fn error_is_reported_for_first_bad_instance_not_later() {
    // line 6 is bad (missing ';' before #2), line 7 would also be bad
    let input = data_lines("#1=IFCX(1)\n#2=IFCY(?);");
    assert!(matches!(
        parse_err(input.as_bytes()),
        StepError::Parse { line: 6, .. }
    ));
}

#[test]
fn parse_never_panics_on_every_prefix_of_a_valid_file() {
    let full = ifc_snippet();
    for n in 0..=full.len() {
        let _ = StepFile::parse(&full[..n]);
    }
}

#[test]
fn parse_never_panics_on_random_bytes() {
    let alphabet = b"#=;(),'\"$*.0123456789-+ \nABCDEFHIOTXZ/*\\";
    let mut r = Rng::new(0xFACE_FEED_0000_0001);
    for i in 0..3000 {
        let n = r.below(120) as usize;
        let body: Vec<u8> = (0..n)
            .map(|_| alphabet[r.below(alphabet.len() as u64) as usize])
            .collect();
        let input = if i % 2 == 0 { body } else { doc(&body) };
        let _ = StepFile::parse(&input);
    }
}

// ---------------------------------------------------------------------------
// Mutation API: add / insert / remove / replace / get_mut / next_id
// ---------------------------------------------------------------------------

#[test]
fn add_assigns_sequential_ids_from_one() {
    let mut f = StepFile::new("IFC4");
    assert_eq!(f.add("A", vec![]), 1);
    assert_eq!(f.add("B", vec![]), 2);
    assert_eq!(f.add("C", vec![]), 3);
    assert_eq!(f.get(2).expect("#2").type_name, "B");
}

#[test]
fn add_after_parse_uses_largest_plus_one() {
    let mut f = parse(&doc(b"#1=A(0);\n#5=B(0);"));
    assert_eq!(f.next_id(), 6);
    assert_eq!(f.add("C", vec![Value::Integer(1)]), 6);
}

#[test]
fn next_id_after_parse_with_large_gap() {
    let f = parse(&doc(b"#100=A(1);"));
    assert_eq!(f.next_id(), 101);
    assert_eq!(f.max_id(), 100);
}

#[test]
fn insert_duplicate_id_is_error_and_leaves_file_unchanged() {
    let mut f = parse(&doc(b"#3=A(1);"));
    let err = f.insert(Entity::new(3, "B", vec![])).unwrap_err();
    assert!(matches!(err, StepError::DuplicateId(3)));
    assert_eq!(f.len(), 1);
    assert_eq!(f.get(3).expect("#3").type_name, "A");
}

#[test]
fn insert_id_zero_is_error() {
    let mut f = StepFile::new("IFC4");
    let err = f.insert(Entity::new(0, "A", vec![])).unwrap_err();
    assert!(matches!(err, StepError::Parse { line: 0, .. }));
    assert!(f.is_empty());
}

#[test]
fn insert_new_id_appends_and_updates_next_id() {
    let mut f = parse(&doc(b"#1=A(1);"));
    f.insert(Entity::new(9, "B", vec![])).unwrap();
    assert_eq!(f.max_id(), 9);
    assert_eq!(f.next_id(), 10);
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 9]);
}

#[test]
fn iter_follows_file_order_then_insertion_order() {
    let mut f = parse(&doc(b"#2=A(1);\n#1=B(2);"));
    f.insert(Entity::new(9, "C", vec![])).unwrap();
    f.insert(Entity::new(4, "D", vec![])).unwrap();
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![2, 1, 9, 4]);
}

#[test]
fn iter_yields_data_entities_only() {
    let f = parse(&doc(b"#1=A(1);\n#2=B(2);"));
    assert_eq!(f.iter().count(), f.len());
    assert!(f.iter().all(|e| e.id != 0));
}

#[test]
fn next_id_never_reuses_after_removing_largest() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(0);\n#3=C(1);"));
    assert!(f.remove(3).is_some());
    assert_eq!(f.next_id(), 4);
    assert_eq!(f.add("D", vec![]), 4);
    assert_eq!(f.max_id(), 4);
}

#[test]
fn next_id_stays_after_removing_then_adding_repeatedly() {
    let mut f = StepFile::new("IFC4");
    let a = f.add("A", vec![]);
    let b = f.add("A", vec![]);
    f.remove(b);
    f.remove(a);
    assert_eq!(f.next_id(), 3);
    assert_eq!(f.add("A", vec![]), 3);
}

#[test]
fn max_id_drops_after_removing_largest_but_next_id_does_not() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(0);\n#3=C(1);"));
    f.remove(3);
    assert_eq!(f.max_id(), 2);
    assert_eq!(f.next_id(), 4);
}

#[test]
fn remove_returns_entity_and_updates_len() {
    let mut f = parse(&doc(b"#1=A(1);\n#2=B(2);\n#3=C(3);"));
    let e = f.remove(2).expect("#2 removed");
    assert_eq!(e.id, 2);
    assert_eq!(e.type_name, "B");
    assert_eq!(f.len(), 2);
    assert!(!f.contains(2));
    assert!(f.remove(2).is_none());
    assert!(f.remove(99).is_none());
}

#[test]
fn remove_then_reinsert_same_id_appends_at_end() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(0);\n#3=C(0);"));
    f.remove(2);
    f.insert(Entity::new(2, "B2", vec![])).unwrap();
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 3, 2]);
}

#[test]
fn replace_existing_id_keeps_position_and_returns_old() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(1);\n#3=C(0);"));
    let old = f
        .replace(Entity::new(2, "new", vec![Value::Integer(9)]))
        .expect("old entity");
    assert_eq!(old.type_name, "B");
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
    assert_eq!(f.get(2).expect("#2").type_name, "NEW");
    assert_eq!(f.get(2).expect("#2").args, vec![Value::Integer(9)]);
}

#[test]
fn replace_new_id_appends_and_returns_none() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(0);\n#3=C(0);"));
    assert!(f.replace(Entity::new(9, "D", vec![])).is_none());
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 2, 3, 9]);
    assert_eq!(f.next_id(), 10);
}

#[test]
fn get_mut_modifies_entity_in_place() {
    let mut f = parse(&doc(b"#1=A(0);\n#2=B(1);"));
    f.get_mut(2).expect("#2").args = vec![Value::Integer(5)];
    assert_eq!(f.get(2).expect("#2").args, vec![Value::Integer(5)]);
    assert!(f.to_step_string().contains("#2=B(5);\n"));
    assert!(f.get_mut(99).is_none());
}

#[test]
fn get_contains_and_len_consider_data_only() {
    let f = parse(&doc(b"#1=A(0);\n#2=B(0);"));
    assert!(f.get(1).is_some());
    assert!(f.contains(2));
    assert!(!f.contains(3));
    // the header entity has id 0 and is not a data entity
    assert!(f.get(0).is_none());
    assert!(!f.contains(0));
    assert_eq!(f.len(), 2);
}

#[test]
fn max_id_and_next_id_on_empty_file() {
    let f = StepFile::new("IFC4");
    assert_eq!(f.max_id(), 0);
    assert_eq!(f.next_id(), 1);
}

#[test]
fn of_type_is_case_insensitive_and_in_iter_order() {
    let f = parse(&doc(b"#3=IFCWALL(1);\n#1=IFCDOOR(1);\n#2=IFCWALL(2);"));
    let walls: Vec<u64> = f.of_type("ifcwall").iter().map(|e| e.id).collect();
    assert_eq!(walls, vec![3, 2]);
    let walls2: Vec<u64> = f.of_type("IfcWall").iter().map(|e| e.id).collect();
    assert_eq!(walls2, vec![3, 2]);
    assert!(f.of_type("IFCSLAB").is_empty());
}

#[test]
fn of_type_excludes_header_entities() {
    let f = parse(&doc(b"#1=A(0);"));
    assert!(f.of_type("FILE_SCHEMA").is_empty());
}

// ---------------------------------------------------------------------------
// inverse_refs
// ---------------------------------------------------------------------------

#[test]
fn inverse_refs_maps_targets_including_dangling() {
    let f = parse(&doc(b"#1=A(#2,#3);\n#4=B(#2);\n#5=C(#9);"));
    let m = f.inverse_refs();
    assert_eq!(m[&2], vec![1, 4]);
    assert_eq!(m[&3], vec![1]);
    assert_eq!(m[&9], vec![5]);
    assert_eq!(m.len(), 3);
    assert!(!m.contains_key(&1));
}

#[test]
fn inverse_refs_lists_each_referrer_once() {
    let f = parse(&doc(b"#6=D(#2,#2,(#2));"));
    assert_eq!(f.inverse_refs()[&2], vec![6]);
}

#[test]
fn inverse_refs_follows_iter_order_not_id_order() {
    let f = parse(&doc(b"#10=A(#1);\n#2=B(#1);\n#7=C(#1);"));
    assert_eq!(f.inverse_refs()[&1], vec![10, 2, 7]);
}

#[test]
fn inverse_refs_sees_complex_extra_parts_and_typed_refs() {
    let f = parse(&doc(b"#8=(A(#1)B(IFCX(#2)));"));
    let m = f.inverse_refs();
    assert_eq!(m[&1], vec![8]);
    assert_eq!(m[&2], vec![8]);
}

#[test]
fn inverse_refs_self_reference() {
    let f = parse(&doc(b"#7=A(#7);"));
    assert_eq!(f.inverse_refs()[&7], vec![7]);
}

#[test]
fn inverse_refs_empty_without_references() {
    let f = parse(&doc(b"#1=A(1,'x');"));
    assert!(f.inverse_refs().is_empty());
}

#[test]
fn inverse_refs_reflects_later_insertions_and_removals() {
    let mut f = parse(&doc(b"#1=A(#2);"));
    f.add("B", vec![Value::Ref(2)]);
    assert_eq!(f.inverse_refs()[&2], vec![1, 2]);
    f.remove(1);
    assert_eq!(f.inverse_refs()[&2], vec![2]);
}

// ---------------------------------------------------------------------------
// PartialEq
// ---------------------------------------------------------------------------

#[test]
fn equality_built_file_equals_its_reparsed_text() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCPERSON", vec![st("Doe"), Value::Real(1.0)]);
    assert_eq!(parse(f.to_step_string().as_bytes()), f);
}

#[test]
fn equality_different_schema_not_equal() {
    assert_ne!(StepFile::new("IFC4"), StepFile::new("IFC2X3"));
}

#[test]
fn equality_entity_order_matters() {
    let a = parse(&doc(b"#1=A(0);\n#2=B(0);"));
    let b = parse(&doc(b"#2=B(0);\n#1=A(0);"));
    assert_ne!(a, b);
}

#[test]
fn equality_detects_argument_change() {
    let a = parse(&doc(b"#1=A(1);"));
    let b = parse(&doc(b"#1=A(2);"));
    assert_ne!(a, b);
}

#[test]
fn equality_detects_header_change() {
    let a = parse(&doc(b"#1=A(1);"));
    let text = String::from_utf8(doc(b"#1=A(1);"))
        .unwrap()
        .replacen("'2;1'", "'2;2'", 1);
    let b = parse(text.as_bytes());
    assert_ne!(a, b);
}

// ---------------------------------------------------------------------------
// Large inputs
// ---------------------------------------------------------------------------

#[test]
fn parse_fifty_thousand_instances() {
    let mut body = String::new();
    for i in 1..=50_000u64 {
        body.push_str(&format!("#{i}=IFCX({i},'name {i}',$);\n"));
    }
    let f = parse(&doc(body.as_bytes()));
    assert_eq!(f.len(), 50_000);
    assert_eq!(f.get(50_000).expect("last").args[0], Value::Integer(50_000));
    assert_eq!(f.max_id(), 50_000);
}

#[test]
fn parse_very_long_string_literal() {
    let n = 200_000;
    let mut data = b"#1=X('".to_vec();
    data.extend(std::iter::repeat_n(b'A', n));
    data.extend_from_slice(b"');");
    let f = parse(&doc(&data));
    assert_eq!(f.get(1).expect("#1").str_at(0).map(|s| s.len()), Some(n));
}

#[test]
fn parse_very_wide_list() {
    let mut data = b"#1=X((".to_vec();
    for i in 0..100_000u32 {
        if i > 0 {
            data.push(b',');
        }
        data.extend_from_slice(i.to_string().as_bytes());
    }
    data.extend_from_slice(b"));");
    let f = parse(&doc(&data));
    let l = f.get(1).expect("#1").list_at(0).expect("list");
    assert_eq!(l.len(), 100_000);
    assert_eq!(l[99_999], Value::Integer(99_999));
}
