//! Acceptance tests for how deep a hard clash is (v0.5.0, docs/ARCHITECTURE.md, plumb-clash,
//! "Semantics", item Hard): the narrowest width of the common part of two solids, or its thickness
//! where the common part is only a skin. Pipes that only touch their holes, a pipe a millimetre too
//! thick, lugs in a finely gridded wall, things that go through, a post in a stair, a branch pipe,
//! the order and place of the pair, and the tolerance. Each expected number is worked out by hand
//! in the comment of the test that checks it.

use plumb_clash::{Clash, ClashEngine, ClashTest, Mesh, Vec3};
use std::f64::consts::{PI, TAU};

/// The clashes of `a` and `b` at `tolerance`, with `a` in set 1 and `b` in set 2.
fn run(a: &Mesh, b: &Mesh, tolerance: f64) -> Vec<Clash> {
    let test = ClashTest {
        set_a: vec![1],
        set_b: vec![2],
        tolerance,
        ..ClashTest::default()
    };
    ClashEngine::new([(1, a), (2, b)]).run(&test)
}

/// The depth of the one clash that two meshes make, at tolerance 0.
fn depth(a: &Mesh, b: &Mesh) -> f64 {
    let found = run(a, b, 0.0);
    assert_eq!(found.len(), 1, "one clash is expected");
    found[0].overlap
}

/// The depth is `expected` within a micrometre, whichever of the two meshes comes first.
fn check(what: &str, a: &Mesh, b: &Mesh, expected: f64) {
    for (found, order) in [(depth(a, b), "a first"), (depth(b, a), "b first")] {
        assert!(
            (found - expected).abs() < 1e-6,
            "{what}, {order}: {found} instead of {expected}"
        );
    }
}

