//! Behavioural tests for plumb-clash, with expected values computed by hand
//! from the contract in docs/ARCHITECTURE.md.

use plumb_clash::{
    mesh_distance, meshes_intersect, point_in_mesh, triangle_distance, triangles_intersect, Aabb,
    ClashEngine, ClashKind, ClashTest, Mesh, Vec3,
};

fn boxed(min: Vec3, max: Vec3) -> Mesh {
    Mesh::box_mesh(&Aabb { min, max })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn vclose(a: Vec3, b: Vec3) -> bool {
    (0..3).all(|i| close(a[i], b[i]))
}

fn single(ids: &[u64]) -> ClashTest {
    ClashTest {
        name: "t".into(),
        set_a: ids.to_vec(),
        ..Default::default()
    }
}

fn two(a: &[u64], b: &[u64]) -> ClashTest {
    ClashTest {
        name: "t".into(),
        set_a: a.to_vec(),
        set_b: b.to_vec(),
        ..Default::default()
    }
}

/// L-shaped prism: footprint (0,0),(2,0),(2,1),(1,1),(1,2),(0,2), height 1.
fn l_prism() -> Mesh {
    let foot = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let mut positions = Vec::new();
    for p in foot {
        positions.push([p[0], p[1], 0.0]);
    }
    for p in foot {
        positions.push([p[0], p[1], 1.0]);
    }
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    // Bottom cap, facing -z: fan from vertex 0 reversed.
    for i in 1..5u32 {
        triangles.push([0, i + 1, i]);
    }
    // Top cap, facing +z.
    for i in 1..5u32 {
        triangles.push([6, 6 + i, 6 + i + 1]);
    }
    // Sides.
    for i in 0..6u32 {
        let j = (i + 1) % 6;
        triangles.push([i, j, 6 + j]);
        triangles.push([i, 6 + j, 6 + i]);
    }
    Mesh {
        positions,
        triangles,
    }
}

// ---------- hard clashes ----------

#[test]
fn overlapping_boxes_are_hard_with_intersection_centre() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let out = eng.run(&two(&[1], &[2]));
    assert_eq!(out.len(), 1);
    let c = &out[0];
    assert_eq!((c.a, c.b), (1, 2));
    assert_eq!(c.kind, ClashKind::Hard);
    assert_eq!(c.distance, 0.0);
    // Intersection is [0.5, 1]^3, centre 0.75.
    assert!(vclose(c.point, [0.75; 3]));
}

#[test]
fn disjoint_boxes_do_not_clash() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0; 3], [3.0; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    assert!(eng.run(&single(&[1, 2])).is_empty());
}

#[test]
fn face_sharing_boxes_hard_at_zero_tolerance_only() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let out = eng.run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
    // Touching point: intersection box is the face x = 1.
    assert!(vclose(out[0].point, [1.0, 0.5, 0.5]));

    let tol = ClashTest {
        tolerance: 0.01,
        ..single(&[1, 2])
    };
    assert!(eng.run(&tol).is_empty());
}

#[test]
fn tolerance_rejects_thin_overlap_only_on_thin_axis() {
    // Overlap is 0.005 thick in x and 1 in y and z.
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.995, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let tol = ClashTest {
        tolerance: 0.01,
        ..single(&[1, 2])
    };
    assert!(eng.run(&tol).is_empty());
    let loose = ClashTest {
        tolerance: 0.001,
        ..single(&[1, 2])
    };
    assert_eq!(eng.run(&loose).len(), 1);
}

#[test]
fn box_inside_another_without_contact_is_hard() {
    let outer = boxed([0.0; 3], [10.0; 3]);
    let inner = boxed([4.0; 3], [5.0; 3]);
    let eng = ClashEngine::new([(1, &outer), (2, &inner)]);
    let out = eng.run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!((out[0].a, out[0].b), (1, 2));
}

#[test]
fn tolerance_suppresses_clearance_for_intersecting_pair() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.995, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let t = ClashTest {
        tolerance: 0.01,
        clearance: Some(0.5),
        ..single(&[1, 2])
    };
    assert!(eng.run(&t).is_empty());
}

// ---------- clearance ----------

