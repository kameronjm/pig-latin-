#![allow(clippy::vec_init_then_push)]
//! Independent acceptance suite for plumb-clash (clash-tester-A).
//!
//! Black-box: uses only the public API of plumb-clash (including the plumb_math
//! types it re-exports), rayon (a direct dependency, used to check that results do
//! not depend on the thread count), and std. Every expected value is derived by hand
//! from docs/ARCHITECTURE.md ("plumb-clash" section); derivations are in comments.
#![allow(dead_code)]

use plumb_clash::{
    mesh_distance, meshes_intersect, point_in_mesh, triangle_distance, triangles_intersect, Aabb,
    Clash, ClashEngine, ClashKind, ClashTest, ElemId, Mesh, Vec3,
};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn boxed(min: Vec3, max: Vec3) -> Mesh {
    Mesh::box_mesh(&Aabb { min, max })
}

/// Box [0,1]^3.
fn unit_box() -> Mesh {
    boxed([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
}

/// One mesh per triangle, each with its own three vertices.
fn tri_mesh(tris: &[[Vec3; 3]]) -> Mesh {
    let mut m = Mesh::new();
    for t in tris {
        let base = m.positions.len() as u32;
        m.positions.extend_from_slice(t);
        m.triangles.push([base, base + 1, base + 2]);
    }
    m
}

fn engine_meshes(list: &[(ElemId, Mesh)]) -> ClashEngine<'_> {
    ClashEngine::new(list.iter().map(|(id, m)| (*id, m)))
}

/// Single-set test over `ids`, all other fields default (tolerance 0, no clearance).
fn single(ids: &[ElemId]) -> ClashTest {
    ClashTest {
        name: "single".to_string(),
        set_a: ids.to_vec(),
        ..Default::default()
    }
}

fn two_sets(a: &[ElemId], b: &[ElemId]) -> ClashTest {
    ClashTest {
        name: "two".to_string(),
        set_a: a.to_vec(),
        set_b: b.to_vec(),
        ..Default::default()
    }
}

fn with_tolerance(mut t: ClashTest, tol: f64) -> ClashTest {
    t.tolerance = tol;
    t
}

fn with_clearance(mut t: ClashTest, c: f64) -> ClashTest {
    t.clearance = Some(c);
    t
}

fn with_ignore(mut t: ClashTest, pairs: &[(ElemId, ElemId)]) -> ClashTest {
    t.ignore_pairs = pairs.to_vec();
    t
}

fn pairs(clashes: &[Clash]) -> Vec<(ElemId, ElemId)> {
    clashes.iter().map(|c| (c.a, c.b)).collect()
}

fn all_ids(n: u64) -> Vec<ElemId> {
    (0..n).collect()
}

/// n x n grid of boxes in the z = [0, size] layer. Box (i, j) has id i*n + j and
/// spans [pitch*i, pitch*i+size] x [pitch*j, pitch*j+size] x [0, size].
fn grid_boxes(n: usize, pitch: f64, size: f64) -> Vec<(ElemId, Mesh)> {
    let mut v = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let x = i as f64 * pitch;
            let y = j as f64 * pitch;
            let id = (i * n + j) as ElemId;
            v.push((id, boxed([x, y, 0.0], [x + size, y + size, size])));
        }
    }
    v
}

fn run_in_pool(threads: usize, engine: &ClashEngine<'_>, test: &ClashTest) -> Vec<Clash> {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .expect("thread pool");
    pool.install(|| engine.run(test))
}

fn close(actual: f64, expected: f64) {
    let tol = 1e-9 * expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual}"
    );
}

fn close_v(actual: Vec3, expected: Vec3) {
    for k in 0..3 {
        close(actual[k], expected[k]);
    }
}

fn vsub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vdot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vcross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn vlen(a: Vec3) -> f64 {
    vdot(a, a).sqrt()
}

/// True if p lies on the closed, non-degenerate triangle t (tolerance 1e-9).
fn on_triangle(p: Vec3, t: &[Vec3; 3]) -> bool {
    let e1 = vsub(t[1], t[0]);
    let e2 = vsub(t[2], t[0]);
    let n = vcross(e1, e2);
    let w = vsub(p, t[0]);
    if vdot(w, n).abs() / vlen(n) > 1e-9 {
        return false;
    }
    let d00 = vdot(e1, e1);
    let d01 = vdot(e1, e2);
    let d11 = vdot(e2, e2);
    let d20 = vdot(w, e1);
    let d21 = vdot(w, e2);
    let denom = d00 * d11 - d01 * d01;
    let v = (d11 * d20 - d01 * d21) / denom;
    let u2 = (d00 * d21 - d01 * d20) / denom;
    let u = 1.0 - v - u2;
    u >= -1e-9 && v >= -1e-9 && u2 >= -1e-9
}

