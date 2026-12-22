//! Integration tests for plumb-render. Expected pixels are derived by hand
//! from the contract formulas (see the comments on each test).
//!
//! Shading constants, with L = normalize(0.4, -0.5, 0.75):
//!   |L| = sqrt(0.9725) = 0.986154, so L = (0.405626, -0.506969, 0.760454).
//!   Faces with normal +/-z: f = 0.35 + 0.65 * 0.760454 = 0.844295.
//!   Faces with normal +/-y: f = 0.35 + 0.65 * 0.506969 = 0.679530.
//!   Faces with normal +/-x: f = 0.35 + 0.65 * 0.405626 = 0.613657.

use plumb_math::{Aabb, Mesh};
use plumb_render::{render, Image, RenderItem, RenderOptions, View, HIGHLIGHT};

const WHITE: [u8; 3] = [255, 255, 255];

fn boxm(min: [f64; 3], max: [f64; 3]) -> Mesh {
    Mesh::box_mesh(&Aabb { min, max })
}

fn item(mesh: &Mesh, color: [u8; 3]) -> RenderItem<'_> {
    RenderItem {
        mesh,
        color,
        highlight: false,
    }
}

fn opts(view: View, n: u32) -> RenderOptions {
    RenderOptions {
        view,
        width: n,
        height: n,
        edges: false,
        ..RenderOptions::default()
    }
}

/// Count of pixels whose colour differs from `bg`.
fn count_non_bg(img: &Image, bg: [u8; 3]) -> usize {
    (0..img.height)
        .flat_map(|y| (0..img.width).map(move |x| (x, y)))
        .filter(|&(x, y)| img.get(x, y) != bg)
        .count()
}

#[test]
fn no_items_gives_background_only() {
    let o = RenderOptions {
        width: 10,
        height: 8,
        background: [1, 2, 3],
        ..RenderOptions::default()
    };
    let img = render(&[], &o);
    assert_eq!(img.width, 10);
    assert_eq!(img.height, 8);
    assert_eq!(img.pixels.len(), 10 * 8 * 3);
    assert!(img.pixels.chunks(3).all(|p| p == [1, 2, 3]));
}

#[test]
fn empty_mesh_gives_background_only() {
    let empty = Mesh::new();
    let img = render(&[item(&empty, [9, 9, 9])], &opts(View::Top, 12));
    assert_eq!(count_non_bg(&img, WHITE), 0);
    assert_eq!(img.pixels.len(), 12 * 12 * 3);
}

#[test]
fn default_options_match_contract() {
    let d = RenderOptions::default();
    assert_eq!(d.view, View::Iso);
    assert_eq!(d.width, 800);
    assert_eq!(d.height, 600);
    assert_eq!(d.focus, None);
    assert_eq!(d.margin, 0.1);
    assert_eq!(d.background, [255, 255, 255]);
    assert!(d.edges);
    assert!(!d.dim_others);
    assert_eq!(HIGHLIGHT, [230, 40, 40]);
}

#[test]
fn zero_size_image() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(
        &[item(&m, [1, 1, 1])],
        &RenderOptions {
            width: 0,
            height: 5,
            ..RenderOptions::default()
        },
    );
    assert_eq!((img.width, img.height), (0, 5));
    assert!(img.pixels.is_empty());
    let img = render(
        &[item(&m, [1, 1, 1])],
        &RenderOptions {
            width: 5,
            height: 0,
            ..RenderOptions::default()
        },
    );
    assert!(img.pixels.is_empty());
}

#[test]
fn box_from_top_fills_centred_region_with_top_shade() {
    // Region [0,1]^3, margin 0.1: s = 1, fit = 1.2, k = min(12/1.2, 12/1.2) = 10.
    // Screen x = (pu - 0.5) * 10 + 6, so the box spans [1, 11] on both axes.
    // Pixel centres 1.5 .. 10.5 are inside: a 10 x 10 block at px 1..=10.
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(&[item(&m, [200, 100, 50])], &opts(View::Top, 12));
    // Top face: 200 * 0.844295 = 168.86 -> 169, 100 -> 84.43 -> 84, 50 -> 42.21 -> 42.
    let top = [169, 84, 42];
    assert_eq!(img.get(5, 5), top);
    assert_eq!(img.get(1, 1), top);
    assert_eq!(img.get(10, 10), top);
    assert_eq!(img.get(0, 5), WHITE);
    assert_eq!(img.get(11, 5), WHITE);
    assert_eq!(img.get(5, 0), WHITE);
    assert_eq!(img.get(5, 11), WHITE);
    assert_eq!(count_non_bg(&img, WHITE), 100);
}

