//! Acceptance tests for `cut_openings` (v0.5.0, docs/ARCHITECTURE.md, plumb-geom).
//!
//! Expected volumes are worked out by hand from the boxes. Membership is checked on a fixed grid
//! of pseudo-random points: a point is inside the result when a ray from it crosses the result an
//! odd number of times, and that must equal "inside the body and outside every opening", which the
//! test decides with its own box and polygon predicates.

use plumb_geom::{cut_openings, triangulate_polygon, Mesh};
use std::time::Instant;

type P = [f64; 3];

/// Box from `lo` to `hi` with `n` x `n` quads on each face. Outward-oriented. Faces do not share
/// corners, so the mesh is not welded (the cut must cope with that).
fn grid_box(lo: P, hi: P, n: usize) -> Mesh {
    let mut m = Mesh::new();
    for a in 0..3 {
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        for side in [0usize, 1] {
            let point = |i: usize, j: usize| -> P {
                let mut p = [0.0; 3];
                p[a] = if side == 1 { hi[a] } else { lo[a] };
                p[u] = lo[u] + (hi[u] - lo[u]) * i as f64 / n as f64;
                p[v] = lo[v] + (hi[v] - lo[v]) * j as f64 / n as f64;
                p
            };
            let first = m.positions.len() as u32;
            for j in 0..=n {
                for i in 0..=n {
                    m.positions.push(point(i, j));
                }
            }
            let at = |i: usize, j: usize| first + (j * (n + 1) + i) as u32;
            for j in 0..n {
                for i in 0..n {
                    let (c00, c10, c11, c01) =
                        (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                    let (t1, t2) = ([c00, c10, c11], [c00, c11, c01]);
                    if side == 1 {
                        m.triangles.push(t1);
                        m.triangles.push(t2);
                    } else {
                        m.triangles.push([t1[0], t1[2], t1[1]]);
                        m.triangles.push([t2[0], t2[2], t2[1]]);
                    }
                }
            }
        }
    }
    m
}

/// Prism over a counter-clockwise polygon in xy, from z0 to z1, outward-oriented.
fn prism(poly: &[[f64; 2]], z0: f64, z1: f64) -> Mesh {
    let n = poly.len() as u32;
    let mut m = Mesh::new();
    for p in poly {
        m.positions.push([p[0], p[1], z0]);
    }
    for p in poly {
        m.positions.push([p[0], p[1], z1]);
    }
    for t in triangulate_polygon(poly) {
        m.triangles.push([t[0], t[2], t[1]]); // bottom cap, turned down
        m.triangles.push([t[0] + n, t[1] + n, t[2] + n]); // top cap, turned up
    }
    for i in 0..n {
        let j = (i + 1) % n;
        m.triangles.push([i, j, j + n]);
        m.triangles.push([i, j + n, i + n]);
    }
    m
}

fn append(a: &mut Mesh, b: &Mesh) {
    let off = a.positions.len() as u32;
    a.positions.extend(b.positions.iter().copied());
    a.triangles.extend(
        b.triangles
            .iter()
            .map(|t| [t[0] + off, t[1] + off, t[2] + off]),
    );
}

/// Volume of a closed mesh as the sum of signed tetrahedra about the origin.
fn volume(m: &Mesh) -> f64 {
    m.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = [
                m.positions[t[0] as usize],
                m.positions[t[1] as usize],
                m.positions[t[2] as usize],
            ];
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Crossings of the ray from p along a fixed direction with the triangles of m (Moller-Trumbore).
fn crossings(m: &Mesh, p: P) -> usize {
    let dir: P = [0.2716, 0.6247, 0.7317];
    let sub = |a: P, b: P| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: P, b: P| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: P, b: P| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let mut count = 0;
    for t in &m.triangles {
        let a = m.positions[t[0] as usize];
        let e1 = sub(m.positions[t[1] as usize], a);
        let e2 = sub(m.positions[t[2] as usize], a);
        let h = cross(dir, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-15 {
            continue;
        }
        let s = sub(p, a);
        let u = dot(s, h) / det;
        let q = cross(s, e1);
        let v = dot(dir, q) / det;
        let t_hit = dot(e2, q) / det;
        if (0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && t_hit > 0.0 {
            count += 1;
        }
    }
    count
}

/// Deterministic pseudo-random points in the box lo..hi.
fn samples(lo: P, hi: P, count: usize) -> Vec<P> {
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..count)
        .map(|_| {
            [
                lo[0] + (hi[0] - lo[0]) * next(),
                lo[1] + (hi[1] - lo[1]) * next(),
                lo[2] + (hi[2] - lo[2]) * next(),
            ]
        })
        .collect()
}

/// Checks that the result encloses exactly the points that `expected` says are inside.
fn assert_membership(result: &Mesh, expected: impl Fn(P) -> bool, lo: P, hi: P) {
    let mut wrong = 0;
    for p in samples(lo, hi, 4000) {
        if (crossings(result, p) % 2 == 1) != expected(p) {
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "points on the wrong side of the result surface");
}

fn in_box(p: P, lo: P, hi: P) -> bool {
    (0..3).all(|k| p[k] > lo[k] && p[k] < hi[k])
}

/// Every side of the mesh belongs to two triangles that run along it in opposite directions.
fn is_closed(m: &Mesh) -> bool {
    let mut sides = std::collections::HashMap::new();
    for t in &m.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *sides.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
        }
    }
    sides.values().all(|&count| count == 0)
}

fn assert_volume(result: &Mesh, expected: f64) {
    let v = volume(result);
    assert!(
        (v - expected).abs() <= 1e-6 * expected.abs().max(1e-12),
        "volume {v} but expected {expected}"
    );
}

#[test]
fn hole_inside_body() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let hole = grid_box([1.0, 1.0, 0.5], [2.0, 2.0, 1.5], 1);
    let out = cut_openings(&body, &[hole]);
    assert_volume(&out, 24.0 - 1.0);
    assert_eq!(
        out.triangles.len(),
        24,
        "outer faces plus the walls of the hole"
    );
    assert_membership(
        &out,
        |p| in_box(p, [0.0; 3], [4.0, 3.0, 2.0]) && !in_box(p, [1.0, 1.0, 0.5], [2.0, 2.0, 1.5]),
        [0.0; 3],
        [4.0, 3.0, 2.0],
    );
}

#[test]
fn opening_reaches_over_the_body_edge() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let open = grid_box([3.0, 1.0, -1.0], [5.0, 2.0, 1.0], 1);
    let out = cut_openings(&body, &[open]);
    // Only [3,4] x [1,2] x [0,1] of the opening is inside the body.
    assert_volume(&out, 24.0 - 1.0);
    assert_membership(
        &out,
        |p| in_box(p, [0.0; 3], [4.0, 3.0, 2.0]) && !in_box(p, [3.0, 1.0, -1.0], [5.0, 2.0, 1.0]),
        [-0.5, -0.5, -0.5],
        [4.5, 3.5, 2.5],
    );
}

