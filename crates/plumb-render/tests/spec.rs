//! Independent acceptance suite for plumb-render, written from docs/ARCHITECTURE.md
//! ("plumb-render: software rasterizer" and its acceptance checklist).
//!
//! Black-box only: uses the public API of plumb_render (which re-exports the
//! plumb_math types) and the png crate. Helper geometry is re-implemented here
//! from the contract so that expected pixels are derived, not copied from code.
//!
//! Shared derivations used throughout:
//!   |L| = sqrt(0.4^2 + 0.5^2 + 0.75^2) = sqrt(0.9725) = 0.9861536
//!   face +z (top, seen from Top):   |dot(n, L^)| = 0.75 / |L| = 0.7605306
//!       factor = 0.35 + 0.65 * 0.7605306 = 0.8443446
//!   face -y (seen from Front):      |dot| = 0.5 / |L| = 0.5070204, factor 0.6795633
//!   face +x (seen from Right):      |dot| = 0.4 / |L| = 0.4056163, factor 0.6136506
//!   Unit cube, Top, 800x600, margin 0.1: s = 1, k = min(800/1.2, 600/1.2) = 500,
//!       so the cube covers x in [150, 650] and y in [50, 550] (500 x 500 pixels).

use plumb_render::{
    color_for_type, render, Aabb, Image, Mesh, RenderItem, RenderOptions, Vec3, View, HIGHLIGHT,
    LIGHT,
};

const WHITE: [u8; 3] = [255, 255, 255];
const BLACK: [u8; 3] = [0, 0, 0];
const GREY200: [u8; 3] = [200, 200, 200];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
/// Colour used for the "shade" tests: top face of a box in this colour is [169, 84, 34].
const CORAL: [u8; 3] = [200, 100, 40];

// ---------------------------------------------------------------------------
// Vector and shading helpers (re-implemented from the contract)
// ---------------------------------------------------------------------------

fn vdot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vlen(a: Vec3) -> f64 {
    vdot(a, a).sqrt()
}

fn vnorm(a: Vec3) -> Vec3 {
    let l = vlen(a);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Flat shading from the contract: round(c * (0.35 + 0.65 |dot(n, L^)|)) clamped to 0..=255.
fn shade(c: [u8; 3], n: Vec3) -> [u8; 3] {
    let factor = 0.35 + 0.65 * vdot(vnorm(n), vnorm(LIGHT)).abs();
    let mut out = [0u8; 3];
    for i in 0..3 {
        out[i] = (f64::from(c[i]) * factor).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// FNV-1a 64-bit, as specified: xor then wrapping multiply, per byte.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn fallback_colour(name: &str) -> [u8; 3] {
    let h = fnv1a(name.as_bytes());
    [
        (80 + h % 121) as u8,
        (80 + (h >> 8) % 121) as u8,
        (80 + (h >> 16) % 121) as u8,
    ]
}

// ---------------------------------------------------------------------------
// Scene and camera helpers
// ---------------------------------------------------------------------------

fn boxm(min: Vec3, max: Vec3) -> Mesh {
    Mesh::box_mesh(&Aabb { min, max })
}

fn cube() -> Mesh {
    boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
}

fn tri(a: Vec3, b: Vec3, c: Vec3) -> Mesh {
    Mesh {
        positions: vec![a, b, c],
        triangles: vec![[0, 1, 2]],
    }
}

fn item(mesh: &Mesh, color: [u8; 3]) -> RenderItem<'_> {
    RenderItem {
        mesh,
        color,
        highlight: false,
    }
}

fn hl_item(mesh: &Mesh, color: [u8; 3]) -> RenderItem<'_> {
    RenderItem {
        mesh,
        color,
        highlight: true,
    }
}

/// Default options with edges switched off, so pixel colours are exact.
fn opts(view: View) -> RenderOptions {
    RenderOptions {
        view,
        edges: false,
        ..RenderOptions::default()
    }
}

/// Camera basis (d, r, u) from the contract's camera table.
fn basis(view: View) -> (Vec3, Vec3, Vec3) {
    match view {
        View::Top => ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        View::Front => ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        View::Right => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        View::Iso => (
            vnorm([-1.0, 1.0, -1.0]),
            vnorm([1.0, 1.0, 0.0]),
            vnorm([-1.0, 1.0, 2.0]),
        ),
    }
}

fn corners(b: &Aabb) -> [Vec3; 8] {
    let (lo, hi) = (b.min, b.max);
    let mut out = [[0.0; 3]; 8];
    for (i, c) in out.iter_mut().enumerate() {
        *c = [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ];
    }
    out
}

