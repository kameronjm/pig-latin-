//! Implementation tests for contract v0.3 curves: circles, ellipses, trimmed lines, circles and
//! ellipses, nested composite curves, point merging and the closing-point rule, and their use
//! in profiles, extrusions and swept disks. Expected values are worked out by hand in comments.

use plumb_geom::{item_mesh, product_mesh, profile_polygon, GeomError, GeomOptions, Mesh};
use plumb_step::{EntityId, StepFile};
use std::f64::consts::PI;

/// Radians per degree as written in the contract examples (the project's DEGREE unit).
const DEG: f64 = 0.0174532925199433;

const TOL: f64 = 1e-9;

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test file parses")
}

/// Options with degree trims, as the Revit pattern uses.
fn deg() -> GeomOptions {
    GeomOptions {
        angle_scale: DEG,
        ..GeomOptions::default()
    }
}

/// Options with 16-sided circles and trims in radians.
fn rad() -> GeomOptions {
    GeomOptions::default()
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

fn assert_pt(a: [f64; 2], b: [f64; 2], tol: f64) {
    assert!(
        (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol,
        "point {a:?} != {b:?}"
    );
}

fn assert_polys(a: &[[f64; 2]], b: &[[f64; 2]], tol: f64) {
    assert_eq!(a.len(), b.len(), "point counts differ: {a:?} vs {b:?}");
    for (p, q) in a.iter().zip(b) {
        assert_pt(*p, *q, tol);
    }
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "expected {b}, got {a} (tol {tol})");
}

/// A STEP real. Tiny magnitudes are written in fixed notation, since `1e-8` is not a STEP real.
fn num(x: f64) -> String {
    if x == 0.0 || x.abs() >= 1e-4 {
        format!("{x:?}")
    } else {
        format!("{x:.20}")
    }
}

/// STEP text builder: each call adds one entity and returns its id.
struct Model {
    lines: Vec<String>,
    next: EntityId,
}

impl Model {
    fn new() -> Model {
        Model {
            lines: Vec::new(),
            next: 1,
        }
    }

    fn add(&mut self, body: &str) -> EntityId {
        let id = self.next;
        self.next += 1;
        self.lines.push(format!("#{id}={body};"));
        id
    }

    fn pt(&mut self, x: f64, y: f64) -> EntityId {
        self.add(&format!("IFCCARTESIANPOINT(({},{}))", num(x), num(y)))
    }

    fn pt3(&mut self, x: f64, y: f64, z: f64) -> EntityId {
        self.add(&format!(
            "IFCCARTESIANPOINT(({},{},{}))",
            num(x),
            num(y),
            num(z)
        ))
    }

    fn dir2(&mut self, x: f64, y: f64) -> EntityId {
        self.add(&format!("IFCDIRECTION(({},{}))", num(x), num(y)))
    }

    fn dir3(&mut self, x: f64, y: f64, z: f64) -> EntityId {
        self.add(&format!("IFCDIRECTION(({},{},{}))", num(x), num(y), num(z)))
    }

    /// IfcAxis2Placement2D at (x, y) with the default x direction.
    fn pos2(&mut self, x: f64, y: f64) -> EntityId {
        let p = self.pt(x, y);
        self.add(&format!("IFCAXIS2PLACEMENT2D(#{p},$)"))
    }

    /// IfcAxis2Placement3D at (x, y, z) with the default axes.
    fn pos3(&mut self, x: f64, y: f64, z: f64) -> EntityId {
        let p = self.pt3(x, y, z);
        self.add(&format!("IFCAXIS2PLACEMENT3D(#{p},$,$)"))
    }

    /// A line with Pnt (x, y) and Dir IfcVector(Orientation, Magnitude).
    #[allow(dead_code)]
    fn line(&mut self, x: f64, y: f64, dx: f64, dy: f64, mag: f64) -> EntityId {
        let p = self.pt(x, y);
        let d = self.dir2(dx, dy);
        let v = self.add(&format!("IFCVECTOR(#{d},{})", num(mag)));
        self.add(&format!("IFCLINE(#{p},#{v})"))
    }

    fn circle(&mut self, pos: EntityId, r: f64) -> EntityId {
        self.add(&format!("IFCCIRCLE(#{pos},{})", num(r)))
    }

    fn trimmed(
        &mut self,
        basis: EntityId,
        t1: &str,
        t2: &str,
        sense: bool,
        master: &str,
    ) -> EntityId {
        let s = if sense { ".T." } else { ".F." };
        self.add(&format!(
            "IFCTRIMMEDCURVE(#{basis},{t1},{t2},{s},.{master}.)"
        ))
    }

    fn param(v: f64) -> String {
        format!("(IFCPARAMETERVALUE({}))", num(v))
    }

    fn arbitrary(&mut self, curve: EntityId) -> EntityId {
        self.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve})"))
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

    fn file(&self) -> StepFile {
        file(&self.lines.join("\n"))
    }
}

fn list(ids: &[EntityId]) -> String {
    let parts: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", parts.join(","))
}

/// Profile polygon of a single arbitrary profile with the given outer curve.
fn outline(m: &mut Model, curve: EntityId, opts: &GeomOptions) -> Vec<[f64; 2]> {
    let p = m.arbitrary(curve);
    let f = m.file();
    profile_polygon(&f, p, opts).expect("profile")
}

