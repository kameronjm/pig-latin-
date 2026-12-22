//! The outer surface of an element that consists of several parts (v0.5.0).
//!
//! The meshes of its parts are all there is, and where two parts touch or overlap, some of their
//! surface lies inside of the element. How far it is from a place inside to the outer surface is the
//! distance to a triangle that is free there, or to one of the lines where the free part of a
//! triangle ends: there the surface of another part meets it. These lines are the rims.

use crate::bvh::Bvh;
use crate::depth::PROBE;
use crate::prep::{overlaps_eps, point_in, Prep};
use crate::prim::{closest_seg_seg, point_tri, seg_tri, EPS};
use plumb_math::{cross, dot, length, lerp, normalize, sub, Aabb, Vec3};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Lines shorter than this (m) are not looked at.
const SHORT: f64 = 1e-7;

/// A line from one point to another.
type Line = [Vec3; 2];

/// A solid as its depth is measured: distances are to the outer surface of all its parts together.
pub(crate) struct Whole<'a, 'm> {
    pub(crate) solid: &'a Prep<'m>,
    /// Whether it consists of several parts.
    several: bool,
    /// Where the rims are looked for.
    zone: Aabb,
    /// The rims on those triangles that they were asked for.
    rims: RefCell<BTreeMap<u32, Rc<[Line]>>>,
}

impl<'a, 'm> Whole<'a, 'm> {
    /// The solid, seen from places from which the distances that matter do not leave the box `zone`.
    pub(crate) fn near(solid: &'a Prep<'m>, zone: Aabb) -> Whole<'a, 'm> {
        Whole {
            solid,
            several: solid.ix.several_parts(solid.mesh),
            zone,
            rims: RefCell::default(),
        }
    }

    /// Whether a place on a triangle `v` of the solid, whose normal is `n`, is on the outer surface.
    pub(crate) fn is_free(&self, at: Vec3, v: &[Vec3; 3], n: Vec3) -> bool {
        !self.several || is_free(at, v, n, self.solid)
    }

    /// The lines where the free part of the triangle `t` ends, or no lines if the solid is one part.
    fn rims_on(&self, t: u32) -> Rc<[Line]> {
        if !self.several {
            return Rc::new([]);
        }
        if let Some(known) = self.rims.borrow().get(&t) {
            return known.clone();
        }
        let found: Rc<[Line]> = rims_on(self.solid, t, &self.zone).into();
        self.rims.borrow_mut().insert(t, found.clone());
        found
    }

    /// The distance from a point inside to the outer surface. One that is not more than `enough`
    /// need not be the least, and one that leaves the zone can be too large.
    pub(crate) fn to_surface(&self, q: Vec3, enough: f64) -> f64 {
        nearest(q, self.solid, enough, |t, v, n, at, far| {
            if self.is_free(at, v, n) {
                return Some(far);
            }
            let rims = self.rims_on(t);
            let away = rims.iter().map(|&[a, b]| closest_seg_seg(q, q, a, b).2);
            away.min_by(f64::total_cmp)
        })
    }

    /// The same, but only to what lies on that side of the point to which the unit vector `way` leads.
    pub(crate) fn to_surface_ahead(&self, q: Vec3, way: Vec3, enough: f64) -> f64 {
        // The part of a line that is ahead of the point.
        let ahead = |[a, b]: Line| {
            let [x, y] = [a, b].map(|p| dot(sub(p, q), way));
            let between = || lerp(a, b, x / (x - y));
            match (x >= 0.0, y >= 0.0) {
                (true, true) => Some([a, b]),
                (true, false) => Some([a, between()]),
                (false, true) => Some([between(), b]),
                (false, false) => None,
            }
        };
        nearest(q, self.solid, enough, |t, v, n, _, _| {
            let sides = (0..3).filter_map(|k| ahead([v[k], v[(k + 1) % 3]]));
            let part: Vec<Vec3> = sides.flatten().collect();
            let pieces = (2..part.len()).map(|k| [part[0], part[k - 1], part[k]]);
            let places = pieces.map(|piece| point_tri(q, &piece, n));
            let (at, far) = places.min_by(|x, y| x.1.total_cmp(&y.1))?;
            if self.is_free(at, v, n) {
                return Some(far);
            }
            let rims = self.rims_on(t);
            let lines = rims.iter().filter_map(|&line| ahead(line));
            let away = lines.map(|[a, b]| closest_seg_seg(q, q, a, b).2);
            away.min_by(f64::total_cmp)
        })
    }
}

