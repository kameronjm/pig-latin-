//! Acceptance suite B for the v0.3 curve rules of plumb-geom (v03-tester-B).
//!
//! Black-box: public API only (`profile_polygon`, `item_mesh`, `GeomOptions`, `GeomError`, `Mesh`)
//! plus `plumb_step::StepFile::parse`. Every expected value is derived by hand from
//! docs/ARCHITECTURE.md, "## plumb-geom" (Scaling, Representation items, "Curves (v0.3)").
//!
//! Derivations used throughout:
//! - a regular n-gon with circumradius r has area n/2 r^2 sin(2 pi / n);
//! - a fan of m chords over a sweep d (radians) around the centre has area m/2 r^2 sin(d/m),
//!   with m = max(2, ceil(circle_segments * |d| / 2 pi)) as the contract fixes;
//! - a closed sector profile is the arc points plus the centre, so its fan has m triangles.
//!
//! Tolerance: 1e-9 scaled by max(1, |want|) for exact geometry. Sweep volumes use 1e-6 relative.

use std::f64::consts::PI;

use plumb_geom::{item_mesh, profile_polygon, GeomError, GeomOptions, Mesh};
use plumb_step::StepFile;

/// Metres per degree, the value the contract uses in its degree example.
const DEG: f64 = 0.0174532925199433;

// ---------------------------------------------------------------- model building

fn model(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('acceptance'),'2;1');\n\
         FILE_NAME('spec_curves_b.ifc','',(''),(''),'','','');\n\
         FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test model must parse")
}

fn num(x: f64) -> String {
    format!("{x:?}")
}

fn tf(b: bool) -> &'static str {
    if b {
        "T"
    } else {
        "F"
    }
}

/// Trim list holding a parameter value.
fn par(v: f64) -> String {
    format!("(IFCPARAMETERVALUE({}))", num(v))
}

/// Trim list holding a cartesian point reference.
fn at(id: u64) -> String {
    format!("(#{id})")
}

/// Builds DATA lines with sequential ids; every method returns the new entity id.
struct Doc {
    lines: Vec<String>,
    n: u64,
}

impl Doc {
    fn new() -> Doc {
        Doc {
            lines: Vec::new(),
            n: 0,
        }
    }

    fn add(&mut self, body: &str) -> u64 {
        self.n += 1;
        self.lines.push(format!("#{}={};", self.n, body));
        self.n
    }

    fn file(&self) -> StepFile {
        model(&self.lines.join("\n"))
    }

    fn pt(&mut self, x: f64, y: f64) -> u64 {
        self.add(&format!("IFCCARTESIANPOINT(({},{}))", num(x), num(y)))
    }

    fn pt3(&mut self, x: f64, y: f64, z: f64) -> u64 {
        self.add(&format!(
            "IFCCARTESIANPOINT(({},{},{}))",
            num(x),
            num(y),
            num(z)
        ))
    }

    fn dir(&mut self, x: f64, y: f64) -> u64 {
        self.add(&format!("IFCDIRECTION(({},{}))", num(x), num(y)))
    }

    fn dir3(&mut self, x: f64, y: f64, z: f64) -> u64 {
        self.add(&format!("IFCDIRECTION(({},{},{}))", num(x), num(y), num(z)))
    }

    /// IFCAXIS2PLACEMENT2D at (cx, cy) with an optional reference direction.
    fn place2(&mut self, cx: f64, cy: f64, ref_dir: Option<(f64, f64)>) -> u64 {
        let p = self.pt(cx, cy);
        let r = match ref_dir {
            Some((x, y)) => format!("#{}", self.dir(x, y)),
            None => "$".to_string(),
        };
        self.add(&format!("IFCAXIS2PLACEMENT2D(#{p},{r})"))
    }

    /// IFCAXIS2PLACEMENT3D at (cx, cy, cz) with the default axes.
    fn place3(&mut self, cx: f64, cy: f64, cz: f64) -> u64 {
        let p = self.pt3(cx, cy, cz);
        self.add(&format!("IFCAXIS2PLACEMENT3D(#{p},$,$)"))
    }

    fn poly2(&mut self, pts: &[(f64, f64)]) -> u64 {
        let mut ids = Vec::new();
        for &(x, y) in pts {
            ids.push(format!("#{}", self.pt(x, y)));
        }
        self.add(&format!("IFCPOLYLINE(({}))", ids.join(",")))
    }

    fn poly3(&mut self, pts: &[(f64, f64, f64)]) -> u64 {
        let mut ids = Vec::new();
        for &(x, y, z) in pts {
            ids.push(format!("#{}", self.pt3(x, y, z)));
        }
        self.add(&format!("IFCPOLYLINE(({}))", ids.join(",")))
    }

    fn seg(&mut self, same: bool, parent: u64) -> u64 {
        self.add(&format!(
            "IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.{}.,#{parent})",
            tf(same)
        ))
    }

    fn composite(&mut self, segs: &[u64]) -> u64 {
        let ids: Vec<String> = segs.iter().map(|s| format!("#{s}")).collect();
        self.add(&format!("IFCCOMPOSITECURVE(({}),.F.)", ids.join(",")))
    }

