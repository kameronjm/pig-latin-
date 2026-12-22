//! Acceptance suite B for plumb-edit (edit-tester-B).
//!
//! Black-box: only the public API of plumb-edit, plumb-step and the GUID helpers
//! of plumb-ifc. Models are inline IFC4 text. Every expected value is derived
//! from docs/ARCHITECTURE.md, section "## plumb-edit".

use plumb_edit::{Changeset, EditError, EditOp, Editor, PropertyValue};
use plumb_step::{Entity, EntityId, StepFile, Value};
use std::collections::HashSet;

// ------------------------------------------------------------------ fixtures

const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";

/// Parses `data` (DATA lines) inside a complete IFC4 file.
fn model(data: &str) -> StepFile {
    let text = format!("{HEADER}{data}ENDSEC;\nEND-ISO-10303-21;\n");
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

/// Origin placement: #14 = IFCLOCALPLACEMENT over axis #13 at point #10 = (0,0,0).
const PLACE: &str = "#10=IFCCARTESIANPOINT((0.,0.,0.));\n\
#11=IFCDIRECTION((0.,0.,1.));\n\
#12=IFCDIRECTION((1.,0.,0.));\n\
#13=IFCAXIS2PLACEMENT3D(#10,#11,#12);\n\
#14=IFCLOCALPLACEMENT($,#13);\n";

/// One wall #20 with placement #14.
fn one_wall() -> String {
    format!("{PLACE}#20=IFCWALL('2$j33ZyXOivikASDTyPhQz',$,'Wall A',$,$,#14,$,$,$);\n")
}

/// Walls #20 and #21 both use the same ObjectPlacement #14.
fn two_walls() -> String {
    format!(
        "{}#21=IFCWALL('20ziAFnPzMtgBoxpAKLG3J',$,'Wall B',$,$,#14,$,$,$);\n",
        one_wall()
    )
}

/// Walls #20, #21, #22 share placement #14 (for deletions from the middle).
fn three_walls() -> String {
    format!(
        "{}#22=IFCWALL('2xIyiJG21DHtOR3WRbUfXr',$,'Wall C',$,$,#14,$,$,$);\n",
        two_walls()
    )
}

/// Wall #20 with pset `Pset_WallCommon` (#51) holding one property #50 `name` = `value`,
/// related by #52 (which relates only #20).
fn wall_with_value(name: &str, value: &str) -> String {
    format!(
        "{}#50=IFCPROPERTYSINGLEVALUE('{name}',$,{value},$);\n\
#51=IFCPROPERTYSET('2mTJAMJTT1_NXa0IrleG6w',$,'Pset_WallCommon',$,(#50));\n\
#52=IFCRELDEFINESBYPROPERTIES('239QmJWikyFE_xzzdAIDhX',$,$,$,(#20),#51);\n",
        one_wall()
    )
}

/// Wall #20 with `Pset_WallCommon` { Width = IFCLENGTHMEASURE(2.5) }.
fn wall_with_pset() -> String {
    wall_with_value("Width", "IFCLENGTHMEASURE(2.5)")
}

/// Wall #20 with `Pset_WallCommon` { Width = IFCLENGTHMEASURE(2.5) (#50), Height = IFCLENGTHMEASURE(3.0) (#56) }.
fn wall_with_two_props() -> String {
    format!(
        "{}#50=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2.5),$);\n\
#56=IFCPROPERTYSINGLEVALUE('Height',$,IFCLENGTHMEASURE(3.0),$);\n\
#51=IFCPROPERTYSET('2mTJAMJTT1_NXa0IrleG6w',$,'Pset_WallCommon',$,(#50,#56));\n\
#52=IFCRELDEFINESBYPROPERTIES('239QmJWikyFE_xzzdAIDhX',$,$,$,(#20),#51);\n",
        one_wall()
    )
}

/// Walls #20 and #21 share one set #51 (Width = 2.5) through relationship #52.
fn two_walls_shared_pset() -> String {
    format!(
        "{}#50=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2.5),$);\n\
#51=IFCPROPERTYSET('2mTJAMJTT1_NXa0IrleG6w',$,'Pset_WallCommon',$,(#50));\n\
#52=IFCRELDEFINESBYPROPERTIES('239QmJWikyFE_xzzdAIDhX',$,$,$,(#20,#21),#51);\n",
        two_walls()
    )
}

/// Wall #20 with two different psets, each with its own Width property, on separate relationships.
fn wall_two_psets() -> String {
    format!(
        "{}#50=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2.5),$);\n\
#51=IFCPROPERTYSET('2mTJAMJTT1_NXa0IrleG6w',$,'Pset_A',$,(#50));\n\
#52=IFCRELDEFINESBYPROPERTIES('239QmJWikyFE_xzzdAIDhX',$,$,$,(#20),#51);\n\
#53=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(4.0),$);\n\
#54=IFCPROPERTYSET('2LE$7RaGVoo$ALvpZHtZrj',$,'Pset_B',$,(#53));\n\
#55=IFCRELDEFINESBYPROPERTIES('2oopoDzp7O8QuKEh6D0JCk',$,$,$,(#20),#54);\n",
        one_wall()
    )
}

/// Walls #20 (set A, rel #52) and #21 (set B, rel #54) both use property #50 directly.
fn shared_property_entity() -> String {
    format!(
        "{}#50=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2.5),$);\n\
#51=IFCPROPERTYSET('2mTJAMJTT1_NXa0IrleG6w',$,'Pset_A',$,(#50));\n\
#52=IFCRELDEFINESBYPROPERTIES('239QmJWikyFE_xzzdAIDhX',$,$,$,(#20),#51);\n\
#53=IFCPROPERTYSET('2LE$7RaGVoo$ALvpZHtZrj',$,'Pset_B',$,(#50));\n\
#54=IFCRELDEFINESBYPROPERTIES('2oopoDzp7O8QuKEh6D0JCk',$,$,$,(#21),#53);\n",
        two_walls()
    )
}

/// Storey #30 with walls #20 and #21 contained by rel #31.
fn containment() -> String {
    format!(
        "{}#30=IFCBUILDINGSTOREY('2zK2QkI3cBXkLjSgSOUpTP',$,'Level 1',$,$,$,$,$,$,0.);\n\
#31=IFCRELCONTAINEDINSPATIALSTRUCTURE('2xwkcVNVAc$hva9FrLhJ_r',$,$,$,(#20,#21),#30);\n",
        two_walls()
    )
}

/// Storey #30 with wall #20 contained by rel #31 (single member).
fn containment_single() -> String {
    format!(
        "{}#30=IFCBUILDINGSTOREY('2zK2QkI3cBXkLjSgSOUpTP',$,'Level 1',$,$,$,$,$,$,0.);\n\
#31=IFCRELCONTAINEDINSPATIALSTRUCTURE('2xwkcVNVAc$hva9FrLhJ_r',$,$,$,(#20),#30);\n",
        one_wall()
    )
}

/// As `containment_single`, plus aggregation #32 whose RelatedObjects list holds the containment #31.
fn containment_with_aggregate() -> String {
    format!(
        "{}#30=IFCBUILDINGSTOREY('2zK2QkI3cBXkLjSgSOUpTP',$,'Level 1',$,$,$,$,$,$,0.);\n\
#31=IFCRELCONTAINEDINSPATIALSTRUCTURE('2xwkcVNVAc$hva9FrLhJ_r',$,$,$,(#20),#30);\n\
#32=IFCRELAGGREGATES('2fJo69Ck7R4Btr8UBs7FS7',$,$,$,#30,(#31));\n",
        one_wall()
    )
}

/// Wall #20 whose OwnerHistory (argument 1) is person #60.
fn owned_wall() -> String {
    format!(
        "{PLACE}#60=IFCPERSON($,'Doe',$,$,$,$,$,$);\n#20=IFCWALL('2$j33ZyXOivikASDTyPhQz',#60,'Wall A',$,$,#14,$,$,$);\n"
    )
}

/// Wall #20 plus child placement #30 (PlacementRelTo = #14) and door #33, a part of the wall,
/// placed by #30.
fn wall_with_child_placement() -> String {
    format!(
        "{}#30=IFCLOCALPLACEMENT(#14,#31);\n\
#31=IFCAXIS2PLACEMENT3D(#32,#11,#12);\n\
#32=IFCCARTESIANPOINT((2.,0.,0.));\n\
#33=IFCDOOR('259ehi$w8BYy87dvani2xj',$,'Door',$,$,#30,$,$,$);\n\
#34=IFCRELAGGREGATES('1PART00000000000000000',$,$,$,#20,(#33));\n",
        one_wall()
    )
}

/// Wall #20 plus column #42 whose axis placement #40 shares point #10 with the wall's axis.
fn wall_with_shared_point() -> String {
    format!(
        "{}#40=IFCAXIS2PLACEMENT3D(#10,#11,#12);\n\
#41=IFCLOCALPLACEMENT($,#40);\n\
#42=IFCCOLUMN('2o6S5HbrIFdNDOlC87Q$se',$,'Col',$,$,#41,$,$,$);\n",
        one_wall()
    )
}

/// 2D world: wall #20 placed at 2D point (1,2) with direction (1,0).
fn two_d_wall() -> String {
    "#10=IFCCARTESIANPOINT((1.,2.));\n\
#12=IFCDIRECTION((1.,0.));\n\
#13=IFCAXIS2PLACEMENT2D(#10,#12);\n\
#14=IFCLOCALPLACEMENT($,#13);\n\
#20=IFCWALL('2$j33ZyXOivikASDTyPhQz',$,'Wall A',$,$,#14,$,$,$);\n"
        .to_string()
}

/// Wall #20 with only 3 arguments (GlobalId, OwnerHistory, Name).
fn short_wall() -> String {
    format!("{PLACE}#20=IFCWALL('2$j33ZyXOivikASDTyPhQz',$,'Wall A');\n")
}

/// Wall #20 whose ObjectPlacement is `$`.
fn wall_without_placement() -> String {
    format!("{PLACE}#20=IFCWALL('2$j33ZyXOivikASDTyPhQz',$,'Wall A',$,$,$,$,$,$);\n")
}

// ------------------------------------------------------------------ helpers

fn ent(f: &StepFile, id: EntityId) -> &Entity {
    f.get(id).unwrap_or_else(|| panic!("entity #{id} missing"))
}

fn coords(f: &StepFile, point: EntityId) -> Vec<f64> {
    ent(f, point)
        .arg(0)
        .and_then(Value::as_list)
        .expect("point has a coordinate list")
        .iter()
        .map(|v| v.as_f64().expect("coordinate is a number"))
        .collect()
}

fn product_placement(f: &StepFile, product: EntityId) -> EntityId {
    ent(f, product)
        .ref_at(5)
        .expect("product has ObjectPlacement")
}

/// Location of local placement `p`: its axis placement's location point.
fn placement_coords(f: &StepFile, p: EntityId) -> Vec<f64> {
    let axis = ent(f, p).ref_at(1).expect("RelativePlacement");
    let pt = ent(f, axis).ref_at(0).expect("Location");
    coords(f, pt)
}

fn product_coords(f: &StepFile, product: EntityId) -> Vec<f64> {
    placement_coords(f, product_placement(f, product))
}

fn close(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| (g - w).abs() <= 1e-9 * g.abs().max(w.abs()).max(1.0))
}

