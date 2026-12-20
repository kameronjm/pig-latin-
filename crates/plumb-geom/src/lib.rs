#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-geom: IFC geometry to world-space triangle meshes in metres. Stub.

pub use plumb_math::{Aabb, Mat4, Mesh, Vec3};
use plumb_step::{EntityId, StepFile};

/// Geometry options. `length_scale` multiplies every file length (metres per model unit).
#[derive(Debug, Clone, PartialEq)]
pub struct GeomOptions {
    pub length_scale: f64,
    /// Sides used for circles and arcs.
    pub circle_segments: u32,
}

impl Default for GeomOptions {
    /// length_scale 1.0, circle_segments 16.
    fn default() -> GeomOptions {
        GeomOptions {
            length_scale: 1.0,
            circle_segments: 16,
        }
    }
}

/// Geometry errors.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum GeomError {
    /// Referenced entity is absent.
    #[error("entity #{0} not found")]
    Missing(EntityId),
    /// Representation type not handled (type name, id).
    #[error("unsupported {0} at #{1}")]
    Unsupported(String, EntityId),
    /// Malformed or non-finite geometry.
    #[error("invalid geometry at #{0}: {1}")]
    Invalid(EntityId, String),
}

/// World transform of an IfcLocalPlacement chain. Errors: Missing, Invalid (depth > 64), Unsupported (IfcGridPlacement).
pub fn placement_transform(
    file: &StepFile,
    placement: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    todo!()
}

/// Transform of an IfcAxis2Placement3D or 2D, with lengths scaled.
pub fn axis2_placement(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    todo!()
}

/// Outer boundary of a profile as a counter-clockwise polygon in metres.
pub fn profile_polygon(
    file: &StepFile,
    profile: EntityId,
    opts: &GeomOptions,
) -> Result<Vec<[f64; 2]>, GeomError> {
    todo!()
}

/// Ear-clipping triangulation of a simple polygon; triangles are counter-clockwise in xy.
pub fn triangulate_polygon(points: &[[f64; 2]]) -> Vec<[u32; 3]> {
    todo!()
}

/// Mesh of one representation item, in the item's representation space, metres.
pub fn item_mesh(file: &StepFile, item: EntityId, opts: &GeomOptions) -> Result<Mesh, GeomError> {
    todo!()
}

/// World-space mesh of a product; Ok(None) if it has no usable representation.
pub fn product_mesh(
    file: &StepFile,
    product: EntityId,
    opts: &GeomOptions,
) -> Result<Option<Mesh>, GeomError> {
    todo!()
}

/// product_mesh for many products in parallel; results in input order.
pub fn product_meshes(
    file: &StepFile,
    products: &[EntityId],
    opts: &GeomOptions,
) -> Vec<(EntityId, Result<Option<Mesh>, GeomError>)> {
    todo!()
}
