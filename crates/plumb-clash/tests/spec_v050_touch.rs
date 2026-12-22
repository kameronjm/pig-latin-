//! Acceptance tests for the depth of a clash between solids that also touch in other places (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-clash, "Semantics", item Hard): where the solids have no space in
//! common, there is no corner of their common part, so touching never makes a clash deeper. Each
//! expected number is worked out by hand in the comment of the test, or from the cells or prisms
//! that the two solids have in common.

use plumb_clash::{Clash, ClashEngine, ClashTest, Mesh, Vec3};

type Point = [f64; 2];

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

/// The solid turned about z, then about x, by two angles (radians), then moved.
fn placed(m: &Mesh, turn: [f64; 2], to: Vec3) -> Mesh {
    let ((s, c), (t, d)) = (turn[0].sin_cos(), turn[1].sin_cos());
    let at = |p: &Vec3| {
        let (x, y) = (c * p[0] - s * p[1], s * p[0] + c * p[1]);
        let (y, z) = (d * y - t * p[2], t * y + d * p[2]);
        [x + to[0], y + to[1], z + to[2]]
    };
    Mesh {
        positions: m.positions.iter().map(at).collect(),
        triangles: m.triangles.clone(),
    }
}

/// The depth is `expected` within a micrometre, whichever of the two comes first, however they are
/// turned, and far from the origin.
fn check(what: &str, a: &Mesh, b: &Mesh, expected: f64) {
    let places = [
        ("as it is", [0.0, 0.0], [0.0; 3]),
        ("turned", [0.7, 0.4], [3.0, -2.0, 1.0]),
        ("far away", [2.1, 1.3], [40_000.0, -70_000.0, 300.0]),
    ];
    for (place, turn, to) in places {
        let (a, b) = (placed(a, turn, to), placed(b, turn, to));
        for (found, order) in [(depth(&a, &b), "a first"), (depth(&b, &a), "b first")] {
            assert!(
                (found - expected).abs() < 1e-6,
                "{what}, {place}, {order}: {found} instead of {expected}"
            );
        }
    }
}

/// A prism along z from level `z[0]` to `z[1]`. Its outline is made of convex pieces, each given by
/// its corners counterclockwise. A side that two pieces have in common is not a face of the prism.
fn prism(pieces: &[&[Point]], z: [f64; 2]) -> Mesh {
    let mut out = Mesh::new();
    let mut add = |corners: &[Vec3]| {
        let first = out.positions.len() as u32;
        out.positions.extend(corners);
        for k in 2..corners.len() as u32 {
            out.triangles.push([first, first + k - 1, first + k]);
        }
    };
    let side = |piece: &[Point], k: usize| (piece[k], piece[(k + 1) % piece.len()]);
    for &piece in pieces {
        let level = |z: f64| piece.iter().map(move |p| [p[0], p[1], z]);
        add(&level(z[1]).collect::<Vec<_>>());
        add(&level(z[0]).rev().collect::<Vec<_>>());
        for k in 0..piece.len() {
            let (p, q) = side(piece, k);
            let shared = pieces
                .iter()
                .any(|other| (0..other.len()).any(|i| side(other, i) == (q, p)));
            if !shared {
                let at = |p: Point, z: f64| [p[0], p[1], z];
                add(&[at(p, z[0]), at(q, z[0]), at(q, z[1]), at(p, z[1])]);
            }
        }
    }
    out
}