#[test]
fn overlapping_openings() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let a = grid_box([1.0, 1.0, 0.5], [2.0, 2.0, 1.5], 1);
    let b = grid_box([1.5, 1.0, 0.5], [2.5, 2.0, 1.5], 1);
    let out = cut_openings(&body, &[a, b]);
    // The union is [1, 2.5] x [1, 2] x [0.5, 1.5]: 1.5 cubic metres.
    assert_volume(&out, 24.0 - 1.5);
    assert_membership(
        &out,
        |p| {
            in_box(p, [0.0; 3], [4.0, 3.0, 2.0])
                && !in_box(p, [1.0, 1.0, 0.5], [2.0, 2.0, 1.5])
                && !in_box(p, [1.5, 1.0, 0.5], [2.5, 2.0, 1.5])
        },
        [0.0; 3],
        [4.0, 3.0, 2.0],
    );
}

#[test]
fn pockets_of_one_depth_each_inside_the_next_leave_the_faces_of_the_largest() {
    let body = grid_box([0.0; 3], [4.0, 4.0, 1.0], 1);
    let pocket = |k: usize| {
        let half = 0.1 + 0.02 * k as f64;
        let (lo, hi) = (2.0 - half, 2.0 + half);
        grid_box([lo, lo, 0.2], [hi, hi, 0.8], 1)
    };
    let growing: Vec<Mesh> = (0..60).map(pocket).collect();
    let shrinking: Vec<Mesh> = growing.iter().rev().cloned().collect();
    // Some of the small ones before the large ones, and others after them.
    let mixed: Vec<Mesh> = (0..60).map(|k| pocket(k * 37 % 60)).collect();
    // The largest is 2 * (0.1 + 0.02 * 59) = 2.56 wide and 0.6 high, and inside of the body: 16 -
    // 2.56 * 2.56 * 0.6.
    for openings in [&growing, &shrinking, &mixed] {
        let out = cut_openings(&body, openings);
        assert_volume(&out, 16.0 - 2.56 * 2.56 * 0.6);
        assert_eq!(out.triangles.len(), 12 + 12, "two boxes, one in the other");
    }
}

