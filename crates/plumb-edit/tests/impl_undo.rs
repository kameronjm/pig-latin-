//! Atomic apply, rollback, undo and redo: exact file equality (including iter() order),
//! changesets, and history bookkeeping.

mod common;

use common::model;
use plumb_edit::{Changeset, EditError, EditOp, Editor, PropertyValue};
use plumb_step::StepFile;

fn order(file: &StepFile) -> Vec<u64> {
    file.iter().map(|e| e.id).collect()
}

fn set_name(id: u64, value: &str) -> EditOp {
    EditOp::SetName {
        id,
        value: Some(value.to_string()),
    }
}

#[test]
fn failing_batch_rolls_back_to_exact_state_and_order() {
    let original = model();
    let mut ed = Editor::new(model());
    let err = ed
        .apply(&[
            set_name(10, "X"),
            EditOp::Move {
                id: 12,
                delta: [1.0, 1.0, 1.0],
            },
            EditOp::Delete { id: 60 },
            EditOp::Delete { id: 10 },
            EditOp::SetProperty {
                id: 12,
                pset: "Pset_New".into(),
                name: "A".into(),
                value: PropertyValue::Int(1),
            },
            EditOp::Delete { id: 999 },
        ])
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
    assert_eq!(ed.file(), &original);
    assert_eq!(order(ed.file()), order(&original));
    assert_eq!(ed.undo_len(), 0);
    assert_eq!(ed.redo_len(), 0);
    assert!(!ed.can_undo());
}

#[test]
fn failing_second_op_leaves_first_unapplied() {
    let mut ed = Editor::new(model());
    let err = ed
        .apply(&[set_name(10, "A"), set_name(1, "B")])
        .unwrap_err();
    assert!(matches!(err, EditError::NotRooted(1)));
    assert_eq!(ed.file().get(10).unwrap().str_at(2), Some("Wall A"));
}

#[test]
fn failure_does_not_disturb_existing_history() {
    let mut ed = Editor::new(model());
    ed.apply(&[set_name(10, "First")]).unwrap();
    ed.undo().unwrap();
    ed.apply(&[set_name(11, "Second")]).unwrap();
    let after_second = ed.file().clone();
    assert!(ed
        .apply(&[set_name(11, "Third"), EditOp::Delete { id: 4242 }])
        .is_err());
    assert_eq!(ed.file(), &after_second);
    assert_eq!(ed.undo_len(), 1);
    assert_eq!(ed.redo_len(), 0);
    ed.undo().unwrap();
    assert_eq!(ed.file(), &model());
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after_second);
}

#[test]
fn undo_and_redo_reproduce_every_intermediate_state() {
    let ops: Vec<Vec<EditOp>> = vec![
        vec![EditOp::Delete { id: 10 }],
        vec![EditOp::SetProperty {
            id: 12,
            pset: "Pset_New".into(),
            name: "Fire".into(),
            value: PropertyValue::Text("A".into()),
        }],
        vec![EditOp::Move {
            id: 11,
            delta: [2.0, 0.0, 0.0],
        }],
        vec![
            EditOp::Delete { id: 60 },
            EditOp::RemoveProperty {
                id: 12,
                pset: "Pset_DoorCommon".into(),
                name: "FireRating".into(),
            },
        ],
        vec![EditOp::SetProperty {
            id: 11,
            pset: "Pset_WallCommon".into(),
            name: "IsExternal".into(),
            value: PropertyValue::Bool(true),
        }],
        vec![EditOp::Delete { id: 12 }],
    ];
    let mut ed = Editor::new(model());
    let mut states = vec![ed.file().clone()];
    let mut forward = Vec::new();
    for batch in &ops {
        forward.push(ed.apply(batch).unwrap());
        states.push(ed.file().clone());
    }
    let final_state = ed.file().clone();

    for step in (0..ops.len()).rev() {
        let inverse = ed.undo().expect("undo available");
        assert_eq!(ed.file(), &states[step], "undo to state {step}");
        assert_eq!(order(ed.file()), order(&states[step]));
        let f = &forward[step];
        assert_eq!(inverse.added, f.removed);
        assert_eq!(inverse.removed, f.added);
        assert_eq!(inverse.modified, f.modified);
    }
    assert_eq!(ed.file(), &model());
    assert!(ed.undo().is_none());
    assert_eq!(ed.redo_len(), ops.len());

    for step in 0..ops.len() {
        let changes = ed.redo().expect("redo available");
        assert_eq!(ed.file(), &states[step + 1], "redo to state {}", step + 1);
        assert_eq!(order(ed.file()), order(&states[step + 1]));
        assert_eq!(changes, forward[step]);
    }
    assert_eq!(ed.file(), &final_state);
    assert!(ed.redo().is_none());
}

#[test]
fn undo_returns_the_inverse_changeset() {
    let mut ed = Editor::new(model());
    let cs = ed
        .apply(&[EditOp::Move {
            id: 12,
            delta: [1.0, 0.0, 0.0],
        }])
        .unwrap();
    assert_eq!(cs.added.len(), 2);
    assert_eq!(cs.modified, vec![6]);
    let undone = ed.undo().unwrap();
    assert_eq!(
        undone,
        Changeset {
            added: vec![],
            modified: vec![6],
            removed: cs.added.clone()
        }
    );
    let redone = ed.redo().unwrap();
    assert_eq!(redone, cs);
}

