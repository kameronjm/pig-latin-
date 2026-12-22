//! Openings taken out of a closed body mesh (v0.5.0, docs/ARCHITECTURE.md, plumb-geom).
//!
//! An opening consists of closed solids, which are taken out one after the other. The triangles of
//! the body that a solid meets are split by the planes of its faces, and the pieces outside of it
//! stay. They are convex polygons until the end: triangles would be split again and again along
//! sides that no opening asked for. The faces of the solid that lie inside the body are added,
//! turned round, because they bound the cavity.

use crate::flat::{boxed, centroid, edge_planes, fan, meet, split, Boxed, Piece, Plane, Tri, EPS};
use crate::rays::{inside, piece_inside, Tree};
use crate::solid::{behind_all, leveled, outside, solids, Solid, Step, SNAP};
use crate::tri::loop_triangles;
use crate::weld::{to_mesh, triangles_of};
use plumb_math::{cross, dot, lerp, normalize, sub, Aabb, Mesh, Vec3};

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
    let mut solids: Vec<Solid> = openings.iter().flat_map(|o| solids(o, shift)).collect();
    if solids.is_empty() {
        return body.clone();
    }
    // The largest first: one that lies in another then finds nothing left to cut. The other way
    // round, each would add its ring of faces around those of the ones before.
    let size = |solid: &Solid| solid.bounds.size().iter().product::<f64>();
    solids.sort_by(|a, b| size(b).total_cmp(&size(a)));
    let (tris, closed) = leveled(triangles_of(body, shift));
    let mut pieces: Vec<Piece> = tris.iter().map(Piece::of).collect();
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
        pieces = subtract(pieces, &mut apart, &mut changed);
        left = rest;
    }
    if !changed {
        return body.clone();
    }
    let mut mesh = to_mesh(&triangles(&pieces), closed);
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
    let mut pieces: Vec<Piece> = corners(outer).iter().map(Piece::of).collect();
    let Some(n) = pieces.first().map(|piece| normalize(piece.normal)) else {
        return Mesh::new();
    };
    for hole in inner.iter().flat_map(|hole| corners(hole)) {
        // A prism over the hole without an end: only its three sides cut.
        let around = Aabb::from_points(&hole);
        let sides: Vec<Plane> = edge_planes(&hole, n).iter().map(Plane::flipped).collect();
        let steps = behind_all(&sides);
        let cut = |piece: Piece| {
            let rest = meet(&piece.bounds, &around, EPS).then(|| outside(&piece, &steps));
            rest.flatten().unwrap_or_else(|| vec![piece])
        };
        pieces = pieces.into_iter().flat_map(cut).collect();
    }
    to_mesh(&triangles(&pieces), false)
}

fn triangles(pieces: &[Piece]) -> Vec<Tri> {
    pieces.iter().flat_map(Piece::tris).collect()
}

/// Takes solids that are apart from each other out of the pieces of the body, and notes whether that
/// has `changed` something. The faces of the solids are judged against the body as it was before.
fn subtract(pieces: Vec<Piece>, solids: &mut [Solid], changed: &mut bool) -> Vec<Piece> {
    let body = boxed(&triangles(&pieces));
    let mut faces = Vec::new();
    let mut cuts: Vec<(Aabb, Vec<Step>)> = Vec::new();
    for solid in solids {
        let near = |solid: &Solid, around: f64| -> Vec<&Piece> {
            let meets = |piece: &&Piece| meet(&piece.bounds, &solid.bounds, around);
            pieces.iter().filter(meets).collect()
        };
        solid.snap(&near(solid, SNAP));
        faces.extend(face_pieces(&body, &near(solid, EPS), solid));
        cuts.push((solid.bounds, solid.steps()));
    }
    *changed |= !faces.is_empty();
    let mut next = Vec::with_capacity(pieces.len() + faces.len());
    for piece in pieces {
        let whole = piece.bounds;
        let mut parts = vec![piece];
        for (bounds, steps) in &cuts {
            if !meet(&whole, bounds, EPS) {
                continue;
            }
            let mut left = Vec::with_capacity(parts.len());
            for part in parts {
                let met = meet(&part.bounds, bounds, EPS);
                match met.then(|| outside(&part, steps)).flatten() {
                    Some(rest) => {
                        *changed = true;
                        left.extend(rest);
                    }
                    None => left.push(part),
                }
            }
            parts = left;
        }
        next.append(&mut parts);
    }
    next.append(&mut faces);
    next
}

