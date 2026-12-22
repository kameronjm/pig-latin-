//! Independent acceptance suite for `plumb-edit`.
//!
//! Black-box tests against the contract in docs/ARCHITECTURE.md, section
//! "plumb-edit". Models are inline IFC text. Every expected value is derived
//! by hand from the contract; a comment gives the derivation where it is not
//! obvious. Tests never assert new entity ids or new GlobalId strings.

use plumb_edit::{Changeset, EditError, EditOp, Editor, PropertyValue};
use plumb_step::{Entity, EntityId, StepFile, Value};
use std::collections::BTreeSet;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const HDR: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
const FTR: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

fn model(data: &str) -> StepFile {
    let text = format!("{HDR}{data}{FTR}");
    StepFile::parse(text.as_bytes()).expect("test model must parse")
}

fn ent(f: &StepFile, id: EntityId) -> &Entity {
    f.get(id)
        .unwrap_or_else(|| panic!("entity #{id} is missing"))
}

/// Reference ids held in a list argument `i` (non-reference items skipped).
fn refs(e: &Entity, i: usize) -> Vec<EntityId> {
    e.list_at(i)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_ref_id)
        .collect()
}

fn s(x: &str) -> Value {
    Value::String(x.to_string())
}

fn typed(name: &str, inner: Value) -> Value {
    Value::Typed(name.to_string(), Box::new(inner))
}

fn cset(added: &[EntityId], modified: &[EntityId], removed: &[EntityId]) -> Changeset {
    Changeset {
        added: added.to_vec(),
        modified: modified.to_vec(),
        removed: removed.to_vec(),
    }
}

/// The changeset as the contract defines it, computed from two file states.
fn diff(before: &StepFile, after: &StepFile) -> Changeset {
    let b: BTreeSet<EntityId> = before.iter().map(|e| e.id).collect();
    let a: BTreeSet<EntityId> = after.iter().map(|e| e.id).collect();
    Changeset {
        added: a.difference(&b).copied().collect(),
        removed: b.difference(&a).copied().collect(),
        modified: a
            .intersection(&b)
            .copied()
            .filter(|id| before.get(*id) != after.get(*id))
            .collect(),
    }
}

/// IfcPropertySet ids attached to `elem` through IFCRELDEFINESBYPROPERTIES.
fn psets_of(f: &StepFile, elem: EntityId) -> Vec<EntityId> {
    f.of_type("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .filter(|r| refs(r, 4).contains(&elem))
        .filter_map(|r| r.ref_at(5))
        .filter(|p| f.get(*p).is_some_and(|e| e.is("IFCPROPERTYSET")))
        .collect()
}

fn pset_named(f: &StepFile, elem: EntityId, name: &str) -> Option<EntityId> {
    psets_of(f, elem)
        .into_iter()
        .find(|p| ent(f, *p).str_at(2) == Some(name))
}

fn prop_named(f: &StepFile, pset: EntityId, name: &str) -> Option<EntityId> {
    refs(ent(f, pset), 4)
        .into_iter()
        .find(|p| f.get(*p).is_some_and(|e| e.str_at(0) == Some(name)))
}

fn nominal(f: &StepFile, prop: EntityId) -> Value {
    ent(f, prop).arg(2).cloned().expect("NominalValue")
}

fn point_coords(f: &StepFile, point: EntityId) -> Vec<f64> {
    ent(f, point)
        .list_at(0)
        .expect("coordinate list")
        .iter()
        .map(|v| v.as_f64().expect("number"))
        .collect()
}

/// Location of the axis placement that a placement points at.
fn placement_origin(f: &StepFile, placement: EntityId) -> Vec<f64> {
    let axis = ent(f, ent(f, placement).ref_at(1).expect("relative placement"));
    point_coords(f, axis.ref_at(0).expect("location"))
}

fn product_origin(f: &StepFile, product: EntityId) -> Vec<f64> {
    placement_origin(f, ent(f, product).ref_at(5).expect("object placement"))
}

/// Translation of a placement in the global frame (identity axes only).
fn world_origin(f: &StepFile, placement: EntityId) -> Vec<f64> {
    let own = placement_origin(f, placement);
    match ent(f, placement).ref_at(0) {
        Some(parent) => {
            let up = world_origin(f, parent);
            own.iter().zip(up).map(|(a, b)| a + b).collect()
        }
        None => own,
    }
}

fn assert_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "coordinate count");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= 1e-9 * e.abs().max(1.0), "{a} != {e}");
    }
}

fn gid_valid(g: &str) -> bool {
    g.len() == 22 && plumb_ifc::global_id_to_u128(g).is_some()
}

fn set_name(id: EntityId, v: Option<&str>) -> EditOp {
    EditOp::SetName {
        id,
        value: v.map(str::to_string),
    }
}

fn set_description(id: EntityId, v: Option<&str>) -> EditOp {
    EditOp::SetDescription {
        id,
        value: v.map(str::to_string),
    }
}

fn set_object_type(id: EntityId, v: Option<&str>) -> EditOp {
    EditOp::SetObjectType {
        id,
        value: v.map(str::to_string),
    }
}

fn set_tag(id: EntityId, v: Option<&str>) -> EditOp {
    EditOp::SetTag {
        id,
        value: v.map(str::to_string),
    }
}

fn mv(id: EntityId, delta: [f64; 3]) -> EditOp {
    EditOp::Move { id, delta }
}

fn sp(id: EntityId, pset: &str, name: &str, value: PropertyValue) -> EditOp {
    EditOp::SetProperty {
        id,
        pset: pset.to_string(),
        name: name.to_string(),
        value,
    }
}

fn rp(id: EntityId, pset: &str, name: &str) -> EditOp {
    EditOp::RemoveProperty {
        id,
        pset: pset.to_string(),
        name: name.to_string(),
    }
}

fn del(id: EntityId) -> EditOp {
    EditOp::Delete { id }
}

// ---------------------------------------------------------------------------
// Models. Entity ids are the ids written in the text. GlobalIds are
// placeholders (1TOKEN0000000000000000) that the harness replaces with valid 22-character
// GlobalIds before the file is compiled.
// ---------------------------------------------------------------------------

