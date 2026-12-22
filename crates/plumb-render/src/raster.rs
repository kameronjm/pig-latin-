//! Triangle and crease-edge rasterization into a z-buffered RGB canvas.
//!
//! The canvas is split into horizontal bands of rows. Each band is filled by
//! one thread, and every band sees the triangles and then the crease edges in
//! the same global order, so each pixel gets exactly the same sequence of
//! depth tests as a single-threaded pass would.

use crate::camera::Camera;
use crate::{RenderItem, HIGHLIGHT};
use plumb_math::{cross, dot, length, scale, sub, Vec3};
use rayon::prelude::*;

/// cos(30 degrees): crease threshold on unit normals.
const COS_CREASE: f64 = 0.866_025_403_784_438_6;

/// Edges whose x-slope is below this (per pixel) do not narrow the row span.
const SPAN_MIN_COEF: f64 = 1e-3;
/// Pixels kept on each side of a computed row span. The exact per-pixel test
/// still decides coverage; the padding only guards against rounding.
const SPAN_PAD: f64 = 2.0;
/// An edge narrows a row span only if the bound on the rounding error of its
/// root, in pixels, is at most this. Otherwise the edge is ignored (the span
/// stays wider), so a span is never narrower than the exact result.
const SPAN_MAX_ERR: f64 = 0.125;
/// Unit roundoff scale used by the error bounds below (`f64::EPSILON`).
const EPS: f64 = f64::EPSILON;
/// Crease edges whose clipped pixel range is narrower than this many columns
/// are not narrowed row by row. Their full range is already small.
const EDGE_ROWS_MIN_COLS: usize = 16;

/// Shared per-render settings.
pub(crate) struct Ctx<'a> {
    pub cam: &'a Camera,
    /// Normalised light direction.
    pub light: Vec3,
    pub background: [u8; 3],
    pub dim_others: bool,
    pub own_highlight: bool,
    /// Depth tolerance for edge lines.
    pub bias: f64,
    /// Turns the sign of every depth, so that the z-buffer keeps the farthest surface.
    pub farthest: bool,
}

/// Mutable render target: RGB pixels (top row first) and depth per pixel.
pub(crate) struct Canvas<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a mut [u8],
    pub zbuf: &'a mut [f64],
}

/// A horizontal band of canvas rows, `row0 .. row0 + rows`, borrowed from the
/// canvas buffers. Pixel and depth indices inside the band are local.
struct Band<'a> {
    width: usize,
    height: usize,
    row0: usize,
    rows: usize,
    pixels: &'a mut [u8],
    zbuf: &'a mut [f64],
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
    /// Twice the signed screen-space area.
    area2: f64,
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

/// One edge of a triangle, prepared for `row_span`.
struct SpanEdge {
    a: [f64; 2],
    b: [f64; 2],
    /// `-(b.y - a.y) * sgn`: the coefficient of x in the edge test.
    ca: f64,
    /// Bound on the error of the edge's root in x, in pixels.
    err: f64,
    /// False when the edge does not narrow spans (its span stays wider).
    usable: bool,
}

/// Prepares the three edges of a triangle, in the order of `raster_tri`'s
/// per-pixel tests (`b0`: s1-s2, `b1`: s2-s0, `b2`: s0-s1).
///
/// Error bound. Let `W`, `H` be the triangle's bounding-box width and height,
/// `S` the largest absolute vertex coordinate, and `d = |b.y - a.y|`. Pixel
/// centres used for a triangle lie within 2 pixels of its bounding box, so
/// `|cx - a.x| <= W + 2` and `|cy - a.y| <= H + 2` for every tested pixel.
///
/// The per-pixel test and the span test are both evaluated in floating point
/// from the same `dx = b.x - a.x` and `dy = b.y - a.y`. Each subtraction,
/// product and sum in them has relative error at most `EPS`, and every term has
/// magnitude at most `W * (H + 2)`, `d * (W + 2)` or `d * S`. So the edge
/// function is off by at most `c * EPS * (W*(H+2) + d*(W+2) + d*S)` for a
/// small constant `c`. The edge function is `ca * x + cb` with `|ca| = d`, so
/// the root's x coordinate is off by at most
///     err = c * EPS * ( (W+2)*(H+2)/d + (W+2) + S ),
/// with `c = 32` covering the handful of rounded operations, including the
/// quotient `-cb / ca`, whose magnitude is at most `S + W*(H+2)/d`.
///
/// An edge is usable only if `|ca| >= SPAN_MIN_COEF` and `err <= SPAN_MAX_ERR`,
/// so the narrowing it causes is always well below one pixel. Otherwise the
/// edge is skipped. This covers large coordinates: the bound grows with `S`,
/// and edges far from the canvas (`S` around 1e15 or more) are never narrowed.
fn span_edges(s: &[[f64; 2]; 3], sgn: f64, w: f64, h: f64, smax: f64) -> [SpanEdge; 3] {
    let wh = (w + 2.0) * (h + 2.0);
    let wp = w + 2.0;
    let mut out = [
        SpanEdge {
            a: s[1],
            b: s[2],
            ca: 0.0,
            err: f64::INFINITY,
            usable: false,
        },
        SpanEdge {
            a: s[2],
            b: s[0],
            ca: 0.0,
            err: f64::INFINITY,
            usable: false,
        },
        SpanEdge {
            a: s[0],
            b: s[1],
            ca: 0.0,
            err: f64::INFINITY,
            usable: false,
        },
    ];
    for se in out.iter_mut() {
        let dy = se.b[1] - se.a[1];
        se.ca = -dy * sgn;
        se.err = 32.0 * EPS * (wh / dy.abs() + wp + smax);
        se.usable = se.ca.abs() >= SPAN_MIN_COEF && se.err <= SPAN_MAX_ERR;
    }
    out
}