fn unsupported(r: Result<Vec<[f64; 2]>, GeomError>) -> (String, EntityId) {
    match r {
        Err(GeomError::Unsupported(name, id)) => (name, id),
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Full circles and ellipses.
// ---------------------------------------------------------------------------------------------

#[test]
fn full_circle_outer_curve_gives_circle_segments_points() {
    // Circle r = 2, 16 sides, first point on +x. Area = n/2 r^2 sin(2 pi / n) = 8 * 4 * sin(pi/8).
    let mut m = Model::new();
    let pos = m.pos3(0.0, 0.0, 0.0);
    let c = m.circle(pos, 2.0);
    let poly = outline(&mut m, c, &rad());
    assert_eq!(poly.len(), 16);
    assert_pt(poly[0], [2.0, 0.0], TOL);
    assert_pt(poly[4], [0.0, 2.0], TOL);
    assert_pt(poly[8], [-2.0, 0.0], TOL);
    close(shoelace(&poly), 32.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn full_circle_with_2d_placement_rotates_and_offsets() {
    // Centre (10, -3), ref direction (0, 1): local x is world +y, local y is world -x.
    // Radius 1.5: point 0 is (10, -1.5); point 4 (angle 90 degrees) is (8.5, -3).
    let mut m = Model::new();
    let p = m.pt(10.0, -3.0);
    let d = m.dir2(0.0, 1.0);
    let pos = m.add(&format!("IFCAXIS2PLACEMENT2D(#{p},#{d})"));
    let c = m.circle(pos, 1.5);
    let poly = outline(&mut m, c, &rad());
    assert_eq!(poly.len(), 16);
    assert_pt(poly[0], [10.0, -1.5], TOL);
    assert_pt(poly[4], [8.5, -3.0], TOL);
}

#[test]
fn full_ellipse_samples_and_area() {
    // Semi-axes a = 3 (x), b = 1 (y), 16 sides: area = n/2 a b sin(2 pi / n) = 24 sin(pi/8).
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let e = m.add(&format!("IFCELLIPSE(#{pos},3.0,1.0)"));
    let poly = outline(&mut m, e, &rad());
    assert_eq!(poly.len(), 16);
    assert_pt(poly[0], [3.0, 0.0], TOL);
    assert_pt(poly[4], [0.0, 1.0], TOL);
    close(shoelace(&poly), 24.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn full_ellipse_with_3d_placement_uses_ref_direction() {
    // Axis z, ref direction y: local x is world +y. Semi-axes 2 (x) and 1 (y), origin (5, 0, 0).
    // Point 0 is origin + 2 * (0,1,0) = (5, 2); point 4 is origin + 1 * (-1, 0, 0) = (4, 0).
    let mut m = Model::new();
    let p = m.pt3(5.0, 0.0, 0.0);
    let z = m.dir3(0.0, 0.0, 1.0);
    let y = m.dir3(0.0, 1.0, 0.0);
    let pos = m.add(&format!("IFCAXIS2PLACEMENT3D(#{p},#{z},#{y})"));
    let e = m.add(&format!("IFCELLIPSE(#{pos},2.0,1.0)"));
    let poly = outline(&mut m, e, &rad());
    assert_pt(poly[0], [5.0, 2.0], TOL);
    assert_pt(poly[4], [4.0, 0.0], TOL);
}

// ---------------------------------------------------------------------------------------------
// Trimmed circles and ellipses.
// ---------------------------------------------------------------------------------------------

#[test]
fn revit_fillet_quarter_arc_end_points_and_samples() {
    // Centre (122.1, 21.45), r 16.5, trims 270 -> 0 degrees, SenseAgreement .T.: the quarter arc
    // from (122.1, 4.95) to (138.6, 21.45), 4 segments at 270, 292.5, 315, 337.5, 360 degrees.
    let mut m = Model::new();
    let pos = m.pos2(122.1, 21.45);
    let c = m.circle(pos, 16.5);
    let t = m.trimmed(
        c,
        &Model::param(270.0),
        &Model::param(0.0),
        true,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &deg());
    assert_eq!(poly.len(), 5);
    let cx = 122.1;
    let cy = 21.45;
    let expect: Vec<[f64; 2]> = [270.0f64, 292.5, 315.0, 337.5, 360.0]
        .iter()
        .map(|a| {
            let r = a.to_radians();
            [cx + 16.5 * r.cos(), cy + 16.5 * r.sin()]
        })
        .collect();
    assert_pt(poly[0], [122.1, 4.95], 1e-9);
    assert_pt(poly[4], [138.6, 21.45], 1e-9);
    assert_polys(&poly, &expect, 1e-9);
}

#[test]
fn trimmed_circle_sense_false_runs_clockwise() {
    // Unit circle, trims 0 -> 90 degrees with .F.: the clockwise sweep from 0 to 90 is -270
    // degrees, sampled with 12 segments (16 * 0.75): 13 points at multiples of -22.5 degrees.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(90.0),
        false,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &deg());
    assert_eq!(poly.len(), 13);
    // The open 270 degree arc plus its chord is clockwise, so the outline is reversed to
    // counter-clockwise order; the vertex set is what the sweep defines.
    let has = |p: [f64; 2]| {
        poly.iter()
            .any(|q| (q[0] - p[0]).abs() < TOL && (q[1] - p[1]).abs() < TOL)
    };
    assert!(has([1.0, 0.0]));
    assert!(
        has([0.0, -1.0]),
        "the -90 degree sample is on the clockwise sweep"
    );
    assert!(
        has([0.0, 1.0]),
        "the end at 90 degrees is reached clockwise"
    );
}

#[test]
fn trimmed_circle_sense_true_and_false_are_opposite_arcs() {
    // Trims 0 -> 90 degrees: with .T. the quarter arc (sample count 4); with .F. the 270 degree arc.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let ccw = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(90.0),
        true,
        "PARAMETER",
    );
    let cw = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(90.0),
        false,
        "PARAMETER",
    );
    let quarter = outline(&mut m, ccw, &deg());
    let long = outline(&mut m, cw, &deg());
    assert_eq!(quarter.len(), 5);
    assert_eq!(long.len(), 13);
    // The quarter arc's middle sample is at 45 degrees.
    let s = (0.5f64).sqrt();
    assert!(quarter
        .iter()
        .any(|q| (q[0] - s).abs() < TOL && (q[1] - s).abs() < TOL));
}

#[test]
fn degree_and_radian_trims_agree() {
    // The same fillet written in degrees (angle_scale DEG) and in radians (angle_scale 1).
    let mut m = Model::new();
    let pos = m.pos2(122.1, 21.45);
    let c = m.circle(pos, 16.5);
    let deg_t = m.trimmed(
        c,
        &Model::param(270.0),
        &Model::param(0.0),
        true,
        "PARAMETER",
    );
    let rad_t = m.trimmed(
        c,
        &format!("(IFCPARAMETERVALUE({:.15}))", 270.0 * PI / 180.0),
        &format!("(IFCPARAMETERVALUE({:.15}))", 0.0),
        true,
        "PARAMETER",
    );
    let a = outline(&mut m, deg_t, &deg());
    let b = outline(&mut m, rad_t, &rad());
    assert_polys(&a, &b, 1e-9);
}

#[test]
fn point_trims_match_parameter_trims() {
    // Trims given as points on the circle, MasterRepresentation .CARTESIAN.
    let mut m = Model::new();
    let pos = m.pos2(122.1, 21.45);
    let c = m.circle(pos, 16.5);
    let p1 = m.pt(122.1, 4.95);
    let p2 = m.pt(138.6, 21.45);
    let by_point = m.trimmed(
        c,
        &format!("(#{p1})"),
        &format!("(#{p2})"),
        true,
        "CARTESIAN",
    );
    let by_param = m.trimmed(
        c,
        &Model::param(270.0),
        &Model::param(0.0),
        true,
        "PARAMETER",
    );
    let a = outline(&mut m, by_point, &deg());
    let b = outline(&mut m, by_param, &deg());
    assert_polys(&a, &b, 1e-9);
}

#[test]
fn point_trims_fall_back_when_master_is_parameter_without_parameters() {
    // MasterRepresentation .PARAMETER. but only points are given: the points are used.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 2.0);
    let p1 = m.pt(2.0, 0.0);
    let p2 = m.pt(0.0, 2.0);
    let t = m.trimmed(
        c,
        &format!("(#{p1})"),
        &format!("(#{p2})"),
        true,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &rad());
    assert_eq!(poly.len(), 5);
    assert_pt(poly[0], [2.0, 0.0], 1e-9);
    assert_pt(poly[4], [0.0, 2.0], 1e-9);
}

#[test]
fn sample_count_is_max_two_and_ceil_of_segments_times_fraction() {
    // circle_segments 16, sweep d:
    //   90 degrees: 16 * 0.25 = 4 -> 5 points (exact fraction, no rounding up by noise);
    //   270 degrees: 12 -> 13 points; 45 degrees: 2 -> 3 points; 10 degrees: ceil(0.44) = 1,
    //   raised to 2 -> 3 points.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let cases = [(90.0, 5usize), (270.0, 13), (45.0, 3), (10.0, 3)];
    for (sweep, want) in cases {
        let t = m.trimmed(
            c,
            &Model::param(0.0),
            &Model::param(sweep),
            true,
            "PARAMETER",
        );
        assert_eq!(outline(&mut m, t, &deg()).len(), want, "sweep {sweep}");
    }
}

#[test]
fn sample_count_follows_circle_segments() {
    // circle_segments 24, a quarter turn: 24 * 0.25 = 6 segments, 7 points.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(90.0),
        true,
        "PARAMETER",
    );
    let o = GeomOptions {
        circle_segments: 24,
        angle_scale: DEG,
        ..GeomOptions::default()
    };
    assert_eq!(outline(&mut m, t, &o).len(), 7);
}

#[test]
fn equal_trims_with_sense_true_give_a_full_turn() {
    // d = 2 pi when the trims coincide and SenseAgreement is .T.: 16 segments, so 17 curve
    // points whose last repeats the first. The profile closing rule drops the repeat, leaving
    // 16 vertices on the unit circle.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(
        c,
        &Model::param(30.0),
        &Model::param(30.0),
        true,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &deg());
    assert_eq!(poly.len(), 16);
    for q in &poly {
        close((q[0] * q[0] + q[1] * q[1]).sqrt(), 1.0, 1e-12);
    }
}

#[test]
fn trimmed_ellipse_quarter_by_parameter_and_by_point() {
    // Ellipse a = 4 (x), b = 2 (y). Parameter trims 0 -> 90 degrees: 4 segments; the sample at
    // 45 degrees is (4 cos 45, 2 sin 45). The point (0, 2) is the parameter 90 degrees.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let e = m.add(&format!("IFCELLIPSE(#{pos},4.0,2.0)"));
    let by_param = m.trimmed(
        e,
        &Model::param(0.0),
        &Model::param(90.0),
        true,
        "PARAMETER",
    );
    let poly = outline(&mut m, by_param, &deg());
    assert_eq!(poly.len(), 5);
    assert_pt(poly[0], [4.0, 0.0], 1e-9);
    assert_pt(
        poly[2],
        [4.0 * (PI / 4.0).cos(), 2.0 * (PI / 4.0).sin()],
        1e-9,
    );
    assert_pt(poly[4], [0.0, 2.0], 1e-9);

    let p1 = m.pt(4.0, 0.0);
    let p2 = m.pt(0.0, 2.0);
    let by_point = m.trimmed(
        e,
        &format!("(#{p1})"),
        &format!("(#{p2})"),
        true,
        "CARTESIAN",
    );
    let poly2 = outline(&mut m, by_point, &deg());
    assert_polys(&poly2, &poly, 1e-9);
}

// ---------------------------------------------------------------------------------------------
// Trimmed lines.
// ---------------------------------------------------------------------------------------------

/// IfcLine through (1, 2) with Orientation (3, 4) and Magnitude 5: unit direction (0.6, 0.8).
fn line_through(m: &mut Model) -> EntityId {
    let p = m.pt(1.0, 2.0);
    let d = m.dir2(3.0, 4.0);
    let v = m.add(&format!("IFCVECTOR(#{d},5.0)"));
    m.add(&format!("IFCLINE(#{p},#{v})"))
}

#[test]
fn trimmed_line_by_parameter() {
    // Parameter t gives (1, 2) + t * 5 * (0.6, 0.8): t = 0 -> (1, 2), t = 2 -> (7, 10).
    let mut m = Model::new();
    let l = line_through(&mut m);
    let t = m.trimmed(l, &Model::param(0.0), &Model::param(2.0), true, "PARAMETER");
    let poly = outline(&mut m, t, &rad());
    assert_polys(&poly, &[[1.0, 2.0], [7.0, 10.0]], 1e-9);
}

#[test]
fn trimmed_line_by_parameter_negative_and_reversed() {
    // t = -1 -> (-2, -2); t = 1 -> (4, 6). Trim1 is the start even when it is later.
    let mut m = Model::new();
    let l = line_through(&mut m);
    let t = m.trimmed(
        l,
        &Model::param(1.0),
        &Model::param(-1.0),
        true,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &rad());
    assert_polys(&poly, &[[4.0, 6.0], [-2.0, -2.0]], 1e-9);
}

#[test]
fn trimmed_line_by_point() {
    // Point trims are used as given.
    let mut m = Model::new();
    let l = line_through(&mut m);
    let p1 = m.pt(1.0, 2.0);
    let p2 = m.pt(7.0, 10.0);
    let t = m.trimmed(
        l,
        &format!("(#{p1})"),
        &format!("(#{p2})"),
        true,
        "CARTESIAN",
    );
    let poly = outline(&mut m, t, &rad());
    assert_polys(&poly, &[[1.0, 2.0], [7.0, 10.0]], 1e-9);
}

#[test]
fn trimmed_line_sense_does_not_change_the_order() {
    // The contract gives the start from Trim1 and the end from Trim2 for lines, both senses.
    let mut m = Model::new();
    let l = line_through(&mut m);
    let t = m.trimmed(
        l,
        &Model::param(0.0),
        &Model::param(2.0),
        false,
        "PARAMETER",
    );
    let poly = outline(&mut m, t, &rad());
    assert_polys(&poly, &[[1.0, 2.0], [7.0, 10.0]], 1e-9);
}

#[test]
fn trimmed_line_with_mixed_trims_is_invalid() {
    // A parameter at one end and a point at the other: neither form is complete.
    let mut m = Model::new();
    let l = line_through(&mut m);
    let p2 = m.pt(7.0, 10.0);
    let t = m.trimmed(
        l,
        &Model::param(0.0),
        &format!("(#{p2})"),
        true,
        "PARAMETER",
    );
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

// ---------------------------------------------------------------------------------------------
// Composite curves: the Revit I-section.
// ---------------------------------------------------------------------------------------------

/// One piece of an I-section outline, in CCW order.
enum Piece {
    /// A polyline through these points.
    Poly(Vec<(f64, f64)>),
    /// A fillet: centre, radius, trim angles in degrees (CCW from `a1` to `a2`), SameSense.
    Fillet {
        c: (f64, f64),
        r: f64,
        a1: f64,
        a2: f64,
        same: bool,
    },
}

/// Sampled points of a CCW arc with 4 segments, in the piece's own direction.
fn piece_points(p: &Piece) -> Vec<[f64; 2]> {
    match p {
        Piece::Poly(v) => v.iter().map(|&(x, y)| [x, y]).collect(),
        Piece::Fillet { c, r, a1, a2, same } => {
            let mut out: Vec<[f64; 2]> = (0..=4)
                .map(|k| {
                    let a = (a1 + (a2 - a1) * k as f64 / 4.0).to_radians();
                    [c.0 + r * a.cos(), c.1 + r * a.sin()]
                })
                .collect();
            if !same {
                out.reverse();
            }
            out
        }
    }
}

/// Expected outline: the pieces concatenated, consecutive duplicates merged, closing point dropped.
fn expected_outline(pieces: &[Piece]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for p in pieces {
        for q in piece_points(p) {
            if out
                .last()
                .is_none_or(|o: &[f64; 2]| (o[0] - q[0]).hypot(o[1] - q[1]) >= 1e-9)
            {
                out.push(q);
            }
        }
    }
    if out.len() > 1 {
        let (a, b) = (out[0], out[out.len() - 1]);
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
            out.pop();
        }
    }
    out
}

/// The I-section of the Revit pattern: flanges 100 wide and 10 thick, web 10 thick, depth 200,
/// root fillets of radius 8 (centres at (+-13, +-82) and the web corners at (+-5, +-82)).
/// Coordinates are in units of `unit` (1 or 1000). Returns the pieces in CCW order.
fn i_section_pieces() -> Vec<Piece> {
    vec![
        Piece::Poly(vec![
            (-50.0, -100.0),
            (50.0, -100.0),
            (50.0, -90.0),
            (13.0, -90.0),
        ]),
        Piece::Fillet {
            c: (13.0, -82.0),
            r: 8.0,
            a1: 180.0,
            a2: 270.0,
            same: false,
        },
        Piece::Poly(vec![(5.0, -82.0), (5.0, 82.0)]),
        Piece::Fillet {
            c: (13.0, 82.0),
            r: 8.0,
            a1: 90.0,
            a2: 180.0,
            same: false,
        },
        Piece::Poly(vec![
            (13.0, 90.0),
            (50.0, 90.0),
            (50.0, 100.0),
            (-50.0, 100.0),
            (-50.0, 90.0),
            (-13.0, 90.0),
        ]),
        Piece::Fillet {
            c: (-13.0, 82.0),
            r: 8.0,
            a1: 0.0,
            a2: 90.0,
            same: false,
        },
        Piece::Poly(vec![(-5.0, 82.0), (-5.0, -82.0)]),
        Piece::Fillet {
            c: (-13.0, -82.0),
            r: 8.0,
            a1: 270.0,
            a2: 360.0,
            same: false,
        },
        Piece::Poly(vec![(-13.0, -90.0), (-50.0, -90.0), (-50.0, -100.0)]),
    ]
}

/// Builds the I-section as STEP. Angles are written in degrees (`radians` false) or radians;
/// coordinates are multiplied by `unit`. Returns the profile id.
fn i_section_model(m: &mut Model, unit: f64, radians: bool) -> EntityId {
    let mut segs: Vec<EntityId> = Vec::new();
    let dir = m.dir2(1.0, 0.0);
    for piece in i_section_pieces() {
        match piece {
            Piece::Poly(v) => {
                let scaled: Vec<(f64, f64)> =
                    v.iter().map(|&(x, y)| (x * unit, y * unit)).collect();
                let p = m.polyline(&scaled);
                segs.push(m.segment(p, true));
            }
            Piece::Fillet { c, r, a1, a2, same } => {
                let pos = {
                    let p = m.pt(c.0 * unit, c.1 * unit);
                    m.add(&format!("IFCAXIS2PLACEMENT2D(#{p},#{dir})"))
                };
                let circ = m.circle(pos, r * unit);
                let (s1, s2) = if radians {
                    (
                        format!("(IFCPARAMETERVALUE({:.15}))", a1.to_radians()),
                        format!("(IFCPARAMETERVALUE({:.15}))", a2.to_radians()),
                    )
                } else {
                    (Model::param(a1), Model::param(a2))
                };
                let t = m.trimmed(circ, &s1, &s2, true, "PARAMETER");
                segs.push(m.segment(t, same));
            }
        }
    }
    let cc = m.composite(&segs);
    m.arbitrary(cc)
}

#[test]
fn revit_i_section_outline_points_and_area() {
    let mut m = Model::new();
    let p = i_section_model(&mut m, 1.0, false);
    let f = m.file();
    let poly = profile_polygon(&f, p, &deg()).expect("I-section outline");
    let want = expected_outline(&i_section_pieces());
    assert_polys(&poly, &want, 1e-9);
    // Hand check: exact I area 2*100*10 + 180*10 + 4*64*(1 - pi/4) = 3854.93. With 4-segment
    // fillets each of the 4 arcs has 4 chord slivers of 32 (pi/8 - sin(pi/8)) = 0.3205, so the
    // outline area is 3854.93 + 4 * 4 * 0.3205 = 3860.06.
    let area = shoelace(&poly);
    close(area, 3860.06, 0.01);
}

#[test]
fn revit_i_section_extrusion_volume_is_area_times_depth() {
    let mut m = Model::new();
    let p = i_section_model(&mut m, 1.0, false);
    let dir = m.dir3(0.0, 0.0, 1.0);
    let ex = m.add(&format!("IFCEXTRUDEDAREASOLID(#{p},$,#{dir},7.0)"));
    let f = m.file();
    let poly = profile_polygon(&f, p, &deg()).expect("outline");
    let mesh = item_mesh(&f, ex, &deg()).expect("extrusion meshes");
    close(mesh.signed_volume(), shoelace(&poly) * 7.0, 1e-6);
    assert!(mesh.signed_volume() > 0.0, "outward oriented");
}

#[test]
fn revit_i_section_radians_and_millimetres_agree() {
    // The same section with the file in millimetres (coordinates as written, so 50 means 50 mm),
    // radian trims (angle_scale 1) and length_scale 0.001 for metres.
    let mut m = Model::new();
    let p = i_section_model(&mut m, 1.0, true);
    let f = m.file();
    let mm = GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    };
    let poly = profile_polygon(&f, p, &mm).expect("outline in metres");
    let want: Vec<[f64; 2]> = expected_outline(&i_section_pieces())
        .iter()
        .map(|q| [q[0] * 0.001, q[1] * 0.001])
        .collect();
    assert_polys(&poly, &want, 1e-9);
}

