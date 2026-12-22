#![forbid(unsafe_code)]
//! plumb-clash: hard-clash and clearance engine on meshes.
//!
//! [`ClashEngine`] holds a set of meshes keyed by element id. [`ClashEngine::run`]
//! tests candidate pairs chosen by a sort-and-sweep broad phase, runs the narrow
//! phase in parallel, and returns the clashes sorted by `(a, b)`.

mod bvh;
mod depth;
mod prep;
mod prim;
mod rims;
mod skin;

use rayon::prelude::*;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub use plumb_math::{Aabb, Mesh, Vec3};

use prep::{
    best_axis, finite_aabb, has_valid_tri, overlaps_eps, point_in_linear, prepared_distance,
    prepared_intersect, Index, Prep,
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
    /// (v0.5.0) How deep a hard clash is: the narrowest width of the common part of the two
    /// meshes, or the thickness of a common part that is only a skin, such as the ring of a pipe
    /// in a hole that is a little too narrow. Never more than the smallest side of the common
    /// box, and 0 when they only touch; 0.0 for a clearance violation.
    pub overlap: f64,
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
    /// (v0.5.0) Hard clashes need an overlap >= tolerance - 1e-9 (if > 0), as it is or rounded to a
    /// micrometre; see `overlap`.
    pub tolerance: f64,
    /// Clearance distance; only Some(c) with c > 0 enables clearance checks.
    pub clearance: Option<f64>,
    /// Pairs to skip, in either order.
    pub ignore_pairs: Vec<(ElemId, ElemId)>,
}

/// One kept mesh: its id, the borrowed mesh, its box, and its search structure
/// once a run has needed it.
struct Entry<'a> {
    id: ElemId,
    mesh: &'a Mesh,
    /// Bounding box over all finite positions of `mesh`.
    aabb: Aabb,
    ix: OnceLock<Index>,
    /// Whether the mesh is closed; computed when a depth is first needed (v0.5.0).
    closed: OnceLock<bool>,
}

/// Clash engine over a set of meshes.
pub struct ClashEngine<'a> {
    /// Kept meshes, sorted by id.
    meshes: Vec<Entry<'a>>,
}

impl<'a> ClashEngine<'a> {
    /// Builds the engine; empty meshes are ignored and the last mesh wins for a repeated id.
    /// Keeps only each mesh's box; the search structure is built by the first run that needs it.
    pub fn new<I: IntoIterator<Item = (ElemId, &'a Mesh)>>(meshes: I) -> ClashEngine<'a> {
        let mut map: BTreeMap<ElemId, Entry<'a>> = BTreeMap::new();
        for (id, mesh) in meshes {
            if has_valid_tri(mesh) {
                let entry = Entry {
                    id,
                    mesh,
                    aabb: finite_aabb(mesh),
                    ix: OnceLock::new(),
                    closed: OnceLock::new(),
                };
                map.insert(id, entry);
            }
        }
        ClashEngine {
            meshes: map.into_values().collect(),
        }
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
        self.index_of(id).map(|i| self.meshes[i].aabb)
    }

    /// Search view of mesh `i`, building its structure on first use.
    fn prep(&self, i: usize) -> Prep<'_> {
        let e = &self.meshes[i];
        let ix =
            e.ix.get_or_init(|| Index::build(e.mesh).expect("checked by new"));
        Prep {
            mesh: e.mesh,
            aabb: e.aabb,
            ix,
        }
    }

