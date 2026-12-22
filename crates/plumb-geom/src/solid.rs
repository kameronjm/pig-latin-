//! The closed solids that an opening is made of, and how their planes divide space (v0.5.0).

use crate::flat::{
    centroid, clip, double_area, fan, split, Boxed, Piece, Plane, Tri, EPS, MIN_CROSS,
};
use crate::rays::inside;
use crate::weld::{is_closed, sides, triangles_of, Welder};
use plumb_math::{add, cross, dot, length, normalize, scale, sub, Aabb, Mesh, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};

/// A face of an opening that lies within this (m) of the plane of a face of the body is moved into
/// that plane, so that a wall as thick as its opening keeps no skin. A file written to six decimals
/// puts such faces a few micrometres apart when they are turned.
pub(crate) const SNAP: f64 = 1e-5;
/// How far a corner may be from the plane of its face (m): the corners of a file written to six
/// decimals are off by half a micrometre along each axis.
const ROUGH: f64 = 5e-6;
/// Most planes that a corner is put into.
const MAX_PLANES: usize = 12;
/// Most faces that a face is compared with when those in the same plane are put together.
const MAX_ALIKE: usize = 2000;
/// Most faces that are tried as the next to divide space by, and most polygons that are counted
/// for each.
const MAX_TRIED: usize = 8;
const MAX_COUNTED: usize = 400;
/// How far (m) in front of its faces it is looked whether a cavity lies in a solid: a face of the
/// one may lie in a face of the other, as at the ends of a tube.
const BEFORE: f64 = 10.0 * SNAP;
/// Most faces of a cavity that are looked at for that.
const MAX_LOOKS: usize = 16;

/// A closed solid.
pub(crate) struct Solid {
    points: Vec<Vec3>,
    /// The outward triangles, each with the flat face that it is in, as an index of `planes`.
    tris: Vec<([u32; 3], usize)>,
    planes: Vec<Plane>,
    pub(crate) bounds: Aabb,
}

/// A plane that divides what is left of space, and what comes next on either side of it. The
/// normal points to the front.
pub(crate) struct Step {
    pub(crate) plane: Plane,
    pub(crate) front: Next,
    pub(crate) back: Next,
}

/// What comes next: another plane, by its index, or an answer.
#[derive(Clone, Copy)]
pub(crate) enum Next {
    Step(usize),
    Inside,
    Outside,
}

/// The steps for a convex region that lies behind all of the planes.
pub(crate) fn behind_all(planes: &[Plane]) -> Vec<Step> {
    let last = planes.len().saturating_sub(1);
    let next = |k: usize| {
        if k == last {
            Next::Inside
        } else {
            Next::Step(k + 1)
        }
    };
    let steps = planes.iter().enumerate().map(|(k, plane)| Step {
        plane: *plane,
        front: Next::Outside,
        back: next(k),
    });
    steps.collect()
}

/// The solids of an opening, less `shift`. What is not closed is left out.
pub(crate) fn solids(opening: &Mesh, shift: Vec3) -> Vec<Solid> {
    // Corners that are the same point are joined first, so that a file which repeats a point still
    // forms a closed surface. A triangle with a repeated corner bounds nothing.
    let mut welder = Welder::default();
    let tris: Vec<[u32; 3]> = triangles_of(opening, shift)
        .into_iter()
        .map(|t| t.map(|p| welder.id(p)))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    let groups = components(&tris, &welder.points);
    with_cavities(groups, &welder.points)
        .iter()
        .filter_map(|group| Solid::of(group, &welder.points))
        .collect()
}

