//! Polygon triangulation: ear clipping in 2D, and planar 3D loops projected onto an axis plane.

use crate::weld::sides;
use plumb_math::{cross, dot, sub, Mesh, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};

/// True when a triangle has fewer than 3 distinct points or zero area. The area test is relative
/// to the longest edge, as in `triangulate_polygon`. Coincident points give a zero cross product,
/// so they are caught by the same test. O(1) and allocation free; NaN counts as degenerate.
pub(crate) fn degenerate_triangle(a: Vec3, b: Vec3, c: Vec3) -> bool {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let bc = sub(c, b);
    let n = cross(ab, ac);
    let longest2 = dot(ab, ab).max(dot(ac, ac)).max(dot(bc, bc));
    let tol = 1e-13 * longest2;
    let area_sq = dot(n, n);
    area_sq.is_nan() || area_sq <= tol * tol
}

/// Ear-clipping triangulation of a simple polygon; triangles are counter-clockwise in xy.
///
/// Either input orientation is accepted. A duplicate point is dropped; a point on the straight
/// line between its neighbours is a corner of the triangles beside it, so that the sides of an
/// extrusion, which end at every point, meet its caps. Returned indices refer to `points`. Fewer
/// than 3 points, zero area or non-finite coordinates give an empty result. Malformed
/// (self-intersecting) input never panics: the output then covers part of the polygon.
pub fn triangulate_polygon(points: &[[f64; 2]]) -> Vec<[u32; 3]> {
    let n = points.len();
    if n < 3 || n > u32::MAX as usize {
        return Vec::new();
    }
    if points
        .iter()
        .any(|p| !(p[0].is_finite() && p[1].is_finite()))
    {
        return Vec::new();
    }
    // Far from the origin the products of the coordinates themselves would lose the area.
    let seen = points.iter().map(|p| [0, 1].map(|k| p[k] - points[0][k]));
    let points = &seen.collect::<Vec<[f64; 2]>>()[..];
    let (mut lo_x, mut lo_y) = (f64::INFINITY, f64::INFINITY);
    let (mut hi_x, mut hi_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        lo_x = lo_x.min(p[0]);
        lo_y = lo_y.min(p[1]);
        hi_x = hi_x.max(p[0]);
        hi_y = hi_y.max(p[1]);
    }
    let extent = (hi_x - lo_x).max(hi_y - lo_y);
    let eps = 1e-13 * extent * extent;
    let area2 = shoelace2(points);
    if area2.abs() <= eps {
        return Vec::new();
    }

    // Work on a counter-clockwise ring of indices into `points`.
    let mut idx: Vec<usize> = if area2 > 0.0 {
        (0..n).collect()
    } else {
        (0..n).rev().collect()
    };
    let mut out: Vec<[u32; 3]> = Vec::with_capacity(n);
    // The corners that lay between their neighbours when they were taken off the ring.
    let mut between: Vec<[usize; 3]> = Vec::new();
    let mut cur = 0usize;
    let mut fails = 0usize;
    while idx.len() > 3 {
        let m = idx.len();
        let i = cur % m;
        let prev = idx[(i + m - 1) % m];
        let next = idx[(i + 1) % m];
        let cr = cross2(points[prev], points[idx[i]], points[next]);
        if cr.abs() <= eps {
            // Collinear or duplicate corner: it adds no area, take it off.
            if lies_between(points[prev], points[idx[i]], points[next]) {
                between.push([prev, idx[i], next]);
            }
            idx.remove(i);
        } else if cr > eps && is_ear(points, &idx, i, eps) {
            out.push([prev as u32, idx[i] as u32, next as u32]);
            idx.remove(i);
        } else {
            fails += 1;
            cur = (i + 1) % m;
            if fails > m {
                // No ear anywhere (non-simple input): clip the most convex corner.
                let best = (0..m)
                    .filter_map(|j| {
                        let a = idx[(j + m - 1) % m];
                        let c = idx[(j + 1) % m];
                        let cr = cross2(points[a], points[idx[j]], points[c]);
                        (cr > eps).then_some((cr, j))
                    })
                    .max_by(|x, y| x.0.total_cmp(&y.0));
                match best {
                    Some((_, j)) => {
                        let a = idx[(j + m - 1) % m];
                        let c = idx[(j + 1) % m];
                        out.push([a as u32, idx[j] as u32, c as u32]);
                        idx.remove(j);
                        fails = 0;
                        cur = if j == 0 { idx.len() - 1 } else { j - 1 };
                    }
                    None => break,
                }
            }
            continue;
        }
        fails = 0;
        cur = if i == 0 { idx.len() - 1 } else { i - 1 };
    }
    if idx.len() == 3 && cross2(points[idx[0]], points[idx[1]], points[idx[2]]) > eps {
        out.push([idx[0] as u32, idx[1] as u32, idx[2] as u32]);
    }
    put_between(&mut out, &between);
    out
}

