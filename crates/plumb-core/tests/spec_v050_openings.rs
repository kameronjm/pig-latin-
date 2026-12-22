//! Acceptance tests for openings in a session (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Session
//! semantics"): they are cut out of walls and slabs, for clashes, bounds and pictures.

use plumb_core::{ClashReport, ClashSpec, EditOp, Query, RenderSpec, Session};

/// A wall #100 along x, 4 x 0.2 x 3 m, with an opening #110 of 1 x 1 m at x = 1..2, z = 1..2, as
/// thick as the wall. Pipes along y: #120 through the opening, #130 through the wall beside it.
/// `more` is added to the data.
fn model(more: &str) -> Session {
    let gid = |id: u32| format!("{id:022}");
    let mut s = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCDIRECTION((0.,0.,1.));\n",
    );
    // A box from (x0, y0, z0) of (x, y, z): shape #id+1, entities up to #id+9.
    let mut solid = |id: u32, at: [f64; 3], size: [f64; 3]| {
        s.push_str(&format!(
            "#{}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#{}=IFCAXIS2PLACEMENT3D(#{},$,$);\n\
             #{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?});\n\
             #{}=IFCEXTRUDEDAREASOLID(#{},#{},#3,{:?});\n\
             #{}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{}));\n\
             #{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n",
            id + 9,
            at[0] + size[0] / 2.0,
            at[1] + size[1] / 2.0,
            at[2],
            id + 8,
            id + 9,
            id + 7,
            size[0],
            size[1],
            id + 6,
            id + 7,
            id + 8,
            size[2],
            id + 5,
            id + 6,
            id + 1,
            id + 5,
        ));
    };
    solid(100, [0.0, 0.0, 0.0], [4.0, 0.2, 3.0]);
    solid(110, [1.0, 0.0, 1.0], [1.0, 0.2, 1.0]);
    solid(120, [1.4, -1.0, 1.4], [0.2, 2.2, 0.2]);
    solid(130, [3.0, -1.0, 1.4], [0.2, 2.2, 0.2]);
    for (id, kind) in [
        (100, "IFCWALL"),
        (120, "IFCPIPESEGMENT"),
        (130, "IFCPIPESEGMENT"),
    ] {
        s.push_str(&format!(
            "#{id}={kind}('{}',$,'E{id}',$,$,$,#{},$,$);\n",
            gid(id),
            id + 1
        ));
    }
    s.push_str(&format!(
        "#110=IFCOPENINGELEMENT('{}',$,'O',$,$,$,#111,$);\n\
         #150=IFCRELVOIDSELEMENT('{}',$,$,$,#100,#110);\n{more}ENDSEC;\nEND-ISO-10303-21;\n",
        gid(110),
        gid(150)
    ));
    Session::from_bytes(s.as_bytes()).expect("the model opens")
}

fn types(name: &str) -> Query {
    Query {
        types: vec![name.into()],
        ..Query::default()
    }
}

fn clash(model: &mut Session, a: &str, b: &str) -> ClashReport {
    model.clash(&ClashSpec {
        a: types(a),
        b: Some(types(b)),
        ..ClashSpec::default()
    })
}

#[test]
fn a_pipe_through_an_opening_is_no_clash() {
    let mut model = model("");
    let report = clash(&mut model, "IfcWall", "IfcPipeSegment");
    assert_eq!((report.set_a, report.set_b, report.total), (1, 2, 1));
    assert_eq!(report.clashes[0].b.id, 130, "the pipe beside the opening");
    let wall = model.mesh(100).expect("the wall has a mesh").clone();
    assert!((wall.signed_volume() - (2.4 - 0.2)).abs() < 1e-9);
    // Many meshes at once give the same.
    let all = model.bounds().expect("bounds");
    assert!((all.max[0] - 4.0).abs() < 1e-9);
    assert_eq!(model.mesh(100), Some(&wall));
}

