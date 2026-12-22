//! Openings taken out of a closed body mesh (v0.5.0, docs/ARCHITECTURE.md, plumb-geom).
//!
//! Each convex part of an opening is subtracted from the body in turn. The body triangles that
//! meet the part are split by its planes and the pieces outside it are kept. The faces of the
//! part that lie inside the body are added, turned round, because they bound the cavity.

use crate::tri::loop_triangles;
use plumb_math::{cross, dot, length, lerp, normalize, sub, Mesh, Vec3};
use rustc_hash::FxHashMap;

/// Distance (m) within which a point counts as on a plane. Only rounding has to fit in it, because
/// the faces of an opening are moved onto those of the body first (see [`SNAP`]).
const EPS: f64 = 1e-8;
/// A face of an opening that lies within this (m) of the plane of a face of the body is moved into
/// that plane, so that a wall as thick as its opening keeps no skin. A file written to six decimals
/// puts such faces a few micrometres apart when they are turned.
const SNAP: f64 = 1e-5;
/// The convexity test: no corner of an opening lies farther than this outside a face (m).
const CONVEX_EPS: f64 = 1e-6;
/// Coordinates farther from zero than this (m) are brought near it for the cut.
const FAR: f64 = 1000.0;
/// A corner closer than this (m) to the side of a triangle lies on it.
const ON_SIDE: f64 = 2e-7;
/// Positions closer than this (m) are one vertex; a split point computed twice lands on one vertex.
const WELD: f64 = 1e-7;
/// Side (m) of the buckets in which the welder keeps points. Much larger than WELD.
const BUCKET: f64 = 1e-6;
/// Most directions that are tried for the caps of a prism.
const MAX_CAP_DIRECTIONS: usize = 64;
/// The plane of a triangle whose cross product (twice its area, m^2) is no longer than this is not
/// used: its direction is mostly rounding.
const MIN_CROSS: f64 = 1e-12;
/// A triangle whose cross product is no longer than this is a line, and is left out.
const LINE_CROSS: f64 = 1e-15;
/// Tolerance on barycentric coordinates when a ray may graze an edge (the count is then unsure).
const GRAZE: f64 = 1e-9;
/// Ray directions tried by `inside`, in turn, until two do not graze an edge. They are not
/// axis-aligned, so a ray seldom runs along a face of an axis-aligned model.
const RAYS: [Vec3; 4] = [
    [0.4071, 0.5893, 0.7004],
    [-0.6123, 0.3317, 0.7171],
    [0.2387, -0.8011, 0.5470],
    [-0.4519, -0.3727, -0.8105],
];
/// Where in the box of an opening the two points are from which its faces are judged, as shares of
/// its sides: off the middle, so that they are unlikely to lie on a face of the body.
const PROBES: [Vec3; 2] = [[0.5123, 0.5246, 0.5369], [0.3171, 0.6413, 0.2837]];

type Tri = [Vec3; 3];

/// A plane with unit normal `n`; `value(p)` is positive on the side that `n` points to.
#[derive(Clone, Copy)]
struct Plane {
    n: Vec3,
    d: f64,
}

impl Plane {
    fn value(&self, p: Vec3) -> f64 {
        dot(self.n, p) - self.d
    }
}

/// A closed convex opening part: its outward triangles, one plane per triangle, and its box.
struct Convex {
    tris: Vec<Tri>,
    planes: Vec<Plane>,
    lo: Vec3,
    hi: Vec3,
}

/// The body with every opening taken out. The result is `body` itself when no opening takes
/// anything away.
pub fn cut_openings(body: &Mesh, openings: &[Mesh]) -> Mesh {
    // A model far from the origin is cut near it, because the products of far coordinates lose the
    // digits that tell two faces apart. Whole metres are taken off, so nothing is lost by that.
    let origin = body
        .positions
        .iter()
        .find(|p| p.iter().all(|x| x.is_finite()));
    let shift = origin.map_or([0.0; 3], |p| {
        p.map(|x| if x.abs() > FAR { x.round() } else { 0.0 })
    });
    let mut tris = boxed(&body_triangles(body, shift));
    let mut changed = false;
    for opening in openings {
        for part in convex_parts(opening, shift) {
            let (next, did_cut) = subtract(&tris, &part);
            if did_cut {
                tris = next;
                changed = true;
            }
        }
    }
    if !changed {
        return body.clone();
    }
    let mut mesh = to_mesh(&tris);
    for p in &mut mesh.positions {
        *p = [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]];
    }
    mesh
}

/// The point with index `i`, if it exists and is finite.
fn point(points: &[Vec3], i: u32) -> Option<Vec3> {
    points
        .get(i as usize)
        .copied()
        .filter(|p| p.iter().all(|x| x.is_finite()))
}

/// The triangles of the body whose corners exist and are finite, less `shift`. Others are ignored.
fn body_triangles(body: &Mesh, shift: Vec3) -> Vec<Tri> {
    let corner = |i: u32| point(&body.positions, i).map(|p| sub(p, shift));
    body.triangles
        .iter()
        .filter_map(|t| Some([corner(t[0])?, corner(t[1])?, corner(t[2])?]))
        .collect()
}

/// The three undirected edges of a triangle, each as (smaller index, larger index).
fn edge_keys(t: [u32; 3]) -> [(u32, u32); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])].map(|(a, b)| (a.min(b), a.max(b)))
}