/// The distance from a point to the surface of a solid, or to those places on the surface of its
/// parts that are free. One that is not more than `enough` need not be the least.
pub(crate) fn to_surface(q: Vec3, solid: &Prep<'_>, enough: f64) -> f64 {
    let several = solid.ix.several_parts(solid.mesh);
    nearest(q, solid, enough, |_, v, n, at, far| {
        (!several || is_free(at, v, n, solid)).then_some(far)
    })
}

/// Whether there is no part of the solid on one of the two sides of a place on its triangle `v`.
fn is_free(at: Vec3, v: &[Vec3; 3], n: Vec3, solid: &Prep<'_>) -> bool {
    // On a side of the triangle another part may begin, so a place a little inside of it is
    // looked at.
    let middle = [0, 1, 2].map(|k| (v[0][k] + v[1][k] + v[2][k]) / 3.0);
    let share = PROBE / length(sub(middle, at)).max(PROBE);
    let at = lerp(at, middle, share);
    let beside = |sign: f64| [0, 1, 2].map(|k| at[k] + sign * PROBE * n[k]);
    !(point_in(beside(1.0), solid) && point_in(beside(-1.0), solid))
}

/// The least distance from a point to a solid. For each triangle that is nearer than what was found
/// before, `far` is given its number, its corners, its normal, its place nearest to the point and
/// how far that is, and says how far it is to what counts of it. A distance that is not more than
/// `enough` need not be the least.
fn nearest(
    q: Vec3,
    solid: &Prep<'_>,
    enough: f64,
    far: impl Fn(u32, &[Vec3; 3], Vec3, Vec3, f64) -> Option<f64>,
) -> f64 {
    let away =
        |b: &Aabb| length([0, 1, 2].map(|k| (b.min[k] - q[k]).max(q[k] - b.max[k]).max(0.0)));
    let tree: &Bvh = &solid.ix.bvh;
    let mut best = f64::INFINITY;
    let mut todo = vec![(away(&tree.nodes[0].bounds), 0)];
    while let Some((least, n)) = todo.pop() {
        if best <= enough {
            break;
        }
        if least >= best {
            continue;
        }
        let node = &tree.nodes[n];
        if node.is_leaf() {
            for &t in tree.leaf(node) {
                let v = solid.corners(t);
                let Some(n) = normal(&v) else {
                    continue;
                };
                let (at, to) = point_tri(q, &v, n);
                if to < best {
                    best = far(t, &v, n, at, to).map_or(best, |x| x.min(best));
                }
            }
            continue;
        }
        let mut next = [n + 1, node.right as usize].map(|k| (away(&tree.nodes[k].bounds), k));
        // The nearer one is looked at first.
        next.sort_by(|x, y| y.0.total_cmp(&x.0));
        todo.extend(next);
    }
    best
}

/// The unit normal of a triangle, unless its height over its longest side is at most `EPS`: then it is
/// a segment, and what rounding leaves of its normal leads anywhere.
pub(crate) fn normal(v: &[Vec3; 3]) -> Option<Vec3> {
    let [a, b, c] = [(0, 1), (0, 2), (1, 2)].map(|(i, k)| sub(v[k], v[i]));
    let n = cross(a, b);
    let longest = dot(a, a).max(dot(b, b)).max(dot(c, c));
    (dot(n, n) > EPS * EPS * longest).then(|| normalize(n))
}

/// The triangles of a mesh whose boxes reach the box, in the order of the hierarchy.
pub(crate) fn triangles_in(p: &Prep<'_>, zone: &Aabb) -> Vec<u32> {
    let mut out = Vec::new();
    let mut nodes = vec![0];
    while let Some(n) = nodes.pop() {
        let node = &p.ix.bvh.nodes[n];
        if !overlaps_eps(&node.bounds, zone) {
            continue;
        }
        if !node.is_leaf() {
            nodes.extend([node.right as usize, n + 1]);
            continue;
        }
        let near = |t: &u32| overlaps_eps(&Aabb::from_points(&p.corners(*t)), zone);
        out.extend(p.ix.bvh.leaf(node).iter().copied().filter(near));
    }
    out
}