#[test]
fn composite_joins_and_merges_coincident_end_points() {
    // Polylines (0,0)-(1,0) and (1,0)-(0,1)-(0,0): the shared point (1,0) is kept once, and the
    // repeated closing point is dropped for the profile, leaving the triangle of area 0.5.
    let mut m = Model::new();
    let p = m.polyline(&[(0.0, 0.0), (1.0, 0.0)]);
    let s1 = m.segment(p, true);
    let p2 = m.polyline(&[(1.0, 0.0), (0.0, 1.0), (0.0, 0.0)]);
    let s2 = m.segment(p2, true);
    let cc = m.composite(&[s1, s2]);
    let poly = outline(&mut m, cc, &rad());
    assert_polys(&poly, &[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], 1e-9);
    close(shoelace(&poly), 0.5, 1e-12);
}

#[test]
fn composite_of_trimmed_lines_joins_at_their_points() {
    // Two trimmed lines: (0,0)->(2,0) and (2,0)->(0,2). Joined and closed, area 2.
    let mut m = Model::new();
    let o = m.pt(0.0, 0.0);
    let d = m.dir2(1.0, 0.0);
    let v = m.add(&format!("IFCVECTOR(#{d},2.0)"));
    let l1 = m.add(&format!("IFCLINE(#{o},#{v})"));
    let t1 = m.trimmed(
        l1,
        &Model::param(0.0),
        &Model::param(1.0),
        true,
        "PARAMETER",
    );
    let o2 = m.pt(2.0, 0.0);
    let d2 = m.dir2(-1.0, 1.0);
    let v2 = m.add(&format!("IFCVECTOR(#{d2},2.8284271247461903)"));
    let l2 = m.add(&format!("IFCLINE(#{o2},#{v2})"));
    let p_end = m.pt(0.0, 2.0);
    let t2 = m.trimmed(
        l2,
        &format!("(#{o2})"),
        &format!("(#{p_end})"),
        true,
        "CARTESIAN",
    );
    let s1 = m.segment(t1, true);
    let s2 = m.segment(t2, true);
    let cc = m.composite(&[s1, s2]);
    let poly = outline(&mut m, cc, &rad());
    assert_polys(&poly, &[[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]], 1e-9);
    close(shoelace(&poly), 2.0, 1e-9);
}

