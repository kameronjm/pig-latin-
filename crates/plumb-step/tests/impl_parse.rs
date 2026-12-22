//! Parser tests: every Value variant, structure, comments, CRLF, escapes, errors.

use plumb_step::{Entity, StepError, StepFile, Value, MAX_ENTITY_ID};

fn wrap(data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn parse_data(data: &str) -> StepFile {
    StepFile::parse(wrap(data).as_bytes()).unwrap_or_else(|e| panic!("parse failed: {e}"))
}

fn first_args(data: &str) -> Vec<Value> {
    let f = parse_data(data);
    f.get(1).expect("entity #1").args.clone()
}

fn parse_err(text: &str) -> StepError {
    match StepFile::parse(text.as_bytes()) {
        Ok(_) => panic!("expected a parse error for {text:?}"),
        Err(e) => e,
    }
}

fn err_line(text: &str) -> usize {
    match parse_err(text) {
        StepError::Parse { line, .. } => line,
        other => panic!("expected Parse error, got {other:?}"),
    }
}

fn err_msg(text: &str) -> String {
    match parse_err(text) {
        StepError::Parse { msg, .. } => msg,
        other => panic!("expected Parse error, got {other:?}"),
    }
}

#[test]
fn null_and_derived() {
    assert_eq!(
        first_args("#1=FOO($,*);"),
        vec![Value::Null, Value::Derived]
    );
}

#[test]
fn integers_with_signs() {
    assert_eq!(
        first_args("#1=FOO(12,-3,+7,0,-0);"),
        vec![
            Value::Integer(12),
            Value::Integer(-3),
            Value::Integer(7),
            Value::Integer(0),
            Value::Integer(0)
        ]
    );
}

#[test]
fn integer_extremes() {
    assert_eq!(
        first_args("#1=FOO(9223372036854775807,-9223372036854775808);"),
        vec![Value::Integer(i64::MAX), Value::Integer(i64::MIN)]
    );
}

#[test]
fn integer_overflow_falls_back_to_real() {
    let args = first_args("#1=FOO(99999999999999999999);");
    assert_eq!(args, vec![Value::Real(1e20)]);
}

#[test]
fn real_forms() {
    assert_eq!(
        first_args("#1=FOO(1.,-0.5,.5,1.E-05,2.5e3,1E5,+2.,-.25);"),
        vec![
            Value::Real(1.0),
            Value::Real(-0.5),
            Value::Real(0.5),
            Value::Real(1e-5),
            Value::Real(2500.0),
            Value::Real(1e5),
            Value::Real(2.0),
            Value::Real(-0.25),
        ]
    );
}

#[test]
fn real_precision_is_exact() {
    let args = first_args("#1=FOO(0.1,3.141592653589793);");
    assert_eq!(args[0], Value::Real(0.1));
    assert_eq!(args[1], Value::Real(std::f64::consts::PI));
}

#[test]
fn integer_and_real_are_distinct() {
    assert_eq!(first_args("#1=FOO(1);"), vec![Value::Integer(1)]);
    assert_eq!(first_args("#1=FOO(1.);"), vec![Value::Real(1.0)]);
    assert_eq!(first_args("#1=FOO(1E0);"), vec![Value::Real(1.0)]);
}

#[test]
fn strings_plain_and_doubled_quotes() {
    assert_eq!(
        first_args("#1=FOO('','abc','it''s',' spaced ');"),
        vec![
            Value::String(String::new()),
            Value::String("abc".into()),
            Value::String("it's".into()),
            Value::String(" spaced ".into()),
        ]
    );
}

#[test]
fn string_with_backslash_is_literal_when_not_an_escape() {
    assert_eq!(
        first_args("#1=FOO('C:\\temp\\');"),
        vec![Value::String("C:\\temp\\".into())]
    );
}

#[test]
fn string_escape_sequences_are_decoded() {
    assert_eq!(
        first_args("#1=FOO('a\\\\b');"),
        vec![Value::String("a\\b".into())]
    );
    assert_eq!(
        first_args("#1=FOO('W\\X2\\00F6\\X0\\ll');"),
        vec![Value::String("W\u{f6}ll".into())]
    );
    assert_eq!(
        first_args("#1=FOO('\\X\\E9t\\X\\E9');"),
        vec![Value::String("\u{e9}t\u{e9}".into())]
    );
    assert_eq!(
        first_args("#1=FOO('\\S\\a');"),
        vec![Value::String("\u{e1}".into())]
    );
    assert_eq!(
        first_args("#1=FOO('\\PA\\abc');"),
        vec![Value::String("abc".into())]
    );
    assert_eq!(
        first_args("#1=FOO('\\X4\\0001F600\\X0\\');"),
        vec![Value::String("\u{1F600}".into())]
    );
}

#[test]
fn string_utf16_surrogates_are_combined() {
    assert_eq!(
        first_args("#1=FOO('\\X2\\D83DDE00\\X0\\');"),
        vec![Value::String("\u{1F600}".into())]
    );
}

#[test]
fn raw_utf8_inside_string_is_kept() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO('Gr\u{f6}\u{df}e \u{4e2d}');\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(
        f.get(1).unwrap().args,
        vec![Value::String("Gr\u{f6}\u{df}e \u{4e2d}".into())]
    );
}

