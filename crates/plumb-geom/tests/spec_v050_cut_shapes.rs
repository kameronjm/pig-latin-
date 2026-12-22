//! Acceptance tests for the cutter on whole polygons (v0.5.0, docs/ARCHITECTURE.md, "Openings
//! (v0.5.0)", the DIFFERENCE item and the profile item). Volumes are worked out by hand. A result
//! is closed when every side of a triangle is used once in each direction.

use plumb_geom::{cut_openings, item_mesh, triangulate_polygon, GeomOptions, Mesh};
use plumb_step::StepFile;
use std::collections::HashMap;
use std::f64::consts::PI;

type P = [f64; 3];

/// A box from `lo` to `hi`: 8 corners and 12 triangles turned outwards, so it is closed.
fn boxed(lo: P, hi: P) -> Mesh {
    let mut m = Mesh::new();
    // Corner k takes the x, y and z of bits 0, 1 and 2 of k.
    m.positions = (0..8)
        .map(|k| std::array::from_fn(|a| if ((k >> a) & 1) == 1 { hi[a] } else { lo[a] }))
        .collect();
    m.triangles = vec![
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6], // bottom, top
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3], // front, back
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5], // left, right
    ];
    m
}

/// Prism over a counter-clockwise polygon in xy, from z0 to z1, turned outwards.
fn prism(poly: &[[f64; 2]], z0: f64, z1: f64) -> Mesh {
    let n = poly.len() as u32;
    let mut m = Mesh::new();
    m.positions = poly.iter().map(|p| [p[0], p[1], z0]).collect();
    m.positions.extend(poly.iter().map(|p| [p[0], p[1], z1]));
    for t in triangulate_polygon(poly) {
        m.triangles.push([t[0], t[2], t[1]]);
        m.triangles.push([t[0] + n, t[1] + n, t[2] + n]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        m.triangles.push([i, j, j + n]);
        m.triangles.push([i, j + n, i + n]);
    }
    m
}

/// The mesh turned about the z axis by `degrees`.
fn turned(mut m: Mesh, degrees: f64) -> Mesh {
    let (s, c) = degrees.to_radians().sin_cos();
    for p in &mut m.positions {
        *p = [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]];
    }
    m
}

/// Volume as signed tetrahedra about `o`. A far `o` keeps the terms small, so that a model far from
/// the origin is measured to the same precision.
fn volume_about(m: &Mesh, o: P) -> f64 {
    let rel = |i: u32| -> P { std::array::from_fn(|k| m.positions[i as usize][k] - o[k]) };
    let mut sum = 0.0;
    for t in &m.triangles {
        let (a, b, c) = (rel(t[0]), rel(t[1]), rel(t[2]));
        sum += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    sum / 6.0
}

/// Whether every side is used once in each direction. Corners are compared by their bits, so a
/// corner that a file repeats still counts as one.
fn is_closed(m: &Mesh) -> bool {
    let key = |i: u32| m.positions[i as usize].map(|x| (x + 0.0).to_bits());
    let mut sides: HashMap<([u64; 3], [u64; 3]), i32> = HashMap::new();
    for t in &m.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            let (side, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
            *sides.entry(side).or_insert(0) += sign;
        }
    }
    sides.values().all(|&n| n == 0)
}

/// Volume of `body` without the boxes `holes`, all with sides along the axes: each cell between
/// their coordinates is inside or outside all of them.
fn volume_without(body: (P, P), holes: &[(P, P)]) -> f64 {
    let inside = |p: P, (lo, hi): (P, P)| (0..3).all(|k| p[k] > lo[k] && p[k] < hi[k]);
    let cuts: Vec<Vec<f64>> = (0..3)
        .map(|k| {
            let mut v: Vec<f64> = holes
                .iter()
                .chain([&body])
                .flat_map(|(lo, hi)| [lo[k], hi[k]])
                .collect();
            v.sort_by(f64::total_cmp);
            v
        })
        .collect();
    let mut sum = 0.0;
    for x in cuts[0].windows(2) {
        for y in cuts[1].windows(2) {
            for z in cuts[2].windows(2) {
                let (lo, hi) = ([x[0], y[0], z[0]], [x[1], y[1], z[1]]);
                let middle: P = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
                if inside(middle, body) && !holes.iter().any(|&h| inside(middle, h)) {
                    sum += (0..3).map(|k| hi[k] - lo[k]).product::<f64>();
                }
            }
        }
    }
    sum
}