    fn circle(&mut self, pos: u64, r: f64) -> u64 {
        self.add(&format!("IFCCIRCLE(#{pos},{})", num(r)))
    }

    fn ellipse(&mut self, pos: u64, a: f64, b: f64) -> u64 {
        self.add(&format!("IFCELLIPSE(#{pos},{},{})", num(a), num(b)))
    }

    /// Trimmed curve; `t1`/`t2` are trim lists built by `par` or `at`.
    fn trimmed(&mut self, basis: u64, t1: &str, t2: &str, sense: bool, master: &str) -> u64 {
        self.add(&format!(
            "IFCTRIMMEDCURVE(#{basis},{t1},{t2},.{}.,.{master}.)",
            tf(sense)
        ))
    }

    /// Infinite 3D line through `p` with direction `d` (magnitude `mag`).
    fn line(&mut self, p: (f64, f64, f64), d: (f64, f64, f64), mag: f64) -> u64 {
        let pt = self.pt3(p.0, p.1, p.2);
        let dd = self.dir3(d.0, d.1, d.2);
        let v = self.add(&format!("IFCVECTOR(#{dd},{})", num(mag)));
        self.add(&format!("IFCLINE(#{pt},#{v})"))
    }

    fn profile(&mut self, curve: u64) -> u64 {
        self.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve})"))
    }

    fn sweep(&mut self, directrix: u64, radius: f64) -> u64 {
        self.add(&format!(
            "IFCSWEPTDISKSOLID(#{directrix},{},$,$,$)",
            num(radius)
        ))
    }
}

/// Closed sector profile: the arc from `s` to `e`, then `e` -> centre `c` -> `s`.
fn sector(d: &mut Doc, arc: u64, c: (f64, f64), s: (f64, f64), e: (f64, f64)) -> u64 {
    let pl = d.poly2(&[e, c, s]);
    let a = d.seg(true, arc);
    let b = d.seg(true, pl);
    let comp = d.composite(&[a, b]);
    d.profile(comp)
}

// ---------------------------------------------------------------- options and assertions

fn deg() -> GeomOptions {
    GeomOptions {
        angle_scale: DEG,
        ..GeomOptions::default()
    }
}

fn segs(n: u32) -> GeomOptions {
    GeomOptions {
        circle_segments: n,
        ..GeomOptions::default()
    }
}

fn ring(file: &StepFile, profile: u64, opts: &GeomOptions) -> Vec<[f64; 2]> {
    profile_polygon(file, profile, opts).expect("profile must build")
}

/// Shoelace area; positive for counter-clockwise polygons.
fn shoelace(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        s += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * s
}

fn close(got: f64, want: f64) {
    let tol = 1e-9 * want.abs().max(1.0);
    assert!((got - want).abs() <= tol, "got {got}, want {want}");
}

fn close_rel(got: f64, want: f64) {
    let tol = 1e-6 * want.abs().max(1e-12);
    assert!((got - want).abs() <= tol, "got {got}, want {want}");
}

fn has(p: &[[f64; 2]], x: f64, y: f64) -> bool {
    p.iter()
        .any(|q| (q[0] - x).abs() <= 1e-9 && (q[1] - y).abs() <= 1e-9)
}

fn assert_has(p: &[[f64; 2]], x: f64, y: f64) {
    assert!(has(p, x, y), "polygon lacks ({x}, {y}): {p:?}");
}

fn assert_lacks(p: &[[f64; 2]], x: f64, y: f64) {
    assert!(!has(p, x, y), "polygon unexpectedly has ({x}, {y}): {p:?}");
}

/// Area of a sector fan: m chords over sweep `sweep` (radians, magnitude) on radius r.
fn sector_area(r: f64, sweep: f64, m: u32) -> f64 {
    let mf = m as f64;
    mf / 2.0 * r * r * (sweep / mf).sin()
}

/// Area of a regular n-gon with circumradius r (the contract's circle sampling).
fn polygon_area(n: u32, r: f64) -> f64 {
    let nf = n as f64;
    nf / 2.0 * r * r * (2.0 * PI / nf).sin()
}

/// Volume of a swept disk made of prisms: each prism has the n-gon cross section.
fn prism_area(n: u32, r: f64) -> f64 {
    polygon_area(n, r)
}

fn err_of<T: std::fmt::Debug>(r: Result<T, GeomError>) -> GeomError {
    match r {
        Err(e) => e,
        Ok(v) => panic!("expected an error, got Ok({v:?})"),
    }
}

fn mesh_of(file: &StepFile, item: u64, opts: &GeomOptions) -> Mesh {
    item_mesh(file, item, opts).expect("item must mesh")
}

// ---------------------------------------------------------------- shared shapes

/// Worked example of the contract: radius 16.5 centred at (122.1, 21.45).
const CX: f64 = 122.1;
const CY: f64 = 21.45;
const R: f64 = 16.5;

/// Circle arc of the worked example with the given trims and sense (its Position is at the centre).
fn worked_arc(d: &mut Doc, t1: &str, t2: &str, sense: bool, master: &str) -> u64 {
    let pos = d.place2(CX, CY, None);
    let circ = d.circle(pos, R);
    d.trimmed(circ, t1, t2, sense, master)
}

