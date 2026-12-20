//! API tests: StepFile storage semantics, id management, Entity and Value accessors.

use plumb_step::{Entity, StepError, StepFile, Value};

fn int(i: i64) -> Value {
    Value::Integer(i)
}

fn text(s: &str) -> Value {
    Value::String(s.to_string())
}

#[test]
fn new_file_has_standard_header() {
    let f = StepFile::new("ifc4");
    let h = f.header();
    assert_eq!(h.len(), 3);
    assert!(h.iter().all(|e| e.id == 0));
    assert_eq!(h[0].type_name, "FILE_DESCRIPTION");
    assert_eq!(h[0].args, vec![Value::List(vec![text("")]), text("2;1")]);
    assert_eq!(h[1].type_name, "FILE_NAME");
    assert_eq!(
        h[1].args,
        vec![
            text(""),
            text(""),
            Value::List(vec![text("")]),
            Value::List(vec![text("")]),
            text(""),
            text(""),
            text("")
        ]
    );
    assert_eq!(h[2].type_name, "FILE_SCHEMA");
    assert_eq!(h[2].args, vec![Value::List(vec![text("IFC4")])]);
}

#[test]
fn new_file_is_empty_with_schema() {
    let f = StepFile::new("IFC2X3");
    assert!(f.is_empty());
    assert_eq!(f.len(), 0);
    assert_eq!(f.schema().as_deref(), Some("IFC2X3"));
    assert_eq!(f.next_id(), 1);
    assert_eq!(f.max_id(), 0);
    assert!(f.iter().next().is_none());
}

#[test]
fn schema_is_uppercased_and_none_without_file_schema() {
    let f = StepFile::new("ifc4x3_add2");
    assert_eq!(f.schema().as_deref(), Some("IFC4X3_ADD2"));
    let g = StepFile::parse(b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n").unwrap();
    assert_eq!(g.schema(), None);
}

#[test]
fn add_assigns_sequential_ids_from_one() {
    let mut f = StepFile::new("IFC4");
    assert_eq!(f.add("IFCPERSON", vec![Value::Null]), 1);
    assert_eq!(f.add("IFCPERSON", vec![Value::Null]), 2);
    assert_eq!(f.len(), 2);
    assert_eq!(f.next_id(), 3);
    assert_eq!(f.get(2).unwrap().type_name, "IFCPERSON");
}

#[test]
fn add_uppercases_type_name() {
    let mut f = StepFile::new("IFC4");
    let id = f.add("ifcwall", vec![]);
    assert_eq!(f.get(id).unwrap().type_name, "IFCWALL");
}

#[test]
fn next_id_is_never_reused_after_removing_the_largest() {
    let mut f = StepFile::new("IFC4");
    f.add("A", vec![]);
    f.add("B", vec![]);
    f.add("C", vec![]);
    assert!(f.remove(3).is_some());
    assert_eq!(f.max_id(), 2);
    assert_eq!(f.next_id(), 4);
    assert_eq!(f.add("D", vec![]), 4);
}

#[test]
fn next_id_survives_removing_everything() {
    let mut f = StepFile::new("IFC4");
    f.add("A", vec![]);
    f.add("A", vec![]);
    f.remove(1);
    f.remove(2);
    assert!(f.is_empty());
    assert_eq!(f.max_id(), 0);
    assert_eq!(f.next_id(), 3);
    assert_eq!(f.add("A", vec![]), 3);
}

#[test]
fn next_id_follows_inserted_ids() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(100, "A", vec![])).unwrap();
    assert_eq!(f.next_id(), 101);
    assert_eq!(f.add("B", vec![]), 101);
    f.insert(Entity::new(5, "C", vec![])).unwrap();
    assert_eq!(f.next_id(), 102);
}

#[test]
fn insert_rejects_duplicates_and_zero() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(7, "A", vec![])).unwrap();
    match f.insert(Entity::new(7, "B", vec![])) {
        Err(StepError::DuplicateId(7)) => {}
        other => panic!("expected DuplicateId(7), got {other:?}"),
    }
    assert!(matches!(
        f.insert(Entity::new(0, "A", vec![])),
        Err(StepError::Parse { line: 0, .. })
    ));
    assert_eq!(f.len(), 1);
    assert_eq!(f.get(7).unwrap().type_name, "A");
}