/// Union of the non-empty meshes' positions.
fn bounds(meshes: &[&Mesh]) -> Aabb {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for m in meshes {
        if m.is_empty() {
            continue;
        }
        for p in &m.positions {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    Aabb { min, max }
}

/// The camera fitting formula from the contract, applied to a region.
struct Cam {
    view: View,
    cu: f64,
    cv: f64,
    k: f64,
    w: f64,
    h: f64,
}

impl Cam {
    fn fit(view: View, region: &Aabb, width: u32, height: u32, margin: f64) -> Cam {
        let (_, r, u) = basis(view);
        let (mut minu, mut maxu) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut minv, mut maxv) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in corners(region) {
            let pu = vdot(p, r);
            let pv = vdot(p, u);
            minu = minu.min(pu);
            maxu = maxu.max(pu);
            minv = minv.min(pv);
            maxv = maxv.max(pv);
        }
        let w = maxu - minu;
        let h = maxv - minv;
        let s = w.max(h).max(1e-9);
        let (wf, hf) = (f64::from(width), f64::from(height));
        let k = (wf / (w + 2.0 * margin * s)).min(hf / (h + 2.0 * margin * s));
        Cam {
            view,
            cu: (minu + maxu) / 2.0,
            cv: (minv + maxv) / 2.0,
            k,
            w: wf,
            h: hf,
        }
    }

    fn screen(&self, p: Vec3) -> (f64, f64) {
        let (_, r, u) = basis(self.view);
        let pu = vdot(p, r);
        let pv = vdot(p, u);
        (
            (pu - self.cu) * self.k + self.w / 2.0,
            self.h / 2.0 - (pv - self.cv) * self.k,
        )
    }

    /// Pixel containing world point p (p should be well inside a face).
    fn pixel(&self, p: Vec3) -> (u32, u32) {
        let (x, y) = self.screen(p);
        (x.floor() as u32, y.floor() as u32)
    }
}

/// Camera that render() would build for these items and options.
fn cam_for(items: &[RenderItem], o: &RenderOptions) -> Cam {
    let region = match o.focus {
        Some(f) => f,
        None => {
            let meshes: Vec<&Mesh> = items.iter().map(|it| it.mesh).collect();
            bounds(&meshes)
        }
    };
    Cam::fit(o.view, &region, o.width, o.height, o.margin)
}

fn count_not(img: &Image, bg: [u8; 3]) -> usize {
    img.pixels
        .chunks_exact(3)
        .filter(|p| p[..] != bg[..])
        .count()
}

fn is_red(c: [u8; 3]) -> bool {
    c[0] > c[2]
}

fn is_blue(c: [u8; 3]) -> bool {
    c[2] > c[0]
}

/// Mean (x, y) of pixels whose colour satisfies pred.
fn centroid(img: &Image, pred: fn([u8; 3]) -> bool) -> (f64, f64) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 0..img.height {
        for x in 0..img.width {
            if pred(img.get(x, y)) {
                sx += f64::from(x);
                sy += f64::from(y);
                n += 1.0;
            }
        }
    }
    assert!(n > 0.0, "no pixels matched the predicate");
    (sx / n, sy / n)
}

fn decode(bytes: &[u8]) -> (png::OutputInfo, Vec<u8>) {
    let mut reader = png::Decoder::new(bytes)
        .read_info()
        .expect("PNG header decodes");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("PNG frame decodes");
    buf.truncate(info.buffer_size());
    (info, buf)
}

// ---------------------------------------------------------------------------
// Image: construction, get/put, buffer layout
// ---------------------------------------------------------------------------

#[test]
fn image_new_reports_requested_dimensions() {
    let img = Image::new(7, 5, WHITE);
    assert_eq!(img.width, 7);
    assert_eq!(img.height, 5);
}

#[test]
fn image_new_buffer_has_three_bytes_per_pixel() {
    // 7 * 5 pixels * 3 bytes = 105
    let img = Image::new(7, 5, WHITE);
    assert_eq!(img.pixels.len(), 105);
}

#[test]
fn image_new_fills_every_pixel_with_background() {
    let bg = [12, 34, 56];
    let img = Image::new(4, 3, bg);
    assert!(img.pixels.chunks_exact(3).all(|p| p == bg));
}

#[test]
fn image_new_black_background_is_all_zero_bytes() {
    let img = Image::new(2, 2, BLACK);
    assert!(img.pixels.iter().all(|&b| b == 0));
}

#[test]
fn image_put_then_get_round_trips_colour() {
    let mut img = Image::new(4, 4, WHITE);
    img.put(2, 3, [1, 2, 3]);
    assert_eq!(img.get(2, 3), [1, 2, 3]);
}

#[test]
fn image_put_changes_only_the_target_pixel() {
    let mut img = Image::new(4, 4, WHITE);
    img.put(1, 2, [9, 8, 7]);
    for y in 0..4 {
        for x in 0..4 {
            if (x, y) != (1, 2) {
                assert_eq!(img.get(x, y), WHITE, "pixel ({x},{y}) changed");
            }
        }
    }
}

#[test]
fn image_put_writes_into_pixels_buffer_at_row_major_offset() {
    // offset = (y * width + x) * 3 = (1 * 4 + 2) * 3 = 18
    let mut img = Image::new(4, 3, WHITE);
    img.put(2, 1, [10, 20, 30]);
    assert_eq!(&img.pixels[18..21], &[10, 20, 30]);
}

#[test]
fn image_pixels_are_row_major_top_row_first() {
    let mut img = Image::new(4, 3, WHITE);
    img.put(1, 0, [1, 1, 1]); // top row: offset 3
    img.put(0, 2, [2, 2, 2]); // bottom row: offset (2*4)*3 = 24
    assert_eq!(&img.pixels[3..6], &[1, 1, 1]);
    assert_eq!(&img.pixels[24..27], &[2, 2, 2]);
}

#[test]
fn image_get_reads_row_major_buffer_layout() {
    // Bytes 0..18 in order: pixel (1,1) of a 3x2 image starts at (1*3+1)*3 = 12.
    let img = Image {
        width: 3,
        height: 2,
        pixels: (0..18).map(|v| v as u8).collect(),
    };
    assert_eq!(img.get(1, 1), [12, 13, 14]);
    assert_eq!(img.get(2, 0), [6, 7, 8]);
    assert_eq!(img.get(0, 1), [9, 10, 11]);
}

#[test]
fn image_put_on_last_pixel_hits_expected_bytes() {
    let mut img = Image::new(5, 4, WHITE);
    img.put(4, 3, [0, 0, 1]);
    // last pixel starts at ((3 * 5) + 4) * 3 = 57
    assert_eq!(&img.pixels[57..60], &[0, 0, 1]);
}

