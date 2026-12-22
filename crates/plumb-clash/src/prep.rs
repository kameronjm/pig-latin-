//! Per-mesh search structure and mesh-level queries: containment, intersection
//! and surface distance. Malformed input (bad indices, non-finite positions)
//! is skipped rather than causing a panic.
//!
//! An [`Index`] holds only a bounding-volume hierarchy over the valid
//! triangles of a mesh (entries are triangle indices of the mesh) and the
//! unique vertex indices they reference. Corners, boxes and bodies of a
//! triangle are computed from the borrowed mesh when a leaf is tested.
//! Intersection and distance walk pairs of hierarchy nodes, pruning pairs whose
//! boxes are too far apart; containment casts rays through the hierarchy.

use crate::bvh::{Bvh, Node, LEAF_SIZE};
use crate::prim::{body_distance, finite, tri_finite, witness, Body, EPS};
use plumb_math::{cross, dot, normalize, sub, Aabb, Mesh, Vec3};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Corners of triangle `t` of `mesh`, or `None` if an index is out of range or
/// a corner is not finite. This is the one validity rule of the engine.
fn valid_corners(mesh: &Mesh, t: &[u32; 3]) -> Option<[Vec3; 3]> {
    let n = mesh.positions.len();
    if t.iter().any(|&i| i as usize >= n) {
        return None;
    }
    let v = [
        mesh.positions[t[0] as usize],
        mesh.positions[t[1] as usize],
        mesh.positions[t[2] as usize],
    ];
    tri_finite(&v).then_some(v)
}

/// Corners of triangle `t` of `mesh`; `t` must be a valid triangle.
fn corners(mesh: &Mesh, t: u32) -> [Vec3; 3] {
    let v = mesh.triangles[t as usize];
    [
        mesh.positions[v[0] as usize],
        mesh.positions[v[1] as usize],
        mesh.positions[v[2] as usize],
    ]
}

/// True if `mesh` has at least one valid triangle.
pub(crate) fn has_valid_tri(mesh: &Mesh) -> bool {
    mesh.triangles
        .iter()
        .any(|t| valid_corners(mesh, t).is_some())
}

/// Bounding box over all finite positions of `mesh` (as `Mesh::aabb`).
pub(crate) fn finite_aabb(mesh: &Mesh) -> Aabb {
    let mut aabb = Aabb::empty();
    for p in &mesh.positions {
        if finite(*p) {
            aabb.expand(*p);
        }
    }
    aabb
}

/// Search structure of one mesh. Built on demand and kept by the engine.
pub(crate) struct Index {
    /// Hierarchy over the valid triangles; its entries are triangle indices of the mesh.
    pub(crate) bvh: Bvh,
    /// Unique vertex indices referenced by valid triangles, ascending.
    verts: Vec<u32>,
    /// Whether the mesh is consistently oriented; computed the first time a containment
    /// test needs it (v0.5.0).
    oriented: OnceLock<bool>,
    /// Whether the mesh has several parts; computed when `several_parts` is first asked (v0.5.0).
    several: OnceLock<bool>,
}

impl Index {
    /// Builds the structure of `mesh`. Returns `None` if it has no valid triangle.
    pub(crate) fn build(mesh: &Mesh) -> Option<Index> {
        assert!(
            mesh.triangles.len() <= u32::MAX as usize,
            "a mesh has at most u32::MAX triangles"
        );
        let mut ids: Vec<u32> = Vec::new();
        let mut boxes: Vec<Aabb> = Vec::new();
        let mut used: Vec<u32> = Vec::new();
        for (i, t) in mesh.triangles.iter().enumerate() {
            if let Some(v) = valid_corners(mesh, t) {
                ids.push(i as u32);
                boxes.push(Aabb::from_points(&v));
                used.extend_from_slice(t);
            }
        }
        if ids.is_empty() {
            return None;
        }
        used.sort_unstable();
        used.dedup();
        used.shrink_to_fit();
        let mut bvh = Bvh::build(&boxes);
        bvh.map_ids(&ids);
        Some(Index {
            bvh,
            verts: used,
            oriented: OnceLock::new(),
            several: OnceLock::new(),
        })
    }