#[test]
fn raw_latin1_bytes_inside_string_are_decoded() {
    let mut bytes = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO('Gr".to_vec();
    bytes.push(0xF6);
    bytes.extend_from_slice(b"e');\nENDSEC;\nEND-ISO-10303-21;\n");
    let f = StepFile::parse(&bytes).unwrap();
    assert_eq!(
        f.get(1).unwrap().args,
        vec![Value::String("Gr\u{f6}e".into())]
    );
}

#[test]
fn enumerations_are_uppercase_without_dots() {
    assert_eq!(
        first_args("#1=FOO(.ELEMENT.,.wall.,.T.,.F.);"),
        vec![
            Value::Enum("ELEMENT".into()),
            Value::Enum("WALL".into()),
            Value::Enum("T".into()),
            Value::Enum("F".into()),
        ]
    );
}

#[test]
fn references() {
    assert_eq!(
        first_args("#1=FOO(#12,#7);"),
        vec![Value::Ref(12), Value::Ref(7)]
    );
}

#[test]
fn binary_is_text_between_quotes() {
    assert_eq!(
        first_args("#1=FOO(\"0FF\",\"\");"),
        vec![Value::Binary("0FF".into()), Value::Binary(String::new())]
    );
}

#[test]
fn lists_empty_nested_and_mixed() {
    assert_eq!(
        first_args("#1=FOO((),(1,2),((#3)),(('a',$),*));"),
        vec![
            Value::List(vec![]),
            Value::List(vec![Value::Integer(1), Value::Integer(2)]),
            Value::List(vec![Value::List(vec![Value::Ref(3)])]),
            Value::List(vec![
                Value::List(vec![Value::String("a".into()), Value::Null]),
                Value::Derived
            ]),
        ]
    );
}

#[test]
fn empty_instance_parameter_list() {
    let f = parse_data("#1=FOO();");
    assert_eq!(f.get(1).unwrap().args, Vec::<Value>::new());
}

#[test]
fn typed_values_and_nesting() {
    assert_eq!(
        first_args("#1=FOO(IFCLABEL('x'),ifcreal(2.5),IFCOUNTMEASURE(IFCINTEGER(4)));"),
        vec![
            Value::Typed("IFCLABEL".into(), Box::new(Value::String("x".into()))),
            Value::Typed("IFCREAL".into(), Box::new(Value::Real(2.5))),
            Value::Typed(
                "IFCOUNTMEASURE".into(),
                Box::new(Value::Typed(
                    "IFCINTEGER".into(),
                    Box::new(Value::Integer(4))
                )),
            ),
        ]
    );
}

#[test]
fn typed_wrapping_list() {
    assert_eq!(
        first_args("#1=FOO(IFCLENGTHMEASURE((1.,2.)));"),
        vec![Value::Typed(
            "IFCLENGTHMEASURE".into(),
            Box::new(Value::List(vec![Value::Real(1.0), Value::Real(2.0)]))
        )]
    );
}

#[test]
fn complex_instance_parts() {
    let f = parse_data("#2=(A(1)B(2,'x')C());");
    let e = f.get(2).expect("entity #2");
    assert_eq!(e.id, 2);
    assert_eq!(e.type_name, "A");
    assert_eq!(e.args, vec![Value::Integer(1)]);
    assert_eq!(e.extra_parts.len(), 2);
    assert_eq!(
        e.extra_parts[0],
        (
            "B".to_string(),
            vec![Value::Integer(2), Value::String("x".into())]
        )
    );
    assert_eq!(e.extra_parts[1], ("C".to_string(), vec![]));
}

#[test]
fn complex_instance_with_spaces_and_comments() {
    let f = parse_data("#2 = ( A ( 1 ) /* sep */ B ( 2 ) ) ;");
    let e = f.get(2).unwrap();
    assert_eq!(e.type_name, "A");
    assert_eq!(
        e.extra_parts,
        vec![("B".to_string(), vec![Value::Integer(2)])]
    );
}

#[test]
fn type_names_are_uppercased() {
    let f = parse_data("#5=ifcWall('a');");
    assert_eq!(f.get(5).unwrap().type_name, "IFCWALL");
}

#[test]
fn whitespace_and_comments_everywhere() {
    let data = "/* lead */ #1 /*x*/ = /*y*/ IFCFOO /* a */ ( /* b */ 1 /* c */ , \n\t 2 /* d */ ) /* e */ ; /* end */";
    let f = parse_data(data);
    assert_eq!(
        f.get(1).unwrap().args,
        vec![Value::Integer(1), Value::Integer(2)]
    );
}

#[test]
fn comment_with_stars_and_slashes_inside() {
    let f = parse_data("/* a * b / c ** / d */ #1=FOO(1); /***/ #2=FOO(2);");
    assert_eq!(f.len(), 2);
}

#[test]
fn crlf_line_endings() {
    let text = "ISO-10303-21;\r\nHEADER;\r\nFILE_SCHEMA(('IFC2X3'));\r\nENDSEC;\r\nDATA;\r\n#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\r\n#2=(A(1)B(2));\r\nENDSEC;\r\nEND-ISO-10303-21;\r\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.len(), 2);
    assert_eq!(f.schema().as_deref(), Some("IFC2X3"));
    assert_eq!(f.get(1).unwrap().str_at(2), Some("Doe"));
}

#[test]
fn keywords_are_case_insensitive() {
    let text = "iso-10303-21;\nheader;\nfile_schema(('ifc4'));\nendsec;\ndata;\n#1=FOO(1);\nendsec;\nend-iso-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
}

#[test]
fn text_after_end_is_ignored() {
    let text = format!(
        "{}\nthis is junk ### that is never parsed",
        wrap("#1=FOO(1);").trim_end()
    );
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.len(), 1);
}

