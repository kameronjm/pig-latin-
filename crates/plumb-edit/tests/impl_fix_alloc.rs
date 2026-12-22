//! Edits next to the top of the id range: new entities get the ids `StepFile::add` would
//! give them (contract v0.3.4), and undo, redo and rollback stay exact.

mod common;

use common::{gid, model};
use plumb_edit::{EditOp, Editor, PropertyValue};
use plumb_step::{Entity, StepFile, Value, MAX_ENTITY_ID};

/// The test model with a wall at the largest id, so `next_id()` is `MAX_ENTITY_ID`.
fn top_model() -> StepFile {
    let mut file = model();
    let wall = Entity::new(
        MAX_ENTITY_ID - 1,
        "IFCWALL",
        vec![
            Value::String(gid(900)),
            Value::Null,
            Value::String("Top".to_string()),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
        ],
    );
    file.insert(wall).expect("wall at the top of the range");
    assert_eq!(file.next_id(), MAX_ENTITY_ID);
    file
}

fn reparse(file: &StepFile) -> StepFile {
    StepFile::parse(file.to_step_string().as_bytes()).expect("written file parses again")
}

fn order(file: &StepFile) -> Vec<u64> {
    file.iter().map(|e| e.id).collect()
}

fn assert_in_range(file: &StepFile) {
    assert!(file.iter().all(|e| e.id <= MAX_ENTITY_ID));
}

#[test]
fn move_next_to_the_top_of_the_range_allocates_in_range() {
    let mut ed = Editor::new(top_model());
    ed.apply(&[EditOp::Move {
        id: 10,
        delta: [1.0, 2.0, 0.0],
    }])
    .expect("Move next to the top of the range");
    assert_in_range(ed.file());
    // The shared placement copy takes next_id(); the point and axis take the lowest free ids.
    let placement = ed
        .file()
        .get(10)
        .and_then(|w| w.ref_at(5))
        .expect("placement");
    assert_eq!(placement, MAX_ENTITY_ID);
    assert!(ed.file().get(13).is_some(), "lowest free id 13 is used");
    let again = reparse(ed.file());
    assert_eq!(again.len(), ed.file().len());
}

#[test]
fn set_property_creating_a_set_next_to_the_top_allocates_in_range() {
    let mut ed = Editor::new(top_model());
    ed.apply(&[EditOp::SetProperty {
        id: 70,
        pset: "Pset_New".to_string(),
        name: "Flag".to_string(),
        value: PropertyValue::Bool(true),
    }])
    .expect("new property set next to the top of the range");
    assert_in_range(ed.file());
    // The property takes next_id(); the set and the relationship take the lowest free ids.
    assert!(ed.file().get(MAX_ENTITY_ID).is_some());
    let relations = ed
        .file()
        .iter()
        .filter(|e| e.is("IFCRELDEFINESBYPROPERTIES") && e.refs().contains(&70))
        .count();
    assert_eq!(relations, 1, "one new relationship for #70");
    let again = reparse(ed.file());
    assert_eq!(again.len(), ed.file().len());
}

#[test]
fn set_property_privatizing_next_to_the_top_allocates_in_range() {
    let mut ed = Editor::new(top_model());
    // #31 is shared by two psets, so writing it copies the set and the property near the top.
    ed.apply(&[EditOp::SetProperty {
        id: 10,
        pset: "Pset_WallCommon".to_string(),
        name: "FireRating".to_string(),
        value: PropertyValue::Text("1HR".to_string()),
    }])
    .expect("privatized property set next to the top of the range");
    assert_in_range(ed.file());
    reparse(ed.file());
}

#[test]
fn undo_and_redo_are_exact_with_fallback_ids() {
    let original = top_model();
    let before_text = original.to_step_string();
    let before_order = order(&original);
    let mut ed = Editor::new(original);
    let ops = [
        EditOp::Delete { id: 12 },
        EditOp::Move {
            id: 10,
            delta: [1.0, 0.0, 0.0],
        },
        EditOp::SetProperty {
            id: 70,
            pset: "Pset_New".to_string(),
            name: "Flag".to_string(),
            value: PropertyValue::Int(3),
        },
    ];
    ed.apply(&ops).expect("batch near the top of the range");
    let edited_text = ed.file().to_step_string();
    let edited_order = order(ed.file());
    assert_in_range(ed.file());

    ed.undo().expect("undo");
    assert_eq!(ed.file().to_step_string(), before_text);
    assert_eq!(order(ed.file()), before_order);

    ed.redo().expect("redo");
    assert_eq!(ed.file().to_step_string(), edited_text);
    assert_eq!(order(ed.file()), edited_order);
    reparse(ed.file());
}

#[test]
fn failing_batch_after_allocating_rolls_back_exactly() {
    let original = top_model();
    let before_text = original.to_step_string();
    let before_order = order(&original);
    let mut ed = Editor::new(original);
    let result = ed.apply(&[
        EditOp::Move {
            id: 10,
            delta: [1.0, 0.0, 0.0],
        },
        EditOp::SetProperty {
            id: 70,
            pset: "Pset_New".to_string(),
            name: "Flag".to_string(),
            value: PropertyValue::Bool(false),
        },
        EditOp::Delete { id: 999 },
    ]);
    assert!(result.is_err(), "the batch must fail");
    assert_eq!(ed.file().to_step_string(), before_text);
    assert_eq!(order(ed.file()), before_order);
    assert!(!ed.can_undo(), "a failed batch adds no history");
}

#[test]
fn written_file_parses_again_and_every_id_is_in_range() {
    let mut ed = Editor::new(top_model());
    ed.apply(&[
        EditOp::Move {
            id: 10,
            delta: [0.0, 0.0, 5.0],
        },
        EditOp::SetProperty {
            id: 11,
            pset: "Pset_New".to_string(),
            name: "Count".to_string(),
            value: PropertyValue::Int(7),
        },
    ])
    .expect("batch");
    let text = ed.file().to_step_string();
    let again = StepFile::parse(text.as_bytes()).expect("parses");
    assert!(again.iter().all(|e| e.id <= MAX_ENTITY_ID && e.id >= 1));
    assert_eq!(again.to_step_string(), text);
}

#[test]
fn rollback_restores_a_freed_id_that_was_reused_near_the_top() {
    let original = top_model();
    let before_text = original.to_step_string();
    let before_order = order(&original);
    let mut ed = Editor::new(original);
    // Deleting #12 frees the lowest id, so the fallback allocations reuse it.
    let result = ed.apply(&[
        EditOp::Delete { id: 12 },
        EditOp::Move {
            id: 10,
            delta: [1.0, 0.0, 0.0],
        },
        EditOp::Delete { id: 999 },
    ]);
    assert!(result.is_err(), "the batch must fail");
    assert_eq!(ed.file().to_step_string(), before_text);
    assert_eq!(order(ed.file()), before_order);
}

#[test]
fn undo_restores_a_freed_id_that_was_reused_near_the_top() {
    let original = top_model();
    let before_text = original.to_step_string();
    let before_order = order(&original);
    let mut ed = Editor::new(original);
    ed.apply(&[
        EditOp::Delete { id: 12 },
        EditOp::Move {
            id: 10,
            delta: [1.0, 0.0, 0.0],
        },
    ])
    .expect("batch that reuses the freed id");
    assert!(ed.file().get(12).is_some_and(|e| e.is("IFCCARTESIANPOINT")));
    ed.undo().expect("undo");
    assert_eq!(ed.file().to_step_string(), before_text);
    assert_eq!(order(ed.file()), before_order);
}
