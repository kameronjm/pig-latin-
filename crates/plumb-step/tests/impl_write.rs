//! Writer and round-trip tests, including seeded pseudo-random real and string checks.

use plumb_step::{decode_string, encode_string, format_real, Entity, StepFile, Value};

/// Small xorshift64 generator; the seed is fixed so failures reproduce.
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
}

fn real_args(file: &StepFile, id: u64) -> Vec<Value> {
    file.get(id).expect("entity").args.clone()
}

#[test]
fn exact_output_of_a_small_file() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "IFCPERSON",
        vec![
            Value::Null,
            Value::Null,
            Value::String("Doe".into()),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
        ],
    ))
    .unwrap();
    f.insert(Entity::new(2, "IFCX", vec![])).unwrap();
    let expected = "ISO-10303-21;\n\
HEADER;\n\
FILE_DESCRIPTION((''),'2;1');\n\
FILE_NAME('','',(''),(''),'','','');\n\
FILE_SCHEMA(('IFC4'));\n\
ENDSEC;\n\
DATA;\n\
#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n\
#2=IFCX();\n\
ENDSEC;\n\
END-ISO-10303-21;\n";
    assert_eq!(f.to_step_string(), expected);
}

#[test]
fn every_value_variant_is_written_in_step_syntax() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "FOO",
        vec![
            Value::Null,
            Value::Derived,
            Value::Integer(-3),
            Value::Real(1.0),
            Value::Real(0.1),
            Value::Real(1e-5),
            Value::String("it's".into()),
            Value::Enum("T".into()),
            Value::Ref(12),
            Value::Binary("0FF".into()),
            Value::List(vec![Value::Integer(1), Value::List(vec![])]),
            Value::Typed("IFCLABEL".into(), Box::new(Value::String("x".into()))),
        ],
    ))
    .unwrap();
    let text = f.to_step_string();
    assert!(
        text.contains(
            "#1=FOO($,*,-3,1.,0.1,1.E-5,'it''s',.T.,#12,\"0FF\",(1,()),IFCLABEL('x'));\n"
        ),
        "{text}"
    );
}

#[test]
fn complex_instances_are_written_with_parenthesised_parts() {
    let mut f = StepFile::new("IFC4");
    let mut e = Entity::new(2, "A", vec![Value::Integer(1)]);
    e.extra_parts
        .push(("B".into(), vec![Value::Integer(2), Value::Ref(3)]));
    e.extra_parts.push(("C".into(), vec![]));
    f.insert(e).unwrap();
    f.insert(Entity::new(3, "D", vec![])).unwrap();
    assert!(f.to_step_string().contains("#2=(A(1)B(2,#3)C());\n"));
}

#[test]
fn write_to_bytes_matches_to_step_string() {
    let mut f = StepFile::new("IFC4");
    for i in 0..5000 {
        f.add(
            "IFCCARTESIANPOINT",
            vec![Value::List(vec![
                Value::Real(i as f64 * 0.5),
                Value::Real(-1.25),
                Value::Real(3.0),
            ])],
        );
    }
    let mut buf: Vec<u8> = Vec::new();
    f.write_to(&mut buf).unwrap();
    assert_eq!(buf, f.to_step_string().into_bytes());
}

#[test]
fn write_to_reports_writer_errors() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let f = StepFile::new("IFC4");
    assert!(f.write_to(&mut Broken).is_err());
}

#[test]
fn nan_and_infinity_are_written_as_zero_real() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "FOO",
        vec![
            Value::Real(f64::NAN),
            Value::Real(f64::INFINITY),
            Value::Real(f64::NEG_INFINITY),
        ],
    ))
    .unwrap();
    assert!(f.to_step_string().contains("#1=FOO(0.,0.,0.);"));
}

#[test]
fn negative_zero_and_large_integers_round_trip() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "FOO",
        vec![
            Value::Real(-0.0),
            Value::Integer(i64::MIN),
            Value::Integer(i64::MAX),
            Value::Real(1e300),
            Value::Real(f64::MIN_POSITIVE),
        ],
    ))
    .unwrap();
    let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
    let args = real_args(&g, 1);
    match args[0] {
        Value::Real(x) => assert_eq!(x.to_bits(), (-0.0f64).to_bits()),
        ref other => panic!("{other:?}"),
    }
    assert_eq!(args[1], Value::Integer(i64::MIN));
    assert_eq!(args[2], Value::Integer(i64::MAX));
    assert_eq!(args[3], Value::Real(1e300));
    assert_eq!(args[4], Value::Real(f64::MIN_POSITIVE));
}

