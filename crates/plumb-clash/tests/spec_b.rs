//! Independent acceptance suite (spec B) for plumb-clash.
//!
//! Black-box: uses only the public API of plumb-clash (and plumb_math types it
//! re-exports), plus rayon for the thread-count determinism check.
//! Every expected value is derived by hand from docs/ARCHITECTURE.md.

use plumb_clash::{
    mesh_distance, meshes_intersect, point_in_mesh, triangle_distance, triangles_intersect, Aabb,
    Clash, ClashEngine, ClashKind, ClashTest, ElemId, Mesh, Vec3,
};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn bx(lo: Vec3, hi: Vec3) -> Mesh {
    Mesh::box_mesh(&Aabb { min: lo, max: hi })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn assert_close(a: f64, b: f64, what: &str) {
    assert!(close(a, b), "{what}: got {a}, expected {b}");
}

fn assert_point_close(p: Vec3, q: Vec3, what: &str) {
    for i in 0..3 {
        assert!(close(p[i], q[i]), "{what}: got {p:?}, expected {q:?}");
    }
}

fn engine_of(ms: &[(ElemId, Mesh)]) -> ClashEngine<'_> {
    ClashEngine::new(ms.iter().map(|(id, m)| (*id, m)))
}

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

fn pairs_of(clashes: &[Clash]) -> Vec<(ElemId, ElemId)> {
    clashes.iter().map(|c| (c.a, c.b)).collect()
}

/// Two unit-ish boxes along x with gap `g`: A = [0,1]^3, B = [1+g, 2+g] x [0,1] x [0,1].
fn gap_pair(g: f64) -> Vec<(ElemId, Mesh)> {
    vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([1.0 + g, 0.0, 0.0], [2.0 + g, 1.0, 1.0])),
    ]
}

/// Closed triangular prism over a CCW polygon `poly` (in xy), triangulated by `tris`
/// (CCW in xy), spanning z in [z0, z1]. Outward oriented.
fn prism(poly: &[[f64; 2]], tris: &[[usize; 3]], z0: f64, z1: f64) -> Mesh {
    let n = poly.len();
    let mut m = Mesh::new();
    for p in poly {
        m.positions.push([p[0], p[1], z0]);
    }
    for p in poly {
        m.positions.push([p[0], p[1], z1]);
    }
    for t in tris {
        // top face: CCW seen from +z
        m.triangles
            .push([(n + t[0]) as u32, (n + t[1]) as u32, (n + t[2]) as u32]);
        // bottom face: reversed so its normal points to -z
        m.triangles.push([t[0] as u32, t[2] as u32, t[1] as u32]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        // side quad for edge i -> j (interior on the left, so outward is to the right)
        m.triangles.push([i as u32, j as u32, (n + j) as u32]);
        m.triangles.push([i as u32, (n + j) as u32, (n + i) as u32]);
    }
    m
}

const L_POLY: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [2.0, 0.0],
    [2.0, 1.0],
    [1.0, 1.0],
    [1.0, 2.0],
    [0.0, 2.0],
];
// Fan from (0,0). Areas: 1 + 0.5 + 0.5 + 1 = 3. Each triangle lies inside the L.
const L_TRIS: [[usize; 3]; 4] = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]];

/// L-shaped prism, height 1 (volume 3). The notch is x in (1,2), y in (1,2).
fn l_prism() -> Mesh {
    prism(&L_POLY, &L_TRIS, 0.0, 1.0)
}

/// 10 x 10 grid of unit boxes with gap 1 (ids i*10+j), plus box 1000 overlapping
/// box 53 by 0.5 in x and sitting 0.5 from box 63 in x.
fn grid_meshes() -> Vec<(ElemId, Mesh)> {
    let mut v = Vec::new();
    for i in 0..10u64 {
        for j in 0..10u64 {
            let x = 2.0 * (i as f64);
            let y = 2.0 * (j as f64);
            v.push((i * 10 + j, bx([x, y, 0.0], [x + 1.0, y + 1.0, 1.0])));
        }
    }
    v.push((1000, bx([10.5, 6.0, 0.0], [11.5, 7.0, 1.0])));
    v
}

fn grid_ids() -> Vec<ElemId> {
    let mut ids: Vec<ElemId> = (0..10u64)
        .flat_map(|i| (0..10u64).map(move |j| i * 10 + j))
        .collect();
    ids.push(1000);
    ids
}

// ---------------------------------------------------------------------------
// ClashEngine construction and accessors
// ---------------------------------------------------------------------------

#[test]
fn engine_of_no_meshes_is_empty() {
    let ms: Vec<(ElemId, Mesh)> = Vec::new();
    let e = engine_of(&ms);
    assert_eq!(e.len(), 0);
    assert!(e.is_empty());
}

