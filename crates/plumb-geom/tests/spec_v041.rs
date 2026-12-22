//! Acceptance suite for contract v0.4.1 in plumb-geom: IFCFIXEDREFERENCESWEPTAREASOLID, and
//! outward orientation decided the same way however far a mesh lies from the origin
//! (independent of the implementation).
//!
//! Expected values are derived by hand from docs/ARCHITECTURE.md, "Representation items": for
//! a segment from `a` to `b`, `z = normalize(b - a)`, `x = normalize(F - dot(F, z) * z)`,
//! `y = cross(z, x)`, and the profile point `(u, v)` goes to `a + u*x + v*y` and `b + u*x + v*y`.

use plumb_geom::{item_mesh, product_mesh, GeomError, GeomOptions, Mesh};
use plumb_step::{EntityId, StepFile};

const TOL: f64 = 1e-9;

type V3 = [f64; 3];

fn file(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn opts() -> GeomOptions {
    GeomOptions::default()
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL * (1.0 + a.abs().max(b.abs()))
}

fn close3(a: V3, b: V3) -> bool {
    (0..3).all(|k| close(a[k], b[k]))
}

/// The corners a segment's two rings must have, by the contract's formula.
fn segment_corners(a: V3, b: V3, f: V3, profile: &[[f64; 2]]) -> Vec<V3> {
    let z = norm(sub(b, a));
    let x = norm(sub(
        f,
        [z[0] * dot(f, z), z[1] * dot(f, z), z[2] * dot(f, z)],
    ));
    let y = cross(z, x);
    let mut out = Vec::new();
    for c in [a, b] {
        for p in profile {
            out.push([
                c[0] + p[0] * x[0] + p[1] * y[0],
                c[1] + p[0] * x[1] + p[1] * y[1],
                c[2] + p[0] * x[2] + p[1] * y[2],
            ]);
        }
    }
    out
}

/// Corners of a centred XDim x YDim rectangle profile.
fn rect(xdim: f64, ydim: f64) -> Vec<[f64; 2]> {
    let (u, v) = (xdim / 2.0, ydim / 2.0);
    vec![[-u, -v], [u, -v], [u, v], [-u, v]]
}

/// Every vertex is an expected point and every expected point is a vertex.
fn assert_vertex_set(mesh: &Mesh, expected: &[V3]) {
    assert!(!mesh.positions.is_empty(), "empty mesh");
    for p in &mesh.positions {
        assert!(
            expected.iter().any(|q| close3(*p, *q)),
            "unexpected vertex {p:?}; expected one of {expected:?}"
        );
    }
    for q in expected {
        assert!(
            mesh.positions.iter().any(|p| close3(*p, *q)),
            "missing vertex {q:?}"
        );
    }
}

/// Every directed edge is matched by exactly one opposite edge: the mesh is closed and
/// consistently oriented.
fn assert_closed(mesh: &Mesh) {
    use std::collections::HashMap;
    let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
    for t in &mesh.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a, b)).or_insert(0) += 1;
        }
    }
    for (&(a, b), &n) in &edges {
        assert_eq!(n, 1, "edge {a}->{b} used {n} times");
        assert_eq!(
            edges.get(&(b, a)).copied().unwrap_or(0),
            1,
            "edge {a}->{b} has no opposite"
        );
    }
}

fn assert_bounds(mesh: &Mesh, min: V3, max: V3) {
    let b = mesh.aabb();
    assert!(
        close3(b.min, min) && close3(b.max, max),
        "bounds {:?}..{:?}, expected {min:?}..{max:?}",
        b.min,
        b.max
    );
}

/// The rectangle profile #13 (centred, XDim x YDim), the FixedReference #17 and the solid #18
/// over the directrix `directrix` (defined in `extra`), with `position` (`$` or `#n`) and the
/// two parameters as given.
fn solid(
    extra: &str,
    xdim: f64,
    ydim: f64,
    position: &str,
    directrix: EntityId,
    fixed: V3,
    params: &str,
) -> String {
    format!(
        "#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,{xdim:?},{ydim:?});\n\
#17=IFCDIRECTION(({:?},{:?},{:?}));\n{extra}\n\
#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,{position},#{directrix},{params},#17);",
        fixed[0], fixed[1], fixed[2]
    )
}

