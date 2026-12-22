//! Acceptance suite for highlighted items that other items hide, for the two elements of a clash
//! and for see-through boxes (v0.5.0, docs/ARCHITECTURE.md, plumb-render). Expected pixels are
//! computed from the contract, not with the code under test.

use plumb_render::{
    render, render_with_boxes, Aabb, Image, Mesh, RenderItem, RenderOptions, Vec3, View, HIGHLIGHT,
    HIGHLIGHT_B, LIGHT,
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

/// The options of a picture of a clash: two colours of highlighted items.
fn clash_options(view: View, edges: bool) -> RenderOptions {
    RenderOptions {
        own_highlight: true,
        ..options(view, edges, true)
    }
}

/// The contract's mix of a see-through box `b` with the pixel `p` behind it.
fn veiled(b: [u8; 3], p: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|i| round(0.3 * f64::from(b[i]) + 0.7 * f64::from(p[i])))
}

#[test]
fn what_lies_inside_the_other_element_of_a_clash_shows_through_it() {
    let red = shade(HIGHLIGHT, TO_FRONT);
    let blue = shade(HIGHLIGHT_B, TO_FRONT);
    // A big box, and a small one that lies inside it: the whole small one shows.
    let big = cuboid([1.0, 1.0, 1.0], [9.0, 9.0, 9.0]);
    let small = cuboid([4.0, 4.0, 4.0], [6.0, 6.0, 6.0]);
    for (outer, inner) in [(HIGHLIGHT, HIGHLIGHT_B), (HIGHLIGHT_B, HIGHLIGHT)] {
        let items = [item(&big, outer, true), item(&small, inner, true)];
        let image = render(&items, &clash_options(View::Front, false));
        let (front, back) = if outer == HIGHLIGHT {
            (red, blue)
        } else {
            (blue, red)
        };
        assert_eq!(at(&image, 5.0, 5.0), through(back, front));
        assert_eq!(at(&image, 2.0, 5.0), front);
        // Without dimming nothing shows through.
        let opaque = RenderOptions {
            dim_others: false,
            ..clash_options(View::Front, false)
        };
        assert_eq!(at(&render(&items, &opaque), 5.0, 5.0), front);
        // Items of one colour are one element: no mix.
        let one = [item(&big, outer, true), item(&small, outer, true)];
        let image = render(&one, &clash_options(View::Front, false));
        assert_eq!(at(&image, 5.0, 5.0), front);
    }
    // A duct along x that goes through a beam along y, seen from the front: inside the beam it
    // shows; a duct that passes behind the beam does not.
    let beam = cuboid([4.0, 1.0, 3.0], [6.0, 9.0, 7.0]);
    let duct = cuboid([0.0, 4.0, 4.0], [10.0, 6.0, 6.0]);
    let behind = cuboid([0.0, 9.5, 4.0], [10.0, 9.8, 6.0]);
    for (pipe, expected) in [(&duct, through(red, blue)), (&behind, blue)] {
        let items = [item(pipe, HIGHLIGHT, true), item(&beam, HIGHLIGHT_B, true)];
        let image = render(&items, &clash_options(View::Front, false));
        assert_eq!(at(&image, 5.0, 5.0), expected);
        assert_eq!(at(&image, 5.0, 6.5), blue);
        assert_eq!(at(&image, 2.0, 5.0), red);
    }
}

#[test]
fn the_mix_of_a_clash_shows_through_a_wall_in_front_of_it() {
    let wall = cuboid([0.0, 0.0, 0.0], [10.0, 0.5, 10.0]);
    let big = cuboid([1.0, 1.0, 1.0], [9.0, 9.0, 9.0]);
    let small = cuboid([4.0, 4.0, 4.0], [6.0, 6.0, 6.0]);
    let items = [
        item(&small, HIGHLIGHT_B, true),
        item(&wall, WALL, false),
        item(&big, HIGHLIGHT, true),
    ];
    let image = render(&items, &clash_options(View::Front, false));
    let red = shade(HIGHLIGHT, TO_FRONT);
    let blue = shade(HIGHLIGHT_B, TO_FRONT);
    let grey = dimmed(shade(WALL, TO_FRONT));
    assert_eq!(at(&image, 5.0, 5.0), through(through(blue, red), grey));
    assert_eq!(at(&image, 2.0, 5.0), through(red, grey));
    assert_eq!(at(&image, 0.5, 5.0), grey);
}