// ---------------------------------------------------------------------------
// Image::to_png
// ---------------------------------------------------------------------------

#[test]
fn to_png_starts_with_png_signature() {
    let bytes = Image::new(2, 2, WHITE).to_png();
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
}

#[test]
fn to_png_decodes_to_same_dimensions() {
    let (info, _) = decode(&Image::new(5, 3, WHITE).to_png());
    assert_eq!((info.width, info.height), (5, 3));
}

#[test]
fn to_png_is_eight_bit_rgb() {
    let (info, _) = decode(&Image::new(2, 2, WHITE).to_png());
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
}

#[test]
fn to_png_round_trips_gradient_pixels_exactly() {
    // Values: x*19 <= 228, y*36 <= 216, (x+y)*9 <= 162; all fit in u8.
    let mut img = Image::new(13, 7, WHITE);
    for y in 0..7 {
        for x in 0..13 {
            img.put(x, y, [(x * 19) as u8, (y * 36) as u8, ((x + y) * 9) as u8]);
        }
    }
    let (_, buf) = decode(&img.to_png());
    assert_eq!(buf, img.pixels);
}

#[test]
fn to_png_round_trips_single_pixel_image() {
    let mut img = Image::new(1, 1, WHITE);
    img.put(0, 0, [7, 8, 9]);
    let (info, buf) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (1, 1));
    assert_eq!(buf, vec![7, 8, 9]);
}

#[test]
fn to_png_round_trips_uniform_background() {
    let img = Image::new(64, 48, [12, 34, 56]);
    let (info, buf) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (64, 48));
    assert_eq!(buf, img.pixels);
}

#[test]
fn to_png_non_square_image_keeps_orientation() {
    // Wide image: a row-major mistake (swapped width/height) would change the decode.
    let mut img = Image::new(9, 2, WHITE);
    for y in 0..2 {
        for x in 0..9 {
            img.put(x, y, [x as u8 * 20, y as u8 * 200, 5]);
        }
    }
    let (info, buf) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (9, 2));
    assert_eq!(buf, img.pixels);
}

#[test]
fn to_png_is_deterministic() {
    let mut img = Image::new(10, 10, WHITE);
    img.put(3, 4, [1, 2, 3]);
    assert_eq!(img.to_png(), img.to_png());
}

#[test]
fn to_png_of_rendered_box_decodes_to_rendered_pixels() {
    let m = cube();
    let img = render(&[item(&m, GREY200)], &RenderOptions::default());
    let (info, buf) = decode(&img.to_png());
    assert_eq!((info.width, info.height), (800, 600));
    assert_eq!(buf, img.pixels);
}

// ---------------------------------------------------------------------------
// RenderOptions defaults and constants
// ---------------------------------------------------------------------------

#[test]
fn default_render_options_view_is_iso() {
    assert_eq!(RenderOptions::default().view, View::Iso);
}

#[test]
fn default_render_options_size_is_800_by_600() {
    let d = RenderOptions::default();
    assert_eq!((d.width, d.height), (800, 600));
}

#[test]
fn default_render_options_margin_and_background() {
    let d = RenderOptions::default();
    assert_eq!(d.margin, 0.1);
    assert_eq!(d.background, [255, 255, 255]);
}

#[test]
fn default_render_options_focus_none_edges_on_dim_off() {
    let d = RenderOptions::default();
    assert_eq!(d.focus, None);
    assert!(d.edges);
    assert!(!d.dim_others);
}

#[test]
fn highlight_constant_is_230_40_40() {
    assert_eq!(HIGHLIGHT, [230, 40, 40]);
}

#[test]
fn light_constant_is_the_contract_vector() {
    assert_eq!(LIGHT, [0.4, -0.5, 0.75]);
}

// ---------------------------------------------------------------------------
// render: empty scenes and degenerate inputs
// ---------------------------------------------------------------------------

#[test]
fn render_no_items_returns_requested_size() {
    let o = RenderOptions {
        width: 37,
        height: 23,
        ..RenderOptions::default()
    };
    let img = render(&[], &o);
    assert_eq!((img.width, img.height), (37, 23));
    assert_eq!(img.pixels.len(), 37 * 23 * 3);
}

#[test]
fn render_no_items_is_background_filled() {
    let o = RenderOptions {
        width: 16,
        height: 9,
        background: [1, 2, 3],
        ..RenderOptions::default()
    };
    let img = render(&[], &o);
    assert!(img.pixels.chunks_exact(3).all(|p| p == [1, 2, 3]));
}

#[test]
fn render_no_items_default_background_is_white() {
    let img = render(&[], &RenderOptions::default());
    assert_eq!(img.get(0, 0), WHITE);
    assert_eq!(img.get(799, 599), WHITE);
}

#[test]
fn render_empty_mesh_draws_nothing() {
    let empty = Mesh::new();
    let img = render(&[item(&empty, GREY200)], &RenderOptions::default());
    assert_eq!(count_not(&img, WHITE), 0);
}

