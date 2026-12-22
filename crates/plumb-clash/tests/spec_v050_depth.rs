//! Acceptance tests for how deep a hard clash is (v0.5.0, docs/ARCHITECTURE.md, plumb-clash,
//! `overlap`). The reference computes the common part of two convex solids exactly, by
//! enumerating the corners of the intersection of their half-spaces, and then its narrowest width:
//! across a face, or across two edges. It shares no code with the engine.

use plumb_clash::{Clash, ClashEngine, ClashKind, ClashTest, Mesh, Vec3};

const TOL: f64 = 1e-9;

/// A small xorshift generator, so that every run of the test sees the same cases.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
    fn unit(&mut self) -> Vec3 {
        loop {
            let v = [
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
                self.range(-1.0, 1.0),
            ];
            let len = dot(v, v).sqrt();
            if len > 0.1 && len <= 1.0 {
                return scale(v, 1.0 / len);
            }
        }
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: Vec3) -> Vec3 {
    scale(a, 1.0 / dot(a, a).sqrt())
}

/// A right-handed orthonormal frame with random axes.
fn random_frame(r: &mut Rng) -> [Vec3; 3] {
    loop {
        let u = r.unit();
        let b = r.unit();
        let v = sub(b, scale(u, dot(b, u)));
        if dot(v, v).sqrt() > 0.1 {
            let v = norm(v);
            return [u, v, cross(u, v)];
        }
    }
}

/// Maps local coordinates to the world by a frame and an origin.
fn place(local: &[Vec3], frame: &[Vec3; 3], origin: Vec3) -> Vec<Vec3> {
    local
        .iter()
        .map(|p| {
            let mut w = origin;
            for k in 0..3 {
                w = [
                    w[0] + p[k] * frame[k][0],
                    w[1] + p[k] * frame[k][1],
                    w[2] + p[k] * frame[k][2],
                ];
            }
            w
        })
        .collect()
}

/// Corners of a convex solid in its own frame: a turned box, or a prism over a polygon of 3 to 6
/// corners on an ellipse (a bar when it is long). The prism's axis is local z.
fn local_solid(r: &mut Rng, kind: usize) -> Vec<Vec3> {
    if kind == 0 {
        let h = [r.range(0.05, 1.0), r.range(0.05, 1.0), r.range(0.05, 1.0)];
        let mut out = Vec::new();
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    out.push([sx * h[0], sy * h[1], sz * h[2]]);
                }
            }
        }
        return out;
    }
    let k = 3 + r.below(4);
    let rad = [r.range(0.02, 0.6), r.range(0.02, 0.6)];
    let len = if kind == 2 {
        r.range(1.0, 4.0)
    } else {
        r.range(0.05, 1.0)
    };
    let mut out = Vec::new();
    for _ in 0..k {
        let a = r.range(0.0, std::f64::consts::TAU);
        let p = [rad[0] * a.cos(), rad[1] * a.sin()];
        out.push([p[0], p[1], -len / 2.0]);
        out.push([p[0], p[1], len / 2.0]);
    }
    out
}

/// A convex solid described by its corners, its half-spaces `n . x <= c` (outward unit normals)
/// and its outward triangles.
struct Solid {
    verts: Vec<Vec3>,
    planes: Vec<(Vec3, f64)>,
    tris: Vec<[u32; 3]>,
}

