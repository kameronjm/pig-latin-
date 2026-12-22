#![forbid(unsafe_code)]
//! plumb-geom: IFC geometry to world-space triangle meshes in metres.

mod boolean;
mod curve;
mod cut;
mod flat;
mod item;
mod place;
mod product;
mod profile;
mod rays;
mod solid;
mod tri;
mod util;
mod weld;

pub use cut::cut_openings;
pub use plumb_math::{Aabb, Mat4, Mesh, Vec3};
use plumb_step::{EntityId, StepFile};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use util::State;

/// Geometry options. `length_scale` multiplies every file length (metres per model unit).
#[derive(Debug, Clone, PartialEq)]
pub struct GeomOptions {
    pub length_scale: f64,
    /// Sides used for circles and arcs.
    pub circle_segments: u32,
    /// Radians per file plane-angle unit, for trimmed-curve parameters (v0.3).
    pub angle_scale: f64,
}

impl Default for GeomOptions {
    /// length_scale 1.0, circle_segments 16, angle_scale 1.0.
    fn default() -> GeomOptions {
        GeomOptions {
            length_scale: 1.0,
            circle_segments: 16,
            angle_scale: 1.0,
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

/// Rejects options that would make every length or angle non-finite.
fn check_opts(opts: &GeomOptions) -> Result<(), GeomError> {
    if !opts.length_scale.is_finite() {
        return Err(GeomError::Invalid(0, "length_scale must be finite".into()));
    }
    if !opts.angle_scale.is_finite() {
        return Err(GeomError::Invalid(0, "angle_scale must be finite".into()));
    }
    Ok(())
}

/// World transform of an IfcLocalPlacement chain. Errors: Missing, Invalid (depth > 64), Unsupported (IfcGridPlacement).
pub fn placement_transform(
    file: &StepFile,
    placement: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    check_opts(opts)?;
    place::local_placement(file, placement, opts)
}

/// Transform of an IfcAxis2Placement3D or 2D, with lengths scaled.
pub fn axis2_placement(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    check_opts(opts)?;
    place::axis2(file, id, opts)
}

/// Outer boundary of a profile as a counter-clockwise polygon in metres.
pub fn profile_polygon(
    file: &StepFile,
    profile: EntityId,
    opts: &GeomOptions,
) -> Result<Vec<[f64; 2]>, GeomError> {
    check_opts(opts)?;
    profile::profile(file, profile, opts, &mut State::new())
}

/// Ear-clipping triangulation of a simple polygon; triangles are counter-clockwise in xy.
pub fn triangulate_polygon(points: &[[f64; 2]]) -> Vec<[u32; 3]> {
    tri::triangulate_polygon(points)
}

/// Mesh of one representation item, in the item's representation space, metres.
pub fn item_mesh(file: &StepFile, item: EntityId, opts: &GeomOptions) -> Result<Mesh, GeomError> {
    check_opts(opts)?;
    item::together(item, &item::item(file, item, opts, &mut State::new())?)
}

/// World-space mesh of a product; Ok(None) if it has no usable representation.
pub fn product_mesh(
    file: &StepFile,
    product: EntityId,
    opts: &GeomOptions,
) -> Result<Option<Mesh>, GeomError> {
    check_opts(opts)?;
    let solids = product::product(file, product, opts, &mut State::new())?;
    let mesh = solids.map(|solids| item::together(product, &solids));
    Ok(mesh.transpose()?.map(without_unused_positions))
}

/// Drops the positions that no triangle uses (v0.5.0), so that they do not widen the bounding box.
fn without_unused_positions(mut mesh: Mesh) -> Mesh {
    let mut used = vec![false; mesh.positions.len()];
    for &i in mesh.triangles.iter().flatten() {
        if let Some(flag) = used.get_mut(i as usize) {
            *flag = true;
        }
    }
    if used.iter().all(|&flag| flag) {
        return mesh;
    }
    // The new index of each position that stays.
    let mut kept = 0;
    let new_index: Vec<u32> = used
        .iter()
        .map(|&flag| {
            kept += u32::from(flag);
            kept.saturating_sub(1)
        })
        .collect();
    let mut flags = used.iter();
    mesh.positions.retain(|_| flags.next() == Some(&true));
    for i in mesh.triangles.iter_mut().flatten() {
        if let Some(&new) = new_index.get(*i as usize) {
            *i = new;
        }
    }
    mesh
}

/// product_mesh for many products in parallel; results in input order.
pub fn product_meshes(
    file: &StepFile,
    products: &[EntityId],
    opts: &GeomOptions,
) -> Vec<(EntityId, Result<Option<Mesh>, GeomError>)> {
    products
        .par_iter()
        .map(|&id| (id, product_mesh(file, id, opts)))
        .collect()
}

/// The meshes of products without their openings (v0.5.0), in input order: `product_meshes`, less
/// the solids of the openings that are listed with each product (see [`cut_openings`]). They are
/// cut out of each solid of the product on its own, because its solids may overlap. An opening
/// without a mesh is left out, and a product of which nothing is left has no mesh.
pub fn product_meshes_without_openings(
    file: &StepFile,
    products: &[(EntityId, Vec<EntityId>)],
    opts: &GeomOptions,
) -> Vec<(EntityId, Result<Option<Mesh>, GeomError>)> {
    let mut openings: Vec<EntityId> = products.iter().flat_map(|(_, o)| o).copied().collect();
    openings.sort_unstable();
    openings.dedup();
    let solids_of = |id: EntityId| {
        check_opts(opts)?;
        product::product(file, id, opts, &mut State::new())
    };
    let shapes: FxHashMap<EntityId, Vec<Mesh>> = openings
        .par_iter()
        .filter_map(|&id| Some((id, solids_of(id).ok().flatten()?)))
        .collect();
    let without = |id: EntityId, openings: &[EntityId]| {
        let holes = openings.iter().filter_map(|opening| shapes.get(opening));
        let holes: Vec<Mesh> = holes.flatten().cloned().collect();
        if holes.is_empty() {
            return product_mesh(file, id, opts);
        }
        let Some(solids) = solids_of(id)? else {
            return Ok(None);
        };
        let left: Vec<Mesh> = solids
            .iter()
            .map(|solid| cut_openings(solid, &holes))
            .collect();
        let mesh = without_unused_positions(item::together(id, &left)?);
        Ok((!mesh.is_empty()).then_some(mesh))
    };
    products
        .par_iter()
        .map(|(id, openings)| (*id, without(*id, openings)))
        .collect()
}