#[test]
fn header_entities_and_schema() {
    let f = StepFile::parse(wrap("").as_bytes()).unwrap();
    assert_eq!(f.header().len(), 2);
    assert_eq!(f.header()[0].type_name, "FILE_DESCRIPTION");
    assert_eq!(f.header()[0].id, 0);
    assert_eq!(f.header()[1].type_name, "FILE_SCHEMA");
    assert_eq!(f.schema().as_deref(), Some("IFC4"));
}

#[test]
fn header_with_file_name_entity() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [CoordinationView]'),'2;1');\nFILE_NAME('model.ifc','2026-01-01T00:00:00',('Author'),('Org'),'App','v1','');\nFILE_SCHEMA(('IFC2X3'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.header().len(), 3);
    assert_eq!(f.header()[1].str_at(0), Some("model.ifc"));
    assert_eq!(
        f.header()[1].list_at(2).unwrap()[0].as_str(),
        Some("Author")
    );
    assert_eq!(f.schema().as_deref(), Some("IFC2X3"));
    assert!(f.is_empty());
}

#[test]
fn multiple_data_sections_merge_in_order() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO(1);\nENDSEC;\nDATA;\n#2=FOO(2);\n#3=FOO(3);\nENDSEC;\nEND-ISO-10303-21;\n";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
}

