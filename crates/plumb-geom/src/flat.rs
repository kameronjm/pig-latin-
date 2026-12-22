//! Planes, triangles and convex polygons, as the cut needs them (v0.5.0).

use plumb_math::{cross, dot, length, lerp, normalize, sub, Aabb, Vec3};

/// Distance (m) within which a point counts as on a plane. Only rounding has to fit in it, because
/// the faces of an opening are moved onto those of the body first (see `Solid::snap`).
pub(crate) const EPS: f64 = 1e-8;
/// The plane of a triangle whose cross product (twice its area, m^2) is no longer than this is not
/// used: its direction is mostly rounding.
pub(crate) const MIN_CROSS: f64 = 1e-12;
/// A triangle whose cross product is no longer than this is a line, and is left out.
const LINE_CROSS: f64 = 1e-15;

pub(crate) type Tri = [Vec3; 3];

/// A plane with unit normal `n`; `value(p)` is positive on the side that `n` points to.
#[derive(Clone, Copy)]
pub(crate) struct Plane {
    pub(crate) n: Vec3,
    pub(crate) d: f64,
}

impl Plane {
    /// The plane of a triangle, normal by the right-hand rule.
    pub(crate) fn of(t: &Tri) -> Plane {
        Plane::through(t[0], cross(sub(t[1], t[0]), sub(t[2], t[0])))
    }

    /// The plane through `p` across `n`, which may have any length.
    pub(crate) fn through(p: Vec3, n: Vec3) -> Plane {
        let n = normalize(n);
        Plane { n, d: dot(n, p) }
    }

    pub(crate) fn value(&self, p: Vec3) -> f64 {
        dot(self.n, p) - self.d
    }

    /// The same plane, seen from the other side.
    pub(crate) fn flipped(&self) -> Plane {
        Plane {
            n: self.n.map(|x| -x),
            d: -self.d,
        }
    }
}

/// Twice the area of a triangle; not finite when a corner is not.
pub(crate) fn double_area(t: &Tri) -> f64 {
    length(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// True if the triangle is only a line or a point.
pub(crate) fn is_line(t: &Tri) -> bool {
    let size = double_area(t);
    !size.is_finite() || size <= LINE_CROSS
}

/// The planes through the edges of a convex polygon that lies in a plane with normal `n`. Each
/// plane is turned so that a point inside the polygon has a positive value.
pub(crate) fn edge_planes(poly: &[Vec3], n: Vec3) -> Vec<Plane> {
    let middle = centroid(poly);
    let next = poly.iter().cycle().skip(1);
    let edges = poly.iter().zip(next).map(|(&a, &b)| {
        let plane = Plane::through(a, cross(n, sub(b, a)));
        if plane.value(middle) < 0.0 {
            plane.flipped()
        } else {
            plane
        }
    });
    edges.collect()
}

/// The part of a convex polygon on the side that `side` picks: `side` 1 keeps the points with a
/// value of at least -EPS, `side` -1 the points with at most EPS. Points on the plane are kept by
/// both, and a crossing of the plane gives a point on it.
pub(crate) fn clip(poly: &[Vec3], plane: &Plane, side: f64) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let sa = side * plane.value(a);
        let sb = side * plane.value(b);
        if sa >= -EPS {
            out.push(a);
        }
        if (sa > EPS && sb < -EPS) || (sa < -EPS && sb > EPS) {
            out.push(lerp(a, b, sa / (sa - sb)));
        }
    }
    out
}

/// The two pieces of a convex polygon on either side of a plane, or None when it is on one side.
pub(crate) fn split(poly: &[Vec3], plane: &Plane) -> Option<[Vec<Vec3>; 2]> {
    let (mut above, mut below) = (false, false);
    for &p in poly {
        let value = plane.value(p);
        above |= value > EPS;
        below |= value < -EPS;
    }
    (above && below).then(|| [clip(poly, plane, 1.0), clip(poly, plane, -1.0)])
}

/// Fan triangulation of a convex polygon, without the triangles that are only a line.
pub(crate) fn fan(poly: &[Vec3]) -> Vec<Tri> {
    if poly.len() < 3 {
        return Vec::new();
    }
    poly[1..]
        .windows(2)
        .map(|w| [poly[0], w[0], w[1]])
        .filter(|t| !is_line(t))
        .collect()
}

/// The mean of the corners; inside a convex polygon.
pub(crate) fn centroid(poly: &[Vec3]) -> Vec3 {
    let mut sum = [0.0; 3];
    for p in poly {
        sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
    }
    let k = poly.len().max(1) as f64;
    [sum[0] / k, sum[1] / k, sum[2] / k]
}

/// A flat convex piece of a surface. It keeps the normal of the triangle that it was cut from,
/// whose length is twice the area of that: a thin piece has no direction of its own.
pub(crate) struct Piece {
    pub(crate) corners: Vec<Vec3>,
    pub(crate) normal: Vec3,
    pub(crate) bounds: Aabb,
}

impl Piece {
    pub(crate) fn new(corners: Vec<Vec3>, normal: Vec3) -> Piece {
        let bounds = Aabb::from_points(&corners);
        Piece {
            corners,
            normal,
            bounds,
        }
    }

    pub(crate) fn of(t: &Tri) -> Piece {
        Piece::new(t.to_vec(), cross(sub(t[1], t[0]), sub(t[2], t[0])))
    }

    /// Its plane, or None when the triangle was too thin to have one.
    pub(crate) fn plane(&self) -> Option<Plane> {
        let size = length(self.normal);
        (size.is_finite() && size > MIN_CROSS).then(|| Plane::through(self.corners[0], self.normal))
    }

    pub(crate) fn tris(&self) -> Vec<Tri> {
        fan(&self.corners)
    }
}

/// Whether two boxes meet when one of them is grown by `around`.
pub(crate) fn meet(a: &Aabb, b: &Aabb, around: f64) -> bool {
    (0..3).all(|k| a.max[k] >= b.min[k] - around && a.min[k] <= b.max[k] + around)
}

/// Something with the box around it.
#[derive(Clone, Copy)]
pub(crate) struct Boxed<T> {
    pub(crate) shape: T,
    pub(crate) bounds: Aabb,
}

impl<T: AsRef<[Vec3]>> Boxed<T> {
    pub(crate) fn new(shape: T) -> Boxed<T> {
        let bounds = Aabb::from_points(shape.as_ref());
        Boxed { shape, bounds }
    }
}

pub(crate) fn boxed(tris: &[Tri]) -> Vec<Boxed<Tri>> {
    tris.iter().copied().map(Boxed::new).collect()
}
