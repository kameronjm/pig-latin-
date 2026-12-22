//! Acceptance tests for the depth of a clash whose common part is only a skin (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-clash, `overlap`): a pipe in a sleeve that is a little too narrow is
//! not as deep in the wall as the wall is thick. What goes all the way through the other solid
//! keeps the width, however thin it is.

use plumb_clash::{Clash, ClashEngine, ClashTest, Mesh, Vec3};
use std::f64::consts::{PI, TAU};

type Loop = Vec<[f64; 2]>;

fn run(a: &Mesh, b: &Mesh, tolerance: f64) -> Vec<Clash> {
    let test = ClashTest {
        set_a: vec![1],
        set_b: vec![2],
        tolerance,
        ..ClashTest::default()
    };
    ClashEngine::new([(1, a), (2, b)]).run(&test)
}

fn depth(a: &Mesh, b: &Mesh) -> f64 {
    let found = run(a, b, 0.0);
    assert_eq!(found.len(), 1);
    found[0].overlap
}

/// A bar along z with these outlines one inside the other: solid between the first and the second.
/// All loops have as many corners, and corner k of the one is next to corner k of the other.
fn hollow(outer: &Loop, inner: &Loop, z: [f64; 2]) -> Mesh {
    let n = outer.len() as u32;
    assert_eq!(inner.len(), outer.len());
    let mut positions = Vec::new();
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

/// A bar along z over an outline that is seen as a whole from its first corner.
fn bar(outline: &Loop, z: [f64; 2]) -> Mesh {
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

fn circle(r: f64, sides: usize, turn: f64) -> Loop {
    let at = |k: usize| TAU * k as f64 / sides as f64 + turn;
    (0..sides)
        .map(|k| [r * at(k).cos(), r * at(k).sin()])
        .collect()
}

fn square(half: f64) -> Loop {
    vec![[-half, -half], [half, -half], [half, half], [-half, half]]
}

fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let outline = vec![
        [min[0], min[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        [min[0], max[1]],
    ];
    bar(&outline, [min[2], max[2]])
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

/// Turned about two axes and moved.
fn placed(m: &Mesh, turn: [f64; 2], to: Vec3) -> Mesh {
    let (s, c) = turn[0].sin_cos();
    let (u, w) = turn[1].sin_cos();
    let at = |p: &Vec3| {
        let q = [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]];
        let r = [w * q[0] + u * q[2], q[1], w * q[2] - u * q[0]];
        [r[0] + to[0], r[1] + to[1], r[2] + to[2]]
    };
    Mesh {
        positions: m.positions.iter().map(at).collect(),
        triangles: m.triangles.clone(),
    }
}

/// In several places and directions, and with the two solids in both orders.
fn assert_depth(what: &str, a: &Mesh, b: &Mesh, expected: f64) {
    let frames = [
        ([0.0, 0.0], [0.0; 3]),
        ([0.3, 0.0], [12.0, -7.0, 3.0]),
        ([0.7, 1.1], [100.0, 200.0, 30.0]),
        ([2.1, -0.4], [4_000_000.0, -5_000_000.0, 300.0]),
    ];
    for (turn, to) in frames {
        let (a, b) = (placed(a, turn, to), placed(b, turn, to));
        for (x, y) in [(&a, &b), (&b, &a)] {
            let found = depth(x, y);
            assert!(
                (found - expected).abs() < 1e-3 * expected + 1e-7,
                "{what}, turned by {turn:?}: {found} instead of {expected}"
            );
        }
    }
}

/// A wall with a round hole of 32 sides and the radius 0.1 m.
fn sleeve(thick: f64) -> Mesh {
    hollow(&circle(1.5, 32, 0.0), &circle(0.1, 32, 0.0), [0.0, thick])
}

#[test]
fn a_pipe_that_is_a_little_too_wide_for_its_sleeve() {
    for thick in [0.02, 0.2, 1.0] {
        for (more, sides) in [(0.0002, 32), (0.001, 32), (0.003, 64)] {
            // At its corners the pipe reaches the farthest into the wall.
            let pipe = bar(&circle(0.1 + more, sides, 0.0), [-2.0, 3.0]);
            let reach = more * if sides == 32 { (PI / 32.0).cos() } else { 1.0 };
            let reach = if sides == 64 {
                // Every second corner is over the middle of a side of the hole.
                0.1 + more - 0.1 * (PI / 32.0).cos()
            } else {
                reach.max(more * (PI / 32.0).cos())
            };
            let what = format!("wall {thick}, pipe {more} m wider, {sides} sides");
            let found = depth(&sleeve(thick), &pipe);
            assert!(
                found >= reach * 0.99 && found <= more.max(reach) * 1.01,
                "{what}: {found} instead of {reach}"
            );
            assert_depth(&what, &sleeve(thick), &pipe, found);
            // The tolerance drops it now, and keeps what is deeper.
            assert!(run(&sleeve(thick), &pipe, 0.01).is_empty(), "{what}");
            assert_eq!(run(&sleeve(thick), &pipe, 0.9 * found).len(), 1, "{what}");
        }
    }
}

#[test]
fn round_things_that_fit_but_have_other_corners() {
    // Both are round and of one size, but the corners of the one lie over the sides of the other.
    for sides in [12, 16, 32] {
        let hole = circle(0.3, sides, 0.0);
        let slab = hollow(&circle(2.0, sides, 0.0), &hole, [0.0, 0.25]);
        let column = bar(&circle(0.3, sides, PI / sides as f64), [-3.0, 3.0]);
        let sagitta = 0.3 * (1.0 - (PI / sides as f64).cos());
        assert_depth(&format!("{sides} sides"), &slab, &column, sagitta);
    }
}

#[test]
fn a_hollow_pipe_in_a_narrow_sleeve() {
    let pipe = hollow(
        &circle(0.101, 32, 0.0),
        &circle(0.095, 32, 0.0),
        [-1.0, 1.0],
    );
    let found = depth(&sleeve(0.2), &pipe);
    assert!(found > 0.0009 && found < 0.00101, "{found}");
    // The whole wall of this one is in the material: then it goes through, and that is a clash as
    // deep as the wall is thick.
    let pipe = hollow(
        &circle(0.110, 32, 0.0),
        &circle(0.104, 32, 0.0),
        [-1.0, 1.0],
    );
    assert_depth("a pipe in the material", &sleeve(0.2), &pipe, 0.2);
}

/// A wall across x with a square hole of 0.1 m around the x axis, made of boxes. Each is given by
/// the ends of its sides along y and z in `at`, the first and the second one along each.
fn wall_of(boxes: &[[usize; 4]], at: [f64; 6], x: [f64; 2]) -> Mesh {
    let parts: Vec<Mesh> = boxes
        .iter()
        .map(|&[y0, y1, z0, z1]| cuboid([x[0], at[y0], at[z0]], [x[1], at[y1], at[z1]]))
        .collect();
    together(&parts)
}

#[test]
fn a_hole_between_the_parts_of_a_wall_is_as_narrow_as_one_in_a_single_solid() {
    // The hole goes from -0.05 to 0.05. The other two places are where parts end inside of others.
    let at = [-0.5, -0.0504, -0.05, 0.05, 0.0504, 0.5];
    let (four, eight) = (
        [[0, 2, 0, 5], [3, 5, 0, 5], [2, 3, 0, 2], [2, 3, 3, 5]],
        [
            [0, 2, 0, 2],
            [0, 2, 2, 3],
            [0, 2, 3, 5],
            [3, 5, 0, 2],
            [3, 5, 2, 3],
            [3, 5, 3, 5],
            [2, 3, 0, 2],
            [2, 3, 3, 5],
        ],
    );
    // Two that go all the way, and two more that reach into these.
    let overlapping = [[0, 2, 0, 5], [3, 5, 0, 5], [1, 4, 0, 2], [0, 5, 3, 5]];
    let x = [0.0, 0.2];
    let one = {
        let wall = hollow(&square(0.5), &square(0.05), x);
        placed(&wall, [0.0, PI / 2.0], [0.0; 3])
    };
    let layers = |boxes: &[[usize; 4]]| {
        let layers = [[0.0, 0.05], [0.05, 0.12], [0.1, 0.2]];
        together(&layers.map(|x| wall_of(boxes, at, x)))
    };
    let walls = [
        ("one solid", one),
        ("four boxes", wall_of(&four, at, x)),
        ("eight boxes", wall_of(&eight, at, x)),
        ("boxes that overlap", wall_of(&overlapping, at, x)),
        ("three layers of four boxes", layers(&four)),
        ("three layers of eight boxes", layers(&eight)),
    ];
    for (what, wall) in &walls {
        for more in [0.0002, 0.001, 0.005] {
            let half = 0.05 + more;
            for x in [[-1.0, 1.0], [0.03, 0.06], [-1.0, 0.11]] {
                let column = cuboid([x[0], -half, -half], [x[1], half, half]);
                // At its corners it reaches the farthest into the wall, unless it ends before that.
                let what = format!("{what}, {more} m too large, x from {} to {}", x[0], x[1]);
                assert_depth(&what, wall, &column, more * 2.0_f64.sqrt());
            }
        }
    }
}

#[test]
fn a_sink_that_is_too_deep_for_its_worktop() {
    // The bowl fits, but its rim is 3 mm in the top all around.
    let top = hollow(&square(1.0), &square(0.3), [0.0, 0.04]);
    let bowl = bar(&square(0.29), [-0.2, 0.06]);
    let rim = hollow(&square(0.35), &square(0.29), [0.037, 0.06]);
    let sink = together(&[bowl, rim]);
    assert_depth("a sink", &top, &sink, 0.003);
}

#[test]
fn thin_things_that_go_all_the_way_through_keep_their_width() {
    // An I-beam, 200 mm high and 100 mm wide, of 8 mm plates, through a wall of 300 mm.
    let flange = |y: f64| {
        vec![
            [-0.05, y - 0.004],
            [0.05, y - 0.004],
            [0.05, y + 0.004],
            [-0.05, y + 0.004],
        ]
    };
    let web = vec![
        [-0.004, -0.096],
        [0.004, -0.096],
        [0.004, 0.096],
        [-0.004, 0.096],
    ];
    let long = [-2.0, 2.0];
    let beam = together(&[
        bar(&flange(-0.1), long),
        bar(&web, long),
        bar(&flange(0.1), long),
    ]);
    let wall = cuboid([-3.0, -2.0, -0.15], [3.0, 2.0, 0.15]);
    assert_depth("an I-beam through a wall", &wall, &beam, 0.1);
    // A hollow section of 5 mm plates through the same wall, and through another one like it.
    let tube = hollow(&square(0.05), &square(0.045), long);
    assert_depth("a tube through a wall", &wall, &tube, 0.1);
    let across = placed(&tube, [0.0, PI / 2.0], [0.0; 3]);
    let found = depth(&tube, &across);
    assert!((found - 0.1).abs() < 1e-6, "two tubes: {found}");
    // Two pipes with a wall of 4 mm that cross.
    let pipe = hollow(&circle(0.05, 24, 0.0), &circle(0.046, 24, 0.0), long);
    let across = placed(&pipe, [0.0, PI / 2.0], [0.0; 3]);
    let found = depth(&pipe, &across);
    assert!(found > 0.08, "two pipes: {found}");
}

#[test]
fn shallow_places_apart_from_each_other_are_as_deep_as_the_deepest() {
    // A frame with a foot in the floor and an arm in the wall.
    let room = together(&[
        cuboid([-2.0, -2.0, -0.2], [2.0, 2.0, 0.0]),
        cuboid([-2.2, -2.0, 0.0], [-2.0, 2.0, 3.0]),
    ]);
    let stand = together(&[
        cuboid([0.0, 0.0, -0.004], [0.1, 0.1, 1.0]),
        cuboid([-2.006, 0.02, 0.9], [0.1, 0.08, 0.98]),
    ]);
    assert_depth("a stand", &room, &stand, 0.006);
}

#[test]
fn nearly_the_same_solid_twice_is_as_deep_as_it_is_thick() {
    // Surfaces that lie a fraction of a millimetre in each other do not make a skin when the inside
    // is common, too.
    let one = cuboid([0.0; 3], [3.0, 0.4, 0.2]);
    for by in [0.0002, 0.0005, 0.002] {
        let other = cuboid([-by, by, -by], [3.0 + by, 0.4 - by, 0.2 - by]);
        assert_depth("a beam twice", &one, &other, 0.2 - by);
    }
    let bar_ = bar(&circle(0.015, 16, 0.0), [0.0, 2.0]);
    let turned = bar(&circle(0.015, 16, PI / 16.0), [0.001, 2.001]);
    let found = depth(&bar_, &turned);
    assert!((found - 0.03).abs() < 0.001, "{found}");
}
