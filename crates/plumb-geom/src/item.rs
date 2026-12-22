//! Representation items: solids, faceted and tessellated surfaces, mapped items and primitives.
//! Booleans are in `boolean`. Each item is meshed in its own representation space, in metres.

use crate::boolean::boolean;
use crate::curve::curve_points;
use crate::cut::{cut_openings, without_holes};
use crate::place::{axis2, frame, operator3d, optional_axis2};
use crate::profile::{ellipse, holes, profile};
use crate::tri::{degenerate_triangle, face_with_holes, loop_triangles, triangulate_polygon};
use crate::util::{
    append_mesh, coord_list, coords, ent, invalid, is_absent, list, nonneg_length, seg_count,
    target, Rows, State,
};
use crate::weld::joined;
use crate::{GeomError, GeomOptions};
use plumb_math::{add, cross, dot, length, scale, sub, Aabb, Mat4, Mesh, Vec3};
use plumb_step::{Entity, EntityId, StepFile, Value};

/// The solids of one representation item, a mesh for each (nested items go through `st`). (v0.5.0)
/// A union and a mapped item can have several. They may overlap, and what is cut out of the item is
/// cut out of each.
pub(crate) fn item(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    st.nested(id, |st| item_body(file, id, opts, st))
}

/// Puts the solids of an item, a representation or a product together in one mesh.
pub(crate) fn together(owner: EntityId, solids: &[Mesh]) -> Result<Mesh, GeomError> {
    let mut mesh = Mesh::new();
    for solid in solids {
        append_mesh(&mut mesh, owner, solid)?;
    }
    Ok(mesh)
}

fn item_body(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let e = ent(file, id)?;
    let ls = opts.length_scale;
    let mesh = match e.type_name.to_ascii_uppercase().as_str() {
        "IFCMAPPEDITEM" => return mapped(file, id, e, opts, st),
        "IFCBOOLEANRESULT" | "IFCBOOLEANCLIPPINGRESULT" => return boolean(file, id, e, opts, st),
        "IFCCSGSOLID" => {
            let root = target(file, id, e.arg(0), "TreeRootExpression")?.id;
            return item(file, root, opts, st);
        }
        "IFCEXTRUDEDAREASOLID" | "IFCEXTRUDEDAREASOLIDTAPERED" => extruded(file, id, e, opts, st),
        "IFCFACETEDBREP" | "IFCFACETEDBREPWITHVOIDS" => {
            let shell = target(file, id, e.arg(0), "outer shell")?;
            shell_mesh(file, shell, ls)
        }
        "IFCSHELLBASEDSURFACEMODEL" | "IFCFACEBASEDSURFACEMODEL" => {
            let mut mesh = Mesh::new();
            for v in list(id, e.arg(0), "shells")?.iter() {
                let shell = target(file, id, Some(v), "shell")?;
                let part = shell_mesh(file, shell, ls)?;
                append_mesh(&mut mesh, id, &part)?;
            }
            Ok(mesh)
        }
        "IFCTRIANGULATEDFACESET" => triangulated_face_set(file, id, e, ls),
        "IFCPOLYGONALFACESET" => polygonal_face_set(file, id, e, ls),
        "IFCBOUNDINGBOX" => bounding_box(file, id, e, ls),
        "IFCBLOCK" => block(file, id, e, opts),
        "IFCRIGHTCIRCULARCYLINDER" => cylinder(file, id, e, opts),
        "IFCSWEPTDISKSOLID" => swept_disk(file, id, e, opts, st),
        "IFCFIXEDREFERENCESWEPTAREASOLID" => fixed_reference_swept(file, id, e, opts, st),
        _ => Err(GeomError::Unsupported(e.type_name.clone(), id)),
    };
    Ok(vec![mesh?])
}

