//! Acceptance suite B for plumb-geom (geom-tester-B).
//!
//! Black-box tests through the public API only. Every expected value is derived by hand from
//! docs/ARCHITECTURE.md ("## plumb-geom"); a derivation comment is given where it is not obvious.
//! Floating point comparisons use a relative tolerance of about 1e-9.

use std::f64::consts::PI;

use plumb_geom::{
    axis2_placement, item_mesh, placement_transform, product_mesh, product_meshes, profile_polygon,
    triangulate_polygon, Aabb, GeomError, GeomOptions, Mesh, Vec3,
};
use plumb_step::{StepFile, Value};

// ---------------------------------------------------------------------------
// Helpers: options, model construction, assertions
// ---------------------------------------------------------------------------

fn opts() -> GeomOptions {
    GeomOptions::default()
}

fn opts_mm() -> GeomOptions {
    GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    }
}

fn opts_seg(n: u32) -> GeomOptions {
    GeomOptions {
        circle_segments: n,
        ..GeomOptions::default()
    }
}

/// Wraps DATA lines in a minimal IFC4 STEP file and parses it.
fn model(lines: &[String]) -> StepFile {
    let body = lines.join("\n");
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test model must parse")
}

fn close(got: f64, want: f64) {
    let tol = 1e-9 * want.abs().max(1.0);
    assert!((got - want).abs() <= tol, "got {got}, want {want}");
}