/// Concave L-shaped prism: footprint [0,2]x[0,2] minus [1,2]x[1,2], height 1, so
/// volume = 3 (footprint area 3). Built by hand with outward-oriented triangles.
fn l_prism() -> Mesh {
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    // top z = 1, counter-clockwise seen from +z
    tris.push([[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 2.0, 1.0]]);
    tris.push([[0.0, 0.0, 1.0], [1.0, 2.0, 1.0], [0.0, 2.0, 1.0]]);
    tris.push([[1.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 1.0, 1.0]]);
    tris.push([[1.0, 0.0, 1.0], [2.0, 1.0, 1.0], [1.0, 1.0, 1.0]]);
    // bottom z = 0, clockwise seen from +z (outward is -z)
    tris.push([[0.0, 0.0, 0.0], [1.0, 2.0, 0.0], [1.0, 0.0, 0.0]]);
    tris.push([[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [1.0, 2.0, 0.0]]);
    tris.push([[1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 0.0, 0.0]]);
    tris.push([[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 1.0, 0.0]]);
    // sides: for each counter-clockwise footprint edge p->q, quad (p0,q0,q1,p1)
    let edges: [([f64; 2], [f64; 2]); 6] = [
        ([0.0, 0.0], [2.0, 0.0]),
        ([2.0, 0.0], [2.0, 1.0]),
        ([2.0, 1.0], [1.0, 1.0]),
        ([1.0, 1.0], [1.0, 2.0]),
        ([1.0, 2.0], [0.0, 2.0]),
        ([0.0, 2.0], [0.0, 0.0]),
    ];
    for (p, q) in edges {
        let p0 = [p[0], p[1], 0.0];
        let q0 = [q[0], q[1], 0.0];
        let q1 = [q[0], q[1], 1.0];
        let p1 = [p[0], p[1], 1.0];
        tris.push([p0, q0, q1]);
        tris.push([p0, q1, p1]);
    }
    tri_mesh(&tris)
}

// ---------------------------------------------------------------------------
// plumb_math inputs used by the suite: signed volume and box construction
// ---------------------------------------------------------------------------

#[test]
fn box_mesh_is_outward_oriented_with_positive_signed_volume() {
    // Box 2 x 3 x 4 has volume 24; outward orientation gives a positive signed volume.
    let m = boxed([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]);
    assert!(m.signed_volume() > 0.0);
    close(m.signed_volume(), 24.0);
}

#[test]
fn l_prism_is_outward_oriented_with_positive_signed_volume() {
    // Footprint area 3 times height 1.
    let m = l_prism();
    assert!(
        m.signed_volume() > 0.0,
        "signed volume {}",
        m.signed_volume()
    );
    close(m.signed_volume(), 3.0);
}

#[test]
fn l_prism_has_the_expected_surface_area() {
    // Top + bottom = 2 * 3 = 6; sides: perimeter 8 * height 1 = 8. Total 14.
    close(l_prism().surface_area(), 14.0);
}

// ---------------------------------------------------------------------------
// ClashEngine: construction, len, aabb
// ---------------------------------------------------------------------------

#[test]
fn engine_with_no_meshes_is_empty() {
    let engine = ClashEngine::new(Vec::<(ElemId, &Mesh)>::new());
    assert_eq!(engine.len(), 0);
    assert!(engine.is_empty());
    assert!(engine.run(&single(&[1, 2])).is_empty());
}

#[test]
fn engine_len_counts_every_kept_mesh() {
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    assert_eq!(engine.len(), 3);
    assert!(!engine.is_empty());
}

#[test]
fn engine_ignores_empty_mesh() {
    let list = vec![(1, Mesh::new()), (2, unit_box())];
    let engine = engine_meshes(&list);
    assert_eq!(engine.len(), 1);
    assert!(engine.aabb(1).is_none());
    assert!(engine.aabb(2).is_some());
}

#[test]
fn engine_ignores_mesh_without_triangles() {
    // Positions but no triangles: Mesh::is_empty() is true, so the engine drops it.
    let positions_only = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        triangles: vec![],
    };
    let list = vec![(5, positions_only)];
    let engine = engine_meshes(&list);
    assert_eq!(engine.len(), 0);
    assert!(engine.is_empty());
    assert!(engine.aabb(5).is_none());
}

#[test]
fn engine_repeated_id_keeps_last_mesh_and_counts_once() {
    let list = vec![
        (7, unit_box()),
        (7, boxed([10.0, 10.0, 10.0], [11.0, 11.0, 11.0])),
    ];
    let engine = engine_meshes(&list);
    assert_eq!(engine.len(), 1);
    let bb = engine.aabb(7).expect("id 7 is kept");
    close_v(bb.min, [10.0, 10.0, 10.0]);
    close_v(bb.max, [11.0, 11.0, 11.0]);
}

#[test]
fn engine_aabb_is_the_mesh_bounds() {
    let list = vec![(4, boxed([-1.0, 2.0, 0.5], [3.0, 2.5, 4.0]))];
    let engine = engine_meshes(&list);
    let bb = engine.aabb(4).expect("id 4 is kept");
    close_v(bb.min, [-1.0, 2.0, 0.5]);
    close_v(bb.max, [3.0, 2.5, 4.0]);
}

#[test]
fn single_set_tests_every_unordered_pair_once() {
    // Three identical boxes: all three pairs intersect (coplanar faces).
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2, 3]));
    assert_eq!(pairs(&out), vec![(1, 2), (1, 3), (2, 3)]);
}