#[test]
fn render_empty_focus_region_returns_background() {
    let m = cube();
    let o = RenderOptions {
        focus: Some(Aabb::empty()),
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(count_not(&img, WHITE), 0);
}

#[test]
fn render_empty_mesh_does_not_change_framing_or_pixels() {
    // An empty mesh contributes nothing to the region union and draws nothing.
    let m = cube();
    let empty = Mesh::new();
    let with_empty = render(&[item(&m, GREY200), item(&empty, RED)], &opts(View::Top));
    let without = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(with_empty, without);
}

#[test]
fn render_degenerate_collinear_triangle_draws_nothing() {
    // Zero-area triangle: skipped, so the image is background only.
    let m = tri([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]);
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(count_not(&img, WHITE), 0);
}

#[test]
fn render_degenerate_triangle_inside_box_leaves_render_unchanged() {
    // Its single point lies inside the box, so framing is unchanged and nothing is drawn.
    let m = cube();
    let d = tri([0.5, 0.5, 1.0], [0.5, 0.5, 1.0], [0.5, 0.5, 1.0]);
    let plain = render(&[item(&m, GREY200)], &opts(View::Top));
    let with_degenerate = render(&[item(&m, GREY200), item(&d, RED)], &opts(View::Top));
    assert_eq!(plain, with_degenerate);
}

#[test]
fn render_is_deterministic_for_same_scene() {
    let a = cube();
    let b = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 2.0]);
    let items = [item(&a, GREY200), item(&b, RED)];
    assert_eq!(
        render(&items, &RenderOptions::default()),
        render(&items, &RenderOptions::default())
    );
}

#[test]
fn render_item_order_does_not_change_side_by_side_output() {
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let ab = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Top));
    let ba = render(&[item(&b, BLUE), item(&a, RED)], &opts(View::Top));
    assert_eq!(ab, ba);
}

#[test]
fn render_one_by_one_image_shows_the_box_at_its_centre() {
    // k = 1 / 1.2; the centre pixel centre (0.5, 0.5) is the box centre, so it is covered.
    let m = cube();
    let o = RenderOptions {
        width: 1,
        height: 1,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(img.get(0, 0), [169, 169, 169]);
}

// ---------------------------------------------------------------------------
// Camera framing (fitting formula)
// ---------------------------------------------------------------------------

#[test]
fn top_unit_cube_centre_pixel_is_top_face_shade() {
    // +z face: factor 0.8443446, 200 * factor = 168.87 -> 169
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(img.get(400, 300), [169, 169, 169]);
}

#[test]
fn top_unit_cube_covers_exactly_500_by_500_pixels() {
    // Half-size 250 px around (400, 300): centres in [150, 650] x [50, 550] -> 500 x 500.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(count_not(&img, WHITE), 250_000);
}

#[test]
fn top_unit_cube_rectangle_interior_and_exterior_samples() {
    // Samples are at least 2 px from the projected edges x=150/650, y=50/550.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(img.get(152, 52), [169, 169, 169]);
    assert_eq!(img.get(647, 547), [169, 169, 169]);
    assert_eq!(img.get(146, 300), WHITE);
    assert_eq!(img.get(654, 300), WHITE);
    assert_eq!(img.get(400, 46), WHITE);
    assert_eq!(img.get(400, 554), WHITE);
}

#[test]
fn top_box_2_by_1_covers_333_scaled_rectangle() {
    // w = 2, h = 1, s = 2, total 2.4 x 1.4. k = min(800/2.4, 600/1.4) = 333.33.
    // Centres in [66.67, 733.33] x [133.33, 466.67]: 666 x 334 = 222444 pixels.
    let m = boxm([0.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(count_not(&img, WHITE), 666 * 334);
}

#[test]
fn front_box_2_by_1_covers_same_rectangle_as_top() {
    // Front shows x horizontally and z vertically; here z extent is 1, like y in Top.
    let m = boxm([0.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let img = render(&[item(&m, GREY200)], &opts(View::Front));
    assert_eq!(count_not(&img, WHITE), 666 * 334);
}

#[test]
fn margin_zero_fills_the_limiting_dimension() {
    // k = min(800, 600) = 600: a 600 x 600 square, centres in [100, 700] x [0, 600].
    let m = cube();
    let o = RenderOptions {
        margin: 0.0,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(count_not(&img, WHITE), 600 * 600);
}

#[test]
fn margin_quarter_gives_400_pixel_square() {
    // total = 1 + 2 * 0.25 = 1.5; k = min(800/1.5, 600/1.5) = 400.
    let m = cube();
    let o = RenderOptions {
        margin: 0.25,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(count_not(&img, WHITE), 400 * 400);
}

#[test]
fn margin_is_relative_to_region_size() {
    // Region 2 x 2: s = 2, margin 0.25 adds 0.5 per side, total 3; k = 200; box 400 px.
    let m = boxm([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    let o = RenderOptions {
        margin: 0.25,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(count_not(&img, WHITE), 400 * 400);
}

#[test]
fn framing_is_scale_invariant() {
    // A 2 m cube with default margin frames exactly like a 1 m cube.
    let m = boxm([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(count_not(&img, WHITE), 250_000);
    assert_eq!(img.get(400, 300), [169, 169, 169]);
}

#[test]
fn focus_zooms_to_region_and_ignores_items_outside_it() {
    // Focus [0,1]^3 gives the same 500 px framing as the unit cube alone; the far box
    // at x in [4,5] projects far off screen (x = 2150) and draws nothing.
    let near = cube();
    let far = boxm([4.0, 0.0, 0.0], [5.0, 1.0, 1.0]);
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 1.0],
        }),
        ..opts(View::Top)
    };
    let img = render(&[item(&near, GREY200), item(&far, RED)], &o);
    assert_eq!(count_not(&img, WHITE), 250_000);
    assert_eq!(img.get(400, 300), [169, 169, 169]);
}

#[test]
fn focus_larger_than_items_zooms_out() {
    // Focus [0,2]^3: k = 250, so the unit cube is a 250 px square.
    let m = cube();
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 2.0, 2.0],
        }),
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(count_not(&img, WHITE), 250 * 250);
}

#[test]
fn focus_centres_view_on_its_region() {
    // Focus [0,2]^3 has centre (1,1,1) at screen (400,300). The unit cube's x in [0,1]
    // maps to screen x in [150, 400), and y in [0,1] to screen y in [300, 550).
    let m = cube();
    let o = RenderOptions {
        focus: Some(Aabb {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 2.0, 2.0],
        }),
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(img.get(200, 500), [169, 169, 169]);
    assert_eq!(img.get(420, 300), WHITE);
    assert_eq!(img.get(100, 100), WHITE);
}

#[test]
fn iso_unit_cube_bounding_box_matches_fit() {
    // Iso corners: pu = (x+y)/sqrt2 spans w = 1.41421; pv = (-x+y+2z)/sqrt6 spans h = 1.63299.
    // Height is the limiting axis: k = 600/(h + 0.2 h) = 306.19, so the cube is 500 px tall
    // (y in [50, 550]) and 433 px wide (x in [183.5, 616.5]). Allow 2 px for rounding.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Iso));
    let (mut minx, mut maxx, mut miny, mut maxy) = (u32::MAX, 0, u32::MAX, 0);
    for y in 0..img.height {
        for x in 0..img.width {
            if img.get(x, y) != WHITE {
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
            }
        }
    }
    assert!((f64::from(minx) - 183.5).abs() <= 2.0, "minx {minx}");
    assert!((f64::from(maxx) - 616.5).abs() <= 2.0, "maxx {maxx}");
    assert!((f64::from(miny) - 50.0).abs() <= 2.0, "miny {miny}");
    assert!((f64::from(maxy) - 550.0).abs() <= 2.0, "maxy {maxy}");
}

#[test]
fn iso_unit_cube_shows_exactly_three_face_shades() {
    // Visible faces for Iso are +x, -y, +z. For GREY200 the shades are 123, 136 and 169.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Iso));
    let mut seen: Vec<[u8; 3]> = Vec::new();
    for p in img.pixels.chunks_exact(3) {
        let c = [p[0], p[1], p[2]];
        if c != WHITE && !seen.contains(&c) {
            seen.push(c);
        }
    }
    seen.sort();
    let mut expected = vec![
        shade(GREY200, [1.0, 0.0, 0.0]),
        shade(GREY200, [0.0, -1.0, 0.0]),
        shade(GREY200, [0.0, 0.0, 1.0]),
    ];
    expected.sort();
    assert_eq!(seen, expected);
    assert_eq!(
        expected,
        vec![[123, 123, 123], [136, 136, 136], [169, 169, 169]]
    );
}

// ---------------------------------------------------------------------------
// View conventions (centroid comparisons)
// ---------------------------------------------------------------------------

#[test]
fn top_positive_x_appears_right() {
    let a = boxm([-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]);
    let b = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Top));
    assert!(centroid(&img, is_blue).0 > centroid(&img, is_red).0);
}

#[test]
fn top_positive_y_appears_higher() {
    // Higher on screen means smaller row index.
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([0.0, -1.0, 0.0], [1.0, 0.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Top));
    assert!(centroid(&img, is_red).1 < centroid(&img, is_blue).1);
}

#[test]
fn front_positive_x_appears_right() {
    let a = boxm([-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]);
    let b = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Front));
    assert!(centroid(&img, is_blue).0 > centroid(&img, is_red).0);
}

#[test]
fn front_positive_z_appears_higher() {
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([0.0, 0.0, -1.0], [1.0, 1.0, 0.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Front));
    assert!(centroid(&img, is_red).1 < centroid(&img, is_blue).1);
}

#[test]
fn right_positive_y_appears_right() {
    let a = boxm([0.0, -1.0, 0.0], [1.0, 0.0, 1.0]);
    let b = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Right));
    assert!(centroid(&img, is_blue).0 > centroid(&img, is_red).0);
}