/// Wall #5 placed by #4 (origin (1,2,3)), slab #9 placed by #8 (origin 0),
/// pset #22 {FireRating #20 = IFCLABEL('2HR'), IsExternal #21 = IFCBOOLEAN(.T.)}
/// related to the wall by #23. #30 is a property with a non-GlobalId name.
const BASE: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((1.,2.,3.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A','Desc A',$,#4,$,'TAG-A',$);
#6=IFCCARTESIANPOINT((0.,0.,0.));
#7=IFCAXIS2PLACEMENT3D(#6,$,$);
#8=IFCLOCALPLACEMENT($,#7);
#9=IFCSLAB('1SLAB00000000000000000',#1,'Slab B','Desc B',$,#8,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);
#21=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);
#22=IFCPROPERTYSET('1PSET00000000000000000',#1,'Pset_WallCommon',$,(#20,#21));
#23=IFCRELDEFINESBYPROPERTIES('1REL000000000000000000',#1,$,$,(#5),#22);
#30=IFCPROPERTYSINGLEVALUE('Short',$,$,$);
";

/// Wall #5 and slab #6 share placement #4 (origin (1,2,3)).
const MOVE_SHARED: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((1.,2.,3.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,#4,$,$,$);
#6=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,#4,$,$,$);
";

/// Wall #5 placed by #4 -> #3 -> point #2. Point #2 is also the location of
/// axis placement #10, used by the slab #12 through placement #11.
const MOVE_POINT: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((1.,2.,3.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,#4,$,$,$);
#10=IFCAXIS2PLACEMENT3D(#2,$,$);
#11=IFCLOCALPLACEMENT($,#10);
#12=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,#11,$,$,$);
";

/// Wall #5 at origin (1,2,3) via #4. Child placement #62 is relative to #4
/// (PlacementRelTo) with offset (0.5,0,0); slab #63, a part of the wall, uses #62.
const CHILD: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((1.,2.,3.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,#4,$,$,$);
#60=IFCCARTESIANPOINT((0.5,0.,0.));
#61=IFCAXIS2PLACEMENT3D(#60,$,$);
#62=IFCLOCALPLACEMENT(#4,#61);
#63=IFCSLAB('1CHILD0000000000000000',#1,'Child',$,$,#62,$,$,$);
#64=IFCRELAGGREGATES('1PART00000000000000000',#1,$,$,#5,(#63));
";

/// Wall #73 located by a 2D axis placement at (1,2).
const PLANE2D: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#70=IFCCARTESIANPOINT((1.,2.));
#71=IFCAXIS2PLACEMENT2D(#70,$);
#72=IFCLOCALPLACEMENT($,#71);
#73=IFCWALL('1WALL00000000000000000',#1,'Plan wall',$,$,#72,$,$,$);
";

/// #5: no placement. #6: placed by a grid placement. #7: placed by a local
/// placement whose relative placement is a point, not an axis placement.
const NOPLACE: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((0.,0.,0.));
#3=IFCGRIDPLACEMENT($,$);
#4=IFCLOCALPLACEMENT($,#2);
#5=IFCWALL('1N50000000000000000000',#1,'No placement',$,$,$,$,$,$);
#6=IFCWALL('1N60000000000000000000',#1,'Grid placed',$,$,#3,$,$,$);
#7=IFCWALL('1N70000000000000000000',#1,'Point relative',$,$,#4,$,$,$);
";

/// Wall #5 and slab #6 share pset #22 {Mark #20 = 'a'} through rel #23.
const SHARED_SET: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#6=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,$,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('Mark',$,IFCLABEL('a'),$);
#22=IFCPROPERTYSET('1PSET00000000000000000',#1,'Pset_Shared',$,(#20));
#23=IFCRELDEFINESBYPROPERTIES('1REL000000000000000000',#1,$,$,(#5,#6),#22);
";

/// Property #20 is listed by two sets (#21 for the wall, #22 for the slab),
/// and each set has its own relationship to a single object.
const EXIST_SHARED_PROP: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#6=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,$,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('Mark',$,IFCLABEL('a'),$);
#21=IFCPROPERTYSET('1PSETA0000000000000000',#1,'Pset_One',$,(#20));
#22=IFCPROPERTYSET('1PSETB0000000000000000',#1,'Pset_Two',$,(#20));
#23=IFCRELDEFINESBYPROPERTIES('1RELA00000000000000000',#1,$,$,(#5),#21);
#24=IFCRELDEFINESBYPROPERTIES('1RELB00000000000000000',#1,$,$,(#6),#22);
";

/// Wall #5 with two psets: Pset_A {Mark #20 = 'a'} and Pset_B {Mark #24 = 'b'}.
const MULTI: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('Mark',$,IFCLABEL('a'),$);
#21=IFCPROPERTYSET('1PSETA0000000000000000',#1,'Pset_A',$,(#20));
#23=IFCRELDEFINESBYPROPERTIES('1RELA00000000000000000',#1,$,$,(#5),#21);
#24=IFCPROPERTYSINGLEVALUE('Mark',$,IFCLABEL('b'),$);
#25=IFCPROPERTYSET('1PSETB0000000000000000',#1,'Pset_B',$,(#24));
#26=IFCRELDEFINESBYPROPERTIES('1RELB00000000000000000',#1,$,$,(#5),#25);
";

/// Wall #5 with pset Pset_Dims {Width #20 = IFCLENGTHMEASURE(2.5), Count #24 = IFCINTEGER(1)}.
const MEASURE: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('Width',$,IFCLENGTHMEASURE(2.5),$);
#24=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(1),$);
#22=IFCPROPERTYSET('1PSET00000000000000000',#1,'Pset_Dims',$,(#20,#24));
#23=IFCRELDEFINESBYPROPERTIES('1REL000000000000000000',#1,$,$,(#5),#22);
";

/// Wall #5 and slab #9 contained in storey #30 with a single containment relationship #40.
const CONT2: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#9=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,$,$,$,$);
#30=IFCBUILDINGSTOREY('1STOREY000000000000000',#1,'L1',$,$,$,$,$,$,0.);
#40=IFCRELCONTAINEDINSPATIALSTRUCTURE('1CONT00000000000000000',#1,$,$,(#5,#9),#30);
";

/// Only slab #9 is contained, by #40.
const CONT1: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#9=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,$,$,$,$);
#30=IFCBUILDINGSTOREY('1STOREY000000000000000',#1,'L1',$,$,$,$,$,$,0.);
#40=IFCRELCONTAINEDINSPATIALSTRUCTURE('1CONT00000000000000000',#1,$,$,(#9),#30);
";

/// Wall #5 contained in storey #30 (rel #40). Building #31 aggregates storeys
/// #30 and #32 through rel #41 (RelatingObject #31, RelatedObjects (#30,#32)).
const AGG: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#30=IFCBUILDINGSTOREY('1STOREY000000000000000',#1,'L1',$,$,$,$,$,$,0.);
#31=IFCBUILDING('1BLD000000000000000000',#1,'Bld',$,$,$,$,$,$,$,$);
#32=IFCBUILDINGSTOREY('1ST2000000000000000000',#1,'L2',$,$,$,$,$,$,3.);
#40=IFCRELCONTAINEDINSPATIALSTRUCTURE('1CONT00000000000000000',#1,$,$,(#5),#30);
#41=IFCRELAGGREGATES('1AGG000000000000000000',#1,$,$,#31,(#30,#32));
";

/// Wall #5 and opening #50 joined by void relationship #51 (direct references).
const VOID: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#50=IFCOPENINGELEMENT('1OPEN00000000000000000',#1,'Opening',$,$,$,$,$);
#51=IFCRELVOIDSELEMENT('1VOID00000000000000000',#1,$,$,#5,#50);
";

/// Plain (non-relationship) entities that reference wall #5 directly (#90)
/// and inside a list (#91 with wall #5 and slab #9).
const NONREL: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#5=IFCWALL('1WALL00000000000000000',#1,'Wall A',$,$,$,$,$,$);
#9=IFCSLAB('1SLAB00000000000000000',#1,'Slab B',$,$,$,$,$,$);
#90=IFCTESTREF('note',#5,$);
#91=IFCTESTLIST((#5,#9));
";

/// Rooted entity #50 with only two arguments: no arguments 2 or 7.
const SHORT: &str = "
#1=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);
#50=IFCSHORT('1SHORT0000000000000000',#1);
";

// ---------------------------------------------------------------------------
// History and transactions
// ---------------------------------------------------------------------------

#[test]
fn new_editor_has_empty_history() {
    let ed = Editor::new(model(BASE));
    assert!(!ed.can_undo());
    assert!(!ed.can_redo());
    assert_eq!(ed.undo_len(), 0);
    assert_eq!(ed.redo_len(), 0);
}

#[test]
fn undo_and_redo_on_empty_history_return_none() {
    let mut ed = Editor::new(model(BASE));
    assert!(ed.undo().is_none());
    assert!(ed.redo().is_none());
}

#[test]
fn new_editor_exposes_the_input_file() {
    let f = model(BASE);
    let ed = Editor::new(f.clone());
    assert_eq!(ed.file(), &f);
}

#[test]
fn into_file_returns_the_edited_state() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("Renamed"))]).unwrap();
    let f = ed.into_file();
    assert_eq!(ent(&f, 5).str_at(2), Some("Renamed"));
}

#[test]
fn empty_ops_return_empty_changeset_and_record_nothing() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed.apply(&[]).unwrap();
    assert_eq!(changes, Changeset::default());
    assert_eq!(ed.undo_len(), 0);
    assert!(!ed.can_undo());
    assert_eq!(ed.file(), &orig);
}

#[test]
fn successful_apply_pushes_one_undoable_transaction() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("X"))]).unwrap();
    assert!(ed.can_undo());
    assert_eq!(ed.undo_len(), 1);
    assert_eq!(ed.redo_len(), 0);
}