/// An IFCPOLYLINE #29 through `points` (#30, #31, ...).
fn polyline(points: &[V3]) -> String {
    let mut s = String::new();
    let mut refs = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let id = 30 + i;
        s += &format!(
            "#{id}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n",
            p[0], p[1], p[2]
        );
        refs.push(format!("#{id}"));
    }
    s += &format!("#29=IFCPOLYLINE(({}));", refs.join(","));
    s
}

fn mesh_of(body: &str, options: &GeomOptions) -> Result<Mesh, GeomError> {
    item_mesh(&file(body), 18, options)
}

const UP: V3 = [0.0, 0.0, 1.0];

#[test]
fn straight_segment_puts_the_profile_x_axis_on_the_fixed_reference() {
    let body = solid(
        &polyline(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]),
        0.1,
        0.2,
        "$",
        29,
        UP,
        "$,$",
    );
    let mesh = mesh_of(&body, &opts()).expect("swept");
    // z = +x, x = F = +z, y = cross(z, x) = -y: XDim (0.1) is vertical, YDim (0.2) is across.
    assert_bounds(&mesh, [0.0, -0.1, -0.05], [3.0, 0.1, 0.05]);
    assert_vertex_set(
        &mesh,
        &segment_corners([0.0; 3], [3.0, 0.0, 0.0], UP, &rect(0.1, 0.2)),
    );
    assert!(
        close(mesh.signed_volume(), 0.1 * 0.2 * 3.0),
        "{}",
        mesh.signed_volume()
    );
    assert_eq!(mesh.triangles.len(), 12);
    assert_closed(&mesh);
}

#[test]
fn sloped_segment_as_rvt_rs_writes_it() {
    // A Revit brace: a 0.114 m square swept between two points with FixedReference +z and an
    // explicit identity Position.
    let a = [-0.383333, 0.0, 0.43044];
    let b = [0.383333, 0.0, 0.051088];
    let extra = format!(
        "{}\n#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCDIRECTION((0.,0.,1.));\n\
#42=IFCDIRECTION((1.,0.,0.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);",
        polyline(&[a, b])
    );
    let body = solid(&extra, 0.114, 0.114, "#43", 29, UP, "$,$");
    let mesh = mesh_of(&body, &opts()).expect("swept");
    assert_vertex_set(&mesh, &segment_corners(a, b, UP, &rect(0.114, 0.114)));
    let length = dot(sub(b, a), sub(b, a)).sqrt();
    assert!(close(mesh.signed_volume(), 0.114 * 0.114 * length));
    assert_closed(&mesh);
}

#[test]
fn two_segment_polyline_gives_two_closed_prisms() {
    let p = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 3.0, 0.0]];
    let body = solid(&polyline(&p), 0.2, 0.2, "$", 29, UP, "$,$");
    let mesh = mesh_of(&body, &opts()).expect("swept");
    let mut expected = segment_corners(p[0], p[1], UP, &rect(0.2, 0.2));
    expected.extend(segment_corners(p[1], p[2], UP, &rect(0.2, 0.2)));
    assert_vertex_set(&mesh, &expected);
    assert_eq!(mesh.triangles.len(), 24);
    assert!(
        close(mesh.signed_volume(), 0.04 * 5.0),
        "{}",
        mesh.signed_volume()
    );
}

#[test]
fn fixed_reference_along_the_segment_uses_any_perpendicular() {
    // A circle profile (radius 0.1, 16 sides) swept straight up with FixedReference +z.
    let body = format!(
        "{}\n#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCCIRCLEPROFILEDEF(.AREA.,$,#12,0.1);\n\
#17=IFCDIRECTION((0.,0.,1.));\n#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,$,#29,$,$,#17);",
        polyline(&[[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]])
    );
    let mesh = mesh_of(&body, &opts()).expect("swept");
    for p in &mesh.positions {
        assert!(
            close(p[0] * p[0] + p[1] * p[1], 0.01),
            "vertex {p:?} off the circle"
        );
        assert!(
            close(p[2], 0.0) || close(p[2], 2.0),
            "vertex {p:?} off the caps"
        );
    }
    let area = 8.0 * 0.01 * (std::f64::consts::PI / 8.0).sin();
    assert!(
        close(mesh.signed_volume(), area * 2.0),
        "{}",
        mesh.signed_volume()
    );
    assert_closed(&mesh);
}

