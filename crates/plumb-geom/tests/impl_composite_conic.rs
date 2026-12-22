//! Implementation tests for contract v0.3: a full IfcCircle or IfcEllipse is a valid
//! ParentCurve of an IfcCompositeCurve (profile OuterCurve, nested composites, and the
//! IfcSweptDiskSolid directrix). Expected values are derived by hand in the comments.

use plumb_geom::{item_mesh, profile_polygon, GeomError, GeomOptions};
use plumb_step::{EntityId, StepFile};
use std::f64::consts::{PI, TAU};

const TOL: f64 = 1e-9;

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test file parses")
}

fn rad() -> GeomOptions {
    GeomOptions::default()
}

/// Builds a STEP DATA section one entity at a time; ids start at #1.
struct Model {
    lines: Vec<String>,
}

impl Model {
    fn new() -> Model {
        Model { lines: Vec::new() }
    }

    fn add(&mut self, body: &str) -> EntityId {
        let id = self.lines.len() as EntityId + 1;
        self.lines.push(format!("#{id}={body};"));
        id
    }

    fn file(&self) -> StepFile {
        file(&self.lines.join("\n"))
    }

    fn pt(&mut self, x: f64, y: f64) -> EntityId {
        self.add(&format!("IFCCARTESIANPOINT(({x:?},{y:?}))"))
    }

    fn pos2(&mut self, x: f64, y: f64) -> EntityId {
        let p = self.pt(x, y);
        self.add(&format!("IFCAXIS2PLACEMENT2D(#{p},$)"))
    }

    fn circle(&mut self, pos: EntityId, r: f64) -> EntityId {
        self.add(&format!("IFCCIRCLE(#{pos},{r:?})"))
    }

    fn ellipse(&mut self, pos: EntityId, a: f64, b: f64) -> EntityId {
        self.add(&format!("IFCELLIPSE(#{pos},{a:?},{b:?})"))
    }

    fn polyline(&mut self, pts: &[(f64, f64)]) -> EntityId {
        let ids: Vec<EntityId> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.add(&format!("IFCPOLYLINE({})", list(&ids)))
    }

    fn segment(&mut self, parent: EntityId, same_sense: bool) -> EntityId {
        let s = if same_sense { ".T." } else { ".F." };
        self.add(&format!(
            "IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,{s},#{parent})"
        ))
    }

    fn composite(&mut self, segments: &[EntityId]) -> EntityId {
        self.add(&format!("IFCCOMPOSITECURVE({},.F.)", list(segments)))
    }

    fn arbitrary(&mut self, curve: EntityId) -> EntityId {
        self.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve})"))
    }

    fn sweep(&mut self, directrix: EntityId, radius: f64) -> EntityId {
        self.add(&format!("IFCSWEPTDISKSOLID(#{directrix},{radius:?},$,$,$)"))
    }

    fn extrusion(&mut self, profile: EntityId, depth: f64) -> EntityId {
        let d = self.add("IFCDIRECTION((0.0,0.0,1.0))");
        self.add(&format!(
            "IFCEXTRUDEDAREASOLID(#{profile},$,#{d},{depth:?})"
        ))
    }
}

fn list(ids: &[EntityId]) -> String {
    let parts: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", parts.join(","))
}

/// Point k of a circle of radius r with n sides, as the contract defines it.
fn circle_pt(r: f64, k: usize, n: usize) -> [f64; 2] {
    let t = TAU * k as f64 / n as f64;
    [r * t.cos(), r * t.sin()]
}