#[test]
fn opening_cuts_body_in_two() {
    let body = grid_box([0.0; 3], [4.0, 1.0, 1.0], 1);
    let open = grid_box([1.5, -1.0, -1.0], [2.5, 2.0, 2.0], 1);
    let out = cut_openings(&body, &[open]);
    assert_volume(&out, 4.0 - 1.0);
    assert_membership(
        &out,
        |p| in_box(p, [0.0; 3], [4.0, 1.0, 1.0]) && !in_box(p, [1.5, -1.0, -1.0], [2.5, 2.0, 2.0]),
        [-0.2, -0.2, -0.2],
        [4.2, 1.2, 1.2],
    );
}

#[test]
fn opening_takes_all_of_the_body() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let open = grid_box([-1.0; 3], [5.0, 4.0, 3.0], 1);
    let out = cut_openings(&body, &[open]);
    assert!(out.triangles.is_empty(), "nothing is left");
}

#[test]
fn openings_that_only_touch_leave_the_body_as_it_was() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 2);
    let side = grid_box([4.0, 0.0, 0.0], [5.0, 3.0, 2.0], 2);
    let other_side = grid_box([-1.0, 0.0, 0.0], [0.0, 3.0, 2.0], 2);
    let top = grid_box([0.0, 0.0, 2.0], [4.0, 3.0, 3.0], 2);
    let out = cut_openings(&body, &[side, other_side, top]);
    assert_eq!(out.positions, body.positions);
    assert_eq!(out.triangles, body.triangles);
}

#[test]
fn no_opening_gives_the_body() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 3);
    let out = cut_openings(&body, &[]);
    assert_eq!(out.positions, body.positions);
    assert_eq!(out.triangles, body.triangles);
}

#[test]
fn opening_exactly_as_thick_as_the_wall_leaves_no_skin() {
    let wall = grid_box([0.0, 0.0, 0.0], [4.0, 0.2, 3.0], 1);
    let hole = grid_box([1.0, 0.0, 1.0], [2.0, 0.2, 2.0], 1);
    let out = cut_openings(&wall, &[hole]);
    assert_volume(&out, 2.4 - 0.2);
    assert_membership(
        &out,
        |p| in_box(p, [0.0; 3], [4.0, 0.2, 3.0]) && !in_box(p, [1.0, 0.0, 1.0], [2.0, 0.2, 2.0]),
        [-0.1, -0.1, -0.1],
        [4.1, 0.3, 3.1],
    );
}

#[test]
fn notch_open_at_the_top_of_a_thin_wall() {
    let wall = grid_box([0.0, 0.0, 0.0], [4.0, 0.2, 3.0], 1);
    let notch = grid_box([1.0, 0.0, 2.0], [2.0, 0.2, 4.0], 1);
    let out = cut_openings(&wall, &[notch]);
    assert_volume(&out, 2.4 - 0.2);
    assert_membership(
        &out,
        |p| in_box(p, [0.0; 3], [4.0, 0.2, 3.0]) && !in_box(p, [1.0, 0.0, 2.0], [2.0, 0.2, 4.0]),
        [-0.1, -0.1, -0.1],
        [4.1, 0.3, 3.1],
    );
}