#[test]
fn engine_is_empty_false_when_meshes_kept() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3]))];
    let e = engine_of(&ms);
    assert!(!e.is_empty());
    assert_eq!(e.len(), 1);
}

#[test]
fn engine_empty_mesh_is_not_counted() {
    // Empty meshes are ignored: only the box is kept.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, Mesh::new())];
    let e = engine_of(&ms);
    assert_eq!(e.len(), 1);
    assert_eq!(e.aabb(2), None);
}

#[test]
fn engine_only_empty_meshes_gives_empty_engine() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, Mesh::new()), (2, Mesh::new())];
    let e = engine_of(&ms);
    assert!(e.is_empty());
    assert_eq!(e.len(), 0);
}

#[test]
fn engine_len_counts_distinct_kept_ids() {
    // Three entries, two distinct ids: len is 2.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([5.0; 3], [6.0; 3])),
        (1, bx([9.0; 3], [10.0; 3])),
    ];
    let e = engine_of(&ms);
    assert_eq!(e.len(), 2);
}

#[test]
fn engine_repeated_id_last_mesh_wins() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (1, bx([5.0; 3], [6.0; 3]))];
    let e = engine_of(&ms);
    let expected = Aabb {
        min: [5.0; 3],
        max: [6.0; 3],
    };
    assert_eq!(e.aabb(1), Some(expected));
}

#[test]
fn engine_aabb_of_kept_mesh_is_mesh_aabb() {
    let ms: Vec<(ElemId, Mesh)> = vec![(7, bx([1.0, 2.0, 3.0], [4.0, 6.0, 9.0]))];
    let e = engine_of(&ms);
    assert_eq!(
        e.aabb(7),
        Some(Aabb {
            min: [1.0, 2.0, 3.0],
            max: [4.0, 6.0, 9.0]
        })
    );
}

#[test]
fn engine_aabb_of_unknown_id_is_none() {
    let ms: Vec<(ElemId, Mesh)> = vec![(7, bx([0.0; 3], [1.0; 3]))];
    let e = engine_of(&ms);
    assert_eq!(e.aabb(8), None);
}

// ---------------------------------------------------------------------------
// Hard clashes
// ---------------------------------------------------------------------------

#[test]
fn hard_overlapping_boxes_are_reported() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].a, out[0].b), (1, 2));
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn hard_distance_is_exactly_zero() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_eq!(out[0].distance, 0.0);
}

#[test]
fn hard_point_is_centre_of_aabb_intersection() {
    // Intersection of [0,1]^3 and [0.5,1.5]^3 is [0.5,1]^3, centre 0.75.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_point_close(out[0].point, [0.75, 0.75, 0.75], "hard point");
}

#[test]
fn hard_face_sharing_reported_with_zero_tolerance() {
    // Boxes [0,1] and [1,2] in x share the face x = 1: touching counts as a hard clash.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn hard_face_sharing_point_is_centre_of_contact_face() {
    // AABB intersection is x in [1,1], y,z in [0,1]: centre (1, 0.5, 0.5).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_point_close(out[0].point, [1.0, 0.5, 0.5], "face contact point");
}