/// (relationship, set) of the first IFCRELDEFINESBYPROPERTIES relating `obj` to an IFCPROPERTYSET named `pset`.
fn pset_of(f: &StepFile, obj: EntityId, pset: &str) -> Option<(EntityId, EntityId)> {
    for rel in f.of_type("IFCRELDEFINESBYPROPERTIES") {
        let Some(objs) = rel.list_at(4) else { continue };
        if !objs.iter().any(|v| v.as_ref_id() == Some(obj)) {
            continue;
        }
        let Some(set) = rel.ref_at(5).and_then(|s| f.get(s)) else {
            continue;
        };
        if set.is("IFCPROPERTYSET") && set.str_at(2) == Some(pset) {
            return Some((rel.id, set.id));
        }
    }
    None
}

/// Whole NominalValue (argument 2) of property `name` in `pset` of `obj`.
fn nominal(f: &StepFile, obj: EntityId, pset: &str, name: &str) -> Option<Value> {
    let (_, set) = pset_of(f, obj, pset)?;
    ent(f, set)
        .list_at(4)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_ref_id().and_then(|p| f.get(p)))
        .find(|p| p.str_at(0) == Some(name))
        .and_then(|p| p.arg(2).cloned())
}

fn prop_names(f: &StepFile, set: EntityId) -> Vec<String> {
    ent(f, set)
        .list_at(4)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_ref_id().and_then(|p| f.get(p)))
        .filter_map(|p| p.str_at(0).map(str::to_string))
        .collect()
}

fn typed(name: &str, v: Value) -> Value {
    Value::Typed(name.to_string(), Box::new(v))
}

fn guid_ok(s: &str) -> bool {
    s.len() == 22 && plumb_ifc::global_id_to_u128(s).is_some()
}

fn rename(id: EntityId, v: &str) -> EditOp {
    EditOp::SetName {
        id,
        value: Some(v.to_string()),
    }
}

fn set_prop(id: EntityId, pset: &str, name: &str, value: PropertyValue) -> EditOp {
    EditOp::SetProperty {
        id,
        pset: pset.to_string(),
        name: name.to_string(),
        value,
    }
}

fn remove_prop(id: EntityId, pset: &str, name: &str) -> EditOp {
    EditOp::RemoveProperty {
        id,
        pset: pset.to_string(),
        name: name.to_string(),
    }
}

fn mv(id: EntityId, delta: [f64; 3]) -> EditOp {
    EditOp::Move { id, delta }
}

fn expect_err(r: Result<Changeset, EditError>) -> EditError {
    match r {
        Ok(c) => panic!("expected an error, got {c:?}"),
        Err(e) => e,
    }
}

/// One of every op kind, all targeting `id`.
fn all_ops(id: EntityId) -> Vec<EditOp> {
    vec![
        EditOp::SetName {
            id,
            value: Some("x".into()),
        },
        EditOp::SetDescription {
            id,
            value: Some("x".into()),
        },
        EditOp::SetObjectType {
            id,
            value: Some("x".into()),
        },
        EditOp::SetTag {
            id,
            value: Some("x".into()),
        },
        EditOp::Move {
            id,
            delta: [1.0, 0.0, 0.0],
        },
        EditOp::SetProperty {
            id,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Int(1),
        },
        EditOp::RemoveProperty {
            id,
            pset: "P".into(),
            name: "N".into(),
        },
        EditOp::Delete { id },
    ]
}

/// Checks `c` against the definitions of added, removed and modified, using `before` and `after`.
fn assert_changeset_matches(before: &StepFile, after: &StepFile, c: &Changeset) {
    let mut all: Vec<EntityId> = before
        .iter()
        .map(|e| e.id)
        .chain(after.iter().map(|e| e.id))
        .collect();
    all.sort_unstable();
    all.dedup();
    let (mut added, mut removed, mut modified) = (Vec::new(), Vec::new(), Vec::new());
    for id in all {
        match (before.get(id), after.get(id)) {
            (None, Some(_)) => added.push(id),
            (Some(_), None) => removed.push(id),
            (Some(a), Some(b)) if a != b => modified.push(id),
            _ => {}
        }
    }
    assert_eq!(c.added, added, "added");
    assert_eq!(c.modified, modified, "modified");
    assert_eq!(c.removed, removed, "removed");
}

fn strictly_ascending(v: &[EntityId]) -> bool {
    v.windows(2).all(|w| w[0] < w[1])
}

// ------------------------------------------------------- undo / redo / history

#[test]
fn apply_then_undo_restores_original_file_exactly() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[rename(20, "Renamed")]).expect("apply");
    assert_ne!(ed.file(), &original);
    ed.undo().expect("undo available");
    assert_eq!(ed.file(), &original);
}

