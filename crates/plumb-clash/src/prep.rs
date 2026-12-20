//! Per-mesh preprocessing and mesh-level queries: containment, intersection
//! and surface distance. Malformed input (bad indices, non-finite positions)
//! is skipped rather than causing a panic.
//!
//! Every [`Prep`] carries a bounding-volume hierarchy over its triangles.
//! Intersection and distance walk pairs of hierarchy nodes, pruning pairs whose
//! boxes are too far apart; containment casts rays through the hierarchy.

use crate::bvh::{Bvh, Node};
use crate::prim::{body_distance, finite, tri_finite, witness, Body, EPS};
use plumb_math::{cross, dot, normalize, sub, Aabb, Mesh, Vec3};
use std::cell::RefCell;
use std::rc::Rc;

/// Sanitised triangle data of one mesh, prepared once for repeated queries.
pub(crate) struct Prep {
    /// Bounding box over all finite positions of the mesh (as `Mesh::aabb`).
    pub(crate) aabb: Aabb,
    /// Triangles whose indices and vertices are valid.
    pub(crate) tris: Vec<[Vec3; 3]>,
    /// Classified body of each entry of `tris`.
    pub(crate) bodies: Vec<Body>,
    /// Bounding box of each entry of `tris`.
    pub(crate) boxes: Vec<Aabb>,
    /// Unique vertices referenced by valid triangles.
    pub(crate) verts: Vec<Vec3>,
    /// Hierarchy over `boxes`; its root is node 0.
    pub(crate) bvh: Bvh,
}

impl Prep {
    /// Prepares a mesh. Returns `None` if it has no valid triangle.
    pub(crate) fn from_mesh(mesh: &Mesh) -> Option<Prep> {
        let mut aabb = Aabb::empty();
        for p in &mesh.positions {
            if finite(*p) {
                aabb.expand(*p);
            }
        }
        let mut tris = Vec::new();
        let mut used: Vec<usize> = Vec::new();
        for t in &mesh.triangles {
            let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx.iter().any(|&i| i >= mesh.positions.len()) {
                continue;
            }
            let v = [
                mesh.positions[idx[0]],
                mesh.positions[idx[1]],
                mesh.positions[idx[2]],
            ];
            if !tri_finite(&v) {
                continue;
            }
            tris.push(v);
            used.extend_from_slice(&idx);
        }
        if tris.is_empty() {
            return None;
        }
        used.sort_unstable();
        used.dedup();
        let verts = used.iter().map(|&i| mesh.positions[i]).collect();
        let bodies = tris.iter().map(Body::of).collect();
        let boxes: Vec<Aabb> = tris.iter().map(|t| Aabb::from_points(t)).collect();
        let bvh = Bvh::build(&boxes);
        Some(Prep {
            aabb,
            tris,
            bodies,
            boxes,
            verts,
            bvh,
        })
    }
}

/// Tolerance-inflated closed overlap of two boxes.
pub(crate) fn overlaps_eps(a: &Aabb, b: &Aabb) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] + EPS && b.min[k] <= a.max[k] + EPS)
}

/// True if `p` lies in `b` up to the tolerance `EPS`.
fn within_eps(p: Vec3, b: &Aabb) -> bool {
    (0..3).all(|k| p[k] >= b.min[k] - EPS && p[k] <= b.max[k] + EPS)
}

/// Picks the axis along which the box minima are most spread out.
pub(crate) fn best_axis<'a>(boxes: impl Iterator<Item = &'a Aabb>) -> usize {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for b in boxes {
        for k in 0..3 {
            lo[k] = lo[k].min(b.min[k]);
            hi[k] = hi[k].max(b.min[k]);
        }
    }
    let spread = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut best = 0;
    for k in 1..3 {
        if spread[k] > spread[best] {
            best = k;
        }
    }
    best
}

/// Ray directions used by the parity test. None is axis-aligned; the
/// alternatives are used only if the primary ray grazes an edge or vertex.
fn ray_dirs() -> [Vec3; 3] {
    [
        normalize([1.0, 0.3713, 0.1927]),
        normalize([-0.4417, 0.8123, -0.3761]),
        normalize([0.2339, -0.5507, 0.7993]),
    ]
}

/// Slack added to every box when a ray is tested against it, so that a ray
/// which only touches a triangle within the Möller-Trumbore tolerance is not
/// culled by the hierarchy.
const RAY_MARGIN: f64 = 1e-7;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RayHit {
    Miss,
    Crossing,
    Ambiguous,
}