#[test]
fn hard_face_sharing_suppressed_by_tolerance_0_01() {
    // Intersection has x-extent 0, which is < 0.01: not reported at all.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.01,
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn hard_tolerance_is_inclusive_at_exact_extent() {
    // Intersection extents are (0.5, 1, 1); tolerance 0.5 is satisfied with >=.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.5,
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn hard_tolerance_above_extent_suppresses() {
    // Extent 0.5 < tolerance 0.51.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.51,
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn hard_tolerance_fails_if_any_extent_is_small() {
    // Intersection extents are (1, 0.005, 1): the y-extent is below 0.01, so suppressed.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.0, 0.995, 0.0], [1.0, 2.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.01,
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn hard_tolerance_passes_when_all_extents_large_enough() {
    // Same geometry, tolerance 0.001 < 0.005: reported.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.0, 0.995, 0.0], [1.0, 2.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.001,
        ..single(&[1, 2])
    };
    assert_eq!(engine_of(&ms).run(&t).len(), 1);
}

#[test]
fn hard_containment_without_surface_contact_is_reported() {
    // Inner [0.25,0.75]^3 is strictly inside outer [0,1]^3.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.25; 3], [0.75; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!(out[0].distance, 0.0);
}

#[test]
fn hard_containment_point_is_inner_centre() {
    // AABB intersection of the pair is the inner box; its centre is (0.5,0.5,0.5).
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.25; 3], [0.75; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_point_close(out[0].point, [0.5, 0.5, 0.5], "containment point");
}

#[test]
fn hard_containment_pair_reported_with_ordered_ids() {
    // Inner box has the smaller id: a = inner, b = outer.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.25; 3], [0.75; 3])), (2, bx([0.0; 3], [1.0; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2]));
    assert_eq!((out[0].a, out[0].b), (1, 2));
}

#[test]
fn separated_boxes_give_no_clash_without_clearance() {
    let ms = gap_pair(0.5);
    assert!(engine_of(&ms).run(&single(&[1, 2])).is_empty());
}

#[test]
fn intersecting_pair_filtered_by_tolerance_is_not_clearance() {
    // Shared face, tolerance 0.01 suppresses the hard clash. Intersecting pairs are never
    // reported as clearance, even with clearance 0.05 set.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([1.0, 0.0, 0.0], [2.0, 1.0, 1.0])),
    ];
    let t = ClashTest {
        tolerance: 0.01,
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

// ---------------------------------------------------------------------------
// Clearance clashes
// ---------------------------------------------------------------------------

#[test]
fn clearance_gap_003_reported_at_clearance_005() {
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].a, out[0].b), (1, 2));
    assert_eq!(out[0].kind, ClashKind::Clearance);
}

#[test]
fn clearance_distance_is_gap() {
    // Face-to-face boxes separated by 0.03 along x: distance 0.03.
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_close(out[0].distance, 0.03, "clearance distance");
}

#[test]
fn clearance_gap_006_not_reported_at_clearance_005() {
    let ms = gap_pair(0.06);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn clearance_point_is_midpoint_of_closest_points() {
    // Closest points are (1,y,z) and (1.03,y,z) for any y,z in [0,1]; midpoint x is 1.015.
    // Only the x component is unique.
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_close(out[0].point[0], 1.015, "clearance midpoint x");
}

#[test]
fn clearance_corner_gap_distance_is_sqrt3() {
    // [0,1]^3 and [2,3]^3: closest points (1,1,1) and (2,2,2), distance sqrt(3).
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([2.0; 3], [3.0; 3]))];
    let t = ClashTest {
        clearance: Some(2.0),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_close(out[0].distance, 3.0_f64.sqrt(), "corner distance");
}

#[test]
fn clearance_corner_point_is_midpoint_of_unique_closest_points() {
    // Unique closest points (1,1,1) and (2,2,2): midpoint (1.5,1.5,1.5).
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([2.0; 3], [3.0; 3]))];
    let t = ClashTest {
        clearance: Some(2.0),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_point_close(out[0].point, [1.5, 1.5, 1.5], "corner midpoint");
}

#[test]
fn clearance_none_disables_clearance_checks() {
    let ms = gap_pair(0.03);
    assert!(engine_of(&ms).run(&single(&[1, 2])).is_empty());
}

#[test]
fn clearance_zero_disables_clearance_checks() {
    // Only Some(c) with c > 0 enables clearance.
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.0),
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn clearance_negative_disables_clearance_checks() {
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(-1.0),
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn clearance_run_reports_hard_not_clearance_for_overlapping_pair() {
    // Overlapping boxes with clearance set: exactly one clash, and it is Hard.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn clearance_does_not_report_contained_pair() {
    // Containment is an intersection: Hard only, never Clearance.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.4; 3], [0.6; 3]))];
    let t = ClashTest {
        clearance: Some(0.5),
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn clearance_ignores_tolerance_for_non_intersecting_pair() {
    // Tolerance applies to hard clashes only; a 0.03 gap pair is still reported.
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.05),
        tolerance: 0.5,
        ..single(&[1, 2])
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ClashKind::Clearance);
}

// ---------------------------------------------------------------------------
// Set semantics, pair enumeration, ignore_pairs, output order
// ---------------------------------------------------------------------------

#[test]
fn single_set_reports_all_unordered_pairs_with_a_less_than_b() {
    // Three mutually overlapping boxes: pairs (1,2), (1,3), (2,3).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (3, bx([0.0; 3], [1.0; 3])),
        (1, bx([0.1; 3], [1.1; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
    ];
    let out = engine_of(&ms).run(&single(&[3, 1, 2]));
    assert_eq!(pairs_of(&out), vec![(1, 2), (1, 3), (2, 3)]);
}

#[test]
fn single_set_pairs_reported_once_with_duplicate_ids() {
    // Duplicate id 1 in set_a: the unordered pair {1,2} is tested at most once.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 1, 2]));
    assert_eq!(pairs_of(&out), vec![(1, 2)]);
}

#[test]
fn single_element_set_gives_no_clash() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3]))];
    assert!(engine_of(&ms).run(&single(&[1])).is_empty());
}

