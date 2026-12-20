//! Acceptance suite for contract v0.3 curves in plumb-geom (independent of the implementation).
//!
//! Expected values are derived by hand from docs/ARCHITECTURE.md: "Scaling", the profile rules
//! and "Curves (v0.3)". Curves are observed through `profile_polygon` (outer curve of an
//! arbitrary closed profile) and through `item_mesh` of an IfcSweptDiskSolid or an extrusion.

use plumb_geom::{item_mesh, profile_polygon, GeomError, GeomOptions, Mesh};
use plumb_step::{EntityId, StepFile};
use std::f64::consts::PI;

/// Absolute tolerance for exact geometry (metres or radians).
const TOL: f64 = 1e-9;
/// Degrees-to-radians factor as a file declares it (the contract's example value).
const DEG: f64 = 0.0174532925199433;

fn file(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

/// Options with the default angle scale (1.0) and the given circle sides.
fn opts(circle_segments: u32) -> GeomOptions {
    GeomOptions {
        circle_segments,
        ..GeomOptions::default()
    }
}

/// Options for a file whose trim parameters are in degrees.
fn deg_opts(circle_segments: u32) -> GeomOptions {
    GeomOptions {
        angle_scale: DEG,
        circle_segments,
        ..GeomOptions::default()
    }
}

/// Appends an arbitrary closed profile (#900) whose outer curve is `curve`.
fn profile(curve_body: &str, curve: EntityId) -> String {
    format!("{curve_body}\n#900=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve});")
}

/// Closes an open curve `curve` in `body` with a chord from `end` back to `start` (composite #55),
/// so the profile is a closed outline whose vertices are exactly the curve's samples.
fn closed(body: &str, curve: EntityId, start: (f64, f64), end: (f64, f64)) -> String {
    format!(
        "{body}\n#50=IFCCARTESIANPOINT(({:?},{:?}));\n#51=IFCCARTESIANPOINT(({:?},{:?}));\n\
#52=IFCPOLYLINE((#50,#51));\n#53=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#{curve});\n\
#54=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#52);\n#55=IFCCOMPOSITECURVE((#53,#54),.F.);\n\
#900=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#55);",
        end.0, end.1, start.0, start.1
    )
}

/// True if some vertex of `p` is `q` within TOL (order-independent check).
fn contains(p: &[[f64; 2]], q: [f64; 2]) -> bool {
    p.iter()
        .any(|a| (a[0] - q[0]).abs() <= TOL && (a[1] - q[1]).abs() <= TOL)
}

fn outline(f: &StepFile, o: &GeomOptions) -> Vec<[f64; 2]> {
    profile_polygon(f, 900, o).expect("profile builds")
}

/// Signed shoelace area of a 2D polygon (positive when counter-clockwise).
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
        "point {a:?} != expected {b:?}"
    );
}

