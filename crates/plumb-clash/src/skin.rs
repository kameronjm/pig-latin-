//! Whether the common part of two solids is only a skin, and how thick it is (v0.5.0).
//!
//! The narrowest width of the common part says how deep a clash is when that part is one lump. But
//! a pipe in a sleeve that is a millimetre too narrow has a ring in common with the wall, and the
//! ring is as wide as the pipe although it is a millimetre thick. Such a part is a skin: it is thin
//! everywhere, and it lies between the surface of the one solid and that of the other. The common
//! part of an I-beam and a wall is thin, too, but only because the beam is: it goes all the way
//! through the wall, so that is no skin.
//!
//! Places on the surface of each solid that lie inside the other are looked at. One that shows a
//! lump, or a solid that is inside the other from one of its sides to the opposite one, is enough
//! to keep the width.

use crate::depth::PROBE;
use crate::prep::{point_in, Prep};
use crate::rims::{crossings, normal, triangles_in, Whole};
use plumb_math::{cross, length, lerp, normalize, sub, Aabb, Vec3};
use std::collections::BTreeMap;

/// A common part that is anywhere thicker than this share of its width is a lump.
const LUMP: f64 = 0.25;
/// A solid goes all the way through the other where so much of its thickness lies inside, and a ball
/// is as thick as something when it fills this share of it.
const FILLED: f64 = 0.8;
/// Two solids end in the same place when the one reaches so much as far as the other.
const AS_FAR: f64 = 0.95;
/// What is nearer than this share of the way from the middle of a solid to its end is near.
const NEAR: f64 = 0.5;
/// Most triangles of each solid whose sides are looked at, and most places where one of them meets
/// the other solid that are joined with each other.
const MAX_TRIANGLES: usize = 128;
const MAX_JOINED: usize = 4;

/// How thick the common part is where it is only a skin: the greatest depth at which the surface of
/// one solid lies in the other, or its thickness at its thickest place. None when it is more than a
/// skin: then its `width` is the depth of the clash. `centre` is the middle of its corners, `met`
/// says which triangle of `a` meets which one of `b`, and where, and `corners` are those of `a`
/// inside `b` and those of `b` inside `a`.
pub(crate) fn skin_depth(
    a: &Prep<'_>,
    b: &Prep<'_>,
    centre: Vec3,
    met: &[(u32, u32, Vec3)],
    corners: &[Vec<Vec3>; 2],
    width: f64,
) -> Option<f64> {
    let lump = LUMP * width;
    if lump < 4.0 * PROBE || in_lump(a, b, centre, lump) {
        return None;
    }
    let common = a.aabb.intersection(&b.aabb);
    let zone = common.inflate(lump);
    let (a, b) = (&Whole::near(a, zone), &Whole::near(b, zone));
    let on_a = by_triangle(met.iter().map(|&(t, _, at)| (t, at)));
    let on_b = by_triangle(met.iter().map(|&(_, u, at)| (u, at)));
    let of_a = thickest(a, b, &common, &on_a, lump)?;
    let of_b = thickest(b, a, &common, &on_b, lump)?;
    let thick = deepest(a, b, &corners[0], &on_a, of_a.max(of_b), lump)?;
    let thick = deepest(b, a, &corners[1], &on_b, thick, lump)?;
    (thick > PROBE).then_some(thick)
}

/// Whether a ball of the diameter `lump` around the point lies in both solids.
fn in_lump(a: &Prep<'_>, b: &Prep<'_>, at: Vec3, lump: f64) -> bool {
    let ball = Aabb { min: at, max: at }.inflate(0.5 * lump);
    let holds = |p: &Prep<'_>| Whole::near(p, ball).to_surface(at, 0.4 * lump) >= 0.5 * lump;
    point_in(at, a) && point_in(at, b) && holds(a) && holds(b)
}

/// The places on each triangle: all of them, or some that are far apart.
fn by_triangle(places: impl Iterator<Item = (u32, Vec3)>) -> BTreeMap<u32, Vec<Vec3>> {
    let mut out: BTreeMap<u32, Vec<Vec3>> = BTreeMap::new();
    for (t, at) in places {
        out.entry(t).or_default().push(at);
    }
    for list in out.values_mut().filter(|list| list.len() > MAX_JOINED) {
        let mut some = vec![list[0]];
        while some.len() < MAX_JOINED {
            let away = |q: &Vec3| {
                let far = some.iter().map(|p| length(sub(*q, *p)));
                far.fold(f64::INFINITY, f64::min)
            };
            let farthest = list.iter().max_by(|p, q| away(p).total_cmp(&away(q)));
            some.extend(farthest.copied());
        }
        *list = some;
    }
    out
}