/// Whether `b`, which is on the line through `a` and `c`, is between them.
fn lies_between(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let along = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[0] - p[0]) + (q[1] - p[1]) * (r[1] - p[1])
    };
    along(a, b, c) > 0.0 && along(c, b, a) > 0.0
}

/// Puts each corner `[a, b, c]` of `between` back, the last one first: the triangle at the edge
/// from `a` to `c` becomes two that meet in `b`.
fn put_between(triangles: &mut Vec<[u32; 3]>, between: &[[usize; 3]]) {
    if between.is_empty() {
        return;
    }
    let edge = |t: [u32; 3], k: usize| (t[k], t[(k + 1) % 3]);
    let mut at: FxHashMap<(u32, u32), usize> = FxHashMap::default();
    for (i, &t) in triangles.iter().enumerate() {
        for k in 0..3 {
            at.insert(edge(t, k), i);
        }
    }
    for &[a, b, c] in between.iter().rev() {
        let (a, b, c) = (a as u32, b as u32, c as u32);
        let Some(&i) = at.get(&(a, c)) else { continue };
        let Some(&apex) = triangles[i].iter().find(|&&v| v != a && v != c) else {
            continue;
        };
        let (first, second) = ([a, b, apex], [b, c, apex]);
        let j = triangles.len();
        triangles[i] = first;
        triangles.push(second);
        at.remove(&(a, c));
        for k in 0..3 {
            at.insert(edge(first, k), i);
            at.insert(edge(second, k), j);
        }
    }
}

/// Twice the signed area (positive for counter-clockwise).
fn shoelace2(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
}

/// z component of (b - a) x (c - a): positive when a, b, c turn counter-clockwise.
fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// True when corner `i` of the ring is an ear: no other ring vertex lies in its triangle.
fn is_ear(points: &[[f64; 2]], idx: &[usize], i: usize, eps: f64) -> bool {
    let m = idx.len();
    let prev_pos = (i + m - 1) % m;
    let next_pos = (i + 1) % m;
    let a = points[idx[prev_pos]];
    let b = points[idx[i]];
    let c = points[idx[next_pos]];
    idx.iter().enumerate().all(|(k, &j)| {
        if k == i || k == prev_pos || k == next_pos {
            return true;
        }
        let p = points[j];
        if p == a || p == b || p == c {
            return true;
        }
        !in_triangle(p, a, b, c, eps)
    })
}

/// Closed containment in the counter-clockwise triangle (a, b, c).
fn in_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2], eps: f64) -> bool {
    cross2(a, b, p) >= -eps && cross2(b, c, p) >= -eps && cross2(c, a, p) >= -eps
}

/// Most corners of a face with holes that is triangulated as one ring: the time for it grows faster
/// than their square.
const MAX_RING: usize = 2000;