/// The area of a triangle of a polygon, with the corners taken relative to the first.
fn area_of(corners: &[[f64; 2]], t: [u32; 3]) -> f64 {
    let [a, b, c] = t.map(|i| corners[i as usize]);
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
}

/// The wall: 4 x 1 x 3 m, x from -2 to 2, y from -0.5 to 0.5, z from 0 to 3, so 12 m3.
const WALL: &str = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCDIRECTION((0.,0.,1.));\n\
#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,1.);\n\
#11=IFCEXTRUDEDAREASOLID(#10,#2,#3,3.);\n";

/// Entities of a test file, numbered from 100 on, after `WALL`.
#[derive(Default)]
struct Ifc {
    text: String,
    last: u64,
}

impl Ifc {
    fn add(&mut self, body: &str) -> u64 {
        self.last = self.last.max(99) + 1;
        self.text += &format!("#{}={body};\n", self.last);
        self.last
    }
    /// A profile of `outline` with `holes` as voids. Points may repeat, and loops may close.
    fn profile(&mut self, outline: &[[f64; 2]], holes: &[&[[f64; 2]]]) -> u64 {
        let mut loops = Vec::new();
        for pts in std::iter::once(outline).chain(holes.iter().copied()) {
            let ids: Vec<String> = pts
                .iter()
                .map(|p| {
                    format!(
                        "#{}",
                        self.add(&format!("IFCCARTESIANPOINT(({:?},{:?}))", p[0], p[1]))
                    )
                })
                .collect();
            loops.push(format!(
                "#{}",
                self.add(&format!("IFCPOLYLINE(({}))", ids.join(",")))
            ));
        }
        let outer = loops.remove(0);
        if holes.is_empty() {
            return self.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,{outer})"));
        }
        self.add(&format!(
            "IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,{outer},({}))",
            loops.join(",")
        ))
    }
    /// A slot through the wall, x from `a` to `b`, z from -1 to 4 m.
    fn slot(&mut self, a: f64, b: f64) -> u64 {
        let point = self.add(&format!("IFCCARTESIANPOINT(({:?},0.,-1.))", (a + b) / 2.0));
        let place = self.add(&format!("IFCAXIS2PLACEMENT3D(#{point},$,$)"));
        let rect = self.add(&format!(
            "IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},2.)",
            b - a
        ));
        self.add(&format!("IFCEXTRUDEDAREASOLID(#{rect},#{place},#3,5.)"))
    }
}

/// Item `id` of a file with `WALL` and the DATA lines `data`.
fn item(data: &str, id: u64) -> Mesh {
    let text = format!("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{WALL}{data}ENDSEC;\nEND-ISO-10303-21;\n");
    let file = StepFile::parse(text.as_bytes()).expect("the test file parses");
    item_mesh(&file, id, &GeomOptions::default()).expect("the item has a mesh")
}

#[test]
fn forty_nested_openings_leave_the_slab_without_the_largest() {
    // Slab 10 x 10 x 1 m. The openings are squares, one inside the next, the largest 8.8 m wide:
    // 100 - 8.8 * 8.8 = 22.56 m3 is left.
    let slab = boxed([0.0; 3], [10.0, 10.0, 1.0]);
    let square = |i: usize| {
        let r = 0.5 + 0.1 * i as f64;
        boxed([5.0 - r, 5.0 - r, -1.0], [5.0 + r, 5.0 + r, 2.0])
    };
    let out = cut_openings(&slab, &(0..40).map(square).collect::<Vec<_>>());
    assert!((volume_about(&out, [0.0; 3]) - 22.56).abs() < 1e-9);
    assert!(is_closed(&out));
    // The largest one is cut first, and the others find nothing to take, so they add no faces.
    let alone = cut_openings(&slab, &[square(39)]);
    assert_eq!(out.triangles.len(), alone.triangles.len());
}