impl Solid {
    /// Finds the faces of the convex hull of `verts` by brute force: every plane through three
    /// corners with all corners on one side. Each face is fanned into triangles, oriented outward.
    fn of(verts: Vec<Vec3>) -> Solid {
        let mut planes: Vec<(Vec3, f64)> = Vec::new();
        let n = verts.len();
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let c = cross(sub(verts[j], verts[i]), sub(verts[k], verts[i]));
                    if dot(c, c).sqrt() < 1e-9 {
                        continue;
                    }
                    let nn = norm(c);
                    let d = dot(nn, verts[i]);
                    let side: Vec<f64> = verts.iter().map(|v| dot(nn, *v) - d).collect();
                    let plane = if side.iter().all(|s| *s <= TOL) {
                        (nn, d)
                    } else if side.iter().all(|s| *s >= -TOL) {
                        ([-nn[0], -nn[1], -nn[2]], -d)
                    } else {
                        continue;
                    };
                    let known = planes.iter().any(|(m, e)| {
                        (0..3).all(|q| (m[q] - plane.0[q]).abs() < 1e-9)
                            && (e - plane.1).abs() < 1e-9
                    });
                    if !known {
                        planes.push(plane);
                    }
                }
            }
        }
        let mut tris = Vec::new();
        for &(nn, d) in &planes {
            let on: Vec<u32> = (0..n)
                .filter(|&v| (dot(nn, verts[v]) - d).abs() <= 1e-9)
                .map(|v| v as u32)
                .collect();
            let cen = on.iter().fold([0.0; 3], |acc, &v| {
                let p = verts[v as usize];
                [acc[0] + p[0], acc[1] + p[1], acc[2] + p[2]]
            });
            let cen = scale(cen, 1.0 / on.len() as f64);
            let e1 = norm(cross(
                nn,
                if nn[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                },
            ));
            let e2 = cross(nn, e1);
            let mut ang: Vec<(f64, u32)> = on
                .iter()
                .map(|&v| {
                    let q = sub(verts[v as usize], cen);
                    (dot(q, e2).atan2(dot(q, e1)), v)
                })
                .collect();
            ang.sort_by(|x, y| x.0.total_cmp(&y.0));
            for w in 1..ang.len() - 1 {
                let (mut p1, mut p2) = (ang[w].1, ang[w + 1].1);
                let p0 = ang[0].1;
                let c = cross(
                    sub(verts[p1 as usize], verts[p0 as usize]),
                    sub(verts[p2 as usize], verts[p0 as usize]),
                );
                if dot(c, nn) < 0.0 {
                    std::mem::swap(&mut p1, &mut p2);
                }
                tris.push([p0, p1, p2]);
            }
        }
        Solid {
            verts,
            planes,
            tris,
        }
    }

    fn mesh(&self) -> Mesh {
        Mesh {
            positions: self.verts.clone(),
            triangles: self.tris.clone(),
        }
    }

    fn inside(&self, p: Vec3) -> bool {
        self.planes.iter().all(|&(n, c)| dot(n, p) - c <= 1e-7)
    }
}

/// The part of the polygon `poly` with `n . x - c <= TOL`.
fn clip(poly: &[Vec3], n: Vec3, c: f64) -> Vec<Vec3> {
    let f: Vec<f64> = poly.iter().map(|p| dot(n, *p) - c).collect();
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let j = (i + 1) % poly.len();
        let (inside_i, inside_j) = (f[i] <= TOL, f[j] <= TOL);
        if inside_i {
            out.push(poly[i]);
        }
        if inside_i != inside_j {
            let s = f[i] / (f[i] - f[j]);
            let (p, q) = (poly[i], poly[j]);
            out.push([
                p[0] + s * (q[0] - p[0]),
                p[1] + s * (q[1] - p[1]),
                p[2] + s * (q[2] - p[2]),
            ]);
        }
    }
    out
}

/// True if triangle `t` has a point on the surface of solid `o`: a point on one of the faces of
/// `o`, which is the part of its plane inside all half-spaces of `o`.
fn meets_surface(t: &[Vec3; 3], o: &Solid) -> bool {
    o.planes.iter().any(|&(n, c)| {
        let mut poly = clip(t, n, c);
        poly = clip(&poly, scale(n, -1.0), -c);
        for &(m, e) in &o.planes {
            if poly.is_empty() {
                break;
            }
            poly = clip(&poly, m, e);
        }
        !poly.is_empty()
    })
}