#[test]
fn created_and_deleted_in_one_transaction_appears_in_no_list() {
    let mut ed = Editor::new(model());
    let next = ed.file().next_id();
    // Creates a property (next), a set (next + 1) and a relationship (next + 2), then deletes the
    // relationship, and (v0.5.0) with it the set and the property that nothing else uses.
    let cs = ed
        .apply(&[
            EditOp::SetProperty {
                id: 12,
                pset: "Pset_New".into(),
                name: "Fire".into(),
                value: PropertyValue::Text("A".into()),
            },
            EditOp::Delete { id: next + 2 },
            EditOp::SetName {
                id: 11,
                value: Some("Renamed".into()),
            },
        ])
        .unwrap();
    assert_eq!(
        cs,
        Changeset {
            added: vec![],
            modified: vec![11],
            removed: vec![]
        }
    );
    for id in next..next + 3 {
        assert!(!ed.file().contains(id), "#{id}");
    }
    let after = ed.file().clone();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &model());
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after);
}

#[test]
fn content_restored_to_identical_is_not_modified() {
    let mut ed = Editor::new(model());
    let cs = ed
        .apply(&[set_name(10, "Zed"), set_name(10, "Wall A")])
        .unwrap();
    assert_eq!(cs, Changeset::default());
    assert_eq!(
        ed.undo_len(),
        0,
        "a transaction whose changeset is empty records nothing (v0.4.2)"
    );
    assert_eq!(ed.file(), &model());
}

#[test]
fn new_apply_clears_redo() {
    let mut ed = Editor::new(model());
    ed.apply(&[set_name(10, "A")]).unwrap();
    ed.undo().unwrap();
    assert!(ed.can_redo());
    assert_eq!(ed.redo_len(), 1);
    ed.apply(&[set_name(11, "B")]).unwrap();
    assert!(!ed.can_redo());
    assert_eq!(ed.redo_len(), 0);
    assert!(ed.redo().is_none());
    assert_eq!(ed.undo_len(), 1);
}

#[test]
fn empty_batch_records_nothing_and_keeps_redo() {
    let mut ed = Editor::new(model());
    assert_eq!(ed.apply(&[]).unwrap(), Changeset::default());
    assert_eq!(ed.undo_len(), 0);
    ed.apply(&[set_name(10, "A")]).unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.apply(&[]).unwrap(), Changeset::default());
    assert_eq!(ed.redo_len(), 1);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn undo_and_redo_on_empty_history_return_none() {
    let mut ed = Editor::new(model());
    assert!(ed.undo().is_none());
    assert!(ed.redo().is_none());
    assert!(!ed.can_undo());
    assert!(!ed.can_redo());
    assert_eq!(ed.undo_len(), 0);
    assert_eq!(ed.redo_len(), 0);
}

#[test]
fn counts_track_stacks_and_into_file_returns_current_state() {
    let mut ed = Editor::new(model());
    ed.apply(&[set_name(10, "A")]).unwrap();
    ed.apply(&[set_name(11, "B")]).unwrap();
    assert_eq!((ed.undo_len(), ed.redo_len()), (2, 0));
    ed.undo().unwrap();
    assert_eq!((ed.undo_len(), ed.redo_len()), (1, 1));
    let file = ed.into_file();
    assert_eq!(file.get(10).unwrap().str_at(2), Some("A"));
    assert_eq!(file.get(11).unwrap().str_at(2), Some("Wall B"));
}

#[test]
fn json_batch_round_trip_applies_like_the_original() {
    let json =
        r#"[{"op":"set_name","id":10,"value":"Json"},{"op":"move","id":12,"delta":[1.0,0.0,0.0]}]"#;
    let ops: Vec<EditOp> = serde_json::from_str(json).unwrap();
    let mut ed = Editor::new(model());
    ed.apply(&ops).unwrap();
    assert_eq!(ed.file().get(10).unwrap().str_at(2), Some("Json"));
}

#[test]
fn file_equality_includes_order_after_delete_and_undo() {
    let mut ed = Editor::new(model());
    ed.apply(&[EditOp::Delete { id: 11 }, EditOp::Delete { id: 60 }])
        .unwrap();
    ed.undo().unwrap();
    let expected: Vec<u64> = model().iter().map(|e| e.id).collect();
    assert_eq!(order(ed.file()), expected);
}

#[test]
fn several_removals_in_one_transaction_restore_their_positions() {
    let original = model();
    let mut ed = Editor::new(model());
    // Removing an earlier entity shifts the later ones; both must come back at their original positions.
    ed.apply(&[
        EditOp::Delete { id: 12 },
        EditOp::Delete { id: 10 },
        set_name(11, "B"),
    ])
    .unwrap();
    let after = ed.file().clone();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &original);
    assert_eq!(order(ed.file()), order(&original));
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after);
}

#[test]
fn removals_then_failure_roll_back_in_order() {
    let original = model();
    let mut ed = Editor::new(model());
    let err = ed
        .apply(&[
            EditOp::Delete { id: 37 },
            EditOp::Delete { id: 10 },
            EditOp::Delete { id: 60 },
            set_name(11, "B"),
            EditOp::Delete { id: 4242 },
        ])
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(4242)));
    assert_eq!(ed.file(), &original);
    assert_eq!(order(ed.file()), order(&original));
}

#[test]
fn removal_then_survivor_edit_then_separate_removal_undoes_in_order() {
    let original = model();
    let mut ed = Editor::new(model());
    ed.apply(&[EditOp::Delete { id: 11 }, set_name(12, "Door 2")])
        .unwrap();
    let mid = ed.file().clone();
    ed.apply(&[EditOp::Delete { id: 10 }, EditOp::Delete { id: 60 }])
        .unwrap();
    let end = ed.file().clone();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &mid);
    assert_eq!(order(ed.file()), order(&mid));
    ed.undo().unwrap();
    assert_eq!(ed.file(), &original);
    assert_eq!(order(ed.file()), order(&original));
    ed.redo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.file(), &end);
}
