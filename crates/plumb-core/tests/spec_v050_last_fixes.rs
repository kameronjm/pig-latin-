//! Acceptance tests for v0.5.0 (docs/ARCHITECTURE.md, "Session semantics" and "Tools"): what the
//! last review found.

use plumb_core::{ClashSpec, EditOp, PlumbTools, Query, RenderSpec, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::{json, Value};

/// A model in millimetres with a box for each element: `(id, type, placement, size)`. The
/// placement is relative to #50, which lies at x = 1 m, y = 2 m and is turned by 90 degrees.
fn model(elements: &[(u64, &str, [f64; 3], [f64; 3])], more: &str) -> Session {
    let mut text = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#4),#2);\n\
#2=IFCUNITASSIGNMENT((#3));\n#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
#4=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#6,$);\n\
#5=IFCCARTESIANPOINT((0.,0.,0.));\n#6=IFCAXIS2PLACEMENT3D(#5,$,$);\n\
#7=IFCDIRECTION((0.,0.,1.));\n#8=IFCDIRECTION((0.,1.,0.));\n\
#9=IFCCARTESIANPOINT((1000.,2000.,0.));\n#10=IFCAXIS2PLACEMENT3D(#9,#7,#8);\n\
#50=IFCLOCALPLACEMENT($,#10);\n",
    );
    for &(id, ty, at, size) in elements {
        let n = id * 100;
        text += &format!(
            "#{}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#{}=IFCAXIS2PLACEMENT3D(#{n},$,$);\n\
#{}=IFCLOCALPLACEMENT(#50,#{});\n#{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?});\n\
#{}=IFCEXTRUDEDAREASOLID(#{},#6,#7,{:?});\n#{}=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#{}));\n\
#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n#{id}={}('{id:022}',$,'E{id}',$,$,#{},#{},$,$);\n",
            n, at[0], at[1], at[2], n + 1, n + 2, n + 1, n + 3, size[0], size[1], n + 4, n + 3,
            size[2], n + 5, n + 4, n + 6, n + 5, ty.to_uppercase(), n + 2, n + 6
        );
    }
    text += more;
    text += "ENDSEC;\nEND-ISO-10303-21;\n";
    Session::from_bytes(text.as_bytes()).expect("the model opens")
}

const WALL: [f64; 3] = [4000.0, 200.0, 3000.0];

#[test]
fn a_move_is_in_metres_along_the_axes_of_the_model() {
    let mut session = model(&[(60, "IfcWall", [0.0; 3], WALL)], "");
    let before = session.mesh(60).unwrap().aabb();
    // The wall runs along y, because its parent is turned.
    assert!((before.size()[1] - 4.0).abs() < 1e-9);
    let delta = [0.5, -0.25, 1.0];
    session.apply(&[EditOp::Move { id: 60, delta }]).unwrap();
    let after = session.mesh(60).unwrap().aabb();
    let moved = [0, 1, 2].map(|k| after.min[k] - before.min[k]);
    let off = [0, 1, 2].map(|k| (moved[k] - delta[k]).abs());
    assert!(off.iter().all(|x| *x < 1e-9), "{moved:?}");
    // In the file it is in its unit, along the parent's axes, without dust.
    let text = session.file().to_step_string();
    assert!(
        text.contains("IFCCARTESIANPOINT((-250.,-500.,1000.))"),
        "{text}"
    );
    session.undo().unwrap();
    assert_eq!(session.mesh(60).unwrap().aabb(), before);
}

#[test]
fn a_door_without_its_wall_is_told() {
    let voids = "#90=IFCRELVOIDSELEMENT('0000000000000000000090',$,$,$,#60,#61);\n\
#91=IFCRELFILLSELEMENT('0000000000000000000091',$,$,$,#61,#62);\n";
    let elements = [
        (60, "IfcWall", [0.0; 3], WALL),
        (61, "IfcOpeningElement", [0.0; 3], [900.0, 400.0, 2000.0]),
        (62, "IfcDoor", [0.0; 3], [900.0, 100.0, 2000.0]),
    ];
    let mut tools = PlumbTools::new(model(&elements, voids));
    let delete = |ids: &[u64]| {
        let ops: Vec<Value> = ids
            .iter()
            .map(|id| json!({"op": "delete", "id": id}))
            .collect();
        json!({ "ops": ops, "preview": false })
    };
    let reply = |tools: &mut PlumbTools, arguments: Value| -> Value {
        let result = tools.call("edit", arguments);
        let Some(Content::Text(text)) = result.content.first() else {
            panic!("text expected");
        };
        assert!(!result.is_error, "{text}");
        serde_json::from_str(text).unwrap()
    };
    let told = reply(&mut tools, delete(&[60]));
    let hint = "Still there, without the element that it sat in: #62 IfcDoor 'E62'.";
    assert_eq!(told["hints"], json!([hint]));
    // With the door in the list there is nothing to tell, and undo has no hint.
    assert!(reply(&mut tools, json!({"undo": true}))["hints"].is_null());
    assert!(reply(&mut tools, delete(&[60, 62]))["hints"].is_null());
}