#[test]
fn right_positive_z_appears_higher() {
    let a = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let b = boxm([0.0, 0.0, -1.0], [1.0, 1.0, 0.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Right));
    assert!(centroid(&img, is_red).1 < centroid(&img, is_blue).1);
}

#[test]
fn iso_positive_x_appears_right() {
    // pu = (x + y) / sqrt2, so +x moves right.
    let a = boxm([-2.0, 0.0, 0.0], [-1.0, 1.0, 1.0]);
    let b = boxm([1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Iso));
    assert!(centroid(&img, is_blue).0 > centroid(&img, is_red).0);
}

#[test]
fn iso_positive_y_appears_right() {
    // pu = (x + y) / sqrt2, so +y moves right as well.
    let a = boxm([0.0, -2.0, 0.0], [1.0, -1.0, 1.0]);
    let b = boxm([0.0, 1.0, 0.0], [1.0, 2.0, 1.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Iso));
    assert!(centroid(&img, is_blue).0 > centroid(&img, is_red).0);
}

#[test]
fn iso_positive_z_appears_higher() {
    // pv = (-x + y + 2z) / sqrt6, so +z moves up.
    let a = boxm([0.0, 0.0, 3.0], [1.0, 1.0, 4.0]);
    let b = boxm([0.0, 0.0, -4.0], [1.0, 1.0, -3.0]);
    let img = render(&[item(&a, RED), item(&b, BLUE)], &opts(View::Iso));
    assert!(centroid(&img, is_red).1 < centroid(&img, is_blue).1);
}

#[test]
fn front_view_centre_pixel_is_minus_y_face_shade() {
    // Front camera sits at -y, so the y = 0 face is visible: |dot| = 0.5/|L|, 200 -> 136.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Front));
    assert_eq!(img.get(400, 300), [136, 136, 136]);
}