/// Inclusive x range `[a, b]` within `x0..=x1` that contains every pixel
/// whose centre on row `cy` passes the three edge tests, padded by `SPAN_PAD`
/// pixels. `sgn` is the sign of the triangle's `area2`. Edges that are not
/// usable (see `span_edges`) do not narrow the range.
///
/// Each usable edge test is `edge_fn(...) * sgn >= 0`, which is linear in the
/// pixel-centre x coordinate `x`: `ca * x + cb >= 0`. A pixel that passes the
/// exact test is on the accepting side of this line up to the error bound
/// `err`, so the root is widened by `err` before it narrows the range.
fn row_span(
    edges: &[SpanEdge; 3],
    sgn: f64,
    cy: f64,
    x0: usize,
    x1: usize,
) -> Option<(usize, usize)> {
    let mut lo = f64::NEG_INFINITY;
    let mut hi = f64::INFINITY;
    for se in edges {
        if !se.usable {
            continue;
        }
        let (a, b) = (se.a, se.b);
        let cb = ((b[0] - a[0]) * (cy - a[1]) + (b[1] - a[1]) * a[0]) * sgn;
        let root = -cb / se.ca;
        if se.ca > 0.0 {
            lo = lo.max(root - se.err);
        } else {
            hi = hi.min(root + se.err);
        }
    }
    let a = (lo - 0.5 - SPAN_PAD).floor().max(x0 as f64);
    let b = (hi - 0.5 + SPAN_PAD).ceil().min(x1 as f64);
    if a > b {
        None
    } else {
        Some((a as usize, b as usize))
    }
}

/// Inclusive row range of a triangle or edge, clipped to the canvas.
fn rows_of(lo: f64, hi: f64, height: usize) -> Option<(usize, usize)> {
    pixel_range(lo, hi, height)
}