/// A box from `min` to `max`.
fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let outline = [
        [min[0], min[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        [min[0], max[1]],
    ];
    prism(&[&outline], [min[2], max[2]])
}

/// Several solids as one mesh.
fn together(parts: &[Mesh]) -> Mesh {
    let mut out = Mesh::new();
    for part in parts {
        let first = out.positions.len() as u32;
        out.positions.extend(&part.positions);
        let moved = part.triangles.iter().map(|t| t.map(|i| i + first));
        out.triangles.extend(moved);
    }
    out
}

#[test]
fn a_beam_let_into_a_plate_is_no_deeper_for_a_stub_beside_it() {
    // A steel beam with flanges of 100 x 10 mm and a web of 6 mm stands 60 mm deep in a plate of
    // 80 mm. A stub on the plate, a part of the same element, begins where a flange ends, so its
    // face touches that of the flange from the top of the plate up to the end of the beam. What the
    // two have in common is 100 mm wide, 200 mm long and 60 mm high, with and without the stub.
    let beam = together(&[
        cuboid([-0.05, -0.1, 0.02], [0.05, -0.09, 0.2]),
        cuboid([-0.003, -0.09, 0.02], [0.003, 0.09, 0.2]),
        cuboid([-0.05, 0.09, 0.02], [0.05, 0.1, 0.2]),
    ]);
    let plate = || cuboid([-0.5, -0.5, 0.0], [0.5, 0.5, 0.08]);
    let stub = |x: f64| cuboid([x, -0.5, 0.08], [x + 0.2, 0.5, 3.0]);
    check("no stub", &plate(), &beam, 0.06);
    let apart = together(&[plate(), stub(0.06)]);
    check("a stub 10 mm beside it", &apart, &beam, 0.06);
    let touching = together(&[plate(), stub(0.05)]);
    check("a stub that touches it", &touching, &beam, 0.06);
}

#[test]
fn a_column_that_fills_a_notch_is_as_deep_as_the_rest_of_the_wall() {
    // A wall 3 m long, 1 m thick and 1 m high, with a notch 1 m long and 0.5 m deep. The column of
    // 1 x 1 m fills the notch, whose three faces it touches, and goes through the other half of the
    // wall: 1 m by 0.5 m by 1 m.
    let column = cuboid([1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
    let whole = prism(
        &[
            &[[0.0, 0.0], [3.0, 0.0], [2.0, 0.5], [1.0, 0.5]],
            &[[0.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.0, 1.0]],
            &[[3.0, 0.0], [3.0, 1.0], [2.0, 1.0], [2.0, 0.5]],
        ],
        [0.0, 1.0],
    );
    check("a wall in one piece", &whole, &column, 0.5);
    let parts = together(&[
        cuboid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        cuboid([1.0, 0.0, 0.0], [2.0, 0.5, 1.0]),
        cuboid([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]),
    ]);
    check("a wall of three parts", &parts, &column, 0.5);
}

#[test]
fn a_face_that_touches_beside_a_part_that_goes_in_adds_nothing() {
    // A cube of 1 m stands against another one, face to face, and a tenon of 0.4 m sticks out of
    // that whole face, 0.5 m into the first cube. The faces have their whole square in common, but
    // the solids only the tenon.
    let cube = cuboid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    let other = together(&[
        cuboid([-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]),
        cuboid([0.0, 0.3, 0.0], [0.5, 0.7, 1.0]),
    ]);
    check("a tenon", &cube, &other, 0.4);
}

#[test]
fn an_edge_that_is_shared_on_one_half_only() {
    // Two bars stand on each other's edge line x = 0, y = 0. Up to z = 1 the second one lies in the
    // first one, 0.2 m by 0.3 m wide; above that it is on the other side of the line, and only
    // touches the edge. So their common part is 1 m high, not 5 m.
    let first = cuboid([0.0, 0.0, 0.0], [1.0, 1.0, 5.0]);
    let second = together(&[
        cuboid([0.0, 0.0, 0.0], [0.2, 0.3, 1.0]),
        cuboid([-0.2, -0.3, 1.0], [0.0, 0.0, 5.0]),
    ]);
    check("a bar with a step", &first, &second, 0.2);
    // The same with a second part of 2 x 3 m: the first one is 1 m wide, and the common part 1 m by
    // 1 m by 0.9 m.
    let second = together(&[
        cuboid([0.0, 0.0, 0.1], [2.0, 3.0, 1.0]),
        cuboid([-2.0, -3.0, 1.0], [0.0, 0.0, 5.0]),
    ]);
    check("a block with a step", &first, &second, 0.9);
}

#[test]
fn a_sharp_edge_that_is_only_known_by_its_two_ends() {
    // A wall from x = 2 to x = 4, 5 m high, with a ledge from x = 4 to x = 5 between the levels 2 and
    // 3, all in one solid. A wedge of the same height as the ledge goes through the wall and ends in
    // a sharp edge, of 14 degrees, right where the ledge begins: at x = 4, y = 1. The two ends of
    // that edge are on the edges between the wall and the ledge. No faces meet in a line there.
    let side = prism(
        &[
            &[
                [2.0, 5.0],
                [2.0, 0.0],
                [4.0, 0.0],
                [4.0, 2.0],
                [4.0, 3.0],
                [4.0, 5.0],
            ],
            &[[5.0, 2.0], [5.0, 3.0], [4.0, 3.0], [4.0, 2.0]],
        ],
        [-2.0, 0.0],
    );
    // Its outline was given as x and level: turned up, so that y goes from 0 to 2.
    let wall = Mesh {
        positions: side.positions.iter().map(|p| [p[0], -p[2], p[1]]).collect(),
        triangles: side.triangles.clone(),
    };
    let wedge = prism(&[&[[4.0, 1.0], [0.0, 2.0], [0.0, 1.0]]], [2.0, 3.0]);
    // They share the part of the wedge from x = 2 on: a triangle with sides of 2 m and 0.5 m at a
    // right angle. Its narrowest width is its height over the third side.
    let expected = 2.0 * 0.5 / (2.0_f64.powi(2) + 0.5_f64.powi(2)).sqrt();
    check("a wedge", &wall, &wedge, expected);
}

#[test]
fn a_corner_in_a_narrow_notch_between_tall_parts_only_touches() {
    // Seen from above, three parts of one solid meet at (2, 1) and leave a notch of 63 degrees free
    // there. They are 40 m high, so their faces consist of long triangles. Two parts of the other
    // solid, 1.6 m high, fill the notch and only touch its sides. A third one cuts off a corner of
    // one of the three: a triangle with corners (2.5, 2), (3, 1) and (3, 5/3) is all that the two
    // solids have in common.
    let part = |outline: [Point; 3], z: [f64; 2]| prism(&[&outline], z);
    let first = together(&[
        part([[-1.0, 0.0], [2.0, 1.0], [-1.0, 1.0]], [0.0, 40.0]),
        part([[2.0, 1.0], [-1.0, 0.0], [4.0, 0.0]], [0.0, 40.0]),
        part([[1.0, 3.0], [2.0, 1.0], [4.0, 1.0]], [0.0, 40.0]),
    ]);
    let second = together(&[
        part([[0.0, 5.0], [-1.0, 4.0], [2.0, 1.0]], [1.4, 3.0]),
        part([[2.0, 1.0], [-1.0, 4.0], [-1.0, 1.0]], [1.4, 3.0]),
        part([[3.0, 4.0], [2.0, 3.0], [3.0, 1.0]], [1.4, 3.0]),
    ]);
    // Twice its area, 2/3 m by 0.5 m, over its longest side, from (2.5, 2) to (3, 1).
    let expected = (2.0 / 3.0 * 0.5) / 1.25_f64.sqrt();
    check("a filled notch", &first, &second, expected);
}

/// A plate of 10 x 10 m from level `z[0]` to `z[1]`, its top and bottom made of `n` x `n` squares.
fn meshed_plate(n: usize, z: [f64; 2]) -> Mesh {
    let at = |i: usize| 10.0 * i as f64 / n as f64;
    let squares: Vec<[Point; 4]> = (0..n * n)
        .map(|k| {
            let ([x, y], [u, v]) = ([at(k % n), at(k / n)], [at(k % n + 1), at(k / n + 1)]);
            [[x, y], [u, y], [u, v], [x, v]]
        })
        .collect();
    let pieces: Vec<&[Point]> = squares.iter().map(|s| &s[..]).collect();
    prism(&pieces, z)
}

#[test]
fn a_small_lug_between_finely_meshed_plates_that_touch_is_found() {
    // One plate lies on another one, so their squares touch in more than ten thousand places. A lug
    // under the upper plate goes into the lower one, which is 0.2 m thick. It is as deep there as
    // its narrowest side in it.
    const N: usize = 24;
    let lower = meshed_plate(N, [-0.2, 0.0]);
    let upper = meshed_plate(N, [0.0, 0.2]);
    let side = 10.0 / N as f64;
    for (what, [x, y], wide, deep, expected) in [
        ("within a square", [0.5, 0.95], 0.05, 0.1, 0.05),
        ("through the plate", [8.4, 2.2], 0.05, 0.4, 0.05),
        ("wider than deep", [5.1, 7.55], 0.3, 0.1, 0.1),
        // Its sides stand on the edges of a square, so no face leads through another one there.
        ("on the edges", [9.0 * side, 17.0 * side], side, 0.1, 0.1),
        (
            "on the edges and through",
            [20.0 * side, 5.0 * side],
            side,
            0.4,
            0.2,
        ),
    ] {
        let lug = cuboid([x, y, -deep], [x + wide, y + wide, 0.1]);
        let found = depth(&lower, &together(&[upper.clone(), lug]));
        assert!((found - expected).abs() < 1e-6, "{what}: {found}");
    }
    // Without a lug the two only touch.
    assert_eq!(depth(&lower, &upper), 0.0);
}

/// A regular tetrahedron: four corners of a cube with sides of 0.2 m around the origin, turned so
/// that no side of the cube is along an axis. Across two opposite edges it is as wide as the cube,
/// and across a face 0.2309 m.
fn tetrahedron() -> Mesh {
    let c = 0.1;
    let solid = Mesh {
        positions: vec![[-c, -c, -c], [c, c, -c], [c, -c, c], [-c, c, c]],
        triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
    };
    placed(&solid, [0.5, 0.6], [0.0; 3])
}

/// A pyramid over a triangle on the level z, counterclockwise seen from above.
fn pyramid(base: [Point; 3], z: f64, tip: Vec3) -> Mesh {
    let mut positions: Vec<Vec3> = base.iter().map(|p| [p[0], p[1], z]).collect();
    positions.push(tip);
    Mesh {
        positions,
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
    }
}

#[test]
fn a_part_that_only_touches_does_not_hide_the_narrowest_way() {
    // The highest corner of the tetrahedron, at z = 0.105, sticks out of the top of a block, at
    // z = 0.085. What is in the block is still 0.2 m wide across two opposite edges, and 0.2135 m
    // or more across a face. It has five faces. What stands on the block or beside it adds only
    // faces of what is not in common.
    let top = 0.085;
    let block = cuboid([-0.5, -0.5, -0.5], [0.5, 0.5, top]);
    check("alone", &tetrahedron(), &block, 0.2);
    let post = [
        [0.3, 0.3],
        [0.42, 0.33],
        [0.45, 0.4],
        [0.36, 0.46],
        [0.27, 0.41],
    ];
    let post = together(&[tetrahedron(), prism(&[&post], [top, 0.4])]);
    check("a post on the block", &post, &block, 0.2);
    // Three of its faces and two of the block lead through each other, but only in one point.
    let at_corner = pyramid([[0.5, 0.5], [0.2, 0.4], [0.4, 0.2]], top, [0.8, 0.7, 0.4]);
    let at_corner = together(&[tetrahedron(), at_corner]);
    check("a pyramid on a corner", &at_corner, &block, 0.2);
}

#[test]
fn a_face_whose_triangles_are_rounded_is_one_face() {
    // Each face of the tetrahedron has a corner in its middle, and all corners are rounded to a
    // micrometre, as in a file. So its three triangles are turned a little against each other.
    let solid = tetrahedron();
    let mut split = Mesh {
        positions: solid.positions.clone(),
        triangles: Vec::new(),
    };
    for t in &solid.triangles {
        let at = |x: usize| {
            t.iter()
                .map(|&i| solid.positions[i as usize][x])
                .sum::<f64>()
                / 3.0
        };
        let middle = split.positions.len() as u32;
        split.positions.push([at(0), at(1), at(2)]);
        let sides = [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]];
        split.triangles.extend(sides.map(|[p, q]| [p, q, middle]));
    }
    let block = cuboid([-0.5, -0.5, -0.5], [0.5, 0.5, 0.085]);
    for k in 0..30 {
        let turn = [0.21 * k as f64, 0.37 * k as f64];
        let rounded = |m: &Mesh| {
            let mut m = placed(m, turn, [1.0, 2.0, 3.0]);
            for x in m.positions.iter_mut().flatten() {
                *x = (*x * 1e6).round() / 1e6;
            }
            m
        };
        let found = depth(&rounded(&split), &rounded(&block));
        assert!(
            (found - 0.2).abs() < 5e-6,
            "turn {k}: {found} instead of 0.2"
        );
    }
}

#[test]
fn a_flat_tetrahedron_inside_a_block_does_not_only_touch() {
    // Its corners are those of a square of 0.3 m, two of them 1 cm above its plane and two 1 cm
    // below. So close to a corner there is next to no space, but it is 2 cm thick in the middle.
    let (c, h) = (0.15, 0.01);
    let solid = Mesh {
        positions: vec![[-c, -c, h], [c, c, h], [-c, c, -h], [c, -c, -h]],
        triangles: vec![[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]],
    };
    let block = cuboid([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
    check("inside", &solid, &block, 0.02);
    // Two of its corners in the top of the block.
    let block = cuboid([-0.5, -0.5, -0.5], [0.5, 0.5, h]);
    check("up to the top", &solid, &block, 0.02);
}

#[test]
fn a_base_that_is_a_micrometre_askew_only_touches() {
    // A post of 2 x 50 cm goes 0.2 m into the top of a block, at x = -0.25 to -0.23, so what they
    // have in common is 2 cm thick. A part of the same element stands on the block, and one corner
    // of its base is a micrometre too low, 6 mm from the line x = 0 in which the base and the top
    // meet. A point 2e-5 m from both planes is 0.24 m from that line, inside the post.
    let block = cuboid([-0.5, -0.5, -0.5], [0.5, 0.5, 0.0]);
    let post = cuboid([-0.25, -0.1, -0.2], [-0.23, 0.4, 0.3]);
    let mut stub = pyramid(
        [[0.0, 0.0], [0.0, 0.3], [-0.006, 0.1]],
        0.0,
        [-0.003, 0.1, 0.2],
    );
    stub.positions[2][2] = -1e-6;
    check("askew", &together(&[post, stub]), &block, 0.02);
}

#[test]
fn a_tip_that_sticks_out_by_micrometres_is_a_corner() {
    // A roof 0.1 m high, a pyramid 0.1 m high, and two wedges that are thick at one end and sharp at
    // the other, by 1 and by 18 degrees. Each lies in a block out of which only its ridge, its tip
    // or its sharp edge sticks. Roof and pyramid are narrowest from the bottom to where they are cut
    // off. A wedge is narrowest across its slanted face: a corner of its thick end is that far away.
    let roof = prism(&[&[[0.0, 0.0], [0.2, 0.0], [0.1, 0.1]]], [0.0, 0.3]);
    let tip = [0.15, 0.09, 0.1];
    let pyramid = pyramid([[0.0, 0.0], [0.3, 0.0], [0.15, 0.26]], 0.0, tip);
    let wedge = |long: f64, thick: f64| {
        let outline = [[0.0, 0.0], [long, 0.0], [0.0, thick]];
        (
            prism(&[&outline], [0.0, 0.4]),
            long * thick / f64::hypot(long, thick),
        )
    };
    let (flat, across_flat) = wedge(0.6, 0.01);
    let (blade, across_blade) = wedge(0.3, 0.1);
    for out in [5e-7, 1e-6, 1.5e-6, 2e-6, 3e-6, 5e-6, 1e-5, 3e-5, 1e-4] {
        let block = |axis: usize, end: f64| {
            let mut max = [1.0; 3];
            max[axis] = end - out;
            cuboid([-1.0; 3], max)
        };
        let named = |what: &str| format!("{what} out by {out}");
        check(&named("roof"), &roof, &block(1, 0.1), 0.1 - out);
        check(&named("pyramid"), &pyramid, &block(2, 0.1), 0.1 - out);
        check(&named("flat wedge"), &flat, &block(0, 0.6), across_flat);
        check(&named("blade"), &blade, &block(0, 0.3), across_blade);
    }
}

#[test]
fn a_triangle_without_area_is_no_face() {
    // A bar of 0.2 x 0.2 m that is crossed by a post of 0.3 x 0.3 m. One long side of its top is
    // split at a point that the face in front does not have; a triangle with its three corners in one
    // line closes the gap. When the bar is turned, rounding gives that triangle a tiny area.
    let mut bar = cuboid([-2.0, -0.1, -0.1], [2.0, 0.1, 0.1]);
    let find = |p: Vec3| bar.positions.iter().position(|q| *q == p).unwrap() as u32;
    let ends = [find([-2.0, -0.1, 0.1]), find([2.0, -0.1, 0.1])];
    let top = [
        find([2.0, 0.1, 0.1]),
        find([-2.0, 0.1, 0.1]),
        bar.positions.len() as u32,
    ];
    bar.positions.push([0.3, -0.1, 0.1]);
    bar.triangles
        .retain(|t| !t.iter().all(|&i| bar.positions[i as usize][2] == 0.1));
    bar.triangles.extend([
        [ends[0], top[2], top[1]],
        [top[2], ends[1], top[0]],
        [top[2], top[0], top[1]],
        [ends[0], ends[1], top[2]],
    ]);
    let post = cuboid([-0.15, -0.15, -2.0], [0.15, 0.15, 2.0]);
    for step in 0..100 {
        let turn = [0.063 * step as f64, 0.4 + 0.031 * step as f64];
        let [a, b] = [&bar, &post].map(|m| placed(m, turn, [3.0, -2.0, 1.0]));
        let found = depth(&a, &b);
        assert!((found - 0.2).abs() < 1e-6, "turned by {turn:?}: {found}");
    }
}

/// Random numbers that are the same in every run.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Random {
        let mut out = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            out.share();
        }
        out
    }

    /// From 0 up to 1.
    fn share(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.share() * n as f64) as usize).min(n - 1)
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.share()
    }

    /// Anywhere, turned anyhow.
    fn place(&mut self) -> ([f64; 2], Vec3) {
        let far = [0.0, 1.0, 1000.0, 100_000.0][self.below(4)];
        let to = [far * self.share(), far * self.share(), 0.01 * far];
        let turned = self.below(3) > 0;
        let turn = [self.between(0.0, 6.3), self.between(0.0, 6.3)];
        (if turned { turn } else { [0.0; 2] }, to)
    }
}

