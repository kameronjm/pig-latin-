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
    // The whole wall of this one is in the material. The sleeve is 10 mm too narrow for it, as it is
    // for a solid one of this size.
    let pipe = hollow(
        &circle(0.110, 32, 0.0),
        &circle(0.104, 32, 0.0),
        [-1.0, 1.0],
    );
    assert_depth("a pipe in the material", &sleeve(0.2), &pipe, 0.01);
    // Where there is no sleeve at all, it is as deep in the wall as the wall is thick.
    let wall = cuboid([-1.5, -1.5, 0.0], [1.5, 1.5, 0.2]);
    assert_depth("a pipe without a sleeve", &wall, &pipe, 0.2);
}

#[test]
fn far_from_the_origin_the_depth_is_the_same() {
    // A short tube and a box that meet at any angle, 6,400 km away. There the coordinates of a model
    // are rounded to a nanometre, and the normals of the triangles of one face differ in the eighth
    // digit. They are one direction all the same, so the width across two edges is found as well.
    let tube = hollow(&square(0.2), &square(0.194), [-0.25, 0.25]);
    let box_ = cuboid([-0.6, -0.2, -0.15], [0.05, 0.2, 0.15]);
    for k in 0..60 {
        let k = f64::from(k);
        let tube = placed(&tube, [0.4 + 1.1 * k, 0.3], [0.0; 3]);
        let box_ = placed(&box_, [0.7 * k, 1.9 * k], [0.03, 0.01, 0.02]);
        let away = |m: &Mesh| placed(m, [0.0; 2], [4_000_000.0, -5_000_000.0, 300.0]);
        let (near, far) = (depth(&tube, &box_), depth(&away(&tube), &away(&box_)));
        assert!((near - far).abs() < 1e-5, "{k}: {near}, far away {far}");
    }
}

/// Four plates that make a duct along x, with this half width and this thickness, around the axis.
fn duct(half: f64, sheet: f64, x: [f64; 2]) -> Mesh {
    let inner = half - sheet;
    let plate = |y: [f64; 2], z: [f64; 2]| cuboid([x[0], y[0], z[0]], [x[1], y[1], z[1]]);
    together(&[
        plate([-half, half], [inner, half]),
        plate([-half, half], [-half, -inner]),
        plate([-half, -inner], [-inner, inner]),
        plate([inner, half], [-inner, inner]),
    ])
}

#[test]
fn a_duct_is_as_deep_in_a_narrow_hole_however_thin_its_sheet_is() {
    // A square hole of 0.2 m in a wall, as one solid and as four boxes. The sheet can lie with its
    // whole thickness in the wall, just below the surface of the hole.
    let around_x = |m: &Mesh| placed(m, [0.0, PI / 2.0], [0.0; 3]);
    let one = around_x(&hollow(&square(1.0), &square(0.1), [0.0, 0.2]));
    let at = [-1.0, -1.0, -0.1, 0.1, 1.0, 1.0];
    let four = [[0, 2, 0, 5], [3, 5, 0, 5], [2, 3, 0, 2], [2, 3, 3, 5]];
    let four = wall_of(&four, at, [0.0, 0.2]);
    for more in [0.0005, 0.002, 0.02] {
        for sheet in [0.0005, 0.001, 0.002, 0.005, 0.02] {
            let half = 0.1 + more;
            let x = [-0.5, 0.7];
            let round = around_x(&hollow(&square(half), &square(half - sheet), x));
            for wall in [&one, &four] {
                for duct in [&duct(half, sheet, x), &round] {
                    let what = format!("sheet {sheet} m, hole {more} m too small");
                    // At the corners it reaches the farthest into the wall.
                    assert_depth(&what, wall, duct, more * 2.0_f64.sqrt());
                }
            }
        }
    }
    // In a wall without a hole it is as deep as the wall is thick.
    let wall = cuboid([0.0, -1.0, -1.0], [0.2, 1.0, 1.0]);
    assert_depth("no hole", &wall, &duct(0.1, 0.001, [-0.5, 0.7]), 0.2);
}

/// An I-beam along x with its top at z = 0: its height, its width, and how thick its flanges and
/// its web are.
fn i_beam(height: f64, width: f64, flange: f64, web: f64, x: [f64; 2]) -> Mesh {
    let (w, t) = (width / 2.0, web / 2.0);
    together(&[
        cuboid([x[0], -w, -flange], [x[1], w, 0.0]),
        cuboid([x[0], -t, flange - height], [x[1], t, -flange]),
        cuboid([x[0], -w, -height], [x[1], w, flange - height]),
    ])
}

#[test]
fn a_joist_that_is_a_little_too_high_for_the_steel_beam_that_it_ends_in() {
    // As in many models it ends in the middle of the web, and its top is level with the steel. So it
    // is a flange, 7.8 mm, too high to fit in between, and half the web, 2.9 mm, too long.
    let steel = i_beam(0.203, 0.133, 0.0078, 0.0058, [-3.0, 3.0]);
    let joist = cuboid([-0.025, 0.0, -0.194], [0.025, 3.0, 0.0]);
    assert_depth("a joist", &steel, &joist, 0.0078);
    // One that goes on to the other side of the web is as deep as it is wide.
    let joist = cuboid([-0.025, -3.0, -0.194], [0.025, 3.0, 0.0]);
    assert_depth("a joist through the web", &steel, &joist, 0.05);
}

/// A plate of 80 mm with its top at z = 0, from `start` to where a leg stands on it, 0.5 m high.
fn plate_with_a_leg(start: f64) -> Mesh {
    together(&[
        cuboid([start, -3.0, -0.08], [1.0, 3.0, 0.0]),
        cuboid([1.0, -3.0, -0.08], [1.08, 3.0, 0.5]),
    ])
}