    /// True if `mesh`, the mesh of this index, is consistently oriented. Computed once.
    fn consistent(&self, mesh: &Mesh) -> bool {
        *self.oriented.get_or_init(|| consistently_oriented(mesh))
    }

    /// True if `mesh`, the mesh of this index, has several parts, so that the surface of one can lie
    /// inside of another. Computed once.
    pub(crate) fn several_parts(&self, mesh: &Mesh) -> bool {
        *self.several.get_or_init(|| several_parts(mesh))
    }
}

/// Edge of the grid on which vertex positions are welded, in metres (v0.5.0): a tenth of a
/// micrometre. The grid is absolute, not relative to the size of the mesh, so it does not
/// depend on the units or the scale of the model.
const WELD_GRID: f64 = 1e-7;

/// Largest whole number of grid steps that an f64 index holds exactly (2^53). Beyond it,
/// neighbouring numbers round to the same index (v0.5.0), so the grid cannot tell them apart.
const WELD_STEPS_EXACT: f64 = 9007199254740992.0;

/// Key of one coordinate `c` for welding (v0.5.0): its index on `WELD_GRID`, rounded to the
/// nearest integer, as the bits of that integer. Adding 0.0 turns -0.0 into 0.0, so that a
/// coordinate rounding to zero has one key. Beyond `WELD_STEPS_EXACT` steps (about 9e8 m from
/// the origin) the index is not exact, so the exact bits of `c` are the key instead, under a
/// tag bit that keeps the two kinds of key apart. Then distinct numbers keep distinct keys.
fn weld_key(c: f64) -> u128 {
    let steps = c / WELD_GRID;
    // The test is written so that a NaN also takes the exact branch.
    if steps.abs() < WELD_STEPS_EXACT {
        u128::from((steps.round() + 0.0).to_bits())
    } else {
        (1u128 << 64) | u128::from((c + 0.0).to_bits())
    }
}

/// The edges of the valid triangles that have three different corners, with vertices whose
/// coordinates round to the same weld grid point taken as one: lower id, higher id, true if the
/// triangle uses the edge from the lower to the higher one, and the number of the triangle among
/// these. Sorted, so that the triangles at an edge are next to each other.
fn welded_edges(mesh: &Mesh) -> Vec<(u32, u32, bool, u32)> {
    let mut ids: HashMap<[u128; 3], u32> = HashMap::new();
    let mut edges: Vec<(u32, u32, bool, u32)> = Vec::new();
    let mut count = 0;
    for t in &mesh.triangles {
        let Some(v) = valid_corners(mesh, t) else {
            continue;
        };
        let mut w = [0u32; 3];
        for (slot, p) in w.iter_mut().zip(v) {
            let next = ids.len() as u32;
            *slot = *ids.entry(p.map(weld_key)).or_insert(next);
        }
        if w[0] == w[1] || w[1] == w[2] || w[2] == w[0] {
            continue;
        }
        for (u, x) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
            edges.push((u.min(x), u.max(x), u < x, count));
        }
        count += 1;
    }
    edges.sort_unstable();
    edges
}

/// True if every edge used by the valid triangles is used as often in one direction as in the other
/// (v0.5.0). Then the directions of the crossings of any ray from a point outside cancel. A mesh
/// with a hole, or with single faces turned over, is not.
fn consistently_oriented(mesh: &Mesh) -> bool {
    let edges = welded_edges(mesh);
    let mut at_edge = edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1));
    at_edge.all(|same| 2 * same.iter().filter(|e| e.2).count() == same.len())
}

/// True if the triangles are not all joined by common edges, or if more than two of them meet at one
/// (v0.5.0).
fn several_parts(mesh: &Mesh) -> bool {
    let edges = welded_edges(mesh);
    // The first triangle of the part that each one belongs to, as far as is known.
    let mut first: Vec<u32> = (0..edges.len() as u32 / 3).collect();
    fn root(first: &mut [u32], mut t: u32) -> u32 {
        while first[t as usize] != t {
            first[t as usize] = first[first[t as usize] as usize];
            t = first[t as usize];
        }
        t
    }
    for same in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        if same.len() > 2 {
            return true;
        }
        for pair in same.windows(2) {
            let (x, y) = (root(&mut first, pair[0].3), root(&mut first, pair[1].3));
            first[x.max(y) as usize] = x.min(y);
        }
    }
    (0..first.len()).filter(|&t| first[t] as usize == t).count() > 1
}