#[test]
fn random_clashes_from_above_match_a_reference() {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let (mut mixed, mut covered) = (0, 0);
    for scene in 0..40 {
        // Tops and undersides at heights that all differ, in steps of 0.25 m.
        let mut heights: Vec<f64> = (0..20).map(|k| 0.25 + 0.25 * f64::from(k)).collect();
        for i in (1..heights.len()).rev() {
            heights.swap(i, next(i as u64 + 1) as usize);
        }
        let mut boxes = Vec::new();
        for k in 0..10usize {
            let (x, y) = (next(140), next(140));
            let (w, d) = (20 + next(100), 20 + next(100));
            let (p, q) = (heights[2 * k], heights[2 * k + 1]);
            let mesh = cuboid(
                [x as f64 / 20.0, y as f64 / 20.0, p.min(q)],
                [(x + w) as f64 / 20.0, (y + d) as f64 / 20.0, p.max(q)],
            );
            // Kind 0: another element; 1 and 2: the two elements of the clash.
            boxes.push((mesh, k % 3, p.min(q), p.max(q), [x, x + w, y, y + d]));
        }
        let turn = next(10) as usize;
        boxes.rotate_left(turn);
        let colors = [WALL, HIGHLIGHT, HIGHLIGHT_B];
        let items: Vec<RenderItem> = boxes
            .iter()
            .map(|b| item(&b.0, colors[b.1], b.1 > 0))
            .collect();
        let image = render(&items, &clash_options(View::Top, false));
        for py in 0..200u64 {
            for px in 0..200u64 {
                let row = 199 - py;
                let over: Vec<_> = boxes
                    .iter()
                    .filter(|b| (b.4[0]..b.4[1]).contains(&px) && (b.4[2]..b.4[3]).contains(&row))
                    .collect();
                // The highest top and the lowest underside of a kind above this pixel.
                let span = |kind: usize| {
                    let of = || over.iter().filter(|b| b.1 == kind);
                    let top = of().map(|b| b.3).max_by(f64::total_cmp)?;
                    let bottom = of().map(|b| b.2).min_by(f64::total_cmp)?;
                    Some((top, bottom, shade(colors[kind], UP)))
                };
                let marked = match (span(1), span(2)) {
                    (Some(a), Some(b)) => {
                        let (n, m) = if a.0 > b.0 { (a, b) } else { (b, a) };
                        let inside = m.0 > n.1;
                        mixed += usize::from(inside);
                        Some((n.0, if inside { through(m.2, n.2) } else { n.2 }))
                    }
                    (a, b) => a.or(b).map(|s| (s.0, s.2)),
                };
                let other = span(0).map(|s| (s.0, dimmed(s.2)));
                let expected = match (marked, other) {
                    (None, None) => [255; 3],
                    (None, Some((_, o))) => o,
                    (Some((_, h)), None) => h,
                    (Some((zh, h)), Some((zo, _))) if zh > zo => h,
                    (Some((_, h)), Some((_, o))) => {
                        covered += 1;
                        through(h, o)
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
    assert!(mixed > 10_000 && covered > 10_000, "{mixed} {covered}");
}

#[test]
fn a_see_through_box_does_not_hide_what_is_behind_it() {
    // From the front: a tree's box over x 0..6 in front of a beam over x 2..9, and one behind it.
    let tree = cuboid([0.0, 1.0, 0.0], [6.0, 2.0, 10.0]);
    let beam = cuboid([2.0, 5.0, 4.0], [9.0, 6.0, 6.0]);
    let far = cuboid([7.0, 8.0, 0.0], [10.0, 9.0, 10.0]);
    let green = [60, 180, 110];
    let items = [item(&beam, WALL, false)];
    let boxes = [item(&far, green, false), item(&tree, green, false)];
    let grey = shade(WALL, TO_FRONT);
    let leaf = shade(green, TO_FRONT);
    let image = render_with_boxes(&items, &boxes, &options(View::Front, false, false));
    assert_eq!(at(&image, 4.0, 5.0), veiled(leaf, grey), "through the box");
    assert_eq!(
        at(&image, 1.0, 5.0),
        veiled(leaf, [255; 3]),
        "the box alone"
    );
    assert_eq!(at(&image, 8.0, 5.0), grey, "in front of the other box");
    assert_eq!(at(&image, 8.0, 8.0), veiled(leaf, [255; 3]));
    assert_eq!(at(&image, 6.5, 8.0), [255; 3], "nothing");
    // The same for a highlighted item among dimmed ones: a box is not dimmed a second time.
    let wall = cuboid([0.0, 3.0, 0.0], [10.0, 4.0, 5.0]);
    let items = [item(&beam, WALL, true), item(&wall, WALL, false)];
    let image = render_with_boxes(&items, &boxes, &options(View::Front, false, true));
    let red = shade(HIGHLIGHT, TO_FRONT);
    assert_eq!(at(&image, 4.0, 5.5), veiled(leaf, red));
    assert_eq!(
        at(&image, 4.0, 4.5),
        veiled(leaf, through(red, dimmed(grey)))
    );
    assert_eq!(at(&image, 1.0, 2.0), veiled(leaf, dimmed(grey)));
}

#[test]
fn random_see_through_boxes_from_above_match_a_reference() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    for scene in 0..40 {
        let mut shapes = Vec::new();
        for k in 0..12u64 {
            let (x, y) = (next(180), next(180));
            let (w, d) = (5 + next(90), 5 + next(90));
            // Every third top is as high as the one before: a box that lies on a slab's face.
            let top = 1.0 + (k - u64::from(k % 3 == 2)) as f64 * 0.7;
            let mesh = cuboid(
                [x as f64 / 20.0, y as f64 / 20.0, 0.0],
                [(x + w) as f64 / 20.0, (y + d) as f64 / 20.0, top],
            );
            let color = [40 + 15 * k as u8, 90, 200 - 15 * k as u8];
            shapes.push((mesh, color, k % 2 == 0, top, [x, x + w, y, y + d]));
        }
        let turn = next(12) as usize;
        shapes.rotate_left(turn);
        let pick = |solid: bool| -> Vec<RenderItem> {
            shapes
                .iter()
                .filter(|s| s.2 == solid)
                .map(|s| item(&s.0, s.1, false))
                .collect()
        };
        let image = render_with_boxes(&pick(true), &pick(false), &options(View::Top, false, false));
        for py in 0..200u64 {
            for px in 0..200u64 {
                let row = 199 - py;
                let nearest = |solid: bool| {
                    shapes
                        .iter()
                        .filter(|s| s.2 == solid)
                        .filter(|s| {
                            (s.4[0]..s.4[1]).contains(&px) && (s.4[2]..s.4[3]).contains(&row)
                        })
                        .max_by(|a, b| a.3.total_cmp(&b.3))
                        .map(|s| (s.3, shade(s.1, UP)))
                };
                let (height, below) = nearest(true).unwrap_or((f64::NEG_INFINITY, [255; 3]));
                let expected = match nearest(false) {
                    Some((top, b)) if top >= height => veiled(b, below),
                    _ => below,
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
fn see_through_boxes_are_framed_and_can_be_absent() {
    let house = cuboid([0.0, 0.0, 0.0], [10.0, 8.0, 6.0]);
    let tree = cuboid([20.0, 0.0, 0.0], [30.0, 10.0, 12.0]);
    let solid = [item(&house, WALL, false)];
    let boxes = [item(&tree, WALL, false)];
    // Without lines: these reach half a pixel beyond the surfaces that the rule is about.
    let opts = |dim_others| RenderOptions {
        dim_others,
        edges: false,
        ..RenderOptions::default()
    };
    // No boxes: the picture of the items. No items: the boxes alone. The region is that of all.
    for dim in [false, true] {
        let (none, plain) = (render_with_boxes(&solid, &[], &opts(dim)), opts(dim));
        assert_eq!(none, render(&solid, &plain));
    }
    let both = render_with_boxes(&solid, &boxes, &opts(false));
    let opaque = render(&[solid[0], boxes[0]], &opts(false));
    let drawn = |image: &Image| -> Vec<bool> {
        let white = |p: &[u8]| p != [255; 3];
        image.pixels.chunks_exact(3).map(white).collect()
    };
    assert_eq!(drawn(&both), drawn(&opaque));
    assert_ne!(both, opaque);
    let alone = render_with_boxes(&[], &boxes, &opts(false));
    let opaque = render(&boxes, &opts(false));
    assert_eq!(drawn(&alone), drawn(&opaque));
    for (a, b) in alone
        .pixels
        .chunks_exact(3)
        .zip(opaque.pixels.chunks_exact(3))
    {
        let (a, b) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
        assert_eq!(
            a,
            if b == [255; 3] {
                b
            } else {
                veiled(b, [255; 3])
            }
        );
    }
}