fn assert_on_circle(p: &[[f64; 2]], c: [f64; 2], r: f64) {
    for q in p {
        let d = ((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt();
        assert!(
            (d - r).abs() <= TOL,
            "point {q:?} is {d} from {c:?}, expected {r}"
        );
    }
}

fn assert_rel(a: f64, b: f64, rel: f64) {
    assert!(
        (a - b).abs() <= rel * b.abs(),
        "{a} != {b} (relative tolerance {rel})"
    );
}

/// Min and max of a mesh along one axis.
fn span(m: &Mesh, axis: usize) -> (f64, f64) {
    let b = m.aabb();
    (b.min[axis], b.max[axis])
}

fn err<T: std::fmt::Debug>(r: Result<T, GeomError>) -> GeomError {
    match r {
        Err(e) => e,
        Ok(v) => panic!("expected an error, got {v:?}"),
    }
}

/// Circle #3 of radius 2 at the origin, plus the origin point (#1) and placement (#2).
const FULL_R2: &str =
    "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCCIRCLE(#2,2.0);";

/// Radius-2 circle at the origin (#1..#3) with a trimmed curve #4 using `trims`.
fn trimmed_r2(trims: &str) -> String {
    format!("{FULL_R2}\n#4=IFCTRIMMEDCURVE(#3,{trims});")
}

/// Points #1..#8 used as trim points on the radius-2 origin circle (#1..#3 set up separately).
/// Start (0,-2) is #5, end (-2,0) is #6, start (2,0) is #7, end (0,2) is #8.
const TRIM_POINTS: &str = "#5=IFCCARTESIANPOINT((0.0,-2.0));\n#6=IFCCARTESIANPOINT((-2.0,0.0));\n\
#7=IFCCARTESIANPOINT((2.0,0.0));\n#8=IFCCARTESIANPOINT((0.0,2.0));";

// ---------- full circles and ellipses ----------

#[test]
fn full_circle_profile_has_circle_segments_points() {
    // A full IfcCircle is circle_segments points at t_k = 2*pi*k/n; the closing point is not repeated.
    let f = file(&profile(FULL_R2, 3));
    for n in [3u32, 7, 16, 24] {
        assert_eq!(outline(&f, &opts(n)).len(), n as usize, "n = {n}");
    }
}

#[test]
fn full_circle_starts_on_plus_x_and_is_counter_clockwise() {
    // Inscribed regular n-gon of radius 2: area = n/2 * r^2 * sin(2*pi/n) = 8 * 4 * sin(pi/8) > 0.
    let f = file(&profile(FULL_R2, 3));
    let p = outline(&f, &opts(16));
    assert_pt(p[0], [2.0, 0.0]);
    assert_on_circle(&p, [0.0, 0.0], 2.0);
    let exact = 32.0 * (PI / 8.0).sin();
    assert!(
        (shoelace(&p) - exact).abs() <= TOL,
        "area {} != {exact}",
        shoelace(&p)
    );
}

#[test]
fn full_circle_follows_its_position_frame() {
    // Location (5,7), RefDirection (0,1): local +x is world +y, so point 0 is (5,9).
    let body = "#1=IFCCARTESIANPOINT((5.0,7.0));\n#2=IFCDIRECTION((0.0,1.0));\n\
#3=IFCAXIS2PLACEMENT2D(#1,#2);\n#4=IFCCIRCLE(#3,2.0);";
    let f = file(&profile(body, 4));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 16);
    assert_pt(p[0], [5.0, 9.0]);
    assert_on_circle(&p, [5.0, 7.0], 2.0);
}

#[test]
fn full_ellipse_has_semi_axis_points_and_area() {
    // x = a cos t, y = b sin t with a = 3, b = 2; inscribed n-gon area = n/2 * a * b * sin(2*pi/n).
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCELLIPSE(#2,3.0,2.0);";
    let f = file(&profile(body, 3));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 16);
    assert_pt(p[0], [3.0, 0.0]);
    for q in &p {
        let e = (q[0] / 3.0).powi(2) + (q[1] / 2.0).powi(2);
        assert!((e - 1.0).abs() <= TOL, "point {q:?} is off the ellipse");
    }
    let exact = 8.0 * 6.0 * (PI / 8.0).sin();
    assert!((shoelace(&p) - exact).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn full_circle_is_scaled_by_length_scale() {
    // Radius 2000 model units at 0.001 m per unit is 2 m; the centre stays at the origin.
    let body =
        "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCCIRCLE(#2,2000.0);";
    let f = file(&profile(body, 3));
    let o = GeomOptions {
        length_scale: 0.001,
        ..opts(16)
    };
    let p = outline(&f, &o);
    assert_pt(p[0], [2.0, 0.0]);
    assert_on_circle(&p, [0.0, 0.0], 2.0);
}

// ---------- trimmed circles by degree parameter ----------

#[test]
fn trimmed_circle_degree_worked_example() {
    // Contract example: radius 16.5 at (122.1, 21.45), 270 to 0 degrees, sense .T.: the quarter arc
    // from (122.1, 4.95) to (138.6, 21.45), m = ceil(16 * 90 / 360) = 4 segments, so 5 points.
    let body = "#1=IFCCARTESIANPOINT((122.1,21.45));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n\
#3=IFCCIRCLE(#2,16.5);\n#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(270.0)),(IFCPARAMETERVALUE(0.0)),.T.,.PARAMETER.);";
    let f = file(&closed(body, 4, (122.1, 4.95), (138.6, 21.45)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [122.1, 4.95]);
    assert_pt(p[4], [138.6, 21.45]);
    assert_on_circle(&p, [122.1, 21.45], 16.5);
}

#[test]
fn trimmed_circle_clockwise_sense_takes_the_long_arc() {
    // 0 to 90 degrees with .F.: d = pi/2 - 2*pi = -3*pi/2, m = ceil(10 * 0.75) = 8, so 9 points.
    let f = file(&closed(
        &trimmed_r2("(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.F.,.PARAMETER."),
        4,
        (2.0, 0.0),
        (0.0, 2.0),
    ));
    let p = outline(&f, &deg_opts(10));
    assert_eq!(p.len(), 9);
    assert!(contains(&p, [2.0, 0.0]) && contains(&p, [0.0, 2.0]));
    assert_on_circle(&p, [0.0, 0.0], 2.0);
}

#[test]
fn trimmed_circle_counter_clockwise_short_arc() {
    // 0 to 90 degrees with .T.: d = pi/2, m = ceil(10 * 0.25) = ceil(2.5) = 3, so 4 points.
    let f = file(&closed(
        &trimmed_r2("(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER."),
        4,
        (2.0, 0.0),
        (0.0, 2.0),
    ));
    let p = outline(&f, &deg_opts(10));
    assert_eq!(p.len(), 4);
    assert_pt(p[0], [2.0, 0.0]);
    assert_pt(p[3], [0.0, 2.0]);
}

#[test]
fn trimmed_circle_wraps_across_zero_with_minimum_two_segments() {
    // 350 to 10 degrees with .T.: d = 20 degrees, ceil(16 * 20 / 360) = 1 is raised to 2, so 3 points.
    let f = file(&closed(
        &trimmed_r2("(IFCPARAMETERVALUE(350.0)),(IFCPARAMETERVALUE(10.0)),.T.,.PARAMETER."),
        4,
        (
            2.0 * (350.0_f64 * PI / 180.0).cos(),
            2.0 * (350.0_f64 * PI / 180.0).sin(),
        ),
        (
            2.0 * (10.0_f64 * PI / 180.0).cos(),
            2.0 * (10.0_f64 * PI / 180.0).sin(),
        ),
    ));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 3);
    let a = 350.0_f64 * PI / 180.0;
    let b = 10.0_f64 * PI / 180.0;
    assert_pt(p[0], [2.0 * a.cos(), 2.0 * a.sin()]);
    assert_pt(p[2], [2.0 * b.cos(), 2.0 * b.sin()]);
}

#[test]
fn trimmed_circle_negative_parameters_are_a_quarter_turn() {
    // -90 to 0 degrees with .T.: d = pi/2, four segments, first (0,-2) and last (2,0).
    let f = file(&closed(
        &trimmed_r2("(IFCPARAMETERVALUE(-90.0)),(IFCPARAMETERVALUE(0.0)),.T.,.PARAMETER."),
        4,
        (0.0, -2.0),
        (2.0, 0.0),
    ));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [0.0, -2.0]);
    assert_pt(p[4], [2.0, 0.0]);
}

#[test]
fn trimmed_circle_radians_with_unit_angle_scale() {
    // angle_scale 1.0 means the parameters are radians: 0 to pi/2 gives (2,0) to (0,2) in 5 points.
    let f = file(&closed(
        &trimmed_r2(
            "(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(1.5707963267948966)),.T.,.PARAMETER.",
        ),
        4,
        (2.0, 0.0),
        (0.0, 2.0),
    ));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [2.0, 0.0]);
    assert_pt(p[4], [0.0, 2.0]);
}

#[test]
fn default_options_have_unit_angle_scale() {
    // Contract: GeomOptions::default() has length_scale 1.0, circle_segments 16, angle_scale 1.0.
    let d = GeomOptions::default();
    assert_eq!(d.length_scale, 1.0);
    assert_eq!(d.circle_segments, 16);
    assert_eq!(d.angle_scale, 1.0);
}

#[test]
fn equal_parameters_with_sense_true_sweep_a_full_turn() {
    // Trims 0 and 0 with .T.: d is taken in (0, 2*pi], so d = 2*pi and the profile is the full circle.
    let f = file(&profile(
        &trimmed_r2("(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(0.0)),.T.,.PARAMETER."),
        4,
    ));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 16);
    assert_on_circle(&p, [0.0, 0.0], 2.0);
    assert_pt(p[0], [2.0, 0.0]);
}