#[test]
fn position_moves_and_rotates_the_swept_solid() {
    let extra = format!(
        "{}\n#40=IFCCARTESIANPOINT((10.,20.,30.));\n#41=IFCDIRECTION((0.,0.,1.));\n\
#42=IFCDIRECTION((0.,1.,0.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);",
        polyline(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]])
    );
    let body = solid(&extra, 0.1, 0.2, "#43", 29, UP, "$,$");
    let mesh = mesh_of(&body, &opts()).expect("swept");
    // Local (lx, ly, lz) -> (10 - ly, 20 + lx, 30 + lz).
    assert_bounds(&mesh, [9.9, 20.0, 29.95], [10.1, 23.0, 30.05]);
    assert!(close(mesh.signed_volume(), 0.06));
}

#[test]
fn millimetre_files_are_scaled() {
    let body = solid(
        &polyline(&[[0.0, 0.0, 0.0], [3000.0, 0.0, 0.0]]),
        100.0,
        200.0,
        "$",
        29,
        UP,
        "$,$",
    );
    let options = GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    };
    let mesh = mesh_of(&body, &options).expect("swept");
    assert_bounds(&mesh, [0.0, -0.1, -0.05], [3.0, 0.1, 0.05]);
    assert!(close(mesh.signed_volume(), 0.06));
}

#[test]
fn indexed_poly_curve_directrix() {
    let extra = "#40=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(3.,0.,0.)));\n\
#29=IFCINDEXEDPOLYCURVE(#40,$,$);";
    let body = solid(extra, 0.1, 0.2, "$", 29, UP, "$,$");
    let mesh = mesh_of(&body, &opts()).expect("swept");
    assert_vertex_set(
        &mesh,
        &segment_corners([0.0; 3], [3.0, 0.0, 0.0], UP, &rect(0.1, 0.2)),
    );
}

#[test]
fn trimmed_line_directrix() {
    let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCDIRECTION((1.,0.,0.));\n\
#42=IFCVECTOR(#41,1.);\n#43=IFCLINE(#40,#42);\n\
#29=IFCTRIMMEDCURVE(#43,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(3.)),.T.,.PARAMETER.);";
    let body = solid(extra, 0.1, 0.2, "$", 29, UP, "$,$");
    let mesh = mesh_of(&body, &opts()).expect("swept");
    assert_vertex_set(
        &mesh,
        &segment_corners([0.0; 3], [3.0, 0.0, 0.0], UP, &rect(0.1, 0.2)),
    );
}

#[test]
fn start_and_end_parameters_are_ignored() {
    let body = solid(
        &polyline(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]),
        0.1,
        0.2,
        "$",
        29,
        UP,
        "0.5,1.",
    );
    let mesh = mesh_of(&body, &opts()).expect("swept");
    assert_bounds(&mesh, [0.0, -0.1, -0.05], [3.0, 0.1, 0.05]);
}

#[test]
fn whole_circle_directrix_is_closed() {
    // Radius 1 in the xy plane, 8 sides: 8 chords of 2 sin(pi/8), each a closed prism.
    let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCAXIS2PLACEMENT3D(#40,$,$);\n\
#29=IFCCIRCLE(#41,1.);";
    let body = solid(extra, 0.1, 0.1, "$", 29, UP, "$,$");
    let options = GeomOptions {
        circle_segments: 8,
        ..GeomOptions::default()
    };
    let mesh = mesh_of(&body, &options).expect("swept");
    assert_eq!(mesh.triangles.len(), 8 * 12);
    let chord = 2.0 * (std::f64::consts::PI / 8.0).sin();
    assert!(
        close(mesh.signed_volume(), 0.01 * 8.0 * chord),
        "{}",
        mesh.signed_volume()
    );
}

#[test]
fn zero_length_directrix_gives_an_empty_mesh() {
    let body = solid(
        &polyline(&[[1.0, 1.0, 1.0], [1.0, 1.0, 1.0]]),
        0.1,
        0.2,
        "$",
        29,
        UP,
        "$,$",
    );
    let mesh = mesh_of(&body, &opts()).expect("an empty mesh, not an error");
    assert!(mesh.triangles.is_empty());
}

#[test]
fn concave_profile_is_capped_exactly() {
    // L-shaped outline of area 3, swept 1 m up with FixedReference +x: the placement is the
    // identity, so the solid is the L itself from z = 0 to 1.
    let body = format!(
        "{}\n#50=IFCCARTESIANPOINT((0.,0.));\n#51=IFCCARTESIANPOINT((2.,0.));\n\
#52=IFCCARTESIANPOINT((2.,1.));\n#53=IFCCARTESIANPOINT((1.,1.));\n\
#54=IFCCARTESIANPOINT((1.,2.));\n#55=IFCCARTESIANPOINT((0.,2.));\n\
#56=IFCPOLYLINE((#50,#51,#52,#53,#54,#55,#50));\n\
#13=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#56);\n#17=IFCDIRECTION((1.,0.,0.));\n\
#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,$,#29,$,$,#17);",
        polyline(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]])
    );
    let mesh = mesh_of(&body, &opts()).expect("swept");
    assert!(close(mesh.signed_volume(), 3.0), "{}", mesh.signed_volume());
    assert_bounds(&mesh, [0.0, 0.0, 0.0], [2.0, 2.0, 1.0]);
    assert_closed(&mesh);
}

