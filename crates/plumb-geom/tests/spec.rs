//! Independent acceptance suite for plumb-geom (geom-tester-A).
//!
//! Black-box tests against the public API only. Every expected value is derived
//! by hand from docs/ARCHITECTURE.md, section "plumb-geom". Models are inline IFC
//! text parsed with `plumb_step::StepFile::parse`. Floating point uses a relative
//! tolerance of 1e-9.

use std::collections::HashMap;
use std::f64::consts::PI;

use plumb_geom::{
    axis2_placement, item_mesh, placement_transform, product_mesh, product_meshes, profile_polygon,
    triangulate_polygon, GeomError, GeomOptions, Mesh, Vec3,
};
use plumb_step::{StepError, StepFile};

// ---------------------------------------------------------------------------
// Numeric helpers
// ---------------------------------------------------------------------------

const TOL: f64 = 1e-9;

fn assert_close(actual: f64, expected: f64, what: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= TOL * scale,
        "{what}: got {actual}, expected {expected}"
    );
}

fn assert_vec_close(actual: Vec3, expected: Vec3, what: &str) {
    for i in 0..3 {
        assert_close(actual[i], expected[i], what);
    }
}

/// Area of a regular n-gon inscribed in an ellipse with semi-axes a and b: n/2 * a * b * sin(2 pi / n).
fn ellipse_area(n: f64, a: f64, b: f64) -> f64 {
    n / 2.0 * a * b * (2.0 * PI / n).sin()
}

/// Area of the circle polygon: n/2 * r^2 * sin(2 pi / n).
fn circle_area(n: f64, r: f64) -> f64 {
    ellipse_area(n, r, r)
}

/// Signed shoelace area of a 2D polygon (positive when counter-clockwise).
fn shoelace(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    let mut sum = 0.0;
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    sum / 2.0
}

fn poly_bounds(p: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for q in p {
        for i in 0..2 {
            min[i] = min[i].min(q[i]);
            max[i] = max[i].max(q[i]);
        }
    }
    (min, max)
}

fn assert_poly_bounds(p: &[[f64; 2]], min: [f64; 2], max: [f64; 2]) {
    let (lo, hi) = poly_bounds(p);
    for i in 0..2 {
        assert_close(lo[i], min[i], "polygon min");
        assert_close(hi[i], max[i], "polygon max");
    }
}

fn assert_bounds(m: &Mesh, min: Vec3, max: Vec3) {
    let b = m.aabb();
    assert_vec_close(b.min, min, "aabb min");
    assert_vec_close(b.max, max, "aabb max");
}

// ---------------------------------------------------------------------------
// Mesh checks
// ---------------------------------------------------------------------------

/// Every directed edge of the welded mesh appears once, and its reverse also appears:
/// the surface is closed and consistently oriented.
fn assert_closed_manifold(m: &Mesh) {
    let mut key_to_id: HashMap<[i64; 3], usize> = HashMap::new();
    let mut welded = Vec::with_capacity(m.positions.len());
    for p in &m.positions {
        let k = [
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        ];
        let next = key_to_id.len();
        let id = *key_to_id.entry(k).or_insert(next);
        welded.push(id);
    }
    let mut edges: HashMap<(usize, usize), u32> = HashMap::new();
    for t in &m.triangles {
        let v = [
            welded[t[0] as usize],
            welded[t[1] as usize],
            welded[t[2] as usize],
        ];
        for i in 0..3 {
            *edges.entry((v[i], v[(i + 1) % 3])).or_insert(0) += 1;
        }
    }
    for (&(a, b), &count) in &edges {
        assert_eq!(count, 1, "directed edge {a}->{b} used {count} times");
        assert!(
            edges.contains_key(&(b, a)),
            "edge {a}->{b} has no opposite edge (open or misoriented surface)"
        );
    }
}

/// A closed solid is outward-oriented (positive signed volume) and closed.
fn assert_closed_solid(m: &Mesh) {
    assert!(!m.is_empty(), "mesh has no triangles");
    assert!(
        m.signed_volume() > 0.0,
        "closed solid must have positive signed volume, got {}",
        m.signed_volume()
    );
    assert_closed_manifold(m);
}

fn tri_signed_area(p: &[[f64; 2]], t: [u32; 3]) -> f64 {
    let a = p[t[0] as usize];
    let b = p[t[1] as usize];
    let c = p[t[2] as usize];
    0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
}

/// Triangles index valid points, each is counter-clockwise, and their areas sum to the polygon area.
fn assert_triangulation(p: &[[f64; 2]], expected_area: f64) {
    let tris = triangulate_polygon(p);
    assert!(!tris.is_empty(), "triangulation returned no triangles");
    let mut sum = 0.0;
    for t in &tris {
        for &i in t {
            assert!((i as usize) < p.len(), "index {i} out of range");
        }
        let a = tri_signed_area(p, *t);
        assert!(
            a > 1e-12,
            "triangle {t:?} is not counter-clockwise (signed area {a})"
        );
        sum += a;
    }
    assert_close(sum, expected_area, "sum of triangle areas");
}

// ---------------------------------------------------------------------------
// Model building helpers
// ---------------------------------------------------------------------------

fn parse_model_result(data: &str) -> Result<StepFile, StepError> {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('t.ifc','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes())
}

fn parse_model(data: &str) -> StepFile {
    parse_model_result(data).expect("test model must parse")
}

/// Sequential entity builder: ids are assigned in order starting at #1.
struct Doc {
    lines: Vec<String>,
    next: u64,
}

impl Doc {
    fn new() -> Doc {
        Doc {
            lines: Vec::new(),
            next: 1,
        }
    }

    fn add(&mut self, body: &str) -> u64 {
        let id = self.next;
        self.next += 1;
        self.lines.push(format!("#{id}={body};"));
        id
    }

    fn file(&self) -> StepFile {
        parse_model(&self.lines.join("\n"))
    }
}

/// Real literal (always has a decimal point or exponent).
fn r(x: f64) -> String {
    format!("{x:?}")
}

/// List of references: (#1,#2).
fn l(ids: &[u64]) -> String {
    let items: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", items.join(","))
}

fn opt(id: Option<u64>) -> String {
    match id {
        Some(i) => format!("#{i}"),
        None => "$".to_string(),
    }
}

fn pt3(d: &mut Doc, x: f64, y: f64, z: f64) -> u64 {
    d.add(&format!("IFCCARTESIANPOINT(({},{},{}))", r(x), r(y), r(z)))
}

fn pt2(d: &mut Doc, x: f64, y: f64) -> u64 {
    d.add(&format!("IFCCARTESIANPOINT(({},{}))", r(x), r(y)))
}

fn dir3(d: &mut Doc, v: [f64; 3]) -> u64 {
    d.add(&format!(
        "IFCDIRECTION(({},{},{}))",
        r(v[0]),
        r(v[1]),
        r(v[2])
    ))
}

fn dir2(d: &mut Doc, v: [f64; 2]) -> u64 {
    d.add(&format!("IFCDIRECTION(({},{}))", r(v[0]), r(v[1])))
}

fn place3(d: &mut Doc, loc: [f64; 3], axis: Option<[f64; 3]>, ref_dir: Option<[f64; 3]>) -> u64 {
    let loc = pt3(d, loc[0], loc[1], loc[2]);
    let a = axis.map(|v| dir3(d, v));
    let x = ref_dir.map(|v| dir3(d, v));
    d.add(&format!(
        "IFCAXIS2PLACEMENT3D(#{loc},{},{})",
        opt(a),
        opt(x)
    ))
}

fn place2(d: &mut Doc, loc: [f64; 2], ref_dir: Option<[f64; 2]>) -> u64 {
    let loc = pt2(d, loc[0], loc[1]);
    let x = ref_dir.map(|v| dir2(d, v));
    d.add(&format!("IFCAXIS2PLACEMENT2D(#{loc},{})", opt(x)))
}

fn local_placement(d: &mut Doc, rel: Option<u64>, axis: u64) -> u64 {
    d.add(&format!("IFCLOCALPLACEMENT({},#{axis})", opt(rel)))
}

fn rect_profile(d: &mut Doc, x: f64, y: f64, pos: Option<u64>) -> u64 {
    d.add(&format!(
        "IFCRECTANGLEPROFILEDEF(.AREA.,$,{},{},{})",
        opt(pos),
        r(x),
        r(y)
    ))
}

fn circle_profile(d: &mut Doc, radius: f64, pos: Option<u64>) -> u64 {
    d.add(&format!(
        "IFCCIRCLEPROFILEDEF(.AREA.,$,{},{})",
        opt(pos),
        r(radius)
    ))
}

fn coord_list2(d: &mut Doc, pts: &[[f64; 2]]) -> u64 {
    let items: Vec<String> = pts
        .iter()
        .map(|p| format!("({},{})", r(p[0]), r(p[1])))
        .collect();
    d.add(&format!("IFCCARTESIANPOINTLIST2D(({}))", items.join(",")))
}

fn coord_list3(d: &mut Doc, pts: &[[f64; 3]]) -> u64 {
    let items: Vec<String> = pts
        .iter()
        .map(|p| format!("({},{},{})", r(p[0]), r(p[1]), r(p[2])))
        .collect();
    d.add(&format!("IFCCARTESIANPOINTLIST3D(({}))", items.join(",")))
}

/// IFCPOLYLINE through 2D points.
fn polyline_curve(d: &mut Doc, pts: &[[f64; 2]]) -> u64 {
    let mut ids = Vec::new();
    for p in pts {
        ids.push(pt2(d, p[0], p[1]));
    }
    d.add(&format!("IFCPOLYLINE({})", l(&ids)))
}

fn arbitrary_profile(d: &mut Doc, curve: u64) -> u64 {
    d.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve})"))
}

fn polyline_profile(d: &mut Doc, pts: &[[f64; 2]]) -> u64 {
    let c = polyline_curve(d, pts);
    arbitrary_profile(d, c)
}

