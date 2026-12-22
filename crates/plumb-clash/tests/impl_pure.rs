//! point_in_mesh is pure: no state between calls, a mesh edited in place is seen
//! as it now is, it agrees with the engine's containment path, and a release
//! timing of 1,000 calls on a 90,000-triangle sphere.

use plumb_clash::{point_in_mesh, Aabb, ClashEngine, ClashTest, Mesh, Vec3};
use std::f64::consts::PI;

/// UV sphere with `slices` segments and `stacks` rings: a closed mesh of
/// `2 * slices * (stacks - 1)` triangles and `2 + slices * (stacks - 1)` vertices.
fn uv_sphere(center: Vec3, radius: f64, slices: usize, stacks: usize) -> Mesh {
    let mut positions: Vec<Vec3> = Vec::new();
    positions.push([center[0], center[1], center[2] + radius]); // top pole, index 0
    for i in 1..stacks {
        let theta = PI * i as f64 / stacks as f64;
        for j in 0..slices {
            let phi = 2.0 * PI * j as f64 / slices as f64;
            positions.push([
                center[0] + radius * theta.sin() * phi.cos(),
                center[1] + radius * theta.sin() * phi.sin(),
                center[2] + radius * theta.cos(),
            ]);
        }
    }
    let bottom = positions.len() as u32;
    positions.push([center[0], center[1], center[2] - radius]);
    let ring = |i: usize, j: usize| (1 + (i - 1) * slices + (j % slices)) as u32;
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for j in 0..slices {
        triangles.push([0, ring(1, j), ring(1, j + 1)]);
        triangles.push([bottom, ring(stacks - 1, j + 1), ring(stacks - 1, j)]);
    }
    for i in 1..stacks - 1 {
        for j in 0..slices {
            let (a, b) = (ring(i, j), ring(i, j + 1));
            let (c, d) = (ring(i + 1, j), ring(i + 1, j + 1));
            triangles.push([a, c, d]);
            triangles.push([a, d, b]);
        }
    }
    Mesh {
        positions,
        triangles,
    }
}

/// Small deterministic generator (xorshift64*), for reproducible random points.
struct Rng(u64);

impl Rng {
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    fn point(&mut self, lo: f64, hi: f64) -> Vec3 {
        [
            lo + (hi - lo) * self.next_f64(),
            lo + (hi - lo) * self.next_f64(),
            lo + (hi - lo) * self.next_f64(),
        ]
    }
}

#[test]
fn sphere_fixture_has_expected_counts() {
    let s = uv_sphere([0.0; 3], 1.0, 100, 101);
    assert_eq!(s.triangles.len(), 20_000);
    assert_eq!(s.positions.len(), 10_002);
    let big = uv_sphere([0.0; 3], 1.0, 300, 151);
    assert_eq!(big.triangles.len(), 90_000);
}

#[test]
fn edit_in_place_is_seen_by_next_call() {
    let mut m = uv_sphere([0.0; 3], 1.0, 100, 101);
    assert_eq!(m.triangles.len(), 20_000);

    // A vertex the old 512-entry cache sampling never looked at: indices
    // k * n / 512 for k in 0..512 were the hashed entries.
    let n = m.positions.len();
    let sampled = |v: usize| (0..512).any(|k| k * n / 512 == v);
    let mut v = 5_000;
    while sampled(v) {
        v += 1;
    }

    // A point on the radial line through that vertex, outside the unit sphere.
    let dir = m.positions[v];
    let p = [1.5 * dir[0], 1.5 * dir[1], 1.5 * dir[2]];
    assert!(!point_in_mesh(p, &m), "outside before the edit");

    // Push the vertex out to twice the radius, in place (same buffers, same lengths).
    m.positions[v] = [2.0 * dir[0], 2.0 * dir[1], 2.0 * dir[2]];
    assert!(point_in_mesh(p, &m), "inside after the edit");

    // Pull it back in: the answer flips again.
    m.positions[v] = dir;
    assert!(!point_in_mesh(p, &m), "outside again after reverting");
}