#[test]
fn single_set_duplicate_ids_give_one_pair() {
    // Candidate pairs are distinct ids only; (1,2) is tested once.
    let list = vec![(1, unit_box()), (2, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn single_set_ids_without_mesh_are_ignored() {
    // Id 42 has no mesh in the engine, so only (1,2) can be reported.
    let list = vec![(1, unit_box()), (2, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2, 42]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn single_set_output_is_sorted_by_a_then_b() {
    let list = vec![
        (5, unit_box()),
        (3, unit_box()),
        (9, unit_box()),
        (1, unit_box()),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[5, 3, 9, 1]));
    assert_eq!(
        pairs(&out),
        vec![(1, 3), (1, 5), (1, 9), (3, 5), (3, 9), (5, 9)]
    );
    // Single-set: a < b in every reported clash.
    assert!(out.iter().all(|c| c.a < c.b));
}

#[test]
fn two_set_pairs_only_cross_between_the_sets() {
    // set_a = {1,2}, set_b = {3}: (1,2) is not a candidate because both are in set_a.
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&two_sets(&[1, 2], &[3]));
    assert_eq!(pairs(&out), vec![(1, 3), (2, 3)]);
}

#[test]
fn two_set_a_is_the_element_taken_from_set_a() {
    // Element 2 is only in set_a and 1 only in set_b, so the reported a must be 2.
    let list = vec![(1, unit_box()), (2, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&two_sets(&[2], &[1]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].a, 2);
    assert_eq!(out[0].b, 1);
}

#[test]
fn two_set_element_in_both_sets_is_reported_once_with_smaller_id_first() {
    // Both 1 and 2 are in both sets; the unordered pair {1,2} is reported once, a = 1.
    let list = vec![(1, unit_box()), (2, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&two_sets(&[1, 2], &[1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn two_set_same_id_in_both_sets_is_not_paired_with_itself() {
    let list = vec![(1, unit_box())];
    let engine = engine_meshes(&list);
    assert!(engine.run(&two_sets(&[1], &[1])).is_empty());
}

#[test]
fn two_set_output_is_sorted_by_a_then_b_with_a_from_set_a() {
    // Candidates: {2,1}->(a=2,b=1), {2,5}->(2,5), {9,1}->(9,1), {9,5}->(9,5).
    // Pair {2,9} is not a candidate (both only in set_a); {1,5} neither (both only in set_b).
    let list = vec![
        (1, unit_box()),
        (2, unit_box()),
        (5, unit_box()),
        (9, unit_box()),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&two_sets(&[9, 2], &[5, 1]));
    assert_eq!(pairs(&out), vec![(2, 1), (2, 5), (9, 1), (9, 5)]);
}

#[test]
fn empty_set_b_means_single_set_over_set_a() {
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    let out = engine.run(&two_sets(&[1, 2, 3], &[]));
    assert_eq!(pairs(&out), vec![(1, 2), (1, 3), (2, 3)]);
}

#[test]
fn empty_set_a_gives_no_clashes() {
    let list = vec![(1, unit_box()), (2, unit_box())];
    let engine = engine_meshes(&list);
    assert!(engine.run(&two_sets(&[], &[1, 2])).is_empty());
}

#[test]
fn ignore_pairs_skips_the_pair_in_either_order() {
    // Ignoring (3,1) removes the unordered pair {1,3}.
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    let t = with_ignore(single(&[1, 2, 3]), &[(3, 1)]);
    assert_eq!(pairs(&engine.run(&t)), vec![(1, 2), (2, 3)]);
}

#[test]
fn ignore_pairs_for_an_unknown_pair_changes_nothing() {
    let list = vec![(1, unit_box()), (2, unit_box()), (3, unit_box())];
    let engine = engine_meshes(&list);
    let t = with_ignore(single(&[1, 2, 3]), &[(7, 8)]);
    assert_eq!(engine.run(&t).len(), 3);
}

#[test]
fn default_clash_test_has_zero_tolerance_and_no_clearance() {
    let t = ClashTest::default();
    assert_eq!(t.tolerance, 0.0);
    assert!(t.clearance.is_none());
    assert!(t.set_b.is_empty());
    assert!(t.ignore_pairs.is_empty());
}

// ---------------------------------------------------------------------------
// Hard clashes
// ---------------------------------------------------------------------------

#[test]
fn overlapping_boxes_are_a_hard_clash() {
    let list = vec![
        (1, boxed([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])),
        (2, boxed([1.0, 0.0, 0.0], [3.0, 2.0, 2.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!((out[0].a, out[0].b), (1, 2));
}

#[test]
fn hard_clash_point_is_centre_of_aabb_intersection() {
    // Intersection of [0,2]^3 and [1,3]x[0,2]x[0,2] is [1,2]x[0,2]x[0,2]; centre (1.5,1,1).
    let list = vec![
        (1, boxed([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])),
        (2, boxed([1.0, 0.0, 0.0], [3.0, 2.0, 2.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    close_v(out[0].point, [1.5, 1.0, 1.0]);
}

#[test]
fn face_sharing_boxes_are_hard_with_zero_tolerance() {
    // Shared face x = 1: touching counts as intersecting.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn face_sharing_hard_point_lies_on_the_shared_face() {
    // Intersection AABB is [1,1]x[0,1]x[0,1]; its centre is (1, 0.5, 0.5).
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    close_v(out[0].point, [1.0, 0.5, 0.5]);
}

#[test]
fn the_point_of_boxes_that_touch_but_for_a_rounding_error_lies_between_their_faces() {
    // A long ceiling on a wall, in each direction. Written to 1e-10 m, their faces miss each other or
    // overlap by that much.
    for off in [-1e-10, 0.0, 1e-10] {
        for axis in 0..3 {
            let turned = |[x, y, z]: Vec3| -> Vec3 {
                let mut p = [0.0; 3];
                p[axis] = z;
                p[(axis + 1) % 3] = x;
                p[(axis + 2) % 3] = y;
                p
            };
            let wall = boxed(turned([0.0, 0.0, 0.0]), turned([4.0, 0.2, 3.0]));
            let ceiling = boxed(turned([-20.0, -5.0, 3.0 + off]), turned([4.0, 5.0, 3.1]));
            let list = [(1, wall), (2, ceiling)];
            let engine = engine_meshes(&list);
            let out = engine.run(&single(&[1, 2]));
            assert_eq!(pairs(&out), vec![(1, 2)]);
            close_v(out[0].point, turned([2.0, 0.1, 3.0]));
        }
    }
}

#[test]
fn face_sharing_boxes_not_reported_with_tolerance_0_01() {
    // Intersection extent in x is 0 < 0.01.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&[1, 2]), 0.01));
    assert!(out.is_empty());
}

#[test]
fn boxes_touching_along_an_edge_are_hard_with_zero_tolerance() {
    // Share the edge x = 1, y = 1 for z in [0,1].
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 1.0, 0.0], [2.0, 2.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
    close_v(out[0].point, [1.0, 1.0, 0.5]);
}

#[test]
fn boxes_touching_at_a_corner_are_hard_with_zero_tolerance() {
    // Single shared point (1,1,1).
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 1.0, 1.0], [2.0, 2.0, 2.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
    close_v(out[0].point, [1.0, 1.0, 1.0]);
}

#[test]
fn box_inside_another_without_surface_contact_is_hard() {
    // Containment: [0.4,0.6]^3 lies inside [0,1]^3 and touches no face.
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    assert_eq!(pairs(&out), vec![(1, 2)]);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!(out[0].distance, 0.0);
}

#[test]
fn contained_box_hard_point_is_the_small_box_centre() {
    // Intersection AABB equals the small box [0.4,0.6]^3; centre (0.5,0.5,0.5).
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&single(&[1, 2]));
    close_v(out[0].point, [0.5, 0.5, 0.5]);
}

#[test]
fn containment_is_reported_whichever_id_is_the_container() {
    // Container has id 7, contained box id 3: sorted output has a = 3, b = 7.
    let list = vec![
        (7, unit_box()),
        (3, boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6])),
    ];
    let engine = engine_meshes(&list);
    assert_eq!(pairs(&engine.run(&single(&[7, 3]))), vec![(3, 7)]);
}

#[test]
fn hard_tolerance_is_inclusive_of_an_extent_equal_to_it() {
    // Overlap in x is [0.5,1], extent 0.5 exactly; tolerance 0.5 keeps it (>=).
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&[1, 2]), 0.5));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn hard_tolerance_above_the_extent_suppresses_the_clash() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine
        .run(&with_tolerance(single(&[1, 2]), 0.51))
        .is_empty());
}

#[test]
fn hard_tolerance_requires_every_extent_to_pass() {
    // Overlap [1.9,2] x [0,2] x [0,2]: x extent 0.1, y and z extents 2. Tolerance 0.5 fails on x.
    let list = vec![
        (1, boxed([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])),
        (2, boxed([1.9, 0.0, 0.0], [3.0, 2.0, 2.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_tolerance(single(&[1, 2]), 0.5)).is_empty());
}

#[test]
fn hard_tolerance_passes_when_every_extent_is_large_enough() {
    // Same boxes; x extent 0.1 >= 0.05 and y, z extents 2 >= 0.05.
    let list = vec![
        (1, boxed([0.0, 0.0, 0.0], [2.0, 2.0, 2.0])),
        (2, boxed([1.9, 0.0, 0.0], [3.0, 2.0, 2.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&[1, 2]), 0.05));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn tolerance_applies_to_the_extent_of_a_contained_box() {
    // Small box extents 0.2 (0.6 - 0.4): tolerance 0.1 keeps it.
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6])),
    ];
    let engine = engine_meshes(&list);
    assert_eq!(
        pairs(&engine.run(&with_tolerance(single(&[1, 2]), 0.1))),
        vec![(1, 2)]
    );
}

#[test]
fn tolerance_larger_than_contained_extent_suppresses_it() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_tolerance(single(&[1, 2]), 0.3)).is_empty());
}

#[test]
fn negative_tolerance_is_ignored() {
    // Tolerance applies only if > 0, so a face-sharing pair is still reported.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&[1, 2]), -1.0));
    assert_eq!(pairs(&out), vec![(1, 2)]);
}

#[test]
fn tolerance_filtered_intersection_is_not_reported_as_clearance() {
    // Overlap 0.1 in x is rejected by tolerance 0.5. Intersecting pairs are never
    // reported as clearance, so with clearance 1.0 the output is still empty.
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.9, 0.0, 0.0], [1.9, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let t = with_clearance(with_tolerance(single(&[1, 2]), 0.5), 1.0);
    assert!(engine.run(&t).is_empty());
}

#[test]
fn intersecting_pair_is_reported_once_as_hard_when_clearance_is_set() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 1.0));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!(out[0].distance, 0.0);
}

// ---------------------------------------------------------------------------
// Clearance clashes
// ---------------------------------------------------------------------------

#[test]
fn gap_of_0_03_is_a_clearance_clash_within_0_05() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 0.05));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Clearance);
    assert_eq!((out[0].a, out[0].b), (1, 2));
}

