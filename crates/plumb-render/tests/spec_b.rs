//! Independent black-box acceptance suite for plumb-render (tester B).
//!
//! Every expected value follows from docs/ARCHITECTURE.md, section "plumb-render".
//! Pixel colours use edges: false unless the test is about edges.
//! Sampled pixels are at least 2 px away from any projected edge.

use plumb_render::{
    color_for_type, render, Aabb, Image, Mesh, RenderItem, RenderOptions, Vec3, View, HIGHLIGHT,
};
use std::collections::BTreeSet;

const BLACK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];
/// Pure colours: every channel but one is zero, so classification is exact.
const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 220];
/// Mixed colour used for shading checks.
const MID: [u8; 3] = [200, 120, 60];

// ---------------------------------------------------------------- helpers

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// factor = 0.35 + 0.65 * |dot(n, L)| with L = normalize([0.4, -0.5, 0.75]).
fn shade(c: [u8; 3], n: Vec3) -> [u8; 3] {
    let l = unit([0.4, -0.5, 0.75]);
    let f = 0.35 + 0.65 * dot(unit(n), l).abs();
    std::array::from_fn(|i| ((c[i] as f64) * f).round().clamp(0.0, 255.0) as u8)
}

fn boxed(lo: Vec3, hi: Vec3) -> Mesh {
    Mesh::box_mesh(&Aabb { min: lo, max: hi })
}

fn opts(view: View, w: u32, h: u32, bg: [u8; 3]) -> RenderOptions {
    RenderOptions {
        view,
        width: w,
        height: h,
        edges: false,
        background: bg,
        ..RenderOptions::default()
    }
}

fn item(mesh: &Mesh, color: [u8; 3]) -> RenderItem<'_> {
    RenderItem {
        mesh,
        color,
        highlight: false,
    }
}

fn is_red(p: [u8; 3]) -> bool {
    p[0] > 0
}

fn is_blue(p: [u8; 3]) -> bool {
    p[2] > 0
}

fn count(img: &Image, pred: fn([u8; 3]) -> bool) -> usize {
    let mut n = 0;
    for y in 0..img.height {
        for x in 0..img.width {
            if pred(img.get(x, y)) {
                n += 1;
            }
        }
    }
    n
}

/// Mean pixel-centre position of pixels matching `pred`.
fn centroid(img: &Image, pred: fn([u8; 3]) -> bool) -> (f64, f64) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
    for y in 0..img.height {
        for x in 0..img.width {
            if pred(img.get(x, y)) {
                sx += x as f64 + 0.5;
                sy += y as f64 + 0.5;
                n += 1;
            }
        }
    }
    assert!(n > 0, "no pixels matched the predicate");
    (sx / n as f64, sy / n as f64)
}

fn colours(img: &Image) -> BTreeSet<[u8; 3]> {
    (0..img.height)
        .flat_map(|y| (0..img.width).map(move |x| img.get(x, y)))
        .collect()
}

/// Two boxes: A = unit cube at the origin (red), B = given box (blue).
fn two_box_centroids(view: View, b_lo: Vec3, b_hi: Vec3) -> ((f64, f64), (f64, f64)) {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed(b_lo, b_hi);
    let items = [item(&a, RED), item(&b, BLUE)];
    let img = render(&items, &opts(view, 240, 240, BLACK));
    (centroid(&img, is_red), centroid(&img, is_blue))
}

/// Camera oracle, written from the contract's camera table and formulas.
fn basis(view: View) -> (Vec3, Vec3) {
    // (screen right r, screen up u)
    match view {
        View::Top => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        View::Front => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        View::Right => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        View::Iso => (unit([1.0, 1.0, 0.0]), unit([-1.0, 1.0, 2.0])),
    }
}

/// Screen position (x, y) of world point `p` when framing `region`.
fn project(view: View, region: &Aabb, w: u32, h: u32, margin: f64, p: Vec3) -> (f64, f64) {
    let (r, u) = basis(view);
    let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..8u32 {
        let c = [
            if i & 1 == 0 {
                region.min[0]
            } else {
                region.max[0]
            },
            if i & 2 == 0 {
                region.min[1]
            } else {
                region.max[1]
            },
            if i & 4 == 0 {
                region.min[2]
            } else {
                region.max[2]
            },
        ];
        let (pu, pv) = (dot(c, r), dot(c, u));
        min_u = min_u.min(pu);
        max_u = max_u.max(pu);
        min_v = min_v.min(pv);
        max_v = max_v.max(pv);
    }
    let wd = max_u - min_u;
    let ht = max_v - min_v;
    let s = wd.max(ht).max(1e-9);
    let m = margin * s;
    let k = (w as f64 / (wd + 2.0 * m)).min(h as f64 / (ht + 2.0 * m));
    let (cu, cv) = ((min_u + max_u) / 2.0, (min_v + max_v) / 2.0);
    let (pu, pv) = (dot(p, r), dot(p, u));
    (
        (pu - cu) * k + w as f64 / 2.0,
        h as f64 / 2.0 - (pv - cv) * k,
    )
}

/// Renders one MID box at 300x300 and checks the pixel under each listed
/// face centre has that face's shade. `faces` holds (normal, centre) pairs.
fn check_faces(view: View, bx: Aabb, faces: &[(Vec3, Vec3)]) {
    let m = Mesh::box_mesh(&bx);
    let items = [item(&m, MID)];
    let img = render(&items, &opts(view, 300, 300, BLACK));
    for &(n, c) in faces {
        let (x, y) = project(view, &bx, 300, 300, 0.1, c);
        assert_eq!(
            img.get(x.floor() as u32, y.floor() as u32),
            shade(MID, n),
            "face with normal {:?} centred at {:?}",
            n,
            c
        );
    }
}