#[test]
fn repeated_calls_do_not_depend_on_history() {
    let m = uv_sphere([0.0; 3], 1.0, 60, 61);
    let inside = [0.1, 0.2, 0.3];
    let outside = [2.0, 0.0, 0.0];
    for _ in 0..3 {
        assert!(point_in_mesh(inside, &m));
        assert!(!point_in_mesh(outside, &m));
        assert!(!point_in_mesh([f64::NAN, 0.0, 0.0], &m));
        assert!(!point_in_mesh([0.0, f64::INFINITY, 0.0], &m));
    }
    // Another mesh in between does not change the answer for the first.
    let other = uv_sphere([5.0, 0.0, 0.0], 1.0, 40, 41);
    assert!(point_in_mesh([5.0, 0.0, 0.0], &other));
    assert!(point_in_mesh(inside, &m));
}

#[test]
fn malformed_mesh_does_not_panic() {
    let bad = Mesh {
        positions: vec![[0.0; 3], [f64::NAN, 0.0, 0.0], [0.0, 1.0, 0.0]],
        triangles: vec![[0, 1, 2], [0, 1, 99]],
    };
    assert!(!point_in_mesh([0.2, 0.2, 0.0], &bad));
    assert!(!point_in_mesh([0.2, 0.2, 0.0], &Mesh::new()));
}

/// Agreement between point_in_mesh and the engine's containment path. A tiny box
/// around a random point is hard-clashed with a closed mesh exactly when the
/// point lies inside the mesh (the box is far from the surface, so only the
/// containment test can report it).
#[test]
fn agrees_with_engine_containment_on_random_points() {
    let body = uv_sphere([0.0; 3], 1.0, 64, 65);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let points: Vec<Vec3> = (0..400).map(|_| rng.point(-1.3, 1.3)).collect();
    let boxes: Vec<Mesh> = points
        .iter()
        .map(|p| {
            Mesh::box_mesh(&Aabb {
                min: [p[0] - 1e-6, p[1] - 1e-6, p[2] - 1e-6],
                max: [p[0] + 1e-6, p[1] + 1e-6, p[2] + 1e-6],
            })
        })
        .collect();

    let mut meshes: Vec<(u64, &Mesh)> = vec![(0, &body)];
    for (i, b) in boxes.iter().enumerate() {
        meshes.push((i as u64 + 1, b));
    }
    let engine = ClashEngine::new(meshes);

    let mut inside_count = 0;
    for (i, p) in points.iter().enumerate() {
        let test = ClashTest {
            name: format!("p{i}"),
            set_a: vec![0],
            set_b: vec![i as u64 + 1],
            ..ClashTest::default()
        };
        let engine_inside = !engine.run(&test).is_empty();
        let pure = point_in_mesh(*p, &body);
        assert_eq!(pure, engine_inside, "point {p:?}");
        if pure {
            inside_count += 1;
        }
    }
    // The sample must exercise both answers.
    assert!(
        inside_count > 20 && inside_count < 380,
        "inside {inside_count}"
    );
}

/// Release-mode timing: 1,000 calls on a 90,000-triangle sphere. Run with
/// `cargo test --release -p plumb-clash --test impl_pure -- --nocapture`.
#[cfg(not(debug_assertions))]
#[test]
fn release_timing_1000_calls_on_90k_triangles() {
    let sphere = uv_sphere([0.0; 3], 1.0, 300, 151);
    assert_eq!(sphere.triangles.len(), 90_000);
    let mut rng = Rng(42);
    let points: Vec<Vec3> = (0..1_000).map(|_| rng.point(-1.2, 1.2)).collect();

    let start = std::time::Instant::now();
    let mut inside = 0usize;
    for p in &points {
        if point_in_mesh(*p, &sphere) {
            inside += 1;
        }
    }
    let elapsed = start.elapsed();
    println!(
        "point_in_mesh: 1000 calls on 90000 triangles: {:.3} ms total, {:.1} us/call, {inside} inside",
        elapsed.as_secs_f64() * 1e3,
        elapsed.as_secs_f64() * 1e6 / 1000.0
    );
    // Sanity: the unit ball is about 0.303 of the cube [-1.2, 1.2]^3.
    let frac = inside as f64 / 1000.0;
    let expected = (4.0 / 3.0 * PI) / 2.4f64.powi(3);
    assert!(
        (frac - expected).abs() < 0.08,
        "fraction {frac} vs {expected}"
    );
}