#[test]
fn unsupported_directrix_names_its_type() {
    let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCCARTESIANPOINT((3.,0.,0.));\n\
#29=IFCBSPLINECURVEWITHKNOTS(1,(#40,#41),.UNSPECIFIED.,.F.,.F.,(2,2),(0.,1.),.UNSPECIFIED.);";
    let body = solid(extra, 0.1, 0.2, "$", 29, UP, "$,$");
    match mesh_of(&body, &opts()) {
        Err(GeomError::Unsupported(t, _)) => {
            assert!(t.eq_ignore_ascii_case("IFCBSPLINECURVEWITHKNOTS"), "{t}")
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn missing_fixed_reference_is_invalid() {
    let body = format!(
        "{}\n#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,0.1,0.2);\n\
#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,$,#29,$,$,$);",
        polyline(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]])
    );
    assert!(
        matches!(mesh_of(&body, &opts()), Err(GeomError::Invalid(18, _))),
        "{:?}",
        mesh_of(&body, &opts())
    );
}

#[test]
fn product_mesh_of_a_member() {
    let body = format!(
        "{}\n#1=IFCCARTESIANPOINT((5.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n#4=IFCCARTESIANPOINT((0.,0.,0.));\n\
#5=IFCAXIS2PLACEMENT3D(#4,$,$);\n\
#19=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#5,$);\n\
#20=IFCSHAPEREPRESENTATION(#19,'Body','AdvancedSweptSolid',(#18));\n\
#21=IFCPRODUCTDEFINITIONSHAPE($,$,(#20));\n\
#22=IFCMEMBER('0aaaaaaaaaaaaaaaaaaaaa',$,'brace',$,$,#3,#21,'132749',.BRACE.);",
        solid(
            &polyline(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]),
            0.1,
            0.2,
            "$",
            29,
            UP,
            "$,$"
        )
    );
    let mesh = product_mesh(&file(&body), 22, &opts())
        .expect("meshed")
        .expect("has geometry");
    assert_bounds(&mesh, [5.0, -0.1, -0.05], [8.0, 0.1, 0.05]);
}

// Outward orientation far from the origin (v0.4.1): the orientation decision is taken about a
// vertex of the mesh itself, so it holds wherever the mesh lies. A piece left inside-out
// changes the signed volume of the whole closed mesh by twice its own volume, so comparing
// that volume (taken about the mesh's first vertex, which stays accurate far out) with the
// expected total catches any inverted piece.

/// Offsets in general directions, up to tens of thousands of kilometres; the last is a
/// projected easting and northing in metres.
const FAR: [V3; 4] = [
    [1.0e6, 1.0e6, 1.0e6],
    [1_234_567.891, -2_345_678.9, 345_678.12],
    [-3.3e7, 2.1e7, 9.9e6],
    [452_000.25, 5_412_000.75, 12.5],
];

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn dist(a: V3, b: V3) -> f64 {
    let d = sub(b, a);
    dot(d, d).sqrt()
}

/// Signed volume about the mesh's first vertex. For a closed mesh it equals
/// `signed_volume()` in exact arithmetic, without the cancellation of the origin-based sum.
fn local_volume(mesh: &Mesh) -> f64 {
    let p = mesh.positions[0];
    mesh.triangles
        .iter()
        .map(|t| {
            let a = sub(mesh.positions[t[0] as usize], p);
            let b = sub(mesh.positions[t[1] as usize], p);
            let c = sub(mesh.positions[t[2] as usize], p);
            dot(a, cross(b, c))
        })
        .sum::<f64>()
        / 6.0
}

fn assert_outward_volume(mesh: &Mesh, expected: f64, what: &str) {
    assert!(!mesh.positions.is_empty(), "{what}: empty mesh");
    assert_closed(mesh);
    let v = local_volume(mesh);
    assert!(
        (v - expected).abs() <= 1e-6 * expected,
        "{what}: volume about a vertex {v}, expected {expected} (a piece is inside-out)"
    );
}

