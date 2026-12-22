//! Acceptance test for the memory rules of the clash engine (v0.5.0, docs/ARCHITECTURE.md,
//! plumb-clash). One test per file, because the counters cover the whole process.

use plumb_clash::{Clash, ClashEngine, ClashKind, ClashTest, Mesh, Vec3};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = NOW.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

// SAFETY: every call is passed on to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grew(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // A growing block may exist twice while it moves.
        grew(new_size);
        NOW.fetch_sub(layout.size(), Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A closed sphere-like mesh of `2 * n * (n - 1)` triangles around `c` with radius `r`.
fn sphere(c: Vec3, r: f64, n: usize) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.positions.push([c[0], c[1], c[2] + r]);
    for i in 1..n {
        let (st, ct) = (std::f64::consts::PI * i as f64 / n as f64).sin_cos();
        for j in 0..n {
            let (sp, cp) = (std::f64::consts::TAU * j as f64 / n as f64).sin_cos();
            mesh.positions
                .push([c[0] + r * st * cp, c[1] + r * st * sp, c[2] + r * ct]);
        }
    }
    mesh.positions.push([c[0], c[1], c[2] - r]);
    let at = |i: usize, j: usize| (1 + (i - 1) * n + j % n) as u32;
    let last = (mesh.positions.len() - 1) as u32;
    for j in 0..n {
        mesh.triangles.push([0, at(1, j), at(1, j + 1)]);
        for i in 1..n - 1 {
            mesh.triangles
                .push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            mesh.triangles
                .push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
        mesh.triangles.push([at(n - 1, j), last, at(n - 1, j + 1)]);
    }
    mesh
}

#[test]
fn the_engine_keeps_little_per_mesh_and_per_triangle() {
    // Start the thread pool first, so that its memory is not counted.
    let warm = [sphere([0.0; 3], 1.0, 8), sphere([0.5, 0.0, 0.0], 1.0, 8)];
    let ids = |n: usize| (0..n as u64).collect::<Vec<u64>>();
    let test = |n: usize| ClashTest {
        set_a: ids(n),
        ..ClashTest::default()
    };
    let hits = ClashEngine::new(warm.iter().enumerate().map(|(i, m)| (i as u64, m))).run(&test(2));
    assert_eq!(hits.len(), 1);

    // 40 spheres of 19,800 triangles in a row, 10 m apart; the last two touch the ones before them.
    let mut meshes: Vec<Mesh> = (0..38)
        .map(|i| sphere([10.0 * f64::from(i), 0.0, 0.0], 1.0, 100))
        .collect();
    meshes.push(sphere([370.5, 0.0, 0.0], 1.0, 100));
    meshes.push(sphere([371.0, 0.0, 0.0], 1.0, 100));
    let per_mesh = meshes[0].triangles.len();
    assert_eq!(per_mesh, 19_800);

    let before = NOW.load(Relaxed);
    let engine = ClashEngine::new(meshes.iter().enumerate().map(|(i, m)| (i as u64, m)));
    let built = NOW.load(Relaxed) - before;
    assert_eq!(engine.len(), 40);
    assert!(
        built <= 40 * 400 + 16 * 1024,
        "a new engine keeps {built} bytes for 40 meshes"
    );

    let first = engine.run(&test(40));
    let pairs: Vec<(u64, u64, ClashKind)> = first.iter().map(|c| (c.a, c.b, c.kind)).collect();
    assert_eq!(
        pairs,
        [
            (37, 38, ClashKind::Hard),
            (37, 39, ClashKind::Hard),
            (38, 39, ClashKind::Hard)
        ]
    );
    let after = NOW.load(Relaxed) - before;
    let used = 3 * per_mesh;
    assert!(
        after <= 80 * used + 40 * 400 + 64 * 1024,
        "after a run the engine keeps {after} bytes for {used} triangles in candidate pairs"
    );

    // Another run gives the same result and keeps nothing more.
    let second: Vec<Clash> = engine.run(&test(40));
    assert_eq!(second, first);
    drop(second);
    let again = NOW.load(Relaxed) - before;
    assert!(again <= after + 16 * 1024, "{again} bytes after {after}");
}
