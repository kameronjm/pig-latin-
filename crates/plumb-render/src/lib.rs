#![forbid(unsafe_code)]
//! plumb-render: software rasterizer producing RGB images and PNG.
//!
//! Orthographic views of triangle meshes with flat two-sided shading, a
//! z-buffer, optional crease-edge lines and a dim-others blend. Output is
//! deterministic: rows are rasterized in parallel bands, but every pixel sees
//! the same sequence of operations regardless of the thread count.

mod camera;
mod color;
mod raster;

pub use color::color_for_type;
pub use plumb_math::{Aabb, Mesh, Vec3};

use raster::{Canvas, Ctx};

/// Camera view direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Top,
    Front,
    Right,
    Iso,
}

/// A mesh to draw with its colour.
#[derive(Debug, Clone, Copy)]
pub struct RenderItem<'a> {
    pub mesh: &'a Mesh,
    pub color: [u8; 3],
    /// Drawn in HIGHLIGHT colour when true (or in `color`, see `RenderOptions::own_highlight`).
    pub highlight: bool,
}

/// Render settings.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    pub view: View,
    pub width: u32,
    pub height: u32,
    /// Region to frame; defaults to the union of item AABBs.
    pub focus: Option<Aabb>,
    /// Margin as a fraction of the region size.
    pub margin: f64,
    pub background: [u8; 3],
    /// Draw crease edges.
    pub edges: bool,
    /// Blend non-highlighted items toward the background, and show highlighted items through them.
    pub dim_others: bool,
    /// (v0.5.0) Draw a highlighted item in its own colour instead of HIGHLIGHT.
    pub own_highlight: bool,
}

impl Default for RenderOptions {
    /// view Iso, 800 x 600, focus None, margin 0.1, white background, edges on, dim_others and
    /// own_highlight off.
    fn default() -> RenderOptions {
        RenderOptions {
            view: View::Iso,
            width: 800,
            height: 600,
            focus: None,
            margin: 0.1,
            background: [255, 255, 255],
            edges: true,
            dim_others: false,
            own_highlight: false,
        }
    }
}

/// RGB image, row-major, top row first.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// 3 bytes per pixel.
    pub pixels: Vec<u8>,
}

/// Number of bytes of an RGB buffer of the given size, or `None` on overflow.
fn rgb_len(width: u32, height: u32) -> Option<usize> {
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(3)
}

/// Vector of `n` copies of `v`, or `None` if the allocation fails.
fn try_filled<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
    let mut out = Vec::new();
    out.try_reserve_exact(n).ok()?;
    out.resize(n, v);
    Some(out)
}

impl Image {
    /// Image filled with `background`.
    ///
    /// If the size overflows or the allocation fails, `pixels` is left empty.
    pub fn new(width: u32, height: u32, background: [u8; 3]) -> Image {
        let pixels = match rgb_len(width, height) {
            Some(len) => {
                let mut v = Vec::new();
                if v.try_reserve_exact(len).is_ok() {
                    for _ in 0..len / 3 {
                        v.extend_from_slice(&background);
                    }
                    v
                } else {
                    Vec::new()
                }
            }
            None => Vec::new(),
        };
        Image {
            width,
            height,
            pixels,
        }
    }

    /// Byte offset of pixel (x, y), or `None` if it is outside the image or
    /// outside the pixel buffer.
    fn offset(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y as usize)
            .checked_mul(self.width as usize)?
            .checked_add(x as usize)?
            .checked_mul(3)?;
        if idx.checked_add(3)? <= self.pixels.len() {
            Some(idx)
        } else {
            None
        }
    }

    /// Pixel at (x, y). Returns `[0, 0, 0]` when (x, y) is outside the image.
    pub fn get(&self, x: u32, y: u32) -> [u8; 3] {
        match self.offset(x, y) {
            Some(i) => [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]],
            None => [0, 0, 0],
        }
    }

    /// Sets pixel (x, y). Does nothing when (x, y) is outside the image.
    pub fn put(&mut self, x: u32, y: u32, c: [u8; 3]) {
        if let Some(i) = self.offset(x, y) {
            self.pixels[i..i + 3].copy_from_slice(&c);
        }
    }

    /// 8-bit RGB PNG bytes.
    ///
    /// The pixel data is taken as `width * height * 3` bytes: missing bytes
    /// are written as zero and extra bytes are ignored. Returns an empty
    /// vector if the image cannot be encoded (for example zero width or height).
    pub fn to_png(&self) -> Vec<u8> {
        let Some(len) = rgb_len(self.width, self.height) else {
            return Vec::new();
        };
        if self.width == 0 || self.height == 0 {
            return Vec::new();
        }
        let mut data = match try_filled(len, 0u8) {
            Some(d) => d,
            None => return Vec::new(),
        };
        let n = len.min(self.pixels.len());
        data[..n].copy_from_slice(&self.pixels[..n]);

        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = match encoder.write_header() {
                Ok(w) => w,
                Err(_) => return Vec::new(),
            };
            if writer.write_image_data(&data).is_err() {
                return Vec::new();
            }
        }
        out
    }
}