/// A bent three-point directrix starting at `o`.
fn far_directrix(o: V3) -> [V3; 3] {
    [o, add3(o, [0.3, 0.5, 0.8]), add3(o, [1.0, 0.2, 1.1])]
}

/// Area of the `circle_segments`-gon (16 by default) inscribed in a circle of radius `r`.
fn polygon16_area(r: f64) -> f64 {
    8.0 * r * r * (std::f64::consts::PI / 8.0).sin()
}

/// IFCCARTESIANPOINT #40 at `o`, a tilted IFCAXIS2PLACEMENT3D #43 there, and #44 = +z.
fn far_placement(o: V3) -> String {
    format!(
        "#40=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n#41=IFCDIRECTION((0.3,-0.2,0.93));\n\
#42=IFCDIRECTION((1.,0.5,0.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);\n\
#44=IFCDIRECTION((0.,0.,1.));",
        o[0], o[1], o[2]
    )
}

#[test]
fn far_from_the_origin_every_fixed_reference_prism_is_outward() {
    for o in FAR {
        let p = far_directrix(o);
        let body = solid(&polyline(&p), 0.2, 0.1, "$", 29, [0.2, -0.7, 0.1], "$,$");
        let mesh = mesh_of(&body, &opts()).expect("swept");
        assert_eq!(mesh.triangles.len(), 24, "offset {o:?}");
        let expected = 0.2 * 0.1 * (dist(p[0], p[1]) + dist(p[1], p[2]));
        assert_outward_volume(&mesh, expected, &format!("fixed reference at {o:?}"));
    }
}

#[test]
fn far_from_the_origin_a_positioned_fixed_reference_sweep_is_outward() {
    for o in FAR {
        let p = far_directrix([0.0; 3]);
        let body = format!(
            "{}\n{}",
            far_placement(o),
            solid(&polyline(&p), 0.2, 0.1, "#43", 29, [0.2, -0.7, 0.1], "$,$")
        );
        let mesh = mesh_of(&body, &opts()).expect("swept");
        let expected = 0.2 * 0.1 * (dist(p[0], p[1]) + dist(p[1], p[2]));
        assert_outward_volume(&mesh, expected, &format!("Position at {o:?}"));
    }
}

#[test]
fn far_from_the_origin_every_swept_disk_prism_is_outward() {
    for o in FAR {
        let p = far_directrix(o);
        let body = format!("{}\n#18=IFCSWEPTDISKSOLID(#29,0.05,$,$,$);", polyline(&p));
        let mesh = mesh_of(&body, &opts()).expect("swept disk");
        let expected = polygon16_area(0.05) * (dist(p[0], p[1]) + dist(p[1], p[2]));
        assert_outward_volume(&mesh, expected, &format!("swept disk at {o:?}"));
    }
}

#[test]
fn far_from_the_origin_extrusions_are_outward_for_either_profile_winding() {
    for o in FAR {
        // #13: the centred 0.2 x 0.1 rectangle; #50: the same area, wound clockwise.
        let common = format!(
            "#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,0.2,0.1);\n\
#51=IFCCARTESIANPOINT((0.,0.));\n#52=IFCCARTESIANPOINT((0.,0.1));\n\
#53=IFCCARTESIANPOINT((0.2,0.1));\n#54=IFCCARTESIANPOINT((0.2,0.));\n\
#55=IFCPOLYLINE((#51,#52,#53,#54,#51));\n\
#50=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#55);\n{}",
            far_placement(o)
        );
        for profile in ["#13", "#50"] {
            let body = format!("{common}\n#18=IFCEXTRUDEDAREASOLID({profile},#43,#44,0.5);");
            let mesh = mesh_of(&body, &opts()).expect("extruded");
            assert_outward_volume(&mesh, 0.01, &format!("extrusion of {profile} at {o:?}"));
        }
    }
}

#[test]
fn far_from_the_origin_cylinders_are_outward() {
    for o in FAR {
        let body = format!(
            "{}\n#18=IFCRIGHTCIRCULARCYLINDER(#43,0.3,0.05);",
            far_placement(o)
        );
        let mesh = mesh_of(&body, &opts()).expect("cylinder");
        let expected = polygon16_area(0.05) * 0.3;
        assert_outward_volume(&mesh, expected, &format!("cylinder at {o:?}"));
    }
}