fn close_v(got: Vec3, want: Vec3) {
    for i in 0..3 {
        close(got[i], want[i]);
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn assert_box(a: Aabb, min: Vec3, max: Vec3) {
    close_v(a.min, min);
    close_v(a.max, max);
}

/// A closed outward solid: positive signed volume equal to the volume, and the given area.
fn assert_solid(m: &Mesh, volume: f64, area: f64) {
    assert!(
        m.signed_volume() > 0.0,
        "signed volume must be positive, got {}",
        m.signed_volume()
    );
    close(m.volume(), volume);
    close(m.signed_volume(), volume);
    close(m.surface_area(), area);
}

fn err_of<T: std::fmt::Debug>(r: Result<T, GeomError>) -> GeomError {
    match r {
        Err(e) => e,
        Ok(v) => panic!("expected an error, got Ok({v:?})"),
    }
}

fn unsupported_name<T: std::fmt::Debug>(r: Result<T, GeomError>) -> String {
    match err_of(r) {
        GeomError::Unsupported(name, _) => name,
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

fn item(f: &StepFile, id: u64) -> Mesh {
    item_mesh(f, id, &opts()).expect("item should mesh")
}

fn item_with(f: &StepFile, id: u64, o: &GeomOptions) -> Mesh {
    item_mesh(f, id, o).expect("item should mesh")
}

fn product(f: &StepFile, id: u64) -> Mesh {
    product_mesh(f, id, &opts())
        .expect("product should not fail")
        .expect("product should have geometry")
}

fn profile(f: &StepFile, id: u64) -> Vec<[f64; 2]> {
    profile_polygon(f, id, &opts()).expect("profile should build")
}

/// Shoelace area: positive for counter-clockwise polygons.
fn shoelace(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    let s: f64 = (0..n)
        .map(|i| {
            let a = p[i];
            let b = p[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    s / 2.0
}

fn poly_box(p: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in p {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

/// Area of a regular n-gon inscribed in a circle of radius r: n/2 * r^2 * sin(2 pi / n).
fn ngon_area(n: u32, r: f64) -> f64 {
    let n = n as f64;
    n / 2.0 * r * r * (2.0 * PI / n).sin()
}

fn signed_area2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
}

/// Checks indices, orientation and total area of a triangulation.
/// `strict` requires every triangle to have positive area; otherwise zero-area triangles
/// (which collinear or duplicate input may produce) are accepted.
fn check_tris(pts: &[[f64; 2]], want: f64, strict: bool) {
    let tris = triangulate_polygon(pts);
    let mut total = 0.0;
    for t in &tris {
        assert!(
            t.iter().all(|&i| (i as usize) < pts.len()),
            "index out of range: {t:?}"
        );
        let a = signed_area2(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
        let ok = if strict { a > 1e-12 } else { a >= -1e-12 };
        assert!(
            ok,
            "triangle {t:?} is not counter-clockwise (signed area {a})"
        );
        total += a;
    }
    close(total, want);
}

// ---------------------------------------------------------------------------
// STEP text builders (ids are explicit so each model stays readable)
// ---------------------------------------------------------------------------

fn opt(id: Option<u32>) -> String {
    match id {
        Some(i) => format!("#{i}"),
        None => "$".to_string(),
    }
}

fn list(ids: &[u32]) -> String {
    let inner: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", inner.join(","))
}

fn pt3(id: u32, x: f64, y: f64, z: f64) -> String {
    format!("#{id}=IFCCARTESIANPOINT(({x:?},{y:?},{z:?}));")
}

fn pt2(id: u32, x: f64, y: f64) -> String {
    format!("#{id}=IFCCARTESIANPOINT(({x:?},{y:?}));")
}

fn dir3(id: u32, x: f64, y: f64, z: f64) -> String {
    format!("#{id}=IFCDIRECTION(({x:?},{y:?},{z:?}));")
}

fn dir2(id: u32, x: f64, y: f64) -> String {
    format!("#{id}=IFCDIRECTION(({x:?},{y:?}));")
}

fn ax3(id: u32, loc: u32, axis: Option<u32>, rdir: Option<u32>) -> String {
    format!(
        "#{id}=IFCAXIS2PLACEMENT3D(#{loc},{},{});",
        opt(axis),
        opt(rdir)
    )
}

fn ax2(id: u32, loc: u32, rdir: Option<u32>) -> String {
    format!("#{id}=IFCAXIS2PLACEMENT2D(#{loc},{});", opt(rdir))
}

fn lplace(id: u32, rel: Option<u32>, axis: u32) -> String {
    format!("#{id}=IFCLOCALPLACEMENT({},#{axis});", opt(rel))
}

fn rect(id: u32, pos: Option<u32>, x: f64, y: f64) -> String {
    format!(
        "#{id}=IFCRECTANGLEPROFILEDEF(.AREA.,$,{},{x:?},{y:?});",
        opt(pos)
    )
}

fn circle(id: u32, r: f64) -> String {
    format!("#{id}=IFCCIRCLEPROFILEDEF(.AREA.,$,$,{r:?});")
}

fn extrude(id: u32, profile: u32, pos: Option<u32>, dir: u32, depth: f64) -> String {
    format!(
        "#{id}=IFCEXTRUDEDAREASOLID(#{profile},{},#{dir},{depth:?});",
        opt(pos)
    )
}

fn bbox_item(id: u32, corner: u32, x: f64, y: f64, z: f64) -> String {
    format!("#{id}=IFCBOUNDINGBOX(#{corner},{x:?},{y:?},{z:?});")
}

fn shape_rep(id: u32, ident: &str, items: &[u32]) -> String {
    format!(
        "#{id}=IFCSHAPEREPRESENTATION($,'{ident}','Brep',{});",
        list(items)
    )
}

fn pds(id: u32, reps: &[u32]) -> String {
    format!("#{id}=IFCPRODUCTDEFINITIONSHAPE($,$,{});", list(reps))
}

fn wall(id: u32, placement: Option<u32>, shape: Option<u32>) -> String {
    format!(
        "#{id}=IFCWALL('w',$,$,$,$,{},{},$);",
        opt(placement),
        opt(shape)
    )
}

/// Faces of the axis-aligned cube [0,s]^3. Point ids base+1..=base+8, loop ids base+11..,
/// bound ids base+21.., face ids base+31... Loops are outward counter-clockwise. With `reverse`
/// each loop is written reversed; `orient` is the IFCFACEOUTERBOUND flag (".T." or ".F.").
fn cube_faces(base: u32, s: f64, reverse: bool, orient: &str) -> (Vec<String>, Vec<u32>) {
    let c = [
        (0.0, 0.0, 0.0),
        (s, 0.0, 0.0),
        (s, s, 0.0),
        (0.0, s, 0.0),
        (0.0, 0.0, s),
        (s, 0.0, s),
        (s, s, s),
        (0.0, s, s),
    ];
    let mut lines = Vec::new();
    for (i, &(x, y, z)) in c.iter().enumerate() {
        lines.push(pt3(base + 1 + i as u32, x, y, z));
    }
    let loops: [[u32; 4]; 6] = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [3, 7, 6, 2],
        [1, 2, 6, 5],
        [0, 4, 7, 3],
    ];
    let mut faces = Vec::new();
    for (k, lp) in loops.iter().enumerate() {
        let mut ids: Vec<u32> = lp.iter().map(|&i| base + 1 + i).collect();
        if reverse {
            ids.reverse();
        }
        let lid = base + 11 + k as u32;
        let bid = base + 21 + k as u32;
        let fid = base + 31 + k as u32;
        lines.push(format!("#{lid}=IFCPOLYLOOP({});", list(&ids)));
        lines.push(format!("#{bid}=IFCFACEOUTERBOUND(#{lid},{orient});"));
        lines.push(format!("#{fid}=IFCFACE({});", list(&[bid])));
        faces.push(fid);
    }
    (lines, faces)
}

/// Closed cube as IFCFACETEDBREP (shell base+41, brep base+42).
fn cube_brep(base: u32, s: f64, reverse: bool, orient: &str) -> Vec<String> {
    let (mut lines, faces) = cube_faces(base, s, reverse, orient);
    lines.push(format!("#{}=IFCCLOSEDSHELL({});", base + 41, list(&faces)));
    lines.push(format!("#{}=IFCFACETEDBREP(#{});", base + 42, base + 41));
    lines
}

/// Product 900 (placement `$`) whose representations are given as (identifier, item ids).
/// Items: 2 = unit box (volume 1), 3 = 3-cube (volume 27), 4 = 2-cube (volume 8),
/// 142 = faceted 2-cube brep (volume 8). `extra` adds further entities.
fn rep_model(extra: Vec<String>, reps: &[(&str, Vec<u32>)]) -> StepFile {
    let mut lines = vec![
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 1.0, 1.0, 1.0),
        bbox_item(3, 1, 3.0, 3.0, 3.0),
        bbox_item(4, 1, 2.0, 2.0, 2.0),
    ];
    lines.extend(cube_brep(100, 2.0, false, ".T."));
    lines.extend(extra);
    let mut ids = Vec::new();
    for (k, (ident, items)) in reps.iter().enumerate() {
        let id = 800 + k as u32;
        lines.push(shape_rep(id, ident, items));
        ids.push(id);
    }
    lines.push(pds(850, &ids));
    lines.push(wall(900, None, Some(850)));
    model(&lines)
}

/// Mapped item 9 = IFCMAPPEDITEM(map 6, target op 8). The map has origin (origin_x, 0, 0) and
/// a representation holding one box of side `size` at the origin. `extra` must define op 8.
fn mapped_model(size: f64, origin_x: f64, extra: Vec<String>) -> StepFile {
    let mut lines = vec![
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, size, size, size),
        shape_rep(3, "Body", &[2]),
        pt3(4, origin_x, 0.0, 0.0),
        ax3(5, 4, None, None),
        "#6=IFCREPRESENTATIONMAP(#5,#3);".to_string(),
        "#9=IFCMAPPEDITEM(#6,#8);".to_string(),
    ];
    lines.extend(extra);
    model(&lines)
}

// ---------------------------------------------------------------------------
// A. Options and axis placements
// ---------------------------------------------------------------------------

#[test]
fn default_options_are_metres_and_sixteen_segments() {
    let o = GeomOptions::default();
    assert_eq!(o.length_scale, 1.0);
    assert_eq!(o.circle_segments, 16);
}

#[test]
fn placement_3d_without_axis_or_ref_direction_is_identity() {
    let f = model(&[pt3(11, 0.0, 0.0, 0.0), ax3(10, 11, None, None)]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    close_v(m.transform_point([1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
    close_v(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
    close(m.determinant(), 1.0);
}

#[test]
fn placement_3d_location_is_scaled_to_metres() {
    // (1000, 2000, 3000) mm with length_scale 0.001 is (1, 2, 3) m.
    let f = model(&[pt3(11, 1000.0, 2000.0, 3000.0), ax3(10, 11, None, None)]);
    let m = axis2_placement(&f, 10, &opts_mm()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [1.0, 2.0, 3.0]);
}

#[test]
fn placement_3d_ref_direction_gives_right_handed_frame() {
    // z = (0,0,1), x = (0,1,0), y = z x x = (-1,0,0).
    let f = model(&[
        pt3(11, 0.0, 0.0, 0.0),
        dir3(12, 0.0, 1.0, 0.0),
        ax3(10, 11, None, Some(12)),
    ]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    close_v(m.transform_vector([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]);
    close_v(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
    close(m.determinant(), 1.0);
}

#[test]
fn placement_3d_axis_is_normalised() {
    // Axis (0,0,2) has length 2, so z = (0,0,1); RefDirection (0,1,0) gives x = (0,1,0).
    let f = model(&[
        pt3(11, 0.0, 0.0, 0.0),
        dir3(12, 0.0, 0.0, 2.0),
        dir3(13, 0.0, 1.0, 0.0),
        ax3(10, 11, Some(12), Some(13)),
    ]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    close_v(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    close_v(m.transform_vector([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]);
}

#[test]
fn placement_3d_ref_direction_is_projected_onto_axis_plane() {
    // z = (0,0,1); x0 = (1,0,1); x = x0 - 1*z = (1,0,0); y = z x x = (0,1,0).
    let f = model(&[
        pt3(11, 0.0, 0.0, 0.0),
        dir3(12, 0.0, 0.0, 1.0),
        dir3(13, 1.0, 0.0, 1.0),
        ax3(10, 11, Some(12), Some(13)),
    ]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    close_v(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
}

#[test]
fn placement_3d_parallel_ref_direction_gives_orthonormal_frame() {
    // Axis and RefDirection are parallel, so x may be any unit vector perpendicular to z = (1,0,0).
    let f = model(&[
        pt3(11, 0.0, 0.0, 0.0),
        dir3(12, 1.0, 0.0, 0.0),
        dir3(13, 1.0, 0.0, 0.0),
        ax3(10, 11, Some(12), Some(13)),
    ]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    let x = m.transform_vector([1.0, 0.0, 0.0]);
    let y = m.transform_vector([0.0, 1.0, 0.0]);
    let z = m.transform_vector([0.0, 0.0, 1.0]);
    close_v(z, [1.0, 0.0, 0.0]);
    close(dot(x, x), 1.0);
    close(dot(y, y), 1.0);
    close(dot(x, z), 0.0);
    close(dot(y, z), 0.0);
    close(dot(x, y), 0.0);
    close(m.determinant(), 1.0);
}

#[test]
fn placement_3d_two_component_point_and_direction_are_accepted() {
    // Location (1000, 2000) mm has z = 0; RefDirection (0, 1) gives x = (0,1,0).
    let f = model(&[
        pt2(11, 1000.0, 2000.0),
        dir2(12, 0.0, 1.0),
        ax3(10, 11, None, Some(12)),
    ]);
    let m = axis2_placement(&f, 10, &opts_mm()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [1.0, 2.0, 0.0]);
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
}

#[test]
fn placement_2d_uses_z_up_and_ref_direction_as_x() {
    // IfcAxis2Placement2D: z = (0,0,1), x = RefDirection (0,1) = (0,1,0).
    let f = model(&[pt2(11, 3.0, 4.0), dir2(12, 0.0, 1.0), ax2(10, 11, Some(12))]);
    let m = axis2_placement(&f, 10, &opts()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [3.0, 4.0, 0.0]);
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    close_v(m.transform_vector([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
}

#[test]
fn placement_missing_entity_is_missing_error() {
    let f = model(&[]);
    assert_eq!(
        err_of(axis2_placement(&f, 999, &opts())),
        GeomError::Missing(999)
    );
}

#[test]
fn placement_missing_location_is_missing_error() {
    let f = model(&[ax3(10, 77, None, None)]);
    assert_eq!(
        err_of(axis2_placement(&f, 10, &opts())),
        GeomError::Missing(77)
    );
}

#[test]
fn placement_non_finite_location_is_invalid() {
    // Built through the API because the text parser has no spelling for NaN.
    let mut f = StepFile::new("IFC4");
    let loc = f.add(
        "IFCCARTESIANPOINT",
        vec![Value::List(vec![
            Value::Real(f64::NAN),
            Value::Real(0.0),
            Value::Real(0.0),
        ])],
    );
    let ax = f.add(
        "IFCAXIS2PLACEMENT3D",
        vec![Value::Ref(loc), Value::Null, Value::Null],
    );
    assert!(matches!(
        err_of(axis2_placement(&f, ax, &opts())),
        GeomError::Invalid(_, _)
    ));
}

// ---------------------------------------------------------------------------
// B. Local placement chains
// ---------------------------------------------------------------------------

#[test]
fn local_placement_without_parent_is_its_axis_transform() {
    let f = model(&[
        pt3(11, 1.0, 2.0, 3.0),
        ax3(10, 11, None, None),
        lplace(20, None, 10),
    ]);
    let m = placement_transform(&f, 20, &opts()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [1.0, 2.0, 3.0]);
}

#[test]
fn local_placement_90_degree_rotation_with_mm_scale() {
    // Parent: origin (2000,0,0) mm = (2,0,0) m, x rotated to +y by RefDirection (0,1,0).
    // Child: origin (1000,0,0) mm = (1,0,0) m in parent space, so world origin is
    // (2,0,0) + R90 * (1,0,0) = (2,1,0). The child has no rotation, so its x axis is (0,1,0).
    let f = model(&[
        pt3(32, 2000.0, 0.0, 0.0),
        dir3(33, 0.0, 1.0, 0.0),
        ax3(31, 32, None, Some(33)),
        lplace(30, None, 31),
        pt3(42, 1000.0, 0.0, 0.0),
        ax3(41, 42, None, None),
        lplace(40, Some(30), 41),
    ]);
    let m = placement_transform(&f, 40, &opts_mm()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [2.0, 1.0, 0.0]);
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    close(m.determinant(), 1.0);
}

#[test]
fn local_placement_nested_rotations_compose() {
    // Both levels rotate 90 degrees about z: x axis -> R90 * R90 * x = (-1,0,0).
    // The child origin (1,0,0) in parent space maps to (0,1,0).
    let f = model(&[
        pt3(32, 0.0, 0.0, 0.0),
        dir3(33, 0.0, 1.0, 0.0),
        ax3(31, 32, None, Some(33)),
        lplace(30, None, 31),
        pt3(42, 1000.0, 0.0, 0.0),
        dir3(43, 0.0, 1.0, 0.0),
        ax3(41, 42, None, Some(43)),
        lplace(40, Some(30), 41),
    ]);
    let m = placement_transform(&f, 40, &opts_mm()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    close_v(m.transform_vector([1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]);
}

#[test]
fn local_placement_ten_levels_accumulate_translations() {
    // Every level adds (1,0,0) m. Placement 300 is the root and 309 is ten levels down.
    let mut lines = vec![pt3(5, 1000.0, 0.0, 0.0), ax3(6, 5, None, None)];
    for i in 0..10u32 {
        let rel = if i == 0 { None } else { Some(299 + i) };
        lines.push(lplace(300 + i, rel, 6));
    }
    let f = model(&lines);
    let m = placement_transform(&f, 309, &opts_mm()).unwrap();
    close_v(m.transform_point([0.0, 0.0, 0.0]), [10.0, 0.0, 0.0]);
}

#[test]
fn local_placement_chain_deeper_than_64_is_invalid() {
    // 200 levels: placement 499 is far beyond the 64-level limit.
    let mut lines = vec![pt3(5, 1000.0, 0.0, 0.0), ax3(6, 5, None, None)];
    for i in 0..200u32 {
        let rel = if i == 0 { None } else { Some(299 + i) };
        lines.push(lplace(300 + i, rel, 6));
    }
    let f = model(&lines);
    assert!(matches!(
        err_of(placement_transform(&f, 499, &opts())),
        GeomError::Invalid(_, _)
    ));
}

#[test]
fn local_placement_cycle_is_invalid() {
    // An endless chain is deeper than 64 levels, so it must be rejected as Invalid.
    let f = model(&[
        pt3(5, 0.0, 0.0, 0.0),
        ax3(6, 5, None, None),
        lplace(300, Some(301), 6),
        lplace(301, Some(300), 6),
    ]);
    assert!(matches!(
        err_of(placement_transform(&f, 300, &opts())),
        GeomError::Invalid(_, _)
    ));
}

#[test]
fn local_placement_missing_placement_is_missing() {
    let f = model(&[]);
    assert_eq!(
        err_of(placement_transform(&f, 999, &opts())),
        GeomError::Missing(999)
    );
}

#[test]
fn local_placement_missing_parent_is_missing() {
    let f = model(&[
        pt3(11, 0.0, 0.0, 0.0),
        ax3(10, 11, None, None),
        lplace(20, Some(555), 10),
    ]);
    assert_eq!(
        err_of(placement_transform(&f, 20, &opts())),
        GeomError::Missing(555)
    );
}

#[test]
fn grid_placement_is_unsupported() {
    let f = model(&["#20=IFCGRIDPLACEMENT($,$);".to_string()]);
    assert_eq!(
        unsupported_name(placement_transform(&f, 20, &opts())),
        "IFCGRIDPLACEMENT"
    );
}

// ---------------------------------------------------------------------------
// C. Profiles
// ---------------------------------------------------------------------------

#[test]
fn rectangle_profile_area_bounds_and_counter_clockwise() {
    // XDim 4, YDim 2, centred: area 8, x in [-2,2], y in [-1,1]. Shoelace > 0 means CCW.
    let f = model(&[rect(10, None, 4.0, 2.0)]);
    let p = profile(&f, 10);
    close(shoelace(&p), 8.0);
    let (lo, hi) = poly_box(&p);
    close(lo[0], -2.0);
    close(hi[0], 2.0);
    close(lo[1], -1.0);
    close(hi[1], 1.0);
}

#[test]
fn rectangle_profile_in_mm_is_scaled_to_metres() {
    // 4000 x 2000 mm with length_scale 0.001 is 4 x 2 m, area 8.
    let f = model(&[rect(10, None, 4000.0, 2000.0)]);
    let p = profile_polygon(&f, 10, &opts_mm()).unwrap();
    close(shoelace(&p), 8.0);
}

#[test]
fn rectangle_profile_position_moves_its_centre() {
    // Position at (10,0): the 4 x 2 rectangle spans x in [8,12] and y in [-1,1].
    let f = model(&[
        pt2(12, 10.0, 0.0),
        ax2(11, 12, None),
        rect(10, Some(11), 4.0, 2.0),
    ]);
    let p = profile(&f, 10);
    let (lo, hi) = poly_box(&p);
    close(lo[0], 8.0);
    close(hi[0], 12.0);
    close(lo[1], -1.0);
    close(hi[1], 1.0);
    close(shoelace(&p), 8.0);
}

#[test]
fn circle_profile_area_is_n_over_2_r_squared_sin_for_16_sides() {
    // Default circle_segments = 16, r = 2: area = 8 * 4 * sin(pi/8).
    let f = model(&[circle(10, 2.0)]);
    close(shoelace(&profile(&f, 10)), ngon_area(16, 2.0));
}

#[test]
fn circle_profile_area_formula_holds_for_many_segment_counts() {
    let f = model(&[circle(10, 1.5)]);
    for n in [3u32, 4, 5, 6, 8, 12, 32, 64] {
        let p = profile_polygon(&f, 10, &opts_seg(n)).unwrap();
        assert_eq!(
            p.len(),
            n as usize,
            "a circle polygon has circle_segments vertices"
        );
        close(shoelace(&p), ngon_area(n, 1.5));
    }
}

#[test]
fn circle_profile_vertices_on_circle_and_one_on_plus_x() {
    // Each vertex lies at radius r; with angle 0 at +x one vertex is exactly (r, 0).
    let f = model(&[circle(10, 2.0)]);
    for n in [3u32, 4, 8, 16] {
        let p = profile_polygon(&f, 10, &opts_seg(n)).unwrap();
        for q in &p {
            close((q[0] * q[0] + q[1] * q[1]).sqrt(), 2.0);
        }
        assert!(
            p.iter()
                .any(|q| (q[0] - 2.0).abs() < 1e-9 && q[1].abs() < 1e-9),
            "no vertex at (r, 0) for {n} sides"
        );
    }
}

#[test]
fn circle_profile_radius_is_scaled_to_metres() {
    // Radius 500 mm is 0.5 m.
    let f = model(&[circle(10, 500.0)]);
    let p = profile_polygon(&f, 10, &opts_mm()).unwrap();
    close(shoelace(&p), ngon_area(16, 0.5));
}

#[test]
fn hollow_circle_profile_uses_outer_radius_only() {
    let f = model(&["#10=IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,$,2.0,0.5);".to_string()]);
    close(shoelace(&profile(&f, 10)), ngon_area(16, 2.0));
}

#[test]
fn ellipse_profile_area_and_vertices_on_ellipse() {
    // Semi-axes 3 (x) and 1 (y), 16 sides: area = 16/2 * 3 * 1 * sin(2 pi / 16).
    let f = model(&["#10=IFCELLIPSEPROFILEDEF(.AREA.,$,$,3.0,1.0);".to_string()]);
    let p = profile(&f, 10);
    close(shoelace(&p), 8.0 * 3.0 * (2.0 * PI / 16.0).sin());
    for q in &p {
        close((q[0] / 3.0).powi(2) + q[1].powi(2), 1.0);
    }
}

#[test]
fn rounded_and_hollow_rectangles_use_the_outer_rectangle() {
    // Outer rectangle 4 x 2 has area 8; the rounding and the hollow are ignored.
    let f = model(&[
        "#10=IFCROUNDEDRECTANGLEPROFILEDEF(.AREA.,$,$,4.0,2.0,0.5);".to_string(),
        "#11=IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,$,$,4.0,2.0,0.25,$,$);".to_string(),
    ]);
    close(shoelace(&profile(&f, 10)), 8.0);
    close(shoelace(&profile(&f, 11)), 8.0);
}

#[test]
fn i_shape_area_is_exact_and_centred_on_bounding_box() {
    // Area = 2*B*tf + (D - 2*tf)*tw.
    // B=100, D=200, tw=10, tf=20: 4000 + 1600 = 5600. Bounding box is 100 x 200 centred on 0.
    // B=50, D=120, tw=6, tf=8: 800 + 624 = 1424.
    let f = model(&[
        "#10=IFCISHAPEPROFILEDEF(.AREA.,$,$,100.0,200.0,10.0,20.0);".to_string(),
        "#11=IFCISHAPEPROFILEDEF(.AREA.,$,$,50.0,120.0,6.0,8.0);".to_string(),
    ]);
    let p = profile(&f, 10);
    close(shoelace(&p), 5600.0);
    let (lo, hi) = poly_box(&p);
    close(lo[0] + hi[0], 0.0);
    close(lo[1] + hi[1], 0.0);
    let mut ext = [hi[0] - lo[0], hi[1] - lo[1]];
    ext.sort_by(|a, b| a.partial_cmp(b).unwrap());
    close(ext[0], 100.0);
    close(ext[1], 200.0);
    close(shoelace(&profile(&f, 11)), 1424.0);
}

#[test]
fn l_shape_area_for_equal_and_unequal_legs() {
    // Area = Depth*t + Width*t - t*t.
    // Depth 10, Width absent (= Depth), t = 2: 20 + 20 - 4 = 36.
    // Depth 10, Width 6, t = 2: 20 + 12 - 4 = 28.
    let f = model(&[
        "#10=IFCLSHAPEPROFILEDEF(.AREA.,$,$,10.0,$,2.0);".to_string(),
        "#11=IFCLSHAPEPROFILEDEF(.AREA.,$,$,10.0,6.0,2.0);".to_string(),
    ]);
    close(shoelace(&profile(&f, 10)), 36.0);
    close(shoelace(&profile(&f, 11)), 28.0);
}

#[test]
fn t_shape_area_is_flange_plus_web() {
    // Flange 100 x 20 = 2000; web (200 - 20) x 10 = 1800; total 3800.
    let f = model(&["#10=IFCTSHAPEPROFILEDEF(.AREA.,$,$,200.0,100.0,10.0,20.0);".to_string()]);
    close(shoelace(&profile(&f, 10)), 3800.0);
}

#[test]
fn u_shape_area_is_web_plus_two_flanges() {
    // Web D x tw = 200 x 10 = 2000; two flanges (B - tw) x tf = 90 x 20 each, 3600; total 5600.
    let f = model(&["#10=IFCUSHAPEPROFILEDEF(.AREA.,$,$,200.0,100.0,10.0,20.0);".to_string()]);
    close(shoelace(&profile(&f, 10)), 5600.0);
}

#[test]
fn arbitrary_profile_clockwise_and_repeated_closing_point_give_ccw_square() {
    // Points 1..4 form the square (0,0),(0,2),(2,2),(2,0): clockwise, so the output must be CCW.
    // Points 5..9 are (0,0),(2,0),(2,2),(0,2),(0,0): the repeated closing point adds nothing.
    let f = model(&[
        pt2(1, 0.0, 0.0),
        pt2(2, 0.0, 2.0),
        pt2(3, 2.0, 2.0),
        pt2(4, 2.0, 0.0),
        pt2(5, 0.0, 0.0),
        pt2(6, 2.0, 0.0),
        pt2(7, 2.0, 2.0),
        pt2(8, 0.0, 2.0),
        pt2(9, 0.0, 0.0),
        "#20=IFCPOLYLINE((#1,#2,#3,#4));".to_string(),
        "#10=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#20);".to_string(),
        "#21=IFCPOLYLINE((#5,#6,#7,#8,#9));".to_string(),
        "#11=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#21);".to_string(),
    ]);
    close(shoelace(&profile(&f, 10)), 4.0);
    close(shoelace(&profile(&f, 11)), 4.0);
}

#[test]
fn arbitrary_profile_concave_l_polyline_area() {
    // (0,0),(2,0),(2,1),(1,1),(1,2),(0,2): a 2x2 square minus a 1x1 corner, area 3.
    let f = model(&[
        pt2(1, 0.0, 0.0),
        pt2(2, 2.0, 0.0),
        pt2(3, 2.0, 1.0),
        pt2(4, 1.0, 1.0),
        pt2(5, 1.0, 2.0),
        pt2(6, 0.0, 2.0),
        "#7=IFCPOLYLINE((#1,#2,#3,#4,#5,#6));".to_string(),
        "#8=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#7);".to_string(),
    ]);
    close(shoelace(&profile(&f, 8)), 3.0);
}

#[test]
fn indexed_curve_without_segments_uses_point_order() {
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST2D(((0.0,0.0),(2.0,0.0),(2.0,2.0),(0.0,2.0)));".to_string(),
        "#2=IFCINDEXEDPOLYCURVE(#1,$,.F.);".to_string(),
        "#3=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#2);".to_string(),
    ]);
    close(shoelace(&profile(&f, 3)), 4.0);
}

#[test]
fn indexed_curve_line_index_segments_define_the_outline() {
    // Points 1=(0,0), 2=(2,0), 3=(0,2), 4=(2,2). The segment order (1,2,4,3) traces the square;
    // following point order would give a self-crossing bow-tie with zero signed area.
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST2D(((0.0,0.0),(2.0,0.0),(0.0,2.0),(2.0,2.0)));".to_string(),
        "#2=IFCINDEXEDPOLYCURVE(#1,(IFCLINEINDEX((1,2,4,3))),.F.);".to_string(),
        "#3=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#2);".to_string(),
    ]);
    close(shoelace(&profile(&f, 3)), 4.0);
}

#[test]
fn composite_curve_reversed_segment_closes_unit_square() {
    // Segment 1: (0,0),(1,0),(1,1). Segment 2 is (0,0),(0,1),(1,1) with SameSense .F., so it is
    // reversed to (1,1),(0,1),(0,0). The concatenation encloses the unit square, area 1.
    let f = model(&[
        pt2(1, 0.0, 0.0),
        pt2(2, 1.0, 0.0),
        pt2(3, 1.0, 1.0),
        pt2(4, 0.0, 1.0),
        "#5=IFCPOLYLINE((#1,#2,#3));".to_string(),
        "#6=IFCPOLYLINE((#1,#4,#3));".to_string(),
        "#7=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#5);".to_string(),
        "#8=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.F.,#6);".to_string(),
        "#9=IFCCOMPOSITECURVE((#7,#8),.F.);".to_string(),
        "#10=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#9);".to_string(),
    ]);
    close(shoelace(&profile(&f, 10)), 1.0);
}

#[test]
fn composite_curve_with_non_polyline_parent_is_unsupported() {
    let f = model(&[
        "#1=IFCTRIMMEDCURVE($,$,$,$,$,$);".to_string(),
        "#2=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#1);".to_string(),
        "#3=IFCCOMPOSITECURVE((#2),.F.);".to_string(),
        "#4=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#3);".to_string(),
    ]);
    assert_eq!(
        unsupported_name(profile_polygon(&f, 4, &opts())),
        "IFCTRIMMEDCURVE"
    );
}

#[test]
fn arbitrary_profile_with_voids_uses_outer_curve_only() {
    // Outer square area 4; the inner square (1,1)-(2,2) is ignored.
    let f = model(&[
        pt2(1, 0.0, 0.0),
        pt2(2, 2.0, 0.0),
        pt2(3, 2.0, 2.0),
        pt2(4, 0.0, 2.0),
        pt2(6, 1.0, 1.0),
        pt2(7, 1.0, 2.0),
        pt2(8, 2.0, 2.0),
        pt2(9, 2.0, 1.0),
        "#5=IFCPOLYLINE((#1,#2,#3,#4));".to_string(),
        "#10=IFCPOLYLINE((#6,#7,#8,#9));".to_string(),
        "#11=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#5,(#10));".to_string(),
    ]);
    close(shoelace(&profile(&f, 11)), 4.0);
}

#[test]
fn derived_profile_scale_multiplies_area() {
    // Parent 2 x 2 (area 4) with operator scale 3: area 4 * 3^2 = 36.
    let f = model(&[
        rect(10, None, 2.0, 2.0),
        dir2(11, 1.0, 0.0),
        dir2(12, 0.0, 1.0),
        pt2(13, 0.0, 0.0),
        "#14=IFCCARTESIANTRANSFORMATIONOPERATOR2D(#11,#12,#13,3.0);".to_string(),
        "#15=IFCDERIVEDPROFILEDEF(.AREA.,$,#10,#14,$);".to_string(),
    ]);
    close(shoelace(&profile(&f, 15)), 36.0);
}

#[test]
fn derived_profile_rotation_keeps_area_and_orientation() {
    // Axis1 = (0,1), Axis2 = (-1,0) is a 90 degree rotation, so the 2 x 1 rectangle keeps area 2
    // and stays counter-clockwise.
    let f = model(&[
        rect(10, None, 2.0, 1.0),
        dir2(11, 0.0, 1.0),
        dir2(12, -1.0, 0.0),
        pt2(13, 0.0, 0.0),
        "#14=IFCCARTESIANTRANSFORMATIONOPERATOR2D(#11,#12,#13,1.0);".to_string(),
        "#15=IFCDERIVEDPROFILEDEF(.AREA.,$,#10,#14,$);".to_string(),
    ]);
    close(shoelace(&profile(&f, 15)), 2.0);
}

#[test]
fn profile_missing_is_missing_error() {
    let f = model(&[]);
    assert_eq!(
        err_of(profile_polygon(&f, 9999, &opts())),
        GeomError::Missing(9999)
    );
}

// ---------------------------------------------------------------------------
// D. Triangulation
// ---------------------------------------------------------------------------

#[test]
fn triangulate_convex_square_covers_area_with_ccw_triangles() {
    check_tris(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 1.0, true);
}

#[test]
fn triangulate_clockwise_square_gives_ccw_triangles() {
    check_tris(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], 1.0, true);
}

#[test]
fn triangulate_regular_hexagon_area() {
    // Regular hexagon of radius 1: area 3*sqrt(3)/2.
    let hex: Vec<[f64; 2]> = (0..6)
        .map(|k| {
            let a = PI / 3.0 * k as f64;
            [a.cos(), a.sin()]
        })
        .collect();
    check_tris(&hex, 3.0 * 3f64.sqrt() / 2.0, true);
}

#[test]
fn triangulate_concave_l_shape_area() {
    // 2 x 2 square minus a 1 x 1 corner: area 3.
    check_tris(
        &[
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ],
        3.0,
        true,
    );
}

#[test]
fn triangulate_concave_u_shape_clockwise_input() {
    // 3 x 2 rectangle minus the notch [1,2] x [1,2]: area 5. The input is clockwise.
    check_tris(
        &[
            [0.0, 2.0],
            [1.0, 2.0],
            [1.0, 1.0],
            [2.0, 1.0],
            [2.0, 2.0],
            [3.0, 2.0],
            [3.0, 0.0],
            [0.0, 0.0],
        ],
        5.0,
        true,
    );
}

#[test]
fn triangulate_concave_star_covers_polygon_area() {
    let star: Vec<[f64; 2]> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { 2.0 } else { 1.0 };
            let a = PI * k as f64 / 5.0;
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    let want = shoelace(&star);
    assert!(want > 0.0);
    check_tris(&star, want, true);
}

#[test]
fn triangulate_collinear_points_are_tolerated() {
    // Unit square with midpoints on every edge: area 1, degenerate triangles are allowed.
    check_tris(
        &[
            [0.0, 0.0],
            [0.5, 0.0],
            [1.0, 0.0],
            [1.0, 0.5],
            [1.0, 1.0],
            [0.5, 1.0],
            [0.0, 1.0],
            [0.0, 0.5],
        ],
        1.0,
        false,
    );
}

#[test]
fn triangulate_duplicate_points_are_tolerated() {
    check_tris(
        &[
            [0.0, 0.0],
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ],
        1.0,
        false,
    );
}

#[test]
fn triangulate_degenerate_inputs_give_no_triangles() {
    // Fewer than three points, and three or more collinear points (zero area), give nothing.
    assert!(triangulate_polygon(&[]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0]]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_empty());
}

#[test]
fn triangulate_is_deterministic_and_indices_are_in_range() {
    let l = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    assert_eq!(triangulate_polygon(&l), triangulate_polygon(&l));
    check_tris(&l, 3.0, true);
}

// ---------------------------------------------------------------------------
// E. Representation items and solids
// ---------------------------------------------------------------------------

#[test]
fn extrusion_rectangle_volume_area_and_bounds() {
    // 4 x 2 rectangle extruded 3 along z: volume 24. Area 2*(8 + 6 + 12) = 52.
    let f = model(&[
        rect(10, None, 4.0, 2.0),
        dir3(11, 0.0, 0.0, 1.0),
        extrude(12, 10, None, 11, 3.0),
    ]);
    let m = item(&f, 12);
    assert_solid(&m, 24.0, 52.0);
    assert_box(m.aabb(), [-2.0, -1.0, 0.0], [2.0, 1.0, 3.0]);
}

#[test]
fn extrusion_direction_is_normalised_before_depth() {
    // ExtrudedDirection (0,0,5) normalises to (0,0,1), so Depth 3 gives height 3.
    let f = model(&[
        rect(10, None, 4.0, 2.0),
        dir3(11, 0.0, 0.0, 5.0),
        extrude(12, 10, None, 11, 3.0),
    ]);
    assert_solid(&item(&f, 12), 24.0, 52.0);
}

#[test]
fn extrusion_position_rotates_then_translates() {
    // Position: x -> +y (RefDirection (0,1,0)), then translation (1,2,3).
    // Rectangle 2 x 1 becomes x in [-0.5,0.5], y in [-1,1]; depth 1 gives z in [0,1].
    // After the translation: x [0.5,1.5], y [1,3], z [3,4]. Volume 2, area 2*(2 + 2 + 1) = 10.
    let f = model(&[
        pt3(20, 1.0, 2.0, 3.0),
        dir3(21, 0.0, 1.0, 0.0),
        ax3(22, 20, None, Some(21)),
        rect(10, None, 2.0, 1.0),
        dir3(11, 0.0, 0.0, 1.0),
        extrude(12, 10, Some(22), 11, 1.0),
    ]);
    let m = item(&f, 12);
    assert_solid(&m, 2.0, 10.0);
    assert_box(m.aabb(), [0.5, 1.0, 3.0], [1.5, 3.0, 4.0]);
}

#[test]
fn extrusion_in_mm_model_is_scaled_to_metres() {
    // 4000 x 2000 mm, 3000 mm deep, length_scale 0.001: a 4 x 2 x 3 m solid.
    let f = model(&[
        rect(10, None, 4000.0, 2000.0),
        dir3(11, 0.0, 0.0, 1.0),
        extrude(12, 10, None, 11, 3000.0),
    ]);
    let m = item_with(&f, 12, &opts_mm());
    assert_solid(&m, 24.0, 52.0);
    assert_box(m.aabb(), [-2.0, -1.0, 0.0], [2.0, 1.0, 3.0]);
}

#[test]
fn extrusion_oblique_direction_shears_the_prism() {
    // Direction (1,0,2) normalised, times depth sqrt(5), is the offset (1,0,2). The top cap is the
    // unit square moved by that offset. Volume = base area * height = 1 * 2 = 2.
    // Bounds: x in [-0.5, 1.5], y in [-0.5, 0.5], z in [0, 2].
    let f = model(&[
        rect(10, None, 1.0, 1.0),
        dir3(11, 1.0, 0.0, 2.0),
        extrude(12, 10, None, 11, 5.0f64.sqrt()),
    ]);
    let m = item(&f, 12);
    assert!(m.signed_volume() > 0.0);
    close(m.volume(), 2.0);
    assert_box(m.aabb(), [-0.5, -0.5, 0.0], [1.5, 0.5, 2.0]);
}

#[test]
fn extrusion_concave_l_profile_has_exact_volume() {
    // L profile area 3, depth 3: volume 9. Perimeter 8, so area 2*3 + 8*3 = 30.
    let f = model(&[
        pt2(1, 0.0, 0.0),
        pt2(2, 2.0, 0.0),
        pt2(3, 2.0, 1.0),
        pt2(4, 1.0, 1.0),
        pt2(5, 1.0, 2.0),
        pt2(6, 0.0, 2.0),
        "#7=IFCPOLYLINE((#1,#2,#3,#4,#5,#6));".to_string(),
        "#8=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#7);".to_string(),
        dir3(9, 0.0, 0.0, 1.0),
        extrude(10, 8, None, 9, 3.0),
    ]);
    assert_solid(&item(&f, 10), 9.0, 30.0);
}

#[test]
fn extrusion_clockwise_profile_still_gives_positive_volume() {
    // The same L outline listed clockwise: the solid must still be outward oriented.
    let f = model(&[
        pt2(1, 0.0, 2.0),
        pt2(2, 1.0, 2.0),
        pt2(3, 1.0, 1.0),
        pt2(4, 2.0, 1.0),
        pt2(5, 2.0, 0.0),
        pt2(6, 0.0, 0.0),
        "#7=IFCPOLYLINE((#1,#2,#3,#4,#5,#6));".to_string(),
        "#8=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#7);".to_string(),
        dir3(9, 0.0, 0.0, 1.0),
        extrude(10, 8, None, 9, 3.0),
    ]);
    assert_solid(&item(&f, 10), 9.0, 30.0);
}

#[test]
fn extrusion_circle_profile_volume_and_area() {
    // 16-gon of radius 2, depth 5: volume 5 * A where A = ngon_area(16, 2).
    // Perimeter = 16 * 2 * 2 * sin(pi/16). Area = 2A + perimeter * 5.
    let f = model(&[
        circle(10, 2.0),
        dir3(11, 0.0, 0.0, 1.0),
        extrude(12, 10, None, 11, 5.0),
    ]);
    let a = ngon_area(16, 2.0);
    let perimeter = 16.0 * 2.0 * 2.0 * (PI / 16.0).sin();
    assert_solid(&item(&f, 12), 5.0 * a, 2.0 * a + perimeter * 5.0);
}

#[test]
fn extrusion_tapered_runs_from_the_swept_area_to_the_end_area() {
    // (v0.5.0) From 4 x 2 at the bottom to 1 x 1 at the top, 3 high: at the share t of the height
    // the section is (4 - 3t)(2 - t), so the volume is 3 * (8 - 5 + 1) = 12.
    let f = model(&[
        rect(10, None, 4.0, 2.0),
        rect(13, None, 1.0, 1.0),
        dir3(11, 0.0, 0.0, 1.0),
        "#12=IFCEXTRUDEDAREASOLIDTAPERED(#10,$,#11,3.0,#13);".to_string(),
    ]);
    close(item(&f, 12).volume(), 12.0);
    // An end area with another number of corners, or none: a prism of the swept area.
    for end in ["#14", "$", "#99"] {
        let f = model(&[
            rect(10, None, 4.0, 2.0),
            circle(14, 1.0),
            dir3(11, 0.0, 0.0, 1.0),
            format!("#12=IFCEXTRUDEDAREASOLIDTAPERED(#10,$,#11,3.0,{end});"),
        ]);
        close(item(&f, 12).volume(), 24.0);
    }
}

#[test]
fn extrusion_propagates_unsupported_curve_error() {
    let f = model(&[
        "#1=IFCTRIMMEDCURVE($,$,$,$,$,$);".to_string(),
        "#2=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#1);".to_string(),
        dir3(3, 0.0, 0.0, 1.0),
        extrude(4, 2, None, 3, 1.0),
    ]);
    assert_eq!(
        unsupported_name(item_mesh(&f, 4, &opts())),
        "IFCTRIMMEDCURVE"
    );
}

#[test]
fn extrusion_missing_profile_is_missing() {
    let f = model(&[dir3(3, 0.0, 0.0, 1.0), extrude(4, 99, None, 3, 1.0)]);
    assert_eq!(err_of(item_mesh(&f, 4, &opts())), GeomError::Missing(99));
}

#[test]
fn faceted_cube_volume_area_and_bounds() {
    // Cube of side 2: volume 8, area 6 * 4 = 24, bounds [0,2]^3.
    let f = model(&cube_brep(0, 2.0, false, ".T."));
    let m = item(&f, 42);
    assert_solid(&m, 8.0, 24.0);
    assert_box(m.aabb(), [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
}

#[test]
fn faceted_brep_orientation_flag_reverses_loops() {
    // Loops written reversed with Orientation .F.: the contract reverses them back, so the
    // solid is outward again with volume 8.
    let f = model(&cube_brep(0, 2.0, true, ".F."));
    assert_solid(&item(&f, 42), 8.0, 24.0);
}

#[test]
fn faceted_brep_inward_loops_with_false_flag_give_negative_signed_volume() {
    // Outward loops with Orientation .F. are reversed to inward, so the signed volume is -8.
    let f = model(&cube_brep(0, 2.0, false, ".F."));
    let m = item(&f, 42);
    close(m.volume(), 8.0);
    close(m.signed_volume(), -8.0);
}

#[test]
fn faceted_brep_with_voids_uses_only_the_outer_shell() {
    // Outer cube volume 8 (shell 41); the void shell 141 of a unit cube is ignored.
    let mut lines = cube_brep(0, 2.0, false, ".T.");
    lines.extend(cube_brep(100, 1.0, false, ".T."));
    lines.push("#60=IFCFACETEDBREPWITHVOIDS(#41,(#141));".to_string());
    let f = model(&lines);
    assert_solid(&item(&f, 60), 8.0, 24.0);
}

#[test]
fn surface_model_single_open_face_has_its_area() {
    // One 2 x 2 face in an open shell: surface area 4.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 2.0, 0.0, 0.0),
        pt3(3, 2.0, 2.0, 0.0),
        pt3(4, 0.0, 2.0, 0.0),
        "#5=IFCPOLYLOOP((#1,#2,#3,#4));".to_string(),
        "#6=IFCFACEOUTERBOUND(#5,.T.);".to_string(),
        "#7=IFCFACE((#6));".to_string(),
        "#8=IFCOPENSHELL((#7));".to_string(),
        "#9=IFCSHELLBASEDSURFACEMODEL((#8));".to_string(),
    ]);
    close(item(&f, 9).surface_area(), 4.0);
}

#[test]
fn surface_model_inner_bound_is_a_hole() {
    // (v0.5.0) Outer 2 x 2 square with a 1 x 1 hole: area 3.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 2.0, 0.0, 0.0),
        pt3(3, 2.0, 2.0, 0.0),
        pt3(4, 0.0, 2.0, 0.0),
        pt3(6, 0.5, 0.5, 0.0),
        pt3(7, 1.5, 0.5, 0.0),
        pt3(8, 1.5, 1.5, 0.0),
        pt3(9, 0.5, 1.5, 0.0),
        "#5=IFCPOLYLOOP((#1,#2,#3,#4));".to_string(),
        "#10=IFCPOLYLOOP((#6,#7,#8,#9));".to_string(),
        "#11=IFCFACEOUTERBOUND(#5,.T.);".to_string(),
        "#12=IFCFACEBOUND(#10,.T.);".to_string(),
        "#13=IFCFACE((#11,#12));".to_string(),
        "#14=IFCOPENSHELL((#13));".to_string(),
        "#15=IFCSHELLBASEDSURFACEMODEL((#14));".to_string(),
    ]);
    close(item(&f, 15).surface_area(), 3.0);
}

#[test]
fn surface_model_uses_first_bound_when_no_outer_bound() {
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 2.0, 0.0, 0.0),
        pt3(3, 2.0, 2.0, 0.0),
        pt3(4, 0.0, 2.0, 0.0),
        "#5=IFCPOLYLOOP((#1,#2,#3,#4));".to_string(),
        "#6=IFCFACEBOUND(#5,.T.);".to_string(),
        "#7=IFCFACE((#6));".to_string(),
        "#8=IFCOPENSHELL((#7));".to_string(),
        "#9=IFCSHELLBASEDSURFACEMODEL((#8));".to_string(),
    ]);
    close(item(&f, 9).surface_area(), 4.0);
}

#[test]
fn surface_model_skips_degenerate_face_without_error() {
    // A face whose loop has only two points is skipped; the 2 x 2 face still counts.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 2.0, 0.0, 0.0),
        pt3(3, 2.0, 2.0, 0.0),
        pt3(4, 0.0, 2.0, 0.0),
        "#5=IFCPOLYLOOP((#1,#2,#3,#4));".to_string(),
        "#6=IFCFACEOUTERBOUND(#5,.T.);".to_string(),
        "#7=IFCFACE((#6));".to_string(),
        "#10=IFCPOLYLOOP((#1,#2));".to_string(),
        "#11=IFCFACEOUTERBOUND(#10,.T.);".to_string(),
        "#12=IFCFACE((#11));".to_string(),
        "#8=IFCOPENSHELL((#7,#12));".to_string(),
        "#9=IFCSHELLBASEDSURFACEMODEL((#8));".to_string(),
    ]);
    close(item(&f, 9).surface_area(), 4.0);
}

#[test]
fn face_based_surface_model_of_closed_cube() {
    // The six faces of a 2-cube in one connected face set: volume 8, area 24.
    let (mut lines, faces) = cube_faces(0, 2.0, false, ".T.");
    lines.push(format!("#90=IFCCONNECTEDFACESET({});", list(&faces)));
    lines.push("#91=IFCFACEBASEDSURFACEMODEL((#90));".to_string());
    let f = model(&lines);
    assert_solid(&item(&f, 91), 8.0, 24.0);
}

#[test]
fn triangulated_face_set_uses_pn_index_mapping() {
    // CoordIndex value 3 maps through PnIndex (1,2,4) to point 4 = (0,0,5), so the single
    // triangle is (0,0,0), (2,0,0), (0,0,5): area 1/2 * 2 * 5 = 5. Without the mapping it would be 2.
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(2.0,0.0,0.0),(0.0,2.0,0.0),(0.0,0.0,5.0)));"
            .to_string(),
        "#2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3)),(1,2,4));".to_string(),
    ]);
    close(item(&f, 2).surface_area(), 5.0);
}

#[test]
fn triangulated_face_set_closed_tetrahedron_volume() {
    // Tetrahedron O, X, Y, Z = unit axes, outward faces. Volume 1/6.
    // Area = three right triangles of area 1/2 plus an equilateral triangle of side sqrt(2).
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(1.0,0.0,0.0),(0.0,1.0,0.0),(0.0,0.0,1.0)));"
            .to_string(),
        "#2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,3,2),(1,2,4),(1,4,3),(2,3,4)),$);".to_string(),
    ]);
    assert_solid(&item(&f, 2), 1.0 / 6.0, 1.5 + 3f64.sqrt() / 2.0);
}

#[test]
fn polygonal_face_set_unit_cube() {
    // Six quads with outward orientation: volume 1, area 6.
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(1.0,0.0,0.0),(1.0,1.0,0.0),(0.0,1.0,0.0),(0.0,0.0,1.0),(1.0,0.0,1.0),(1.0,1.0,1.0),(0.0,1.0,1.0)));"
            .to_string(),
        "#2=IFCINDEXEDPOLYGONALFACE((1,4,3,2));".to_string(),
        "#3=IFCINDEXEDPOLYGONALFACE((5,6,7,8));".to_string(),
        "#4=IFCINDEXEDPOLYGONALFACE((1,2,6,5));".to_string(),
        "#5=IFCINDEXEDPOLYGONALFACE((4,8,7,3));".to_string(),
        "#6=IFCINDEXEDPOLYGONALFACE((2,3,7,6));".to_string(),
        "#7=IFCINDEXEDPOLYGONALFACE((1,5,8,4));".to_string(),
        "#8=IFCPOLYGONALFACESET(#1,.T.,(#2,#3,#4,#5,#6,#7),$);".to_string(),
    ]);
    assert_solid(&item(&f, 8), 1.0, 6.0);
}