#[test]
fn clearance_reports_gap_of_003_with_005() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([1.03, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    let out = eng.run(&t);
    assert_eq!(out.len(), 1);
    let c = &out[0];
    assert_eq!(c.kind, ClashKind::Clearance);
    assert!(close(c.distance, 0.03), "distance {}", c.distance);
    // Midpoint of closest points on x = 1 and x = 1.03.
    assert!(close(c.point[0], 1.015), "x {}", c.point[0]);
}

#[test]
fn clearance_nothing_at_006_and_nothing_below_gap() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let far = boxed([1.06, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &far)]);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    assert!(eng.run(&t).is_empty());

    let near = boxed([1.03, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng2 = ClashEngine::new([(1, &a), (2, &near)]);
    let small = ClashTest {
        clearance: Some(0.02),
        ..single(&[1, 2])
    };
    assert!(eng2.run(&small).is_empty());
}

#[test]
fn clearance_none_or_nonpositive_is_disabled() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let near = boxed([1.03, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &near)]);
    for c in [None, Some(0.0), Some(-1.0), Some(f64::NAN)] {
        let t = ClashTest {
            clearance: c,
            ..single(&[1, 2])
        };
        assert!(eng.run(&t).is_empty(), "clearance {c:?}");
    }
}

// ---------- test set semantics ----------

#[test]
fn single_set_pairs_reported_once_with_smaller_id_first() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let c = boxed([0.6; 3], [1.6; 3]);
    let eng = ClashEngine::new([(30, &a), (10, &b), (20, &c)]);
    let out = eng.run(&single(&[30, 10, 20]));
    let pairs: Vec<(u64, u64)> = out.iter().map(|k| (k.a, k.b)).collect();
    assert_eq!(pairs, vec![(10, 20), (10, 30), (20, 30)]);
}

#[test]
fn two_set_only_cross_pairs() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let c = boxed([1.2; 3], [2.0; 3]);
    // 1 overlaps 2 and 3? 1-3 do not overlap; 2-3 overlap.
    let eng = ClashEngine::new([(1, &a), (2, &b), (3, &c)]);
    let out = eng.run(&two(&[1], &[2, 3]));
    let pairs: Vec<(u64, u64)> = out.iter().map(|k| (k.a, k.b)).collect();
    assert_eq!(pairs, vec![(1, 2)]);

    // 2 in set A and 3 in set B: a = element from set_a.
    let out = eng.run(&two(&[2], &[3]));
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].a, out[0].b), (2, 3));
}

#[test]
fn two_set_pair_in_both_sets_takes_smaller_id_as_a() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let eng = ClashEngine::new([(7, &a), (3, &b)]);
    let out = eng.run(&two(&[7, 3], &[7, 3]));
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].a, out[0].b), (3, 7));
}

#[test]
fn two_set_same_set_pairs_within_a_set_are_not_cross_pairs() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let c = boxed([5.0; 3], [6.0; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b), (3, &c)]);
    // Both 1 and 2 are in set_a only; no cross pair, so nothing.
    assert!(eng.run(&two(&[1, 2], &[3])).is_empty());
}

#[test]
fn ignore_pairs_in_either_order() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let c = boxed([0.6; 3], [1.6; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b), (3, &c)]);
    let t = ClashTest {
        ignore_pairs: vec![(2, 1), (3, 2)],
        ..single(&[1, 2, 3])
    };
    let out = eng.run(&t);
    let pairs: Vec<(u64, u64)> = out.iter().map(|k| (k.a, k.b)).collect();
    assert_eq!(pairs, vec![(1, 3)]);
}

#[test]
fn ids_without_mesh_are_ignored() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let out = eng.run(&single(&[1, 2, 99]));
    assert_eq!(out.len(), 1);
    assert!(eng.run(&two(&[99], &[1, 2])).is_empty());
}

#[test]
fn output_sorted_by_a_then_b() {
    let boxes: Vec<Mesh> = (0..5).map(|_| boxed([0.0; 3], [1.0; 3])).collect();
    let ids = [5u64, 3, 9, 1, 7];
    let eng = ClashEngine::new(ids.iter().copied().zip(boxes.iter()));
    let out = eng.run(&single(&ids));
    let pairs: Vec<(u64, u64)> = out.iter().map(|k| (k.a, k.b)).collect();
    let mut sorted = pairs.clone();
    sorted.sort();
    assert_eq!(pairs, sorted);
    assert_eq!(pairs.len(), 10);
}

// ---------- engine construction ----------

#[test]
fn engine_len_aabb_and_empty_meshes() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let empty = Mesh::new();
    let eng = ClashEngine::new([(1, &a), (2, &empty)]);
    assert_eq!(eng.len(), 1);
    assert!(!eng.is_empty());
    assert_eq!(
        eng.aabb(1),
        Some(Aabb {
            min: [0.0; 3],
            max: [1.0; 3]
        })
    );
    assert_eq!(eng.aabb(2), None);
    assert_eq!(eng.aabb(42), None);

    let none = ClashEngine::new(std::iter::empty());
    assert!(none.is_empty());
    assert_eq!(none.len(), 0);
    assert!(none.run(&single(&[1, 2])).is_empty());
}