/// How thick the common part is at places on some of the triangles of `p` near it, or None when one
/// of them shows that it is more than a skin. On each triangle these are the corners inside
/// `other`, the middles of the parts of its sides that are inside, and the middles between two
/// places where it meets the surface of `other`.
fn thickest(
    p: &Whole<'_, '_>,
    other: &Whole<'_, '_>,
    common: &Aabb,
    met: &BTreeMap<u32, Vec<Vec3>>,
    lump: f64,
) -> Option<f64> {
    let near = triangles_in(p.solid, common);
    let every = near.len().div_ceil(MAX_TRIANGLES).max(1);
    let mut thick = 0.0_f64;
    for t in near.into_iter().step_by(every) {
        let v = p.solid.corners(t);
        let Some(n) = normal(&v) else {
            continue;
        };
        let mut places: Vec<Vec3> = Vec::new();
        for k in 0..3 {
            let (from, to) = (v[k], v[(k + 1) % 3]);
            let mut at = vec![0.0];
            at.extend(crossings(from, to, other.solid, false));
            at.push(1.0);
            for w in at.windows(2) {
                if (w[1] - w[0]) * length(sub(to, from)) > PROBE {
                    places.push(lerp(from, to, 0.5 * (w[0] + w[1])));
                }
            }
            if point_in(from, other.solid) && p.is_free(from, &v, n) {
                thick = thick.max(other.to_surface(from, thick));
            }
        }
        let joined = met.get(&t).map_or(&[][..], Vec::as_slice);
        for (k, &q) in joined.iter().enumerate() {
            places.extend(joined[k + 1..].iter().map(|&r| lerp(q, r, 0.5)));
        }
        for at in places {
            if !point_in(at, other.solid) || !p.is_free(at, &v, n) {
                continue;
            }
            thick = thick.max(other.to_surface(at, thick));
            thick = thick.max(behind(p, other, at, n, thick)?);
            if thick >= lump {
                return None;
            }
        }
    }
    (thick < lump).then_some(thick)
}

/// The greatest depth at which the surface of `p` lies in `other`, if that is more than `known`. Of
/// thousands of triangles `thickest` looks only at some, and could miss a small part that reaches
/// deep. Here all `corners` inside `other` are measured, and the middles between the places where a
/// triangle meets its surface; that takes little time, because most of them are soon known to be
/// no deeper than what was found before.
fn deepest(
    p: &Whole<'_, '_>,
    other: &Whole<'_, '_>,
    corners: &[Vec3],
    met: &BTreeMap<u32, Vec<Vec3>>,
    known: f64,
    lump: f64,
) -> Option<f64> {
    let mut thick = known;
    for &q in corners {
        let far = other.to_surface(q, thick);
        // A corner of one part that lies inside of another is not on the surface.
        if far > thick && p.to_surface(q, PROBE) <= PROBE {
            thick = far;
        }
    }
    for (&t, places) in met {
        let v = p.solid.corners(t);
        let Some(n) = normal(&v) else {
            continue;
        };
        for (k, &q) in places.iter().enumerate() {
            for &r in &places[k + 1..] {
                let at = lerp(q, r, 0.5);
                let far = other.to_surface(at, thick);
                if far > thick && point_in(at, other.solid) && p.is_free(at, &v, n) {
                    thick = behind(p, other, at, n, far)?;
                }
            }
        }
    }
    (thick < lump).then_some(thick)
}