#[test]
fn default_test_gives_no_clash() {
    let ms = gap_pair(0.0);
    assert!(engine_of(&ms).run(&ClashTest::default()).is_empty());
}

#[test]
fn two_sets_only_pair_across_sets() {
    // Box 3 overlaps both but is in neither set: only (1,2) is tested.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let out = engine_of(&ms).run(&two_sets(&[1], &[2]));
    assert_eq!(pairs_of(&out), vec![(1, 2)]);
}

#[test]
fn two_sets_a_is_taken_from_set_a() {
    // Element 3 is only in set_a, 1 only in set_b: a = 3, b = 1 (output sorted by (a,b)).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let out = engine_of(&ms).run(&two_sets(&[3], &[1, 2]));
    assert_eq!(pairs_of(&out), vec![(3, 1), (3, 2)]);
}

#[test]
fn two_sets_element_in_both_sets_smaller_id_is_a() {
    // Both 1 and 2 are in both sets: the pair is reported as (1, 2).
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&two_sets(&[2, 1], &[1, 2]));
    assert_eq!(pairs_of(&out), vec![(1, 2)]);
}

#[test]
fn two_sets_mixed_membership_gives_each_unordered_pair_once() {
    // set_a = {1,2}, set_b = {2,3}; candidate pairs (1,2), (1,3), (2,3), each once.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let out = engine_of(&ms).run(&two_sets(&[1, 2], &[2, 3]));
    assert_eq!(pairs_of(&out), vec![(1, 2), (1, 3), (2, 3)]);
}

#[test]
fn two_sets_same_single_element_gives_no_self_pair() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3]))];
    assert!(engine_of(&ms).run(&two_sets(&[1], &[1])).is_empty());
}

#[test]
fn two_sets_pair_within_set_b_is_not_tested() {
    // Boxes 2 and 3 overlap, but both are only in set_b: no (2,3) clash.
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let out = engine_of(&ms).run(&two_sets(&[1], &[2, 3]));
    assert_eq!(pairs_of(&out), vec![(1, 2), (1, 3)]);
}

#[test]
fn ids_without_mesh_are_ignored() {
    // Id 99 has no mesh: no panic, and the real pair is still reported.
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let out = engine_of(&ms).run(&single(&[1, 2, 99]));
    assert_eq!(pairs_of(&out), vec![(1, 2)]);
}

#[test]
fn empty_mesh_id_never_clashes() {
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, Mesh::new()),
        (3, bx([0.5; 3], [1.5; 3])),
    ];
    let out = engine_of(&ms).run(&single(&[1, 2, 3]));
    assert_eq!(pairs_of(&out), vec![(1, 3)]);
}