#[test]
fn undo_then_redo_restores_state_right_after_apply() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "X")]).expect("apply");
    let after = ed.file().clone();
    ed.undo().expect("undo");
    ed.redo().expect("redo");
    assert_eq!(ed.file(), &after);
}

#[test]
fn new_editor_has_empty_history_and_wraps_the_file_unchanged() {
    let original = model(&one_wall());
    let ed = Editor::new(original.clone());
    assert_eq!(ed.file(), &original);
    assert!(!ed.can_undo());
    assert!(!ed.can_redo());
    assert_eq!(ed.undo_len(), 0);
    assert_eq!(ed.redo_len(), 0);
}

#[test]
fn undo_returns_none_when_nothing_to_undo() {
    let mut ed = Editor::new(model(&one_wall()));
    assert!(ed.undo().is_none());
}

#[test]
fn redo_returns_none_when_nothing_was_undone() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "X")]).expect("apply");
    assert!(ed.redo().is_none());
}

#[test]
fn can_undo_and_can_redo_flags_follow_history() {
    let mut ed = Editor::new(model(&one_wall()));
    assert!(!ed.can_undo() && !ed.can_redo());
    ed.apply(&[rename(20, "X")]).expect("apply");
    assert!(ed.can_undo() && !ed.can_redo());
    ed.undo().expect("undo");
    assert!(!ed.can_undo() && ed.can_redo());
}

#[test]
fn undo_len_and_redo_len_count_transactions() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "A")]).expect("apply 1");
    ed.apply(&[rename(20, "B")]).expect("apply 2");
    assert_eq!((ed.undo_len(), ed.redo_len()), (2, 0));
    ed.undo().expect("undo");
    assert_eq!((ed.undo_len(), ed.redo_len()), (1, 1));
}

#[test]
fn new_apply_clears_the_redo_stack() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "A")]).expect("apply A");
    ed.undo().expect("undo");
    assert_eq!(ed.redo_len(), 1);
    ed.apply(&[rename(20, "B")]).expect("apply B");
    assert_eq!(ed.redo_len(), 0);
    assert!(!ed.can_redo());
    assert!(ed.redo().is_none());
}

#[test]
fn repeated_undo_walks_back_to_the_original_then_stops() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[rename(20, "A")]).expect("1");
    ed.apply(&[rename(20, "B")]).expect("2");
    ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("3");
    assert_eq!(ed.undo_len(), 3);
    assert!(ed.undo().is_some());
    assert!(ed.undo().is_some());
    assert!(ed.undo().is_some());
    assert!(ed.undo().is_none());
    assert_eq!(ed.file(), &original);
}

#[test]
fn undo_after_delete_from_middle_restores_iteration_order() {
    let original = model(&three_walls());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[EditOp::Delete { id: 21 }])
        .expect("delete middle");
    assert!(!ed.file().contains(21));
    ed.undo().expect("undo");
    assert_eq!(ed.file(), &original);
    let order: Vec<EntityId> = ed.file().iter().map(|e| e.id).collect();
    let before: Vec<EntityId> = original.iter().map(|e| e.id).collect();
    assert_eq!(order, before);
}

#[test]
fn undo_then_redo_then_undo_round_trips_after_delete() {
    let original = model(&containment());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[EditOp::Delete { id: 20 }]).expect("apply");
    let after = ed.file().clone();
    ed.undo().expect("undo");
    ed.redo().expect("redo");
    assert_eq!(ed.file(), &after);
    ed.undo().expect("undo again");
    assert_eq!(ed.file(), &original);
}

#[test]
fn empty_ops_returns_empty_changeset_and_records_nothing() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    let c = ed.apply(&[]).expect("empty apply is Ok");
    assert_eq!(c, Changeset::default());
    assert_eq!(ed.undo_len(), 0);
    assert!(!ed.can_undo());
    assert_eq!(ed.file(), &original);
}

#[test]
fn undo_changeset_is_the_reverse_of_the_apply_changeset() {
    let before = model(&wall_with_pset());
    let mut ed = Editor::new(before.clone());
    let c = ed
        .apply(&[
            set_prop(20, "Pset_New", "Flag", PropertyValue::Bool(true)),
            rename(20, "Z"),
        ])
        .expect("apply");
    let after = ed.file().clone();
    let u = ed.undo().expect("undo");
    assert_eq!(u.removed, c.added);
    assert_eq!(u.added, c.removed);
    assert_eq!(u.modified, c.modified);
    assert_changeset_matches(&after, &before, &u);
}

#[test]
fn redo_changeset_equals_apply_changeset() {
    let mut ed = Editor::new(model(&wall_with_pset()));
    let c = ed
        .apply(&[set_prop(20, "Pset_New", "Flag", PropertyValue::Bool(true))])
        .expect("apply");
    ed.undo().expect("undo");
    let r = ed.redo().expect("redo");
    assert_eq!(r, c);
}

#[test]
fn undo_of_delete_reports_restored_entity_as_added() {
    let before = model(&containment());
    let mut ed = Editor::new(before.clone());
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert_eq!(c.removed, vec![20]);
    assert_eq!(c.modified, vec![31]);
    let after = ed.file().clone();
    let u = ed.undo().expect("undo");
    assert_eq!(u.added, vec![20]);
    assert_eq!(u.modified, vec![31]);
    assert!(u.removed.is_empty());
    assert_changeset_matches(&after, &before, &u);
}

#[test]
fn undo_of_property_set_creation_restores_file_and_property_is_gone() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "FireRating",
        PropertyValue::Text("90".into()),
    )])
    .expect("apply");
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "FireRating").is_some());
    ed.undo().expect("undo");
    assert_eq!(ed.file(), &original);
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "FireRating").is_none());
}

#[test]
fn into_file_returns_the_current_state_after_apply() {
    let mut expected_ed = Editor::new(model(&one_wall()));
    expected_ed.apply(&[rename(20, "Q")]).expect("apply");
    let expected = expected_ed.file().clone();

    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "Q")]).expect("apply");
    assert_eq!(ed.into_file(), expected);
}

// ------------------------------------------------------------------ atomicity

#[test]
fn second_op_not_found_rolls_back_the_first_op() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[rename(20, "Changed"), rename(999, "Nope")]));
    assert!(matches!(err, EditError::NotFound(999)));
    assert_eq!(ed.file(), &original);
    assert_eq!(ent(ed.file(), 20).str_at(2), Some("Wall A"));
}

#[test]
fn failing_transaction_after_delete_restores_entity_in_place() {
    let original = model(&two_walls());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[EditOp::Delete { id: 20 }, mv(10, [1.0, 0.0, 0.0])]));
    assert!(matches!(err, EditError::NotRooted(10)));
    assert!(ed.file().contains(20));
    assert_eq!(ed.file(), &original);
}

#[test]
fn failing_apply_adds_no_undo_entry() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "A")]).expect("first apply");
    let _ = expect_err(ed.apply(&[rename(20, "B"), EditOp::Delete { id: 999 }]));
    assert_eq!(ed.undo_len(), 1);
}

#[test]
fn failing_apply_keeps_redo_stack_intact() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "A")]).expect("apply");
    ed.undo().expect("undo");
    let _ = expect_err(ed.apply(&[rename(20, "B"), rename(999, "C")]));
    assert!(ed.can_redo());
    assert!(ed.redo().is_some());
}

#[test]
fn rollback_of_property_creation_when_later_op_is_invalid() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[
        set_prop(20, "Pset_WallCommon", "FireRating", PropertyValue::Int(90)),
        remove_prop(20, "Pset_Missing", "Nope"),
    ]));
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &original);
    assert!(!ed.can_undo());
}

// ---------------------------------------------------------------- changesets

#[test]
fn changeset_matches_before_after_definitions_for_rename() {
    let before = model(&one_wall());
    let mut ed = Editor::new(before.clone());
    let c = ed.apply(&[rename(20, "Z")]).expect("apply");
    assert_changeset_matches(&before, ed.file(), &c);
    assert_eq!(c.modified, vec![20]);
    assert!(c.added.is_empty() && c.removed.is_empty());
}

