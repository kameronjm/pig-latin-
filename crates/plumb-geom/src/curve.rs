//! Curves as point sequences in metres: IfcPolyline, IfcIndexedPolyCurve and IfcCompositeCurve.
//! Points are 3D; 2D curves have z = 0.

use crate::util::{coords, coords3, ent, invalid, is_absent, list, target};
use crate::{GeomError, GeomOptions};
use plumb_math::{add, cross, dot, length, normalize, scale, sub, Vec3};
use plumb_step::{Entity, EntityId, StepFile, Value};
use std::f64::consts::TAU;

/// Points of a curve, counter-clockwise or in parameter order, as written in the file.
pub(crate) fn curve_points(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
) -> Result<Vec<Vec3>, GeomError> {
    let e = ent(file, id)?;
    let ls = opts.length_scale;
    match e.type_name.to_ascii_uppercase().as_str() {
        "IFCPOLYLINE" => polyline(file, id, e, ls),
        "IFCINDEXEDPOLYCURVE" => indexed(file, id, e, opts),
        "IFCCOMPOSITECURVE" => composite(file, id, e, ls),
        _ => Err(GeomError::Unsupported(e.type_name.clone(), id)),
    }
}

/// Appends `p` unless it repeats the last point.
pub(crate) fn push_point(out: &mut Vec<Vec3>, p: Vec3) {
    if out.last() != Some(&p) {
        out.push(p);
    }
}

/// IfcPolyline: the points, with a repeated closing point dropped.
fn polyline(file: &StepFile, owner: EntityId, e: &Entity, ls: f64) -> Result<Vec<Vec3>, GeomError> {
    let mut pts: Vec<Vec3> = Vec::new();
    for v in list(owner, e.arg(0), "polyline points")? {
        push_point(
            &mut pts,
            coords(file, owner, Some(v), ls, "polyline point")?,
        );
    }
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    Ok(pts)
}

/// IfcIndexedPolyCurve: the point list, in order or through the given line and arc segments.
fn indexed(
    file: &StepFile,
    owner: EntityId,
    e: &Entity,
    opts: &GeomOptions,
) -> Result<Vec<Vec3>, GeomError> {
    let ls = opts.length_scale;
    let pl = target(file, owner, e.arg(0), "Points")?;
    let mut all: Vec<Vec3> = Vec::new();
    for row in list(owner, pl.arg(0), "CoordList")? {
        let r = row
            .as_list()
            .ok_or_else(|| invalid(owner, "point row must be a list"))?;
        all.push(coords3(owner, r, ls)?);
    }
    let segments = e.arg(1);
    if is_absent(segments) {
        let mut out = Vec::with_capacity(all.len());
        for p in all {
            push_point(&mut out, p);
        }
        return Ok(out);
    }
    let pick = |i: i64| -> Result<Vec3, GeomError> {
        usize::try_from(i)
            .ok()
            .filter(|k| (1..=all.len()).contains(k))
            .map(|k| all[k - 1])
            .ok_or_else(|| invalid(owner, "point index out of range"))
    };
    let steps = (crate::util::seg_count(opts) / 4).max(2);
    let mut out: Vec<Vec3> = Vec::new();
    for seg in list(owner, segments, "Segments")? {
        let (name, idx) = index_entry(owner, seg)?;
        match name.as_str() {
            "IFCLINEINDEX" => {
                if idx.len() < 2 {
                    return Err(invalid(owner, "line index needs at least 2 points"));
                }
                for &i in &idx {
                    push_point(&mut out, pick(i)?);
                }
            }
            "IFCARCINDEX" => {
                if idx.len() != 3 {
                    return Err(invalid(owner, "arc index needs 3 points"));
                }
                let (a, b, c) = (pick(idx[0])?, pick(idx[1])?, pick(idx[2])?);
                for p in arc_points(a, b, c, steps) {
                    push_point(&mut out, p);
                }
            }
            _ => return Err(GeomError::Unsupported(name, owner)),
        }
    }
    Ok(out)
}

/// The name and integer values of a typed segment such as `IFCLINEINDEX((1,2))`.
fn index_entry(owner: EntityId, v: &Value) -> Result<(String, Vec<i64>), GeomError> {
    let Value::Typed(name, inner) = v else {
        return Err(invalid(owner, "curve segment must be a typed index"));
    };
    let mut items: &[Value] = inner
        .as_list()
        .ok_or_else(|| invalid(owner, "curve segment index list expected"))?;
    if let [single] = items {
        if let Some(l) = single.as_list() {
            items = l;
        }
    }
    let idx = items
        .iter()
        .map(|x| {
            x.as_i64()
                .ok_or_else(|| invalid(owner, "curve index must be an integer"))
        })
        .collect::<Result<Vec<i64>, GeomError>>()?;
    Ok((name.to_ascii_uppercase(), idx))
}

/// IfcCompositeCurve over polyline parents; SameSense `.F.` reverses a segment.
fn composite(
    file: &StepFile,
    owner: EntityId,
    e: &Entity,
    ls: f64,
) -> Result<Vec<Vec3>, GeomError> {
    let mut out: Vec<Vec3> = Vec::new();
    for s in list(owner, e.arg(0), "Segments")? {
        let seg = target(file, owner, Some(s), "composite curve segment")?;
        let same_sense = seg.arg(1).and_then(Value::as_bool).unwrap_or(true);
        let parent = target(file, owner, seg.arg(2), "ParentCurve")?;
        if !parent.is("IFCPOLYLINE") {
            return Err(GeomError::Unsupported(parent.type_name.clone(), parent.id));
        }
        let mut pts = polyline(file, parent.id, parent, ls)?;
        if !same_sense {
            pts.reverse();
        }
        for p in pts {
            push_point(&mut out, p);
        }
    }
    Ok(out)
}

/// Sampled arc from `a` through `b` to `c` (a circle through the three points),
/// with `steps` segments. Collinear points give the three points themselves.
pub(crate) fn arc_points(a: Vec3, b: Vec3, c: Vec3, steps: usize) -> Vec<Vec3> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let n = cross(ab, ac);
    let nn = dot(n, n);
    let denom = dot(ab, ab) * dot(ac, ac);
    if nn <= 1e-20 * denom {
        return vec![a, b, c];
    }
    // Circumcentre relative to a: ((|ab|^2 ac - |ac|^2 ab) x n) / (2 |n|^2).
    let rel = scale(
        cross(sub(scale(ac, dot(ab, ab)), scale(ab, dot(ac, ac))), n),
        1.0 / (2.0 * nn),
    );
    let centre = add(a, rel);
    let radial = sub(a, centre);
    let r = length(radial);
    if r <= 0.0 {
        return vec![a, b, c];
    }
    let u = scale(radial, 1.0 / r);
    let w = cross(normalize(n), u);
    let angle = |p: Vec3| {
        let d = sub(p, centre);
        dot(d, w).atan2(dot(d, u))
    };
    let tb = angle(b).rem_euclid(TAU);
    let tc = angle(c).rem_euclid(TAU);
    let sweep = if tb < tc { tc } else { tc - TAU };
    (0..=steps)
        .map(|k| {
            let t = sweep * k as f64 / steps as f64;
            add(centre, add(scale(u, r * t.cos()), scale(w, r * t.sin())))
        })
        .collect()
}
