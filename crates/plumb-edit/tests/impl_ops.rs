//! Behaviour of each edit op against the contract, with expected values computed by hand.

mod common;

use common::{all_ids, model};
use plumb_edit::{Changeset, EditError, EditOp, Editor, PropertyValue};
use plumb_step::{EntityId, StepFile, Value};

fn one(ed: &mut Editor, op: EditOp) -> Result<Changeset, EditError> {
    ed.apply(&[op])
}

fn coords(file: &StepFile, point: EntityId) -> Vec<f64> {
    file.get(point)
        .and_then(|e| e.list_at(0))
        .expect("point has coordinates")
        .iter()
        .map(|v| v.as_f64().expect("numeric coordinate"))
        .collect()
}

/// `(set name, [(property name, NominalValue argument)])` of every property set related to `element`.
fn element_sets(file: &StepFile, element: EntityId) -> Vec<(String, Vec<(String, Value)>)> {
    let mut out = Vec::new();
    for rel in file.iter().filter(|e| e.is("IFCRELDEFINESBYPROPERTIES")) {
        let related = rel.list_at(4).unwrap_or(&[]);
        if !related.iter().any(|v| v.as_ref_id() == Some(element)) {
            continue;
        }
        let Some(set) = rel.ref_at(5).and_then(|id| file.get(id)) else {
            continue;
        };
        let props = set
            .list_at(4)
            .unwrap_or(&[])
            .iter()
            .filter_map(|p| file.get(p.as_ref_id()?))
            .map(|p| {
                (
                    p.str_at(0).unwrap_or("").to_string(),
                    p.arg(2).cloned().unwrap_or(Value::Null),
                )
            })
            .collect();
        out.push((set.str_at(2).unwrap_or("").to_string(), props));
    }
    out
}

/// The NominalValue of property `name` in set `pset` of `element`, if any.
fn nominal(file: &StepFile, element: EntityId, pset: &str, name: &str) -> Option<Value> {
    element_sets(file, element)
        .into_iter()
        .filter(|(set, _)| set == pset)
        .flat_map(|(_, props)| props)
        .find(|(prop, _)| prop == name)
        .map(|(_, value)| value)
}

fn set_names(file: &StepFile, element: EntityId) -> Vec<String> {
    element_sets(file, element)
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

#[test]
fn set_name_description_object_type_and_tag_write_their_arguments() {
    let mut ed = Editor::new(model());
    let cs = one(
        &mut ed,
        EditOp::SetName {
            id: 10,
            value: Some("Renamed".into()),
        },
    )
    .unwrap();
    assert_eq!(ed.file().get(10).unwrap().str_at(2), Some("Renamed"));
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![10],
            removed: vec![]
        }
    );

    one(
        &mut ed,
        EditOp::SetDescription {
            id: 10,
            value: Some("Desc".into()),
        },
    )
    .unwrap();
    one(
        &mut ed,
        EditOp::SetObjectType {
            id: 10,
            value: Some("Type".into()),
        },
    )
    .unwrap();
    one(
        &mut ed,
        EditOp::SetTag {
            id: 10,
            value: Some("T-1".into()),
        },
    )
    .unwrap();
    let wall = ed.file().get(10).unwrap();
    assert_eq!(wall.args[3], Value::String("Desc".into()));
    assert_eq!(wall.args[4], Value::String("Type".into()));
    assert_eq!(wall.args[7], Value::String("T-1".into()));

    one(
        &mut ed,
        EditOp::SetName {
            id: 10,
            value: None,
        },
    )
    .unwrap();
    assert!(ed.file().get(10).unwrap().args[2].is_null());
}