/// A regular polygon with `sides` corners on a circle of radius `r`; corner 0 is on the x axis.
fn circle(r: f64, sides: usize) -> Vec<[f64; 2]> {
    (0..sides)
        .map(|k| {
            let a = TAU * k as f64 / sides as f64;
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

/// A prism along z over a convex outline with its corners in order, from level `z[0]` to `z[1]`.
fn bar(outline: &[[f64; 2]], z: [f64; 2]) -> Mesh {
    let n = outline.len() as u32;
    let mut positions: Vec<Vec3> = Vec::new();
    for level in z {
        positions.extend(outline.iter().map(|p| [p[0], p[1], level]));
    }
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.extend([[i, j, n + j], [i, n + j, n + i]]);
    }
    for i in 1..n - 1 {
        triangles.extend([[0, i + 1, i], [n, n + i, n + i + 1]]);
    }
    Mesh {
        positions,
        triangles,
    }
}

/// A box from `min` to `max`.
fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let outline = [
        [min[0], min[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        [min[0], max[1]],
    ];
    bar(&outline, [min[2], max[2]])
}

/// A tube along z: the solid between two outlines with the same number of corners, where corner k
/// of the one is next to corner k of the other, from level `z[0]` to `z[1]`.
fn tube(outer: &[[f64; 2]], inner: &[[f64; 2]], z: [f64; 2]) -> Mesh {
    let n = outer.len() as u32;
    assert_eq!(inner.len(), outer.len());
    let mut positions: Vec<Vec3> = Vec::new();
    for loop_ in [outer, inner] {
        for level in z {
            positions.extend(loop_.iter().map(|p| [p[0], p[1], level]));
        }
    }
    let (low, high, in_low, in_high) = (0, n, 2 * n, 3 * n);
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let mut quad = |a: u32, b: u32, c: u32, d: u32| triangles.extend([[a, b, c], [a, c, d]]);
        quad(low + i, low + j, high + j, high + i);
        quad(in_low + j, in_low + i, in_high + i, in_high + j);
        quad(high + i, high + j, in_high + j, in_high + i);
        quad(low + j, low + i, in_low + i, in_low + j);
    }
    Mesh {
        positions,
        triangles,
    }
}

/// A box from `min` to `max`, each of its six faces cut into `n` by `n` squares of two triangles.
fn gridded_box(min: Vec3, max: Vec3, n: usize) -> Mesh {
    let mut out = Mesh::new();
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in [0, 1] {
            let base = out.positions.len() as u32;
            for j in 0..=n {
                for i in 0..=n {
                    let mut p = [0.0; 3];
                    p[axis] = if side == 0 { min[axis] } else { max[axis] };
                    p[a] = min[a] + (max[a] - min[a]) * i as f64 / n as f64;
                    p[b] = min[b] + (max[b] - min[b]) * j as f64 / n as f64;
                    out.positions.push(p);
                }
            }
            let at = |i: usize, j: usize| base + (j * (n + 1) + i) as u32;
            for j in 0..n {
                for i in 0..n {
                    let (p, q, r, s) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                    let (t1, t2) = if side == 0 {
                        ([p, r, q], [p, s, r])
                    } else {
                        ([p, q, r], [p, r, s])
                    };
                    out.triangles.extend([t1, t2]);
                }
            }
        }
    }
    out
}

/// Several solids as one mesh.
fn together(parts: &[Mesh]) -> Mesh {
    let mut out = Mesh::new();
    for part in parts {
        let first = out.positions.len() as u32;
        out.positions.extend(&part.positions);
        out.triangles
            .extend(part.triangles.iter().map(|t| t.map(|i| i + first)));
    }
    out
}

/// A bar along z, lying along x instead: local x, y, z become world y, z, x.
fn along_x(m: &Mesh) -> Mesh {
    Mesh {
        positions: m.positions.iter().map(|p| [p[2], p[0], p[1]]).collect(),
        triangles: m.triangles.clone(),
    }
}

/// The solid turned by `angle` (radians) about `axis` (any length), then moved by `shift`.
fn turned(m: &Mesh, axis: Vec3, angle: f64, shift: Vec3) -> Mesh {
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let k = axis.map(|x| x / len);
    let (s, c) = angle.sin_cos();
    let at = |p: &Vec3| {
        // Rodrigues: p cos + (k x p) sin + k (k . p) (1 - cos), then the shift.
        let kp = k[0] * p[0] + k[1] * p[1] + k[2] * p[2];
        let kxp = [
            k[1] * p[2] - k[2] * p[1],
            k[2] * p[0] - k[0] * p[2],
            k[0] * p[1] - k[1] * p[0],
        ];
        [0, 1, 2].map(|i| p[i] * c + kxp[i] * s + k[i] * kp * (1.0 - c) + shift[i])
    };
    Mesh {
        positions: m.positions.iter().map(at).collect(),
        triangles: m.triangles.clone(),
    }
}

#[test]
fn a_round_pipe_with_the_corners_of_its_hole_only_touches_it() {
    for sides in [16, 100, 1000] {
        let what = format!("{sides} sides");
        // The pipe's corners are the hole's corners, so the two faces lie in each other and the
        // solids have no space in common: the depth is 0. The pair is reported at tolerance 0,
        // because touching counts, and not at 1 mm.
        let wall = tube(&circle(1.0, sides), &circle(0.1, sides), [0.0, 0.3]);
        let pipe = bar(&circle(0.1, sides), [-1.0, 2.0]);
        let found = run(&wall, &pipe, 0.0);
        assert_eq!(found.len(), 1, "{what}: reported at tolerance 0");
        assert_eq!(found[0].overlap, 0.0, "{what}");
        assert!(run(&wall, &pipe, 0.001).is_empty(), "{what}: not at 1 mm");
        assert_eq!(depth(&pipe, &wall), 0.0, "{what}, other way");
        // A radius 4e-6 m (0.004 mm) larger: the pipe reaches 4e-6 m into the wall. That is less
        // than the 2e-5 m probe of the code, so it still only touches.
        let thick = bar(&circle(0.1 + 4e-6, sides), [-1.0, 2.0]);
        assert_eq!(depth(&wall, &thick), 0.0, "{what}, 0.004 mm too thick");
        assert_eq!(
            run(&wall, &thick, 0.0).len(),
            1,
            "{what}, 0.004 mm too thick"
        );
        assert!(
            run(&wall, &thick, 0.001).is_empty(),
            "{what}, 0.004 mm too thick, at 1 mm"
        );
    }
}

#[test]
fn a_pipe_one_millimetre_too_thick_is_one_millimetre_deep() {
    // The pipe's corners lie at radius 0.101 m and the hole's at 0.1 m, on the same angles, so each
    // pipe corner is 1 mm into the wall. Measured from the hole's faces instead, the gap is
    // 0.001 m * cos(pi/32) = 0.995 mm. Either way the depth is within 5 % of 1 mm, and the same
    // for a wall of 0.1 m, a wall of 1 m, and a wall of three touching layers in one mesh.
    let pipe = bar(&circle(0.101, 32), [-2.0, 3.0]);
    let layer = |z: [f64; 2]| tube(&circle(1.5, 32), &circle(0.1, 32), z);
    let third = 1.0 / 3.0;
    let walls = [
        ("a wall of 0.1 m", layer([0.0, 0.1])),
        ("a wall of 1 m", layer([0.0, 1.0])),
        (
            "three touching layers",
            together(&[
                layer([0.0, third]),
                layer([third, 2.0 * third]),
                layer([2.0 * third, 1.0]),
            ]),
        ),
    ];
    for (what, wall) in &walls {
        let found = depth(wall, &pipe);
        assert!((0.00095..=0.00105).contains(&found), "{what}: {found}");
        assert!(
            (depth(&pipe, wall) - found).abs() < 1e-6,
            "{what}, other way"
        );
    }
}

#[test]
fn a_lug_in_a_fine_grid_wall_is_as_deep_as_it_sticks_in() {
    // A wall 0.3 m thick with its faces cut into 40 by 40 squares. A lug 0.2 m square sticks from
    // z = 0.25 m into the top face at z = 0.3 m: its common part is 0.05 m high, and that is its
    // narrowest width. A plate of the same element lies from z = 0.299 m, 1 mm deep in the same
    // wall, and has a common part of only 0.001 m; with it the depth is still that of the lug.
    let wall = gridded_box([-1.0, -1.0, 0.0], [1.0, 1.0, 0.3], 40);
    let lug = || cuboid([-0.1, -0.1, 0.25], [0.1, 0.1, 0.5]);
    let plate = || cuboid([0.5, -0.5, 0.299], [0.9, -0.4, 0.4]);
    check("the lug alone", &wall, &lug(), 0.05);
    check("the plate alone", &wall, &plate(), 0.001);
    check(
        "the lug and the plate",
        &wall,
        &together(&[lug(), plate()]),
        0.05,
    );
}

#[test]
fn a_shallow_lug_beside_a_shallow_plate_is_as_deep_as_the_lug() {
    // The same gridded wall. A lug 0.1 m square sticks 0.02 m into the top face (z from 0.28 m to
    // 0.3 m): its narrowest width, 0.02 m, is its depth. The plate of the same element is only
    // 1 mm deep (z from 0.299 m), and must not decide the depth.
    let wall = gridded_box([-1.0, -1.0, 0.0], [1.0, 1.0, 0.3], 40);
    let lug = || cuboid([0.2, 0.2, 0.28], [0.3, 0.3, 0.5]);
    let plate = cuboid([-0.9, -0.9, 0.299], [-0.5, -0.5, 0.4]);
    check("the lug alone", &wall, &lug(), 0.02);
    check(
        "the lug and the plate",
        &wall,
        &together(&[lug(), plate]),
        0.02,
    );
}

#[test]
fn things_that_go_through_are_as_deep_as_they_are_narrow() {
    let wall = cuboid([-1.0, -1.0, 0.0], [1.0, 1.0, 0.3]);
    // A plate 4 mm thick (in x) through the wall: its common part is 4 mm wide along x, the
    // narrowest width, and the wall is 0.3 m high there. Depth 0.004 m.
    let plate = cuboid([-0.002, -0.9, -1.0], [0.002, 0.9, 1.0]);
    check("a thin plate through a wall", &wall, &plate, 0.004);
    // Two I-beams, one along x and one along y, at the same height. Each has a web 8 mm thick and
    // two flanges 4 mm thick, 200 mm high and 100 mm wide. The flanges of each beam cross the web
    // and the flanges of the other, so the common part spans x from -0.05 m to 0.05 m and y
    // likewise: 0.1 m in each. The depth is 0.1 m.
    let beam_x = together(&[
        cuboid([-2.0, -0.004, -0.1], [2.0, 0.004, 0.1]),
        cuboid([-2.0, -0.05, 0.096], [2.0, 0.05, 0.1]),
        cuboid([-2.0, -0.05, -0.1], [2.0, 0.05, -0.096]),
    ]);
    let beam_y = together(&[
        cuboid([-0.004, -2.0, -0.1], [0.004, 2.0, 0.1]),
        cuboid([-0.05, -2.0, 0.096], [0.05, 2.0, 0.1]),
        cuboid([-0.05, -2.0, -0.1], [0.05, 2.0, -0.096]),
    ]);
    check("two crossing I-beams", &beam_x, &beam_y, 0.1);
    // A pipe of radius 0.1 m (0.2 m across) along z through a wall 0.05 m thick: the wall is thinner
    // than the pipe is wide, so the common part is 0.05 m long along z, its narrowest width.
    let pipe = bar(&circle(0.1, 48), [-1.0, 1.0]);
    let thin = cuboid([-1.0, -1.0, 0.0], [1.0, 1.0, 0.05]);
    check("a pipe through a thin wall", &thin, &pipe, 0.05);
}

#[test]
fn a_post_inside_a_stair_is_as_deep_as_it_is_thin() {
    // Four steps in one mesh, each 0.3 m long and 1 m wide, every one 0.2 m higher than the one
    // before. A post of 20 mm square stands in the lowest step, from z = 0.05 m to 0.15 m, entirely
    // inside it: the common part is the post itself, 0.02 m wide in x and in y.
    let steps: Vec<Mesh> = (0..4)
        .map(|k| {
            let k = k as f64;
            cuboid([0.3 * k, 0.0, 0.0], [0.3 * (k + 1.0), 1.0, 0.2 * (k + 1.0)])
        })
        .collect();
    let stair = together(&steps);
    let post = cuboid([0.1, 0.1, 0.05], [0.12, 0.12, 0.15]);
    check("a post in a stair", &stair, &post, 0.02);
}

#[test]
fn a_branch_pipe_that_reaches_12_mm_into_a_larger_pipe_is_12_mm_deep() {
    // A tube along z with outer radius 0.5 m and bore 0.3 m, 48 corners, one on the x axis. A
    // branch of radius 0.05 m along x starts at x = 0.488 m, inside the wall. On the branch's axis
    // the outer surface is at x = 0.5 m, so the common part runs 0.012 m along x. Tilting the
    // width along another direction makes it larger, so 0.012 m is the narrowest.
    let big = tube(&circle(0.5, 48), &circle(0.3, 48), [-1.0, 1.0]);
    let branch = along_x(&bar(&circle(0.05, 48), [0.488, 0.7]));
    check("a branch pipe", &big, &branch, 0.012);
}

#[test]
fn the_depth_does_not_change_when_the_pair_is_turned_and_moved_50_km() {
    // A wall 0.3 m thick, with a lug 0.05 m deep and a plate 4 mm thick going through it. Each
    // solid has flat faces. The pair is turned 30 degrees about (1, 2, 2), which is no axis of x,
    // y or z, and moved by (30, 40, 0) km, which is 50 km, in both orders of the turn and the move.
    let wall = cuboid([-1.0, -1.0, 0.0], [1.0, 1.0, 0.3]);
    let lug = together(&[
        cuboid([-0.1, -0.1, 0.25], [0.1, 0.1, 0.5]),
        cuboid([0.5, -0.5, 0.299], [0.9, -0.4, 0.4]),
    ]);
    let plate = cuboid([-0.002, -0.9, -1.0], [0.002, 0.9, 1.0]);
    let axis = [1.0, 2.0, 2.0];
    let far = [30_000.0, 40_000.0, 0.0];
    for (angle, shift) in [
        (0.0, [0.0; 3]),
        (PI / 6.0, [0.0; 3]),
        (0.0, far),
        (PI / 6.0, far),
    ] {
        let what = format!("turned by {angle} and moved by {shift:?}");
        let (w, l) = (
            turned(&wall, axis, angle, shift),
            turned(&lug, axis, angle, shift),
        );
        check(&format!("a lug, {what}"), &w, &l, 0.05);
        let p = turned(&plate, axis, angle, shift);
        check(&format!("a plate, {what}"), &w, &p, 0.004);
    }
}

#[test]
fn a_tolerance_of_exactly_the_depth_reports_the_clash_and_one_micrometre_more_does_not() {
    // The 4 mm plate through the wall has a depth of 0.004 m.
    let wall = cuboid([-1.0, -1.0, 0.0], [1.0, 1.0, 0.3]);
    let plate = cuboid([-0.002, -0.9, -1.0], [0.002, 0.9, 1.0]);
    let d = depth(&wall, &plate);
    assert!((d - 0.004).abs() < 1e-6, "{d}");
    assert_eq!(
        run(&wall, &plate, d).len(),
        1,
        "tolerance equal to the depth"
    );
    assert_eq!(run(&plate, &wall, d).len(), 1, "equal, other order");
    assert!(run(&wall, &plate, d + 1e-6).is_empty(), "1 micrometre more");
    assert!(run(&plate, &wall, d + 1e-6).is_empty(), "more, other order");
}
