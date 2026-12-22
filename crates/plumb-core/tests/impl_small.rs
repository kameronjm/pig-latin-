//! Small hand-written IFC files: millimetre and feet length units, a degree plane-angle unit,
//! a Revit-style beam whose profile has a trimmed-circle fillet, and broken references.

use plumb_core::{ClashKind, ClashSpec, Query, RenderSpec, Session};

const EPS: f64 = 1e-9;
const DEGREE: f64 = 0.0174532925199433;

/// A one-storey file with a millimetre length unit and a degree plane-angle unit.
/// The beam is a Revit-style profile: a line, a 90 degree trimmed-circle fillet (radius 16.5 mm
/// centred at (122.1, 21.45), from 270 to 0 degrees) and a polyline, closed by the start point.
/// The beam is 6000 mm deep. The wall is 4000 x 200 mm and 3000 mm high, and overlaps the beam.
fn fillet_file() -> String {
    let mut s = String::new();
    s.push_str("ISO-10303-21;\nHEADER;\n");
    s.push_str("FILE_DESCRIPTION(('ViewDefinition [DesignTransferView]'),'2;1');\n");
    s.push_str("FILE_NAME('fillet.ifc','',(''),(''),'','','');\n");
    s.push_str("FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    s.push_str(concat!(
        "#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n",
        "#2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n",
        "#3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n",
        "#4=IFCCONVERSIONBASEDUNIT(*,.PLANEANGLEUNIT.,'DEGREE',#3);\n",
        "#5=IFCUNITASSIGNMENT((#1,#4));\n",
        "#6=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'Project',$,$,$,$,$,#5);\n",
        "#7=IFCCARTESIANPOINT((0.,0.,0.));\n",
        "#8=IFCDIRECTION((0.,0.,1.));\n",
        "#9=IFCDIRECTION((1.,0.,0.));\n",
        "#10=IFCAXIS2PLACEMENT3D(#7,#8,#9);\n",
        "#11=IFCLOCALPLACEMENT($,#10);\n",
        "#12=IFCBUILDINGSTOREY('1Wd9Ry5yX8H9fa3sRA9q0L',$,'Level 1',$,$,#11,$,$,.ELEMENT.,0.);\n",
        // Beam profile: line, fillet arc, closing polyline.
        "#20=IFCCARTESIANPOINT((0.,4.95));\n",
        "#21=IFCCARTESIANPOINT((122.1,4.95));\n",
        "#22=IFCCARTESIANPOINT((138.6,40.));\n",
        "#23=IFCCARTESIANPOINT((0.,40.));\n",
        "#24=IFCPOLYLINE((#20,#21));\n",
        "#25=IFCCARTESIANPOINT((122.1,21.45));\n",
        "#27=IFCDIRECTION((1.,0.));\n",
        "#26=IFCAXIS2PLACEMENT2D(#25,#27);\n",
        "#28=IFCCIRCLE(#26,16.5);\n",
        "#29=IFCTRIMMEDCURVE(#28,(IFCPARAMETERVALUE(270.)),(IFCPARAMETERVALUE(0.)),.T.,.PARAMETER.);\n",
        "#40=IFCCARTESIANPOINT((138.6,21.45));\n",
        "#33=IFCPOLYLINE((#40,#22,#23,#20));\n",
        "#52=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#24);\n",
        "#53=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#29);\n",
        "#54=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#33);\n",
        "#51=IFCCOMPOSITECURVE((#52,#53,#54),.F.);\n",
        "#50=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,'Fillet',#51);\n",
        "#60=IFCEXTRUDEDAREASOLID(#50,#10,#8,6000.);\n",
        "#61=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#60));\n",
        "#62=IFCPRODUCTDEFINITIONSHAPE($,$,(#61));\n",
        "#63=IFCLOCALPLACEMENT(#11,#10);\n",
        "#64=IFCBEAM('2O2Fr$t4X7Zf8NOew3FLOH',$,'Fillet beam',$,$,#63,#62,$,.BEAM.);\n",
        // Wall: 4000 x 200 mm rectangle centred at (2000, 100), 3000 mm high.
        "#70=IFCRECTANGLEPROFILEDEF(.AREA.,$,#71,4000.,200.);\n",
        "#72=IFCCARTESIANPOINT((2000.,100.));\n",
        "#71=IFCAXIS2PLACEMENT2D(#72,$);\n",
        "#73=IFCEXTRUDEDAREASOLID(#70,#10,#8,3000.);\n",
        "#74=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#73));\n",
        "#75=IFCPRODUCTDEFINITIONSHAPE($,$,(#74));\n",
        "#76=IFCWALL('3cOYFm8Yn5kQ0HjvzNVbxM',$,'Wall W1',$,$,#11,#75,$,.STANDARD.);\n",
        "#77=IFCRELCONTAINEDINSPATIALSTRUCTURE('0sWq2d1Yr2aBMKSL4yYvfD',$,$,$,(#64,#76),#12);\n",
        "ENDSEC;\nEND-ISO-10303-21;\n",
    ));
    s
}