/// Puts a surface that is turned inwards together with the one around it: it bounds a cavity of
/// that solid, which stays when the solid is taken away.
fn with_cavities(groups: Vec<Vec<[u32; 3]>>, points: &[Vec3]) -> Vec<Vec<[u32; 3]>> {
    let shapes = |group: &[[u32; 3]]| -> Vec<Boxed<Tri>> {
        let corners = |t: &[u32; 3]| Boxed::new(t.map(|i| points[i as usize]));
        group.iter().map(corners).collect()
    };
    let around = |shapes: &[Boxed<Tri>]| {
        let all = shapes.iter().map(|b| b.bounds);
        all.fold(Aabb::empty(), |all, next| all.union(&next))
    };
    let (mut solids, inwards): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .partition(|group| volume(group, points) >= 0.0);
    if inwards.is_empty() {
        return solids;
    }
    let outwards: Vec<(Aabb, Vec<Boxed<Tri>>)> = solids
        .iter()
        .map(|group| shapes(group))
        .map(|shapes| (around(&shapes), shapes))
        .collect();
    // Points in a cavity, which the faces around it are turned to.
    let within = |group: &[[u32; 3]]| -> Vec<Vec3> {
        let some = group.iter().step_by(group.len().div_ceil(MAX_LOOKS));
        let before = some.filter_map(|t| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            let far = BEFORE / length(normal);
            far.is_finite()
                .then(|| add(centroid(&[a, b, c]), scale(normal, far)))
        });
        before.collect()
    };
    for group in inwards {
        let places = within(&group);
        // The smallest solid around it, when it lies in one that lies in the cavity of another.
        let host = outwards
            .iter()
            .enumerate()
            .filter(|(_, (outer, _))| places.iter().all(|&p| outer.contains_point(p)))
            .filter(|(_, (_, shapes))| places.iter().all(|&p| inside(p, shapes)))
            .min_by(|(_, a), (_, b)| length(a.0.size()).total_cmp(&length(b.0.size())));
        match host {
            Some((host, _)) => solids[host].extend(group),
            None => solids.push(group),
        }
    }
    solids
}

/// Six times the volume that a group of triangles encloses: below zero when it is turned inwards.
fn volume(group: &[[u32; 3]], points: &[Vec3]) -> f64 {
    let o = points[group[0][0] as usize];
    group
        .iter()
        .map(|t| t.map(|i| sub(points[i as usize], o)))
        .map(|[a, b, c]| dot(a, cross(b, c)))
        .sum()
}

impl Solid {
    /// The solid that a group of joined triangles bounds.
    fn of(group: &[[u32; 3]], all_points: &[Vec3]) -> Option<Solid> {
        let mut index: FxHashMap<u32, u32> = FxHashMap::default();
        let mut points: Vec<Vec3> = Vec::new();
        let mut tris: Vec<[u32; 3]> = group
            .iter()
            .map(|t| {
                t.map(|i| {
                    *index.entry(i).or_insert_with(|| {
                        points.push(all_points[i as usize]);
                        points.len() as u32 - 1
                    })
                })
            })
            .collect();
        // A solid that touches itself along an edge has four triangles there.
        if !is_closed(&tris) {
            return None;
        }
        let volume = volume(&tris, &points);
        if !volume.is_finite() || volume == 0.0 {
            return None;
        }
        // An opening whose faces are turned inwards takes away the same.
        if volume < 0.0 {
            tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        let (planes, face) = level(&tris, &mut points)?;
        Some(Solid {
            bounds: Aabb::from_points(&points),
            points,
            tris: tris.into_iter().zip(face).collect(),
            planes,
        })
    }

    /// Its outward triangles, each with the plane of the face that it is in.
    pub(crate) fn faces(&self) -> impl Iterator<Item = (Tri, Plane)> + '_ {
        let corner = |i: u32| self.points[i as usize];
        self.tris
            .iter()
            .map(move |(t, face)| (t.map(corner), self.planes[*face]))
    }

