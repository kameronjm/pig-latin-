//! Triangle and crease-edge rasterization into a z-buffered RGB canvas.

use crate::camera::Camera;
use crate::{RenderItem, HIGHLIGHT};
use plumb_math::{cross, dot, length, scale, sub, Vec3};

/// cos(30 degrees): crease threshold on unit normals.
const COS_CREASE: f64 = 0.866_025_403_784_438_6;

/// Shared per-render settings.
pub(crate) struct Ctx<'a> {
    pub cam: &'a Camera,
    /// Normalised light direction.
    pub light: Vec3,
    pub background: [u8; 3],
    pub dim_others: bool,
    /// Depth tolerance for edge lines.
    pub bias: f64,
}

/// Mutable render target: RGB pixels (top row first) and depth per pixel.
pub(crate) struct Canvas<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a mut [u8],
    pub zbuf: &'a mut [f64],
}

/// A projected, non-degenerate triangle ready for rasterization.
struct Tri {
    /// Screen-space vertices.
    s: [[f64; 2]; 3],
    /// Depth `dot(p, d)` of each vertex.
    z: [f64; 3],
    /// Unit world-space normal.
    n: Vec3,
    /// Final fill colour after shading and dimming.
    fill: [u8; 3],
}

/// A crease edge in screen space, with its colour.
pub(crate) struct ScreenEdge {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub za: f64,
    pub zb: f64,
    pub color: [u8; 3],
}

/// Rounds to the nearest `u8`, clamped to 0..=255.
fn chan(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Flat two-sided shading: `round(c * (0.35 + 0.65 * |dot(n, L)|))` per channel.
fn shade(c: [u8; 3], n: Vec3, light: Vec3) -> [u8; 3] {
    let f = 0.35 + 0.65 * dot(n, light).abs();
    [
        chan(c[0] as f64 * f),
        chan(c[1] as f64 * f),
        chan(c[2] as f64 * f),
    ]
}

/// Blend toward the background: `round(0.3 * shaded + 0.7 * background)`.
fn dim(shaded: [u8; 3], background: [u8; 3]) -> [u8; 3] {
    [
        chan(0.3 * shaded[0] as f64 + 0.7 * background[0] as f64),
        chan(0.3 * shaded[1] as f64 + 0.7 * background[1] as f64),
        chan(0.3 * shaded[2] as f64 + 0.7 * background[2] as f64),
    ]
}

/// Crease line colour: `round(0.5 * fill)` per channel.
fn half(c: [u8; 3]) -> [u8; 3] {
    [
        chan(0.5 * c[0] as f64),
        chan(0.5 * c[1] as f64),
        chan(0.5 * c[2] as f64),
    ]
}

/// Inclusive pixel index range `[a, b]` that may contain pixel centres in
/// `[lo, hi]`, clipped to `0..n`. The range is conservative (one pixel wider
/// on each side); the exact test is done per pixel. `None` if empty.
fn pixel_range(lo: f64, hi: f64, n: usize) -> Option<(usize, usize)> {
    if n == 0 || !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let max = (n - 1) as f64;
    let a = (lo - 1.0).floor().max(0.0);
    let b = (hi + 1.0).ceil().min(max);
    if a <= b {
        Some((a as usize, b as usize))
    } else {
        None
    }
}

/// Twice the signed area of the parallelogram `(b - a) x (c - a)`.
fn edge_fn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn set_px(pixels: &mut [u8], idx: usize, c: [u8; 3]) {
    let i = idx * 3;
    pixels[i..i + 3].copy_from_slice(&c);
}

/// Rasterizes one projected triangle: pixel centres inside or on an edge are
/// covered, and the nearest (smallest depth) surface wins.
fn raster_tri(canvas: &mut Canvas, tri: &Tri) {
    let [s0, s1, s2] = tri.s;
    let area2 = edge_fn(s0, s1, s2);
    if !area2.is_finite() || area2 == 0.0 {
        return;
    }
    let minx = s0[0].min(s1[0]).min(s2[0]);
    let maxx = s0[0].max(s1[0]).max(s2[0]);
    let miny = s0[1].min(s1[1]).min(s2[1]);
    let maxy = s0[1].max(s1[1]).max(s2[1]);
    let Some((x0, x1)) = pixel_range(minx, maxx, canvas.width) else {
        return;
    };
    let Some((y0, y1)) = pixel_range(miny, maxy, canvas.height) else {
        return;
    };
    for py in y0..=y1 {
        for px in x0..=x1 {
            let p = [px as f64 + 0.5, py as f64 + 0.5];
            let b0 = edge_fn(s1, s2, p) / area2;
            let b1 = edge_fn(s2, s0, p) / area2;
            let b2 = edge_fn(s0, s1, p) / area2;
            if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                continue;
            }
            let depth = b0 * tri.z[0] + b1 * tri.z[1] + b2 * tri.z[2];
            let idx = py * canvas.width + px;
            if depth < canvas.zbuf[idx] {
                canvas.zbuf[idx] = depth;
                set_px(canvas.pixels, idx, tri.fill);
            }
        }
    }
}

