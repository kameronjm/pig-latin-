//! Render output must not depend on the number of worker threads: rows are
//! rasterized in parallel bands, and each band keeps the global draw order.

use plumb_math::{Aabb, Mesh};
use plumb_render::{render, Image, RenderItem, RenderOptions, View};

/// Pseudo-random boxes and thin diagonal sheets, enough to exercise zoomed
/// views with long triangles and crease edges.
fn scene() -> (Mesh, Mesh) {
    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut boxes = Mesh::new();
    for _ in 0..60 {
        let x = next() * 40.0;
        let y = next() * 40.0;
        let z = next() * 10.0;
        let b = Mesh::box_mesh(&Aabb {
            min: [x, y, z],
            max: [
                x + 0.5 + next() * 3.0,
                y + 0.5 + next() * 3.0,
                z + 0.5 + next() * 4.0,
            ],
        });
        boxes.append(&b);
    }
    let mut sheet = Mesh::new();
    let sb = Mesh::box_mesh(&Aabb {
        min: [-5.0, -5.0, 0.0],
        max: [50.0, 50.0, 0.2],
    });
    sheet.append(&sb);
    (boxes, sheet)
}

fn render_with_threads(threads: usize, items: &[RenderItem], opts: &RenderOptions) -> Image {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .expect("thread pool");
    pool.install(|| render(items, opts))
}

#[test]
fn output_is_independent_of_thread_count() {
    let (boxes, sheet) = scene();
    let items = [
        RenderItem {
            mesh: &boxes,
            color: [200, 180, 150],
            highlight: false,
        },
        RenderItem {
            mesh: &sheet,
            color: [90, 140, 220],
            highlight: true,
        },
    ];
    for view in [View::Top, View::Front, View::Right, View::Iso] {
        for focus in [
            None,
            Some(Aabb {
                min: [0.0, 0.0, 0.0],
                max: [12.0, 9.0, 6.0],
            }),
        ] {
            for dim_others in [false, true] {
                let opts = RenderOptions {
                    view,
                    width: 333,
                    height: 201,
                    focus,
                    dim_others,
                    edges: true,
                    ..RenderOptions::default()
                };
                let one = render_with_threads(1, &items, &opts);
                for threads in [2, 3, 8] {
                    let many = render_with_threads(threads, &items, &opts);
                    assert!(
                        one.pixels == many.pixels,
                        "view {view:?} focus {focus:?} dim {dim_others}: threads {threads} differ"
                    );
                }
            }
        }
    }
}