#[test]
fn changeset_lists_are_sorted_ascending_even_when_ops_touch_later_ids_first() {
    let mut ed = Editor::new(model(&two_walls()));
    let c = ed
        .apply(&[rename(21, "B2"), rename(20, "A2")])
        .expect("apply");
    assert_eq!(c.modified, vec![20, 21]);
    assert!(strictly_ascending(&c.modified));
}

#[test]
fn changeset_lists_are_sorted_and_disjoint_for_mixed_transaction() {
    let mut ed = Editor::new(model(&two_walls_shared_pset()));
    let c = ed
        .apply(&[
            set_prop(20, "Pset_WallCommon", "Width", PropertyValue::Real(9.0)),
            rename(21, "Mixed"),
        ])
        .expect("apply");
    assert!(strictly_ascending(&c.added));
    assert!(strictly_ascending(&c.modified));
    assert!(strictly_ascending(&c.removed));
    for id in &c.added {
        assert!(!c.modified.contains(id) && !c.removed.contains(id));
    }
    for id in &c.modified {
        assert!(!c.removed.contains(id));
    }
}

#[test]
fn no_op_same_value_yields_empty_changeset() {
    let mut ed = Editor::new(model(&one_wall()));
    let c = ed.apply(&[rename(20, "Wall A")]).expect("apply");
    assert_eq!(c, Changeset::default());
}

#[test]
fn set_then_revert_inside_one_transaction_is_not_modified() {
    let mut ed = Editor::new(model(&one_wall()));
    let c = ed
        .apply(&[rename(20, "Other"), rename(20, "Wall A")])
        .expect("apply");
    assert_eq!(c, Changeset::default());
}

#[test]
fn same_entity_edited_twice_is_listed_once_in_modified() {
    let mut ed = Editor::new(model(&one_wall()));
    let c = ed
        .apply(&[
            rename(20, "A"),
            EditOp::SetDescription {
                id: 20,
                value: Some("d".into()),
            },
        ])
        .expect("apply");
    assert_eq!(c.modified, vec![20]);
}

#[test]
fn delete_changeset_lists_removed_and_modified_relationship() {
    let mut ed = Editor::new(model(&containment()));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert_eq!(c.removed, vec![20]);
    assert_eq!(c.modified, vec![31]);
    assert!(c.added.is_empty());
}

#[test]
fn changeset_serializes_with_added_modified_removed_arrays() {
    let mut ed = Editor::new(model(&containment()));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    let v = serde_json::to_value(&c).expect("serialize");
    assert_eq!(v["removed"], serde_json::json!([20]));
    assert_eq!(v["modified"], serde_json::json!([31]));
    assert_eq!(v["added"], serde_json::json!([]));
}

#[test]
fn move_unshared_changeset_adds_axis_and_point_and_modifies_placement() {
    let before = model(&one_wall());
    let mut ed = Editor::new(before.clone());
    let c = ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    assert_eq!(c.added.len(), 2, "new axis placement and new point");
    assert_eq!(c.modified, vec![14]);
    assert!(c.removed.is_empty());
    assert_changeset_matches(&before, ed.file(), &c);
}

#[test]
fn set_property_new_set_changeset_adds_set_relationship_and_property() {
    let mut ed = Editor::new(model(&one_wall()));
    let c = ed
        .apply(&[set_prop(
            20,
            "Pset_WallCommon",
            "FireRating",
            PropertyValue::Text("90".into()),
        )])
        .expect("apply");
    assert_eq!(c.added.len(), 3);
    assert!(c.modified.is_empty());
    assert!(c.removed.is_empty());
}

// ------------------------------------------------------------- EditOp / JSON

#[test]
fn json_move_form_deserializes_to_move() {
    let op: EditOp =
        serde_json::from_str(r#"{"op":"move","id":12,"delta":[1.0,0.0,0.0]}"#).expect("parse");
    assert_eq!(
        op,
        EditOp::Move {
            id: 12,
            delta: [1.0, 0.0, 0.0]
        }
    );
}

#[test]
fn json_move_form_serializes_to_documented_shape() {
    let op = EditOp::Move {
        id: 12,
        delta: [1.0, 0.0, 0.0],
    };
    let v = serde_json::to_value(&op).expect("serialize");
    assert_eq!(
        v,
        serde_json::json!({"op":"move","id":12,"delta":[1.0,0.0,0.0]})
    );
}

#[test]
fn json_set_property_form_with_text_value_deserializes() {
    let op: EditOp = serde_json::from_str(
        r#"{"op":"set_property","id":12,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}"#,
    )
    .expect("parse");
    assert_eq!(
        op,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_WallCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("90".into()),
        }
    );
}

#[test]
fn json_set_name_null_deserializes_to_none() {
    let op: EditOp =
        serde_json::from_str(r#"{"op":"set_name","id":12,"value":null}"#).expect("parse");
    assert_eq!(
        op,
        EditOp::SetName {
            id: 12,
            value: None
        }
    );
}

#[test]
fn json_set_tag_form_deserializes() {
    let op: EditOp =
        serde_json::from_str(r#"{"op":"set_tag","id":1,"value":"T1"}"#).expect("parse");
    assert_eq!(
        op,
        EditOp::SetTag {
            id: 1,
            value: Some("T1".into())
        }
    );
}

#[test]
fn json_remove_property_form_deserializes() {
    let op: EditOp =
        serde_json::from_str(r#"{"op":"remove_property","id":1,"pset":"P","name":"N"}"#)
            .expect("parse");
    assert_eq!(
        op,
        EditOp::RemoveProperty {
            id: 1,
            pset: "P".into(),
            name: "N".into()
        }
    );
}

#[test]
fn json_delete_form_deserializes() {
    let op: EditOp = serde_json::from_str(r#"{"op":"delete","id":3}"#).expect("parse");
    assert_eq!(op, EditOp::Delete { id: 3 });
}

#[test]
fn json_unknown_op_tag_is_rejected() {
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"explode","id":1}"#).is_err());
}

#[test]
fn json_property_value_true_is_bool() {
    let v: PropertyValue = serde_json::from_str("true").expect("parse");
    assert_eq!(v, PropertyValue::Bool(true));
}

#[test]
fn json_property_value_integer_is_int() {
    let v: PropertyValue = serde_json::from_str("3").expect("parse");
    assert_eq!(v, PropertyValue::Int(3));
}

#[test]
fn json_property_value_fraction_is_real() {
    let v: PropertyValue = serde_json::from_str("3.5").expect("parse");
    assert_eq!(v, PropertyValue::Real(3.5));
}

#[test]
fn json_property_value_string_is_text() {
    let v: PropertyValue = serde_json::from_str("\"x\"").expect("parse");
    assert_eq!(v, PropertyValue::Text("x".into()));
}

#[test]
fn json_property_value_serializes_untagged() {
    assert_eq!(
        serde_json::to_value(PropertyValue::Bool(true)).unwrap(),
        serde_json::json!(true)
    );
    assert_eq!(
        serde_json::to_value(PropertyValue::Int(3)).unwrap(),
        serde_json::json!(3)
    );
    assert_eq!(
        serde_json::to_value(PropertyValue::Real(3.5)).unwrap(),
        serde_json::json!(3.5)
    );
    assert_eq!(
        serde_json::to_value(PropertyValue::Text("x".into())).unwrap(),
        serde_json::json!("x")
    );
}

// ----------------------------------------------------- Set* attribute writes

#[test]
fn set_name_writes_string_to_argument_two() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[rename(20, "New name")]).expect("apply");
    assert_eq!(
        ent(ed.file(), 20).arg(2),
        Some(&Value::String("New name".into()))
    );
}

#[test]
fn set_name_none_writes_null() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[EditOp::SetName {
        id: 20,
        value: None,
    }])
    .expect("apply");
    assert_eq!(ent(ed.file(), 20).arg(2), Some(&Value::Null));
}