#[test]
fn text_ops_reject_bad_targets() {
    let mut ed = Editor::new(model());
    let name = |id| EditOp::SetName {
        id,
        value: Some("x".into()),
    };
    assert!(matches!(
        one(&mut ed, name(999)),
        Err(EditError::NotFound(999))
    ));
    assert!(matches!(
        one(&mut ed, name(1)),
        Err(EditError::NotRooted(1))
    ));
    assert!(matches!(
        one(&mut ed, name(20)),
        Err(EditError::NotRooted(20))
    ));
    // IFCTHING has only three arguments: argument 4 (ObjectType) does not exist.
    let short = EditOp::SetObjectType {
        id: 80,
        value: Some("x".into()),
    };
    assert!(matches!(one(&mut ed, short), Err(EditError::Invalid(_))));
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn move_shared_placement_is_copied_and_shared_parts_are_untouched() {
    let before = model();
    let mut ed = Editor::new(model());
    let next = ed.file().next_id();
    let cs = one(
        &mut ed,
        EditOp::Move {
            id: 10,
            delta: [1.0, 2.0, 3.0],
        },
    )
    .unwrap();
    let file = ed.file();

    // Product 10 now has its own placement; the placement shared by 11 and the storey is unchanged.
    let own = file.get(10).unwrap().ref_at(5).unwrap();
    assert_eq!(own, next);
    assert_eq!(file.get(11).unwrap().ref_at(5), Some(3));
    assert_eq!(file.get(60).unwrap().ref_at(5), Some(3));
    assert_eq!(file.get(3), before.get(3));
    assert_eq!(file.get(2), before.get(2));
    assert_eq!(file.get(1), before.get(1));

    // The copy points at a new axis placement, whose location is a new point: old + delta.
    assert_eq!(file.get(own).unwrap().arg(0), Some(&Value::Null));
    let axis = file.get(own).unwrap().ref_at(1).unwrap();
    assert_eq!(axis, next + 2);
    let point = file.get(axis).unwrap().ref_at(0).unwrap();
    assert_eq!(point, next + 1);
    assert_eq!(coords(file, point), vec![1.0, 2.0, 3.0]);
    assert!(file.get(axis).unwrap().is("IFCAXIS2PLACEMENT3D"));

    assert_eq!(
        cs,
        Changeset {
            added: vec![next, next + 1, next + 2],
            modified: vec![10],
            removed: vec![]
        }
    );
}

#[test]
fn move_unshared_placement_is_rewritten_in_place_and_children_follow() {
    let before = model();
    let mut ed = Editor::new(model());
    let next = ed.file().next_id();
    let cs = one(
        &mut ed,
        EditOp::Move {
            id: 12,
            delta: [1.5, -2.0, 0.25],
        },
    )
    .unwrap();
    let file = ed.file();
    // Product 12 keeps placement 6; placement 6 now uses a new axis whose point is old + delta.
    assert_eq!(file.get(12).unwrap().ref_at(5), Some(6));
    assert_eq!(file.get(6).unwrap().ref_at(1), Some(next + 1));
    let point = file.get(next + 1).unwrap().ref_at(0).unwrap();
    assert_eq!(point, next);
    assert_eq!(coords(file, next), vec![1001.5, 1998.0, 0.25]);
    // Shared points are not mutated.
    assert_eq!(file.get(4), before.get(4));
    assert_eq!(file.get(5), before.get(5));
    // Placement 91 is relative to 6, so it moves with the product.
    assert_eq!(file.get(91).unwrap().ref_at(0), Some(6));
    assert_eq!(
        cs,
        Changeset {
            added: vec![next, next + 1],
            modified: vec![6],
            removed: vec![]
        }
    );
}

#[test]
fn move_2d_placement_and_error_cases() {
    let before = model();
    let mut ed = Editor::new(model());
    // 2D placement (element 70, placement 9): delta[2] must be 0; the new point keeps two coordinates.
    let bad_z = EditOp::Move {
        id: 70,
        delta: [1.0, 1.0, 0.5],
    };
    assert!(matches!(one(&mut ed, bad_z), Err(EditError::Invalid(_))));
    assert_eq!(ed.file(), &before);

    one(
        &mut ed,
        EditOp::Move {
            id: 70,
            delta: [1.0, 1.0, 0.0],
        },
    )
    .unwrap();
    let axis = ed.file().get(9).unwrap().ref_at(1).unwrap();
    let point = ed.file().get(axis).unwrap().ref_at(0).unwrap();
    assert_eq!(coords(ed.file(), point), vec![6.0, 7.0]);

    let no_placement = EditOp::Move {
        id: 71,
        delta: [1.0, 0.0, 0.0],
    };
    assert!(matches!(
        one(&mut ed, no_placement),
        Err(EditError::NoPlacement(71))
    ));
    let no_placement_ref = EditOp::Move {
        id: 80,
        delta: [1.0, 0.0, 0.0],
    };
    assert!(matches!(
        one(&mut ed, no_placement_ref),
        Err(EditError::NoPlacement(80))
    ));
    assert!(matches!(
        one(
            &mut ed,
            EditOp::Move {
                id: 1,
                delta: [0.0; 3]
            }
        ),
        Err(EditError::NotRooted(1))
    ));
    assert!(matches!(
        one(
            &mut ed,
            EditOp::Move {
                id: 999,
                delta: [0.0; 3]
            }
        ),
        Err(EditError::NotFound(999))
    ));
    assert!(matches!(
        one(
            &mut ed,
            EditOp::Move {
                id: 12,
                delta: [f64::NAN, 0.0, 0.0]
            }
        ),
        Err(EditError::Invalid(_))
    ));
}

#[test]
fn set_property_on_shared_set_copies_the_set_for_one_object() {
    let mut ed = Editor::new(model());
    let next = ed.file().next_id();
    let cs = one(
        &mut ed,
        EditOp::SetProperty {
            id: 10,
            pset: "Pset_WallCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("1HR".into()),
        },
    )
    .unwrap();
    let file = ed.file();
    assert_eq!(
        nominal(file, 10, "Pset_WallCommon", "FireRating"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("1HR".into()))
        ))
    );
    assert_eq!(
        nominal(file, 10, "Pset_WallCommon", "IsExternal"),
        Some(Value::Typed(
            "IFCBOOLEAN".into(),
            Box::new(Value::Enum("F".into()))
        ))
    );
    // Wall 11 keeps the original set and value.
    assert_eq!(
        nominal(file, 11, "Pset_WallCommon", "FireRating"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("2HR".into()))
        ))
    );
    // Relationship 33 is changed; new: property copies (2), set copy, relationship for wall 10.
    assert_eq!(cs.modified, vec![33]);
    assert_eq!(cs.removed, Vec::<EntityId>::new());
    assert_eq!(cs.added, vec![next, next + 1, next + 2, next + 3]);
    assert_eq!(file.get(33).unwrap().list_at(4).unwrap().len(), 1);
    assert_eq!(file.get(next + 3).unwrap().ref_at(4), None);
    assert_eq!(
        file.get(next + 3).unwrap().list_at(4).unwrap(),
        &[Value::Ref(10)]
    );
}

