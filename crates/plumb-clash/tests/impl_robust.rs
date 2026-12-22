//! Property checks on random and malformed input: no panics, symmetry,
//! and agreement between the intersection test and the distance function.

use plumb_clash::{
    mesh_distance, meshes_intersect, point_in_mesh, triangle_distance, triangles_intersect, Aabb,
    ClashEngine, ClashTest, Mesh, Vec3,
};

/// Small deterministic generator (SplitMix64) returning values in [0, 1).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    fn point(&mut self, scale: f64) -> Vec3 {
        [
            (self.next() - 0.5) * scale,
            (self.next() - 0.5) * scale,
            (self.next() - 0.5) * scale,
        ]
    }

    fn tri(&mut self, scale: f64) -> [Vec3; 3] {
        // Snap a fraction of coordinates to a grid to produce coplanar and touching cases.
        let mut t = [self.point(scale), self.point(scale), self.point(scale)];
        if self.next() < 0.3 {
            for p in t.iter_mut() {
                p[2] = 0.0;
            }
        }
        if self.next() < 0.2 {
            t[2] = t[1];
        }
        t
    }
}

#[test]
fn random_triangle_pairs_are_symmetric_and_consistent() {
    let mut rng = Rng(7);
    let mut hits = 0;
    for _ in 0..20_000 {
        let a = rng.tri(2.0);
        let b = rng.tri(2.0);
        let ab = triangles_intersect(&a, &b);
        let ba = triangles_intersect(&b, &a);
        assert_eq!(ab, ba, "asymmetric for {a:?} {b:?}");
        let (d1, p1, q1) = triangle_distance(&a, &b);
        let (d2, _, _) = triangle_distance(&b, &a);
        assert!(d1.is_finite() && d1 >= 0.0);
        assert!((d1 - d2).abs() < 1e-9, "distance asymmetric {d1} {d2}");
        if ab {
            assert_eq!(d1, 0.0);
            assert!(
                (p1[0] - q1[0]).abs() < 1e-9
                    && (p1[1] - q1[1]).abs() < 1e-9
                    && (p1[2] - q1[2]).abs() < 1e-9
            );
            hits += 1;
        } else {
            assert!(
                d1 > 0.0,
                "disjoint triangles with zero distance {a:?} {b:?}"
            );
        }
    }
    assert!(hits > 100, "expected some intersecting pairs, got {hits}");
}

#[test]
fn malformed_meshes_never_panic() {
    let bad_positions = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -0.0, 0.0];
    let mut rng = Rng(99);
    for round in 0..300 {
        let n = 1 + (round % 7);
        let mut positions = Vec::new();
        for _ in 0..n {
            let v = bad_positions
                [(rng.next() * bad_positions.len() as f64) as usize % bad_positions.len()];
            positions.push([v, rng.next(), rng.next()]);
        }
        let mut triangles = Vec::new();
        for _ in 0..(round % 5) {
            triangles.push([
                (rng.next() * 10.0) as u32,
                (rng.next() * 10.0) as u32,
                (rng.next() * 10.0) as u32,
            ]);
        }
        let weird = Mesh {
            positions,
            triangles,
        };
        let good = Mesh::box_mesh(&Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        });
        let _ = meshes_intersect(&weird, &good);
        let _ = meshes_intersect(&good, &weird);
        let _ = mesh_distance(&weird, &good, 5.0);
        let _ = point_in_mesh([0.5; 3], &weird);
        let eng = ClashEngine::new([(1, &weird), (2, &good), (3, &weird)]);
        let _ = eng.run(&ClashTest {
            set_a: vec![1, 2, 3, 4],
            clearance: Some(0.5),
            tolerance: f64::NAN,
            ..Default::default()
        });
        let _ = eng.aabb(1);
    }
}

#[test]
fn extreme_clearance_and_tolerance_values_do_not_panic() {
    let a = Mesh::box_mesh(&Aabb {
        min: [0.0; 3],
        max: [1.0; 3],
    });
    let b = Mesh::box_mesh(&Aabb {
        min: [5.0; 3],
        max: [6.0; 3],
    });
    let eng = ClashEngine::new([(1, &a), (2, &b)]);
    for c in [f64::INFINITY, f64::NAN, 1e-300, 1e300, -5.0] {
        let out = eng.run(&ClashTest {
            set_a: vec![1, 2],
            clearance: Some(c),
            ..Default::default()
        });
        // Clearance is only reported with a non-NaN distance below the threshold.
        assert!(out.iter().all(|k| !k.distance.is_nan()));
        if c.is_nan() || c <= 0.0 {
            assert!(out.iter().all(|k| k.kind == plumb_clash::ClashKind::Hard));
        }
    }
    let out = eng.run(&ClashTest {
        set_a: vec![1, 2],
        tolerance: f64::INFINITY,
        ..Default::default()
    });
    assert!(out.is_empty());
}