#[test]
fn several_ops_in_one_apply_undo_as_one_transaction() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[
        set_name(5, Some("N")),
        set_description(5, Some("D")),
        set_tag(5, None),
    ])
    .unwrap();
    assert_eq!(ed.undo_len(), 1);
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
    assert!(!ed.can_undo());
}

#[test]
fn undo_moves_transaction_to_redo_stack() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("X"))]).unwrap();
    ed.undo().unwrap();
    assert!(ed.can_redo());
    assert_eq!(ed.redo_len(), 1);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn redo_restores_the_post_apply_state() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("X"))]).unwrap();
    let after = ed.file().clone();
    ed.undo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after);
    assert_eq!(ed.undo_len(), 1);
    assert_eq!(ed.redo_len(), 0);
}

#[test]
fn new_apply_after_undo_clears_redo_stack() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("A"))]).unwrap();
    ed.undo().unwrap();
    assert!(ed.can_redo());
    ed.apply(&[set_name(5, Some("B"))]).unwrap();
    assert!(!ed.can_redo());
    assert_eq!(ed.redo_len(), 0);
    assert!(ed.redo().is_none());
}

#[test]
fn undo_and_redo_counts_follow_the_stacks() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("A"))]).unwrap();
    ed.apply(&[set_name(5, Some("B"))]).unwrap();
    ed.apply(&[set_name(5, Some("C"))]).unwrap();
    assert_eq!(ed.undo_len(), 3);
    ed.undo().unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.undo_len(), 1);
    assert_eq!(ed.redo_len(), 2);
}

#[test]
fn walking_history_back_and_forth_matches_snapshots() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("A"))]).unwrap();
    let s1 = ed.file().clone();
    ed.apply(&[set_description(5, Some("B"))]).unwrap();
    let s2 = ed.file().clone();
    ed.apply(&[set_tag(5, Some("C"))]).unwrap();
    let s3 = ed.file().clone();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &s2);
    ed.undo().unwrap();
    assert_eq!(ed.file(), &s1);
    ed.redo().unwrap();
    assert_eq!(ed.file(), &s2);
    ed.redo().unwrap();
    assert_eq!(ed.file(), &s3);
    assert!(ed.redo().is_none());
}

#[test]
fn undo_of_mixed_transaction_restores_original_exactly() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[
        set_name(5, Some("Renamed")),
        mv(5, [1.0, 0.0, 0.0]),
        sp(5, "Pset_Custom", "Mark", PropertyValue::Int(3)),
        del(9),
    ])
    .unwrap();
    assert_ne!(ed.file(), &orig);
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
}

#[test]
fn redo_after_undo_of_mixed_transaction_restores_post_state_exactly() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[
        set_name(5, Some("Renamed")),
        mv(5, [1.0, 0.0, 0.0]),
        sp(5, "Pset_Custom", "Mark", PropertyValue::Int(3)),
        del(9),
    ])
    .unwrap();
    let after = ed.file().clone();
    ed.undo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after);
}

#[test]
fn undo_returns_none_once_history_is_exhausted() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("X"))]).unwrap();
    assert!(ed.undo().is_some());
    assert!(ed.undo().is_none());
    assert!(!ed.can_undo());
}

// ---------------------------------------------------------------------------
// Changeset
// ---------------------------------------------------------------------------

#[test]
fn set_name_changeset_is_only_the_modified_element() {
    let mut ed = Editor::new(model(BASE));
    let changes = ed.apply(&[set_name(5, Some("New"))]).unwrap();
    assert_eq!(changes, cset(&[], &[5], &[]));
}

#[test]
fn setting_the_same_value_is_not_reported_as_modified() {
    // "Wall A" is already the name, so the entity content is identical.
    let mut ed = Editor::new(model(BASE));
    let changes = ed.apply(&[set_name(5, Some("Wall A"))]).unwrap();
    assert_eq!(changes, Changeset::default());
    assert_eq!(
        ed.undo_len(),
        0,
        "a transaction whose changeset is empty records nothing (v0.4.2)"
    );
}

#[test]
fn changeset_lists_are_sorted_ascending() {
    let mut ed = Editor::new(model(BASE));
    let changes = ed
        .apply(&[set_name(9, Some("x")), set_name(5, Some("y"))])
        .unwrap();
    assert_eq!(changes.modified, vec![5, 9]);
}

#[test]
fn changeset_lists_have_no_duplicates() {
    let mut ed = Editor::new(model(BASE));
    let changes = ed
        .apply(&[set_name(5, Some("a")), set_description(5, Some("b"))])
        .unwrap();
    assert_eq!(changes, cset(&[], &[5], &[]));
}

#[test]
fn mixed_transaction_changeset_equals_independent_diff() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[
            mv(5, [1.0, 0.0, 0.0]),
            sp(5, "Pset_Custom", "Mark", PropertyValue::Text("x".into())),
            del(9),
        ])
        .unwrap();
    assert_eq!(changes, diff(&orig, ed.file()));
    assert!(changes.removed.contains(&9));
    assert!(changes.modified.contains(&4));
}

#[test]
fn undo_changeset_is_the_inverse_of_apply() {
    let mut ed = Editor::new(model(BASE));
    let applied = ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    let undone = ed.undo().unwrap();
    assert_eq!(undone.removed, applied.added);
    assert_eq!(undone.added, applied.removed);
    assert_eq!(undone.modified, applied.modified);
}

#[test]
fn redo_returns_the_changeset_of_the_original_apply() {
    let mut ed = Editor::new(model(BASE));
    let applied = ed
        .apply(&[sp(5, "Pset_Custom", "Mark", PropertyValue::Bool(true))])
        .unwrap();
    ed.undo().unwrap();
    let redone = ed.redo().unwrap();
    assert_eq!(redone, applied);
}

#[test]
fn new_set_changeset_has_three_added_entities_and_no_modified() {
    // New IFCPROPERTYSINGLEVALUE, new IFCPROPERTYSET and new IFCRELDEFINESBYPROPERTIES.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1))])
        .unwrap();
    assert_eq!(changes.added.len(), 3);
    assert!(changes.modified.is_empty());
    assert!(changes.removed.is_empty());
    assert_eq!(changes, diff(&orig, ed.file()));
}

// ---------------------------------------------------------------------------
// SetName, SetDescription, SetObjectType, SetTag
// ---------------------------------------------------------------------------

#[test]
fn set_name_writes_a_string_to_argument_2() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("Renamed"))]).unwrap();
    assert_eq!(ent(ed.file(), 5).str_at(2), Some("Renamed"));
}

#[test]
fn set_name_none_writes_null() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, None)]).unwrap();
    assert_eq!(ent(ed.file(), 5).arg(2), Some(&Value::Null));
}

#[test]
fn set_description_writes_argument_3() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_description(9, Some("Fresh"))]).unwrap();
    assert_eq!(ent(ed.file(), 9).str_at(3), Some("Fresh"));
}