#[test]
fn bounding_box_item_corner_and_dimensions() {
    // Corner (1,2,3), dimensions 2 x 3 x 4: bounds [1,3] x [2,5] x [3,7]; volume 24, area 52.
    let f = model(&[pt3(1, 1.0, 2.0, 3.0), bbox_item(2, 1, 2.0, 3.0, 4.0)]);
    let m = item(&f, 2);
    assert_solid(&m, 24.0, 52.0);
    assert_box(m.aabb(), [1.0, 2.0, 3.0], [3.0, 5.0, 7.0]);
}

#[test]
fn block_item_from_position_along_axes() {
    // Position (1,1,1); lengths 1, 2, 3: box [1,2] x [1,3] x [1,4], volume 6.
    let f = model(&[
        pt3(1, 1.0, 1.0, 1.0),
        ax3(2, 1, None, None),
        "#3=IFCBLOCK(#2,1.0,2.0,3.0);".to_string(),
    ]);
    let m = item(&f, 3);
    assert_solid(&m, 6.0, 22.0);
    assert_box(m.aabb(), [1.0, 1.0, 1.0], [2.0, 3.0, 4.0]);
}

#[test]
fn right_circular_cylinder_volume_and_height() {
    // 16-sided cylinder, radius 2, height 5: volume 5 * ngon_area(16, 2), z from 0 to 5.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        ax3(2, 1, None, None),
        "#3=IFCRIGHTCIRCULARCYLINDER(#2,5.0,2.0);".to_string(),
    ]);
    let m = item(&f, 3);
    close(m.volume(), 5.0 * ngon_area(16, 2.0));
    close(m.aabb().min[2], 0.0);
    close(m.aabb().max[2], 5.0);
}