    /// Moves each face into the plane of a piece in `near` that is parallel to it and within SNAP
    /// of all its corners. The piece of the largest triangle gives the plane, because the plane of
    /// a thin one is not exact.
    pub(crate) fn snap(&mut self, near: &[&Piece]) {
        let mut walls: Vec<(f64, Plane)> = near
            .iter()
            .filter_map(|piece| Some((length(piece.normal), piece.plane()?)))
            .collect();
        walls.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut corners: Vec<FxHashSet<u32>> = vec![FxHashSet::default(); self.planes.len()];
        for (t, face) in &self.tris {
            corners[*face].extend(t);
        }
        let mut other = vec![false; self.planes.len()];
        for ((plane, other), corners) in self.planes.iter_mut().zip(&mut other).zip(&corners) {
            let own = *plane;
            let target = walls.iter().find_map(|(_, wall)| {
                let along = dot(wall.n, own.n);
                if along.abs() < 0.999 {
                    return None;
                }
                let wall = if along < 0.0 { wall.flipped() } else { *wall };
                let close = |&i: &u32| wall.value(self.points[i as usize]).abs() <= SNAP;
                corners.iter().all(close).then_some(wall)
            });
            if let Some(target) = target {
                *plane = target;
                *other = true;
            }
        }
        if other.contains(&true) {
            let tris = self.tris.iter().map(|(t, face)| (t, *face));
            settle(&mut self.points, tris, &self.planes, |face| other[face]);
            self.follow(&other);
            self.bounds = Aabb::from_points(&self.points);
        }
    }

    /// Puts the planes of faces through their corners again where these were moved out of them,
    /// except for those that are `fixed`: a plane beside its face would divide space where the
    /// face does not reach.
    fn follow(&mut self, fixed: &[bool]) {
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); self.planes.len()];
        for (k, (_, face)) in self.tris.iter().enumerate() {
            members[*face].push(k);
        }
        let corners = |k: usize| self.tris[k].0.map(|i| self.points[i as usize]);
        let off = |k: usize, plane: &Plane| {
            let far = corners(k).map(|p| plane.value(p).abs());
            far.into_iter().fold(0.0, f64::max)
        };
        let mut own = Vec::new();
        for (face, members) in members.iter().enumerate().filter(|(face, _)| !fixed[*face]) {
            let worst = |plane: &Plane| members.iter().map(|&k| off(k, plane)).fold(0.0, f64::max);
            let is_off = worst(&self.planes[face]);
            let size = |k: &usize| double_area(&corners(*k));
            let largest = members.iter().max_by(|a, b| size(a).total_cmp(&size(b)));
            let Some(&largest) = largest.filter(|k| is_off > EPS && size(k) > MIN_CROSS) else {
                continue;
            };
            // The plane of the largest triangle, and where that does not fit one of the others, its
            // own plane.
            let plane = Plane::of(&corners(largest));
            if worst(&plane) < is_off {
                self.planes[face] = plane;
            }
            let plane = self.planes[face];
            let bent = members.iter().filter(|&&k| off(k, &plane) > ROUGH);
            own.extend(
                bent.filter(|k| size(k) > MIN_CROSS)
                    .map(|&k| (k, Plane::of(&corners(k)))),
            );
        }
        for (k, plane) in own {
            self.tris[k].1 = self.planes.len();
            self.planes.push(plane);
        }
    }

    /// The planes of its faces as steps that tell its inside from its outside.
    pub(crate) fn steps(&self) -> Vec<Step> {
        let convex = self
            .planes
            .iter()
            .all(|plane| self.points.iter().all(|&p| plane.value(p) <= ROUGH));
        if convex {
            return behind_all(&self.planes);
        }
        let mut steps: Vec<Step> = Vec::new();
        // The faces that are left in a part of space, and the step that this part hangs on, with
        // whether it is the front of it. A part without faces is all inside or all outside.
        type Faces = Vec<(Vec<Vec3>, usize)>;
        let all: Faces = self
            .tris
            .iter()
            .map(|(t, face)| (t.map(|i| self.points[i as usize]).to_vec(), *face))
            .collect();
        let mut todo: Vec<(Faces, Option<(usize, bool)>)> = vec![(all, None)];
        while let Some((faces, above)) = todo.pop() {
            let face = self.best_step(&faces);
            let plane = self.planes[face];
            let here = steps.len();
            steps.push(Step {
                plane,
                front: Next::Outside,
                back: Next::Inside,
            });
            match above {
                Some((step, true)) => steps[step].front = Next::Step(here),
                Some((step, false)) => steps[step].back = Next::Step(here),
                None => {}
            }
            let (mut front, mut back): (Faces, Faces) = (Vec::new(), Vec::new());
            for (poly, own) in faces {
                match side_of(&poly, &plane) {
                    _ if own == face => {}
                    Side::On => {}
                    Side::Front => front.push((poly, own)),
                    Side::Back => back.push((poly, own)),
                    Side::Both => {
                        front.push((clip(&poly, &plane, 1.0), own));
                        back.push((clip(&poly, &plane, -1.0), own));
                    }
                }
            }
            if !front.is_empty() {
                todo.push((front, Some((here, true))));
            }
            if !back.is_empty() {
                todo.push((back, Some((here, false))));
            }
        }
        steps
    }

    /// The face to divide by next: one that splits few others, has many polygons in its plane, and
    /// leaves about as many on both sides.
    fn best_step(&self, faces: &[(Vec<Vec3>, usize)]) -> usize {
        let mut count: FxHashMap<usize, usize> = FxHashMap::default();
        for (_, face) in faces {
            *count.entry(*face).or_default() += 1;
        }
        let mut tried: Vec<(usize, usize)> = count.into_iter().map(|(f, n)| (n, f)).collect();
        tried.sort_unstable_by(|a, b| b.cmp(a));
        // Those with the most polygons, and some of the others.
        let rest = tried.split_off(tried.len().min(MAX_TRIED / 2));
        let every = rest.len().div_ceil(MAX_TRIED / 2).max(1);
        tried.extend(rest.into_iter().step_by(every));
        let sample = faces.len().div_ceil(MAX_COUNTED);
        let cost = |face: usize| {
            let plane = &self.planes[face];
            let (mut on, mut front, mut back, mut both) = (0_i64, 0_i64, 0_i64, 0_i64);
            for (poly, _) in faces.iter().step_by(sample) {
                match side_of(poly, plane) {
                    Side::On => on += 1,
                    Side::Front => front += 1,
                    Side::Back => back += 1,
                    Side::Both => both += 1,
                }
            }
            8 * both + (front - back).abs() - on
        };
        tried
            .iter()
            .map(|&(_, face)| (cost(face), face))
            .min()
            .map_or(0, |(_, face)| face)
    }
}

