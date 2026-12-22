//! Curves as point sequences in metres: IfcPolyline, IfcIndexedPolyCurve, IfcCompositeCurve,
//! IfcCircle, IfcEllipse and IfcTrimmedCurve (v0.3). Points are 3D; 2D curves have z = 0.

use crate::place::axis2;
use crate::util::{
    coord_list, coords, curve_segments, ent, invalid, is_absent, length as file_length, list, num,
    opt_coords, target, State,
};
use crate::{GeomError, GeomOptions};
use plumb_math::{add, cross, distance, dot, length, normalize, scale, sub, Mat4, Vec3};
use plumb_step::{Entity, EntityId, StepFile, Value};
use std::borrow::Cow;
use std::f64::consts::TAU;

/// Points closer than this (metres) are one point.
pub(crate) const MERGE_TOL: f64 = 1e-9;

/// Most nested IfcCompositeCurve levels; the outermost composite is level 1.
const MAX_COMPOSITE_LEVELS: u32 = 16;

/// Tolerance on the sample-count ratio, so that exact fractions such as a quarter turn are
/// not rounded up by floating-point noise from degree-to-radian conversion.
const SAMPLE_TOL: f64 = 1e-9;

/// Points of a curve, counter-clockwise or in parameter order, as written in the file.
pub(crate) fn curve_points(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Vec3>, GeomError> {
    curve_at(file, id, opts, st, 0)
}

/// `levels` is the number of composite curves enclosing this one.
fn curve_at(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
    levels: u32,
) -> Result<Vec<Vec3>, GeomError> {
    let e = ent(file, id)?;
    st.charge(id)?;
    let ls = opts.length_scale;
    match e.type_name.to_ascii_uppercase().as_str() {
        "IFCPOLYLINE" => polyline(file, id, e, ls),
        "IFCINDEXEDPOLYCURVE" => indexed(file, id, e, opts),
        "IFCCOMPOSITECURVE" => composite(file, id, e, opts, st, levels),
        "IFCCIRCLE" | "IFCELLIPSE" => {
            let c = conic(file, id, e, opts)?;
            let n = curve_segments(opts);
            let mut out = Vec::with_capacity(n);
            for k in 0..n {
                push_point(&mut out, c.at(TAU * k as f64 / n as f64));
            }
            Ok(out)
        }
        "IFCTRIMMEDCURVE" => trimmed(file, id, e, opts, st),
        _ => Err(GeomError::Unsupported(e.type_name.clone(), id)),
    }
}

/// Appends `p` unless it is within `MERGE_TOL` of the last point.
pub(crate) fn push_point(out: &mut Vec<Vec3>, p: Vec3) {
    if out.last().is_none_or(|q| distance(*q, p) >= MERGE_TOL) {
        out.push(p);
    }
}

/// IfcPolyline: the points in order, consecutive duplicates merged. A closing point equal to
/// the first is kept (v0.4.2); only a profile drops it, in `clean_outline`.
fn polyline(file: &StepFile, owner: EntityId, e: &Entity, ls: f64) -> Result<Vec<Vec3>, GeomError> {
    let mut pts: Vec<Vec3> = Vec::new();
    for v in list(owner, e.arg(0), "polyline points")?.iter() {
        push_point(
            &mut pts,
            coords(file, owner, Some(v), ls, "polyline point")?,
        );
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
    let all = coord_list(owner, pl.arg(0), ls, "point row must be a list")?;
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
    for seg in list(owner, segments, "Segments")?.iter() {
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
    let rows: Cow<[Value]> = match &**inner {
        Value::Table(table) => Cow::Owned(table.to_rows()),
        other => Cow::Borrowed(
            other
                .as_list()
                .ok_or_else(|| invalid(owner, "curve segment index list expected"))?,
        ),
    };
    let mut items: &[Value] = &rows;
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

/// IfcCompositeCurve: each ParentCurve by the curve rules, reversed for SameSense `.F.`, joined
/// in order. Nesting is limited to `MAX_COMPOSITE_LEVELS`.
fn composite(
    file: &StepFile,
    owner: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
    levels: u32,
) -> Result<Vec<Vec3>, GeomError> {
    if levels >= MAX_COMPOSITE_LEVELS {
        return Err(invalid(
            owner,
            "composite curve nested deeper than 16 levels",
        ));
    }
    let mut out: Vec<Vec3> = Vec::new();
    for s in list(owner, e.arg(0), "Segments")?.iter() {
        let seg = target(file, owner, Some(s), "composite curve segment")?;
        let same_sense = seg.arg(1).and_then(Value::as_bool).unwrap_or(true);
        let parent = target(file, owner, seg.arg(2), "ParentCurve")?;
        let mut pts = curve_at(file, parent.id, opts, st, levels + 1)?;
        if !same_sense {
            pts.reverse();
        }
        st.charge_points(owner, pts.len())?;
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

/// A circle or ellipse: `pos` maps the local frame (x, y, 0) to metres; `a` and `b` are the
/// semi-axes along local x and y, in metres.
struct Conic {
    pos: Mat4,
    inv: Option<Mat4>,
    a: f64,
    b: f64,
}

impl Conic {
    /// The point at parameter `t` (radians).
    fn at(&self, t: f64) -> Vec3 {
        self.pos
            .transform_point([self.a * t.cos(), self.b * t.sin(), 0.0])
    }
}

/// Reads an IfcCircle (Position, Radius) or IfcEllipse (Position, SemiAxis1, SemiAxis2).
fn conic(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
) -> Result<Conic, GeomError> {
    let ls = opts.length_scale;
    let pos_id = target(file, id, e.arg(0), "Position")?.id;
    let pos = axis2(file, pos_id, opts)?;
    let positive = |v: Option<&Value>, what: &str| -> Result<f64, GeomError> {
        let x = file_length(id, v, what, ls)?;
        if x > 0.0 {
            Ok(x)
        } else {
            Err(invalid(id, &format!("{what} must be positive")))
        }
    };
    let (a, b) = if e.is("IFCCIRCLE") {
        let r = positive(e.arg(1), "Radius")?;
        (r, r)
    } else {
        (
            positive(e.arg(1), "SemiAxis1")?,
            positive(e.arg(2), "SemiAxis2")?,
        )
    };
    Ok(Conic {
        inv: pos.inverse(),
        pos,
        a,
        b,
    })
}

/// A trim select after resolution: a parameter value or a point in metres.
#[derive(Clone, Copy)]
enum Trim {
    Param(f64),
    Point(Vec3),
}

/// The parameter and the point given by one trim list, before the choice between them.
#[derive(Default)]
struct TrimParts {
    param: Option<f64>,
    point: Option<Vec3>,
}

/// Reads one trim list: an IfcCartesianPoint reference, IfcParameterValue(x) and untyped numbers.
fn trim_parts(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    opts: &GeomOptions,
) -> Result<TrimParts, GeomError> {
    let items: Cow<[Value]> = match v {
        Some(Value::List(items)) => Cow::Borrowed(items),
        Some(Value::Table(table)) => Cow::Owned(table.to_rows()),
        Some(other) => Cow::Borrowed(std::slice::from_ref(other)),
        None => Cow::Borrowed(&[]),
    };
    let mut parts = TrimParts::default();
    for item in items.iter() {
        match item {
            Value::Ref(_) => {
                if parts.point.is_none() {
                    let p = target(file, owner, Some(item), "trim point")?;
                    if !p.is("IFCCARTESIANPOINT") {
                        return Err(invalid(owner, "trim point must be an IFCCARTESIANPOINT"));
                    }
                    parts.point = Some(coords(
                        file,
                        owner,
                        Some(item),
                        opts.length_scale,
                        "trim point",
                    )?);
                }
            }
            Value::Real(_) | Value::Integer(_) if parts.param.is_none() => {
                parts.param = Some(num(owner, Some(item), "trim parameter")?);
            }
            Value::Typed(name, _)
                if parts.param.is_none() && name.eq_ignore_ascii_case("IFCPARAMETERVALUE") =>
            {
                parts.param = Some(num(owner, Some(item), "trim parameter")?);
            }
            _ => {}
        }
    }
    Ok(parts)
}

/// Chooses the trims: parameters or points, by MasterRepresentation when both ends have them.
fn select_trims(
    owner: EntityId,
    t1: &TrimParts,
    t2: &TrimParts,
    master: Option<&str>,
) -> Result<(Trim, Trim), GeomError> {
    let params = match (t1.param, t2.param) {
        (Some(a), Some(b)) => Some((Trim::Param(a), Trim::Param(b))),
        _ => None,
    };
    let points = match (t1.point, t2.point) {
        (Some(a), Some(b)) => Some((Trim::Point(a), Trim::Point(b))),
        _ => None,
    };
    let preferred = match master {
        Some("PARAMETER") => params,
        Some("CARTESIAN") => points,
        _ => None,
    };
    preferred.or(params).or(points).ok_or_else(|| {
        invalid(
            owner,
            "trimmed curve needs both trims as parameters or points",
        )
    })
}

/// IfcTrimmedCurve over IfcLine, IfcCircle or IfcEllipse.
fn trimmed(
    file: &StepFile,
    id: EntityId,
    e: &Entity,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Vec3>, GeomError> {
    // A BasisCurve that is not a reference is a trimmed curve this crate does not handle.
    let Some(basis_id) = e.arg(0).and_then(Value::as_ref_id) else {
        return Err(GeomError::Unsupported(e.type_name.clone(), id));
    };
    let basis = ent(file, basis_id)?;
    let t1 = trim_parts(file, id, e.arg(1), opts)?;
    let t2 = trim_parts(file, id, e.arg(2), opts)?;
    let forward = e
        .arg(3)
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid(id, "SenseAgreement must be .T. or .F."))?;
    let master = e.arg(4).and_then(Value::as_enum);
    let (s, t) = select_trims(id, &t1, &t2, master)?;
    st.charge_points(id, 2)?;
    match basis.type_name.to_ascii_uppercase().as_str() {
        "IFCLINE" => line_trim(file, basis, s, t, opts),
        "IFCCIRCLE" | "IFCELLIPSE" => conic_trim(file, basis, s, t, forward, opts),
        _ => Err(GeomError::Unsupported(basis.type_name.clone(), basis.id)),
    }
}

/// Reads an IfcCartesianPoint reference, in metres.
fn point_ref(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    ls: f64,
    what: &str,
) -> Result<Vec3, GeomError> {
    let p = target(file, owner, v, what)?;
    if !p.is("IFCCARTESIANPOINT") {
        return Err(invalid(
            owner,
            &format!("{what} must be an IFCCARTESIANPOINT"),
        ));
    }
    coords(file, owner, v, ls, what)
}

/// A unit vector, or an error for a zero-length or non-finite direction.
fn unit_dir(owner: EntityId, v: Vec3) -> Result<Vec3, GeomError> {
    let l = length(v);
    if l.is_finite() && l > 1e-12 {
        Ok(scale(v, 1.0 / l))
    } else {
        Err(invalid(owner, "zero-length or non-finite direction"))
    }
}

/// Two points for an IfcLine basis: parameter `t` is `Pnt + t * Magnitude * normalize(Dir)`.
/// The result is [start from Trim1, end from Trim2]; SenseAgreement does not change it.
fn line_trim(
    file: &StepFile,
    basis: &Entity,
    s: Trim,
    t: Trim,
    opts: &GeomOptions,
) -> Result<Vec<Vec3>, GeomError> {
    let ls = opts.length_scale;
    let pnt = point_ref(file, basis.id, basis.arg(0), ls, "Pnt")?;
    let vec_e = target(file, basis.id, basis.arg(1), "Dir")?;
    if !vec_e.is("IFCVECTOR") {
        return Err(invalid(basis.id, "line Dir must be an IFCVECTOR"));
    }
    let orient = opt_coords(file, vec_e.id, vec_e.arg(0), 1.0, "Orientation")?
        .ok_or_else(|| invalid(vec_e.id, "Orientation is missing"))?;
    let dir = unit_dir(vec_e.id, orient)?;
    let mag = file_length(vec_e.id, vec_e.arg(1), "Magnitude", ls)?;
    let at = |x: Trim| -> Result<Vec3, GeomError> {
        match x {
            Trim::Param(p) => {
                let q = add(pnt, scale(dir, p * mag));
                if q.iter().all(|c| c.is_finite()) {
                    Ok(q)
                } else {
                    Err(invalid(basis.id, "line parameter overflows"))
                }
            }
            Trim::Point(q) => Ok(q),
        }
    };
    let mut out = Vec::with_capacity(2);
    push_point(&mut out, at(s)?);
    push_point(&mut out, at(t)?);
    Ok(out)
}

/// Angle in radians of a trim on a circle or ellipse basis.
fn angle_of(owner: EntityId, c: &Conic, x: Trim, opts: &GeomOptions) -> Result<f64, GeomError> {
    match x {
        Trim::Param(p) => {
            let t = p * opts.angle_scale;
            if t.is_finite() {
                Ok(t)
            } else {
                Err(invalid(owner, "trim angle overflows"))
            }
        }
        Trim::Point(q) => {
            let inv = c
                .inv
                .ok_or_else(|| invalid(owner, "degenerate trimmed curve Position"))?;
            let l = inv.transform_point(q);
            Ok((l[1] / c.b).atan2(l[0] / c.a))
        }
    }
}

/// An arc of a smaller angle is a full circle whose end is rounded: 360 degrees at
/// 0.0174532925199433 each are a little more than a full circle.
const NO_ARC: f64 = 1e-9;

/// The signed sweep from `from` to `to`: counter-clockwise (above 0, up to 2pi) when `forward`,
/// else clockwise (below 0, down to -2pi).
fn sweep(owner: EntityId, from: f64, to: f64, forward: bool) -> Result<f64, GeomError> {
    let raw = to - from;
    if !raw.is_finite() {
        return Err(invalid(owner, "trim angles overflow"));
    }
    let turn = raw.rem_euclid(TAU);
    let (sweep, full) = if forward {
        (turn, TAU)
    } else {
        (turn - TAU, -TAU)
    };
    Ok(if sweep.abs() < NO_ARC { full } else { sweep })
}

/// A circle or ellipse arc: `m = max(2, ceil(circle_segments * |d| / 2pi))` segments.
fn conic_trim(
    file: &StepFile,
    basis: &Entity,
    s: Trim,
    t: Trim,
    forward: bool,
    opts: &GeomOptions,
) -> Result<Vec<Vec3>, GeomError> {
    let c = conic(file, basis.id, basis, opts)?;
    let from = angle_of(basis.id, &c, s, opts)?;
    let to = angle_of(basis.id, &c, t, opts)?;
    let d = sweep(basis.id, from, to, forward)?;
    let n = curve_segments(opts) as f64;
    let m = ((n * d.abs() / TAU - SAMPLE_TOL).ceil()).max(2.0) as usize;
    let mut out = Vec::with_capacity(m + 1);
    for k in 0..=m {
        push_point(&mut out, c.at(from + d * k as f64 / m as f64));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_directions() {
        let q = std::f64::consts::FRAC_PI_2;
        assert!((sweep(1, 0.0, q, true).unwrap() - q).abs() < 1e-15);
        assert!((sweep(1, 0.0, q, false).unwrap() + (TAU - q)).abs() < 1e-15);
        assert_eq!(sweep(1, 1.0, 1.0, true).unwrap(), TAU);
        assert_eq!(sweep(1, 1.0, 1.0, false).unwrap(), -TAU);
        // 360 degrees, and two pi with twelve digits: a little more than a full circle.
        for end in [360.0 * 0.0174532925199433, TAU + 4e-13] {
            assert!(end > TAU);
            assert_eq!(sweep(1, 0.0, end, true).unwrap(), TAU);
            assert!((sweep(1, 0.0, end, false).unwrap() + TAU).abs() < 1e-9);
            assert_eq!(sweep(1, end, 0.0, false).unwrap(), -TAU);
            assert!((sweep(1, end, 0.0, true).unwrap() - TAU).abs() < 1e-9);
        }
    }
}