/// Shoelace area of a closed 2D polygon (positive when counter-clockwise).
fn shoelace(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let a = p[i];
            let b = p[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn assert_pt(a: [f64; 2], b: [f64; 2]) {
    assert!(
        (a[0] - b[0]).abs() <= TOL && (a[1] - b[1]).abs() <= TOL,
        "point {a:?} != {b:?}"
    );
}

fn assert_polys(a: &[[f64; 2]], b: &[[f64; 2]]) {
    assert_eq!(a.len(), b.len(), "point counts differ: {a:?} vs {b:?}");
    for (p, q) in a.iter().zip(b) {
        assert_pt(*p, *q);
    }
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b} (tol {tol})");
}

// ---------------------------------------------------------------------------------------------
// A full circle or ellipse as the only parent.
// ---------------------------------------------------------------------------------------------

#[test]
fn composite_of_one_full_circle_gives_circle_segments_points() {
    // r = 1, 16 sides: points c_k at 2 pi k / 16, first on +x. Area = 8 * sin(pi/8).
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("profile");
    let expected: Vec<[f64; 2]> = (0..16).map(|k| circle_pt(1.0, k, 16)).collect();
    assert_polys(&poly, &expected);
    close(shoelace(&poly), 8.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn composite_of_one_full_circle_with_eight_sides_has_exact_area() {
    // r = 2, 8 sides: area = 8/2 * 4 * sin(pi/4) = 16 * sqrt(2) / 2 = 8 sqrt(2).
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 2.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let opts = GeomOptions {
        circle_segments: 8,
        ..GeomOptions::default()
    };
    let poly = profile_polygon(&f, p, &opts).expect("profile");
    assert_eq!(poly.len(), 8);
    assert_pt(poly[0], [2.0, 0.0]);
    assert_pt(poly[2], [0.0, 2.0]);
    close(shoelace(&poly), 8.0 * 2f64.sqrt(), 1e-9);
}

#[test]
fn composite_full_circle_follows_length_scale() {
    // Radius 1000 model units at 0.001 m per unit: the points lie on a 1 m circle.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1000.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let opts = GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    };
    let poly = profile_polygon(&f, p, &opts).expect("profile");
    assert_polys(
        &poly,
        &(0..16).map(|k| circle_pt(1.0, k, 16)).collect::<Vec<_>>(),
    );
}

#[test]
fn full_ellipse_with_same_sense_false_is_reversed_and_reoriented() {
    // Ellipse a = 3, b = 1, 16 sides: p_k = (3 cos t_k, sin t_k). With SameSense .F. the
    // parent gives [p15, p14, ..., p0] (clockwise). Then the path (0,-2), p15, ..., p0 has a
    // negative signed area (the clockwise ellipse arc spans 337.5 degrees), so the profile
    // rules reverse the whole outline. The result is [p0, p1, ..., p15, (0,-2)].
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let e = m.ellipse(pos, 3.0, 1.0);
    let p15 = [3.0 * (TAU * 15.0 / 16.0).cos(), (TAU * 15.0 / 16.0).sin()];
    let a = m.polyline(&[(0.0, -2.0), (p15[0], p15[1])]);
    let sa = m.segment(a, true);
    let se = m.segment(e, false);
    let cc = m.composite(&[sa, se]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("profile");
    let ellipse_pt = |k: usize| {
        let t = TAU * k as f64 / 16.0;
        [3.0 * t.cos(), t.sin()]
    };
    let mut expected: Vec<[f64; 2]> = (0..16).map(ellipse_pt).collect();
    expected.push([0.0, -2.0]);
    assert_polys(&poly, &expected);
    assert!(shoelace(&poly) > 0.0, "profile is counter-clockwise");
}

// ---------------------------------------------------------------------------------------------
// A full circle between polylines and inside nested composites.
// ---------------------------------------------------------------------------------------------

#[test]
fn full_circle_between_polylines_is_concatenated_and_merged() {
    // A = [(0,-2), (1,0)]; the circle r = 1 starts at c0 = (1,0), which merges with A's end.
    // Points: (0,-2), (1,0), c1, ..., c15 = 17 points. The signed area is about 2.946 > 0
    // (the disk's 16-gon, 8 sin(pi/8), minus the triangle c15, (0,-2), c0 of area 0.115),
    // so the start is kept.
    let mut m = Model::new();
    let a = m.polyline(&[(0.0, -2.0), (1.0, 0.0)]);
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let sa = m.segment(a, true);
    let sc = m.segment(c, true);
    let cc = m.composite(&[sa, sc]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("profile");
    let mut expected = vec![[0.0, -2.0], [1.0, 0.0]];
    expected.extend((1..16).map(|k| circle_pt(1.0, k, 16)));
    assert_polys(&poly, &expected);
    assert!(shoelace(&poly) > 0.0);
}

#[test]
fn full_circle_inside_nested_composite_gives_the_same_outline() {
    // Outer = [A, inner], inner = [circle r = 1]. Same result as the flat composite above.
    let mut m = Model::new();
    let a = m.polyline(&[(0.0, -2.0), (1.0, 0.0)]);
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let sc = m.segment(c, true);
    let inner = m.composite(&[sc]);
    let sa = m.segment(a, true);
    let si = m.segment(inner, true);
    let outer = m.composite(&[sa, si]);
    let p = m.arbitrary(outer);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("profile");
    let mut expected = vec![[0.0, -2.0], [1.0, 0.0]];
    expected.extend((1..16).map(|k| circle_pt(1.0, k, 16)));
    assert_polys(&poly, &expected);
}

#[test]
fn full_circle_in_two_reversed_nested_levels_is_back_in_order() {
    // inner = [circle with .F.]: [c15, ..., c0]. Outer reverses inner again: [c0, ..., c15].
    // With A ending at c0, the result is the same 17 points as the flat case.
    let mut m = Model::new();
    let a = m.polyline(&[(0.0, -2.0), (1.0, 0.0)]);
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let sc = m.segment(c, false);
    let inner = m.composite(&[sc]);
    let sa = m.segment(a, true);
    let si = m.segment(inner, false);
    let outer = m.composite(&[sa, si]);
    let p = m.arbitrary(outer);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("profile");
    let mut expected = vec![[0.0, -2.0], [1.0, 0.0]];
    expected.extend((1..16).map(|k| circle_pt(1.0, k, 16)));
    assert_polys(&poly, &expected);
}

#[test]
fn full_circle_composite_extrusion_volume_is_area_times_depth() {
    // Outer = one full circle r = 1 (16 sides), extruded by 2: volume = 16 sin(pi/8).
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let ex = m.extrusion(p, 2.0);
    let f = m.file();
    let mesh = item_mesh(&f, ex, &rad()).expect("extrusion");
    close(mesh.volume(), 16.0 * (PI / 8.0).sin(), 1e-9);
}

// ---------------------------------------------------------------------------------------------
// Sweeps along composites.
// ---------------------------------------------------------------------------------------------

#[test]
fn sweep_along_composite_with_full_circle_uses_its_consecutive_segments() {
    // Directrix: composite of one circle r = 5 (16 points). Its points are concatenated, and
    // the sweep takes the 15 consecutive segments (no wrap-around segment is added for a
    // composite). Each is a prism of disk area A = 8 * 0.5^2 * sin(pi/8) = 2 sin(pi/8) and
    // length chord = 2 * 5 * sin(pi/16). Volume = 15 A chord.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 5.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let sw = m.sweep(cc, 0.5);
    let f = m.file();
    let mesh = item_mesh(&f, sw, &rad()).expect("sweep");
    let area = 2.0 * (PI / 8.0).sin();
    let chord = 10.0 * (PI / 16.0).sin();
    close(mesh.signed_volume(), 15.0 * area * chord, 1e-9);
}

#[test]
fn sweep_along_composite_with_polyline_and_full_circle_is_positive() {
    // Directrix: polyline (0,0)-(0,10) then a full circle r = 5 whose first point (5,0) is not
    // on the polyline end. Points: (0,0),(0,10), c0..c15 = 18 points, 17 segments. The
    // polyline segment has length 10 and gets one prism of area A = 2 sin(pi/8) (radius 0.5).
    let mut m = Model::new();
    let pl = m.polyline(&[(0.0, 0.0), (0.0, 10.0)]);
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 5.0);
    let sp = m.segment(pl, true);
    let sc = m.segment(c, true);
    let cc = m.composite(&[sp, sc]);
    let sw = m.sweep(cc, 0.5);
    let f = m.file();
    let mesh = item_mesh(&f, sw, &rad()).expect("sweep");
    assert!(mesh.signed_volume() > 0.0);
    // Circle part: 15 segments between c0..c15 (the first and last are not joined). Their
    // chords are 2 * 5 * sin(pi/16) each; the link (0,10)->c0 is an extra segment.
    let area = 2.0 * (PI / 8.0).sin();
    let chord = 10.0 * (PI / 16.0).sin();
    let link = 125f64.sqrt();
    close(
        mesh.signed_volume(),
        area * (10.0 + link + 15.0 * chord),
        1e-6,
    );
}

// ---------------------------------------------------------------------------------------------
// Malformed conics: the same errors as standalone conics.
// ---------------------------------------------------------------------------------------------

/// Error of the conic on its own (as a profile outer curve) and inside a composite.
fn both_errors(build: impl Fn(&mut Model) -> EntityId) -> (GeomError, GeomError) {
    let mut m = Model::new();
    let c = build(&mut m);
    let standalone = m.arbitrary(c);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let composite = m.arbitrary(cc);
    let f = m.file();
    let e1 = profile_polygon(&f, standalone, &rad()).expect_err("standalone must fail");
    let e2 = profile_polygon(&f, composite, &rad()).expect_err("composite must fail");
    (e1, e2)
}

#[test]
fn zero_radius_circle_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| {
        let pos = m.pos2(0.0, 0.0);
        m.circle(pos, 0.0)
    });
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Invalid(_, _)),
        "{composite:?}"
    );
}