/// Möller-Trumbore ray/triangle test for a ray from `o` along unit `d`.
fn ray_hit(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> RayHit {
    const TOL: f64 = 1e-9;
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return RayHit::Miss;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, h) * inv;
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    let dist = dot(e2, q) * inv;
    let w = 1.0 - u - v;
    if u < -TOL || v < -TOL || w < -TOL || dist < -TOL {
        return RayHit::Miss;
    }
    if u.abs() <= TOL || v.abs() <= TOL || w.abs() <= TOL || dist.abs() <= TOL {
        return RayHit::Ambiguous;
    }
    RayHit::Crossing
}

/// True if the forward ray `o + t * d` (`t >= 0`), given by `inv = 1 / d`,
/// meets the box `b` inflated by `RAY_MARGIN`.
fn ray_box(o: Vec3, inv: Vec3, b: &Aabb) -> bool {
    let mut t0 = 0.0_f64;
    let mut t1 = f64::INFINITY;
    for k in 0..3 {
        let a = (b.min[k] - RAY_MARGIN - o[k]) * inv[k];
        let c = (b.max[k] + RAY_MARGIN - o[k]) * inv[k];
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
    }
    t0 <= t1
}

/// Counts ray crossings of the triangles of `prep` that the ray can reach;
/// `ambiguous` is set if any crossing grazes an edge, a vertex or the origin.
fn cast(o: Vec3, d: Vec3, prep: &Prep) -> (usize, bool) {
    let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
    let nodes = &prep.bvh.nodes;
    // Depth-first walk. The tree is balanced, so its depth is at most about
    // log2(triangle count) and 64 stack slots are more than enough.
    let mut stack = [0usize; 64];
    let mut sp = 1;
    let mut count = 0;
    let mut ambiguous = false;
    while sp > 0 {
        sp -= 1;
        let idx = stack[sp];
        let node: &Node = &nodes[idx];
        if !ray_box(o, inv, &node.bounds) {
            continue;
        }
        if node.is_leaf() {
            for &t in prep.bvh.leaf(node) {
                match ray_hit(o, d, &prep.tris[t as usize]) {
                    RayHit::Crossing => count += 1,
                    RayHit::Miss => {}
                    RayHit::Ambiguous => ambiguous = true,
                }
            }
        } else {
            stack[sp] = idx + 1;
            stack[sp + 1] = node.right as usize;
            sp += 2;
        }
    }
    (count, ambiguous)
}

/// Parity-of-crossings containment test. Non-finite points are outside.
pub(crate) fn point_in(p: Vec3, prep: &Prep) -> bool {
    if !finite(p) {
        return false;
    }
    let mut primary = false;
    for (k, d) in ray_dirs().iter().enumerate() {
        let (count, ambiguous) = cast(p, *d, prep);
        if k == 0 {
            primary = count % 2 == 1;
        }
        if !ambiguous {
            return count % 2 == 1;
        }
    }
    primary
}

/// True if `na` (in `a`) and `nb` (in `b`) have a pair of triangles that
/// intersect, walking only node pairs whose boxes overlap.
fn nodes_intersect(a: &Prep, b: &Prep, na: usize, nb: usize) -> bool {
    let (x, y) = (&a.bvh.nodes[na], &b.bvh.nodes[nb]);
    if !overlaps_eps(&x.bounds, &y.bounds) {
        return false;
    }
    if x.is_leaf() && y.is_leaf() {
        for &i in a.bvh.leaf(x) {
            let i = i as usize;
            for &j in b.bvh.leaf(y) {
                let j = j as usize;
                if overlaps_eps(&a.boxes[i], &b.boxes[j])
                    && witness(&a.bodies[i], &b.bodies[j]).is_some()
                {
                    return true;
                }
            }
        }
        return false;
    }
    if split_a(x, y) {
        nodes_intersect(a, b, na + 1, nb) || nodes_intersect(a, b, x.right as usize, nb)
    } else {
        nodes_intersect(a, b, na, nb + 1) || nodes_intersect(a, b, na, y.right as usize)
    }
}

/// Which side of a node pair to split next: the inner one, or the larger one
/// when both are inner.
fn split_a(x: &Node, y: &Node) -> bool {
    if x.is_leaf() {
        false
    } else if y.is_leaf() {
        true
    } else {
        x.size >= y.size
    }
}