/// Reference depth of two convex solids: `None` if they share no point, else the narrowest width of
/// the common part, and the narrowest along x, y, z and the normals of its faces only, with the
/// number of these normals (one and its opposite count once).
fn reference(a: &Solid, b: &Solid) -> Option<(f64, f64, usize)> {
    let mut planes = a.planes.clone();
    planes.extend(b.planes.iter().copied());
    let mut corners: Vec<Vec3> = Vec::new();
    for i in 0..planes.len() {
        for j in i + 1..planes.len() {
            for k in j + 1..planes.len() {
                let (ni, nj, nk) = (planes[i].0, planes[j].0, planes[k].0);
                let det = dot(ni, cross(nj, nk));
                if det.abs() < 1e-9 {
                    continue;
                }
                let (ci, cj, ck) = (planes[i].1, planes[j].1, planes[k].1);
                let x1 = scale(cross(nj, nk), ci);
                let x2 = scale(cross(nk, ni), cj);
                let x3 = scale(cross(ni, nj), ck);
                let p = [0, 1, 2].map(|q| (x1[q] + x2[q] + x3[q]) / det);
                if planes.iter().all(|&(n, c)| dot(n, p) - c <= 1e-7) {
                    corners.push(p);
                }
            }
        }
    }
    if corners.is_empty() {
        return None;
    }
    // A corner is found once for every three planes through it.
    corners.sort_by(|p, q| p.partial_cmp(q).expect("finite"));
    corners.dedup_by(|p, q| sub(*p, *q).iter().all(|x| x.abs() < 1e-9));
    let width = |d: Vec3| {
        let along = corners.iter().map(|p| dot(*p, d));
        let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| {
            (lo.min(s), hi.max(s))
        });
        hi - lo
    };
    let mut normals: Vec<Vec3> = Vec::new();
    for (s, o) in [(a, b), (b, a)] {
        for t in &s.tris {
            let tv = t.map(|v| s.verts[v as usize]);
            let n = norm(cross(sub(tv[1], tv[0]), sub(tv[2], tv[0])));
            let same = |m: &Vec3| dot(*m, n).abs() > 1.0 - 1e-15;
            let bounds = tv.iter().any(|v| o.inside(*v)) || meets_surface(&tv, o);
            if bounds && !normals.iter().any(same) {
                normals.push(n);
            }
        }
    }
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let flat = axes.into_iter().chain(normals.iter().copied());
    let across_faces = flat.map(width).fold(f64::INFINITY, f64::min);
    // Every edge of the common part joins two corners, so its narrowest direction is among those
    // that are perpendicular to two such lines; the normals of its faces are, too.
    let mut lines: Vec<Vec3> = Vec::new();
    for (i, p) in corners.iter().enumerate() {
        lines.extend(corners[i + 1..].iter().map(|q| sub(*q, *p)));
    }
    let mut narrowest = across_faces;
    for (i, &e) in lines.iter().enumerate() {
        for &f in &lines[i + 1..] {
            let d = cross(e, f);
            let len = dot(d, d).sqrt();
            if len > 1e-9 {
                narrowest = narrowest.min(width(scale(d, 1.0 / len)));
            }
        }
    }
    Some((narrowest.max(0.0), across_faces.max(0.0), normals.len()))
}

/// Engine clashes of two meshes with ids 1 and 2, `a` first.
fn run(a: &Mesh, b: &Mesh, tolerance: f64) -> Vec<Clash> {
    let engine = ClashEngine::new([(1, a), (2, b)]);
    engine.run(&ClashTest {
        name: "depth".into(),
        set_a: vec![1],
        set_b: vec![2],
        tolerance,
        clearance: None,
        ignore_pairs: Vec::new(),
    })
}

fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let s = Solid::of(vec![
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], max[1], min[2]],
        [min[0], max[1], min[2]],
        [min[0], min[1], max[2]],
        [max[0], min[1], max[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
    ]);
    s.mesh()
}

/// A random convex solid: a turned box, a prism or a long bar, moved by a random placement.
fn random_solid(r: &mut Rng) -> Solid {
    let kind = r.below(3);
    let local = local_solid(r, kind);
    let frame = random_frame(r);
    let origin = [r.range(-1.5, 1.5), r.range(-1.5, 1.5), r.range(-1.5, 1.5)];
    Solid::of(place(&local, &frame, origin))
}

