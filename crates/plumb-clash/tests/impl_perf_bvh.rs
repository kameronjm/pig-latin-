//! Performance check for the hierarchy-accelerated mesh queries on two
//! 90,000-triangle UV spheres. Run in release:
//! `cargo test --release -p plumb-clash --test impl_perf_bvh -- --ignored --nocapture`

use plumb_clash::{mesh_distance, meshes_intersect, point_in_mesh, Mesh};
use std::f64::consts::PI;
use std::time::Instant;

/// UV sphere with 4 n^2 triangles; n = 150 gives 90,000.
fn sphere(c: [f64; 3], r: f64, n: usize) -> Mesh {
    let mut m = Mesh::new();
    for i in 0..=n {
        for j in 0..=2 * n {
            let th = PI * i as f64 / n as f64;
            let ph = PI * j as f64 / n as f64;
            m.positions.push([
                c[0] + r * th.sin() * ph.cos(),
                c[1] + r * th.sin() * ph.sin(),
                c[2] + r * th.cos(),
            ]);
        }
    }
    let w = 2 * n + 1;
    for i in 0..n {
        for j in 0..2 * n {
            let a = (i * w + j) as u32;
            let b = a + 1;
            let cc = a + w as u32;
            let d = cc + 1;
            m.triangles.push([a, cc, b]);
            m.triangles.push([b, cc, d]);
        }
    }
    m
}

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
#[ignore]
fn bvh_targets_on_two_spheres() {
    let a = sphere([0.0, 0.0, 0.0], 1.0, 150);
    let b = sphere([1.5, 0.2, 0.1], 1.0, 150);
    let c = sphere([3.0, 0.0, 0.0], 0.9, 150);
    assert_eq!(a.triangles.len(), 90_000);

    let t = Instant::now();
    let (d, _, _) = mesh_distance(&a, &c, 10.0).expect("spheres are 1.1 apart");
    let el = t.elapsed().as_secs_f64();
    println!("mesh_distance(a, c, 10.0) = {d:.6} in {el:.3} s");
    assert!((d - 1.1).abs() < 1e-3, "distance {d}");
    assert!(el < 0.5, "mesh_distance took {el} s");

    let t = Instant::now();
    let hit = meshes_intersect(&a, &b);
    let el = t.elapsed().as_secs_f64();
    println!("meshes_intersect(a, b) = {hit} in {el:.3} s");
    assert!(hit);
    assert!(el < 0.2, "meshes_intersect(a, b) took {el} s");

    let t = Instant::now();
    let hit = meshes_intersect(&a, &c);
    let el = t.elapsed().as_secs_f64();
    println!("meshes_intersect(a, c) = {hit} in {el:.3} s");
    assert!(!hit);
    assert!(el < 0.2, "meshes_intersect(a, c) took {el} s");

    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    // point_in_mesh is pure (contract v0.3): it keeps no hierarchy between calls, so each call
    // scans all 90,000 triangles (about 1.6 ms in release on a 2.3 GHz Xeon). 500 calls must
    // stay under 2 s.
    let points: Vec<[f64; 3]> = (0..500)
        .map(|_| {
            [
                3.0 * rng.unit() - 1.5,
                3.0 * rng.unit() - 1.5,
                3.0 * rng.unit() - 1.5,
            ]
        })
        .collect();
    let t = Instant::now();
    let mut inside = 0;
    let mut checked = 0;
    for p in &points {
        let got = point_in_mesh(*p, &a);
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if (r - 1.0).abs() >= 0.01 {
            assert_eq!(got, r < 1.0, "point {p:?} at radius {r}");
            checked += 1;
        }
        inside += usize::from(got);
    }
    let el = t.elapsed().as_secs_f64();
    println!("point_in_mesh x 500 = {inside} inside ({checked} checked) in {el:.3} s");
    assert!(el < 2.0, "point_in_mesh x 500 took {el} s");
}