#[test]
fn insert_keeps_insertion_order() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(9, "NINE", vec![])).unwrap();
    f.insert(Entity::new(2, "TWO", vec![])).unwrap();
    f.add("NEXT", vec![]);
    let names: Vec<&str> = f.iter().map(|e| e.type_name.as_str()).collect();
    assert_eq!(names, vec!["NINE", "TWO", "NEXT"]);
}

#[test]
fn get_contains_and_missing_ids() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(4, "A", vec![int(1)])).unwrap();
    assert!(f.contains(4));
    assert!(!f.contains(5));
    assert!(f.get(5).is_none());
    assert!(f.get(0).is_none());
    assert_eq!(f.get(4).unwrap().args, vec![int(1)]);
}

#[test]
fn get_mut_changes_arguments_in_place() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(4, "A", vec![int(1)])).unwrap();
    f.insert(Entity::new(5, "B", vec![])).unwrap();
    f.get_mut(4).unwrap().args.push(int(2));
    assert_eq!(f.get(4).unwrap().args, vec![int(1), int(2)]);
    assert!(f.get_mut(99).is_none());
    let order: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(order, vec![4, 5]);
}

#[test]
fn remove_returns_entity_and_hides_it() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![])).unwrap();
    f.insert(Entity::new(2, "B", vec![])).unwrap();
    f.insert(Entity::new(3, "C", vec![])).unwrap();
    let removed = f.remove(2).expect("entity 2");
    assert_eq!(removed.type_name, "B");
    assert!(f.remove(2).is_none());
    assert!(!f.contains(2));
    assert_eq!(f.len(), 2);
    let order: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(order, vec![1, 3]);
    assert!(f.get(2).is_none());
    assert!(f.of_type("B").is_empty());
}

#[test]
fn removed_id_can_be_inserted_again() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![])).unwrap();
    f.remove(1);
    f.insert(Entity::new(1, "AGAIN", vec![])).unwrap();
    assert_eq!(f.get(1).unwrap().type_name, "AGAIN");
    assert_eq!(f.len(), 1);
}

#[test]
fn replace_in_place_keeps_position_and_returns_old() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![int(1)])).unwrap();
    f.insert(Entity::new(2, "B", vec![])).unwrap();
    f.insert(Entity::new(3, "C", vec![])).unwrap();
    let old = f
        .replace(Entity::new(1, "A2", vec![int(9)]))
        .expect("old entity");
    assert_eq!(old.args, vec![int(1)]);
    assert_eq!(f.get(1).unwrap().type_name, "A2");
    let order: Vec<(u64, String)> = f.iter().map(|e| (e.id, e.type_name.clone())).collect();
    assert_eq!(
        order,
        vec![
            (1, "A2".to_string()),
            (2, "B".to_string()),
            (3, "C".to_string())
        ]
    );
    assert_eq!(f.len(), 3);
}

#[test]
fn replace_new_id_appends_and_returns_none() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![])).unwrap();
    assert!(f.replace(Entity::new(10, "Z", vec![])).is_none());
    assert_eq!(f.len(), 2);
    assert_eq!(f.next_id(), 11);
    let order: Vec<u64> = f.iter().map(|e| e.id).collect();
    assert_eq!(order, vec![1, 10]);
}

#[test]
fn replace_with_zero_id_is_ignored() {
    let mut f = StepFile::new("IFC4");
    assert!(f.replace(Entity::new(0, "Z", vec![])).is_none());
    assert!(f.is_empty());
    assert!(f.header().iter().all(|e| !e.is("Z")));
}

#[test]
fn of_type_is_case_insensitive_and_ordered() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(3, "IFCWALL", vec![])).unwrap();
    f.insert(Entity::new(1, "IfcSlab", vec![])).unwrap();
    f.insert(Entity::new(2, "ifcwall", vec![])).unwrap();
    let walls: Vec<u64> = f.of_type("IfcWall").iter().map(|e| e.id).collect();
    assert_eq!(walls, vec![3, 2]);
    assert_eq!(f.of_type("IFCSLAB").len(), 1);
    assert!(f.of_type("IFCDOOR").is_empty());
}

#[test]
fn of_type_does_not_include_header_entities() {
    let f = StepFile::new("IFC4");
    assert!(f.of_type("FILE_SCHEMA").is_empty());
}

#[test]
fn max_id_tracks_present_entities_only() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(4, "A", vec![])).unwrap();
    f.insert(Entity::new(12, "B", vec![])).unwrap();
    assert_eq!(f.max_id(), 12);
    f.remove(12);
    assert_eq!(f.max_id(), 4);
    assert_eq!(f.next_id(), 13);
}