/// Parametric line segment: basis line through `p` with direction `dir`, trims as parameters.
fn param_line(
    d: &mut Doc,
    p: (f64, f64, f64),
    dir: (f64, f64, f64),
    mag: f64,
    t1: f64,
    t2: f64,
) -> u64 {
    let l = d.line(p, dir, mag);
    d.trimmed(l, &par(t1), &par(t2), true, "PARAMETER")
}

/// Line segment from `a` to `b` (both in the xy plane) whose trims are the points themselves.
fn point_line(d: &mut Doc, a: (f64, f64), b: (f64, f64)) -> u64 {
    let basis = d.line((a.0, a.1, 0.0), (1.0, 0.0, 0.0), 1.0);
    let pa = d.pt3(a.0, a.1, 0.0);
    let pb = d.pt3(b.0, b.1, 0.0);
    d.trimmed(basis, &at(pa), &at(pb), true, "CARTESIAN")
}

/// Rectangle 3 x 2 whose four sides are trimmed lines given by parameters.
fn rect_by_params(d: &mut Doc) -> u64 {
    let s1 = param_line(d, (0.0, 0.0, 0.0), (1.0, 0.0, 0.0), 3.0, 0.0, 1.0);
    let s2 = param_line(d, (3.0, 0.0, 0.0), (0.0, 1.0, 0.0), 2.0, 0.0, 1.0);
    let s3 = param_line(d, (3.0, 2.0, 0.0), (-1.0, 0.0, 0.0), 3.0, 0.0, 1.0);
    let s4 = param_line(d, (0.0, 2.0, 0.0), (0.0, -1.0, 0.0), 2.0, 0.0, 1.0);
    let segs_ = [s1, s2, s3, s4].map(|s| d.seg(true, s));
    let c = d.composite(&segs_);
    d.profile(c)
}

/// Revit-style I section (mm-like numbers, metres when length_scale is 1.0).
/// Flanges 100 x 15, web 10 thick, depth 200, four concave fillets of radius 10 at the junctions.
fn i_arc(d: &mut Doc, cx: f64, cy: f64, t1: f64, t2: f64) -> u64 {
    let pos = d.place2(cx, cy, None);
    let c = d.circle(pos, 10.0);
    d.trimmed(c, &par(t1), &par(t2), false, "PARAMETER")
}

fn i_profile(d: &mut Doc) -> u64 {
    let mut parts = Vec::new();
    let pl = d.poly2(&[
        (-50.0, -100.0),
        (50.0, -100.0),
        (50.0, -85.0),
        (15.0, -85.0),
    ]);
    parts.push(d.seg(true, pl));
    let a = i_arc(d, 15.0, -75.0, 270.0, 180.0);
    parts.push(d.seg(true, a));
    let pl = d.poly2(&[(5.0, -75.0), (5.0, 75.0)]);
    parts.push(d.seg(true, pl));
    let a = i_arc(d, 15.0, 75.0, 180.0, 90.0);
    parts.push(d.seg(true, a));
    let pl = d.poly2(&[
        (15.0, 85.0),
        (50.0, 85.0),
        (50.0, 100.0),
        (-50.0, 100.0),
        (-50.0, 85.0),
        (-15.0, 85.0),
    ]);
    parts.push(d.seg(true, pl));
    let a = i_arc(d, -15.0, 75.0, 90.0, 0.0);
    parts.push(d.seg(true, a));
    let pl = d.poly2(&[(-5.0, 75.0), (-5.0, -75.0)]);
    parts.push(d.seg(true, pl));
    let a = i_arc(d, -15.0, -75.0, 0.0, 270.0);
    parts.push(d.seg(true, a));
    let pl = d.poly2(&[(-15.0, -85.0), (-50.0, -85.0), (-50.0, -100.0)]);
    parts.push(d.seg(true, pl));
    let c = d.composite(&parts);
    d.profile(c)
}

/// Area of the I section with arcs sampled as 4-chord fans (m = 4 for a quarter turn).
/// Sharp I area 2*100*15 + 170*10 = 4700. Each fillet adds r^2 - 2 r^2 sin(pi/8) (square minus
/// the chord fan from its centre, which sits at the square's corner), so
/// total = 4700 + 4 * 100 * (1 - 2 sin(pi/8)) = 5100 - 800 sin(pi/8).
fn i_expected_area() -> f64 {
    5100.0 - 800.0 * (PI / 8.0).sin()
}

// ================================================================= full conics

/// A full circle profile yields exactly circle_segments points (contract fixes the full-conic count).
#[test]
fn full_circle_profile_has_circle_segments_points() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let c = d.circle(pos, 2.0);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert_eq!(poly.len(), 16);
}

/// Area of an inscribed regular n-gon, for several segment counts including a triangle.
#[test]
fn full_circle_area_is_regular_polygon_area() {
    for n in [3u32, 5, 7, 16, 32] {
        let mut d = Doc::new();
        let pos = d.place2(0.0, 0.0, None);
        let c = d.circle(pos, 2.0);
        let p = d.profile(c);
        let poly = ring(&d.file(), p, &segs(n));
        assert_eq!(poly.len(), n as usize, "n = {n}");
        close(shoelace(&poly), polygon_area(n, 2.0));
    }
}