#[test]
fn set_property_keeps_the_type_of_an_existing_value() {
    let mut ed = Editor::new(model());
    let steps: Vec<(PropertyValue, Value)> = vec![
        (
            PropertyValue::Text("1HR".into()),
            Value::Typed("IFCLABEL".into(), Box::new(Value::String("1HR".into()))),
        ),
        (
            PropertyValue::Int(5),
            Value::Typed("IFCINTEGER".into(), Box::new(Value::Integer(5))),
        ),
        (
            PropertyValue::Int(7),
            Value::Typed("IFCINTEGER".into(), Box::new(Value::Integer(7))),
        ),
        (
            PropertyValue::Real(2.5),
            Value::Typed("IFCREAL".into(), Box::new(Value::Real(2.5))),
        ),
        (
            PropertyValue::Int(3),
            Value::Typed("IFCREAL".into(), Box::new(Value::Real(3.0))),
        ),
        (
            PropertyValue::Bool(true),
            Value::Typed("IFCBOOLEAN".into(), Box::new(Value::Enum("T".into()))),
        ),
        (
            PropertyValue::Bool(false),
            Value::Typed("IFCBOOLEAN".into(), Box::new(Value::Enum("F".into()))),
        ),
        (
            PropertyValue::Text("x".into()),
            Value::Typed("IFCLABEL".into(), Box::new(Value::String("x".into()))),
        ),
    ];
    for (value, expected) in steps {
        one(
            &mut ed,
            EditOp::SetProperty {
                id: 10,
                pset: "Pset_WallCommon".into(),
                name: "FireRating".into(),
                value,
            },
        )
        .unwrap();
        assert_eq!(
            nominal(ed.file(), 10, "Pset_WallCommon", "FireRating"),
            Some(expected)
        );
    }
}