#[test]
fn clearance_distance_is_the_gap() {
    // Faces at x = 1 and x = 1.03 are the closest faces; distance 0.03.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 0.05));
    close(out[0].distance, 0.03);
}

#[test]
fn gap_of_0_06_is_not_reported_with_clearance_0_05() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.06, 0.0, 0.0], [2.06, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine
        .run(&with_clearance(single(&[1, 2]), 0.05))
        .is_empty());
}

#[test]
fn clearance_point_is_midpoint_of_the_closest_points_for_a_face_gap() {
    // Closest points have x = 1 and x = 1.03 (y, z not unique), so the midpoint x is 1.015.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 0.05));
    close(out[0].point[0], 1.015);
    assert!(out[0].point[1] >= -1e-9 && out[0].point[1] <= 1.0 + 1e-9);
    assert!(out[0].point[2] >= -1e-9 && out[0].point[2] <= 1.0 + 1e-9);
}

#[test]
fn clearance_corner_pair_point_is_unique_midpoint() {
    // Boxes [0,1]^3 and [2,3]^3: unique closest points (1,1,1) and (2,2,2); distance sqrt(3).
    let list = vec![
        (1, unit_box()),
        (2, boxed([2.0, 2.0, 2.0], [3.0, 3.0, 3.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 1.8));
    assert_eq!(out.len(), 1);
    close(out[0].distance, 3.0f64.sqrt());
    close_v(out[0].point, [1.5, 1.5, 1.5]);
}

#[test]
fn clearance_corner_pair_not_reported_when_clearance_is_below_sqrt3() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([2.0, 2.0, 2.0], [3.0, 3.0, 3.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_clearance(single(&[1, 2]), 1.7)).is_empty());
}

#[test]
fn clearance_uses_surface_distance_not_aabb_distance() {
    // Triangles A: x + y <= 1 (corner (0,0,0)); B: x + y >= 2.4 (corner (1.2,1.2,0)).
    // Surface distance = (2.4 - 1) / sqrt(2) = 0.98995. AABB distance is only 0.283.
    let a = tri_mesh(&[[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
    let b = tri_mesh(&[[[1.2, 1.2, 0.0], [3.0, 1.2, 0.0], [1.2, 3.0, 0.0]]]);
    let list = vec![(1, a), (2, b)];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 1.0));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Clearance);
    close(out[0].distance, 1.4 / 2.0f64.sqrt());
}

#[test]
fn clearance_below_surface_distance_is_not_reported_even_if_aabbs_are_close() {
    // Same triangles as above: surface distance 0.98995 is not < 0.9.
    let a = tri_mesh(&[[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
    let b = tri_mesh(&[[[1.2, 1.2, 0.0], [3.0, 1.2, 0.0], [1.2, 3.0, 0.0]]]);
    let list = vec![(1, a), (2, b)];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_clearance(single(&[1, 2]), 0.9)).is_empty());
}

#[test]
fn clearance_gap_exactly_equal_to_clearance_is_not_reported() {
    // Gap 0.5 is exact in binary; the rule is strict (distance < clearance).
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.5, 0.0, 0.0], [2.5, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_clearance(single(&[1, 2]), 0.5)).is_empty());
}