/// How far some points spread along a direction (of any length).
fn spread(points: &[Vec3], d: Vec3) -> f64 {
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let along = |p: &Vec3| (0..3).map(|k| (p[k] - points[0][k]) * d[k]).sum::<f64>() / len;
    let (low, high) = points
        .iter()
        .map(along)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), x| {
            (low.min(x), high.max(x))
        });
    high - low
}

/// The surface of those cells of a grid that are part of a solid: one square for every side with a
/// cell on one side only.
fn cells_mesh(cells: &[bool; 27], grid: &[[f64; 4]; 3]) -> Mesh {
    let mut out = Mesh::new();
    let is_on = |i: [i64; 3]| {
        i.iter().all(|x| (0..3).contains(x)) && cells[(9 * i[0] + 3 * i[1] + i[2]) as usize]
    };
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for (level, i, j) in (0..64).map(|n| (n / 16, n / 4 % 4, n % 4)) {
            if i == 3 || j == 3 {
                continue;
            }
            let mut before = [0; 3];
            (before[axis], before[u], before[v]) = (level - 1, i, j);
            let mut after = before;
            after[axis] = level;
            if is_on(before) == is_on(after) {
                continue;
            }
            let at = |i: i64, j: i64| {
                let mut p = [0.0; 3];
                p[axis] = grid[axis][level as usize];
                (p[u], p[v]) = (grid[u][i as usize], grid[v][j as usize]);
                p
            };
            let mut square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            if is_on(after) {
                square.reverse();
            }
            let first = out.positions.len() as u32;
            out.positions.extend(square);
            out.triangles.push([first, first + 1, first + 2]);
            out.triangles.push([first, first + 2, first + 3]);
        }
    }
    out
}

