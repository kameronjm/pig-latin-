//! Acceptance tests for building search structures on demand in plumb-clash (v0.5.0,
//! docs/ARCHITECTURE.md): the results do not depend on when a structure is built, on earlier runs
//! or on what else the engine holds.

use plumb_clash::{mesh_distance, meshes_intersect, Clash, ClashEngine, ClashKind, ClashTest};
use plumb_clash::{ElemId, Mesh, Vec3};

/// A small deterministic generator (xorshift).
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

fn grid_box(min: Vec3, size: Vec3, n: usize) -> Mesh {
    // Each side of the box is an n x n grid with its own vertices.
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in 0..2 {
            let base = mesh.positions.len() as u32;
            for j in 0..=n {
                for i in 0..=n {
                    let mut p = min;
                    p[axis] += size[axis] * side as f64;
                    p[u] += size[u] * i as f64 / n as f64;
                    p[v] += size[v] * j as f64 / n as f64;
                    mesh.positions.push(p);
                }
            }
            let w = n as u32 + 1;
            for j in 0..n as u32 {
                for i in 0..n as u32 {
                    let a = base + j * w + i;
                    mesh.triangles.push([a, a + 1, a + w + 1]);
                    mesh.triangles.push([a, a + w + 1, a + w]);
                }
            }
        }
    }
    mesh
}

fn scene(seed: u64, count: usize) -> Vec<(ElemId, Mesh)> {
    let mut rng = Rng(seed);
    (0..count)
        .map(|i| {
            let min = [
                rng.range(0.0, 6.0),
                rng.range(0.0, 6.0),
                rng.range(0.0, 3.0),
            ];
            let size = [
                rng.range(0.1, 1.5),
                rng.range(0.1, 1.5),
                rng.range(0.1, 1.5),
            ];
            let n = 1 + (rng.unit() * 6.0) as usize;
            (100 + 7 * i as ElemId, grid_box(min, size, n))
        })
        .collect()
}

fn engine(meshes: &[(ElemId, Mesh)]) -> ClashEngine<'_> {
    ClashEngine::new(meshes.iter().map(|(id, m)| (*id, m)))
}

fn tests(meshes: &[(ElemId, Mesh)]) -> Vec<ClashTest> {
    let ids: Vec<ElemId> = meshes.iter().map(|(id, _)| *id).collect();
    let (a, b) = ids.split_at(ids.len() / 3);
    let all = ClashTest {
        set_a: ids.clone(),
        ..ClashTest::default()
    };
    vec![
        ClashTest {
            set_a: a.to_vec(),
            set_b: b.to_vec(),
            ..ClashTest::default()
        },
        ClashTest {
            clearance: Some(0.25),
            ..all.clone()
        },
        ClashTest {
            tolerance: 0.05,
            ..all.clone()
        },
        ClashTest {
            set_a: b.to_vec(),
            set_b: ids,
            clearance: Some(0.1),
            ..ClashTest::default()
        },
        all,
    ]
}

#[test]
fn earlier_runs_do_not_change_a_result() {
    for seed in [3, 11, 77] {
        let meshes = scene(seed, 40);
        let tests = tests(&meshes);
        let fresh: Vec<Vec<Clash>> = tests.iter().map(|t| engine(&meshes).run(t)).collect();
        assert!(fresh.iter().all(|r| !r.is_empty()), "seed {seed}");
        let shared = engine(&meshes);
        for (t, want) in tests.iter().zip(&fresh) {
            assert_eq!(&shared.run(t), want, "seed {seed}, forward");
        }
        let shared = engine(&meshes);
        for (t, want) in tests.iter().zip(&fresh).rev() {
            assert_eq!(&shared.run(t), want, "seed {seed}, backward");
            assert_eq!(&shared.run(t), want, "seed {seed}, repeated");
        }
    }
}

#[test]
fn a_run_agrees_with_the_free_functions() {
    let meshes = scene(5, 30);
    let ids: Vec<ElemId> = meshes.iter().map(|(id, _)| *id).collect();
    let clearance = 0.3;
    let got = engine(&meshes).run(&ClashTest {
        set_a: ids,
        clearance: Some(clearance),
        ..ClashTest::default()
    });
    let mut want: Vec<(ElemId, ElemId, ClashKind, f64)> = Vec::new();
    for (i, (a, ma)) in meshes.iter().enumerate() {
        for (b, mb) in &meshes[i + 1..] {
            if meshes_intersect(ma, mb) {
                want.push((*a, *b, ClashKind::Hard, 0.0));
            } else if let Some((d, _, _)) = mesh_distance(ma, mb, clearance) {
                want.push((*a, *b, ClashKind::Clearance, d));
            }
        }
    }
    let got: Vec<(ElemId, ElemId, ClashKind, f64)> =
        got.iter().map(|c| (c.a, c.b, c.kind, c.distance)).collect();
    assert_eq!(got, want);
    assert!(want.iter().any(|w| w.2 == ClashKind::Hard));
    assert!(want.iter().any(|w| w.2 == ClashKind::Clearance));
}

#[test]
fn runs_on_one_engine_from_many_threads_agree() {
    let meshes = scene(21, 40);
    let tests = tests(&meshes);
    let want: Vec<Vec<Clash>> = tests.iter().map(|t| engine(&meshes).run(t)).collect();
    let shared = engine(&meshes);
    std::thread::scope(|scope| {
        for k in 0..8 {
            let (shared, tests, want) = (&shared, &tests, &want);
            scope.spawn(move || {
                for i in 0..tests.len() {
                    let i = (i + k) % tests.len();
                    assert_eq!(shared.run(&tests[i]), want[i]);
                }
            });
        }
    });
}

#[test]
fn meshes_without_a_valid_triangle_are_not_kept() {
    let good = grid_box([0.0; 3], [1.0; 3], 1);
    let empty = Mesh::default();
    let points_only = Mesh {
        positions: good.positions.clone(),
        triangles: Vec::new(),
    };
    let bad_index = Mesh {
        positions: good.positions.clone(),
        triangles: vec![[0, 1, 99]],
    };
    let not_finite = Mesh {
        positions: vec![[f64::NAN; 3], [1.0; 3], [2.0, 0.0, 0.0]],
        triangles: vec![[0, 1, 2]],
    };
    // One valid triangle after an invalid one is enough.
    let mixed = Mesh {
        positions: good.positions.clone(),
        triangles: vec![[0, 1, 99], good.triangles[0]],
    };
    let list = [
        (1, &good),
        (2, &empty),
        (3, &points_only),
        (4, &bad_index),
        (5, &not_finite),
        (6, &mixed),
        // A later mesh that is ignored does not replace the earlier one.
        (1, &bad_index),
        (1, &empty),
    ];
    let engine = ClashEngine::new(list.iter().map(|(id, m)| (*id, *m)));
    assert_eq!(engine.len(), 2);
    assert!(!engine.is_empty());
    assert_eq!(engine.aabb(1), Some(good.aabb()));
    assert!(engine.aabb(4).is_none() && engine.aabb(5).is_none());
    assert_eq!(engine.aabb(6), Some(mixed.aabb()));
    let hits = engine.run(&ClashTest {
        set_a: vec![1, 2, 3, 4, 5, 6],
        ..ClashTest::default()
    });
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].a, hits[0].b), (1, 6));
}