#[test]
fn far_triangles_keep_their_vertices() {
    let mut body = grid_box([0.0; 3], [4.0; 3], 1);
    let far = grid_box([10.0; 3], [11.0; 3], 2);
    append(&mut body, &far);
    let hole = grid_box([1.0, 1.0, 1.0], [2.0, 2.0, 2.0], 1);
    let out = cut_openings(&body, &[hole]);
    let coords = |m: &Mesh| -> Vec<[P; 3]> {
        m.triangles
            .iter()
            .map(|t| {
                [
                    m.positions[t[0] as usize],
                    m.positions[t[1] as usize],
                    m.positions[t[2] as usize],
                ]
            })
            .collect()
    };
    let got = coords(&out);
    for t in coords(&far) {
        assert!(
            got.contains(&t),
            "triangle {t:?} of the far box lost or moved"
        );
    }
}

#[test]
fn points_that_are_the_same_are_one_vertex() {
    let body = grid_box([0.0; 3], [4.0, 0.2, 3.0], 2);
    let hole = grid_box([1.0, 0.0, 1.0], [2.0, 0.2, 2.0], 2);
    let out = cut_openings(&body, &[hole]);
    for (i, a) in out.positions.iter().enumerate() {
        for b in &out.positions[i + 1..] {
            let d: f64 = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum();
            assert!(d > 1e-18, "two vertices at the same place");
        }
    }
    for t in &out.triangles {
        assert!(
            t[0] != t[1] && t[1] != t[2] && t[0] != t[2],
            "degenerate triangle"
        );
    }
}

#[test]
fn an_open_box_is_skipped() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let mut open_top = grid_box([1.0, 1.0, 0.5], [2.0, 2.0, 1.5], 1);
    open_top.triangles.truncate(10); // drop the two triangles of the top face
    let out = cut_openings(&body, &[open_top]);
    assert_eq!(out.triangles, body.triangles);
    assert_eq!(out.positions, body.positions);
}

/// The outline of an L: 1 x 1 without its upper right quarter.
fn l_outline(x: f64, y: f64) -> Vec<[f64; 2]> {
    let corners = [
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 0.5],
        [0.5, 0.5],
        [0.5, 1.0],
        [0.0, 1.0],
    ];
    corners.iter().map(|c| [x + c[0], y + c[1]]).collect()
}

#[test]
fn an_opening_of_parts_that_touch_is_cut() {
    // An L of two boxes that share a face, then three boxes around one edge, then two that only
    // share an edge or a corner: each box is a part of its own.
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let l = [
        ([1.0, 0.5, 0.0], [2.0, 1.0, 2.0]),
        ([1.0, 1.0, 0.0], [1.5, 2.0, 2.0]),
    ];
    let corner = [
        ([1.0, 1.0, 0.5], [2.0, 2.0, 1.5]),
        ([2.0, 1.0, 0.5], [3.0, 2.0, 1.5]),
        ([2.0, 2.0, 0.5], [3.0, 2.5, 1.5]),
    ];
    let edge = [
        ([1.0, 1.0, 0.5], [2.0, 2.0, 1.5]),
        ([2.0, 2.0, 0.5], [3.0, 2.5, 1.5]),
    ];
    let point = [
        ([1.0, 1.0, 0.5], [2.0, 2.0, 1.0]),
        ([2.0, 2.0, 1.0], [3.0, 2.5, 1.5]),
    ];
    for (boxes, volume) in [
        (&l[..], 1.0 + 1.0),
        (&corner[..], 1.0 + 1.0 + 0.5),
        (&edge[..], 1.0 + 0.5),
        (&point[..], 0.5 + 0.25),
    ] {
        for n in [1, 2] {
            let mut opening = Mesh::new();
            for (lo, hi) in boxes {
                append(&mut opening, &grid_box(*lo, *hi, n));
            }
            let out = cut_openings(&body, &[opening]);
            assert_volume(&out, 24.0 - volume);
            assert!(is_closed(&out));
        }
    }
}

