//! Acceptance suite for highlighted items that other items hide (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-render, `dim_others`). Expected pixels are computed from the
//! contract, not with the code under test.

use plumb_render::{
    render, Aabb, Image, Mesh, RenderItem, RenderOptions, Vec3, View, HIGHLIGHT, HIGHLIGHT_B, LIGHT,
};

const WALL: [u8; 3] = [200, 200, 200];
const UP: Vec3 = [0.0, 0.0, 1.0];
const TO_FRONT: Vec3 = [0.0, -1.0, 0.0];

/// An axis-aligned box as 12 triangles.
fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for z in [min[2], max[2]] {
        for (x, y) in [
            (min[0], min[1]),
            (max[0], min[1]),
            (max[0], max[1]),
            (min[0], max[1]),
        ] {
            mesh.positions.push([x, y, z]);
        }
    }
    for [a, b, c, d] in [
        [0u32, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ] {
        mesh.triangles.push([a, b, c]);
        mesh.triangles.push([a, c, d]);
    }
    mesh
}

fn round(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// The contract's flat shading of a face with unit normal `n`.
fn shade(c: [u8; 3], n: Vec3) -> [u8; 3] {
    let len = LIGHT.iter().map(|v| v * v).sum::<f64>().sqrt();
    let cos = (0..3).map(|i| n[i] * LIGHT[i] / len).sum::<f64>().abs();
    c.map(|v| round(f64::from(v) * (0.35 + 0.65 * cos)))
}

/// The contract's blend of a dimmed item, on white.
fn dimmed(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| round(0.3 * f64::from(v) + 0.7 * 255.0))
}

/// The contract's mix of a hidden highlighted surface `h` with the pixel `o` in front of it.
fn through(h: [u8; 3], o: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|i| round(0.6 * f64::from(h[i]) + 0.4 * f64::from(o[i])))
}

fn item(mesh: &Mesh, color: [u8; 3], highlight: bool) -> RenderItem<'_> {
    RenderItem {
        mesh,
        color,
        highlight,
    }
}

/// 200 x 200 pixels of the region x, y, z in 0..10, without margin: 20 pixels per metre.
fn options(view: View, edges: bool, dim_others: bool) -> RenderOptions {
    RenderOptions {
        view,
        width: 200,
        height: 200,
        focus: Some(Aabb {
            min: [0.0; 3],
            max: [10.0; 3],
        }),
        margin: 0.0,
        edges,
        dim_others,
        ..RenderOptions::default()
    }
}

/// The pixel at `(right, up)` metres of a front or top view made with `options`.
fn at(image: &Image, right: f64, up: f64) -> [u8; 3] {
    image.get((right * 20.0) as u32, (200.0 - up * 20.0) as u32)
}

#[test]
fn a_hidden_highlighted_item_shows_through_the_wall_in_front_of_it() {
    // Seen from the front: a wall over x 0..6 in front of a beam over x 2..9.
    let wall = cuboid([0.0, 1.0, 0.0], [6.0, 2.0, 10.0]);
    let beam = cuboid([2.0, 5.0, 4.0], [9.0, 6.0, 6.0]);
    let items = [item(&beam, WALL, true), item(&wall, WALL, false)];
    let image = render(&items, &options(View::Front, false, true));
    let red = shade(HIGHLIGHT, TO_FRONT);
    let grey = dimmed(shade(WALL, TO_FRONT));
    assert_eq!(at(&image, 4.0, 5.0), through(red, grey), "behind the wall");
    assert_eq!(at(&image, 7.5, 5.0), red, "beside the wall");
    assert_eq!(at(&image, 4.0, 8.0), grey, "the wall alone");
    assert_eq!(at(&image, 9.5, 5.0), [255; 3], "nothing");
    // The order of the items does not matter.
    let turned = [items[1], items[0]];
    assert_eq!(render(&turned, &options(View::Front, false, true)), image);
}