#[test]
fn right_view_centre_pixel_is_plus_x_face_shade() {
    // Right camera sits at +x, so the x = 1 face is visible: |dot| = 0.4/|L|, 200 -> 123.
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Right));
    assert_eq!(img.get(400, 300), [123, 123, 123]);
}

// ---------------------------------------------------------------------------
// Occlusion (z-buffer)
// ---------------------------------------------------------------------------

#[test]
fn top_higher_box_hides_lower_box_where_they_overlap() {
    // Blue box sits on top at z = 3; red box top is at z = 1 and extends beyond it.
    let red = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let blue = boxm([0.25, 0.25, 2.0], [0.75, 0.75, 3.0]);
    let items = [item(&red, RED), item(&blue, BLUE)];
    let o = opts(View::Top);
    let cam = cam_for(&items, &o);
    let img = render(&items, &o);
    // Centre of the overlap: blue top face, shade of (0,0,255) -> (0,0,215).
    assert_eq!(img.get(400, 300), [0, 0, 215]);
    // A point of the red top face outside the blue footprint: red top shade (215,0,0).
    let (px, py) = cam.pixel([0.1, 0.1, 1.0]);
    assert_eq!(img.get(px, py), [215, 0, 0]);
}

#[test]
fn top_occlusion_does_not_depend_on_draw_order() {
    let red = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let blue = boxm([0.25, 0.25, 2.0], [0.75, 0.75, 3.0]);
    let forward = render(&[item(&red, RED), item(&blue, BLUE)], &opts(View::Top));
    let reverse = render(&[item(&blue, BLUE), item(&red, RED)], &opts(View::Top));
    assert_eq!(forward, reverse);
}

#[test]
fn front_nearer_box_smaller_y_wins() {
    // Front camera sits at -y; the box with y in [0,1] is nearer than the one at y in [2,3].
    // Visible face of the near box is its y = 0 face: 200 -> 136.
    let near = cube();
    let far = boxm([0.0, 2.0, 0.0], [1.0, 3.0, 1.0]);
    let img = render(
        &[item(&far, BLUE), item(&near, GREY200)],
        &opts(View::Front),
    );
    assert_eq!(img.get(400, 300), [136, 136, 136]);
}

