//! Boolean results: a union puts both operands together, and a difference (v0.5.0) cuts the second
//! operand out of the first. The second is a solid, or a half space as Revit writes it for a wall
//! that ends at a sloping roof. A half space has no end, so it is replaced by convex solids that
//! reach beyond the first operand.

use crate::curve::curve_points;
use crate::cut::cut_openings;
use crate::item::item;
use crate::place::{axis2, optional_axis2};
use crate::profile::clean_outline;
use crate::tri::triangulate_polygon;
use crate::util::{invalid, target, State};
use crate::{GeomError, GeomOptions};
use plumb_math::{add, cross, dot, length, lerp, normalize, scale, sub, Aabb, Mat4, Mesh, Vec3};
use plumb_step::{Entity, EntityId, StepFile, Value};

/// Most differences one inside the other that are read.
const MAX_CHAIN: usize = 1000;
/// A point closer than this (m) to the plane of a half space lies on it.
const ON_PLANE: f64 = 1e-9;

/// A convex solid as its flat faces, each counter-clockwise seen from outside.
type Faces = Vec<Vec<Vec3>>;

/// The solids of an IfcBooleanResult or IfcBooleanClippingResult.
pub(crate) fn boolean(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let operator = match e.arg(0).and_then(Value::as_enum) {
        Some(name @ ("UNION" | "DIFFERENCE" | "INTERSECTION")) => name,
        _ => return Err(invalid(id, "unknown boolean operator")),
    };
    if operator == "DIFFERENCE" {
        return difference(file, e, opts, st);
    }
    let first = target(file, id, e.arg(1), "FirstOperand")?.id;
    let mut solids = item(file, first, opts, st)?;
    // The first operand is an upper bound of the intersection.
    if operator == "UNION" {
        let second = target(file, id, e.arg(2), "SecondOperand")?.id;
        solids.append(&mut item(file, second, opts, st)?);
    }
    Ok(solids)
}

/// A difference. When its first operand is a difference too, as in a wall that ends at several
/// roofs, all that is taken away is cut out of the innermost one at once.
fn difference(
    file: &StepFile,
    last: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let mut chain = vec![last];
    let mut first = target(file, last.id, last.arg(1), "FirstOperand")?;
    while (first.is("IFCBOOLEANRESULT") || first.is("IFCBOOLEANCLIPPINGRESULT"))
        && first.arg(0).and_then(Value::as_enum) == Some("DIFFERENCE")
    {
        if chain.len() == MAX_CHAIN {
            return Err(invalid(last.id, "geometry nesting too deep or too large"));
        }
        chain.push(first);
        first = target(file, first.id, first.arg(1), "FirstOperand")?;
    }
    let solids = item(file, first.id, opts, st)?;
    let Some(corners) = box_corners(&solids) else {
        return Ok(solids);
    };
    let mut taken = Vec::new();
    for e in chain.into_iter().rev() {
        // A second operand that cannot be read leaves the first as it is.
        if let Ok(mut more) = second_operand(file, e, &corners, opts, st) {
            taken.append(&mut more);
        }
    }
    Ok(solids
        .iter()
        .map(|solid| cut_openings(solid, &taken))
        .collect())
}

/// The solids that the second operand of a difference takes away from something in the box with
/// these corners.
fn second_operand(
    file: &StepFile,
    e: &Entity,
    corners: &[Vec3; 8],
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let second = target(file, e.id, e.arg(2), "SecondOperand")?;
    let bounded = second.is("IFCPOLYGONALBOUNDEDHALFSPACE");
    if !bounded && !second.is("IFCHALFSPACESOLID") && !second.is("IFCBOXEDHALFSPACE") {
        return item(file, second.id, opts, st);
    }
    let (origin, inward) = half_space(file, second, opts)?;
    let solids = if bounded {
        columns(file, second, corners, opts, st)?
            .into_iter()
            .map(|column| clipped(column, origin, inward))
            .collect()
    } else {
        vec![slab(origin, inward, corners)]
    };
    Ok(solids
        .iter()
        .filter(|faces| !faces.is_empty())
        .map(faces_mesh)
        .collect())
}