#[test]
fn solids_of_random_cells_are_as_deep_as_the_cells_that_they_share() {
    let (mut shared, mut touching) = (0, 0);
    for seed in 1..=200 {
        let mut r = Random::new(seed);
        let size = [0.01, 0.1, 1.0][r.below(3)];
        let mut grid = [[0.0; 4]; 3];
        for line in &mut grid {
            for k in 0..3 {
                line[k + 1] = line[k] + size * r.between(1.0, 1.25);
            }
        }
        // Each solid has some of 27 cells. They have few in common, so most places only touch.
        let (some_a, some_b, few) = (r.between(0.2, 0.8), r.between(0.2, 0.8), r.share());
        let (mut a, mut b) = ([false; 27], [false; 27]);
        for i in 0..27 {
            (a[i], b[i]) = (r.share() < some_a, r.share() < some_b);
            if a[i] && b[i] && r.share() < few {
                (a[i], b[i]) = if r.below(2) == 0 {
                    (false, true)
                } else {
                    (true, false)
                };
            }
        }
        let (turn, to) = r.place();
        let [first, second] = [&a, &b].map(|cells| placed(&cells_mesh(cells, &grid), turn, to));
        let common: Vec<Vec3> = (0..27)
            .filter(|&i| a[i] && b[i])
            .flat_map(|i| (0..8).map(move |k| (i, k)))
            .map(|(i, k)| {
                let at = [i / 9 + k / 4, i / 3 % 3 + k / 2 % 2, i % 3 + k % 2];
                [0, 1, 2].map(|axis| grid[axis][at[axis]])
            })
            .collect();
        let clashes = run(&first, &second, 0.0);
        if common.is_empty() {
            assert!(clashes.iter().all(|c| c.overlap == 0.0), "seed {seed}");
            touching += clashes.len();
            continue;
        }
        // The faces look along three directions. The depth is the narrowest width along them and
        // along x, y and z. No cell is thinner than a quarter of that, so no common part is a skin.
        let points = Mesh {
            positions: common,
            triangles: Vec::new(),
        };
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let turned = placed(&points, turn, to).positions;
        let widths = axes.map(|d| spread(&points.positions, d).min(spread(&turned, d)));
        let expected = widths.into_iter().fold(f64::INFINITY, f64::min);
        let found = clashes[0].overlap;
        assert!(
            (found - expected).abs() < 1e-6,
            "seed {seed}: {found} instead of {expected}"
        );
        shared += 1;
    }
    assert!(shared > 120 && touching > 10, "{shared} {touching}");
}

