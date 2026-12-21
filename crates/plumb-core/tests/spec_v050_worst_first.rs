//! Acceptance tests for the order of a clash report (v0.5.0, docs/ARCHITECTURE.md, plumb-core
//! "Session semantics", `clash(spec)`): worst first, so that a limit keeps what matters.

use plumb_core::{ClashKind, ClashReport, ClashSpec, Query, Session};

/// A slab (#1000, 100 m by 1 m, z from 0 to 1) and one column per entry of `bottoms`: 0.2 m by
/// 0.2 m, 3 m high, with its lower end at that height. Column `k` is #(2000 + 100 k).
fn model(bottoms: &[f64]) -> Session {
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    let mut cuboid = |id: usize, ty: &str, at: [f64; 3], size: [f64; 3]| {
        s += &format!(
            "#{a}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#{b}=IFCAXIS2PLACEMENT3D(#{a},$,$);\n\
             #{c}=IFCLOCALPLACEMENT($,#{b});\n#{d}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?});\n\
             #{e}=IFCDIRECTION((0.,0.,1.));\n#{f}=IFCEXTRUDEDAREASOLID(#{d},$,#{e},{:?});\n\
             #{g}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{f}));\n\
             #{h}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{g}));\n\
             #{id}={ty}('00000000000000000{id:05}',$,'E{id}',$,$,#{c},#{h},$,$);\n",
            at[0],
            at[1],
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
    };
    cuboid(1000, "IFCSLAB", [50.0, 0.5, 0.0], [100.0, 1.0, 1.0]);
    for (k, &bottom) in bottoms.iter().enumerate() {
        cuboid(
            2000 + 100 * k,
            "IFCCOLUMN",
            [1.0 + 2.0 * k as f64, 0.5, bottom],
            [0.2, 0.2, 3.0],
        );
    }
    s += "ENDSEC;\nEND-ISO-10303-21;\n";
    Session::from_bytes(s.as_bytes()).expect("the model opens")
}

fn clash(session: &mut Session, limit: Option<usize>) -> ClashReport {
    let types = |t: &str| Query {
        types: vec![t.into()],
        ..Query::default()
    };
    session.clash(&ClashSpec {
        a: types("IfcSlab"),
        b: Some(types("IfcColumn")),
        tolerance: 0.0,
        clearance: Some(0.5),
        limit,
    })
}

#[test]
fn the_worst_clash_comes_first() {
    // Overlaps 0.05, 0 (touching), 0.15, none (0.3 m above), 0.15, none (0.1 m above).
    let mut session = model(&[0.95, 1.0, 0.85, 1.3, 0.85, 1.1]);
    let report = clash(&mut session, None);
    let rows: Vec<(u64, ClashKind)> = report.clashes.iter().map(|c| (c.b.id, c.kind)).collect();
    use ClashKind::{Clearance, Hard};
    assert_eq!(
        rows,
        [
            (2200, Hard),
            (2400, Hard),
            (2000, Hard),
            (2100, Hard),
            (2500, Clearance),
            (2300, Clearance),
        ]
    );
    let expected = [Some(0.15), Some(0.15), Some(0.05), Some(0.0), None, None];
    for (row, want) in report.clashes.iter().zip(expected) {
        match (row.overlap, want) {
            (Some(got), Some(want)) => assert!((got - want).abs() < 1e-9, "{got} {want}"),
            (None, None) => assert!(row.distance > 0.09),
            other => panic!("{other:?}"),
        }
    }
    // A limit keeps the worst ones, and the total still counts all.
    let short = clash(&mut session, Some(3));
    assert_eq!(short.clashes, report.clashes[..3]);
    assert_eq!((short.total, short.truncated), (6, true));
}

#[test]
fn the_json_has_an_overlap_only_for_hard_clashes() {
    let mut session = model(&[0.875, 1.2]);
    let report = clash(&mut session, None);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["clashes"][0]["kind"], "hard");
    assert_eq!(json["clashes"][0]["overlap"].as_f64(), Some(0.125));
    assert_eq!(json["clashes"][0]["distance"].as_f64(), Some(0.0));
    assert_eq!(json["clashes"][1]["kind"], "clearance");
    assert!(json["clashes"][1].get("overlap").is_none());
}