fn extrude(d: &mut Doc, profile: u64, pos: Option<u64>, dir: [f64; 3], depth: f64) -> u64 {
    let dr = dir3(d, dir);
    d.add(&format!(
        "IFCEXTRUDEDAREASOLID(#{profile},{},#{dr},{})",
        opt(pos),
        r(depth)
    ))
}

fn bbox_item(d: &mut Doc, corner: [f64; 3], dims: [f64; 3]) -> u64 {
    let c = pt3(d, corner[0], corner[1], corner[2]);
    d.add(&format!(
        "IFCBOUNDINGBOX(#{c},{},{},{})",
        r(dims[0]),
        r(dims[1]),
        r(dims[2])
    ))
}

/// Unit-origin box of the given dimensions (corner at the origin).
fn box_at_origin(d: &mut Doc, dims: [f64; 3]) -> u64 {
    bbox_item(d, [0.0; 3], dims)
}

fn shape_rep(d: &mut Doc, ident: &str, rtype: &str, items: &[u64]) -> u64 {
    d.add(&format!(
        "IFCSHAPEREPRESENTATION($,'{ident}','{rtype}',{})",
        l(items)
    ))
}

fn pds(d: &mut Doc, reps: &[u64]) -> u64 {
    d.add(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,{})", l(reps)))
}

fn product(d: &mut Doc, placement: Option<u64>, shape: Option<u64>) -> u64 {
    d.add(&format!(
        "IFCWALL('0',$,$,$,$,{},{},$)",
        opt(placement),
        opt(shape)
    ))
}

/// Outward-oriented faces of a prism over a counter-clockwise 2D polygon, height h.
/// `bound` is the face-bound type; `flip` writes the bottom loop in forward order with `.F.`.
fn prism_faces(d: &mut Doc, pts: &[[f64; 2]], h: f64, bound: &str, flip: bool) -> Vec<u64> {
    let n = pts.len();
    let mut bot = Vec::new();
    let mut top = Vec::new();
    for p in pts {
        bot.push(pt3(d, p[0], p[1], 0.0));
    }
    for p in pts {
        top.push(pt3(d, p[0], p[1], h));
    }
    let mut faces = Vec::new();
    // Bottom faces down (-z): reversed loop with .T., or forward loop with .F. when flipped.
    if flip {
        faces.push(face(d, &bot, bound, ".F."));
    } else {
        let rev: Vec<u64> = bot.iter().rev().copied().collect();
        faces.push(face(d, &rev, bound, ".T."));
    }
    faces.push(face(d, &top, bound, ".T."));
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push(face(d, &[bot[i], bot[j], top[j], top[i]], bound, ".T."));
    }
    faces
}

fn face(d: &mut Doc, pts: &[u64], bound: &str, orient: &str) -> u64 {
    let lp = d.add(&format!("IFCPOLYLOOP({})", l(pts)));
    let b = d.add(&format!("{bound}(#{lp},{orient})"));
    d.add(&format!("IFCFACE({})", l(&[b])))
}

fn shell(d: &mut Doc, faces: &[u64]) -> u64 {
    d.add(&format!("IFCCLOSEDSHELL({})", l(faces)))
}

fn prism_shell(d: &mut Doc, pts: &[[f64; 2]], h: f64, bound: &str, flip: bool) -> u64 {
    let faces = prism_faces(d, pts, h, bound, flip);
    shell(d, &faces)
}

const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
const L_SHAPE: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [2.0, 0.0],
    [2.0, 1.0],
    [1.0, 1.0],
    [1.0, 2.0],
    [0.0, 2.0],
];

/// Cube [0,2]^3 as 8 points (1-based indices in CUBE_FACES).
const CUBE_POINTS: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [2.0, 0.0, 0.0],
    [2.0, 2.0, 0.0],
    [0.0, 2.0, 0.0],
    [0.0, 0.0, 2.0],
    [2.0, 0.0, 2.0],
    [2.0, 2.0, 2.0],
    [0.0, 2.0, 2.0],
];
/// Outward-oriented (counter-clockwise seen from outside) quads, 1-based.
const CUBE_FACES: [[u64; 4]; 6] = [
    [1, 4, 3, 2],
    [5, 6, 7, 8],
    [1, 2, 6, 5],
    [4, 8, 7, 3],
    [1, 5, 8, 4],
    [2, 3, 7, 6],
];

fn must_item(f: &StepFile, id: u64, o: &GeomOptions) -> Mesh {
    item_mesh(f, id, o).unwrap_or_else(|e| panic!("item #{id} should mesh: {e}"))
}

fn must_product(f: &StepFile, id: u64, o: &GeomOptions) -> Option<Mesh> {
    product_mesh(f, id, o).unwrap_or_else(|e| panic!("product #{id} should mesh: {e}"))
}

fn opts() -> GeomOptions {
    GeomOptions::default()
}

fn opts_seg(circle_segments: u32) -> GeomOptions {
    GeomOptions {
        circle_segments,
        ..GeomOptions::default()
    }
}

fn mm() -> GeomOptions {
    GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    }
}

fn z_chain(d: &mut Doc, n: usize) -> u64 {
    let mut rel: Option<u64> = None;
    let mut last = 0;
    for _ in 0..n {
        let ax = place3(d, [0.0, 0.0, 1.0], None, None);
        last = local_placement(d, rel, ax);
        rel = Some(last);
    }
    last
}

// ===========================================================================
// Placements: axis2_placement
// ===========================================================================

#[test]
fn axis2_3d_location_only_gives_identity_rotation() {
    // Location (1,2,3); z = [0,0,1], x = [1,0,0], y = cross(z,x) = [0,1,0].
    let mut d = Doc::new();
    let p = place3(&mut d, [1.0, 2.0, 3.0], None, None);
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [1.0, 2.0, 3.0], "origin");
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0], "x");
    assert_vec_close(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0], "y");
    assert_vec_close(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0], "z");
}

#[test]
fn axis2_3d_refdirection_y_axis_is_right_handed_cross_product() {
    // Axis [0,0,1], RefDirection [0,1,0]: x = [0,1,0], y = cross([0,0,1],[0,1,0]) = [-1,0,0].
    let mut d = Doc::new();
    let p = place3(
        &mut d,
        [0.0; 3],
        Some([0.0, 0.0, 1.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0], "x");
    assert_vec_close(m.transform_vector([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0], "y");
    assert_vec_close(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0], "z");
}

#[test]
fn axis2_3d_nonorthogonal_refdirection_is_orthogonalised_and_axis_normalised() {
    // Axis [0,0,2] normalises to z = [0,0,1]. x0 = [1,0,1]; x = x0 - dot(x0,z) z = [1,0,0].
    let mut d = Doc::new();
    let p = place3(
        &mut d,
        [0.0; 3],
        Some([0.0, 0.0, 2.0]),
        Some([1.0, 0.0, 1.0]),
    );
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0], "x");
    assert_vec_close(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0], "y");
    assert_vec_close(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0], "z");
}

#[test]
fn axis2_3d_tilted_axis_builds_orthonormal_frame() {
    // Axis [1,0,0] => z = [1,0,0]; RefDirection [0,1,0] is already perpendicular, x = [0,1,0];
    // y = cross(z,x) = [0,0,1]. Local z maps to world x, local x to world y, local y to world z.
    let mut d = Doc::new();
    let p = place3(
        &mut d,
        [0.0; 3],
        Some([1.0, 0.0, 0.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    assert_vec_close(m.transform_vector([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0], "z");
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0], "x");
    assert_vec_close(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 0.0, 1.0], "y");
}

#[test]
fn axis2_3d_location_is_scaled_but_directions_are_not() {
    // Location (1000,0,0) mm with length_scale 0.001 gives origin (1,0,0) m; the unit x axis stays unit.
    let mut d = Doc::new();
    let p = place3(&mut d, [1000.0, 0.0, 0.0], None, None);
    let f = d.file();
    let m = axis2_placement(&f, p, &mm()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [1.0, 0.0, 0.0], "origin");
    assert_vec_close(
        m.transform_vector([1.0, 0.0, 0.0]),
        [1.0, 0.0, 0.0],
        "unit x",
    );
}

#[test]
fn axis2_2d_location_and_refdirection_lie_in_plane_z_zero() {
    // 2D placement: z = [0,0,1], RefDirection (0,1) gives x = [0,1,0], y = [-1,0,0]; origin (2,3,0).
    let mut d = Doc::new();
    let p = place2(&mut d, [2.0, 3.0], Some([0.0, 1.0]));
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [2.0, 3.0, 0.0], "origin");
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0], "x");
    assert_vec_close(m.transform_vector([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0], "y");
}

#[test]
fn axis2_direction_with_two_ratios_has_zero_z() {
    // IFCDIRECTION((1,1)) means [1,1,0]; normalised x = [1/sqrt2, 1/sqrt2, 0].
    let mut d = Doc::new();
    let rd = d.add("IFCDIRECTION((1.0,1.0))");
    let loc = pt3(&mut d, 0.0, 0.0, 0.0);
    let p = d.add(&format!("IFCAXIS2PLACEMENT3D(#{loc},$,#{rd})"));
    let f = d.file();
    let m = axis2_placement(&f, p, &opts()).expect("placement");
    let s = 1.0 / 2f64.sqrt();
    assert_vec_close(m.transform_vector([1.0, 0.0, 0.0]), [s, s, 0.0], "x");
}

