//! How deep a hard clash is (v0.5.0): the narrowest width of the common part of two meshes, or how
//! deep one lies in the other when the common part is only a skin (see [`crate::skin`]).
//!
//! The common part of two closed solids is cut off by where their surfaces meet, so its corners are
//! the ends of the segments in which triangles of the two meshes meet, points in which they meet,
//! and the vertices of each mesh inside the other. Where the solids only touch, and share no space
//! beside such a place, it is no corner. Its width along a direction is how far the corners spread
//! along it.
//! Every search goes through the hierarchies of [`crate::prep`], never through all pairs.

use crate::bvh::{Node, LEAF_SIZE};
use crate::prep::{overlaps_eps, point_in, used_vertices, Prep};
use crate::prim::{closest_seg_seg, point_tri, seg_tri, tri_finite, EPS};
use crate::rims::{is_at_triangle, to_surface, triangles_at, triangles_in};
use crate::skin::skin_depth;
use plumb_math::{add, cross, dot, length, normalize, sub, Aabb, Mesh, Vec3};
use std::collections::BTreeMap;

/// Most normal directions taken from triangles; x, y and z are always taken as well.
const MAX_NORMALS: usize = 64;

/// The directions between two edges of the common part are looked at when it has no more faces with
/// different normals than this: their number grows with the fourth power, and a round part is
/// measured well enough by its many normals.
const MAX_EDGE_NORMALS: usize = 8;
/// Most places that are looked at to find out which faces belong to the common part.
const MAX_LOOKS: usize = 4096;

/// How far (m) behind a place where two surfaces meet it is looked whether the solids share space
/// there. Solids that reach into each other by less only touch.
pub(crate) const PROBE: f64 = 2e-5;
/// Most places of one kind that are looked at to find out whether two solids share space.
const MAX_PLACES: usize = 16_384;

/// What is not farther away (m) than this is in the same place.
const SAME: f64 = 1e-6;
/// Common space this far (m) from a place is beside it. A place with room around it can be much
/// farther away where the solids share a sharp tip or edge.
const BESIDE: f64 = 12.5 * PROBE;
/// Most planes of each solid that are looked at where faces meet in a point.
const MAX_AT_CORNER: usize = 8;
/// A face that passes a place at less than this counts there, too: a tip or an edge that sticks out
/// of the other solid by a few micrometres is cut off so narrowly that there is no room right
/// behind the cut.
const CLOSE: f64 = 5.0 * PROBE;

/// Two unit directions closer than this (per coordinate) count as the same direction. A direction
/// and its opposite are the same direction here, since the width does not depend on the sign.
const SAME_DIR: f64 = 1e-6;
/// Faces whose normals differ by less than this are counted as one: a file with coordinates to six
/// decimals turns the triangles of a small face by that much against each other.
const NEAR_DIR: f64 = 1e-3;