#[test]
fn equality_compares_header_and_ordered_entities() {
    let mut a = StepFile::new("IFC4");
    a.insert(Entity::new(1, "A", vec![int(1)])).unwrap();
    a.insert(Entity::new(2, "B", vec![])).unwrap();
    let mut b = StepFile::new("IFC4");
    b.insert(Entity::new(1, "A", vec![int(1)])).unwrap();
    b.insert(Entity::new(2, "B", vec![])).unwrap();
    assert_eq!(a, b);

    let mut c = StepFile::new("IFC4");
    c.insert(Entity::new(2, "B", vec![])).unwrap();
    c.insert(Entity::new(1, "A", vec![int(1)])).unwrap();
    assert_ne!(a, c, "order matters");

    let d = StepFile::new("IFC2X3");
    assert_ne!(StepFile::new("IFC4"), d, "header matters");

    let mut e = a.clone();
    e.get_mut(1).unwrap().args.push(int(5));
    assert_ne!(a, e);
}

#[test]
fn equality_ignores_next_id() {
    let mut a = StepFile::new("IFC4");
    a.add("A", vec![]);
    a.remove(1);
    let b = StepFile::new("IFC4");
    assert_eq!(a, b);
    assert_ne!(a.next_id(), b.next_id());
}

#[test]
fn inverse_refs_maps_targets_to_referencing_entities() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "A", vec![Value::Ref(2), Value::Ref(3)]))
        .unwrap();
    f.insert(Entity::new(
        2,
        "B",
        vec![Value::List(vec![Value::Ref(3), Value::Ref(3)])],
    ))
    .unwrap();
    f.insert(Entity::new(
        3,
        "C",
        vec![Value::Typed("X".into(), Box::new(Value::Ref(1)))],
    ))
    .unwrap();
    f.insert(Entity::new(4, "D", vec![Value::Ref(99)])).unwrap();
    let inv = f.inverse_refs();
    assert_eq!(inv.get(&2), Some(&vec![1]));
    assert_eq!(
        inv.get(&3),
        Some(&vec![1, 2]),
        "each referencing id once, in iter order"
    );
    assert_eq!(inv.get(&1), Some(&vec![3]));
    assert_eq!(
        inv.get(&99),
        Some(&vec![4]),
        "dangling targets are included"
    );
    assert_eq!(inv.get(&4), None);
    assert_eq!(inv.len(), 4);
}

#[test]
fn inverse_refs_self_reference_and_extra_parts() {
    let mut f = StepFile::new("IFC4");
    let mut e = Entity::new(5, "A", vec![Value::Ref(5)]);
    e.extra_parts.push(("B".to_string(), vec![Value::Ref(6)]));
    f.insert(e).unwrap();
    f.insert(Entity::new(6, "C", vec![])).unwrap();
    let inv = f.inverse_refs();
    assert_eq!(inv.get(&5), Some(&vec![5]));
    assert_eq!(inv.get(&6), Some(&vec![5]));
}

#[test]
fn inverse_refs_of_empty_file() {
    assert!(StepFile::new("IFC4").inverse_refs().is_empty());
}

#[test]
fn entity_new_uppercases_and_has_no_extra_parts() {
    let e = Entity::new(3, "ifcWall", vec![int(1)]);
    assert_eq!(e.id, 3);
    assert_eq!(e.type_name, "IFCWALL");
    assert!(e.extra_parts.is_empty());
    assert!(e.is("IFCWALL"));
    assert!(e.is("ifcwall"));
    assert!(!e.is("IFCWAL"));
}

#[test]
fn entity_accessors() {
    let e = Entity::new(
        1,
        "IFCTEST",
        vec![
            Value::Ref(7),
            int(3),
            Value::Real(2.5),
            text("s"),
            Value::List(vec![int(1)]),
            Value::Null,
        ],
    );
    assert_eq!(e.arg(0), Some(&Value::Ref(7)));
    assert_eq!(e.arg(9), None);
    assert_eq!(e.ref_at(0), Some(7));
    assert_eq!(e.ref_at(1), None);
    assert_eq!(e.f64_at(1), Some(3.0));
    assert_eq!(e.f64_at(2), Some(2.5));
    assert_eq!(e.f64_at(3), None);
    assert_eq!(e.str_at(3), Some("s"));
    assert_eq!(e.str_at(0), None);
    assert_eq!(e.list_at(4), Some(&[int(1)][..]));
    assert_eq!(e.list_at(5), None);
    assert!(e.arg(5).unwrap().is_null());
    assert_eq!(e.ref_at(100), None);
}

