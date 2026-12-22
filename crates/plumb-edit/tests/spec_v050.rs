//! Acceptance tests for edits that would damage the model (v0.5.0, docs/ARCHITECTURE.md,
//! plumb-edit): text written over a reference, a project deleted, a coordinate that overflows.

use plumb_edit::{EditError, EditOp, Editor};
use plumb_step::{EntityId, StepFile, Value};

/// One entity of every kind the rules name. Ids say what they are.
fn model() -> StepFile {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
        #1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#90),#91);\n\
        #2=IFCBUILDINGSTOREY('0000000000000000000002',$,'L',$,$,$,$,'Long',.ELEMENT.,0.);\n\
        #3=IFCSPACE('0000000000000000000003',$,'101',$,$,$,$,'Kitchen',.ELEMENT.,.INTERNAL.,$);\n\
        #10=IFCWALL('0000000000000000000010',$,'W',$,'Type','','','T',$);\n\
        #11=IFCOPENINGELEMENT('0000000000000000000011',$,'O',$,$,$,$,$,$);\n\
        #12=IFCGRID('0000000000000000000012',$,'G',$,$,$,$,(#92),(#93),$,$);\n\
        #13=IFCANNOTATION('0000000000000000000013',$,'A',$,$,$,$,$);\n\
        #14=IFCPROXY('0000000000000000000014',$,'X',$,$,$,$,.NOTDEFINED.,'T');\n\
        #15=IFCDUCTSEGMENT('0000000000000000000015',$,'D',$,$,#80,$,'T',$);\n\
        #20=IFCWALLTYPE('0000000000000000000020',$,'WT',$,$,(#40),$,'T',$,.STANDARD.);\n\
        #21=IFCDOORSTYLE('0000000000000000000021',$,'DS',$,$,$,$,$,.NOTDEFINED.,.NOTDEFINED.,.F.,.F.);\n\
        #22=IFCTASKTYPE('0000000000000000000022',$,'TT',$,$,$,'id','Long',$,.NOTDEFINED.,$);\n\
        #23=IFCCREWRESOURCETYPE('0000000000000000000023',$,'RT',$,$,$,'id','Long',$,$,$,.NOTDEFINED.);\n\
        #30=IFCRELAGGREGATES('0000000000000000000030',$,$,$,#1,(#2));\n\
        #31=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000031',$,$,$,(#10,#15),#2);\n\
        #32=IFCRELDEFINESBYPROPERTIES('0000000000000000000032',$,$,$,(#10),#40);\n\
        #33=IFCRELDEFINESBYTYPE('0000000000000000000033',$,$,$,(#10),#20);\n\
        #40=IFCPROPERTYSET('0000000000000000000040',$,'PS',$,(#41));\n\
        #41=IFCPROPERTYSINGLEVALUE('Fire',$,IFCLABEL('1 HR'),$);\n\
        #80=IFCLOCALPLACEMENT($,#81);\n\
        #81=IFCAXIS2PLACEMENT3D(#82,$,$);\n\
        #82=IFCCARTESIANPOINT((1.,2.,1.E308));\n\
        #90=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,$,$);\n\
        #91=IFCUNITASSIGNMENT(());\n\
        #92=IFCGRIDAXIS($,$,.T.);\n\
        #93=IFCGRIDAXIS($,$,.T.);\nENDSEC;\nEND-ISO-10303-21;\n";
    StepFile::parse(text.as_bytes()).expect("the model parses")
}

fn object_type(id: EntityId) -> EditOp {
    EditOp::SetObjectType {
        id,
        value: Some("New".into()),
    }
}

fn tag(id: EntityId) -> EditOp {
    EditOp::SetTag {
        id,
        value: Some("New".into()),
    }
}

/// Applies `op` and expects it to be refused with exactly `text`, and the file unchanged.
fn refused(op: EditOp, text: &str) {
    let before = model();
    let mut editor = Editor::new(before.clone());
    // A good operation before it is undone with it.
    let first = EditOp::SetName {
        id: 10,
        value: Some("Renamed".into()),
    };
    match editor.apply(&[first, op.clone()]) {
        Err(EditError::Invalid(got)) => assert_eq!(got, text, "{op:?}"),
        other => panic!("{op:?}: {other:?}"),
    }
    assert_eq!(editor.file(), &before, "{op:?}");
    assert_eq!(editor.undo_len(), 0);
}

/// Applies `op` and expects argument `index` of entity `id` to hold the new text.
fn accepted(op: EditOp, id: EntityId, index: usize) {
    let mut editor = Editor::new(model());
    let changes = editor.apply(std::slice::from_ref(&op)).expect("applies");
    assert_eq!(changes.modified, [id], "{op:?}");
    let entity = editor.file().get(id).expect("the entity");
    assert_eq!(entity.args[index], Value::String("New".into()), "{op:?}");
}

#[test]
fn an_object_type_is_only_written_where_there_is_one() {
    for id in [1, 2, 3, 10, 11, 12, 13, 14, 15] {
        accepted(object_type(id), id, 4);
    }
    for (id, name) in [
        (20, "IfcWallType"),
        (30, "IfcRelAggregates"),
        (31, "IfcRelContainedInSpatialStructure"),
        (32, "IfcRelDefinesByProperties"),
        (40, "IfcPropertySet"),
    ] {
        refused(
            object_type(id),
            &format!("#{id} is an {name}, which has no object type"),
        );
    }
}

