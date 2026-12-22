//! Acceptance tests for what a file does not say (v0.5.0, docs/ARCHITECTURE.md, plumb-core
//! "Session semantics"): a stair and its flights, a door and the wall around it, and the boxes of
//! trees, which are neither certain clashes nor the thing to frame.

use plumb_core::{ClashSpec, EditOp, RenderSpec, Session};

/// Elements as (id, type, lowest corner, size) in metres, each a box of its own, and extra lines.
fn model(boxes: &[(u64, &str, [f64; 3], [f64; 3])], extra: &str) -> Session {
    model_by("", boxes, extra)
}

/// The same in a file that names the program `by` as the one that wrote it.
fn model_by(by: &str, boxes: &[(u64, &str, [f64; 3], [f64; 3])], extra: &str) -> Session {
    let mut s = format!(
        "ISO-10303-21;\nHEADER;\n\
         FILE_NAME('m.ifc','1970-01-01T00:00:00',(''),(''),'{by}','{by} STEP writer','');\n\
         FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n"
    );
    for &(id, ty, at, size) in boxes {
        s += &format!(
            "#{a}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#{b}=IFCAXIS2PLACEMENT3D(#{a},$,$);\n\
             #{c}=IFCLOCALPLACEMENT($,#{b});\n#{d}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?});\n\
             #{e}=IFCDIRECTION((0.,0.,1.));\n#{f}=IFCEXTRUDEDAREASOLID(#{d},$,#{e},{:?});\n\
             #{g}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{f}));\n\
             #{h}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{g}));\n\
             #{id}={ty}('{id:022}',$,'E{id}',$,$,#{c},#{h},$,$);\n",
            at[0] + size[0] / 2.0,
            at[1] + size[1] / 2.0,
            at[2],
            size[0],
            size[1],
            size[2],
            a = id + 1,
            b = id + 2,
            c = id + 3,
            d = id + 4,
            e = id + 5,
            f = id + 6,
            g = id + 7,
            h = id + 8,
        );
    }
    s += extra;
    s += "ENDSEC;\nEND-ISO-10303-21;\n";
    Session::from_bytes(s.as_bytes()).expect("the model opens")
}

/// The sets that rvt-rs gives an element that it could only draw as a box: where the body comes
/// from, and the Revit category. Uses the ids from `id` + 50 on.
fn boxed(id: u64, source: &str, category: &str) -> String {
    let n = id + 50;
    format!(
        "#{n}=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('{source}'),$);\n\
         #{}=IFCPROPERTYSET('{n:022}',$,'RvtElementRecordGeometry',$,(#{n}));\n\
         #{}=IFCPROPERTYSINGLEVALUE('Category',$,IFCTEXT('{category}'),$);\n\
         #{}=IFCPROPERTYSET('{:022}',$,'Other',$,(#{}));\n\
         #{}=IFCRELDEFINESBYPROPERTIES('{:022}',$,$,$,(#{id}),#{});\n\
         #{}=IFCRELDEFINESBYPROPERTIES('{:022}',$,$,$,(#{id}),#{});\n",
        n + 1,
        n + 2,
        n + 3,
        n + 3,
        n + 2,
        n + 4,
        n + 4,
        n + 1,
        n + 5,
        n + 5,
        n + 3,
    )
}

const TURNED: &str = "partition_family_instance_turned_box";

fn pairs(session: &mut Session) -> Vec<(u64, u64)> {
    let report = session.clash(&ClashSpec::default());
    let mut out: Vec<(u64, u64)> = report.clashes.iter().map(|c| (c.a.id, c.b.id)).collect();
    out.sort_unstable();
    out
}

#[test]
fn a_stair_is_not_checked_against_the_flight_and_the_landing_inside_of_it() {
    let stair = (100, "IFCSTAIR", [0.0, 0.0, 0.0], [4.0, 2.0, 3.0]);
    let flight = (200, "IFCSTAIRFLIGHT", [0.0, 0.0, 0.0], [3.0, 1.0, 3.0]);
    let landing = (300, "IFCSLAB", [2.9, 0.0, 1.4], [1.1, 2.0, 0.2]);
    let railing = (400, "IFCRAILING", [0.0, 0.9, 0.0], [4.0, 0.2, 2.0]);
    let floor = (500, "IFCSLAB", [-5.0, -5.0, 2.8], [20.0, 20.0, 0.4]);
    let mut session = model(&[stair, flight, landing, railing, floor], "");
    let found = pairs(&mut session);
    assert!(!found.contains(&(100, 200)) && !found.contains(&(100, 300)));
    // A railing is no part of the stair, a floor reaches out of it, and the flight and the
    // landing are checked against each other.
    for pair in [(100, 400), (100, 500), (200, 300), (200, 500), (300, 400)] {
        assert!(found.contains(&pair), "{pair:?} is not in {found:?}");
    }

    // A stair that names its parts is believed: another flight in the same place is a clash.
    let other = (600, "IFCSTAIRFLIGHT", [0.5, 1.0, 0.0], [2.0, 0.5, 2.0]);
    let mut session = model(
        &[stair, flight, other],
        "#900=IFCRELAGGREGATES('0000000000000000000900',$,$,$,#100,(#200));\n",
    );
    assert_eq!(pairs(&mut session), [(100, 600), (200, 600)]);
}