#[test]
fn set_object_type_writes_argument_4() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_object_type(5, Some("Load bearing"))])
        .unwrap();
    assert_eq!(ent(ed.file(), 5).str_at(4), Some("Load bearing"));
}

#[test]
fn set_tag_writes_argument_7_and_none_writes_null() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_tag(5, Some("W-02"))]).unwrap();
    assert_eq!(ent(ed.file(), 5).str_at(7), Some("W-02"));
    ed.apply(&[set_tag(5, None)]).unwrap();
    assert_eq!(ent(ed.file(), 5).arg(7), Some(&Value::Null));
}

#[test]
fn setter_on_entity_with_too_few_arguments_is_invalid() {
    // IFCSHORT has two arguments, so argument 2 (Name) does not exist.
    let mut ed = Editor::new(model(SHORT));
    let err = ed.apply(&[set_name(50, Some("x"))]).unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn set_tag_on_entity_with_too_few_arguments_is_invalid() {
    // Argument 7 (Tag) does not exist on a two-argument entity.
    let mut ed = Editor::new(model(SHORT));
    let err = ed.apply(&[set_tag(50, Some("x"))]).unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
}

// ---------------------------------------------------------------------------
// Move
// ---------------------------------------------------------------------------

#[test]
fn move_translates_the_origin_by_delta() {
    // (1,2,3) + (1,0,-1) = (2,2,2)
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[mv(5, [1.0, 0.0, -1.0])]).unwrap();
    assert_close(&product_origin(ed.file(), 5), &[2.0, 2.0, 2.0]);
}

#[test]
fn zero_delta_keeps_the_origin() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[mv(5, [0.0, 0.0, 0.0])]).unwrap();
    assert_close(&product_origin(ed.file(), 5), &[1.0, 2.0, 3.0]);
}

#[test]
fn fractional_delta_is_applied_within_tolerance() {
    // (1,2,3) + (0.1,0.2,0.3) = (1.1,2.2,3.3)
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[mv(5, [0.1, 0.2, 0.3])]).unwrap();
    assert_close(&product_origin(ed.file(), 5), &[1.1, 2.2, 3.3]);
}

#[test]
fn repeated_moves_accumulate() {
    // (1,2,3) + (1,0,0) + (0,1,0) = (2,3,3)
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    ed.apply(&[mv(5, [0.0, 1.0, 0.0])]).unwrap();
    assert_close(&product_origin(ed.file(), 5), &[2.0, 3.0, 3.0]);
}

#[test]
fn move_copies_the_axis_placement_without_changing_its_orientation() {
    // The new axis placement is a copy of the old one: Axis and RefDirection stay $.
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    let f = ed.file();
    let axis = ent(f, ent(f, 4).ref_at(1).unwrap());
    assert!(axis.arg(1).unwrap().is_null());
    assert!(axis.arg(2).unwrap().is_null());
}

#[test]
fn move_changeset_modifies_the_placement_and_adds_new_axis_and_point() {
    // P (#4) now points at a new axis placement and a new point: 2 added entities.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    assert_eq!(changes.modified, vec![4]);
    assert_eq!(changes.added.len(), 2);
    assert_eq!(changes, diff(&orig, ed.file()));
}

#[test]
fn move_of_shared_placement_gives_the_product_a_private_copy() {
    // Both wall and slab use #4. The wall gets its own placement; the slab keeps #4.
    let orig = model(MOVE_SHARED);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    let f = ed.file();
    assert_ne!(ent(f, 5).ref_at(5), Some(4));
    assert_eq!(ent(f, 6).ref_at(5), Some(4));
    assert_eq!(
        ent(f, 4),
        ent(&orig, 4),
        "the shared placement itself is not edited"
    );
    assert_close(&product_origin(f, 5), &[2.0, 2.0, 3.0]);
}

#[test]
fn move_of_shared_placement_leaves_the_other_element_where_it_was() {
    let mut ed = Editor::new(model(MOVE_SHARED));
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    assert_close(&product_origin(ed.file(), 6), &[1.0, 2.0, 3.0]);
}

#[test]
fn move_of_shared_placement_changeset_has_product_and_copy_entities() {
    // Wall modified (its ObjectPlacement changed). Added: the placement copy, a new
    // axis placement and a new point.
    let orig = model(MOVE_SHARED);
    let mut ed = Editor::new(orig.clone());
    let changes = ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    assert_eq!(changes.modified, vec![5]);
    assert_eq!(changes.added.len(), 3);
    assert_eq!(changes, diff(&orig, ed.file()));
}

#[test]
fn move_never_mutates_a_shared_cartesian_point() {
    // Point #2 is also the location of axis #10; both must be untouched.
    let orig = model(MOVE_POINT);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    let f = ed.file();
    assert_eq!(ent(f, 2), ent(&orig, 2));
    assert_eq!(ent(f, 10), ent(&orig, 10));
    assert_close(&product_origin(f, 5), &[2.0, 2.0, 3.0]);
    assert_close(&product_origin(f, 12), &[1.0, 2.0, 3.0]);
}

#[test]
fn move_carries_child_placements_that_are_relative_to_the_product_placement() {
    // Parent P (#4) moves by (1,1,0) to (2,3,3). Child #62 (offset 0.5,0,0) stays
    // relative to #4, so its global origin is (2.5,3,3).
    let orig = model(CHILD);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[mv(5, [1.0, 1.0, 0.0])]).unwrap();
    let f = ed.file();
    assert_eq!(ent(f, 62).ref_at(0), Some(4));
    assert_eq!(
        ent(f, 62),
        ent(&orig, 62),
        "the child placement is not edited"
    );
    assert_close(&world_origin(f, 62), &[2.5, 3.0, 3.0]);
}

#[test]
fn move_of_2d_location_produces_a_two_coordinate_point() {
    // (1,2) + (0.5,-1) = (1.5,1.0)
    let mut ed = Editor::new(model(PLANE2D));
    ed.apply(&[mv(73, [0.5, -1.0, 0.0])]).unwrap();
    let origin = product_origin(ed.file(), 73);
    assert_eq!(origin.len(), 2);
    assert_close(&origin, &[1.5, 1.0]);
}

#[test]
fn move_of_2d_location_with_nonzero_dz_is_invalid_and_changes_nothing() {
    let orig = model(PLANE2D);
    let mut ed = Editor::new(orig.clone());
    let err = ed.apply(&[mv(73, [0.0, 0.0, 1.0])]).unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &orig);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn move_of_element_without_object_placement_is_no_placement() {
    let mut ed = Editor::new(model(NOPLACE));
    let err = ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap_err();
    assert!(matches!(err, EditError::NoPlacement(5)));
}

#[test]
fn move_of_element_with_grid_placement_is_no_placement() {
    let mut ed = Editor::new(model(NOPLACE));
    let err = ed.apply(&[mv(6, [1.0, 0.0, 0.0])]).unwrap_err();
    assert!(matches!(err, EditError::NoPlacement(6)));
}

#[test]
fn move_of_local_placement_with_point_relative_placement_is_no_placement() {
    // The relative placement must be an IFCAXIS2PLACEMENT3D or 2D.
    let mut ed = Editor::new(model(NOPLACE));
    let err = ed.apply(&[mv(7, [1.0, 0.0, 0.0])]).unwrap_err();
    assert!(matches!(err, EditError::NoPlacement(7)));
}

#[test]
fn move_of_missing_entity_is_not_found() {
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[mv(999, [1.0, 0.0, 0.0])]).unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
}

