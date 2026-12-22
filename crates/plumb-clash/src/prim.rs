//! Triangle, segment and point primitives. Geometry is in metres and every
//! decision uses the absolute tolerance `EPS` (1e-9).
//!
//! A triangle is first classified into a [`Body`]: either a proper triangle
//! with a unit normal, or a degenerate triangle reduced to a segment (a point
//! is a segment whose two ends coincide). Intersection and distance are then
//! computed between bodies.
//!
//! Intersection of two closed convex bodies is non-empty if and only if some
//! boundary point of their intersection lies on an edge of one of them. So
//! `witness` only needs edge-against-triangle tests, which keeps the general,
//! coplanar and degenerate cases in one code path.

use plumb_math::{cross, distance, dot, length, lerp, normalize, scale, sub, Vec3};

/// Geometric tolerance in metres.
pub(crate) const EPS: f64 = 1e-9;

/// True if all three coordinates are finite.
pub(crate) fn finite(p: Vec3) -> bool {
    p.iter().all(|c| c.is_finite())
}

/// True if all three vertices are finite.
pub(crate) fn tri_finite(t: &[Vec3; 3]) -> bool {
    t.iter().all(|p| finite(*p))
}

/// Shape of a triangle after degeneracy classification.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Body {
    /// Non-degenerate triangle with its unit normal.
    Tri { v: [Vec3; 3], n: Vec3 },
    /// Degenerate triangle: a segment, or a point when both ends coincide.
    Seg(Vec3, Vec3),
}

/// The three sides of a triangle, in vertex order.
fn edges_of(v: &[Vec3; 3]) -> [(Vec3, Vec3); 3] {
    [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])]
}

impl Body {
    /// Classifies a finite triangle. Triangles whose height over the longest
    /// side is at most `EPS` become segments (the longest side), and triangles
    /// whose longest side is at most `EPS` become points.
    pub(crate) fn of(t: &[Vec3; 3]) -> Body {
        let mut longest = (t[0], t[0]);
        let mut max_len = -1.0_f64;
        for (p, q) in edges_of(t) {
            let l = distance(p, q);
            if l > max_len {
                max_len = l;
                longest = (p, q);
            }
        }
        if max_len <= EPS {
            return Body::Seg(t[0], t[0]);
        }
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        if length(c) / max_len <= EPS {
            return Body::Seg(longest.0, longest.1);
        }
        Body::Tri {
            v: *t,
            n: normalize(c),
        }
    }

    /// The end points of the body (three for a triangle, two for a segment).
    fn vertices(&self) -> Vec<Vec3> {
        match self {
            Body::Tri { v, .. } => v.to_vec(),
            Body::Seg(p, q) => vec![*p, *q],
        }
    }

    /// The boundary edges of the body (one for a segment).
    fn edges(&self) -> Vec<(Vec3, Vec3)> {
        match self {
            Body::Tri { v, .. } => edges_of(v).to_vec(),
            Body::Seg(p, q) => vec![(*p, *q)],
        }
    }
}

/// Index of the coordinate with the largest magnitude in `n`.
fn dominant(n: Vec3) -> usize {
    let a = [n[0].abs(), n[1].abs(), n[2].abs()];
    if a[0] >= a[1] && a[0] >= a[2] {
        0
    } else if a[1] >= a[2] {
        1
    } else {
        2
    }
}

/// Drops coordinate `k` of `p`.
fn proj(p: Vec3, k: usize) -> [f64; 2] {
    match k {
        0 => [p[1], p[2]],
        1 => [p[0], p[2]],
        _ => [p[0], p[1]],
    }
}

/// Twice the signed area of the 2D triangle `a, b, c`.
fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Signed distance from `x` to the line through `a` and `b`, positive on the
/// left of `a -> b`. `orient` scales with the edge length, so it is divided by
/// the edge length to give a distance. A zero-length edge has no line, so its
/// distance is taken as zero (the caller's bounding-box check then decides).
fn line_dist2(a: [f64; 2], b: [f64; 2], x: [f64; 2]) -> f64 {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len == 0.0 {
        0.0
    } else {
        orient(a, b, x) / len
    }
}