#[test]
fn a_door_that_rvt_rs_knows_no_host_of_is_not_checked_against_what_is_built_around_it() {
    let roof = (100, "IFCROOF", [0.0, 0.0, 3.0], [10.0, 10.0, 0.4]);
    let skylight = (200, "IFCWINDOW", [4.0, 4.0, 2.9], [1.0, 1.0, 0.6]);
    let wall = (
        300,
        "IFCWALLSTANDARDCASE",
        [0.0, 0.0, 0.0],
        [10.0, 0.3, 3.0],
    );
    let door = (400, "IFCDOOR", [2.0, -0.1, 0.0], [1.0, 0.5, 2.0]);
    // A cross wall that only reaches the edge of the door, and a column in the door.
    let cross = (500, "IFCWALL", [2.9, 0.3, 0.0], [0.3, 5.0, 3.0]);
    let column = (600, "IFCCOLUMN", [2.4, 0.0, 0.0], [0.2, 0.2, 3.0]);
    let all = [roof, skylight, wall, door, cross, column];
    let own = [(100, 200), (300, 400)];
    let found = pairs(&mut model_by("rvt-rs 0.29.0", &all, ""));
    assert!(own.iter().all(|pair| !found.contains(pair)), "{found:?}");
    // Another program names the opening of a door, so one that has none is in a solid wall.
    let others = pairs(&mut model_by("Another program 1.0", &all, ""));
    assert!(own.iter().all(|pair| others.contains(pair)), "{others:?}");
    for pair in [(400, 500), (400, 600)] {
        assert!(found.contains(&pair) && others.contains(&pair), "{pair:?}");
    }

    // A skylight beside the roof, and one whose roof the file names, against another roof.
    let beside = (200, "IFCWINDOW", [9.8, 4.0, 2.9], [1.0, 1.0, 0.6]);
    let mut session = model_by("rvt-rs 0.29.0", &[roof, beside], "");
    assert_eq!(pairs(&mut session), [(100, 200)], "its centre is outside");
    let twin = (700, "IFCROOF", [0.0, 0.0, 3.2], [10.0, 10.0, 0.4]);
    let named = "#800=IFCOPENINGELEMENT('0000000000000000000800',$,'O',$,$,$,$,$,$);\n\
         #801=IFCRELVOIDSELEMENT('0000000000000000000801',$,$,$,#100,#800);\n\
         #802=IFCRELFILLSELEMENT('0000000000000000000802',$,$,$,#800,#200);\n";
    let mut session = model_by("rvt-rs 0.29.0", &[roof, skylight, twin], named);
    assert_eq!(pairs(&mut session), [(100, 700), (200, 700)]);
}

#[test]
fn a_door_that_is_moved_into_another_wall_clashes_with_that_one() {
    let near = (300, "IFCWALL", [0.0, 0.0, 0.0], [10.0, 0.3, 3.0]);
    let far = (500, "IFCWALL", [0.0, 6.0, 0.0], [10.0, 0.3, 3.0]);
    let door = (400, "IFCDOOR", [2.0, -0.1, 0.0], [1.0, 0.5, 2.0]);
    let free = (600, "IFCWINDOW", [7.0, 3.0, 1.0], [1.0, 0.5, 1.0]);
    let open = || model_by("rvt-rs 0.29.0", &[near, far, door, free], "");
    let moved = |session: &mut Session, moves: &[(u64, [f64; 3])]| {
        let ops = moves.iter().map(|&(id, delta)| EditOp::Move { id, delta });
        let ops: Vec<EditOp> = ops.collect();
        session.apply(&ops).expect("the moves are made");
        pairs(session)
    };
    let mut session = open();
    assert!(pairs(&mut session).is_empty());
    // Along its wall, or together with it, it is still in the hole that nobody has named.
    assert!(moved(&mut session, &[(400, [4.0, 0.0, 0.0])]).is_empty());
    let both = [(400, [1.0, 2.0, 0.5]), (300, [1.0, 2.0, 0.5])];
    assert!(moved(&mut session, &both).is_empty());
    // The other wall has no hole, whichever of the two moves to the other. An undo takes it back.
    assert_eq!(
        moved(&mut session, &[(400, [0.0, 4.0, -0.5])]),
        [(400, 500)]
    );
    session.undo().expect("there is an edit to undo");
    assert!(pairs(&mut session).is_empty());
    let mut session = open();
    let swapped = [(300, [0.0, 20.0, 0.0]), (500, [0.0, -6.0, 0.0])];
    assert_eq!(moved(&mut session, &swapped), [(400, 500)]);
    // A window that stood in no wall.
    let mut session = open();
    assert_eq!(
        moved(&mut session, &[(600, [0.0, -3.1, 0.0])]),
        [(300, 600)]
    );
}