/// Where a polygon lies, seen from a plane.
enum Side {
    On,
    Front,
    Back,
    Both,
}

fn side_of(poly: &[Vec3], plane: &Plane) -> Side {
    let (mut high, mut low) = (0.0_f64, 0.0_f64);
    for &p in poly {
        let value = plane.value(p);
        high = high.max(value);
        low = low.min(value);
    }
    match (high > ROUGH, low < -ROUGH) {
        (true, true) => Side::Both,
        (true, false) => Side::Front,
        (false, true) => Side::Back,
        (false, false) => Side::On,
    }
}

/// What of a piece lies outside of what the steps enclose, or None when that is all of it.
pub(crate) fn outside(piece: &Piece, steps: &[Step]) -> Option<Vec<Piece>> {
    let mut out = Vec::new();
    let mut gone = false;
    let mut todo = vec![(Next::Step(0), piece.corners.clone())];
    while let Some((next, part)) = todo.pop() {
        let step = match next {
            Next::Step(k) => &steps[k],
            Next::Inside => {
                gone |= !fan(&part).is_empty();
                continue;
            }
            Next::Outside => {
                if !fan(&part).is_empty() {
                    out.push(Piece::new(part, piece.normal));
                }
                continue;
            }
        };
        let (mut high, mut low) = (f64::NEG_INFINITY, f64::INFINITY);
        for &p in &part {
            let value = step.plane.value(p);
            high = high.max(value);
            low = low.min(value);
        }
        if high <= EPS && low >= -EPS {
            // The part lies in the plane: what counts is the side that the body is on.
            let body_behind = dot(piece.normal, step.plane.n) > 0.0;
            todo.push((if body_behind { step.back } else { step.front }, part));
        } else if high <= EPS {
            todo.push((step.back, part));
        } else if low >= -EPS {
            todo.push((step.front, part));
        } else if let Some([front, back]) = split(&part, &step.plane) {
            todo.push((step.front, front));
            todo.push((step.back, back));
        }
    }
    gone.then_some(out)
}