/// Closed 2D point-in-triangle test with tolerance `EPS` (a distance in metres).
fn in_tri2(x: [f64; 2], t: &[[f64; 2]; 3]) -> bool {
    let s = if orient(t[0], t[1], t[2]) < 0.0 {
        -1.0
    } else {
        1.0
    };
    (0..3).all(|i| s * line_dist2(t[i], t[(i + 1) % 3], x) >= -EPS)
}

/// True if the 2D point `x` lies on the closed segment `p q` (tolerance `EPS`,
/// a distance in metres).
fn on_seg2(x: [f64; 2], p: [f64; 2], q: [f64; 2]) -> bool {
    let within = (0..2).all(|k| x[k] >= p[k].min(q[k]) - EPS && x[k] <= p[k].max(q[k]) + EPS);
    within && line_dist2(p, q, x).abs() <= EPS
}

fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// A point of the closed segment `p q` that lies in the plane of triangle `v`
/// (with unit normal `n`), given that both end points are on that plane.
fn coplanar_seg_tri(p: Vec3, q: Vec3, v: &[Vec3; 3], n: Vec3) -> Option<Vec3> {
    let k = dominant(n);
    let t = [proj(v[0], k), proj(v[1], k), proj(v[2], k)];
    let (p2, q2) = (proj(p, k), proj(q, k));
    if in_tri2(p2, &t) {
        return Some(p);
    }
    if in_tri2(q2, &t) {
        return Some(q);
    }
    for i in 0..3 {
        let a2 = t[i];
        let b2 = t[(i + 1) % 3];
        if on_seg2(a2, p2, q2) {
            return Some(v[i]);
        }
        let d = sub2(q2, p2);
        let e = sub2(b2, a2);
        let den = cross2(d, e);
        if den.abs() > 1e-18 {
            let w = sub2(a2, p2);
            let s = cross2(w, e) / den;
            let u = cross2(w, d) / den;
            let range = -1e-12..=1.0 + 1e-12;
            if range.contains(&s) && range.contains(&u) {
                return Some(lerp(p, q, s.clamp(0.0, 1.0)));
            }
        }
    }
    None
}

/// Signed distance from the plane `(v[0], n)` with values within `EPS` set to 0.
fn snap(d: f64) -> f64 {
    if d.abs() <= EPS {
        0.0
    } else {
        d
    }
}

/// A point where the closed segment `p q` meets the closed triangle `v` with
/// unit normal `n`, or `None` if they do not meet.
pub(crate) fn seg_tri(p: Vec3, q: Vec3, v: &[Vec3; 3], n: Vec3) -> Option<Vec3> {
    let dp = snap(dot(n, sub(p, v[0])));
    let dq = snap(dot(n, sub(q, v[0])));
    if (dp > 0.0 && dq > 0.0) || (dp < 0.0 && dq < 0.0) {
        return None;
    }
    if dp == 0.0 && dq == 0.0 {
        return coplanar_seg_tri(p, q, v, n);
    }
    let x = if dp == 0.0 {
        p
    } else if dq == 0.0 {
        q
    } else {
        lerp(p, q, dp / (dp - dq))
    };
    let k = dominant(n);
    let t = [proj(v[0], k), proj(v[1], k), proj(v[2], k)];
    if in_tri2(proj(x, k), &t) {
        Some(x)
    } else {
        None
    }
}

/// Closest points between segments `p1 q1` and `p2 q2` and their distance.
/// Handles degenerate (point) segments. Returns `(c1, c2, distance)`.
pub(crate) fn closest_seg_seg(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3, f64) {
    let d1 = sub(q1, p1);
    let d2 = sub(q2, p2);
    let r = sub(p1, p2);
    let a = dot(d1, d1);
    let e = dot(d2, d2);
    let f = dot(d2, r);
    let (s, t) = if a <= 0.0 && e <= 0.0 {
        (0.0, 0.0)
    } else if a <= 0.0 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = dot(d1, r);
        if e <= 0.0 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = dot(d1, d2);
            let denom = a * e - b * b;
            let mut s = if denom > 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    let c1 = plumb_math::add(p1, scale(d1, s));
    let c2 = plumb_math::add(p2, scale(d2, t));
    (c1, c2, distance(c1, c2))
}