#[test]
fn composite_reversal_by_same_sense_false_on_polyline() {
    // (0,0)-(4,0)-(4,2), then the polyline (0,2)-(4,2) written left to right and reversed:
    // it runs (4,2)-(0,2). The outline is the 4 x 2 rectangle, area 8.
    let mut m = Model::new();
    let a = m.polyline(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0)]);
    let b = m.polyline(&[(0.0, 2.0), (4.0, 2.0)]);
    let sa = m.segment(a, true);
    let sb = m.segment(b, false);
    let cc = m.composite(&[sa, sb]);
    let poly = outline(&mut m, cc, &rad());
    assert_polys(
        &poly,
        &[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]],
        1e-9,
    );
    close(shoelace(&poly), 8.0, 1e-12);
}

#[test]
fn nested_composite_of_sixteen_levels_is_accepted() {
    // Sixteen composite levels, the innermost holding a unit square outline (area 1).
    let mut m = Model::new();
    let sq = m.polyline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    let mut inner = m.segment(sq, true);
    for _ in 0..15 {
        let cc = m.composite(&[inner]);
        inner = m.segment(cc, true);
    }
    let top = m.composite(&[inner]);
    let poly = outline(&mut m, top, &rad());
    assert_eq!(poly.len(), 4);
    close(shoelace(&poly), 1.0, 1e-12);
}

