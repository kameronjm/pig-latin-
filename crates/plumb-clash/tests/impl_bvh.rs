//! Correctness of the hierarchy-accelerated mesh queries against brute force
//! over every triangle pair, on small random meshes.

use plumb_clash::{
    mesh_distance, meshes_intersect, point_in_mesh, triangle_distance, triangles_intersect,
    ClashEngine, ClashKind, ClashTest, Mesh, Vec3,
};
use std::f64::consts::PI;

/// Xorshift64 generator; deterministic and dependency-free.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    fn point(&mut self, lo: f64, hi: f64) -> Vec3 {
        [self.range(lo, hi), self.range(lo, hi), self.range(lo, hi)]
    }
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Triangle soup: `n` random triangles scattered around `centre`.
fn soup(rng: &mut Rng, n: usize, centre: Vec3, spread: f64) -> Mesh {
    let mut m = Mesh::new();
    for k in 0..n {
        for _ in 0..3 {
            m.positions.push(add(centre, rng.point(-spread, spread)));
        }
        let b = (3 * k) as u32;
        m.triangles.push([b, b + 1, b + 2]);
    }
    m
}

/// Closed, randomly perturbed UV sphere with `2 * n * (n - 1) + 2 * n`
/// triangles (about `4 n^2` for large `n`). Its seam columns share vertices.
fn blob(rng: &mut Rng, c: Vec3, r: f64, n: usize) -> Mesh {
    let jn = 2 * n;
    let mut factor = vec![vec![1.0; jn]; n + 1];
    for row in factor.iter_mut().take(n).skip(1) {
        for f in row.iter_mut() {
            *f = 0.85 + 0.3 * rng.unit();
        }
    }
    let mut m = Mesh::new();
    for (i, row) in factor.iter().enumerate() {
        for j in 0..=jn {
            let th = PI * i as f64 / n as f64;
            let ph = PI * j as f64 / n as f64;
            let rr = r * row[j % jn];
            m.positions.push([
                c[0] + rr * th.sin() * ph.cos(),
                c[1] + rr * th.sin() * ph.sin(),
                c[2] + rr * th.cos(),
            ]);
        }
    }
    let w = jn + 1;
    for i in 0..n {
        for j in 0..jn {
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

fn tris(m: &Mesh) -> Vec<[Vec3; 3]> {
    m.triangles
        .iter()
        .map(|t| {
            [
                m.positions[t[0] as usize],
                m.positions[t[1] as usize],
                m.positions[t[2] as usize],
            ]
        })
        .collect()
}

/// Brute-force containment by parity along a fixed direction that differs from
/// the crate's. Only meaningful for closed meshes and generic points.
fn brute_inside(p: Vec3, ts: &[[Vec3; 3]]) -> bool {
    let d = {
        let v: Vec3 = [0.3, 0.9, -0.2];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let mut count = 0;
    for t in ts {
        let e1 = sub(t[1], t[0]);
        let e2 = sub(t[2], t[0]);
        let h = cross(d, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-14 {
            continue;
        }
        let inv = 1.0 / det;
        let s = sub(p, t[0]);
        let u = dot(s, h) * inv;
        let q = cross(s, e1);
        let v = dot(d, q) * inv;
        let w = dot(e2, q) * inv;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && w > 0.0 {
            count += 1;
        }
    }
    count % 2 == 1
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Brute-force surface intersection, including containment of a vertex.
fn brute_intersect(ta: &[[Vec3; 3]], tb: &[[Vec3; 3]]) -> bool {
    for x in ta {
        for y in tb {
            if triangles_intersect(x, y) {
                return true;
            }
        }
    }
    let verts =
        |ts: &[[Vec3; 3]]| -> Vec<Vec3> { ts.iter().flat_map(|t| t.iter().copied()).collect() };
    verts(ta).iter().any(|&p| brute_inside(p, tb)) || verts(tb).iter().any(|&p| brute_inside(p, ta))
}

/// Brute-force minimum distance over all triangle pairs.
fn brute_distance(ta: &[[Vec3; 3]], tb: &[[Vec3; 3]]) -> f64 {
    let mut best = f64::INFINITY;
    for x in ta {
        for y in tb {
            best = best.min(triangle_distance(x, y).0);
        }
    }
    best
}

#[test]
fn mesh_distance_matches_brute_force() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut checked = 0;
    for _ in 0..40 {
        let na = 1 + (rng.next_u64() % 60) as usize;
        let nb = 1 + (rng.next_u64() % 60) as usize;
        let ca = rng.point(-1.0, 1.0);
        let cb = add(rng.point(-1.0, 1.0), [2.0, 0.5, -0.5]);
        let a = soup(&mut rng, na, ca, 0.6);
        let b = soup(&mut rng, nb, cb, 0.6);
        let (ta, tb) = (tris(&a), tris(&b));
        let exact = brute_distance(&ta, &tb);
        for max in [0.3, 1.0, 1e9] {
            let got = mesh_distance(&a, &b, max);
            if exact < max {
                let (d, p, q) = got.expect("distance below max must be reported");
                assert!((d - exact).abs() <= 1e-12, "distance {d} vs brute {exact}");
                assert!(
                    (dist(p, q) - d).abs() <= 1e-9,
                    "returned points are not {d} apart"
                );
                checked += 1;
            } else {
                assert!(got.is_none(), "distance {exact} >= {max} must give None");
            }
        }
    }
    assert!(checked > 50, "too few informative cases: {checked}");
}

#[test]
fn mesh_distance_separated_triangles_exact() {
    // Two triangles in planes x = 0 and x = 2.5.
    let a = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        triangles: vec![[0, 1, 2]],
    };
    let b = Mesh {
        positions: vec![[2.5, 0.0, 0.2], [2.5, 1.0, 0.2], [2.5, 0.0, 1.2]],
        triangles: vec![[0, 1, 2]],
    };
    let (d, p, q) = mesh_distance(&a, &b, 10.0).unwrap();
    assert!((d - 2.5).abs() < 1e-12);
    assert!((p[0] - 0.0).abs() < 1e-12 && (q[0] - 2.5).abs() < 1e-12);
    assert!(mesh_distance(&a, &b, 2.5).is_none());
}

#[test]
fn meshes_intersect_matches_brute_force() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut hits = 0;
    let mut misses = 0;
    for round in 0..40 {
        let a = blob(&mut rng, [0.0; 3], 1.0, 3 + round % 3);
        let offset = rng.range(0.0, 2.6);
        let b = if round % 4 == 0 {
            // Smaller blob fully inside `a`: containment only.
            blob(&mut rng, [0.0, 0.1, 0.0], 0.3, 4)
        } else {
            blob(&mut rng, [offset, 0.2, -0.1], 0.9, 4)
        };
        let want = brute_intersect(&tris(&a), &tris(&b));
        assert_eq!(meshes_intersect(&a, &b), want, "round {round}");
        assert_eq!(meshes_intersect(&b, &a), want, "round {round} (swapped)");
        if want {
            hits += 1;
        } else {
            misses += 1;
        }
    }
    assert!(
        hits > 5 && misses > 5,
        "poor coverage: {hits} hits, {misses} misses"
    );
}

#[test]
fn point_in_mesh_matches_brute_force() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for round in 0..12 {
        let m = blob(&mut rng, [0.2, -0.1, 0.0], 1.0, 4 + round % 3);
        let ts = tris(&m);
        for _ in 0..200 {
            let p = rng.point(-1.6, 1.6);
            assert_eq!(point_in_mesh(p, &m), brute_inside(p, &ts), "point {p:?}");
        }
    }
}

#[test]
fn point_in_mesh_box_and_empty() {
    let b = plumb_clash::Aabb {
        min: [0.0; 3],
        max: [1.0; 3],
    };
    let boxed = Mesh::box_mesh(&b);
    assert!(point_in_mesh([0.5, 0.5, 0.5], &boxed));
    assert!(!point_in_mesh([1.5, 0.5, 0.5], &boxed));
    assert!(!point_in_mesh([0.5, 0.5, 0.5], &Mesh::new()));
    assert!(!point_in_mesh([f64::NAN, 0.0, 0.0], &boxed));
}

#[test]
fn point_in_mesh_cache_follows_edits() {
    // A mesh large enough to use the cache, edited in place between calls.
    let mut rng = Rng(0x0BAD_5EED_1234_5678);
    let mut m = blob(&mut rng, [0.0; 3], 1.0, 24);
    assert!(point_in_mesh([0.0; 3], &m));
    assert!(!point_in_mesh([3.0, 0.0, 0.0], &m));
    // Move every vertex away from the origin: the sampled entries change too.
    for p in m.positions.iter_mut() {
        p[0] += 5.0;
    }
    assert!(!point_in_mesh([0.0; 3], &m));
    assert!(point_in_mesh([5.0, 0.0, 0.0], &m));
}

#[test]
fn engine_matches_brute_force_and_is_thread_count_independent() {
    let mut rng = Rng(0x6A09_E667_F3BC_C908);
    let meshes: Vec<Mesh> = (0..14)
        .map(|_| {
            let c = rng.point(-1.5, 1.5);
            let r = rng.range(0.3, 0.8);
            blob(&mut rng, c, r, 5)
        })
        .collect();
    let all: Vec<_> = meshes
        .iter()
        .enumerate()
        .map(|(i, m)| (i as u64, m))
        .collect();
    let engine = ClashEngine::new(all.iter().map(|(i, m)| (*i, *m)));
    let test = ClashTest {
        name: "bvh".into(),
        set_a: (0..meshes.len() as u64).collect(),
        clearance: Some(0.25),
        ..Default::default()
    };
    let got = engine.run(&test);

    // Brute-force expectation, pair by pair.
    let ts: Vec<_> = meshes.iter().map(tris).collect();
    let mut want = Vec::new();
    for a in 0..meshes.len() {
        for b in (a + 1)..meshes.len() {
            if brute_intersect(&ts[a], &ts[b]) {
                want.push((a as u64, b as u64, ClashKind::Hard, 0.0));
            } else {
                let d = brute_distance(&ts[a], &ts[b]);
                if d < 0.25 {
                    want.push((a as u64, b as u64, ClashKind::Clearance, d));
                }
            }
        }
    }
    assert!(!want.is_empty(), "scenario should produce clashes");
    assert_eq!(got.len(), want.len());
    for (c, w) in got.iter().zip(&want) {
        assert_eq!((c.a, c.b, c.kind), (w.0, w.1, w.2));
        assert!((c.distance - w.3).abs() <= 1e-12, "{c:?} vs {w:?}");
    }

    // Same answer on one thread and on four.
    let run_in = |threads: usize| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| engine.run(&test))
    };
    assert_eq!(run_in(1), got);
    assert_eq!(run_in(4), got);
}
