#![forbid(unsafe_code)]
//! plumb-clash: hard-clash and clearance engine on meshes.
//!
//! [`ClashEngine`] holds a set of meshes keyed by element id. [`ClashEngine::run`]
//! tests candidate pairs chosen by a sort-and-sweep broad phase, runs the narrow
//! phase in parallel, and returns the clashes sorted by `(a, b)`.

mod bvh;
mod prep;
mod prim;

use rayon::prelude::*;
use std::collections::BTreeMap;

pub use plumb_math::{Aabb, Mesh, Vec3};

use prep::{
    best_axis, cached_prep, overlaps_eps, point_in, prepared_distance, prepared_intersect, Prep,
};
use prim::{body_distance, tri_finite, witness, Body, EPS};

/// Element identifier used by the clash engine.
pub type ElemId = u64;

/// Kind of clash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClashKind {
    Hard,
    Clearance,
}

/// One reported clash between elements `a` and `b`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clash {
    pub a: ElemId,
    pub b: ElemId,
    pub kind: ClashKind,
    /// 0.0 for hard clashes.
    pub distance: f64,
    /// Hard: AABB-intersection centre. Clearance: midpoint of the closest points.
    pub point: Vec3,
}

/// One clash test definition.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClashTest {
    pub name: String,
    pub set_a: Vec<ElemId>,
    /// Empty means single-set test over `set_a`.
    pub set_b: Vec<ElemId>,
    /// Hard clashes need every AABB-intersection extent >= tolerance (if > 0).
    pub tolerance: f64,
    /// Clearance distance; only Some(c) with c > 0 enables clearance checks.
    pub clearance: Option<f64>,
    /// Pairs to skip, in either order.
    pub ignore_pairs: Vec<(ElemId, ElemId)>,
}

/// Clash engine over a set of meshes.
pub struct ClashEngine<'a> {
    /// Kept meshes, sorted by id.
    meshes: Vec<(ElemId, &'a Mesh)>,
    /// Prepared data for `meshes`, same order.
    prep: Vec<Prep>,
}