#[test]
fn clearance_gap_just_below_clearance_is_reported() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.5, 0.0, 0.0], [2.5, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&[1, 2]), 0.5000001));
    assert_eq!(out.len(), 1);
    close(out[0].distance, 0.5);
}

#[test]
fn clearance_none_disables_clearance_checks() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&single(&[1, 2])).is_empty());
}

#[test]
fn clearance_zero_disables_clearance_checks() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine.run(&with_clearance(single(&[1, 2]), 0.0)).is_empty());
}

#[test]
fn clearance_negative_disables_clearance_checks() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    assert!(engine
        .run(&with_clearance(single(&[1, 2]), -1.0))
        .is_empty());
}

#[test]
fn clearance_is_not_affected_by_tolerance() {
    // Tolerance is documented only for hard clashes; the clearance pair is still reported.
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let t = with_tolerance(with_clearance(single(&[1, 2]), 0.05), 1.0);
    let out = engine.run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Clearance);
}

#[test]
fn clearance_pair_skipped_when_listed_in_ignore_pairs() {
    let list = vec![
        (1, unit_box()),
        (2, boxed([1.03, 0.0, 0.0], [2.03, 1.0, 1.0])),
    ];
    let engine = engine_meshes(&list);
    let t = with_ignore(with_clearance(single(&[1, 2]), 0.05), &[(2, 1)]);
    assert!(engine.run(&t).is_empty());
}

// ---------------------------------------------------------------------------
// triangles_intersect
// ---------------------------------------------------------------------------

/// Big triangle in z = 0 with x, y >= 0 and x + y <= 4.
fn t_big() -> [Vec3; 3] {
    [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]
}

#[test]
fn triangles_crossing_through_the_plane_intersect() {
    // Vertical segment at (1,0.5) crosses z = 0 at (1,0.5,0), inside t_big.
    let t2 = [[1.0, 0.5, -1.0], [1.0, 0.5, 1.0], [1.5, 0.5, 0.0]];
    assert!(triangles_intersect(&t_big(), &t2));
}

#[test]
fn triangles_piercing_outside_the_other_triangle_do_not_intersect() {
    // Plane crossings lie at x + y = 10 > 4, outside t_big.
    let t2 = [[5.0, 5.0, -1.0], [5.0, 5.0, 1.0], [6.0, 5.0, 0.0]];
    assert!(!triangles_intersect(&t_big(), &t2));
}

#[test]
fn coplanar_overlapping_triangles_intersect() {
    let t2 = [[0.5, 0.5, 0.0], [3.0, 0.5, 0.0], [0.5, 3.0, 0.0]];
    assert!(triangles_intersect(&t_big(), &t2));
}