#[test]
fn margin_zero_and_quarter() {
    let m = boxm([0.0; 3], [1.0; 3]);
    // Margin 0: k = 12, box covers all 12 pixels.
    let o = RenderOptions {
        margin: 0.0,
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 144);
    // Margin 0.25: fit = 1.5, k = 8, box spans [2, 10] (centres 2.5 .. 9.5 inside).
    let o = RenderOptions {
        margin: 0.25,
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 64);
    assert_eq!(img.get(2, 2), [169, 84, 42]);
    assert_eq!(img.get(9, 9), [169, 84, 42]);
    assert_eq!(img.get(1, 5), WHITE);
    assert_eq!(img.get(10, 5), WHITE);
}

#[test]
fn focus_zooms_out_to_given_region() {
    // Focus [0,2]^3, margin 0.1: s = 2, fit = 2.4, k = 5, centre (1,1).
    // Screen x = (pu - 1) * 5 + 6 gives the box x in [1, 6].
    // Screen y = 6 - (pv - 1) * 5 gives the box y in [6, 11] (box is in the lower-right).
    // Pixel centres 1.5 .. 5.5 across and 6.5 .. 10.5 down: 5 x 5 = 25 pixels.
    let m = boxm([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0; 3],
            max: [2.0; 3],
        }),
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 25);
    assert_eq!(img.get(1, 6), [169, 84, 42]);
    assert_eq!(img.get(5, 10), [169, 84, 42]);
    assert_eq!(img.get(1, 1), WHITE);
    assert_eq!(img.get(6, 6), WHITE);
    assert_eq!(img.get(0, 0), WHITE);
}

#[test]
fn focus_zooms_in_on_part_of_scene() {
    // Two boxes, but focus on the first only: s = 1, k = 10 with 12 px.
    // Focus [0,1]^3 frames the first box exactly as the default does.
    let a = boxm([0.0; 3], [1.0; 3]);
    let b = boxm([5.0, 0.0, 0.0], [6.0, 1.0, 1.0]);
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        }),
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&a, [200, 100, 50]), item(&b, [0, 0, 255])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 100);
    assert_eq!(img.get(5, 5), [169, 84, 42]);
}

#[test]
fn empty_focus_gives_background() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        focus: Some(Aabb::empty()),
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 0);
}

#[test]
fn nearer_box_occludes_farther_regardless_of_order() {
    // Front view looks along +y, so smaller y is nearer.
    // A: y in [0,1] (near). B: y in [2,3] (far). Same x, z footprint.
    // Front region: x [0,1], z [0,1]; k = 10 with 12 px; x = (x-0.5)*10+6.
    // Pixel (5,5) centre (5.5,5.5) is inside both. A's -y face is nearest.
    // -y face colour: [200,120,40] * 0.679530 = [135.9, 81.5, 27.2] -> [136, 82, 27].
    // B's -y face colour: [40,120,200] -> [27, 82, 136].
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    let ca = [200, 120, 40];
    let cb = [40, 120, 200];
    let forward = render(&[item(&a, ca), item(&b, cb)], &opts(View::Front, 12));
    assert_eq!(forward.get(5, 5), [136, 82, 27]);
    let reversed = render(&[item(&b, cb), item(&a, ca)], &opts(View::Front, 12));
    assert_eq!(reversed.get(5, 5), [136, 82, 27]);
    assert_eq!(forward, reversed);
}