/// The triangles of a body with its corners in the planes of its flat faces (see `level`), and
/// whether they are a closed surface.
pub(crate) fn leveled(tris: Vec<Tri>) -> (Vec<Tri>, bool) {
    let mut welder = Welder::default();
    let ids: Vec<[u32; 3]> = tris.iter().map(|t| t.map(|p| welder.id(p))).collect();
    let closed = is_closed(&ids);
    let mut points = welder.points.clone();
    if level(&ids, &mut points).is_none() || !moved(&welder.points, &points) {
        return (tris, closed);
    }
    let corners = |t: &[u32; 3]| t.map(|i| points[i as usize]);
    (ids.iter().map(corners).collect(), closed)
}

/// Whether some point is not where it was, by more than the rounding of the arithmetic.
fn moved(before: &[Vec3], after: &[Vec3]) -> bool {
    let far = |(&a, &b): (&Vec3, &Vec3)| length(sub(a, b)) > EPS / 100.0;
    before.iter().zip(after).any(far)
}

/// Finds the flat faces of a surface: their planes, and the face of each triangle. A file that is
/// written to six decimals has faces that are not quite flat, so a triangle belongs to the face
/// next to it when it lies within ROUGH of its plane, faces that are in one plane are one, and the
/// corners are moved into the planes of the faces that meet there. None when no triangle is large
/// enough to have a plane.
fn level(tris: &[[u32; 3]], points: &mut [Vec3]) -> Option<(Vec<Plane>, Vec<usize>)> {
    let corners: Vec<Tri> = tris.iter().map(|t| t.map(|i| points[i as usize])).collect();
    let area: Vec<Vec3> = corners
        .iter()
        .map(|[a, b, c]| cross(sub(*b, *a), sub(*c, *a)))
        .collect();
    let size: Vec<f64> = area.iter().map(|&a| length(a)).collect();
    let mut at_side: FxHashMap<(u32, u32), Vec<usize>> = FxHashMap::default();
    for (t, tri) in tris.iter().enumerate() {
        for (a, b) in sides(*tri) {
            at_side.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    let beside = |t: usize| {
        let around = sides(tris[t]).map(|(a, b)| &at_side[&(a.min(b), a.max(b))]);
        around.into_iter().flatten().copied()
    };
    // The largest triangles tell the planes best, so the faces grow from them.
    let mut order: Vec<usize> = (0..tris.len()).filter(|&t| size[t] > MIN_CROSS).collect();
    order.sort_by(|&a, &b| size[b].total_cmp(&size[a]));
    let mut face: Vec<Option<usize>> = vec![None; tris.len()];
    let mut faces: Vec<(Plane, Vec<usize>)> = Vec::new();
    for start in order {
        if face[start].is_some() {
            continue;
        }
        let seed = Plane::of(&corners[start]);
        // A thin triangle has no direction of its own.
        let fits = |t: usize| {
            in_plane(&corners[t], &seed)
                && (size[t] <= MIN_CROSS || dot(area[t], seed.n) > 0.99 * size[t])
        };
        let mut members = vec![start];
        face[start] = Some(faces.len());
        let mut at = 0;
        while let Some(&t) = members.get(at) {
            at += 1;
            for next in beside(t) {
                if face[next].is_none() && fits(next) {
                    face[next] = Some(faces.len());
                    members.push(next);
                }
            }
        }
        faces.push((seed, members));
    }
    let same = together(&faces, &corners);
    // All triangles of a plane tell it together: by the sum of their areas, through their middle.
    let mut sums = vec![([0.0; 3], [0.0; 3], 0.0); faces.len()];
    for (k, (_, members)) in faces.iter().enumerate() {
        let (normal, middle, whole) = &mut sums[same[k]];
        for &t in members {
            *normal = add(*normal, area[t]);
            *middle = add(*middle, scale(centroid(&corners[t]), size[t]));
            *whole += size[t];
        }
    }
    let mut planes: Vec<Plane> = sums
        .iter()
        .map(|&(normal, middle, whole)| Plane::through(scale(middle, 1.0 / whole), normal))
        .collect();
    // One corner that is a little off tilts the thin triangles of a frame, and their sum with them.
    // The plane of the largest triangle fits all of them, or they would not be in this face.
    for (k, (_, members)) in faces.iter().enumerate() {
        let plane = &mut planes[same[k]];
        if !members.iter().all(|&t| in_plane(&corners[t], plane)) {
            *plane = faces[same[k]].0;
        }
    }
    // What is left are thin triangles: they go with a face next to them.
    while let Some(first) = face.iter().position(Option::is_none) {
        let mut changed = false;
        for t in first..tris.len() {
            if face[t].is_none() {
                face[t] = beside(t).find_map(|next| face[next]);
                changed |= face[t].is_some();
            }
        }
        if !changed {
            return None;
        }
    }
    let face: Vec<usize> = face.into_iter().flatten().map(|f| same[f]).collect();
    let in_faces = tris.iter().zip(face.iter().copied());
    settle(points, in_faces, &planes, |_| true);
    Some((planes, face))
}

fn in_plane(t: &Tri, plane: &Plane) -> bool {
    t.iter().all(|&p| plane.value(p).abs() <= ROUGH)
}

/// For each face the first one that is in the same plane and faces the same way.
fn together(faces: &[(Plane, Vec<usize>)], corners: &[Tri]) -> Vec<usize> {
    // Planes that are the same give about the same number here, so only those near in this order
    // are compared.
    let key = |k: usize| dot(faces[k].0.n, [0.5257, 0.6309, 0.5705]);
    let mut order: Vec<usize> = (0..faces.len()).collect();
    order.sort_by(|&a, &b| key(a).total_cmp(&key(b)));
    let mut same: Vec<usize> = (0..faces.len()).collect();
    for (at, &a) in order.iter().enumerate() {
        let near = order[at + 1..].iter().take(MAX_ALIKE);
        for &b in near.take_while(|&&b| key(b) - key(a) < 1e-3) {
            let (one, other) = (a.min(b), a.max(b));
            // The first face is the larger one, whose plane is the more exact.
            let (plane, members) = (&faces[one].0, &faces[other].1);
            if same[other] == other
                && same[one] == one
                && dot(plane.n, faces[other].0.n) > 0.999
                && members.iter().all(|&t| in_plane(&corners[t], plane))
            {
                same[other] = one;
            }
        }
    }
    same
}

/// Moves the corners of the faces that are `chosen` to where the planes of their faces meet.
fn settle<'a>(
    points: &mut [Vec3],
    tris: impl Iterator<Item = (&'a [u32; 3], usize)>,
    planes: &[Plane],
    chosen: impl Fn(usize) -> bool,
) {
    let mut through: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (t, face) in tris {
        for &i in t {
            let faces = &mut through[i as usize];
            if !faces.contains(&face) {
                faces.push(face);
            }
        }
    }
    for (p, faces) in points.iter_mut().zip(&mut through) {
        if !faces.iter().any(|&f| chosen(f)) {
            continue;
        }
        // The chosen ones first, in case that there are too many.
        faces.sort_by_key(|&f| !chosen(f));
        let mut own: Vec<Plane> = Vec::new();
        for plane in faces.iter().map(|&f| planes[f]) {
            if own.len() < MAX_PLANES && own.iter().all(|q| q.n != plane.n) {
                own.push(plane);
            }
        }
        *p = meeting_point(&own, *p);
    }
}

/// The point close to p where the three planes meet that are the least parallel; with fewer planes,
/// or when no three of them meet close to p, the nearest point on two planes or on the first one.
fn meeting_point(planes: &[Plane], p: Vec3) -> Vec3 {
    let moved = |step: Vec3| (length(step) < 100.0 * SNAP).then(|| add(p, step));
    let mut best = (1e-3, None);
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            let ab = cross(a.n, b.n);
            for c in &planes[j + 1..] {
                let det = dot(ab, c.n);
                if det.abs() <= best.0 {
                    continue;
                }
                // Solved for the way from p, which is short, so far coordinates cost no digits.
                let (x, y, z) = (-a.value(p), -b.value(p), -c.value(p));
                let (bc, ca) = (cross(b.n, c.n), cross(c.n, a.n));
                let step: Vec3 = std::array::from_fn(|k| (x * bc[k] + y * ca[k] + z * ab[k]) / det);
                if let Some(q) = moved(step) {
                    best = (det.abs(), Some(q));
                }
            }
        }
    }
    let mut pair = (1e-3, None);
    for (i, a) in planes.iter().enumerate().filter(|_| best.1.is_none()) {
        for b in &planes[i + 1..] {
            let along = dot(a.n, b.n);
            let apart = 1.0 - along * along;
            if apart <= pair.0 {
                continue;
            }
            let (x, y) = (-a.value(p), -b.value(p));
            let of_a = scale(a.n, (x - along * y) / apart);
            let of_b = scale(b.n, (y - along * x) / apart);
            if let Some(q) = moved(add(of_a, of_b)) {
                pair = (apart, Some(q));
            }
        }
    }
    let one = || moved(scale(planes.first()?.n, -planes.first()?.value(p)));
    best.1.or(pair.1).or_else(one).unwrap_or(p)
}