#[test]
fn entity_refs_depth_first_in_order_with_duplicates() {
    let mut e = Entity::new(
        1,
        "A",
        vec![
            Value::Ref(3),
            Value::List(vec![
                Value::Ref(5),
                Value::List(vec![Value::Ref(7), Value::Ref(3)]),
            ]),
            Value::Typed("T".into(), Box::new(Value::Ref(9))),
            Value::Ref(3),
        ],
    );
    e.extra_parts
        .push(("B".into(), vec![Value::Ref(11), Value::Integer(4)]));
    assert_eq!(e.refs(), vec![3, 5, 7, 3, 9, 3, 11]);
}

#[test]
fn entity_refs_empty() {
    assert!(Entity::new(1, "A", vec![int(1), text("x")])
        .refs()
        .is_empty());
}

#[test]
fn value_accessors_basic() {
    assert_eq!(Value::Ref(4).as_ref_id(), Some(4));
    assert_eq!(Value::Integer(4).as_ref_id(), None);
    assert_eq!(Value::Real(1.5).as_f64(), Some(1.5));
    assert_eq!(Value::Integer(-2).as_f64(), Some(-2.0));
    assert_eq!(Value::Enum("X".into()).as_f64(), None);
    assert_eq!(Value::Real(1.5).as_i64(), None);
    assert_eq!(Value::Integer(-2).as_i64(), Some(-2));
    assert_eq!(text("a").as_str(), Some("a"));
    assert_eq!(Value::Enum("E".into()).as_enum(), Some("E"));
    assert_eq!(text("a").as_enum(), None);
    assert_eq!(Value::Enum("T".into()).as_bool(), Some(true));
    assert_eq!(Value::Enum("F".into()).as_bool(), Some(false));
    assert_eq!(Value::Enum("X".into()).as_bool(), None);
    assert_eq!(Value::List(vec![int(1)]).as_list(), Some(&[int(1)][..]));
    assert_eq!(int(1).as_list(), None);
    assert!(Value::Null.is_null());
    assert!(Value::Derived.is_null());
    assert!(!int(0).is_null());
    assert!(!Value::List(vec![]).is_null());
}

#[test]
fn value_accessors_look_through_typed() {
    let label = Value::Typed("IFCLABEL".into(), Box::new(text("x")));
    assert_eq!(label.as_str(), Some("x"));
    let length = Value::Typed("IFCLENGTHMEASURE".into(), Box::new(Value::Real(0.25)));
    assert_eq!(length.as_f64(), Some(0.25));
    let count = Value::Typed("IFCCOUNT".into(), Box::new(int(3)));
    assert_eq!(count.as_i64(), Some(3));
    assert_eq!(count.as_f64(), Some(3.0));
    let flag = Value::Typed("IFCBOOLEAN".into(), Box::new(Value::Enum("T".into())));
    assert_eq!(flag.as_bool(), Some(true));
    let nested = Value::Typed(
        "A".into(),
        Box::new(Value::Typed("B".into(), Box::new(Value::Enum("E".into())))),
    );
    assert_eq!(nested.as_enum(), Some("E"));
    let listed = Value::Typed("L".into(), Box::new(Value::List(vec![int(1)])));
    assert_eq!(
        listed.as_list(),
        None,
        "as_list does not look through Typed"
    );
    let refd = Value::Typed("R".into(), Box::new(Value::Ref(3)));
    assert_eq!(refd.as_ref_id(), None);
    assert!(!refd.is_null());
    assert_eq!(label.as_i64(), None);
}

#[test]
fn file_read_and_write_round_trip_through_disk() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join("impl_api_roundtrip.ifc");
    let mut f = StepFile::new("IFC4");
    f.add("IFCPERSON", vec![Value::Null, Value::Null, text("Doe")]);
    f.write(&path).unwrap();
    let g = StepFile::read(&path).unwrap();
    assert_eq!(f, g);
    assert_eq!(g.schema().as_deref(), Some("IFC4"));
}

#[test]
fn read_missing_file_is_io_error() {
    let path =
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("does_not_exist_impl.ifc");
    assert!(matches!(StepFile::read(&path), Err(StepError::Io(_))));
}

#[test]
fn read_invalid_file_is_parse_error() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join("impl_api_invalid.ifc");
    std::fs::write(&path, b"not a step file").unwrap();
    assert!(matches!(
        StepFile::read(&path),
        Err(StepError::Parse { .. })
    ));
}