/// The convex closed parts of an opening. Parts are the groups of triangles that share edges.
/// A group is skipped unless it is closed, non-degenerate, convex and of positive volume.
fn convex_parts(opening: &Mesh, shift: Vec3) -> Vec<Convex> {
    // Weld the corners first, so that a file which repeats a point still forms a closed surface.
    // A triangle with a repeated corner bounds nothing.
    let mut welder = Welder::default();
    let mut corner = |i: u32| Some(welder.id(sub(point(&opening.positions, i)?, shift)));
    let tris: Vec<[u32; 3]> = opening
        .triangles
        .iter()
        .filter_map(|t| Some([corner(t[0])?, corner(t[1])?, corner(t[2])?]))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    let mut parts = Vec::new();
    for group in components(&tris, &welder.points) {
        match convex_part(&group, &welder.points) {
            Some(part) => parts.push(part),
            None => parts.extend(prism_parts(&group, &welder.points)),
        }
    }
    parts
}

/// The convex pieces of a group that is a prism over an outline that is not convex, such as an
/// L-shaped opening: one for each triangle of its cap. None when the group is no closed prism.
fn prism_parts(tris: &[[u32; 3]], points: &[Vec3]) -> Vec<Convex> {
    if !is_closed(tris) {
        return Vec::new();
    }
    let mut corners: Vec<u32> = tris.iter().flatten().copied().collect();
    corners.sort_unstable();
    corners.dedup();
    let at = |i: u32| points[i as usize];
    let mut tried: Vec<Vec3> = Vec::new();
    for t in tris {
        let n = normalize(cross(sub(at(t[1]), at(t[0])), sub(at(t[2]), at(t[0]))));
        if tried.iter().any(|m| dot(*m, n).abs() > 1.0 - 1e-9) {
            continue;
        }
        if tried.len() == MAX_CAP_DIRECTIONS {
            break;
        }
        tried.push(n);
        // The caps are the two planes, across n, that hold all the corners.
        let heights: Vec<f64> = corners.iter().map(|&i| dot(n, at(i))).collect();
        let high = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let low = heights.iter().copied().fold(f64::INFINITY, f64::min);
        let is_top = |i: u32| dot(n, at(i)) >= high - CONVEX_EPS;
        let flat = heights
            .iter()
            .all(|h| *h >= high - CONVEX_EPS || *h <= low + CONVEX_EPS);
        if !flat || high - low <= EPS {
            continue;
        }
        let (top, bottom): (Vec<u32>, Vec<u32>) = corners.iter().partition(|&&i| is_top(i));
        if top.len() != bottom.len() {
            continue;
        }
        let middle = |ids: &[u32]| centroid(&ids.iter().map(|&i| at(i)).collect::<Vec<_>>());
        let sweep = sub(middle(&top), middle(&bottom));
        let is_prism = top.iter().all(|&i| {
            let foot = sub(at(i), sweep);
            bottom
                .iter()
                .any(|&j| length(sub(at(j), foot)) <= CONVEX_EPS)
        });
        if is_prism {
            return tris
                .iter()
                .filter(|t| t.iter().all(|&i| is_top(i)))
                .filter_map(|t| triangle_prism(t.map(at), sweep))
                .collect();
        }
    }
    Vec::new()
}

/// The prism that has the triangle `t`, counter-clockwise from outside, as its top.
fn triangle_prism(t: Tri, sweep: Vec3) -> Option<Convex> {
    let points = [
        t[0],
        t[1],
        t[2],
        sub(t[0], sweep),
        sub(t[1], sweep),
        sub(t[2], sweep),
    ];
    let mut tris = vec![[0, 1, 2], [3, 5, 4]];
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        tris.push([a + 3, b + 3, b]);
        tris.push([a + 3, b, a]);
    }
    convex_part(&tris, &points)
}

/// The triangles of a flat face with holes (v0.5.0): the outer loop without what is inside of the
/// inner ones. They turn the way that the outer loop does.
pub(crate) fn without_holes(outer: &[Vec3], inner: &[Vec<Vec3>]) -> Mesh {
    let corners = |loop_: &[Vec3]| -> Vec<Tri> {
        loop_triangles(loop_)
            .iter()
            .map(|t| t.map(|k| loop_[k as usize]))
            .collect()
    };
    let mut tris = corners(outer);
    let Some(n) = tris.first().map(|t| plane_of(t).n) else {
        return Mesh::new();
    };
    for hole in inner.iter().flat_map(|hole| corners(hole)) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for corner in hole {
            for k in 0..3 {
                lo[k] = lo[k].min(corner[k]);
                hi[k] = hi[k].max(corner[k]);
            }
        }
        // A prism over the hole without an end: only its three sides cut.
        let part = Convex {
            tris: Vec::new(),
            planes: edge_planes(&hole, n)
                .map(|side| Plane {
                    n: side.n.map(|x| -x),
                    d: -side.d,
                })
                .to_vec(),
            lo,
            hi,
        };
        let mut next = Vec::with_capacity(tris.len() + 4);
        for t in tris {
            if overlaps(&t, lo, hi) {
                cut_triangle(t, &part, &mut next);
            } else {
                next.push(t);
            }
        }
        tris = next;
    }
    to_mesh(&boxed(&tris))
}