/// Counter-clockwise output orientation for a full circle profile.
#[test]
fn full_circle_profile_is_counter_clockwise() {
    let mut d = Doc::new();
    let pos = d.place2(3.0, -2.0, None);
    let c = d.circle(pos, 4.0);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert!(shoelace(&poly) > 0.0, "area {}", shoelace(&poly));
}

/// Every vertex of a full circle lies on the circle; the +x point is among them.
#[test]
fn full_circle_vertices_lie_on_circle_with_point_on_positive_x() {
    let (cx, cy, r) = (10.0, -4.0, 2.0);
    let mut d = Doc::new();
    let pos = d.place2(cx, cy, None);
    let c = d.circle(pos, r);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    for q in &poly {
        let dist = ((q[0] - cx).powi(2) + (q[1] - cy).powi(2)).sqrt();
        close(dist, r);
    }
    assert_has(&poly, cx + r, cy);
}

/// A rotated Position (reference direction +y) turns the sampling but not the area.
#[test]
fn full_circle_with_rotated_position_keeps_area_and_moves_first_point() {
    let (cx, cy, r) = (10.0, -4.0, 2.0);
    let mut d = Doc::new();
    let pos = d.place2(cx, cy, Some((0.0, 1.0)));
    let c = d.circle(pos, r);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), polygon_area(16, r));
    // The Position's x axis is +y, so the sample at t = 0 is (cx, cy + r).
    assert_has(&poly, cx, cy + r);
}

/// Full ellipse: area n/2 a b sin(2 pi/n) with a = 3, b = 1.5; samples on both axes.
#[test]
fn full_ellipse_area_and_axis_points() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let e = d.ellipse(pos, 3.0, 1.5);
    let p = d.profile(e);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert_eq!(poly.len(), 16);
    // 8 * 3 * 1.5 * sin(pi/8)
    close(shoelace(&poly), 8.0 * 3.0 * 1.5 * (2.0 * PI / 16.0).sin());
    assert_has(&poly, 3.0, 0.0);
    assert_has(&poly, 0.0, 1.5);
}

/// An ellipse with equal semi axes samples exactly like the circle of that radius.
#[test]
fn ellipse_with_equal_axes_matches_circle_area() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let e = d.ellipse(pos, 2.0, 2.0);
    let p = d.profile(e);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), polygon_area(16, 2.0));
}

/// Translation of the Position shifts every sample but not the area.
#[test]
fn full_ellipse_translated_keeps_area() {
    let mut d = Doc::new();
    let pos = d.place2(10.0, -4.0, None);
    let e = d.ellipse(pos, 3.0, 1.5);
    let p = d.profile(e);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), 8.0 * 3.0 * 1.5 * (2.0 * PI / 16.0).sin());
    assert_has(&poly, 13.0, -4.0);
}

/// Profile lengths and curve radii are multiplied by length_scale (mm to metres here).
#[test]
fn full_circle_profile_scales_with_length_unit() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let c = d.circle(pos, 2000.0);
    let p = d.profile(c);
    let opts = GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    };
    let poly = ring(&d.file(), p, &opts);
    close(shoelace(&poly), polygon_area(16, 2.0));
}

// ================================================================= trimmed circles, degrees

/// Contract worked example: first point (122.1, 4.95), last point (138.6, 21.45).
#[test]
fn worked_example_arc_has_contract_end_points() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    assert_has(&poly, 122.1, 4.95);
    assert_has(&poly, 138.6, 21.45);
}

/// Worked example sampled with 4 segments: sector fan area 2 r^2 sin(pi/8).
#[test]
fn worked_example_arc_has_four_segments() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
}

/// The arc contributes m + 1 = 5 points; the sector adds the centre: 6 in total.
#[test]
fn worked_example_sector_has_six_points() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    assert_eq!(poly.len(), 6);
    assert_has(&poly, CX, CY);
}

/// The sector profile is counter-clockwise after normalisation.
#[test]
fn worked_example_sector_is_counter_clockwise() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    assert!(shoelace(&poly) > 0.0);
}

/// SenseAgreement .F. from 270 to 0 is a clockwise 270 degree sweep: 12 chords of 22.5 degrees.
/// The sweep passes through 180 degrees (the left side), so (105.6, 21.45) is sampled.
#[test]
fn clockwise_sense_sweeps_three_quarters() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), false, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, 3.0 * PI / 2.0, 12));
    assert_has(&poly, CX - R, CY);
    assert_has(&poly, CX, CY - R);
    assert_has(&poly, CX + R, CY);
}

