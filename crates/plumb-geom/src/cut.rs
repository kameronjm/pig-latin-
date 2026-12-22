//! Openings taken out of a closed body mesh (v0.5.0, docs/ARCHITECTURE.md, plumb-geom).
//!
//! An opening consists of closed solids, which are taken out one after the other. The triangles of
//! the body that a solid meets are split by the planes of its faces, and the pieces outside of it
//! stay. The faces of the solid that lie inside the body are added, turned round, because they
//! bound the cavity.

use crate::flat::{
    boxed, centroid, edge_planes, fan, is_sliver, meet, split, Boxed, Plane, Tri, EPS,
};
use crate::rays::{inside, piece_inside, Tree};
use crate::solid::{behind_all, leveled, outside, solids, Solid, Step, SNAP};
use crate::tri::loop_triangles;
use crate::weld::{to_mesh, triangles_of};
use plumb_math::{dot, lerp, Aabb, Mesh, Vec3};

/// Coordinates farther from zero than this (m) are brought near it for the cut.
const FAR: f64 = 1000.0;
/// Where in the box of a solid the two points are from which its faces are judged, as shares of
/// its sides: off the middle, so that they are unlikely to lie on a face of the body.
const PROBES: [Vec3; 2] = [[0.5123, 0.5246, 0.5369], [0.3171, 0.6413, 0.2837]];

/// The body with every opening taken out. The result is `body` itself when no opening takes
/// anything away.
pub fn cut_openings(body: &Mesh, openings: &[Mesh]) -> Mesh {
    // A model far from the origin is cut near it, because the products of far coordinates lose the
    // digits that tell two faces apart. Whole metres are taken off, so nothing is lost by that.
    let origin = body
        .positions
        .iter()
        .find(|p| p.iter().all(|x| x.is_finite()));
    let shift = origin.map_or([0.0; 3], |p| {
        p.map(|x| if x.abs() > FAR { x.round() } else { 0.0 })
    });
    let solids: Vec<Solid> = openings.iter().flat_map(|o| solids(o, shift)).collect();
    if solids.is_empty() {
        return body.clone();
    }
    let (tris, closed) = leveled(triangles_of(body, shift));
    let mut tris = boxed(&tris);
    let mut changed = false;
    let mut left = solids;
    while !left.is_empty() {
        // Solids that are apart from each other are taken out together, which is much faster than
        // one after the other when a slab has hundreds of holes.
        let (mut apart, mut rest): (Vec<Solid>, Vec<Solid>) = (Vec::new(), Vec::new());
        for solid in left {
            let close = |other: &Solid| meet(&other.bounds, &solid.bounds, 4.0 * SNAP);
            if apart.iter().any(close) {
                rest.push(solid);
            } else {
                apart.push(solid);
            }
        }
        if let Some(next) = subtract(&tris, &mut apart) {
            tris = next;
            changed = true;
        }
        left = rest;
    }
    if !changed {
        return body.clone();
    }
    let tris: Vec<Tri> = tris.iter().map(|b| b.shape).collect();
    let mut mesh = to_mesh(&tris, closed);
    for p in &mut mesh.positions {
        *p = [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]];
    }
    mesh
}

/// The triangles of a flat face with holes (v0.5.0): the outer loop without what is inside of the
/// inner ones. They turn the way that the outer loop does.
pub(crate) fn without_holes(outer: &[Vec3], inner: &[Vec<Vec3>]) -> Mesh {
    let corners = |loop_: &[Vec3]| -> Vec<Tri> {
        loop_triangles(loop_)
            .iter()
            .map(|t| t.map(|k| loop_[k as usize]))
            .collect()
    };
    let mut tris = boxed(&corners(outer));
    let Some(n) = tris.first().map(|b| Plane::of(&b.shape).n) else {
        return Mesh::new();
    };
    for hole in inner.iter().flat_map(|hole| corners(hole)) {
        // A prism over the hole without an end: only its three sides cut.
        let around = Aabb::from_points(&hole);
        let steps = behind_all(&edge_planes(&hole, n).map(|side| side.flipped()));
        let cut = |b: &Boxed<Tri>| meet(&b.bounds, &around, EPS).then(|| outside(&b.shape, &steps));
        tris = tris
            .iter()
            .flat_map(|b| cut(b).flatten().map_or(vec![*b], |rest| boxed(&rest)))
            .collect();
    }
    let tris: Vec<Tri> = tris.iter().map(|b| b.shape).collect();
    to_mesh(&tris, false)
}

