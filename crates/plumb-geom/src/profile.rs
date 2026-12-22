//! Profile definitions as counter-clockwise outer outlines in metres (xy plane).

use crate::curve::{curve_points, MERGE_TOL};
use crate::place::{operator2d, optional_axis2};
use crate::util::{ent, is_absent, list, nonneg_length, seg_count, target, State};
use crate::{GeomError, GeomOptions};
use plumb_math::Mat4;
use plumb_step::{EntityId, StepFile, Value};
use std::collections::VecDeque;
use std::f64::consts::TAU;

/// Outer boundary of a profile, counter-clockwise, after its Position.
pub(crate) fn profile(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<[f64; 2]>, GeomError> {
    st.nested(id, |st| {
        let pts = shape(file, id, opts, st)?;
        Ok(clean_outline(pts))
    })
}

/// The holes of a profile (v0.5.0), each counter-clockwise, after its Position: the inner curves of
/// an IfcArbitraryProfileDefWithVoids, also through an IfcDerivedProfileDef. The other profiles
/// have none; the sections of pipes and hollow beams count as solid. A hole whose curve cannot be
/// read is left out.
pub(crate) fn holes(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<Vec<[f64; 2]>>, GeomError> {
    st.nested(id, |st| {
        let e = ent(file, id)?;
        if e.is("IFCARBITRARYPROFILEDEFWITHVOIDS") {
            let curves = list(id, e.arg(3), "InnerCurves")?;
            Ok(curves
                .iter()
                .filter_map(Value::as_ref_id)
                .filter_map(|curve| curve_points(file, curve, opts, st).ok())
                .map(|points| clean_outline(points.iter().map(|p| [p[0], p[1]]).collect()))
                .filter(|outline| outline.len() >= 3)
                .collect())
        } else if e.is("IFCDERIVEDPROFILEDEF") {
            let parent = target(file, id, e.arg(2), "ParentProfile")?.id;
            let op = operator2d(file, target(file, id, e.arg(3), "Operator")?.id, opts)?;
            Ok(holes(file, parent, opts, st)?
                .into_iter()
                .map(|hole| clean_outline(hole.into_iter().map(|p| apply2(&op, p)).collect()))
                .collect())
        } else {
            Ok(Vec::new())
        }
    })
}

/// Regular polygon approximating an ellipse with semi-axes `a` (x) and `b` (y).
pub(crate) fn ellipse(a: f64, b: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|k| {
            let th = TAU * k as f64 / n as f64;
            [a * th.cos(), b * th.sin()]
        })
        .collect()
}

fn shape(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Vec<[f64; 2]>, GeomError> {
    let e = ent(file, id)?;
    let ls = opts.length_scale;
    let n = seg_count(opts);
    let dim = |i: usize, what: &str| nonneg_length(id, e.arg(i), what, ls);
    match e.type_name.to_ascii_uppercase().as_str() {
        "IFCRECTANGLEPROFILEDEF"
        | "IFCROUNDEDRECTANGLEPROFILEDEF"
        | "IFCRECTANGLEHOLLOWPROFILEDEF" => {
            let hx = dim(3, "XDim")? / 2.0;
            let hy = dim(4, "YDim")? / 2.0;
            let pts = vec![[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCCIRCLEPROFILEDEF" | "IFCCIRCLEHOLLOWPROFILEDEF" => {
            let r = dim(3, "Radius")?;
            placed(file, id, e.arg(2), opts, ellipse(r, r, n))
        }
        "IFCELLIPSEPROFILEDEF" => {
            let a = dim(3, "SemiAxis1")?;
            let b = dim(4, "SemiAxis2")?;
            placed(file, id, e.arg(2), opts, ellipse(a, b, n))
        }
        "IFCISHAPEPROFILEDEF" => {
            let b = dim(3, "OverallWidth")?;
            let d = dim(4, "OverallDepth")?;
            let tw = dim(5, "WebThickness")?;
            let tf = dim(6, "FlangeThickness")?;
            let (hw, hd, hv) = (b / 2.0, d / 2.0, tw / 2.0);
            let pts = vec![
                [-hw, -hd],
                [hw, -hd],
                [hw, -hd + tf],
                [hv, -hd + tf],
                [hv, hd - tf],
                [hw, hd - tf],
                [hw, hd],
                [-hw, hd],
                [-hw, hd - tf],
                [-hv, hd - tf],
                [-hv, -hd + tf],
                [-hw, -hd + tf],
            ];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCLSHAPEPROFILEDEF" => {
            let d = dim(3, "Depth")?;
            let w = if is_absent(e.arg(4)) {
                d
            } else {
                dim(4, "Width")?
            };
            let t = dim(5, "Thickness")?;
            let (hw, hd) = (w / 2.0, d / 2.0);
            let pts = vec![
                [-hw, -hd],
                [hw, -hd],
                [hw, -hd + t],
                [-hw + t, -hd + t],
                [-hw + t, hd],
                [-hw, hd],
            ];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCTSHAPEPROFILEDEF" => {
            let d = dim(3, "Depth")?;
            let b = dim(4, "FlangeWidth")?;
            let tw = dim(5, "WebThickness")?;
            let tf = dim(6, "FlangeThickness")?;
            let (hb, hd, hv) = (b / 2.0, d / 2.0, tw / 2.0);
            let pts = vec![
                [-hv, -hd],
                [hv, -hd],
                [hv, hd - tf],
                [hb, hd - tf],
                [hb, hd],
                [-hb, hd],
                [-hb, hd - tf],
                [-hv, hd - tf],
            ];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCUSHAPEPROFILEDEF" => {
            let d = dim(3, "Depth")?;
            let b = dim(4, "FlangeWidth")?;
            let tw = dim(5, "WebThickness")?;
            let tf = dim(6, "FlangeThickness")?;
            let (hb, hd) = (b / 2.0, d / 2.0);
            let pts = vec![
                [-hb, -hd],
                [hb, -hd],
                [hb, -hd + tf],
                [-hb + tw, -hd + tf],
                [-hb + tw, hd - tf],
                [hb, hd - tf],
                [hb, hd],
                [-hb, hd],
            ];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCCSHAPEPROFILEDEF" => {
            let d = dim(3, "Depth")?;
            let w = dim(4, "Width")?;
            let t = dim(5, "WallThickness")?;
            let g = dim(6, "Girth")?;
            let (hb, hd) = (w / 2.0, d / 2.0);
            let pts = vec![
                [-hb, -hd],
                [hb, -hd],
                [hb, -hd + g],
                [hb - t, -hd + g],
                [hb - t, -hd + t],
                [-hb + t, -hd + t],
                [-hb + t, hd - t],
                [hb - t, hd - t],
                [hb - t, hd - g],
                [hb, hd - g],
                [hb, hd],
                [-hb, hd],
            ];
            placed(file, id, e.arg(2), opts, pts)
        }
        "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
            let outer = target(file, id, e.arg(2), "OuterCurve")?;
            let pts = curve_points(file, outer.id, opts, st)?;
            Ok(pts.into_iter().map(|p| [p[0], p[1]]).collect())
        }
        "IFCDERIVEDPROFILEDEF" => {
            let parent = target(file, id, e.arg(2), "ParentProfile")?;
            let pts = profile(file, parent.id, opts, st)?;
            let op = operator2d(file, target(file, id, e.arg(3), "Operator")?.id, opts)?;
            Ok(pts
                .into_iter()
                .map(|p| {
                    let q = op.transform_point([p[0], p[1], 0.0]);
                    [q[0], q[1]]
                })
                .collect())
        }
        _ => Err(GeomError::Unsupported(e.type_name.clone(), id)),
    }
}

/// Applies the optional profile Position (an IfcAxis2Placement2D) to planar points.
fn placed(
    file: &StepFile,
    id: EntityId,
    pos: Option<&Value>,
    opts: &GeomOptions,
    pts: Vec<[f64; 2]>,
) -> Result<Vec<[f64; 2]>, GeomError> {
    match optional_axis2(file, id, pos, opts)? {
        None => Ok(pts),
        Some(m) => Ok(pts.into_iter().map(|p| apply2(&m, p)).collect()),
    }
}

/// Applies a transform to a planar point.
pub(crate) fn apply2(m: &Mat4, p: [f64; 2]) -> [f64; 2] {
    let q = m.transform_point([p[0], p[1], 0.0]);
    [q[0], q[1]]
}

/// Removes repeated points (consecutive within 1e-9 m, and a closing repeat) and corners where the
/// outline turns right back, since a spike without a width has no inside, and orders the outline
/// counter-clockwise.
pub(crate) fn clean_outline(pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let way = |a: [f64; 2], b: [f64; 2]| [b[0] - a[0], b[1] - a[1]];
    let long = |v: [f64; 2]| v[0].hypot(v[1]);
    let near = |a: [f64; 2], b: [f64; 2]| long(way(a, b)) < MERGE_TOL;
    let turns_back = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        let (u, v) = (way(a, b), way(b, c));
        let width = (u[0] * v[1] - u[1] * v[0]).abs() / long(u).max(long(v));
        u[0] * v[0] + u[1] * v[1] < 0.0 && width < MERGE_TOL
    };
    let mut out: VecDeque<[f64; 2]> = VecDeque::with_capacity(pts.len());
    // What a corner at the end does not change is left alone.
    let settle = |out: &mut VecDeque<[f64; 2]>| loop {
        let n = out.len();
        if n >= 2 && near(out[n - 2], out[n - 1]) {
            out.pop_back();
        } else if n >= 3 && turns_back(out[n - 3], out[n - 2], out[n - 1]) {
            out.remove(n - 2);
        } else {
            break;
        }
    };
    for p in pts {
        out.push_back(p);
        settle(&mut out);
    }
    // Where the end meets the beginning.
    loop {
        let n = out.len();
        if n >= 2 && near(out[n - 1], out[0])
            || n >= 3 && turns_back(out[n - 2], out[n - 1], out[0])
        {
            out.pop_back();
        } else if n >= 3 && turns_back(out[n - 1], out[0], out[1]) {
            out.pop_front();
        } else {
            break;
        }
    }
    let mut out = Vec::from(out);
    let seen = out.iter().map(|&p| way(out[0], p));
    let next = seen.clone().cycle().skip(1);
    let area2: f64 = seen.zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    if area2 < 0.0 {
        out.reverse();
    }
    out
}