#[test]
fn a_tag_is_only_written_where_there_is_one() {
    for id in [10, 11, 15, 20, 21] {
        accepted(tag(id), id, 7);
    }
    for (id, name) in [
        (1, "IfcProject"),
        (2, "IfcBuildingStorey"),
        (3, "IfcSpace"),
        (12, "IfcGrid"),
        (13, "IfcAnnotation"),
        (14, "IfcProxy"),
        (30, "IfcRelAggregates"),
        (33, "IfcRelDefinesByType"),
        (40, "IfcPropertySet"),
    ] {
        refused(tag(id), &format!("#{id} is an {name}, which has no tag"));
    }
    // Type objects of processes and resources have something else there.
    for id in [22, 23] {
        let mut editor = Editor::new(model());
        assert!(matches!(
            editor.apply(&[tag(id)]),
            Err(EditError::Invalid(text)) if text.ends_with(", which has no tag")
        ));
        assert_eq!(editor.file(), &model());
    }
}

#[test]
fn clearing_is_refused_in_the_same_places() {
    let clear = |id| EditOp::SetTag { id, value: None };
    refused(clear(2), "#2 is an IfcBuildingStorey, which has no tag");
    let mut editor = Editor::new(model());
    editor.apply(&[clear(10)]).expect("a wall has a tag");
    assert_eq!(editor.file().get(10).unwrap().args[7], Value::Null);
}

#[test]
fn names_and_descriptions_can_still_be_written_on_every_rooted_entity() {
    for id in [1, 2, 3, 10, 20, 30, 31, 32, 40] {
        let mut editor = Editor::new(model());
        editor
            .apply(&[
                EditOp::SetName {
                    id,
                    value: Some("N".into()),
                },
                EditOp::SetDescription {
                    id,
                    value: Some("D".into()),
                },
            ])
            .expect("applies");
        let args = &editor.file().get(id).unwrap().args;
        assert_eq!(args[2], Value::String("N".into()));
        assert_eq!(args[3], Value::String("D".into()));
    }
}

#[test]
fn the_entity_is_checked_before_its_type() {
    let mut editor = Editor::new(model());
    for op in [object_type(777), tag(777), EditOp::Delete { id: 777 }] {
        assert!(matches!(editor.apply(&[op]), Err(EditError::NotFound(777))));
    }
    for op in [object_type(41), tag(41)] {
        assert!(matches!(
            editor.apply(&[op]),
            Err(EditError::NotRooted(41)) | Err(EditError::BadGlobalId(41, _))
        ));
    }
}

#[test]
fn a_move_beyond_the_range_of_numbers_is_refused() {
    let before = model();
    let mut editor = Editor::new(before.clone());
    let up = |z: f64| EditOp::Move {
        id: 15,
        delta: [0.0, 0.0, z],
    };
    assert!(matches!(
        editor.apply(&[up(1e308)]),
        Err(EditError::Invalid(_))
    ));
    assert_eq!(editor.file(), &before);
    // Each of these is fine on its own; the second one goes too far.
    assert!(matches!(
        editor.apply(&[up(0.5e308), up(0.5e308)]),
        Err(EditError::Invalid(_))
    ));
    assert_eq!(editor.file(), &before);
    assert_eq!(editor.undo_len(), 0);
    editor.apply(&[up(-1e308)]).expect("a move back is fine");
    let text = editor.file().to_step_string();
    assert!(text.contains("IFCCARTESIANPOINT((1.,2.,0.))"), "{text}");
}

#[test]
fn the_project_cannot_be_deleted() {
    refused(
        EditOp::Delete { id: 1 },
        "#1 is the IfcProject, which every IFC file needs",
    );
    // Everything else can.
    let mut editor = Editor::new(model());
    editor
        .apply(&[EditOp::Delete { id: 2 }, EditOp::Delete { id: 10 }])
        .expect("a storey and a wall can be deleted");
    assert!(editor.file().get(2).is_none() && editor.file().get(10).is_none());
}

#[test]
fn a_property_value_that_is_none_is_an_error_that_says_what_is_allowed() {
    let op = |value: &str| {
        let text =
            format!(r#"{{"op":"set_property","id":1,"pset":"P","name":"N","value":{value}}}"#);
        serde_json::from_str::<EditOp>(&text)
    };
    for value in ["null", "[1]", "{}"] {
        let why = op(value).expect_err(value).to_string();
        assert!(
            why.contains("text, a number, true or false"),
            "{value}: {why}"
        );
        assert!(!why.contains("untagged"), "{value}: {why}");
    }
    for value in [
        "9223372036854775807",
        "-9223372036854775808",
        "1.5",
        "true",
        "\"x\"",
    ] {
        assert!(op(value).is_ok(), "{value}");
    }
    let why = op("9223372036854775808")
        .expect_err("too large")
        .to_string();
    assert!(why.contains("9223372036854775808 is too large"), "{why}");
}