#[test]
fn move_of_unrooted_entity_is_not_rooted() {
    // #4 is an IFCLOCALPLACEMENT whose argument 0 is $, not a GlobalId.
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[mv(4, [1.0, 0.0, 0.0])]).unwrap_err();
    assert!(matches!(err, EditError::NotRooted(4)));
}

#[test]
fn move_undo_restores_the_original_file_exactly() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
}

#[test]
fn move_of_shared_placement_undo_restores_the_original_file_exactly() {
    let orig = model(MOVE_SHARED);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[mv(5, [1.0, 0.0, 0.0])]).unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
}

// ---------------------------------------------------------------------------
// SetProperty
// ---------------------------------------------------------------------------

#[test]
fn set_property_creates_a_new_set_and_relationship_for_the_element() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[sp(
        5,
        "Pset_Custom",
        "Mark",
        PropertyValue::Text("x".into()),
    )])
    .unwrap();
    let f = ed.file();
    let pset = pset_named(f, 5, "Pset_Custom").expect("a set named Pset_Custom relates the wall");
    let prop = prop_named(f, pset, "Mark").expect("the new set holds the property");
    assert_eq!(nominal(f, prop), typed("IFCLABEL", s("x")));
    assert_eq!(refs(ent(f, pset), 4), vec![prop]);
    assert_eq!(
        ent(f, pset).ref_at(1),
        Some(1),
        "OwnerHistory copied from the element"
    );
    let rel = f
        .of_type("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .find(|r| r.ref_at(5) == Some(pset))
        .expect("a relationship points at the new set");
    assert_eq!(refs(rel, 4), vec![5]);
    assert_eq!(rel.ref_at(1), Some(1));
}

#[test]
fn set_property_new_set_has_valid_and_distinct_global_ids() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1))])
        .unwrap();
    let f = ed.file();
    let pset = pset_named(f, 5, "Pset_Custom").unwrap();
    let rel = f
        .of_type("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .find(|r| r.ref_at(5) == Some(pset))
        .unwrap();
    let pset_gid = ent(f, pset).str_at(0).unwrap();
    let rel_gid = rel.str_at(0).unwrap();
    assert!(gid_valid(pset_gid));
    assert!(gid_valid(rel_gid));
    assert_ne!(pset_gid, rel_gid);
    assert_ne!(pset_gid, ent(f, 22).str_at(0).unwrap());
    assert_ne!(rel_gid, ent(f, 23).str_at(0).unwrap());
}

#[test]
fn new_set_leaves_existing_sets_and_their_relationships_untouched() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1))])
        .unwrap();
    let f = ed.file();
    assert_eq!(ent(f, 20), ent(&orig, 20));
    assert_eq!(ent(f, 22), ent(&orig, 22));
    assert_eq!(ent(f, 23), ent(&orig, 23));
    assert_eq!(pset_named(f, 5, "Pset_WallCommon"), Some(22));
}

#[test]
fn set_property_adds_a_missing_property_to_an_existing_set() {
    // New property IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$) is
    // appended to HasProperties of #22, which therefore counts as modified.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(
            5,
            "Pset_WallCommon",
            "LoadBearing",
            PropertyValue::Bool(true),
        )])
        .unwrap();
    let f = ed.file();
    let prop = prop_named(f, 22, "LoadBearing").expect("property added");
    assert_eq!(refs(ent(f, 22), 4), vec![20, 21, prop]);
    assert_eq!(
        nominal(f, prop),
        typed("IFCBOOLEAN", Value::Enum("T".into()))
    );
    assert_eq!(ent(f, prop).str_at(0), Some("LoadBearing"));
    assert!(ent(f, prop).arg(1).unwrap().is_null());
    assert!(ent(f, prop).arg(3).unwrap().is_null());
    assert_eq!(ent(f, 20), ent(&orig, 20));
    assert_eq!(changes, cset(&[prop], &[22], &[]));
}

#[test]
fn set_property_updates_an_existing_value_in_place() {
    // The FireRating property entity keeps its id; its NominalValue is replaced.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(
            5,
            "Pset_WallCommon",
            "FireRating",
            PropertyValue::Text("90".into()),
        )])
        .unwrap();
    let f = ed.file();
    assert_eq!(nominal(f, 20), typed("IFCLABEL", s("90")));
    assert_eq!(refs(ent(f, 22), 4), vec![20, 21]);
    assert_eq!(changes, cset(&[], &[20], &[]));
}

#[test]
fn set_property_keeps_the_existing_measure_type() {
    // IFCLENGTHMEASURE(2.5) set to Real 3.0 stays an IFCLENGTHMEASURE.
    let mut ed = Editor::new(model(MEASURE));
    ed.apply(&[sp(5, "Pset_Dims", "Width", PropertyValue::Real(3.0))])
        .unwrap();
    assert_eq!(
        nominal(ed.file(), 20),
        typed("IFCLENGTHMEASURE", Value::Real(3.0))
    );
}

#[test]
fn int_written_over_a_real_valued_type_is_stored_as_a_real() {
    // The inner value becomes a Real; the measure type name is kept by the
    // same-kind rule for real values, so only the inner variant is checked here.
    let mut ed = Editor::new(model(MEASURE));
    ed.apply(&[sp(5, "Pset_Dims", "Width", PropertyValue::Int(4))])
        .unwrap();
    match nominal(ed.file(), 20) {
        Value::Typed(_, inner) => assert_eq!(*inner, Value::Real(4.0)),
        other => assert_eq!(other, Value::Real(4.0)),
    }
}

#[test]
fn int_over_existing_integer_keeps_the_integer_type() {
    let mut ed = Editor::new(model(MEASURE));
    ed.apply(&[sp(5, "Pset_Dims", "Count", PropertyValue::Int(9))])
        .unwrap();
    assert_eq!(
        nominal(ed.file(), 24),
        typed("IFCINTEGER", Value::Integer(9))
    );
}

#[test]
fn new_bool_property_is_encoded_as_ifcboolean_enum() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(5, "Pset_WallCommon", "Fire", PropertyValue::Bool(false))])
        .unwrap();
    let p = prop_named(ed.file(), 22, "Fire").unwrap();
    assert_eq!(
        nominal(ed.file(), p),
        typed("IFCBOOLEAN", Value::Enum("F".into()))
    );
}

#[test]
fn new_int_property_is_encoded_as_ifcinteger() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(5, "Pset_WallCommon", "Rank", PropertyValue::Int(7))])
        .unwrap();
    let p = prop_named(ed.file(), 22, "Rank").unwrap();
    assert_eq!(
        nominal(ed.file(), p),
        typed("IFCINTEGER", Value::Integer(7))
    );
}

#[test]
fn new_real_property_is_encoded_as_ifcreal() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(5, "Pset_WallCommon", "Ratio", PropertyValue::Real(0.25))])
        .unwrap();
    let p = prop_named(ed.file(), 22, "Ratio").unwrap();
    assert_eq!(nominal(ed.file(), p), typed("IFCREAL", Value::Real(0.25)));
}

#[test]
fn new_text_property_is_encoded_as_ifclabel() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(
        5,
        "Pset_WallCommon",
        "Note",
        PropertyValue::Text("abc".into()),
    )])
    .unwrap();
    let p = prop_named(ed.file(), 22, "Note").unwrap();
    assert_eq!(nominal(ed.file(), p), typed("IFCLABEL", s("abc")));
}

#[test]
fn bool_over_an_existing_boolean_keeps_its_type_name() {
    // IsExternal is IFCBOOLEAN(.T.); writing false keeps the IFCBOOLEAN type.
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(
        5,
        "Pset_WallCommon",
        "IsExternal",
        PropertyValue::Bool(false),
    )])
    .unwrap();
    assert_eq!(
        nominal(ed.file(), 21),
        typed("IFCBOOLEAN", Value::Enum("F".into()))
    );
}