/// What a convex outline has in common with a triangle; both have their corners counterclockwise.
fn clipped(outline: &[Point], by: &[Point; 3]) -> Vec<Point> {
    let mut out = outline.to_vec();
    for k in 0..3 {
        let (p, q) = (by[k], by[(k + 1) % 3]);
        let left = |r: Point| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        let before = std::mem::take(&mut out);
        for (i, &u) in before.iter().enumerate() {
            let v = before[(i + 1) % before.len()];
            let (x, y) = (left(u), left(v));
            if x >= 0.0 {
                out.push(u);
            }
            if x * y < 0.0 {
                let s = x / (x - y);
                out.push([0, 1].map(|k| u[k] + s * (v[k] - u[k])));
            }
        }
    }
    out
}

/// Twice the area of a convex outline.
fn area(outline: &[Point]) -> f64 {
    let turn = |k: usize| {
        let [u, v] = [k - 1, k].map(|i| [0, 1].map(|x| outline[i][x] - outline[0][x]));
        u[0] * v[1] - u[1] * v[0]
    };
    (2..outline.len()).map(turn).sum()
}

#[test]
fn random_prisms_that_also_touch_are_as_deep_as_their_common_prism() {
    // Prisms over triangles whose corners are all on one square grid, so that their corners, sides
    // and faces often meet, at any angle.
    let mut used = 0;
    for seed in 1..=400 {
        let mut r = Random::new(seed);
        let size = [0.01, 0.1, 1.0][r.below(3)];
        let levels: Vec<f64> = (0..5)
            .scan(0.0, |z, _| {
                *z += r.between(0.6, 1.6);
                Some(*z)
            })
            .collect();
        let mut part = || loop {
            let t = [0, 1, 2].map(|_| [r.below(6) as f64, r.below(6) as f64]);
            let low = r.below(4);
            let high = low + 1 + r.below(4 - low);
            if area(&t) > 0.0 {
                break (t, [levels[low], levels[high]]);
            }
        };
        type Part = ([Point; 3], [f64; 2]);
        let common = |a: &Part, b: &Part| {
            let z = [a.1[0].max(b.1[0]), a.1[1].min(b.1[1])];
            let outline = clipped(&a.0, &b.0);
            (z[0] < z[1] && area(&outline) > 1e-9).then_some((outline, z))
        };
        // The first parts of the two solids have a prism in common. The others only touch the other
        // solid, if they meet it at all.
        let mut solids = [vec![part()], vec![part()]];
        let Some((outline, z)) = common(&solids[0][0], &solids[1][0]) else {
            continue;
        };
        for n in 0..40 {
            let new = part();
            if solids[1 - n % 2].iter().all(|p| common(&new, p).is_none()) {
                solids[n % 2].push(new);
            }
        }
        // Its narrowest width is its height, or that of its outline across one of the sides.
        let corners: Vec<Vec3> = outline.iter().map(|p| [p[0], p[1], 0.0]).collect();
        let across = (0..corners.len()).map(|k| {
            let (p, q) = (corners[k], corners[(k + 1) % corners.len()]);
            if p == q {
                return f64::INFINITY;
            }
            spread(&corners, [p[1] - q[1], q[0] - p[0], 0.0])
        });
        let expected = size * across.fold(z[1] - z[0], f64::min);
        let (turn, to) = r.place();
        let [a, b] = solids.map(|parts| {
            let parts = parts.iter().map(|(t, z)| {
                let outline = t.map(|p| p.map(|x| size * x));
                prism(&[&outline], z.map(|x| size * x))
            });
            placed(&together(&parts.collect::<Vec<_>>()), turn, to)
        });
        let found = depth(&a, &b);
        assert!(
            (found - expected).abs() < 1e-6,
            "seed {seed}: {found} instead of {expected}"
        );
        used += 1;
    }
    assert!(used > 100, "{used}");
}