/// An I-beam, a tube, a duct and a solid beam along x, all with a height and width of 0.25 m, whose
/// lower side is at `z`.
fn beams_at(z: f64, x: [f64; 2]) -> [(&'static str, Mesh); 4] {
    let up = |m: Mesh| placed(&m, [0.0; 2], [0.0, 0.0, z + 0.125]);
    let i_beam = placed(
        &i_beam(0.25, 0.25, 0.0253, 0.0153, x),
        [0.0; 2],
        [0.0, 0.0, 0.125],
    );
    [
        ("an I-beam", up(i_beam)),
        ("a tube", up(duct(0.125, 0.006, x))),
        ("a duct", up(duct(0.125, 0.001, x))),
        (
            "a solid beam",
            up(cuboid([x[0], -0.125, -0.125], [x[1], 0.125, 0.125])),
        ),
    ]
}

#[test]
fn a_beam_let_into_a_plate_by_more_than_half_is_as_deep_as_it_is_let_in() {
    // The end of the beam also reaches 5 mm into the leg, so what they have in common is 0.25 m high,
    // but thin everywhere. The lower side of the beam comes nearer and nearer to that of the plate.
    let plate = plate_with_a_leg(-3.0);
    for deep in [0.041, 0.05, 0.06, 0.062] {
        for (what, beam) in beams_at(-deep, [-1.0, 1.005]) {
            assert_depth(&format!("{what}, let in by {deep} m"), &plate, &beam, deep);
        }
    }
    // When it is let in by less than half, the end is the deepest: it is in the plate and in the leg.
    for deep in [0.002_f64, 0.01, 0.03] {
        for (what, beam) in beams_at(-deep, [-1.0, 1.005]) {
            let what = format!("{what}, let in by {deep} m");
            assert_depth(&what, &plate, &beam, deep.hypot(0.005));
        }
    }
}

#[test]
fn a_beam_let_into_a_plate_at_its_edge_does_not_go_through_it() {
    // The web leaves the plate through its top and through its end, and those two are not opposite
    // each other. A beam that goes on below the plate is as deep as the plate is thick.
    for start in [-0.99, -0.9, -0.3, 0.2, 0.5, 0.6, 0.7, 0.75] {
        let plate = plate_with_a_leg(start);
        for (what, beam) in beams_at(-0.06, [-1.0, 1.005]) {
            let what = format!("{what} in a plate from x = {start}");
            assert_depth(&what, &plate, &beam, 0.06);
        }
    }
}

#[test]
fn a_duct_that_ends_just_before_the_far_side_of_a_wall_is_as_deep_as_its_hole_is_narrow() {
    // It came in through the near side, 199.5 mm away, but the surface of the hole is beside it.
    let around_x = |m: &Mesh| placed(m, [0.0, PI / 2.0], [0.0; 3]);
    let wall = around_x(&hollow(&square(1.0), &square(0.1), [0.0, 0.2]));
    for more in [0.0005, 0.002] {
        for sheet in [0.0005, 0.001, 0.005] {
            for end in [0.05, 0.15, 0.1995] {
                let what = format!("sheet {sheet} m, hole {more} m too small, end at {end} m");
                let duct = duct(0.1 + more, sheet, [-0.5, end]);
                assert_depth(&what, &wall, &duct, more * 2.0_f64.sqrt());
            }
        }
    }
}

#[test]
fn two_steel_beams_that_meet_at_a_corner_reach_as_far_into_each_other_as_they_do() {
    // Each ends at the axis of the other. Their flanges lie in one plane and are 7.8 mm thick, but
    // each beam is half a flange too long.
    let half = 0.0665;
    let along_x = i_beam(0.203, 2.0 * half, 0.0078, 0.0058, [0.0, 3.0]);
    let along_y = placed(&along_x, [PI / 2.0, 0.0], [0.0; 3]);
    assert_depth("a corner of steel beams", &along_x, &along_y, half);
}

#[test]
fn a_sliver_at_the_edge_of_a_board_is_as_deep_as_it_is_thick() {
    // The notch in this board leaves 0.05 mm of it beside the ceiling board that lies in the notch.
    let board = together(&[
        cuboid([0.0, 0.0, 0.0], [3.0, 0.01, 2.7]),
        cuboid([0.0, 0.0, 2.6], [0.000_05, 0.01, 2.8]),
    ]);
    let ceiling = cuboid([0.0, -2.0, 2.7], [4.0, 1.0, 2.715]);
    assert_depth("a sliver", &board, &ceiling, 0.000_05);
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

#[test]
fn the_same_thin_profile_twice_is_as_deep_as_it_is_wide() {
    // The common part of an I-beam, a tube or a duct and a copy of it a little beside is thin, but
    // only because they are. A copy must not be taken for a pipe in a narrow sleeve.
    let x = [0.0, 3.0];
    let along = |m: Mesh| placed(&m, [0.0, PI / 2.0], [0.0; 3]);
    let tube = |sheet: f64| along(hollow(&square(0.1), &square(0.1 - sheet), x));
    let profiles = [
        ("an I-beam", i_beam(0.2, 0.1, 0.008, 0.006, x), 0.1),
        ("a tube", tube(0.005), 0.2),
        ("a duct", duct(0.1, 0.001, x), 0.2),
        ("a duct of one solid", tube(0.001), 0.2),
    ];
    for (what, one, width) in &profiles {
        for by in [[0.0; 3], [0.0001; 3], [0.0, 0.0, 0.000_15], [0.4, 0.0, 0.0]] {
            let other = placed(one, [0.0; 2], by);
            let found = depth(one, &other);
            let what = format!("{what}, moved by {by:?}");
            assert!((found - width).abs() < 0.001, "{what}: {found}");
        }
    }
}