/// Groups triangles into the solids that they bound: two triangles belong together when they meet at
/// an edge with the inside between them.
fn components(tris: &[[u32; 3]], points: &[Vec3]) -> Vec<Vec<[u32; 3]>> {
    let mut by_edge: FxHashMap<(u32, u32), Vec<usize>> = FxHashMap::default();
    for (t, tri) in tris.iter().enumerate() {
        for key in edge_keys(*tri) {
            by_edge.entry(key).or_default().push(t);
        }
    }
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); tris.len()];
    for (edge, around) in &by_edge {
        for (a, b) in neighbours(*edge, around, tris, points) {
            beside[a].push(b);
            beside[b].push(a);
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut groups = Vec::new();
    for start in 0..tris.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut group = Vec::new();
        while let Some(t) = stack.pop() {
            group.push(t);
            for &u in &beside[t] {
                if !seen[u] {
                    seen[u] = true;
                    stack.push(u);
                }
            }
        }
        group.sort_unstable();
        groups.push(group.into_iter().map(|t| tris[t]).collect());
    }
    groups
}

/// The pairs among the triangles around an edge that bound the same solid. Two triangles are one
/// pair. More of them meet where solids touch: going round the edge, the inside of a solid is
/// entered through one triangle and left through the next.
fn neighbours(
    (a, b): (u32, u32),
    around: &[usize],
    tris: &[[u32; 3]],
    points: &[Vec3],
) -> Vec<(usize, usize)> {
    if around.len() <= 2 {
        return around.windows(2).map(|w| (w[0], w[1])).collect();
    }
    let at = |i: u32| points[i as usize];
    let axis = normalize(sub(at(b), at(a)));
    let third = |t: usize| tris[t].iter().copied().find(|&i| i != a && i != b);
    let Some(first) = third(around[0]) else {
        return Vec::new();
    };
    let side = cross(axis, sub(at(first), at(a)));
    let up = cross(side, axis);
    let (side, up) = (normalize(side), normalize(up));
    // The angle of each triangle, and whether it runs from a to b: then its solid lies before it.
    let mut turn: Vec<(f64, bool, usize)> = around
        .iter()
        .filter_map(|&t| {
            let to = sub(at(third(t)?), at(a));
            let angle = dot(to, side).atan2(dot(to, up));
            // Triangles on top of each other have one angle.
            let angle = (angle * 1e6).round() / 1e6;
            let forward = edge_keys_directed(tris[t]).contains(&(a, b));
            Some((angle, !forward, t))
        })
        .collect();
    turn.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    let next = turn.iter().cycle().skip(1);
    turn.iter()
        .zip(next)
        .filter(|(from, to)| from.1 && !to.1)
        .map(|(from, to)| (from.2, to.2))
        .collect()
}