/// Overlap of two prepared meshes that already meet: the smaller of `box_overlap` (the smallest
/// side of the common box) and the narrowest width of the common part. When either mesh is not
/// closed (`closed` is false), "inside" means little, so the answer stays at `box_overlap`.
/// Surfaces that only touch give 0.
pub(crate) fn overlap(a: &Prep<'_>, b: &Prep<'_>, box_overlap: f64, closed: bool) -> f64 {
    if !closed {
        return box_overlap;
    }
    let common = a.aabb.intersection(&b.aabb);
    let mut hits = Hits::default();
    walk(a, b, &common, &mut hits);
    let of_a = add_inside([a, b], 0, &common, &mut hits);
    let of_b = add_inside([a, b], 1, &common, &mut hits);
    for ids in [&mut hits.in_a, &mut hits.in_b] {
        ids.sort_unstable();
        ids.dedup();
    }
    let both = Both::of(a, b);
    if !share_space([a, b], &both, &hits, [&of_a, &of_b]) {
        // The surfaces only touch, be it all around, as a door in a hole of its size.
        return 0.0;
    }
    // The faces of the common part: the triangles that meet one of the other mesh, and those with a
    // corner inside of it (all of them when one solid lies inside the other).
    let mut normals = Vec::new();
    push_normals(a.mesh, &hits.in_a, &mut normals);
    push_normals(b.mesh, &hits.in_b, &mut normals);
    let mut dirs = directions(normals);
    // The narrowest way through a solid with flat faces is across one of them, or across two of its
    // edges, which run where two faces meet.
    let faces = if dirs.len() <= MAX_EDGE_NORMALS {
        dirs.clone()
    } else {
        few_faces([a, b], &both, &hits)
    };
    dirs.extend(crossings(&crossings(&faces)));
    dirs.splice(..0, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let mut points: Vec<Vec3> = hits.points.clone();
    points.extend(of_a.iter().chain(&of_b));
    sort_points(&mut points);
    // Widths are measured from the first corner, so that the subtraction keeps its digits far
    // from the origin.
    let origin = points[0];
    let corners = Corners::new([a, b], both, &hits, [&of_a, &of_b], origin);
    let width = corners.width(&dirs, box_overlap);
    let rel: Vec<Vec3> = points.iter().map(|&p| sub(p, origin)).collect();
    let width = width.unwrap_or_else(|| {
        // The solids share space only where that is hard to see.
        let widths = dirs.iter().map(|&d| spread(&rel, d));
        let known = widths.filter(|w| w.is_finite());
        known.fold(box_overlap, f64::min)
    });
    let to_middle = middle(&rel);
    let centre = [0, 1, 2].map(|k| origin[k] + to_middle[k]);
    skin_depth(a, b, centre, &hits.met, &[of_a, of_b], width).unwrap_or(width)
}

/// Two solids, the one with fewer triangles first: most points that are looked at are outside of
/// that one, which takes less time to tell.
struct Both<'a, 'm> {
    few: &'a Prep<'m>,
    many: &'a Prep<'m>,
}

impl<'a, 'm> Both<'a, 'm> {
    fn of(a: &'a Prep<'m>, b: &'a Prep<'m>) -> Both<'a, 'm> {
        let (few, many) = if a.mesh.triangles.len() <= b.mesh.triangles.len() {
            (a, b)
        } else {
            (b, a)
        };
        Both { few, many }
    }

    /// Whether a ball as large as `PROBE` around the point lies in both solids.
    fn hold(&self, q: Vec3) -> bool {
        let in_box = |p: &Prep<'_>| (0..3).all(|k| q[k] >= p.aabb.min[k] && q[k] <= p.aabb.max[k]);
        let clear = |p: &Prep<'_>| to_surface(q, p, 0.4 * PROBE) >= 0.5 * PROBE;
        in_box(self.few)
            && in_box(self.many)
            && point_in(q, self.few)
            && point_in(q, self.many)
            && clear(self.few)
            && clear(self.many)
    }

    /// Whether the solids share space in one of the four corners between two planes that meet at a
    /// place, or on one of the two sides of a plane that is given twice.
    fn beside(&self, place: Vec3, n: Vec3, m: Vec3) -> bool {
        let (n, m) = ((n, 0.0), (m, 0.0));
        let mut ways = ways_off_two(&n, &m).chain(ways_off_one(&n));
        ways.any(|way| self.hold(add(place, way)))
    }

    /// Whether the solids share space on the whole way from a place to a point with room around it:
    /// at one half of it, one quarter and so on, down to what is beside the place.
    fn shares_way(&self, place: Vec3, way: Vec3) -> bool {
        let far = length(way);
        let halves = std::iter::successors(Some(0.5), |share| Some(0.5 * share));
        let mut shares = halves.take_while(|share| *share >= 0.125 || share * far > 0.5 * BESIDE);
        self.hold(add(place, way))
            && shares.all(|share| {
                let q = add(place, way.map(|x| share * x));
                point_in(q, self.few) && point_in(q, self.many)
            })
    }
}

/// Whether two solids whose surfaces meet have space in common, or only touch. They have when a
/// corner of one is far enough inside the other. Next to a place where two faces meet there are
/// four corners between their planes, and next to a common part of two faces in one plane its two
/// sides: one of them lies inside both solids when they share space. Which one does not depend on
/// the way that the faces are turned, but it is most often the one behind both. Two finely meshed
/// solids can touch in very many places and share space in only a few, so those where that is
/// likely are looked at first, however many others there are. A pointed solid that is inside the
/// other one and touches it with its corners has space only farther away from them, so the middles
/// of the faces come last.
fn share_space(
    solids: [&Prep<'_>; 2],
    both: &Both<'_, '_>,
    hits: &Hits,
    inside: [&[Vec3]; 2],
) -> bool {
    fn some<T>(all: &[T]) -> impl Iterator<Item = &T> {
        all.iter().step_by(all.len().div_ceil(MAX_PLACES).max(1))
    }
    let beside = |&(place, n, m): &Place| both.beside(place, n, m);
    let deep = |k: usize| some(inside[k]).any(|&q| !is_at_triangle(q, solids[1 - k], PROBE));
    let behind = |k: usize, ids: &[u32]| {
        some(ids).any(|&t| {
            let v = solids[k].corners(t);
            unit_normal(&v).is_some_and(|(n, _)| both.beside(middle(&v), n, n))
        })
    };
    some(&hits.through).any(beside)
        || deep(0)
        || deep(1)
        || some(&hits.places).any(beside)
        || behind(0, &hits.in_a)
        || behind(1, &hits.in_b)
}

/// The corners of the common part. Where the solids only touch, they share no space, and what would
/// be a corner there is none: a column that goes through a wall and stands against another face of
/// it is not wider in the wall for that. To find out takes time, so it is done only for those on
/// which the width depends.
struct Corners<'a, 'm> {
    solids: [&'a Prep<'m>; 2],
    both: Both<'a, 'm>,
    /// Where the places are measured from.
    origin: Vec3,
    /// Those that have common space beside them.
    sure: Vec<Vec3>,
    /// Those that were not looked at yet.
    open: Vec<Open>,
}

/// Places that are corners of the common part if there is common space beside them.
#[derive(Clone, Copy)]
enum Open {
    /// The ends of a line in which two triangles meet.
    Line([Vec3; 2]),
    /// A point in which two triangles meet, or a corner of one solid that is inside the other.
    Point([Vec3; 1]),
}

impl Open {
    fn places(&self) -> &[Vec3] {
        match self {
            Open::Line(ends) => ends,
            Open::Point(place) => place,
        }
    }
}

impl<'a, 'm> Corners<'a, 'm> {
    /// Those of the pairs of triangles that meet, and those of each solid inside the other.
    fn new(
        solids: [&'a Prep<'m>; 2],
        both: Both<'a, 'm>,
        hits: &Hits,
        inside: [&[Vec3]; 2],
        origin: Vec3,
    ) -> Corners<'a, 'm> {
        let (mut sure, mut open, mut points) = (Vec::new(), Vec::new(), Vec::new());
        let mut start = 0;
        for &(end, how) in &hits.ends {
            let places = &hits.points[start..end];
            start = end;
            // Where the common part has a corner, a face of the one solid meets one of the other that
            // is not in the same plane.
            if how == Meet::Flat {
                continue;
            }
            let from = places[0];
            match other_end(places) {
                Some(to) if how == Meet::Through => sure.extend([from, to]),
                Some(to) => open.push(Open::Line([from, to])),
                None => points.push(from),
            }
        }
        points.extend(inside[0].iter().chain(inside[1]));
        sort_points(&mut sure);
        sort_points(&mut points);
        open.extend(points.into_iter().map(|q| Open::Point([q])));
        Corners {
            solids,
            both,
            origin,
            sure,
            open,
        }
    }

    /// The least width of the common part along one of the directions, or `most` if none is less.
    /// None if no corner of it is found.
    fn width(mut self, dirs: &[Vec3], most: f64) -> Option<f64> {
        // Without the open ones it is at most as wide as with them. So the directions in which it is
        // narrow then are looked at first.
        let least = |&d: &Vec3| {
            let [low, high] = self.ends(d);
            ((high - low).max(0.0), d)
        };
        let mut dirs: Vec<(f64, Vec3)> = dirs.iter().map(least).collect();
        dirs.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut width = most;
        for (least, d) in dirs {
            if least >= width {
                break;
            }
            // Corners at the end of the range of numbers have no width that can be computed.
            let along = self.along(d, width);
            if along.is_finite() {
                width = width.min(along);
            }
        }
        (!self.sure.is_empty()).then_some(width)
    }

    /// How far a place is along a direction.
    fn far(&self, p: Vec3, d: Vec3) -> f64 {
        dot(sub(p, self.origin), d)
    }

    /// How far the sure ones reach along a direction.
    fn ends(&self, d: Vec3) -> [f64; 2] {
        let far = self.sure.iter().map(|&p| self.far(p, d));
        far.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], x| {
            [low.min(x), high.max(x)]
        })
    }

    /// How wide the common part is along a direction. Once it is known to be as wide as `enough`,
    /// the rest is not looked at.
    fn along(&mut self, d: Vec3, enough: f64) -> f64 {
        let [mut low, mut high] = self.ends(d);
        // First to where the direction leads, then back.
        for sign in [1.0, -1.0] {
            let end = |low: f64, high: f64| if sign > 0.0 { high } else { -low };
            // The open ones that are farther than the sure ones, the farthest one last.
            let mut beyond: Vec<(f64, usize)> = Vec::new();
            for (i, open) in self.open.iter().enumerate() {
                let far = open.places().iter().map(|&p| sign * self.far(p, d));
                let far = far.fold(f64::NEG_INFINITY, f64::max);
                if far > end(low, high) {
                    beyond.push((far, i));
                }
            }
            beyond.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut seen = Vec::new();
            while let Some((far, i)) = beyond.pop() {
                if high - low >= enough || far <= end(low, high) {
                    break;
                }
                seen.push(i);
                let known = self.sure.len();
                self.look_at(self.open[i]);
                for &p in &self.sure[known..] {
                    let far = self.far(p, d);
                    (low, high) = (low.min(far), high.max(far));
                }
            }
            seen.sort_unstable();
            for i in seen.into_iter().rev() {
                self.open.swap_remove(i);
            }
        }
        high - low
    }

    /// Adds those of the places to the sure ones that have common space beside them.
    fn look_at(&mut self, open: Open) {
        match open {
            Open::Line([from, to]) => self.look_along(from, to),
            Open::Point([q]) => {
                // A corner of one solid that is far enough inside the other one is sure.
                let is_inside = !self.solids.iter().all(|p| is_at_triangle(q, p, PROBE));
                let zone = Aabb { min: q, max: q }.inflate(CLOSE);
                let near = || self.solids.map(|p| faces_of(p, triangles_in(p, &zone)));
                if is_inside || self.opens_at(q, &near()) {
                    self.sure.push(q);
                }
            }
        }
    }

    /// Adds the ends of those parts of a line in which two triangles meet that have common space
    /// beside them. It may be an edge of both solids, so all their faces that it runs along count.
    /// Where one of these begins or ends, or another one meets the line, what is beside it changes.
    fn look_along(&mut self, from: Vec3, to: Vec3) {
        let whole = length(sub(to, from));
        let way = normalize(sub(to, from));
        let along = |p: Vec3| dot(sub(p, from), way).clamp(0.0, whole);
        let near = self
            .solids
            .map(|p| faces_of(p, triangles_at(p, from, to, CLOSE)));
        let mut ends = vec![0.0, whole];
        for (v, n) in near.iter().flatten() {
            for k in 0..3 {
                let (at, _, off) = closest_seg_seg(from, to, v[k], v[(k + 1) % 3]);
                ends.extend((off <= SAME).then(|| along(at)));
                let aside = length(cross(sub(v[k], from), way));
                ends.extend((aside <= SAME).then(|| along(v[k])));
            }
            ends.extend(seg_tri(from, to, v, *n).map(along));
        }
        ends.sort_by(f64::total_cmp);
        // Those in the same place count once, so that a very short line is looked at, too.
        ends.dedup_by(|x, last| *x - *last <= SAME);
        if ends.len() > 1 && whole - ends[ends.len() - 1] <= SAME {
            ends.pop();
        }
        ends.push(whole);
        for w in ends.windows(2) {
            let place = |x: f64| lerp_point(from, to, x / whole);
            if self.opens_at(place(0.5 * (w[0] + w[1])), &near) {
                self.sure.extend([place(w[0]), place(w[1])]);
            }
        }
    }

    /// Whether there is common space right beside a place, given the faces of each solid that may
    /// pass close to it: at a point in a corner between the planes of two or three of them, or on
    /// one side of one.
    fn opens_at(&self, q: Vec3, near: &[Vec<Face>; 2]) -> bool {
        let mut planes: Vec<Plane> = Vec::new();
        for near in near {
            let mut close: Vec<(f64, Plane)> = Vec::new();
            for (v, n) in near {
                let far = point_tri(q, v, *n).1;
                if far <= CLOSE {
                    close.push((far, (*n, dot(sub(q, v[0]), *n))));
                }
            }
            // Any three faces of a pointed tip lead to such a point, so the nearest are enough.
            close.sort_by(|x, y| x.0.total_cmp(&y.0));
            let most = planes.len() + MAX_AT_CORNER;
            for (_, (n, off)) in close {
                let is_same = |p: &Plane| {
                    let turned = dot(p.0, n);
                    turned.abs() > 1.0 - 1e-9 && (p.1 - turned.signum() * off).abs() <= SAME
                };
                if planes.len() < most && !planes.iter().any(is_same) {
                    planes.push((n, off));
                }
            }
        }
        let shares = |way: Vec3| self.both.shares_way(q, way);
        for (k, l) in planes.iter().enumerate() {
            for (j, m) in planes[..k].iter().enumerate() {
                let mut third = planes[..j].iter();
                if ways_off_two(m, l).any(shares)
                    || third.any(|n| ways_off_three(n, m, l).any(shares))
                {
                    return true;
                }
            }
        }
        planes.iter().flat_map(ways_off_one).any(shares)
    }
}

