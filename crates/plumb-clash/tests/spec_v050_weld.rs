//! Acceptance tests for welding corners on a 1e-7 m grid in the orientation check (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-clash "consistently oriented").
//!
//! The orientation test only matters for an even number of crossings: two solids that overlap,
//! or one solid twice. Then a point is inside when the surface is consistently oriented. A
//! closed solid whose face has corners computed a little apart from the adjacent faces is not,
//! unless the corners weld. The tests below move one face by a known amount, or split every
//! triangle's corners, so that the answer depends on the weld and on nothing else.

use plumb_clash::{point_in_mesh, Mesh, Vec3};
use std::collections::BTreeMap;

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

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Turns the triangles of a convex solid so that each faces away from the mean of its
/// positions, which lies inside it.
fn outward(mut mesh: Mesh) -> Mesh {
    let n = mesh.positions.len() as f64;
    let mut centre = [0.0; 3];
    for p in &mesh.positions {
        for (c, x) in centre.iter_mut().zip(p) {
            *c += x / n;
        }
    }
    let pos = &mesh.positions;
    for t in mesh.triangles.iter_mut() {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        let mid = sub(
            [
                (a[0] + b[0] + c[0]) / 3.0,
                (a[1] + b[1] + c[1]) / 3.0,
                (a[2] + b[2] + c[2]) / 3.0,
            ],
            centre,
        );
        if dot(normal, mid) < 0.0 {
            t.swap(1, 2);
        }
    }
    mesh
}

/// Triangular prism over `tri` (in x and y) from height `z0` to `z1`.
fn prism(tri: [[f64; 2]; 3], z0: f64, z1: f64) -> Mesh {
    let mut mesh = Mesh::default();
    for z in [z0, z1] {
        for p in tri {
            mesh.positions.push([p[0], p[1], z]);
        }
    }
    mesh.triangles.push([0, 1, 2]);
    mesh.triangles.push([3, 5, 4]);
    for i in 0..3u32 {
        let j = (i + 1) % 3;
        mesh.triangles.push([i, j, j + 3]);
        mesh.triangles.push([i, j + 3, i + 3]);
    }
    mesh
}

/// Every triangle with corners of its own: corner `k` of triangle `t` is moved by `shift(t, k)`.
/// The result is the same solid with unwelded corners.
fn split(mesh: &Mesh, shift: impl Fn(usize, usize) -> Vec3) -> Mesh {
    let mut out = Mesh::default();
    for (t, tri) in mesh.triangles.iter().enumerate() {
        let base = out.positions.len() as u32;
        for (k, &i) in tri.iter().enumerate() {
            let (p, s) = (mesh.positions[i as usize], shift(t, k));
            out.positions.push([p[0] + s[0], p[1] + s[1], p[2] + s[2]]);
        }
        out.triangles.push([base, base + 1, base + 2]);
    }
    out
}