/// Builds the projected triangle for mesh triangle `t`, or `None` if it is
/// malformed (bad index, non-finite vertex) or degenerate in world space.
fn make_tri(
    positions: &[Vec3],
    verts: &[Option<([f64; 2], f64)>],
    t: &[u32; 3],
    ctx: &Ctx,
    base: [u8; 3],
    apply_dim: bool,
) -> Option<Tri> {
    let mut s = [[0.0; 2]; 3];
    let mut z = [0.0; 3];
    let mut p = [[0.0; 3]; 3];
    for k in 0..3 {
        let i = t[k] as usize;
        let (xy, depth) = verts.get(i).copied().flatten()?;
        s[k] = xy;
        z[k] = depth;
        p[k] = *positions.get(i)?;
    }
    let n3 = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let len = length(n3);
    if !len.is_finite() || len <= 0.0 {
        return None;
    }
    let n = scale(n3, 1.0 / len);
    let mut fill = shade(base, n, ctx.light);
    if apply_dim {
        fill = dim(fill, ctx.background);
    }
    Some(Tri { s, z, n, fill })
}

/// Rasterizes the faces of one item and appends its crease edges to `edges`.
///
/// Faces are drawn into the canvas immediately; the edges are returned so the
/// caller can draw them after every face is in the z-buffer.
pub(crate) fn draw_faces(
    canvas: &mut Canvas,
    ctx: &Ctx,
    item: &RenderItem,
    want_edges: bool,
    edges: &mut Vec<ScreenEdge>,
) {
    let mesh = item.mesh;
    if mesh.is_empty() {
        return;
    }
    let base = if item.highlight {
        HIGHLIGHT
    } else {
        item.color
    };
    let apply_dim = ctx.dim_others && !item.highlight;

    let verts: Vec<Option<([f64; 2], f64)>> = mesh
        .positions
        .iter()
        .map(|&p| {
            if p.iter().all(|v| v.is_finite()) {
                Some(ctx.cam.project(p))
            } else {
                None
            }
        })
        .collect();

    let tris: Vec<Option<Tri>> = mesh
        .triangles
        .iter()
        .map(|t| make_tri(&mesh.positions, &verts, t, ctx, base, apply_dim))
        .collect();

    for tri in tris.iter().flatten() {
        raster_tri(canvas, tri);
    }

    if !want_edges {
        return;
    }

    // Undirected edges of valid triangles, keyed by sorted vertex pair.
    let mut keys: Vec<((u32, u32), usize)> = Vec::new();
    for (ti, t) in mesh.triangles.iter().enumerate() {
        if tris[ti].is_none() {
            continue;
        }
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            keys.push(((a.min(b), a.max(b)), ti));
        }
    }
    keys.sort_unstable();

    let mut i = 0;
    while i < keys.len() {
        let key = keys[i].0;
        let mut j = i;
        while j < keys.len() && keys[j].0 == key {
            j += 1;
        }
        let group = &keys[i..j];
        let owner = &tris[group[0].1];
        let crease = match group {
            [(_, ta), (_, tb)] => {
                let na = tris[*ta].as_ref().map(|t| t.n);
                let nb = tris[*tb].as_ref().map(|t| t.n);
                match (na, nb) {
                    (Some(na), Some(nb)) => dot(na, nb) < COS_CREASE,
                    _ => true,
                }
            }
            _ => true,
        };
        if crease {
            let va = verts.get(key.0 as usize).copied().flatten();
            let vb = verts.get(key.1 as usize).copied().flatten();
            if let (Some(owner), Some((a, za)), Some((b, zb))) = (owner.as_ref(), va, vb) {
                edges.push(ScreenEdge {
                    a,
                    b,
                    za,
                    zb,
                    color: half(owner.fill),
                });
            }
        }
        i = j;
    }
}

