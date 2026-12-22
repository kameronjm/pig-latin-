//! Placements and transforms: axis frames, IfcAxis2Placement, IfcLocalPlacement chains and
//! Cartesian transformation operators.

use crate::util::{coords, ent, invalid, is_absent, opt_coords, opt_num, target, MAX_DEPTH};
use crate::{GeomError, GeomOptions};
use plumb_math::{cross, dot, length, normalize, scale, sub, Mat4, Vec3};
use plumb_step::{EntityId, StepFile, Value};

const UNIT_Z: Vec3 = [0.0, 0.0, 1.0];

/// Orthonormal frame (x, y, z) from an optional axis and an optional reference direction.
/// A missing or parallel reference direction gets a perpendicular substitute.
pub(crate) fn frame(
    owner: EntityId,
    axis: Option<Vec3>,
    ref_dir: Option<Vec3>,
) -> Result<(Vec3, Vec3, Vec3), GeomError> {
    let z = match axis {
        Some(a) => {
            let l = length(a);
            if l <= 1e-12 {
                return Err(invalid(owner, "zero-length axis direction"));
            }
            scale(a, 1.0 / l)
        }
        None => UNIT_Z,
    };
    let x0 = ref_dir.unwrap_or([1.0, 0.0, 0.0]);
    let perp = sub(x0, scale(z, dot(x0, z)));
    let lp = length(perp);
    // One that is too short to divide by has no direction either.
    let x = if lp > (1e-12 * length(x0)).max(1e-150) {
        scale(perp, 1.0 / lp)
    } else {
        perpendicular(z)
    };
    Ok((x, cross(z, x), z))
}

/// A unit vector perpendicular to `z`.
fn perpendicular(z: Vec3) -> Vec3 {
    let k = (0..3)
        .min_by(|&a, &b| z[a].abs().total_cmp(&z[b].abs()))
        .unwrap_or(0);
    let mut e = [0.0; 3];
    e[k] = 1.0;
    normalize(cross(z, e))
}

/// Unit vector of a direction, or an error when it has zero length.
fn unit(owner: EntityId, v: Vec3, what: &str) -> Result<Vec3, GeomError> {
    let l = length(v);
    if l <= 1e-12 {
        return Err(invalid(owner, &format!("zero-length {what}")));
    }
    Ok(scale(v, 1.0 / l))
}

/// Transform of an IfcAxis2Placement3D or 2D, with lengths scaled to metres.
pub(crate) fn axis2(file: &StepFile, id: EntityId, opts: &GeomOptions) -> Result<Mat4, GeomError> {
    let e = ent(file, id)?;
    let ls = opts.length_scale;
    let (origin, axis, ref_dir) = if e.is("IFCAXIS2PLACEMENT3D") {
        (
            coords(file, id, e.arg(0), ls, "placement location")?,
            opt_coords(file, id, e.arg(1), 1.0, "placement axis")?,
            opt_coords(file, id, e.arg(2), 1.0, "placement ref direction")?,
        )
    } else if e.is("IFCAXIS2PLACEMENT2D") {
        (
            coords(file, id, e.arg(0), ls, "placement location")?,
            None,
            opt_coords(file, id, e.arg(1), 1.0, "placement ref direction")?,
        )
    } else {
        return Err(GeomError::Unsupported(e.type_name.clone(), id));
    };
    let (x, y, z) = frame(id, axis, ref_dir)?;
    Ok(Mat4::from_axes(origin, x, y, z))
}

/// An optional placement argument: `$` gives None, a reference gives its transform.
pub(crate) fn optional_axis2(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    opts: &GeomOptions,
) -> Result<Option<Mat4>, GeomError> {
    if is_absent(v) {
        return Ok(None);
    }
    let e = target(file, owner, v, "placement")?;
    axis2(file, e.id, opts).map(Some)
}

