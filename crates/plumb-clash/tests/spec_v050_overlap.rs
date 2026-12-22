//! Acceptance tests for the overlap of a clash and for a tolerance that an overlap meets exactly
//! (v0.5.0, docs/ARCHITECTURE.md, plumb-clash "Semantics").

use plumb_clash::{Clash, ClashEngine, ClashKind, ClashTest, Mesh, Vec3};

fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for z in [min[2], max[2]] {
        for (x, y) in [
            (min[0], min[1]),
            (max[0], min[1]),
            (max[0], max[1]),
            (min[0], max[1]),
        ] {
            mesh.positions.push([x, y, z]);
        }
    }
    for [a, b, c, d] in [
        [0u32, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ] {
        mesh.triangles.push([a, b, c]);
        mesh.triangles.push([a, c, d]);
    }
    mesh
}

/// The clashes of two boxes under a tolerance and a clearance.
fn run(a: &Mesh, b: &Mesh, tolerance: f64, clearance: Option<f64>) -> Vec<Clash> {
    let engine = ClashEngine::new([(1, a), (2, b)]);
    engine.run(&ClashTest {
        name: "t".into(),
        set_a: vec![1],
        set_b: vec![2],
        tolerance,
        clearance,
        ignore_pairs: Vec::new(),
    })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_overlap_is_the_smallest_extent_of_the_common_box() {
    let a = cuboid([0.0; 3], [10.0, 10.0, 3.0]);
    for (b, overlap) in [
        // Reaches 0.25 into a from above, from the right, from the front.
        (cuboid([2.0, 2.0, 2.75], [4.0, 4.0, 6.0]), 0.25),
        (cuboid([9.75, 2.0, 1.0], [14.0, 4.0, 2.0]), 0.25),
        (cuboid([2.0, -3.0, 1.0], [4.0, 0.25, 2.0]), 0.25),
        // Goes all the way through: its own smaller side counts.
        (cuboid([4.0, -5.0, 1.0], [4.5, 15.0, 2.0]), 0.5),
        // Lies inside.
        (cuboid([4.0, 4.0, 1.0], [4.5, 5.0, 1.125]), 0.125),
        // Shares a face, an edge, a corner.
        (cuboid([2.0, 2.0, 3.0], [4.0, 4.0, 6.0]), 0.0),
        (cuboid([10.0, 2.0, 3.0], [14.0, 4.0, 6.0]), 0.0),
        (cuboid([10.0, 10.0, 3.0], [14.0, 14.0, 6.0]), 0.0),
    ] {
        for clashes in [run(&a, &b, 0.0, None), run(&b, &a, 0.0, None)] {
            assert_eq!(clashes.len(), 1);
            let clash = &clashes[0];
            assert_eq!((clash.kind, clash.distance), (ClashKind::Hard, 0.0));
            assert!(close(clash.overlap, overlap), "{} {overlap}", clash.overlap);
            assert!(clash.overlap >= 0.0);
        }
    }
}

#[test]
fn a_clearance_violation_has_no_overlap() {
    let a = cuboid([0.0; 3], [1.0; 3]);
    let b = cuboid([1.25, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let clashes = run(&a, &b, 0.0, Some(0.5));
    assert_eq!(clashes.len(), 1);
    assert_eq!(clashes[0].kind, ClashKind::Clearance);
    assert_eq!(clashes[0].overlap, 0.0);
    assert!(close(clashes[0].distance, 0.25));
}

#[test]
fn an_overlap_of_exactly_the_tolerance_is_reported_whatever_the_rounding() {
    let mut below = 0;
    for i in 0..200 {
        // A box whose top is at z, and one that starts 0.1 below: the difference of the two
        // coordinates is 0.1 only up to rounding.
        let z = 0.3 + f64::from(i) * 0.7;
        let a = cuboid([0.0, 0.0, 0.0], [1.0, 1.0, z]);
        let b = cuboid([0.0, 0.0, z - 0.1], [1.0, 1.0, z + 1.0]);
        below += usize::from(z - (z - 0.1) < 0.1);
        assert_eq!(run(&a, &b, 0.1, None).len(), 1, "z = {z}");
        assert_eq!(run(&a, &b, 0.099_999, None).len(), 1, "z = {z}");
        assert_eq!(run(&a, &b, 0.100_001, None).len(), 0, "z = {z}");
    }
    assert!(below > 0, "the test needs cases that round down");
    // A contact is still left out by the smallest tolerance that makes sense.
    let a = cuboid([0.0; 3], [1.0; 3]);
    let b = cuboid([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]);
    assert_eq!(run(&a, &b, 0.0, None).len(), 1);
    assert_eq!(run(&a, &b, 1e-6, None).len(), 0);
}

#[test]
fn an_overlap_that_is_shown_as_the_tolerance_is_reported() {
    // A depth is shown rounded to a micrometre: 9.9996 mm as 0.01 m, and 9.9994 mm as 0.009999 m.
    let a = cuboid([0.0; 3], [1.0; 3]);
    for (depth, tolerance, count) in [
        (0.009_999_6, 0.01, 1),
        (0.009_999_4, 0.01, 0),
        (0.009_999_4, 0.009_999, 1),
        (0.010_000_4, 0.01, 1),
        (0.010_000_4, 0.010_001, 0),
        // A tolerance with more digits than are shown is still met by the depth itself.
        (0.010_000_4, 0.010_000_4, 1),
        (0.010_000_3, 0.010_000_4, 0),
    ] {
        let b = cuboid([0.0, 0.0, 1.0 - depth], [1.0, 1.0, 2.0]);
        for clashes in [
            run(&a, &b, tolerance, None),
            run(&b, &a, tolerance, None),
            // Not deep enough is not apart: it is no clearance violation either.
            run(&a, &b, tolerance, Some(0.5)),
        ] {
            assert_eq!(clashes.len(), count, "{depth} at {tolerance}");
        }
    }
}