/// Triangles of a polygon without its holes, counter-clockwise; the corners are counted through the
/// outline first and then through each hole. Every side of the outline and of the holes is the side
/// of a triangle. None when that cannot be, as when a hole touches the outline or another hole.
fn triangulate_with_holes(outline: &[[f64; 2]], holes: &[Vec<[f64; 2]>]) -> Option<Vec<[u32; 3]>> {
    let points: Vec<[f64; 2]> = outline
        .iter()
        .chain(holes.iter().flatten())
        .copied()
        .collect();
    if points.len() > MAX_RING || points.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    // The corners of a loop that starts at `first`, turned counter-clockwise or clockwise.
    let ring_of = |loop_: &[[f64; 2]], first: usize, left: bool| {
        let mut ring: Vec<usize> = (first..first + loop_.len()).collect();
        if (shoelace2(loop_) > 0.0) != left {
            ring.reverse();
        }
        ring
    };
    let mut ring = ring_of(outline, 0, true);
    let mut first = outline.len();
    let mut left: Vec<Vec<usize>> = Vec::new();
    for hole in holes {
        left.push(ring_of(hole, first, false));
        first += hole.len();
    }
    let loops: Vec<Vec<usize>> = left.iter().chain([&ring]).cloned().collect();
    // Each hole is joined to the ring by a cut from its corner farthest to the right to a corner in
    // sight, those farthest to the right first, so that nothing but the ring is on their right.
    let rightmost = |hole: &[usize]| {
        let far = |&a: &usize, &b: &usize| points[hole[a]][0].total_cmp(&points[hole[b]][0]);
        (0..hole.len()).max_by(far)
    };
    left.sort_by(|a, b| {
        let x = |hole: &[usize]| rightmost(hole).map_or(f64::MIN, |k| points[hole[k]][0]);
        x(b).total_cmp(&x(a))
    });
    for k in 0..left.len() {
        let start = rightmost(&left[k])?;
        let from = points[left[k][start]];
        let to = in_sight(&points, &ring, &left[k..], from)?;
        let mut more: Vec<usize> = left[k].clone();
        more.rotate_left(start);
        more.push(more[0]);
        more.push(ring[to]);
        ring.splice(to + 1..to + 1, more);
    }
    let corners: Vec<[f64; 2]> = ring.iter().map(|&i| points[i]).collect();
    let tris = triangulate_polygon(&corners);
    let area: f64 = tris
        .iter()
        .map(|t| {
            cross2(
                corners[t[0] as usize],
                corners[t[1] as usize],
                corners[t[2] as usize],
            )
        })
        .sum();
    let whole = shoelace2(outline).abs();
    let gone: f64 = holes.iter().map(|hole| shoelace2(hole).abs()).sum();
    if (area - (whole - gone)).abs() > 1e-9 * whole {
        return None;
    }
    let tris: Vec<[u32; 3]> = tris
        .iter()
        .map(|t| t.map(|k| ring[k as usize] as u32))
        .collect();
    let used: FxHashSet<(u32, u32)> = tris.iter().flat_map(|t| sides(*t)).collect();
    let all_used = loops.iter().all(|loop_| {
        let next = loop_.iter().cycle().skip(1);
        let mut pairs = loop_.iter().zip(next);
        pairs.all(|(&a, &b)| used.contains(&(a as u32, b as u32)))
    });
    all_used.then_some(tris)
}

/// The position in the counter-clockwise `ring` of the corner nearest to `from` that can be reached
/// inside of the ring without touching a side of it or of the `holes`.
fn in_sight(
    points: &[[f64; 2]],
    ring: &[usize],
    holes: &[Vec<usize>],
    from: [f64; 2],
) -> Option<usize> {
    let away = |k: usize| {
        let p = points[ring[k]];
        (p[0] - from[0]).hypot(p[1] - from[1])
    };
    let mut nearest: Vec<usize> = (0..ring.len()).collect();
    nearest.sort_by(|&a, &b| away(a).total_cmp(&away(b)));
    let loops = || holes.iter().map(Vec::as_slice).chain([ring]);
    nearest.into_iter().find(|&k| {
        let n = ring.len();
        let (before, at, after) = (
            points[ring[(k + n - 1) % n]],
            points[ring[k]],
            points[ring[(k + 1) % n]],
        );
        // Between the two sides that meet there, on the inside.
        let (one, other) = (
            cross2(before, at, from) > 0.0,
            cross2(at, after, from) > 0.0,
        );
        let inside = match cross2(before, at, after) >= 0.0 {
            true => one && other,
            false => one || other,
        };
        inside
            && loops().all(|loop_| {
                let next = loop_.iter().cycle().skip(1);
                loop_.iter().zip(next).all(|(&a, &b)| {
                    let (a, b) = (points[a], points[b]);
                    let ends = [a, b].iter().any(|p| *p == at || *p == from);
                    ends || !touch(from, at, a, b)
                })
            })
    })
}