#[test]
fn the_wall_is_whole_again_when_its_opening_is_deleted() {
    let mut model = model("");
    assert_eq!(clash(&mut model, "IfcWall", "IfcPipeSegment").total, 1);
    model.apply(&[EditOp::Delete { id: 110 }]).expect("deleted");
    assert_eq!(clash(&mut model, "IfcWall", "IfcPipeSegment").total, 2);
    model.undo().expect("undone");
    assert_eq!(clash(&mut model, "IfcWall", "IfcPipeSegment").total, 1);
}

#[test]
fn a_part_is_cut_by_the_openings_of_its_whole() {
    // The wall #140 has no shape; the plate #100 is its part, and the opening is in the wall.
    let more = "#140=IFCWALL('0000000000000000000140',$,'Whole',$,$,$,$,$,$);\n\
                #141=IFCRELAGGREGATES('0000000000000000000141',$,$,$,#140,(#100));\n\
                #150=IFCRELVOIDSELEMENT('0000000000000000000150',$,$,$,#140,#110);\n";
    // The same file, but with the opening in the whole instead of in the part.
    let text = model("").file().to_step_string();
    let own = text
        .lines()
        .find(|line| line.contains("IFCRELVOIDSELEMENT"))
        .expect("the relationship");
    let text = text.replace(own, more);
    let mut model = Session::from_bytes(text.as_bytes()).expect("the model opens");
    let report = clash(&mut model, "IfcWall", "IfcPipeSegment");
    assert_eq!(report.total, 1, "{:?}", report.clashes);
    assert_eq!(report.clashes[0].b.id, 130);
}

#[test]
fn a_clash_with_a_cut_wall_is_as_deep_as_the_common_part() {
    // A square bar of 0.1 m, turned by 45 degrees, goes through the wall beside the opening. The
    // box of the common part is 0.1414 m wide and high; the bar itself is 0.1 m thick. The depth is
    // only known when the wall is closed around its opening.
    let bar = "#200=IFCCARTESIANPOINT((3.,-1.,2.5));\n#201=IFCDIRECTION((0.,1.,0.));\n\
               #202=IFCDIRECTION((1.,0.,1.));\n#203=IFCAXIS2PLACEMENT3D(#200,#201,#202);\n\
               #204=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,0.1,0.1);\n\
               #205=IFCEXTRUDEDAREASOLID(#204,#203,#3,2.2);\n\
               #206=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#205));\n\
               #207=IFCPRODUCTDEFINITIONSHAPE($,$,(#206));\n\
               #208=IFCBEAM('0000000000000000000208',$,'Bar',$,$,$,#207,$,$);\n";
    let report = clash(&mut model(bar), "IfcWall", "IfcBeam");
    assert_eq!(report.total, 1);
    let overlap = report.clashes[0].overlap.expect("a hard clash");
    assert!((overlap - 0.1).abs() < 1e-9, "{overlap}");
}

#[test]
fn an_opening_shows_what_is_behind_the_wall() {
    // Seen from the front, the middle of the opening is empty: the picture of the wall alone has
    // background there, and wall colour beside it.
    let mut model = model("");
    model
        .apply(&[EditOp::Delete { id: 120 }, EditOp::Delete { id: 130 }])
        .expect("only the wall is left");
    let image = model
        .render(&RenderSpec {
            view: Some("front".into()),
            width: Some(400),
            height: Some(300),
            ..RenderSpec::default()
        })
        .expect("a picture");
    let at = |x: f64, z: f64| {
        // The wall is 4 x 3 m in a frame of the same shape, so the scale is the same both ways.
        let background = image.get(1, 1);
        let count = (0..image.width)
            .filter(|&px| (0..image.height).any(|py| image.get(px, py) != background))
            .count() as f64;
        let scale = count / 4.0;
        let px = image.width as f64 / 2.0 + (x - 2.0) * scale;
        let py = image.height as f64 / 2.0 - (z - 1.5) * scale;
        image.get(px as u32, py as u32) == background
    };
    assert!(at(1.5, 1.5), "the opening is empty");
    assert!(!at(0.5, 1.5) && !at(3.0, 1.5) && !at(1.5, 2.5) && !at(1.5, 0.5));
}