#[test]
fn coplanar_disjoint_triangles_do_not_intersect() {
    let t2 = [[5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.0, 1.0, 0.0]];
    assert!(!triangles_intersect(&t_big(), &t2));
}

#[test]
fn triangles_touching_at_a_single_vertex_intersect() {
    // Shared vertex (4,0,0); t_v otherwise lies at z = 1 (and z = 0 only at that vertex).
    let t_v = [[4.0, 0.0, 0.0], [5.0, 0.0, 1.0], [4.0, -1.0, 1.0]];
    assert!(triangles_intersect(&t_big(), &t_v));
}

#[test]
fn coplanar_triangles_sharing_an_edge_intersect() {
    // Shared hypotenuse from (0,4,0) to (4,0,0).
    let t_e = [[0.0, 4.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]];
    assert!(triangles_intersect(&t_big(), &t_e));
}

#[test]
fn parallel_triangles_apart_do_not_intersect() {
    let t2 = [[0.0, 0.0, 0.5], [4.0, 0.0, 0.5], [0.0, 4.0, 0.5]];
    assert!(!triangles_intersect(&t_big(), &t2));
}

#[test]
fn degenerate_point_triangle_inside_triangle_intersects() {
    let p = [[1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
    assert!(triangles_intersect(&t_big(), &p));
}

#[test]
fn degenerate_point_triangle_outside_triangle_does_not_intersect() {
    let p = [[5.0, 5.0, 0.0], [5.0, 5.0, 0.0], [5.0, 5.0, 0.0]];
    assert!(!triangles_intersect(&t_big(), &p));
}

#[test]
fn degenerate_point_triangle_off_the_plane_does_not_intersect() {
    let p = [[1.0, 1.0, 0.1], [1.0, 1.0, 0.1], [1.0, 1.0, 0.1]];
    assert!(!triangles_intersect(&t_big(), &p));
}

#[test]
fn degenerate_segment_crossing_triangle_intersects() {
    // Segment y = 0.5, z = 0 from x = -1 to x = 2 enters t_big for x in [0, 2].
    let seg = [[-1.0, 0.5, 0.0], [2.0, 0.5, 0.0], [-1.0, 0.5, 0.0]];
    assert!(triangles_intersect(&t_big(), &seg));
}

#[test]
fn two_equal_degenerate_points_intersect() {
    let p = [[1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 2.0, 3.0]];
    let q = p;
    assert!(triangles_intersect(&p, &q));
}

// ---------------------------------------------------------------------------
// triangle_distance
// ---------------------------------------------------------------------------

/// Triangle with corners (0,0,0), (1,0,0), (0,1,0).
fn t_unit_z0() -> [Vec3; 3] {
    [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
}

#[test]
fn parallel_triangles_distance_is_the_plane_separation() {
    // Triangles in z = 0 and z = 3 with the same xy footprint: distance 3.
    let t2 = [[0.0, 0.0, 3.0], [1.0, 0.0, 3.0], [0.0, 1.0, 3.0]];
    let (d, pa, pb) = triangle_distance(&t_unit_z0(), &t2);
    close(d, 3.0);
    assert!(
        on_triangle(pa, &t_unit_z0()),
        "pa {pa:?} must lie on the first triangle"
    );
    assert!(
        on_triangle(pb, &t2),
        "pb {pb:?} must lie on the second triangle"
    );
    close(vlen(vsub(pa, pb)), d);
}

#[test]
fn triangle_distance_is_zero_when_triangles_intersect() {
    let t2 = [[1.0, 0.5, -1.0], [1.0, 0.5, 1.0], [1.5, 0.5, 0.0]];
    let (d, _, _) = triangle_distance(&t_big(), &t2);
    assert_eq!(d, 0.0);
}

#[test]
fn triangle_distance_vertex_pair_has_unique_closest_points() {
    // t1 has max x = 1 only at (1,0,0); t2 has min x = 3 only at (3,0,0). Distance 2.
    let t1 = t_unit_z0();
    let t2 = [[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0]];
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    close(d, 2.0);
    close_v(pa, [1.0, 0.0, 0.0]);
    close_v(pb, [3.0, 0.0, 0.0]);
}

#[test]
fn triangle_distance_point_to_triangle_has_unique_closest_points() {
    // Degenerate point p = (0.2,0.2,5) above the interior of t1: distance 5, foot (0.2,0.2,0).
    let p = [[0.2, 0.2, 5.0], [0.2, 0.2, 5.0], [0.2, 0.2, 5.0]];
    let (d, pa, pb) = triangle_distance(&p, &t_unit_z0());
    close(d, 5.0);
    close_v(pa, [0.2, 0.2, 5.0]);
    close_v(pb, [0.2, 0.2, 0.0]);
}

#[test]
fn triangle_distance_skew_degenerate_segments_has_unique_closest_points() {
    // Segment along x at y = 0, z = 0 and segment along y at x = 0.5, z = 2: distance 2.
    let s1 = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
    let s2 = [[0.5, -1.0, 2.0], [0.5, 1.0, 2.0], [0.5, -1.0, 2.0]];
    let (d, pa, pb) = triangle_distance(&s1, &s2);
    close(d, 2.0);
    close_v(pa, [0.5, 0.0, 0.0]);
    close_v(pb, [0.5, 0.0, 2.0]);
}

#[test]
fn triangle_distance_between_two_points_is_their_euclidean_distance() {
    let p = [[1.0, 2.0, 2.0], [1.0, 2.0, 2.0], [1.0, 2.0, 2.0]];
    let q = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
    let (d, _, _) = triangle_distance(&p, &q);
    close(d, 3.0);
}

#[test]
fn point_in_mesh_centre_of_box_is_inside() {
    assert!(point_in_mesh([0.5, 0.5, 0.5], &unit_box()));
}

#[test]
fn point_in_mesh_points_beyond_each_face_of_box_are_outside() {
    let m = unit_box();
    for p in [
        [-0.5, 0.5, 0.5],
        [1.5, 0.5, 0.5],
        [0.5, -0.5, 0.5],
        [0.5, 1.5, 0.5],
        [0.5, 0.5, -0.5],
        [0.5, 0.5, 1.5],
    ] {
        assert!(!point_in_mesh(p, &m), "{p:?} should be outside");
    }
}

#[test]
fn point_in_mesh_for_translated_box() {
    // Box [10,12]^3: (11,11,11) inside; (9,11,11) and (13,11,11) outside.
    let m = boxed([10.0, 10.0, 10.0], [12.0, 12.0, 12.0]);
    assert!(point_in_mesh([11.0, 11.0, 11.0], &m));
    assert!(!point_in_mesh([9.0, 11.0, 11.0], &m));
    assert!(!point_in_mesh([13.0, 11.0, 11.0], &m));
}

#[test]
fn point_in_mesh_l_prism_arms_are_inside() {
    // Left arm x in [0,1], y in [0,2]; bottom arm x in [0,2], y in [0,1].
    let m = l_prism();
    assert!(point_in_mesh([0.5, 1.5, 0.5], &m));
    assert!(point_in_mesh([1.5, 0.5, 0.5], &m));
}

#[test]
fn point_in_mesh_l_prism_notch_is_outside() {
    // (1.5,1.5) lies in the removed square [1,2]x[1,2].
    assert!(!point_in_mesh([1.5, 1.5, 0.5], &l_prism()));
}

#[test]
fn point_in_mesh_l_prism_outside_its_footprint_is_outside() {
    let m = l_prism();
    assert!(!point_in_mesh([2.5, 0.5, 0.5], &m));
    assert!(!point_in_mesh([0.5, 2.5, 0.5], &m));
}

#[test]
fn point_in_mesh_l_prism_above_and_below_are_outside() {
    let m = l_prism();
    assert!(point_in_mesh([0.5, 0.5, 0.9], &m));
    assert!(!point_in_mesh([0.5, 0.5, 1.2], &m));
    assert!(!point_in_mesh([0.5, 0.5, -0.2], &m));
}

// ---------------------------------------------------------------------------
// meshes_intersect
// ---------------------------------------------------------------------------

#[test]
fn meshes_intersect_overlapping_boxes() {
    assert!(meshes_intersect(
        &unit_box(),
        &boxed([0.5, 0.5, 0.5], [1.5, 1.5, 1.5])
    ));
}

#[test]
fn meshes_intersect_disjoint_boxes() {
    assert!(!meshes_intersect(
        &unit_box(),
        &boxed([3.0, 0.0, 0.0], [4.0, 1.0, 1.0])
    ));
}

#[test]
fn meshes_intersect_face_touching_boxes() {
    assert!(meshes_intersect(
        &unit_box(),
        &boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])
    ));
}

#[test]
fn meshes_intersect_contained_box_is_true_in_both_orders() {
    let big = unit_box();
    let small = boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6]);
    assert!(meshes_intersect(&big, &small));
    assert!(meshes_intersect(&small, &big));
}