#[test]
fn a_door_belongs_to_all_parts_of_its_wall() {
    // The wall #60 has a body of its own and the layers #63 and #64; the opening is in a layer.
    let more = "#90=IFCRELVOIDSELEMENT('0000000000000000000090',$,$,$,#63,#61);\n\
#91=IFCRELFILLSELEMENT('0000000000000000000091',$,$,$,#61,#62);\n\
#92=IFCRELAGGREGATES('0000000000000000000092',$,$,$,#60,(#63,#64));\n";
    let door = [900.0, 300.0, 2000.0];
    let elements = [
        (60, "IfcWall", [0.0; 3], WALL),
        (61, "IfcOpeningElement", [0.0; 3], [900.0, 400.0, 2000.0]),
        (62, "IfcDoor", [0.0; 3], door),
        (
            63,
            "IfcBuildingElementPart",
            [0.0, -50.0, 0.0],
            [4000.0, 100.0, 3000.0],
        ),
        (
            64,
            "IfcBuildingElementPart",
            [0.0, 50.0, 0.0],
            [4000.0, 100.0, 3000.0],
        ),
        (65, "IfcWall", [0.0, 100.0, 0.0], WALL),
    ];
    let of = |ty: &str| Query {
        types: vec![ty.into()],
        ..Query::default()
    };
    let mut session = model(&elements, more);
    let mut pairs = |a: Query, b: Option<Query>| -> Vec<(u64, u64)> {
        let report = session.clash(&ClashSpec {
            a,
            b,
            ..ClashSpec::default()
        });
        report.clashes.iter().map(|c| (c.a.id, c.b.id)).collect()
    };
    // Only the other wall is a clash of the door.
    assert_eq!(pairs(of("IfcDoor"), Some(of("IfcElement"))), [(62, 65)]);
    assert_eq!(pairs(of("IfcWall"), Some(of("IfcDoor"))), [(65, 62)]);
}

#[test]
fn a_mark_on_nothing_is_an_error() {
    let storey = "#95=IFCBUILDINGSTOREY('0000000000000000000095',$,'L',$,$,$,$,$,.ELEMENT.,0.);\n";
    let mut session = model(&[(60, "IfcWall", [0.0; 3], WALL)], storey);
    let with = |highlight: &[&str]| RenderSpec {
        highlight: highlight.iter().map(|h| (*h).to_string()).collect(),
        ..RenderSpec::default()
    };
    let error = session.render(&with(&["#95"])).expect_err("no shape");
    assert_eq!(
        error.to_string(),
        "none of the highlighted elements has geometry"
    );
    assert!(session.render(&with(&["#95", "#60"])).is_ok());
    assert!(session.render(&with(&[])).is_ok());
}

#[test]
fn a_save_over_mcp_never_goes_to_the_stream_of_the_answers() {
    let mut tools = PlumbTools::new(model(&[(60, "IfcWall", [0.0; 3], WALL)], ""));
    let names: &[&str] = if cfg!(unix) {
        &["-", "/dev/stdout", "/dev/fd/1", "/proc/self/fd/1"]
    } else {
        &["-"]
    };
    for name in names {
        let reply = tools.call("edit", json!({ "save": name }));
        let Some(Content::Text(text)) = reply.content.first() else {
            panic!("text expected");
        };
        assert!(reply.is_error, "{name}: {text}");
        assert!(text.starts_with("save needs the path of a file"), "{text}");
    }
    let reply = tools.call("query", json!({ "description": "x" }));
    let Some(Content::Text(text)) = reply.content.first() else {
        panic!("text expected");
    };
    assert!(text.contains("it belongs inside filter"), "{text}");
}