#[test]
fn set_description_writes_argument_three() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[EditOp::SetDescription {
        id: 20,
        value: Some("desc".into()),
    }])
    .expect("apply");
    assert_eq!(
        ent(ed.file(), 20).arg(3),
        Some(&Value::String("desc".into()))
    );
}

#[test]
fn set_tag_writes_argument_seven() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[EditOp::SetTag {
        id: 20,
        value: Some("W-01".into()),
    }])
    .expect("apply");
    assert_eq!(
        ent(ed.file(), 20).arg(7),
        Some(&Value::String("W-01".into()))
    );
}

#[test]
fn set_attribute_changes_only_the_target_argument() {
    let original = model(&one_wall());
    let mut expected = ent(&original, 20).clone();
    expected.args[2] = Value::String("Z".into());
    let mut ed = Editor::new(original);
    ed.apply(&[rename(20, "Z")]).expect("apply");
    assert_eq!(ent(ed.file(), 20), &expected);
}

#[test]
fn set_tag_on_entity_with_too_few_arguments_is_invalid() {
    let mut ed = Editor::new(model(&short_wall()));
    let err = expect_err(ed.apply(&[EditOp::SetTag {
        id: 20,
        value: Some("T".into()),
    }]));
    assert!(matches!(err, EditError::Invalid(_)));
}

#[test]
fn set_object_type_on_entity_with_too_few_arguments_is_invalid() {
    let mut ed = Editor::new(model(&short_wall()));
    let err = expect_err(ed.apply(&[EditOp::SetObjectType {
        id: 20,
        value: None,
    }]));
    assert!(matches!(err, EditError::Invalid(_)));
}

#[test]
fn set_description_on_entity_with_too_few_arguments_is_invalid() {
    let mut ed = Editor::new(model(&short_wall()));
    let err = expect_err(ed.apply(&[EditOp::SetDescription {
        id: 20,
        value: None,
    }]));
    assert!(matches!(err, EditError::Invalid(_)));
}

#[test]
fn set_name_within_available_arguments_succeeds_on_short_entity() {
    let mut ed = Editor::new(model(&short_wall()));
    ed.apply(&[rename(20, "Short")]).expect("apply");
    assert_eq!(
        ent(ed.file(), 20).arg(2),
        Some(&Value::String("Short".into()))
    );
}

// ------------------------------------------------------------------- Move

#[test]
fn move_unshared_placement_moves_product_by_delta() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[mv(20, [1.5, -2.0, 0.25])]).expect("move");
    assert!(close(&product_coords(ed.file(), 20), &[1.5, -2.0, 0.25]));
}

#[test]
fn move_adds_offset_to_existing_location() {
    let data = one_wall().replace(
        "#10=IFCCARTESIANPOINT((0.,0.,0.));",
        "#10=IFCCARTESIANPOINT((1.,2.,3.));",
    );
    let mut ed = Editor::new(model(&data));
    ed.apply(&[mv(20, [1.0, 1.0, 1.0])]).expect("move");
    assert!(close(&product_coords(ed.file(), 20), &[2.0, 3.0, 4.0]));
}

#[test]
fn move_twice_in_one_transaction_accumulates() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[mv(20, [1.0, 0.0, 0.0]), mv(20, [0.0, 2.0, 0.0])])
        .expect("move");
    assert!(close(&product_coords(ed.file(), 20), &[1.0, 2.0, 0.0]));
}

#[test]
fn move_creates_new_axis_placement_that_copies_directions() {
    let original = model(&one_wall());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    let new_axis = ent(ed.file(), 14)
        .ref_at(1)
        .expect("P points at a placement");
    assert_ne!(new_axis, 13, "P must point at a new axis placement");
    let old = ent(&original, 13);
    assert_eq!(ent(ed.file(), new_axis).args[1], old.args[1]);
    assert_eq!(ent(ed.file(), new_axis).args[2], old.args[2]);
}

#[test]
fn move_leaves_original_point_value_unchanged_on_unshared_placement() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[mv(20, [1.0, 2.0, 3.0])]).expect("move");
    assert!(close(&coords(ed.file(), 10), &[0.0, 0.0, 0.0]));
}

#[test]
fn move_shared_placement_gives_product_its_own_copy() {
    let mut ed = Editor::new(model(&two_walls()));
    ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    assert!(close(&product_coords(ed.file(), 20), &[1.0, 0.0, 0.0]));
    assert!(close(&product_coords(ed.file(), 21), &[0.0, 0.0, 0.0]));
    assert_ne!(product_placement(ed.file(), 20), 14);
    assert_eq!(product_placement(ed.file(), 21), 14);
}

#[test]
fn move_shared_placement_leaves_shared_placement_entity_unchanged() {
    let original = model(&two_walls());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    assert_eq!(ent(ed.file(), 14), ent(&original, 14));
}

#[test]
fn move_shared_placement_changeset_adds_three_and_modifies_only_the_moved_product() {
    let before = model(&two_walls());
    let mut ed = Editor::new(before.clone());
    let c = ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    assert_eq!(
        c.added.len(),
        3,
        "placement copy, new axis placement, new point"
    );
    assert_eq!(c.modified, vec![20]);
    assert!(c.removed.is_empty());
    assert_changeset_matches(&before, ed.file(), &c);
}

#[test]
fn move_child_placement_relative_to_parent_follows_the_parent() {
    let original = model(&wall_with_child_placement());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[mv(20, [1.0, 0.0, 0.0])]).expect("move");
    assert!(close(&product_coords(ed.file(), 20), &[1.0, 0.0, 0.0]));
    // The child's PlacementRelTo is still the parent #14, and the child placement itself is untouched.
    assert_eq!(ent(ed.file(), 20).ref_at(5), Some(14));
    assert_eq!(ent(ed.file(), 30).ref_at(0), Some(14));
    assert_eq!(ent(ed.file(), 30), ent(&original, 30));
}

#[test]
fn move_never_mutates_a_shared_cartesian_point() {
    let mut ed = Editor::new(model(&wall_with_shared_point()));
    ed.apply(&[mv(20, [0.0, 3.0, 0.0])]).expect("move");
    assert!(close(&coords(ed.file(), 10), &[0.0, 0.0, 0.0]));
    assert!(close(&product_coords(ed.file(), 42), &[0.0, 0.0, 0.0]));
    assert!(close(&product_coords(ed.file(), 20), &[0.0, 3.0, 0.0]));
}

#[test]
fn move_2d_location_with_zero_z_delta_keeps_two_coordinates() {
    let mut ed = Editor::new(model(&two_d_wall()));
    ed.apply(&[mv(20, [1.0, 2.0, 0.0])]).expect("move");
    let got = product_coords(ed.file(), 20);
    assert_eq!(got.len(), 2, "2D location keeps two coordinates");
    assert!(close(&got, &[2.0, 4.0]));
}

#[test]
fn move_2d_location_with_nonzero_z_delta_is_invalid() {
    let original = model(&two_d_wall());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[mv(20, [1.0, 2.0, 3.0])]));
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &original);
}

#[test]
fn move_product_without_object_placement_is_no_placement() {
    let original = model(&wall_without_placement());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[mv(20, [1.0, 0.0, 0.0])]));
    assert!(matches!(err, EditError::NoPlacement(20)));
    assert_eq!(ed.file(), &original);
}

#[test]
fn move_placement_that_is_not_a_local_placement_is_no_placement() {
    let data = one_wall().replace(
        "#14=IFCLOCALPLACEMENT($,#13);",
        "#14=IFCGRIDPLACEMENT($,#13);",
    );
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[mv(20, [1.0, 0.0, 0.0])]));
    assert!(matches!(err, EditError::NoPlacement(20)));
}

#[test]
fn move_placement_whose_relative_placement_is_a_point_is_no_placement() {
    let data = one_wall().replace(
        "#14=IFCLOCALPLACEMENT($,#13);",
        "#14=IFCLOCALPLACEMENT($,#10);",
    );
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[mv(20, [1.0, 0.0, 0.0])]));
    assert!(matches!(err, EditError::NoPlacement(20)));
}