/// Closest point to `p` on the closed segment `a b`.
fn closest_point_on_seg(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = sub(b, a);
    let denom = dot(ab, ab);
    let t = if denom == 0.0 {
        0.0
    } else {
        (dot(sub(p, a), ab) / denom).clamp(0.0, 1.0)
    };
    lerp(a, b, t)
}

/// Closest point on the closed triangle `v` (unit normal `n`) to `p`, and the
/// distance from `p` to it.
pub(crate) fn point_tri(p: Vec3, v: &[Vec3; 3], n: Vec3) -> (Vec3, f64) {
    let d = dot(n, sub(p, v[0]));
    let q = sub(p, scale(n, d));
    let inside = (0..3).all(|i| dot(cross(sub(v[(i + 1) % 3], v[i]), sub(q, v[i])), n) >= 0.0);
    if inside {
        return (q, d.abs());
    }
    let mut best = (v[0], f64::INFINITY);
    for (a, b) in edges_of(v) {
        let c = closest_point_on_seg(p, a, b);
        let dd = distance(p, c);
        if dd < best.1 {
            best = (c, dd);
        }
    }
    (best.0, best.1)
}

/// A point common to two bodies, or `None` if they are disjoint.
pub(crate) fn witness(a: &Body, b: &Body) -> Option<Vec3> {
    match (a, b) {
        (Body::Tri { v: va, n: na }, Body::Tri { v: vb, n: nb }) => {
            for (p, q) in edges_of(va) {
                if let Some(x) = seg_tri(p, q, vb, *nb) {
                    return Some(x);
                }
            }
            for (p, q) in edges_of(vb) {
                if let Some(x) = seg_tri(p, q, va, *na) {
                    return Some(x);
                }
            }
            None
        }
        (Body::Seg(p, q), Body::Tri { v, n }) | (Body::Tri { v, n }, Body::Seg(p, q)) => {
            seg_tri(*p, *q, v, *n)
        }
        (Body::Seg(p1, q1), Body::Seg(p2, q2)) => {
            let (c1, c2, d) = closest_seg_seg(*p1, *q1, *p2, *q2);
            if d <= EPS {
                Some(lerp(c1, c2, 0.5))
            } else {
                None
            }
        }
    }
}