#[test]
fn set_property_on_shared_set_copies_on_write_and_keeps_the_other_element_value() {
    // One relationship relates wall #5 and slab #6 to pset #22 {Mark = 'a'}.
    let orig = model(SHARED_SET);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[sp(
        5,
        "Pset_Shared",
        "Mark",
        PropertyValue::Text("b".into()),
    )])
    .unwrap();
    let f = ed.file();
    let wall_set = pset_named(f, 5, "Pset_Shared").expect("wall has its own set");
    assert_ne!(wall_set, 22);
    let wall_prop = prop_named(f, wall_set, "Mark").unwrap();
    assert_eq!(nominal(f, wall_prop), typed("IFCLABEL", s("b")));
    assert_eq!(pset_named(f, 6, "Pset_Shared"), Some(22));
    assert_eq!(
        nominal(f, prop_named(f, 22, "Mark").unwrap()),
        typed("IFCLABEL", s("a"))
    );
    assert_eq!(
        refs(ent(f, 23), 4),
        vec![6],
        "the shared relationship keeps only the slab"
    );
    assert_eq!(
        nominal(f, 20),
        typed("IFCLABEL", s("a")),
        "the original property is not edited"
    );
}

#[test]
fn copy_on_write_changeset_modifies_the_old_relationship_and_adds_copies() {
    // Added: copied set, copied property, new relationship. Modified: old relationship.
    let orig = model(SHARED_SET);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(
            5,
            "Pset_Shared",
            "Mark",
            PropertyValue::Text("b".into()),
        )])
        .unwrap();
    assert_eq!(changes.added.len(), 3);
    assert_eq!(changes.modified, vec![23]);
    assert!(changes.removed.is_empty());
    assert_eq!(changes, diff(&orig, ed.file()));
}

#[test]
fn copy_on_write_gives_new_global_ids_to_the_copies() {
    let orig = model(SHARED_SET);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[sp(
        5,
        "Pset_Shared",
        "Mark",
        PropertyValue::Text("b".into()),
    )])
    .unwrap();
    let f = ed.file();
    let wall_set = pset_named(f, 5, "Pset_Shared").unwrap();
    let new_rel = f
        .of_type("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .find(|r| r.ref_at(5) == Some(wall_set))
        .unwrap();
    let new_gid = new_rel.str_at(0).unwrap();
    assert!(gid_valid(new_gid));
    assert_ne!(new_gid, ent(f, 23).str_at(0).unwrap());
    assert_ne!(
        ent(f, wall_set).str_at(0).unwrap(),
        ent(f, 22).str_at(0).unwrap()
    );
}

#[test]
fn shared_property_entity_gets_a_new_value_entity_for_the_element_only() {
    // Property #20 is listed by Pset_One (wall) and Pset_Two (slab). Pset_One has
    // a relationship to the wall only, so no set is copied, but #20 must not change.
    let orig = model(EXIST_SHARED_PROP);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(5, "Pset_One", "Mark", PropertyValue::Text("b".into()))])
        .unwrap();
    let f = ed.file();
    let new_prop = refs(ent(f, 21), 4)[0];
    assert_ne!(new_prop, 20);
    assert_eq!(nominal(f, new_prop), typed("IFCLABEL", s("b")));
    assert_eq!(nominal(f, 20), typed("IFCLABEL", s("a")));
    assert_eq!(refs(ent(f, 22), 4), vec![20]);
    assert_eq!(changes, cset(&[new_prop], &[21], &[]));
}

#[test]
fn set_property_matches_the_pset_name_exactly() {
    // "pset_wallcommon" is not "Pset_WallCommon": a new set is created.
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(
        5,
        "pset_wallcommon",
        "FireRating",
        PropertyValue::Text("x".into()),
    )])
    .unwrap();
    assert_eq!(psets_of(ed.file(), 5).len(), 2);
    assert_eq!(nominal(ed.file(), 20), typed("IFCLABEL", s("2HR")));
}

#[test]
fn set_property_targets_the_set_with_the_given_name_among_several() {
    // Pset_B holds Mark #24 = 'b'; Pset_A (Mark #20 = 'a') must stay as it is.
    let orig = model(MULTI);
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[sp(5, "Pset_B", "Mark", PropertyValue::Text("z".into()))])
        .unwrap();
    let f = ed.file();
    assert_eq!(nominal(f, 24), typed("IFCLABEL", s("z")));
    assert_eq!(nominal(f, 20), typed("IFCLABEL", s("a")));
    assert_eq!(changes, cset(&[], &[24], &[]));
}

#[test]
fn set_property_on_entity_without_global_id_is_not_rooted() {
    // #4 is a local placement whose argument 0 is $.
    let mut ed = Editor::new(model(BASE));
    let err = ed
        .apply(&[sp(4, "Pset_X", "A", PropertyValue::Int(1))])
        .unwrap_err();
    assert!(matches!(err, EditError::NotRooted(4)));
}

#[test]
fn set_property_on_missing_entity_is_not_found() {
    let mut ed = Editor::new(model(BASE));
    let err = ed
        .apply(&[sp(404, "Pset_X", "A", PropertyValue::Int(1))])
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(404)));
}

#[test]
fn set_property_undo_restores_the_original_file_exactly() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let applied = ed
        .apply(&[sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1))])
        .unwrap();
    let undone = ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
    assert_eq!(undone.removed, applied.added);
}

#[test]
fn copy_on_write_undo_restores_the_original_file_exactly() {
    let orig = model(SHARED_SET);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[sp(
        5,
        "Pset_Shared",
        "Mark",
        PropertyValue::Text("b".into()),
    )])
    .unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
}

// ---------------------------------------------------------------------------
// RemoveProperty
// ---------------------------------------------------------------------------

#[test]
fn remove_property_drops_the_named_property_from_the_set() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[rp(5, "Pset_WallCommon", "FireRating")]).unwrap();
    let f = ed.file();
    assert_eq!(refs(ent(f, 22), 4), vec![21]);
    assert!(prop_named(f, 22, "FireRating").is_none());
}

#[test]
fn remove_property_keeps_the_other_properties_unchanged() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[rp(5, "Pset_WallCommon", "FireRating")]).unwrap();
    assert_eq!(ent(ed.file(), 21), ent(&orig, 21));
    assert_eq!(
        nominal(ed.file(), 21),
        typed("IFCBOOLEAN", Value::Enum("T".into()))
    );
}

#[test]
fn remove_property_with_missing_set_is_invalid() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let err = ed.apply(&[rp(5, "Pset_Nope", "FireRating")]).unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &orig);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn remove_property_with_missing_property_is_invalid() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let err = ed.apply(&[rp(5, "Pset_WallCommon", "Nope")]).unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
    assert_eq!(ed.file(), &orig);
}

#[test]
fn remove_property_on_shared_set_copies_on_write() {
    // The slab keeps Mark = 'a' in the shared set; the wall's copy has no Mark.
    let orig = model(SHARED_SET);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[rp(5, "Pset_Shared", "Mark")]).unwrap();
    let f = ed.file();
    let wall_set = pset_named(f, 5, "Pset_Shared").expect("wall keeps a set");
    assert!(prop_named(f, wall_set, "Mark").is_none());
    assert_eq!(
        nominal(f, prop_named(f, 22, "Mark").unwrap()),
        typed("IFCLABEL", s("a"))
    );
    assert_eq!(refs(ent(f, 23), 4), vec![6]);
}

