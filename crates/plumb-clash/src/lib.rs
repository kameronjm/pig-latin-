#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-clash: hard-clash and clearance engine on meshes. Stub.

pub use plumb_math::{Aabb, Mesh, Vec3};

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
    meshes: Vec<(ElemId, &'a Mesh)>,
}

impl<'a> ClashEngine<'a> {
    /// Builds the engine; empty meshes are ignored and the last mesh wins for a repeated id.
    pub fn new<I: IntoIterator<Item = (ElemId, &'a Mesh)>>(meshes: I) -> ClashEngine<'a> {
        todo!()
    }

    /// Number of meshes kept.
    pub fn len(&self) -> usize {
        todo!()
    }

    /// True if no meshes are kept.
    pub fn is_empty(&self) -> bool {
        todo!()
    }

    /// AABB of the mesh with this id.
    pub fn aabb(&self, id: ElemId) -> Option<Aabb> {
        todo!()
    }

    /// Runs one test; output sorted by (a, b), identical for any thread count.
    pub fn run(&self, test: &ClashTest) -> Vec<Clash> {
        todo!()
    }
}

/// True if two closed triangles share at least one point.
pub fn triangles_intersect(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> bool {
    todo!()
}

/// Minimum distance between two triangles and a closest point on each (0.0 if they intersect).
pub fn triangle_distance(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> (f64, Vec3, Vec3) {
    todo!()
}

/// Parity-of-ray-crossings test for a closed mesh.
pub fn point_in_mesh(p: Vec3, mesh: &Mesh) -> bool {
    todo!()
}

/// True if the surfaces intersect, or one mesh contains a vertex of the other.
pub fn meshes_intersect(a: &Mesh, b: &Mesh) -> bool {
    todo!()
}

/// Minimum surface distance with a closest point on each, if < max_distance; otherwise None.
pub fn mesh_distance(a: &Mesh, b: &Mesh, max_distance: f64) -> Option<(f64, Vec3, Vec3)> {
    todo!()
}