#[test]
fn depth_of_random_convex_solids_matches_the_exact_common_part() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut clashes, mut touches, mut across_edges) = (0, 0, 0);
    for _ in 0..1500 {
        let (a, b) = (random_solid(&mut r), random_solid(&mut r));
        let (ma, mb) = (a.mesh(), b.mesh());
        let expect = reference(&a, &b);
        for (x, y) in [(&ma, &mb), (&mb, &ma)] {
            let found = run(x, y, 0.0);
            match expect {
                None => assert!(found.is_empty(), "a clash the reference does not see"),
                Some((narrowest, across_faces, normals)) => {
                    assert_eq!(found.len(), 1, "one hard clash expected");
                    assert_eq!(found[0].kind, ClashKind::Hard);
                    let got = found[0].overlap;
                    let most = if normals <= 8 {
                        narrowest
                    } else {
                        across_faces
                    };
                    assert!(
                        got >= narrowest - 1e-7 && got <= most + 1e-7 && got >= 0.0,
                        "overlap {got}, not from {narrowest} to {most} ({normals} normals)"
                    );
                }
            }
        }
        if let Some((d, across_faces, _)) = expect {
            clashes += 1;
            touches += usize::from(d <= 1e-6);
            across_edges += usize::from(d < across_faces - 1e-3);
        }
    }
    assert!(clashes > 150, "too few clashing cases: {clashes}");
    assert!(across_edges > 20, "too few across edges: {across_edges}");
    assert!(touches < clashes, "every case touches");
}

/// A solid and a second one that touches it: a face contact (the second one's face with normal
/// -d lies on the first one's face with normal d), or a corner or edge contact along a random d.
/// The second one lies beyond the first one's highest corner along d, so the two meet only there.
fn touching_pair(r: &mut Rng) -> (Solid, Solid) {
    let a = random_solid(r);
    let face = r.below(2) == 0;
    let d = if face {
        a.planes[r.below(a.planes.len())].0
    } else {
        r.unit()
    };
    let kind = r.below(3);
    let local = local_solid(r, kind);
    let frame = if face {
        // The third axis is -d, so a cap of a prism, or a face of a box, has the normal -d.
        let w = scale(d, -1.0);
        let other = r.unit();
        let u = norm(sub(other, scale(w, dot(other, w))));
        [u, cross(w, u), w]
    } else {
        random_frame(r)
    };
    let placed = place(&local, &frame, [0.0; 3]);
    let top = a
        .verts
        .iter()
        .map(|v| dot(*v, d))
        .fold(f64::NEG_INFINITY, f64::max);
    let low = placed
        .iter()
        .map(|v| dot(*v, d))
        .fold(f64::INFINITY, f64::min);
    let side = r.unit();
    let lateral = {
        let l = sub(side, scale(d, dot(side, d)));
        scale(norm(l), r.range(0.0, 0.3))
    };
    let shift = [
        (top - low) * d[0] + lateral[0],
        (top - low) * d[1] + lateral[1],
        (top - low) * d[2] + lateral[2],
    ];
    let moved: Vec<Vec3> = placed
        .iter()
        .map(|v| [v[0] + shift[0], v[1] + shift[1], v[2] + shift[2]])
        .collect();
    (a, Solid::of(moved))
}

#[test]
fn touching_solids_have_no_depth() {
    let mut r = Rng(0x1234_5678_9ABC_DEF1);
    let mut checked = 0;
    for _ in 0..1500 {
        let (a, b) = touching_pair(&mut r);
        let (ma, mb) = (a.mesh(), b.mesh());
        match reference(&a, &b) {
            None => assert!(
                run(&ma, &mb, 0.0).is_empty(),
                "a contact the reference does not see"
            ),
            Some((d, _, _)) => {
                assert!(d <= 1e-6, "reference touch depth {d}");
                for (x, y) in [(&ma, &mb), (&mb, &ma)] {
                    let found = run(x, y, 0.0);
                    assert_eq!(found.len(), 1, "a touch is a hard clash at tolerance 0");
                    assert!(
                        found[0].overlap <= 1e-6,
                        "touch overlap {}",
                        found[0].overlap
                    );
                    assert!(found[0].overlap >= 0.0);
                }
                // A contact is left out by any tolerance above a micrometre.
                assert!(run(&ma, &mb, 1.5e-6).is_empty());
                checked += 1;
            }
        }
    }
    assert!(checked > 100, "too few touching cases: {checked}");
}