#[test]
fn set_property_creates_set_and_relationship_when_missing() {
    let mut ed = Editor::new(model());
    let next = ed.file().next_id();
    let cs = one(
        &mut ed,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_New".into(),
            name: "Fire".into(),
            value: PropertyValue::Text("A".into()),
        },
    )
    .unwrap();
    let file = ed.file();
    assert_eq!(
        cs.added,
        vec![next, next + 1, next + 2],
        "property, set and relationship"
    );
    assert_eq!(
        nominal(file, 12, "Pset_New", "Fire"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("A".into()))
        ))
    );
    let rel = file.get(next + 2).unwrap();
    assert!(rel.is("IFCRELDEFINESBYPROPERTIES"));
    assert_eq!(rel.list_at(4).unwrap(), &[Value::Ref(12)]);
    assert_eq!(rel.ref_at(5), Some(next + 1));
    assert_eq!(rel.arg(1), file.get(12).unwrap().arg(1));
    let gid = rel.str_at(0).unwrap();
    assert_eq!(gid.chars().count(), 22);
    assert!(plumb_ifc::global_id_to_u128(gid).is_some());
    assert!(plumb_ifc::global_id_to_u128(file.get(next + 1).unwrap().str_at(0).unwrap()).is_some());
    // The element's existing set is unaffected.
    assert_eq!(
        set_names(file, 12),
        vec!["Pset_DoorCommon".to_string(), "Pset_New".to_string()]
    );
}

#[test]
fn set_property_adds_a_new_property_and_copies_a_shared_value() {
    let mut ed = Editor::new(model());
    // Door 12 is related only to set 34, which holds FireRating (entity 31) that set 30 also holds.
    let next = ed.file().next_id();
    let cs = one(
        &mut ed,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_DoorCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("3HR".into()),
        },
    )
    .unwrap();
    let file = ed.file();
    assert_eq!(
        nominal(file, 12, "Pset_DoorCommon", "FireRating"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("3HR".into()))
        ))
    );
    assert_eq!(
        nominal(file, 11, "Pset_WallCommon", "FireRating"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("2HR".into()))
        ))
    );
    assert_eq!(cs.added, vec![next]);
    assert_eq!(cs.modified, vec![34]);

    // A property that is not present yet is appended to the set.
    let cs = one(
        &mut ed,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_DoorCommon".into(),
            name: "IsExternal".into(),
            value: PropertyValue::Bool(true),
        },
    )
    .unwrap();
    assert_eq!(cs.added, vec![next + 1]);
    assert_eq!(cs.modified, vec![34]);
    assert_eq!(
        nominal(ed.file(), 12, "Pset_DoorCommon", "IsExternal"),
        Some(Value::Typed(
            "IFCBOOLEAN".into(),
            Box::new(Value::Enum("T".into()))
        ))
    );
}

#[test]
fn set_property_rejects_bad_targets_and_non_finite_reals() {
    let mut ed = Editor::new(model());
    let op = |id, value| EditOp::SetProperty {
        id,
        pset: "Pset_WallCommon".into(),
        name: "FireRating".into(),
        value,
    };
    assert!(matches!(
        one(&mut ed, op(999, PropertyValue::Int(1))),
        Err(EditError::NotFound(999))
    ));
    assert!(matches!(
        one(&mut ed, op(1, PropertyValue::Int(1))),
        Err(EditError::NotRooted(1))
    ));
    assert!(matches!(
        one(&mut ed, op(10, PropertyValue::Real(f64::INFINITY))),
        Err(EditError::Invalid(_))
    ));
    assert_eq!(ed.file(), &model());
}

#[test]
fn remove_property_copies_shared_set_and_drops_the_value() {
    let mut ed = Editor::new(model());
    one(
        &mut ed,
        EditOp::RemoveProperty {
            id: 10,
            pset: "Pset_WallCommon".into(),
            name: "IsExternal".into(),
        },
    )
    .unwrap();
    let file = ed.file();
    assert_eq!(nominal(file, 10, "Pset_WallCommon", "IsExternal"), None);
    assert!(nominal(file, 10, "Pset_WallCommon", "FireRating").is_some());
    assert!(nominal(file, 11, "Pset_WallCommon", "IsExternal").is_some());
}

#[test]
fn remove_property_on_private_set_edits_it_in_place() {
    let mut ed = Editor::new(model());
    let cs = one(
        &mut ed,
        EditOp::RemoveProperty {
            id: 12,
            pset: "Pset_DoorCommon".into(),
            name: "FireRating".into(),
        },
    )
    .unwrap();
    assert_eq!(cs.modified, vec![34]);
    assert!(cs.added.is_empty());
    assert_eq!(
        nominal(ed.file(), 12, "Pset_DoorCommon", "FireRating"),
        None
    );
    assert_eq!(
        nominal(ed.file(), 11, "Pset_WallCommon", "FireRating"),
        Some(Value::Typed(
            "IFCLABEL".into(),
            Box::new(Value::String("2HR".into()))
        ))
    );
}

