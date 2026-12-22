//! Whether the common part of two solids is only a skin, and how thick it is (v0.5.0).
//!
//! The narrowest width of the common part says how deep a clash is when that part is one lump. But
//! a pipe in a sleeve that is a millimetre too narrow has a ring in common with the wall, and the
//! ring is as wide as the pipe although it is a millimetre thick. Such a part is a skin: it is thin
//! everywhere, and it lies between the surface of the one solid and that of the other. The common
//! part of an I-beam and a wall is thin, too, but only because the beam is: it goes all the way
//! through the wall, so that is no skin.
//!
//! Places on the surface of each solid that lie inside the other are looked at. One that shows a
//! lump, or a solid that is inside the other from one of its sides to the opposite one, is enough
//! to keep the width.

use crate::depth::PROBE;
use crate::prep::{overlaps_eps, point_in, Prep};
use crate::prim::{point_tri, seg_tri, EPS};
use plumb_math::{cross, dot, length, lerp, normalize, sub, Aabb, Vec3};
use std::collections::BTreeMap;

/// A common part that is anywhere thicker than this share of its width is a lump.
const LUMP: f64 = 0.25;
/// A solid goes all the way through the other where so much of its thickness lies inside, and a ball
/// is as thick as something when it fills this share of it.
const FILLED: f64 = 0.8;
/// Most triangles of each solid whose sides are looked at, and most places where one of them meets
/// the other solid that are joined with each other.
const MAX_TRIANGLES: usize = 128;
const MAX_JOINED: usize = 4;

/// How thick the common part is where it is only a skin: the greatest depth at which the surface of
/// one solid lies in the other, or its thickness at its thickest place. None when it is more than a
/// skin: then its `width` is the depth of the clash. `centre` is the middle of its corners, and
/// `met` says which triangle of `a` meets which one of `b`, and where.
pub(crate) fn skin_depth(
    a: &Prep<'_>,
    b: &Prep<'_>,
    centre: Vec3,
    met: &[(u32, u32, Vec3)],
    width: f64,
) -> Option<f64> {
    let lump = LUMP * width;
    if lump < 4.0 * PROBE || in_lump(a, b, centre, lump) {
        return None;
    }
    let common = a.aabb.intersection(&b.aabb);
    let on_a = met.iter().map(|&(t, _, at)| (t, at));
    let on_b = met.iter().map(|&(_, u, at)| (u, at));
    let of_a = thickest(a, b, &common, &by_triangle(on_a), lump)?;
    let of_b = thickest(b, a, &common, &by_triangle(on_b), lump)?;
    let thick = of_a.max(of_b);
    (thick > PROBE).then_some(thick)
}

/// Whether a ball of the diameter `lump` around the point lies in both solids.
fn in_lump(a: &Prep<'_>, b: &Prep<'_>, at: Vec3, lump: f64) -> bool {
    let holds = |p: &Prep<'_>| point_in(at, p) && to_surface(at, p, 0.4 * lump) >= 0.5 * lump;
    holds(a) && holds(b)
}

/// The first places on each triangle.
fn by_triangle(places: impl Iterator<Item = (u32, Vec3)>) -> BTreeMap<u32, Vec<Vec3>> {
    let mut out: BTreeMap<u32, Vec<Vec3>> = BTreeMap::new();
    for (t, at) in places {
        let list = out.entry(t).or_default();
        if list.len() < MAX_JOINED {
            list.push(at);
        }
    }
    out
}

/// How thick the common part is at the places on the surface of `p` that are looked at, or None
/// when one of them shows that it is more than a skin. On each triangle these are the corners inside
/// `other`, the middles of the parts of its sides that are inside, and the middles between two
/// places where it meets the surface of `other`.
fn thickest(
    p: &Prep<'_>,
    other: &Prep<'_>,
    common: &Aabb,
    met: &BTreeMap<u32, Vec<Vec3>>,
    lump: f64,
) -> Option<f64> {
    let near = triangles_in(p, common);
    let every = near.len().div_ceil(MAX_TRIANGLES).max(1);
    let mut thick = 0.0_f64;
    for t in near.into_iter().step_by(every) {
        let v = p.corners(t);
        let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        if length(n) <= EPS * EPS {
            continue;
        }
        let n = normalize(n);
        let mut places: Vec<Vec3> = Vec::new();
        for k in 0..3 {
            let (from, to) = (v[k], v[(k + 1) % 3]);
            let mut at = vec![0.0];
            at.extend(crossings(from, to, other, false));
            at.push(1.0);
            for w in at.windows(2) {
                if (w[1] - w[0]) * length(sub(to, from)) > PROBE {
                    places.push(lerp(from, to, 0.5 * (w[0] + w[1])));
                }
            }
            if point_in(from, other) {
                thick = thick.max(to_surface(from, other, thick));
            }
        }
        let joined = met.get(&t).map_or(&[][..], Vec::as_slice);
        for (k, &q) in joined.iter().enumerate() {
            places.extend(joined[k + 1..].iter().map(|&r| lerp(q, r, 0.5)));
        }
        for at in places {
            if !point_in(at, other) {
                continue;
            }
            thick = thick.max(to_surface(at, other, thick));
            thick = thick.max(behind(p, other, at, n, thick)?);
            if thick >= lump {
                return None;
            }
        }
    }
    (thick < lump).then_some(thick)
}