/// Colour used for highlighted items.
pub const HIGHLIGHT: [u8; 3] = [230, 40, 40];
/// (v0.5.0) Colour of the second element in a picture of a clash.
pub const HIGHLIGHT_B: [u8; 3] = [40, 110, 230];
/// Light direction (normalised before use).
pub const LIGHT: Vec3 = [0.4, -0.5, 0.75];

/// Region to frame: `focus` if given, else the union of the points of all
/// non-empty item meshes. `None` if the region is empty or not finite.
fn region_of<'a, 'b: 'a>(
    items: impl Iterator<Item = &'a RenderItem<'b>>,
    focus: Option<Aabb>,
) -> Option<Aabb> {
    let region = match focus {
        Some(f) => f,
        None => {
            let mut b = Aabb::empty();
            for item in items {
                if item.mesh.is_empty() {
                    continue;
                }
                for p in &item.mesh.positions {
                    if p.iter().all(|v| v.is_finite()) {
                        b.expand(*p);
                    }
                }
            }
            b
        }
    };
    let finite = region
        .min
        .iter()
        .chain(region.max.iter())
        .all(|v| v.is_finite());
    if region.is_empty() || !finite {
        None
    } else {
        Some(region)
    }
}

/// Renders items with flat shading and a z-buffer.
///
/// Returns a background-only image when there is nothing to frame, when the
/// requested size is zero, or when the camera cannot be fitted.
pub fn render(items: &[RenderItem], opts: &RenderOptions) -> Image {
    render_with_boxes(items, &[], opts)
}

/// As [`render`], with further items that are see-through (v0.5.0): a box that stands for an
/// element whose shape is not known must not hide the shapes that are.
///
/// `boxes` count for the region to frame, and `dim_others` does not dim them.
pub fn render_with_boxes(
    items: &[RenderItem],
    boxes: &[RenderItem],
    opts: &RenderOptions,
) -> Image {
    let mut img = Image::new(opts.width, opts.height, opts.background);
    let expected = rgb_len(opts.width, opts.height);
    if opts.width == 0 || opts.height == 0 || expected != Some(img.pixels.len()) {
        return img;
    }
    let Some(region) = region_of(items.iter().chain(boxes), opts.focus) else {
        return img;
    };
    let Some(cam) = camera::Camera::fit(&region, opts.view, opts.width, opts.height, opts.margin)
    else {
        return img;
    };
    let Some(mut zbuf) = try_filled(opts.width as usize * opts.height as usize, f64::INFINITY)
    else {
        return img;
    };

    let ctx = Ctx {
        cam: &cam,
        light: plumb_math::normalize(LIGHT),
        background: opts.background,
        dim_others: opts.dim_others,
        own_highlight: opts.own_highlight,
        bias: 1e-6 * cam.scale(),
        farthest: false,
    };
    let mut canvas = Canvas {
        width: opts.width as usize,
        height: opts.height as usize,
        pixels: &mut img.pixels,
        zbuf: &mut zbuf,
    };

    raster::draw_items(&mut canvas, &ctx, items, opts.edges);
    if opts.dim_others {
        show_hidden_highlights(&mut canvas, &ctx, items, opts.edges);
    }
    let ctx = Ctx {
        dim_others: false,
        ..ctx
    };
    draw_see_through(&mut canvas, &ctx, boxes, opts.edges);
    img
}

/// Share of what is hidden in the colour of a pixel where a highlighted item shows through.
const HIDDEN_SHARE: f64 = 0.6;
/// Share of a see-through box in the colour of a pixel.
const BOX_SHARE: f64 = 0.3;

/// A picture of some of the items, as large as the canvas.
struct Layer {
    pixels: Vec<u8>,
    zbuf: Vec<f64>,
}

impl Layer {
    /// Draws `items` alone. `None` if there is no memory for it.
    fn draw(canvas: &Canvas, ctx: &Ctx, items: &[RenderItem], edges: bool) -> Option<Layer> {
        let size = canvas.zbuf.len();
        let mut layer = Layer {
            pixels: try_filled(size * 3, 0)?,
            zbuf: try_filled(size, f64::INFINITY)?,
        };
        let mut alone = Canvas {
            width: canvas.width,
            height: canvas.height,
            pixels: &mut layer.pixels,
            zbuf: &mut layer.zbuf,
        };
        raster::draw_items(&mut alone, ctx, items, edges);
        Some(layer)
    }