/// Draws one crease edge as a line about one pixel wide. A pixel is drawn
/// when its centre is within half a pixel of the segment and the edge point
/// there is not behind the z-buffer (with a small bias). The z-buffer is not
/// changed.
pub(crate) fn draw_edge(canvas: &mut Canvas, ctx: &Ctx, e: &ScreenEdge) {
    let [ax, ay] = e.a;
    let [bx, by] = e.b;
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let minx = ax.min(bx);
    let maxx = ax.max(bx);
    let miny = ay.min(by);
    let maxy = ay.max(by);
    let Some((x0, x1)) = pixel_range(minx, maxx, canvas.width) else {
        return;
    };
    let Some((y0, y1)) = pixel_range(miny, maxy, canvas.height) else {
        return;
    };
    for py in y0..=y1 {
        for px in x0..=x1 {
            let cx = px as f64 + 0.5;
            let cy = py as f64 + 0.5;
            let t = if len2 > 0.0 {
                (((cx - ax) * dx + (cy - ay) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let qx = ax + t * dx - cx;
            let qy = ay + t * dy - cy;
            if qx * qx + qy * qy > 0.25 {
                continue;
            }
            let z = e.za + t * (e.zb - e.za);
            let idx = py * canvas.width + px;
            if z - ctx.bias <= canvas.zbuf[idx] {
                set_px(canvas.pixels, idx, e.color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_math::normalize;

    #[test]
    fn chan_rounds_half_away_and_clamps() {
        assert_eq!(chan(127.5), 128);
        assert_eq!(chan(127.4), 127);
        assert_eq!(chan(-3.0), 0);
        assert_eq!(chan(300.0), 255);
    }

    #[test]
    fn shade_formula() {
        // n parallel to L gives full brightness, perpendicular gives 0.35.
        let l = normalize([0.4, -0.5, 0.75]);
        assert_eq!(shade([200, 100, 50], l, l), [200, 100, 50]);
        let perp = normalize(cross(l, [0.0, 0.0, 1.0]));
        // f = 0.35 exactly, so 200 * 0.35 = 70, 100 * 0.35 = 35, 50 * 0.35 = 17.5 -> 18.
        assert_eq!(shade([200, 100, 50], perp, l), [70, 35, 18]);
        // Two-sided: the negated normal shades the same.
        assert_eq!(shade([200, 100, 50], scale(l, -1.0), l), [200, 100, 50]);
    }

    #[test]
    fn dim_formula() {
        assert_eq!(
            dim([200, 100, 0], [255, 255, 255]),
            [
                chan(0.3 * 200.0 + 0.7 * 255.0),
                chan(0.3 * 100.0 + 0.7 * 255.0),
                chan(0.3 * 0.0 + 0.7 * 255.0),
            ]
        );
        // 0.3 * 200 + 0.7 * 255 = 238.5 -> 239; 0.3*100 + 0.7*255 = 208.5 -> 209; 178.5 -> 179.
        assert_eq!(dim([200, 100, 0], [255, 255, 255]), [239, 209, 179]);
    }

    #[test]
    fn half_formula() {
        assert_eq!(half([255, 128, 1]), [128, 64, 1]);
        assert_eq!(half([0, 0, 0]), [0, 0, 0]);
    }

    #[test]
    fn pixel_range_clips_and_rejects() {
        assert_eq!(pixel_range(-10.0, -5.0, 10), None);
        assert_eq!(pixel_range(20.0, 30.0, 10), None);
        assert_eq!(pixel_range(2.2, 4.7, 10), Some((1, 6)));
        assert_eq!(pixel_range(0.0, 100.0, 10), Some((0, 9)));
        assert_eq!(pixel_range(0.0, 1.0, 0), None);
        assert_eq!(pixel_range(f64::NAN, 1.0, 10), None);
    }

    #[test]
    fn edge_fn_sign_matches_orientation() {
        let a = [0.0, 0.0];
        let b = [1.0, 0.0];
        let c = [0.0, 1.0];
        assert_eq!(edge_fn(a, b, c), 1.0);
        assert_eq!(edge_fn(a, c, b), -1.0);
    }
}