#[test]
fn a_highlighted_item_in_front_is_drawn_as_before() {
    let wall = cuboid([0.0, 5.0, 0.0], [6.0, 6.0, 10.0]);
    let beam = cuboid([2.0, 1.0, 4.0], [9.0, 2.0, 6.0]);
    let items = [item(&wall, WALL, false), item(&beam, WALL, true)];
    let image = render(&items, &options(View::Front, false, true));
    let red = shade(HIGHLIGHT, TO_FRONT);
    assert_eq!(at(&image, 4.0, 5.0), red);
    assert_eq!(at(&image, 7.5, 5.0), red);
    // An item that touches the highlighted one from behind does not hide it either.
    let touching = cuboid([0.0, 1.0, 0.0], [10.0, 3.0, 10.0]);
    let items = [item(&touching, WALL, false), item(&beam, WALL, true)];
    let image = render(&items, &options(View::Front, false, true));
    let p = at(&image, 4.0, 5.0);
    assert!(p == red || p == dimmed(shade(WALL, TO_FRONT)), "{p:?}");
}

#[test]
fn only_the_nearest_highlighted_surface_shows_through() {
    // From above: a slab over everything, and two highlighted boxes, one on the other, whose
    // tops have the same colour; the sides of the lower one must not show.
    let slab = cuboid([0.0, 0.0, 9.0], [10.0, 10.0, 9.5]);
    let low = cuboid([1.0, 1.0, 1.0], [6.0, 6.0, 3.0]);
    let high = cuboid([4.0, 4.0, 5.0], [9.0, 9.0, 7.0]);
    let items = [
        item(&low, WALL, true),
        item(&slab, WALL, false),
        item(&high, WALL, true),
    ];
    let image = render(&items, &options(View::Top, false, true));
    let red = through(shade(HIGHLIGHT, UP), dimmed(shade(WALL, UP)));
    for (x, y) in [(2.0, 2.0), (5.0, 5.0), (8.0, 8.0)] {
        assert_eq!(at(&image, x, y), red, "({x}, {y})");
    }
    assert_eq!(at(&image, 9.5, 1.0), dimmed(shade(WALL, UP)));
}

#[test]
fn the_edges_of_a_hidden_item_show_through_too() {
    let wall = cuboid([0.0, 1.0, 0.0], [10.0, 2.0, 10.0]);
    let beam = cuboid([2.0, 5.0, 4.0], [8.0, 6.0, 6.0]);
    let items = [item(&beam, WALL, true), item(&wall, WALL, false)];
    let image = render(&items, &options(View::Front, true, true));
    // A line has half the shaded colour of one of its two faces.
    let lines = [TO_FRONT, UP, [0.0, 0.0, -1.0]].map(|n| {
        let half = shade(HIGHLIGHT, n).map(|v| round(0.5 * f64::from(v)));
        through(half, dimmed(shade(WALL, TO_FRONT)))
    });
    // The upper and lower outline of the beam lie on the rows at 4 m and 6 m.
    for (up, rows) in [(6.0, 79..=81), (4.0, 119..=121)] {
        assert!(
            rows.clone().any(|y| lines.contains(&image.get(100, y))),
            "no outline at {up} m: {:?}",
            rows.map(|y| image.get(100, y)).collect::<Vec<_>>()
        );
    }
}

#[test]
fn nothing_changes_without_dimming_or_without_both_kinds_of_item() {
    let wall = cuboid([0.0, 1.0, 0.0], [6.0, 2.0, 10.0]);
    let beam = cuboid([2.0, 5.0, 4.0], [9.0, 6.0, 6.0]);
    let grey = shade(WALL, TO_FRONT);
    let red = shade(HIGHLIGHT, TO_FRONT);
    // Not dimmed: what is hidden stays hidden.
    let items = [item(&beam, WALL, true), item(&wall, WALL, false)];
    let image = render(&items, &options(View::Front, false, false));
    assert_eq!(at(&image, 4.0, 5.0), grey);
    assert_eq!(at(&image, 7.5, 5.0), red);
    // Dimmed without a highlighted item.
    let items = [item(&beam, WALL, false), item(&wall, WALL, false)];
    let image = render(&items, &options(View::Front, false, true));
    assert_eq!(at(&image, 4.0, 5.0), dimmed(grey));
    // Only highlighted items: one hides the other.
    let items = [item(&beam, WALL, true), item(&wall, WALL, true)];
    let edges = |dim| render(&items, &options(View::Front, true, dim));
    assert_eq!(edges(true), edges(false));
}