#[test]
fn swept_disk_single_segment_is_a_prism_per_segment() {
    // Directrix of length 10 with radius 1 and 16 sides: volume 10 * ngon_area(16, 1).
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 10.0, 0.0, 0.0),
        "#3=IFCPOLYLINE((#1,#2));".to_string(),
        "#4=IFCSWEPTDISKSOLID(#3,1.0,0.0,0.0,1.0);".to_string(),
    ]);
    let m = item(&f, 4);
    assert!(m.signed_volume() > 0.0);
    close(m.volume(), 10.0 * ngon_area(16, 1.0));
}

#[test]
fn swept_disk_two_segments_sum_their_prisms() {
    // Segments of length 10 and 5: one closed prism each, so the appended volumes add to
    // 15 * ngon_area(16, 1). Joints may overlap, so the sum is not reduced.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 10.0, 0.0, 0.0),
        pt3(3, 10.0, 5.0, 0.0),
        "#4=IFCPOLYLINE((#1,#2,#3));".to_string(),
        "#5=IFCSWEPTDISKSOLID(#4,1.0,0.0,0.0,1.0);".to_string(),
    ]);
    close(item(&f, 5).signed_volume(), 15.0 * ngon_area(16, 1.0));
}

#[test]
fn swept_disk_inner_radius_and_parameters_are_ignored() {
    // Inner radius 0.5 and the parameters 0 and 1 change nothing: volume 10 * ngon_area(16, 1).
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(2, 10.0, 0.0, 0.0),
        "#3=IFCPOLYLINE((#1,#2));".to_string(),
        "#4=IFCSWEPTDISKSOLID(#3,1.0,0.5,0.0,1.0);".to_string(),
    ]);
    close(item(&f, 4).volume(), 10.0 * ngon_area(16, 1.0));
}