/// World transform of an IfcLocalPlacement chain (at most 64 placements).
pub(crate) fn local_placement(
    file: &StepFile,
    placement: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    let mut acc = Mat4::identity();
    let mut cur = placement;
    for _ in 0..MAX_DEPTH {
        let e = ent(file, cur)?;
        if !e.is("IFCLOCALPLACEMENT") {
            return Err(GeomError::Unsupported(e.type_name.clone(), cur));
        }
        let rel_id = target(file, cur, e.arg(1), "RelativePlacement")?.id;
        let rel = axis2(file, rel_id, opts)?;
        acc = rel.mul(&acc);
        if is_absent(e.arg(0)) {
            return Ok(acc);
        }
        cur = match e.arg(0).and_then(Value::as_ref_id) {
            Some(parent) => parent,
            None => return Err(invalid(cur, "PlacementRelTo must be a reference")),
        };
    }
    Err(invalid(placement, "placement chain deeper than 64"))
}

/// IfcCartesianTransformationOperator3D (and the NonUniform variant) as a matrix.
/// Columns are the axes built like IfcAxis2Placement3D, scaled by Scale, Scale2 and Scale3.
pub(crate) fn operator3d(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    let e = ent(file, id)?;
    let non_uniform = e.is("IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM");
    if !non_uniform && !e.is("IFCCARTESIANTRANSFORMATIONOPERATOR3D") {
        return Err(GeomError::Unsupported(e.type_name.clone(), id));
    }
    let ls = opts.length_scale;
    let origin = opt_coords(file, id, e.arg(2), ls, "LocalOrigin")?.unwrap_or([0.0; 3]);
    let axis1 = opt_coords(file, id, e.arg(0), 1.0, "Axis1")?;
    let axis3 = opt_coords(file, id, e.arg(4), 1.0, "Axis3")?;
    let s1 = opt_num(id, e.arg(3), "Scale")?.unwrap_or(1.0);
    let (s2, s3) = if non_uniform {
        (
            opt_num(id, e.arg(5), "Scale2")?.unwrap_or(s1),
            opt_num(id, e.arg(6), "Scale3")?.unwrap_or(s1),
        )
    } else {
        (s1, s1)
    };
    let (x, y, z) = frame(id, axis3, axis1)?;
    Ok(Mat4::from_axes(
        origin,
        scale(x, s1),
        scale(y, s2),
        scale(z, s3),
    ))
}

/// IfcCartesianTransformationOperator2D as a 3D matrix acting on the xy plane (z unused).
pub(crate) fn operator2d(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
) -> Result<Mat4, GeomError> {
    let e = ent(file, id)?;
    let non_uniform = e.is("IFCCARTESIANTRANSFORMATIONOPERATOR2DNONUNIFORM");
    if !non_uniform && !e.is("IFCCARTESIANTRANSFORMATIONOPERATOR2D") {
        return Err(GeomError::Unsupported(e.type_name.clone(), id));
    }
    let ls = opts.length_scale;
    let origin = opt_coords(file, id, e.arg(2), ls, "LocalOrigin")?.unwrap_or([0.0; 3]);
    let axis1 = opt_coords(file, id, e.arg(0), 1.0, "Axis1")?.unwrap_or([1.0, 0.0, 0.0]);
    let n1 = unit(id, axis1, "Axis1")?;
    let n2 = match opt_coords(file, id, e.arg(1), 1.0, "Axis2")? {
        Some(a2) => unit(id, a2, "Axis2")?,
        None => [-n1[1], n1[0], 0.0],
    };
    let s1 = opt_num(id, e.arg(3), "Scale")?.unwrap_or(1.0);
    let s2 = match non_uniform {
        true => opt_num(id, e.arg(4), "Scale2")?.unwrap_or(s1),
        false => s1,
    };
    Ok(Mat4::from_axes(
        origin,
        scale(n1, s1),
        scale(n2, s2),
        UNIT_Z,
    ))
}