#[test]
fn a_prism_over_any_outline_is_cut() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    // An L-shaped prism is not convex, but it is a prism: 0.75 x 0.5 goes away, inside the body.
    let l = prism(&l_outline(0.5, 0.5), 0.25, 0.75);
    let out = cut_openings(&body, std::slice::from_ref(&l));
    assert_volume(&out, 24.0 - 0.375);
    assert!(is_closed(&out));
    let in_l = |p: P| {
        in_box(p, [0.5, 0.5, 0.25], [1.5, 1.5, 0.75]) && !in_box(p, [1.0, 1.0, 0.0], [9.0; 3])
    };
    let whole = |p: P| in_box(p, [0.0; 3], [4.0, 3.0, 2.0]);
    assert_membership(&out, |p| whole(p) && !in_l(p), [-0.5; 3], [4.5, 3.5, 2.5]);

    // Through the body, turned and leaning: the volume that goes is the area times the thickness.
    let mut leaning = prism(&l_outline(1.0, 1.0), -1.0, 3.0);
    for p in &mut leaning.positions {
        p[0] += 0.2 * p[2];
    }
    let out = cut_openings(&body, &[leaning]);
    assert_volume(&out, 24.0 - 0.75 * 2.0);
    assert!(is_closed(&out));

    // With a corner of its top lifted it is no prism any more, but still a closed solid.
    let mut slanted = prism(&l_outline(0.5, 0.5), 0.25, 0.75);
    let top = slanted.positions.len() / 2;
    slanted.positions[top][2] += 0.2;
    let volume = slanted.signed_volume();
    assert!(volume > 0.375 + 1e-3);
    let out = cut_openings(&body, &[slanted]);
    assert_volume(&out, 24.0 - volume);
    assert!(is_closed(&out));
}

/// The volume of a box without other boxes, all with sides along the axes: the space between all
/// their coordinates is made of small boxes, each of which is inside or outside of all of them.
fn volume_without(body: (P, P), holes: &[(P, P)]) -> f64 {
    let cuts: Vec<Vec<f64>> = (0..3)
        .map(|k| {
            let all = holes.iter().chain([&body]);
            let mut values: Vec<f64> = all.flat_map(|(lo, hi)| [lo[k], hi[k]]).collect();
            values.sort_by(f64::total_cmp);
            values
        })
        .collect();
    let mut sum = 0.0;
    for x in cuts[0].windows(2) {
        for y in cuts[1].windows(2) {
            for z in cuts[2].windows(2) {
                let (lo, hi) = ([x[0], y[0], z[0]], [x[1], y[1], z[1]]);
                let middle: P = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
                if in_box(middle, body.0, body.1) && !holes.iter().any(|h| in_box(middle, h.0, h.1))
                {
                    sum += (0..3).map(|k| hi[k] - lo[k]).product::<f64>();
                }
            }
        }
    }
    sum
}

/// Cuts 1 to 5 boxes at a time out of a wall and checks the volume that is left. The boxes are on a
/// coarse grid, so that their faces often lie in one plane, except for the offsets in `off`; then
/// everything is turned. Returns how many of the results are not closed.
fn cut_random_boxes(cases: usize, off: &[f64], tolerance: f64) -> usize {
    let mut open = 0;
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let size = [3.0, 0.5, 2.5];
    for case in 0..cases {
        let mut holes: Vec<(P, P)> = Vec::new();
        for _ in 0..1 + (random() * 5.0) as usize {
            let mut lo = [0.0; 3];
            let mut hi = [0.0; 3];
            for k in 0..3 {
                loop {
                    let mut ends = [0.0; 2];
                    for end in &mut ends {
                        let grid = ((random() * 9.0).floor() - 1.0) / 7.0 * size[k];
                        *end = grid + off[(random() * off.len() as f64) as usize];
                    }
                    if (ends[0] - ends[1]).abs() > 1e-3 {
                        lo[k] = ends[0].min(ends[1]);
                        hi[k] = ends[0].max(ends[1]);
                        break;
                    }
                }
            }
            holes.push((lo, hi));
        }
        let (s, c) = (random() * 6.0).sin_cos();
        let (t, d) = (random() * 6.0).sin_cos();
        let turned = |mut m: Mesh| {
            for p in &mut m.positions {
                let q = [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]];
                *p = [q[0] + 40.0, d * q[1] - t * q[2] - 7.0, t * q[1] + d * q[2]];
            }
            m
        };
        let body = turned(grid_box([0.0; 3], size, 1));
        let openings: Vec<Mesh> = holes
            .iter()
            .map(|(lo, hi)| turned(grid_box(*lo, *hi, 1)))
            .collect();
        let result = cut_openings(&body, &openings);
        let (got, want) = (volume(&result), volume_without(([0.0; 3], size), &holes));
        assert!(
            (got - want).abs() < tolerance,
            "case {case}: {got} != {want}"
        );
        // The body has corners of its own on each face, and stays so when nothing is taken away.
        let same = result.triangles == body.triangles;
        open += usize::from(!same && !is_closed(&result));
    }
    open
}