#[test]
fn negative_radius_circle_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| {
        let pos = m.pos2(0.0, 0.0);
        m.circle(pos, -1.0)
    });
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Invalid(_, _)),
        "{composite:?}"
    );
}

#[test]
fn zero_semi_axis_ellipse_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| {
        let pos = m.pos2(0.0, 0.0);
        m.ellipse(pos, 3.0, 0.0)
    });
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Invalid(_, _)),
        "{composite:?}"
    );
}

#[test]
fn negative_semi_axis_ellipse_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| {
        let pos = m.pos2(0.0, 0.0);
        m.ellipse(pos, -3.0, 1.0)
    });
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Invalid(_, _)),
        "{composite:?}"
    );
}

#[test]
fn circle_with_missing_position_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| m.add("IFCCIRCLE(#9999,1.0)"));
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Missing(9999)),
        "{composite:?}"
    );
}

#[test]
fn circle_with_null_position_in_composite_matches_standalone_error() {
    let (standalone, composite) = both_errors(|m| m.add("IFCCIRCLE($,1.0)"));
    assert_eq!(standalone, composite);
    assert!(
        matches!(composite, GeomError::Invalid(_, _)),
        "{composite:?}"
    );
}

#[test]
fn malformed_full_circle_in_sweep_is_invalid() {
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 0.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let sw = m.sweep(cc, 0.5);
    let f = m.file();
    let err = item_mesh(&f, sw, &rad()).expect_err("zero radius must fail");
    assert!(matches!(err, GeomError::Invalid(_, _)), "{err:?}");
}