/// The corners of a triangle and its normal.
type Face = ([Vec3; 3], Vec3);

/// Those of the triangles that are not degenerate.
fn faces_of(p: &Prep<'_>, triangles: Vec<u32>) -> Vec<Face> {
    let faces = triangles.into_iter().map(|t| p.corners(t));
    let faces = faces.filter_map(|v| Some((v, unit_normal(&v)?.0)));
    faces.collect()
}

/// A plane as it is seen from a place: its normal, and how far in front of it the place is.
type Plane = (Vec3, f64);

/// The ways from a place to the two points beside a plane that are `PROBE` away from it.
fn ways_off_one(&(n, off): &Plane) -> impl Iterator<Item = Vec3> {
    let ways = [PROBE - off, -PROBE - off].into_iter();
    ways.map(move |far| n.map(|x| far * x))
}

/// The ways from a place to the points in the four corners between two planes that are `PROBE` away
/// from both. That is far where the planes are almost parallel: close to where they meet the solids
/// share next to nothing then.
fn ways_off_two(&(n, a): &Plane, &(m, b): &Plane) -> impl Iterator<Item = Vec3> {
    let along = dot(n, m);
    let across = 1.0 - along * along;
    let ways = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let ways = ways.into_iter().filter(move |_| across > 1e-12);
    ways.map(move |(s, t)| {
        let (x, y) = (s * PROBE - a, t * PROBE - b);
        let (x, y) = ((x - along * y) / across, (y - along * x) / across);
        [0, 1, 2].map(|k| x * n[k] + y * m[k])
    })
}