#[test]
fn ignore_pairs_skips_pair_given_in_either_order() {
    let ms: Vec<(ElemId, Mesh)> = vec![(1, bx([0.0; 3], [1.0; 3])), (2, bx([0.5; 3], [1.5; 3]))];
    let t = ClashTest {
        ignore_pairs: vec![(2, 1)],
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn ignore_pairs_only_skips_named_pairs() {
    // Ignoring (1,2) and (1,3) leaves (2,3).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let t = ClashTest {
        ignore_pairs: vec![(1, 2), (1, 3)],
        ..single(&[1, 2, 3])
    };
    assert_eq!(pairs_of(&engine_of(&ms).run(&t)), vec![(2, 3)]);
}

#[test]
fn ignore_pairs_also_skips_clearance_clashes() {
    let ms = gap_pair(0.03);
    let t = ClashTest {
        clearance: Some(0.05),
        ignore_pairs: vec![(2, 1)],
        ..single(&[1, 2])
    };
    assert!(engine_of(&ms).run(&t).is_empty());
}

#[test]
fn output_is_sorted_by_a_then_b_regardless_of_insertion_order() {
    // Engine given in order 9,5,2; output must be (2,5), (2,9), (5,9).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (9, bx([0.0; 3], [1.0; 3])),
        (5, bx([0.1; 3], [1.1; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
    ];
    let out = engine_of(&ms).run(&single(&[9, 5, 2]));
    assert_eq!(pairs_of(&out), vec![(2, 5), (2, 9), (5, 9)]);
}

#[test]
fn output_is_sorted_when_mixing_hard_and_clearance() {
    // Hard pair (1,4) and clearance pair (2,3) and hard pair (1,2): sorted by (a,b).
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
        (2, bx([0.5, 0.0, 0.0], [1.5, 1.0, 1.0])),
        (3, bx([1.53, 0.0, 0.0], [2.53, 1.0, 1.0])),
        (4, bx([0.8, 0.0, 0.0], [1.8, 1.0, 1.0])),
    ];
    // 2 and 3 are 0.03 apart (2 ends at 1.5, 3 starts at 1.53): clearance.
    // 1 and 4 overlap; 1 and 2 overlap; 4 and 3 overlap; 2 and 4 overlap.
    let t = ClashTest {
        clearance: Some(0.05),
        ..single(&[4, 3, 2, 1])
    };
    let out = engine_of(&ms).run(&t);
    let p = pairs_of(&out);
    let mut sorted = p.clone();
    sorted.sort();
    assert_eq!(p, sorted);
    assert!(p.contains(&(2, 3)));
}

// ---------------------------------------------------------------------------
// Determinism and scale
// ---------------------------------------------------------------------------

#[test]
fn run_repeated_gives_identical_output() {
    let ms = grid_meshes();
    let e = engine_of(&ms);
    let t = ClashTest {
        clearance: Some(0.6),
        ..single(&grid_ids())
    };
    assert_eq!(e.run(&t), e.run(&t));
}

#[test]
fn run_independent_of_engine_insertion_order() {
    let ms: Vec<(ElemId, Mesh)> = vec![
        (1, bx([0.0; 3], [1.0; 3])),
        (2, bx([0.2; 3], [1.2; 3])),
        (3, bx([0.4; 3], [1.4; 3])),
    ];
    let rev: Vec<(ElemId, Mesh)> = ms.iter().rev().cloned().collect();
    let t = single(&[1, 2, 3]);
    assert_eq!(engine_of(&ms).run(&t), engine_of(&rev).run(&t));
}

#[test]
fn run_identical_for_one_and_four_threads() {
    let ms = grid_meshes();
    let e = engine_of(&ms);
    let t = ClashTest {
        clearance: Some(0.6),
        ..single(&grid_ids())
    };
    let p1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool");
    let p4 = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("pool");
    let r1 = p1.install(|| e.run(&t));
    let r4 = p4.install(|| e.run(&t));
    assert_eq!(r1, r4);
}

#[test]
fn grid_hard_finds_only_planted_overlap() {
    // Grid boxes have gap 1 between neighbours; only box 1000 overlaps box 53.
    let ms = grid_meshes();
    let out = engine_of(&ms).run(&single(&grid_ids()));
    assert_eq!(pairs_of(&out), vec![(53, 1000)]);
    assert_eq!(out[0].kind, ClashKind::Hard);
}

#[test]
fn grid_clearance_finds_planted_gap_of_half() {
    // Box 1000 is 0.5 from box 63 in x (clearance 0.6 catches it); it overlaps box 53 (Hard).
    let ms = grid_meshes();
    let t = ClashTest {
        clearance: Some(0.6),
        ..single(&grid_ids())
    };
    let out = engine_of(&ms).run(&t);
    assert_eq!(pairs_of(&out), vec![(53, 1000), (63, 1000)]);
    assert_eq!(out[0].kind, ClashKind::Hard);
    assert_eq!(out[1].kind, ClashKind::Clearance);
    assert_close(out[1].distance, 0.5, "grid clearance distance");
}

// ---------------------------------------------------------------------------
// triangles_intersect
// ---------------------------------------------------------------------------

#[test]
fn tri_crossing_triangles_intersect() {
    // Both contain the origin; T2 crosses z=0 in the segment x=0, y in [-0.25,0.25].
    let t1: [Vec3; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, -0.5, -1.0], [0.0, 0.5, -1.0], [0.0, 0.0, 1.0]];
    assert!(triangles_intersect(&t1, &t2));
}

#[test]
fn tri_piercing_moved_above_plane_does_not_intersect() {
    // Same vertical triangle lifted so all its z >= 0.5: no point at z=0.
    let t1: [Vec3; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, -0.5, 0.5], [0.0, 0.5, 0.5], [0.0, 0.0, 2.0]];
    assert!(!triangles_intersect(&t1, &t2));
}

#[test]
fn tri_coplanar_partial_overlap_intersects() {
    // T2 has points such as (0.6,0.6,0) that lie inside T1 (x+y<=2).
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
    let t2: [Vec3; 3] = [[0.5, 0.5, 0.0], [3.0, 0.5, 0.0], [0.5, 3.0, 0.0]];
    assert!(triangles_intersect(&t1, &t2));
}

#[test]
fn tri_coplanar_contained_triangle_intersects() {
    // T2 lies entirely inside T1 (x+y <= 1.7 < 2).
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
    let t2: [Vec3; 3] = [[0.5, 0.5, 0.0], [1.2, 0.5, 0.0], [0.5, 1.2, 0.0]];
    assert!(triangles_intersect(&t1, &t2));
}

