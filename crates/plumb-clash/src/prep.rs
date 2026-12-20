//! Per-mesh preprocessing and mesh-level queries: containment, intersection
//! and surface distance. Malformed input (bad indices, non-finite positions)
//! is skipped rather than causing a panic.

use crate::prim::{body_distance, finite, tri_finite, witness, Body, EPS};
use plumb_math::{cross, dot, normalize, sub, Aabb, Mesh, Vec3};

/// Sanitised triangle data of one mesh, prepared once for repeated queries.
pub(crate) struct Prep {
    /// Bounding box over all finite positions of the mesh (as `Mesh::aabb`).
    pub(crate) aabb: Aabb,
    /// Triangles whose indices and vertices are valid.
    pub(crate) tris: Vec<[Vec3; 3]>,
    /// Classified body of each entry of `tris`.
    pub(crate) bodies: Vec<Body>,
    /// Bounding box of each entry of `tris`.
    pub(crate) boxes: Vec<Aabb>,
    /// Unique vertices referenced by valid triangles.
    pub(crate) verts: Vec<Vec3>,
}

impl Prep {
    /// Prepares a mesh. Returns `None` if it has no valid triangle.
    pub(crate) fn from_mesh(mesh: &Mesh) -> Option<Prep> {
        let mut aabb = Aabb::empty();
        for p in &mesh.positions {
            if finite(*p) {
                aabb.expand(*p);
            }
        }
        let mut tris = Vec::new();
        let mut used: Vec<usize> = Vec::new();
        for t in &mesh.triangles {
            let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx.iter().any(|&i| i >= mesh.positions.len()) {
                continue;
            }
            let v = [
                mesh.positions[idx[0]],
                mesh.positions[idx[1]],
                mesh.positions[idx[2]],
            ];
            if !tri_finite(&v) {
                continue;
            }
            tris.push(v);
            used.extend_from_slice(&idx);
        }
        if tris.is_empty() {
            return None;
        }
        used.sort_unstable();
        used.dedup();
        let verts = used.iter().map(|&i| mesh.positions[i]).collect();
        let bodies = tris.iter().map(Body::of).collect();
        let boxes = tris.iter().map(|t| Aabb::from_points(t)).collect();
        Some(Prep {
            aabb,
            tris,
            bodies,
            boxes,
            verts,
        })
    }
}

/// Tolerance-inflated closed overlap of two boxes.
pub(crate) fn overlaps_eps(a: &Aabb, b: &Aabb) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] + EPS && b.min[k] <= a.max[k] + EPS)
}

/// True if `p` lies in `b` up to the tolerance `EPS`.
fn within_eps(p: Vec3, b: &Aabb) -> bool {
    (0..3).all(|k| p[k] >= b.min[k] - EPS && p[k] <= b.max[k] + EPS)
}

/// Picks the axis along which the box minima are most spread out.
pub(crate) fn best_axis<'a>(boxes: impl Iterator<Item = &'a Aabb>) -> usize {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for b in boxes {
        for k in 0..3 {
            lo[k] = lo[k].min(b.min[k]);
            hi[k] = hi[k].max(b.min[k]);
        }
    }
    let spread = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut best = 0;
    for k in 1..3 {
        if spread[k] > spread[best] {
            best = k;
        }
    }
    best
}

/// Sort-and-sweep over two lists of `(id, box)`. Calls `f(i, j)` for every
/// pair whose boxes overlap, stopping at the first `true`. Returns whether
/// any call returned `true`.
pub(crate) fn sweep_two(
    a: &[(usize, Aabb)],
    b: &[(usize, Aabb)],
    mut f: impl FnMut(usize, usize) -> bool,
) -> bool {
    let axis = best_axis(a.iter().chain(b.iter()).map(|(_, bx)| bx));
    let mut sa = a.to_vec();
    sa.sort_by(|x, y| x.1.min[axis].total_cmp(&y.1.min[axis]).then(x.0.cmp(&y.0)));
    let mut sb = b.to_vec();
    sb.sort_by(|x, y| x.1.min[axis].total_cmp(&y.1.min[axis]).then(x.0.cmp(&y.0)));
    let mut start = 0;
    for (i, bi) in &sa {
        while start < sb.len() && sb[start].1.max[axis] + EPS < bi.min[axis] {
            start += 1;
        }
        for (j, bj) in &sb[start..] {
            if bj.min[axis] > bi.max[axis] + EPS {
                break;
            }
            if overlaps_eps(bi, bj) && f(*i, *j) {
                return true;
            }
        }
    }
    false
}

