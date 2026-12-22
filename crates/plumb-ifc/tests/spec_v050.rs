//! Acceptance tests for box shapes (v0.5.0, docs/ARCHITECTURE.md, plumb-ifc, "Box shapes").

use plumb_ifc::IfcIndex;
use plumb_step::{EntityId, StepFile, Value};

/// A model with walls #11 to #19 (and storey #5), and `extra` instances. The walls have a shape:
/// an element without one is never a box shape (spec_v050_no_shape.rs).
fn model(extra: &str) -> StepFile {
    let walls: String = (11..=19)
        .map(|id| format!("#{id}=IFCWALL('00000000000000000000{id}',$,'W{id}',$,$,$,#6,$,$);\n"))
        .collect();
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #5=IFCBUILDINGSTOREY('0000000000000000000005',$,'L1',$,$,$,$,$,.ELEMENT.,0.);\n\
         #6=IFCPRODUCTDEFINITIONSHAPE($,$,());\n\
         {walls}{extra}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("the model parses")
}

/// A property set `set` with `props`, related to `elements`.
fn pset(set: EntityId, name: &str, props: &[(&str, &str)], elements: &str) -> String {
    let mut out = String::new();
    let mut refs = Vec::new();
    for (i, (key, value)) in props.iter().enumerate() {
        let id = set + 1 + i as EntityId;
        out.push_str(&format!(
            "#{id}=IFCPROPERTYSINGLEVALUE('{key}',$,{value},$);\n"
        ));
        refs.push(format!("#{id}"));
    }
    out.push_str(&format!(
        "#{set}=IFCPROPERTYSET('00000000000000000{set}',$,'{name}',$,({}));\n#{}=IFCRELDEFINESBYPROPERTIES('10000000000000000{set}',$,$,$,({elements}),#{set});\n",
        refs.join(","),
        set + 90
    ));
    out
}

const SET: &str = "RvtElementRecordGeometry";
const BOX: &str = "IFCTEXT('partition_element_record_bbox')";

fn boxes(file: &StepFile) -> Vec<EntityId> {
    let index = IfcIndex::build(file);
    let found: Vec<EntityId> = (1..400).filter(|&id| index.is_box_shape(id)).collect();
    let elements = index
        .elements()
        .iter()
        .filter(|e| index.is_box_shape(e.id))
        .count();
    assert_eq!(index.box_shapes(), elements);
    found
}

#[test]
fn both_markers_make_a_box_shape() {
    let file = model(
        &[
            pset(100, SET, &[("BodySource", BOX)], "#11"),
            pset(
                200,
                SET,
                &[
                    ("LevelBindSource", "IFCTEXT('x')"),
                    ("BodySource", "IFCTEXT('partition_beam_box_along_axis')"),
                    ("ProfileResolved", "IFCBOOLEAN(.F.)"),
                ],
                "#12,#13",
            ),
        ]
        .concat(),
    );
    assert_eq!(boxes(&file), [11, 12, 13]);
}

#[test]
fn a_label_or_a_plain_string_is_the_text_too() {
    let file = model(
        &[
            pset(
                100,
                SET,
                &[("BodySource", "IFCLABEL('partition_element_record_bbox')")],
                "#11",
            ),
            pset(
                200,
                SET,
                &[("BodySource", "'partition_element_record_bbox'")],
                "#12",
            ),
        ]
        .concat(),
    );
    assert_eq!(boxes(&file), [11, 12]);
}