fn decode_png(bytes: &[u8]) -> (u32, u32, png::ColorType, png::BitDepth, Vec<u8>) {
    let mut reader = png::Decoder::new(bytes)
        .read_info()
        .expect("valid PNG header");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("valid PNG frame");
    buf.truncate(info.buffer_size());
    (
        info.width,
        info.height,
        info.color_type,
        info.bit_depth,
        buf,
    )
}

/// Blend used by dim_others: round(0.3 * shaded + 0.7 * background).
fn dim(shaded: [u8; 3], bg: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| {
        (0.3 * shaded[i] as f64 + 0.7 * bg[i] as f64)
            .round()
            .clamp(0.0, 255.0) as u8
    })
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Fallback colour for a non-canonical name, from the contract's formula.
fn fallback(name: &str) -> [u8; 3] {
    let h = fnv1a64(name.as_bytes());
    [
        (80 + h % 121) as u8,
        (80 + (h >> 8) % 121) as u8,
        (80 + (h >> 16) % 121) as u8,
    ]
}

// ---------------------------------------------------------------- Image

#[test]
fn image_new_sets_dimensions_and_buffer_length() {
    let img = Image::new(3, 2, [1, 2, 3]);
    assert_eq!(img.width, 3);
    assert_eq!(img.height, 2);
    assert_eq!(img.pixels.len(), 3 * 2 * 3);
}

#[test]
fn image_new_fills_every_pixel_with_background() {
    let img = Image::new(4, 3, [10, 20, 30]);
    for y in 0..3 {
        for x in 0..4 {
            assert_eq!(img.get(x, y), [10, 20, 30]);
        }
    }
    assert!(img.pixels.chunks(3).all(|p| p == [10, 20, 30]));
}

#[test]
fn image_put_changes_only_the_target_pixel() {
    let mut img = Image::new(3, 3, [0, 0, 0]);
    img.put(1, 1, [9, 8, 7]);
    assert_eq!(img.get(1, 1), [9, 8, 7]);
    for y in 0..3 {
        for x in 0..3 {
            if (x, y) != (1, 1) {
                assert_eq!(img.get(x, y), [0, 0, 0], "pixel ({x},{y}) changed");
            }
        }
    }
}

#[test]
fn image_get_reads_back_put_colour() {
    let mut img = Image::new(5, 4, [255, 255, 255]);
    img.put(4, 3, [1, 150, 200]);
    assert_eq!(img.get(4, 3), [1, 150, 200]);
}

#[test]
fn image_pixel_layout_is_row_major_top_row_first() {
    // index of (x, y) is (y * width + x) * 3
    let mut img = Image::new(4, 3, [0, 0, 0]);
    img.put(2, 1, [5, 6, 7]);
    let i = (4 + 2) * 3;
    assert_eq!(&img.pixels[i..i + 3], &[5, 6, 7]);
}

#[test]
fn image_put_top_left_writes_first_three_bytes() {
    let mut img = Image::new(2, 2, [0, 0, 0]);
    img.put(0, 0, [11, 22, 33]);
    assert_eq!(&img.pixels[0..3], &[11, 22, 33]);
}

#[test]
fn image_put_bottom_right_writes_last_three_bytes() {
    let mut img = Image::new(2, 2, [0, 0, 0]);
    img.put(1, 1, [44, 55, 66]);
    let n = img.pixels.len();
    assert_eq!(&img.pixels[n - 3..], &[44, 55, 66]);
}

