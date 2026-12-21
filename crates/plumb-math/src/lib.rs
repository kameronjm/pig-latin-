#![forbid(unsafe_code)]
//! plumb-math: vectors, 4x4 matrices, axis-aligned boxes and triangle meshes.
//!
//! Fully implemented in the skeleton. plumb uses metres for geometry.

/// A 3D vector or point, `[x, y, z]`.
pub type Vec3 = [f64; 3];

/// Component-wise sum `a + b`.
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Component-wise difference `a - b`.
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Multiplies every component of `a` by `s`.
pub fn scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Dot product.
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cross product `a x b`.
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Euclidean length.
///
/// NaN if a component is NaN; else `+inf` if a component is infinite; else `sqrt(dot(a, a))` when
/// `dot(a, a)` is finite and `>= 1e-290`; otherwise `m * sqrt(sum of (a_i / m)^2)` with
/// `m = max |a_i|`, and `0` when `m == 0`.
pub fn length(a: Vec3) -> f64 {
    // The v0.4.1 path first: a finite dot(a, a) means every component is finite.
    let d = dot(a, a);
    if d.is_finite() && d >= 1e-290 {
        return d.sqrt();
    }
    if a.iter().any(|c| c.is_nan()) {
        return f64::NAN;
    }
    if a.iter().any(|c| c.is_infinite()) {
        return f64::INFINITY;
    }
    let m = max_abs(a);
    if m == 0.0 {
        return 0.0;
    }
    let u = divide(a, m);
    m * dot(u, u).sqrt()
}

/// Largest absolute component of `a`.
fn max_abs(a: Vec3) -> f64 {
    a.iter().fold(0.0_f64, |m, c| m.max(c.abs()))
}

/// Each component of `a` divided by `s`.
fn divide(a: Vec3, s: f64) -> Vec3 {
    [a[0] / s, a[1] / s, a[2] / s]
}

/// Euclidean distance between two points.
pub fn distance(a: Vec3, b: Vec3) -> f64 {
    length(sub(a, b))
}

/// Unit vector in the direction of `a`; `[0,0,0]` if `length(a) < 1e-15`.
///
/// NaN in all three components if a component is not finite; else `a_i * (1 / length(a))` when
/// `dot(a, a)` is finite and `>= 1e-290`; otherwise `(a_i / m) / length(a / m)` with
/// `m = max |a_i|`.
pub fn normalize(a: Vec3) -> Vec3 {
    // The v0.4.1 path first, bit for bit: there `length(a)` is `d.sqrt()`.
    let d = dot(a, a);
    if d.is_finite() && d >= 1e-290 {
        let l = d.sqrt();
        if l < 1e-15 {
            return [0.0; 3];
        }
        return scale(a, 1.0 / l);
    }
    if a.iter().any(|c| !c.is_finite()) {
        return [f64::NAN; 3];
    }
    if length(a) < 1e-15 {
        return [0.0; 3];
    }
    let u = divide(a, max_abs(a));
    divide(u, length(u))
}

/// Linear interpolation `a + (b - a) * t`.
pub fn lerp(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    add(a, scale(sub(b, a), t))
}

/// Row-major 4x4 matrix, m.0[row][col]. Points are column vectors: p' = M * [x, y, z, 1]^T.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mat4(pub [[f64; 4]; 4]);

impl Default for Mat4 {
    /// The identity matrix.
    fn default() -> Mat4 {
        Mat4::identity()
    }
}

fn det3(a: [[f64; 3]; 3]) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

/// The 3x3 minor of `m` with row `r` and column `c` removed.
fn minor(m: &[[f64; 4]; 4], r: usize, c: usize) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    let mut ri = 0;
    for (i, row) in m.iter().enumerate() {
        if i == r {
            continue;
        }
        let mut ci = 0;
        for (j, &v) in row.iter().enumerate() {
            if j == c {
                continue;
            }
            out[ri][ci] = v;
            ci += 1;
        }
        ri += 1;
    }
    out
}