/// The ways from a place to the points in the eight corners between three planes that are `PROBE`
/// away from all of them.
fn ways_off_three(&(n, a): &Plane, &(m, b): &Plane, &(l, c): &Plane) -> impl Iterator<Item = Vec3> {
    let across = [cross(m, l), cross(l, n), cross(n, m)];
    let whole = dot(n, across[0]);
    (0..8).map(move |i: u32| {
        let sign = |bit: u32| if i >> bit & 1 == 0 { 1.0 } else { -1.0 };
        let [x, y, z] = [(0, a), (1, b), (2, c)].map(|(bit, off)| sign(bit) * PROBE - off);
        [0, 1, 2].map(|k| (x * across[0][k] + y * across[1][k] + z * across[2][k]) / whole)
    })
}

/// How two triangles lie that meet.
#[derive(Clone, Copy, PartialEq)]
enum Meet {
    /// They meet in a line, and each of them has corners on both sides of the plane of the other
    /// one. A face of each solid leads through the other face there, so there is common space beside
    /// it. Two that only have a point in common can lie anyhow.
    Through,
    /// Both are in one plane.
    Flat,
    /// At least one of them ends where they meet.
    End,
}

impl Meet {
    /// How two triangles meet that have these places in common.
    fn of(t: &Tri, u: &Tri, places: &[Vec3]) -> Meet {
        let (Some((n, _)), Some((m, _))) = (t.normal, u.normal) else {
            return Meet::End;
        };
        let off = [(t, u, m), (u, t, n)].map(|(t, u, m)| t.v.map(|p| dot(sub(p, u.v[0]), m)));
        let is_through =
            |d: &[f64; 3]| d.iter().any(|&d| d > PROBE) && d.iter().any(|&d| d < -PROBE);
        if off.iter().all(is_through) && other_end(places).is_some() {
            Meet::Through
        } else if off.iter().flatten().all(|d| d.abs() <= SAME) {
            Meet::Flat
        } else {
            Meet::End
        }
    }
}

/// The place that is the farthest one, if it is not in the same place as what is not far at all.
fn farthest(places: &[Vec3], far: impl Fn(Vec3) -> f64) -> Option<Vec3> {
    let far = places.iter().map(|&p| (far(p), p));
    let far = far.max_by(|p, q| p.0.total_cmp(&q.0));
    far.filter(|far| far.0 > SAME).map(|far| far.1)
}

/// The place that is the farthest one from the first, if they are not all in one place.
fn other_end(places: &[Vec3]) -> Option<Vec3> {
    farthest(places, |p| length(sub(p, places[0])))
}

