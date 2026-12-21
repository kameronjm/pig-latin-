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
fn region_of(items: &[RenderItem], focus: Option<Aabb>) -> Option<Aabb> {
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
    let mut img = Image::new(opts.width, opts.height, opts.background);
    let expected = rgb_len(opts.width, opts.height);
    if opts.width == 0 || opts.height == 0 || expected != Some(img.pixels.len()) {
        return img;
    }
    let Some(region) = region_of(items, opts.focus) else {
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
    img
}

/// Share of the highlighted item's colour in a pixel where another item hides it.
const HIDDEN_SHARE: f64 = 0.6;

/// Shows the highlighted items through the others (v0.5.0). `canvas` holds every item, drawn.
/// Where the nearest highlighted surface is behind another item, the pixel is mixed with the one
/// that the highlighted items alone give. Changes nothing if there is no memory for that image.
fn show_hidden_highlights(canvas: &mut Canvas, ctx: &Ctx, items: &[RenderItem], edges: bool) {
    let highlighted: Vec<RenderItem> = items.iter().filter(|i| i.highlight).copied().collect();
    if highlighted.is_empty() || highlighted.len() == items.len() {
        return;
    }
    let size = canvas.zbuf.len();
    let (Some(mut pixels), Some(mut zbuf)) =
        (try_filled(size * 3, 0u8), try_filled(size, f64::INFINITY))
    else {
        return;
    };
    let mut alone = Canvas {
        width: canvas.width,
        height: canvas.height,
        pixels: &mut pixels,
        zbuf: &mut zbuf,
    };
    raster::draw_items(&mut alone, ctx, &highlighted, edges);
    let front = canvas.pixels.chunks_exact_mut(3).zip(canvas.zbuf.iter());
    let behind = pixels.chunks_exact(3).zip(zbuf.iter());
    for ((pixel, &near), (red, &depth)) in front.zip(behind) {
        if depth.is_finite() && near + ctx.bias < depth {
            for (channel, &r) in pixel.iter_mut().zip(red) {
                let mixed =
                    HIDDEN_SHARE * f64::from(r) + (1.0 - HIDDEN_SHARE) * f64::from(*channel);
                *channel = mixed.round() as u8;
            }
        }
    }
}