/// True if the surfaces of `a` and `b` intersect, or a vertex of one lies
/// inside the other.
pub(crate) fn prepared_intersect(a: &Prep, b: &Prep) -> bool {
    if !overlaps_eps(&a.aabb, &b.aabb) {
        return false;
    }
    if nodes_intersect(a, b, 0, 0) {
        return true;
    }
    a.verts
        .iter()
        .any(|&p| within_eps(p, &b.aabb) && point_in(p, b))
        || b.verts
            .iter()
            .any(|&p| within_eps(p, &a.aabb) && point_in(p, a))
}

/// Best pair found so far: distance, triangle indices (in `a` and `b`) and the
/// closest points on each.
#[derive(Clone, Copy)]
struct Best {
    d: f64,
    i: usize,
    j: usize,
    p: Vec3,
    q: Vec3,
}

/// Branch-and-bound state for the surface distance of two hierarchies.
struct Search<'s> {
    a: &'s Prep,
    b: &'s Prep,
    /// Only distances strictly below this are reported.
    max: f64,
    best: Option<Best>,
}

impl Search<'_> {
    /// True if no pair whose boxes are at distance `lb` can improve the result.
    /// Equal distances are kept so that ties resolve to the smallest index pair.
    fn prune(&self, lb: f64) -> bool {
        lb >= self.max || self.best.is_some_and(|b| lb > b.d)
    }

    /// Offers a triangle pair. Returns true when the search can stop, which
    /// happens on contact (distance 0).
    fn offer(&mut self, d: f64, i: usize, j: usize, p: Vec3, q: Vec3) -> bool {
        if d.is_nan() || d >= self.max {
            return false;
        }
        let better = match self.best {
            None => true,
            Some(b) => d < b.d || (d == b.d && (i, j) < (b.i, b.j)),
        };
        if better {
            self.best = Some(Best { d, i, j, p, q });
        }
        d <= 0.0
    }

    /// Visits the node pair `(na, nb)`. Returns true when the search can stop.
    fn visit(&mut self, na: usize, nb: usize) -> bool {
        let (a, b) = (self.a, self.b);
        let (x, y) = (&a.bvh.nodes[na], &b.bvh.nodes[nb]);
        if self.prune(x.bounds.distance(&y.bounds)) {
            return false;
        }
        if x.is_leaf() && y.is_leaf() {
            for &i in a.bvh.leaf(x) {
                let i = i as usize;
                for &j in b.bvh.leaf(y) {
                    let j = j as usize;
                    if self.prune(a.boxes[i].distance(&b.boxes[j])) {
                        continue;
                    }
                    let (d, p, q) = body_distance(&a.bodies[i], &b.bodies[j]);
                    if self.offer(d, i, j, p, q) {
                        return true;
                    }
                }
            }
            return false;
        }
        // Visit the child nearer to the other node first.
        if split_a(x, y) {
            let (l, r) = (na + 1, x.right as usize);
            let dl = a.bvh.nodes[l].bounds.distance(&y.bounds);
            let dr = a.bvh.nodes[r].bounds.distance(&y.bounds);
            let (first, second) = if dl <= dr { (l, r) } else { (r, l) };
            self.visit(first, nb) || self.visit(second, nb)
        } else {
            let (l, r) = (nb + 1, y.right as usize);
            let dl = b.bvh.nodes[l].bounds.distance(&x.bounds);
            let dr = b.bvh.nodes[r].bounds.distance(&x.bounds);
            let (first, second) = if dl <= dr { (l, r) } else { (r, l) };
            self.visit(na, first) || self.visit(na, second)
        }
    }
}

/// Minimum surface distance below `max`, with closest points, or `None`.
/// Deterministic: a sequential walk, ties broken by the smallest triangle
/// index pair.
pub(crate) fn prepared_distance(a: &Prep, b: &Prep, max: f64) -> Option<(f64, Vec3, Vec3)> {
    if max.is_nan() || max <= 0.0 {
        return None;
    }
    if a.aabb.distance(&b.aabb) >= max {
        return None;
    }
    let mut search = Search {
        a,
        b,
        max,
        best: None,
    };
    search.visit(0, 0);
    search.best.map(|s| (s.d, s.p, s.q))
}

/// Meshes with at most this many triangles are prepared on every
/// `point_in_mesh` call; larger ones go through the cache.
const SMALL_MESH: usize = 1024;

/// Cache entries kept per thread.
const CACHE_SLOTS: usize = 2;

/// Entries of a mesh's buffers hashed to recognise it again.
const SAMPLES: usize = 512;