/// Radians with angle_scale 1.0: trims 4.0 and 0.5 with SenseAgreement .T. sweep 2 pi - 3.5,
/// which is 8 chords (16 * 2.7832 / 2 pi = 7.09, rounded up).
#[test]
fn radian_parameters_with_unit_angle_scale() {
    let (cx, cy, r) = (1.0, 2.0, 5.0);
    let mut d = Doc::new();
    let pos = d.place2(cx, cy, None);
    let circ = d.circle(pos, r);
    let arc = d.trimmed(circ, &par(4.0), &par(0.5), true, "PARAMETER");
    let start = (cx + r * 4.0_f64.cos(), cy + r * 4.0_f64.sin());
    let end = (cx + r * 0.5_f64.cos(), cy + r * 0.5_f64.sin());
    let p = sector(&mut d, arc, (cx, cy), start, end);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    let sweep = 0.5 - 4.0 + 2.0 * PI;
    close(shoelace(&poly), sector_area(r, sweep, 8));
    assert_has(&poly, start.0, start.1);
    assert_has(&poly, end.0, end.1);
}

/// circle_segments 10 over a quarter turn: m = ceil(2.5) = 3, area 3/2 r^2 sin(pi/6) = 0.75 r^2.
#[test]
fn trimmed_arc_sample_count_follows_circle_segments() {
    let (r, opts) = (
        4.0,
        GeomOptions {
            circle_segments: 10,
            angle_scale: DEG,
            ..GeomOptions::default()
        },
    );
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let circ = d.circle(pos, r);
    let arc = d.trimmed(circ, &par(0.0), &par(90.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (0.0, 0.0), (r, 0.0), (0.0, r));
    let poly = ring(&d.file(), p, &opts);
    close(shoelace(&poly), 0.75 * r * r);
    assert_eq!(poly.len(), 5); // m = 3 gives m + 1 = 4 arc points, plus the centre
}

/// Parameters are multiplied by angle_scale: with angle_scale 1.0 the degree values are radians,
/// so the sweep is (0 - 270) wrapped into (0, 2 pi], and the sample count follows the rules.
#[test]
fn degree_trims_read_as_radians_without_angle_scale() {
    let tau = 2.0 * PI;
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let p = sector(
        &mut d,
        arc,
        (CX, CY),
        (CX + R * 270.0_f64.cos(), CY + R * 270.0_f64.sin()),
        (CX + R, CY),
    );
    let poly = ring(&d.file(), p, &GeomOptions::default());
    let mut sweep = 0.0 - 270.0;
    while sweep <= 0.0 {
        sweep += tau;
    }
    while sweep > tau {
        sweep -= tau;
    }
    let m = ((16.0 * sweep / tau).ceil() as u32).max(2);
    close(shoelace(&poly), sector_area(R, sweep, m));
}

// ================================================================= master representation

/// Parameters 0 and 90 with points at 270 and 0, MasterRepresentation .PARAMETER.: the arc
/// follows the parameters, so the points are never sampled.
#[test]
fn master_parameter_prefers_parameters_over_points() {
    let mut d = Doc::new();
    let p1 = d.pt(CX, CY - R);
    let p2 = d.pt(CX + R, CY);
    let pos = d.place2(CX, CY, None);
    let circ = d.circle(pos, R);
    let t1 = format!("(#{p1},IFCPARAMETERVALUE(0.0))");
    let t2 = format!("(#{p2},IFCPARAMETERVALUE(90.0))");
    let arc = d.trimmed(circ, &t1, &t2, true, "PARAMETER");
    let start = (CX + R, CY);
    let end = (CX, CY + R);
    let p = sector(&mut d, arc, (CX, CY), start, end);
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
    assert_has(&poly, end.0, end.1);
    assert_lacks(&poly, CX, CY - R);
}

/// Same trims with MasterRepresentation .CARTESIAN.: the points win, so the arc is 270 to 0.
#[test]
fn master_cartesian_prefers_points_over_parameters() {
    let mut d = Doc::new();
    let p1 = d.pt(CX, CY - R);
    let p2 = d.pt(CX + R, CY);
    let pos = d.place2(CX, CY, None);
    let circ = d.circle(pos, R);
    let t1 = format!("(#{p1},IFCPARAMETERVALUE(0.0))");
    let t2 = format!("(#{p2},IFCPARAMETERVALUE(90.0))");
    let arc = d.trimmed(circ, &t1, &t2, true, "CARTESIAN");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
    assert_has(&poly, CX, CY - R);
    assert_lacks(&poly, CX, CY + R);
}

/// MasterRepresentation .CARTESIAN. but only parameters present: the parameters are used.
#[test]
fn cartesian_master_without_points_uses_parameters() {
    let mut d = Doc::new();
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "CARTESIAN");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
    assert_has(&poly, CX, CY - R);
}