impl Mat4 {
    /// The identity matrix.
    pub fn identity() -> Mat4 {
        Mat4([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Pure translation by `t`.
    pub fn translation(t: Vec3) -> Mat4 {
        let mut m = Mat4::identity();
        m.0[0][3] = t[0];
        m.0[1][3] = t[1];
        m.0[2][3] = t[2];
        m
    }

    /// Axis-aligned scaling by `s`.
    pub fn scaling(s: Vec3) -> Mat4 {
        let mut m = Mat4::identity();
        m.0[0][0] = s[0];
        m.0[1][1] = s[1];
        m.0[2][2] = s[2];
        m
    }

    /// Columns 0, 1, 2 are the x, y, z axes; column 3 is the origin.
    pub fn from_axes(origin: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Mat4 {
        Mat4([
            [x[0], y[0], z[0], origin[0]],
            [x[1], y[1], z[1], origin[1]],
            [x[2], y[2], z[2], origin[2]],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Matrix product `self * rhs`.
    pub fn mul(&self, rhs: &Mat4) -> Mat4 {
        let mut out = [[0.0; 4]; 4];
        for (i, out_row) in out.iter_mut().enumerate() {
            for (j, cell) in out_row.iter_mut().enumerate() {
                *cell = (0..4).map(|k| self.0[i][k] * rhs.0[k][j]).sum();
            }
        }
        Mat4(out)
    }

    /// Applies the affine transform to a point (translation included).
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        let m = &self.0;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
        ]
    }

    /// Applies only the linear part of the transform to a direction (ignores translation).
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        let m = &self.0;
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    }

    /// Determinant (Laplace expansion along row 0).
    pub fn determinant(&self) -> f64 {
        (0..4)
            .map(|j| {
                let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                sign * self.0[0][j] * det3(minor(&self.0, 0, j))
            })
            .sum()
    }

    /// Inverse matrix, or `None` if `|det| < 1e-12`.
    pub fn inverse(&self) -> Option<Mat4> {
        let det = self.determinant();
        if det.abs() < 1e-12 {
            return None;
        }
        let mut inv = [[0.0; 4]; 4];
        for (c, column) in inv.iter_mut().enumerate() {
            for (r, cell) in column.iter_mut().enumerate() {
                let sign = if (r + c) % 2 == 0 { 1.0 } else { -1.0 };
                // Adjugate is the transposed cofactor matrix.
                *cell = sign * det3(minor(&self.0, r, c)) / det;
            }
        }
        Some(Mat4(inv))
    }
}

/// Axis-aligned bounding box. An empty box has min = +inf and max = -inf.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// The empty box (contains nothing; identity for `union`).
    pub fn empty() -> Aabb {
        Aabb {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }

    /// Smallest box containing all points; `empty()` for no points.
    pub fn from_points(points: &[Vec3]) -> Aabb {
        let mut b = Aabb::empty();
        for &p in points {
            b.expand(p);
        }
        b
    }

    /// True if any `min[i] > max[i]`.
    pub fn is_empty(&self) -> bool {
        (0..3).any(|i| self.min[i] > self.max[i])
    }

    /// Grows the box to contain `p`.
    pub fn expand(&mut self, p: Vec3) {
        for (i, &v) in p.iter().enumerate() {
            self.min[i] = self.min[i].min(v);
            self.max[i] = self.max[i].max(v);
        }
    }

    /// Smallest box containing both boxes.
    pub fn union(&self, other: &Aabb) -> Aabb {
        let mut min = [0.0; 3];
        let mut max = [0.0; 3];
        for i in 0..3 {
            min[i] = self.min[i].min(other.min[i]);
            max[i] = self.max[i].max(other.max[i]);
        }
        Aabb { min, max }
    }

    /// Closed-box overlap test; touching counts; false if either box is empty.
    pub fn intersects(&self, other: &Aabb) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        (0..3).all(|i| self.min[i] <= other.max[i] && other.min[i] <= self.max[i])
    }

    /// Overlap box: componentwise max of mins and min of maxes; may be empty.
    pub fn intersection(&self, other: &Aabb) -> Aabb {
        let mut min = [0.0; 3];
        let mut max = [0.0; 3];
        for i in 0..3 {
            min[i] = self.min[i].max(other.min[i]);
            max[i] = self.max[i].min(other.max[i]);
        }
        Aabb { min, max }
    }

    /// Grows every side by `d`. An empty box stays empty.
    pub fn inflate(&self, d: f64) -> Aabb {
        if self.is_empty() {
            return *self;
        }
        let mut b = *self;
        for i in 0..3 {
            b.min[i] -= d;
            b.max[i] += d;
        }
        b
    }

    /// Centre point. Not meaningful for an empty box (yields NaN).
    pub fn center(&self) -> Vec3 {
        scale(add(self.min, self.max), 0.5)
    }

    /// Extents `max - min`; `[0,0,0]` for an empty box.
    pub fn size(&self) -> Vec3 {
        if self.is_empty() {
            [0.0; 3]
        } else {
            sub(self.max, self.min)
        }
    }

    /// Closed containment test.
    pub fn contains_point(&self, p: Vec3) -> bool {
        (0..3).all(|i| self.min[i] <= p[i] && p[i] <= self.max[i])
    }

    /// 0 if the boxes intersect, the Euclidean gap otherwise, +inf if either is empty.
    pub fn distance(&self, other: &Aabb) -> f64 {
        if self.is_empty() || other.is_empty() {
            return f64::INFINITY;
        }
        let mut sum = 0.0;
        for i in 0..3 {
            let gap = (other.min[i] - self.max[i])
                .max(self.min[i] - other.max[i])
                .max(0.0);
            sum += gap * gap;
        }
        sum.sqrt()
    }
}

/// Indexed triangle mesh. Triangles index into `positions`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// An empty mesh.
    pub fn new() -> Mesh {
        Mesh::default()
    }

    /// True if the mesh has no triangles.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// Bounding box over all positions.
    pub fn aabb(&self) -> Aabb {
        Aabb::from_points(&self.positions)
    }

    /// Appends `other`, re-basing its indices.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.triangles.extend(
            other
                .triangles
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
    }

    /// Transforms positions. If m.determinant() < 0 it also reverses each triangle's
    /// winding, so outward orientation is preserved under mirroring.
    pub fn transform(&mut self, m: &Mat4) {
        for p in self.positions.iter_mut() {
            *p = m.transform_point(*p);
        }
        if m.determinant() < 0.0 {
            for t in self.triangles.iter_mut() {
                t.swap(1, 2);
            }
        }
    }

    /// Transformed copy of the mesh; see `transform`.
    pub fn transformed(&self, m: &Mat4) -> Mesh {
        let mut out = self.clone();
        out.transform(m);
        out
    }

    /// Positions of triangle `i`. Panics if `i` or an index it refers to is out of range.
    pub fn triangle(&self, i: usize) -> [Vec3; 3] {
        let t = self.triangles[i];
        [
            self.positions[t[0] as usize],
            self.positions[t[1] as usize],
            self.positions[t[2] as usize],
        ]
    }

    /// Sum over triangles of dot(a, cross(b, c)) / 6. Positive for outward orientation.
    pub fn signed_volume(&self) -> f64 {
        (0..self.triangles.len())
            .map(|i| {
                let [a, b, c] = self.triangle(i);
                dot(a, cross(b, c))
            })
            .sum::<f64>()
            / 6.0
    }

    /// Absolute value of `signed_volume`.
    pub fn volume(&self) -> f64 {
        self.signed_volume().abs()
    }

    /// Total triangle area.
    pub fn surface_area(&self) -> f64 {
        (0..self.triangles.len())
            .map(|i| {
                let [a, b, c] = self.triangle(i);
                0.5 * length(cross(sub(b, a), sub(c, a)))
            })
            .sum()
    }

    /// 8 vertices, 12 triangles, outward-oriented (counter-clockwise seen from outside).
    pub fn box_mesh(b: &Aabb) -> Mesh {
        let (lo, hi) = (b.min, b.max);
        let positions = vec![
            [lo[0], lo[1], lo[2]], // 0
            [hi[0], lo[1], lo[2]], // 1
            [hi[0], hi[1], lo[2]], // 2
            [lo[0], hi[1], lo[2]], // 3
            [lo[0], lo[1], hi[2]], // 4
            [hi[0], lo[1], hi[2]], // 5
            [hi[0], hi[1], hi[2]], // 6
            [lo[0], hi[1], hi[2]], // 7
        ];
        let triangles = vec![
            [0, 2, 1],
            [0, 3, 2], // bottom, -z
            [4, 5, 6],
            [4, 6, 7], // top, +z
            [0, 1, 5],
            [0, 5, 4], // front, -y
            [2, 3, 7],
            [2, 7, 6], // back, +y
            [0, 4, 7],
            [0, 7, 3], // left, -x
            [1, 2, 6],
            [1, 6, 5], // right, +x
        ];
        Mesh {
            positions,
            triangles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-9;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < EPS
    }

    fn vclose(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|i| close(a[i], b[i]))
    }

    fn mclose(a: &Mat4, b: &Mat4) -> bool {
        (0..4).all(|i| (0..4).all(|j| close(a.0[i][j], b.0[i][j])))
    }

    fn unit_box() -> Aabb {
        Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        }
    }