#[test]
fn format_real_examples_from_the_contract() {
    assert_eq!(format_real(1.0), "1.");
    assert_eq!(format_real(0.0), "0.");
    assert_eq!(format_real(-0.0), "-0.");
    assert_eq!(format_real(123456789.0), "123456789.");
    assert_eq!(format_real(0.1), "0.1");
    assert_eq!(format_real(-2.5), "-2.5");
    assert_eq!(format_real(1e-5), "1.E-5");
    assert_eq!(format_real(1e21), "1.E21");
    assert_eq!(format_real(1.5e-7), "1.5E-7");
}

#[test]
fn format_real_round_trips_many_random_finite_values() {
    let mut rng = XorShift(0x2545_F491_4F6C_DD1D);
    let mut values = Vec::new();
    while values.len() < 50_000 {
        let x = f64::from_bits(rng.next_u64());
        if x.is_finite() {
            values.push(x);
        }
    }
    // Also random values in a "realistic" magnitude range.
    for _ in 0..20_000 {
        let unit = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        values.push((unit - 0.5) * 1e6);
    }
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        1,
        "REALS",
        values.iter().map(|&x| Value::Real(x)).collect(),
    ))
    .unwrap();
    let text = f.to_step_string();
    let g = StepFile::parse(text.as_bytes()).unwrap();
    let args = real_args(&g, 1);
    assert_eq!(args.len(), values.len());
    for (x, v) in values.iter().zip(args.iter()) {
        match v {
            Value::Real(y) => assert_eq!(
                x.to_bits(),
                y.to_bits(),
                "value {x:e} wrote as {}",
                format_real(*x)
            ),
            other => panic!("expected Real for {x:e}, got {other:?}"),
        }
    }
}

#[test]
fn format_real_single_values_round_trip_through_parse() {
    let mut rng = XorShift(0xDEAD_BEEF_CAFE_F00D);
    for _ in 0..2000 {
        let x = f64::from_bits(rng.next_u64());
        if !x.is_finite() {
            continue;
        }
        let s = format_real(x);
        let text = format!(
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=FOO({s});\nENDSEC;\nEND-ISO-10303-21;\n"
        );
        let f = StepFile::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{s}: {e}"));
        match real_args(&f, 1)[0] {
            Value::Real(y) => assert_eq!(x.to_bits(), y.to_bits(), "{s}"),
            ref other => panic!("{s} parsed as {other:?}"),
        }
    }
}

#[test]
fn format_real_always_contains_a_point_or_exponent_and_stays_real() {
    let mut rng = XorShift(7);
    for _ in 0..5000 {
        let x = f64::from_bits(rng.next_u64());
        if !x.is_finite() {
            continue;
        }
        let s = format_real(x);
        assert!(s.contains('.'), "{s}");
        assert!(!s.contains('e'), "{s}");
    }
}

#[test]
fn encode_string_round_trips_random_unicode() {
    let mut rng = XorShift(0x0123_4567_89AB_CDEF);
    for _ in 0..3000 {
        let len = (rng.next_u64() % 12) as usize;
        let mut s = String::new();
        for _ in 0..len {
            // Mix ASCII, quotes, backslashes, controls and scalar values across the Unicode range.
            let pick = rng.next_u64() % 6;
            let code = match pick {
                0 => rng.next_u64() % 0x80,
                1 => 0x20 + rng.next_u64() % 0x5F,
                2 => rng.next_u64() % 0x800,
                3 => rng.next_u64() % 0x10000,
                _ => rng.next_u64() % 0x110000,
            } as u32;
            if let Some(c) = char::from_u32(code) {
                s.push(c);
            }
        }
        let literal = encode_string(&s);
        assert!(literal.starts_with('\'') && literal.ends_with('\''));
        let body = &literal[1..literal.len() - 1];
        assert_eq!(decode_string(body), s, "literal {literal}");
        // The literal must also survive a full file round trip.
        let mut f = StepFile::new("IFC4");
        f.insert(Entity::new(1, "STR", vec![Value::String(s.clone())]))
            .unwrap();
        let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
        assert_eq!(g.get(1).unwrap().str_at(0), Some(s.as_str()));
    }
}

#[test]
fn encode_string_uses_x2_and_x4_groups_for_non_ascii() {
    assert_eq!(
        encode_string("Gr\u{f6}\u{df}e"),
        "'Gr\\X2\\00F600DF\\X0\\e'"
    );
    assert_eq!(encode_string("a\tb"), "'a\\X2\\0009\\X0\\b'");
    // (v0.5.0) Above U+FFFF.
    assert_eq!(encode_string("\u{1F600}"), "'\\X4\\0001F600\\X0\\'");
    assert_eq!(encode_string("a\\b'c"), "'a\\\\b''c'");
}