    /// Runs one test; output sorted by (a, b), identical for any thread count.
    pub fn run(&self, test: &ClashTest) -> Vec<Clash> {
        let n = self.meshes.len();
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
            .map(|i| (i, self.meshes[i].aabb.inflate(inflate)))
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

    /// True if mesh `i` is closed; see `depth::is_closed`. Computed once per mesh.
    fn is_closed(&self, i: usize) -> bool {
        let e = &self.meshes[i];
        *e.closed.get_or_init(|| depth::is_closed(e.mesh))
    }

    fn index_of(&self, id: ElemId) -> Option<usize> {
        self.meshes.binary_search_by_key(&id, |e| e.id).ok()
    }

    /// Narrow phase for one pair. `x` is the `a` side and `y` the `b` side.
    fn evaluate(
        &self,
        x: usize,
        y: usize,
        test: &ClashTest,
        clearance: Option<f64>,
    ) -> Option<Clash> {
        let (ea, eb) = (&self.meshes[x], &self.meshes[y]);
        let (a, b) = (ea.id, eb.id);
        if overlaps_eps(&ea.aabb, &eb.aabb) && prepared_intersect(&self.prep(x), &self.prep(y)) {
            let inter = ea.aabb.intersection(&eb.aabb);
            // (v0.5.0) The smallest side of the common box; `size` is zero for an empty box,
            // so it is never negative. The depth never exceeds it, so a box too thin for the
            // tolerance is dropped before the depth is worked out.
            let box_overlap = inter.size().into_iter().fold(f64::INFINITY, f64::min);
            if falls_short(box_overlap, test.tolerance) {
                return None;
            }
            let closed = self.is_closed(x) && self.is_closed(y);
            let overlap = depth::overlap(&self.prep(x), &self.prep(y), box_overlap, closed);
            if falls_short(overlap, test.tolerance) {
                return None;
            }
            let point = if inter.is_empty() {
                plumb_math::lerp(ea.aabb.center(), eb.aabb.center(), 0.5)
            } else {
                inter.center()
            };
            return Some(Clash {
                a,
                b,
                kind: ClashKind::Hard,
                distance: 0.0,
                overlap,
                point,
            });
        }
        let c = clearance?;
        if ea.aabb.distance(&eb.aabb) >= c {
            return None;
        }
        let (d, p1, p2) = prepared_distance(&self.prep(x), &self.prep(y), c)?;
        Some(Clash {
            a,
            b,
            kind: ClashKind::Clearance,
            distance: d,
            overlap: 0.0,
            point: plumb_math::lerp(p1, p2, 0.5),
        })
    }
}

/// Whether a hard clash is left out because it is not deep enough. (v0.5.0) A depth is shown rounded
/// to a micrometre, and one that is shown as the tolerance itself is not left out for the rest.
fn falls_short(overlap: f64, tolerance: f64) -> bool {
    let shown = (overlap * 1e6).round() / 1e6;
    let deepest = if shown.is_finite() {
        overlap.max(shown)
    } else {
        overlap
    };
    tolerance > 0.0 && deepest < tolerance - 1e-9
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

/// Parity-of-ray-crossings test for a closed mesh. (v0.5.0) An even count of
/// crossings that do not cancel by direction counts as inside when the mesh is
/// consistently oriented, so that several overlapping solids in one element are
/// inside; a cavity, whose shell faces the other way, stays outside.
///
/// Pure: keeps no state between calls, so a mesh edited in place between calls
/// is always seen as it now is. Each call scans every triangle (O(n)); the
/// crossing rule is the one the engine's containment path uses.
pub fn point_in_mesh(p: Vec3, mesh: &Mesh) -> bool {
    point_in_linear(p, mesh)
}

/// True if the surfaces intersect, or one mesh contains a vertex of the other.
pub fn meshes_intersect(a: &Mesh, b: &Mesh) -> bool {
    match (Index::build(a), Index::build(b)) {
        (Some(ia), Some(ib)) => prepared_intersect(
            &Prep {
                mesh: a,
                aabb: finite_aabb(a),
                ix: &ia,
            },
            &Prep {
                mesh: b,
                aabb: finite_aabb(b),
                ix: &ib,
            },
        ),
        _ => false,
    }
}

/// Minimum surface distance with a closest point on each, if < max_distance; otherwise None.
pub fn mesh_distance(a: &Mesh, b: &Mesh, max_distance: f64) -> Option<(f64, Vec3, Vec3)> {
    let ia = Index::build(a)?;
    let ib = Index::build(b)?;
    let pa = Prep {
        mesh: a,
        aabb: finite_aabb(a),
        ix: &ia,
    };
    let pb = Prep {
        mesh: b,
        aabb: finite_aabb(b),
        ix: &ib,
    };
    prepared_distance(&pa, &pb, max_distance)
}