#[test]
fn swept_disk_indexed_curve_directrix_in_3d() {
    // Points (0,0,0), (4,0,0), (4,3,0) give segments of length 4 and 3: volume 7 * ngon_area(16, 1).
    let f = model(&[
        "#1=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(4.0,0.0,0.0),(4.0,3.0,0.0)));".to_string(),
        "#2=IFCINDEXEDPOLYCURVE(#1,$,.F.);".to_string(),
        "#3=IFCSWEPTDISKSOLID(#2,1.0,0.0,0.0,1.0);".to_string(),
    ]);
    close(item(&f, 3).signed_volume(), 7.0 * ngon_area(16, 1.0));
}

#[test]
fn mapped_item_applies_map_origin_then_target_translation() {
    // Map origin (1,0,0), target translation (10,0,0): the unit box moves to x in [11,12].
    let f = mapped_model(
        1.0,
        1.0,
        vec![
            pt3(10, 10.0, 0.0, 0.0),
            "#8=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#10,$,$);".to_string(),
        ],
    );
    let m = item(&f, 9);
    assert_solid(&m, 1.0, 6.0);
    assert_box(m.aabb(), [11.0, 0.0, 0.0], [12.0, 1.0, 1.0]);
}

#[test]
fn mapped_item_uniform_scale_multiplies_volume() {
    // Target scale 2: the unit box becomes a 2-cube, volume 8, area 24.
    let f = mapped_model(
        1.0,
        0.0,
        vec![
            pt3(10, 0.0, 0.0, 0.0),
            "#8=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#10,2.0,$);".to_string(),
        ],
    );
    assert_solid(&item(&f, 9), 8.0, 24.0);
}