/// The solids of a list of item references. Failing items are skipped when at least one item
/// succeeds; when every item fails the first error is returned. An empty list gives none.
pub(crate) fn collect_items(
    file: &StepFile,
    owner: EntityId,
    items: &[Value],
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let mut solids = Vec::new();
    let mut first_err: Option<GeomError> = None;
    let mut any_ok = false;
    for v in items {
        let r = match v.as_ref_id() {
            Some(child) => item(file, child, opts, st),
            None => Err(invalid(owner, "representation item must be a reference")),
        };
        match r {
            Ok(mut more) => {
                any_ok = true;
                solids.append(&mut more);
            }
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    match first_err {
        Some(err) if !any_ok => Err(err),
        _ => Ok(solids),
    }
}

/// Reverses a triangle list if the mesh is inside-out, so the mesh is outward oriented.
///
/// The decision is the sign of the sum over triangles of `dot(a - p, cross(b - p, c - p))`,
/// taken about `p`, the mesh's first vertex (v0.4.1). For a closed mesh this is six times
/// `signed_volume()` in exact arithmetic, and positive for an outward mesh, but the
/// origin-based sum cancels badly far from the origin, so the decision is made about a vertex
/// of the mesh instead, and it does not depend on where the mesh lies. Triangles that name a
/// missing vertex are skipped (`Mesh::triangle` would panic on them; the callers never build
/// such meshes). An empty mesh (no positions or no triangles) is left unchanged, and so is a
/// mesh whose sum is NaN, because `NaN < 0.0` is false.
pub(crate) fn orient_outward(mesh: &mut Mesh) {
    let Some(&p) = mesh.positions.first() else {
        return;
    };
    let positions = &mesh.positions;
    let volume: f64 = mesh
        .triangles
        .iter()
        .filter_map(|t| {
            let a = sub(*positions.get(t[0] as usize)?, p);
            let b = sub(*positions.get(t[1] as usize)?, p);
            let c = sub(*positions.get(t[2] as usize)?, p);
            Some(dot(a, cross(b, c)))
        })
        .sum();
    if volume < 0.0 {
        for t in mesh.triangles.iter_mut() {
            t.swap(1, 2);
        }
    }
}

/// A closed prism between two rings with the same vertex count. Both rings must be
/// counter-clockwise seen from the direction of travel; `caps` triangulates that ring
/// counter-clockwise. The bottom cap is reversed.
pub(crate) fn prism(bottom: &[Vec3], top: &[Vec3], caps: &[[u32; 3]]) -> Mesh {
    let n = bottom.len() as u32;
    let mut positions = Vec::with_capacity(2 * bottom.len());
    positions.extend_from_slice(bottom);
    positions.extend_from_slice(top);
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(2 * caps.len() + 2 * bottom.len());
    for t in caps {
        triangles.push([t[0], t[2], t[1]]);
    }
    for t in caps {
        triangles.push([t[0] + n, t[1] + n, t[2] + n]);
    }
    for k in 0..n {
        let j = (k + 1) % n;
        triangles.push([k, j, n + j]);
        triangles.push([k, n + j, n + k]);
    }
    Mesh {
        positions,
        triangles,
    }
}

/// Fan triangulation of a convex counter-clockwise ring with `n` vertices.
fn fan(n: usize) -> Vec<[u32; 3]> {
    (1..n.saturating_sub(1))
        .map(|k| [0, k as u32, k as u32 + 1])
        .collect()
}

/// IfcExtrudedAreaSolid, and the tapered variant, whose top cap has an outline of its own.
fn extruded(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Mesh, GeomError> {
    let ls = opts.length_scale;
    let swept = target(file, id, e.arg(0), "SweptArea")?;
    let outline = profile(file, swept.id, opts, st)?;
    let position = optional_axis2(file, id, e.arg(1), opts)?;
    let dir = crate::util::opt_coords(file, id, e.arg(2), 1.0, "ExtrudedDirection")?
        .ok_or_else(|| invalid(id, "ExtrudedDirection is missing"))?;
    let dir_len = length(dir);
    if dir_len <= 1e-12 {
        return Err(invalid(id, "zero-length ExtrudedDirection"));
    }
    let depth = crate::util::length(id, e.arg(3), "Depth", ls)?;
    if depth == 0.0 || outline.len() < 3 {
        return Ok(Mesh::new());
    }
    let caps = crate::tri::triangulate_polygon(&outline);
    if caps.is_empty() {
        return Ok(Mesh::new());
    }
    let v = scale(dir, depth / dir_len);
    // (v0.5.0) The corners of a tapered solid's caps belong together one by one.
    let end = if e.is("IFCEXTRUDEDAREASOLIDTAPERED") {
        let end = target(file, id, e.arg(4), "EndSweptArea");
        end.and_then(|end| profile(file, end.id, opts, st))
            .ok()
            .filter(|end| end.len() == outline.len())
            .map(|end| matched(&outline, end))
    } else {
        None
    };
    let mut mesh = swept_outline(&outline, end.as_deref().unwrap_or(&outline), &caps, v);
    // (v0.5.0) The holes of the profile go through the solid.
    let through: Vec<Mesh> = holes(file, swept.id, opts, st)?
        .iter()
        .map(|hole| swept_outline(hole, hole, &crate::tri::triangulate_polygon(hole), v))
        .collect();
    if !through.is_empty() {
        mesh = cut_openings(&mesh, &through);
    }
    if let Some(m) = position {
        mesh.transform(&m);
    }
    orient_outward(&mut mesh);
    Ok(mesh)
}

/// `end` from the corner that belongs to the first one of `outline`, which has as many. A file may
/// list the two the other way round or from different corners; the corners that belong together are
/// those that lie nearest to each other in all. Outlines of more than 1,000 corners stay as listed.
fn matched(outline: &[[f64; 2]], mut end: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let n = end.len();
    let apart = |first: usize| -> f64 {
        let ends = end.iter().cycle().skip(first);
        let squares = outline.iter().zip(ends).map(|(a, b)| {
            let (x, y) = (a[0] - b[0], a[1] - b[1]);
            x * x + y * y
        });
        squares.sum()
    };
    let (mut best, mut least) = (0, apart(0));
    for first in 1..if n > 1000 { 1 } else { n } {
        let sum = apart(first);
        if sum < least * (1.0 - 1e-9) {
            (best, least) = (first, sum);
        }
    }
    end.rotate_left(best);
    end
}

/// The solid between a counter-clockwise outline in the xy plane and `end`, an outline with as many
/// corners, moved by `v`; turned outwards.
fn swept_outline(outline: &[[f64; 2]], end: &[[f64; 2]], caps: &[[u32; 3]], v: Vec3) -> Mesh {
    let bottom: Vec<Vec3> = outline.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let top: Vec<Vec3> = end.iter().map(|p| add([p[0], p[1], 0.0], v)).collect();
    let mut mesh = prism(&bottom, &top, caps);
    orient_outward(&mut mesh);
    mesh
}

/// Outward-oriented mesh of an IfcClosedShell or IfcOpenShell (or connected face set).
fn shell_mesh(file: &StepFile, shell: &Entity, ls: f64) -> Result<Mesh, GeomError> {
    let mut mesh = Mesh::new();
    let mut in_pieces = false;
    for f in list(shell.id, shell.arg(0), "CfsFaces")?.iter() {
        let face = target(file, shell.id, Some(f), "face")?;
        in_pieces |= add_face(file, face, ls, &mut mesh)?;
    }
    Ok(if in_pieces { joined(&mesh) } else { mesh })
}

/// Triangulates one face: its outer bound (or its first bound), reversed for `.F.`, without the
/// inside of its other bounds (v0.5.0). Returns whether it had to be cut into pieces for them, whose
/// corners the faces beside it do not have.
fn add_face(file: &StepFile, face: &Entity, ls: f64, mesh: &mut Mesh) -> Result<bool, GeomError> {
    let bounds = list(face.id, face.arg(0), "face bounds")?;
    let resolved = bounds
        .iter()
        .map(|b| target(file, face.id, Some(b), "face bound"))
        .collect::<Result<Vec<&Entity>, GeomError>>()?;
    let chosen = resolved
        .iter()
        .copied()
        .find(|b| b.is("IFCFACEOUTERBOUND"))
        .or_else(|| resolved.first().copied());
    let Some(bound) = chosen else {
        return Ok(false);
    };
    let lp = target(file, bound.id, bound.arg(0), "face loop")?;
    let reversed = bound.arg(1).and_then(Value::as_bool) == Some(false);
    let mut pts = loop_points(file, lp, ls)?;
    if reversed {
        pts.reverse();
    }
    let inner = resolved
        .iter()
        .filter(|b| b.id != bound.id)
        .map(|b| {
            let inner = target(file, b.id, b.arg(0), "face loop")?;
            loop_points(file, inner, ls)
        })
        .collect::<Result<Vec<Vec<Vec3>>, GeomError>>()?;
    if inner.is_empty() {
        append_loop(mesh, lp.id, &pts)?;
        return Ok(false);
    }
    let (face, exact) = pierced(&pts, &inner);
    append_mesh(mesh, lp.id, &face)?;
    Ok(!exact)
}

/// A flat face without its holes, and whether it has no corners but those of its loops.
fn pierced(outer: &[Vec3], inner: &[Vec<Vec3>]) -> (Mesh, bool) {
    match face_with_holes(outer, inner) {
        Some(face) => (face, true),
        None => (without_holes(outer, inner), false),
    }
}

/// The points of an IfcPolyLoop.
fn loop_points(file: &StepFile, lp: &Entity, ls: f64) -> Result<Vec<Vec3>, GeomError> {
    if !lp.is("IFCPOLYLOOP") {
        return Err(GeomError::Unsupported(lp.type_name.clone(), lp.id));
    }
    list(lp.id, lp.arg(0), "polygon points")?
        .iter()
        .map(|v| coords(file, lp.id, Some(v), ls, "loop point"))
        .collect()
}

/// Appends the triangulation of a planar loop as its own vertices.
fn append_loop(mesh: &mut Mesh, owner: EntityId, pts: &[Vec3]) -> Result<(), GeomError> {
    let triangles = loop_triangles(pts);
    if triangles.is_empty() {
        return Ok(());
    }
    let part = Mesh {
        positions: pts.to_vec(),
        triangles,
    };
    append_mesh(mesh, owner, &part)
}

/// Coordinate list of a point-list entity (IfcCartesianPointList2D or 3D), in metres.
fn coord_points(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    ls: f64,
) -> Result<Vec<Vec3>, GeomError> {
    let pl = target(file, owner, v, "coordinate list")?;
    coord_list(owner, pl.arg(0), ls, "coordinate row must be a list")
}

/// Optional PnIndex: a 0-based coordinate index for every 1-based PnIndex value.
fn pn_map(
    owner: EntityId,
    v: Option<&Value>,
    count: usize,
) -> Result<Option<Vec<usize>>, GeomError> {
    if is_absent(v) {
        return Ok(None);
    }
    let mut map = Vec::new();
    for x in list(owner, v, "PnIndex")?.iter() {
        let n = x
            .as_i64()
            .ok_or_else(|| invalid(owner, "PnIndex must hold integers"))?;
        match usize::try_from(n).ok().filter(|k| (1..=count).contains(k)) {
            Some(k) => map.push(k - 1),
            None => return Err(invalid(owner, "PnIndex value out of range")),
        }
    }
    Ok(Some(map))
}

/// Coordinate index (1-based, through PnIndex when present) as a 0-based coordinate index.
fn map_index(
    owner: EntityId,
    n: i64,
    pn: Option<&[usize]>,
    count: usize,
) -> Result<u32, GeomError> {
    let bad = || invalid(owner, "point index out of range");
    let k = match usize::try_from(n) {
        Ok(k) if k >= 1 => k - 1,
        _ => return Err(bad()),
    };
    let coord = match pn {
        Some(map) => *map.get(k).ok_or_else(bad)?,
        None => k,
    };
    if coord < count {
        Ok(coord as u32)
    } else {
        Err(bad())
    }
}

/// IfcTriangulatedFaceSet: shared coordinates, triangles from CoordIndex.
fn triangulated_face_set(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    ls: f64,
) -> Result<Mesh, GeomError> {
    let coords_list = coord_points(file, id, e.arg(0), ls)?;
    let count = coords_list.len();
    let pn = pn_map(id, e.arg(4), count)?;
    let rows = Rows::of(id, e.arg(3), "CoordIndex")?;
    let mut triangles = Vec::with_capacity(rows.len());
    for k in 0..rows.len() {
        let r = rows
            .row(k)
            .ok_or_else(|| invalid(id, "triangle must be a list"))?;
        if r.len() != 3 {
            return Err(invalid(id, "triangle needs 3 indices"));
        }
        let mut g = [0u32; 3];
        for (j, slot) in g.iter_mut().enumerate() {
            let n = r
                .get(j)
                .as_i64()
                .ok_or_else(|| invalid(id, "triangle index must be an integer"))?;
            *slot = map_index(id, n, pn.as_deref(), count)?;
        }
        let p = g.map(|k| coords_list[k as usize]);
        if degenerate_triangle(p[0], p[1], p[2]) {
            continue;
        }
        triangles.push(g);
    }
    Ok(Mesh {
        positions: coords_list,
        triangles,
    })
}

/// IfcPolygonalFaceSet: shared coordinates, each face triangulated.
fn polygonal_face_set(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    ls: f64,
) -> Result<Mesh, GeomError> {
    let coords_list = coord_points(file, id, e.arg(0), ls)?;
    let count = coords_list.len();
    let pn = pn_map(id, e.arg(3), count)?;
    let mut triangles = Vec::new();
    let mut open_faces = Mesh::new();
    let mut in_pieces = false;
    for f in list(id, e.arg(2), "Faces")?.iter() {
        let face = target(file, id, Some(f), "face")?;
        let refs = list(face.id, face.arg(0), "CoordIndex")?;
        let mut globals = Vec::with_capacity(refs.len());
        for v in refs.iter() {
            let n = v
                .as_i64()
                .ok_or_else(|| invalid(face.id, "face index must be an integer"))?;
            globals.push(map_index(face.id, n, pn.as_deref(), count)?);
        }
        let pts: Vec<Vec3> = globals.iter().map(|&g| coords_list[g as usize]).collect();
        if face.is("IFCINDEXEDPOLYGONALFACEWITHVOIDS") {
            // (v0.5.0) Joined to the other faces at the end.
            let mut inner: Vec<Vec<Vec3>> = Vec::new();
            for hole in list(face.id, face.arg(1), "InnerCoordIndices")?.iter() {
                let refs = list(face.id, Some(hole), "InnerCoordIndices")?;
                let mut points = Vec::with_capacity(refs.len());
                for v in refs.iter() {
                    let n = v
                        .as_i64()
                        .ok_or_else(|| invalid(face.id, "face index must be an integer"))?;
                    let k = map_index(face.id, n, pn.as_deref(), count)?;
                    points.push(coords_list[k as usize]);
                }
                inner.push(points);
            }
            let (face, exact) = pierced(&pts, &inner);
            append_mesh(&mut open_faces, id, &face)?;
            in_pieces |= !exact;
            continue;
        }
        for t in loop_triangles(&pts) {
            triangles.push([
                globals[t[0] as usize],
                globals[t[1] as usize],
                globals[t[2] as usize],
            ]);
        }
    }
    let mut mesh = Mesh {
        positions: coords_list,
        triangles,
    };
    if open_faces.is_empty() {
        return Ok(mesh);
    }
    append_mesh(&mut mesh, id, &open_faces)?;
    Ok(if in_pieces { joined(&mesh) } else { mesh })
}

/// IfcMappedItem: the mapped representation transformed by Target * Origin.
fn mapped(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Mesh>, GeomError> {
    let source = target(file, id, e.arg(0), "MappingSource")?;
    let origin_id = target(file, source.id, source.arg(0), "MappingOrigin")?.id;
    let origin = axis2(file, origin_id, opts)?;
    let rep = target(file, source.id, source.arg(1), "MappedRepresentation")?;
    let op_id = target(file, id, e.arg(1), "MappingTarget")?.id;
    let op = operator3d(file, op_id, opts)?;
    let items = list(rep.id, rep.arg(3), "Items")?;
    let mut solids = collect_items(file, rep.id, &items, opts, st)?;
    let place = op.mul(&origin);
    solids.iter_mut().for_each(|solid| solid.transform(&place));
    Ok(solids)
}

/// IfcBoundingBox: the box from its corner along positive x, y and z.
fn bounding_box(file: &StepFile, id: EntityId, e: &Entity, ls: f64) -> Result<Mesh, GeomError> {
    let corner = coords(file, id, e.arg(0), ls, "Corner")?;
    let d = [
        nonneg_length(id, e.arg(1), "XDim", ls)?,
        nonneg_length(id, e.arg(2), "YDim", ls)?,
        nonneg_length(id, e.arg(3), "ZDim", ls)?,
    ];
    if d.contains(&0.0) {
        return Ok(Mesh::new());
    }
    let max = [corner[0] + d[0], corner[1] + d[1], corner[2] + d[2]];
    Ok(Mesh::box_mesh(&Aabb { min: corner, max }))
}

/// IfcBlock: a box from the Position origin along its positive x, y and z.
fn block(file: &StepFile, id: EntityId, e: &Entity, opts: &GeomOptions) -> Result<Mesh, GeomError> {
    let ls = opts.length_scale;
    let d = [
        nonneg_length(id, e.arg(1), "XLength", ls)?,
        nonneg_length(id, e.arg(2), "YLength", ls)?,
        nonneg_length(id, e.arg(3), "ZLength", ls)?,
    ];
    if d.contains(&0.0) {
        return Ok(Mesh::new());
    }
    let pos = optional_axis2(file, id, e.arg(0), opts)?.unwrap_or_else(Mat4::identity);
    let mut mesh = Mesh::box_mesh(&Aabb {
        min: [0.0; 3],
        max: d,
    });
    mesh.transform(&pos);
    Ok(mesh)
}

/// IfcRightCircularCylinder: z from 0 to Height, `circle_segments` sides.
fn cylinder(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
) -> Result<Mesh, GeomError> {
    let ls = opts.length_scale;
    let h = nonneg_length(id, e.arg(1), "Height", ls)?;
    let r = nonneg_length(id, e.arg(2), "Radius", ls)?;
    if h == 0.0 || r == 0.0 {
        return Ok(Mesh::new());
    }
    let pos = optional_axis2(file, id, e.arg(0), opts)?.unwrap_or_else(Mat4::identity);
    let ring = ellipse(r, r, seg_count(opts));
    let caps = fan(ring.len());
    let bottom: Vec<Vec3> = ring.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let top: Vec<Vec3> = ring.iter().map(|p| [p[0], p[1], h]).collect();
    let mut mesh = prism(&bottom, &top, &caps);
    mesh.transform(&pos);
    orient_outward(&mut mesh);
    Ok(mesh)
}

/// IfcSweptDiskSolid: one closed prism per directrix segment, joints may overlap. A whole
/// circle or ellipse directrix is closed, so its wrap-around segment is swept too.
fn swept_disk(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Mesh, GeomError> {
    let r = nonneg_length(id, e.arg(1), "Radius", opts.length_scale)?;
    let directrix = target(file, id, e.arg(0), "Directrix")?;
    let mut pts = curve_points(file, directrix.id, opts, st)?;
    let mut mesh = Mesh::new();
    if r == 0.0 {
        return Ok(mesh);
    }
    if directrix.is("IFCCIRCLE") || directrix.is("IFCELLIPSE") {
        if let Some(&first) = pts.first() {
            pts.push(first);
        }
    }
    let n = seg_count(opts);
    let ring2d = ellipse(r, r, n);
    let caps = fan(n);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = sub(b, a);
        if length(d) <= 0.0 {
            continue;
        }
        let (x, y, _) = crate::place::frame(id, Some(d), None)?;
        let ring_at = |c: Vec3| -> Vec<Vec3> {
            ring2d
                .iter()
                .map(|p| add(c, add(scale(x, p[0]), scale(y, p[1]))))
                .collect()
        };
        let mut piece = prism(&ring_at(a), &ring_at(b), &caps);
        orient_outward(&mut piece);
        append_mesh(&mut mesh, id, &piece)?;
    }
    Ok(mesh)
}

/// IfcFixedReferenceSweptAreaSolid (v0.4.1): the profile is swept along each segment of the
/// directrix. The profile's x axis lies along the projection of the FixedReference onto the
/// plane normal to the segment (any perpendicular direction if that projection is zero).
/// StartParam and EndParam are ignored; a whole circle or ellipse directrix is closed. Each
/// segment gives one closed prism (joints may overlap); the result is transformed by Position.
fn fixed_reference_swept(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Mesh, GeomError> {
    let swept = target(file, id, e.arg(0), "SweptArea")?;
    let outline = profile(file, swept.id, opts, st)?;
    let position = optional_axis2(file, id, e.arg(1), opts)?;
    let directrix = target(file, id, e.arg(2), "Directrix")?;
    let fixed = coords(file, id, e.arg(5), 1.0, "FixedReference")?;
    let mut pts = curve_points(file, directrix.id, opts, st)?;
    if directrix.is("IFCCIRCLE") || directrix.is("IFCELLIPSE") {
        if let Some(&first) = pts.first() {
            pts.push(first);
        }
    }
    let mut mesh = Mesh::new();
    if outline.len() < 3 {
        return Ok(mesh);
    }
    let caps = triangulate_polygon(&outline);
    if caps.is_empty() {
        return Ok(mesh);
    }
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = sub(b, a);
        if length(d) <= 1e-12 {
            continue;
        }
        let (x, y, _) = frame(id, Some(d), Some(fixed))?;
        let ring_at = |c: Vec3| -> Vec<Vec3> {
            outline
                .iter()
                .map(|p| add(c, add(scale(x, p[0]), scale(y, p[1]))))
                .collect()
        };
        let mut piece = prism(&ring_at(a), &ring_at(b), &caps);
        orient_outward(&mut piece);
        append_mesh(&mut mesh, id, &piece)?;
    }
    if let Some(m) = position {
        mesh.transform(&m);
    }
    Ok(mesh)
}
