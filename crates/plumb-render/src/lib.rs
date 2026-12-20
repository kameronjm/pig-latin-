#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-render: software rasterizer producing RGB images and PNG. Stub.

pub use plumb_math::{Aabb, Mesh, Vec3};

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
    /// Drawn in HIGHLIGHT colour when true.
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
    /// Blend non-highlighted items toward the background.
    pub dim_others: bool,
}

impl Default for RenderOptions {
    /// view Iso, 800 x 600, focus None, margin 0.1, white background, edges on, dim_others off.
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

impl Image {
    /// Image filled with `background`.
    pub fn new(width: u32, height: u32, background: [u8; 3]) -> Image {
        todo!()
    }

    /// Pixel at (x, y).
    pub fn get(&self, x: u32, y: u32) -> [u8; 3] {
        todo!()
    }

    /// Sets pixel (x, y).
    pub fn put(&mut self, x: u32, y: u32, c: [u8; 3]) {
        todo!()
    }

    /// 8-bit RGB PNG bytes.
    pub fn to_png(&self) -> Vec<u8> {
        todo!()
    }
}

/// Colour used for highlighted items.
pub const HIGHLIGHT: [u8; 3] = [230, 40, 40];
/// Light direction (normalised before use).
pub const LIGHT: Vec3 = [0.4, -0.5, 0.75];

/// Renders items with flat shading and a z-buffer.
pub fn render(items: &[RenderItem], opts: &RenderOptions) -> Image {
    todo!()
}

/// Display colour for a canonical IFC type name.
pub fn color_for_type(ifc_type: &str) -> [u8; 3] {
    todo!()
}