/// A mesh with its search structure, as the narrow phase sees it.
#[derive(Clone, Copy)]
pub(crate) struct Prep<'m> {
    pub(crate) mesh: &'m Mesh,
    /// Bounding box over all finite positions of the mesh.
    pub(crate) aabb: Aabb,
    pub(crate) ix: &'m Index,
}

impl Prep<'_> {
    pub(crate) fn corners(&self, t: u32) -> [Vec3; 3] {
        corners(self.mesh, t)
    }
}

/// One triangle of a leaf, with what the narrow phase needs.
#[derive(Clone, Copy)]
struct Item {
    /// Triangle index in the mesh.
    id: usize,
    bounds: Aabb,
    body: Body,
}

/// The triangles of a leaf with their boxes and bodies, made once per visit.
fn leaf_items(p: &Prep<'_>, node: &Node) -> [Option<Item>; LEAF_SIZE] {
    let mut out = [None; LEAF_SIZE];
    for (slot, &t) in out.iter_mut().zip(p.ix.bvh.leaf(node)) {
        let v = p.corners(t);
        *slot = Some(Item {
            id: t as usize,
            bounds: Aabb::from_points(&v),
            body: Body::of(&v),
        });
    }
    out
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

/// Outcome of one ray against one triangle. A crossing carries its direction: +1 if the ray
/// leaves the solid through the triangle's front, -1 if it enters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RayHit {
    Miss,
    Crossing(i64),
    Ambiguous,
}

/// Result of one ray against a whole mesh: the number of crossings, the sum of their
/// directions, and whether a crossing was ambiguous.
#[derive(Clone, Copy, Default)]
struct Cast {
    crossings: usize,
    sum: i64,
    ambiguous: bool,
}