/// Groups triangles into the solids that they bound: two triangles belong together when they meet at
/// an edge with the inside between them.
fn components(tris: &[[u32; 3]], points: &[Vec3]) -> Vec<Vec<[u32; 3]>> {
    let mut by_edge: FxHashMap<(u32, u32), Vec<usize>> = FxHashMap::default();
    for (t, tri) in tris.iter().enumerate() {
        for (a, b) in sides(*tri) {
            by_edge.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); tris.len()];
    for (edge, around) in &by_edge {
        for (a, b) in neighbours(*edge, around, tris, points) {
            beside[a].push(b);
            beside[b].push(a);
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut groups = Vec::new();
    for start in 0..tris.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut group = Vec::new();
        while let Some(t) = stack.pop() {
            group.push(t);
            for &u in &beside[t] {
                if !seen[u] {
                    seen[u] = true;
                    stack.push(u);
                }
            }
        }
        group.sort_unstable();
        groups.push(group.into_iter().map(|t| tris[t]).collect());
    }
    groups
}

/// The pairs among the triangles around an edge that bound the same solid. Two triangles are one
/// pair. More of them meet where solids touch: going round the edge, the inside of a solid is
/// entered through one triangle and left through the next.
fn neighbours(
    (a, b): (u32, u32),
    around: &[usize],
    tris: &[[u32; 3]],
    points: &[Vec3],
) -> Vec<(usize, usize)> {
    if around.len() <= 2 {
        return around.windows(2).map(|w| (w[0], w[1])).collect();
    }
    let at = |i: u32| points[i as usize];
    let axis = normalize(sub(at(b), at(a)));
    let third = |t: usize| tris[t].iter().copied().find(|&i| i != a && i != b);
    let Some(first) = third(around[0]) else {
        return Vec::new();
    };
    let side = cross(axis, sub(at(first), at(a)));
    let up = cross(side, axis);
    let (side, up) = (normalize(side), normalize(up));
    // The angle of each triangle, and whether it runs from a to b: then its solid lies before it.
    let mut turn: Vec<(f64, bool, usize)> = around
        .iter()
        .filter_map(|&t| {
            let to = sub(at(third(t)?), at(a));
            let angle = dot(to, side).atan2(dot(to, up));
            // Triangles on top of each other have one angle.
            let angle = (angle * 1e6).round() / 1e6;
            let forward = sides(tris[t]).contains(&(a, b));
            Some((angle, !forward, t))
        })
        .collect();
    turn.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    let next = turn.iter().cycle().skip(1);
    turn.iter()
        .zip(next)
        .filter(|(from, to)| from.1 && !to.1)
        .map(|(from, to)| (from.2, to.2))
        .collect()
}