#[test]
fn sixty_openings_in_a_row_that_overlap_leave_a_closed_body_within_a_bound() {
    // Body 61 x 1 x 1 m; opening i spans x from i to i + 1.5 m, 0.6 m across. Together they span
    // x from 0 to 60.5 m: 60.5 * 0.6 = 36.3 m3 goes, 24.7 m3 is left.
    let body = boxed([0.0; 3], [61.0, 1.0, 1.0]);
    let openings: Vec<Mesh> = (0..60)
        .map(|i| boxed([i as f64, 0.2, -1.0], [i as f64 + 1.5, 0.8, 2.0]))
        .collect();
    let out = cut_openings(&body, &openings);
    assert!((volume_about(&out, [0.0; 3]) - 24.7).abs() < 1e-9);
    assert!(is_closed(&out));
    // The 120 x-planes of the openings cut 4 faces each and add 8 triangles per plane, and the 2
    // y-planes likewise; the 12 triangles of the body are the rest: 12 + 8 * 120 + 8 * 2 = 988.
    assert!(out.triangles.len() <= 988, "{}", out.triangles.len());
}

#[test]
fn a_cross_and_an_opening_over_a_corner_take_only_what_is_inside() {
    // Body 4 x 4 x 1 m, 16 m3. Bars of 2 x 1 m and 1 x 3 m cross in a 1 m square: their union is
    // 4 m2, not the sum 5 m2, so 12 m3 is left. A 2 x 2 m opening over the corner (3, 3) has 1 m2
    // inside the body: 15 m3 is left.
    let body = boxed([0.0; 3], [4.0, 4.0, 1.0]);
    let cross = [
        boxed([1.0, 1.5, -1.0], [3.0, 2.5, 2.0]),
        boxed([1.5, 0.5, -1.0], [2.5, 3.5, 2.0]),
    ];
    let out = cut_openings(&body, &cross);
    assert!((volume_about(&out, [0.0; 3]) - 12.0).abs() < 1e-9);
    assert!(is_closed(&out));
    let corner = cut_openings(&body, &[boxed([3.0, 3.0, -1.0], [5.0, 5.0, 2.0])]);
    assert!((volume_about(&corner, [0.0; 3]) - 15.0).abs() < 1e-9);
    assert!(is_closed(&corner));
}