/// Rasterizes one projected triangle into `band`: pixel centres inside or on
/// an edge are covered, and the nearest (smallest depth) surface wins.
fn raster_tri(band: &mut Band, tri: &Tri) {
    let [s0, s1, s2] = tri.s;
    let area2 = tri.area2;
    if !area2.is_finite() || area2 == 0.0 {
        return;
    }
    let minx = s0[0].min(s1[0]).min(s2[0]);
    let maxx = s0[0].max(s1[0]).max(s2[0]);
    let miny = s0[1].min(s1[1]).min(s2[1]);
    let maxy = s0[1].max(s1[1]).max(s2[1]);
    let Some((x0, x1)) = pixel_range(minx, maxx, band.width) else {
        return;
    };
    let Some((y0, y1)) = rows_of(miny, maxy, band.height) else {
        return;
    };
    let ya = y0.max(band.row0);
    let yb = y1.min(band.row0 + band.rows - 1);
    if ya > yb {
        return;
    }
    let sgn = area2.signum();
    let smax = tri.s.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
    let edges = span_edges(&tri.s, sgn, maxx - minx, maxy - miny, smax);
    for py in ya..=yb {
        let cy = py as f64 + 0.5;
        let Some((xa, xb)) = row_span(&edges, sgn, cy, x0, x1) else {
            continue;
        };
        let row = (py - band.row0) * band.width;
        for px in xa..=xb {
            let p = [px as f64 + 0.5, cy];
            let b0 = edge_fn(s1, s2, p) / area2;
            let b1 = edge_fn(s2, s0, p) / area2;
            let b2 = edge_fn(s0, s1, p) / area2;
            if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                continue;
            }
            let depth = b0 * tri.z[0] + b1 * tri.z[1] + b2 * tri.z[2];
            let idx = row + px;
            if depth < band.zbuf[idx] {
                band.zbuf[idx] = depth;
                let i = idx * 3;
                band.pixels[i..i + 3].copy_from_slice(&tri.fill);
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
    let area2 = edge_fn(s[0], s[1], s[2]);
    Some(Tri {
        s,
        z,
        n,
        fill,
        area2,
    })
}

/// Whether any triangle or crease edge of a mesh with these projected
/// vertices can write a pixel of a `w` x `h` canvas.
///
/// Every triangle and edge of the mesh has its vertices inside the box of
/// the projected vertices, and `pixel_range` and `rows_of` only accept a
/// span that meets the canvas (with a one-pixel margin) if its sub-span does
/// too. So if the box misses the canvas the item draws nothing and can be
/// skipped. Non-finite projected coordinates are not skipped, since the
/// edge code can still draw from one finite endpoint.
fn mesh_may_touch(verts: &[Option<([f64; 2], f64)>], w: usize, h: usize) -> bool {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for (xy, _) in verts.iter().flatten() {
        if !xy[0].is_finite() || !xy[1].is_finite() {
            return true;
        }
        for k in 0..2 {
            lo[k] = lo[k].min(xy[k]);
            hi[k] = hi[k].max(xy[k]);
        }
    }
    if lo[0] > hi[0] {
        // No projected vertex: no triangle or edge can be formed.
        return false;
    }
    pixel_range(lo[0], hi[0], w).is_some() && rows_of(lo[1], hi[1], h).is_some()
}

/// Projects one item and returns its rasterizable triangles, in mesh order,
/// and (when `want_edges`) its crease edges, in the order they are drawn.
/// Items that cannot touch the `w` x `h` canvas return nothing.
fn prepare_item(
    ctx: &Ctx,
    item: &RenderItem,
    want_tris: bool,
    want_edges: bool,
    w: usize,
    h: usize,
) -> (Vec<Tri>, Vec<ScreenEdge>) {
    let mesh = item.mesh;
    if mesh.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let base = if item.highlight && !ctx.own_highlight {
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
                let (at, depth) = ctx.cam.project(p);
                Some((at, if ctx.farthest { -depth } else { depth }))
            } else {
                None
            }
        })
        .collect();
    if !mesh_may_touch(&verts, w, h) {
        return (Vec::new(), Vec::new());
    }

    let tris_opt: Vec<Option<Tri>> = mesh
        .triangles
        .iter()
        .map(|t| make_tri(&mesh.positions, &verts, t, ctx, base, apply_dim))
        .collect();

    let mut edges = Vec::new();
    if want_edges {
        // Undirected edges of valid triangles, keyed by sorted vertex pair.
        let mut keys: Vec<((u32, u32), usize)> = Vec::new();
        for (ti, t) in mesh.triangles.iter().enumerate() {
            if tris_opt[ti].is_none() {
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
            let owner = &tris_opt[group[0].1];
            let crease = match group {
                [(_, ta), (_, tb)] => {
                    let na = tris_opt[*ta].as_ref().map(|t| t.n);
                    let nb = tris_opt[*tb].as_ref().map(|t| t.n);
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

    let tris: Vec<Tri> = if want_tris {
        tris_opt
            .into_iter()
            .flatten()
            .filter(|t| t.area2.is_finite() && t.area2 != 0.0)
            .collect()
    } else {
        Vec::new()
    };
    (tris, edges)
}

/// Mesh triangles per batch. A batch is projected in parallel and then drawn,
/// so at most one batch of projected data is alive at a time.
const BATCH_TRIS: usize = 1 << 16;

/// Splits `items` into contiguous batches of about `BATCH_TRIS` mesh triangles.
fn batches(items: &[RenderItem]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut count = 0usize;
    for (i, item) in items.iter().enumerate() {
        count += item.mesh.triangles.len();
        if count >= BATCH_TRIS {
            out.push(start..i + 1);
            start = i + 1;
            count = 0;
        }
    }
    if start < items.len() {
        out.push(start..items.len());
    }
    out
}

/// Projected items of one batch, with the band span of each element.
type Batch<T> = (Vec<T>, Vec<(u32, u32)>);

/// Inclusive range of band indices that a row range `lo..=hi` (in pixel rows,
/// from `rows_of`) touches, as `(first, last)`. An empty range is `(1, 0)`.
fn band_span(rows: Option<(usize, usize)>, rows_per: usize) -> (u32, u32) {
    match rows {
        Some((y0, y1)) => ((y0 / rows_per) as u32, (y1 / rows_per) as u32),
        None => (1, 0),
    }
}

/// Draws every item's faces, then every crease edge, into the canvas.
///
/// Items are handled in batches. Each batch is projected in parallel and its
/// faces are rasterized into the bands in item order; the batch is then
/// dropped. After all faces, the batches are projected again and their crease
/// edges are drawn in item order. Within a band the sequence is therefore all
/// faces (items in slice order, mesh order), then all crease edges, as in a
/// single-threaded pass. Only one batch of projected data is alive at a time.
pub(crate) fn draw_items(canvas: &mut Canvas, ctx: &Ctx, items: &[RenderItem], want_edges: bool) {
    let (w, h) = (canvas.width, canvas.height);
    if w == 0 || h == 0 {
        return;
    }
    let bands_wanted = rayon::current_num_threads().max(1) * 4;
    let rows_per = h.div_ceil(bands_wanted).max(1);
    let mut bands: Vec<Band> = canvas
        .pixels
        .chunks_mut(rows_per * w * 3)
        .zip(canvas.zbuf.chunks_mut(rows_per * w))
        .enumerate()
        .map(|(i, (pixels, zbuf))| Band {
            width: w,
            height: h,
            row0: i * rows_per,
            rows: zbuf.len() / w,
            pixels,
            zbuf,
        })
        .collect();

    let plan = batches(items);

    // Faces, batch by batch. Each band scans the batch and draws the faces
    // whose row range reaches it, in the batch's order.
    for range in &plan {
        let prepared: Vec<Batch<Tri>> = items[range.clone()]
            .par_iter()
            .map(|item| {
                let tris = prepare_item(ctx, item, true, false, w, h).0;
                let spans = tris
                    .iter()
                    .map(|t| {
                        let miny = t.s[0][1].min(t.s[1][1]).min(t.s[2][1]);
                        let maxy = t.s[0][1].max(t.s[1][1]).max(t.s[2][1]);
                        band_span(rows_of(miny, maxy, h), rows_per)
                    })
                    .collect();
                (tris, spans)
            })
            .collect();
        bands.par_iter_mut().enumerate().for_each(|(k, band)| {
            let k = k as u32;
            for (tris, spans) in &prepared {
                for (tri, &(b0, b1)) in tris.iter().zip(spans) {
                    if b0 <= k && k <= b1 {
                        raster_tri(band, tri);
                    }
                }
            }
        });
    }

    if !want_edges {
        return;
    }

    // Crease edges, batch by batch, after all faces.
    for range in &plan {
        let prepared: Vec<Batch<ScreenEdge>> = items[range.clone()]
            .par_iter()
            .map(|item| {
                let edges = prepare_item(ctx, item, false, true, w, h).1;
                let spans = edges
                    .iter()
                    .map(|e| {
                        let miny = e.a[1].min(e.b[1]);
                        let maxy = e.a[1].max(e.b[1]);
                        band_span(rows_of(miny, maxy, h), rows_per)
                    })
                    .collect();
                (edges, spans)
            })
            .collect();
        bands.par_iter_mut().enumerate().for_each(|(k, band)| {
            let k = k as u32;
            for (edges, spans) in &prepared {
                for (e, &(b0, b1)) in edges.iter().zip(spans) {
                    if b0 <= k && k <= b1 {
                        draw_edge(band, ctx.bias, e);
                    }
                }
            }
        });
    }
}

/// Draws one crease edge as a line about one pixel wide. A pixel is drawn
/// when its centre is within half a pixel of the segment and the edge point
/// there is not behind the z-buffer (with a small bias). The z-buffer is not
/// changed.
fn draw_edge(band: &mut Band, bias: f64, e: &ScreenEdge) {
    let [ax, ay] = e.a;
    let [bx, by] = e.b;
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let minx = ax.min(bx);
    let maxx = ax.max(bx);
    let miny = ay.min(by);
    let maxy = ay.max(by);
    let Some((x0, x1)) = pixel_range(minx, maxx, band.width) else {
        return;
    };
    let Some((y0, y1)) = rows_of(miny, maxy, band.height) else {
        return;
    };
    let ya = y0.max(band.row0);
    let yb = y1.min(band.row0 + band.rows - 1);
    if ya > yb {
        return;
    }
    // Row ranges only pay off for edges that span several columns; short
    // edges keep the full clipped width, which is always a valid superset.
    let line = if x1 - x0 >= EDGE_ROWS_MIN_COLS {
        EdgeLine::new(e.a, e.b)
    } else {
        None
    };
    for py in ya..=yb {
        let cy = py as f64 + 0.5;
        let (xa, xb) = match &line {
            Some(l) => match l.row(cy, x0, x1) {
                Some(r) => r,
                None => continue,
            },
            None => (x0, x1),
        };
        let row = (py - band.row0) * band.width;
        for px in xa..=xb {
            let cx = px as f64 + 0.5;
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
            let idx = row + px;
            if z - bias <= band.zbuf[idx] {
                let i = idx * 3;
                band.pixels[i..i + 3].copy_from_slice(&e.color);
            }
        }
    }
}

/// Per-row pixel ranges for a crease edge: a conservative superset of the
/// pixels that the exact test in `draw_edge` can accept.
///
/// Claim. If the exact test accepts pixel centre `C` (`qx*qx + qy*qy <= 0.25`
/// in floating point), then the distance from `C` to the infinite line through
/// `a` with direction `D = (dx, dy)` is at most `0.5 + 16 * EPS * (S + G)`,
/// where `S = 1 + max |coordinate|` over the edge's endpoints and
/// `G = |D| + 2`.
/// Proof sketch. The accepted point `P = a + t*D` (with `t` clamped to
/// [0, 1], as computed) lies on that line, so the distance to the line is at
/// most `|P - C|`. The computed `qx`, `qy` differ from the real `P - C` by at
/// most `4 * EPS * (S + G)` per component: `t*dx`, `ax + t*dx` and the
/// subtraction each round with relative error `EPS`, and every term is at
/// most `S + G`. The test `fl(qx*qx) + fl(qy*qy) <= 0.25` then gives
/// `|P - C| <= 0.5 + 8 * EPS * (S + G)`, which is within the claim. `D` is the
/// floating-point direction used on both sides, so rounding of `b - a` does
/// not move the line.
///
/// The line condition is `|cross| <= K * L` with
/// `cross = dx*(cy - ay) - dy*(cx - ax)`, `L = |D|` and
/// `K = 0.5 + 32 * EPS * (S + G)`. The extra `16 * EPS * (S + G)` covers the
/// `1 + 4 EPS` relative error of the computed `L`. Solving for `cx` on row
/// `cy` gives an interval of `cx - ax` with endpoints `(h -+ K*L) / dy`, where
/// `h = dx*(cy - ay)`.
///
/// Error of the bounds. `|cy - ay| <= |dy| + 2 <= G` and `|cx - ax| <= G` for
/// tested pixels, so `|h| <= G*G` and all numerators are at most `2*G*G`. Each
/// of the handful of rounded operations in `h`, `K*L`, the numerator, the
/// quotient and `ax + q` adds at most `EPS` relative error, so the endpoint
/// error is at most `16 * EPS * (G*G/|dy| + S)`, stored as `err`. Edges whose
/// `err` is above `SPAN_MAX_ERR`, or with `dy == 0`, are not narrowed. The
/// range is widened by `err` and by one pixel before the floor and ceil.
struct EdgeLine {
    ax: f64,
    ay: f64,
    dx: f64,
    dy: f64,
    /// `K * L`.
    kl: f64,
    /// Bound on the error of the x bounds, in pixels.
    err: f64,
}

impl EdgeLine {
    /// Line constants for the edge `a -> b`, or `None` if the row ranges
    /// must be left at the full bounding-box width.
    fn new(a: [f64; 2], b: [f64; 2]) -> Option<EdgeLine> {
        let [ax, ay] = a;
        let [bx, by] = b;
        let dx = bx - ax;
        let dy = by - ay;
        if !dx.is_finite() || !dy.is_finite() || dy == 0.0 {
            return None;
        }
        let len = (dx * dx + dy * dy).sqrt();
        let s = 1.0 + ax.abs().max(ay.abs()).max(bx.abs()).max(by.abs());
        let g = len + 2.0;
        let k = 0.5 + 32.0 * EPS * (s + g);
        let err = 16.0 * EPS * (g * g / dy.abs() + s);
        if err.is_nan() || err > SPAN_MAX_ERR {
            return None;
        }
        Some(EdgeLine {
            ax,
            ay,
            dx,
            dy,
            kl: k * len,
            err,
        })
    }

    /// Inclusive x range within `x0..=x1` containing every pixel on row `cy`
    /// that the exact test can accept. `None` if no pixel qualifies.
    fn row(&self, cy: f64, x0: usize, x1: usize) -> Option<(usize, usize)> {
        let h = self.dx * (cy - self.ay);
        let q1 = (h - self.kl) / self.dy;
        let q2 = (h + self.kl) / self.dy;
        let (qa, qb) = if q1 <= q2 { (q1, q2) } else { (q2, q1) };
        let lo = self.ax + qa - self.err;
        let hi = self.ax + qb + self.err;
        // Pixel px has centre px + 0.5; keep px with px + 0.5 in [lo, hi],
        // widened by one pixel.
        let a = (lo - 1.5).floor().max(x0 as f64);
        let b = (hi + 0.5).ceil().min(x1 as f64);
        if a > b {
            None
        } else {
            Some((a as usize, b as usize))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumb_math::normalize;

    /// Straightforward full-bounding-box rasterizer, the reference for the
    /// banded and span-restricted path.
    fn naive_raster(pixels: &mut [u8], zbuf: &mut [f64], w: usize, h: usize, tri: &Tri) {
        let [s0, s1, s2] = tri.s;
        let area2 = edge_fn(s0, s1, s2);
        if !area2.is_finite() || area2 == 0.0 {
            return;
        }
        let minx = s0[0].min(s1[0]).min(s2[0]);
        let maxx = s0[0].max(s1[0]).max(s2[0]);
        let miny = s0[1].min(s1[1]).min(s2[1]);
        let maxy = s0[1].max(s1[1]).max(s2[1]);
        let Some((x0, x1)) = pixel_range(minx, maxx, w) else {
            return;
        };
        let Some((y0, y1)) = pixel_range(miny, maxy, h) else {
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
                let idx = py * w + px;
                if depth < zbuf[idx] {
                    zbuf[idx] = depth;
                    pixels[idx * 3..idx * 3 + 3].copy_from_slice(&tri.fill);
                }
            }
        }
    }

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

    /// Banded, span-restricted rasterization must match the naive loop bit
    /// for bit on random triangles, including long thin ones, triangles that
    /// leave the canvas, and huge coordinates that take the unbounded path.
    #[test]
    fn banded_span_raster_matches_naive_loop() {
        let (w, h) = (97usize, 61usize);
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let unit = |v: u64| (v >> 11) as f64 / (1u64 << 53) as f64;
        for case in 0..300u32 {
            let ntris = 1 + (next() % 40) as usize;
            let mut tris: Vec<Tri> = Vec::new();
            for _ in 0..ntris {
                let k = if case % 7 == 0 { 1.0e6 } else { 1.0 };
                let mut s = [[0.0; 2]; 3];
                for v in s.iter_mut() {
                    v[0] = k * (-20.0 + unit(next()) * (w as f64 + 40.0));
                    v[1] = k * (-20.0 + unit(next()) * (h as f64 + 40.0));
                }
                let area2 = edge_fn(s[0], s[1], s[2]);
                if area2 == 0.0 {
                    continue;
                }
                tris.push(Tri {
                    s,
                    z: [unit(next()), unit(next()), unit(next())],
                    n: [0.0, 0.0, 1.0],
                    fill: [
                        (next() % 256) as u8,
                        (next() % 256) as u8,
                        (next() % 256) as u8,
                    ],
                    area2,
                });
            }

            let mut pix_ref = vec![255u8; w * h * 3];
            let mut z_ref = vec![f64::INFINITY; w * h];
            for t in &tris {
                naive_raster(&mut pix_ref, &mut z_ref, w, h, t);
            }

            for rows_per in [1usize, 7, 16, h] {
                let mut pix = vec![255u8; w * h * 3];
                let mut z = vec![f64::INFINITY; w * h];
                {
                    let mut bands: Vec<(Band, Vec<&Tri>)> = pix
                        .chunks_mut(rows_per * w * 3)
                        .zip(z.chunks_mut(rows_per * w))
                        .enumerate()
                        .map(|(i, (pixels, zbuf))| {
                            let band = Band {
                                width: w,
                                height: h,
                                row0: i * rows_per,
                                rows: zbuf.len() / w,
                                pixels,
                                zbuf,
                            };
                            (band, Vec::new())
                        })
                        .collect();
                    for t in &tris {
                        for (band, _) in bands.iter_mut() {
                            raster_tri(band, t);
                        }
                    }
                }
                assert!(
                    pix == pix_ref,
                    "case {case} rows_per {rows_per}: pixels differ"
                );
                let same_z = z
                    .iter()
                    .zip(z_ref.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same_z, "case {case} rows_per {rows_per}: depth differs");
            }
        }
    }

    /// The item skip: a mesh whose projected vertex box misses the canvas
    /// (with the one-pixel margin) is skipped, anything else is kept.
    #[test]
    fn mesh_skip_predicate() {
        let v = |x: f64, y: f64| Some(([x, y], 0.0));
        assert!(!mesh_may_touch(&[], 5, 5));
        assert!(!mesh_may_touch(&[v(10.0, 10.0), v(12.0, 11.0)], 5, 5));
        assert!(!mesh_may_touch(&[v(-9.0, -9.0), v(-5.0, 2.0)], 5, 5));
        assert!(mesh_may_touch(&[v(-9.0, -9.0), v(2.0, 2.0)], 5, 5));
        assert!(mesh_may_touch(&[v(-9.0, -9.0), v(-1.5, 2.0)], 5, 5));
        assert!(mesh_may_touch(&[v(f64::NAN, 1.0), None], 5, 5));
        assert!(mesh_may_touch(
            &[v(1e300, f64::INFINITY), v(0.0, 0.0)],
            5,
            5
        ));
    }

    /// Single-threaded canvas for the oracles.
    struct OracleCanvas {
        width: usize,
        height: usize,
        pixels: Vec<u8>,
        zbuf: Vec<f64>,
    }

    impl OracleCanvas {
        fn new(width: usize, height: usize) -> OracleCanvas {
            OracleCanvas {
                width,
                height,
                pixels: vec![255u8; width * height * 3],
                zbuf: vec![f64::INFINITY; width * height],
            }
        }
    }

    /// Reference `raster_tri` from commit bf90f98: full clipped bounding box.
    fn oracle_raster_tri(canvas: &mut OracleCanvas, tri: &Tri) {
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
                    canvas.pixels[idx * 3..idx * 3 + 3].copy_from_slice(&tri.fill);
                }
            }
        }
    }

    /// Reference `draw_edge` from commit bf90f98, with the bias passed in.
    fn oracle_draw_edge(canvas: &mut OracleCanvas, bias: f64, e: &ScreenEdge) {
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
                if z - bias <= canvas.zbuf[idx] {
                    canvas.pixels[idx * 3..idx * 3 + 3].copy_from_slice(&e.color);
                }
            }
        }
    }

    /// Oracle image: all triangles, then all crease edges.
    fn oracle_run(
        w: usize,
        h: usize,
        tris: &[Tri],
        edges: &[ScreenEdge],
        bias: f64,
    ) -> (Vec<u8>, Vec<f64>) {
        let mut c = OracleCanvas::new(w, h);
        for t in tris {
            oracle_raster_tri(&mut c, t);
        }
        for e in edges {
            oracle_draw_edge(&mut c, bias, e);
        }
        (c.pixels, c.zbuf)
    }

    /// Our image with bands of `rows_per` rows: each band sees all triangles,
    /// then all crease edges, as in `draw_items`.
    fn ours_run(
        w: usize,
        h: usize,
        rows_per: usize,
        tris: &[Tri],
        edges: &[ScreenEdge],
        bias: f64,
    ) -> (Vec<u8>, Vec<f64>) {
        let mut pix = vec![255u8; w * h * 3];
        let mut z = vec![f64::INFINITY; w * h];
        {
            let mut bands: Vec<Band> = pix
                .chunks_mut(rows_per * w * 3)
                .zip(z.chunks_mut(rows_per * w))
                .enumerate()
                .map(|(i, (pixels, zbuf))| Band {
                    width: w,
                    height: h,
                    row0: i * rows_per,
                    rows: zbuf.len() / w,
                    pixels,
                    zbuf,
                })
                .collect();
            for band in bands.iter_mut() {
                for t in tris {
                    raster_tri(band, t);
                }
            }
            for band in bands.iter_mut() {
                for e in edges {
                    draw_edge(band, bias, e);
                }
            }
        }
        (pix, z)
    }

    fn assert_same_image(ours: &(Vec<u8>, Vec<f64>), oracle: &(Vec<u8>, Vec<f64>), what: &str) {
        assert!(ours.0 == oracle.0, "{what}: pixels differ");
        let same_z = ours
            .1
            .iter()
            .zip(oracle.1.iter())
            .all(|(a, b)| a.to_bits() == b.to_bits());
        assert!(same_z, "{what}: depth bits differ");
    }

    /// Checks our output against the oracle for band heights 1, 5 and the
    /// whole image.
    fn check_all_bands(
        w: usize,
        h: usize,
        tris: &[Tri],
        edges: &[ScreenEdge],
        bias: f64,
        what: &str,
    ) {
        let oracle = oracle_run(w, h, tris, edges, bias);
        for rows_per in [1usize, 5, h] {
            let ours = ours_run(w, h, rows_per, tris, edges, bias);
            assert_same_image(&ours, &oracle, &format!("{what} rows_per {rows_per}"));
        }
    }

    /// Deterministic xorshift generator for the randomized comparisons.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + self.unit() * (hi - lo)
        }
        fn index(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn chance(&mut self, one_in: usize) -> bool {
            self.index(one_in) == 0
        }
    }

    /// A coordinate on an axis of canvas length `len`, drawn from the kinds
    /// of values that stress the span and bounds arithmetic.
    fn gen_coord(rng: &mut Rng, len: f64) -> f64 {
        if rng.chance(300) {
            return [f64::NAN, f64::INFINITY, f64::NEG_INFINITY][rng.index(3)];
        }
        let grid = |v: f64| (v * 2.0).round() / 2.0;
        match rng.index(10) {
            0..=2 => rng.range(-2.0, len + 2.0),
            3 => grid(rng.range(-2.0, len + 2.0)),
            4 => {
                // Half-integer grid point, then a few ulps away.
                let mut v = grid(rng.range(-1.0, len + 1.0));
                for _ in 0..rng.index(4) {
                    v = if rng.chance(2) {
                        v.next_up()
                    } else {
                        v.next_down()
                    };
                }
                v
            }
            5 => {
                // Pixel boundary or centre, one ulp either side.
                let k = rng.index(len as usize + 2) as f64;
                let base = if rng.chance(2) { k } else { k + 0.5 };
                if rng.chance(2) {
                    base.next_up()
                } else {
                    base.next_down()
                }
            }
            6 | 7 => {
                // Far outside the canvas, up to 1e15 in magnitude.
                let k = [6, 9, 12, 15][rng.index(4)];
                let sign = if rng.chance(2) { 1.0 } else { -1.0 };
                sign * 10f64.powi(k) * rng.range(0.5, 1.0)
            }
            8 => {
                // Far, with a fraction that rounding may keep or lose.
                let k = [6, 9, 12][rng.index(3)];
                let sign = if rng.chance(2) { 1.0 } else { -1.0 };
                sign * (10f64.powi(k) + grid(rng.range(-3.0, 3.0)))
            }
            _ => rng.range(-0.5, len + 0.5),
        }
    }

    /// Random edge: general, nearly horizontal, nearly vertical, or zero length.
    fn gen_edge(rng: &mut Rng, w: f64, h: f64) -> ScreenEdge {
        let a = [gen_coord(rng, w), gen_coord(rng, h)];
        let b = match rng.index(6) {
            0 => a,
            1 => {
                // Nearly horizontal.
                let tiny = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][rng.index(5)];
                let sign = if rng.chance(2) { 1.0 } else { -1.0 };
                let dxp = gen_coord(rng, w);
                [
                    dxp,
                    a[1] + sign * tiny * rng.range(0.5, 1.0) * (1.0 + a[1].abs()),
                ]
            }
            2 => {
                // Nearly vertical.
                let tiny = [0.0, 1e-12, 1e-9, 1e-6, 1e-3][rng.index(5)];
                let sign = if rng.chance(2) { 1.0 } else { -1.0 };
                let dyp = gen_coord(rng, h);
                [
                    a[0] + sign * tiny * rng.range(0.5, 1.0) * (1.0 + a[0].abs()),
                    dyp,
                ]
            }
            _ => [gen_coord(rng, w), gen_coord(rng, h)],
        };
        let z = |rng: &mut Rng| {
            if rng.chance(3) {
                [0.0, 0.25, 0.5, 1.0][rng.index(4)]
            } else {
                rng.unit()
            }
        };
        ScreenEdge {
            a,
            b,
            za: z(rng),
            zb: z(rng),
            color: [
                (rng.next() % 256) as u8,
                (rng.next() % 256) as u8,
                (rng.next() % 256) as u8,
            ],
        }
    }

    /// Random triangle, possibly tiny or degenerate.
    fn gen_tri(rng: &mut Rng, w: f64, h: f64) -> Tri {
        let mut s = [[0.0; 2]; 3];
        if rng.chance(5) {
            // Tiny: a base point with a sub-pixel cluster around it.
            let base = [gen_coord(rng, w), gen_coord(rng, h)];
            for v in s.iter_mut() {
                let jx = rng.range(-1e-3, 1e-3) * (1.0 + base[0].abs());
                let jy = rng.range(-1e-3, 1e-3) * (1.0 + base[1].abs());
                *v = [base[0] + jx, base[1] + jy];
            }
        } else {
            for v in s.iter_mut() {
                *v = [gen_coord(rng, w), gen_coord(rng, h)];
            }
        }
        let area2 = edge_fn(s[0], s[1], s[2]);
        let z = |rng: &mut Rng| {
            if rng.chance(3) {
                [0.0, 0.5, 1.0][rng.index(3)]
            } else {
                rng.unit()
            }
        };
        Tri {
            s,
            z: [z(rng), z(rng), z(rng)],
            n: [0.0, 0.0, 1.0],
            fill: [
                (rng.next() % 256) as u8,
                (rng.next() % 256) as u8,
                (rng.next() % 256) as u8,
            ],
            area2,
        }
    }

    /// The example from the review: the computed closest point of this edge
    /// to pixel centre (10.5, 20.5) rounds to exactly y = 20, so the reference
    /// draws pixel (10, 20). A span that clips rows with no margin loses it.
    #[test]
    fn rounding_trap_pixel_10_20_is_drawn() {
        let e = ScreenEdge {
            a: [10.5, -0.8300000000000001],
            b: [10.5, 19.999999999999996],
            za: 0.0,
            zb: 0.0,
            color: [1, 2, 3],
        };
        let oracle = oracle_run(32, 32, &[], std::slice::from_ref(&e), 0.0);
        let idx = (20 * 32 + 10) * 3;
        assert_eq!(
            &oracle.0[idx..idx + 3],
            &[1, 2, 3],
            "oracle must draw (10, 20)"
        );
        for rows_per in [1usize, 5, 32] {
            let ours = ours_run(32, 32, rows_per, &[], std::slice::from_ref(&e), 0.0);
            assert_same_image(&ours, &oracle, &format!("trap rows_per {rows_per}"));
            assert_eq!(&ours.0[idx..idx + 3], &[1, 2, 3]);
        }
    }

    /// Random scenes: triangles and crease edges with coordinates from every
    /// class in `gen_coord`, compared pixel for pixel and depth bit for bit.
    #[test]
    fn random_scenes_match_reference() {
        let mut rng = Rng(0xD1B5_4A32_D192_ED03);
        for case in 0..3000u32 {
            let w = 1 + rng.index(40);
            let h = 1 + rng.index(40);
            let ntris = rng.index(7);
            let nedges = rng.index(7);
            let tris: Vec<Tri> = (0..ntris)
                .map(|_| gen_tri(&mut rng, w as f64, h as f64))
                .collect();
            let edges: Vec<ScreenEdge> = (0..nedges)
                .map(|_| gen_edge(&mut rng, w as f64, h as f64))
                .collect();
            let bias = [0.0, 1e-6, 0.25][rng.index(3)];
            check_all_bands(w, h, &tris, &edges, bias, &format!("random case {case}"));
        }
    }

    /// Crease edges alone, with endpoints on and one ulp off the boundaries
    /// of a 32 x 32 canvas, and nearly horizontal or vertical edges.
    #[test]
    fn boundary_edges_match_reference() {
        let bases: [f64; 15] = [
            -0.5, 0.0, 0.5, 1.0, 1.5, 9.5, 10.0, 10.5, 11.0, 19.5, 20.0, 20.5, 31.5, 32.0, 32.5,
        ];
        let mut vals = Vec::new();
        for b in bases {
            vals.push(b);
            vals.push(b.next_up());
            vals.push(b.next_down());
        }
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        for case in 0..6000u32 {
            let pick = |rng: &mut Rng| vals[rng.index(vals.len())];
            let a = [pick(&mut rng), pick(&mut rng)];
            let b = match rng.index(3) {
                0 => [pick(&mut rng), pick(&mut rng)],
                1 => [pick(&mut rng), a[1] + rng.range(-1e-9, 1e-9)],
                _ => [a[0] + rng.range(-1e-9, 1e-9), pick(&mut rng)],
            };
            let e = ScreenEdge {
                a,
                b,
                za: rng.unit(),
                zb: rng.unit(),
                color: [7, 8, 9],
            };
            check_all_bands(
                32,
                32,
                &[],
                std::slice::from_ref(&e),
                0.0,
                &format!("edge {case}"),
            );
        }
    }

    /// Non-finite coordinates and zero-length edges are skipped by both.
    #[test]
    fn non_finite_and_zero_length_match_reference() {
        let specials = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 3.5, 0.0];
        for &x in &specials {
            for &y in &specials {
                let e = ScreenEdge {
                    a: [x, y],
                    b: [x, y],
                    za: 0.5,
                    zb: 0.5,
                    color: [5, 6, 7],
                };
                let e2 = ScreenEdge {
                    a: [x, 2.5],
                    b: [4.5, y],
                    za: 0.1,
                    zb: 0.9,
                    color: [5, 6, 7],
                };
                let t = Tri {
                    s: [[x, y], [4.0, 1.0], [1.0, 6.0]],
                    z: [0.2, 0.5, 0.9],
                    n: [0.0, 0.0, 1.0],
                    fill: [9, 9, 9],
                    area2: edge_fn([x, y], [4.0, 1.0], [1.0, 6.0]),
                };
                check_all_bands(8, 8, std::slice::from_ref(&t), &[e, e2], 0.0, "non-finite");
            }
        }
    }

    /// Triangles that span the canvas with vertices far outside it, slivers
    /// and near-horizontal or near-vertical edges, at coordinate scales where
    /// the row spans are narrowed and where they must fall back to full rows.
    #[test]
    fn far_triangles_match_reference() {
        let far = [1e3, 1e6, 1e9, 1e12, 1e14, 1e15];
        let mut rng = Rng(0x5851_F42D_4C95_7F2D);
        for case in 0..1500u32 {
            let w = 1 + rng.index(40);
            let h = 1 + rng.index(40);
            let k = far[rng.index(far.len())];
            let mut s = [[0.0; 2]; 3];
            for v in s.iter_mut() {
                *v = if rng.chance(2) {
                    [
                        rng.range(-1.0, w as f64 + 1.0),
                        rng.range(-1.0, h as f64 + 1.0),
                    ]
                } else {
                    [k * rng.range(-1.0, 1.0), k * rng.range(-1.0, 1.0)]
                };
            }
            if rng.chance(4) {
                // Sliver: a nearly horizontal or vertical third vertex.
                let t = 10f64.powi(-(1 + rng.index(12) as i32));
                s[2] = if rng.chance(2) {
                    [s[0][0] + k * rng.range(-1.0, 1.0), s[0][1] + t * k]
                } else {
                    [s[0][0] + t * k, s[0][1] + k * rng.range(-1.0, 1.0)]
                };
            }
            let area2 = edge_fn(s[0], s[1], s[2]);
            let t = Tri {
                s,
                z: [rng.unit(), rng.unit(), rng.unit()],
                n: [0.0, 0.0, 1.0],
                fill: [
                    (rng.next() % 256) as u8,
                    (rng.next() % 256) as u8,
                    (rng.next() % 256) as u8,
                ],
                area2,
            };
            let e = ScreenEdge {
                a: [s[0][0], s[0][1]],
                b: [s[1][0], s[1][1]],
                za: rng.unit(),
                zb: rng.unit(),
                color: [3, 4, 5],
            };
            check_all_bands(
                w,
                h,
                std::slice::from_ref(&t),
                &[e],
                0.0,
                &format!("far tri {case}"),
            );
        }
    }

    /// Long crease edges across a large zoomed-out image and across a canvas
    /// far from the origin, where the span bounds must hold.
    #[test]
    fn long_and_far_edges_match_reference() {
        let far = [1e6, 1e9, 1e12, 1e15];
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for case in 0..400u32 {
            let k = far[rng.index(far.len())];
            let w = 1 + rng.index(48);
            let h = 1 + rng.index(48);
            let a = [k * rng.range(-1.0, 1.0), k * rng.range(-1.0, 1.0)];
            let b = [
                a[0] + k * rng.range(-1.0, 1.0),
                a[1] + k * rng.range(-1e-6, 1e-6),
            ];
            let e = ScreenEdge {
                a,
                b,
                za: rng.unit(),
                zb: rng.unit(),
                color: [1, 1, 1],
            };
            let e2 = ScreenEdge {
                a: [rng.range(-0.5, w as f64), rng.range(-0.5, h as f64)],
                b: [b[0] * 1e-3, b[1] * 1e-3],
                za: 0.5,
                zb: 0.5,
                color: [2, 2, 2],
            };
            check_all_bands(w, h, &[], &[e, e2], 0.0, &format!("far edge {case}"));
        }
    }
}