#[test]
fn last_mesh_wins_for_repeated_id() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let moved = boxed([10.0; 3], [11.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b), (1, &moved)]);
    assert_eq!(eng.len(), 2);
    assert!(eng.run(&single(&[1, 2])).is_empty());
    assert_eq!(eng.aabb(1).unwrap().min, [10.0; 3]);
}

#[test]
fn malformed_mesh_is_tolerated_without_panic() {
    let bad = Mesh {
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        triangles: vec![[0, 1, 9]],
    };
    let good = boxed([0.0; 3], [1.0; 3]);
    let eng = ClashEngine::new([(1, &bad), (2, &good)]);
    assert_eq!(eng.len(), 1);
    assert!(eng.run(&single(&[1, 2])).is_empty());
}

#[test]
fn non_finite_positions_do_not_panic() {
    let nan = Mesh {
        positions: vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        triangles: vec![[0, 1, 2]],
    };
    let good = boxed([0.0; 3], [1.0; 3]);
    let eng = ClashEngine::new([(1, &nan), (2, &good)]);
    assert_eq!(eng.len(), 1);
    assert!(!meshes_intersect(&nan, &good));
    assert!(mesh_distance(&nan, &good, 10.0).is_none());
}

// ---------- triangles_intersect ----------

fn t(a: Vec3, b: Vec3, c: Vec3) -> [Vec3; 3] {
    [a, b, c]
}

#[test]
fn triangles_crossing_through_each_other() {
    let t1 = t([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    let t2 = t([0.5, -1.0, -1.0], [0.5, 1.0, -1.0], [0.5, 0.0, 1.0]);
    assert!(triangles_intersect(&t1, &t2));
    assert!(triangles_intersect(&t2, &t1));
    let far = t([5.0, -1.0, -1.0], [5.0, 1.0, -1.0], [5.0, 0.0, 1.0]);
    assert!(!triangles_intersect(&t1, &far));
}

#[test]
fn triangles_coplanar_overlapping_and_disjoint_and_nested() {
    let big = t([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    let shifted = t([1.0, 1.0, 0.0], [3.0, 1.0, 0.0], [1.0, 3.0, 0.0]);
    assert!(triangles_intersect(&big, &shifted));
    let disjoint = t([2.5, 2.5, 0.0], [3.5, 2.5, 0.0], [2.5, 3.5, 0.0]);
    assert!(!triangles_intersect(&big, &disjoint));
    let nested = t([0.2, 0.2, 0.0], [0.4, 0.2, 0.0], [0.2, 0.4, 0.0]);
    assert!(triangles_intersect(&big, &nested));
    assert!(triangles_intersect(&nested, &big));
}

#[test]
fn triangles_touching_at_vertex() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 1.0]);
    assert!(triangles_intersect(&t1, &t2));
    let t3 = t([1.0, 0.0, 0.0], [2.0, 0.5, 0.0], [1.0, 0.0, 1.0]);
    assert!(triangles_intersect(&t1, &t3));
}

#[test]
fn triangles_parallel_apart_and_touching_edge() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let above = t([0.0, 0.0, 0.5], [1.0, 0.0, 0.5], [0.0, 1.0, 0.5]);
    assert!(!triangles_intersect(&t1, &above));
    // Shares the edge from (0,0,0) to (1,0,0).
    let hinge = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    assert!(triangles_intersect(&t1, &hinge));
}

#[test]
fn triangles_degenerate_points_and_segments() {
    let t1 = t([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    // Collinear vertices: a segment piercing the triangle.
    let seg = t([0.2, 0.2, -1.0], [0.2, 0.2, 2.0], [0.2, 0.2, 0.5]);
    assert!(triangles_intersect(&t1, &seg));
    let seg_out = t([3.0, 3.0, -1.0], [3.0, 3.0, 2.0], [3.0, 3.0, 0.5]);
    assert!(!triangles_intersect(&t1, &seg_out));
    // All vertices equal: a point.
    let point_in = t([0.5, 0.5, 0.0], [0.5, 0.5, 0.0], [0.5, 0.5, 0.0]);
    assert!(triangles_intersect(&t1, &point_in));
    let point_above = t([0.5, 0.5, 0.1], [0.5, 0.5, 0.1], [0.5, 0.5, 0.1]);
    assert!(!triangles_intersect(&t1, &point_above));
    // Two collinear segments overlapping and not overlapping.
    let s1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0; 3]);
    let s2 = t([0.5, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 0.0]);
    let s3 = t([1.5, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 0.0]);
    assert!(triangles_intersect(&s1, &s2));
    assert!(!triangles_intersect(&s1, &s3));
}