/// The size of a ball in the common part behind a place on the surface of `p`, whose normal there is
/// `n`, or `known` when it is not larger than that. None where `p` goes all the way through `other`.
fn behind(p: &Prep<'_>, other: &Prep<'_>, at: Vec3, n: Vec3, known: f64) -> Option<f64> {
    // The surface may be turned inwards, so both ways are tried.
    let start = |sign: f64| [0, 1, 2].map(|k| at[k] + sign * PROBE * n[k]);
    let inside = |q: Vec3| point_in(q, p) && point_in(q, other);
    let Some(sign) = [-1.0, 1.0].into_iter().find(|&s| inside(start(s))) else {
        return Some(known);
    };
    let step = |far: f64| [0, 1, 2].map(|k| at[k] + sign * far * n[k]);
    let first = |solid: &Prep<'_>, far: f64| {
        let met = crossings(start(sign), step(far), solid, true);
        met.first().map(|s| PROBE + s * (far - PROBE))
    };
    // `p` ends somewhere behind the place. Beyond the end of `other` only a little is of interest.
    let reach = 1.0 + length(p.aabb.size());
    let end = first(other, reach).unwrap_or(reach);
    let own = first(p, reach.min(end / FILLED));
    let thick = own.unwrap_or(end).min(end);
    let through = own.is_some_and(|own| thick >= FILLED * own);
    if !through && thick <= known {
        return Some(known);
    }
    let middle = step(0.5 * thick);
    let enough = 0.5
        * if through {
            known.min(FILLED * thick)
        } else {
            known
        };
    let mut ball = thick;
    for solid in [other, p] {
        if ball > 2.0 * enough {
            ball = ball.min(2.0 * to_surface(middle, solid, enough));
        }
    }
    if through && ball >= FILLED * thick {
        return None;
    }
    Some(ball.max(known))
}

/// The triangles of a mesh whose boxes reach the box, in the order of the hierarchy.
fn triangles_in(p: &Prep<'_>, common: &Aabb) -> Vec<u32> {
    let mut out = Vec::new();
    let mut nodes = vec![0];
    while let Some(n) = nodes.pop() {
        let node = &p.ix.bvh.nodes[n];
        if !overlaps_eps(&node.bounds, common) {
            continue;
        }
        if !node.is_leaf() {
            nodes.extend([node.right as usize, n + 1]);
            continue;
        }
        let near = |t: &u32| overlaps_eps(&Aabb::from_points(&p.corners(*t)), common);
        out.extend(p.ix.bvh.leaf(node).iter().copied().filter(near));
    }
    out
}

/// Where the segment from `p` to `q` meets the surface, as shares of its length, sorted. When only the
/// `first` place is asked for, others may be missing.
fn crossings(p: Vec3, q: Vec3, solid: &Prep<'_>, first: bool) -> Vec<f64> {
    let way = sub(q, p);
    let whole = dot(way, way);
    let mut out = Vec::new();
    if whole <= 0.0 {
        return out;
    }
    // Where the segment comes into a box, if it does.
    let enters = |b: &Aabb| {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for k in 0..3 {
            let (min, max) = (b.min[k] - EPS - p[k], b.max[k] + EPS - p[k]);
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
    };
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
            let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
            if length(n) > EPS * EPS {
                if let Some(x) = seg_tri(p, q, &v, normalize(n)) {
                    let share = dot(sub(x, p), way) / whole;
                    out.push(share);
                    if first {
                        end = share.min(end);
                    }
                }
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// The distance from a point to the surface of a solid. One that is not more than `enough` need not
/// be the least.
fn to_surface(q: Vec3, solid: &Prep<'_>, enough: f64) -> f64 {
    let away =
        |b: &Aabb| length([0, 1, 2].map(|k| (b.min[k] - q[k]).max(q[k] - b.max[k]).max(0.0)));
    let nodes = &solid.ix.bvh.nodes;
    let mut best = f64::INFINITY;
    let mut todo = vec![(away(&nodes[0].bounds), 0)];
    while let Some((least, n)) = todo.pop() {
        if best <= enough {
            break;
        }
        if least >= best {
            continue;
        }
        let node = &nodes[n];
        if node.is_leaf() {
            for &t in solid.ix.bvh.leaf(node) {
                let v = solid.corners(t);
                let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
                if length(n) > EPS * EPS {
                    best = best.min(point_tri(q, &v, normalize(n)).1);
                }
            }
            continue;
        }
        let mut next = [n + 1, node.right as usize].map(|k| (away(&nodes[k].bounds), k));
        // The nearer one is looked at first.
        next.sort_by(|x, y| y.0.total_cmp(&x.0));
        todo.extend(next);
    }
    best
}