#[test]
fn view_conventions_top_and_front_x_is_right() {
    // Box at +x in Top and Front appears on the right.
    let a = boxm([0.0; 3], [1.0; 3]);
    let b = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let ca = [200, 100, 50];
    let cb = [40, 120, 200];
    // Top region x [0,3], y [0,1]: k = 10, cu = 1.5, cv = 0.5 in a 36 px image.
    // Box A spans x [3, 13], box B spans x [23, 33], y in [13, 23].
    let top = render(&[item(&a, ca), item(&b, cb)], &opts(View::Top, 36));
    assert_eq!(top.get(8, 18), [169, 84, 42]);
    assert_eq!(top.get(28, 18), [34, 101, 169]);
    assert_eq!(top.get(18, 18), WHITE);
    // Front region x [0,3], z [0,1]: x spans the same screen columns.
    let front = render(&[item(&a, ca), item(&b, cb)], &opts(View::Front, 36));
    // A's -y face with [200,100,50]: 200 -> 135.9 -> 136, 100 -> 67.95 -> 68, 50 -> 33.98 -> 34.
    assert_eq!(front.get(8, 18), [136, 68, 34]);
    assert_eq!(front.get(28, 18), [27, 82, 136]);
}

#[test]
fn view_conventions_higher_z_is_higher_in_front() {
    // Front: screen up = +z. C at z [2,3] (x [0,1], y [0,1]), D at z [0,1].
    // Region x [0,1], z [0,3]: k = 10, cv = 1.5, y = 18 - (z - 1.5) * 10.
    // C spans y [3, 13]; D spans y [23, 33]. Both span x [13, 23].
    let c = boxm([0.0, 0.0, 2.0], [1.0, 1.0, 3.0]);
    let d = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let img = render(
        &[item(&c, [200, 100, 50]), item(&d, [40, 120, 200])],
        &opts(View::Front, 36),
    );
    // C's -y face is the front (nearest) face: colour [136, 82, 27] for [200,120,40],
    // here [200,100,50] * 0.679530 = [135.9, 67.95, 33.98] -> [136, 68, 34].
    assert_eq!(img.get(18, 8), [136, 68, 34]);
    assert_eq!(img.get(18, 28), [27, 82, 136]);
    assert_eq!(img.get(18, 18), WHITE);
}

