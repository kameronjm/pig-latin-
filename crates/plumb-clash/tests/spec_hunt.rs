//! Boss suite for the bug-hunt finding in plumb-clash (contract v0.3.3): the `triangles_intersect`
//! epsilon is 1e-9 m at any triangle size, never a raw cross product that scales with the edges.

use plumb_clash::{triangle_distance, triangles_intersect, Vec3};

fn scaled(t: [Vec3; 3], s: f64, offset: Vec3) -> [Vec3; 3] {
    t.map(|p| {
        [
            p[0] * s + offset[0],
            p[1] * s + offset[1],
            p[2] * s + offset[2],
        ]
    })
}

const UNIT: [Vec3; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

fn point(p: Vec3) -> [Vec3; 3] {
    [p, p, p]
}

#[test]
fn micrometre_triangles_a_tenth_of_a_millimetre_apart_are_disjoint() {
    let a = scaled(UNIT, 1e-6, [0.0; 3]);
    let b = scaled(UNIT, 1e-6, [1e-4, 1e-4, 0.0]);
    assert!(!triangles_intersect(&a, &b));
    let (d, _, _) = triangle_distance(&a, &b);
    assert!(d > 1e-4, "distance {d}");
}

#[test]
fn sliver_piercing_the_plane_beside_a_micrometre_triangle_misses_it() {
    let a = scaled(UNIT, 1e-6, [0.0; 3]);
    let x = 1e-4;
    let b = [[x, x, -1.0], [x, x, 1.0], [x + 1e-9, x, 0.0]];
    assert!(!triangles_intersect(&a, &b));
}

#[test]
fn the_tolerance_is_the_same_distance_at_every_scale() {
    for s in [1e-6, 1e-3, 1.0, 100.0] {
        let t = scaled(UNIT, s, [0.0; 3]);
        // Below the edge y = 0, half-way along it.
        let near = point([s / 2.0, -5e-10, 0.0]);
        let far = point([s / 2.0, -5e-9, 0.0]);
        assert!(
            triangles_intersect(&t, &near),
            "scale {s}: 0.5 nm off the edge"
        );
        assert!(
            !triangles_intersect(&t, &far),
            "scale {s}: 5 nm off the edge"
        );
        // Well inside and well outside.
        assert!(
            triangles_intersect(&t, &point([s / 4.0, s / 4.0, 0.0])),
            "scale {s}: inside"
        );
        assert!(
            !triangles_intersect(&t, &point([s, s, 0.0])),
            "scale {s}: outside"
        );
    }
}

#[test]
fn micrometre_triangles_sharing_a_vertex_or_crossing_intersect() {
    let a = scaled(UNIT, 1e-6, [0.0; 3]);
    let touching = scaled(UNIT, 1e-6, [1e-6, 0.0, 0.0]);
    assert!(triangles_intersect(&a, &touching));
    let crossing = [
        [2.5e-7, 2.5e-7, -1e-6],
        [2.5e-7, 2.5e-7, 1e-6],
        [3e-7, 2e-7, 0.0],
    ];
    assert!(triangles_intersect(&a, &crossing));
}