#[test]
fn turned_openings_that_overlap_and_touch_leave_a_closed_surface() {
    assert_eq!(cut_random_boxes(1500, &[0.0], 1e-9), 0);
}

#[test]
fn faces_that_miss_each_other_by_a_micrometre_are_cut_right() {
    // As in a file with six decimals. A face within a micrometre of another counts as in its plane,
    // so a skin of that thickness over the whole surface may come or go. A crack of that size may
    // stay in a few.
    let off = [0.0, 0.0, 0.0, 1e-6, -1e-6, 3e-6, -3e-6];
    let open = cut_random_boxes(1500, &off, 1e-4);
    assert!(open < 15, "{open} are not closed");
}

#[test]
fn part_with_a_non_finite_corner_is_skipped_and_the_rest_is_cut() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let mut bad = grid_box([0.5, 0.5, 0.5], [1.0, 1.0, 1.0], 1);
    bad.positions[0][0] = f64::NAN;
    let good = grid_box([2.0, 1.0, 0.5], [3.0, 2.0, 1.5], 1);
    let out = cut_openings(&body, &[bad, good]);
    assert_volume(&out, 24.0 - 1.0);
}

#[test]
fn two_separate_parts_in_one_mesh_are_both_cut() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let mut both = grid_box([1.0, 1.0, 0.5], [2.0, 2.0, 1.5], 1);
    append(&mut both, &grid_box([2.5, 1.0, 0.5], [3.0, 2.0, 1.5], 1));
    let out = cut_openings(&body, &[both]);
    assert_volume(&out, 24.0 - 1.0 - 0.5);
}

#[test]
fn box_crossing_the_inner_corner_of_an_l_body() {
    let l_poly = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let body = prism(&l_poly, 0.0, 1.0);
    assert!(
        volume(&body) > 2.99 && volume(&body) < 3.01,
        "the L has area 3"
    );
    let hole = grid_box([0.5, 0.5, 0.25], [1.5, 1.5, 0.75], 1);
    let out = cut_openings(&body, &[hole]);
    // The part of the box inside the L is [0.5,1.5] x [0.5,1] and [0.5,1] x [1,1.5]: area 0.75.
    assert_volume(&out, 3.0 - 0.75 * 0.5);
    let in_l = |x: f64, y: f64| {
        (x > 0.0 && x < 2.0 && y > 0.0 && y < 1.0) || (x > 0.0 && x < 1.0 && y > 0.0 && y < 2.0)
    };
    assert_membership(
        &out,
        |p| {
            in_l(p[0], p[1])
                && (p[2] > 0.0 && p[2] < 1.0)
                && !in_box(p, [0.5, 0.5, 0.25], [1.5, 1.5, 0.75])
        },
        [-0.2, -0.2, -0.2],
        [2.2, 2.2, 1.2],
    );
}

#[test]
fn same_input_same_output() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 3);
    let holes = [
        grid_box([1.0, 1.0, 0.5], [2.0, 2.0, 1.5], 2),
        grid_box([1.5, 1.0, 0.5], [2.5, 2.0, 1.5], 1),
    ];
    let a = cut_openings(&body, &holes);
    let b = cut_openings(&body, &holes);
    assert_eq!(a.positions, b.positions);
    assert_eq!(a.triangles, b.triangles);
}

#[test]
fn body_of_ten_thousand_triangles_with_fifty_openings_is_fast() {
    let body = grid_box([0.0; 3], [10.0; 3], 29);
    assert!(body.triangles.len() >= 10_000);
    let mut holes = Vec::new();
    for i in 0..7 {
        for j in 0..7 {
            let x = 0.8 + 1.2 * i as f64;
            let y = 0.8 + 1.2 * j as f64;
            holes.push(grid_box([x, y, 4.0], [x + 0.4, y + 0.4, 4.4], 1));
        }
    }
    holes.push(grid_box([9.0, 9.0, 4.0], [9.4, 9.4, 4.4], 1));
    assert_eq!(holes.len(), 50);
    // Other tests and programs can hold up a run, so there are several.
    let limit = std::time::Duration::from_millis(if cfg!(debug_assertions) { 5000 } else { 50 });
    let mut best = std::time::Duration::MAX;
    for _ in 0..40 {
        let start = Instant::now();
        let out = cut_openings(&body, &holes);
        best = best.min(start.elapsed());
        assert_volume(&out, 1000.0 - 50.0 * 0.064);
        if best < limit {
            break;
        }
    }
    assert!(best < limit, "took {best:?}");
}

