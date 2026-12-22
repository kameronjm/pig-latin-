//! Entity id range: ids are bounded by MAX_ENTITY_ID (i64::MAX), so id allocation never saturates.

use plumb_step::{Entity, StepError, StepFile, Value, MAX_ENTITY_ID};

fn wrap(data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn parse_err(data: &str) -> StepError {
    match StepFile::parse(wrap(data).as_bytes()) {
        Ok(_) => panic!("expected a parse error for {data:?}"),
        Err(e) => e,
    }
}

fn parse_msg_and_line(data: &str) -> (usize, String) {
    match parse_err(data) {
        StepError::Parse { line, msg } => (line, msg),
        other => panic!("expected Parse error, got {other:?}"),
    }
}

#[test]
fn max_entity_id_is_i64_max() {
    assert_eq!(MAX_ENTITY_ID, i64::MAX as u64);
    assert_eq!(MAX_ENTITY_ID, 9_223_372_036_854_775_807);
}

#[test]
fn largest_accepted_id_parses_and_is_kept() {
    let f = StepFile::parse(wrap("#9223372036854775807=FOO(1);").as_bytes()).unwrap();
    assert!(f.contains(MAX_ENTITY_ID));
    assert_eq!(f.max_id(), MAX_ENTITY_ID);
    assert_eq!(f.get(MAX_ENTITY_ID).unwrap().args, vec![Value::Integer(1)]);
}

#[test]
fn id_one_past_the_bound_is_a_parse_error_with_a_line() {
    let (line, msg) = parse_msg_and_line("#9223372036854775808=FOO(1);");
    assert_eq!(line, 7);
    assert_eq!(msg, "entity id too large");
}

#[test]
fn u64_max_id_is_a_parse_error_with_a_line() {
    let (line, msg) = parse_msg_and_line("#18446744073709551615=FOO(1);");
    assert_eq!(line, 7);
    assert_eq!(msg, "entity id too large");
}

#[test]
fn id_beyond_u64_is_a_parse_error() {
    let (line, msg) = parse_msg_and_line("#18446744073709551616=FOO(1);");
    assert_eq!(line, 7);
    assert_eq!(msg, "entity id too large");
}

#[test]
fn reference_above_the_bound_is_rejected() {
    let (line, msg) = parse_msg_and_line("#1=FOO(#9223372036854775808);");
    assert_eq!(line, 7);
    assert_eq!(msg, "entity id too large");
}

#[test]
fn reference_inside_a_list_above_the_bound_is_rejected() {
    let (_, msg) = parse_msg_and_line("#1=FOO((1,#18446744073709551615));");
    assert_eq!(msg, "entity id too large");
}

#[test]
fn reference_at_the_bound_is_accepted() {
    let f = StepFile::parse(wrap("#1=FOO(#9223372036854775807);").as_bytes()).unwrap();
    assert_eq!(f.get(1).unwrap().ref_at(0), Some(MAX_ENTITY_ID));
}

#[test]
fn insert_rejects_id_one_past_the_bound_and_leaves_file_unchanged() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(5, "FOO", vec![])).unwrap();
    let before = f.clone();
    let err = f
        .insert(Entity::new(MAX_ENTITY_ID + 1, "FOO", vec![]))
        .unwrap_err();
    assert!(matches!(err, StepError::Parse { line: 0, .. }), "{err:?}");
    assert_eq!(f, before);
    assert_eq!(f.len(), 1);
    assert_eq!(f.next_id(), before.next_id());
    assert!(!f.contains(MAX_ENTITY_ID + 1));
}

#[test]
fn insert_at_rejects_id_one_past_the_bound_and_leaves_file_unchanged() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(5, "FOO", vec![])).unwrap();
    f.insert(Entity::new(6, "BAR", vec![])).unwrap();
    let before = f.clone();
    for position in [0, 1, 2, 99] {
        let err = f
            .insert_at(position, Entity::new(MAX_ENTITY_ID + 1, "FOO", vec![]))
            .unwrap_err();
        assert!(matches!(err, StepError::Parse { line: 0, .. }), "{err:?}");
    }
    assert_eq!(f, before);
    assert_eq!(f.next_id(), before.next_id());
}

#[test]
fn insert_at_rejects_u64_max_and_leaves_empty_file_unchanged() {
    let mut f = StepFile::new("IFC4");
    let err = f
        .insert_at(0, Entity::new(u64::MAX, "FOO", vec![]))
        .unwrap_err();
    assert!(matches!(err, StepError::Parse { line: 0, .. }), "{err:?}");
    assert!(f.is_empty());
    assert_eq!(f.next_id(), 1);
}

#[test]
fn insert_accepts_the_bound_itself() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(MAX_ENTITY_ID, "FOO", vec![])).unwrap();
    assert!(f.contains(MAX_ENTITY_ID));
    assert_eq!(f.next_id(), MAX_ENTITY_ID + 1);
}

#[test]
fn add_after_bound_id_allocates_a_free_id_within_range() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(MAX_ENTITY_ID, "FOO", vec![])).unwrap();
    let id = f.add("BAR", vec![]);
    assert_ne!(id, MAX_ENTITY_ID);
    assert!((1..=MAX_ENTITY_ID).contains(&id));
    assert_eq!(f.get(id).unwrap().type_name, "BAR");
    assert_eq!(f.len(), 2);
    assert!(f.get(MAX_ENTITY_ID).is_some());
}

#[test]
fn add_after_bound_id_fills_the_lowest_free_id() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(MAX_ENTITY_ID, "FOO", vec![])).unwrap();
    f.insert(Entity::new(1, "FOO", vec![])).unwrap();
    f.insert(Entity::new(2, "FOO", vec![])).unwrap();
    let id = f.add("BAR", vec![]);
    assert_eq!(id, 3);
    assert_eq!(f.len(), 4);
}

#[test]
fn add_after_removing_bound_id_stays_in_range() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(MAX_ENTITY_ID, "FOO", vec![])).unwrap();
    f.remove(MAX_ENTITY_ID);
    let id = f.add("BAR", vec![]);
    assert!((1..=MAX_ENTITY_ID).contains(&id));
    assert_eq!(f.len(), 1);
}

#[test]
fn file_with_bound_id_round_trips_through_write_and_parse() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(
        MAX_ENTITY_ID,
        "FOO",
        vec![Value::Ref(MAX_ENTITY_ID)],
    ))
    .unwrap();
    let text = f.to_step_string();
    assert!(text.contains("#9223372036854775807=FOO(#9223372036854775807);"));
    let back = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(back, f);
}