#[test]
fn view_conventions_plus_y_higher_in_top_and_right_in_right() {
    // F at y [2,3] (colour [200,100,50]) and G at y [0,1] (colour [40,120,200]),
    // both x [0,1], z [0,1]. Region x [0,1], y [0,3], z [0,1]; 36 px image, k = 10.
    // Top: cu = 0.5, cv = 1.5, so y_screen = 18 - (y - 1.5) * 10.
    //   F spans y_screen [3, 13] (higher), G spans [23, 33]. Both span x [13, 23].
    // Right: cu = 1.5, so x_screen = (y - 1.5) * 10 + 18.
    //   F spans x_screen [23, 33] (right), G spans [3, 13].
    let f = boxm([0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    let g = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let cf = [200, 100, 50];
    let cg = [40, 120, 200];
    let top = render(&[item(&f, cf), item(&g, cg)], &opts(View::Top, 36));
    assert_eq!(top.get(18, 8), [169, 84, 42]); // F top face
    assert_eq!(top.get(18, 28), [34, 101, 169]); // G top face
    assert_eq!(top.get(18, 18), WHITE);
    // Right view sees the +x face (normal +x): 200 * 0.613657 = 122.7 -> 123,
    // 100 -> 61.37 -> 61, 50 -> 30.68 -> 31. For G: 40 -> 24.5 -> 25,
    // 120 -> 73.6 -> 74, 200 -> 122.7 -> 123.
    let right = render(&[item(&f, cf), item(&g, cg)], &opts(View::Right, 36));
    assert_eq!(right.get(28, 18), [123, 61, 31]);
    assert_eq!(right.get(8, 18), [25, 74, 123]);
    assert_eq!(right.get(18, 18), WHITE);
}

#[test]
fn right_view_looks_along_minus_x() {
    // Right view: d = (-1,0,0), so the viewer sits at +x and the box at x [2,3]
    // is nearest. Both boxes project to the same place (region y [0,1], z [0,1],
    // k = 10, centre pixel (5,5)). B's +x face (normal +x, at x = 3) is drawn:
    // 200 * 0.613657 = 122.7 -> 123, 100 -> 61.37 -> 61, 50 -> 30.68 -> 31.
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let img = render(
        &[item(&a, [200, 100, 50]), item(&b, [200, 100, 50])],
        &opts(View::Right, 12),
    );
    assert_eq!(img.get(5, 5), [123, 61, 31]);
}

#[test]
fn highlight_colour_is_used_and_shaded() {
    // HIGHLIGHT [230,40,40] * 0.844295 = [194.2, 33.8, 33.8] -> [194, 34, 34].
    let m = boxm([0.0; 3], [1.0; 3]);
    let it = RenderItem {
        mesh: &m,
        color: [0, 0, 255],
        highlight: true,
    };
    let img = render(&[it], &opts(View::Top, 12));
    assert_eq!(img.get(5, 5), [194, 34, 34]);
}

#[test]
fn dim_others_blends_non_highlighted_toward_background() {
    // Top shade [169, 84, 42]. Blend 0.3 * s + 0.7 * 255:
    //   169 -> 229.2 -> 229, 84 -> 203.7 -> 204, 42 -> 191.1 -> 191.
    let m = boxm([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(img.get(5, 5), [229, 204, 191]);

    // Black background: 0.3 * 169 = 50.7 -> 51, 0.3 * 84 = 25.2 -> 25, 0.3 * 42 = 12.6 -> 13.
    let o = RenderOptions {
        dim_others: true,
        background: [0, 0, 0],
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(img.get(5, 5), [51, 25, 13]);
}

#[test]
fn dim_others_leaves_highlighted_items_alone() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let it = RenderItem {
        mesh: &m,
        color: [0, 0, 255],
        highlight: true,
    };
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top, 12)
    };
    let img = render(&[it], &o);
    assert_eq!(img.get(5, 5), [194, 34, 34]);
}

#[test]
fn dim_others_off_keeps_full_colour() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(&[item(&m, [200, 100, 50])], &opts(View::Top, 12));
    assert_eq!(img.get(5, 5), [169, 84, 42]);
}

#[test]
fn edges_draw_half_shade_on_crease_only() {
    // Top face edge pixels: the crease between top and side faces at screen x = 1.
    // The owner is the top face (lower triangle index), with fill [169,84,42].
    // Half-shade: 169 * 0.5 = 84.5 -> 85, 84 -> 42, 42 -> 21: [85, 42, 21].
    // Pixel (1,5) has centre 0.5 from the crease line, and its depth equals the
    // top face, so it is drawn. Interior pixel (5,5) is not on a crease.
    let m = boxm([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        edges: true,
        ..opts(View::Top, 12)
    };
    let img = render(&[item(&m, [200, 100, 50])], &o);
    assert_eq!(img.get(1, 5), [85, 42, 21]);
    assert_eq!(img.get(5, 5), [169, 84, 42]);
    // The right crease at screen x = 11 (pixel centre 11.5 is 0.5 away) is drawn,
    // owned by the top face. Outside it, the left silhouette at x = 0 is drawn too.
    assert_eq!(img.get(11, 5), [85, 42, 21]);
    assert_eq!(img.get(0, 5), [85, 42, 21]);
    assert_eq!(img.get(9, 5), [169, 84, 42]);
    assert_eq!(img.get(10, 5), [85, 42, 21]);
}

#[test]
fn edges_off_gives_exact_fill_colours() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(&[item(&m, [200, 100, 50])], &opts(View::Top, 12));
    for y in 0..12 {
        for x in 0..12 {
            let c = img.get(x, y);
            assert!(c == WHITE || c == [169, 84, 42], "pixel ({x},{y}) = {c:?}");
        }
    }
}

#[test]
fn hidden_back_edges_are_depth_tested() {
    // A (near, y [0,1]) and B (far, y [2,3]) share the Front footprint.
    // B's crease edges at screen x = 1 have depth 2; the pixel (1,5) has depth 0
    // from A's front face, so B's edges are rejected. A's edge (depth 0) is drawn
    // with half of A's -y face colour: [136,82,27] -> [68, 41, 14] (27 * 0.5 = 13.5 -> 14).
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    let o = RenderOptions {
        edges: true,
        ..opts(View::Front, 12)
    };
    let img = render(&[item(&b, [40, 120, 200]), item(&a, [200, 120, 40])], &o);
    assert_eq!(img.get(1, 5), [68, 41, 14]);
    assert_eq!(img.get(5, 5), [136, 82, 27]);
}

#[test]
fn degenerate_and_malformed_triangles_are_skipped() {
    // Zero-area triangle, out-of-range index, and a NaN vertex: nothing drawn,
    // no panic. The mesh has positions so it still contributes to the region.
    let mesh = Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [f64::NAN, 0.0, 0.0],
        ],
        triangles: vec![[0, 1, 2], [0, 1, 99], [0, 3, 4]],
    };
    let img = render(&[item(&mesh, [10, 20, 30])], &opts(View::Top, 16));
    assert_eq!(count_non_bg(&img, WHITE), 0);
}