#[test]
fn mapped_item_nonuniform_scale_per_axis() {
    // Column scales 2, 3, 4 along x, y, z: the unit box becomes 2 x 3 x 4, volume 24, area 52.
    let f = mapped_model(
        1.0,
        0.0,
        vec![
            pt3(10, 0.0, 0.0, 0.0),
            "#8=IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM($,$,#10,2.0,$,3.0,4.0);".to_string(),
        ],
    );
    assert_solid(&item(&f, 9), 24.0, 52.0);
}

#[test]
fn mapped_item_mirror_keeps_outward_orientation() {
    // Scale -1 mirrors the unit box to [-1,0]^3. Its signed volume must stay positive.
    let f = mapped_model(
        1.0,
        0.0,
        vec![
            pt3(10, 0.0, 0.0, 0.0),
            "#8=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#10,-1.0,$);".to_string(),
        ],
    );
    let m = item(&f, 9);
    assert_solid(&m, 1.0, 6.0);
    assert_box(m.aabb(), [-1.0, -1.0, -1.0], [0.0, 0.0, 0.0]);
}

#[test]
fn mapped_item_target_translation_is_scaled_to_metres() {
    // A 1000 mm box and a 1000 mm target translation at length_scale 0.001: bounds [1,2] x [0,1]^2.
    let f = mapped_model(
        1000.0,
        0.0,
        vec![
            pt3(10, 1000.0, 0.0, 0.0),
            "#8=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#10,$,$);".to_string(),
        ],
    );
    let m = item_with(&f, 9, &opts_mm());
    assert_solid(&m, 1.0, 6.0);
    assert_box(m.aabb(), [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
}

#[test]
fn boolean_difference_cuts_the_second_operand_out() {
    // (v0.5.0) The unit cube takes a corner off the 2-cube: volume 8 - 1, and the same area,
    // because the notch has as much surface as it takes away.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 2.0, 2.0, 2.0),
        bbox_item(3, 1, 1.0, 1.0, 1.0),
        "#4=IFCBOOLEANRESULT(.DIFFERENCE.,#2,#3);".to_string(),
    ]);
    assert_solid(&item(&f, 4), 7.0, 24.0);
}

