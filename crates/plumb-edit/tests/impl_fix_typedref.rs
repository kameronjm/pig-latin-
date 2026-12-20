//! Hunt tests for plumb-edit (editB). Each test quotes the contract sentence it enforces.

use plumb_edit::{EditOp, Editor};
use plumb_step::{EntityId, StepFile, Value};

fn gid(n: u32) -> String {
    format!("{n:0>22}")
}

fn parse(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{body}ENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test model parses")
}

/// A typed parameter wrapping a reference to a deleted element must not survive the delete.
/// Contract (plumb-edit Semantics, Delete): "Then for every entity that referenced it: ...
/// in a non-relationship entity, a direct reference becomes `$`."
#[test]
fn delete_clears_reference_wrapped_in_typed_parameter() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#41=IFCPROPERTYSINGLEVALUE('Probe',$,IFCLABEL(#10),$);\n",
        gid(10)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    let dangling: Vec<EntityId> = ed
        .file()
        .iter()
        .filter(|e| e.refs().contains(&10))
        .map(|e| e.id)
        .collect();
    assert!(
        dangling.is_empty(),
        "entities still reference deleted #10: {dangling:?}"
    );
}

/// Undo must restore the original text exactly, and redo must reproduce the post-delete text.
fn assert_round_trip(body: &str, id: EntityId) {
    let original = parse(body).to_step_string();
    let mut ed = Editor::new(parse(body));
    ed.apply(&[EditOp::Delete { id }]).expect("delete succeeds");
    let after = ed.file().to_step_string();
    assert!(
        !ed.file().iter().any(|e| e.refs().contains(&id)),
        "an entity still references #{id}"
    );
    ed.undo().expect("undo available");
    assert_eq!(
        ed.file().to_step_string(),
        original,
        "undo restores the file"
    );
    ed.redo().expect("redo available");
    assert_eq!(
        ed.file().to_step_string(),
        after,
        "redo reproduces the delete"
    );
}

/// A typed reference inside a list is removed from that list; the other items stay.
#[test]
fn delete_removes_typed_reference_from_list() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#11=IFCWALL('{}',$,'V',$,$,#3,$,$);\n\
#41=IFCPROPERTYENUMERATEDVALUE('Probe',$,(IFCLABEL(#10),#11,IFCLABEL('x')),$);\n",
        gid(10),
        gid(11)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    let probe = ed.file().get(41).expect("probe kept");
    assert_eq!(probe.list_at(2).expect("list").len(), 2);
    assert!(!ed.file().iter().any(|e| e.refs().contains(&10)));
    assert_round_trip(&body, 10);
}

/// Typed values wrapping a list, nested inside a list, are cleaned too.
#[test]
fn delete_removes_typed_reference_in_nested_list() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#11=IFCWALL('{}',$,'V',$,$,#3,$,$);\n\
#41=IFCPROPERTYENUMERATEDVALUE('Probe',$,((IFCLABEL(#10)),(#10,#11)),$);\n\
#42=IFCPROPERTYSINGLEVALUE('Wrap',$,IFCLABEL((#10,#11)),$);\n",
        gid(10),
        gid(11)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    assert!(!ed.file().iter().any(|e| e.refs().contains(&10)));
    let outer = ed
        .file()
        .get(41)
        .expect("kept")
        .list_at(2)
        .expect("outer")
        .to_vec();
    assert_eq!(
        outer.len(),
        2,
        "the inner list emptied, the outer list keeps both items"
    );
    assert_eq!(outer[0], Value::List(Vec::new()));
    assert_eq!(outer[1].as_list().expect("inner").len(), 1);
    assert_round_trip(&body, 10);
}

/// A typed direct argument of a non-relationship becomes `$`.
#[test]
fn delete_nulls_typed_direct_argument() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#41=IFCPROPERTYSINGLEVALUE('Probe',$,IFCLABEL(#10),IFCLABEL(#10));\n",
        gid(10)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    let probe = ed.file().get(41).expect("probe kept");
    assert!(probe.arg(2).is_some_and(plumb_step::Value::is_null));
    assert!(probe.arg(3).is_some_and(plumb_step::Value::is_null));
    assert_round_trip(&body, 10);
}

/// A relationship whose only related object is referenced through a typed value is deleted,
/// as with a plain reference.
#[test]
fn delete_removes_relationship_referenced_through_typed_list() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#11=IFCWALL('{}',$,'V',$,$,#3,$,$);\n\
#50=IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(IFCLABEL(#10)),#60);\n\
#51=IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(IFCLABEL(#10),#11),#60);\n\
#60=IFCPROPERTYSET('{}',$,'Pset',$,(#70));\n\
#70=IFCPROPERTYSINGLEVALUE('P',$,IFCLABEL('v'),$);\n",
        gid(10),
        gid(11),
        gid(50),
        gid(51),
        gid(60)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    assert!(
        ed.file().get(50).is_none(),
        "relationship emptied by the delete is removed"
    );
    let kept = ed
        .file()
        .get(51)
        .expect("relationship with another object kept");
    assert_eq!(kept.list_at(4).expect("objects").len(), 1);
    assert!(!ed.file().iter().any(|e| e.refs().contains(&10)));
    assert_round_trip(&body, 10);
}

/// A relationship whose relating object is a typed direct reference is deleted.
#[test]
fn delete_removes_relationship_with_typed_direct_reference() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#11=IFCWALL('{}',$,'V',$,$,#3,$,$);\n\
#50=IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#11),IFCLABEL(#10));\n",
        gid(10),
        gid(11),
        gid(50)
    );
    let mut ed = Editor::new(parse(&body));
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    assert!(ed.file().get(50).is_none());
    assert!(ed.file().get(11).is_some());
    assert_round_trip(&body, 10);
}

/// Typed values in extra complex parts are cleaned as well.
#[test]
fn delete_cleans_typed_reference_in_complex_part() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#41=IFCPROPERTYSINGLEVALUE('Probe',$,IFCLABEL('x'),$);\n",
        gid(10)
    );
    let mut file = parse(&body);
    let mut probe = file.get(41).cloned().expect("probe");
    probe.extra_parts.push((
        "IFCLABEL".to_string(),
        vec![Value::Typed("IFCLABEL".into(), Box::new(Value::Ref(10)))],
    ));
    file.replace(probe);
    assert!(file.get(41).expect("probe").refs().contains(&10));
    let mut ed = Editor::new(file);
    ed.apply(&[EditOp::Delete { id: 10 }])
        .expect("delete succeeds");
    assert!(!ed.file().iter().any(|e| e.refs().contains(&10)));
}

/// A failing batch that deletes a typed-referenced entity leaves the file unchanged.
#[test]
fn failing_batch_after_typed_delete_rolls_back() {
    let body = format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#10=IFCWALL('{}',$,'W',$,$,#3,$,$);\n\
#41=IFCPROPERTYSINGLEVALUE('Probe',$,IFCLABEL(#10),$);\n",
        gid(10)
    );
    let original = parse(&body).to_step_string();
    let mut ed = Editor::new(parse(&body));
    let result = ed.apply(&[EditOp::Delete { id: 10 }, EditOp::Delete { id: 999 }]);
    assert!(result.is_err());
    assert_eq!(ed.file().to_step_string(), original);
    assert!(!ed.can_undo());
}
