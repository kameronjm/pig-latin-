//! Acceptance tests for box shapes in the session and the MCP tools (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-ifc "Box shapes" and plumb-core).

use plumb_core::{ClashSpec, EditOp, PlumbTools, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::{json, Value as Json};

/// Four 1 m cubes in a row, each overlapping the next by 0.2 m. With `marked`, #40 (the second) and
/// #60 (the fourth) carry rvt-rs's box marker.
fn row_of_cubes(marked: bool) -> String {
    let mut s = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#5,$);\n\
         #4=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
         #5=IFCAXIS2PLACEMENT3D(#6,$,$);\n\
         #6=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #7=IFCDIRECTION((0.,0.,1.));\n\
         #8=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.,1.);\n\
         #9=IFCEXTRUDEDAREASOLID(#8,#5,#7,1.);\n\
         #20=IFCBUILDINGSTOREY('0000000000000000000020',$,'L1',$,$,$,$,$,.ELEMENT.,0.);\n",
    );
    for k in 0..4 {
        let id = 30 + 10 * k;
        s.push_str(&format!(
            "#{id}=IFCWALL('00000000000000000000{id}',$,'Cube {k}',$,$,#{},#{},$,$);\n\
             #{}=IFCLOCALPLACEMENT($,#{});\n\
             #{}=IFCAXIS2PLACEMENT3D(#{},$,$);\n\
             #{}=IFCCARTESIANPOINT(({:?},0.,0.));\n\
             #{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n\
             #{}=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#9));\n",
            id + 1,
            id + 4,
            id + 1,
            id + 2,
            id + 2,
            id + 3,
            id + 3,
            0.8 * f64::from(k),
            id + 4,
            id + 5,
            id + 5
        ));
    }
    if marked {
        s.push_str(
            "#90=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);\n\
             #91=IFCPROPERTYSET('0000000000000000000091',$,'RvtElementRecordGeometry',$,(#90));\n\
             #92=IFCRELDEFINESBYPROPERTIES('0000000000000000000092',$,$,$,(#40,#60),#91);\n",
        );
    }
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s
}

fn open(marked: bool) -> Session {
    Session::from_bytes(row_of_cubes(marked).as_bytes()).expect("the model opens")
}

fn json_of(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).expect("serializes")
}

#[test]
fn the_summary_and_the_details_name_box_shapes() {
    let mut session = open(true);
    let summary = session.summary();
    assert_eq!((summary.elements, summary.box_shapes), (4, 2));
    assert_eq!(json_of(&summary)["box_shapes"], 2);
    for (id, want) in [(30, false), (40, true), (50, false), (60, true)] {
        let details = session.details(id).expect("an element");
        assert_eq!(details.box_shape, want, "#{id}");
        assert_eq!(
            json_of(&details).get("box_shape"),
            want.then_some(json!(true)).as_ref()
        );
    }
}

#[test]
fn clashes_with_a_box_shape_are_marked_and_counted() {
    let mut session = open(true);
    let report = session.clash(&ClashSpec::default());
    // 30-40 and 40-50 and 50-60 overlap; every one of them touches #40 or #60.
    let rows: Vec<(u64, u64, bool)> = report
        .clashes
        .iter()
        .map(|c| (c.a.id, c.b.id, c.box_shape))
        .collect();
    assert_eq!(rows, [(30, 40, true), (40, 50, true), (50, 60, true)]);
    assert_eq!((report.total, report.box_shapes), (3, 3));

    // The count covers the clashes a limit leaves out.
    let limited = session.clash(&ClashSpec {
        limit: Some(1),
        ..ClashSpec::default()
    });
    assert_eq!((limited.clashes.len(), limited.box_shapes), (1, 3));
    assert_eq!(json_of(&limited)["box_shapes"], 3);
    assert_eq!(json_of(&limited)["clashes"][0]["box_shape"], true);

    // Move the last cube away: two clashes are left, and the first pair is marked through `b`.
    session
        .apply(&[EditOp::Move {
            id: 60,
            delta: [50.0, 0.0, 0.0],
        }])
        .expect("the move applies");
    let report = session.clash(&ClashSpec::default());
    assert_eq!((report.total, report.box_shapes), (2, 2));

    // Without the markers the same clashes are found, and none is marked.
    let mut plain = open(false);
    let report = plain.clash(&ClashSpec::default());
    assert_eq!((report.total, report.box_shapes), (3, 0));
    assert!(report.clashes.iter().all(|c| !c.box_shape));
}

#[test]
fn a_mixed_result_marks_only_the_clashes_with_a_box_shape() {
    let mut session = open(true);
    session.apply(&[EditOp::Delete { id: 40 }]).expect("delete");
    // #30 now touches nothing; move it onto #50, which has a decoded shape.
    session
        .apply(&[EditOp::Move {
            id: 30,
            delta: [1.6, 0.5, 0.0],
        }])
        .expect("the move applies");
    let report = session.clash(&ClashSpec::default());
    let rows: Vec<(u64, u64, bool)> = report
        .clashes
        .iter()
        .map(|c| (c.a.id, c.b.id, c.box_shape))
        .collect();
    assert_eq!(rows, [(30, 50, false), (30, 60, true), (50, 60, true)]);
    assert_eq!(report.box_shapes, 2);
    let json = json_of(&report);
    assert!(json["clashes"][0].get("box_shape").is_none());
    assert_eq!(json["clashes"][1]["box_shape"], true);
}

#[test]
fn a_model_without_box_shapes_has_the_json_of_v0_4_3() {
    let mut session = open(false);
    let summary = json_of(&session.summary());
    let keys: Vec<&str> = summary
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let mut want = [
        "path",
        "source",
        "project", // new in v0.5.0, for a file that names its project
        "schema",
        "entities",
        "elements",
        "spatial",
        "length_unit_scale",
        "storeys",
        "counts_by_type",
        "bounds",
        "undo_depth",
        "redo_depth",
    ];
    want.sort_unstable();
    let mut keys = keys;
    keys.sort_unstable();
    assert_eq!(keys, want);
    let report = json_of(&session.clash(&ClashSpec::default()));
    assert!(report.get("box_shapes").is_none());
    assert!(!report.to_string().contains("box_shape"));
    let empty = json_of(&session.clash(&ClashSpec {
        a: plumb_core::Query {
            name: Some("nothing".into()),
            ..plumb_core::Query::default()
        },
        ..ClashSpec::default()
    }));
    assert!(empty.get("box_shapes").is_none());
}

#[test]
fn the_tools_say_what_a_box_shape_is() {
    let mut tools = PlumbTools::new(open(true));
    let instructions = tools.instructions().expect("instructions");
    assert!(instructions.contains("box_shape"), "{instructions}");
    assert!(instructions.contains("still loading"), "{instructions}");
    let clash = tools
        .tools()
        .into_iter()
        .find(|t| t.name == "clash")
        .expect("the clash tool");
    assert!(
        clash.description.contains("box_shape"),
        "{}",
        clash.description
    );
    let mut call = |name: &str, arguments: Json| -> Json {
        let result = tools.call(name, arguments);
        assert!(!result.is_error, "{result:?}");
        match &result.content[0] {
            Content::Text(text) => serde_json::from_str(text).expect("JSON"),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(call("query", json!({}))["box_shapes"], 2);
    assert_eq!(call("query", json!({"element": "#40"}))["box_shape"], true);
    let report = call("clash", json!({"limit": 2}));
    assert_eq!(report["box_shapes"], 3);
    assert_eq!(report["clashes"][1]["box_shape"], true);
}