#[test]
fn image_to_png_starts_with_png_signature() {
    let png_bytes = Image::new(2, 2, [0, 0, 0]).to_png();
    assert_eq!(
        &png_bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
}

#[test]
fn image_to_png_decodes_as_8bit_rgb() {
    let bytes = Image::new(2, 2, [0, 0, 0]).to_png();
    let (_, _, ct, bd, _) = decode_png(&bytes);
    assert_eq!(ct, png::ColorType::Rgb);
    assert_eq!(bd, png::BitDepth::Eight);
}

#[test]
fn image_to_png_decoded_dimensions_match_image() {
    let bytes = Image::new(5, 3, [0, 0, 0]).to_png();
    let (w, h, _, _, _) = decode_png(&bytes);
    assert_eq!((w, h), (5, 3));
}

#[test]
fn image_to_png_round_trips_patterned_pixels() {
    let mut img = Image::new(7, 5, [0, 0, 0]);
    for y in 0..5u32 {
        for x in 0..7u32 {
            img.put(
                x,
                y,
                [
                    (x * 37 % 256) as u8,
                    (y * 71 % 256) as u8,
                    ((x + y) * 13 % 256) as u8,
                ],
            );
        }
    }
    let (_, _, _, _, px) = decode_png(&img.to_png());
    assert_eq!(px, img.pixels);
}

#[test]
fn image_to_png_round_trips_wide_image() {
    let mut img = Image::new(11, 2, [3, 4, 5]);
    img.put(10, 1, [250, 1, 128]);
    let (w, h, _, _, px) = decode_png(&img.to_png());
    assert_eq!((w, h), (11, 2));
    assert_eq!(px, img.pixels);
}

#[test]
fn image_to_png_round_trips_tall_image() {
    let mut img = Image::new(2, 9, [200, 200, 200]);
    img.put(0, 8, [0, 0, 1]);
    let (w, h, _, _, px) = decode_png(&img.to_png());
    assert_eq!((w, h), (2, 9));
    assert_eq!(px, img.pixels);
}

#[test]
fn image_to_png_one_pixel_round_trip() {
    let img = Image::new(1, 1, [9, 99, 199]);
    let (w, h, _, _, px) = decode_png(&img.to_png());
    assert_eq!((w, h), (1, 1));
    assert_eq!(px, vec![9, 99, 199]);
}

#[test]
fn image_to_png_is_deterministic() {
    let img = Image::new(6, 4, [12, 34, 56]);
    assert_eq!(img.to_png(), img.to_png());
}

// ---------------------------------------------------------------- render: defaults and empties

#[test]
fn render_default_options_match_contract() {
    let o = RenderOptions::default();
    assert_eq!(o.view, View::Iso);
    assert_eq!(o.width, 800);
    assert_eq!(o.height, 600);
    assert!(o.focus.is_none());
    assert_eq!(o.margin, 0.1);
    assert_eq!(o.background, [255, 255, 255]);
    assert!(o.edges);
    assert!(!o.dim_others);
}

#[test]
fn render_no_items_returns_background_of_requested_size() {
    let img = render(&[], &opts(View::Top, 37, 23, [1, 2, 3]));
    assert_eq!((img.width, img.height), (37, 23));
    assert_eq!(img.pixels.len(), 37 * 23 * 3);
    assert!(img.pixels.chunks(3).all(|p| p == [1, 2, 3]));
}

#[test]
fn render_no_items_default_options_is_800_by_600_white() {
    let img = render(&[], &RenderOptions::default());
    assert_eq!((img.width, img.height), (800, 600));
    assert!(img.pixels.chunks(3).all(|p| p == WHITE));
}

#[test]
fn render_no_items_is_background_for_every_view() {
    for view in [View::Top, View::Front, View::Right, View::Iso] {
        let img = render(&[], &opts(view, 16, 16, [9, 8, 7]));
        assert!(img.pixels.chunks(3).all(|p| p == [9, 8, 7]), "{view:?}");
    }
}

#[test]
fn render_empty_mesh_item_is_background_only() {
    let m = Mesh::new();
    let items = [item(&m, RED)];
    let img = render(&items, &opts(View::Top, 20, 20, BLACK));
    assert!(img.pixels.iter().all(|&v| v == 0));
}

#[test]
fn render_item_without_triangles_does_not_extend_region() {
    // A mesh with positions but no triangles is empty: it must not widen the framing.
    let a = boxed([0.0; 3], [1.0; 3]);
    let stray = Mesh {
        positions: vec![[50.0, 50.0, 50.0], [-50.0, -50.0, -50.0]],
        triangles: vec![],
    };
    let o = opts(View::Top, 120, 120, BLACK);
    let alone = render(&[item(&a, RED)], &o);
    let with_stray = render(&[item(&a, RED), item(&stray, BLUE)], &o);
    assert_eq!(alone, with_stray);
}

#[test]
fn render_empty_focus_box_returns_background() {
    // An empty focus region is an empty R, so the output is background only.
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        focus: Some(Aabb::empty()),
        ..opts(View::Top, 30, 30, BLACK)
    };
    let img = render(&[item(&a, RED)], &o);
    assert!(img.pixels.iter().all(|&v| v == 0));
}

#[test]
fn render_is_deterministic_for_same_input() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let items = [item(&a, RED), item(&b, BLUE)];
    let o = opts(View::Iso, 150, 110, BLACK);
    assert_eq!(render(&items, &o), render(&items, &o));
}

#[test]
fn render_output_length_matches_non_square_dimensions() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Front, 13, 7, BLACK));
    assert_eq!((img.width, img.height), (13, 7));
    assert_eq!(img.pixels.len(), 13 * 7 * 3);
}

#[test]
fn render_one_by_one_image_covers_object_centre() {
    // Box centre maps to the image centre (0.5, 0.5); the box covers it.
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 1, 1, BLACK));
    assert_eq!(img.get(0, 0), shade(MID, [0.0, 0.0, 1.0]));
}

#[test]
fn render_odd_size_centre_pixel_is_object_centre() {
    // 5x5: the centre pixel (2,2) has centre (2.5, 2.5), the image centre.
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 5, 5, BLACK));
    assert_eq!(img.get(2, 2), shade(MID, [0.0, 0.0, 1.0]));
}

// ---------------------------------------------------------------- Top view framing

#[test]
fn top_view_cube_fills_centred_square_with_margin() {
    // Unit cube, 120x120, margin 0.1: k = 120 / 1.2 = 100, so the cube
    // spans x and y in [10, 110].
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 120, 120, BLACK));
    let top = shade(MID, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(60, 60), top);
    assert_eq!(img.get(12, 60), top);
    assert_eq!(img.get(107, 60), top);
    assert_eq!(img.get(60, 12), top);
    assert_eq!(img.get(60, 107), top);
    assert_eq!(img.get(7, 60), BLACK);
    assert_eq!(img.get(112, 60), BLACK);
    assert_eq!(img.get(60, 7), BLACK);
    assert_eq!(img.get(60, 112), BLACK);
}

#[test]
fn top_view_non_square_image_uses_uniform_scale() {
    // 200x100: k = min(200/1.2, 100/1.2) = 83.33; the square spans
    // x in [58.33, 141.67] and y in [8.33, 91.67].
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 200, 100, BLACK));
    let top = shade(MID, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(100, 50), top);
    assert_eq!(img.get(62, 50), top);
    assert_eq!(img.get(138, 50), top);
    assert_eq!(img.get(100, 12), top);
    assert_eq!(img.get(100, 88), top);
    assert_eq!(img.get(55, 50), BLACK);
    assert_eq!(img.get(145, 50), BLACK);
    assert_eq!(img.get(100, 5), BLACK);
    assert_eq!(img.get(100, 95), BLACK);
}

