use plumb_clash::{triangle_distance, triangles_intersect, Vec3};

// Contract (docs/ARCHITECTURE.md, plumb-clash Semantics):
//   "triangles_intersect: true if the two closed triangles share at least one point (touching counts).
//    Handles coplanar triangles (2D overlap test) and degenerate triangles ... Geometric epsilon 1e-9."
// Rules for every crate: "Geometry outputs are in metres", so 1e-9 is a length tolerance in metres.

#[test]
fn tiny_triangles_0p1mm_apart_do_not_intersect() {
    // Two 1 micrometre triangles in the plane z = 0; the second is translated by (1e-4, 1e-4, 0),
    // about 1.4e-4 m away. They share no point, so triangles_intersect must be false and the
    // distance must be the real gap, not 0.
    let a: [Vec3; 3] = [[0.0, 0.0, 0.0], [1e-6, 0.0, 0.0], [0.0, 1e-6, 0.0]];
    let s = 1e-4;
    let b: [Vec3; 3] = [[s, s, 0.0], [s + 1e-6, s, 0.0], [s, s + 1e-6, 0.0]];
    assert!(
        !triangles_intersect(&a, &b),
        "disjoint triangles reported as intersecting"
    );
    let (d, _, _) = triangle_distance(&a, &b);
    assert!(d > 1e-5, "distance {d} should be about 1.4e-4 m, not zero");
}

#[test]
fn tiny_triangle_point_off_plane_region_not_hit() {
    // A vertical sliver crosses the plane z = 0 at (1e-4, 1e-4, 0), 1e-4 m away from a 1 micrometre
    // triangle lying in that plane. The crossing point is not on the triangle, so no shared point.
    let a: [Vec3; 3] = [[0.0, 0.0, 0.0], [1e-6, 0.0, 0.0], [0.0, 1e-6, 0.0]];
    let x = 1e-4;
    let b: [Vec3; 3] = [[x, x, -1.0], [x, x, 1.0], [x + 1e-9, x, 0.0]];
    assert!(
        !triangles_intersect(&a, &b),
        "piercing point 1e-4 m away reported as hit"
    );
}

// Edge cases for the distance-based tolerance. Gaps well above 1e-9 m are used where the
// test is about size independence; the 1e-9 m boundary is probed at both sides.

fn tiny_tri() -> [Vec3; 3] {
    [[0.0, 0.0, 0.0], [1e-6, 0.0, 0.0], [0.0, 1e-6, 0.0]]
}

#[test]
fn tiny_triangles_touching_at_a_vertex_intersect() {
    let a = tiny_tri();
    let b: [Vec3; 3] = [[0.0; 3], [0.0, 0.0, 1e-6], [-1e-6, 0.0, 0.0]];
    assert!(triangles_intersect(&a, &b));
}

#[test]
fn tiny_crossing_triangles_intersect() {
    // A vertical sliver pierces the tiny triangle at (2e-7, 2e-7, 0), which is inside it.
    let a = tiny_tri();
    let b: [Vec3; 3] = [[2e-7, 2e-7, -1e-6], [2e-7, 2e-7, 1e-6], [3e-7, 2e-7, 0.0]];
    assert!(triangles_intersect(&a, &b));
}

#[test]
fn tiny_coplanar_overlap_and_gap() {
    let a = tiny_tri();
    let overlap: [Vec3; 3] = [[5e-7, 0.0, 0.0], [1.5e-6, 0.0, 0.0], [5e-7, 1e-6, 0.0]];
    assert!(triangles_intersect(&a, &overlap));
    let apart: [Vec3; 3] = [[1e-4, 0.0, 0.0], [1e-4 + 1e-6, 0.0, 0.0], [1e-4, 1e-6, 0.0]];
    assert!(!triangles_intersect(&a, &apart));
    let (d, _, _) = triangle_distance(&a, &apart);
    assert!((d - (1e-4 - 1e-6)).abs() < 1e-9, "distance {d}");
}

#[test]
fn point_within_eps_of_tiny_edge_counts_as_on_it() {
    // The edge from (0,0) to (1e-6,0) lies on y = 0. A point 0.5e-9 m below it is inside
    // the 1e-9 m tolerance, so it touches; 2e-9 m below it does not.
    let a = tiny_tri();
    let inside: [Vec3; 3] = [[5e-7, -0.5e-9, 0.0]; 3];
    let outside: [Vec3; 3] = [[5e-7, -2e-9, 0.0]; 3];
    assert!(triangles_intersect(&a, &inside));
    assert!(!triangles_intersect(&a, &outside));
}

#[test]
fn point_far_outside_tiny_edge_is_not_hit() {
    // 1e-4 m outside the edge of a 1 micrometre triangle. The raw orientation value here is
    // only 1e-10, so the old absolute comparison wrongly counted it as on the edge.
    let a = tiny_tri();
    let p: [Vec3; 3] = [[5e-7, -1e-4, 0.0]; 3];
    assert!(!triangles_intersect(&a, &p));
    let (d, _, _) = triangle_distance(&a, &p);
    assert!((d - 1e-4).abs() < 1e-9, "distance {d}");
}

#[test]
fn large_triangle_tolerance_is_the_same_metre_tolerance() {
    // The same 1e-9 m tolerance applies to a 10 m triangle as to a 1 micrometre one.
    let big: [Vec3; 3] = [[0.0; 3], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    let near: [Vec3; 3] = [[5.0, -0.5e-9, 0.0]; 3];
    let far: [Vec3; 3] = [[5.0, -2e-8, 0.0]; 3];
    assert!(triangles_intersect(&big, &near));
    assert!(!triangles_intersect(&big, &far));
}

#[test]
fn zero_length_edge_does_not_panic_and_acts_as_segment() {
    // Two coincident vertices make a degenerate triangle: the segment (0,0,0)-(1,0,0).
    let seg: [Vec3; 3] = [[0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]];
    let t: [Vec3; 3] = [[-1.0, -1.0, 0.0], [2.0, -1.0, 0.0], [0.0, 2.0, 0.0]];
    assert!(triangles_intersect(&seg, &t));
    let off: [Vec3; 3] = [[-1.0, -1.0, 1e-4], [2.0, -1.0, 1e-4], [0.0, 2.0, 1e-4]];
    assert!(!triangles_intersect(&seg, &off));
    let far_tiny: [Vec3; 3] = [[0.0; 3], [0.0; 3], [1e-6, 0.0, 0.0]];
    let p: [Vec3; 3] = [[5e-7, -1e-4, 0.0]; 3];
    assert!(!triangles_intersect(&far_tiny, &p));
}