    #[test]
    fn vec_add_sub_scale() {
        assert_eq!(add([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), [5.0, 7.0, 9.0]);
        assert_eq!(sub([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), [-3.0, -3.0, -3.0]);
        assert_eq!(scale([1.0, -2.0, 3.0], 2.0), [2.0, -4.0, 6.0]);
    }

    #[test]
    fn vec_dot_cross() {
        assert!(close(dot([1.0, 2.0, 3.0], [4.0, -5.0, 6.0]), 12.0));
        assert_eq!(cross([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(cross([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        // Cross product is orthogonal to both inputs.
        let a = [1.0, 2.0, 3.0];
        let b = [-2.0, 0.5, 4.0];
        let c = cross(a, b);
        assert!(close(dot(c, a), 0.0) && close(dot(c, b), 0.0));
    }

    #[test]
    fn vec_length_distance() {
        assert!(close(length([3.0, 4.0, 0.0]), 5.0));
        assert!(close(distance([1.0, 1.0, 1.0], [4.0, 5.0, 1.0]), 5.0));
        assert!(close(distance([2.0; 3], [2.0; 3]), 0.0));
    }

    #[test]
    fn vec_normalize() {
        let n = normalize([0.0, 3.0, 4.0]);
        assert!(vclose(n, [0.0, 0.6, 0.8]));
        assert!(close(length(n), 1.0));
    }

    #[test]
    fn vec_normalize_zero_is_zero() {
        assert_eq!(normalize([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        // Below the 1e-15 threshold also gives zero.
        assert_eq!(normalize([1e-16, 0.0, 0.0]), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn vec_lerp() {
        let a = [0.0, 0.0, 0.0];
        let b = [2.0, 4.0, -6.0];
        assert_eq!(lerp(a, b, 0.0), a);
        assert_eq!(lerp(a, b, 1.0), b);
        assert!(vclose(lerp(a, b, 0.5), [1.0, 2.0, -3.0]));
    }

    #[test]
    fn mat_default_and_identity() {
        assert_eq!(Mat4::default(), Mat4::identity());
        assert!(close(Mat4::identity().determinant(), 1.0));
        let m = Mat4::translation([1.0, 2.0, 3.0]);
        assert!(mclose(&m.mul(&Mat4::identity()), &m));
        assert!(mclose(&Mat4::identity().mul(&m), &m));
    }

    #[test]
    fn mat_translation_and_scaling() {
        let t = Mat4::translation([1.0, 2.0, 3.0]);
        assert!(vclose(t.transform_point([1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]));
        // Vectors ignore translation.
        assert!(vclose(t.transform_vector([1.0, 1.0, 1.0]), [1.0, 1.0, 1.0]));
        let s = Mat4::scaling([2.0, 3.0, 4.0]);
        assert!(vclose(s.transform_point([1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]));
        assert!(close(s.determinant(), 24.0));
    }

    #[test]
    fn mat_from_axes_rotation() {
        // 90 degrees about z, origin (1, 2, 3).
        let m = Mat4::from_axes(
            [1.0, 2.0, 3.0],
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        // Local x axis maps to origin + x.
        assert!(vclose(m.transform_point([1.0, 0.0, 0.0]), [1.0, 3.0, 3.0]));
        assert!(vclose(m.transform_point([0.0, 0.0, 0.0]), [1.0, 2.0, 3.0]));
        assert!(close(m.determinant(), 1.0));
    }

    #[test]
    fn mat_mul_order() {
        // translate then scale (scale * translate) differs from (translate * scale).
        let t = Mat4::translation([1.0, 0.0, 0.0]);
        let s = Mat4::scaling([2.0, 2.0, 2.0]);
        let st = s.mul(&t);
        assert!(vclose(st.transform_point([0.0, 0.0, 0.0]), [2.0, 0.0, 0.0]));
        let ts = t.mul(&s);
        assert!(vclose(ts.transform_point([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]));
    }

    #[test]
    fn mat_determinant_general() {
        let m = Mat4([
            [2.0, 0.0, 0.0, 1.0],
            [0.0, 3.0, 0.0, 2.0],
            [0.0, 0.0, 4.0, 3.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        assert!(close(m.determinant(), 24.0));
        // Row swap flips the sign.
        let swapped = Mat4([m.0[1], m.0[0], m.0[2], m.0[3]]);
        assert!(close(swapped.determinant(), -24.0));
    }

    #[test]
    fn mat_inverse_round_trip() {
        let m = Mat4([
            [1.0, 2.0, 0.0, 3.0],
            [0.0, 1.0, 4.0, -1.0],
            [5.0, 0.0, 1.0, 2.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let inv = m.inverse().expect("invertible");
        assert!(mclose(&m.mul(&inv), &Mat4::identity()));
        assert!(mclose(&inv.mul(&m), &Mat4::identity()));
        let t = Mat4::translation([4.0, -2.0, 7.0]);
        assert!(mclose(
            &t.inverse().unwrap(),
            &Mat4::translation([-4.0, 2.0, -7.0])
        ));
    }

    #[test]
    fn mat_inverse_singular_is_none() {
        assert!(Mat4::scaling([0.0, 1.0, 1.0]).inverse().is_none());
        assert!(Mat4([[0.0; 4]; 4]).inverse().is_none());
    }

    #[test]
    fn aabb_empty() {
        let e = Aabb::empty();
        assert!(e.is_empty());
        assert_eq!(e.size(), [0.0; 3]);
        assert!(!e.contains_point([0.0; 3]));
        assert_eq!(Aabb::from_points(&[]), Aabb::empty());
    }

    #[test]
    fn aabb_from_points_and_expand() {
        let b = Aabb::from_points(&[[1.0, -2.0, 3.0], [-1.0, 5.0, 0.0]]);
        assert_eq!(b.min, [-1.0, -2.0, 0.0]);
        assert_eq!(b.max, [1.0, 5.0, 3.0]);
        assert!(!b.is_empty());
        let mut e = Aabb::empty();
        e.expand([2.0, 2.0, 2.0]);
        assert_eq!(e.min, [2.0; 3]);
        assert_eq!(e.max, [2.0; 3]);
        assert!(!e.is_empty());
    }

    #[test]
    fn aabb_union_and_intersection() {
        let a = unit_box();
        let b = Aabb {
            min: [0.5, 0.5, 0.5],
            max: [2.0, 2.0, 2.0],
        };
        let u = a.union(&b);
        assert_eq!(u.min, [0.0; 3]);
        assert_eq!(u.max, [2.0; 3]);
        assert_eq!(a.union(&Aabb::empty()), a);
        let i = a.intersection(&b);
        assert_eq!(i.min, [0.5; 3]);
        assert_eq!(i.max, [1.0; 3]);
        let far = Aabb {
            min: [5.0; 3],
            max: [6.0; 3],
        };
        assert!(a.intersection(&far).is_empty());
    }

    #[test]
    fn aabb_intersects_overlap_touch_separate_empty() {
        let a = unit_box();
        let overlap = Aabb {
            min: [0.5; 3],
            max: [1.5; 3],
        };
        let touching = Aabb {
            min: [1.0, 0.0, 0.0],
            max: [2.0, 1.0, 1.0],
        };
        let separate = Aabb {
            min: [1.1, 0.0, 0.0],
            max: [2.0, 1.0, 1.0],
        };
        assert!(a.intersects(&overlap));
        assert!(a.intersects(&touching));
        assert!(!a.intersects(&separate));
        assert!(!a.intersects(&Aabb::empty()));
        assert!(!Aabb::empty().intersects(&a));
    }

    #[test]
    fn aabb_inflate_center_size() {
        let a = unit_box().inflate(0.5);
        assert_eq!(a.min, [-0.5; 3]);
        assert_eq!(a.max, [1.5; 3]);
        assert_eq!(unit_box().center(), [0.5; 3]);
        assert_eq!(unit_box().size(), [1.0; 3]);
        assert_eq!(Aabb::empty().inflate(3.0), Aabb::empty());
    }

    #[test]
    fn aabb_contains_point_closed() {
        let a = unit_box();
        assert!(a.contains_point([0.5; 3]));
        assert!(a.contains_point([1.0, 0.0, 1.0]));
        assert!(!a.contains_point([1.0001, 0.5, 0.5]));
    }

    #[test]
    fn aabb_distance_cases() {
        let a = unit_box();
        let overlapping = Aabb {
            min: [0.5; 3],
            max: [2.0; 3],
        };
        let touching = Aabb {
            min: [1.0, 0.0, 0.0],
            max: [2.0, 1.0, 1.0],
        };
        let separated_axis = Aabb {
            min: [4.0, 0.0, 0.0],
            max: [5.0, 1.0, 1.0],
        };
        let separated_diag = Aabb {
            min: [4.0, 5.0, 0.0],
            max: [5.0, 6.0, 1.0],
        };
        assert_eq!(a.distance(&overlapping), 0.0);
        assert_eq!(a.distance(&touching), 0.0);
        assert!(close(a.distance(&separated_axis), 3.0));
        // Gaps of 3 and 4 along x and y give 5.
        assert!(close(a.distance(&separated_diag), 5.0));
        assert!(a.distance(&Aabb::empty()).is_infinite());
        assert!(Aabb::empty().distance(&a).is_infinite());
    }

    #[test]
    fn mesh_new_empty_and_aabb() {
        let m = Mesh::new();
        assert!(m.is_empty());
        assert!(m.aabb().is_empty());
        let b = Mesh::box_mesh(&unit_box());
        assert!(!b.is_empty());
        assert_eq!(b.aabb(), unit_box());
    }

    #[test]
    fn mesh_box_counts() {
        let b = Mesh::box_mesh(&unit_box());
        assert_eq!(b.positions.len(), 8);
        assert_eq!(b.triangles.len(), 12);
    }

    #[test]
    fn mesh_box_volume_and_orientation() {
        let bx = Aabb {
            min: [1.0, -2.0, 0.5],
            max: [3.0, 1.0, 2.5],
        };
        let m = Mesh::box_mesh(&bx);
        let expected = 2.0 * 3.0 * 2.0;
        assert!(close(m.signed_volume(), expected));
        assert!(m.signed_volume() > 0.0);
        assert!(close(m.volume(), expected));
        assert!(close(
            m.surface_area(),
            2.0 * (2.0 * 3.0 + 3.0 * 2.0 + 2.0 * 2.0)
        ));
        // Every triangle's normal points away from the box centre.
        let c = bx.center();
        for i in 0..m.triangles.len() {
            let [a, b, cc] = m.triangle(i);
            let n = cross(sub(b, a), sub(cc, a));
            let centroid = scale(add(add(a, b), cc), 1.0 / 3.0);
            assert!(dot(n, sub(centroid, c)) > 0.0, "triangle {i} is inward");
        }
    }

    #[test]
    fn mesh_transform_translation() {
        let mut m = Mesh::box_mesh(&unit_box());
        let before = m.clone();
        m.transform(&Mat4::translation([10.0, 0.0, 0.0]));
        assert_eq!(m.triangles, before.triangles);
        assert!(vclose(m.positions[0], [10.0, 0.0, 0.0]));
        assert!(close(m.signed_volume(), 1.0));
    }

    #[test]
    fn mesh_transform_mirror_reverses_winding() {
        let m0 = Mesh::box_mesh(&unit_box());
        let mirror = Mat4::scaling([-1.0, 1.0, 1.0]);
        assert!(mirror.determinant() < 0.0);
        let m = m0.transformed(&mirror);
        // Winding of each triangle is reversed (swap of indices 1 and 2).
        for (t0, t1) in m0.triangles.iter().zip(m.triangles.iter()) {
            assert_eq!(*t1, [t0[0], t0[2], t0[1]]);
        }
        // Outward orientation kept: volume still positive and equal to the box volume.
        assert!(m.signed_volume() > 0.0);
        assert!(close(m.signed_volume(), 1.0));
        // transformed leaves the original untouched.
        assert_eq!(m0, Mesh::box_mesh(&unit_box()));
    }

    #[test]
    fn mesh_transform_positive_det_keeps_winding() {
        let m0 = Mesh::box_mesh(&unit_box());
        let m = m0.transformed(&Mat4::scaling([2.0, 2.0, 2.0]));
        assert_eq!(m.triangles, m0.triangles);
        assert!(close(m.volume(), 8.0));
    }

    #[test]
    fn mesh_append_rebases_indices() {
        let mut a = Mesh::box_mesh(&unit_box());
        let b = Mesh::box_mesh(&Aabb {
            min: [5.0; 3],
            max: [6.0; 3],
        });
        a.append(&b);
        assert_eq!(a.positions.len(), 16);
        assert_eq!(a.triangles.len(), 24);
        assert_eq!(a.triangles[12], [8, 10, 9]);
        assert!(close(a.signed_volume(), 2.0));
    }

    #[test]
    fn mesh_triangle_access() {
        let m = Mesh {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        assert_eq!(m.triangle(0), [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        assert!(close(m.surface_area(), 0.5));
        assert!(close(m.signed_volume(), 0.0));
    }
}