#[test]
fn random_boxes_from_above_match_a_reference() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    for scene in 0..40 {
        // Boxes on a grid of half pixels, so that no box edge meets a pixel centre, and no two
        // tops at the same height.
        let mut boxes = Vec::new();
        for k in 0..12u64 {
            let (x, y) = (next(180), next(180));
            let (w, d) = (5 + next(60), 5 + next(60));
            let top = 1.0 + k as f64 * 0.7;
            let mesh = cuboid(
                [x as f64 / 20.0, y as f64 / 20.0, 0.0],
                [(x + w) as f64 / 20.0, (y + d) as f64 / 20.0, top],
            );
            let color = [40 + 15 * k as u8, 90, 200 - 15 * k as u8];
            boxes.push((mesh, color, next(3) == 0, top, [x, x + w, y, y + d]));
        }
        // The items in another order than their heights.
        let turn = next(12) as usize;
        boxes.rotate_left(turn);
        let items: Vec<RenderItem> = boxes.iter().map(|b| item(&b.0, b.1, b.2)).collect();
        let image = render(&items, &options(View::Top, false, true));
        for py in 0..200u64 {
            for px in 0..200u64 {
                // The nearest top of each kind above the pixel (row 0 is at y = 10 m).
                let row = 199 - py;
                let nearest = |highlighted: bool| {
                    boxes
                        .iter()
                        .filter(|b| b.2 == highlighted)
                        .filter(|b| {
                            (b.4[0]..b.4[1]).contains(&px) && (b.4[2]..b.4[3]).contains(&row)
                        })
                        .max_by(|a, b| a.3.total_cmp(&b.3))
                };
                let other = nearest(false).map(|b| (b.3, dimmed(shade(b.1, UP))));
                let marked = nearest(true).map(|b| (b.3, shade(HIGHLIGHT, UP)));
                let expected = match (marked, other) {
                    (None, None) => [255; 3],
                    (None, Some((_, o))) => o,
                    (Some((_, h)), None) => h,
                    (Some((zh, h)), Some((zo, o))) => {
                        if zh > zo {
                            h
                        } else {
                            through(h, o)
                        }
                    }
                };
                assert_eq!(
                    image.get(px as u32, py as u32),
                    expected,
                    "scene {scene}, pixel ({px}, {py})"
                );
            }
        }
    }
}

#[test]
fn a_highlighted_item_can_keep_its_own_colour() {
    let wall = cuboid([0.0, 1.0, 0.0], [6.0, 2.0, 10.0]);
    let beam = cuboid([2.0, 5.0, 4.0], [9.0, 6.0, 6.0]);
    let items = [item(&beam, HIGHLIGHT_B, true), item(&wall, WALL, false)];
    let opts = RenderOptions {
        own_highlight: true,
        ..options(View::Front, false, true)
    };
    let image = render(&items, &opts);
    let blue = shade(HIGHLIGHT_B, TO_FRONT);
    let grey = dimmed(shade(WALL, TO_FRONT));
    assert_eq!(at(&image, 7.5, 5.0), blue, "not dimmed");
    assert_eq!(at(&image, 4.0, 5.0), through(blue, grey), "behind the wall");
    assert_eq!(at(&image, 4.0, 8.0), grey);
    // Without the option the colour is HIGHLIGHT, whatever the item's own colour is.
    let image = render(&items, &options(View::Front, false, true));
    assert_eq!(at(&image, 7.5, 5.0), shade(HIGHLIGHT, TO_FRONT));
    assert!(!RenderOptions::default().own_highlight);
}