#[test]
fn realistic_ifc_snippet_round_trips() {
    let text = concat!(
        "ISO-10303-21;\n",
        "HEADER;\n",
        "FILE_DESCRIPTION(('ViewDefinition [CoordinationView]'),'2;1');\n",
        "FILE_NAME('building.ifc','2026-01-01T00:00:00',('A'),('B'),'App','1','');\n",
        "FILE_SCHEMA(('IFC2X3'));\n",
        "ENDSEC;\n",
        "DATA;\n",
        "#1=IFCPERSON($,$,'Doe',$,$,$,$,$);\n",
        "#2=IFCCARTESIANPOINT((1.5,2.,3.E-2));\n",
        "#3=IFCLOCALPLACEMENT($,#4);\n",
        "#4=IFCAXIS2PLACEMENT3D(#2,$,$);\n",
        "#5=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#1,'W\\X2\\00F6\\X0\\ll',$,$,#3,#4,'tag');\n",
        "#6=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);\n",
        "#7=(IFCPROPERTYSET('x',$,$,$)IFCRELDEFINESBYPROPERTIES(#6,#5));\n",
        "#8=IFCLENGTHMEASURE(0.001);\n",
        "#9=IFCBOOLEAN(.T.);\n",
        "#10=IFCMEASUREWITHUNIT(IFCREAL(1.E-5),#11);\n",
        "#11=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n",
        "ENDSEC;\n",
        "END-ISO-10303-21;\n"
    );
    let f = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(f.len(), 11);
    assert_eq!(f.schema().as_deref(), Some("IFC2X3"));
    let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
    assert_eq!(f, g);
    let again = g.to_step_string();
    assert_eq!(again, f.to_step_string(), "writing is stable");
    let wall = g.get(5).unwrap();
    assert_eq!(wall.str_at(2), Some("W\u{f6}ll"));
    let complex = g.get(7).unwrap();
    assert_eq!(complex.type_name, "IFCPROPERTYSET");
    assert_eq!(complex.extra_parts[0].0, "IFCRELDEFINESBYPROPERTIES");
    let point = g.get(2).unwrap();
    assert_eq!(point.list_at(0).unwrap()[2].as_f64(), Some(0.03));
    assert_eq!(g.get(9).unwrap().args[0].as_bool(), Some(true));
}

#[test]
fn round_trip_of_every_construct_in_one_file() {
    let mut f = StepFile::new("IFC4X3");
    f.insert(Entity::new(
        1,
        "ALL",
        vec![
            Value::Null,
            Value::Derived,
            Value::Integer(0),
            Value::Real(-2.5e-3),
            Value::String("a'b\\c\u{e9}\u{1F600}".into()),
            Value::Enum("ELEMENT".into()),
            Value::Ref(2),
            Value::Binary("1F".into()),
            Value::List(vec![Value::List(vec![Value::Typed(
                "N".into(),
                Box::new(Value::Real(1.0)),
            )])]),
        ],
    ))
    .unwrap();
    let mut complex = Entity::new(2, "P", vec![Value::Ref(1)]);
    complex.extra_parts.push(("Q".into(), vec![]));
    f.insert(complex).unwrap();
    f.add("EMPTY", vec![]);
    let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
    assert_eq!(f, g);
}

#[test]
fn parse_of_written_file_preserves_header_entities() {
    let f = StepFile::new("IFC4");
    let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
    assert_eq!(f.header(), g.header());
    assert_eq!(g.schema().as_deref(), Some("IFC4"));
    assert!(g.is_empty());
}

#[test]
fn round_trip_after_removals_and_replacements() {
    let mut f = StepFile::new("IFC4");
    for i in 0..50 {
        f.add("ITEM", vec![Value::Integer(i)]);
    }
    for id in (1..=50).step_by(3) {
        f.remove(id);
    }
    f.replace(Entity::new(2, "CHANGED", vec![Value::Ref(4)]));
    let g = StepFile::parse(f.to_step_string().as_bytes()).unwrap();
    assert_eq!(f, g);
    assert_eq!(g.len(), f.len());
}

#[test]
fn written_file_has_one_instance_per_line_and_no_spaces() {
    let mut f = StepFile::new("IFC4");
    f.add("A", vec![Value::Integer(1), Value::Integer(2)]);
    f.add("B", vec![Value::List(vec![Value::Real(0.5)])]);
    let text = f.to_step_string();
    let data_lines: Vec<&str> = text
        .lines()
        .skip_while(|l| *l != "DATA;")
        .skip(1)
        .take_while(|l| *l != "ENDSEC;")
        .collect();
    assert_eq!(data_lines, vec!["#1=A(1,2);", "#2=B((0.5));"]);
    assert!(data_lines.iter().all(|l| !l.contains(' ')));
    assert!(text.ends_with("END-ISO-10303-21;\n"));
}

#[test]
fn write_then_read_from_disk_is_identical() {
    let mut f = StepFile::new("IFC4");
    f.add("IFCLABEL", vec![Value::String("\u{4e2d}\u{6587}".into())]);
    let path =
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("impl_write_roundtrip.ifc");
    f.write(&path).unwrap();
    let g = StepFile::read(&path).unwrap();
    assert_eq!(f, g);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), f.to_step_string());
}