/// Whether a point is nearer than `room` to a triangle of a solid, be it one inside of it, where parts
/// of it meet.
pub(crate) fn is_at_triangle(q: Vec3, solid: &Prep<'_>, room: f64) -> bool {
    let zone = Aabb { min: q, max: q }.inflate(room);
    triangles_in(solid, &zone).into_iter().any(|t| {
        let v = solid.corners(t);
        normal(&v).is_some_and(|n| point_tri(q, &v, n).1 < room)
    })
}

/// The triangles of a mesh whose boxes the segment from `p` to `q` comes as near as `room`.
pub(crate) fn triangles_at(solid: &Prep<'_>, p: Vec3, q: Vec3, room: f64) -> Vec<u32> {
    let way = sub(q, p);
    let mut out = Vec::new();
    let mut nodes = vec![0];
    while let Some(n) = nodes.pop() {
        let node = &solid.ix.bvh.nodes[n];
        if enters(p, way, &node.bounds, room).is_none() {
            continue;
        }
        if !node.is_leaf() {
            nodes.extend([node.right as usize, n + 1]);
            continue;
        }
        let near = |t: &u32| {
            let bounds = Aabb::from_points(&solid.corners(*t));
            enters(p, way, &bounds, room).is_some()
        };
        out.extend(solid.ix.bvh.leaf(node).iter().copied().filter(near));
    }
    out
}

/// Where the segment that leads from `p` along `way` comes as near to a box as `room`, as a share of
/// its length, if it does.
fn enters(p: Vec3, way: Vec3, b: &Aabb, room: f64) -> Option<f64> {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for k in 0..3 {
        let (min, max) = (b.min[k] - room - p[k], b.max[k] + room - p[k]);
        if way[k] == 0.0 {
            if min > 0.0 || max < 0.0 {
                return None;
            }
        } else {
            let (s, t) = (min / way[k], max / way[k]);
            lo = lo.max(s.min(t));
            hi = hi.min(s.max(t));
        }
    }
    (lo <= hi).then_some(lo)
}

/// The lines in which others of the solid meet its triangle `t` in the zone, as far as they lie on
/// the outer surface. Triangles that share a side with it, or lie in its plane, add nothing: where
/// its free part ends, another part goes through it, or begins there with a face that leads away.
fn rims_on(solid: &Prep<'_>, t: u32, zone: &Aabb) -> Vec<Line> {
    let v = solid.corners(t);
    let mut out = Vec::new();
    let Some(n) = normal(&v) else {
        return out;
    };
    let near = Aabb::from_points(&v).inflate(EPS).intersection(zone);
    if near.is_empty() {
        return out;
    }
    for u in triangles_in(solid, &near) {
        let w = solid.corners(u);
        let Some(m) = normal(&w).filter(|_| u != t) else {
            continue;
        };
        if let Some(line) = common_line(&v, n, &w, m) {
            free_pieces(solid, line, n, m, &mut out);
        }
    }
    out
}

/// The line that two triangles in different planes have in common, unless it is a side of both.
fn common_line(t: &[Vec3; 3], n: Vec3, u: &[Vec3; 3], m: Vec3) -> Option<Line> {
    let along = cross(n, m);
    if length(along) < 1e-9 {
        return None;
    }
    let near = |p: Vec3, q: Vec3| (0..3).all(|k| (p[k] - q[k]).abs() <= SHORT);
    if t.iter().filter(|p| u.iter().any(|q| near(**p, *q))).count() > 1 {
        return None;
    }
    // Where the sides of the one meet the other one are the ends.
    let sides = |v: &[Vec3; 3]| [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])];
    let mut ends: Option<[(f64, Vec3); 2]> = None;
    let on_u = sides(t)
        .into_iter()
        .filter_map(|(p, q)| seg_tri(p, q, u, m));
    let on_t = sides(u)
        .into_iter()
        .filter_map(|(p, q)| seg_tri(p, q, t, n));
    for at in on_u.chain(on_t) {
        let here = (dot(at, along), at);
        let [low, high] = ends.unwrap_or([here, here]);
        ends = Some([
            if here.0 < low.0 { here } else { low },
            if here.0 > high.0 { here } else { high },
        ]);
    }
    let [low, high] = ends?;
    (length(sub(high.1, low.1)) > SHORT).then_some([low.1, high.1])
}