/// The fillet points: the 4 arc segments at 270 + 22.5 k degrees, in millimetres.
fn arc_points() -> Vec<(f64, f64)> {
    (0..=4)
        .map(|k| {
            let t = (270.0 + 22.5 * k as f64).to_radians();
            (122.1 + 16.5 * t.cos(), 21.45 + 16.5 * t.sin())
        })
        .collect()
}

fn session(text: &str) -> Session {
    Session::from_bytes(text.as_bytes()).expect("hand-written file parses")
}

fn beam_id(session: &Session) -> u64 {
    let rows = session.search(&Query {
        types: vec!["IfcBeam".into()],
        ..Query::default()
    });
    assert_eq!(rows.len(), 1);
    rows[0].id
}

fn wall_id(session: &Session) -> u64 {
    let rows = session.search(&Query {
        types: vec!["IfcWall".into()],
        ..Query::default()
    });
    assert_eq!(rows.len(), 1);
    rows[0].id
}

#[test]
fn millimetre_units_give_metres() {
    let mut s = session(&fillet_file());
    let summary = s.summary();
    assert!((summary.length_unit_scale - 0.001).abs() < EPS);
    assert_eq!(summary.schema, "IFC4");
    assert_eq!(summary.elements, 2);
    assert_eq!(summary.storeys.len(), 1);
    assert_eq!(summary.storeys[0].name.as_deref(), Some("Level 1"));
    assert_eq!(summary.storeys[0].elevation, Some(0.0));
}

#[test]
fn degree_plane_angle_unit_is_read() {
    let s = session(&fillet_file());
    assert!((s.index().angle_scale() - DEGREE).abs() < 1e-15);
}

#[test]
fn radian_default_when_no_angle_unit_is_declared() {
    let text = fillet_file()
        .replace(
            "#4=IFCCONVERSIONBASEDUNIT(*,.PLANEANGLEUNIT.,'DEGREE',#3);",
            "",
        )
        .replace(
            "#5=IFCUNITASSIGNMENT((#1,#4));",
            "#5=IFCUNITASSIGNMENT((#1));",
        );
    let s = session(&text);
    assert_eq!(s.index().angle_scale(), 1.0);
    assert!((s.index().length_scale() - 0.001).abs() < EPS);
}

#[test]
fn feet_units_give_metres() {
    let feet = concat!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nFILE_NAME('f.ifc','',(''),(''),'','','');\n",
        "FILE_SCHEMA(('IFC2X3'));\nENDSEC;\nDATA;\n",
        "#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n",
        "#2=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#1);\n",
        "#3=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#2);\n",
        "#4=IFCUNITASSIGNMENT((#3));\n",
        "#5=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'Project',$,$,$,$,$,#4);\n",
        "ENDSEC;\nEND-ISO-10303-21;\n",
    );
    let s = session(feet);
    assert!((s.index().length_scale() - 0.3048).abs() < EPS);
    assert_eq!(s.index().angle_scale(), 1.0);
}

#[test]
fn wall_volume_is_metres_cubed() {
    let mut s = session(&fillet_file());
    let wall = wall_id(&s);
    let mesh = s.mesh(wall).expect("wall mesh");
    assert!(
        (mesh.volume() - 2.4).abs() < 1e-9,
        "volume {}",
        mesh.volume()
    );
    let aabb = mesh.aabb();
    assert!((aabb.min[0]).abs() < EPS);
    assert!((aabb.max[0] - 4.0).abs() < EPS);
    assert!((aabb.max[1] - 0.2).abs() < EPS);
    assert!((aabb.max[2] - 3.0).abs() < EPS);
}

#[test]
fn fillet_beam_bounds_are_metres() {
    let mut s = session(&fillet_file());
    let beam = beam_id(&s);
    let bounds = s.details(beam).expect("details").bounds.expect("bounds");
    assert!((bounds.min[0]).abs() < EPS);
    assert!((bounds.min[1] - 0.00495).abs() < EPS);
    assert!((bounds.min[2]).abs() < EPS);
    assert!((bounds.max[0] - 0.1386).abs() < EPS);
    assert!((bounds.max[1] - 0.04).abs() < EPS);
    assert!((bounds.max[2] - 6.0).abs() < EPS);
}

#[test]
fn fillet_arc_has_exact_end_points_and_radius() {
    let mut s = session(&fillet_file());
    let beam = beam_id(&s);
    let mesh = s.mesh(beam).expect("beam mesh").clone();
    let bottom: Vec<[f64; 3]> = mesh
        .positions
        .iter()
        .copied()
        .filter(|p| p[2].abs() < EPS)
        .collect();
    let has = |x: f64, y: f64| {
        bottom
            .iter()
            .any(|p| (p[0] - x).abs() < EPS && (p[1] - y).abs() < EPS)
    };
    assert!(has(0.1221, 0.00495), "fillet start point");
    assert!(has(0.1386, 0.02145), "fillet end point");

    // The interior fillet points lie on the circle of radius 16.5 mm around (122.1, 21.45) mm.
    let centre = (0.1221, 0.02145);
    let radius = 0.0165;
    let interior: Vec<&[f64; 3]> = bottom
        .iter()
        .filter(|p| p[0] > 0.1221 + EPS && p[1] < 0.02145 - EPS)
        .collect();
    assert!(interior.len() >= 3, "4 segments leave 3 interior points");
    for p in interior {
        let d = ((p[0] - centre.0).powi(2) + (p[1] - centre.1).powi(2)).sqrt();
        assert!((d - radius).abs() < EPS, "point {p:?} off the circle ({d})");
    }
}