/// The corners of the bounding box of some meshes; `None` when they have no triangles.
fn box_corners(meshes: &[Mesh]) -> Option<[Vec3; 8]> {
    let some = meshes.iter().filter(|mesh| !mesh.is_empty());
    let b = some.fold(Aabb::empty(), |b, mesh| b.union(&mesh.aabb()));
    if b.is_empty() {
        return None;
    }
    Some(std::array::from_fn(|k| {
        std::array::from_fn(|axis| {
            if k >> axis & 1 == 0 {
                b.min[axis]
            } else {
                b.max[axis]
            }
        })
    }))
}

/// A point on the plane that bounds a half space, and the direction into its material. The plane's
/// normal points away from the material when AgreementFlag is true.
fn half_space(file: &StepFile, e: &Entity, opts: &GeomOptions) -> Result<(Vec3, Vec3), GeomError> {
    let surface = target(file, e.id, e.arg(0), "BaseSurface")?;
    if !surface.is("IFCPLANE") {
        return Err(GeomError::Unsupported(
            surface.type_name.clone(),
            surface.id,
        ));
    }
    let position = target(file, surface.id, surface.arg(0), "Position")?.id;
    let plane = axis2(file, position, opts)?;
    let agreement = e
        .arg(1)
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid(e.id, "AgreementFlag is missing"))?;
    let normal = normalize(plane.transform_vector([0.0, 0.0, 1.0]));
    let inward = if agreement {
        scale(normal, -1.0)
    } else {
        normal
    };
    Ok((plane.transform_point([0.0; 3]), inward))
}

/// How far a solid that stands for a half space reaches beyond the box of the first operand (m).
fn margin(corners: &[Vec3; 8]) -> f64 {
    1.0 + 0.1 * length(sub(corners[7], corners[0]))
}

/// The half space beyond the plane, as a box that covers the corners with a margin. Empty when all
/// of them are on the other side.
fn slab(origin: Vec3, inward: Vec3, corners: &[Vec3; 8]) -> Faces {
    let extra = margin(corners);
    let u = perpendicular(inward);
    let v = cross(inward, u);
    let range = |axis: Vec3| {
        let along = corners.iter().map(|&c| dot(sub(c, origin), axis));
        along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        })
    };
    let ((u0, u1), (v0, v1), (_, depth)) = (range(u), range(v), range(inward));
    if depth <= 0.0 {
        return Faces::new();
    }
    let ring: Vec<Vec3> = [
        (u0 - extra, v0 - extra),
        (u1 + extra, v0 - extra),
        (u1 + extra, v1 + extra),
        (u0 - extra, v1 + extra),
    ]
    .iter()
    .map(|&(a, b)| add(origin, add(scale(u, a), scale(v, b))))
    .collect();
    column(&ring, scale(inward, depth + extra))
}

/// A unit vector perpendicular to the unit vector `n`.
fn perpendicular(n: Vec3) -> Vec3 {
    let least = (0..3).min_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()));
    let mut e = [0.0; 3];
    e[least.unwrap_or(0)] = 1.0;
    normalize(cross(n, e))
}

/// The solid that a convex ring sweeps along `sweep`, which points to the side from which the ring
/// is counter-clockwise.
fn column(ring: &[Vec3], sweep: Vec3) -> Faces {
    let top: Vec<Vec3> = ring.iter().map(|&p| add(p, sweep)).collect();
    let mut faces: Faces = vec![ring.iter().rev().copied().collect(), top.clone()];
    for (k, &a) in ring.iter().enumerate() {
        let next = (k + 1) % ring.len();
        faces.push(vec![a, ring[next], top[next], top[k]]);
    }
    faces
}

