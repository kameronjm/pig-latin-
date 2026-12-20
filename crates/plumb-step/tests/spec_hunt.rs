//! Boss suite for the bug-hunt findings in plumb-step (contract v0.3.3/v0.3.4): entity ids are
//! `1..=MAX_ENTITY_ID`, and `add` never leaves that range.

use plumb_step::{Entity, StepError, StepFile, MAX_ENTITY_ID};

fn wrap(data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\n\
         END-ISO-10303-21;\n"
    )
}

#[test]
fn max_entity_id_is_i64_max() {
    assert_eq!(MAX_ENTITY_ID, i64::MAX as u64);
}

#[test]
fn parser_accepts_max_entity_id_and_rejects_anything_larger() {
    let f = StepFile::parse(wrap("#9223372036854775807=A(#9223372036854775807);").as_bytes())
        .expect("MAX_ENTITY_ID parses");
    assert_eq!(f.max_id(), MAX_ENTITY_ID);
    for data in [
        "#9223372036854775808=A();",
        "#18446744073709551615=A();",
        "#99999999999999999999999=A();",
        "#1=A(#9223372036854775808);",
    ] {
        assert!(
            matches!(
                StepFile::parse(wrap(data).as_bytes()),
                Err(StepError::Parse { .. })
            ),
            "{data}"
        );
    }
}

#[test]
fn insert_rejects_ids_beyond_the_range_with_a_line_0_parse_error() {
    let mut f = StepFile::new("IFC4");
    for id in [MAX_ENTITY_ID + 1, u64::MAX] {
        assert!(
            matches!(
                f.insert(Entity::new(id, "A", vec![])),
                Err(StepError::Parse { line: 0, .. })
            ),
            "#{id}"
        );
        assert!(
            matches!(
                f.insert_at(0, Entity::new(id, "A", vec![])),
                Err(StepError::Parse { line: 0, .. })
            ),
            "#{id}"
        );
    }
    assert!(f.is_empty());
}

#[test]
fn add_after_max_entity_id_takes_the_lowest_free_id_and_the_file_round_trips() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![])).unwrap();
    f.insert(Entity::new(MAX_ENTITY_ID, "B", vec![])).unwrap();
    assert_eq!(f.next_id(), MAX_ENTITY_ID + 1);
    assert_eq!(f.add("C", vec![]), 2);
    assert_eq!(f.add("D", vec![]), 3);
    let again = StepFile::parse(f.to_step_string().as_bytes()).expect("round trip");
    assert_eq!(again.len(), 4);
}
