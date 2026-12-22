//! Boss's hidden checks for full conics as composite parents (contract v0.3.1, "Curves (v0.3)").
use plumb_geom::*;
use plumb_step::StepFile;
use std::f64::consts::PI;

fn file(body: &str) -> StepFile {
    let text = format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n");
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn area(p: &[[f64; 2]]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

const ELLIPSE: &str = "#1=IFCCARTESIANPOINT((3.0,-1.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCELLIPSE(#2,2.0,1.0);\n";

#[test]
fn full_ellipse_parent_with_same_sense_false_gives_the_ccw_ellipse_polygon() {
    // 16 samples of a=2, b=1 centred at (3,-1); reversed by SameSense .F., then made counter-clockwise by the profile rules.
    let f = file(&format!("{ELLIPSE}#4=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#3);\n#5=IFCCOMPOSITECURVE((#4),.F.);\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);"));
    let p = profile_polygon(&f, 6, &GeomOptions::default()).expect("full ellipse parent");
    assert_eq!(p.len(), 16);
    let expected = 8.0 * 2.0 * 1.0 * (2.0 * PI / 16.0).sin();
    assert!(
        (area(&p) - expected).abs() < 1e-9,
        "area {} vs {expected}",
        area(&p)
    );
    assert!(
        p.iter()
            .any(|q| (q[0] - 5.0).abs() < 1e-9 && (q[1] + 1.0).abs() < 1e-9),
        "the t=0 sample (5,-1) is present"
    );
    assert!(
        p.iter()
            .all(|q| (((q[0] - 3.0) / 2.0).powi(2) + (q[1] + 1.0).powi(2) - 1.0).abs() < 1e-9),
        "all points on the ellipse"
    );
}

#[test]
fn full_circle_inside_a_nested_composite_is_accepted() {
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCCIRCLE(#2,2.0);\n\
#4=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#3);\n#5=IFCCOMPOSITECURVE((#4),.F.);\n\
#6=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#5);\n#7=IFCCOMPOSITECURVE((#6),.F.);\n#8=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#7);";
    let f = file(body);
    let o = GeomOptions {
        circle_segments: 24,
        ..GeomOptions::default()
    };
    let p = profile_polygon(&f, 8, &o).expect("nested full circle");
    assert_eq!(p.len(), 24);
    assert!((area(&p) - 12.0 * 4.0 * (2.0 * PI / 24.0).sin()).abs() < 1e-9);
}

#[test]
fn extruded_full_circle_composite_matches_the_plain_circle_profile() {
    // The same circle as a bare OuterCurve-free IFCCIRCLEPROFILEDEF and as a composite: equal volumes.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCCIRCLE(#2,0.5);\n\
#4=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#3);\n#5=IFCCOMPOSITECURVE((#4),.F.);\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);\n\
#7=IFCDIRECTION((0.0,0.0,1.0));\n#8=IFCEXTRUDEDAREASOLID(#6,$,#7,3.0);\n\
#9=IFCCIRCLEPROFILEDEF(.AREA.,$,#2,0.5);\n#10=IFCEXTRUDEDAREASOLID(#9,$,#7,3.0);";
    let f = file(body);
    let a = item_mesh(&f, 8, &GeomOptions::default()).expect("composite circle extrusion");
    let b = item_mesh(&f, 10, &GeomOptions::default()).expect("circle profile extrusion");
    assert!(
        (a.volume() - b.volume()).abs() < 1e-9,
        "{} vs {}",
        a.volume(),
        b.volume()
    );
    assert!(a.signed_volume() > 0.0);
}