#[test]
fn nested_composite_of_seventeen_levels_is_invalid() {
    let mut m = Model::new();
    let sq = m.polyline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    let mut inner = m.segment(sq, true);
    for _ in 0..16 {
        let cc = m.composite(&[inner]);
        inner = m.segment(cc, true);
    }
    let top = m.composite(&[inner]);
    let p = m.arbitrary(top);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn composite_self_cycle_is_invalid_not_a_panic() {
    // Composite 3 contains a segment that refers back to composite 3.
    let mut m = Model::new();
    let placeholder = m.add("IFCCOMPOSITECURVE((),.F.)");
    let seg = m.segment(placeholder, true);
    // Rewrite the placeholder with the real self-reference.
    m.lines
        .retain(|l| !l.starts_with(&format!("#{placeholder}=")));
    m.lines
        .push(format!("#{placeholder}=IFCCOMPOSITECURVE((#{seg}),.F.);"));
    let p = m.arbitrary(placeholder);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn composite_mutual_cycle_is_invalid_not_a_panic() {
    let mut m = Model::new();
    let a = m.add("IFCCOMPOSITECURVE((),.F.)");
    let b = m.add("IFCCOMPOSITECURVE((),.F.)");
    let sa = m.segment(b, true);
    let sb = m.segment(a, true);
    m.lines
        .retain(|l| !l.starts_with(&format!("#{a}=")) && !l.starts_with(&format!("#{b}=")));
    m.lines
        .push(format!("#{a}=IFCCOMPOSITECURVE((#{sa}),.F.);"));
    m.lines
        .push(format!("#{b}=IFCCOMPOSITECURVE((#{sb}),.F.);"));
    let p = m.arbitrary(a);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn composite_fan_out_is_bounded_by_the_budget() {
    // Each level has three segments that all refer to the level below: 3^16 evaluations.
    // The budget stops it with an error instead of running for ever.
    let mut m = Model::new();
    let sq = m.polyline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    let mut below = sq;
    for _ in 0..16 {
        let segs: Vec<EntityId> = (0..3).map(|_| m.segment(below, true)).collect();
        below = m.composite(&segs);
    }
    let p = m.arbitrary(below);
    let f = m.file();
    let r = profile_polygon(&f, p, &rad());
    assert!(matches!(r, Err(GeomError::Invalid(_, _))), "{r:?}");
}

// ---------------------------------------------------------------------------------------------
// Point merging and the closing-point rule.
// ---------------------------------------------------------------------------------------------

#[test]
fn points_closer_than_a_nanometre_are_merged() {
    // (1e-10, 0) is within 1e-9 m of (0, 0): one point. The closing point (0, 1e-10) is
    // within tolerance of the first and is dropped by the profile rule.
    let mut m = Model::new();
    let p = m.polyline(&[
        (0.0, 0.0),
        (1e-10, 0.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1e-10),
    ]);
    let a = m.arbitrary(p);
    let f = m.file();
    let poly = profile_polygon(&f, a, &rad()).expect("triangle");
    assert_polys(&poly, &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 1e-9);
    close(shoelace(&poly), 0.5, 1e-12);
}

#[test]
fn points_just_over_a_nanometre_are_kept() {
    // 1e-8 m apart stays two points: the outline has four points.
    let mut m = Model::new();
    let p = m.polyline(&[(0.0, 0.0), (1e-8, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    let a = m.arbitrary(p);
    let f = m.file();
    assert_eq!(profile_polygon(&f, a, &rad()).expect("outline").len(), 4);
}

#[test]
fn closing_point_within_tolerance_is_dropped_for_profiles() {
    // A square whose last point is 1e-10 m from the first.
    let mut m = Model::new();
    let p = m.polyline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1e-10, 0.0)]);
    let a = m.arbitrary(p);
    let f = m.file();
    let poly = profile_polygon(&f, a, &rad()).expect("square");
    assert_eq!(poly.len(), 4);
    close(shoelace(&poly), 1.0, 1e-12);
}

// ---------------------------------------------------------------------------------------------
// Profiles with voids, derived sweeps and extrusions.
// ---------------------------------------------------------------------------------------------

#[test]
fn circle_outer_curve_works_in_profiles_with_voids() {
    // Outer circle r = 1 (16 sides), a void ignored.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let v = m.polyline(&[(0.1, 0.1), (0.2, 0.1), (0.2, 0.2)]);
    let p = m.add(&format!(
        "IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{c},(#{v}))"
    ));
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("outline");
    assert_eq!(poly.len(), 16);
    close(shoelace(&poly), 8.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn ellipse_profile_extrusion_volume_is_area_times_depth() {
    // Ellipse a = 3, b = 1 extruded by 2: volume = 24 sin(pi/8) * 2.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let e = m.add(&format!("IFCELLIPSE(#{pos},3.0,1.0)"));
    let p = m.arbitrary(e);
    let dir = m.dir3(0.0, 0.0, 1.0);
    let ex = m.add(&format!("IFCEXTRUDEDAREASOLID(#{p},$,#{dir},2.0)"));
    let f = m.file();
    let mesh = item_mesh(&f, ex, &rad()).expect("extrusion");
    close(mesh.volume(), 48.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn swept_full_circle_directrix_includes_the_closing_segment() {
    // Directrix: circle R = 5 with 16 sides, disk radius 0.5 with 16 sides. Each of the 16
    // segments (chord 2 R sin(pi/16)) is a prism of area A = 8 * 0.25 * sin(pi/8). Total
    // volume = 16 * A * chord. Without the closing segment it would be 15 prisms.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 5.0);
    let s = m.add(&format!("IFCSWEPTDISKSOLID(#{c},0.5,$,$,$)"));
    let f = m.file();
    let mesh = item_mesh(&f, s, &rad()).expect("swept circle");
    let area = 8.0 * 0.25 * (PI / 8.0).sin();
    let chord = 2.0 * 5.0 * (PI / 16.0).sin();
    close(mesh.signed_volume(), 16.0 * area * chord, 1e-9);
}

#[test]
fn swept_trimmed_3d_arc_directrix_uses_its_samples() {
    // A half circle (0 -> 180 degrees) in the xz plane, radius 5, 16 sides: 8 segments of
    // chord 2 * 5 * sin(pi/16). Disk radius 0.5 with 16 sides. No closing segment.
    let mut m = Model::new();
    let origin = m.pt3(0.0, 0.0, 0.0);
    let zdir = m.dir3(0.0, 0.0, 1.0);
    let xdir = m.dir3(1.0, 0.0, 0.0);
    let pos_xz = m.add(&format!("IFCAXIS2PLACEMENT3D(#{origin},#{zdir},#{xdir})"));
    let c = m.circle(pos_xz, 5.0);
    let t = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(180.0),
        true,
        "PARAMETER",
    );
    let s = m.add(&format!("IFCSWEPTDISKSOLID(#{t},0.5,$,$,$)"));
    let f = m.file();
    let mesh = item_mesh(&f, s, &deg()).expect("swept arc");
    let area = 8.0 * 0.25 * (PI / 8.0).sin();
    let chord = 2.0 * 5.0 * (PI / 16.0).sin();
    close(mesh.signed_volume(), 8.0 * area * chord, 1e-9);
}

#[test]
fn product_with_composite_profile_meshes_in_world_space() {
    // A product whose body is the unit square composite extruded by 1, placed at the origin.
    let mut m = Model::new();
    let sq = m.polyline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    let s = m.segment(sq, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let dir = m.dir3(0.0, 0.0, 1.0);
    let ex = m.add(&format!("IFCEXTRUDEDAREASOLID(#{p},$,#{dir},1.0)"));
    let shape = m.add(&format!(
        "IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{ex}))"
    ));
    let pds = m.add(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))"));
    let wall = m.add(&format!(
        "IFCWALL('0000000000000000000000',$,$,$,$,$,#{pds},$)"
    ));
    let f = m.file();
    let mesh: Mesh = product_mesh(&f, wall, &rad())
        .expect("product")
        .expect("has a body");
    close(mesh.signed_volume(), 1.0, 1e-12);
}

// ---------------------------------------------------------------------------------------------
// Missing, Unsupported and Invalid.
// ---------------------------------------------------------------------------------------------

#[test]
fn composite_with_untrimmed_line_parent_is_unsupported_by_type_name() {
    let mut m = Model::new();
    let o = m.pt(0.0, 0.0);
    let d = m.dir2(1.0, 0.0);
    let v = m.add(&format!("IFCVECTOR(#{d},1.0)"));
    let l = m.add(&format!("IFCLINE(#{o},#{v})"));
    let s = m.segment(l, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let r = profile_polygon(&f, p, &rad());
    assert_eq!(unsupported(r), ("IFCLINE".to_string(), l));
}

#[test]
fn full_circle_as_composite_segment_gives_its_samples() {
    // v0.3: a whole circle is a valid ParentCurve; its circle_segments points are concatenated.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let s = m.segment(c, true);
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    let poly = profile_polygon(&f, p, &rad()).expect("composite of one circle");
    assert_eq!(poly.len(), 16);
    assert_pt(poly[0], [1.0, 0.0], TOL);
    close(shoelace(&poly), 8.0 * (PI / 8.0).sin(), 1e-9);
}

#[test]
fn trimmed_curve_over_polyline_is_unsupported_by_type_name() {
    let mut m = Model::new();
    let pl = m.polyline(&[(0.0, 0.0), (1.0, 0.0)]);
    let t = m.trimmed(
        pl,
        &Model::param(0.0),
        &Model::param(1.0),
        true,
        "PARAMETER",
    );
    let p = m.arbitrary(t);
    let f = m.file();
    assert_eq!(
        unsupported(profile_polygon(&f, p, &rad())),
        ("IFCPOLYLINE".to_string(), pl)
    );
}

#[test]
fn trimmed_curve_without_basis_reference_is_unsupported() {
    // Reserved suites use IFCTRIMMEDCURVE($,...) as an unsupported curve: keep that.
    let mut m = Model::new();
    let t = m.add("IFCTRIMMEDCURVE($,$,$,$,$,$)");
    let p = m.arbitrary(t);
    let f = m.file();
    assert_eq!(
        unsupported(profile_polygon(&f, p, &rad())),
        ("IFCTRIMMEDCURVE".to_string(), t)
    );
}

#[test]
fn unknown_outer_curve_reports_its_type_name() {
    let mut m = Model::new();
    let b = m.add("IFCBSPLINECURVE(1,(#1),.UNSPECIFIED.,.F.,.F.)");
    let p = m.arbitrary(b);
    let f = m.file();
    assert_eq!(
        unsupported(profile_polygon(&f, p, &rad())),
        ("IFCBSPLINECURVE".to_string(), b)
    );
}

#[test]
fn missing_composite_parent_is_missing() {
    let mut m = Model::new();
    let s = m.add("IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#999)");
    let cc = m.composite(&[s]);
    let p = m.arbitrary(cc);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Missing(999))
    ));
}

#[test]
fn missing_trimmed_basis_is_missing() {
    let mut m = Model::new();
    let t = m.add(
        "IFCTRIMMEDCURVE(#777,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(1.)),.T.,.PARAMETER.)",
    );
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Missing(777))
    ));
}

#[test]
fn missing_circle_position_is_missing() {
    let mut m = Model::new();
    let c = m.add("IFCCIRCLE(#555,1.0)");
    let p = m.arbitrary(c);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Missing(555))
    ));
}

