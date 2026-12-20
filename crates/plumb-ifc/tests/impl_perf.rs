//! Performance of the index on a 500,000-entity synthetic model.
//! Run with: cargo test --release -p plumb-ifc --test impl_perf -- --ignored --nocapture

use std::fmt::Write as _;
use std::time::Instant;

use plumb_ifc::{IfcIndex, PropertyFilter, Query};
use plumb_step::StepFile;

const STOREYS: usize = 50;
const WALLS_PER_STOREY: usize = 1250;

/// Builds STEP text with about 500,000 instances: storeys, walls with local placements,
/// containment relationships and a property set per wall.
fn synthetic_model() -> String {
    let mut s = String::with_capacity(64 << 20);
    s.push_str("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n");
    s.push_str("FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    s.push_str("#1=IFCPROJECT('PROJECTGUID0000000001',$,'Perf',$,$,$,$,$,#2);\n");
    s.push_str("#2=IFCUNITASSIGNMENT((#3));\n");
    s.push_str("#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n");
    let mut next: u64 = 10;
    let mut storey_ids = Vec::with_capacity(STOREYS);
    for k in 0..STOREYS {
        let id = next;
        next += 1;
        let _ = writeln!(
            s,
            "#{id}=IFCBUILDINGSTOREY('ST{k:020}',$,'Level {k}',$,$,$,$,$,.ELEMENT.,{}.);",
            k * 3000
        );
        storey_ids.push(id);
    }
    for (k, storey) in storey_ids.iter().enumerate() {
        let mut members = String::new();
        for w in 0..WALLS_PER_STOREY {
            let base = next;
            // Per wall: point, axis, placement, wall, property set, two properties, rel.
            let point = base;
            let axis = base + 1;
            let placement = base + 2;
            let wall = base + 3;
            let pset = base + 4;
            let prop_a = base + 5;
            let prop_b = base + 6;
            let rel = base + 7;
            next += 8;
            let _ = writeln!(
                s,
                "#{point}=IFCCARTESIANPOINT(({}.,{}.,0.));",
                w * 1000,
                k * 500
            );
            let _ = writeln!(s, "#{axis}=IFCAXIS2PLACEMENT3D(#{point},$,$);");
            let _ = writeln!(s, "#{placement}=IFCLOCALPLACEMENT($,#{axis});");
            let _ = writeln!(
                s,
                "#{wall}=IFCWALLSTANDARDCASE('W{k:03}{w:018}',$,'Wall {k}-{w}',$,'Basic',#{placement},$,'T{w}',$);"
            );
            let _ = writeln!(
                s,
                "#{pset}=IFCPROPERTYSET('P{k:03}{w:018}',$,'Pset_WallCommon',$,(#{prop_a},#{prop_b}));"
            );
            let _ = writeln!(
                s,
                "#{prop_a}=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('{}HR'),$);",
                (w % 4) + 1
            );
            let _ = writeln!(
                s,
                "#{prop_b}=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.{}.),$);",
                if w % 2 == 0 { "T" } else { "F" }
            );
            let _ = writeln!(
                s,
                "#{rel}=IFCRELDEFINESBYPROPERTIES('R{k:03}{w:018}',$,$,$,(#{wall}),#{pset});"
            );
            let _ = write!(members, "#{wall},");
        }
        members.pop();
        let _ = writeln!(
            s,
            "#{}=IFCRELCONTAINEDINSPATIALSTRUCTURE('C{k:021}',$,$,$,({members}),#{storey});",
            next
        );
        next += 1;
    }
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    s
}

#[test]
#[ignore]
fn index_build_and_queries_on_500k_entities() {
    let text = synthetic_model();
    let file = StepFile::parse(text.as_bytes()).expect("synthetic model parses");
    println!("entities: {}", file.len());
    assert!(file.len() >= 500_000, "model has {} entities", file.len());

    let start = Instant::now();
    let index = IfcIndex::build(&file);
    let build = start.elapsed();
    println!("IfcIndex::build: {:.3} s", build.as_secs_f64());
    assert_eq!(index.elements().len(), STOREYS * WALLS_PER_STOREY);
    assert_eq!(index.storeys().len(), STOREYS);
    if !cfg!(debug_assertions) {
        assert!(
            build.as_secs_f64() < 0.5,
            "build took {:.3} s",
            build.as_secs_f64()
        );
    }

    let wall_ids: Vec<u64> = index.elements().iter().map(|e| e.id).collect();
    let start = Instant::now();
    let mut total = 0usize;
    for &id in wall_ids.iter().cycle().take(10_000) {
        total += index.property_sets(&file, id).len();
    }
    let psets = start.elapsed();
    println!(
        "10,000 property_sets calls: {:.3} s ({total} sets)",
        psets.as_secs_f64()
    );
    // One occurrence property set per wall.
    assert_eq!(total, 10_000);

    let query = Query {
        property: Some(PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "FireRating".into(),
            value: Some("2HR".into()),
        }),
        ..Query::default()
    };
    let start = Instant::now();
    let hits = index.search(&file, &query);
    let search = start.elapsed();
    println!(
        "search with property filter: {:.3} s ({} hits)",
        search.as_secs_f64(),
        hits.len()
    );
    // FireRating is "{(w % 4) + 1}HR", so "2HR" is w % 4 == 1.
    let per_storey = (0..WALLS_PER_STOREY).filter(|w| w % 4 == 1).count();
    assert_eq!(hits.len(), STOREYS * per_storey);

    let start = Instant::now();
    let counts = index.counts_by_type();
    println!(
        "counts_by_type: {:.3} s ({} types)",
        start.elapsed().as_secs_f64(),
        counts.len()
    );
}
