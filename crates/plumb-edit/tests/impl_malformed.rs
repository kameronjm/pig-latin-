//! Malformed input never panics: dangling references, short entities, non-list sets and cycles.
//! Every op on every id either succeeds or leaves the file exactly as it was.

use plumb_edit::{EditOp, Editor, PropertyValue};
use plumb_step::StepFile;

const MALFORMED: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('','',(''),(''),'','','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCCARTESIANPOINT((0.,0.,0.));
#2=IFCAXIS2PLACEMENT3D(#1);
#3=IFCLOCALPLACEMENT(#999,#2);
#4=IFCLOCALPLACEMENT($,#777);
#5=IFCWALL('0000000000000000000005',#99,$,$,$,#4,#5,$);
#6=IFCPROPERTYSET('0000000000000000000006',$,'P',$,$);
#7=IFCPROPERTYSINGLEVALUE('N');
#8=IFCRELDEFINESBYPROPERTIES('0000000000000000000008',$,$,$,(#5),#6);
#9=IFCRELDEFINESBYPROPERTIES('0000000000000000000009',$,$,$,#5,#999);
#10=IFCRELDEFINESBYPROPERTIES('0000000000000000000010',$,$,$,(#5,#5,#5),#6);
#11=IFCWALL('0000000000000000000011',#5,'W',$,$,#3,$,$);
#12=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000012',$,$,$,(#11,#12),#12);
#13=IFCRELDEFINESBYPROPERTIES('0000000000000000000013',$,$,$,(#11),#13);
ENDSEC;
END-ISO-10303-21;
";

fn every_op(id: u64) -> Vec<EditOp> {
    let value = Some("v".to_string());
    vec![
        EditOp::SetName {
            id,
            value: value.clone(),
        },
        EditOp::SetDescription { id, value: None },
        EditOp::SetObjectType {
            id,
            value: value.clone(),
        },
        EditOp::SetTag { id, value },
        EditOp::Move {
            id,
            delta: [1.0, 1.0, 0.0],
        },
        EditOp::Move {
            id,
            delta: [0.0, 0.0, 2.0],
        },
        EditOp::SetProperty {
            id,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Int(1),
        },
        EditOp::SetProperty {
            id,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Text("t".into()),
        },
        EditOp::RemoveProperty {
            id,
            pset: "P".into(),
            name: "N".into(),
        },
        EditOp::Delete { id },
    ]
}

#[test]
fn malformed_files_never_panic_and_failures_change_nothing() {
    let base = StepFile::parse(MALFORMED.as_bytes()).expect("malformed model still parses");
    let ids: Vec<u64> = base
        .iter()
        .map(|e| e.id)
        .chain([0, 999, u64::MAX])
        .collect();
    for id in ids {
        for op in every_op(id) {
            let mut ed = Editor::new(base.clone());
            let before = ed.file().clone();
            match ed.apply(std::slice::from_ref(&op)) {
                Ok(cs) => {
                    if cs.added.is_empty() && cs.modified.is_empty() && cs.removed.is_empty() {
                        // (v0.4.2) A transaction whose changeset is empty records nothing.
                        assert_eq!(ed.undo_len(), 0, "no-op {op:?} recorded an undo step");
                        assert_eq!(ed.file(), &before, "no-op {op:?} changed the file");
                    } else {
                        assert!(ed.undo().is_some());
                        assert_eq!(ed.file(), &before, "undo of {op:?}");
                    }
                }
                Err(_) => {
                    assert_eq!(ed.file(), &before, "failed {op:?} changed the file");
                    assert_eq!(ed.undo_len(), 0);
                }
            }
        }
    }
}

#[test]
fn malformed_batches_roll_back_completely() {
    let base = StepFile::parse(MALFORMED.as_bytes()).unwrap();
    let mut ed = Editor::new(base.clone());
    let batch = [
        EditOp::SetProperty {
            id: 8,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Bool(true),
        },
        EditOp::Move {
            id: 11,
            delta: [1.0, 0.0, 0.0],
        },
        EditOp::Delete { id: 12 },
        // (v0.5.0) Not there, and not gone with an earlier delete either.
        EditOp::Delete { id: 4242 },
    ];
    assert!(ed.apply(&batch).is_err());
    assert_eq!(ed.file(), &base);
}

#[test]
fn generated_global_ids_are_deterministic_and_distinct() {
    let base = StepFile::parse(MALFORMED.as_bytes()).unwrap();
    let batch = [EditOp::SetProperty {
        id: 11,
        pset: "Pset_New".into(),
        name: "Fire".into(),
        value: PropertyValue::Text("A".into()),
    }];
    let mut first = Editor::new(base.clone());
    let mut second = Editor::new(base);
    first.apply(&batch).unwrap();
    second.apply(&batch).unwrap();
    assert_eq!(
        first.file().to_step_string(),
        second.file().to_step_string()
    );

    let mut third = Editor::new(first.file().clone());
    third
        .apply(&[EditOp::SetProperty {
            id: 11,
            pset: "Pset_Other".into(),
            name: "Fire".into(),
            value: PropertyValue::Text("B".into()),
        }])
        .unwrap();
    let mut gids: Vec<String> = third
        .file()
        .iter()
        .filter(|e| e.is("IFCPROPERTYSET") || e.is("IFCRELDEFINESBYPROPERTIES"))
        .filter_map(|e| e.str_at(0).map(str::to_string))
        .collect();
    assert!(gids
        .iter()
        .all(|g| g.chars().count() == 22 && plumb_ifc::global_id_to_u128(g).is_some()));
    let total = gids.len();
    gids.sort();
    gids.dedup();
    assert_eq!(gids.len(), total, "GlobalIds are distinct");
}