#[test]
fn top_view_two_boxes_exact_screen_placement() {
    // A = [0,1]^3 at origin, B = [2,3]x[0,1]x[0,1]. Region [0,3]x[0,1]x[0,1],
    // w=3, h=1, s=3, margin 0.3: k = min(360/3.6, 360/1.6) = 100, centre (1.5, 0.5).
    // A maps to x in [30,130], y in [130,230]; B maps to x in [230,330].
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let img = render(
        &[item(&a, RED), item(&b, BLUE)],
        &opts(View::Top, 360, 360, BLACK),
    );
    let top_red = shade(RED, [0.0, 0.0, 1.0]);
    let top_blue = shade(BLUE, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(32, 180), top_red);
    assert_eq!(img.get(80, 180), top_red);
    assert_eq!(img.get(280, 180), top_blue);
    assert_eq!(img.get(325, 180), top_blue);
    assert_eq!(img.get(180, 180), BLACK, "gap between the boxes");
    assert_eq!(img.get(25, 180), BLACK);
    assert_eq!(img.get(135, 180), BLACK);
    assert_eq!(img.get(335, 180), BLACK);
    assert_eq!(img.get(80, 125), BLACK);
    assert_eq!(img.get(80, 235), BLACK);
}

#[test]
fn top_view_only_top_face_colour_appears_without_edges() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 120, 120, BLACK));
    let got = colours(&img);
    let expected: BTreeSet<[u8; 3]> = [BLACK, shade(MID, [0.0, 0.0, 1.0])].into_iter().collect();
    assert_eq!(got, expected);
}

#[test]
fn margin_zero_fills_frame_interior() {
    // Margin 0: the unit cube spans [0, 100] in both axes, so every interior pixel is covered.
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        margin: 0.0,
        ..opts(View::Top, 100, 100, BLACK)
    };
    let img = render(&[item(&a, MID)], &o);
    let top = shade(MID, [0.0, 0.0, 1.0]);
    for y in 2..98 {
        for x in 2..98 {
            assert_eq!(img.get(x, y), top, "pixel ({x},{y})");
        }
    }
}

#[test]
fn margin_quarter_gives_expected_box_extent() {
    // 150x150, margin 0.25: k = 150 / 1.5 = 100, so the cube spans [25, 125].
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        margin: 0.25,
        ..opts(View::Top, 150, 150, BLACK)
    };
    let img = render(&[item(&a, MID)], &o);
    let top = shade(MID, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(28, 75), top);
    assert_eq!(img.get(122, 75), top);
    assert_eq!(img.get(22, 75), BLACK);
    assert_eq!(img.get(128, 75), BLACK);
}

#[test]
fn larger_margin_covers_fewer_pixels() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let covered = |margin: f64| {
        let o = RenderOptions {
            margin,
            ..opts(View::Top, 100, 100, BLACK)
        };
        count(&render(&[item(&a, MID)], &o), |p| p != BLACK)
    };
    let tight = covered(0.0);
    let loose = covered(0.2);
    assert!(loose > 0);
    assert!(loose < tight);
    assert_eq!(tight, 100 * 100);
}

#[test]
fn margin_uses_larger_extent_for_both_axes() {
    // Box [0,1]x[0,2]: w=1, h=2, s=max(w,h)=2, margin 0.2 per side.
    // Expanded 1.4 x 2.4, k = min(240/1.4, 240/2.4) = 100.
    // x in [70, 170], y in [20, 220]. Using s = w would give a taller scale and fail.
    let a = boxed([0.0; 3], [1.0, 2.0, 1.0]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 240, 240, BLACK));
    let top = shade(MID, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(120, 120), top);
    assert_eq!(img.get(120, 25), top);
    assert_eq!(img.get(120, 215), top);
    assert_eq!(img.get(75, 120), top);
    assert_eq!(img.get(165, 120), top);
    assert_eq!(img.get(120, 15), BLACK);
    assert_eq!(img.get(120, 225), BLACK);
    assert_eq!(img.get(65, 120), BLACK);
    assert_eq!(img.get(175, 120), BLACK);
}

// ---------------------------------------------------------------- focus

#[test]
fn focus_smaller_than_item_zooms_in() {
    // Item [0,2]^3, focus [0,1]^3, 120x120: k = 100, centre (0.5, 0.5),
    // so the item spans x in [10, 210] and is clipped by the frame.
    let a = boxed([0.0; 3], [2.0; 3]);
    let top = shade(MID, [0.0, 0.0, 1.0]);
    let focused = RenderOptions {
        focus: Some(Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        }),
        ..opts(View::Top, 120, 120, BLACK)
    };
    let zoomed = render(&[item(&a, MID)], &focused);
    assert_eq!(zoomed.get(115, 60), top, "item fills past the old edge");
    assert_eq!(zoomed.get(12, 60), top);
    assert_eq!(zoomed.get(5, 60), BLACK);

    // Without focus, the item frames as [10, 110] only.
    let plain = render(&[item(&a, MID)], &opts(View::Top, 120, 120, BLACK));
    assert_eq!(plain.get(115, 60), BLACK);
    assert_eq!(plain.get(60, 60), top);
}