#[test]
fn move_axis_placement_whose_location_is_not_a_point_is_no_placement() {
    let data = one_wall().replace(
        "#13=IFCAXIS2PLACEMENT3D(#10,#11,#12);",
        "#13=IFCAXIS2PLACEMENT3D(#11,#11,#12);",
    );
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[mv(20, [1.0, 0.0, 0.0])]));
    assert!(matches!(err, EditError::NoPlacement(20)));
}

#[test]
fn set_property_works_on_element_without_placement() {
    let mut ed = Editor::new(model(&wall_without_placement()));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "FireRating",
        PropertyValue::Text("60".into()),
    )])
    .expect("property edits do not need a placement");
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "FireRating").is_some());
}

// ------------------------------------------------------------- SetProperty

#[test]
fn set_property_creates_set_relationship_and_property_with_documented_shape() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "FireRating",
        PropertyValue::Text("90".into()),
    )])
    .expect("apply");
    let f = ed.file();
    let (rel, set) = pset_of(f, 20, "Pset_WallCommon").expect("set created");
    assert!(ent(f, rel).is("IFCRELDEFINESBYPROPERTIES"));
    assert!(ent(f, set).is("IFCPROPERTYSET"));
    assert_eq!(ent(f, rel).list_at(4), Some(&[Value::Ref(20)][..]));
    assert_eq!(ent(f, rel).ref_at(5), Some(set));
    assert_eq!(ent(f, set).str_at(2), Some("Pset_WallCommon"));
    assert_eq!(ent(f, set).arg(3), Some(&Value::Null));
    let prop = ent(f, set)
        .ref_at(4)
        .or_else(|| ent(f, set).list_at(4).and_then(|l| l[0].as_ref_id()))
        .expect("property");
    assert_eq!(
        ent(f, prop).args,
        vec![
            Value::String("FireRating".into()),
            Value::Null,
            typed("IFCLABEL", Value::String("90".into())),
            Value::Null,
        ]
    );
}

#[test]
fn set_property_new_relationship_has_null_name_and_description() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(20, "Pset_WallCommon", "A", PropertyValue::Int(1))])
        .expect("apply");
    let (rel, _) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("set");
    assert_eq!(ent(ed.file(), rel).arg(2), Some(&Value::Null));
    assert_eq!(ent(ed.file(), rel).arg(3), Some(&Value::Null));
}

#[test]
fn set_property_new_set_uses_element_owner_history() {
    let mut ed = Editor::new(model(&owned_wall()));
    ed.apply(&[set_prop(20, "Pset_WallCommon", "A", PropertyValue::Int(1))])
        .expect("apply");
    let (rel, set) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("set");
    assert_eq!(ent(ed.file(), set).arg(1), Some(&Value::Ref(60)));
    assert_eq!(ent(ed.file(), rel).arg(1), Some(&Value::Ref(60)));
}

#[test]
fn set_property_new_set_on_element_without_owner_uses_null_owner() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(20, "Pset_WallCommon", "A", PropertyValue::Int(1))])
        .expect("apply");
    let (rel, set) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("set");
    assert_eq!(ent(ed.file(), set).arg(1), Some(&Value::Null));
    assert_eq!(ent(ed.file(), rel).arg(1), Some(&Value::Null));
}

#[test]
fn set_property_new_global_ids_are_22_valid_characters_and_unique() {
    let mut ed = Editor::new(model(&two_walls()));
    ed.apply(&[set_prop(20, "Pset_A", "X", PropertyValue::Int(1))])
        .expect("a");
    ed.apply(&[set_prop(21, "Pset_B", "X", PropertyValue::Int(2))])
        .expect("b");
    ed.apply(&[set_prop(20, "Pset_C", "X", PropertyValue::Int(3))])
        .expect("c");
    let f = ed.file();
    let mut seen = HashSet::new();
    let mut count = 0;
    for e in f
        .iter()
        .filter(|e| e.is("IFCPROPERTYSET") || e.is("IFCRELDEFINESBYPROPERTIES"))
    {
        let g = e.str_at(0).expect("GlobalId");
        assert!(guid_ok(g), "bad GlobalId {g:?}");
        assert!(seen.insert(g.to_string()), "duplicate GlobalId {g:?}");
        count += 1;
    }
    assert_eq!(count, 6, "three sets and three relationships");
}

#[test]
fn set_property_updates_existing_value_in_place() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(
            20,
            "Pset_WallCommon",
            "Width",
            PropertyValue::Real(3.0),
        )])
        .expect("apply");
    assert_eq!(
        ent(ed.file(), 50).arg(2),
        Some(&typed("IFCLENGTHMEASURE", Value::Real(3.0)))
    );
    assert_eq!(c.modified, vec![50]);
    assert!(c.added.is_empty());
    assert!(c.removed.is_empty());
    assert_changeset_matches(&original, ed.file(), &c);
}

#[test]
fn set_property_adds_missing_property_to_existing_set() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(
            20,
            "Pset_WallCommon",
            "FireRating",
            PropertyValue::Text("90".into()),
        )])
        .expect("apply");
    let (_, set) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("set");
    assert_eq!(
        prop_names(ed.file(), set),
        vec!["Width".to_string(), "FireRating".to_string()]
    );
    assert!(close(
        &[nominal(ed.file(), 20, "Pset_WallCommon", "Width")
            .and_then(|v| v.as_f64())
            .unwrap()],
        &[2.5]
    ));
    assert_eq!(c.added.len(), 1);
    assert_eq!(c.modified, vec![51]);
    assert_changeset_matches(&original, ed.file(), &c);
}

#[test]
fn set_property_bool_is_encoded_as_ifc_boolean_enum() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(20, "Pset_T", "Flag", PropertyValue::Bool(true))])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_T", "Flag"),
        Some(typed("IFCBOOLEAN", Value::Enum("T".into())))
    );
}

#[test]
fn set_property_int_is_encoded_as_ifc_integer() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(20, "Pset_T", "Count", PropertyValue::Int(42))])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_T", "Count"),
        Some(typed("IFCINTEGER", Value::Integer(42)))
    );
}

#[test]
fn set_property_real_is_encoded_as_ifc_real() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(20, "Pset_T", "Area", PropertyValue::Real(2.5))])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_T", "Area"),
        Some(typed("IFCREAL", Value::Real(2.5)))
    );
}

#[test]
fn set_property_text_is_encoded_as_ifc_label() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(
        20,
        "Pset_T",
        "Rating",
        PropertyValue::Text("90".into()),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_T", "Rating"),
        Some(typed("IFCLABEL", Value::String("90".into())))
    );
}

#[test]
fn set_property_text_with_quote_survives_step_text_round_trip() {
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[set_prop(
        20,
        "Pset_T",
        "Owner",
        PropertyValue::Text("O'Brien".into()),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_T", "Owner"),
        Some(typed("IFCLABEL", Value::String("O'Brien".into())))
    );
    let text = ed.file().to_step_string();
    let back = StepFile::parse(text.as_bytes()).expect("reparse");
    assert_eq!(&back, ed.file());
}

#[test]
fn set_property_keeps_length_measure_type_when_real_replaces_real() {
    let mut ed = Editor::new(model(&wall_with_pset()));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Width",
        PropertyValue::Real(3.0),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(3.0)))
    );
}

#[test]
fn set_property_keeps_integer_type_when_int_replaces_integer() {
    let mut ed = Editor::new(model(&wall_with_value("Count", "IFCINTEGER(7)")));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Count",
        PropertyValue::Int(9),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Count"),
        Some(typed("IFCINTEGER", Value::Integer(9)))
    );
}

#[test]
fn set_property_keeps_boolean_type_when_bool_replaces_boolean() {
    let mut ed = Editor::new(model(&wall_with_value("Flag", "IFCBOOLEAN(.T.)")));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Flag",
        PropertyValue::Bool(false),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Flag"),
        Some(typed("IFCBOOLEAN", Value::Enum("F".into())))
    );
}