#[test]
fn empty_data_section_is_valid() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;";
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert!(f.is_empty());
    assert_eq!(f.schema(), None);
}

#[test]
fn byte_order_mark_is_skipped() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(wrap("#1=FOO(1);").as_bytes());
    assert_eq!(StepFile::parse(&bytes).unwrap().len(), 1);
}

#[test]
fn file_order_is_kept() {
    let f = parse_data("#30=FOO(); #4=FOO(); #17=FOO();");
    let ids: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![30, 4, 17]);
    assert_eq!(f.max_id(), 30);
    assert_eq!(f.next_id(), 31);
}

#[test]
fn long_line_parses() {
    let mut args = String::new();
    for i in 0..20000 {
        if i > 0 {
            args.push(',');
        }
        args.push_str(&format!("#{}", i + 1));
    }
    let f = parse_data(&format!("#1=IFCLIST({args});"));
    let e = f.get(1).unwrap();
    assert_eq!(e.args.len(), 20000);
    assert_eq!(e.refs().len(), 20000);
    assert_eq!(e.ref_at(19999), Some(20000));
}

#[test]
fn ifc_wall_example_line() {
    let f = parse_data(
        "#13=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#2,'W\\X2\\00F6\\X0\\ll',$,$,#10,#20,'tag');",
    );
    let wall: &Entity = f.get(13).unwrap();
    assert!(wall.is("ifcwall"));
    assert_eq!(wall.str_at(0), Some("2O2Fr$t4X7Zf8NOew3FLOH"));
    assert_eq!(wall.ref_at(1), Some(2));
    assert_eq!(wall.str_at(2), Some("W\u{f6}ll"));
    assert!(wall.arg(3).unwrap().is_null());
    assert_eq!(wall.ref_at(5), Some(10));
    assert_eq!(wall.str_at(7), Some("tag"));
}

// ---- errors and line numbers ----

#[test]
fn unterminated_string_reports_instance_line() {
    // Header block is 6 lines; #1 is on line 7 and the broken #2 on line 8.
    let text = wrap("#1=FOO(1);\n#2=FOO('abc);\n#3=FOO(3);");
    assert_eq!(err_line(&text), 8);
    assert!(err_msg(&text).contains("unterminated string"));
}

#[test]
fn error_line_points_at_instance_start_not_at_the_bad_token() {
    // Instance #2 starts on line 2 of the data block and spans three lines.
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO(1);\n#2=FOO(\n1,\n2\n3);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert_eq!(err_line(text), 6);
}

#[test]
fn missing_semicolon_is_an_error_with_line() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO(1)\n#2=FOO(2);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert_eq!(err_line(text), 5);
}

#[test]
fn duplicate_id_is_an_error() {
    let text = wrap("#1=FOO(1);\n#1=FOO(2);");
    match parse_err(&text) {
        StepError::DuplicateId(1) => {}
        other => panic!("expected DuplicateId(1), got {other:?}"),
    }
}

#[test]
fn id_zero_and_non_numeric_ids_are_errors() {
    assert!(matches!(
        parse_err(&wrap("#0=FOO(1);")),
        StepError::Parse { .. }
    ));
    assert!(matches!(
        parse_err(&wrap("#abc=FOO(1);")),
        StepError::Parse { .. }
    ));
    assert!(matches!(
        parse_err(&wrap("#=FOO(1);")),
        StepError::Parse { .. }
    ));
    assert!(matches!(
        parse_err(&wrap("#-1=FOO(1);")),
        StepError::Parse { .. }
    ));
}

#[test]
fn id_too_large_is_an_error() {
    assert!(matches!(
        parse_err(&wrap("#18446744073709551616=FOO(1);")),
        StepError::Parse { .. }
    ));
}