#[test]
fn focus_larger_than_item_shrinks_item() {
    // Item [0,1]^3, focus [0,4]^3, 120x120: k = 25, centre (2, 2).
    // Item spans x in [10, 35], y in [85, 110].
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0; 3],
            max: [4.0; 3],
        }),
        ..opts(View::Top, 120, 120, BLACK)
    };
    let img = render(&[item(&a, MID)], &o);
    let top = shade(MID, [0.0, 0.0, 1.0]);
    assert_eq!(img.get(22, 97), top);
    assert_eq!(img.get(40, 97), BLACK);
    assert_eq!(img.get(22, 60), BLACK);
}

#[test]
fn focus_none_frames_union_of_items() {
    // Default focus is the union of item AABBs, so passing that union explicitly must give the same image.
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([3.0, 1.0, 0.0], [4.0, 2.0, 2.0]);
    let union = Aabb {
        min: [0.0, 0.0, 0.0],
        max: [4.0, 2.0, 2.0],
    };
    let items = [item(&a, RED), item(&b, BLUE)];
    let implicit = render(&items, &opts(View::Iso, 200, 150, BLACK));
    let explicit = render(
        &items,
        &RenderOptions {
            focus: Some(union),
            ..opts(View::Iso, 200, 150, BLACK)
        },
    );
    assert_eq!(implicit, explicit);
}

// ---------------------------------------------------------------- view conventions (centroids)

#[test]
fn top_plus_x_box_is_right_of_origin_box() {
    let (a, b) = two_box_centroids(View::Top, [2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    assert!(b.0 > a.0 + 10.0, "B x {} vs A x {}", b.0, a.0);
    assert!((b.1 - a.1).abs() < 1e-9);
}

#[test]
fn top_plus_y_box_is_higher_on_screen() {
    let (a, b) = two_box_centroids(View::Top, [0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    assert!(b.1 < a.1 - 10.0, "B row {} vs A row {}", b.1, a.1);
    assert!((b.0 - a.0).abs() < 1e-9);
}

#[test]
fn front_plus_x_box_is_right() {
    let (a, b) = two_box_centroids(View::Front, [2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    assert!(b.0 > a.0 + 10.0);
    assert!((b.1 - a.1).abs() < 1e-9);
}

#[test]
fn front_plus_z_box_is_higher() {
    let (a, b) = two_box_centroids(View::Front, [0.0, 0.0, 2.0], [1.0, 1.0, 3.0]);
    assert!(b.1 < a.1 - 10.0);
    assert!((b.0 - a.0).abs() < 1e-9);
}

#[test]
fn right_plus_y_box_is_right() {
    // Right view: screen right is +y.
    let (a, b) = two_box_centroids(View::Right, [0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    assert!(b.0 > a.0 + 10.0);
    assert!((b.1 - a.1).abs() < 1e-9);
}

#[test]
fn right_plus_z_box_is_higher() {
    let (a, b) = two_box_centroids(View::Right, [0.0, 0.0, 2.0], [1.0, 1.0, 3.0]);
    assert!(b.1 < a.1 - 10.0);
    assert!((b.0 - a.0).abs() < 1e-9);
}

#[test]
fn iso_plus_z_box_is_higher() {
    // Iso up vector is (-1, 1, 2)/sqrt(6); +z has positive up component and zero right component.
    let (a, b) = two_box_centroids(View::Iso, [0.0, 0.0, 3.0], [1.0, 1.0, 4.0]);
    assert!(b.1 < a.1 - 10.0);
    assert!((b.0 - a.0).abs() < 1.0);
}

#[test]
fn iso_plus_x_box_is_right_and_lower() {
    // +x: right component 1/sqrt(2) > 0, up component -1/sqrt(6) < 0.
    let (a, b) = two_box_centroids(View::Iso, [3.0, 0.0, 0.0], [4.0, 1.0, 1.0]);
    assert!(b.0 > a.0 + 10.0);
    assert!(b.1 > a.1 + 10.0);
}

#[test]
fn iso_plus_y_box_is_right_and_higher() {
    // +y: right component 1/sqrt(2) > 0, up component 1/sqrt(6) > 0.
    let (a, b) = two_box_centroids(View::Iso, [0.0, 3.0, 0.0], [1.0, 4.0, 1.0]);
    assert!(b.0 > a.0 + 10.0);
    assert!(b.1 < a.1 - 10.0);
}

// ---------------------------------------------------------------- occlusion and visible faces

#[test]
fn top_nearer_box_above_occludes_lower_box() {
    // Same footprint; B at z in [2,3] is nearer to the top camera and fully hides A.
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.0, 0.0, 2.0], [1.0, 1.0, 3.0]);
    let img = render(
        &[item(&a, RED), item(&b, BLUE)],
        &opts(View::Top, 120, 120, BLACK),
    );
    assert_eq!(img.get(60, 60), shade(BLUE, [0.0, 0.0, 1.0]));
    assert_eq!(count(&img, is_red), 0);
}

#[test]
fn occlusion_is_independent_of_item_order() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.0, 0.0, 2.0], [1.0, 1.0, 3.0]);
    let o = opts(View::Top, 120, 120, BLACK);
    let ab = render(&[item(&a, RED), item(&b, BLUE)], &o);
    let ba = render(&[item(&b, BLUE), item(&a, RED)], &o);
    assert_eq!(ab, ba);
}

#[test]
fn front_nearer_box_at_minus_y_occludes() {
    // Front camera sits at -y, so B at y in [-2,-1] is nearer and fully hides A.
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([0.0, -2.0, 0.0], [1.0, -1.0, 1.0]);
    let img = render(
        &[item(&a, RED), item(&b, BLUE)],
        &opts(View::Front, 120, 120, BLACK),
    );
    assert_eq!(count(&img, is_red), 0);
    assert!(count(&img, is_blue) > 0);
}

#[test]
fn right_nearer_box_at_plus_x_occludes() {
    // Right camera sits at +x, so B at x in [2,3] is nearer and hides A.
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let img = render(
        &[item(&a, RED), item(&b, BLUE)],
        &opts(View::Right, 120, 120, BLACK),
    );
    assert_eq!(count(&img, is_red), 0);
    assert!(count(&img, is_blue) > 0);
}

#[test]
fn front_view_shows_only_face_at_minus_y() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Front, 120, 120, BLACK));
    let expected: BTreeSet<[u8; 3]> = [BLACK, shade(MID, [0.0, -1.0, 0.0])].into_iter().collect();
    assert_eq!(colours(&img), expected);
}