#[test]
fn tri_coplanar_disjoint_does_not_intersect() {
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0]];
    assert!(!triangles_intersect(&t1, &t2));
}

#[test]
fn tri_coplanar_touching_at_shared_vertex_intersects() {
    // Both contain the point (1,0,0).
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, -1.0, 0.0]];
    assert!(triangles_intersect(&t1, &t2));
}

#[test]
fn tri_vertex_touching_interior_of_other_intersects() {
    // T2 touches the plane z=0 only at (0.25,0.25,0), which lies inside T1.
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.25, 0.25, 0.0], [0.25, 0.25, 1.0], [1.0, 1.0, 1.0]];
    assert!(triangles_intersect(&t1, &t2));
}

#[test]
fn tri_parallel_planes_apart_do_not_intersect() {
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]];
    assert!(!triangles_intersect(&t1, &t2));
}

#[test]
fn tri_near_miss_beyond_epsilon_does_not_intersect() {
    // Separation 1e-6 is far above the 1e-9 geometric epsilon.
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, 0.0, 1e-6], [1.0, 0.0, 1e-6], [0.0, 1.0, 1e-6]];
    assert!(!triangles_intersect(&t1, &t2));
}

#[test]
fn tri_degenerate_segment_crossing_triangle_intersects() {
    // Collinear "triangle" on x in [0,1.5], y=0, z=0; crosses T2 interior for x in [0.5,1.5].
    let seg: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.5, 0.0, 0.0], [0.75, 0.0, 0.0]];
    let t2: [Vec3; 3] = [[0.5, -1.0, 0.0], [0.5, 1.0, 0.0], [2.0, 0.0, 0.0]];
    assert!(triangles_intersect(&seg, &t2));
}

#[test]
fn tri_degenerate_segment_disjoint_from_triangle() {
    // Segment at x in [-1,-0.5]; T2 has all x >= 0.5.
    let seg: [Vec3; 3] = [[-1.0, 0.0, 0.0], [-0.5, 0.0, 0.0], [-0.75, 0.0, 0.0]];
    let t2: [Vec3; 3] = [[0.5, -1.0, 0.0], [0.5, 1.0, 0.0], [2.0, 0.0, 0.0]];
    assert!(!triangles_intersect(&seg, &t2));
}

#[test]
fn tri_degenerate_point_inside_triangle_intersects() {
    let p: [Vec3; 3] = [[0.25, 0.25, 0.0]; 3];
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert!(triangles_intersect(&p, &t1));
}

#[test]
fn tri_degenerate_point_outside_triangle_does_not_intersect() {
    let p: [Vec3; 3] = [[2.0, 2.0, 0.0]; 3];
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert!(!triangles_intersect(&p, &t1));
}

#[test]
fn tri_degenerate_point_off_plane_does_not_intersect() {
    let p: [Vec3; 3] = [[0.25, 0.25, 0.1]; 3];
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert!(!triangles_intersect(&p, &t1));
}

#[test]
fn tri_degenerate_collinear_segments_overlap_intersect() {
    // Segments [0,2] and [1,3] on the x-axis overlap.
    let a: [Vec3; 3] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let b: [Vec3; 3] = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    assert!(triangles_intersect(&a, &b));
}

#[test]
fn tri_degenerate_collinear_segments_disjoint() {
    // Segments [0,1] and [2,3] do not meet.
    let a: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 0.0, 0.0]];
    let b: [Vec3; 3] = [[2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.5, 0.0, 0.0]];
    assert!(!triangles_intersect(&a, &b));
}

#[test]
fn tri_intersect_is_symmetric() {
    let t1: [Vec3; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, -0.5, -1.0], [0.0, 0.5, -1.0], [0.0, 0.0, 1.0]];
    assert_eq!(triangles_intersect(&t1, &t2), triangles_intersect(&t2, &t1));
    let far: [Vec3; 3] = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [0.0, 1.0, 5.0]];
    assert_eq!(
        triangles_intersect(&t1, &far),
        triangles_intersect(&far, &t1)
    );
}

#[test]
fn tri_intersect_invariant_under_vertex_rotation() {
    let t1: [Vec3; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, -0.5, -1.0], [0.0, 0.5, -1.0], [0.0, 0.0, 1.0]];
    let rot: [Vec3; 3] = [t2[1], t2[2], t2[0]];
    assert_eq!(
        triangles_intersect(&t1, &t2),
        triangles_intersect(&t1, &rot)
    );
    assert!(triangles_intersect(&t1, &rot));
}