    fn pixel(&self, i: usize) -> [u8; 3] {
        [
            self.pixels[3 * i],
            self.pixels[3 * i + 1],
            self.pixels[3 * i + 2],
        ]
    }
}

/// `share` of `a` and the rest of `b`, per channel.
fn mix(share: f64, a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|k| {
        (share * f64::from(a[k]) + (1.0 - share) * f64::from(b[k])).round() as u8
    })
}

/// Shows the highlighted items through the others (v0.5.0). `canvas` holds every item, drawn.
/// Where the nearest highlighted surface is behind another item, the pixel is mixed with the one
/// that the highlighted items alone give. Changes nothing if there is no memory for that image.
fn show_hidden_highlights(canvas: &mut Canvas, ctx: &Ctx, items: &[RenderItem], edges: bool) {
    let highlighted: Vec<RenderItem> = items.iter().filter(|i| i.highlight).copied().collect();
    let Some(first) = highlighted.first() else {
        return;
    };
    // The two elements of a clash, by their colours. They also show through each other.
    let (a, b): (Vec<RenderItem>, Vec<RenderItem>) = highlighted
        .iter()
        .partition(|item| !ctx.own_highlight || item.color == first.color);
    if b.is_empty() && a.len() == items.len() {
        return;
    }
    let Some(mut alone) = Layer::draw(canvas, ctx, &highlighted, edges) else {
        return;
    };
    let inside = if b.is_empty() {
        None
    } else {
        mix_pair(canvas, ctx, &mut alone, &a, &b, edges)
    };
    for (i, &near) in canvas.zbuf.iter().enumerate() {
        let depth = alone.zbuf[i];
        let pixel = &mut canvas.pixels[3 * i..3 * i + 3];
        if depth.is_finite() && near + ctx.bias < depth {
            let behind = [pixel[0], pixel[1], pixel[2]];
            pixel.copy_from_slice(&mix(HIDDEN_SHARE, alone.pixel(i), behind));
        } else if inside.as_ref().is_some_and(|inside| inside[i]) {
            pixel.copy_from_slice(&alone.pixel(i));
        }
    }
}

/// Shows two groups of items through each other (v0.5.0). `both` holds the picture of the two
/// together. Where the nearest surface of one lies inside the other, between the nearest and the
/// farthest surface of that, the pixel becomes a mix of the two. Returns the pixels it changed.
/// `None`, and nothing is changed, if there is no memory for it.
fn mix_pair(
    canvas: &Canvas,
    ctx: &Ctx,
    both: &mut Layer,
    a: &[RenderItem],
    b: &[RenderItem],
    edges: bool,
) -> Option<Vec<bool>> {
    let back = Ctx {
        farthest: true,
        ..*ctx
    };
    let pair = [
        (
            Layer::draw(canvas, ctx, a, edges)?,
            Layer::draw(canvas, &back, a, false)?.zbuf,
        ),
        (
            Layer::draw(canvas, ctx, b, edges)?,
            Layer::draw(canvas, &back, b, false)?.zbuf,
        ),
    ];
    let mut changed = try_filled(canvas.zbuf.len(), false)?;
    for (i, changed) in changed.iter_mut().enumerate() {
        for ((outer, far), (inner, _)) in [(&pair[0], &pair[1]), (&pair[1], &pair[0])] {
            let depth = inner.zbuf[i];
            if outer.zbuf[i] + ctx.bias < depth && depth + ctx.bias < -far[i] {
                let mixed = mix(HIDDEN_SHARE, inner.pixel(i), outer.pixel(i));
                both.pixels[3 * i..3 * i + 3].copy_from_slice(&mixed);
                *changed = true;
            }
        }
    }
    Some(changed)
}

/// Draws see-through items over the picture (v0.5.0): in each pixel the nearest of them, where it
/// is not behind what is drawn already. Changes nothing if there is no memory for that.
fn draw_see_through(canvas: &mut Canvas, ctx: &Ctx, boxes: &[RenderItem], edges: bool) {
    if boxes.is_empty() {
        return;
    }
    let Some(layer) = Layer::draw(canvas, ctx, boxes, edges) else {
        return;
    };
    for (i, &near) in canvas.zbuf.iter().enumerate() {
        let depth = layer.zbuf[i];
        if depth.is_finite() && depth <= near + ctx.bias {
            let pixel = &mut canvas.pixels[3 * i..3 * i + 3];
            let behind = [pixel[0], pixel[1], pixel[2]];
            pixel.copy_from_slice(&mix(BOX_SHARE, layer.pixel(i), behind));
        }
    }
}