#[test]
fn meshes_intersect_is_false_when_either_mesh_is_empty() {
    assert!(!meshes_intersect(&Mesh::new(), &unit_box()));
    assert!(!meshes_intersect(&unit_box(), &Mesh::new()));
}

#[test]
fn meshes_intersect_is_false_for_mesh_with_positions_but_no_triangles() {
    let positions_only = Mesh {
        positions: vec![[0.5, 0.5, 0.5]],
        triangles: vec![],
    };
    assert!(!meshes_intersect(&positions_only, &unit_box()));
}

#[test]
fn meshes_intersect_arm_box_is_contained_in_l_prism() {
    // Box [0.2,0.8] x [1.2,1.8] x [0.2,0.8] sits inside the left arm.
    let arm = boxed([0.2, 1.2, 0.2], [0.8, 1.8, 0.8]);
    assert!(meshes_intersect(&l_prism(), &arm));
}

#[test]
fn meshes_intersect_box_in_the_notch_does_not_intersect_l_prism() {
    // Box [1.2,1.8]^2 x [0.2,0.8] lies inside the removed square and touches nothing.
    let notch = boxed([1.2, 1.2, 0.2], [1.8, 1.8, 0.8]);
    assert!(!meshes_intersect(&l_prism(), &notch));
}

// ---------------------------------------------------------------------------
// mesh_distance
// ---------------------------------------------------------------------------