#[test]
fn zero_or_negative_radius_is_invalid() {
    for r in [0.0, -2.0] {
        let mut m = Model::new();
        let pos = m.pos2(0.0, 0.0);
        let c = m.circle(pos, r);
        let p = m.arbitrary(c);
        let f = m.file();
        assert!(
            matches!(
                profile_polygon(&f, p, &rad()),
                Err(GeomError::Invalid(_, _))
            ),
            "radius {r}"
        );
    }
}

#[test]
fn non_boolean_sense_agreement_is_invalid() {
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.add(&format!(
        "IFCTRIMMEDCURVE(#{c},(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(1.)),$,.PARAMETER.)"
    ));
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn trim_with_no_value_is_invalid() {
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(c, "()", &Model::param(1.0), true, "PARAMETER");
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn non_finite_trim_parameter_is_invalid() {
    // 1.E400 reads as infinity.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(
        c,
        "(IFCPARAMETERVALUE(1.E400))",
        &Model::param(1.0),
        true,
        "PARAMETER",
    );
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn non_finite_angle_scale_is_invalid() {
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let t = m.trimmed(
        c,
        &Model::param(0.0),
        &Model::param(90.0),
        true,
        "PARAMETER",
    );
    let p = m.arbitrary(t);
    let f = m.file();
    let o = GeomOptions {
        angle_scale: f64::NAN,
        ..GeomOptions::default()
    };
    assert!(matches!(
        profile_polygon(&f, p, &o),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn non_finite_circle_radius_is_invalid() {
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.add(&format!("IFCCIRCLE(#{pos},1.E400)"));
    let p = m.arbitrary(c);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn zero_direction_on_line_is_invalid() {
    let mut m = Model::new();
    let o = m.pt(0.0, 0.0);
    let d = m.dir2(0.0, 0.0);
    let v = m.add(&format!("IFCVECTOR(#{d},1.0)"));
    let l = m.add(&format!("IFCLINE(#{o},#{v})"));
    let t = m.trimmed(l, &Model::param(0.0), &Model::param(1.0), true, "PARAMETER");
    let p = m.arbitrary(t);
    let f = m.file();
    assert!(matches!(
        profile_polygon(&f, p, &rad()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn malformed_inputs_never_panic() {
    // A sweep of odd shapes: none may panic; each returns a value or an error.
    let mut m = Model::new();
    let pos = m.pos2(0.0, 0.0);
    let c = m.circle(pos, 1.0);
    let odd = [
        m.trimmed(
            c,
            "(IFCPARAMETERVALUE(1.E300))",
            "(IFCPARAMETERVALUE(-1.E300))",
            true,
            "PARAMETER",
        ),
        m.trimmed(
            c,
            "(IFCPARAMETERVALUE(0.))",
            "(IFCPARAMETERVALUE(0.))",
            false,
            "CARTESIAN",
        ),
        m.trimmed(
            c,
            "(IFCPARAMETERVALUE(0.),IFCPARAMETERVALUE(1.))",
            "(IFCPARAMETERVALUE(2.))",
            true,
            "PARAMETER",
        ),
    ];
    let mut ids = Vec::new();
    for t in odd {
        ids.push(m.arbitrary(t));
    }
    let f = m.file();
    for p in ids {
        let _ = profile_polygon(&f, p, &deg());
    }
}