/// A square bar of half-width `h` along the unit direction `dir` (in the xy plane), length 4 m,
/// centred on the origin, as a closed solid.
fn bar(dir: Vec3, h: f64) -> Mesh {
    let side = [-dir[1], dir[0], 0.0];
    let mut local = Vec::new();
    for s in [-2.0, 2.0] {
        for (y, z) in [(-h, -h), (h, -h), (h, h), (-h, h)] {
            local.push([s * dir[0] + y * side[0], s * dir[1] + y * side[1], z]);
        }
    }
    Solid::of(local).mesh()
}

#[test]
fn crossing_bars_are_as_deep_as_they_are_thick() {
    // Two square bars of 0.03 m thickness: one along x, one at 45 degrees in the same plane. The
    // common part is 0.03 m thick across each bar, not the 4 m long box that the two bounding boxes
    // share.
    let h = 0.015;
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let (a, b) = (bar([1.0, 0.0, 0.0], h), bar([s, s, 0.0], h));
    for (x, y) in [(&a, &b), (&b, &a)] {
        let found = run(x, y, 0.0);
        assert_eq!(found.len(), 1);
        assert!(
            (found[0].overlap - 0.03).abs() < 1e-9,
            "overlap {}",
            found[0].overlap
        );
        assert!(run(x, y, 0.031).is_empty());
        assert_eq!(run(x, y, 0.029).len(), 1);
    }
    // Square bars at right angles: the common part is a cube of the bar's thickness.
    let (c, d) = (bar([1.0, 0.0, 0.0], h), bar([0.0, 1.0, 0.0], h));
    let found = run(&c, &d, 0.0);
    assert!(
        (found[0].overlap - 0.03).abs() < 1e-9,
        "overlap {}",
        found[0].overlap
    );
}

#[test]
fn a_solid_inside_another_is_as_deep_as_its_thinnest_side() {
    // The inner box lies inside the outer one, so the surfaces do not meet and the depth is the
    // thinnest side of the inner box: 0.5 in z.
    let outer = cuboid([0.0; 3], [4.0; 3]);
    let inner = cuboid([1.0, 1.0, 0.5], [2.0, 1.5, 1.0]);
    let found = run(&outer, &inner, 0.0);
    assert_eq!(found.len(), 1);
    assert!(
        (found[0].overlap - 0.5).abs() < 1e-9,
        "overlap {}",
        found[0].overlap
    );
    let found = run(&inner, &outer, 0.0);
    assert!(
        (found[0].overlap - 0.5).abs() < 1e-9,
        "overlap {}",
        found[0].overlap
    );
}

#[test]
fn a_mesh_that_is_not_closed_keeps_the_common_box() {
    // The cube with its top removed is not closed; the depth stays at the smallest side of the
    // common box, 0.5 here.
    let full = cuboid([0.0; 3], [1.0; 3]);
    let mut open = full.clone();
    open.triangles.drain(10..12);
    let other = cuboid([0.2, 0.2, 0.5], [0.8, 0.8, 3.0]);
    let found = run(&open, &other, 0.0);
    assert_eq!(found.len(), 1);
    assert!(
        (found[0].overlap - 0.5).abs() < 1e-9,
        "overlap {}",
        found[0].overlap
    );
}

#[test]
fn tolerance_keeps_deep_clashes_and_drops_the_rest_exactly_at_the_depth() {
    let mut r = Rng(0xDEAD_BEEF_0BAD_F00D);
    for _ in 0..800 {
        let (a, b) = (random_solid(&mut r), random_solid(&mut r));
        let Some((d, across_faces, normals)) = reference(&a, &b) else {
            continue;
        };
        let tol = r.range(0.0, 0.5);
        // With many faces the engine looks across faces only.
        let most = if normals <= 8 { d } else { across_faces };
        if tol > d - 1e-6 && tol < most + 1e-6 {
            continue;
        }
        let reported = run(&a.mesh(), &b.mesh(), tol).len();
        assert_eq!(reported, usize::from(d >= tol), "depth {d} tolerance {tol}");
    }
}