#[test]
fn remove_property_changeset_modifies_the_set() {
    let mut ed = Editor::new(model(BASE));
    let changes = ed.apply(&[rp(5, "Pset_WallCommon", "FireRating")]).unwrap();
    // The property entity may or may not remain in the file, so only the set is checked.
    assert_eq!(changes.modified, vec![22]);
    assert!(changes.added.is_empty());
}

#[test]
fn remove_property_undo_restores_the_original_file_exactly() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[rp(5, "Pset_WallCommon", "FireRating")]).unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
}

// ---------------------------------------------------------------------------
// Delete
// ---------------------------------------------------------------------------

#[test]
fn delete_of_unrelated_entity_removes_it_and_its_placement_chain() {
    // Slab #9 is in no relationship; its placement #8 and #7, #6 are used by it alone (v0.5.0).
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed.apply(&[del(9)]).unwrap();
    assert!(!ed.file().contains(9));
    assert_eq!(changes, cset(&[], &[], &[6, 7, 8, 9]));
    assert_eq!(changes, diff(&orig, ed.file()));
}

#[test]
fn delete_removes_the_id_from_a_containment_list_and_keeps_the_relationship() {
    let mut ed = Editor::new(model(CONT2));
    let changes = ed.apply(&[del(9)]).unwrap();
    let f = ed.file();
    assert_eq!(refs(ent(f, 40), 4), vec![5]);
    assert_eq!(changes, cset(&[], &[40], &[9]));
}

#[test]
fn delete_of_last_member_removes_the_emptied_containment_relationship() {
    // Relationship #40 relates only the slab, so it is removed as well.
    let mut ed = Editor::new(model(CONT1));
    let changes = ed.apply(&[del(9)]).unwrap();
    assert!(!ed.file().contains(40));
    assert_eq!(changes, cset(&[], &[], &[9, 40]));
}

#[test]
fn delete_removes_the_id_from_an_aggregation_list() {
    // Storey #32 leaves the list of rel #41, which keeps #30.
    let mut ed = Editor::new(model(AGG));
    let changes = ed.apply(&[del(32)]).unwrap();
    assert_eq!(refs(ent(ed.file(), 41), 5), vec![30]);
    assert_eq!(changes, cset(&[], &[41], &[32]));
}

#[test]
fn delete_of_a_related_object_keeps_a_property_relationship_with_others() {
    let mut ed = Editor::new(model(SHARED_SET));
    let changes = ed.apply(&[del(6)]).unwrap();
    assert_eq!(refs(ent(ed.file(), 23), 4), vec![5]);
    assert_eq!(changes, cset(&[], &[23], &[6]));
}

#[test]
fn delete_of_relating_object_removes_the_aggregation_relationship() {
    // Building #31 is the RelatingObject of #41 (a direct reference).
    let mut ed = Editor::new(model(AGG));
    let changes = ed.apply(&[del(31)]).unwrap();
    let f = ed.file();
    assert!(!f.contains(41));
    assert!(f.contains(30) && f.contains(32), "the storeys stay");
    assert_eq!(changes, cset(&[], &[], &[31, 41]));
}

#[test]
fn delete_of_storey_removes_containment_and_shrinks_aggregation() {
    // #40 has the storey as RelatingStructure (direct): removed.
    // #41 lists the storey: its list keeps #32, so it is modified.
    let mut ed = Editor::new(model(AGG));
    let changes = ed.apply(&[del(30)]).unwrap();
    let f = ed.file();
    assert!(!f.contains(40));
    assert_eq!(refs(ent(f, 41), 5), vec![32]);
    assert_eq!(changes, cset(&[], &[41], &[30, 40]));
}

#[test]
fn delete_of_element_removes_a_void_relationship_that_references_it_directly() {
    // RelatingBuildingElement is a direct reference, so #51 goes, and (v0.5.0) the opening #50 with
    // it: IFC has no opening without the element that it voids.
    let mut ed = Editor::new(model(VOID));
    let changes = ed.apply(&[del(5)]).unwrap();
    let f = ed.file();
    assert!(!f.contains(51));
    assert!(!f.contains(50));
    assert_eq!(changes, cset(&[], &[], &[5, 50, 51]));
}

#[test]
fn delete_of_element_cleans_its_property_relationship_and_reports_it() {
    // Relationship #23 relates only the wall: removed once its list is empty.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let changes = ed.apply(&[del(5)]).unwrap();
    assert!(!ed.file().contains(23));
    // (v0.5.0) The wall's placement chain #4, #3, #2 goes with it, and so does the property set #22
    // with its properties #20 and #21, which no other element has.
    assert_eq!(changes, cset(&[], &[], &[2, 3, 4, 5, 20, 21, 22, 23]));
    assert_eq!(changes, diff(&orig, ed.file()));
}

#[test]
fn delete_turns_a_direct_reference_in_a_plain_entity_into_null() {
    // #90 is not an IFCREL entity: its direct reference to #5 becomes $.
    let mut ed = Editor::new(model(NONREL));
    let changes = ed.apply(&[del(5)]).unwrap();
    let f = ed.file();
    assert_eq!(ent(f, 90).args, vec![s("note"), Value::Null, Value::Null]);
    assert_eq!(changes, cset(&[], &[90, 91], &[5]));
}

#[test]
fn delete_drops_the_reference_from_a_list_in_a_plain_entity() {
    let mut ed = Editor::new(model(NONREL));
    ed.apply(&[del(5)]).unwrap();
    assert_eq!(refs(ent(ed.file(), 91), 0), vec![9]);
}

#[test]
fn delete_removes_the_placement_chain_only_the_element_used() {
    // (v0.5.0) Placement #4, its axis #3 and point #2 were used by wall #5 alone, so they go too.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[del(5)]).unwrap();
    let f = ed.file();
    assert!(!f.contains(4) && !f.contains(3) && !f.contains(2));
    assert_eq!(ent(f, 1), ent(&orig, 1), "owner history stays");
}

#[test]
fn delete_then_undo_restores_the_original_file_including_entity_order() {
    // Wall #5 sits in the middle of the file.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[del(5)]).unwrap();
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
    let order_before: Vec<EntityId> = orig.iter().map(|e| e.id).collect();
    let order_after: Vec<EntityId> = ed.file().iter().map(|e| e.id).collect();
    assert_eq!(order_after, order_before);
}

#[test]
fn delete_then_redo_restores_the_post_apply_state() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[del(5)]).unwrap();
    let after = ed.file().clone();
    ed.undo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after);
}

// ---------------------------------------------------------------------------
// Errors, atomicity and history on failure
// ---------------------------------------------------------------------------

#[test]
fn error_variant_not_found_for_setter_on_missing_entity() {
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[set_name(999, Some("x"))]).unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
}

#[test]
fn error_variant_not_rooted_for_point_target() {
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[set_name(2, Some("x"))]).unwrap_err();
    assert!(matches!(err, EditError::NotRooted(2)));
}

#[test]
fn error_variant_not_rooted_for_a_property_value_with_a_text_name() {
    // (v0.5.0) IFCPROPERTYSINGLEVALUE can never have a GlobalId: refused as NotRooted, not BadGlobalId.
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[set_name(30, Some("x"))]).unwrap_err();
    assert!(
        matches!(err, EditError::NotRooted(30)),
        "gave {err:?}, expected NotRooted(30)"
    );
}

#[test]
fn delete_of_missing_entity_is_not_found() {
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[del(999)]).unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
}

#[test]
fn delete_of_unrooted_entity_is_not_rooted() {
    let mut ed = Editor::new(model(BASE));
    let err = ed.apply(&[del(2)]).unwrap_err();
    assert!(matches!(err, EditError::NotRooted(2)));
}