#[test]
fn mesh_distance_of_separated_boxes_is_the_gap() {
    // Faces x = 1 and x = 1.5: distance 0.5; closest points have x = 1 and x = 1.5.
    let a = unit_box();
    let b = boxed([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    let (d, pa, pb) = mesh_distance(&a, &b, 1.0).expect("gap 0.5 < 1.0");
    close(d, 0.5);
    close(pa[0], 1.0);
    close(pb[0], 1.5);
    close(vlen(vsub(pa, pb)), d);
}

#[test]
fn mesh_distance_is_none_when_gap_exceeds_max() {
    let a = unit_box();
    let b = boxed([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 0.4).is_none());
}

#[test]
fn mesh_distance_boundary_is_strict() {
    // Distance 0.5 is not < 0.5, so None (the contract says "if < max").
    let a = unit_box();
    let b = boxed([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 0.5).is_none());
}

#[test]
fn mesh_distance_of_overlapping_boxes_is_zero() {
    // Triangle distance is 0.0 for intersecting triangles, so the surface minimum is 0.
    let a = unit_box();
    let b = boxed([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
    let (d, _, _) = mesh_distance(&a, &b, 1.0).expect("0 < 1");
    assert_eq!(d, 0.0);
}

#[test]
fn mesh_distance_with_zero_max_is_none_even_for_intersecting_meshes() {
    // 0.0 < 0.0 is false.
    let a = unit_box();
    let b = boxed([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
    assert!(mesh_distance(&a, &b, 0.0).is_none());
}

#[test]
fn mesh_distance_uses_surfaces_for_a_box_inside_another() {
    // Small box [0.4,0.6]^3 inside [0,1]^3: every surface point of the small box is
    // at least 0.4 from the outer surface, and 0.4 is attained. Containment is ignored.
    let big = unit_box();
    let small = boxed([0.4, 0.4, 0.4], [0.6, 0.6, 0.6]);
    let (d, _, _) = mesh_distance(&small, &big, 1.0).expect("0.4 < 1.0");
    close(d, 0.4);
    assert!(mesh_distance(&small, &big, 0.3).is_none());
}

#[test]
fn mesh_distance_of_diagonal_corner_boxes_has_unique_closest_points() {
    // Corners (1,1,1) of [0,1]^3 and (2,2,2) of [2,3]^3: distance sqrt(3).
    let a = unit_box();
    let b = boxed([2.0, 2.0, 2.0], [3.0, 3.0, 3.0]);
    let (d, pa, pb) = mesh_distance(&a, &b, 2.0).expect("sqrt(3) < 2");
    close(d, 3.0f64.sqrt());
    close_v(pa, [1.0, 1.0, 1.0]);
    close_v(pb, [2.0, 2.0, 2.0]);
}

#[test]
fn hard_result_is_identical_for_one_and_four_threads() {
    let list = grid_boxes(20, 0.9, 1.0);
    let engine = engine_meshes(&list);
    let t = with_tolerance(single(&all_ids(400)), 0.05);
    let one = run_in_pool(1, &engine, &t);
    let four = run_in_pool(4, &engine, &t);
    assert_eq!(one, four);
    assert_eq!(one.len(), 1482);
}

#[test]
fn clearance_result_is_identical_for_one_and_four_threads() {
    let list = grid_boxes(20, 1.5, 1.0);
    let engine = engine_meshes(&list);
    let t = with_clearance(single(&all_ids(400)), 0.6);
    let one = run_in_pool(1, &engine, &t);
    let four = run_in_pool(4, &engine, &t);
    assert_eq!(one, four);
}

#[test]
fn grid_of_axis_neighbours_gives_760_clearance_clashes() {
    // Pitch 1.5, size 1: gap 0.5 between axis neighbours (380 + 380 = 760 pairs).
    // Diagonal neighbours are 0.7071 apart, above clearance 0.6, so they are excluded.
    let list = grid_boxes(20, 1.5, 1.0);
    let engine = engine_meshes(&list);
    let out = engine.run(&with_clearance(single(&all_ids(400)), 0.6));
    assert_eq!(out.len(), 760);
    assert!(out.iter().all(|c| c.kind == ClashKind::Clearance));
    assert!(out.iter().all(|c| (c.distance - 0.5).abs() <= 1e-9));
}

#[test]
fn grid_with_overlapping_neighbours_gives_1482_hard_clashes() {
    // Pitch 0.9, size 1: overlap 0.1 between x, y and diagonal neighbours.
    // Offsets (0,1): 380, (1,-1): 361, (1,0): 380, (1,1): 361 -> 1482. Tolerance 0.05 keeps all.
    let list = grid_boxes(20, 0.9, 1.0);
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&all_ids(400)), 0.05));
    assert_eq!(out.len(), 1482);
    assert!(out
        .iter()
        .all(|c| c.kind == ClashKind::Hard && c.distance == 0.0));
}

#[test]
fn grid_overlaps_are_suppressed_by_tolerance_above_0_1() {
    // Every overlap extent is 0.1, so tolerance 0.15 removes them all.
    let list = grid_boxes(20, 0.9, 1.0);
    let engine = engine_meshes(&list);
    assert!(engine
        .run(&with_tolerance(single(&all_ids(400)), 0.15))
        .is_empty());
}

#[test]
fn grid_hard_point_of_neighbour_pair_is_overlap_centre() {
    // Ids 0 (i=0,j=0) and 20 (i=1,j=0). Overlap x in [0.9,1.0], y in [0,1], z in [0,1].
    let list = grid_boxes(20, 0.9, 1.0);
    let engine = engine_meshes(&list);
    let out = engine.run(&with_tolerance(single(&all_ids(400)), 0.05));
    let c = out
        .iter()
        .find(|c| c.a == 0 && c.b == 20)
        .expect("neighbour pair (0,20) is reported");
    close_v(c.point, [0.95, 0.5, 0.5]);
}