impl Cast {
    fn add(&mut self, hit: RayHit) {
        match hit {
            RayHit::Miss => {}
            RayHit::Crossing(dir) => {
                self.crossings += 1;
                self.sum += dir;
            }
            RayHit::Ambiguous => self.ambiguous = true,
        }
    }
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
    // dot(d, cross(e1, e2)) = -det, so the ray leaves through the front when det < 0.
    RayHit::Crossing(if det > 0.0 { -1 } else { 1 })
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

/// Counts ray crossings of the triangles of `prep` that the ray can reach.
fn cast(o: Vec3, d: Vec3, prep: &Prep<'_>) -> Cast {
    let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
    let nodes = &prep.ix.bvh.nodes;
    // Depth-first walk. The tree is balanced, so its depth is at most about
    // log2(triangle count) and 64 stack slots are more than enough.
    let mut stack = [0usize; 64];
    let mut sp = 1;
    let mut out = Cast::default();
    while sp > 0 {
        sp -= 1;
        let idx = stack[sp];
        let node: &Node = &nodes[idx];
        if !ray_box(o, inv, &node.bounds) {
            continue;
        }
        if node.is_leaf() {
            for &t in prep.ix.bvh.leaf(node) {
                out.add(ray_hit(o, d, &prep.corners(t)));
            }
        } else {
            stack[sp] = idx + 1;
            stack[sp + 1] = node.right as usize;
            sp += 2;
        }
    }
    out
}

/// The containment rule shared by the prepared and the linear paths. Cast the rays
/// of [`ray_dirs`] in turn with `cast_ray`; the first unambiguous ray decides, and
/// if every ray is ambiguous, the primary ray does. A point is inside when its
/// crossings are odd, or when they are even, do not cancel by direction, and the
/// mesh is consistently oriented (`consistent` is called only in that case).
/// Non-finite points are outside.
fn parity_rule(
    p: Vec3,
    mut cast_ray: impl FnMut(Vec3, Vec3) -> Cast,
    consistent: impl Fn() -> bool,
) -> bool {
    if !finite(p) {
        return false;
    }
    let inside = |c: Cast, consistent: &dyn Fn() -> bool| {
        c.crossings % 2 == 1 || (c.sum != 0 && consistent())
    };
    let dirs = ray_dirs();
    let first = cast_ray(p, dirs[0]);
    if !first.ambiguous {
        return inside(first, &consistent);
    }
    for d in &dirs[1..] {
        let c = cast_ray(p, *d);
        if !c.ambiguous {
            return inside(c, &consistent);
        }
    }
    inside(first, &consistent)
}

/// Parity-of-crossings containment test through the hierarchy of `prep`.
pub(crate) fn point_in(p: Vec3, prep: &Prep<'_>) -> bool {
    parity_rule(p, |o, d| cast(o, d, prep), || prep.ix.consistent(prep.mesh))
}

/// Ray crossings against every valid triangle of `mesh`, with no hierarchy.
/// Same crossing rule as [`cast`].
fn cast_all(o: Vec3, d: Vec3, mesh: &Mesh) -> Cast {
    let mut out = Cast::default();
    for t in &mesh.triangles {
        let Some(v) = valid_corners(mesh, t) else {
            continue;
        };
        out.add(ray_hit(o, d, &v));
    }
    out
}

/// Parity-of-crossings containment test by a linear scan of `mesh`: O(triangles)
/// per call, no hierarchy and no state. Agrees with [`point_in`] on the same mesh.
pub(crate) fn point_in_linear(p: Vec3, mesh: &Mesh) -> bool {
    parity_rule(
        p,
        |o, d| cast_all(o, d, mesh),
        || consistently_oriented(mesh),
    )
}

/// True if `na` (in `a`) and `nb` (in `b`) have a pair of triangles that
/// intersect, walking only node pairs whose boxes overlap.
fn nodes_intersect(a: &Prep<'_>, b: &Prep<'_>, na: usize, nb: usize) -> bool {
    let (x, y) = (&a.ix.bvh.nodes[na], &b.ix.bvh.nodes[nb]);
    if !overlaps_eps(&x.bounds, &y.bounds) {
        return false;
    }
    if x.is_leaf() && y.is_leaf() {
        let xs = leaf_items(a, x);
        let ys = leaf_items(b, y);
        for p in xs.iter().flatten() {
            for q in ys.iter().flatten() {
                if overlaps_eps(&p.bounds, &q.bounds) && witness(&p.body, &q.body).is_some() {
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
pub(crate) fn prepared_intersect(a: &Prep<'_>, b: &Prep<'_>) -> bool {
    if !overlaps_eps(&a.aabb, &b.aabb) {
        return false;
    }
    if nodes_intersect(a, b, 0, 0) {
        return true;
    }
    a.ix.verts.iter().any(|&v| {
        let p = a.mesh.positions[v as usize];
        within_eps(p, &b.aabb) && point_in(p, b)
    }) || b.ix.verts.iter().any(|&v| {
        let p = b.mesh.positions[v as usize];
        within_eps(p, &a.aabb) && point_in(p, a)
    })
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
    a: Prep<'s>,
    b: Prep<'s>,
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
        let (x, y) = (&a.ix.bvh.nodes[na], &b.ix.bvh.nodes[nb]);
        if self.prune(x.bounds.distance(&y.bounds)) {
            return false;
        }
        if x.is_leaf() && y.is_leaf() {
            let xs = leaf_items(&a, x);
            let ys = leaf_items(&b, y);
            for p in xs.iter().flatten() {
                for q in ys.iter().flatten() {
                    if self.prune(p.bounds.distance(&q.bounds)) {
                        continue;
                    }
                    let (d, c1, c2) = body_distance(&p.body, &q.body);
                    if self.offer(d, p.id, q.id, c1, c2) {
                        return true;
                    }
                }
            }
            return false;
        }
        // Visit the child nearer to the other node first.
        if split_a(x, y) {
            let (l, r) = (na + 1, x.right as usize);
            let dl = a.ix.bvh.nodes[l].bounds.distance(&y.bounds);
            let dr = a.ix.bvh.nodes[r].bounds.distance(&y.bounds);
            let (first, second) = if dl <= dr { (l, r) } else { (r, l) };
            self.visit(first, nb) || self.visit(second, nb)
        } else {
            let (l, r) = (nb + 1, y.right as usize);
            let dl = b.ix.bvh.nodes[l].bounds.distance(&x.bounds);
            let dr = b.ix.bvh.nodes[r].bounds.distance(&x.bounds);
            let (first, second) = if dl <= dr { (l, r) } else { (r, l) };
            self.visit(na, first) || self.visit(na, second)
        }
    }
}

/// Minimum surface distance below `max`, with closest points, or `None`.
/// Deterministic: a sequential walk, ties broken by the smallest triangle
/// index pair.
pub(crate) fn prepared_distance(a: &Prep<'_>, b: &Prep<'_>, max: f64) -> Option<(f64, Vec3, Vec3)> {
    if max.is_nan() || max <= 0.0 {
        return None;
    }
    if a.aabb.distance(&b.aabb) >= max {
        return None;
    }
    let mut search = Search {
        a: *a,
        b: *b,
        max,
        best: None,
    };
    search.visit(0, 0);
    search.best.map(|s| (s.d, s.p, s.q))
}

/// Unique vertex indices that the valid triangles of `ix` reference, ascending (for `depth`).
pub(crate) fn used_vertices(ix: &Index) -> &[u32] {
    &ix.verts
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

    /// Runs `f` with the prepared view of `mesh`.
    fn with_prep<R>(mesh: &Mesh, f: impl FnOnce(Prep<'_>) -> R) -> R {
        let ix = Index::build(mesh).unwrap();
        f(Prep {
            mesh,
            aabb: finite_aabb(mesh),
            ix: &ix,
        })
    }

    #[test]
    fn point_in_box_inside_outside() {
        with_prep(&Mesh::box_mesh(&unit()), |p| {
            assert!(point_in([0.5, 0.5, 0.5], &p));
            assert!(point_in([0.1, 0.9, 0.2], &p));
            assert!(!point_in([1.5, 0.5, 0.5], &p));
            assert!(!point_in([-0.1, 0.5, 0.5], &p));
            assert!(!point_in([f64::NAN, 0.5, 0.5], &p));
        });
    }

    #[test]
    fn ray_grazing_vertex_falls_back_without_panic() {
        // Point on the line through a box vertex along the primary direction.
        with_prep(&Mesh::box_mesh(&unit()), |p| {
            let _ = point_in([0.0, 0.0, 0.0], &p);
            let _ = point_in([1.0, 1.0, 1.0], &p);
        });
    }

    #[test]
    fn from_mesh_skips_bad_indices() {
        let mesh = Mesh {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2], [0, 1, 7]],
        };
        let ix = Index::build(&mesh).unwrap();
        assert_eq!(ix.bvh.len(), 1);
        assert_eq!(ix.verts.len(), 3);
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
        let ix = Index::build(&mesh).unwrap();
        assert_eq!(ix.bvh.len(), 1);
    }

    #[test]
    fn from_mesh_none_when_no_valid_triangle() {
        assert!(Index::build(&Mesh::new()).is_none());
        let mesh = Mesh {
            positions: vec![[0.0; 3]],
            triangles: vec![[0, 0, 5]],
        };
        assert!(Index::build(&mesh).is_none());
        assert!(!has_valid_tri(&mesh));
    }

    #[test]
    fn mesh_containment_via_prepared() {
        let outer_mesh = Mesh::box_mesh(&unit());
        let inner_mesh = Mesh::box_mesh(&Aabb {
            min: [0.2; 3],
            max: [0.4; 3],
        });
        let (oi, ii) = (
            Index::build(&outer_mesh).unwrap(),
            Index::build(&inner_mesh).unwrap(),
        );
        let outer = Prep {
            mesh: &outer_mesh,
            aabb: finite_aabb(&outer_mesh),
            ix: &oi,
        };
        let inner = Prep {
            mesh: &inner_mesh,
            aabb: finite_aabb(&inner_mesh),
            ix: &ii,
        };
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