#[test]
fn set_property_keeps_label_type_when_text_replaces_text() {
    let mut ed = Editor::new(model(&wall_with_value("Mark", "IFCLABEL('a')")));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Mark",
        PropertyValue::Text("b".into()),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Mark"),
        Some(typed("IFCLABEL", Value::String("b".into())))
    );
}

#[test]
fn set_property_int_over_length_measure_is_stored_as_real() {
    let mut ed = Editor::new(model(&wall_with_pset()));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Width",
        PropertyValue::Int(3),
    )])
    .expect("apply");
    match nominal(ed.file(), 20, "Pset_WallCommon", "Width") {
        Some(Value::Typed(_, inner)) => assert_eq!(*inner, Value::Real(3.0)),
        other => panic!("unexpected value {other:?}"),
    }
}

#[test]
fn set_property_real_over_label_uses_real_encoding() {
    let mut ed = Editor::new(model(&wall_with_value("Mark", "IFCLABEL('x')")));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Mark",
        PropertyValue::Real(2.0),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Mark"),
        Some(typed("IFCREAL", Value::Real(2.0)))
    );
}

#[test]
fn set_property_shared_set_copy_on_write_keeps_other_element_value() {
    let original = model(&two_walls_shared_pset());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(
            20,
            "Pset_WallCommon",
            "Width",
            PropertyValue::Real(9.0),
        )])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 21, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(9.0)))
    );
    assert_eq!(ent(ed.file(), 52).list_at(4), Some(&[Value::Ref(21)][..]));
    assert_eq!(
        ent(ed.file(), 51),
        ent(&original, 51),
        "shared set itself is not mutated"
    );
    assert_eq!(
        c.added.len(),
        3,
        "copied set, copied property, new relationship"
    );
    assert_eq!(c.modified, vec![52]);
    assert_changeset_matches(&original, ed.file(), &c);
}

#[test]
fn set_property_shared_set_copy_gets_new_global_id() {
    let original = model(&two_walls_shared_pset());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "Width",
        PropertyValue::Real(9.0),
    )])
    .expect("apply");
    let (rel, set) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("copy");
    assert_ne!(set, 51);
    assert_ne!(rel, 52);
    assert_ne!(ent(ed.file(), set).str_at(0), ent(&original, 51).str_at(0));
    assert!(guid_ok(ent(ed.file(), set).str_at(0).expect("GlobalId")));
    assert!(guid_ok(ent(ed.file(), rel).str_at(0).expect("GlobalId")));
}

#[test]
fn set_property_on_shared_property_entity_creates_new_property_and_keeps_other_set() {
    let original = model(&shared_property_entity());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(20, "Pset_A", "Width", PropertyValue::Real(9.0))])
        .expect("apply");
    assert_eq!(
        ent(ed.file(), 50),
        ent(&original, 50),
        "shared property must not be mutated"
    );
    assert_eq!(
        nominal(ed.file(), 21, "Pset_B", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    assert_eq!(
        nominal(ed.file(), 20, "Pset_A", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(9.0)))
    );
    assert_eq!(c.added.len(), 1, "one new property entity");
    assert_eq!(c.modified, vec![51]);
}

#[test]
fn set_property_pset_name_match_is_case_sensitive() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(
            20,
            "pset_wallcommon",
            "Width",
            PropertyValue::Real(1.0),
        )])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    // Boss fix: a property created in a new set uses the default encoding, Real -> IFCREAL.
    assert_eq!(
        nominal(ed.file(), 20, "pset_wallcommon", "Width"),
        Some(typed("IFCREAL", Value::Real(1.0)))
    );
    assert_eq!(
        c.added.len(),
        3,
        "a new set is created, not the old one updated"
    );
}

#[test]
fn set_property_name_match_is_case_sensitive() {
    let mut ed = Editor::new(model(&wall_with_pset()));
    ed.apply(&[set_prop(
        20,
        "Pset_WallCommon",
        "width",
        PropertyValue::Text("x".into()),
    )])
    .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    assert_eq!(
        nominal(ed.file(), 20, "Pset_WallCommon", "width"),
        Some(typed("IFCLABEL", Value::String("x".into())))
    );
}

#[test]
fn set_property_chooses_relationship_by_pset_name() {
    let original = model(&wall_two_psets());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[set_prop(20, "Pset_B", "Width", PropertyValue::Real(7.0))])
        .expect("apply");
    assert_eq!(
        nominal(ed.file(), 20, "Pset_A", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    assert_eq!(
        nominal(ed.file(), 20, "Pset_B", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(7.0)))
    );
    assert_eq!(ent(ed.file(), 52), ent(&original, 52));
}

#[test]
fn set_property_new_set_leaves_existing_sets_untouched() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[set_prop(20, "Pset_Other", "A", PropertyValue::Bool(true))])
        .expect("apply");
    assert_eq!(ed.file().get(50), original.get(50));
    assert_eq!(ed.file().get(51), original.get(51));
    assert_eq!(ed.file().get(52), original.get(52));
    assert_eq!(c.added.len(), 3);
    assert!(c.modified.is_empty());
}

// ----------------------------------------------------------- RemoveProperty

#[test]
fn remove_property_removes_named_property_and_keeps_others() {
    let mut ed = Editor::new(model(&wall_with_two_props()));
    ed.apply(&[remove_prop(20, "Pset_WallCommon", "Width")])
        .expect("apply");
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "Width").is_none());
    let (_, set) = pset_of(ed.file(), 20, "Pset_WallCommon").expect("set still present");
    assert_eq!(prop_names(ed.file(), set), vec!["Height".to_string()]);
}

#[test]
fn remove_property_marks_set_modified_not_removed() {
    let original = model(&wall_with_two_props());
    let mut ed = Editor::new(original.clone());
    let c = ed
        .apply(&[remove_prop(20, "Pset_WallCommon", "Width")])
        .expect("apply");
    assert!(c.modified.contains(&51));
    assert!(!c.removed.contains(&51));
    assert!(!c.added.contains(&51));
    assert_changeset_matches(&original, ed.file(), &c);
}

#[test]
fn remove_property_shared_set_copy_on_write_keeps_other_element() {
    let original = model(&two_walls_shared_pset());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[remove_prop(20, "Pset_WallCommon", "Width")])
        .expect("apply");
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "Width").is_none());
    assert_eq!(
        nominal(ed.file(), 21, "Pset_WallCommon", "Width"),
        Some(typed("IFCLENGTHMEASURE", Value::Real(2.5)))
    );
    assert_eq!(ent(ed.file(), 52).list_at(4), Some(&[Value::Ref(21)][..]));
    assert_eq!(ent(ed.file(), 51), ent(&original, 51));
}

#[test]
fn remove_property_on_missing_set_is_invalid() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[remove_prop(20, "Pset_Missing", "Width")]));
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &original);
}

#[test]
fn remove_property_on_missing_property_is_invalid() {
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[remove_prop(20, "Pset_WallCommon", "Nope")]));
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &original);
}

#[test]
fn remove_property_on_element_without_any_set_is_invalid() {
    let mut ed = Editor::new(model(&one_wall()));
    let err = expect_err(ed.apply(&[remove_prop(20, "Pset_WallCommon", "Width")]));
    assert!(matches!(err, EditError::Invalid(_)));
}

#[test]
fn remove_property_failure_inside_transaction_rolls_back_earlier_removal() {
    let original = model(&wall_with_two_props());
    let mut ed = Editor::new(original.clone());
    let err = expect_err(ed.apply(&[
        remove_prop(20, "Pset_WallCommon", "Width"),
        remove_prop(20, "Pset_WallCommon", "Missing"),
    ]));
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &original);
}

#[test]
fn remove_property_undo_restores_the_property() {
    let original = model(&wall_with_two_props());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[remove_prop(20, "Pset_WallCommon", "Width")])
        .expect("apply");
    ed.undo().expect("undo");
    assert_eq!(ed.file(), &original);
    assert!(nominal(ed.file(), 20, "Pset_WallCommon", "Width").is_some());
}