/// PARAMETER master but only points present: the points are used (parent-frame coordinates on the circle).
#[test]
fn parameter_master_without_parameters_uses_points() {
    let mut d = Doc::new();
    let p1 = d.pt(CX, CY - R);
    let p2 = d.pt(CX + R, CY);
    let pos = d.place2(CX, CY, None);
    let circ = d.circle(pos, R);
    let arc = d.trimmed(circ, &at(p1), &at(p2), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let poly = ring(&d.file(), p, &deg());
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
    assert_has(&poly, CX, CY - R);
    assert_has(&poly, CX + R, CY);
}

/// A trim with only a point and a trim with only a parameter: no usable pair -> Invalid.
#[test]
fn mixed_trims_without_a_usable_pair_are_invalid() {
    let mut d = Doc::new();
    let p1 = d.pt(CX, CY - R);
    let pos = d.place2(CX, CY, None);
    let circ = d.circle(pos, R);
    let arc = d.trimmed(circ, &at(p1), &par(0.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (CX, CY), (CX, CY - R), (CX + R, CY));
    let err = err_of(profile_polygon(&d.file(), p, &deg()));
    assert!(matches!(err, GeomError::Invalid(_, _)), "got {err:?}");
}

// ================================================================= trimmed ellipse

/// Ellipse a = 3, b = 1.5 with point trims (3, 0) and (0, 1.5): a quarter, 4 chords.
/// The fan area is m/2 a b sin(d/m) = 2 * 4.5 * sin(pi/8).
#[test]
fn trimmed_ellipse_by_points() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let ell = d.ellipse(pos, 3.0, 1.5);
    let p1 = d.pt(3.0, 0.0);
    let p2 = d.pt(0.0, 1.5);
    let arc = d.trimmed(ell, &at(p1), &at(p2), true, "CARTESIAN");
    let p = sector(&mut d, arc, (0.0, 0.0), (3.0, 0.0), (0.0, 1.5));
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), 2.0 * 4.5 * (PI / 8.0).sin());
}

// ================================================================= trimmed lines

/// Rectangle 3 x 2 from four trimmed lines by parameter; the magnitudes set the lengths.
#[test]
fn trimmed_lines_by_parameter_make_rectangle() {
    let mut d = Doc::new();
    let p = rect_by_params(&mut d);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert_eq!(poly.len(), 4);
    close(shoelace(&poly), 6.0);
    assert_has(&poly, 3.0, 2.0);
}

/// Rectangle 3 x 2 from four trimmed lines by point trims (points used as given).
#[test]
fn trimmed_lines_by_point_make_rectangle() {
    let mut d = Doc::new();
    let s1 = point_line(&mut d, (0.0, 0.0), (3.0, 0.0));
    let s2 = point_line(&mut d, (3.0, 0.0), (3.0, 2.0));
    let s3 = point_line(&mut d, (3.0, 2.0), (0.0, 2.0));
    let s4 = point_line(&mut d, (0.0, 2.0), (0.0, 0.0));
    let segs_ = [s1, s2, s3, s4].map(|s| d.seg(true, s));
    let c = d.composite(&segs_);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert_eq!(poly.len(), 4);
    close(shoelace(&poly), 6.0);
}

/// A line of magnitude 4 from (0, 0, 0) along +y, trims at 0.75 and 1.25: points y = 3 and y = 5.
/// A swept disk along it has its extent exactly on y in [3, 5].
#[test]
fn trimmed_line_by_parameter_uses_magnitude() {
    let mut d = Doc::new();
    let dir = param_line(&mut d, (0.0, 0.0, 0.0), (0.0, 1.0, 0.0), 4.0, 0.75, 1.25);
    let s = d.sweep(dir, 0.1);
    let m = mesh_of(&d.file(), s, &GeomOptions::default());
    let b = m.aabb();
    close(b.min[1], 3.0);
    close(b.max[1], 5.0);
}

/// A swept disk along a trimmed line by points: volume is the prism of length 3.
#[test]
fn sweep_along_trimmed_line_by_points_is_prism() {
    let mut d = Doc::new();
    let l = d.line((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), 1.0);
    let p1 = d.pt3(1.0, 0.0, 0.0);
    let p2 = d.pt3(4.0, 0.0, 0.0);
    let dir = d.trimmed(l, &at(p1), &at(p2), true, "CARTESIAN");
    let s = d.sweep(dir, 0.5);
    let m = mesh_of(&d.file(), s, &GeomOptions::default());
    let b = m.aabb();
    close(b.min[0], 1.0);
    close(b.max[0], 4.0);
    close_rel(m.volume(), 3.0 * prism_area(16, 0.5));
}

// ================================================================= composites

/// SameSense .F. reverses the second polyline: the path is (0,0),(2,0),(2,1),(0,1), a 2 x 1 area.
/// Without the reversal the path would be a self-intersecting bow tie of zero area.
#[test]
fn composite_same_sense_false_reverses_segment() {
    let mut d = Doc::new();
    let a = d.poly2(&[(0.0, 0.0), (2.0, 0.0)]);
    let b = d.poly2(&[(0.0, 1.0), (2.0, 1.0)]);
    let sa = d.seg(true, a);
    let sb = d.seg(false, b);
    let c = d.composite(&[sa, sb]);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    assert_eq!(poly.len(), 4);
    close(shoelace(&poly), 2.0);
    assert_has(&poly, 2.0, 1.0);
}