// ---------------------------------------------------------------------------
// triangle_distance
// ---------------------------------------------------------------------------

#[test]
fn tdist_intersecting_triangles_have_distance_zero() {
    let t1: [Vec3; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, -0.5, -1.0], [0.0, 0.5, -1.0], [0.0, 0.0, 1.0]];
    let (d, _, _) = triangle_distance(&t1, &t2);
    assert_eq!(d, 0.0);
}

#[test]
fn tdist_parallel_planes_distance_is_plane_separation() {
    // Plane z=0 and z=2, overlapping in xy: distance 2.
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.0, 0.0, 2.0], [1.0, 0.0, 2.0], [0.0, 1.0, 2.0]];
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert_close(d, 2.0, "parallel distance");
    assert_close(pa[2], 0.0, "closest point on t1 at z=0");
    assert_close(pb[2], 2.0, "closest point on t2 at z=2");
}

#[test]
fn tdist_vertex_to_vertex_coplanar_points_unique() {
    // Only (1,0,0) of t1 has x=1, and only (3,0,0) of t2 is nearest: distance 2.
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0]];
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert_close(d, 2.0, "vertex-vertex distance");
    assert_point_close(pa, [1.0, 0.0, 0.0], "closest point on t1");
    assert_point_close(pb, [3.0, 0.0, 0.0], "closest point on t2");
}

#[test]
fn tdist_point_to_triangle_points_unique() {
    // Only the vertex (0.25,0.25,1) of t2 is at height 1; its projection onto t1 is inside t1.
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[0.25, 0.25, 1.0], [1.0, 1.0, 5.0], [-1.0, -1.0, 5.0]];
    let (d, pa, pb) = triangle_distance(&t1, &t2);
    assert_close(d, 1.0, "point-to-triangle distance");
    assert_point_close(pa, [0.25, 0.25, 0.0], "closest point on t1");
    assert_point_close(pb, [0.25, 0.25, 1.0], "closest point on t2");
}

#[test]
fn tdist_is_symmetric() {
    let t1: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let t2: [Vec3; 3] = [[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0]];
    let (d1, _, _) = triangle_distance(&t1, &t2);
    let (d2, _, _) = triangle_distance(&t2, &t1);
    assert_close(d1, d2, "symmetric distance");
    assert_close(d1, 2.0, "distance value");
}

// ---------------------------------------------------------------------------
// point_in_mesh
// ---------------------------------------------------------------------------

#[test]
fn pim_point_inside_box_is_inside() {
    let b = bx([0.0; 3], [1.0; 3]);
    assert!(point_in_mesh([0.5, 0.5, 0.5], &b));
}

#[test]
fn pim_points_outside_box_are_outside() {
    let b = bx([0.0; 3], [1.0; 3]);
    assert!(!point_in_mesh([2.0, 0.5, 0.5], &b));
    assert!(!point_in_mesh([-0.5, 0.5, 0.5], &b));
    assert!(!point_in_mesh([0.5, 2.0, 0.5], &b));
    assert!(!point_in_mesh([0.5, -0.5, 0.5], &b));
    assert!(!point_in_mesh([0.5, 0.5, 2.0], &b));
    assert!(!point_in_mesh([0.5, 0.5, -0.5], &b));
}

#[test]
fn pim_far_point_is_outside_box() {
    let b = bx([0.0; 3], [1.0; 3]);
    assert!(!point_in_mesh([100.0, -200.0, 300.0], &b));
}

#[test]
fn pim_l_prism_points_in_both_arms_are_inside() {
    let m = l_prism();
    assert!(point_in_mesh([1.5, 0.5, 0.5], &m), "bottom arm");
    assert!(point_in_mesh([0.5, 1.5, 0.5], &m), "top arm");
}

#[test]
fn pim_l_prism_notch_is_outside_although_inside_bounding_box() {
    // (1.5,1.5) is in the notch: inside the bounding box [0,2]x[0,2] but outside the L.
    let m = l_prism();
    assert!(!point_in_mesh([1.5, 1.5, 0.5], &m));
}

#[test]
fn pim_l_prism_points_above_and_outside_are_outside() {
    let m = l_prism();
    assert!(!point_in_mesh([0.5, 0.5, 1.5], &m), "above");
    assert!(!point_in_mesh([-0.5, 0.5, 0.5], &m), "left");
    assert!(!point_in_mesh([5.0, 5.0, 5.0], &m), "far");
}

#[test]
fn pim_l_prism_signed_volume_positive_and_volume_three() {
    // Outward orientation check on the hand-built concave prism; area 3, height 1.
    let m = l_prism();
    assert!(m.signed_volume() > 0.0);
    assert!((m.volume() - 3.0).abs() <= 1e-9);
}