/// The convex part made of one group of welded triangles, or None if it is not such a part.
fn convex_part(tris: &[[u32; 3]], points: &[Vec3]) -> Option<Convex> {
    if !is_closed(tris) {
        return None;
    }
    let mut pts: Vec<Tri> = Vec::with_capacity(tris.len());
    let mut planes = Vec::with_capacity(tris.len());
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for t in tris {
        let p = [
            point(points, t[0])?,
            point(points, t[1])?,
            point(points, t[2])?,
        ];
        let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        // A sliver has no reliable plane.
        let len = length(c);
        if !len.is_finite() || len <= MIN_CROSS {
            return None;
        }
        let n = normalize(c);
        planes.push(Plane { n, d: dot(n, p[0]) });
        for corner in p {
            for (k, &x) in corner.iter().enumerate() {
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        pts.push(p);
    }
    // Convex: no corner lies more than EPS outside the plane of any triangle.
    let convex = planes
        .iter()
        .all(|pl| pts.iter().flatten().all(|&v| pl.value(v) <= CONVEX_EPS));
    if !convex {
        return None;
    }
    // A flat or inside-out surface has no positive volume (the sum of signed tetrahedra about a
    // corner); it encloses nothing, so it is skipped.
    let o = pts[0][0];
    let volume: f64 = pts
        .iter()
        .map(|p| dot(sub(p[0], o), cross(sub(p[1], o), sub(p[2], o))))
        .sum::<f64>()
        / 6.0;
    if !volume.is_finite() || volume <= 0.0 {
        return None;
    }
    Some(Convex {
        tris: pts,
        planes,
        lo,
        hi,
    })
}

/// True if a group of welded triangles is closed and consistently turned: every directed edge
/// occurs once, and its reverse once. A degenerate triangle (a repeated corner) makes an edge count
/// twice, so it fails here.
fn is_closed(tris: &[[u32; 3]]) -> bool {
    let mut directed: FxHashMap<(u32, u32), u32> = FxHashMap::default();
    for t in tris {
        for edge in edge_keys_directed(*t) {
            *directed.entry(edge).or_default() += 1;
        }
    }
    directed
        .iter()
        .all(|(&(a, b), &n)| n == 1 && directed.get(&(b, a)) == Some(&1))
}

/// The directed edges of a welded triangle.
fn edge_keys_directed(t: [u32; 3]) -> [(u32, u32); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}

/// True if the box of a triangle or polygon meets the box lo..hi, grown by EPS.
fn overlaps(t: &[Vec3], lo: Vec3, hi: Vec3) -> bool {
    (0..3).all(|a| {
        let (mn, mx) = t
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(mn, mx), p| {
                (mn.min(p[a]), mx.max(p[a]))
            });
        mx >= lo[a] - EPS && mn <= hi[a] + EPS
    })
}

/// True if the plane of the triangle is of no use.
fn is_sliver(t: &Tri) -> bool {
    let len = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    !len.is_finite() || len <= MIN_CROSS
}

/// True if the triangle is only a line or a point.
fn is_line(t: &Tri) -> bool {
    let len = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    !len.is_finite() || len <= LINE_CROSS
}

/// Subtracts one convex part from the triangles. Returns the new triangles and whether anything
/// changed. The faces of the part are judged against the triangles as they were before the cut.
fn subtract(tris: &[Boxed], part: &Convex) -> (Vec<Boxed>, bool) {
    let near = |part: &Convex, around: f64| -> Vec<Boxed> {
        let lo = part.lo.map(|x| x - around);
        let hi = part.hi.map(|x| x + around);
        tris.iter()
            .filter(|b| overlaps(&b.tri, lo, hi))
            .copied()
            .collect()
    };
    let moved = snapped(part, &near(part, SNAP));
    let part = moved.as_ref().unwrap_or(part);
    let near = near(part, 0.0);
    let faces = face_pieces(tris, &near, part);
    let mut next = Vec::with_capacity(tris.len() + faces.len());
    let mut removed = false;
    let mut pieces = Vec::new();
    for b in tris {
        if overlaps(&b.tri, part.lo, part.hi) {
            pieces.clear();
            removed |= cut_triangle(b.tri, part, &mut pieces);
            next.extend(boxed(&pieces));
        } else {
            next.push(*b);
        }
    }
    let changed = removed || !faces.is_empty();
    if !changed {
        return (tris.to_vec(), false);
    }
    next.extend(boxed(&faces));
    (next, true)
}

/// The part with each face moved into the plane of a face of the body that is parallel to it and
/// within SNAP of all its corners. None when there is no such face. The largest triangle gives the
/// plane, because the plane of a thin one is not exact.
fn snapped(part: &Convex, near: &[Boxed]) -> Option<Convex> {
    // The faces are the distinct planes: a flat face of several triangles is one.
    let mut faces: Vec<Plane> = Vec::new();
    let face_of: Vec<usize> = part
        .planes
        .iter()
        .map(|plane| {
            let same = |f: &Plane| dot(f.n, plane.n) > 1.0 - 1e-12 && (f.d - plane.d).abs() < WELD;
            faces.iter().position(same).unwrap_or_else(|| {
                faces.push(*plane);
                faces.len() - 1
            })
        })
        .collect();
    let mut moved = false;
    let targets: Vec<Plane> = faces
        .iter()
        .enumerate()
        .map(|(k, face)| {
            let corners: Vec<Vec3> = part
                .tris
                .iter()
                .zip(&face_of)
                .filter(|(_, &f)| f == k)
                .flat_map(|(t, _)| t)
                .copied()
                .collect();
            let mut best = (MIN_CROSS, *face);
            for b in near {
                let t = &b.tri;
                let size = length(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                if size.is_nan() || size <= best.0 {
                    continue;
                }
                let mut plane = plane_of(t);
                if dot(plane.n, face.n) < 0.0 {
                    plane = Plane {
                        n: plane.n.map(|x| -x),
                        d: -plane.d,
                    };
                }
                if dot(plane.n, face.n) < 0.999 {
                    continue;
                }
                if corners.iter().all(|&p| plane.value(p).abs() <= SNAP) {
                    best = (size, plane);
                    moved = true;
                }
            }
            best.1
        })
        .collect();
    if !moved {
        return None;
    }
    // Every corner goes to where its planes meet now.
    let place = |p: Vec3| {
        let mut through: Vec<Plane> = Vec::new();
        for (t, &f) in part.tris.iter().zip(&face_of) {
            if t.contains(&p) && !through.iter().any(|q| q.n == targets[f].n) {
                through.push(targets[f]);
            }
        }
        meeting_point(&through, p)
    };
    let tris: Vec<Tri> = part.tris.iter().map(|t| t.map(place)).collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for corner in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(corner[k]);
            hi[k] = hi[k].max(corner[k]);
        }
    }
    Some(Convex {
        tris,
        planes: face_of.iter().map(|&f| targets[f]).collect(),
        lo,
        hi,
    })
}

/// The point where the three planes meet that are the least parallel; `p` itself when no three of
/// them meet in a point close to it.
fn meeting_point(planes: &[Plane], p: Vec3) -> Vec3 {
    let mut best = (1e-3, p);
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            let ab = cross(a.n, b.n);
            for c in &planes[j + 1..] {
                let det = dot(ab, c.n);
                if det.abs() <= best.0 {
                    continue;
                }
                // Solved for the way from p, which is short, so far coordinates cost no digits.
                let (x, y, z) = (-a.value(p), -b.value(p), -c.value(p));
                let (bc, ca) = (cross(b.n, c.n), cross(c.n, a.n));
                let step: Vec3 = std::array::from_fn(|k| (x * bc[k] + y * ca[k] + z * ab[k]) / det);
                if length(step) < 100.0 * SNAP {
                    best = (det.abs(), [p[0] + step[0], p[1] + step[1], p[2] + step[2]]);
                }
            }
        }
    }
    best.1
}