/// A reversed trimmed arc (SameSense .F.) gives the same sector as the forward arc.
#[test]
fn composite_reversed_arc_segment_gives_same_sector() {
    let mut d = Doc::new();
    let pl_a = d.poly2(&[(CX, CY), (CX + R, CY)]);
    let arc = worked_arc(&mut d, &par(270.0), &par(0.0), true, "PARAMETER");
    let pl_b = d.poly2(&[(CX, CY - R), (CX, CY)]);
    let sa = d.seg(true, pl_a);
    let sr = d.seg(false, arc);
    let sb = d.seg(true, pl_b);
    let c = d.composite(&[sa, sr, sb]);
    let p = d.profile(c);
    let poly = ring(&d.file(), p, &deg());
    assert!(shoelace(&poly) > 0.0, "profile must be counter-clockwise");
    close(shoelace(&poly), sector_area(R, PI / 2.0, 4));
    assert_has(&poly, CX, CY - R);
    assert_has(&poly, CX + R, CY);
}

/// Nested composites: an L-shaped region (area 2 * 1 + 1 * 1 = 3) built as a composite of a
/// composite and a polyline.
#[test]
fn nested_composite_builds_l_shape() {
    let mut d = Doc::new();
    let a = d.poly2(&[(0.0, 0.0), (2.0, 0.0)]);
    let b = d.poly2(&[(2.0, 0.0), (2.0, 1.0)]);
    let sa = d.seg(true, a);
    let sb = d.seg(true, b);
    let inner = d.composite(&[sa, sb]);
    let rest = d.poly2(&[(2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0), (0.0, 0.0)]);
    let si = d.seg(true, inner);
    let sr = d.seg(true, rest);
    let outer = d.composite(&[si, sr]);
    let p = d.profile(outer);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), 3.0);
}

/// Eight levels of nesting around a 2 x 2 square is still valid: area 4.
#[test]
fn composite_nested_eight_levels_is_valid() {
    let mut d = Doc::new();
    let base = d.poly2(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0), (0.0, 0.0)]);
    let mut cur = base;
    for _ in 0..8 {
        let s = d.seg(true, cur);
        cur = d.composite(&[s]);
    }
    let p = d.profile(cur);
    let poly = ring(&d.file(), p, &GeomOptions::default());
    close(shoelace(&poly), 4.0);
}

/// Composites nested 40 levels deep exceed the 16-level limit: Invalid.
#[test]
fn composite_nested_beyond_sixteen_levels_is_invalid() {
    let mut d = Doc::new();
    let base = d.poly2(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0), (0.0, 0.0)]);
    let mut cur = base;
    for _ in 0..40 {
        let s = d.seg(true, cur);
        cur = d.composite(&[s]);
    }
    let p = d.profile(cur);
    let err = err_of(profile_polygon(&d.file(), p, &GeomOptions::default()));
    assert!(matches!(err, GeomError::Invalid(_, _)), "got {err:?}");
}

// ================================================================= Revit-style I section

/// I section of polylines and four quarter-arc fillets: area 5100 - 800 sin(pi/8) (about 4793.85).
#[test]
fn revit_i_section_area_with_fillets() {
    let mut d = Doc::new();
    let p = i_profile(&mut d);
    let opts = GeomOptions {
        angle_scale: DEG,
        ..GeomOptions::default()
    };
    let poly = ring(&d.file(), p, &opts);
    close(shoelace(&poly), i_expected_area());
}

/// The I section is counter-clockwise and its fillet samples include the 225 degree point.
#[test]
fn revit_i_section_is_counter_clockwise_with_fillet_samples() {
    let mut d = Doc::new();
    let p = i_profile(&mut d);
    let opts = GeomOptions {
        angle_scale: DEG,
        ..GeomOptions::default()
    };
    let poly = ring(&d.file(), p, &opts);
    assert!(shoelace(&poly) > 0.0);
    let s = 10.0 / 2f64.sqrt();
    assert_has(&poly, 15.0 - s, -75.0 - s);
}

/// The same section drawn in millimetres with length_scale 0.001: area scales by 1e-6.
#[test]
fn revit_i_section_in_millimetres_scales_area() {
    let mut d = Doc::new();
    let p = i_profile(&mut d);
    let opts = GeomOptions {
        length_scale: 0.001,
        angle_scale: DEG,
        ..GeomOptions::default()
    };
    let poly = ring(&d.file(), p, &opts);
    close(shoelace(&poly), i_expected_area() * 1e-6);
}

// ================================================================= swept disks

/// Sweep along a trimmed circle (quarter turn, radius 5, 4 chords) with a radius-0.1 disk:
/// volume is the sum of four prisms with chord 2 R sin(pi/16) = 10 sin(pi/16) each.
#[test]
fn sweep_along_trimmed_circle_is_sum_of_prisms() {
    let mut d = Doc::new();
    let pos = d.place3(0.0, 0.0, 0.0);
    let circ = d.circle(pos, 5.0);
    let arc = d.trimmed(circ, &par(270.0), &par(0.0), true, "PARAMETER");
    let s = d.sweep(arc, 0.1);
    let m = mesh_of(&d.file(), s, &deg());
    let chord = 10.0 * (PI / 16.0).sin();
    close_rel(m.volume(), 4.0 * prism_area(16, 0.1) * chord);
}