/// The mesh turned about two axes and moved, so that no face is parallel to an axis.
fn turned(m: &Mesh) -> Mesh {
    let ((s, c), (u, w)) = (0.63f64.sin_cos(), 0.41f64.sin_cos());
    let mut out = m.clone();
    for p in &mut out.positions {
        let [x, y, z] = *p;
        let (x, y) = (c * x - s * y, s * x + c * y);
        *p = [x + 3.0, w * y - u * z - 7.0, u * y + w * z + 2.0];
    }
    out
}

/// A star with `n` tips between two circles, counter-clockwise.
fn star(n: usize, middle: [f64; 2], outer: f64, inner: f64) -> Vec<[f64; 2]> {
    (0..2 * n)
        .map(|k| {
            let r = if k % 2 == 0 { outer } else { inner };
            let (s, c) = (std::f64::consts::PI * k as f64 / n as f64).sin_cos();
            [middle[0] + r * c, middle[1] + r * s]
        })
        .collect()
}

fn area(poly: &[[f64; 2]]) -> f64 {
    let next = |i: usize| poly[(i + 1) % poly.len()];
    let twice = |(i, p): (usize, &[f64; 2])| p[0] * next(i)[1] - next(i)[0] * p[1];
    poly.iter().enumerate().map(twice).sum::<f64>() / 2.0
}

#[test]
fn an_opening_of_any_shape_is_cut() {
    // A frame around a core, a star that ends in a point, and a box with a notch that is not as
    // deep: none is convex, and none is a prism.
    let body = grid_box([0.0; 3], [10.0, 4.0, 3.0], 2);
    let whole = 10.0 * 4.0 * 3.0;
    let frame = cut_openings(
        &grid_box([0.5, 0.5, 0.5], [2.5, 3.5, 2.5], 1),
        &[grid_box([1.0, 1.0, 1.0], [2.0, 3.0, 2.0], 1)],
    );
    let outline = star(7, [5.0, 2.0], 1.5, 0.6);
    let mut cone = prism(&outline, 0.5, 2.5);
    for k in outline.len()..2 * outline.len() {
        cone.positions[k] = [5.1, 2.1, 2.5];
    }
    let notched = cut_openings(
        &grid_box([7.5, 0.5, 0.5], [9.5, 3.5, 2.0], 1),
        &[grid_box([8.0, 1.0, 1.0], [9.0, 4.0, 3.0], 1)],
    );
    let taken = [
        (&frame, 2.0 * 3.0 * 2.0 - 1.0 * 2.0 * 1.0),
        (&cone, area(&outline) * 2.0 / 3.0),
        (&notched, 2.0 * 3.0 * 1.5 - 1.0 * 2.5 * 1.0),
    ];
    for (opening, volume) in taken {
        for (body, opening) in [
            (body.clone(), opening.clone()),
            (turned(&body), turned(opening)),
        ] {
            let out = cut_openings(&body, std::slice::from_ref(&opening));
            assert_volume(&out, whole - volume);
            assert!(is_closed(&out));
        }
    }
    let openings = [frame, cone, notched];
    let out = cut_openings(&body, &openings);
    assert_volume(&out, whole - taken_together());
    let core = |p: P| in_box(p, [1.0; 3], [2.0, 3.0, 2.0]);
    let solid = |p: P| {
        let frame = in_box(p, [0.5; 3], [2.5, 3.5, 2.5]) && !core(p);
        let notch = in_box(p, [8.0, 1.0, 1.0], [9.0, 4.0, 3.0]);
        let box_ = in_box(p, [7.5, 0.5, 0.5], [9.5, 3.5, 2.0]) && !notch;
        in_box(p, [0.0; 3], [10.0, 4.0, 3.0])
            && !frame
            && !box_
            && crossings(&openings[1], p).is_multiple_of(2)
    };
    assert_membership(&out, solid, [-0.5; 3], [10.5, 4.5, 3.5]);

    fn taken_together() -> f64 {
        10.0 + area(&star(7, [5.0, 2.0], 1.5, 0.6)) * 2.0 / 3.0 + 6.5
    }
}