/// The size of a ball in the common part behind a place on the surface of `p`, whose normal there is
/// `n`, or `known` when it is not larger than that. None where `p` goes all the way through `other`.
fn behind(p: &Whole<'_, '_>, other: &Whole<'_, '_>, at: Vec3, n: Vec3, known: f64) -> Option<f64> {
    // The surface may be turned inwards, so both ways are tried.
    let start = |sign: f64| [0, 1, 2].map(|k| at[k] + sign * PROBE * n[k]);
    let inside = |q: Vec3| point_in(q, p.solid) && point_in(q, other.solid);
    let Some(sign) = [-1.0, 1.0].into_iter().find(|&s| inside(start(s))) else {
        return Some(known);
    };
    let way = n.map(|x| sign * x);
    // `p` ends somewhere behind the place. Beyond the end of `other` only a little is of interest.
    let reach = 1.0 + length(p.solid.aabb.size());
    let end = end_of(other.solid, start(sign), way, reach).unwrap_or(reach) + PROBE;
    let own = end_of(p.solid, start(sign), way, reach.min(end / FILLED)).map(|far| far + PROBE);
    let thick = own.unwrap_or(end).min(end);
    let filled = own.is_some_and(|own| thick >= FILLED * own);
    if !filled && thick <= known {
        return Some(known);
    }
    let middle = [0, 1, 2].map(|k| at[k] + 0.5 * thick * way[k]);
    let enough = 0.5
        * if filled {
            known.min(FILLED * thick)
        } else {
            known
        };
    let mut ball = thick;
    for solid in [other, p] {
        if ball > 2.0 * enough {
            ball = ball.min(2.0 * solid.to_surface(middle, enough));
        }
    }
    let filled = filled && ball >= FILLED * thick;
    // Where the way runs along a face, its end can be missed. Then this is not the middle.
    if !(filled || ball > known) || !inside(middle) {
        return Some(known);
    }
    if filled && goes_through(p.solid, other, middle, n, thick) {
        return None;
    }
    Some(ball.max(known))
}

/// Whether `p` goes on, or ends as well, where `other` ends on two opposite sides of a point inside
/// both, seen across `n`, along which `p` is `thick`. A flange that crosses another one does; a lug
/// that sticks in a wall ends inside of it. But the sheet of a duct in a hole that is too small only
/// follows the surface of that hole. So halfway between the two sides nothing else of the surface of
/// `other` may be near, unless `other` is as thin there as `p`: then it is the same plate twice.
fn goes_through(p: &Prep<'_>, other: &Whole<'_, '_>, from: Vec3, n: Vec3, thick: f64) -> bool {
    let least = (0..3).fold(0, |k, i| if n[i].abs() < n[k].abs() { i } else { k });
    let mut axis = [0.0; 3];
    axis[least] = 1.0;
    let u = normalize(cross(n, axis));
    let v = cross(n, u);
    // How far it is from one end of `other` to the opposite one, and from the place to halfway, if
    // it ends no farther than `far` says for each way.
    let across = |at: Vec3, way: Vec3, far: &dyn Fn(Vec3) -> f64| {
        let back = way.map(|x| -x);
        let ahead = end_of(other.solid, at, way, far(way))?;
        let behind = end_of(other.solid, at, back, far(back))?;
        Some((ahead + behind, 0.5 * (ahead - behind)))
    };
    let reach = 1.0 + length(p.aabb.size());
    let own = |way: Vec3| end_of(p, from, way, reach).unwrap_or(reach) / AS_FAR;
    let as_thin = |at: Vec3| {
        let whole = across(at, n, &|_| thick / FILLED);
        whole.is_some_and(|(whole, _)| FILLED * whole <= thick)
    };
    [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0)]
        .iter()
        .any(|&(s, t)| {
            let way = normalize([0, 1, 2].map(|k| s * u[k] + t * v[k]));
            across(from, way, &own).is_some_and(|(whole, to_halfway)| {
                let halfway = [0, 1, 2].map(|k| from[k] + to_halfway * way[k]);
                let near = 0.5 * NEAR * whole;
                other.to_surface(halfway, near) >= near || as_thin(halfway)
            })
        })
}

/// How far it is from a point inside a solid to where the solid ends, along a unit vector, or None
/// when that is more than `far`. What comes first may be the surface of one of its parts inside of
/// another.
fn end_of(solid: &Prep<'_>, from: Vec3, way: Vec3, far: f64) -> Option<f64> {
    let at = |s: f64| [0, 1, 2].map(|k| from[k] + s * way[k]);
    let several = solid.ix.several_parts(solid.mesh);
    let met = crossings(from, at(far), solid, !several);
    let mut met = met.iter().map(|share| share * far);
    met.find(|&s| !several || !point_in(at(s + PROBE), solid))
}