/// Adds the pieces of a line where two triangles with the normals `n` and `m` meet that are not
/// inside of the solid all around.
fn free_pieces(solid: &Prep<'_>, [from, to]: Line, n: Vec3, m: Vec3, out: &mut Vec<Line>) {
    let whole = length(sub(to, from));
    let mut at = vec![0.0];
    at.extend(crossings(from, to, solid, false).iter().map(|x| x.0));
    at.push(1.0);
    for w in at.windows(2) {
        if (w[1] - w[0]) * whole <= SHORT {
            continue;
        }
        let middle = lerp(from, to, 0.5 * (w[0] + w[1]));
        let ways = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
        let free = ways.iter().any(|&(s, t)| {
            // As far away from the one plane as from the other. A gap between planes that are almost
            // parallel is no gap here.
            let off = 1.0 + s * t * dot(n, m);
            let way = |k: usize| PROBE / off * (s * n[k] + t * m[k]);
            off > 1e-3 && !point_in([0, 1, 2].map(|k| middle[k] + way(k)), solid)
        });
        if free {
            out.push([lerp(from, to, w[0]), lerp(from, to, w[1])]);
        }
    }
}

/// Where the segment from `p` to `q` meets the surface, as shares of its length, sorted, and which
/// triangle is there. When only the `first` place is asked for, others may be missing.
pub(crate) fn crossings(p: Vec3, q: Vec3, solid: &Prep<'_>, first: bool) -> Vec<(f64, u32)> {
    let way = sub(q, p);
    let whole = dot(way, way);
    let mut out = Vec::new();
    if whole <= 0.0 {
        return out;
    }
    let enters = |b: &Aabb| enters(p, way, b, EPS);
    let nodes = &solid.ix.bvh.nodes;
    let mut end = 1.0;
    let mut todo: Vec<(f64, usize)> = enters(&nodes[0].bounds)
        .map(|s| (s, 0))
        .into_iter()
        .collect();
    while let Some((from, n)) = todo.pop() {
        if from > end {
            continue;
        }
        let node = &nodes[n];
        if !node.is_leaf() {
            let next = [n + 1, node.right as usize];
            let mut next = next.map(|k| enters(&nodes[k].bounds).map_or((2.0, k), |s| (s, k)));
            // The one that comes first is looked at first.
            next.sort_by(|x, y| y.0.total_cmp(&x.0));
            todo.extend(next.into_iter().filter(|x| x.0 <= end));
            continue;
        }
        for &t in solid.ix.bvh.leaf(node) {
            let v = solid.corners(t);
            if let Some(x) = normal(&v).and_then(|n| seg_tri(p, q, &v, n)) {
                let share = dot(sub(x, p), way) / whole;
                out.push((share, t));
                if first {
                    end = share.min(end);
                }
            }
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prep::{finite_aabb, Index};
    use plumb_math::Mesh;

    const N: i64 = 4;

    /// Some cells of a grid of 4 by 4 by 4, with the places of its planes along each axis.
    struct Cells {
        planes: [[f64; 5]; 3],
        full: [bool; 64],
    }

    impl Cells {
        fn random(next: &mut impl FnMut(u64) -> u64) -> Cells {
            let mut planes = [[0.0; 5]; 3];
            for k in 0..12 {
                let width = [0.01, 0.05, 0.3][next(3) as usize] * (1.0 + 0.001 * next(1000) as f64);
                planes[k / 4][k % 4 + 1] = planes[k / 4][k % 4] + width;
            }
            let full = std::array::from_fn(|_| next(10) < 7);
            Cells { planes, full }
        }

        fn is_full(&self, c: [i64; 3]) -> bool {
            let inside = c.iter().all(|&x| (0..N).contains(&x));
            inside && self.full[((c[0] * N + c[1]) * N + c[2]) as usize]
        }

        /// The box from one cell to another.
        fn block(&self, from: [i64; 3], to: [i64; 3]) -> Aabb {
            Aabb {
                min: [0, 1, 2].map(|k| self.planes[k][from[k] as usize]),
                max: [0, 1, 2].map(|k| self.planes[k][to[k] as usize + 1]),
            }
        }

        fn each(&self) -> impl Iterator<Item = [i64; 3]> + '_ {
            let all = (0..N * N * N).map(|i| [i / N / N, i / N % N, i % N]);
            all.filter(|&c| self.is_full(c))
        }

        /// A box for each full cell, grown over full ones beside it. So they touch and overlap.
        fn parts(&self, next: &mut impl FnMut(u64) -> u64) -> Mesh {
            let mut out = Mesh::new();
            for c in self.each() {
                let (mut from, mut to) = (c, c);
                for _ in 0..next(4) {
                    let (k, up) = (next(3) as usize, next(2) == 1);
                    let (mut low, mut high) = (from, to);
                    if up {
                        high[k] += 1;
                    } else {
                        low[k] -= 1;
                    }
                    let mut all = true;
                    for x in low[0]..=high[0] {
                        for y in low[1]..=high[1] {
                            all &= (low[2]..=high[2]).all(|z| self.is_full([x, y, z]));
                        }
                    }
                    if all {
                        (from, to) = (low, high);
                    }
                }
                let part = Mesh::box_mesh(&self.block(from, to));
                let first = out.positions.len() as u32;
                out.positions.extend(part.positions);
                let moved = part.triangles.iter().map(|t| t.map(|i| i + first));
                out.triangles.extend(moved);
            }
            out
        }

        /// The distance to the nearest face between a full cell and one that is not. With an axis and a
        /// sign, only what lies on that side of the point counts.
        fn to_faces(&self, q: Vec3, ahead: Option<(usize, f64)>) -> f64 {
            let mut best = f64::INFINITY;
            for c in self.each() {
                for (k, step) in [(0, -1), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
                    let mut beside = c;
                    beside[k] += step;
                    if self.is_full(beside) {
                        continue;
                    }
                    let mut face = self.block(c, c);
                    if step < 0 {
                        face.max[k] = face.min[k];
                    } else {
                        face.min[k] = face.max[k];
                    }
                    match ahead {
                        Some((i, sign)) if sign > 0.0 => face.min[i] = face.min[i].max(q[i]),
                        Some((i, _)) => face.max[i] = face.max[i].min(q[i]),
                        None => {}
                    }
                    if face.is_empty() {
                        continue;
                    }
                    let to = [0, 1, 2].map(|i| q[i] - q[i].clamp(face.min[i], face.max[i]));
                    best = best.min(length(to));
                }
            }
            best
        }
    }

    #[test]
    fn distances_are_to_the_outer_surface_of_all_the_parts() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) % n
        };
        let (mut places, mut farther) = (0, 0);
        for _ in 0..24 {
            let cells = Cells::random(&mut next);
            let mesh = cells.parts(&mut next);
            let index = Index::build(&mesh).unwrap();
            let aabb = finite_aabb(&mesh);
            let solid = Prep {
                mesh: &mesh,
                aabb,
                ix: &index,
            };
            let whole = Whole::near(&solid, aabb);
            for c in cells.each() {
                let cell = cells.block(c, c);
                let share = [0, 1, 2].map(|_| 0.001 + 0.001 * next(998) as f64);
                let q = [0, 1, 2].map(|k| cell.min[k] + share[k] * (cell.max[k] - cell.min[k]));
                let (found, right) = (whole.to_surface(q, 0.0), cells.to_faces(q, None));
                // A place on a face that is less than `PROBE` behind a rim counts as free, too.
                let slack = 1e-9 + PROBE * PROBE / right;
                assert!((found - right).abs() < slack, "{found} instead of {right}");
                let (axis, sign) = (next(3) as usize, [-1.0, 1.0][next(2) as usize]);
                let mut way = [0.0; 3];
                way[axis] = sign;
                let found = whole.to_surface_ahead(q, way, 0.0);
                let ahead = cells.to_faces(q, Some((axis, sign)));
                let slack = 1e-9 + PROBE * PROBE / right;
                assert!((found - ahead).abs() < slack, "{found} instead of {ahead}");
                farther += usize::from(ahead > right + 1e-3);
                places += 1;
            }
        }
        assert!(places > 800 && farther > 100, "{places} {farther}");
    }
}
