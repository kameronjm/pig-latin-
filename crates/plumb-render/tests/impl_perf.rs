//! Timing check, run with `cargo test --release -p plumb-render -- --ignored --nocapture`.

use plumb_math::{Aabb, Mesh};
use plumb_render::{render, RenderItem, RenderOptions, View};
use std::time::Instant;

#[test]
#[ignore]
fn perf_many_boxes() {
    let mut mesh = Mesh::new();
    for i in 0..40u32 {
        for j in 0..50u32 {
            let (x, y) = (i as f64 * 2.0, j as f64 * 2.0);
            let b = Mesh::box_mesh(&Aabb {
                min: [x, y, 0.0],
                max: [x + 1.5, y + 1.5, 3.0],
            });
            mesh.append(&b);
        }
    }
    let items = [RenderItem {
        mesh: &mesh,
        color: [200, 180, 150],
        highlight: false,
    }];
    let opts = RenderOptions {
        view: View::Iso,
        width: 1600,
        height: 1200,
        ..RenderOptions::default()
    };
    let t = Instant::now();
    let img = render(&items, &opts);
    let render_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let png = img.to_png();
    let png_ms = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "triangles={} render_ms={render_ms:.1} to_png_ms={png_ms:.1} png_bytes={}",
        mesh.triangles.len(),
        png.len()
    );
    assert!(!png.is_empty());
}