/// Clockwise three-quarter sweep: 12 prisms of the same chord length (each segment is 22.5 deg).
#[test]
fn sweep_along_clockwise_arc_is_sum_of_prisms() {
    let mut d = Doc::new();
    let pos = d.place3(0.0, 0.0, 0.0);
    let circ = d.circle(pos, 5.0);
    let arc = d.trimmed(circ, &par(270.0), &par(0.0), false, "PARAMETER");
    let s = d.sweep(arc, 0.1);
    let m = mesh_of(&d.file(), s, &deg());
    let chord = 10.0 * (PI / 16.0).sin();
    close_rel(m.volume(), 12.0 * prism_area(16, 0.1) * chord);
}

/// A composite path of two 3D polylines (lengths 2 and 3) gives the prisms of both segments.
#[test]
fn sweep_along_composite_path_adds_both_segments() {
    let mut d = Doc::new();
    let a = d.poly3(&[(0.0, 0.0, 0.0), (2.0, 0.0, 0.0)]);
    let b = d.poly3(&[(2.0, 0.0, 0.0), (2.0, 3.0, 0.0)]);
    let sa = d.seg(true, a);
    let sb = d.seg(true, b);
    let c = d.composite(&[sa, sb]);
    let s = d.sweep(c, 0.2);
    let m = mesh_of(&d.file(), s, &GeomOptions::default());
    close_rel(m.volume(), 5.0 * prism_area(16, 0.2));
}

// ================================================================= errors

/// A composite segment whose parent curve is missing -> Missing with that id.
#[test]
fn composite_with_missing_parent_is_missing() {
    let mut d = Doc::new();
    let s = d.seg(true, 999);
    let c = d.composite(&[s]);
    let p = d.profile(c);
    let err = err_of(profile_polygon(&d.file(), p, &GeomOptions::default()));
    assert_eq!(err, GeomError::Missing(999));
}

/// A trimmed curve whose basis curve is missing -> Missing with that id.
#[test]
fn trimmed_with_missing_basis_is_missing() {
    let mut d = Doc::new();
    let arc = d.trimmed(999, &par(0.0), &par(90.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (0.0, 0.0), (1.0, 0.0), (0.0, 1.0));
    let err = err_of(profile_polygon(&d.file(), p, &deg()));
    assert_eq!(err, GeomError::Missing(999));
}

/// A profile id that is not in the file -> Missing.
#[test]
fn profile_id_not_in_file_is_missing() {
    let mut d = Doc::new();
    let pos = d.place2(0.0, 0.0, None);
    let _ = d.circle(pos, 1.0);
    let err = err_of(profile_polygon(&d.file(), 999, &GeomOptions::default()));
    assert_eq!(err, GeomError::Missing(999));
}

/// A trimmed curve on an unsupported basis curve -> Unsupported carrying its type name.
#[test]
fn trimmed_on_unsupported_basis_is_unsupported_with_type_name() {
    let mut d = Doc::new();
    let p1 = d.pt(0.0, 0.0);
    let p2 = d.pt(1.0, 0.0);
    let bs = d.add(&format!(
        "IFCBSPLINECURVE(1,(#{p1},#{p2}),.UNSPECIFIED.,.F.,.F.)"
    ));
    let arc = d.trimmed(bs, &par(0.0), &par(1.0), true, "PARAMETER");
    let p = sector(&mut d, arc, (0.0, 0.0), (0.0, 0.0), (1.0, 0.0));
    let err = err_of(profile_polygon(&d.file(), p, &deg()));
    match err {
        GeomError::Unsupported(name, _) => {
            assert!(name.to_ascii_uppercase().contains("BSPLINE"), "name {name}")
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

/// An outer curve of an unsupported type -> Unsupported carrying the curve's type name.
#[test]
fn profile_with_unsupported_outer_curve_is_unsupported() {
    let mut d = Doc::new();
    let p1 = d.pt(0.0, 0.0);
    let p2 = d.pt(1.0, 0.0);
    let bs = d.add(&format!(
        "IFCBSPLINECURVE(1,(#{p1},#{p2}),.UNSPECIFIED.,.F.,.F.)"
    ));
    let p = d.profile(bs);
    let err = err_of(profile_polygon(&d.file(), p, &GeomOptions::default()));
    match err {
        GeomError::Unsupported(name, _) => {
            assert!(name.to_ascii_uppercase().contains("BSPLINE"), "name {name}")
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

/// A swept disk whose directrix is an unsupported curve -> Unsupported.
#[test]
fn sweep_along_unsupported_directrix_is_unsupported() {
    let mut d = Doc::new();
    let p1 = d.pt3(0.0, 0.0, 0.0);
    let p2 = d.pt3(1.0, 0.0, 0.0);
    let bs = d.add(&format!(
        "IFCBSPLINECURVE(1,(#{p1},#{p2}),.UNSPECIFIED.,.F.,.F.)"
    ));
    let s = d.sweep(bs, 0.1);
    let err = err_of(item_mesh(&d.file(), s, &GeomOptions::default()));
    assert!(matches!(err, GeomError::Unsupported(_, _)), "got {err:?}");
}

/// A swept disk whose directrix id is not in the file -> Missing.
#[test]
fn sweep_with_missing_directrix_is_missing() {
    let mut d = Doc::new();
    let s = d.sweep(999, 0.1);
    let err = err_of(item_mesh(&d.file(), s, &GeomOptions::default()));
    assert_eq!(err, GeomError::Missing(999));
}