/// The boundary of an IfcPolygonalBoundedHalfSpace, swept both ways beyond the corners: one convex
/// column for a convex boundary, otherwise one for each of its triangles.
fn columns(
    file: &StepFile,
    e: &Entity,
    corners: &[Vec3; 8],
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Faces>, GeomError> {
    let position = optional_axis2(file, e.id, e.arg(2), opts)?.unwrap_or_else(Mat4::identity);
    let curve = target(file, e.id, e.arg(3), "PolygonalBoundary")?.id;
    let points = curve_points(file, curve, opts, st)?;
    let outline = clean_outline(points.iter().map(|p| [p[0], p[1]]).collect());
    let origin = position.transform_point([0.0; 3]);
    let up = position.transform_vector([0.0, 0.0, 1.0]);
    let heights = corners.map(|c| dot(sub(c, origin), up));
    let low = heights.iter().copied().fold(f64::INFINITY, f64::min) - margin(corners);
    let high = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max) + margin(corners);
    let at = |p: [f64; 2]| position.transform_point([p[0], p[1], low]);
    let rings: Vec<Vec<Vec3>> = if is_convex(&outline) {
        vec![outline.iter().map(|&p| at(p)).collect()]
    } else {
        triangulate_polygon(&outline)
            .iter()
            .map(|t| t.iter().map(|&k| at(outline[k as usize])).collect())
            .collect()
    };
    Ok(rings
        .iter()
        .map(|ring| column(ring, scale(up, high - low)))
        .collect())
}

/// True if every corner of a counter-clockwise outline turns left by more than rounding.
fn is_convex(outline: &[[f64; 2]]) -> bool {
    let n = outline.len();
    n >= 3
        && (0..n).all(|k| {
            let (a, b, c) = (outline[k], outline[(k + 1) % n], outline[(k + 2) % n]);
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            d[0] * e[1] - d[1] * e[0] > 1e-9 * d[0].hypot(d[1]) * e[0].hypot(e[1])
        })
}

/// The part of a convex solid on the side of a plane that `inward` points to; empty when it is all
/// on the other side.
fn clipped(faces: Faces, origin: Vec3, inward: Vec3) -> Faces {
    let value = |p: Vec3| {
        let v = dot(sub(p, origin), inward);
        if v.abs() < ON_PLANE {
            0.0
        } else {
            v
        }
    };
    if faces.iter().flatten().all(|&p| value(p) >= 0.0) {
        return faces;
    }
    let mut out = Faces::new();
    let mut rim: Vec<Vec3> = Vec::new();
    for face in &faces {
        let mut kept = Vec::with_capacity(face.len() + 1);
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let (va, vb) = (value(a), value(b));
            if va >= 0.0 {
                kept.push(a);
            }
            if va == 0.0 {
                rim.push(a);
            }
            if va * vb < 0.0 {
                // From the kept end, so that both faces at this edge get the same point.
                let p = if va > 0.0 {
                    lerp(a, b, va / (va - vb))
                } else {
                    lerp(b, a, vb / (vb - va))
                };
                kept.push(p);
                rim.push(p);
            }
        }
        if kept.iter().any(|&p| value(p) > 0.0) {
            out.push(kept);
        }
    }
    if !out.is_empty() {
        out.push(cap(&rim, inward));
    }
    out
}

/// The face that closes a clipped solid: the points of its rim in order, seen from outside, which
/// is the side that `inward` points away from.
fn cap(rim: &[Vec3], inward: Vec3) -> Vec<Vec3> {
    let mut points: Vec<Vec3> = Vec::new();
    for &p in rim {
        if points.iter().all(|&q| length(sub(p, q)) > ON_PLANE) {
            points.push(p);
        }
    }
    let count = points.len().max(1) as f64;
    let middle = scale(points.iter().fold([0.0; 3], |s, &p| add(s, p)), 1.0 / count);
    let u = perpendicular(inward);
    let v = cross(u, inward);
    let angle = |p: Vec3| {
        let d = sub(p, middle);
        dot(d, v).atan2(dot(d, u))
    };
    points.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
    points
}

/// A mesh of convex faces, each with its own vertices.
fn faces_mesh(faces: &Faces) -> Mesh {
    let mut mesh = Mesh::new();
    for face in faces {
        let first = mesh.positions.len() as u32;
        mesh.positions.extend_from_slice(face);
        for k in 1..face.len().saturating_sub(1) as u32 {
            mesh.triangles.push([first, first + k, first + k + 1]);
        }
    }
    mesh
}