/// Cuts one body triangle by a convex part: the pieces outside the part go to `out`. Returns true
/// if some piece inside the part was taken away.
fn cut_triangle(tri: Tri, part: &Convex, out: &mut Vec<Tri>) -> bool {
    let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let mut rest = tri.to_vec();
    for plane in &part.planes {
        if rest.iter().all(|&p| plane.value(p).abs() <= EPS) {
            // The piece lies in a face of the part. When the two normals point against each
            // other, the body is on the outside of the part: the piece stays whole. When they
            // agree, the body lies inside the part on this side, so the piece goes on.
            if dot(normal, plane.n) < 0.0 {
                out.extend(fan(&rest));
                return false;
            }
            continue;
        }
        out.extend(fan(&clip(&rest, plane, 1.0)));
        rest = clip(&rest, plane, -1.0);
        if rest.len() < 3 {
            return false;
        }
    }
    // What is left lies inside the part and goes away.
    !fan(&rest).is_empty()
}

/// Pieces of the part's faces that lie inside the body and not on its surface, with the winding
/// turned round so that they face into the cavity.
fn face_pieces(body: &[Boxed], near: &[Boxed], part: &Convex) -> Vec<Tri> {
    let mut out = Vec::new();
    let probes = PROBES.map(|at| {
        let p = [0, 1, 2].map(|k| lerp(part.lo, part.hi, at[k])[k]);
        (p, inside(p, body))
    });
    for (face, plane) in part.tris.iter().zip(&part.planes) {
        let mut cuts: Vec<(Plane, Vec3, Vec3)> = Vec::new();
        // Body triangles lying in this face: their edges cut the face, and the pieces inside
        // them are on the body surface, so they are not added.
        let mut walls: Vec<([Plane; 3], Vec3, Vec3)> = Vec::new();
        for b in near {
            let t = &b.tri;
            if is_sliver(t) {
                continue;
            }
            let values = t.map(|p| plane.value(p));
            let own = plane_of(t);
            // A thin triangle across the face can have all its corners near it, too.
            let parallel = dot(own.n, plane.n).abs() > 0.5;
            if parallel && values.iter().all(|v| v.abs() <= EPS) {
                let edges = edge_planes(t, plane.n);
                cuts.extend(edges.map(|edge| (edge, b.lo, b.hi)));
                walls.push((edges, b.lo, b.hi));
            } else if values.iter().any(|&v| v >= -EPS) && values.iter().any(|&v| v <= EPS) {
                cuts.push((own, b.lo, b.hi));
            }
        }
        // Splitting by the plane of each body triangle that a piece can meet leaves pieces that are
        // entirely inside or entirely outside the body surface.
        let mut pieces: Vec<Vec<Vec3>> = vec![face.to_vec()];
        for (cut, lo, hi) in &cuts {
            pieces = pieces
                .into_iter()
                .flat_map(|p| {
                    if overlaps(&p, *lo, *hi) {
                        split(&p, cut)
                    } else {
                        vec![p]
                    }
                })
                .collect();
        }
        for piece in &pieces {
            let c = centroid(piece);
            // The box matters at the tip of a thin triangle, where the tolerance reaches far out.
            if walls.iter().any(|(edges, lo, hi)| {
                overlaps(&[c], *lo, *hi) && edges.iter().all(|e| e.value(c) >= -EPS)
            }) {
                continue;
            }
            if piece_inside(&probes, piece, near, body) {
                out.extend(fan(piece).into_iter().map(reversed));
            }
        }
    }
    out
}

/// The plane of a body triangle, normal by the right-hand rule.
fn plane_of(t: &Tri) -> Plane {
    let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
    Plane { n, d: dot(n, t[0]) }
}

/// The three planes through the edges of a triangle that lies in a plane with normal `n`. Each
/// plane is turned so that the triangle's third corner is on its positive side, so that a point
/// inside the triangle has a positive value for all three.
fn edge_planes(t: &Tri, n: Vec3) -> [Plane; 3] {
    [(0, 1, 2), (1, 2, 0), (2, 0, 1)].map(|(a, b, c)| {
        let w = normalize(cross(n, sub(t[b], t[a])));
        let mut plane = Plane {
            n: w,
            d: dot(w, t[a]),
        };
        if plane.value(t[c]) < 0.0 {
            plane.n = [-w[0], -w[1], -w[2]];
            plane.d = -plane.d;
        }
        plane
    })
}

/// The part of a convex polygon on the side that `side` picks: `side` 1 keeps the points with a
/// value of at least -EPS, `side` -1 the points with at most EPS. Points on the plane are kept by
/// both, and a crossing of the plane gives a point on it.
fn clip(poly: &[Vec3], plane: &Plane, side: f64) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let sa = side * plane.value(a);
        let sb = side * plane.value(b);
        if sa >= -EPS {
            out.push(a);
        }
        if (sa > EPS && sb < -EPS) || (sa < -EPS && sb > EPS) {
            out.push(lerp(a, b, sa / (sa - sb)));
        }
    }
    out
}

/// The two pieces of a convex polygon on either side of a plane; a polygon on one side stays whole.
fn split(poly: &[Vec3], plane: &Plane) -> Vec<Vec<Vec3>> {
    let values: Vec<f64> = poly.iter().map(|&p| plane.value(p)).collect();
    let both = values.iter().any(|&v| v > EPS) && values.iter().any(|&v| v < -EPS);
    if both {
        vec![clip(poly, plane, 1.0), clip(poly, plane, -1.0)]
    } else {
        vec![poly.to_vec()]
    }
}