#[test]
fn triangles_non_finite_is_false() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let bad = t([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    assert!(!triangles_intersect(&t1, &bad));
    let (d, _, _) = triangle_distance(&t1, &bad);
    assert!(d.is_infinite());
}

// ---------- triangle_distance ----------

#[test]
fn triangle_distance_parallel_planes() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([0.0, 0.0, 2.0], [1.0, 0.0, 2.0], [0.0, 1.0, 2.0]);
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert!(close(d, 2.0));
    assert!(close(pa[2], 0.0) && close(pb[2], 2.0));
    assert!(close(euclid(pa, pb), 2.0));
}

fn euclid(a: Vec3, b: Vec3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn triangle_distance_point_above_face() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([0.25, 0.25, 3.0], [5.0, 5.0, 3.0], [5.0, 6.0, 3.0]);
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert!(close(d, 3.0), "d {d}");
    assert!(vclose(pa, [0.25, 0.25, 0.0]), "pa {pa:?}");
    assert!(vclose(pb, [0.25, 0.25, 3.0]), "pb {pb:?}");
}

#[test]
fn triangle_distance_vertex_to_edge_region() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([1.5, -1.0, 1.0], [1.5, 1.0, 1.0], [1.5, 0.0, 2.0]);
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert!(close(d, 1.25_f64.sqrt()), "d {d}");
    assert!(vclose(pa, [1.0, 0.0, 0.0]), "pa {pa:?}");
    assert!(vclose(pb, [1.5, 0.0, 1.0]), "pb {pb:?}");
}

#[test]
fn triangle_distance_zero_when_intersecting() {
    let t1 = t([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    let t2 = t([0.5, -1.0, -1.0], [0.5, 1.0, -1.0], [0.5, 0.0, 1.0]);
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert_eq!(d, 0.0);
    // The returned points coincide and lie on both triangles.
    assert!(vclose(pa, pb));
    assert!(pa[2].abs() < 1e-9);
}

#[test]
fn triangle_distance_point_to_triangle() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let p = t([0.25, 0.25, 0.5], [0.25, 0.25, 0.5], [0.25, 0.25, 0.5]);
    let (d, _, _) = triangle_distance(&t1, &p);
    assert!(close(d, 0.5));
}

// ---------- point_in_mesh ----------

#[test]
fn point_in_box() {
    let b = boxed([0.0; 3], [1.0; 3]);
    assert!(point_in_mesh([0.5; 3], &b));
    assert!(!point_in_mesh([1.5, 0.5, 0.5], &b));
    assert!(!point_in_mesh([0.5, 0.5, -0.1], &b));
    assert!(!point_in_mesh([f64::INFINITY, 0.0, 0.0], &b));
    assert!(!point_in_mesh([0.5; 3], &Mesh::new()));
}

#[test]
fn point_in_concave_l_prism() {
    let l = l_prism();
    assert!(
        close(l.signed_volume(), 3.0),
        "volume {}",
        l.signed_volume()
    );
    assert!(point_in_mesh([0.5, 0.5, 0.5], &l));
    assert!(point_in_mesh([1.5, 0.5, 0.5], &l)); // right arm
    assert!(point_in_mesh([0.5, 1.5, 0.5], &l)); // upper arm
    assert!(!point_in_mesh([1.5, 1.5, 0.5], &l)); // notch
    assert!(!point_in_mesh([0.5, 0.5, 1.5], &l)); // above
    assert!(!point_in_mesh([-0.5, 0.5, 0.5], &l));
}

// ---------- meshes_intersect ----------

#[test]
fn meshes_intersect_boxes_and_containment() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [1.5; 3]);
    let c = boxed([3.0; 3], [4.0; 3]);
    assert!(meshes_intersect(&a, &b));
    assert!(meshes_intersect(&b, &a));
    assert!(!meshes_intersect(&a, &c));
    let big = boxed([-5.0; 3], [5.0; 3]);
    assert!(meshes_intersect(&a, &big));
    assert!(meshes_intersect(&big, &a));
    assert!(!meshes_intersect(&a, &Mesh::new()));
}

#[test]
fn meshes_intersect_l_prism_notch_vs_arm() {
    let l = l_prism();
    let in_notch = boxed([1.2, 1.2, 0.2], [1.8, 1.8, 0.8]);
    assert!(!meshes_intersect(&l, &in_notch));
    let in_arm = boxed([1.2, 0.2, 0.2], [1.8, 0.8, 0.8]);
    assert!(meshes_intersect(&l, &in_arm));
}