#[test]
fn pim_is_deterministic_for_repeated_calls() {
    let m = l_prism();
    let p = [1.5, 1.5, 0.5];
    let first = point_in_mesh(p, &m);
    for _ in 0..5 {
        assert_eq!(point_in_mesh(p, &m), first);
    }
}

// ---------------------------------------------------------------------------
// meshes_intersect
// ---------------------------------------------------------------------------

#[test]
fn mi_overlapping_boxes_intersect() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([0.5; 3], [1.5; 3]);
    assert!(meshes_intersect(&a, &b));
}

#[test]
fn mi_separated_boxes_do_not_intersect() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(!meshes_intersect(&a, &b));
}

#[test]
fn mi_face_touching_boxes_intersect() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    assert!(meshes_intersect(&a, &b));
}

#[test]
fn mi_containment_intersects_in_both_orders() {
    let outer = bx([0.0; 3], [1.0; 3]);
    let inner = bx([0.25; 3], [0.75; 3]);
    assert!(meshes_intersect(&outer, &inner));
    assert!(meshes_intersect(&inner, &outer));
}

#[test]
fn mi_empty_mesh_never_intersects() {
    let a = bx([0.0; 3], [1.0; 3]);
    let e = Mesh::new();
    assert!(!meshes_intersect(&a, &e));
    assert!(!meshes_intersect(&e, &a));
    assert!(!meshes_intersect(&e, &e));
}

#[test]
fn mi_box_inside_l_notch_does_not_intersect_l() {
    // Box [1.2,1.8]^2 x [0.2,0.8] sits in the notch and touches nothing.
    let m = l_prism();
    let b = bx([1.2, 1.2, 0.2], [1.8, 1.8, 0.8]);
    assert!(!meshes_intersect(&m, &b));
    assert!(!meshes_intersect(&b, &m));
}

// ---------------------------------------------------------------------------
// mesh_distance
// ---------------------------------------------------------------------------

#[test]
fn md_gap_05_within_max_is_reported() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    let (d, _, _) = mesh_distance(&a, &b, 1.0).expect("within max");
    assert_close(d, 0.5, "gap distance");
}

#[test]
fn md_gap_equal_to_max_is_none() {
    // Reported only if distance < max (strict). Gap 0.5 exactly with max 0.5: None.
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 0.5).is_none());
}

#[test]
fn md_gap_just_below_max_is_some() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 0.5000001).is_some());
}

#[test]
fn md_gap_beyond_max_is_none() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([3.0, 0.0, 0.0], [4.0, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 1.0).is_none());
}

#[test]
fn md_corner_gap_points_are_unique_corners() {
    // [0,1]^3 vs [2,3]^3: distance sqrt(3), closest points (1,1,1) and (2,2,2).
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([2.0; 3], [3.0; 3]);
    let (d, pa, pb) = mesh_distance(&a, &b, 10.0).expect("within max");
    assert_close(d, 3.0_f64.sqrt(), "corner distance");
    assert_point_close(pa, [1.0, 1.0, 1.0], "closest point on a");
    assert_point_close(pb, [2.0, 2.0, 2.0], "closest point on b");
}

#[test]
fn md_overlapping_surfaces_have_distance_zero() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([0.5; 3], [1.5; 3]);
    let (d, _, _) = mesh_distance(&a, &b, 1.0).expect("within max");
    assert_eq!(d, 0.0);
}

#[test]
fn md_containment_is_not_considered() {
    // Inner [0.4,0.6]^3 inside outer [0,1]^3: surface distance is 0.4 (outer x=0 face to
    // inner x=0.4 face), not 0.
    let outer = bx([0.0; 3], [1.0; 3]);
    let inner = bx([0.4; 3], [0.6; 3]);
    let (d, _, _) = mesh_distance(&outer, &inner, 1.0).expect("within max");
    assert_close(d, 0.4, "surface distance of contained box");
}

#[test]
fn md_max_zero_gives_none() {
    // d < 0 is never true for d >= 0.
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([1.5, 0.0, 0.0], [2.5, 1.0, 1.0]);
    assert!(mesh_distance(&a, &b, 0.0).is_none());
}

#[test]
fn md_l_notch_box_distance_is_gap_to_walls() {
    // Box corner (1.2,1.2) is 0.2 from the notch walls x=1 and y=1 (z ranges overlap).
    let m = l_prism();
    let b = bx([1.2, 1.2, 0.2], [1.8, 1.8, 0.8]);
    let (d, _, _) = mesh_distance(&m, &b, 1.0).expect("within max");
    assert_close(d, 0.2, "notch gap");
}