/// Ray directions used by the parity test. None is axis-aligned; the
/// alternatives are used only if the primary ray grazes an edge or vertex.
fn ray_dirs() -> [Vec3; 3] {
    [
        normalize([1.0, 0.3713, 0.1927]),
        normalize([-0.4417, 0.8123, -0.3761]),
        normalize([0.2339, -0.5507, 0.7993]),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RayHit {
    Miss,
    Crossing,
    Ambiguous,
}

/// Möller-Trumbore ray/triangle test for a ray from `o` along unit `d`.
fn ray_hit(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> RayHit {
    const TOL: f64 = 1e-9;
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return RayHit::Miss;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, h) * inv;
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    let dist = dot(e2, q) * inv;
    let w = 1.0 - u - v;
    if u < -TOL || v < -TOL || w < -TOL || dist < -TOL {
        return RayHit::Miss;
    }
    if u.abs() <= TOL || v.abs() <= TOL || w.abs() <= TOL || dist.abs() <= TOL {
        return RayHit::Ambiguous;
    }
    RayHit::Crossing
}

/// Counts ray crossings of `tris`; `ambiguous` is set if any crossing grazes
/// an edge, a vertex or the origin.
fn cast(o: Vec3, d: Vec3, tris: &[[Vec3; 3]]) -> (usize, bool) {
    let mut count = 0;
    let mut ambiguous = false;
    for t in tris {
        match ray_hit(o, d, t) {
            RayHit::Crossing => count += 1,
            RayHit::Miss => {}
            RayHit::Ambiguous => ambiguous = true,
        }
    }
    (count, ambiguous)
}

/// Parity-of-crossings containment test. Non-finite points are outside.
pub(crate) fn point_in(p: Vec3, prep: &Prep) -> bool {
    if !finite(p) {
        return false;
    }
    let mut primary = false;
    for (k, d) in ray_dirs().iter().enumerate() {
        let (count, ambiguous) = cast(p, *d, &prep.tris);
        if k == 0 {
            primary = count % 2 == 1;
        }
        if !ambiguous {
            return count % 2 == 1;
        }
    }
    primary
}

/// True if the surfaces of `a` and `b` intersect, or a vertex of one lies
/// inside the other.
pub(crate) fn prepared_intersect(a: &Prep, b: &Prep) -> bool {
    if !overlaps_eps(&a.aabb, &b.aabb) {
        return false;
    }
    let ia: Vec<(usize, Aabb)> = (0..a.tris.len())
        .filter(|&i| overlaps_eps(&a.boxes[i], &b.aabb))
        .map(|i| (i, a.boxes[i]))
        .collect();
    let ib: Vec<(usize, Aabb)> = (0..b.tris.len())
        .filter(|&j| overlaps_eps(&b.boxes[j], &a.aabb))
        .map(|j| (j, b.boxes[j]))
        .collect();
    if !ia.is_empty()
        && !ib.is_empty()
        && sweep_two(&ia, &ib, |i, j| {
            witness(&a.bodies[i], &b.bodies[j]).is_some()
        })
    {
        return true;
    }
    a.verts
        .iter()
        .any(|&p| within_eps(p, &b.aabb) && point_in(p, b))
        || b.verts
            .iter()
            .any(|&p| within_eps(p, &a.aabb) && point_in(p, a))
}

/// Minimum surface distance below `max`, with closest points, or `None`.
pub(crate) fn prepared_distance(a: &Prep, b: &Prep, max: f64) -> Option<(f64, Vec3, Vec3)> {
    if max.is_nan() || max <= 0.0 {
        return None;
    }
    if a.aabb.distance(&b.aabb) >= max {
        return None;
    }
    let mut thr = max;
    let mut best = None;
    for i in 0..a.tris.len() {
        for j in 0..b.tris.len() {
            if a.boxes[i].distance(&b.boxes[j]) >= thr {
                continue;
            }
            let (d, p, q) = body_distance(&a.bodies[i], &b.bodies[j]);
            if d < thr {
                thr = d;
                best = Some((d, p, q));
                if d <= 0.0 {
                    return best;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Aabb {
        Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        }
    }

    #[test]
    fn point_in_box_inside_outside() {
        let p = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        assert!(point_in([0.5, 0.5, 0.5], &p));
        assert!(point_in([0.1, 0.9, 0.2], &p));
        assert!(!point_in([1.5, 0.5, 0.5], &p));
        assert!(!point_in([-0.1, 0.5, 0.5], &p));
        assert!(!point_in([f64::NAN, 0.5, 0.5], &p));
    }

    #[test]
    fn ray_grazing_vertex_falls_back_without_panic() {
        // Point on the line through a box vertex along the primary direction.
        let p = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        let _ = point_in([0.0, 0.0, 0.0], &p);
        let _ = point_in([1.0, 1.0, 1.0], &p);
    }

    #[test]
    fn from_mesh_skips_bad_indices() {
        let mesh = Mesh {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2], [0, 1, 7]],
        };
        let p = Prep::from_mesh(&mesh).unwrap();
        assert_eq!(p.tris.len(), 1);
        assert_eq!(p.verts.len(), 3);
    }

    #[test]
    fn from_mesh_skips_non_finite() {
        let mesh = Mesh {
            positions: vec![
                [0.0; 3],
                [f64::NAN, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        };
        let p = Prep::from_mesh(&mesh).unwrap();
        assert_eq!(p.tris.len(), 1);
    }

    #[test]
    fn from_mesh_none_when_no_valid_triangle() {
        assert!(Prep::from_mesh(&Mesh::new()).is_none());
        let mesh = Mesh {
            positions: vec![[0.0; 3]],
            triangles: vec![[0, 0, 5]],
        };
        assert!(Prep::from_mesh(&mesh).is_none());
    }

    #[test]
    fn mesh_containment_via_prepared() {
        let outer = Prep::from_mesh(&Mesh::box_mesh(&unit())).unwrap();
        let inner = Prep::from_mesh(&Mesh::box_mesh(&Aabb {
            min: [0.2; 3],
            max: [0.4; 3],
        }))
        .unwrap();
        assert!(prepared_intersect(&outer, &inner));
        assert!(prepared_intersect(&inner, &outer));
    }

    #[test]
    fn best_axis_picks_spread_axis() {
        let boxes = [
            Aabb {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 1.0, 1.0],
            },
            Aabb {
                min: [0.0, 5.0, 0.0],
                max: [1.0, 6.0, 1.0],
            },
        ];
        assert_eq!(best_axis(boxes.iter()), 1);
    }
}