#[test]
fn right_view_shows_only_face_at_plus_x() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Right, 120, 120, BLACK));
    let expected: BTreeSet<[u8; 3]> = [BLACK, shade(MID, [1.0, 0.0, 0.0])].into_iter().collect();
    assert_eq!(colours(&img), expected);
}

#[test]
fn iso_visible_faces_are_top_minus_y_and_plus_x() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Iso, 200, 200, BLACK));
    let expected: BTreeSet<[u8; 3]> = [
        shade(MID, [0.0, 0.0, 1.0]),
        shade(MID, [0.0, -1.0, 0.0]),
        shade(MID, [1.0, 0.0, 0.0]),
    ]
    .into_iter()
    .collect();
    let got: BTreeSet<[u8; 3]> = colours(&img).into_iter().filter(|c| *c != BLACK).collect();
    assert_eq!(got, expected);
}

// ---------------------------------------------------------------- camera oracle on face centres

#[test]
fn view_face_centres_top_match_projection() {
    let bx = Aabb {
        min: [1.0, -1.0, 2.0],
        max: [3.0, 0.5, 5.0],
    };
    check_faces(View::Top, bx, &[([0.0, 0.0, 1.0], [2.0, -0.25, 5.0])]);
}

#[test]
fn view_face_centres_front_match_projection() {
    let bx = Aabb {
        min: [1.0, -1.0, 2.0],
        max: [3.0, 0.5, 5.0],
    };
    check_faces(View::Front, bx, &[([0.0, -1.0, 0.0], [2.0, -1.0, 3.5])]);
}

#[test]
fn view_face_centres_right_match_projection() {
    let bx = Aabb {
        min: [1.0, -1.0, 2.0],
        max: [3.0, 0.5, 5.0],
    };
    check_faces(View::Right, bx, &[([1.0, 0.0, 0.0], [3.0, -0.25, 3.5])]);
}

#[test]
fn view_face_centres_iso_match_projection() {
    let bx = Aabb {
        min: [1.0, -1.0, 2.0],
        max: [3.0, 0.5, 5.0],
    };
    check_faces(
        View::Iso,
        bx,
        &[
            ([0.0, 0.0, 1.0], [2.0, -0.25, 5.0]),
            ([0.0, -1.0, 0.0], [2.0, -1.0, 3.5]),
            ([1.0, 0.0, 0.0], [3.0, -0.25, 3.5]),
        ],
    );
}

// ---------------------------------------------------------------- shading

#[test]
fn shading_top_face_hardcoded_values() {
    // factor = 0.35 + 0.65 * 0.76053 = 0.84434; 200 -> 169, 120 -> 101, 60 -> 51.
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 120, 120, BLACK));
    assert_eq!(img.get(60, 60), [169, 101, 51]);
}

#[test]
fn shading_front_face_hardcoded_values() {
    // |dot((0,-1,0), L)| = 0.50702; factor = 0.67956; 200 -> 136, 120 -> 82, 60 -> 41.
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Front, 120, 120, BLACK));
    assert_eq!(img.get(60, 60), [136, 82, 41]);
}

#[test]
fn shading_right_face_hardcoded_values() {
    // |dot((1,0,0), L)| = 0.40562; factor = 0.61365; 200 -> 123, 120 -> 74, 60 -> 37.
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Right, 120, 120, BLACK));
    assert_eq!(img.get(60, 60), [123, 74, 37]);
}

#[test]
fn shading_is_two_sided_reversed_winding_same_image() {
    // Shading uses |dot|, and there is no back-face culling, so flipped triangles render identically.
    let a = boxed([0.0; 3], [1.0; 3]);
    let mut flipped = boxed([0.0; 3], [1.0; 3]);
    for t in flipped.triangles.iter_mut() {
        t.swap(1, 2);
    }
    let o = opts(View::Iso, 160, 140, BLACK);
    assert_eq!(
        render(&[item(&a, MID)], &o),
        render(&[item(&flipped, MID)], &o)
    );
}

#[test]
fn shading_black_item_colour_stays_black() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, [0, 0, 0])], &opts(View::Top, 120, 120, WHITE));
    assert_eq!(img.get(60, 60), [0, 0, 0]);
}

// ---------------------------------------------------------------- highlight and dim_others

#[test]
fn highlight_item_drawn_in_highlight_colour() {
    // HIGHLIGHT (230,40,40) with top-face factor 0.84434 -> (194, 34, 34).
    let a = boxed([0.0; 3], [1.0; 3]);
    let hl = RenderItem {
        mesh: &a,
        color: BLUE,
        highlight: true,
    };
    let img = render(&[hl], &opts(View::Top, 120, 120, BLACK));
    assert_eq!(img.get(60, 60), shade(HIGHLIGHT, [0.0, 0.0, 1.0]));
    assert_eq!(img.get(60, 60), [194, 34, 34]);
}