#[test]
fn a_door_whose_opening_is_deleted_clashes_with_its_wall() {
    let wall = (300, "IFCWALL", [0.0, 0.0, 0.0], [10.0, 0.3, 3.0]);
    let door = (400, "IFCDOOR", [2.0, -0.1, 0.0], [1.0, 0.5, 2.0]);
    let named = "#800=IFCOPENINGELEMENT('0000000000000000000800',$,'O',$,$,$,$,$,$);\n\
         #801=IFCRELVOIDSELEMENT('0000000000000000000801',$,$,$,#300,#800);\n\
         #802=IFCRELFILLSELEMENT('0000000000000000000802',$,$,$,#800,#400);\n";
    for by in ["rvt-rs 0.29.0", "Another program 1.0"] {
        let mut session = model_by(by, &[wall, door], named);
        assert!(pairs(&mut session).is_empty(), "{by}");
        session
            .apply(&[EditOp::Delete { id: 800 }])
            .expect("the opening is deleted");
        assert_eq!(pairs(&mut session), [(300, 400)], "{by}");
        session.undo().expect("there is an edit to undo");
        assert!(pairs(&mut session).is_empty(), "{by}, after the undo");
    }
}

#[test]
fn the_turned_box_of_a_family_instance_is_a_box_shape() {
    let tree = (100, "IFCBUILDINGELEMENTPROXY", [0.0; 3], [1.0; 3]);
    let wall = (200, "IFCWALL", [0.5, 0.0, 0.0], [1.0; 3]);
    let mut session = model(&[tree, wall], &boxed(100, TURNED, "Planting"));
    assert_eq!(session.summary().box_shapes, 1);
    assert!(session.clash(&ClashSpec::default()).clashes[0].box_shape);
    // The box of a mullion along its own axes is its shape.
    let own = boxed(
        100,
        "partition_family_instance_oriented_box",
        "Curtain Wall Mullions",
    );
    assert_eq!(model(&[tree, wall], &own).summary().box_shapes, 0);
}

#[test]
fn a_picture_is_framed_on_the_building_and_not_on_its_trees() {
    let house = (100, "IFCWALL", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
    let tree = (200, "IFCBUILDINGELEMENTPROXY", [40.0, 0.0, 0.0], [10.0; 3]);
    let front = |focus: &[&str]| RenderSpec {
        view: Some("front".into()),
        width: Some(200),
        height: Some(200),
        focus: focus.iter().map(|s| s.to_string()).collect(),
        ..RenderSpec::default()
    };
    // How many pixels of the middle row the house takes.
    let width = |session: &mut Session, spec: &RenderSpec| {
        let image = session.render(spec).expect("a picture");
        (0..200)
            .filter(|&x| {
                let p = image.get(x, 100);
                // Grey: the wall. The tree is purple, and paler.
                p[0] == p[1] && p[1] == p[2] && p[0] < 200
            })
            .count()
    };
    for category in ["Planting", "Entourage"] {
        let mut session = model(&[house, tree], &boxed(200, TURNED, category));
        assert!(width(&mut session, &front(&[])) > 150, "{category}");
        assert!(
            width(&mut session, &front(&["200"])) == 0,
            "a tree can be framed"
        );
    }
    // Another box, a tree whose shape is known, or nothing but trees: everything is framed.
    let mut other = model(&[house, tree], &boxed(200, TURNED, "Generic Models"));
    let mut known = model(
        &[house, tree],
        &boxed(200, "saved_graphics_mesh", "Planting"),
    );
    for session in [&mut other, &mut known] {
        let all = width(session, &front(&[]));
        assert!((20..50).contains(&all), "{all}");
    }
    let mut alone = model(&[tree], &boxed(200, TURNED, "Planting"));
    let image = alone.render(&front(&[])).expect("a picture");
    assert_ne!(image.get(100, 100), [255; 3]);
}