// ------------------------------------------------------------------- Delete

#[test]
fn delete_removes_the_entity() {
    let mut ed = Editor::new(model(&one_wall()));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert!(!ed.file().contains(20));
    assert!(ed.file().get(20).is_none());
    // (v0.5.0) Placement #14 and what only it used (axis #13, point #10, directions #11, #12) go too.
    assert_eq!(c.removed, vec![10, 11, 12, 13, 14, 20]);
}

#[test]
fn delete_from_containment_list_keeps_relationship_for_other_members() {
    let original = model(&containment());
    let mut ed = Editor::new(original.clone());
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert!(ed.file().contains(31));
    assert_eq!(ent(ed.file(), 31).list_at(4), Some(&[Value::Ref(21)][..]));
    assert_eq!(c.removed, vec![20]);
    assert_eq!(c.modified, vec![31]);
    assert_changeset_matches(&original, ed.file(), &c);
}

#[test]
fn delete_emptying_containment_list_removes_the_relationship() {
    let mut ed = Editor::new(model(&containment_single()));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert!(
        !ed.file().contains(31),
        "relationship with an empty list is deleted"
    );
    assert!(ed.file().contains(30), "storey stays");
    assert_eq!(c.removed, vec![10, 11, 12, 13, 14, 20, 31]);
    assert!(c.modified.is_empty());
}

#[test]
fn delete_of_property_set_removes_relationship_that_pointed_at_it_directly() {
    let mut ed = Editor::new(model(&wall_with_pset()));
    let c = ed.apply(&[EditOp::Delete { id: 51 }]).expect("delete set");
    assert!(!ed.file().contains(51));
    assert!(
        !ed.file().contains(52),
        "relationship with direct reference to the set is deleted"
    );
    assert!(ed.file().contains(20), "the wall stays");
    assert!(c.removed.contains(&51) && c.removed.contains(&52));
}

#[test]
fn delete_of_rooted_set_deletes_the_relationship_that_refers_to_it_directly() {
    // Boss fix: #51 (IFCPROPERTYSET) is rooted; #52 refers to it directly at argument 5, so #52 is deleted too.
    // (v0.5.0) The properties #50 and #56, which nothing else uses, go with their set.
    let original = model(&wall_with_two_props());
    let mut ed = Editor::new(original.clone());
    let c = ed.apply(&[EditOp::Delete { id: 51 }]).expect("delete set");
    assert!(!ed.file().contains(51));
    assert!(!ed.file().contains(52));
    assert!(!ed.file().contains(50) && !ed.file().contains(56) && ed.file().contains(20));
    assert_eq!(c.removed, vec![50, 51, 52, 56]);
    assert!(c.added.is_empty() && c.modified.is_empty());
}

#[test]
fn delete_of_property_value_is_not_rooted_and_changes_nothing() {
    // #50 is an IFCPROPERTYSINGLEVALUE whose argument 0 is 'Width'. (v0.5.0) Its type can never have a
    // GlobalId, so the op is refused with NotRooted, checked before any change.
    let original = model(&wall_with_pset());
    let mut ed = Editor::new(original.clone());
    let err = ed.apply(&[EditOp::Delete { id: 50 }]).unwrap_err();
    assert!(
        matches!(err, EditError::NotRooted(50)),
        "gave {err:?}, expected NotRooted(50)"
    );
    assert_eq!(ed.file(), &original);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn delete_turns_direct_reference_in_non_relationship_into_null() {
    // Boss fix: the old target (#60, an IFCPERSON with $ at argument 0) is not rooted. Here #70 is not a
    // relationship and refers to wall #20 directly at argument 5, so deleting #20 sets that argument to $.
    let text = format!(
        "{}#70=IFCANNOTATION('3x5OoUBCX7mBEBDbBsXvVe',$,'Note',$,$,#20,$);\n",
        owned_wall()
    );
    let mut ed = Editor::new(model(&text));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete wall");
    assert!(!ed.file().contains(20));
    assert!(ed.file().contains(70));
    assert_eq!(ent(ed.file(), 70).arg(5), Some(&Value::Null));
    assert_eq!(c.removed, vec![10, 11, 12, 13, 14, 20]);
    assert_eq!(c.modified, vec![70]);
}

#[test]
fn delete_removes_placement_and_point_only_the_wall_used() {
    // (v0.5.0) The wall's placement chain is used by the wall alone, so it goes with the wall.
    let mut ed = Editor::new(model(&one_wall()));
    ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert!(!ed.file().contains(14));
    assert!(!ed.file().contains(13));
    assert!(!ed.file().contains(10));
}

#[test]
fn delete_cascades_through_relationships_that_become_empty() {
    let mut ed = Editor::new(model(&containment_with_aggregate()));
    let c = ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    assert!(!ed.file().contains(31), "containment emptied");
    assert!(
        !ed.file().contains(32),
        "aggregation emptied by the containment removal"
    );
    assert!(ed.file().contains(30));
    assert_eq!(c.removed, vec![10, 11, 12, 13, 14, 20, 31, 32]);
}

#[test]
fn delete_undo_restores_containment_membership_exactly() {
    let original = model(&containment());
    let mut ed = Editor::new(original.clone());
    ed.apply(&[EditOp::Delete { id: 20 }]).expect("delete");
    ed.undo().expect("undo");
    assert_eq!(ed.file(), &original);
}

// ------------------------------------------------------- error variants

#[test]
fn every_op_on_missing_id_reports_not_found() {
    let mut ed = Editor::new(model(&one_wall()));
    for op in all_ops(999) {
        let err = expect_err(ed.apply(std::slice::from_ref(&op)));
        assert!(
            matches!(err, EditError::NotFound(999)),
            "{op:?} gave {err:?}"
        );
    }
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn every_op_on_unrooted_point_reports_not_rooted() {
    let mut ed = Editor::new(model(&one_wall()));
    for op in all_ops(10) {
        let err = expect_err(ed.apply(std::slice::from_ref(&op)));
        assert!(
            matches!(err, EditError::NotRooted(10)),
            "{op:?} gave {err:?}"
        );
    }
}

#[test]
fn name_on_entity_with_21_char_first_argument_is_bad_global_id() {
    let data = format!("{PLACE}#20=IFCWALL('abcdefghijklmnopqrstu',$,'Wall A',$,$,#14,$,$,$);\n");
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[rename(20, "x")]));
    assert!(
        matches!(err, EditError::BadGlobalId(20, 21)),
        "gave {err:?}, expected BadGlobalId(20, 21)"
    );
}

#[test]
fn op_on_entity_whose_first_argument_is_a_reference_is_not_rooted() {
    let data = format!("{PLACE}#20=IFCWALL(#14,$,'Wall A',$,$,#14,$,$,$);\n");
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[rename(20, "x")]));
    assert!(matches!(err, EditError::NotRooted(20)));
}

#[test]
fn op_on_entity_whose_first_argument_is_null_is_not_rooted() {
    let data = format!("{PLACE}#20=IFCWALL($,$,'Wall A',$,$,#14,$,$,$);\n");
    let mut ed = Editor::new(model(&data));
    let err = expect_err(ed.apply(&[rename(20, "x")]));
    assert!(matches!(err, EditError::NotRooted(20)));
}

// ------------------------------------------------------------- GUID checks

// ------------------------------------------------------------ misc round-trip

#[test]
fn edited_file_round_trips_through_step_text() {
    let mut ed = Editor::new(model(&two_walls_shared_pset()));
    ed.apply(&[
        set_prop(20, "Pset_WallCommon", "Width", PropertyValue::Real(0.1)),
        mv(20, [1.5, -2.0, 0.25]),
        rename(21, "Second"),
    ])
    .expect("apply");
    let text = ed.file().to_step_string();
    let back = StepFile::parse(text.as_bytes()).expect("reparse");
    assert_eq!(&back, ed.file());
}