#[test]
fn remove_property_reports_missing_set_or_property() {
    let mut ed = Editor::new(model());
    let before = ed.file().clone();
    let missing_prop = EditOp::RemoveProperty {
        id: 10,
        pset: "Pset_WallCommon".into(),
        name: "Nope".into(),
    };
    assert!(matches!(
        one(&mut ed, missing_prop),
        Err(EditError::Invalid(_))
    ));
    let missing_set = EditOp::RemoveProperty {
        id: 10,
        pset: "Pset_Nope".into(),
        name: "FireRating".into(),
    };
    assert!(matches!(
        one(&mut ed, missing_set),
        Err(EditError::Invalid(_))
    ));
    assert_eq!(ed.file(), &before);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn delete_cleans_lists_and_direct_references() {
    let mut ed = Editor::new(model());
    let cs = one(&mut ed, EditOp::Delete { id: 10 }).unwrap();
    let file = ed.file();
    assert!(!file.contains(10));
    // Relationship 33 keeps wall 11; relationship 50 keeps 11 and 12; wall 37's Representation becomes $.
    assert_eq!(file.get(33).unwrap().list_at(4).unwrap(), &[Value::Ref(11)]);
    assert_eq!(
        file.get(50).unwrap().list_at(4).unwrap(),
        &[Value::Ref(11), Value::Ref(12)]
    );
    assert!(file.get(37).unwrap().args[6].is_null());
    // The placement used by the deleted wall is left in place.
    assert!(file.contains(3));
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![33, 37, 50],
            removed: vec![10]
        }
    );
}

#[test]
fn delete_relationship_whose_direct_reference_goes_away() {
    let mut ed = Editor::new(model());
    let cs = one(&mut ed, EditOp::Delete { id: 60 }).unwrap();
    // Relationship 50 refers to the storey directly as RelatingStructure: it is deleted too.
    assert!(!ed.file().contains(50));
    assert!(!ed.file().contains(60));
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![],
            removed: vec![50, 60]
        }
    );
}

#[test]
fn delete_relationship_whose_list_becomes_empty() {
    let mut ed = Editor::new(model());
    let cs = one(&mut ed, EditOp::Delete { id: 12 }).unwrap();
    // Relationship 35 only related door 12, so it goes, and (v0.5.0) its property set 34 with it;
    // relationship 50 keeps 10 and 11.
    assert!(!ed.file().contains(35));
    assert_eq!(
        ed.file().get(50).unwrap().list_at(4).unwrap(),
        &[Value::Ref(10), Value::Ref(11)]
    );
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![50],
            removed: vec![12, 34, 35]
        }
    );
}

#[test]
fn delete_terminates_on_reference_cycles() {
    let mut ed = Editor::new(model());
    let cs = one(&mut ed, EditOp::Delete { id: 38 }).unwrap();
    assert!(!ed.file().contains(38));
    assert!(ed.file().get(39).unwrap().args[1].is_null());
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![39],
            removed: vec![38]
        }
    );
    one(&mut ed, EditOp::Delete { id: 39 }).unwrap();
    assert!(!ed.file().contains(39));
    assert!(ed.file().get(38).is_none());
}

#[test]
fn delete_relationship_and_unreferenced_entities() {
    let mut ed = Editor::new(model());
    // (v0.5.0) The property set 32 and its property 30 are of no use without the relationship.
    let cs = one(&mut ed, EditOp::Delete { id: 33 }).unwrap();
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![],
            removed: vec![30, 32, 33]
        }
    );
    assert!(matches!(
        one(&mut ed, EditOp::Delete { id: 1 }),
        Err(EditError::NotRooted(1))
    ));
    assert!(matches!(
        one(&mut ed, EditOp::Delete { id: 4242 }),
        Err(EditError::NotFound(4242))
    ));
}

#[test]
fn changeset_lists_are_sorted_and_disjoint_for_a_batch() {
    let mut ed = Editor::new(model());
    let cs = ed
        .apply(&[
            EditOp::SetName {
                id: 12,
                value: Some("Door 2".into()),
            },
            EditOp::Delete { id: 11 },
        ])
        .unwrap();
    assert_eq!(cs.removed, vec![11]);
    assert_eq!(cs.modified, vec![12, 33, 50]);
    assert!(cs.added.is_empty());
    assert!(!ed.file().contains(11));
    assert!(all_ids(ed.file()).iter().all(|&id| id != 11));
}