/// Identity of a mesh for the containment cache: buffer addresses, lengths
/// and a hash of evenly spaced entries.
#[derive(Clone, Copy, PartialEq, Eq)]
struct MeshKey {
    pos: usize,
    npos: usize,
    tri: usize,
    ntri: usize,
    sample: u64,
}

fn mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0000_0100_0000_01B3).rotate_left(29)
}

fn mesh_key(mesh: &Mesh) -> MeshKey {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let (np, nt) = (mesh.positions.len(), mesh.triangles.len());
    for k in 0..SAMPLES.min(np) {
        let p = mesh.positions[k * np / SAMPLES.min(np)];
        for c in p {
            h = mix(h, c.to_bits());
        }
    }
    for k in 0..SAMPLES.min(nt) {
        let t = mesh.triangles[k * nt / SAMPLES.min(nt)];
        for c in t {
            h = mix(h, u64::from(c));
        }
    }
    MeshKey {
        pos: mesh.positions.as_ptr() as usize,
        npos: np,
        tri: mesh.triangles.as_ptr() as usize,
        ntri: nt,
        sample: h,
    }
}

thread_local! {
    static CACHE: RefCell<Vec<(MeshKey, Rc<Prep>)>> = const { RefCell::new(Vec::new()) };
}

/// Prepared data for `mesh`, reused across calls on the same thread when the
/// mesh looks unchanged. See [`mesh_key`] for what "unchanged" means.
pub(crate) fn cached_prep(mesh: &Mesh) -> Option<Rc<Prep>> {
    if mesh.triangles.len() <= SMALL_MESH {
        return Prep::from_mesh(mesh).map(Rc::new);
    }
    let key = mesh_key(mesh);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, p)) = cache.iter().find(|(k, _)| *k == key) {
            return Some(Rc::clone(p));
        }
        let p = Rc::new(Prep::from_mesh(mesh)?);
        if cache.len() >= CACHE_SLOTS {
            cache.remove(0);
        }
        cache.push((key, Rc::clone(&p)));
        Some(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Aabb {
        Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        }
    }

    #[test]
    fn point_in_box_inside_outside() {
        let p = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        assert!(point_in([0.5, 0.5, 0.5], &p));
        assert!(point_in([0.1, 0.9, 0.2], &p));
        assert!(!point_in([1.5, 0.5, 0.5], &p));
        assert!(!point_in([-0.1, 0.5, 0.5], &p));
        assert!(!point_in([f64::NAN, 0.5, 0.5], &p));
    }

    #[test]
    fn ray_grazing_vertex_falls_back_without_panic() {
        // Point on the line through a box vertex along the primary direction.
        let p = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        let _ = point_in([0.0, 0.0, 0.0], &p);
        let _ = point_in([1.0, 1.0, 1.0], &p);
    }

    #[test]
    fn from_mesh_skips_bad_indices() {
        let mesh = Mesh {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2], [0, 1, 7]],
        };
        let p = Prep::from_mesh(&mesh).unwrap();
        assert_eq!(p.tris.len(), 1);
        assert_eq!(p.verts.len(), 3);
    }

    #[test]
    fn from_mesh_skips_non_finite() {
        let mesh = Mesh {
            positions: vec![
                [0.0; 3],
                [f64::NAN, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        };
        let p = Prep::from_mesh(&mesh).unwrap();
        assert_eq!(p.tris.len(), 1);
    }

    #[test]
    fn from_mesh_none_when_no_valid_triangle() {
        assert!(Prep::from_mesh(&Mesh::new()).is_none());
        let mesh = Mesh {
            positions: vec![[0.0; 3]],
            triangles: vec![[0, 0, 5]],
        };
        assert!(Prep::from_mesh(&mesh).is_none());
    }

    #[test]
    fn mesh_containment_via_prepared() {
        let outer = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        let inner = Prep::from_mesh(&Mesh::box_mesh(&Aabb {
            min: [0.2; 3],
            max: [0.4; 3],
        }))
        .unwrap();
        assert!(prepared_intersect(&outer, &inner));
        assert!(prepared_intersect(&inner, &outer));
    }

    #[test]
    fn best_axis_picks_spread_axis() {
        let boxes = [
            Aabb {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 1.0, 1.0],
            },
            Aabb {
                min: [0.0, 5.0, 0.0],
                max: [1.0, 6.0, 1.0],
            },
        ];
        assert_eq!(best_axis(boxes.iter()), 1);
    }
}