impl<'a> ClashEngine<'a> {
    /// Builds the engine; empty meshes are ignored and the last mesh wins for a repeated id.
    pub fn new<I: IntoIterator<Item = (ElemId, &'a Mesh)>>(meshes: I) -> ClashEngine<'a> {
        let mut map: BTreeMap<ElemId, (&'a Mesh, Prep)> = BTreeMap::new();
        for (id, mesh) in meshes {
            if let Some(p) = Prep::from_mesh(mesh) {
                map.insert(id, (mesh, p));
            }
        }
        let mut out = ClashEngine {
            meshes: Vec::with_capacity(map.len()),
            prep: Vec::with_capacity(map.len()),
        };
        for (id, (mesh, p)) in map {
            out.meshes.push((id, mesh));
            out.prep.push(p);
        }
        out
    }

    /// Number of meshes kept.
    pub fn len(&self) -> usize {
        self.meshes.len()
    }

    /// True if no meshes are kept.
    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
    }

    /// AABB of the mesh with this id.
    pub fn aabb(&self, id: ElemId) -> Option<Aabb> {
        self.index_of(id).map(|i| self.prep[i].aabb)
    }

    /// Runs one test; output sorted by (a, b), identical for any thread count.
    pub fn run(&self, test: &ClashTest) -> Vec<Clash> {
        let n = self.prep.len();
        let mut in_a = vec![false; n];
        for id in &test.set_a {
            if let Some(i) = self.index_of(*id) {
                in_a[i] = true;
            }
        }
        let single = test.set_b.is_empty();
        let mut in_b = if single { in_a.clone() } else { vec![false; n] };
        if !single {
            for id in &test.set_b {
                if let Some(i) = self.index_of(*id) {
                    in_b[i] = true;
                }
            }
        }
        let mut ignore: Vec<(usize, usize)> = Vec::new();
        for &(x, y) in &test.ignore_pairs {
            if let (Some(i), Some(j)) = (self.index_of(x), self.index_of(y)) {
                ignore.push((i.min(j), i.max(j)));
            }
        }
        ignore.sort_unstable();
        ignore.dedup();

        let clearance = test.clearance.filter(|c| *c > 0.0);
        let inflate = clearance.unwrap_or(0.0);
        let items: Vec<(usize, Aabb)> = (0..n)
            .filter(|&i| in_a[i] || in_b[i])
            .map(|i| (i, self.prep[i].aabb.inflate(inflate)))
            .collect();

        let mut work: Vec<(usize, usize)> = Vec::new();
        for (lo, hi) in candidate_pairs(&items) {
            let forward = in_a[lo] && in_b[hi];
            let backward = in_a[hi] && in_b[lo];
            if !forward && !backward {
                continue;
            }
            if ignore.binary_search(&(lo, hi)).is_ok() {
                continue;
            }
            work.push(if forward { (lo, hi) } else { (hi, lo) });
        }
        work.sort_unstable();

        let mut out: Vec<Clash> = work
            .par_iter()
            .filter_map(|&(x, y)| self.evaluate(x, y, test, clearance))
            .collect();
        out.sort_by_key(|p| (p.a, p.b));
        out
    }

    fn index_of(&self, id: ElemId) -> Option<usize> {
        self.meshes.binary_search_by_key(&id, |&(i, _)| i).ok()
    }

    /// Narrow phase for one pair. `x` is the `a` side and `y` the `b` side.
    fn evaluate(
        &self,
        x: usize,
        y: usize,
        test: &ClashTest,
        clearance: Option<f64>,
    ) -> Option<Clash> {
        let (a, b) = (self.meshes[x].0, self.meshes[y].0);
        let (pa, pb) = (&self.prep[x], &self.prep[y]);
        if prepared_intersect(pa, pb) {
            let inter = pa.aabb.intersection(&pb.aabb);
            if test.tolerance > 0.0 {
                if inter.is_empty() {
                    return None;
                }
                let size = inter.size();
                if size.iter().any(|e| *e < test.tolerance) {
                    return None;
                }
            }
            let point = if inter.is_empty() {
                plumb_math::lerp(pa.aabb.center(), pb.aabb.center(), 0.5)
            } else {
                inter.center()
            };
            return Some(Clash {
                a,
                b,
                kind: ClashKind::Hard,
                distance: 0.0,
                point,
            });
        }
        let c = clearance?;
        if pa.aabb.distance(&pb.aabb) >= c {
            return None;
        }
        let (d, p1, p2) = prepared_distance(pa, pb, c)?;
        Some(Clash {
            a,
            b,
            kind: ClashKind::Clearance,
            distance: d,
            point: plumb_math::lerp(p1, p2, 0.5),
        })
    }
}

/// Unordered pairs of items whose (inflated) boxes overlap, found by
/// sort-and-sweep along the axis with the widest spread. Each pair is returned
/// once as `(lo, hi)` with `lo < hi` by element index.
fn candidate_pairs(items: &[(usize, Aabb)]) -> Vec<(usize, usize)> {
    let axis = best_axis(items.iter().map(|(_, b)| b));
    let mut v: Vec<(usize, Aabb)> = items.to_vec();
    v.sort_by(|x, y| x.1.min[axis].total_cmp(&y.1.min[axis]).then(x.0.cmp(&y.0)));
    let mut out = Vec::new();
    for i in 0..v.len() {
        for j in (i + 1)..v.len() {
            if v[j].1.min[axis] > v[i].1.max[axis] + EPS {
                break;
            }
            if overlaps_eps(&v[i].1, &v[j].1) {
                out.push((v[i].0.min(v[j].0), v[i].0.max(v[j].0)));
            }
        }
    }
    out
}

/// True if two closed triangles share at least one point (touching counts).
/// Handles coplanar and degenerate triangles. Non-finite input gives false.
pub fn triangles_intersect(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> bool {
    if !tri_finite(t1) || !tri_finite(t2) {
        return false;
    }
    witness(&Body::of(t1), &Body::of(t2)).is_some()
}

/// Minimum distance between two triangles and a closest point on each (0.0 if they intersect).
/// Non-finite input gives `f64::INFINITY` with the origin as both points.
pub fn triangle_distance(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> (f64, Vec3, Vec3) {
    if !tri_finite(t1) || !tri_finite(t2) {
        return (f64::INFINITY, [0.0; 3], [0.0; 3]);
    }
    body_distance(&Body::of(t1), &Body::of(t2))
}

/// Parity-of-ray-crossings test for a closed mesh.
///
/// The mesh's hierarchy is built on the first call and reused by later calls
/// on the same thread (see `prep::cached_prep` for how a mesh is recognised).
pub fn point_in_mesh(p: Vec3, mesh: &Mesh) -> bool {
    match cached_prep(mesh) {
        Some(prep) => point_in(p, &prep),
        None => false,
    }
}

/// True if the surfaces intersect, or one mesh contains a vertex of the other.
pub fn meshes_intersect(a: &Mesh, b: &Mesh) -> bool {
    match (Prep::from_mesh(a), Prep::from_mesh(b)) {
        (Some(pa), Some(pb)) => prepared_intersect(&pa, &pb),
        _ => false,
    }
}

/// Minimum surface distance with a closest point on each, if < max_distance; otherwise None.
pub fn mesh_distance(a: &Mesh, b: &Mesh, max_distance: f64) -> Option<(f64, Vec3, Vec3)> {
    let pa = Prep::from_mesh(a)?;
    let pb = Prep::from_mesh(b)?;
    prepared_distance(&pa, &pb, max_distance)
}