#[test]
fn malformed_region_gives_background() {
    let mesh = Mesh {
        positions: vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        triangles: vec![[0, 1, 2]],
    };
    let img = render(&[item(&mesh, [10, 20, 30])], &opts(View::Front, 8));
    assert_eq!(count_non_bg(&img, WHITE), 0);
}

#[test]
fn point_sized_region_is_background() {
    // A zero-size focus with zero margin cannot be fitted: background only.
    let m = boxm([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.5; 3],
            max: [0.5; 3],
        }),
        margin: 0.0,
        ..opts(View::Top, 8)
    };
    let img = render(&[item(&m, [10, 20, 30])], &o);
    assert_eq!(count_non_bg(&img, WHITE), 0);
}

#[test]
fn render_is_deterministic() {
    let a = boxm([0.0; 3], [1.0; 3]);
    let b = boxm([0.5, 0.5, 0.5], [2.0, 3.0, 1.5]);
    let o = RenderOptions {
        view: View::Iso,
        width: 96,
        height: 72,
        edges: true,
        dim_others: true,
        ..RenderOptions::default()
    };
    let items = [item(&a, [200, 100, 50]), item(&b, [10, 200, 90])];
    let first = render(&items, &o);
    for _ in 0..3 {
        assert_eq!(render(&items, &o), first);
    }
}

#[test]
fn iso_view_covers_a_box_and_keeps_corners_white() {
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(
        &[item(&m, [200, 100, 50])],
        &RenderOptions {
            width: 64,
            height: 48,
            edges: false,
            ..RenderOptions::default()
        },
    );
    assert!(count_non_bg(&img, WHITE) > 200);
    assert_eq!(img.get(0, 0), WHITE);
    assert_eq!(img.get(63, 47), WHITE);
    assert_eq!(img.get(63, 0), WHITE);
}

#[test]
fn shading_stays_within_bounds_iso() {
    // The contract gives shading factor in [0.35, 1.0]. Check the bounds on
    // a side face of a box seen from Iso: every covered pixel is between
    // 0.35 * channel and channel.
    let m = boxm([0.0; 3], [1.0; 3]);
    let img = render(
        &[item(&m, [200, 100, 50])],
        &RenderOptions {
            width: 64,
            height: 48,
            edges: false,
            ..RenderOptions::default()
        },
    );
    for y in 0..48 {
        for x in 0..64 {
            let c = img.get(x, y);
            if c == WHITE {
                continue;
            }
            assert!(c[0] as f64 <= 200.0 * 1.0 + 0.5 && c[0] as f64 >= 200.0 * 0.35 - 0.5);
            assert!(c[1] as f64 <= 100.0 + 0.5 && c[1] as f64 >= 100.0 * 0.35 - 0.5);
            assert!(c[2] as f64 <= 50.0 + 0.5 && c[2] as f64 >= 50.0 * 0.35 - 0.5);
        }
    }
}