#[test]
fn fillet_beam_volume_matches_profile_area() {
    let mut s = session(&fillet_file());
    let beam = beam_id(&s);
    let volume = s.mesh(beam).expect("beam mesh").volume();

    // Shoelace area of the profile in mm^2, using the same arc samples as the geometry.
    let arc = arc_points();
    let mut ring: Vec<(f64, f64)> = vec![(0.0, 4.95), (122.1, 4.95)];
    ring.extend(arc[1..].iter().copied());
    ring.push((138.6, 40.0));
    ring.push((0.0, 40.0));
    let mut twice_area = 0.0;
    for i in 0..ring.len() {
        let (x0, y0) = ring[i];
        let (x1, y1) = ring[(i + 1) % ring.len()];
        twice_area += x0 * y1 - x1 * y0;
    }
    let area_m2 = twice_area.abs() / 2.0 * 1e-6;
    let expected = area_m2 * 6.0;
    assert!(
        (volume - expected).abs() < 1e-9,
        "volume {volume} vs expected {expected}"
    );
}

#[test]
fn beam_and_wall_clash_in_metres() {
    let mut s = session(&fillet_file());
    let report = s.clash(&ClashSpec {
        a: Query {
            types: vec!["IfcBeam".into()],
            ..Query::default()
        },
        b: Some(Query {
            types: vec!["IfcWall".into()],
            ..Query::default()
        }),
        ..ClashSpec::default()
    });
    assert_eq!(report.total, 1);
    assert_eq!(report.clashes[0].kind, ClashKind::Hard);
}

#[test]
fn fillet_beam_renders_and_highlights() {
    let mut s = session(&fillet_file());
    let beam = beam_id(&s);
    let image = s
        .render(&RenderSpec {
            width: Some(160),
            height: Some(120),
            highlight: vec![format!("#{beam}")],
            ..RenderSpec::default()
        })
        .expect("render");
    assert_eq!((image.width, image.height), (160, 120));
    let red = image.pixels.chunks(3).any(|p| {
        let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
        r > 60 && r > 3 * g && r > 3 * b
    });
    assert!(red, "highlighted beam is drawn in the highlight colour");
}

#[test]
fn broken_references_do_not_panic() {
    // The extruded solid refers to a profile that does not exist; the beam has no geometry.
    let text = fillet_file().replace(
        "#60=IFCEXTRUDEDAREASOLID(#50,#10,#8,6000.);",
        "#60=IFCEXTRUDEDAREASOLID(#999,#10,#8,6000.);",
    );
    let mut s = session(&text);
    let beam = beam_id(&s);
    assert!(s.mesh(beam).is_none());
    assert!(s.details(beam).expect("row still exists").bounds.is_none());
    // The wall still has geometry, so the model bounds are the wall's.
    let bounds = s.bounds().expect("wall bounds");
    assert!((bounds.max[0] - 4.0).abs() < EPS);
    let image = s
        .render(&RenderSpec::default())
        .expect("render with a broken beam");
    assert_eq!((image.width, image.height), (800, 600));
}

#[test]
fn dangling_placement_and_missing_units_do_not_panic() {
    let text = fillet_file()
        .replace(
            "#63=IFCLOCALPLACEMENT(#11,#10);",
            "#63=IFCLOCALPLACEMENT(#4040,#10);",
        )
        .replace(
            "#5=IFCUNITASSIGNMENT((#1,#4));",
            "#5=IFCUNITASSIGNMENT(());",
        );
    let mut s = session(&text);
    let beam = beam_id(&s);
    assert!(s.mesh(beam).is_none());
    assert!(
        (s.index().length_scale() - 1.0).abs() < EPS,
        "no length unit gives 1.0"
    );
    let _ = s.summary();
}

#[test]
fn trimmed_circle_with_non_reference_basis_is_no_geometry() {
    let text = fillet_file().replace("#29=IFCTRIMMEDCURVE(#28,", "#29=IFCTRIMMEDCURVE($,");
    let mut s = session(&text);
    let beam = beam_id(&s);
    assert!(s.mesh(beam).is_none());
}

#[test]
fn search_finds_named_beam_and_storey_scope() {
    let s = session(&fillet_file());
    let rows = s.search(&Query {
        name: Some("fillet".into()),
        storey: Some("level 1".into()),
        ..Query::default()
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ifc_type, "IfcBeam");
    assert_eq!(rows[0].storey.as_deref(), Some("Level 1"));
}