/// Takes solids that are apart from each other out of the triangles, or gives None when that
/// changes nothing. The faces of the solids are judged against the triangles as they were before.
fn subtract(tris: &[Boxed<Tri>], solids: &mut [Solid]) -> Option<Vec<Boxed<Tri>>> {
    let mut faces = Vec::new();
    let mut cuts: Vec<(Aabb, Vec<Step>)> = Vec::new();
    for solid in solids {
        let near = |solid: &Solid, around: f64| -> Vec<Boxed<Tri>> {
            let meets = |b: &&Boxed<Tri>| meet(&b.bounds, &solid.bounds, around);
            tris.iter().filter(meets).copied().collect()
        };
        solid.snap(&near(solid, SNAP));
        faces.extend(face_pieces(tris, near(solid, EPS), solid));
        cuts.push((solid.bounds, solid.steps()));
    }
    let mut next = Vec::with_capacity(tris.len() + faces.len());
    let mut changed = !faces.is_empty();
    for b in tris {
        let mut pieces = vec![*b];
        for (bounds, steps) in &cuts {
            if !meet(&b.bounds, bounds, EPS) {
                continue;
            }
            let mut more = Vec::new();
            let mut gone = Vec::new();
            for (at, piece) in pieces.iter_mut().enumerate() {
                if !meet(&piece.bounds, bounds, EPS) {
                    continue;
                }
                let Some(rest) = outside(&piece.shape, steps) else {
                    continue;
                };
                changed = true;
                let mut rest = rest.into_iter().map(Boxed::new);
                match rest.next() {
                    Some(first) => *piece = first,
                    None => gone.push(at),
                }
                more.extend(rest);
            }
            for at in gone.into_iter().rev() {
                pieces.swap_remove(at);
            }
            pieces.append(&mut more);
        }
        next.append(&mut pieces);
    }
    next.extend(boxed(&faces));
    changed.then_some(next)
}

/// Pieces of the solid's faces that lie inside the body and not on its surface, with the winding
/// turned round so that they face into the cavity. `near` are the triangles of the body whose box
/// meets that of the solid.
fn face_pieces(body: &[Boxed<Tri>], near: Vec<Boxed<Tri>>, solid: &Solid) -> Vec<Tri> {
    let probes = PROBES.map(|at| {
        let p = [0, 1, 2].map(|k| lerp(solid.bounds.min, solid.bounds.max, at[k])[k]);
        (p, inside(p, body))
    });
    if near.is_empty() && !probes[0].1 {
        return Vec::new();
    }
    let known: Vec<(Boxed<Tri>, Plane)> = near
        .iter()
        .filter(|b| !is_sliver(&b.shape))
        .map(|b| (*b, Plane::of(&b.shape)))
        .collect();
    let near = Tree::new(near);
    let mut out = Vec::new();
    for (face, plane) in solid.faces() {
        let around = Aabb::from_points(&face);
        let mut cuts: Vec<(Plane, Aabb)> = Vec::new();
        // Body triangles lying in this face: their edges cut the face, and the pieces inside
        // them are on the body surface, so they are not added.
        let mut walls: Vec<([Plane; 3], Aabb)> = Vec::new();
        for (b, own) in &known {
            if !meet(&b.bounds, &around, EPS) {
                continue;
            }
            let values = b.shape.map(|p| plane.value(p));
            // A thin triangle across the face can have all its corners near it, too.
            let parallel = dot(own.n, plane.n).abs() > 0.5;
            if parallel && values.iter().all(|v| v.abs() <= EPS) {
                let edges = edge_planes(&b.shape, plane.n);
                cuts.extend(edges.map(|edge| (edge, b.bounds)));
                walls.push((edges, b.bounds));
            } else if values.iter().any(|&v| v >= -EPS) && values.iter().any(|&v| v <= EPS) {
                cuts.push((*own, b.bounds));
            }
        }
        // Splitting by the plane of each body triangle that a piece can meet leaves pieces that are
        // entirely inside or entirely outside the body surface.
        let mut pieces = vec![Boxed::new(face.to_vec())];
        for (cut, bounds) in &cuts {
            for at in 0..pieces.len() {
                if !meet(&pieces[at].bounds, bounds, EPS) {
                    continue;
                }
                if let Some([one, other]) = split(&pieces[at].shape, cut) {
                    pieces[at] = Boxed::new(one);
                    pieces.push(Boxed::new(other));
                }
            }
        }
        for piece in &pieces {
            let c = centroid(&piece.shape);
            // The box matters at the tip of a thin triangle, where the tolerance reaches far out.
            let spot = Aabb { min: c, max: c };
            let on_wall = walls.iter().any(|(edges, bounds)| {
                meet(&spot, bounds, EPS) && edges.iter().all(|e| e.value(c) >= -EPS)
            });
            if !on_wall && piece_inside(&probes, &piece.shape, &near, body) {
                out.extend(fan(&piece.shape).iter().map(|t| [t[0], t[2], t[1]]));
            }
        }
    }
    out
}