#[test]
fn highlight_ignores_item_colour() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = opts(View::Iso, 160, 140, BLACK);
    let render_with = |c: [u8; 3]| {
        render(
            &[RenderItem {
                mesh: &a,
                color: c,
                highlight: true,
            }],
            &o,
        )
    };
    assert_eq!(render_with(RED), render_with(BLUE));
}

#[test]
fn non_highlighted_item_uses_its_own_colour() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, BLUE)], &opts(View::Top, 120, 120, BLACK));
    assert_eq!(img.get(60, 60), [0, 0, 186]);
}

#[test]
fn dim_others_blends_non_highlighted_towards_background() {
    // round(0.3 * shaded + 0.7 * 255) with shaded = (169, 101, 51) -> (229, 209, 194).
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top, 120, 120, WHITE)
    };
    let img = render(&[item(&a, MID)], &o);
    assert_eq!(img.get(60, 60), dim(shade(MID, [0.0, 0.0, 1.0]), WHITE));
    assert_eq!(img.get(60, 60), [229, 209, 194]);
}

#[test]
fn dim_others_off_keeps_full_shade() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let img = render(&[item(&a, MID)], &opts(View::Top, 120, 120, WHITE));
    assert_eq!(img.get(60, 60), [169, 101, 51]);
}

#[test]
fn dim_others_keeps_highlighted_item_unblended() {
    // Layout as in top_view_two_boxes_exact_screen_placement (360x360).
    // A (highlighted) centre pixel (80,180); B (dimmed) centre pixel (280,180).
    let a = boxed([0.0; 3], [1.0; 3]);
    let b = boxed([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let hl = RenderItem {
        mesh: &a,
        color: RED,
        highlight: true,
    };
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top, 360, 360, WHITE)
    };
    let img = render(&[hl, item(&b, MID)], &o);
    assert_eq!(img.get(80, 180), [194, 34, 34]);
    assert_eq!(img.get(280, 180), dim([169, 101, 51], WHITE));
}

#[test]
fn dim_others_does_not_change_background() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top, 120, 120, [12, 34, 56])
    };
    let img = render(&[item(&a, MID)], &o);
    assert_eq!(img.get(5, 5), [12, 34, 56]);
}

// ---------------------------------------------------------------- edges

#[test]
fn edges_true_iso_adds_dark_crease_pixels() {
    let a = boxed([0.0; 3], [1.0; 3]);
    let faces: BTreeSet<[u8; 3]> = [
        shade(MID, [0.0, 0.0, 1.0]),
        shade(MID, [0.0, -1.0, 0.0]),
        shade(MID, [1.0, 0.0, 0.0]),
    ]
    .into_iter()
    .collect();
    let max_ch: [u8; 3] = std::array::from_fn(|i| faces.iter().map(|c| c[i]).max().unwrap());

    let plain = render(&[item(&a, MID)], &opts(View::Iso, 200, 200, BLACK));
    let with_edges = render(
        &[item(&a, MID)],
        &RenderOptions {
            edges: true,
            ..opts(View::Iso, 200, 200, BLACK)
        },
    );
    let extra: Vec<[u8; 3]> = colours(&with_edges)
        .into_iter()
        .filter(|c| *c != BLACK && !faces.contains(c))
        .collect();
    assert!(colours(&plain)
        .iter()
        .all(|c| *c == BLACK || faces.contains(c)));
    assert!(!extra.is_empty(), "crease edges should add pixels");
    for c in extra {
        assert!(
            (0..3).all(|i| c[i] <= max_ch[i]),
            "edge colour {c:?} is not darker"
        );
    }
}

#[test]
fn edges_flat_square_diagonal_is_not_drawn() {
    // Two coplanar triangles share the diagonal; it is not a crease, so pixels along it keep the fill colour.
    let square = Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let o = RenderOptions {
        edges: true,
        ..opts(View::Top, 120, 120, BLACK)
    };
    let img = render(&[item(&square, MID)], &o);
    let fill = shade(MID, [0.0, 0.0, 1.0]);
    // Screen diagonal runs x + y = 120; pixel centres with px+py=119 lie on it.
    for py in 13..=106u32 {
        for px in 13..=106u32 {
            let d = (px + py) as i64 - 119;
            if d.abs() >= 2 {
                assert_eq!(img.get(px, py), fill, "pixel ({px},{py})");
            }
        }
    }
}

#[test]
fn edges_flat_square_outline_drawn_near_outline_only() {
    // Outline edges are used by one triangle, so they are drawn. Every darkened pixel must lie near the outline.
    let square = Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let o = RenderOptions {
        edges: true,
        ..opts(View::Top, 120, 120, BLACK)
    };
    let img = render(&[item(&square, MID)], &o);
    let fill = shade(MID, [0.0, 0.0, 1.0]);
    let mut darkened = 0usize;
    for py in 0..120u32 {
        for px in 0..120u32 {
            let c = img.get(px, py);
            if c == BLACK || c == fill {
                continue;
            }
            darkened += 1;
            let (cx, cy) = (px as f64 + 0.5, py as f64 + 0.5);
            let d = [
                (cx - 10.0).abs(),
                (cx - 110.0).abs(),
                (cy - 10.0).abs(),
                (cy - 110.0).abs(),
            ]
            .into_iter()
            .fold(f64::INFINITY, f64::min);
            assert!(
                d <= 2.0,
                "edge pixel ({px},{py}) is {d} px from the outline"
            );
        }
    }
    assert!(darkened > 0, "outline should be drawn");
}

// ---------------------------------------------------------------- degenerate triangles

