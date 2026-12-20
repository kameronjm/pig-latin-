//! Polygon triangulation: ear clipping in 2D, and planar 3D loops projected onto an axis plane.

use plumb_math::{cross, dot, sub, Vec3};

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
/// Either input orientation is accepted. Duplicate and collinear points are dropped
/// silently. Returned indices refer to `points`. Fewer than 3 points, zero area or
/// non-finite coordinates give an empty result. Malformed (self-intersecting) input
/// never panics: the output then covers part of the polygon.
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
    let mut cur = 0usize;
    let mut fails = 0usize;
    while idx.len() > 3 {
        let m = idx.len();
        let i = cur % m;
        let prev = idx[(i + m - 1) % m];
        let next = idx[(i + 1) % m];
        let cr = cross2(points[prev], points[idx[i]], points[next]);
        if cr.abs() <= eps {
            // Collinear or duplicate corner: it adds no area, drop it.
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
    out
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

/// Triangles of a planar 3D loop, each with a normal pointing the same way as the loop's
/// Newell normal. The loop is projected onto the axis plane most perpendicular to that
/// normal. Fewer than 3 points, zero area and non-finite input give an empty result.
pub(crate) fn loop_triangles(pts: &[Vec3]) -> Vec<[u32; 3]> {
    if pts.len() < 3 {
        return Vec::new();
    }
    let nrm = newell(pts);
    let len2 = dot(nrm, nrm);
    if len2 <= 0.0 || !len2.is_finite() {
        return Vec::new();
    }
    let k = (0..3)
        .max_by(|&a, &b| nrm[a].abs().total_cmp(&nrm[b].abs()))
        .unwrap_or(2);
    let proj: Vec<[f64; 2]> = pts
        .iter()
        .map(|p| match k {
            0 => [p[1], p[2]],
            1 => [p[2], p[0]],
            _ => [p[0], p[1]],
        })
        .collect();
    let mut tris = triangulate_polygon(&proj);
    for t in tris.iter_mut() {
        let a = pts[t[0] as usize];
        let b = pts[t[1] as usize];
        let c = pts[t[2] as usize];
        if dot(cross(sub(b, a), sub(c, a)), nrm) < 0.0 {
            t.swap(1, 2);
        }
    }
    tris
}

/// Newell normal of a closed loop (not normalised).
fn newell(pts: &[Vec3]) -> Vec3 {
    let mut n = [0.0; 3];
    for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}