/// Pieces of the solid's faces that lie inside the body and not on its surface, with the winding
/// turned round so that they face into the cavity. `near` are the pieces of the body whose box
/// meets that of the solid.
fn face_pieces(body: &[Boxed<Tri>], near: &[&Piece], solid: &Solid) -> Vec<Piece> {
    let probes = PROBES.map(|at| {
        let p = [0, 1, 2].map(|k| lerp(solid.bounds.min, solid.bounds.max, at[k])[k]);
        (p, inside(p, body))
    });
    if near.is_empty() && !probes[0].1 {
        return Vec::new();
    }
    let known: Vec<(&Piece, Plane)> = near
        .iter()
        .filter_map(|piece| Some((*piece, piece.plane()?)))
        .collect();
    let near = boxed(
        &near
            .iter()
            .flat_map(|piece| piece.tris())
            .collect::<Vec<Tri>>(),
    );
    let near = Tree::new(near);
    let mut out = Vec::new();
    for (face, plane) in solid.faces() {
        let around = Aabb::from_points(&face);
        let mut cuts: Vec<(Plane, Aabb)> = Vec::new();
        // Pieces of the body lying in this face: their edges cut the face, and what is inside them
        // is on the body surface, so it is not added.
        let mut walls: Vec<(Vec<Plane>, Aabb)> = Vec::new();
        for (piece, own) in &known {
            if !meet(&piece.bounds, &around, EPS) {
                continue;
            }
            let (mut high, mut low) = (f64::NEG_INFINITY, f64::INFINITY);
            for &p in &piece.corners {
                let value = plane.value(p);
                high = high.max(value);
                low = low.min(value);
            }
            // A thin piece across the face can have all its corners near it, too.
            let parallel = dot(own.n, plane.n).abs() > 0.5;
            if parallel && high <= EPS && low >= -EPS {
                let edges = edge_planes(&piece.corners, plane.n);
                cuts.extend(edges.iter().map(|edge| (*edge, piece.bounds)));
                walls.push((edges, piece.bounds));
            } else if high >= -EPS && low <= EPS {
                cuts.push((*own, piece.bounds));
            }
        }
        // Splitting by the plane of each piece of the body that a part of the face can meet leaves
        // parts that are entirely inside or entirely outside the body surface.
        let mut parts = vec![Boxed::new(face.to_vec())];
        for (cut, bounds) in &cuts {
            for at in 0..parts.len() {
                if !meet(&parts[at].bounds, bounds, EPS) {
                    continue;
                }
                if let Some([one, other]) = split(&parts[at].shape, cut) {
                    parts[at] = Boxed::new(one);
                    parts.push(Boxed::new(other));
                }
            }
        }
        for Boxed { shape, .. } in parts {
            let c = centroid(&shape);
            // The box matters at the tip of a thin piece, where the tolerance reaches far out.
            let spot = Aabb { min: c, max: c };
            let on_wall = walls.iter().any(|(edges, bounds)| {
                meet(&spot, bounds, EPS) && edges.iter().all(|e| e.value(c) >= -EPS)
            });
            if on_wall || fan(&shape).is_empty() || !piece_inside(&probes, &shape, &near, body) {
                continue;
            }
            let normal = cross(sub(face[2], face[0]), sub(face[1], face[0]));
            out.push(Piece::new(shape.into_iter().rev().collect(), normal));
        }
    }
    out
}