#[test]
fn a_corner_in_the_middle_of_an_edge_does_not_open_a_solid() {
    // Two slanted bars, one of them with two corners more on an edge, on one side of it only: the
    // faces on both sides share the edge, though no two of their sides are equal.
    let h = 0.015;
    let s = 3.0_f64.sqrt().recip();
    let plain = bar([s, s, s], h);
    let other = bar([-s, s, s], h);
    let depth = run(&plain, &other, 0.0)[0].overlap;
    let mut more = plain;
    let t = more.triangles[0];
    let first = more.positions.len() as u32;
    let (p, q) = (more.positions[t[0] as usize], more.positions[t[1] as usize]);
    for share in [1.0 / 3.0, 0.5] {
        more.positions
            .push([0, 1, 2].map(|k| p[k] + share * (q[k] - p[k])));
    }
    more.triangles[0] = [t[0], first, t[2]];
    more.triangles.push([first + 1, t[1], t[2]]);
    more.triangles.push([first, first + 1, t[2]]);
    for (x, y) in [(&more, &other), (&other, &more)] {
        let overlap = run(x, y, 0.0)[0].overlap;
        assert!((overlap - depth).abs() < 1e-9, "{overlap} != {depth}");
    }
    // Without the triangle between the two corners there is a hole, and the common box counts.
    more.triangles.pop();
    let open = run(&more, &other, 0.0)[0].overlap;
    assert!(open > depth + 1e-3, "{open}, {depth} when closed");
}

#[test]
fn a_face_turned_over_does_not_change_the_depth_of_a_closed_bar() {
    // A closed bar with one triangle's winding reversed is still closed: its edges are each used
    // twice. Its depth is the thickness of the crossing bars, 0.03 m, not the common box.
    let h = 0.015;
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let mut turned = bar([1.0, 0.0, 0.0], h);
    turned.triangles[3].swap(1, 2);
    let other = bar([s, s, 0.0], h);
    for (x, y) in [(&turned, &other), (&other, &turned)] {
        let found = run(x, y, 0.0);
        assert_eq!(found.len(), 1);
        assert!(
            (found[0].overlap - 0.03).abs() < 1e-9,
            "overlap {}",
            found[0].overlap
        );
    }
}

#[test]
fn crossing_bars_far_from_the_origin_keep_their_thickness() {
    // The same crossing bars moved 2e7 m along x: coordinates there have about 4e-9 m of rounding,
    // so the depth is checked to 1e-6 m rather than 1e-9 m.
    let h = 0.015;
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let shift = |mut m: Mesh| {
        for p in m.positions.iter_mut() {
            p[0] += 2e7;
        }
        m
    };
    let (a, b) = (shift(bar([1.0, 0.0, 0.0], h)), shift(bar([s, s, 0.0], h)));
    let found = run(&a, &b, 0.0);
    assert_eq!(found.len(), 1);
    assert!(
        (found[0].overlap - 0.03).abs() < 1e-6,
        "overlap {}",
        found[0].overlap
    );
}

/// A box of 4 x 4 x 0.5 m with a square hole of 1 x 1 m through its middle, as one closed mesh.
fn slab_with_a_hole() -> Mesh {
    let ring = |z: f64, h: f64| [[-h, -h, z], [h, -h, z], [h, h, z], [-h, h, z]];
    let mut m = Mesh::new();
    for corners in [
        ring(0.0, 2.0),
        ring(0.5, 2.0),
        ring(0.0, 0.5),
        ring(0.5, 0.5),
    ] {
        m.positions.extend(corners);
    }
    let mut quad = |a: u32, b: u32, c: u32, d: u32| {
        m.triangles.extend([[a, b, c], [a, c, d]]);
    };
    for k in 0..4u32 {
        let l = (k + 1) % 4;
        quad(k, l, 4 + l, 4 + k); // around the slab
        quad(8 + l, 8 + k, 12 + k, 12 + l); // around the hole
        quad(4 + k, 4 + l, 12 + l, 12 + k); // above
        quad(l, k, 8 + k, 8 + l); // below
    }
    m
}

/// The mesh in a turned frame, away from the origin.
fn in_frame(m: &Mesh, frame: &[Vec3; 3], origin: Vec3) -> Mesh {
    let mut out = m.clone();
    out.positions = place(&m.positions, frame, origin);
    out
}