/// Whether two segments have a point in common.
fn touch(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let apart = |p, q, r, s| {
        let (x, y) = (cross2(p, q, r), cross2(p, q, s));
        (x > 0.0 && y > 0.0) || (x < 0.0 && y < 0.0)
    };
    let beside = |k: usize| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]);
    !(apart(a, b, c, d) || apart(c, d, a, b) || beside(0) || beside(1))
}

/// The axis plane most perpendicular to the Newell normal of a planar loop: the axis across it, and
/// whether the normal points against that. None for a loop without an area.
fn facing(pts: &[Vec3]) -> Option<(usize, bool)> {
    if pts.len() < 3 {
        return None;
    }
    let nrm = newell(pts);
    let len2 = dot(nrm, nrm);
    if len2 <= 0.0 || !len2.is_finite() {
        return None;
    }
    let k = (0..3).max_by(|&a, &b| nrm[a].abs().total_cmp(&nrm[b].abs()))?;
    Some((k, nrm[k] < 0.0))
}

/// The points as seen from `from`, without their coordinate along axis `k`, so that they turn as
/// seen against it.
fn projected(pts: &[Vec3], from: Vec3, k: usize) -> Vec<[f64; 2]> {
    pts.iter()
        .map(|p| sub(*p, from))
        .map(|p| [p[(k + 1) % 3], p[(k + 2) % 3]])
        .collect()
}

/// The flat face between an outer loop and the loops of its holes (v0.5.0), which turns the way that
/// the outer loop does. Its corners are those of the loops and no others. None when the holes do not
/// lie apart from each other inside of the outer loop.
pub(crate) fn face_with_holes(outer: &[Vec3], inner: &[Vec<Vec3>]) -> Option<Mesh> {
    let (k, against) = facing(outer)?;
    let from = outer[0];
    let holes = inner.iter().map(|hole| projected(hole, from, k));
    let holes: Vec<Vec<[f64; 2]>> = holes.collect();
    let mut triangles = triangulate_with_holes(&projected(outer, from, k), &holes)?;
    if against {
        triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Some(Mesh {
        positions: outer
            .iter()
            .chain(inner.iter().flatten())
            .copied()
            .collect(),
        triangles,
    })
}

/// Triangles of a planar 3D loop, which turn the way that the loop does, seen along its Newell
/// normal. The loop is projected onto the axis plane most perpendicular to that normal. Fewer than
/// 3 points, zero area and non-finite input give an empty result.
pub(crate) fn loop_triangles(pts: &[Vec3]) -> Vec<[u32; 3]> {
    let Some((k, against)) = facing(pts) else {
        return Vec::new();
    };
    let mut tris = triangulate_polygon(&projected(pts, pts[0], k));
    // They are counter-clockwise in the projection. The loop is clockwise there when its normal
    // points the other way; then all of them are turned round. The normal of a single triangle
    // would not tell: that of a thin one is nothing but the rounding of its corners.
    if against {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    tris
}

/// Newell normal of a closed loop (not normalised), whose corners are taken as seen from the first.
fn newell(pts: &[Vec3]) -> Vec3 {
    let mut n = [0.0; 3];
    let seen = pts.iter().map(|p| sub(*p, pts[0]));
    for (a, b) in seen.clone().zip(seen.cycle().skip(1)) {
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}
