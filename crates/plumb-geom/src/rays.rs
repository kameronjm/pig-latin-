//! Whether a point is inside a closed surface (v0.5.0).

use crate::flat::{centroid, Boxed, Tri};
use plumb_math::{cross, dot, length, lerp, sub, Aabb, Vec3};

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
/// Most triangles in a leaf of a `Tree`.
const LEAF: usize = 8;

/// Triangles in a tree of boxes, so that a segment looks only at those that it comes near.
pub(crate) struct Tree {
    tris: Vec<Boxed<Tri>>,
    /// Each node before those below it.
    nodes: Vec<Node>,
}

/// A box around the triangles `first..last`; those of a leaf are looked at one by one.
struct Node {
    bounds: Aabb,
    first: usize,
    last: usize,
    /// The first node after this one and all below it.
    next: usize,
}

impl Tree {
    pub(crate) fn new(mut tris: Vec<Boxed<Tri>>) -> Tree {
        let mut nodes = Vec::new();
        grow(&mut tris, 0, &mut nodes);
        Tree { tris, nodes }
    }
}

/// Adds the nodes of `tris`, which start at `first`, and puts the triangles in the order of these.
fn grow(tris: &mut [Boxed<Tri>], first: usize, nodes: &mut Vec<Node>) {
    let bounds = tris
        .iter()
        .fold(Aabb::empty(), |all, t| all.union(&t.bounds));
    let at = nodes.len();
    nodes.push(Node {
        bounds,
        first,
        last: first + tris.len(),
        next: 0,
    });
    if tris.len() > LEAF {
        let wide = |k: usize| bounds.max[k] - bounds.min[k];
        let axis = (0..3).fold(0, |a, k| if wide(k) > wide(a) { k } else { a });
        let half = tris.len() / 2;
        let middle = |t: &Boxed<Tri>| t.bounds.min[axis] + t.bounds.max[axis];
        tris.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
        let (left, right) = tris.split_at_mut(half);
        grow(left, first, nodes);
        grow(right, first + half, nodes);
    }
    nodes[at].next = nodes.len();
}

/// The segment p + t dir, 0 < t < `end`.
struct Segment {
    p: Vec3,
    dir: Vec3,
    inv: Vec3,
    end: f64,
}

impl Segment {
    fn new(p: Vec3, dir: Vec3, end: f64) -> Segment {
        let inv = dir.map(|d| if d == 0.0 { 0.0 } else { 1.0 / d });
        Segment { p, dir, inv, end }
    }

    /// Whether the segment misses a box.
    fn misses(&self, Aabb { min: lo, max: hi }: &Aabb) -> bool {
        let (mut enter, mut exit) = (0.0_f64, self.end);
        for k in 0..3 {
            if self.dir[k] == 0.0 {
                if self.p[k] < lo[k] || self.p[k] > hi[k] {
                    return true;
                }
                continue;
            }
            let t1 = (lo[k] - self.p[k]) * self.inv[k];
            let t2 = (hi[k] - self.p[k]) * self.inv[k];
            enter = enter.max(t1.min(t2));
            exit = exit.min(t1.max(t2));
        }
        exit < enter - GRAZE
    }

    /// Whether the segment crosses a triangle; None if it touches an edge or a corner, or starts
    /// or ends on the triangle.
    fn crosses(&self, b: &Boxed<Tri>) -> Option<bool> {
        if self.misses(&b.bounds) {
            return Some(false);
        }
        let t = &b.shape;
        let e1 = sub(t[1], t[0]);
        let e2 = sub(t[2], t[0]);
        let h = cross(self.dir, e2);
        let det = dot(e1, h);
        // Parallel to the triangle (the test avoids square roots): no crossing.
        if det * det <= 1e-24 * dot(e1, e1) * dot(e2, e2) {
            return Some(false);
        }
        let inv_det = 1.0 / det;
        let s = sub(self.p, t[0]);
        let u = dot(s, h) * inv_det;
        let q = cross(s, e1);
        let v = dot(self.dir, q) * inv_det;
        let w = 1.0 - u - v;
        let along = dot(e2, q) * inv_det;
        let on_it = u >= -GRAZE && v >= -GRAZE && w >= -GRAZE;
        let near_edge = u.abs() < GRAZE || v.abs() < GRAZE || w.abs() < GRAZE;
        let at_start = along.abs() <= GRAZE;
        let at_end = (along - self.end).abs() <= GRAZE;
        if on_it && (at_start || at_end || (near_edge && along > 0.0)) {
            return None;
        }
        let through = u >= 0.0 && v >= 0.0 && w >= 0.0;
        Some(through && along > GRAZE && along < self.end - GRAZE)
    }
}

/// The number of triangles that a segment crosses; None if one of them does not tell.
fn crossings(segment: &Segment, tree: &Tree) -> Option<usize> {
    let mut count = 0;
    let mut at = 0;
    while let Some(node) = tree.nodes.get(at) {
        if segment.misses(&node.bounds) {
            at = node.next;
            continue;
        }
        if node.next == at + 1 {
            for b in &tree.tris[node.first..node.last] {
                count += usize::from(segment.crosses(b)?);
            }
        }
        at += 1;
    }
    Some(count)
}

/// Whether a piece of a face, which the body does not cross, is inside the body. Two places of it
/// are judged from two known points each. When these four do not agree, because the body has an
/// edge or a thin skin right there, the winding numbers at more places decide together.
pub(crate) fn piece_inside(
    known: &[(Vec3, bool); 2],
    piece: &[Vec3],
    near: &Tree,
    body: &[Boxed<Tri>],
) -> bool {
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
fn agreed(known: &[(Vec3, bool); 2], c: Vec3, near: &Tree) -> Option<bool> {
    let vote = |(p, p_in): (Vec3, bool)| {
        crossings(&Segment::new(p, sub(c, p), 1.0), near).map(|count| p_in != (count % 2 == 1))
    };
    let first = vote(known[0])?;
    (vote(known[1])? == first).then_some(first)
}

/// True if c is inside the closed surface `body`: two rays from c that touch no edge agree on it,
/// or else the winding number decides.
pub(crate) fn inside(c: Vec3, body: &[Boxed<Tri>]) -> bool {
    let mut votes = RAYS.iter().filter_map(|&dir| {
        let ray = Segment::new(c, dir, f64::INFINITY);
        let count: Option<usize> = body.iter().map(|b| ray.crosses(b).map(usize::from)).sum();
        count.map(|count| count % 2 == 1)
    });
    match (votes.next(), votes.next()) {
        (Some(a), Some(b)) if a == b => a,
        _ => winding(c, body) > 0.5,
    }
}

/// How often the surface goes round c: 1 inside a closed outward surface and 0 outside, and close
/// to that when the surface has cracks. It is the sum of the solid angles of all triangles, so it
/// costs more than a ray, but cannot miss one.
fn winding(c: Vec3, body: &[Boxed<Tri>]) -> f64 {
    let angles = body.iter().map(|b| {
        let [p, q, r] = b.shape.map(|corner| sub(corner, c));
        let (lp, lq, lr) = (length(p), length(q), length(r));
        let across = lp * lq * lr + dot(p, q) * lr + dot(q, r) * lp + dot(r, p) * lq;
        dot(p, cross(q, r)).atan2(across)
    });
    angles.sum::<f64>() / std::f64::consts::TAU
}