/// A fixed pseudo-random mixer: a number in [-1, 1) for each input.
fn noise(n: u64) -> f64 {
    let mut x = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

/// Shifts of up to `amp` on each axis, different for every corner of every triangle.
fn jitter(seed: u64, amp: f64) -> impl Fn(usize, usize) -> Vec3 {
    move |t, k| {
        let n = seed.wrapping_mul(1_000_003) ^ (t * 3 + k) as u64;
        [noise(3 * n), noise(3 * n + 1), noise(3 * n + 2)].map(|c| c * amp)
    }
}

/// The triangles of several meshes in one mesh, with their own corners.
fn join(meshes: &[Mesh]) -> Mesh {
    let mut out = Mesh::default();
    for mesh in meshes {
        let base = out.positions.len() as u32;
        out.positions.extend(&mesh.positions);
        out.triangles
            .extend(mesh.triangles.iter().map(|t| t.map(|i| i + base)));
    }
    out
}

/// The corners of triangles `moved` are replaced by copies moved by `f`. Triangles that are
/// moved share copies of the corners they use among themselves, but not with the others, so
/// the face is still closed and its edges meet the other faces at corners that differ by `f`.
fn moved_face(mut mesh: Mesh, moved: std::ops::Range<usize>, f: impl Fn(Vec3) -> Vec3) -> Mesh {
    let mut copy: BTreeMap<u32, u32> = BTreeMap::new();
    for i in moved {
        for k in 0..3 {
            let v = mesh.triangles[i][k];
            let id = *copy.entry(v).or_insert_with(|| {
                let p = mesh.positions[v as usize];
                mesh.positions.push(f(p));
                mesh.positions.len() as u32 - 1
            });
            mesh.triangles[i][k] = id;
        }
    }
    mesh
}

/// A box of side `min..max` with its bottom face (triangles 0 and 1) moved by `d` in every
/// coordinate, next to the unmoved box. Their union has two crossings in the same direction
/// along a ray from the centre: it is inside only if the moved corners weld.
fn doubled_bottom(min: f64, max: f64, d: f64) -> Mesh {
    join(&[
        cuboid([min; 3], [max; 3]),
        moved_face(cuboid([min; 3], [max; 3]), 0..2, |p| p.map(|c| c + d)),
    ])
}

#[test]
fn corners_computed_apart_make_one_surface() {
    // The bottom corners differ from the other faces' corners by 3e-9 m, below the grid: they
    // weld, the box is consistently oriented, and the even crossings count as inside.
    let mesh = doubled_bottom(0.0, 10.0, 3e-9);
    assert!(point_in_mesh([5.0; 3], &mesh));
    assert!(point_in_mesh([0.5, 9.5, 5.0], &mesh));
    assert!(!point_in_mesh([-1.0, 5.0, 5.0], &mesh));
}

#[test]
fn computed_sums_that_differ_in_the_last_digit_weld() {
    // The top face is computed as 0.1 + 0.2, which is one unit in the last place above 0.3.
    let ulp_off = 0.1_f64 + 0.2 - 0.3;
    assert_ne!(ulp_off, 0.0);
    let top = moved_face(cuboid([0.0; 3], [0.3; 3]), 2..4, |p| p.map(|c| c + ulp_off));
    let mesh = join(&[cuboid([0.0; 3], [0.3; 3]), top]);
    assert!(point_in_mesh([0.15, 0.15, 0.15], &mesh));
}

#[test]
fn corners_a_grid_step_apart_do_not_weld() {
    // A shift of 4e-8 m rounds to the same grid point (0.4 steps), a shift of 6e-8 m does not
    // (0.6 steps). Unwelded, the box is not consistently oriented and the even crossings count
    // as outside.
    assert!(point_in_mesh([5.0; 3], &doubled_bottom(0.0, 10.0, 4e-8)));
    assert!(point_in_mesh([5.0; 3], &doubled_bottom(0.0, 10.0, -4e-8)));
    assert!(!point_in_mesh([5.0; 3], &doubled_bottom(0.0, 10.0, 6e-8)));
    assert!(!point_in_mesh([5.0; 3], &doubled_bottom(0.0, 10.0, -6e-8)));
}

#[test]
fn large_coordinates_weld_at_micrometre_offsets() {
    // At 1e6 m the spacing of the numbers is about 1e-10 m, so a 3e-9 m offset is representable
    // and below the grid: the corners weld. A 6e-8 m offset is one grid step: no weld.
    let base = 1e6;
    let welded = doubled_bottom(base, base + 10.0, 3e-9);
    assert!(point_in_mesh([base + 5.0; 3], &welded));
    let apart = doubled_bottom(base, base + 10.0, 6e-8);
    assert!(!point_in_mesh([base + 5.0; 3], &apart));
}

#[test]
fn corners_one_double_apart_at_large_coordinates_do_not_weld() {
    // Far from the origin the grid cannot tell neighbouring doubles apart (above about 9e8 m
    // the index exceeds 2^53 steps). Here the bottom corners are one double up from the others,
    // which is 1.2e-4 m at 1e12 m and 1.2e-7 m at 9.1e8 m: more than a grid step, so no weld.
    // The cube is not closed, and the centre is outside, as it was before the weld.
    for (lo, hi) in [
        (1000000000000.0001, 1000000000010.0002),
        (910000000.0000001, 910000010.0000001),
    ] {
        let next = |c: f64| {
            if c == lo || c == hi {
                f64::from_bits(c.to_bits() + 1)
            } else {
                c
            }
        };
        let mesh = join(&[
            cuboid([lo; 3], [hi; 3]),
            moved_face(cuboid([lo; 3], [hi; 3]), 0..2, |p| p.map(next)),
        ]);
        assert!(!point_in_mesh([(lo + hi) / 2.0; 3], &mesh), "{lo}");
    }
}

#[test]
fn exact_corners_at_large_coordinates_still_make_one_surface() {
    // Two copies of a box at 1e12 m with equal corners: equal bits, equal keys, so the union is
    // consistent and its centre is inside, as before the weld.
    let (lo, hi) = (1000000000000.0001, 1000000000010.0002);
    let mesh = join(&[cuboid([lo; 3], [hi; 3]), cuboid([lo; 3], [hi; 3])]);
    assert!(point_in_mesh([(lo + hi) / 2.0; 3], &mesh));
}

#[test]
fn millimetre_corners_do_not_weld() {
    // A box of a millimetre whose bottom corners are 2e-7 m (two grid steps) from the others:
    // they are real and stay apart. A 4e-8 m offset does weld.
    let apart = doubled_bottom(0.0, 0.001, 2e-7);
    assert!(!point_in_mesh([0.0005; 3], &apart));
    let welded = doubled_bottom(0.0, 0.001, 4e-8);
    assert!(point_in_mesh([0.0005; 3], &welded));
}

#[test]
fn corners_within_half_a_grid_step_weld_at_any_size() {
    // Two overlapping boxes with every corner split and moved by at most 3e-8 m: each corner
    // stays in its 1e-7 m cell, so the two boxes are closed again. Origins at 1e6 and 4e7 m
    // are where 1e-7 m is still well above the precision of the number.
    fn two_solids(origin: f64, size: f64, amp: f64, seed: u64) -> Mesh {
        let a = outward(cuboid([origin; 3], [origin + size; 3]));
        let b = outward(cuboid([origin + size / 2.0; 3], [origin + 1.5 * size; 3]));
        join(&[
            split(&a, jitter(seed, amp)),
            split(&b, jitter(seed + 1, amp)),
        ])
    }
    for (origin, size) in [(0.0, 10.0), (1e6, 10.0), (4e7, 10.0), (0.0, 1e-3)] {
        for seed in [1, 2, 3] {
            let mesh = two_solids(origin, size, 3e-8, seed);
            let inside = origin + 0.7 * size;
            assert!(point_in_mesh([inside; 3], &mesh), "{origin} {size} {seed}");
            assert!(point_in_mesh([origin + 1.2 * size; 3], &mesh));
            assert!(!point_in_mesh([origin - 0.5 * size; 3], &mesh));
        }
    }
}

#[test]
fn negative_zero_and_tiny_negative_corners_weld_with_zero() {
    // One solid writes its corners as -0.0, another as -1e-9: both are the corner 0.
    let a = outward(cuboid([-0.0; 3], [10.0; 3]));
    let b = outward(cuboid([-1e-9; 3], [5.0; 3]));
    let c = outward(cuboid([5.0; 3], [15.0; 3]));
    let mesh = join(&[
        split(&a, jitter(4, 3e-8)),
        split(&b, jitter(5, 3e-8)),
        split(&c, jitter(6, 3e-8)),
    ]);
    assert!(point_in_mesh([7.0; 3], &mesh));
    assert!(point_in_mesh([2.0; 3], &mesh));
}

#[test]
fn corners_three_steps_apart_do_not_weld() {
    // A millimetre box whose top corners are 3e-7 m further along x than its sides: the
    // corners are three cells apart, so the box is not closed and the union is not inside.
    // Triangles 2 and 3 are the top face; only its corners move.
    let open = split(&outward(cuboid([0.0; 3], [1e-3; 3])), |t, _| {
        if t == 2 || t == 3 {
            [3e-7, 0.0, 0.0]
        } else {
            [0.0; 3]
        }
    });
    let other = outward(cuboid([0.5e-3; 3], [1.5e-3; 3]));
    let mesh = join(&[open, other]);
    assert!(!point_in_mesh([0.7e-3; 3], &mesh));
}

#[test]
fn a_hole_wider_than_the_grid_stays_a_hole() {
    // A box without its lid, twice, with the corners split and moved: the hole is still a hole.
    let mut open = outward(cuboid([0.0; 3], [10.0; 3]));
    open.triangles.drain(2..4);
    let twice = join(&[
        split(&open, jitter(9, 3e-8)),
        split(&open, jitter(10, 3e-8)),
    ]);
    assert!(!point_in_mesh([4.1, 4.2, 4.3], &twice));
}

#[test]
fn a_sliver_whose_corners_round_together_is_skipped() {
    // Exact solids, plus a sliver whose second corner is 4e-8 m from the first: after rounding
    // the triangle has two equal corners, so it has no direction and must not break the solids.
    let mut mesh = join(&[
        outward(cuboid([0.0; 3], [10.0; 3])),
        outward(cuboid([0.0; 3], [10.0; 3])),
    ]);
    let n = mesh.positions.len() as u32;
    mesh.positions.push([20.0, 20.0, 20.0]);
    mesh.positions.push([20.0 + 4e-8, 20.0, 20.0]);
    mesh.positions.push([30.0, 20.0, 20.0]);
    mesh.triangles.push([n, n + 1, n + 2]);
    assert!(point_in_mesh([7.0; 3], &mesh));
    // A non-finite corner next to the same points is skipped, as before.
    mesh.positions.push([f64::NAN, 20.0, 20.0]);
    mesh.triangles.push([n + 3, n, n + 1]);
    assert!(point_in_mesh([7.0; 3], &mesh));
}

/// Small deterministic generator for the random cases.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn coord(&mut self) -> f64 {
        10.0 * self.unit()
    }

    fn point(&mut self) -> Vec3 {
        [self.coord(), self.coord(), self.coord()]
    }

    fn solid(&mut self) -> Solid {
        if self.unit() < 0.5 {
            let (a, b) = (self.point(), self.point());
            Solid::Boxed(
                std::array::from_fn(|k| a[k].min(b[k])),
                std::array::from_fn(|k| a[k].max(b[k])),
            )
        } else {
            let tri: [[f64; 2]; 3] = std::array::from_fn(|_| [self.coord(), self.coord()]);
            let (z0, z1) = (self.coord(), self.coord());
            Solid::Prism(tri, z0.min(z1), z0.max(z1))
        }
    }
}