/// Sorts the corners and drops exact repeats: a corner found by several pairs of triangles is
/// one corner, and the widths then take less time.
fn sort_points(points: &mut Vec<Vec3>) {
    points.sort_unstable_by(|p, q| {
        (0..3)
            .map(|k| p[k].total_cmp(&q[k]))
            .find(|o| o.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    points.dedup();
}

/// The normals of the faces of the common part, if there are no more than `MAX_EDGE_NORMALS` of
/// them, else none. The surfaces also meet where the solids only touch; those faces do not count.
fn few_faces(solids: [&Prep<'_>; 2], both: &Both<'_, '_>, hits: &Hits) -> Vec<Vec3> {
    let of = |k: usize, t: u32| {
        let v = solids[k].corners(t);
        unit_normal(&v).map(|(n, size)| (v, n, size))
    };
    // With the size of the largest triangle that has about this normal, as its own is the best one:
    // rounded coordinates turn the triangles of one face a little against each other.
    let mut faces: Vec<(Vec3, f64)> = Vec::new();
    let known = |faces: &[(Vec3, f64)], n: Vec3| {
        let is_known = |f: &(Vec3, f64)| length(cross(f.0, n)) <= NEAR_DIR;
        faces.iter().position(is_known)
    };
    let met = || hits.met.iter().zip(&hits.ends);
    // Each of two triangles that lead through each other is a face there.
    for (&(t, u, _), _) in met().filter(|(_, end)| end.1 == Meet::Through) {
        for (_, n, size) in [of(0, t), of(1, u)].into_iter().flatten() {
            match known(&faces, n) {
                Some(k) if size > faces[k].1 => faces[k] = (n, size),
                Some(_) => {}
                None => faces.push((n, size)),
            }
        }
        if faces.len() > MAX_EDGE_NORMALS {
            return Vec::new();
        }
    }
    // Any other one is a face if there is common space on one side of it. Beside a sharp corner or
    // edge there is next to none, so it is looked at more than one place on the way to its middle.
    let mut looks = 0;
    let mut is_face = |q: Vec3, n: Vec3| {
        looks += 1;
        let holds = |s: f64| both.hold([0, 1, 2].map(|k| q[k] + s * PROBE * n[k]));
        looks <= MAX_LOOKS && holds(1.0) != holds(-1.0)
    };
    for &(k, t, q) in &hits.inside {
        let Some((v, n, size)) = of(k, t).filter(|f| known(&faces, f.1).is_none()) else {
            continue;
        };
        let is_deep = !is_at_triangle(q, solids[1 - k], PROBE);
        if is_deep || on_the_way(q, &v).any(|q| is_face(q, n)) {
            faces.push((n, size));
        }
        if faces.len() > MAX_EDGE_NORMALS {
            return Vec::new();
        }
    }
    for (&(t, u, at), _) in met().filter(|(_, end)| end.1 != Meet::Through) {
        for (v, n, size) in [of(0, t), of(1, u)].into_iter().flatten() {
            if known(&faces, n).is_some() {
                continue;
            }
            // Also to the other side: it may lead through the place where they meet.
            let to = sub(middle(&v), at);
            let share = 10.0 * PROBE / length(to);
            let back = [0, 1, 2].map(|k| at[k] - share * to[k]);
            let back = Some(back).filter(|&q| point_tri(q, &v, n).1 <= SAME);
            if on_the_way(at, &v).chain(back).any(|q| is_face(q, n)) {
                faces.push((n, size));
            }
            if faces.len() > MAX_EDGE_NORMALS {
                return Vec::new();
            }
        }
    }
    faces.into_iter().map(|(n, _)| n).collect()
}

/// Places on a triangle, from close to one of its places to its middle.
fn on_the_way(from: Vec3, v: &[Vec3; 3]) -> impl Iterator<Item = Vec3> {
    let to = middle(v);
    let near = 10.0 * PROBE / length(sub(to, from));
    let shares = [near, 8.0 * near, 64.0 * near, 512.0 * near, 1.0].into_iter();
    let shares = shares.filter(|&share| share <= 1.0);
    shares.map(move |share| lerp_point(from, to, share))
}

/// The unit vectors perpendicular to two of the directions, for every pair that is not parallel.
fn crossings(dirs: &[Vec3]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for (i, &d) in dirs.iter().enumerate() {
        for &e in &dirs[i + 1..] {
            let c = cross(d, e);
            if length(c) > 1e-6 {
                out.push(normalize(c));
            }
        }
    }
    out
}

/// True if every edge of the valid triangles is used by two of them, or by four and so on where
/// several solids of one element touch. Positions that are equal after rounding to 1e-7 m count as
/// one vertex, as in the engine's search structure. The directions of the triangles are not looked
/// at: a face turned over still closes the surface. An edge may also be shared by several shorter
/// ones that lie on it, as where a file puts a corner in the middle of another face's side.
pub(crate) fn is_closed(mesh: &Mesh) -> bool {
    let mut ids: BTreeMap<[i64; 3], u32> = BTreeMap::new();
    let mut points: Vec<Vec3> = Vec::new();
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for t in &mesh.triangles {
        let Some(v) = valid(mesh, t) else {
            continue;
        };
        let mut w = [0u32; 3];
        for (slot, p) in w.iter_mut().zip(v) {
            let key = p.map(|c| (c * 1e7).round() as i64);
            let next = ids.len() as u32;
            *slot = *ids.entry(key).or_insert(next);
            if *slot as usize == points.len() {
                points.push(p);
            }
        }
        if w[0] == w[1] || w[1] == w[2] || w[2] == w[0] {
            continue;
        }
        for (u, x) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
            edges.push((u.min(x), u.max(x)));
        }
    }
    let odd = used_oddly(&mut edges);
    !edges.is_empty() && (odd.is_empty() || used_oddly(&mut split_edges(&odd, &points)).is_empty())
}

/// Sorts the edges and returns those that occur an odd number of times, once each.
fn used_oddly(edges: &mut [(u32, u32)]) -> Vec<(u32, u32)> {
    edges.sort_unstable();
    edges
        .chunk_by(|a, b| a == b)
        .filter(|same| same.len() % 2 != 0)
        .map(|same| same[0])
        .collect()
}

/// Splits edges at the ends of the others that lie on them. Too many of them are left as they
/// are: a mesh with so many loose edges is open, or not worth the time.
fn split_edges(edges: &[(u32, u32)], points: &[Vec3]) -> Vec<(u32, u32)> {
    /// A point closer than this (m) to an edge lies on it.
    const ON_EDGE: f64 = 2e-7;
    if edges.len() > 2000 {
        return edges.to_vec();
    }
    let mut ends: Vec<u32> = edges.iter().flat_map(|&(a, b)| [a, b]).collect();
    ends.sort_unstable();
    ends.dedup();
    let mut out = Vec::new();
    for &(a, b) in edges {
        let (p, way) = (
            points[a as usize],
            sub(points[b as usize], points[a as usize]),
        );
        let len = length(way);
        let mut on: Vec<(f64, u32)> = ends
            .iter()
            .filter(|&&i| i != a && i != b)
            .filter_map(|&i| {
                let to = sub(points[i as usize], p);
                let far = dot(to, way) / len;
                let off = sub(to, [0, 1, 2].map(|k| way[k] / len * far));
                (far > 0.0 && far < len && length(off) <= ON_EDGE).then_some((far, i))
            })
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut from = a;
        for i in on.into_iter().map(|(_, i)| i).chain([b]) {
            out.push((from.min(i), from.max(i)));
            from = i;
        }
    }
    out
}

/// What the walk over two hierarchies collects.
#[derive(Default)]
struct Hits {
    /// The corners of what two triangles that meet have in common, one pair after the other.
    points: Vec<Vec3>,
    /// Triangles of `a` that meet a triangle of `b`.
    in_a: Vec<u32>,
    /// Triangles of `b` that meet a triangle of `a`.
    in_b: Vec<u32>,
    /// Which triangle of `a` meets which one of `b`, and the middle of what they have in common.
    met: Vec<(u32, u32, Vec3)>,
    /// Where in `points` the corners of each of these pairs end, and how the two lie.
    ends: Vec<(usize, Meet)>,
    /// The middle of what those have in common that lead through each other, with both normals.
    through: Vec<Place>,
    /// The same for all other pairs.
    places: Vec<Place>,
    /// Each triangle with a corner inside the other solid: of which solid it is (0 or 1), its index
    /// and that corner.
    inside: Vec<(usize, u32, Vec3)>,
}

/// A place where two solids may share space, with the normals of a face of each there, or with that
/// of one face twice.
type Place = (Vec3, Vec3, Vec3);

/// Records the pairs of leaves under the node pair `(na, nb)` whose boxes overlap, as node
/// indices `(leaf of a, leaf of b)`.
/// Only leaves whose boxes reach the common box of the two meshes count: every corner of the
/// common part lies in that box.
fn leaf_pairs(
    a: &Prep<'_>,
    b: &Prep<'_>,
    na: usize,
    nb: usize,
    common: &Aabb,
    out: &mut Vec<(usize, usize)>,
) {
    let (x, y) = (&a.ix.bvh.nodes[na], &b.ix.bvh.nodes[nb]);
    if !overlaps_eps(&x.bounds, &y.bounds)
        || !overlaps_eps(&x.bounds, common)
        || !overlaps_eps(&y.bounds, common)
    {
        return;
    }
    if x.is_leaf() && y.is_leaf() {
        out.push((na, nb));
        return;
    }
    // Same rule as the intersection walk: split the inner node, or the larger one when both are inner.
    if split_a(x, y) {
        leaf_pairs(a, b, na + 1, nb, common, out);
        leaf_pairs(a, b, x.right as usize, nb, common, out);
    } else {
        leaf_pairs(a, b, na, nb + 1, common, out);
        leaf_pairs(a, b, na, y.right as usize, common, out);
    }
}

/// Visits every pair of triangles in the overlapping leaves of `a` and `b`, and records the
/// corners of each pair that meets. Each leaf is prepared once, however many pairs it is in.
fn walk(a: &Prep<'_>, b: &Prep<'_>, common: &Aabb, hits: &mut Hits) {
    let mut pairs = Vec::new();
    leaf_pairs(a, b, 0, 0, common, &mut pairs);
    let mut xs: Vec<usize> = pairs.iter().map(|p| p.0).collect();
    let mut ys: Vec<usize> = pairs.iter().map(|p| p.1).collect();
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let xt: Vec<[Option<Tri>; LEAF_SIZE]> = xs
        .iter()
        .map(|&n| leaf_tris(a.mesh, a.ix.bvh.leaf(&a.ix.bvh.nodes[n]), common))
        .collect();
    let yt: Vec<[Option<Tri>; LEAF_SIZE]> = ys
        .iter()
        .map(|&n| leaf_tris(b.mesh, b.ix.bvh.leaf(&b.ix.bvh.nodes[n]), common))
        .collect();
    for (px, py) in pairs {
        let (Ok(i), Ok(j)) = (xs.binary_search(&px), ys.binary_search(&py)) else {
            continue;
        };
        for p in xt[i].iter().flatten() {
            for q in yt[j].iter().flatten() {
                let first = hits.points.len();
                if overlaps_eps(&p.bounds, &q.bounds) && tri_points(p, q, &mut hits.points) {
                    let at = middle(&hits.points[first..]);
                    let how = Meet::of(p, q, &hits.points[first..]);
                    hits.in_a.push(p.id);
                    hits.in_b.push(q.id);
                    hits.met.push((p.id, q.id, at));
                    hits.ends.push((hits.points.len(), how));
                    if let (Some((n, _)), Some((m, _))) = (p.normal, q.normal) {
                        let places = if how == Meet::Through {
                            &mut hits.through
                        } else {
                            &mut hits.places
                        };
                        places.push((at, n, m));
                    }
                }
            }
        }
    }
}

/// One triangle of a leaf, with what the pair test needs. Made once per leaf visit.
#[derive(Clone, Copy)]
struct Tri {
    /// Triangle index in its mesh.
    id: u32,
    v: [Vec3; 3],
    bounds: Aabb,
    /// Unit normal and twice the area, or `None` when the triangle is degenerate.
    normal: Option<(Vec3, f64)>,
}

/// The triangles of a leaf that reach the common box, in the leaf's order.
fn leaf_tris(mesh: &Mesh, ids: &[u32], common: &Aabb) -> [Option<Tri>; LEAF_SIZE] {
    let mut out = [None; LEAF_SIZE];
    for (slot, &t) in out.iter_mut().zip(ids) {
        let v = corners(mesh, t);
        let bounds = Aabb::from_points(&v);
        if overlaps_eps(&bounds, common) {
            *slot = Some(Tri {
                id: t,
                v,
                bounds,
                normal: unit_normal(&v),
            });
        }
    }
    out
}

/// Which side of a node pair to split: the inner one, or the larger one when both are inner.
fn split_a(x: &Node, y: &Node) -> bool {
    if x.is_leaf() {
        false
    } else if y.is_leaf() {
        true
    } else {
        x.size >= y.size
    }
}

/// The mean of some points.
fn middle(points: &[Vec3]) -> Vec3 {
    let sum = points
        .iter()
        .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
    sum.map(|x| x / points.len().max(1) as f64)
}

/// Returns the vertices of one of the solids (0 or 1) that lie inside the other, and records the
/// triangles that have such a corner; they are faces of the common part, also when they meet no
/// triangle of the other solid.
fn add_inside(solids: [&Prep<'_>; 2], k: usize, common: &Aabb, hits: &mut Hits) -> Vec<Vec3> {
    let (p, other) = (solids[k], solids[1 - k]);
    let inside: Vec<u32> = used_vertices(p.ix)
        .iter()
        .copied()
        .filter(|&v| {
            let q = p.mesh.positions[v as usize];
            let in_box = (0..3).all(|k| q[k] >= other.aabb.min[k] && q[k] <= other.aabb.max[k]);
            in_box && point_in(q, other)
        })
        .collect();
    if inside.is_empty() {
        return Vec::new();
    }
    let mut nodes = vec![0];
    while let Some(n) = nodes.pop() {
        let node = &p.ix.bvh.nodes[n];
        if !overlaps_eps(&node.bounds, common) {
            continue;
        }
        if !node.is_leaf() {
            nodes.extend([n + 1, node.right as usize]);
            continue;
        }
        for &t in p.ix.bvh.leaf(node) {
            let ids = p.mesh.triangles[t as usize];
            if let Some(v) = ids.iter().find(|v| inside.binary_search(v).is_ok()) {
                [&mut hits.in_a, &mut hits.in_b][k].push(t);
                hits.inside.push((k, t, p.mesh.positions[*v as usize]));
            }
        }
    }
    let positions = inside.iter().map(|&v| p.mesh.positions[v as usize]);
    positions.collect()
}

/// Corners of triangle `t` of `mesh`; `t` must index a valid triangle.
fn corners(mesh: &Mesh, t: u32) -> [Vec3; 3] {
    let v = mesh.triangles[t as usize];
    [
        mesh.positions[v[0] as usize],
        mesh.positions[v[1] as usize],
        mesh.positions[v[2] as usize],
    ]
}

/// Corners of a valid triangle, or `None` for bad indices or non-finite corners.
fn valid(mesh: &Mesh, t: &[u32; 3]) -> Option<[Vec3; 3]> {
    let n = mesh.positions.len();
    if t.iter().any(|&i| i as usize >= n) {
        return None;
    }
    let v = t.map(|i| mesh.positions[i as usize]);
    tri_finite(&v).then_some(v)
}

/// Unit normal and twice the area of a triangle, or `None` when it is degenerate: its height over
/// its longest side is at most `EPS`, so it is a segment and has no normal.
fn unit_normal(t: &[Vec3; 3]) -> Option<(Vec3, f64)> {
    let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let len = length(c);
    let longest = longest_edge(t);
    if len <= EPS * length(sub(longest.1, longest.0)) {
        return None;
    }
    Some((normalize(c), len))
}

/// The longest side of a triangle as its two ends.
fn longest_edge(t: &[Vec3; 3]) -> (Vec3, Vec3) {
    let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let mut best = edges[0];
    for e in edges {
        if length(sub(e.1, e.0)) > length(sub(best.1, best.0)) {
            best = e;
        }
    }
    best
}

/// Appends the corners of the common part of triangles `t` and `u` and returns true, or returns
/// false and appends nothing when they do not meet. A degenerate triangle is a segment (its
/// longest side) and is clipped against the other one.
fn tri_points(t: &Tri, u: &Tri, out: &mut Vec<Vec3>) -> bool {
    match (t.normal, u.normal) {
        (Some((nt, _)), Some((nu, _))) => plane_points(t, u, nt, nu, out),
        (None, Some((nu, _))) => {
            let (p, q) = longest_edge(&t.v);
            clip_segment(p, q, &u.v, nu, out)
        }
        (Some((nt, _)), None) => {
            let (p, q) = longest_edge(&u.v);
            clip_segment(p, q, &t.v, nt, out)
        }
        (None, None) => false,
    }
}

/// Two triangles that are not degenerate. Each one is cut by the plane of the other, giving a
/// segment in each plane; the common part is the overlap of the two segments along the line where
/// the planes meet. When one of the triangles lies in the plane of the other, there is no such line,
/// or it may be anywhere, and they go to `coplanar_points`.
fn plane_points(t: &Tri, u: &Tri, nt: Vec3, nu: Vec3, out: &mut Vec<Vec3>) -> bool {
    let eps = EPS.max(rounding(&t.bounds)).max(rounding(&u.bounds));
    let (t, u) = (&t.v, &u.v);
    let du = u.map(|p| dot(sub(p, t[0]), nt));
    let dt = t.map(|p| dot(sub(p, u[0]), nu));
    if all_beyond(&du) || all_beyond(&dt) {
        return false;
    }
    let in_plane = |d: &[f64; 3]| d.iter().all(|d| d.abs() <= eps);
    if in_plane(&du) || in_plane(&dt) {
        return coplanar_points(t, u, nt, nu, eps, out);
    }
    let line = cross(nt, nu);
    let len = length(line);
    if len <= 0.0 {
        return false;
    }
    let l = normalize(line);
    let (Some(su), Some(st)) = (section(u, &du, l), section(t, &dt, l)) else {
        return false;
    };
    let tau = |p: Vec3| dot(p, l);
    // The later start and the earlier end bound the common part along the line.
    let lower = if tau(su.0) >= tau(st.0) { su.0 } else { st.0 };
    let upper = if tau(su.1) <= tau(st.1) { su.1 } else { st.1 };
    if tau(lower) > tau(upper) + EPS {
        return false;
    }
    out.push(lower);
    out.push(upper);
    true
}

/// How far (m) a place in this box can be from the plane that it belongs to, by the rounding of its
/// coordinates: less than `EPS` up to 500 km from the origin.
fn rounding(bounds: &Aabb) -> f64 {
    let far = |x: f64, y: &f64| x.max(y.abs());
    8.0 * f64::EPSILON * bounds.min.iter().chain(&bounds.max).fold(0.0, far)
}

/// True if every value is strictly on one side of zero, beyond `EPS`.
fn all_beyond(d: &[f64; 3]) -> bool {
    d.iter().all(|&x| x > EPS) || d.iter().all(|&x| x < -EPS)
}

/// The part of triangle `tri` on the plane whose signed distances to its corners are `d`: the end
/// points along the line direction `l`, as (lowest, highest). `None` when nothing is on the plane.
fn section(tri: &[Vec3; 3], d: &[f64; 3], l: Vec3) -> Option<(Vec3, Vec3)> {
    let tau = |p: Vec3| dot(p, l);
    let mut lo: Option<Vec3> = None;
    let mut hi: Option<Vec3> = None;
    let mut take = |p: Vec3| {
        if lo.is_none_or(|q| tau(p) < tau(q)) {
            lo = Some(p);
        }
        if hi.is_none_or(|q| tau(p) > tau(q)) {
            hi = Some(p);
        }
    };
    for k in 0..3 {
        if d[k].abs() <= EPS {
            take(tri[k]);
        }
    }
    for i in 0..3 {
        let j = (i + 1) % 3;
        if (d[i] > EPS && d[j] < -EPS) || (d[i] < -EPS && d[j] > EPS) {
            take(lerp_point(tri[i], tri[j], d[i] / (d[i] - d[j])));
        }
    }
    Some((lo?, hi?))
}

/// `a + s (b - a)`.
fn lerp_point(a: Vec3, b: Vec3, s: f64) -> Vec3 {
    [
        a[0] + s * (b[0] - a[0]),
        a[1] + s * (b[1] - a[1]),
        a[2] + s * (b[2] - a[2]),
    ]
}

/// Common part of two triangles in one plane with unit normal `n`: the corners of one inside the
/// other, up to `eps`, and the crossings of their sides. Returns true if any was found.
fn coplanar_points(
    t: &[Vec3; 3],
    u: &[Vec3; 3],
    nt: Vec3,
    nu: Vec3,
    eps: f64,
    out: &mut Vec<Vec3>,
) -> bool {
    let (lt, lu) = (edge_lengths(t), edge_lengths(u));
    let start = out.len();
    out.extend(u.iter().filter(|&&p| in_triangle(p, t, &lt, nt, eps)));
    out.extend(t.iter().filter(|&&p| in_triangle(p, u, &lu, nu, eps)));
    for i in 0..3 {
        for k in 0..3 {
            if let Some(p) = side_crossing(t[i], t[(i + 1) % 3], u[k], u[(k + 1) % 3], nt) {
                out.push(p);
            }
        }
    }
    out.len() > start
}

/// Lengths of the three sides of a triangle, side `i` running from corner `i`.
fn edge_lengths(tri: &[Vec3; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| length(sub(tri[(i + 1) % 3], tri[i])))
}

/// True if `p` is in the closed triangle `tri` (sides of lengths `len`) whose unit normal is `n`,
/// up to `eps`.
fn in_triangle(p: Vec3, tri: &[Vec3; 3], len: &[f64; 3], n: Vec3, eps: f64) -> bool {
    (0..3).all(|i| {
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        let side = dot(cross(sub(b, a), sub(p, a)), n);
        side >= -eps * len[i]
    })
}

/// Crossing point of the side `p0 p1` with the side `q0 q1`, both in the plane with unit normal
/// `n`, if the two sides meet. Parallel sides give nothing: their common ends are corners that
/// `coplanar_points` finds by the inside test.
fn side_crossing(p0: Vec3, p1: Vec3, q0: Vec3, q1: Vec3, n: Vec3) -> Option<Vec3> {
    let e = sub(p1, p0);
    let f = sub(q1, q0);
    let w = sub(q0, p0);
    let den = dot(cross(e, f), n);
    // |den| <= 1e-12 |e| |f|, compared squared so that no square root is needed.
    if den * den <= 1e-24 * dot(e, e) * dot(f, f) {
        return None;
    }
    let s = dot(cross(w, f), n) / den;
    let r = dot(cross(w, e), n) / den;
    let slack = 1e-9;
    let inside = |x: f64| (-slack..=1.0 + slack).contains(&x);
    (inside(s) && inside(r)).then(|| lerp_point(p0, p1, s.clamp(0.0, 1.0)))
}

/// Clips the segment `p q` to the closed triangle `tri` whose unit normal is `n`, and appends
/// its end points if anything is left. Each side of the triangle and its plane are half-spaces,
/// and the segment's parameter range is cut by each of them in turn.
fn clip_segment(p: Vec3, q: Vec3, tri: &[Vec3; 3], n: Vec3, out: &mut Vec<Vec3>) -> bool {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    // Planes of the triangle: distance to its plane must be within EPS, so both signs count.
    let h = |x: Vec3| dot(sub(x, tri[0]), n);
    let (h0, h1) = (h(p), h(q) - h(p));
    let mut ok = clip(&mut lo, &mut hi, h0, h1) && clip(&mut lo, &mut hi, -h0, -h1);
    for i in 0..3 {
        if !ok {
            break;
        }
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        let m = normalize(cross(n, sub(b, a)));
        let g = |x: Vec3| dot(sub(x, a), m);
        ok = clip(&mut lo, &mut hi, g(p), g(q) - g(p));
    }
    if !ok || lo > hi {
        return false;
    }
    out.push(lerp_point(p, q, lo));
    out.push(lerp_point(p, q, hi));
    true
}

/// Keeps the parameters `s` in `[lo, hi]` with `g0 + s g1 >= -EPS`. Returns false if none are left.
fn clip(lo: &mut f64, hi: &mut f64, g0: f64, g1: f64) -> bool {
    let c = g0 + EPS;
    if g1 == 0.0 {
        return c >= 0.0;
    }
    let s = -c / g1;
    if g1 > 0.0 {
        *lo = lo.max(s);
    } else {
        *hi = hi.min(s);
    }
    *lo <= *hi
}

/// Appends the normals (with twice the area) of the triangles of `mesh` that are listed in `ids`.
/// Degenerate triangles have no normal.
fn push_normals(mesh: &Mesh, ids: &[u32], out: &mut Vec<(f64, Vec3)>) {
    let triangles = ids.iter().map(|&i| &mesh.triangles[i as usize]);
    let normals = triangles.filter_map(|t| valid(mesh, t).and_then(|v| unit_normal(&v)));
    out.extend(normals.map(|(n, len)| (len, n)));
}

/// The unit directions of the largest triangles first, each line once (a direction and its
/// opposite count as one), at most `MAX_NORMALS` of them. Ties keep their order.
fn directions(mut normals: Vec<(f64, Vec3)>) -> Vec<[f64; 3]> {
    normals.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut dirs: Vec<Vec3> = Vec::new();
    for (_, n) in normals {
        if dirs.len() == MAX_NORMALS {
            break;
        }
        let same = |d: &Vec3| {
            (0..3).all(|k| (d[k] - n[k]).abs() <= SAME_DIR)
                || (0..3).all(|k| (d[k] + n[k]).abs() <= SAME_DIR)
        };
        if !dirs.iter().any(same) {
            dirs.push(n);
        }
    }
    dirs
}

/// Distance between the largest and the smallest dot product of `points` with `d`.
fn spread(points: &[Vec3], d: [f64; 3]) -> f64 {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        let s = dot(*p, d);
        lo = lo.min(s);
        hi = hi.max(s);
    }
    hi - lo
}