#[test]
fn degenerate_triangle_alone_draws_nothing() {
    // Three collinear points give a zero-area triangle, which is skipped.
    let m = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        triangles: vec![[0, 1, 2]],
    };
    let img = render(&[item(&m, RED)], &opts(View::Top, 40, 40, BLACK));
    assert!(img.pixels.iter().all(|&v| v == 0));
}

#[test]
fn degenerate_triangle_inside_box_does_not_change_image() {
    // The added collinear triangle lies inside the box AABB, so framing and pixels must match the plain box.
    let plain = boxed([0.0; 3], [1.0; 3]);
    let mut with_degen = boxed([0.0; 3], [1.0; 3]);
    let base = with_degen.positions.len() as u32;
    with_degen
        .positions
        .extend([[0.2, 0.2, 0.2], [0.5, 0.5, 0.5], [0.8, 0.8, 0.8]]);
    with_degen.triangles.push([base, base + 1, base + 2]);
    let o = opts(View::Iso, 160, 140, BLACK);
    assert_eq!(
        render(&[item(&plain, MID)], &o),
        render(&[item(&with_degen, MID)], &o)
    );
}

// ---------------------------------------------------------------- color_for_type table

macro_rules! table_test {
    ($name:ident, $ty:expr, $rgb:expr) => {
        #[test]
        fn $name() {
            assert_eq!(color_for_type($ty), $rgb);
        }
    };
}

table_test!(colour_ifc_wall, "IfcWall", [200, 200, 200]);
table_test!(
    colour_ifc_wall_standard_case,
    "IfcWallStandardCase",
    [200, 200, 200]
);
table_test!(colour_ifc_slab, "IfcSlab", [170, 170, 170]);
table_test!(colour_ifc_column, "IfcColumn", [210, 180, 140]);
table_test!(colour_ifc_beam, "IfcBeam", [205, 170, 125]);
table_test!(colour_ifc_door, "IfcDoor", [139, 90, 43]);
table_test!(colour_ifc_window, "IfcWindow", [135, 206, 235]);
table_test!(colour_ifc_roof, "IfcRoof", [160, 82, 45]);
table_test!(colour_ifc_stair, "IfcStair", [190, 190, 160]);
table_test!(colour_ifc_stair_flight, "IfcStairFlight", [190, 190, 160]);
table_test!(colour_ifc_railing, "IfcRailing", [120, 120, 120]);
table_test!(colour_ifc_duct_segment, "IfcDuctSegment", [255, 165, 0]);
table_test!(colour_ifc_duct_fitting, "IfcDuctFitting", [255, 165, 0]);
table_test!(colour_ifc_pipe_segment, "IfcPipeSegment", [60, 179, 113]);
table_test!(colour_ifc_pipe_fitting, "IfcPipeFitting", [60, 179, 113]);
table_test!(
    colour_ifc_cable_carrier_segment,
    "IfcCableCarrierSegment",
    [218, 112, 214]
);
table_test!(
    colour_ifc_furnishing_element,
    "IfcFurnishingElement",
    [222, 184, 135]
);
table_test!(colour_ifc_furniture, "IfcFurniture", [222, 184, 135]);
table_test!(colour_ifc_space, "IfcSpace", [173, 216, 230]);
table_test!(
    colour_ifc_building_element_proxy,
    "IfcBuildingElementProxy",
    [147, 112, 219]
);
table_test!(colour_ifc_covering, "IfcCovering", [220, 220, 200]);
table_test!(colour_ifc_plate, "IfcPlate", [176, 196, 222]);
table_test!(colour_ifc_member, "IfcMember", [205, 133, 63]);

#[test]
fn fnv1a_helper_matches_published_vector() {
    // Sanity check of the test's own FNV-1a helper: FNV-1a 64 of "a".
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn fallback_unknown_type_uses_fnv1a_formula() {
    assert_eq!(
        color_for_type("IfcSomethingElse"),
        fallback("IfcSomethingElse")
    );
    assert_eq!(color_for_type("IfcSomethingElse"), [135, 97, 116]);
}

#[test]
fn fallback_hardcoded_for_ifc_foo() {
    assert_eq!(color_for_type("IfcFoo"), [190, 165, 103]);
}

#[test]
fn fallback_hardcoded_for_empty_name() {
    // FNV-1a of "" is the offset basis 0xcbf29ce484222325.
    assert_eq!(color_for_type(""), [156, 126, 124]);
}

#[test]
fn fallback_lowercase_name_is_not_canonical() {
    assert_eq!(color_for_type("ifcwall"), fallback("ifcwall"));
    assert_ne!(color_for_type("ifcwall"), [200, 200, 200]);
}

#[test]
fn fallback_trailing_space_is_not_canonical() {
    assert_eq!(color_for_type("IfcWall "), [103, 122, 86]);
}

#[test]
fn fallback_components_lie_in_80_to_200() {
    for name in [
        "IfcFoo",
        "IfcBar",
        "IfcX",
        "IfcSomethingElse",
        "",
        "zzz",
        "IfcBuildingElementProxyType",
    ] {
        let c = color_for_type(name);
        for v in c {
            assert!((80..=200).contains(&v), "{name}: component {v}");
        }
    }
}

#[test]
fn fallback_is_deterministic() {
    assert_eq!(color_for_type("IfcFoo"), color_for_type("IfcFoo"));
}

#[test]
fn fallback_differs_between_names() {
    assert_ne!(color_for_type("IfcFoo"), color_for_type("IfcBar"));
    assert_eq!(color_for_type("IfcBar"), [89, 177, 137]);
}