#[test]
fn axis2_missing_entity_is_missing_error() {
    let f = parse_model("#1=IFCCARTESIANPOINT((0.0,0.0,0.0));");
    let err = axis2_placement(&f, 999, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn axis2_point_with_one_coordinate_is_invalid() {
    // IFCCARTESIANPOINT takes 2 or 3 numbers; one number is malformed.
    let mut d = Doc::new();
    let loc = d.add("IFCCARTESIANPOINT((1.0))");
    let p = d.add(&format!("IFCAXIS2PLACEMENT3D(#{loc},$,$)"));
    let f = d.file();
    let err = axis2_placement(&f, p, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Invalid(_, _)), "got {err:?}");
}

// ===========================================================================
// Placements: placement_transform (IFCLOCALPLACEMENT chains)
// ===========================================================================

#[test]
fn local_placement_without_parent_is_its_own_axis_placement() {
    // PlacementRelTo $ means identity parent: origin (4,0,0).
    let mut d = Doc::new();
    let ax = place3(&mut d, [4.0, 0.0, 0.0], None, None);
    let lp = local_placement(&mut d, None, ax);
    let f = d.file();
    let m = placement_transform(&f, lp, &opts()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [4.0, 0.0, 0.0], "origin");
}

#[test]
fn local_placement_child_of_90_degree_rotation_in_millimetres() {
    // Parent: rotation +90 deg about z (x -> +y). Child: translation (1000,0,0) mm = (1,0,0) m in parent space.
    // Child origin = parent(1,0,0) = (0,1,0). Child local (1,0,0) is parent-space (2,0,0) = (0,2,0).
    let mut d = Doc::new();
    let pax = place3(
        &mut d,
        [0.0; 3],
        Some([0.0, 0.0, 1.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let parent = local_placement(&mut d, None, pax);
    let cax = place3(&mut d, [1000.0, 0.0, 0.0], None, None);
    let child = local_placement(&mut d, Some(parent), cax);
    let f = d.file();
    let m = placement_transform(&f, child, &mm()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [0.0, 1.0, 0.0], "origin");
    assert_vec_close(
        m.transform_point([1.0, 0.0, 0.0]),
        [0.0, 2.0, 0.0],
        "local x point",
    );
}

#[test]
fn local_placement_child_location_is_rotated_by_parent() {
    // Parent rotation R: x->(0,1,0), y->(-1,0,0). Child location (0,1,0) m is parent-space,
    // so origin = R*(0,1,0) = (-1,0,0). Child local x direction is R*(1,0,0) = (0,1,0).
    let mut d = Doc::new();
    let pax = place3(
        &mut d,
        [0.0; 3],
        Some([0.0, 0.0, 1.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let parent = local_placement(&mut d, None, pax);
    let cax = place3(&mut d, [0.0, 1000.0, 0.0], None, None);
    let child = local_placement(&mut d, Some(parent), cax);
    let f = d.file();
    let m = placement_transform(&f, child, &mm()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [-1.0, 0.0, 0.0], "origin");
    assert_vec_close(
        m.transform_vector([1.0, 0.0, 0.0]),
        [0.0, 1.0, 0.0],
        "x direction",
    );
}

#[test]
fn local_placement_three_levels_accumulate_offsets() {
    // z offsets 1 + 2 + 3 = 6 (metres, default scale).
    let mut d = Doc::new();
    let a1 = place3(&mut d, [0.0, 0.0, 1.0], None, None);
    let p1 = local_placement(&mut d, None, a1);
    let a2 = place3(&mut d, [0.0, 0.0, 2.0], None, None);
    let p2 = local_placement(&mut d, Some(p1), a2);
    let a3 = place3(&mut d, [0.0, 0.0, 3.0], None, None);
    let p3 = local_placement(&mut d, Some(p2), a3);
    let f = d.file();
    let m = placement_transform(&f, p3, &opts()).expect("placement");
    assert_vec_close(m.transform_point([0.0; 3]), [0.0, 0.0, 6.0], "origin");
}

#[test]
fn local_placement_chain_of_ten_is_accepted() {
    // Ten links of 1 m in z give origin z = 10.
    let mut d = Doc::new();
    let last = z_chain(&mut d, 10);
    let f = d.file();
    let m = placement_transform(&f, last, &opts()).expect("depth 10 is within limit");
    assert_vec_close(m.transform_point([0.0; 3]), [0.0, 0.0, 10.0], "origin");
}

#[test]
fn local_placement_chain_deeper_than_64_is_invalid() {
    // 70 nested placements exceed the documented depth limit of 64.
    let mut d = Doc::new();
    let last = z_chain(&mut d, 70);
    let f = d.file();
    let err = placement_transform(&f, last, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Invalid(_, _)), "got {err:?}");
}

#[test]
fn grid_placement_is_unsupported_and_names_the_type() {
    let mut d = Doc::new();
    let g = d.add("IFCGRIDPLACEMENT($,$)");
    let f = d.file();
    let err = placement_transform(&f, g, &opts()).expect_err("must fail");
    match err {
        GeomError::Unsupported(name, _) => assert_eq!(name, "IFCGRIDPLACEMENT"),
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn placement_transform_missing_placement_is_missing() {
    let f = parse_model("#1=IFCCARTESIANPOINT((0.0,0.0,0.0));");
    let err = placement_transform(&f, 999, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn local_placement_missing_axis_is_missing() {
    let mut d = Doc::new();
    let lp = local_placement(&mut d, None, 999);
    let f = d.file();
    let err = placement_transform(&f, lp, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn local_placement_missing_parent_is_missing() {
    let mut d = Doc::new();
    let ax = place3(&mut d, [1.0, 0.0, 0.0], None, None);
    let lp = local_placement(&mut d, Some(999), ax);
    let f = d.file();
    let err = placement_transform(&f, lp, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

// ===========================================================================
// Profiles
// ===========================================================================

#[test]
fn rectangle_profile_area_is_xdim_times_ydim_and_ccw_centred() {
    // XDim 2, YDim 3: area 6, corners at (+-1, +-1.5).
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("rectangle");
    assert_close(shoelace(&poly), 6.0, "area");
    assert!(shoelace(&poly) > 0.0, "outline must be counter-clockwise");
    assert_poly_bounds(&poly, [-1.0, -1.5], [1.0, 1.5]);
}

#[test]
fn rectangle_profile_with_position_is_rotated_and_translated() {
    // Position: origin (5,0), RefDirection (0,1) => x-axis (0,1), y-axis (-1,0).
    // Local (a,b) maps to (5-b, a): a in [-1,1] gives y in [-1,1]; b in [-1.5,1.5] gives x in [3.5,6.5].
    let mut d = Doc::new();
    let pos = place2(&mut d, [5.0, 0.0], Some([0.0, 1.0]));
    let p = rect_profile(&mut d, 2.0, 3.0, Some(pos));
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("rectangle");
    assert_close(shoelace(&poly), 6.0, "area");
    assert!(
        shoelace(&poly) > 0.0,
        "still counter-clockwise after rotation"
    );
    assert_poly_bounds(&poly, [3.5, -1.0], [6.5, 1.0]);
}

#[test]
fn rounded_rectangle_profile_uses_outer_rectangle() {
    // Rounding is ignored: outer rectangle 2 x 3 has area 6.
    let mut d = Doc::new();
    let p = d.add("IFCROUNDEDRECTANGLEPROFILEDEF(.AREA.,$,$,2.0,3.0,0.5)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("rounded rectangle");
    assert_close(shoelace(&poly), 6.0, "outer area");
}

#[test]
fn hollow_rectangle_profile_ignores_the_hole() {
    // Outer rectangle 2 x 3 = 6; WallThickness 0.25 does not reduce the outline.
    let mut d = Doc::new();
    let p = d.add("IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,$,$,2.0,3.0,0.25,$)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("hollow rectangle");
    assert_close(shoelace(&poly), 6.0, "outer area");
}

#[test]
fn circle_profile_area_matches_16_gon_formula() {
    // n = 16, r = 1: 16/2 * 1 * sin(2 pi / 16) = 8 sin(22.5 deg) = 3.0614674589...
    let mut d = Doc::new();
    let p = circle_profile(&mut d, 1.0, None);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("circle");
    assert_eq!(poly.len(), 16, "default circle_segments is 16");
    assert_close(shoelace(&poly), circle_area(16.0, 1.0), "area");
    assert_close(
        circle_area(16.0, 1.0),
        3.061_467_458_920_718,
        "formula value",
    );
}

#[test]
fn circle_profile_first_vertex_on_positive_x_and_ccw() {
    // First vertex at angle 0: (r, 0). Outline is counter-clockwise.
    let mut d = Doc::new();
    let p = circle_profile(&mut d, 2.0, None);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("circle");
    assert_close(poly[0][0], 2.0, "first vertex x");
    assert_close(poly[0][1], 0.0, "first vertex y");
    assert!(shoelace(&poly) > 0.0, "counter-clockwise");
}

#[test]
fn circle_profile_respects_circle_segments_option() {
    // n = 8, r = 1: 4 * sin(pi/4) = 2 sqrt 2.
    let mut d = Doc::new();
    let p = circle_profile(&mut d, 1.0, None);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts_seg(8)).expect("circle");
    assert_eq!(poly.len(), 8, "eight vertices for circle_segments 8");
    assert_close(shoelace(&poly), 2.0 * 2f64.sqrt(), "area");
}

#[test]
fn circle_profile_radius_is_scaled_to_metres() {
    // Radius 500 mm -> 0.5 m, area = circle_area(16, 0.5).
    let mut d = Doc::new();
    let p = circle_profile(&mut d, 500.0, None);
    let f = d.file();
    let poly = profile_polygon(&f, p, &mm()).expect("circle");
    assert_close(shoelace(&poly), circle_area(16.0, 0.5), "area");
}

#[test]
fn hollow_circle_profile_is_outer_circle_only() {
    // Radius 1, wall thickness 0.1: outer circle only.
    let mut d = Doc::new();
    let p = d.add("IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,$,1.0,0.1)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("hollow circle");
    assert_close(shoelace(&poly), circle_area(16.0, 1.0), "outer area");
}

#[test]
fn ellipse_profile_area_and_axis_extent() {
    // Semi-axes 2 (x) and 0.5 (y), n = 16: area = 8 * 2 * 0.5 * sin(22.5 deg).
    // Angles 0, 90, 180, 270 are sampled, so extents are exactly x in [-2,2], y in [-0.5,0.5].
    let mut d = Doc::new();
    let p = d.add("IFCELLIPSEPROFILEDEF(.AREA.,$,$,2.0,0.5)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("ellipse");
    assert_close(shoelace(&poly), ellipse_area(16.0, 2.0, 0.5), "area");
    assert_poly_bounds(&poly, [-2.0, -0.5], [2.0, 0.5]);
}

#[test]
fn i_shape_profile_area_is_flanges_plus_web() {
    // B 2, D 4, tw 0.5, tf 0.25: 2*B*tf + (D-2tf)*tw = 1 + 1.75 = 2.75.
    let mut d = Doc::new();
    let p = d.add("IFCISHAPEPROFILEDEF(.AREA.,$,$,2.0,4.0,0.5,0.25)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("I-shape");
    assert_close(shoelace(&poly), 2.75, "area");
    assert!(shoelace(&poly) > 0.0, "counter-clockwise");
}

#[test]
fn i_shape_profile_is_centred_on_its_bounding_box() {
    // Overall width 2 and depth 4 centred on the origin.
    let mut d = Doc::new();
    let p = d.add("IFCISHAPEPROFILEDEF(.AREA.,$,$,2.0,4.0,0.5,0.25)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("I-shape");
    assert_poly_bounds(&poly, [-1.0, -2.0], [1.0, 2.0]);
}

#[test]
fn i_shape_profile_in_millimetres_gives_metre_area() {
    // The same I-shape in mm: 2000 x 4000 mm, web 500 mm, flange 250 mm => 2.75 m^2.
    let mut d = Doc::new();
    let p = d.add("IFCISHAPEPROFILEDEF(.AREA.,$,$,2000.0,4000.0,500.0,250.0)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &mm()).expect("I-shape");
    assert_close(shoelace(&poly), 2.75, "area in m^2");
    assert_poly_bounds(&poly, [-1.0, -2.0], [1.0, 2.0]);
}

#[test]
fn l_shape_profile_area_and_centred_bounds() {
    // Depth 3, width 2, thickness 0.5: d*t + (w-t)*t = 1.5 + 0.75 = 2.25.
    let mut d = Doc::new();
    let p = d.add("IFCLSHAPEPROFILEDEF(.AREA.,$,$,3.0,2.0,0.5)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("L-shape");
    assert_close(shoelace(&poly), 2.25, "area");
    assert_poly_bounds(&poly, [-1.0, -1.5], [1.0, 1.5]);
}

#[test]
fn l_shape_profile_width_null_defaults_to_depth() {
    // Width $ = Depth = 3: area = 3*0.5 + (3-0.5)*0.5 = 1.5 + 1.25 = 2.75.
    let mut d = Doc::new();
    let p = d.add("IFCLSHAPEPROFILEDEF(.AREA.,$,$,3.0,$,0.5)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("L-shape");
    assert_close(shoelace(&poly), 2.75, "area");
}

#[test]
fn t_shape_profile_area() {
    // Depth 3, flange width 2, web 0.5, flange 0.25: bf*tf + (d-tf)*tw = 0.5 + 1.375 = 1.875.
    let mut d = Doc::new();
    let p = d.add("IFCTSHAPEPROFILEDEF(.AREA.,$,$,3.0,2.0,0.5,0.25)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("T-shape");
    assert_close(shoelace(&poly), 1.875, "area");
    assert_poly_bounds(&poly, [-1.0, -1.5], [1.0, 1.5]);
}

#[test]
fn u_shape_profile_area() {
    // Depth 3, flange width 2, web 0.5, flange 0.25: 2*bf*tf + (d-2tf)*tw = 1 + 1.25 = 2.25.
    let mut d = Doc::new();
    let p = d.add("IFCUSHAPEPROFILEDEF(.AREA.,$,$,3.0,2.0,0.5,0.25)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("U-shape");
    assert_close(shoelace(&poly), 2.25, "area");
    assert_poly_bounds(&poly, [-1.0, -1.5], [1.0, 1.5]);
}

#[test]
fn c_shape_profile_bounds_are_width_by_depth_centred() {
    // Width 2 (x extent), depth 3 (y extent); lips point inwards, so the box is 2 x 3.
    let mut d = Doc::new();
    let p = d.add("IFCCSHAPEPROFILEDEF(.AREA.,$,$,3.0,2.0,0.25,0.5)");
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("C-shape");
    assert!(shoelace(&poly) > 0.0, "counter-clockwise");
    assert_poly_bounds(&poly, [-1.0, -1.5], [1.0, 1.5]);
}

#[test]
fn arbitrary_polyline_profile_area_with_repeated_closing_point() {
    // Square 2 x 2 given with the first point repeated at the end: area 4.
    let mut d = Doc::new();
    let p = polyline_profile(
        &mut d,
        &[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0], [0.0, 0.0]],
    );
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("arbitrary profile");
    assert_close(shoelace(&poly), 4.0, "area");
}

#[test]
fn arbitrary_profile_clockwise_outline_is_returned_counter_clockwise() {
    // Clockwise square: returned polygon must be counter-clockwise with area 4.
    let mut d = Doc::new();
    let p = polyline_profile(&mut d, &[[0.0, 0.0], [0.0, 2.0], [2.0, 2.0], [2.0, 0.0]]);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("arbitrary profile");
    assert!(shoelace(&poly) > 0.0, "must be counter-clockwise");
    assert_close(shoelace(&poly), 4.0, "area");
}

#[test]
fn arbitrary_profile_with_voids_uses_outer_curve_only() {
    // Outer square area 4; the inner square (area 0.25) is ignored.
    let mut d = Doc::new();
    let outer = polyline_curve(&mut d, &[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]);
    let inner = polyline_curve(&mut d, &[[0.5, 0.5], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0]]);
    let p = d.add(&format!(
        "IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{outer},{})",
        l(&[inner])
    ));
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("profile with voids");
    assert_close(shoelace(&poly), 4.0, "outer area");
}

#[test]
fn indexed_poly_curve_without_segments_follows_point_order() {
    // Points (0,0),(4,0),(4,2),(0,2) in order, Segments $: area 8.
    let mut d = Doc::new();
    let cl = coord_list2(&mut d, &[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]]);
    let curve = d.add(&format!("IFCINDEXEDPOLYCURVE(#{cl},$,.F.)"));
    let p = arbitrary_profile(&mut d, curve);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("indexed polycurve");
    assert_close(shoelace(&poly), 8.0, "area");
}

#[test]
fn indexed_poly_curve_with_explicit_line_segments() {
    // The same square with IFCLINEINDEX segments (1,2),(2,3),(3,4),(4,1): area 8.
    let mut d = Doc::new();
    let cl = coord_list2(&mut d, &[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]]);
    let curve = d.add(&format!(
        "IFCINDEXEDPOLYCURVE(#{cl},(IFCLINEINDEX((1,2)),IFCLINEINDEX((2,3)),IFCLINEINDEX((3,4)),IFCLINEINDEX((4,1))),.F.)"
    ));
    let p = arbitrary_profile(&mut d, curve);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("indexed polycurve");
    assert_close(shoelace(&poly), 8.0, "area");
}

#[test]
fn indexed_poly_curve_arc_is_sampled_close_to_half_disc() {
    // Arc through (1,0),(0,1),(-1,0) is a unit semicircle; the closing line runs back along the x axis.
    // Area is pi/2 = 1.5708. With circle_segments 64 the arc has about 16 segments, so the
    // inscribed polygon area is 8 sin(pi/16) = 1.5612 (about 0.6 percent low). Tolerance 2 percent.
    let mut d = Doc::new();
    let cl = coord_list2(&mut d, &[[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]]);
    let curve = d.add(&format!(
        "IFCINDEXEDPOLYCURVE(#{cl},(IFCARCINDEX((1,2,3)),IFCLINEINDEX((3,1))),.F.)"
    ));
    let p = arbitrary_profile(&mut d, curve);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts_seg(64)).expect("arc profile");
    let area = shoelace(&poly);
    assert!(
        (area - PI / 2.0).abs() <= 0.02 * PI / 2.0,
        "half-disc area {area} not within 2 percent of pi/2"
    );
}

#[test]
fn composite_curve_reverses_segment_with_same_sense_false() {
    // Segment 1: (0,0)->(4,0)->(4,2). Segment 2 is (0,2)->(4,2) with SameSense .F., so it runs
    // (4,2)->(0,2). Outline area 8. Ignoring SameSense would make a self-intersecting outline.
    let mut d = Doc::new();
    let pl1 = polyline_curve(&mut d, &[[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]]);
    let s1 = d.add(&format!(
        "IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#{pl1})"
    ));
    let pl2 = polyline_curve(&mut d, &[[0.0, 2.0], [4.0, 2.0]]);
    let s2 = d.add(&format!(
        "IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#{pl2})"
    ));
    let cc = d.add(&format!("IFCCOMPOSITECURVE({},.F.)", l(&[s1, s2])));
    let p = arbitrary_profile(&mut d, cc);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("composite curve");
    assert_close(shoelace(&poly), 8.0, "area");
}

#[test]
fn composite_curve_with_circle_segment_is_the_full_circle() {
    // v0.3: a full IFCCIRCLE is a valid composite parent; the profile is its 16-gon.
    let mut d = Doc::new();
    let pos = place2(&mut d, [0.0, 0.0], None);
    let circ = d.add(&format!("IFCCIRCLE(#{pos},1.0)"));
    let seg = d.add(&format!(
        "IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#{circ})"
    ));
    let cc = d.add(&format!("IFCCOMPOSITECURVE({},.F.)", l(&[seg])));
    let p = arbitrary_profile(&mut d, cc);
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("a full circle is a valid composite parent");
    assert_eq!(poly.len(), 16);
    assert_close(shoelace(&poly), circle_area(16.0, 1.0), "area");
}

#[test]
fn derived_profile_applies_scale_and_origin_to_parent() {
    // Parent 2 x 3 rectangle, operator Scale 2 and LocalOrigin (10,0).
    // Area 6 * 2^2 = 24. x in [-2,2] + 10 = [8,12]; y in [-3,3].
    let mut d = Doc::new();
    let parent = rect_profile(&mut d, 2.0, 3.0, None);
    let origin = pt2(&mut d, 10.0, 0.0);
    let op = d.add(&format!(
        "IFCCARTESIANTRANSFORMATIONOPERATOR2D($,$,#{origin},2.0)"
    ));
    let p = d.add(&format!("IFCDERIVEDPROFILEDEF(.AREA.,$,#{parent},#{op})"));
    let f = d.file();
    let poly = profile_polygon(&f, p, &opts()).expect("derived profile");
    assert_close(shoelace(&poly), 24.0, "area");
    assert_poly_bounds(&poly, [8.0, -3.0], [12.0, 3.0]);
}

#[test]
fn derived_profile_in_millimetres_scales_origin_and_parent() {
    // Parent 2000 x 3000 mm = 2 x 3 m; origin (10000,0) mm = (10,0) m; Scale 2. Same result as above.
    let mut d = Doc::new();
    let parent = rect_profile(&mut d, 2000.0, 3000.0, None);
    let origin = pt2(&mut d, 10000.0, 0.0);
    let op = d.add(&format!(
        "IFCCARTESIANTRANSFORMATIONOPERATOR2D($,$,#{origin},2.0)"
    ));
    let p = d.add(&format!("IFCDERIVEDPROFILEDEF(.AREA.,$,#{parent},#{op})"));
    let f = d.file();
    let poly = profile_polygon(&f, p, &mm()).expect("derived profile");
    assert_close(shoelace(&poly), 24.0, "area");
    assert_poly_bounds(&poly, [8.0, -3.0], [12.0, 3.0]);
}

// ===========================================================================
// Extruded area solids
// ===========================================================================

#[test]
fn extruded_rectangle_volume_and_bounds() {
    // 2 x 3 profile swept 4 along +z: volume 24, bounds [-1,-1.5,0] to [1,1.5,4].
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 4.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 24.0, "volume");
    assert_bounds(&m, [-1.0, -1.5, 0.0], [1.0, 1.5, 4.0]);
}

#[test]
fn extruded_rectangle_surface_area() {
    // Caps 2 * 6 = 12; sides perimeter 10 * height 4 = 40. Total 52.
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 4.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.surface_area(), 52.0, "surface area");
}

#[test]
fn extruded_rectangle_is_closed_outward_solid() {
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 4.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_closed_solid(&m);
}

#[test]
fn extruded_rectangle_in_millimetres_gives_metre_volume() {
    // 2000 x 3000 x 4000 mm = 2 x 3 x 4 m, volume 24.
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2000.0, 3000.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 4000.0);
    let f = d.file();
    let m = must_item(&f, e, &mm());
    assert_close(m.volume(), 24.0, "volume");
    assert_bounds(&m, [-1.0, -1.5, 0.0], [1.0, 1.5, 4.0]);
}

#[test]
fn extruded_circle_volume_is_area_times_depth() {
    // Circle n = 16, r = 1, depth 2: volume 2 * 3.0614674589 = 6.1229349178.
    let mut d = Doc::new();
    let p = circle_profile(&mut d, 1.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 2.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 2.0 * circle_area(16.0, 1.0), "volume");
    assert_closed_solid(&m);
}

#[test]
fn extruded_direction_is_normalised_before_depth() {
    // ExtrudedDirection (0,0,2) normalises to (0,0,1), so Depth 3 gives height 3: volume 6 * 3 = 18.
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, None, [0.0, 0.0, 2.0], 3.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 18.0, "volume");
    assert_bounds(&m, [-1.0, -1.5, 0.0], [1.0, 1.5, 3.0]);
}

#[test]
fn extruded_oblique_direction_volume_is_area_times_normal_height() {
    // Direction (1,0,1) normalises to (1,0,1)/sqrt2; Depth 2 gives sweep (sqrt2, 0, sqrt2).
    // Height along the profile normal is sqrt2, so volume = 6 * sqrt2 (shear keeps volume).
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, None, [1.0, 0.0, 1.0], 2.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 6.0 * 2f64.sqrt(), "volume");
    assert_closed_solid(&m);
}

#[test]
fn extruded_position_rotates_the_solid() {
    // Position: Axis [1,0,0], RefDirection [0,1,0]. Local z -> world x, local x -> world y,
    // local y -> world z. Depth 4 along local z gives x in [0,4]; y in [-1,1]; z in [-1.5,1.5].
    let mut d = Doc::new();
    let pos = place3(
        &mut d,
        [0.0; 3],
        Some([1.0, 0.0, 0.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, Some(pos), [0.0, 0.0, 1.0], 4.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 24.0, "volume");
    assert_bounds(&m, [0.0, -1.0, -1.5], [4.0, 1.0, 1.5]);
}

#[test]
fn extruded_position_translation_offsets_the_solid() {
    // Position origin (0,0,5): z range becomes [5,9].
    let mut d = Doc::new();
    let pos = place3(&mut d, [0.0, 0.0, 5.0], None, None);
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let e = extrude(&mut d, p, Some(pos), [0.0, 0.0, 1.0], 4.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_bounds(&m, [-1.0, -1.5, 5.0], [1.0, 1.5, 9.0]);
}

#[test]
fn extruded_concave_l_polyline_has_exact_volume() {
    // L outline (area 3) with a closing point repeated, depth 2: volume 6.
    let mut d = Doc::new();
    let p = polyline_profile(
        &mut d,
        &[
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
            [0.0, 0.0],
        ],
    );
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 2.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 6.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn extruded_tapered_uses_swept_area_as_uniform_prism() {
    // Tapered variant: SweptArea gives the cross-section. With identical end profile the
    // volume is 6 * 4 = 24, and the solid is a closed outward prism.
    let mut d = Doc::new();
    let p = rect_profile(&mut d, 2.0, 3.0, None);
    let dr = dir3(&mut d, [0.0, 0.0, 1.0]);
    let t = d.add(&format!(
        "IFCEXTRUDEDAREASOLIDTAPERED(#{p},$,#{dr},4.0,#{p})"
    ));
    let f = d.file();
    let m = must_item(&f, t, &opts());
    assert_close(m.volume(), 24.0, "volume");
    assert_closed_solid(&m);
}

// ===========================================================================
// Cylinders, swept disks, bounding boxes, blocks
// ===========================================================================

#[test]
fn right_circular_cylinder_volume_and_z_range() {
    // Radius 1, height 2, n = 16: volume 2 * 3.0614674589 = 6.1229349178; z in [0,2].
    let mut d = Doc::new();
    let pos = place3(&mut d, [0.0; 3], None, None);
    let c = d.add(&format!("IFCRIGHTCIRCULARCYLINDER(#{pos},2.0,1.0)"));
    let f = d.file();
    let m = must_item(&f, c, &opts());
    assert_close(m.volume(), 2.0 * circle_area(16.0, 1.0), "volume");
    assert_close(m.aabb().min[2], 0.0, "z min");
    assert_close(m.aabb().max[2], 2.0, "z max");
    for p in &m.positions {
        assert!(
            p[0].abs() <= 1.0 + TOL && p[1].abs() <= 1.0 + TOL,
            "radial extent exceeds radius"
        );
    }
    assert_closed_solid(&m);
}

#[test]
fn right_circular_cylinder_surface_area() {
    // Caps 2 * A16 = 6.1229349; sides n * chord * H with chord 2 sin(pi/16), H 2.
    let mut d = Doc::new();
    let pos = place3(&mut d, [0.0; 3], None, None);
    let c = d.add(&format!("IFCRIGHTCIRCULARCYLINDER(#{pos},2.0,1.0)"));
    let f = d.file();
    let m = must_item(&f, c, &opts());
    let chord = 2.0 * (PI / 16.0).sin();
    let expected = 2.0 * circle_area(16.0, 1.0) + 16.0 * chord * 2.0;
    assert_close(m.surface_area(), expected, "surface area");
}

#[test]
fn swept_disk_single_segment_is_prism_along_directrix() {
    // Directrix (0,0,0)->(4,0,0), radius 1, n = 16: volume = A16 * 4 = 12.2458697...
    // The disk lies in the plane perpendicular to x, so x in [0,4].
    let mut d = Doc::new();
    let p0 = pt3(&mut d, 0.0, 0.0, 0.0);
    let p1 = pt3(&mut d, 4.0, 0.0, 0.0);
    let dir = d.add(&format!("IFCPOLYLINE({})", l(&[p0, p1])));
    let s = d.add(&format!("IFCSWEPTDISKSOLID(#{dir},1.0,$,$,$)"));
    let f = d.file();
    let m = must_item(&f, s, &opts());
    assert_close(m.volume(), circle_area(16.0, 1.0) * 4.0, "volume");
    assert_close(m.aabb().min[0], 0.0, "x min");
    assert_close(m.aabb().max[0], 4.0, "x max");
    assert_closed_solid(&m);
}

#[test]
fn bounding_box_item_has_given_corner_and_dimensions() {
    // Corner (1,2,3), dims 2 x 3 x 4: AABB [1,2,3] to [3,5,7], volume 24.
    let mut d = Doc::new();
    let b = bbox_item(&mut d, [1.0, 2.0, 3.0], [2.0, 3.0, 4.0]);
    let f = d.file();
    let m = must_item(&f, b, &opts());
    assert_bounds(&m, [1.0, 2.0, 3.0], [3.0, 5.0, 7.0]);
    assert_close(m.volume(), 24.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn block_item_from_position_origin_along_positive_axes() {
    // Position identity, lengths 2, 3, 4: box [0,2] x [0,3] x [0,4], volume 24.
    let mut d = Doc::new();
    let pos = place3(&mut d, [0.0; 3], None, None);
    let b = d.add(&format!("IFCBLOCK(#{pos},2.0,3.0,4.0)"));
    let f = d.file();
    let m = must_item(&f, b, &opts());
    assert_bounds(&m, [0.0, 0.0, 0.0], [2.0, 3.0, 4.0]);
    assert_close(m.volume(), 24.0, "volume");
}

#[test]
fn block_item_with_rotated_position() {
    // Axis z, RefDirection y: local x -> world y, local y -> world -x, local z -> world z.
    // Local [0,2]x[0,3]x[0,4] becomes world x in [-3,0], y in [0,2], z in [0,4].
    let mut d = Doc::new();
    let pos = place3(
        &mut d,
        [0.0; 3],
        Some([0.0, 0.0, 1.0]),
        Some([0.0, 1.0, 0.0]),
    );
    let b = d.add(&format!("IFCBLOCK(#{pos},2.0,3.0,4.0)"));
    let f = d.file();
    let m = must_item(&f, b, &opts());
    assert_bounds(&m, [-3.0, 0.0, 0.0], [0.0, 2.0, 4.0]);
    assert_close(m.volume(), 24.0, "volume");
}

// ===========================================================================
// Faceted breps, face sets and shell models
// ===========================================================================

#[test]
fn faceted_brep_cube_volume_area_and_closure() {
    // Cube side 2: volume 8, surface 6 * 4 = 24.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_close(m.surface_area(), 24.0, "surface area");
    assert_bounds(&m, [0.0; 3], [2.0, 2.0, 2.0]);
    assert_closed_solid(&m);
}

#[test]
fn faceted_brep_loop_with_orientation_false_is_reversed() {
    // Bottom loop written forward with Orientation .F. reverses to the outward loop: volume 8.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", true);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn faceted_brep_uses_first_bound_when_none_is_outer() {
    // No IFCFACEOUTERBOUND: the first IFCFACEBOUND is used, giving volume 8.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn faceted_brep_concave_l_prism_triangulates_nonconvex_faces() {
    // L prism of height 2: volume 3 * 2 = 6. Surface 2*3 + perimeter 8 * 2 = 22.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &L_SHAPE, 2.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 6.0, "volume");
    assert_close(m.surface_area(), 22.0, "surface area");
    assert_closed_solid(&m);
}

#[test]
fn faceted_brep_face_with_collinear_extra_vertex() {
    // Square 2 x 2 with an extra vertex at (1,0) on one edge: still volume 8 and area 24.
    let mut d = Doc::new();
    let pts = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
    let shell_id = prism_shell(&mut d, &pts, 2.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_close(m.surface_area(), 24.0, "surface area");
    assert_closed_solid(&m);
}

#[test]
fn faceted_brep_with_voids_ignores_inner_shell() {
    // Outer cube volume 8. The inner shell (a small box inside the cube) is ignored.
    let mut d = Doc::new();
    let outer = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let inner_pts = [[0.5, 0.5], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0]];
    let inner = prism_shell(&mut d, &inner_pts, 1.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!(
        "IFCFACETEDBREPWITHVOIDS(#{outer},{})",
        l(&[inner])
    ));
    let f = d.file();
    let m = must_item(&f, brep, &opts());
    assert_close(m.volume(), 8.0, "volume (void ignored)");
}

#[test]
fn shell_based_surface_model_of_closed_shell() {
    // SbsmBoundary given as a list holding one closed shell: volume 8.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let sbsm = d.add(&format!("IFCSHELLBASEDSURFACEMODEL({})", l(&[shell_id])));
    let f = d.file();
    let m = must_item(&f, sbsm, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn face_based_surface_model_of_connected_face_set() {
    // FbsmFaces holds a connected face set of the six cube faces: volume 8.
    let mut d = Doc::new();
    let faces = prism_faces(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let cfs = d.add(&format!("IFCCONNECTEDFACESET({})", l(&faces)));
    let fbsm = d.add(&format!("IFCFACEBASEDSURFACEMODEL({})", l(&[cfs])));
    let f = d.file();
    let m = must_item(&f, fbsm, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn polygonal_face_set_cube_volume_and_closure() {
    // Six outward quads over 8 points: volume 8.
    let mut d = Doc::new();
    let cl = coord_list3(&mut d, &CUBE_POINTS);
    let mut faces = Vec::new();
    for q in CUBE_FACES {
        let idx: Vec<String> = q.iter().map(|i| i.to_string()).collect();
        faces.push(d.add(&format!("IFCINDEXEDPOLYGONALFACE(({}))", idx.join(","))));
    }
    let pfs = d.add(&format!("IFCPOLYGONALFACESET(#{cl},.T.,{},$)", l(&faces)));
    let f = d.file();
    let m = must_item(&f, pfs, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_close(m.surface_area(), 24.0, "surface area");
    assert_closed_solid(&m);
}

#[test]
fn polygonal_face_with_voids_ignores_inner_indices() {
    // The bottom face carries InnerCoordIndices ((1,2,3)): ignored, volume still 8.
    let mut d = Doc::new();
    let cl = coord_list3(&mut d, &CUBE_POINTS);
    let mut faces = Vec::new();
    for (k, q) in CUBE_FACES.iter().enumerate() {
        let idx: Vec<String> = q.iter().map(|i| i.to_string()).collect();
        let body = if k == 0 {
            format!(
                "IFCINDEXEDPOLYGONALFACEWITHVOIDS(({}),((1,2,3)))",
                idx.join(",")
            )
        } else {
            format!("IFCINDEXEDPOLYGONALFACE(({}))", idx.join(","))
        };
        faces.push(d.add(&body));
    }
    let pfs = d.add(&format!("IFCPOLYGONALFACESET(#{cl},.T.,{},$)", l(&faces)));
    let f = d.file();
    let m = must_item(&f, pfs, &opts());
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn triangulated_face_set_with_pnindex_remaps_coordinates() {
    // CoordList: [junk, A(0,0,0), B(2,0,0), C(0,2,0), D(0,0,2)]. PnIndex (2,3,4,5) maps
    // CoordIndex n to CoordList[PnIndex[n-1]], so index 1..4 are A..D. Tetrahedron volume 8/6 = 4/3.
    let mut d = Doc::new();
    let cl = coord_list3(
        &mut d,
        &[
            [9.0, 9.0, 9.0],
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.0, 0.0, 2.0],
        ],
    );
    let tfs = d.add(&format!(
        "IFCTRIANGULATEDFACESET(#{cl},$,.T.,((1,3,2),(1,2,4),(2,3,4),(3,1,4)),(2,3,4,5))"
    ));
    let f = d.file();
    let m = must_item(&f, tfs, &opts());
    assert_close(m.volume(), 4.0 / 3.0, "volume");
    assert_closed_solid(&m);
}

#[test]
fn triangulated_face_set_without_pnindex_uses_coordinates_directly() {
    // Coordinates A,B,C,D used directly (PnIndex $): tetrahedron volume 4/3.
    let mut d = Doc::new();
    let cl = coord_list3(
        &mut d,
        &[
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.0, 0.0, 2.0],
        ],
    );
    let tfs = d.add(&format!(
        "IFCTRIANGULATEDFACESET(#{cl},$,.T.,((1,3,2),(1,2,4),(2,3,4),(3,1,4)),$)"
    ));
    let f = d.file();
    let m = must_item(&f, tfs, &opts());
    assert_close(m.volume(), 4.0 / 3.0, "volume");
    assert_closed_solid(&m);
}

// ===========================================================================
// Mapped items
// ===========================================================================

/// IFCCARTESIANTRANSFORMATIONOPERATOR3D with an optional Axis1 and given LocalOrigin and Scale.
fn operator3(d: &mut Doc, axis1: Option<[f64; 3]>, origin: [f64; 3], scale: f64) -> u64 {
    let a1 = axis1.map(|v| dir3(d, v));
    let lo = pt3(d, origin[0], origin[1], origin[2]);
    d.add(&format!(
        "IFCCARTESIANTRANSFORMATIONOPERATOR3D({},$,#{lo},{},$)",
        opt(a1),
        r(scale)
    ))
}

fn mapped(d: &mut Doc, origin: Option<u64>, items: &[u64], target: u64) -> u64 {
    let origin_id = match origin {
        Some(o) => o,
        None => place3(d, [0.0; 3], None, None),
    };
    let rep = shape_rep(d, "Body", "MappedRepresentation", items);
    let map = d.add(&format!("IFCREPRESENTATIONMAP(#{origin_id},#{rep})"));
    d.add(&format!("IFCMAPPEDITEM(#{map},#{target})"))
}

#[test]
fn mapped_item_scale_and_translation_applied_to_representation() {
    // Unit box, target Scale 2 and LocalOrigin (10,0,0): points p -> 10 + 2p.
    // Bounds x [10,12], y [0,2], z [0,2]; volume 8.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let target = operator3(&mut d, None, [10.0, 0.0, 0.0], 2.0);
    let mi = mapped(&mut d, None, &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_bounds(&m, [10.0, 0.0, 0.0], [12.0, 2.0, 2.0]);
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn mapped_item_applies_mapping_origin_before_target() {
    // MappingOrigin translates by (5,0,0). Result is Target * Origin, so p -> 2 (p + 5).
    // Unit box gives x in [10,12] (not [5,7], which would be the reverse order).
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let origin = place3(&mut d, [5.0, 0.0, 0.0], None, None);
    let target = operator3(&mut d, None, [0.0; 3], 2.0);
    let mi = mapped(&mut d, Some(origin), &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_bounds(&m, [10.0, 0.0, 0.0], [12.0, 2.0, 2.0]);
}

#[test]
fn mapped_item_target_axis1_rotates_representation() {
    // Target Axis1 (0,1,0): x -> world y, z from default, y = cross(z,x) = (-1,0,0).
    // Unit box: local (a,b,c) -> (-b, a, c), so x in [-1,0], y in [0,1], z in [0,1].
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let target = operator3(&mut d, Some([0.0, 1.0, 0.0]), [0.0; 3], 1.0);
    let mi = mapped(&mut d, None, &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_bounds(&m, [-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]);
}

#[test]
fn mapped_item_meshes_all_representation_items() {
    // Two items: unit box (volume 1) and box 2^3 at (5,0,0) (volume 8). Total 9.
    let mut d = Doc::new();
    let b1 = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let b2 = bbox_item(&mut d, [5.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    let target = operator3(&mut d, None, [0.0; 3], 1.0);
    let mi = mapped(&mut d, None, &[b1, b2], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_close(m.volume(), 9.0, "volume");
}

#[test]
fn mapped_item_localorigin_in_millimetres_is_scaled() {
    // LocalOrigin (1000,0,0) mm = (1,0,0) m. Box dims 1000 mm = 1 m: x in [1,2], volume 1.
    let mut d = Doc::new();
    let b = bbox_item(&mut d, [0.0; 3], [1000.0, 1000.0, 1000.0]);
    let target = operator3(&mut d, None, [1000.0, 0.0, 0.0], 1.0);
    let mi = mapped(&mut d, None, &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &mm());
    assert_bounds(&m, [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    assert_close(m.volume(), 1.0, "volume");
}

#[test]
fn nonuniform_operator_scales_each_axis_separately() {
    // Scale 2 (x), Scale2 3 (y), Scale3 4 (z) on a unit box: [0,2] x [0,3] x [0,4], volume 24.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let lo = pt3(&mut d, 0.0, 0.0, 0.0);
    let target = d.add(&format!(
        "IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM($,$,#{lo},2.0,$,3.0,4.0)"
    ));
    let mi = mapped(&mut d, None, &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_bounds(&m, [0.0; 3], [2.0, 3.0, 4.0]);
    assert_close(m.volume(), 24.0, "volume");
}

#[test]
fn nonuniform_operator_null_scale2_and_scale3_fall_back_to_scale() {
    // Scale2 and Scale3 $ take the value of Scale = 2: uniform 2 gives volume 8.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let lo = pt3(&mut d, 0.0, 0.0, 0.0);
    let target = d.add(&format!(
        "IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM($,$,#{lo},2.0,$,$,$)"
    ));
    let mi = mapped(&mut d, None, &[b], target);
    let f = d.file();
    let m = must_item(&f, mi, &opts());
    assert_close(m.volume(), 8.0, "volume");
}

// ===========================================================================
// Booleans (DIFFERENCE cuts since v0.5.0; INTERSECTION is the first operand; UNION appends both)
// ===========================================================================

#[test]
fn boolean_difference_cuts_the_second_operand_out() {
    // First operand 2^3 (volume 8), the second a unit cube inside of it: a cavity, volume 7.
    let mut d = Doc::new();
    let a = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b = bbox_item(&mut d, [0.5, 0.5, 0.5], [1.0, 1.0, 1.0]);
    let br = d.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{a},#{b})"));
    let f = d.file();
    let m = must_item(&f, br, &opts());
    assert_close(m.volume(), 7.0, "volume");
    assert_bounds(&m, [0.0; 3], [2.0, 2.0, 2.0]);
}

#[test]
fn boolean_intersection_uses_first_operand_only() {
    // First operand volume 8; second operand (10^3) is not used for the result.
    let mut d = Doc::new();
    let a = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b = box_at_origin(&mut d, [10.0, 10.0, 10.0]);
    let br = d.add(&format!("IFCBOOLEANRESULT(.INTERSECTION.,#{a},#{b})"));
    let f = d.file();
    let m = must_item(&f, br, &opts());
    assert_close(m.volume(), 8.0, "volume");
    assert_bounds(&m, [0.0; 3], [2.0, 2.0, 2.0]);
}

#[test]
fn boolean_union_appends_both_operands() {
    // Two overlapping 2^3 boxes (offset 1): appended volume 8 + 8 = 16, bounds [0,3]^3.
    let mut d = Doc::new();
    let a = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b = bbox_item(&mut d, [1.0, 1.0, 1.0], [2.0, 2.0, 2.0]);
    let br = d.add(&format!("IFCBOOLEANRESULT(.UNION.,#{a},#{b})"));
    let f = d.file();
    let m = must_item(&f, br, &opts());
    assert_close(m.volume(), 16.0, "volume");
    assert_bounds(&m, [0.0; 3], [3.0, 3.0, 3.0]);
}

#[test]
fn boolean_clipping_result_cuts_like_a_boolean_result() {
    // IFCBOOLEANCLIPPINGRESULT behaves the same: 8 - 1 = 7.
    let mut d = Doc::new();
    let a = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b = bbox_item(&mut d, [0.5, 0.5, 0.5], [1.0, 1.0, 1.0]);
    let br = d.add(&format!("IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#{a},#{b})"));
    let f = d.file();
    let m = must_item(&f, br, &opts());
    assert_close(m.volume(), 7.0, "volume");
}

#[test]
fn nested_union_as_difference_first_operand_is_appended() {
    // DIFFERENCE(UNION(a, b), c): the first operand is the union, appended volume 16; the unit
    // cube c takes the corner off a, so 15 is left.
    let mut d = Doc::new();
    let a = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b = bbox_item(&mut d, [5.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    let u = d.add(&format!("IFCBOOLEANRESULT(.UNION.,#{a},#{b})"));
    let c = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let dif = d.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{u},#{c})"));
    let f = d.file();
    let m = must_item(&f, dif, &opts());
    assert_close(m.volume(), 15.0, "volume");
}

// ===========================================================================
// Item errors
// ===========================================================================

#[test]
fn unsupported_item_carries_type_name_and_id() {
    // IFCADVANCEDBREP is not handled: Unsupported("IFCADVANCEDBREP", id).
    let mut d = Doc::new();
    let id = d.add("IFCADVANCEDBREP($)");
    let f = d.file();
    let err = item_mesh(&f, id, &opts()).expect_err("must fail");
    match err {
        GeomError::Unsupported(name, at) => {
            assert_eq!(name, "IFCADVANCEDBREP");
            assert_eq!(at, id);
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn unsupported_revolved_solid_carries_its_type_name() {
    let mut d = Doc::new();
    let id = d.add("IFCREVOLVEDAREASOLID($,$,$,$)");
    let f = d.file();
    let err = item_mesh(&f, id, &opts()).expect_err("must fail");
    match err {
        GeomError::Unsupported(name, _) => assert_eq!(name, "IFCREVOLVEDAREASOLID"),
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn item_mesh_missing_entity_is_missing() {
    let f = parse_model("#1=IFCCARTESIANPOINT((0.0,0.0,0.0));");
    let err = item_mesh(&f, 999, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn extrusion_with_missing_profile_is_missing() {
    // Extruded solid referencing profile #999, which is absent.
    let mut d = Doc::new();
    let dr = dir3(&mut d, [0.0, 0.0, 1.0]);
    let e = d.add(&format!("IFCEXTRUDEDAREASOLID(#999,$,#{dr},4.0)"));
    let f = d.file();
    let err = item_mesh(&f, e, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn non_finite_length_is_rejected_as_invalid() {
    // 1E400 parses to infinity. Either the parser rejects it, or item_mesh returns Invalid.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n\
                #2=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.0,3.0);\n\
                #3=IFCDIRECTION((0.0,0.0,1.0));\n\
                #4=IFCEXTRUDEDAREASOLID(#2,$,#3,1E400);";
    match parse_model_result(body) {
        Err(_) => {}
        Ok(f) => {
            let err = item_mesh(&f, 4, &opts()).expect_err("infinite depth must fail");
            assert!(matches!(err, GeomError::Invalid(_, _)), "got {err:?}");
        }
    }
}

// ===========================================================================
// Representation choice and products
// ===========================================================================

fn product_with_reps(d: &mut Doc, reps: &[u64]) -> u64 {
    let s = pds(d, reps);
    product(d, None, Some(s))
}

#[test]
fn body_preferred_over_axis_and_box_when_body_is_last() {
    // Axis (volume 1), Box (volume 1000), Body (volume 8, listed last). Body wins.
    let mut d = Doc::new();
    let ax_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let ax = shape_rep(&mut d, "Axis", "Curve3D", &[ax_item]);
    let bx_item = box_at_origin(&mut d, [10.0, 10.0, 10.0]);
    let bx = shape_rep(&mut d, "Box", "BoundingBox", &[bx_item]);
    let body_item = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[body_item]);
    let p = product_with_reps(&mut d, &[ax, bx, body]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("body geometry");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn body_preferred_over_axis_and_box_when_body_is_first() {
    let mut d = Doc::new();
    let body_item = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[body_item]);
    let ax_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let ax = shape_rep(&mut d, "Axis", "Curve3D", &[ax_item]);
    let bx_item = box_at_origin(&mut d, [10.0, 10.0, 10.0]);
    let bx = shape_rep(&mut d, "Box", "BoundingBox", &[bx_item]);
    let p = product_with_reps(&mut d, &[body, ax, bx]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("body geometry");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn body_identifier_matched_case_insensitively() {
    // 'body' (lower case) is Body. An 'Other' identifier comes first with volume 1; Body wins with 8.
    let mut d = Doc::new();
    let other_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let other = shape_rep(&mut d, "Mesh", "Tessellation", &[other_item]);
    let body_item = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "body", "SweptSolid", &[body_item]);
    let p = product_with_reps(&mut d, &[other, body]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn facetation_is_second_choice_after_body() {
    // No Body. Facetation (cube volume 8) beats an other identifier 'Mesh' (volume 1).
    let mut d = Doc::new();
    let other_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let other = shape_rep(&mut d, "Mesh", "Tessellation", &[other_item]);
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let fac = shape_rep(&mut d, "Facetation", "Brep", &[brep]);
    let p = product_with_reps(&mut d, &[other, fac]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn body_beats_facetation() {
    // Facetation (volume 8) is listed first, Body (volume 1) second: Body wins.
    let mut d = Doc::new();
    let shell_id = prism_shell(&mut d, &SQUARE, 2.0, "IFCFACEOUTERBOUND", false);
    let brep = d.add(&format!("IFCFACETEDBREP(#{shell_id})"));
    let fac = shape_rep(&mut d, "Facetation", "Brep", &[brep]);
    let body_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[body_item]);
    let p = product_with_reps(&mut d, &[fac, body]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 1.0, "volume");
}

#[test]
fn other_identifier_is_chosen_before_box() {
    // Box (volume 1000) listed first; the other identifier 'Mesh' (volume 8) is preferred.
    let mut d = Doc::new();
    let bx_item = box_at_origin(&mut d, [10.0, 10.0, 10.0]);
    let bx = shape_rep(&mut d, "Box", "BoundingBox", &[bx_item]);
    let mesh_item = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let mesh = shape_rep(&mut d, "Mesh", "Tessellation", &[mesh_item]);
    let p = product_with_reps(&mut d, &[bx, mesh]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn box_is_used_when_only_axis_and_box_are_present() {
    // Axis is excluded from the fallback list, so Box (volume 1000) is chosen.
    let mut d = Doc::new();
    let ax_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let ax = shape_rep(&mut d, "Axis", "Curve3D", &[ax_item]);
    let bx_item = box_at_origin(&mut d, [10.0, 10.0, 10.0]);
    let bx = shape_rep(&mut d, "Box", "BoundingBox", &[bx_item]);
    let p = product_with_reps(&mut d, &[ax, bx]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 1000.0, "volume");
}

#[test]
fn axis_only_representation_gives_no_geometry() {
    // Only an Axis representation: Ok(None).
    let mut d = Doc::new();
    let ax_item = box_at_origin(&mut d, [1.0, 1.0, 1.0]);
    let ax = shape_rep(&mut d, "Axis", "Curve3D", &[ax_item]);
    let p = product_with_reps(&mut d, &[ax]);
    let f = d.file();
    assert!(must_product(&f, p, &opts()).is_none());
}

#[test]
fn product_without_representation_gives_none() {
    // Representation $: Ok(None).
    let mut d = Doc::new();
    let p = product(&mut d, None, None);
    let f = d.file();
    let res = product_mesh(&f, p, &opts()).expect("no error for a product without geometry");
    assert!(res.is_none());
}

#[test]
fn missing_product_is_missing_error() {
    let f = parse_model("#1=IFCCARTESIANPOINT((0.0,0.0,0.0));");
    let err = product_mesh(&f, 999, &opts()).expect_err("must fail");
    assert!(matches!(err, GeomError::Missing(999)), "got {err:?}");
}

#[test]
fn representation_with_no_items_gives_none() {
    // Body representation with an empty item list: Ok(None).
    let mut d = Doc::new();
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[]);
    let p = product_with_reps(&mut d, &[body]);
    let f = d.file();
    let res = product_mesh(&f, p, &opts()).expect("no error");
    assert!(res.is_none());
}

#[test]
fn failing_item_is_skipped_when_another_item_succeeds() {
    // Body: good box 2^3 and IFCADVANCEDBREP (unsupported). The good item alone is returned.
    let mut d = Doc::new();
    let good = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let bad = d.add("IFCADVANCEDBREP($)");
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[good, bad]);
    let p = product_with_reps(&mut d, &[body]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("good item survives");
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn all_items_failing_returns_first_error() {
    // Only an unsupported item: the error is Unsupported("IFCADVANCEDBREP", id).
    let mut d = Doc::new();
    let bad = d.add("IFCADVANCEDBREP($)");
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[bad]);
    let p = product_with_reps(&mut d, &[body]);
    let f = d.file();
    let err = product_mesh(&f, p, &opts()).expect_err("must fail");
    match err {
        GeomError::Unsupported(name, at) => {
            assert_eq!(name, "IFCADVANCEDBREP");
            assert_eq!(at, bad);
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn product_multiple_items_are_appended() {
    // Body with box 2^3 (volume 8) and box 1^3 at (10,0,0) (volume 1): total 9.
    let mut d = Doc::new();
    let b1 = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let b2 = bbox_item(&mut d, [10.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[b1, b2]);
    let p = product_with_reps(&mut d, &[body]);
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_close(m.volume(), 9.0, "volume");
}

#[test]
fn product_placement_is_applied_in_world_metres() {
    // Local placement at (1000,0,0) mm = (1,0,0) m. Box 2000 mm = 2 m: world x in [1,3].
    let mut d = Doc::new();
    let b = bbox_item(&mut d, [0.0; 3], [2000.0, 2000.0, 2000.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[b]);
    let ax = place3(&mut d, [1000.0, 0.0, 0.0], None, None);
    let lp = local_placement(&mut d, None, ax);
    let pds_id = pds(&mut d, &[body]);
    let p = product(&mut d, Some(lp), Some(pds_id));
    let f = d.file();
    let m = must_product(&f, p, &mm()).expect("geometry");
    assert_bounds(&m, [1.0, 0.0, 0.0], [3.0, 2.0, 2.0]);
    assert_close(m.volume(), 8.0, "volume");
}

#[test]
fn product_with_null_placement_is_identity() {
    // Placement $ is identity: bounds start at the origin.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[b]);
    let pds_id = pds(&mut d, &[body]);
    let p = product(&mut d, None, Some(pds_id));
    let f = d.file();
    let m = must_product(&f, p, &opts()).expect("geometry");
    assert_bounds(&m, [0.0; 3], [2.0, 2.0, 2.0]);
}

#[test]
fn product_meshes_keeps_input_order_and_reports_errors_per_product() {
    // Input order: box product, missing id 999, product with no representation.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[b]);
    let p_box = product_with_reps(&mut d, &[body]);
    let p_none = product(&mut d, None, None);
    let f = d.file();
    let out = product_meshes(&f, &[p_box, 999, p_none], &opts());
    assert_eq!(out.len(), 3);
    assert_eq!(out[0].0, p_box);
    assert_eq!(out[1].0, 999);
    assert_eq!(out[2].0, p_none);
    let m = out[0]
        .1
        .as_ref()
        .expect("box ok")
        .as_ref()
        .expect("some geometry");
    assert_close(m.volume(), 8.0, "volume");
    assert!(
        matches!(out[1].1, Err(GeomError::Missing(999))),
        "got {:?}",
        out[1].1
    );
    assert_eq!(out[2].1, Ok(None));
}

#[test]
fn product_meshes_matches_sequential_product_mesh_and_is_repeatable() {
    // Parallel results equal sequential product_mesh calls, and repeated calls agree.
    let mut d = Doc::new();
    let b = box_at_origin(&mut d, [2.0, 2.0, 2.0]);
    let body = shape_rep(&mut d, "Body", "SweptSolid", &[b]);
    let p1 = product_with_reps(&mut d, &[body]);
    let p2 = product(&mut d, None, None);
    let f = d.file();
    let ids = [p2, p1, p1, p2];
    let parallel = product_meshes(&f, &ids, &opts());
    let sequential: Vec<(u64, Result<Option<Mesh>, GeomError>)> = ids
        .iter()
        .map(|&id| (id, product_mesh(&f, id, &opts())))
        .collect();
    assert_eq!(parallel, sequential);
    assert_eq!(product_meshes(&f, &ids, &opts()), parallel);
}

// ===========================================================================
// triangulate_polygon
// ===========================================================================

#[test]
fn triangulate_convex_square_covers_area_and_is_ccw() {
    assert_triangulation(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]], 4.0);
}

#[test]
fn triangulate_l_shape_concave_area_3() {
    // L outline: square 2 x 1 (area 2) plus 1 x 1 on top-left (area 1).
    assert_triangulation(
        &[
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ],
        3.0,
    );
}

#[test]
fn triangulate_u_shape_concave_area_5() {
    // Bottom 3 x 1 (area 3) plus two 1 x 1 arms (area 2).
    assert_triangulation(
        &[
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 2.0],
            [2.0, 2.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ],
        5.0,
    );
}

#[test]
fn triangulate_zigzag_concave_area_8() {
    // Rectangle 4 x 3 (area 12) minus two triangular notches of area 2 each = 8.
    assert_triangulation(
        &[
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 3.0],
            [3.0, 1.0],
            [2.0, 3.0],
            [1.0, 1.0],
            [0.0, 3.0],
        ],
        8.0,
    );
}

#[test]
fn triangulate_clockwise_input_gives_ccw_triangles() {
    // The L outline reversed (clockwise): same area 3, all triangles counter-clockwise.
    assert_triangulation(
        &[
            [0.0, 2.0],
            [1.0, 2.0],
            [1.0, 1.0],
            [2.0, 1.0],
            [2.0, 0.0],
            [0.0, 0.0],
        ],
        3.0,
    );
}

#[test]
fn triangulate_collinear_points_are_tolerated() {
    // Square with an extra collinear point (1,0) on the bottom edge: area 4.
    assert_triangulation(
        &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
        4.0,
    );
}

#[test]
fn triangulate_duplicate_points_are_tolerated() {
    // Unit square with the first corner repeated: area 1.
    assert_triangulation(
        &[[0.0, 0.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        1.0,
    );
}

#[test]
fn triangulate_fewer_than_three_points_is_empty() {
    assert!(triangulate_polygon(&[]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0]]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0]]).is_empty());
}

#[test]
fn triangulate_zero_area_polygon_is_empty() {
    // Three collinear points have zero area.
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_empty());
}

#[test]
fn triangulated_extrusion_of_u_profile_has_exact_volume() {
    // U outline area 5 extruded depth 2: volume 10, and the solid is closed and outward.
    let mut d = Doc::new();
    let p = polyline_profile(
        &mut d,
        &[
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 2.0],
            [2.0, 2.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ],
    );
    let e = extrude(&mut d, p, None, [0.0, 0.0, 1.0], 2.0);
    let f = d.file();
    let m = must_item(&f, e, &opts());
    assert_close(m.volume(), 10.0, "volume");
    assert_closed_solid(&m);
}