#[test]
fn right_nearer_box_larger_x_wins() {
    // Right camera sits at +x; the box at x in [2,3] is nearer. Its +x face: (0,0,255) -> (0,0,156).
    let far = boxm([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let near = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let img = render(&[item(&far, RED), item(&near, BLUE)], &opts(View::Right));
    assert_eq!(img.get(400, 300), [0, 0, 156]);
}

// ---------------------------------------------------------------------------
// Flat shading
// ---------------------------------------------------------------------------

#[test]
fn shade_top_face_colour_200_100_40_is_169_84_34() {
    // factor 0.8443446: 200 -> 168.87 -> 169; 100 -> 84.43 -> 84; 40 -> 33.77 -> 34.
    let m = cube();
    let img = render(&[item(&m, CORAL)], &opts(View::Top));
    assert_eq!(img.get(400, 300), [169, 84, 34]);
}

#[test]
fn shade_top_face_full_channel_255_becomes_215() {
    // 255 * 0.8443446 = 215.31 -> 215
    let m = cube();
    let img = render(&[item(&m, WHITE)], &opts(View::Top));
    assert_eq!(img.get(400, 300), [215, 215, 215]);
}

#[test]
fn shade_face_parallel_to_light_gives_full_colour() {
    // Normal (8/15, -2/3, 1) = (4/3) * (0.4, -0.5, 0.75) is parallel to LIGHT, factor 1.
    let t = tri(
        [0.0, 0.0, 0.0],
        [1.0, 0.0, -8.0 / 15.0],
        [0.0, 1.0, 2.0 / 3.0],
    );
    let o = opts(View::Top);
    let items = [item(&t, CORAL)];
    let img = render(&items, &o);
    let (px, py) = cam_for(&items, &o).pixel([1.0 / 3.0, 1.0 / 3.0, 0.0]);
    assert_eq!(img.get(px, py), CORAL);
}

#[test]
fn shade_face_opposite_to_light_gives_full_colour() {
    // Reversed winding gives normal -(4/3) LIGHT; two-sided |dot| still gives factor 1.
    let t = tri(
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 2.0 / 3.0],
        [1.0, 0.0, -8.0 / 15.0],
    );
    let o = opts(View::Top);
    let items = [item(&t, CORAL)];
    let img = render(&items, &o);
    let (px, py) = cam_for(&items, &o).pixel([1.0 / 3.0, 1.0 / 3.0, 0.0]);
    assert_eq!(img.get(px, py), CORAL);
}

#[test]
fn shade_face_perpendicular_to_light_gives_035_factor() {
    // Normal (0.75, 0, -0.4) is perpendicular to LIGHT, so factor = 0.35.
    // 200 -> 70, 100 -> 35, 40 -> 14 (40 * 0.35 = 14.0 exactly).
    let t = tri([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.4, 0.0, 0.75]);
    let o = opts(View::Top);
    let items = [item(&t, CORAL)];
    let img = render(&items, &o);
    let (px, py) = cam_for(&items, &o).pixel([0.1333333, 0.3333333, 0.25]);
    assert_eq!(img.get(px, py), [70, 35, 14]);
}

#[test]
fn shade_is_two_sided_flipped_triangle_matches_front_facing() {
    // Same triangle, reversed winding, normal -z instead of +z: same colour (169, 84, 34).
    let front = tri([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let back = tri([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
    let o = opts(View::Top);
    let a = render(&[item(&front, CORAL)], &o);
    let b = render(&[item(&back, CORAL)], &o);
    assert_eq!(a, b);
    assert_eq!(a.get(283, 383), [169, 84, 34]);
}

#[test]
fn shade_uses_item_colour_not_mesh_identity() {
    // Same mesh drawn in two colours: the pixel follows the colour passed in.
    let m = cube();
    let a = render(&[item(&m, GREY200)], &opts(View::Top));
    let b = render(&[item(&m, RED)], &opts(View::Top));
    assert_eq!(a.get(400, 300), [169, 169, 169]);
    assert_eq!(b.get(400, 300), [215, 0, 0]);
}

// ---------------------------------------------------------------------------
// Highlight and dim_others
// ---------------------------------------------------------------------------

#[test]
fn highlighted_box_top_uses_highlight_shade() {
    // HIGHLIGHT (230,40,40) * 0.8443446 -> (194, 34, 34)
    let m = cube();
    let img = render(&[hl_item(&m, GREY200)], &opts(View::Top));
    assert_eq!(img.get(400, 300), [194, 34, 34]);
}

#[test]
fn highlight_overrides_item_colour() {
    let m = cube();
    let img = render(&[hl_item(&m, [0, 255, 0])], &opts(View::Top));
    assert_eq!(img.get(400, 300), [194, 34, 34]);
}

#[test]
fn dim_others_blends_toward_white_background() {
    // shaded 169; round(0.3 * 169 + 0.7 * 255) = round(229.2) = 229
    let m = cube();
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(img.get(400, 300), [229, 229, 229]);
}

#[test]
fn dim_others_blends_toward_black_background() {
    // round(0.3 * 169) = round(50.7) = 51
    let m = cube();
    let o = RenderOptions {
        dim_others: true,
        background: BLACK,
        ..opts(View::Top)
    };
    let img = render(&[item(&m, GREY200)], &o);
    assert_eq!(img.get(400, 300), [51, 51, 51]);
}

#[test]
fn dim_others_blends_per_channel_with_coloured_background() {
    // shaded (169, 84, 34) over background (10, 20, 30):
    // r = round(50.7 + 7) = 58, g = round(25.2 + 14) = 39, b = round(10.2 + 21) = 31
    let m = cube();
    let o = RenderOptions {
        dim_others: true,
        background: [10, 20, 30],
        ..opts(View::Top)
    };
    let img = render(&[item(&m, CORAL)], &o);
    assert_eq!(img.get(400, 300), [58, 39, 31]);
}

#[test]
fn dim_others_leaves_highlighted_item_undimmed() {
    // Grey box A at x in [0,1] is dimmed; highlighted box B at x in [2,3] is not.
    let a = cube();
    let b = boxm([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
    let o = RenderOptions {
        dim_others: true,
        ..opts(View::Top)
    };
    let items = [item(&a, GREY200), hl_item(&b, GREY200)];
    let img = render(&items, &o);
    let cam = cam_for(&items, &o);
    let (ax, ay) = cam.pixel([0.5, 0.5, 1.0]);
    let (bx, by) = cam.pixel([2.5, 0.5, 1.0]);
    assert_eq!(img.get(ax, ay), [229, 229, 229]);
    assert_eq!(img.get(bx, by), [194, 34, 34]);
}

#[test]
fn dim_others_off_leaves_shade_unchanged() {
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert_eq!(img.get(400, 300), [169, 169, 169]);
}

// ---------------------------------------------------------------------------
// Edges (crease lines)
// ---------------------------------------------------------------------------

#[test]
fn edges_off_every_covered_pixel_has_exact_fill_colour() {
    let m = cube();
    let img = render(&[item(&m, GREY200)], &opts(View::Top));
    assert!(img
        .pixels
        .chunks_exact(3)
        .all(|p| p == [255, 255, 255] || p == [169, 169, 169]));
}

#[test]
fn edges_on_changes_only_the_outline_band() {
    // Interior pixels at least 4 px from the outline (x in 154..=646, y in 54..=546)
    // must match the edges-off render.
    let m = cube();
    let plain = render(&[item(&m, GREY200)], &opts(View::Top));
    let edged = render(
        &[item(&m, GREY200)],
        &RenderOptions {
            edges: true,
            ..opts(View::Top)
        },
    );
    for y in 54..=546 {
        for x in 154..=646 {
            assert_eq!(
                edged.get(x, y),
                plain.get(x, y),
                "interior pixel ({x},{y}) changed"
            );
        }
    }
}

#[test]
fn edges_on_draws_some_pixels_darker_than_fill() {
    let m = cube();
    let plain = render(&[item(&m, GREY200)], &opts(View::Top));
    let edged = render(
        &[item(&m, GREY200)],
        &RenderOptions {
            edges: true,
            ..opts(View::Top)
        },
    );
    let mut changed = 0;
    for y in 0..600 {
        for x in 0..800 {
            let (a, b) = (plain.get(x, y), edged.get(x, y));
            if a != b {
                changed += 1;
                let sa: u32 = a.iter().map(|&v| u32::from(v)).sum();
                let sb: u32 = b.iter().map(|&v| u32::from(v)).sum();
                assert!(sb < sa, "pixel ({x},{y}) became lighter: {a:?} -> {b:?}");
            }
        }
    }
    assert!(changed > 0, "edges: true drew nothing");
}

#[test]
fn edges_on_leaves_centre_pixel_unchanged() {
    let m = cube();
    let img = render(
        &[item(&m, GREY200)],
        &RenderOptions {
            edges: true,
            ..opts(View::Top)
        },
    );
    assert_eq!(img.get(400, 300), [169, 169, 169]);
}

#[test]
fn edges_on_keeps_background_pixels_background() {
    let m = cube();
    let img = render(
        &[item(&m, GREY200)],
        &RenderOptions {
            edges: true,
            ..opts(View::Top)
        },
    );
    assert_eq!(img.get(0, 0), WHITE);
    assert_eq!(img.get(146, 300), WHITE);
    assert_eq!(img.get(654, 300), WHITE);
    assert_eq!(img.get(400, 46), WHITE);
    assert_eq!(img.get(400, 554), WHITE);
}

// ---------------------------------------------------------------------------
// color_for_type: canonical table
// ---------------------------------------------------------------------------

#[test]
fn table_walls_and_slabs() {
    assert_eq!(color_for_type("IfcWall"), [200, 200, 200]);
    assert_eq!(color_for_type("IfcWallStandardCase"), [200, 200, 200]);
    assert_eq!(color_for_type("IfcSlab"), [170, 170, 170]);
}

#[test]
fn table_column_and_beam() {
    assert_eq!(color_for_type("IfcColumn"), [210, 180, 140]);
    assert_eq!(color_for_type("IfcBeam"), [205, 170, 125]);
}

#[test]
fn table_door_and_window() {
    assert_eq!(color_for_type("IfcDoor"), [139, 90, 43]);
    assert_eq!(color_for_type("IfcWindow"), [135, 206, 235]);
}

#[test]
fn table_roof() {
    assert_eq!(color_for_type("IfcRoof"), [160, 82, 45]);
}

#[test]
fn table_stair_and_stair_flight() {
    assert_eq!(color_for_type("IfcStair"), [190, 190, 160]);
    assert_eq!(color_for_type("IfcStairFlight"), [190, 190, 160]);
}

#[test]
fn table_railing() {
    assert_eq!(color_for_type("IfcRailing"), [120, 120, 120]);
}

#[test]
fn table_duct_segment_and_fitting() {
    assert_eq!(color_for_type("IfcDuctSegment"), [255, 165, 0]);
    assert_eq!(color_for_type("IfcDuctFitting"), [255, 165, 0]);
}

#[test]
fn table_pipe_segment_and_fitting() {
    assert_eq!(color_for_type("IfcPipeSegment"), [60, 179, 113]);
    assert_eq!(color_for_type("IfcPipeFitting"), [60, 179, 113]);
}

#[test]
fn table_cable_carrier_segment() {
    assert_eq!(color_for_type("IfcCableCarrierSegment"), [218, 112, 214]);
}

#[test]
fn table_furnishing_element_and_furniture() {
    assert_eq!(color_for_type("IfcFurnishingElement"), [222, 184, 135]);
    assert_eq!(color_for_type("IfcFurniture"), [222, 184, 135]);
}

#[test]
fn table_space() {
    assert_eq!(color_for_type("IfcSpace"), [173, 216, 230]);
}

#[test]
fn table_building_element_proxy() {
    assert_eq!(color_for_type("IfcBuildingElementProxy"), [147, 112, 219]);
}

#[test]
fn table_covering() {
    assert_eq!(color_for_type("IfcCovering"), [220, 220, 200]);
}

#[test]
fn table_plate() {
    assert_eq!(color_for_type("IfcPlate"), [176, 196, 222]);
}

#[test]
fn table_member() {
    assert_eq!(color_for_type("IfcMember"), [205, 133, 63]);
}

// ---------------------------------------------------------------------------
// color_for_type: fallback hash
// ---------------------------------------------------------------------------

#[test]
fn fallback_matches_fnv_formula_for_unknown_name() {
    let name = "IfcSomethingNew";
    assert_eq!(color_for_type(name), fallback_colour(name));
}

#[test]
fn fallback_literal_value_for_unknown_name() {
    // FNV-1a 64 of "IfcSomethingNew" = 0x03c06d263e52cf1d; h % 121 = 90,
    // (h >> 8) % 121 = 191, (h >> 16) % 121 = 125 (each channel is 80 + that value).
    assert_eq!(color_for_type("IfcSomethingNew"), [90, 191, 125]);
}

#[test]
fn fallback_for_empty_name_uses_offset_basis() {
    // Empty input hashes to the FNV offset basis itself.
    assert_eq!(color_for_type(""), fallback_colour(""));
    assert_eq!(color_for_type(""), [156, 126, 124]);
}

#[test]
fn fallback_channels_stay_within_80_to_200() {
    for name in [
        "IfcTank",
        "IfcFoo",
        "IfcWallType",
        "IfcGeneric",
        "X",
        "IfcZzzzzz",
    ] {
        let c = color_for_type(name);
        for ch in c {
            assert!((80..=200).contains(&ch), "{name} gave {c:?}");
        }
    }
}

#[test]
fn fallback_is_deterministic() {
    assert_eq!(color_for_type("IfcTank"), color_for_type("IfcTank"));
}

#[test]
fn fallback_differs_for_different_unknown_names() {
    assert_ne!(color_for_type("IfcTank"), color_for_type("IfcWallType"));
}

#[test]
fn fallback_hashes_utf8_bytes() {
    // Non-ASCII name: hash is over the UTF-8 bytes of the string.
    let name = "IfcÄußer";
    assert_eq!(color_for_type(name), fallback_colour(name));
}

#[test]
fn fallback_applies_to_name_with_trailing_space() {
    // "IfcWall " is not the canonical name "IfcWall", so it takes the hash path.
    assert_eq!(color_for_type("IfcWall "), fallback_colour("IfcWall "));
    assert_ne!(color_for_type("IfcWall "), [200, 200, 200]);
}