#[test]
fn an_l_shaped_opening_with_a_corner_1e_6_beside_a_side_is_cut_out() {
    // The L has area 3 m2. Its corner (1, 1e-6) lies 1e-6 m inside the bottom side, which takes
    // off a triangle of 1e-6 m2, so the body keeps 13 + 1e-6 m3. The corner may also be snapped
    // onto the side, which moves it by less than the 5e-6 m rule allows: 13 m3. Both are accepted.
    let l = [
        [0.0, 0.0],
        [1.0, 1e-6],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let body = boxed([-1.0, -1.0, 0.0], [3.0, 3.0, 1.0]);
    let out = cut_openings(&body, &[prism(&l, -1.0, 2.0)]);
    assert!((volume_about(&out, [0.0; 3]) - 13.0).abs() <= 1.1e-6);
    assert!(is_closed(&out));
}

#[test]
fn a_window_as_thick_as_a_wall_turned_by_30_degrees_leaves_no_skin() {
    // Wall 4 x 0.3 x 3 m, 3.6 m3. A window 1 x 0.3 x 1 m, as thick as the wall, takes 0.3 m3 out:
    // 3.3 m3 is left. The same window 3e-6 m thinner on each side must also leave 3.3 m3, because
    // its faces move into the planes of the wall's faces (the 1e-5 m rule), and no skin is left.
    let wall = turned(boxed([0.0, 0.0, 0.0], [4.0, 0.3, 3.0]), 30.0);
    for (lo, hi) in [(0.0, 0.3), (3e-6, 0.3 - 3e-6)] {
        let window = turned(boxed([1.0, lo, 1.0], [2.0, hi, 2.0]), 30.0);
        let out = cut_openings(&wall, &[window]);
        assert!((volume_about(&out, [0.0; 3]) - 3.3).abs() < 1e-9);
        assert!(is_closed(&out));
    }
}

/// Cuts a frame as thick as a board out of it, so that only the opening of the frame is left: the box
/// from `lo` to `hi` (x, z) of a board from the origin to `size`. `off` lists the corners of the frame
/// that are not in the plane of their face, as in a file with rounded coordinates: of its outline (0)
/// or its opening (1) in front or of those behind (2, 3), which corner, and how far (m). What is left
/// must be closed, and all its sides together may be off by `near` (m), however the faces of the
/// frame are divided. Returns what is left each time.
fn check_frame(
    size: P,
    lo: [f64; 2],
    hi: [f64; 2],
    off: &[(usize, usize, f64)],
    near: f64,
) -> Vec<Mesh> {
    let around = |lo: [f64; 2], hi: [f64; 2], y: f64| {
        [
            [lo[0], y, lo[1]],
            [hi[0], y, lo[1]],
            [hi[0], y, hi[1]],
            [lo[0], y, hi[1]],
        ]
    };
    let whole = [size[0], size[2]];
    let mut rings: Vec<[P; 4]> = Vec::new();
    for y in [0.0, size[1]] {
        rings.extend([around([0.0; 2], whole, y), around(lo, hi, y)]);
    }
    for &(ring, corner, by) in off {
        rings[ring][corner][1] += by;
    }
    let board = boxed([0.0; 3], size);
    let [x, y, z] = [hi[0] - lo[0], size[1], hi[1] - lo[1]];
    let border = 2.0 * (x * y + y * z + z * x);
    // Which of the eight parts in front and behind are divided along their other diagonal.
    let cut = |other: u32| {
        let mut frame = Mesh::new();
        frame.positions = rings.concat();
        for k in 0..4 {
            let n = (k + 1) % 4;
            for (part, [a, b, c, d]) in [
                [k, n, 4 + n, 4 + k],
                [8 + n, 8 + k, 12 + k, 12 + n],
                [n, k, 8 + k, 8 + n],
                [4 + k, 4 + n, 12 + n, 12 + k],
            ]
            .into_iter()
            .enumerate()
            {
                let pair = if part < 2 && (other >> (4 * part + k)) & 1 == 1 {
                    [[a, b, d], [b, c, d]]
                } else {
                    [[a, b, c], [a, c, d]]
                };
                frame.triangles.extend(pair.map(|t| t.map(|i| i as u32)));
            }
        }
        assert!(is_closed(&frame) && frame.signed_volume() > 0.0);
        // Another triangle comes first every time.
        frame.triangles.rotate_left(other as usize % 32);
        let out = cut_openings(&board, &[frame]);
        let volume = out.signed_volume();
        assert!(is_closed(&out), "{other}: not closed, {volume}");
        assert!(
            (volume - x * y * z).abs() < near * border,
            "{other}: {volume}"
        );
        out
    };
    (0..256).step_by(5).map(cut).collect()
}

#[test]
fn a_frame_with_one_corner_off_its_plane_leaves_no_skin() {
    // One corner that is 2.3e-6 m off must not tilt the plane of the whole face, or a skin of the
    // board is left beside the opening.
    let (size, lo, hi) = ([3.75, 0.01, 3.25], [0.01, 0.09], [3.74, 3.235]);
    for out in check_frame(size, lo, hi, &[(3, 3, -2.3e-6)], 1e-6) {
        let bounds = out.aabb();
        for (found, expected) in [
            (bounds.min, [lo[0], 0.0, lo[1]]),
            (bounds.max, [hi[0], size[1], hi[1]]),
        ] {
            assert!(
                (0..3).all(|k| (found[k] - expected[k]).abs() < 1e-6),
                "{found:?} {expected:?}"
            );
        }
    }
}

#[test]
fn a_corner_moved_into_the_plane_of_a_board_takes_the_sides_that_meet_there_along() {
    // A corner of the frame that is 1e-5 m off is moved into the plane of the board. The sides that
    // meet there must follow, or a strip of the board beside the opening counts as outside the frame.
    let off = [(2, 1, 1e-5), (3, 1, -2e-5)];
    check_frame([1.5, 0.02, 1.0], [0.02, 0.03], [1.49, 0.99], &off, 2e-6);
}

#[test]
fn frames_with_corners_1e_5_to_2e_5_off_their_plane_leave_closed_bodies() {
    // The cracks beside such corners are as long as the board and take several rounds to close; the
    // sides of the last two cross each other.
    let one = [(1, 2, 2e-5)];
    check_frame([2.5, 0.02, 1.5], [0.03, 0.03], [2.49, 1.43], &one, 2e-6);
    let two = [(0, 2, 1e-5), (1, 2, 1e-5)];
    check_frame([1.0, 0.06, 1.5], [0.02, 0.01], [0.99, 1.49], &two, 2e-6);
    let two = [(0, 3, 2e-5), (1, 3, 2e-5)];
    check_frame([3.0, 0.04, 1.5], [0.01, 0.04], [2.99, 1.48], &two, 2e-6);
}

#[test]
fn a_frame_given_as_two_shells_leaves_its_core_unless_the_inner_one_reaches_out_of_the_outer_one() {
    // A frame 0.6 x 0.6 m around a core of 0.4 x 0.4 m, through a wall that is 0.2 m thick: a box, and
    // another one inside of it that is turned inwards. The wall is 1 m x 1 m.
    let (frame, core) = (0.6 * 0.6 * 0.2, 0.4 * 0.4 * 0.2);
    for (from, to, taken) in [
        (-0.05, 0.25, frame - core), // both end in the same planes
        (-0.03, 0.23, frame - core),
        (-0.05, 0.23, frame - core),
        (-0.10, 0.30, frame), // the inner one reaches out, so it is another box to cut out
    ] {
        for degrees in [0.0, 17.0, 90.0, 131.0] {
            for first in 0..12 {
                let mut inner = boxed([0.3, from, 0.3], [0.7, to, 0.7]);
                inner.triangles.iter_mut().for_each(|t| t.swap(1, 2));
                inner.triangles.rotate_left(first);
                let mut opening = boxed([0.2, -0.05, 0.2], [0.8, 0.25, 0.8]);
                opening.append(&inner);
                let wall = turned(boxed([0.0; 3], [1.0, 0.2, 1.0]), degrees);
                let out = cut_openings(&wall, &[turned(opening, degrees)]);
                let volume = out.signed_volume();
                assert!(
                    is_closed(&out) && (volume - (0.2 - taken)).abs() < 1e-9,
                    "from {from} to {to}, turned by {degrees}, triangle {first} first: {volume}"
                );
            }
        }
    }
}

#[test]
fn ifc_differences_in_a_chain_and_with_a_union_take_what_their_operands_take() {
    // Wall 12 m3. Five slots 3 m high and 1 m deep, 1.6 m wide in all: 4.8 m3 goes, 7.2 m3 is left.
    let mut ifc = Ifc::default();
    let mut last = 11;
    let slots = [
        (-1.8, -1.6),
        (-1.2, -0.9),
        (-0.5, 0.0),
        (0.3, 0.4),
        (1.0, 1.5),
    ];
    for (a, b) in slots {
        let slot = ifc.slot(a, b);
        last = ifc.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{last},#{slot})"));
    }
    let out = item(&ifc.text, last);
    assert!((out.signed_volume() - 7.2).abs() < 1e-9);
    assert!(is_closed(&out));
    // The slots from -1 to 0 m and from -0.5 to 0.5 m overlap, so their union is 1.5 m wide and
    // 7.5 m3 is left.
    let (a, b) = (ifc.slot(-1.0, 0.0), ifc.slot(-0.5, 0.5));
    let u = ifc.add(&format!("IFCBOOLEANRESULT(.UNION.,#{a},#{b})"));
    let d = ifc.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#11,#{u})"));
    let out = item(&ifc.text, d);
    assert!((out.signed_volume() - 7.5).abs() < 1e-9);
    assert!(is_closed(&out));
}

#[test]
fn sixty_random_boxes_taken_out_of_a_box_give_the_exact_volume_and_a_closed_surface() {
    // Body 6 x 4 x 3 m. Holes have sides along the axes, with corners on a half-metre grid, so
    // their faces often share planes.
    let (body_lo, body_hi) = ([0.0; 3], [6.0, 4.0, 3.0]);
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for case in 0..60 {
        let mut holes: Vec<(P, P)> = Vec::new();
        for _ in 0..1 + next(6) {
            let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
            for (k, size) in [6u64, 4, 3].into_iter().enumerate() {
                let steps = 2 * size + 3;
                let a = next(steps);
                let b = (a + 1 + next(steps - 1)) % steps; // never a
                lo[k] = a.min(b) as f64 * 0.5 - 0.5;
                hi[k] = a.max(b) as f64 * 0.5 - 0.5;
            }
            holes.push((lo, hi));
        }
        let openings: Vec<Mesh> = holes.iter().map(|&(lo, hi)| boxed(lo, hi)).collect();
        let out = cut_openings(&boxed(body_lo, body_hi), &openings);
        let got = volume_about(&out, [0.0; 3]);
        let want = volume_without((body_lo, body_hi), &holes);
        assert!((got - want).abs() < 1e-9, "case {case}: {got} != {want}");
        assert!(is_closed(&out), "case {case} is not closed");
    }
}

#[test]
fn the_same_cut_far_from_the_origin_gives_the_same_volume_and_a_closed_surface() {
    // Body 10 x 6 x 3 m, 180 m3, with a 3 m3 hole: 177 m3 is left. The body is placed 500 km and
    // 4,000 km from the origin, and the volume is measured from its corner.
    for far in [[3.0e5, 4.0e5, 0.0], [2.4e6, 3.2e6, 0.0]] {
        let p = |x: f64, y: f64, z: f64| -> P { [far[0] + x, far[1] + y, far[2] + z] };
        let body = boxed(p(0.0, 0.0, 0.0), p(10.0, 6.0, 3.0));
        let out = cut_openings(&body, &[boxed(p(2.0, 1.0, -1.0), p(3.0, 2.0, 4.0))]);
        let got = volume_about(&out, far);
        assert!((got - 177.0).abs() < 1e-6, "{far:?}: {got}");
        assert!(is_closed(&out), "{far:?} is not closed");
    }
}

#[test]
fn a_thirty_cornered_polygon_5000_km_out_has_28_triangles_of_its_area() {
    // Regular 30-gon of radius 1 m, centred 5,000 km out: 28 triangles, and area 30/2 * sin(2 pi/30)
    // = 15 sin(12 deg).
    let centre = [3.0e6, 4.0e6];
    let corners: Vec<[f64; 2]> = (0..30)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / 30.0;
            [centre[0] + t.cos(), centre[1] + t.sin()]
        })
        .collect();
    let tris = triangulate_polygon(&corners);
    assert_eq!(tris.len(), 28);
    let area: f64 = tris.iter().map(|&t| area_of(&corners, t)).sum();
    let want = 15.0 * (2.0 * PI / 30.0).sin();
    assert!((area - want).abs() < 1e-7, "{area} != {want}");
}