// ---------- mesh_distance ----------

#[test]
fn mesh_distance_gap_and_max_threshold() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([1.03, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let (d, pa, pb) = mesh_distance(&a, &b, 0.05).expect("within max");
    assert!(close(d, 0.03));
    assert!(close(pa[0], 1.0) && close(pb[0], 1.03));
    assert!(mesh_distance(&a, &b, 0.03).is_none(), "strict less-than");
    assert!(mesh_distance(&a, &b, 0.02).is_none());
    assert!(mesh_distance(&a, &b, f64::NAN).is_none());
    assert!(mesh_distance(&a, &b, 0.0).is_none());
}

// ---------- determinism ----------

#[test]
fn results_do_not_depend_on_input_order() {
    let meshes: Vec<Mesh> = (0..6)
        .map(|i| {
            let x = i as f64 * 0.9;
            boxed([x, 0.0, 0.0], [x + 1.0, 1.0, 1.0])
        })
        .collect();
    let forward: Vec<(u64, &Mesh)> = meshes
        .iter()
        .enumerate()
        .map(|(i, m)| (i as u64, m))
        .collect();
    let mut backward = forward.clone();
    backward.reverse();
    let test = ClashTest {
        clearance: Some(0.2),
        ..single(&[0, 1, 2, 3, 4, 5])
    };
    let e1 = ClashEngine::new(forward).run(&test);
    let e2 = ClashEngine::new(backward).run(&test);
    assert_eq!(e1, e2);
    assert!(!e1.is_empty());
}

#[test]
fn coplanar_triangles_touching_along_edge_and_disjoint_with_overlapping_boxes() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
    assert!(triangles_intersect(&t1, &t2));
    let big = t([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    // Lies beyond the hypotenuse x + y = 2 but inside the bounding box of `big`.
    let beyond = t([1.8, 1.8, 0.0], [3.0, 1.8, 0.0], [1.8, 3.0, 0.0]);
    assert!(!triangles_intersect(&big, &beyond));
    // Vertex (1.8, 1.8) is 1.6 / sqrt(2) = 0.8 * sqrt(2) from the hypotenuse x + y = 2,
    // whose closest point is (1, 1).
    let (d, pa, pb) = triangle_distance(&big, &beyond);
    assert!(close(d, 0.8 * 2f64.sqrt()), "d {d}");
    assert!(vclose(pa, [1.0, 1.0, 0.0]), "pa {pa:?}");
    assert!(vclose(pb, [1.8, 1.8, 0.0]), "pb {pb:?}");
}

#[test]
fn coplanar_disjoint_triangles_distance_one() {
    let t1 = t([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let t2 = t([2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 1.0, 0.0]);
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert!(close(d, 1.0), "d {d}");
    assert!(vclose(pa, [1.0, 0.0, 0.0]), "pa {pa:?}");
    assert!(vclose(pb, [2.0, 0.0, 0.0]), "pb {pb:?}");
}

#[test]
fn boxes_touching_at_corner_and_edge_are_hard() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let corner = boxed([1.0; 3], [2.0; 3]);
    let edge = boxed([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]);
    let eng = ClashEngine::new([(1, &a), (2, &corner), (3, &edge)]);
    let out = eng.run(&single(&[1, 2, 3]));
    let pairs: Vec<(u64, u64)> = out.iter().map(|c| (c.a, c.b)).collect();
    assert_eq!(pairs, vec![(1, 2), (1, 3), (2, 3)]);
    let c = out.iter().find(|c| (c.a, c.b) == (1, 2)).unwrap();
    assert!(vclose(c.point, [1.0; 3]));
    let tol = ClashTest {
        tolerance: 0.001,
        ..single(&[1, 2, 3])
    };
    assert!(eng.run(&tol).is_empty());
}

#[test]
fn diagonal_gap_clearance_distance_is_sqrt_two() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0, 2.0, 0.0], [3.0, 3.0, 1.0]);
    let (d, _, _) = mesh_distance(&a, &b, 2.0).expect("within max");
    assert!(close(d, 2f64.sqrt()), "d {d}");
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let out = eng.run(&ClashTest {
        clearance: Some(1.5),
        ..single(&[1, 2])
    });
    assert_eq!(out.len(), 1);
    assert!(close(out[0].point[0], 1.5) && close(out[0].point[1], 1.5));
    assert!(close(out[0].distance, 2f64.sqrt()));
}

#[test]
fn hard_clash_takes_precedence_over_clearance_for_same_pair() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.5; 3], [2.0; 3]);
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    let out = eng.run(&ClashTest {
        clearance: Some(0.5),
        ..single(&[1, 2])
    });
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
}