#[test]
fn boolean_intersection_returns_first_operand_only() {
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 2.0, 2.0, 2.0),
        bbox_item(3, 1, 1.0, 1.0, 1.0),
        "#4=IFCBOOLEANRESULT(.INTERSECTION.,#2,#3);".to_string(),
    ]);
    assert_solid(&item(&f, 4), 8.0, 24.0);
}

#[test]
fn boolean_union_appends_both_operands() {
    // Disjoint 2-cube (volume 8, area 24) and unit cube at x = 5 (volume 1, area 6) are appended.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        pt3(5, 5.0, 0.0, 0.0),
        bbox_item(2, 1, 2.0, 2.0, 2.0),
        bbox_item(6, 5, 1.0, 1.0, 1.0),
        "#4=IFCBOOLEANRESULT(.UNION.,#2,#6);".to_string(),
    ]);
    assert_solid(&item(&f, 4), 9.0, 30.0);
}

#[test]
fn boolean_clipping_result_ignores_a_second_operand_that_cannot_be_read() {
    // The second operand is a half-space without a surface; the first operand is returned.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 2.0, 2.0, 2.0),
        "#5=IFCHALFSPACESOLID($,.T.);".to_string(),
        "#4=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#2,#5);".to_string(),
    ]);
    close(item(&f, 4).volume(), 8.0);
}

#[test]
fn boolean_unsupported_first_operand_is_reported() {
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 2.0, 2.0, 2.0),
        "#5=IFCADVANCEDBREP($);".to_string(),
        "#4=IFCBOOLEANRESULT(.DIFFERENCE.,#5,#2);".to_string(),
    ]);
    assert_eq!(
        unsupported_name(item_mesh(&f, 4, &opts())),
        "IFCADVANCEDBREP"
    );
}