#[test]
fn two_half_arcs_in_a_composite_make_a_full_circle() {
    // Composite of 0..pi and pi..2*pi (radians, .T.): each has m = 8 segments, 9 points; the joint
    // merges and the closing point at 2*pi equals the first, so 16 points remain.
    let body = format!(
        "{FULL_R2}\n\
#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(3.141592653589793)),.T.,.PARAMETER.);\n\
#5=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(3.141592653589793)),(IFCPARAMETERVALUE(6.283185307179586)),.T.,.PARAMETER.);\n\
#6=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#4);\n#7=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#5);\n\
#8=IFCCOMPOSITECURVE((#6,#7),.F.);"
    );
    let f = file(&profile(&body, 8));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 16);
    assert_on_circle(&p, [0.0, 0.0], 2.0);
    assert!((shoelace(&p).abs() - 32.0 * (PI / 8.0).sin()).abs() <= TOL);
}

// ---------- trimmed circles by point trims and MasterRepresentation ----------

#[test]
fn trimmed_circle_by_points_counter_clockwise() {
    // Start (0,2) at 90 degrees, end (-2,0) at 180 degrees, .T.: d = pi/2, 5 points.
    let body = format!(
        "{FULL_R2}\n#5=IFCCARTESIANPOINT((0.0,2.0));\n#6=IFCCARTESIANPOINT((-2.0,0.0));\n\
#4=IFCTRIMMEDCURVE(#3,(#5),(#6),.T.,.CARTESIAN.);"
    );
    let f = file(&closed(&body, 4, (0.0, 2.0), (-2.0, 0.0)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [0.0, 2.0]);
    assert_pt(p[4], [-2.0, 0.0]);
}

#[test]
fn trimmed_circle_by_points_clockwise() {
    // Start (0,-2) at -90 degrees, end (-2,0) at 180 degrees, .F.: clockwise quarter, 5 points.
    let body = format!(
        "{FULL_R2}\n#5=IFCCARTESIANPOINT((0.0,-2.0));\n#6=IFCCARTESIANPOINT((-2.0,0.0));\n\
#4=IFCTRIMMEDCURVE(#3,(#5),(#6),.F.,.CARTESIAN.);"
    );
    let f = file(&closed(&body, 4, (0.0, -2.0), (-2.0, 0.0)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert!(contains(&p, [0.0, -2.0]) && contains(&p, [-2.0, 0.0]));
    assert_on_circle(&p, [0.0, 0.0], 2.0);
}

#[test]
fn master_parameter_prefers_parameters_over_points() {
    // Both trims carry a point and a parameter. Parameters 0 and 90 give (2,0) to (0,2); the points
    // would give (0,-2) to (2,0). MasterRepresentation .PARAMETER. selects the parameters.
    let body = format!(
        "{FULL_R2}\n{TRIM_POINTS}\n\
#4=IFCTRIMMEDCURVE(#3,(#5,IFCPARAMETERVALUE(0.0)),(#7,IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER.);"
    );
    let f = file(&closed(&body, 4, (2.0, 0.0), (0.0, 2.0)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [2.0, 0.0]);
    assert_pt(p[4], [0.0, 2.0]);
}

#[test]
fn master_cartesian_prefers_points_over_parameters() {
    // Same trims with .CARTESIAN.: the points (0,-2) to (2,0) are used, a CCW quarter from 270 to 360.
    let body = format!(
        "{FULL_R2}\n{TRIM_POINTS}\n\
#4=IFCTRIMMEDCURVE(#3,(#5,IFCPARAMETERVALUE(0.0)),(#7,IFCPARAMETERVALUE(90.0)),.T.,.CARTESIAN.);"
    );
    let f = file(&closed(&body, 4, (0.0, -2.0), (2.0, 0.0)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [0.0, -2.0]);
    assert_pt(p[4], [2.0, 0.0]);
}

#[test]
fn master_parameter_falls_back_to_points_when_no_parameters() {
    // Only points are present: with .PARAMETER. the points are still used.
    let body =
        format!("{FULL_R2}\n{TRIM_POINTS}\n#4=IFCTRIMMEDCURVE(#3,(#5),(#7),.T.,.PARAMETER.);");
    let f = file(&closed(&body, 4, (0.0, -2.0), (2.0, 0.0)));
    let p = outline(&f, &deg_opts(16));
    assert_pt(p[0], [0.0, -2.0]);
    assert_pt(p[p.len() - 1], [2.0, 0.0]);
}

#[test]
fn master_cartesian_falls_back_to_parameters_when_no_points() {
    // Only parameters are present: with .CARTESIAN. the parameters are used (0 to 90 degrees).
    let f = file(&closed(
        &trimmed_r2("(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.CARTESIAN."),
        4,
        (2.0, 0.0),
        (0.0, 2.0),
    ));
    let p = outline(&f, &deg_opts(16));
    assert_pt(p[0], [2.0, 0.0]);
    assert_pt(p[p.len() - 1], [0.0, 2.0]);
}

#[test]
fn trimmed_circle_without_usable_trims_is_invalid() {
    // Neither trim has a parameter or a point: Invalid.
    let f = file(&profile(&trimmed_r2("($),($),.T.,.PARAMETER."), 4));
    match err(profile_polygon(&f, 900, &deg_opts(16))) {
        GeomError::Invalid(_, _) => {}
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn trimmed_circle_with_one_trim_missing_is_invalid() {
    // The second trim has neither a parameter nor a point, so there is no usable pair: Invalid.
    let f = file(&profile(
        &trimmed_r2("(IFCPARAMETERVALUE(0.0)),($),.T.,.PARAMETER."),
        4,
    ));
    match err(profile_polygon(&f, 900, &deg_opts(16))) {
        GeomError::Invalid(_, _) => {}
        other => panic!("expected Invalid, got {other:?}"),
    }
}

// ---------- trimmed ellipses ----------

#[test]
fn trimmed_ellipse_by_parameter_is_on_the_ellipse() {
    // Semi-axes 3 and 2; parameter 0 to 90 degrees with .T.: (3,0) to (0,2), 5 points on the ellipse.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCELLIPSE(#2,3.0,2.0);\n\
#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER.);";
    let f = file(&closed(body, 4, (3.0, 0.0), (0.0, 2.0)));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [3.0, 0.0]);
    assert_pt(p[4], [0.0, 2.0]);
    for q in &p {
        let e = (q[0] / 3.0).powi(2) + (q[1] / 2.0).powi(2);
        assert!((e - 1.0).abs() <= TOL, "point {q:?} is off the ellipse");
    }
}

#[test]
fn trimmed_ellipse_by_points_uses_scaled_atan2() {
    // Points (0,2) and (-3,0) on the ellipse a=3, b=2: t1 = atan2(2/2, 0/3) = pi/2 and
    // t2 = atan2(0, -1) = pi, so d = pi/2 with 4 segments.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCELLIPSE(#2,3.0,2.0);\n\
#5=IFCCARTESIANPOINT((0.0,2.0));\n#6=IFCCARTESIANPOINT((-3.0,0.0));\n\
#4=IFCTRIMMEDCURVE(#3,(#5),(#6),.T.,.CARTESIAN.);";
    let f = file(&closed(body, 4, (0.0, 2.0), (-3.0, 0.0)));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [0.0, 2.0]);
    assert_pt(p[4], [-3.0, 0.0]);
}

#[test]
fn trimmed_circle_is_scaled_by_length_scale() {
    // Centre (1000,0) and radius 2000 at 0.001 m per unit is centre (1,0) and radius 2 m.
    // 0 to 90 degrees gives (3,0) to (1,2). The closing polyline is in file units too.
    let body = "#1=IFCCARTESIANPOINT((1000.0,0.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n#3=IFCCIRCLE(#2,2000.0);\n\
#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER.);";
    let f = file(&closed(body, 4, (3000.0, 0.0), (1000.0, 2000.0)));
    let o = GeomOptions {
        length_scale: 0.001,
        angle_scale: DEG,
        ..opts(16)
    };
    let p = outline(&f, &o);
    assert_eq!(p.len(), 5);
    assert_pt(p[0], [3.0, 0.0]);
    assert_pt(p[4], [1.0, 2.0]);
    assert_on_circle(&p, [1.0, 0.0], 2.0);
}

// ---------- trimmed lines (observed through a sweep's bounding box) ----------

/// Line from the origin (#1) with direction (#2) and magnitude `mag`, trimmed by `trims`,
/// swept with radius 1 as #6. Extra point entities may be supplied in `extra`.
fn line_sweep(dir: (f64, f64, f64), mag: f64, extra: &str, trims: &str) -> String {
    format!(
        "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#2=IFCDIRECTION(({:?},{:?},{:?}));\n\
#3=IFCVECTOR(#2,{mag:?});\n#4=IFCLINE(#1,#3);\n{extra}\n\
#5=IFCTRIMMEDCURVE(#4,{trims});\n#6=IFCSWEPTDISKSOLID(#5,1.0,$,$,$);",
        dir.0, dir.1, dir.2
    )
}

#[test]
fn trimmed_line_by_parameter_spans_parameter_times_magnitude() {
    // Pnt + t * Magnitude * dir with dir (1,0,0), magnitude 2: t = 0.5 gives x = 1, t = 3 gives x = 6.
    let f = file(&line_sweep(
        (1.0, 0.0, 0.0),
        2.0,
        "",
        "(IFCPARAMETERVALUE(0.5)),(IFCPARAMETERVALUE(3.0)),.T.,.PARAMETER.",
    ));
    let m = item_mesh(&f, 6, &opts(16)).expect("sweep meshes");
    let (lo, hi) = span(&m, 0);
    assert!(
        (lo - 1.0).abs() <= TOL && (hi - 6.0).abs() <= TOL,
        "x span {lo}..{hi}"
    );
}

#[test]
fn trimmed_line_by_point_uses_the_points_as_given() {
    // Points (1,0,0) and (6,0,0) are used as given: the sweep spans x = 1 to 6.
    let f = file(&line_sweep(
        (1.0, 0.0, 0.0),
        2.0,
        "#7=IFCCARTESIANPOINT((1.0,0.0,0.0));\n#8=IFCCARTESIANPOINT((6.0,0.0,0.0));",
        "(#7),(#8),.T.,.CARTESIAN.",
    ));
    let m = item_mesh(&f, 6, &opts(16)).expect("sweep meshes");
    let (lo, hi) = span(&m, 0);
    assert!(
        (lo - 1.0).abs() <= TOL && (hi - 6.0).abs() <= TOL,
        "x span {lo}..{hi}"
    );
}

#[test]
fn trimmed_line_uses_normalised_direction_and_magnitude() {
    // dir (0,0,5) normalises to (0,0,1); magnitude 2; t = 0.5 gives z = 1 and t = 3 gives z = 6.
    let f = file(&line_sweep(
        (0.0, 0.0, 5.0),
        2.0,
        "",
        "(IFCPARAMETERVALUE(0.5)),(IFCPARAMETERVALUE(3.0)),.T.,.PARAMETER.",
    ));
    let m = item_mesh(&f, 6, &opts(16)).expect("sweep meshes");
    let (lo, hi) = span(&m, 2);
    assert!(
        (lo - 1.0).abs() <= TOL && (hi - 6.0).abs() <= TOL,
        "z span {lo}..{hi}"
    );
}

#[test]
fn trimmed_line_parameters_scale_with_length_scale() {
    // Magnitude 2000 mm at 0.001 m per unit: t = 0.5 gives x = 1 m and t = 3 gives x = 6 m.
    let f = file(&line_sweep(
        (1.0, 0.0, 0.0),
        2000.0,
        "",
        "(IFCPARAMETERVALUE(0.5)),(IFCPARAMETERVALUE(3.0)),.T.,.PARAMETER.",
    ));
    let o = GeomOptions {
        length_scale: 0.001,
        ..opts(16)
    };
    let m = item_mesh(&f, 6, &o).expect("sweep meshes");
    let (lo, hi) = span(&m, 0);
    assert!(
        (lo - 1.0).abs() <= TOL && (hi - 6.0).abs() <= TOL,
        "x span {lo}..{hi}"
    );
}

// ---------- IfcSweptDiskSolid ----------

#[test]
fn sweep_along_line_is_a_prism_of_the_polygon_area() {
    // One segment of length 5 along x, radius 1, 16 sides: volume = n/2 * r^2 * sin(2*pi/n) * 5.
    let f = file(&line_sweep(
        (1.0, 0.0, 0.0),
        1.0,
        "",
        "(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(5.0)),.T.,.PARAMETER.",
    ));
    let m = item_mesh(&f, 6, &opts(16)).expect("sweep meshes");
    assert_rel(m.volume(), 8.0 * (PI / 8.0).sin() * 5.0, 1e-9);
}

#[test]
fn sweep_along_polyline_is_the_sum_of_segment_prisms() {
    // Directrix (0,0,0) to (1,0,0) to (1,1,0): two unit segments along x and y, radius 0.1.
    // Joints may overlap, so the volume is the sum of the two prisms: 2 * A * 1.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#2=IFCCARTESIANPOINT((1.0,0.0,0.0));\n\
#3=IFCCARTESIANPOINT((1.0,1.0,0.0));\n#4=IFCPOLYLINE((#1,#2,#3));\n#5=IFCSWEPTDISKSOLID(#4,0.1,$,$,$);";
    let f = file(body);
    let m = item_mesh(&f, 5, &opts(16)).expect("sweep meshes");
    let area = 8.0 * 0.01 * (PI / 8.0).sin();
    assert_rel(m.volume(), 2.0 * area, 1e-9);
}

#[test]
fn sweep_inner_radius_and_parameters_are_ignored() {
    // InnerRadius 0.5 and StartParam/EndParam do not change the solid.
    let curve = "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#2=IFCDIRECTION((1.0,0.0,0.0));\n\
#3=IFCVECTOR(#2,1.0);\n#4=IFCLINE(#1,#3);\n\
#5=IFCTRIMMEDCURVE(#4,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(5.0)),.T.,.PARAMETER.);";
    let body = format!(
        "{curve}\n#6=IFCSWEPTDISKSOLID(#5,1.0,$,$,$);\n#7=IFCSWEPTDISKSOLID(#5,1.0,0.5,0.0,1.0);"
    );
    let f = file(&body);
    let a = item_mesh(&f, 6, &opts(16)).expect("sweep meshes");
    let b = item_mesh(&f, 7, &opts(16)).expect("sweep meshes");
    assert_rel(b.volume(), a.volume(), 1e-12);
}

#[test]
fn sweep_along_trimmed_circle_is_close_to_the_prism_sum() {
    // Circle radius 10, arc 0 to 90 degrees (.T.), 16 sides: m = 4 segments of angle pi/8, chord
    // 2*10*sin(pi/16). Prism sum = 8*sin(pi/8) * 4 * 20*sin(pi/16) = 47.78 for tube radius 1.
    // The exact tube volume is pi * 1^2 * (10 * pi/2) = 49.35, so the polygonal model is a few % low.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCCIRCLE(#2,10.0);\n\
#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER.);\n\
#5=IFCSWEPTDISKSOLID(#4,1.0,$,$,$);";
    let f = file(body);
    let m = item_mesh(&f, 5, &deg_opts(16)).expect("sweep meshes");
    let prism_sum = 8.0 * (PI / 8.0).sin() * 4.0 * 20.0 * (PI / 16.0).sin();
    let exact = PI * 10.0 * PI / 2.0;
    let v = m.volume();
    assert!(
        (v - prism_sum).abs() <= 0.02 * prism_sum,
        "volume {v}, prism sum {prism_sum}"
    );
    assert!(
        (v - exact).abs() <= 0.05 * exact,
        "volume {v}, exact tube {exact}"
    );
}

#[test]
fn sweep_with_missing_directrix_is_missing() {
    // Directrix #999 does not exist.
    let f = file("#5=IFCSWEPTDISKSOLID(#999,1.0,$,$,$);");
    match err(item_mesh(&f, 5, &opts(16))) {
        GeomError::Missing(999) => {}
        other => panic!("expected Missing(999), got {other:?}"),
    }
}

// ---------- composites ----------

/// Closed triangle (0,0),(4,0),(0,3) as composite #10 with SameSense .F. on two segments, wrapped in
/// `depth` one-segment composites (parent ids 1000+). The result's curve is the last composite.
fn wrapped_triangle(depth: u64, wrap_sense: &str) -> String {
    let mut body = String::from(
        "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((4.0,0.0));\n\
#3=IFCCARTESIANPOINT((0.0,3.0));\n#4=IFCPOLYLINE((#1,#2));\n#5=IFCPOLYLINE((#3,#2));\n\
#6=IFCPOLYLINE((#1,#3));\n#7=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#4);\n\
#8=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#5);\n#9=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#6);\n\
#10=IFCCOMPOSITECURVE((#7,#8,#9),.F.);\n",
    );
    let mut parent: u64 = 10;
    for k in 0..depth {
        let seg = 1000 + 2 * k;
        let comp = seg + 1;
        let sense = if k == 0 { wrap_sense } else { ".T." };
        body += &format!(
            "#{seg}=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,{sense},#{parent});\n\
#{comp}=IFCCOMPOSITECURVE((#{seg}),.F.);\n"
        );
        parent = comp;
    }
    profile(&body, parent)
}

#[test]
fn composite_with_same_sense_false_reverses_the_segment() {
    // Segments (0,0)->(4,0), reversed (4,0)->(0,3), reversed (0,3)->(0,0): a closed triangle of area 6.
    // Ignoring SameSense would make the path self-overlapping and change the area.
    let f = file(&wrapped_triangle(0, ".T."));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 3);
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn nested_composite_counts_its_segments_in_order() {
    // Outer composite: inner composite (0,0)->(4,0)->(4,3), then (4,3)->(0,0): area 6, 3 points.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((4.0,0.0));\n\
#3=IFCCARTESIANPOINT((4.0,3.0));\n#4=IFCPOLYLINE((#1,#2));\n#5=IFCPOLYLINE((#2,#3));\n\
#6=IFCPOLYLINE((#3,#1));\n#7=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#4);\n\
#8=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#5);\n#11=IFCCOMPOSITECURVE((#7,#8),.F.);\n\
#12=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#11);\n#13=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#6);\n\
#10=IFCCOMPOSITECURVE((#12,#13),.F.);";
    let f = file(&profile(body, 10));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 3);
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn reversed_wrapper_of_a_composite_still_gives_counter_clockwise_output() {
    // Wrapping the triangle in a SameSense .F. segment reverses it (clockwise); the profile rule
    // returns counter-clockwise output, so the signed area is +6.
    let f = file(&wrapped_triangle(1, ".F."));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 3);
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn composite_nesting_within_limit_is_accepted() {
    // Four levels of wrapping are well inside the 16-level limit.
    let f = file(&wrapped_triangle(4, ".T."));
    let p = outline(&f, &opts(16));
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn composite_nesting_far_beyond_limit_is_invalid() {
    // Forty levels of wrapping exceed the 16-level limit: Invalid.
    let f = file(&wrapped_triangle(40, ".T."));
    match err(profile_polygon(&f, 900, &opts(16))) {
        GeomError::Invalid(_, _) => {}
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn composite_with_missing_parent_is_missing() {
    // Second segment refers to #777, which does not exist.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((4.0,0.0));\n\
#4=IFCPOLYLINE((#1,#2));\n#7=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#4);\n\
#8=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#777);\n#10=IFCCOMPOSITECURVE((#7,#8),.F.);";
    let f = file(&profile(body, 10));
    match err(profile_polygon(&f, 900, &opts(16))) {
        GeomError::Missing(777) => {}
        other => panic!("expected Missing(777), got {other:?}"),
    }
}

#[test]
fn composite_mixes_polyline_and_reversed_arc() {
    // (0,0)->(0,2) by polyline, then the quarter arc 0..90 degrees reversed to run (0,2)->(2,0),
    // then (2,0)->(0,0). The arc is sampled with 4 segments, so the area is 8*sin(pi/8) (the chord
    // quarter disc), and the output is counter-clockwise.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((0.0,2.0));\n\
#3=IFCCARTESIANPOINT((2.0,0.0));\n#5=IFCAXIS2PLACEMENT2D(#1,$);\n#6=IFCCIRCLE(#5,2.0);\n\
#7=IFCTRIMMEDCURVE(#6,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(90.0)),.T.,.PARAMETER.);\n\
#8=IFCPOLYLINE((#1,#2));\n#9=IFCPOLYLINE((#3,#1));\n\
#10=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#8);\n#11=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#7);\n\
#12=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#9);\n#13=IFCCOMPOSITECURVE((#10,#11,#12),.F.);";
    let f = file(&profile(body, 13));
    let p = outline(&f, &deg_opts(16));
    assert!(
        (shoelace(&p) - 8.0 * (PI / 8.0).sin()).abs() <= TOL,
        "area {}",
        shoelace(&p)
    );
}

// ---------- unsupported and missing basis curves ----------

#[test]
fn unsupported_basis_curve_names_its_type() {
    // A B-spline basis curve is not in the v0.3 curve list: Unsupported with its type name.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((1.0,0.0));\n\
#3=IFCBSPLINECURVEWITHKNOTS(1,(#1,#2),.UNSPECIFIED.,.F.,.F.,(2,2),(0.0,1.0),.UNSPECIFIED.);\n\
#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(1.0)),.T.,.PARAMETER.);";
    let f = file(&profile(body, 4));
    match err(profile_polygon(&f, 900, &opts(16))) {
        GeomError::Unsupported(name, _) => {
            assert!(
                name.eq_ignore_ascii_case("IFCBSPLINECURVEWITHKNOTS"),
                "name {name}"
            )
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn missing_basis_curve_is_missing() {
    // The trimmed curve's basis #99 does not exist.
    let body = "#4=IFCTRIMMEDCURVE(#99,(IFCPARAMETERVALUE(0.0)),(IFCPARAMETERVALUE(1.0)),.T.,.PARAMETER.);";
    let f = file(&profile(body, 4));
    match err(profile_polygon(&f, 900, &opts(16))) {
        GeomError::Missing(99) => {}
        other => panic!("expected Missing(99), got {other:?}"),
    }
}

// ---------- profiles built from polylines and quarter-arc fillets ----------

/// Revit-style outline: (0,0),(2,0), quarter arc centred (2,1) radius 1 from 270 to 360 degrees,
/// (3,1),(3,3),(0,3), as composite #15. Arc samples are at 22.5 degree steps.
const REVIT_OUTLINE: &str = "#1=IFCCARTESIANPOINT((2.0,1.0));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n\
#3=IFCCIRCLE(#2,1.0);\n#4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(270.0)),(IFCPARAMETERVALUE(360.0)),.T.,.PARAMETER.);\n\
#5=IFCCARTESIANPOINT((0.0,0.0));\n#6=IFCCARTESIANPOINT((2.0,0.0));\n#7=IFCCARTESIANPOINT((3.0,1.0));\n\
#8=IFCCARTESIANPOINT((3.0,3.0));\n#9=IFCCARTESIANPOINT((0.0,3.0));\n#10=IFCPOLYLINE((#5,#6));\n\
#11=IFCPOLYLINE((#7,#8,#9,#5));\n#12=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#10);\n\
#13=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#4);\n#14=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#11);\n\
#15=IFCCOMPOSITECURVE((#12,#13,#14),.F.);";

/// Shoelace area of the hand-listed Revit outline, with arc samples at 292.5, 315 and 337.5 degrees.
fn revit_expected_area() -> f64 {
    let c = [2.0_f64, 1.0_f64];
    let arc = |deg: f64| {
        let t = deg * PI / 180.0;
        [c[0] + t.cos(), c[1] + t.sin()]
    };
    let v = [
        [0.0, 0.0],
        [2.0, 0.0],
        arc(292.5),
        arc(315.0),
        arc(337.5),
        [3.0, 1.0],
        [3.0, 3.0],
        [0.0, 3.0],
    ];
    shoelace(&v)
}

#[test]
fn revit_style_fillet_profile_has_the_expected_area() {
    // Area = the 9 - 1 square outline with the corner replaced by the 4-segment chord arc.
    let f = file(&profile(REVIT_OUTLINE, 15));
    let p = outline(&f, &deg_opts(16));
    assert_eq!(p.len(), 8);
    assert!(shoelace(&p) > 0.0, "profile must be counter-clockwise");
    assert!(
        (shoelace(&p) - revit_expected_area()).abs() <= TOL,
        "area {}",
        shoelace(&p)
    );
}

#[test]
fn revit_style_fillet_extrusion_volume_is_area_times_depth() {
    // Extrude the same outline 3 m along z: volume = area * 3.
    let body = format!(
        "{}\n#901=IFCEXTRUDEDAREASOLID(#900,$,#902,3.0);\n#902=IFCDIRECTION((0.0,0.0,1.0));",
        profile(REVIT_OUTLINE, 15)
    );
    let f = file(&body);
    let m = item_mesh(&f, 901, &deg_opts(16)).expect("extrusion meshes");
    assert!(
        m.signed_volume() > 0.0,
        "extrusion must be outward oriented"
    );
    assert_rel(m.volume(), 3.0 * revit_expected_area(), 1e-9);
}

#[test]
fn profile_from_clockwise_polyline_is_counter_clockwise() {
    // Input (0,0),(0,3),(4,0) is clockwise; the profile rule returns counter-clockwise output.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((4.0,0.0));\n\
#3=IFCCARTESIANPOINT((0.0,3.0));\n#4=IFCPOLYLINE((#1,#3,#2));";
    let f = file(&profile(body, 4));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 3);
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}

#[test]
fn polyline_repeated_closing_point_is_dropped() {
    // A polyline (0,0),(4,0),(0,3),(0,0) closes on its first point: 3 profile points remain.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0));\n#2=IFCCARTESIANPOINT((4.0,0.0));\n\
#3=IFCCARTESIANPOINT((0.0,3.0));\n#4=IFCPOLYLINE((#1,#2,#3,#1));";
    let f = file(&profile(body, 4));
    let p = outline(&f, &opts(16));
    assert_eq!(p.len(), 3);
    assert!((shoelace(&p) - 6.0).abs() <= TOL, "area {}", shoelace(&p));
}