/// The overlap of the one hard clash of two meshes.
fn only_overlap(a: &Mesh, b: &Mesh) -> f64 {
    let clashes = run(a, b, 0.0);
    assert_eq!(clashes.len(), 1, "{clashes:?}");
    assert_eq!(clashes[0].kind, ClashKind::Hard);
    clashes[0].overlap
}

#[test]
fn what_fits_into_a_hole_only_touches_it() {
    let slab = slab_with_a_hole();
    let mut rng = Rng(0x51_7cc1_b727_220a);
    let plain = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let far = [4_000_000.0, -5_000_000.0, 300.0];
    let mut frames = vec![
        (plain, [0.0; 3]),
        (plain, [1000.0, 2000.0, 30.0]),
        (plain, far),
    ];
    frames.extend((0..20).map(|_| (random_frame(&mut rng), [12.0, -7.0, 3.0])));
    for (frame, origin) in frames {
        let slab = in_frame(&slab, &frame, origin);
        // (half the width of the column, its lower and upper end, its depth in the slab)
        let columns = [
            // It fits: through the slab, as thick as it, ending inside of it, standing on nothing.
            (0.5, -1.0, 2.0, 0.0),
            (0.5, 0.0, 0.5, 0.0),
            (0.5, 0.1, 0.4, 0.0),
            (0.5, 0.5, 3.0, 0.0),
            // It is too wide by 1 mm and 1 cm on each side: what they have in common is a ring,
            // and the edges of the column lie the deepest in the slab. At 10 cm it is a lump, as
            // deep as the part of the column in the slab is high.
            (0.501, -1.0, 2.0, 0.001 * 2.0_f64.sqrt()),
            (0.51, 0.0, 0.5, 0.01 * 2.0_f64.sqrt()),
            (0.6, 0.1, 0.4, 0.3),
            // It stands on the slab.
            (0.7, 0.5, 3.0, 0.0),
            // It reaches 1 mm into the slab.
            (0.7, 0.499, 3.0, 0.001),
        ];
        for (h, lo, hi, depth) in columns {
            let column = in_frame(&cuboid([-h, -h, lo], [h, h, hi]), &frame, origin);
            for (a, b) in [(&slab, &column), (&column, &slab)] {
                let overlap = only_overlap(a, b);
                assert!(
                    (overlap - depth).abs() < 2e-6,
                    "{h} {lo} {hi}: {overlap} not {depth}"
                );
            }
        }
        // Smaller than the hole it does not even touch.
        let thin = in_frame(
            &cuboid([-0.49, -0.49, -1.0], [0.49, 0.49, 2.0]),
            &frame,
            origin,
        );
        assert!(run(&slab, &thin, 0.0).is_empty());
    }
}

#[test]
fn solids_that_share_faces_and_space_are_deep() {
    // The same box twice, and boxes inside of it with one, two, three or four faces in common.
    let whole = cuboid([0.0; 3], [2.0, 1.0, 0.5]);
    assert!((only_overlap(&whole, &whole) - 0.5).abs() < TOL);
    let inner = [
        ([0.5, 0.2, 0.0], [1.0, 0.8, 0.25], 0.25),
        ([0.0, 0.2, 0.0], [0.1, 0.8, 0.25], 0.1),
        ([0.0, 0.0, 0.0], [0.3, 0.2, 0.25], 0.2),
        ([0.5, 0.0, 0.0], [0.7, 1.0, 0.5], 0.2),
    ];
    for (lo, hi, depth) in inner {
        let part = cuboid(lo, hi);
        for (a, b) in [(&whole, &part), (&part, &whole)] {
            assert!((only_overlap(a, b) - depth).abs() < TOL, "{lo:?} {hi:?}");
        }
    }
    // Side by side, edge to edge, and corner to corner they only touch.
    for lo in [
        [2.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [2.0, 1.0, 0.5],
        [0.5, 0.3, 0.5],
    ] {
        let next = cuboid(lo, [lo[0] + 1.0, lo[1] + 1.0, lo[2] + 1.0]);
        assert_eq!(only_overlap(&whole, &next), 0.0, "{lo:?}");
    }
}