#[test]
fn a_sliver_5000_km_out_keeps_its_area() {
    // A triangle 1 m long and 1e-4 m high, 5,000 km out: one triangle, area 5e-5 m2. The corners
    // are rounded to about 1e-9 m there, which moves the area by less than 1e-9 m2.
    let at = [5.0e6, 4.0e6];
    let corners = [at, [at[0] + 1.0, at[1]], [at[0] + 0.5, at[1] + 1e-4]];
    let tris = triangulate_polygon(&corners);
    assert_eq!(tris.len(), 1);
    let area: f64 = tris.iter().map(|&t| area_of(&corners, t)).sum();
    assert!((area - 5e-5).abs() < 1e-8, "{area}");
}

#[test]
fn spikes_on_an_outline_and_a_hole_are_taken_off_with_a_repeated_and_a_middle_corner() {
    // Outline 4 x 2 m = 8 m2, with a spike out and back, a repeated corner and a corner in the
    // middle of the bottom side. Hole 1 m2 with a spike out and back. Both 1 m high: 8 m3 and 7 m3.
    let outline = [
        [0.0, 0.0],
        [2.0, 0.0],
        [4.0, 0.0],
        [4.0, 0.0],
        [4.0, 2.0],
        [2.0, 2.0],
        [2.0, 3.0],
        [2.0, 2.0],
        [0.0, 2.0],
        [0.0, 0.0],
    ];
    let hole = [
        [1.0, 0.5],
        [2.0, 0.5],
        [2.0, 1.5],
        [1.0, 1.5],
        [1.0, 1.0],
        [0.5, 1.0],
        [1.0, 1.0],
        [1.0, 0.5],
    ];
    let mut ifc = Ifc::default();
    let plain = ifc.profile(&outline, &[]);
    let plain = ifc.add(&format!("IFCEXTRUDEDAREASOLID(#{plain},#2,#3,1.)"));
    let voids = ifc.profile(&outline, &[&hole[..]]);
    let voids = ifc.add(&format!("IFCEXTRUDEDAREASOLID(#{voids},#2,#3,1.)"));
    let a = item(&ifc.text, plain);
    assert!((a.signed_volume() - 8.0).abs() < 1e-9);
    assert!(is_closed(&a));
    let b = item(&ifc.text, voids);
    assert!((b.signed_volume() - 7.0).abs() < 1e-9);
    assert!(is_closed(&b));
}