#[test]
fn largest_entity_id_is_accepted() {
    let f = parse_data("#9223372036854775807=FOO(1);");
    assert!(f.contains(MAX_ENTITY_ID));
    assert_eq!(f.max_id(), MAX_ENTITY_ID);
}

#[test]
fn entity_id_beyond_max_is_a_parse_error() {
    for id in [
        "9223372036854775808",
        "18446744073709551615",
        "18446744073709551616",
    ] {
        let text = wrap(&format!("#{id}=FOO(1);"));
        assert!(matches!(parse_err(&text), StepError::Parse { .. }), "#{id}");
    }
}

#[test]
fn reference_to_zero_is_an_error() {
    assert!(matches!(
        parse_err(&wrap("#1=FOO(#0);")),
        StepError::Parse { .. }
    ));
}

#[test]
fn missing_data_section_is_an_error() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(err_msg(text).contains("DATA"));
}

#[test]
fn missing_end_marker_is_an_error() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO(1);\nENDSEC;\n";
    assert!(matches!(parse_err(text), StepError::Parse { .. }));
}

#[test]
fn missing_iso_header_is_an_error() {
    let text = "HEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(parse_err(text), StepError::Parse { .. }));
}

#[test]
fn missing_endsec_is_an_error() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO(1);\n";
    assert!(matches!(parse_err(text), StepError::Parse { .. }));
}

#[test]
fn unexpected_token_in_data_is_an_error() {
    let text = wrap("#1=FOO(1);\nGARBAGE;");
    assert_eq!(err_line(&text), 8);
}

#[test]
fn unterminated_comment_is_an_error() {
    assert!(matches!(
        parse_err(&wrap("#1=FOO(1); /* never closed")),
        StepError::Parse { .. }
    ));
}

#[test]
fn unterminated_binary_is_an_error() {
    assert!(matches!(
        parse_err(&wrap("#1=FOO(\"0FF);")),
        StepError::Parse { .. }
    ));
}

#[test]
fn bad_parameter_characters_are_errors() {
    for body in [
        "#1=FOO(@);",
        "#1=FOO(1,);",
        "#1=FOO(,1);",
        "#1=FOO(1 2);",
        "#1=FOO(.abc);",
        "#1=FOO(1e);",
        "#1=FOO(-);",
        "#1=FOO(IFCX);",
        "#1=FOO(IFCX(1,2));",
        "#1=FOO(IFCX());",
        "#1=();",
        "#1=3;",
    ] {
        assert!(
            matches!(parse_err(&wrap(body)), StepError::Parse { .. }),
            "body {body}"
        );
    }
}

#[test]
fn truncated_files_never_panic() {
    let full = wrap("#1=IFCWALL('abc',#2,'x\\X2\\00F6\\X0\\',$,*,.T.,(1.,2.),\"0F\",IFCLABEL('y'));\n#2=(A(1)B());");
    for n in 0..full.len() {
        let _ = StepFile::parse(&full.as_bytes()[..n]);
    }
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    let depth = 100_000;
    let mut body = String::from("#1=FOO(");
    body.push_str(&"(".repeat(depth));
    body.push_str(&")".repeat(depth));
    body.push_str(");");
    assert!(matches!(parse_err(&wrap(&body)), StepError::Parse { .. }));
}

#[test]
fn moderate_nesting_parses() {
    let depth = 100;
    let mut body = String::from("#1=FOO(");
    body.push_str(&"(".repeat(depth));
    body.push('1');
    body.push_str(&")".repeat(depth));
    body.push_str(");");
    assert!(StepFile::parse(wrap(&body).as_bytes()).is_ok());
}

#[test]
fn garbage_bytes_never_panic() {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..2000 {
        let mut bytes = wrap("#1=FOO(1);").into_bytes();
        for _ in 0..5 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = (state as usize) % bytes.len();
            bytes[at] = (state >> 32) as u8;
        }
        let _ = StepFile::parse(&bytes);
    }
}

#[test]
fn parse_error_display_contains_line() {
    let text = wrap("#1=FOO('abc);");
    let shown = parse_err(&text).to_string();
    assert!(shown.starts_with("line "), "{shown}");
}