#[test]
fn unsupported_item_carries_type_name_and_id() {
    let f = model(&["#10=IFCADVANCEDBREP($);".to_string()]);
    assert_eq!(
        err_of(item_mesh(&f, 10, &opts())),
        GeomError::Unsupported("IFCADVANCEDBREP".to_string(), 10)
    );
}

// ---------------------------------------------------------------------------
// F. Representation choice and products
// ---------------------------------------------------------------------------

#[test]
fn body_is_preferred_over_axis() {
    // Axis listed first holds a unit box; Body holds a 2-cube: the 2-cube wins (volume 8).
    let f = rep_model(vec![], &[("Axis", vec![2]), ("Body", vec![4])]);
    assert_solid(&product(&f, 900), 8.0, 24.0);
}

#[test]
fn body_is_preferred_over_box() {
    // Box listed first holds a 3-cube (volume 27); Body is the 2-cube (volume 8).
    let f = rep_model(vec![], &[("Box", vec![3]), ("Body", vec![4])]);
    assert_solid(&product(&f, 900), 8.0, 24.0);
}

#[test]
fn body_is_preferred_over_facetation() {
    // Facetation listed first (cube, volume 8); Body is the unit box (volume 1).
    let f = rep_model(vec![], &[("Facetation", vec![142]), ("Body", vec![2])]);
    close(product(&f, 900).volume(), 1.0);
}

#[test]
fn facetation_is_preferred_over_other_identifiers() {
    // With no Body, Facetation (volume 8) is chosen over an identifier "Mesh" (volume 1).
    let f = rep_model(vec![], &[("Mesh", vec![2]), ("Facetation", vec![142])]);
    close(product(&f, 900).volume(), 8.0);
}

#[test]
fn facetation_is_preferred_over_box() {
    let f = rep_model(vec![], &[("Box", vec![3]), ("Facetation", vec![142])]);
    close(product(&f, 900).volume(), 8.0);
}

#[test]
fn facetation_is_preferred_over_axis() {
    let f = rep_model(vec![], &[("Axis", vec![2]), ("Facetation", vec![142])]);
    close(product(&f, 900).volume(), 8.0);
}

#[test]
fn other_identifier_is_preferred_over_box() {
    // "Mesh" (unit box) beats Box (3-cube, volume 27).
    let f = rep_model(vec![], &[("Box", vec![3]), ("Mesh", vec![2])]);
    close(product(&f, 900).volume(), 1.0);
}

#[test]
fn excluded_identifiers_are_never_chosen_as_other() {
    // Clearance and Annotation are excluded, so the Box (volume 27) is chosen.
    let f = rep_model(
        vec![],
        &[
            ("Clearance", vec![2]),
            ("Annotation", vec![2]),
            ("Box", vec![3]),
        ],
    );
    close(product(&f, 900).volume(), 27.0);
}

#[test]
fn first_body_representation_wins() {
    let f = rep_model(vec![], &[("Body", vec![2]), ("Body", vec![3])]);
    close(product(&f, 900).volume(), 1.0);
}

#[test]
fn body_identifier_is_case_insensitive() {
    let f = rep_model(vec![], &[("Box", vec![3]), ("body", vec![4])]);
    close(product(&f, 900).volume(), 8.0);
}

#[test]
fn only_excluded_identifiers_give_no_geometry() {
    let f = rep_model(
        vec![],
        &[
            ("Axis", vec![2]),
            ("Annotation", vec![3]),
            ("Survey", vec![4]),
        ],
    );
    assert!(matches!(product_mesh(&f, 900, &opts()), Ok(None)));
}

#[test]
fn box_representation_is_used_when_alone() {
    let f = rep_model(vec![], &[("Box", vec![3])]);
    close(product(&f, 900).volume(), 27.0);
}

#[test]
fn product_without_representation_gives_none() {
    let f = model(&[pt3(1, 0.0, 0.0, 0.0), wall(900, None, None)]);
    assert!(matches!(product_mesh(&f, 900, &opts()), Ok(None)));
}

#[test]
fn representation_with_no_items_gives_none() {
    let f = rep_model(vec![], &[("Body", vec![])]);
    assert!(matches!(product_mesh(&f, 900, &opts()), Ok(None)));
}

#[test]
fn product_without_placement_keeps_representation_coordinates() {
    // Unit box at the origin with no ObjectPlacement: bounds stay [0,1]^3.
    let f = rep_model(vec![], &[("Body", vec![2])]);
    assert_box(product(&f, 900).aabb(), [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
}

#[test]
fn product_placement_rotates_then_translates_in_mm_model() {
    // Box 2000 x 1000 x 1000 mm at the origin. Placement: origin (1,2,0) m, x rotated to +y.
    // R90 maps (px,py,pz) to (-py,px,pz): x in [0,2] becomes y in [0,2], y in [0,1] becomes
    // x in [-1,0]. After the translation: x in [0,1], y in [2,4], z in [0,1]. Volume 2, area 10.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 2000.0, 1000.0, 1000.0),
        shape_rep(800, "Body", &[2]),
        pds(850, &[800]),
        pt3(20, 1000.0, 2000.0, 0.0),
        dir3(21, 0.0, 1.0, 0.0),
        ax3(22, 20, None, Some(21)),
        lplace(23, None, 22),
        wall(900, Some(23), Some(850)),
    ]);
    let m = product_mesh(&f, 900, &opts_mm()).unwrap().unwrap();
    assert_solid(&m, 2.0, 10.0);
    assert_box(m.aabb(), [0.0, 2.0, 0.0], [1.0, 4.0, 1.0]);
}

#[test]
fn product_with_several_items_appends_their_meshes() {
    // Unit box (volume 1) and 2-cube (volume 8), both at the origin: appended, volume 9, area 30.
    let f = rep_model(vec![], &[("Body", vec![2, 4])]);
    assert_solid(&product(&f, 900), 9.0, 30.0);
}

#[test]
fn product_skips_failing_item_when_another_succeeds() {
    let f = rep_model(
        vec!["#10=IFCADVANCEDBREP($);".to_string()],
        &[("Body", vec![10, 3])],
    );
    close(product(&f, 900).volume(), 27.0);
}

#[test]
fn product_returns_first_error_when_every_item_fails() {
    // IFCADVANCEDBREP comes first, so its error is returned (IFCSPHERE is not a supported item).
    let f = rep_model(
        vec![
            "#10=IFCADVANCEDBREP($);".to_string(),
            "#11=IFCSPHERE($,$);".to_string(),
        ],
        &[("Body", vec![10, 11])],
    );
    assert_eq!(
        err_of(product_mesh(&f, 900, &opts())),
        GeomError::Unsupported("IFCADVANCEDBREP".to_string(), 10)
    );
}

#[test]
fn product_with_dangling_item_reference_is_missing() {
    let f = rep_model(vec![], &[("Body", vec![999])]);
    assert_eq!(
        err_of(product_mesh(&f, 900, &opts())),
        GeomError::Missing(999)
    );
}

#[test]
fn product_missing_placement_is_missing() {
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 1.0, 1.0, 1.0),
        shape_rep(800, "Body", &[2]),
        pds(850, &[800]),
        wall(900, Some(777), Some(850)),
    ]);
    assert_eq!(
        err_of(product_mesh(&f, 900, &opts())),
        GeomError::Missing(777)
    );
}

#[test]
fn product_missing_product_is_missing() {
    let f = model(&[]);
    assert_eq!(
        err_of(product_mesh(&f, 9999, &opts())),
        GeomError::Missing(9999)
    );
}

// ---------------------------------------------------------------------------
// G. Batch products
// ---------------------------------------------------------------------------

#[test]
fn product_meshes_keeps_input_order_and_per_entry_results() {
    // 902 holds a 3-cube (27), 900 a unit box (1), 901 has no representation, 9999 is absent.
    let f = model(&[
        pt3(1, 0.0, 0.0, 0.0),
        bbox_item(2, 1, 1.0, 1.0, 1.0),
        bbox_item(3, 1, 3.0, 3.0, 3.0),
        shape_rep(800, "Body", &[2]),
        shape_rep(801, "Body", &[3]),
        pds(850, &[800]),
        pds(851, &[801]),
        wall(900, None, Some(850)),
        wall(901, None, None),
        wall(902, None, Some(851)),
    ]);
    let r = product_meshes(&f, &[902, 900, 901, 9999], &opts());
    let ids: Vec<u64> = r.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![902, 900, 901, 9999]);
    match &r[0].1 {
        Ok(Some(m)) => close(m.volume(), 27.0),
        other => panic!("product 902: {other:?}"),
    }
    match &r[1].1 {
        Ok(Some(m)) => close(m.volume(), 1.0),
        other => panic!("product 900: {other:?}"),
    }
    assert!(matches!(r[2].1, Ok(None)));
    assert_eq!(err_of(r[3].1.clone()), GeomError::Missing(9999));
}

#[test]
fn product_meshes_entries_match_product_mesh() {
    let f = rep_model(vec![], &[("Body", vec![3])]);
    let r = product_meshes(&f, &[900], &opts());
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].0, 900);
    assert_eq!(r[0].1, product_mesh(&f, 900, &opts()));
}