#[test]
fn openings_1e_5_apart_are_cut_out_one_after_the_other_and_leave_their_wall() {
    // Body 10 x 2 x 1 m, 20 m3. Openings 1 x 1 x 3 m: one from x 1 to 2, one from x 2 + 1e-5 to 3.
    // They are so close that they are taken out in separate rounds. The wall between them is
    // 1e-5 m thick: 20 - 1 - (1 - 1e-5) = 18 + 1e-5 m3 is left.
    let body = boxed([0.0; 3], [10.0, 2.0, 1.0]);
    let a = boxed([1.0, 0.5, -1.0], [2.0, 1.5, 2.0]);
    let b = boxed([2.0 + 1e-5, 0.5, -1.0], [3.0, 1.5, 2.0]);
    let out = cut_openings(&body, &[a, b]);
    assert!((volume_about(&out, [0.0; 3]) - (18.0 + 1e-5)).abs() < 1e-8);
    assert!(is_closed(&out));
    // Not worked out by hand: 116 triangles is the count this cutter gives here. Triangulating
    // the pieces after each round gives more (120), so this is a ceiling against that.
    assert!(out.triangles.len() <= 116, "{}", out.triangles.len());
}

#[test]
fn a_wall_rounded_to_four_decimals_and_turned_with_two_through_openings_is_within_one_percent() {
    // Wall 4 x 1 x 3 m turned by 17 degrees, corners rounded to 1e-4 m. Two openings go exactly
    // through it, taking 1 + 1.4 m3 of 12 m3: 9.6 m3.
    let round = |mut m: Mesh| {
        for x in m.positions.iter_mut().flatten() {
            *x = (*x * 1e4).round() / 1e4;
        }
        m
    };
    let body = round(turned(boxed([0.0, -0.5, 0.0], [4.0, 0.5, 3.0]), 17.0));
    let openings = [
        round(turned(boxed([1.0, -0.5, 1.0], [2.0, 0.5, 2.0]), 17.0)),
        round(turned(boxed([2.5, -0.5, 0.3], [3.2, 0.5, 2.3]), 17.0)),
    ];
    let out = cut_openings(&body, &openings);
    let (got, want) = (out.signed_volume(), 9.6);
    assert!((got - want).abs() <= 0.01 * want, "{got} != {want}");
    assert!(is_closed(&out));
}