#[test]
fn an_opening_that_is_turned_inside_out_is_cut() {
    let body = grid_box([0.0; 3], [4.0, 3.0, 2.0], 1);
    let mut hole = grid_box([1.0, 1.0, -1.0], [2.0, 2.0, 3.0], 1);
    for t in &mut hole.triangles {
        t.swap(0, 1);
    }
    assert_volume(&cut_openings(&body, &[hole]), 24.0 - 2.0);
}

#[test]
fn a_star_with_hundreds_of_corners_is_cut_at_once() {
    let outline = star(160, [5.0, 5.0], 4.0, 3.0);
    let body = grid_box([0.0; 3], [10.0, 10.0, 0.3], 1);
    let start = Instant::now();
    let out = cut_openings(&turned(&body), &[turned(&prism(&outline, -1.0, 1.0))]);
    let elapsed = start.elapsed();
    assert_volume(&out, (100.0 - area(&outline)) * 0.3);
    assert!(is_closed(&out));
    // Until the planes were ordered in a tree this took 44 s in a release build.
    assert!(elapsed.as_secs_f64() < 20.0, "{elapsed:?}");
}

#[test]
fn rounded_corners_do_not_spoil_a_cut() {
    // What a file with six decimals gives: walls that are turned, with one or two openings that are
    // as thick as the wall, all corners rounded on their own to a micrometre.
    let rounded = |m: &Mesh| {
        let mut m = m.clone();
        for x in m.positions.iter_mut().flatten() {
            *x = (*x * 1e6).round() / 1e6;
        }
        m
    };
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move |lo: f64, hi: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        lo + (hi - lo) * (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for case in 0..300 {
        let (length, height, thick) = (next(2.0, 9.0), next(2.0, 4.0), next(0.05, 0.4));
        let body = grid_box([0.0; 3], [length, thick, height], 1);
        let mut left = length * height * thick;
        let mut openings = Vec::new();
        // One opening in each half of the wall, some of them flush with its bottom.
        for half in 0..1 + case % 2 {
            let from = 0.5 * length * f64::from(half) + 0.1;
            let (w, h) = (next(0.3, 0.5 * length - 0.2), next(0.3, 0.8 * height));
            let z = if case % 3 == 0 {
                0.0
            } else {
                next(0.0, height - h)
            };
            let (lo, hi) = ([from, 0.0, z], [from + w, thick, z + h]);
            openings.push(rounded(&turned(&grid_box(lo, hi, 1))));
            left -= w * h * thick;
        }
        let out = cut_openings(&rounded(&turned(&body)), &openings);
        // A micrometre on each of the faces: that much volume can be told from none.
        let surface = 2.0 * (length * height + length * thick + height * thick);
        let off = (volume(&out) - left).abs();
        assert!(off < 6e-6 * surface, "case {case}: {off} of {left}");
        assert!(is_closed(&out), "case {case}");
    }
}

#[test]
fn two_thousand_openings_in_one_slab_are_cut_together() {
    let body = grid_box([0.0; 3], [100.0, 80.0, 0.3], 1);
    let openings: Vec<Mesh> = (0..2000)
        .map(|k| {
            let (x, y) = (f64::from(k % 50) * 2.0 + 0.5, f64::from(k / 50) * 2.0 + 0.5);
            grid_box([x, y, -0.5], [x + 1.0, y + 1.0, 0.5], 1)
        })
        .collect();
    let start = Instant::now();
    let out = cut_openings(&body, &openings);
    let elapsed = start.elapsed();
    assert_volume(&out, (8000.0 - 2000.0) * 0.3);
    assert!(is_closed(&out));
    // About 1.5 s in a release build.
    assert!(elapsed.as_secs_f64() < 60.0, "{elapsed:?}");
}