/// A convex solid with its exact corners, and an exact test for the points it holds.
enum Solid {
    Boxed(Vec3, Vec3),
    Prism([[f64; 2]; 3], f64, f64),
}

impl Solid {
    fn mesh(&self) -> Mesh {
        match self {
            Solid::Boxed(min, max) => outward(cuboid(*min, *max)),
            Solid::Prism(tri, z0, z1) => outward(prism(*tri, *z0, *z1)),
        }
    }

    fn holds(&self, p: Vec3) -> bool {
        match self {
            Solid::Boxed(min, max) => (0..3).all(|k| p[k] > min[k] && p[k] < max[k]),
            Solid::Prism(tri, z0, z1) => {
                let side = |a: [f64; 2], b: [f64; 2]| {
                    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
                };
                let s: Vec<f64> = (0..3).map(|i| side(tri[i], tri[(i + 1) % 3])).collect();
                p[2] > *z0
                    && p[2] < *z1
                    && (s.iter().all(|&x| x > 0.0) || s.iter().all(|&x| x < 0.0))
            }
        }
    }
}

#[test]
fn random_unions_of_exact_boxes_and_prisms_are_judged_as_their_union() {
    // Exact corners, no two of them within a grid step: nothing is welded, and the parity and
    // the orientation must give the union of the solids.
    let mut rng = Rng(0x5EED_1234);
    for _ in 0..300 {
        let count = 1 + (rng.unit() * 3.0) as usize;
        let solids: Vec<Solid> = (0..count).map(|_| rng.solid()).collect();
        let meshes: Vec<Mesh> = solids.iter().map(Solid::mesh).collect();
        let union = join(&meshes);
        for _ in 0..20 {
            let p = rng.point();
            let want = solids.iter().any(|s| s.holds(p));
            assert_eq!(point_in_mesh(p, &union), want, "{p:?}");
        }
    }
}
