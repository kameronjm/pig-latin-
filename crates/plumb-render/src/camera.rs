//! Orthographic camera: view basis, region fitting and world-to-screen mapping.

use crate::View;
use plumb_math::{dot, normalize, Aabb, Vec3};

/// Fitted orthographic camera.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Camera {
    /// View direction (unit), pointing into the scene.
    d: Vec3,
    /// Screen right (unit).
    r: Vec3,
    /// Screen up (unit).
    u: Vec3,
    /// Centre of the framed rectangle in (right, up) coordinates.
    cu: f64,
    cv: f64,
    /// Uniform scale, pixels per world unit.
    k: f64,
    half_w: f64,
    half_h: f64,
    /// `max(w, h, 1e-9)` of the framed region, used for tolerances.
    s: f64,
}

/// View direction `d`, screen right `r` and screen up `u` for a view.
pub(crate) fn basis(view: View) -> (Vec3, Vec3, Vec3) {
    match view {
        View::Top => ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        View::Front => ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        View::Right => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        View::Iso => (
            normalize([-1.0, 1.0, -1.0]),
            normalize([1.0, 1.0, 0.0]),
            normalize([-1.0, 1.0, 2.0]),
        ),
    }
}

impl Camera {
    /// Fits `region` into a `width` x `height` image with `margin` (a fraction
    /// of the region size) on every side. `None` if the uniform scale is not a
    /// finite positive number (for example a point-sized region with no margin,
    /// or a negative margin that collapses the frame).
    pub(crate) fn fit(
        region: &Aabb,
        view: View,
        width: u32,
        height: u32,
        margin: f64,
    ) -> Option<Camera> {
        let (d, r, u) = basis(view);
        let mut min_u = f64::INFINITY;
        let mut max_u = f64::NEG_INFINITY;
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for corner in 0..8usize {
            let pick = |axis: usize| {
                if corner & (1 << axis) == 0 {
                    region.min[axis]
                } else {
                    region.max[axis]
                }
            };
            let p = [pick(0), pick(1), pick(2)];
            let pu = dot(p, r);
            let pv = dot(p, u);
            min_u = min_u.min(pu);
            max_u = max_u.max(pu);
            min_v = min_v.min(pv);
            max_v = max_v.max(pv);
        }
        let w = max_u - min_u;
        let h = max_v - min_v;
        let s = w.max(h).max(1e-9);
        let pad = margin * s;
        let fit_w = w + 2.0 * pad;
        let fit_h = h + 2.0 * pad;
        let k = (width as f64 / fit_w).min(height as f64 / fit_h);
        if !k.is_finite() || k <= 0.0 {
            return None;
        }
        Some(Camera {
            d,
            r,
            u,
            cu: (min_u + max_u) * 0.5,
            cv: (min_v + max_v) * 0.5,
            k,
            half_w: width as f64 * 0.5,
            half_h: height as f64 * 0.5,
            s,
        })
    }

    /// Screen-space position `(x, y)` and depth `dot(p, d)` of a world point.
    pub(crate) fn project(&self, p: Vec3) -> ([f64; 2], f64) {
        let pu = dot(p, self.r);
        let pv = dot(p, self.u);
        let x = (pu - self.cu) * self.k + self.half_w;
        let y = self.half_h - (pv - self.cv) * self.k;
        ([x, y], dot(p, self.d))
    }

    /// The `max(w, h, 1e-9)` scale of the framed region.
    pub(crate) fn scale(&self) -> f64 {
        self.s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_math::{cross, length};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn iso_basis_matches_table() {
        let (d, r, u) = basis(View::Iso);
        let s3 = 3f64.sqrt();
        let s2 = 2f64.sqrt();
        let s6 = 6f64.sqrt();
        assert!(close(d[0], -1.0 / s3) && close(d[1], 1.0 / s3) && close(d[2], -1.0 / s3));
        assert!(close(r[0], 1.0 / s2) && close(r[1], 1.0 / s2) && close(r[2], 0.0));
        assert!(close(u[0], -1.0 / s6) && close(u[1], 1.0 / s6) && close(u[2], 2.0 / s6));
        // u is the normalised cross(r, d), as the contract states.
        let c = plumb_math::normalize(cross(r, d));
        for i in 0..3 {
            assert!(close(c[i], u[i]));
        }
    }

    #[test]
    fn axis_views_are_orthonormal_and_right_handed() {
        for view in [View::Top, View::Front, View::Right] {
            let (d, r, u) = basis(view);
            assert!(close(length(d), 1.0) && close(length(r), 1.0) && close(length(u), 1.0));
            assert!(close(dot(d, r), 0.0) && close(dot(d, u), 0.0) && close(dot(r, u), 0.0));
            // Screen right x screen up points toward the viewer, i.e. -d.
            let n = cross(r, u);
            assert!(close(n[0], -d[0]) && close(n[1], -d[1]) && close(n[2], -d[2]));
        }
    }

    #[test]
    fn fit_centres_and_scales_top_view() {
        // Unit cube, Top, 12 x 12, margin 0.1: k = 10, centre 6 px.
        let region = Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        };
        let cam = Camera::fit(&region, View::Top, 12, 12, 0.1).expect("fits");
        assert!(close(cam.k, 10.0));
        let (c, depth) = cam.project([0.5, 0.5, 0.5]);
        assert!(close(c[0], 6.0) && close(c[1], 6.0));
        assert!(close(depth, -0.5));
        // Corner (1, 0, 0): x = 11, y = 11 (down is -y screen).
        let (c, _) = cam.project([1.0, 0.0, 0.0]);
        assert!(close(c[0], 11.0) && close(c[1], 11.0));
    }

    #[test]
    fn fit_rejects_non_finite_scale() {
        let point = Aabb {
            min: [1.0; 3],
            max: [1.0; 3],
        };
        assert!(Camera::fit(&point, View::Top, 8, 8, 0.0).is_none());
        let region = Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        };
        // Margin so negative that the frame collapses.
        assert!(Camera::fit(&region, View::Top, 8, 8, -0.5).is_none());
        assert!(Camera::fit(&region, View::Top, 8, 8, f64::NAN).is_none());
    }

    #[test]
    fn depth_is_dot_with_view_direction() {
        let region = Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        };
        let cam = Camera::fit(&region, View::Top, 8, 8, 0.0).unwrap();
        // Higher z is nearer in Top (smaller depth).
        let (_, low) = cam.project([0.0, 0.0, 0.0]);
        let (_, high) = cam.project([0.0, 0.0, 1.0]);
        assert!(high < low);
    }
}