/// Minimum distance between two bodies with closest points on each.
/// Returns `(0, x, x)` with a common point when they intersect.
pub(crate) fn body_distance(a: &Body, b: &Body) -> (f64, Vec3, Vec3) {
    if let Some(x) = witness(a, b) {
        return (0.0, x, x);
    }
    let mut best = (f64::INFINITY, [0.0; 3], [0.0; 3]);
    if let Body::Tri { v, n } = b {
        for p in a.vertices() {
            let (c, d) = point_tri(p, v, *n);
            if d < best.0 {
                best = (d, p, c);
            }
        }
    }
    if let Body::Tri { v, n } = a {
        for p in b.vertices() {
            let (c, d) = point_tri(p, v, *n);
            if d < best.0 {
                best = (d, c, p);
            }
        }
    }
    for (p1, q1) in a.edges() {
        for (p2, q2) in b.edges() {
            let (c1, c2, d) = closest_seg_seg(p1, q1, p2, q2);
            if d < best.0 {
                best = (d, c1, c2);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(a: Vec3, b: Vec3, c: Vec3) -> [Vec3; 3] {
        [a, b, c]
    }

    fn body_of(t: [Vec3; 3]) -> Body {
        Body::of(&t)
    }

    fn hits(t1: [Vec3; 3], t2: [Vec3; 3]) -> bool {
        witness(&body_of(t1), &body_of(t2)).is_some()
    }

    #[test]
    fn classify_proper_triangle_and_degenerate() {
        assert!(matches!(
            body_of(tri([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
            Body::Tri { .. }
        ));
        // Collinear: a segment spanning the extreme points.
        match body_of(tri([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0])) {
            Body::Seg(p, q) => {
                // Longest side is (2,0,0)-(0,0,0), so the ends come in that order.
                assert_eq!(p, [2.0, 0.0, 0.0]);
                assert_eq!(q, [0.0; 3]);
            }
            other => panic!("expected segment, got {other:?}"),
        }
        // All vertices coincide: a point.
        assert!(matches!(
            body_of(tri([1.0; 3], [1.0; 3], [1.0; 3])),
            Body::Seg(_, _)
        ));
        // Sliver thinner than the tolerance is a segment too.
        assert!(matches!(
            body_of(tri([0.0; 3], [1.0, 0.0, 0.0], [0.5, 1e-11, 0.0])),
            Body::Seg(_, _)
        ));
    }

    #[test]
    fn seg_tri_crossing_through_interior() {
        let t = tri([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
        let n = normalize(cross(sub(t[1], t[0]), sub(t[2], t[0])));
        let x = seg_tri([0.5, 0.5, -1.0], [0.5, 0.5, 1.0], &t, n).expect("hit");
        assert!(distance(x, [0.5, 0.5, 0.0]) < 1e-9);
        assert!(seg_tri([3.0, 3.0, -1.0], [3.0, 3.0, 1.0], &t, n).is_none());
        // Parallel above the plane.
        assert!(seg_tri([0.5, 0.5, 1.0], [0.5, 0.5, 2.0], &t, n).is_none());
    }

    #[test]
    fn closest_seg_seg_perpendicular_and_parallel() {
        let (_, _, d) =
            closest_seg_seg([0.0; 3], [1.0, 0.0, 0.0], [0.5, -1.0, 2.0], [0.5, 1.0, 2.0]);
        assert!((d - 2.0).abs() < 1e-12);
        // Parallel, offset in y by 1 and partly overlapping in x.
        let (_, _, d) =
            closest_seg_seg([0.0; 3], [10.0, 0.0, 0.0], [4.0, 1.0, 0.0], [5.0, 1.0, 0.0]);
        assert!((d - 1.0).abs() < 1e-12);
        // Point to segment.
        let (c1, c2, d) = closest_seg_seg(
            [0.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        );
        assert!((d - 2.0).abs() < 1e-12);
        assert_eq!(c1, [0.0, 2.0, 0.0]);
        assert!(distance(c2, [0.0; 3]) < 1e-12);
    }

    #[test]
    fn point_tri_inside_and_edge() {
        let t = tri([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let n = [0.0, 0.0, 1.0];
        let (c, d) = point_tri([0.2, 0.2, 0.5], &t, n);
        assert!((d - 0.5).abs() < 1e-12);
        assert!(distance(c, [0.2, 0.2, 0.0]) < 1e-12);
        let (c, d) = point_tri([1.0, 1.0, 0.0], &t, n);
        assert!((d - (0.5_f64).sqrt()).abs() < 1e-12);
        assert!(distance(c, [0.5, 0.5, 0.0]) < 1e-12);
    }

    #[test]
    fn coplanar_overlap_and_disjoint() {
        let a = tri([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
        let b = tri([1.0, 1.0, 0.0], [3.0, 1.0, 0.0], [1.0, 3.0, 0.0]);
        assert!(hits(a, b));
        let c = tri([5.0, 5.0, 0.0], [6.0, 5.0, 0.0], [5.0, 6.0, 0.0]);
        assert!(!hits(a, c));
    }

    #[test]
    fn degenerate_point_and_segment_against_triangle() {
        let t = tri([0.0; 3], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
        assert!(hits(
            t,
            tri([0.5, 0.5, 0.0], [0.5, 0.5, 0.0], [0.5, 0.5, 0.0])
        ));
        assert!(!hits(
            t,
            tri([0.5, 0.5, 0.1], [0.5, 0.5, 0.1], [0.5, 0.5, 0.1])
        ));
        // Segment lying in the plane crossing the triangle.
        assert!(hits(
            t,
            tri([-1.0, 0.5, 0.0], [3.0, 0.5, 0.0], [-1.0, 0.5, 0.0])
        ));
    }
}