/// Fan triangulation of a convex polygon, without the triangles that are only a line.
fn fan(poly: &[Vec3]) -> Vec<Tri> {
    if poly.len() < 3 {
        return Vec::new();
    }
    poly[1..]
        .windows(2)
        .map(|w| [poly[0], w[0], w[1]])
        .filter(|t| !is_line(t))
        .collect()
}

fn reversed(t: Tri) -> Tri {
    [t[0], t[2], t[1]]
}

/// The mean of the corners; inside a convex polygon.
fn centroid(poly: &[Vec3]) -> Vec3 {
    let mut sum = [0.0; 3];
    for p in poly {
        sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
    }
    let k = poly.len().max(1) as f64;
    [sum[0] / k, sum[1] / k, sum[2] / k]
}

/// A triangle with its box, so that a ray can skip the triangles whose box it misses.
#[derive(Clone, Copy)]
struct Boxed {
    tri: Tri,
    lo: Vec3,
    hi: Vec3,
}

fn boxed(tris: &[Tri]) -> Vec<Boxed> {
    tris.iter()
        .map(|t| {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for corner in t {
                for (k, &x) in corner.iter().enumerate() {
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
            Boxed { tri: *t, lo, hi }
        })
        .collect()
}

/// Whether a piece of a face, which the body does not cross, is inside the body. Two places of it
/// are judged from two known points each. When these four do not agree, because the body has an
/// edge or a thin skin right there, the winding numbers at more places decide together.
fn piece_inside(known: &[(Vec3, bool); 2], piece: &[Vec3], near: &[Boxed], body: &[Boxed]) -> bool {
    let c = centroid(piece);
    let places = || piece.iter().map(|&corner| lerp(c, corner, 0.5));
    let first = agreed(known, c, near);
    let second = places().next().and_then(|p| agreed(known, p, near));
    match (first, second) {
        (Some(a), Some(b)) if a == b => a,
        _ => {
            let sum: f64 = places().map(|p| winding(p, body)).sum();
            sum > 0.5 * piece.len() as f64
        }
    }
}

/// Whether c is inside the body, given two points of which that is known, whose segments to c
/// cross the body only at triangles of `near`. None when they do not agree: a segment can slip
/// through where two triangles meet and miss both.
fn agreed(known: &[(Vec3, bool); 2], c: Vec3, near: &[Boxed]) -> Option<bool> {
    let vote = |(p, p_in): (Vec3, bool)| {
        crossings(p, sub(c, p), near, 1.0).map(|count| p_in != (count % 2 == 1))
    };
    let first = vote(known[0])?;
    (vote(known[1])? == first).then_some(first)
}

/// True if c is inside the closed surface `body`: two rays from c that touch no edge agree on it,
/// or else the winding number decides.
fn inside(c: Vec3, body: &[Boxed]) -> bool {
    let mut votes = RAYS
        .iter()
        .filter_map(|&dir| crossings(c, dir, body, f64::INFINITY))
        .map(|count| count % 2 == 1);
    match (votes.next(), votes.next()) {
        (Some(a), Some(b)) if a == b => a,
        _ => winding(c, body) > 0.5,
    }
}

/// How often the surface goes round c: 1 inside a closed outward surface and 0 outside, and close
/// to that when the surface has cracks. It is the sum of the solid angles of all triangles, so it
/// costs more than a ray, but cannot miss one.
fn winding(c: Vec3, body: &[Boxed]) -> f64 {
    let angles = body.iter().map(|b| {
        let [p, q, r] = b.tri.map(|corner| sub(corner, c));
        let (lp, lq, lr) = (length(p), length(q), length(r));
        let across = lp * lq * lr + dot(p, q) * lr + dot(q, r) * lp + dot(r, p) * lq;
        dot(p, cross(q, r)).atan2(across)
    });
    angles.sum::<f64>() / std::f64::consts::TAU
}

/// The number of triangles that the segment p + t dir, 0 < t < t_max, crosses; None if it touches
/// an edge or a corner, or starts on a triangle. The slab test skips the triangles whose box the
/// segment misses.
fn crossings(p: Vec3, dir: Vec3, body: &[Boxed], t_max: f64) -> Option<usize> {
    let mut count = 0;
    let inv = dir.map(|d| if d == 0.0 { 0.0 } else { 1.0 / d });
    for b in body {
        let (mut t_enter, mut t_exit) = (0.0_f64, t_max);
        for k in 0..3 {
            if dir[k] == 0.0 {
                if p[k] < b.lo[k] || p[k] > b.hi[k] {
                    t_exit = f64::NEG_INFINITY;
                }
                continue;
            }
            let t1 = (b.lo[k] - p[k]) * inv[k];
            let t2 = (b.hi[k] - p[k]) * inv[k];
            t_enter = t_enter.max(t1.min(t2));
            t_exit = t_exit.min(t1.max(t2));
        }
        if t_exit < t_enter - GRAZE {
            continue;
        }
        let t = &b.tri;
        let e1 = sub(t[1], t[0]);
        let e2 = sub(t[2], t[0]);
        let h = cross(dir, e2);
        let det = dot(e1, h);
        // Parallel to the triangle (the test avoids square roots): no crossing.
        if det * det <= 1e-24 * dot(e1, e1) * dot(e2, e2) {
            continue;
        }
        let inv_det = 1.0 / det;
        let s = sub(p, t[0]);
        let u = dot(s, h) * inv_det;
        let q = cross(s, e1);
        let v = dot(dir, q) * inv_det;
        let w = 1.0 - u - v;
        let along = dot(e2, q) * inv_det;
        let inside_tri = u >= -GRAZE && v >= -GRAZE && w >= -GRAZE;
        let near_edge = u.abs() < GRAZE || v.abs() < GRAZE || w.abs() < GRAZE;
        let at_start = along.abs() <= GRAZE;
        let at_end = (along - t_max).abs() <= GRAZE;
        if inside_tri && (at_start || at_end || (near_edge && along > 0.0)) {
            return None;
        }
        if u >= 0.0 && v >= 0.0 && w >= 0.0 && along > GRAZE && along < t_max - GRAZE {
            count += 1;
        }
    }
    Some(count)
}

/// The mesh with its triangles joined (v0.5.0): corners that are the same point become one, and
/// triangles are split at the corners of others that lie on their sides. So every side of a closed
/// surface belongs to two triangles. Used for shells whose faces were cut on their own.
pub(crate) fn joined(mesh: &Mesh) -> Mesh {
    to_mesh(&boxed(&body_triangles(mesh, [0.0; 3])))
}

/// Joins the triangles of the result: corners that are the same point within WELD become one, and
/// no corner is left on the side of another triangle.
fn to_mesh(tris: &[Boxed]) -> Mesh {
    let mut welder = Welder::default();
    let mut triangles = Vec::with_capacity(tris.len());
    for b in tris {
        let t = &b.tri;
        let ids = [welder.id(t[0]), welder.id(t[1]), welder.id(t[2])];
        let distinct = ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2];
        if distinct && !is_line(&ids.map(|i| welder.points[i as usize])) {
            triangles.push(ids);
        }
    }
    let mut triangles = split_at_corners(&welder.points, triangles);
    fill_cracks(&welder.points, &mut triangles);
    Mesh {
        positions: welder.points,
        triangles,
    }
}

/// The sides that the triangles use more often in one direction than in the other, in the direction
/// that is missing, with how often; sorted. A closed surface has none.
fn loose_sides(triangles: &[[u32; 3]]) -> Vec<(u32, u32, i32)> {
    let mut balance: FxHashMap<(u32, u32), i32> = FxHashMap::default();
    for t in triangles {
        for (a, b) in edge_keys_directed(*t) {
            *balance.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
    }
    let mut loose: Vec<(u32, u32, i32)> = balance
        .into_iter()
        .filter(|(_, count)| *count != 0)
        .map(|((a, b), count)| {
            if count > 0 {
                (b, a, count)
            } else {
                (a, b, -count)
            }
        })
        .collect();
    loose.sort_unstable();
    loose
}

/// Closes the cracks that are left in a surface: rings of loose sides that are nowhere wider than
/// a micrometre. A real hole stays open.
fn fill_cracks(points: &[Vec3], triangles: &mut Vec<[u32; 3]>) {
    let mut missing = loose_sides(triangles);
    while let Some((start, mut end, count)) = missing.pop() {
        if count > 1 {
            missing.push((start, end, count - 1));
        }
        let mut ring = vec![start];
        while end != start {
            ring.push(end);
            let Some(k) = missing.iter().position(|side| side.0 == end) else {
                break;
            };
            end = missing[k].1;
            missing[k].2 -= 1;
            if missing[k].2 == 0 {
                missing.swap_remove(k);
            }
        }
        let corners = |t: &[u32; 3]| t.map(|i| points[i as usize]);
        let patch: Vec<[u32; 3]> = ring[1..]
            .windows(2)
            .map(|w| [ring[0], w[0], w[1]])
            .filter(|t| !is_line(&corners(t)))
            .collect();
        let thin = |t: &[u32; 3]| {
            let [a, b, c] = corners(t);
            let sides = [sub(b, a), sub(c, b), sub(a, c)].map(length);
            let longest = sides.into_iter().fold(0.0, f64::max);
            length(cross(sub(b, a), sub(c, a))) <= SNAP * longest
        };
        if end == start && patch.iter().all(thin) {
            triangles.extend(patch);
        }
    }
}

/// Splits triangles at the corners of others that lie on their sides. The cut leaves such corners
/// where a small piece meets a large one. Only the sides that no other triangle shares yet are
/// looked at.
fn split_at_corners(points: &[Vec3], triangles: Vec<[u32; 3]>) -> Vec<[u32; 3]> {
    let loose: Vec<(u32, u32)> = loose_sides(&triangles)
        .into_iter()
        .map(|(a, b, _)| (a.min(b), a.max(b)))
        .collect();
    if loose.is_empty() {
        return triangles;
    }
    // The corners of the loose sides, in the order of each coordinate, so that a side looks only
    // at those that it can reach along the axis with the fewest.
    let mut ends: Vec<u32> = loose.iter().flat_map(|&(a, b)| [a, b]).collect();
    ends.sort_unstable();
    ends.dedup();
    let at = |i: u32| points[i as usize];
    let along: [Vec<(f64, u32)>; 3] = std::array::from_fn(|k| {
        let mut list: Vec<(f64, u32)> = ends.iter().map(|&i| (at(i)[k], i)).collect();
        list.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
        list
    });
    // The corners on each side, from its lower index to its higher one.
    let mut on: FxHashMap<(u32, u32), Vec<u32>> = FxHashMap::default();
    for (a, b) in loose {
        let (p, way) = (at(a), sub(at(b), at(a)));
        let len = length(way);
        let reach = |k: usize| -> &[(f64, u32)] {
            let (lo, hi) = (p[k].min(p[k] + way[k]), p[k].max(p[k] + way[k]));
            let first = along[k].partition_point(|e| e.0 < lo - ON_SIDE);
            let last = along[k].partition_point(|e| e.0 <= hi + ON_SIDE);
            &along[k][first..last]
        };
        let near = (0..3).map(reach).min_by_key(|list| list.len());
        let mut found: Vec<(f64, u32)> = near
            .into_iter()
            .flatten()
            .filter_map(|&(_, i)| {
                let to = sub(at(i), p);
                let far = dot(to, way) / len;
                let off = sub(to, [0, 1, 2].map(|k| way[k] / len * far));
                let inside = far > WELD && far < len - WELD && length(off) <= ON_SIDE;
                (inside && i != a && i != b).then_some((far, i))
            })
            .collect();
        if !found.is_empty() {
            found.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
            on.insert((a, b), found.into_iter().map(|(_, i)| i).collect());
        }
    }
    // The corners on the side from a to b, in that direction.
    let on_side = |a: u32, b: u32| {
        let mut list = on.get(&(a.min(b), a.max(b))).cloned().unwrap_or_default();
        if a > b {
            list.reverse();
        }
        list
    };
    let mut out = Vec::with_capacity(triangles.len() + on.len());
    for t in triangles {
        // The pieces of this triangle with the corners that lie on their sides. Every split takes
        // one of these corners away, so this ends.
        let mut todo = vec![(t, [0, 1, 2].map(|k| on_side(t[k], t[(k + 1) % 3])))];
        while let Some((t, mut lists)) = todo.pop() {
            let Some(k) = (0..3).find(|&k| !lists[k].is_empty()) else {
                out.push(t);
                continue;
            };
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let mut first = std::mem::take(&mut lists[k]);
            let second = first.split_off(first.len() / 2);
            let Some((&i, second)) = second.split_first() else {
                continue;
            };
            let sound = |t: [u32; 3]| i != c && !is_line(&t.map(at));
            if sound([a, i, c]) && sound([i, b, c]) {
                let (next, last) = (&lists[(k + 1) % 3], &lists[(k + 2) % 3]);
                todo.push(([i, b, c], [second.to_vec(), next.clone(), Vec::new()]));
                todo.push(([a, i, c], [first, Vec::new(), last.clone()]));
            } else {
                // The corner is as good as the third one: the others may still split the side.
                first.extend_from_slice(second);
                lists[k] = first;
                todo.push((t, lists));
            }
        }
    }
    out
}

/// Finds the index of a point, adding it when no point within WELD is known. Points are kept in
/// buckets of side WELD, so a lookup looks at the 27 buckets around the point.
#[derive(Default)]
struct Welder {
    points: Vec<Vec3>,
    /// Index of each point by its exact bits: most corners repeat exactly, and this answers them fast.
    exact: FxHashMap<[u64; 3], u32>,
    buckets: FxHashMap<[i64; 3], Vec<u32>>,
}

impl Welder {
    /// The index of p. p must be finite.
    fn id(&mut self, p: Vec3) -> u32 {
        let bits = p.map(f64::to_bits);
        if let Some(&i) = self.exact.get(&bits) {
            return i;
        }
        let bucket = p.map(|x| (x / BUCKET).floor() as i64);
        if let Some(i) = self.find(p, bucket) {
            return i;
        }
        let i = self.points.len() as u32;
        self.points.push(p);
        self.exact.insert(bits, i);
        self.buckets.entry(bucket).or_default().push(i);
        i
    }

    /// The points within WELD of p. A point near the edge of its bucket may lie in the next
    /// bucket over, so the buckets looked at are those that p is close to, along each axis.
    fn find(&self, p: Vec3, bucket: [i64; 3]) -> Option<u32> {
        let offsets = [0, 1, 2].map(|k| near_offsets_axis(p[k], bucket[k]));
        for dx in offsets[0].iter().flatten().copied() {
            for dy in offsets[1].iter().flatten().copied() {
                for dz in offsets[2].iter().flatten().copied() {
                    let key = [
                        bucket[0].saturating_add(dx),
                        bucket[1].saturating_add(dy),
                        bucket[2].saturating_add(dz),
                    ];
                    for &i in self.buckets.get(&key).into_iter().flatten() {
                        let Some(&q) = self.points.get(i as usize) else {
                            continue;
                        };
                        if dot(sub(q, p), sub(q, p)) <= WELD * WELD {
                            return Some(i);
                        }
                    }
                }
            }
        }
        None
    }
}

/// The bucket offsets along one axis that can hold a point within WELD of the coordinate x (which
/// lies in bucket `bucket`): always 0, and -1 or +1 when x is within WELD of that bucket's edge.
fn near_offsets_axis(x: f64, bucket: i64) -> [Option<i64>; 3] {
    let low = bucket as f64 * BUCKET;
    let high = low + BUCKET;
    [
        Some(0),
        (x - low < WELD).then_some(-1),
        (high - x < WELD).then_some(1),
    ]
}