#[test]
fn failing_second_op_rolls_back_the_first_op() {
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let err = ed
        .apply(&[
            sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1)),
            set_name(999, Some("x")),
        ])
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
    assert_eq!(ed.file(), &orig);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn failing_transaction_restores_a_deleted_entity_to_its_original_position() {
    // Delete #5 (middle of the file), then fail on #999. Order must be unchanged.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let err = ed.apply(&[del(5), del(999)]).unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
    assert_eq!(ed.file(), &orig);
    let order_before: Vec<EntityId> = orig.iter().map(|e| e.id).collect();
    let order_after: Vec<EntityId> = ed.file().iter().map(|e| e.id).collect();
    assert_eq!(order_after, order_before);
}

#[test]
fn failure_after_move_and_new_set_rolls_back_every_op() {
    // Move, new property set and an unrooted target: nothing is applied.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    let err = ed
        .apply(&[
            mv(5, [1.0, 0.0, 0.0]),
            sp(5, "Pset_Custom", "Mark", PropertyValue::Int(1)),
            del(2),
        ])
        .unwrap_err();
    assert!(matches!(err, EditError::NotRooted(2)));
    assert_eq!(ed.file(), &orig);
    assert!(!ed.can_undo());
}

#[test]
fn failed_apply_keeps_the_redo_stack() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[set_name(5, Some("A"))]).unwrap();
    let after_a = ed.file().clone();
    ed.undo().unwrap();
    assert!(ed.apply(&[set_name(999, Some("x"))]).is_err());
    assert!(ed.can_redo());
    assert_eq!(ed.redo_len(), 1);
    ed.redo().unwrap();
    assert_eq!(ed.file(), &after_a);
}

#[test]
fn failed_apply_keeps_the_undo_stack() {
    // The failed transaction is not recorded: one undo returns to the original file.
    let orig = model(BASE);
    let mut ed = Editor::new(orig.clone());
    ed.apply(&[set_name(5, Some("A"))]).unwrap();
    assert!(ed
        .apply(&[set_name(5, Some("B")), set_name(999, None)])
        .is_err());
    assert_eq!(ed.undo_len(), 1);
    ed.undo().unwrap();
    assert_eq!(ed.file(), &orig);
    assert!(!ed.can_undo());
}

// ---------------------------------------------------------------------------
// GlobalIds of new entities
// ---------------------------------------------------------------------------

#[test]
fn new_global_ids_are_unique_across_transactions() {
    let mut ed = Editor::new(model(BASE));
    ed.apply(&[sp(5, "Pset_A", "K", PropertyValue::Int(1))])
        .unwrap();
    ed.apply(&[sp(5, "Pset_B", "K", PropertyValue::Int(2))])
        .unwrap();
    ed.apply(&[sp(9, "Pset_A", "K", PropertyValue::Int(3))])
        .unwrap();
    let f = ed.file();
    let gids: Vec<String> = f
        .iter()
        .filter_map(|e| e.str_at(0))
        .filter(|g| g.len() == 22)
        .map(str::to_string)
        .collect();
    assert!(gids.iter().all(|g| gid_valid(g)));
    let unique: BTreeSet<&String> = gids.iter().collect();
    assert_eq!(unique.len(), gids.len(), "GlobalIds must be unique");
}

// ---------------------------------------------------------------------------
// JSON forms
// ---------------------------------------------------------------------------

#[test]
fn move_op_json_form() {
    let op = EditOp::Move {
        id: 12,
        delta: [1.0, 0.0, 0.0],
    };
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        serde_json::json!({"op": "move", "id": 12, "delta": [1.0, 0.0, 0.0]})
    );
}

#[test]
fn set_property_json_example_round_trips() {
    let text = r#"{"op":"set_property","id":12,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}"#;
    let op: EditOp = serde_json::from_str(text).unwrap();
    assert_eq!(
        op,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_WallCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("90".into()),
        }
    );
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        serde_json::from_str::<serde_json::Value>(text).unwrap()
    );
}

#[test]
fn set_name_null_json_form() {
    let op: EditOp = serde_json::from_str(r#"{"op":"set_name","id":12,"value":null}"#).unwrap();
    assert_eq!(
        op,
        EditOp::SetName {
            id: 12,
            value: None
        }
    );
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        serde_json::json!({"op": "set_name", "id": 12, "value": null})
    );
}

#[test]
fn remaining_op_tags_deserialize() {
    let desc: EditOp =
        serde_json::from_str(r#"{"op":"set_description","id":1,"value":"d"}"#).unwrap();
    assert_eq!(
        desc,
        EditOp::SetDescription {
            id: 1,
            value: Some("d".into())
        }
    );
    let otype: EditOp =
        serde_json::from_str(r#"{"op":"set_object_type","id":1,"value":null}"#).unwrap();
    assert_eq!(otype, EditOp::SetObjectType { id: 1, value: None });
    let tag: EditOp = serde_json::from_str(r#"{"op":"set_tag","id":1,"value":"T"}"#).unwrap();
    assert_eq!(
        tag,
        EditOp::SetTag {
            id: 1,
            value: Some("T".into())
        }
    );
    let remove: EditOp =
        serde_json::from_str(r#"{"op":"remove_property","id":3,"pset":"P","name":"N"}"#).unwrap();
    assert_eq!(remove, rp(3, "P", "N"));
    let delete: EditOp = serde_json::from_str(r#"{"op":"delete","id":7}"#).unwrap();
    assert_eq!(delete, del(7));
}

#[test]
fn unknown_op_tag_is_rejected() {
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"explode","id":1}"#).is_err());
}

#[test]
fn op_missing_a_required_field_is_rejected() {
    // Move requires delta.
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"move","id":1}"#).is_err());
}

#[test]
fn property_value_deserializes_untagged_json_scalars() {
    assert_eq!(
        serde_json::from_str::<PropertyValue>("true").unwrap(),
        PropertyValue::Bool(true)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("3").unwrap(),
        PropertyValue::Int(3)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("3.5").unwrap(),
        PropertyValue::Real(3.5)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("\"x\"").unwrap(),
        PropertyValue::Text("x".into())
    );
}

#[test]
fn property_value_serializes_as_plain_json_scalars() {
    assert_eq!(
        serde_json::to_string(&PropertyValue::Bool(false)).unwrap(),
        "false"
    );
    assert_eq!(
        serde_json::to_string(&PropertyValue::Int(-4)).unwrap(),
        "-4"
    );
    assert_eq!(
        serde_json::to_string(&PropertyValue::Real(2.5)).unwrap(),
        "2.5"
    );
    assert_eq!(
        serde_json::to_string(&PropertyValue::Text("hi".into())).unwrap(),
        "\"hi\""
    );
}

#[test]
fn every_op_round_trips_through_json() {
    let ops = vec![
        set_name(1, Some("n")),
        set_description(2, None),
        set_object_type(3, Some("t")),
        set_tag(4, None),
        mv(5, [0.5, -1.0, 2.0]),
        sp(6, "P", "N", PropertyValue::Real(1.25)),
        rp(7, "P", "N"),
        del(8),
    ];
    for op in ops {
        let text = serde_json::to_string(&op).unwrap();
        let back: EditOp = serde_json::from_str(&text).unwrap();
        assert_eq!(back, op, "via {text}");
    }
}

#[test]
fn changeset_json_form_has_added_modified_removed() {
    let changes = cset(&[3], &[1, 2], &[9]);
    assert_eq!(
        serde_json::to_value(&changes).unwrap(),
        serde_json::json!({"added": [3], "modified": [1, 2], "removed": [9]})
    );
}
