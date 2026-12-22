//! Performance check: 20,000 axis-aligned boxes on a grid, about 5% of which
//! overlap their +x neighbour. Run the ignored test in release:
//! `cargo test --release -p plumb-clash --test impl_perf -- --ignored --nocapture`

use plumb_clash::{Aabb, ClashEngine, ClashKind, ClashTest, Mesh};
use std::time::Instant;

const NX: usize = 20;
const NY: usize = 20;
const NZ: usize = 50;

/// Deterministic pseudo-random choice: true for roughly 1 in 20 cells.
fn extended(i: usize) -> bool {
    let h = (i as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .rotate_left(17)
        .wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    (h >> 40).is_multiple_of(20)
}

fn build(nx: usize, ny: usize, nz: usize) -> (Vec<Mesh>, usize) {
    let mut meshes = Vec::with_capacity(nx * ny * nz);
    let mut expected = 0;
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let idx = (k * ny + j) * nx + i;
                let x = i as f64 * 2.0;
                let y = j as f64 * 2.0;
                let z = k as f64 * 2.0;
                let ext = extended(idx);
                let max_x = x + 1.0 + if ext { 1.2 } else { 0.0 };
                if ext && i + 1 < nx {
                    expected += 1;
                }
                meshes.push(Mesh::box_mesh(&Aabb {
                    min: [x, y, z],
                    max: [max_x, y + 1.0, z + 1.0],
                }));
            }
        }
    }
    (meshes, expected)
}

fn single_set(n: usize) -> ClashTest {
    ClashTest {
        name: "perf".into(),
        set_a: (0..n as u64).collect(),
        ..Default::default()
    }
}

#[test]
fn grid_small_clash_count_matches_construction() {
    let (meshes, expected) = build(10, 10, 10);
    let eng = ClashEngine::new(meshes.iter().enumerate().map(|(i, m)| (i as u64, m)));
    let out = eng.run(&single_set(meshes.len()));
    assert_eq!(out.len(), expected);
    assert!(out
        .iter()
        .all(|c| c.kind == ClashKind::Hard && c.distance == 0.0));
    // Each clash is between a box and its +x neighbour.
    assert!(out.iter().all(|c| c.b == c.a + 1));
}

#[test]
#[ignore]
fn twenty_thousand_boxes_single_set_under_two_seconds() {
    let (meshes, expected) = build(NX, NY, NZ);
    assert_eq!(meshes.len(), 20_000);
    let eng = ClashEngine::new(meshes.iter().enumerate().map(|(i, m)| (i as u64, m)));
    let test = single_set(meshes.len());
    let start = Instant::now();
    let out = eng.run(&test);
    let elapsed = start.elapsed();
    println!(
        "20000 boxes: {} clashes in {:.3} s (expected {expected})",
        out.len(),
        elapsed.as_secs_f64()
    );
    assert_eq!(out.len(), expected);
    if cfg!(not(debug_assertions)) {
        assert!(elapsed.as_secs_f64() < 2.0, "took {:?}", elapsed);
    }
}