#[test]
fn anything_else_is_not_a_box_shape() {
    // What it is, the name of the set, and its properties.
    type Case = (
        &'static str,
        &'static str,
        Vec<(&'static str, &'static str)>,
    );
    let cases: Vec<Case> = vec![
        (
            "a decoded shape",
            SET,
            vec![("BodySource", "IFCTEXT('saved_graphics_mesh')")],
        ),
        (
            "a resolved profile",
            SET,
            vec![("BodySource", BOX), ("ProfileResolved", "IFCBOOLEAN(.T.)")],
        ),
        ("another set", "Pset_WallCommon", vec![("BodySource", BOX)]),
        (
            "another case of the set name",
            "rvtelementrecordgeometry",
            vec![("BodySource", BOX)],
        ),
        ("another property", SET, vec![("ThicknessSource", BOX)]),
        (
            "another case of the property",
            SET,
            vec![("bodysource", BOX)],
        ),
        (
            "another case of the value",
            SET,
            vec![("BodySource", "IFCTEXT('Partition_Element_Record_Bbox')")],
        ),
        ("a number", SET, vec![("BodySource", "IFCINTEGER(1)")]),
        ("a null", SET, vec![("BodySource", "$")]),
        ("an empty set", SET, vec![]),
    ];
    for (what, name, props) in cases {
        let file = model(&pset(100, name, &props, "#11,#12"));
        assert_eq!(boxes(&file), [0 as EntityId; 0], "{what}");
    }
    assert_eq!(boxes(&model("")), [0 as EntityId; 0]);
}

#[test]
fn one_of_several_sets_is_enough() {
    let file = model(
        &[
            pset(
                100,
                SET,
                &[("BodySource", "IFCTEXT('saved_graphics_mesh')")],
                "#11",
            ),
            pset(200, SET, &[("BodySource", BOX)], "#11"),
            pset(300, SET, &[("ProfileResolved", "IFCBOOLEAN(.T.)")], "#11"),
        ]
        .concat(),
    );
    assert_eq!(boxes(&file), [11]);
}

#[test]
fn only_elements_are_box_shapes() {
    // The storey, a missing id and the property set itself are no elements.
    let file = model(&pset(100, SET, &[("BodySource", BOX)], "#5,#11,#350,#100"));
    assert_eq!(boxes(&file), [11]);
}

#[test]
fn malformed_sets_are_ignored() {
    for extra in [
        // The set is missing, is not a set, has no list, or holds references to nothing.
        "#190=IFCRELDEFINESBYPROPERTIES('1000000000000000000100',$,$,$,(#11),#100);",
        "#100=IFCWALLTYPE('0000000000000000000100',$,'RvtElementRecordGeometry',$,$,$,$,$,$,.SOLIDWALL.);\n#190=IFCRELDEFINESBYPROPERTIES('1000000000000000000100',$,$,$,(#11),#100);",
        "#100=IFCPROPERTYSET('0000000000000000000100',$,'RvtElementRecordGeometry',$,$);\n#190=IFCRELDEFINESBYPROPERTIES('1000000000000000000100',$,$,$,(#11),#100);",
        "#100=IFCPROPERTYSET('0000000000000000000100',$,'RvtElementRecordGeometry',$,(#777,$,'x',4.));\n#190=IFCRELDEFINESBYPROPERTIES('1000000000000000000100',$,$,$,(#11),#100);",
        "#100=IFCPROPERTYSET('0000000000000000000100',$,'RvtElementRecordGeometry',$,());\n#190=IFCRELDEFINESBYPROPERTIES('1000000000000000000100',$,$,$,$,#100);",
    ] {
        assert_eq!(boxes(&model(extra)), [0 as EntityId; 0], "{extra}");
    }
}

#[test]
fn an_edit_of_the_property_changes_the_answer() {
    let mut file = model(&pset(100, SET, &[("BodySource", BOX)], "#11"));
    assert_eq!(boxes(&file), [11]);
    file.get_mut(101).unwrap().args[2] = Value::Typed(
        "IFCTEXT".into(),
        Box::new(Value::String("measured on site".into())),
    );
    assert_eq!(boxes(&file), [0 as EntityId; 0]);
    let mut file = model(&pset(100, SET, &[("BodySource", BOX)], "#11"));
    file.remove(190);
    assert_eq!(boxes(&file), [0 as EntityId; 0]);
}
