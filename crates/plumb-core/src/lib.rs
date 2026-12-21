#![forbid(unsafe_code)]
//! plumb-core: Session tying the plumb crates together. Specified in v0.3.1 of the architecture doc.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-core: the Session (v0.2)" with the MCP tools of
//! "MCP tools". `Session` holds one open model; `PlumbTools` exposes four MCP tools over it.

mod session;
mod tools;

pub use plumb_clash::ClashKind;
pub use plumb_edit::{Changeset, EditOp, PropertyValue};
pub use plumb_ifc::{
    ElementInfo, IfcIndex, PropValue, PropertyFilter, PropertySet, Query, StoreyInfo,
};
pub use plumb_math::{Aabb, Mesh};
pub use plumb_render::{Image, View};
pub use plumb_rvt::RevitSource;
pub use session::Session;
pub use tools::PlumbTools;

use plumb_step::EntityId;

/// Errors returned by the core session.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// A STEP parse, insert or I/O error from plumb-step.
    #[error(transparent)]
    Step(#[from] plumb_step::StepError),
    /// An edit error from plumb-edit.
    #[error(transparent)]
    Edit(#[from] plumb_edit::EditError),
    /// A file I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// An invalid argument, such as an unknown view or an unresolved reference.
    #[error("{0}")]
    Invalid(String),
    /// A Revit file that plumb-rvt could not import (v0.4).
    #[error(transparent)]
    Revit(#[from] plumb_rvt::RvtError),
}

/// Symbolic links that `check_write_target` follows before it refuses a chain (v0.4.1).
const MAX_WRITE_LINKS: usize = 8;

/// Refuses a write target that is, or leads to, a Revit file (v0.4.1). Writes nothing and creates
/// nothing. Refused: a last component (of the path or of a link on its chain) named `.rvt`,
/// `.rfa`, `.rte` or `.rft` in any ASCII case; an existing regular file whose first bytes are
/// `plumb_rvt::CFB_MAGIC`, or that cannot be opened or read; a chain of more than 8 symbolic links
/// (a loop included). Anything else is allowed, including a directory, a FIFO, a device and a
/// path whose parent does not exist. Only the first 8 bytes of one existing file are read.
pub fn check_write_target(path: impl AsRef<std::path::Path>) -> Result<(), CoreError> {
    let path = path.as_ref();
    let refuse = || {
        CoreError::Invalid(format!(
            "plumb never writes Revit files: '{}' is a Revit file name or an existing Revit file, \
             so nothing was written; write IFC instead",
            path.display()
        ))
    };
    // Rules 1 and 4: the name of the path and of every link on its chain.
    let mut current = path.to_path_buf();
    let mut links = 0;
    loop {
        if has_revit_name(&current) {
            return Err(refuse());
        }
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            break;
        };
        if !meta.file_type().is_symlink() {
            break;
        }
        links += 1;
        if links > MAX_WRITE_LINKS {
            return Err(refuse());
        }
        let Ok(target) = std::fs::read_link(&current) else {
            return Err(refuse());
        };
        current = match current.parent() {
            Some(parent) if target.is_relative() => parent.join(target),
            _ => target,
        };
    }
    // Rules 2 and 3: the existing regular file at the end of the chain.
    if is_revit_content(&current) {
        return Err(refuse());
    }
    Ok(())
}

/// True if the last component of `path` has the extension rvt, rfa, rte or rft (ASCII
/// case-insensitively), or is exactly one of those names with a leading dot (`.rvt`).
fn has_revit_name(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| {
        name.to_string_lossy()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| {
                ["rvt", "rfa", "rte", "rft"]
                    .iter()
                    .any(|known| ext.eq_ignore_ascii_case(known))
            })
    })
}

/// True if `path` names a regular file (links followed) that is a Revit file by its first 8
/// bytes, or that cannot be opened or read. Other paths, and missing ones, are not refused here.
fn is_revit_content(path: &std::path::Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => match read_head(path) {
            Ok(head) => plumb_rvt::is_revit(&head),
            Err(_) => true,
        },
        _ => false,
    }
}

/// The first 8 bytes of the file at `path`, fewer if it is shorter.
fn read_head(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::with_capacity(plumb_rvt::CFB_MAGIC.len());
    std::fs::File::open(path)?
        .take(plumb_rvt::CFB_MAGIC.len() as u64)
        .read_to_end(&mut head)?;
    Ok(head)
}

/// One element as a flat row: the output of `Session::row`, `Session::search` and the clash report.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementRow {
    /// Instance id of the element.
    pub id: EntityId,
    /// IFC GlobalId.
    pub global_id: String,
    /// Canonical IFC type name, e.g. "IfcWall".
    pub ifc_type: String,
    /// Element name, if any.
    pub name: Option<String>,
    /// Name of the containing storey, if that storey has a name.
    pub storey: Option<String>,
}

/// Full detail of one element: the output of `Session::details`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementDetails {
    /// The element's row, flattened into this object.
    #[serde(flatten)]
    pub row: ElementRow,
    /// Object type name, if any.
    pub object_type: Option<String>,
    /// Element tag, if any.
    pub tag: Option<String>,
    /// Containing spatial element.
    pub container: Option<EntityId>,
    /// Property sets of the element.
    pub property_sets: Vec<PropertySet>,
    /// AABB of the element's mesh, metres.
    pub bounds: Option<Aabb>,
}

/// Model overview: the output of `Session::summary`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ModelSummary {
    /// Path the session was opened from, as a lossy string.
    pub path: Option<String>,
    /// The Revit file the model was read from; `None` for an IFC file (v0.4).
    pub source: Option<RevitSource>,
    /// IFC schema name of the file.
    pub schema: String,
    /// Number of entities in the file.
    pub entities: usize,
    /// Number of elements in the index.
    pub elements: usize,
    /// Number of spatial entries in the index.
    pub spatial: usize,
    /// Metres per model unit.
    pub length_unit_scale: f64,
    /// Building storeys with their elevations.
    pub storeys: Vec<StoreyInfo>,
    /// Element counts per canonical type name.
    pub counts_by_type: Vec<(String, usize)>,
    /// Union of the element mesh AABBs, metres.
    pub bounds: Option<Aabb>,
    /// Number of edits that can be undone.
    pub undo_depth: usize,
    /// Number of edits that can be redone.
    pub redo_depth: usize,
}

/// Clash query: the input of `Session::clash` and the `clash` MCP tool.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClashSpec {
    /// Query for set A.
    #[serde(default)]
    pub a: Query,
    /// Query for set B; `None` tests set A against itself.
    #[serde(default)]
    pub b: Option<Query>,
    /// Tolerance in metres.
    #[serde(default)]
    pub tolerance: f64,
    /// Clearance distance in metres; `None` runs hard clashes only.
    #[serde(default)]
    pub clearance: Option<f64>,
    /// Maximum number of clashes reported; `None` reports all.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One clash between elements `a` and `b`, with its distance and contact point.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClashRow {
    /// Element from set A.
    pub a: ElementRow,
    /// Element from set B.
    pub b: ElementRow,
    /// Hard clash or clearance violation.
    pub kind: ClashKind,
    /// Distance between the elements, metres.
    pub distance: f64,
    /// Representative point of the clash, metres.
    pub point: [f64; 3],
}

/// Clash report: the output of `Session::clash`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClashReport {
    /// Size of set A.
    pub set_a: usize,
    /// Size of set B.
    pub set_b: usize,
    /// Number of clashes found, before truncation.
    pub total: usize,
    /// The clashes, truncated to the requested limit.
    pub clashes: Vec<ClashRow>,
    /// (v0.4.2) True exactly when a limit is given and it is below `total`.
    pub truncated: bool,
}

/// (v0.4.2) One page of search results: the output of `Session::search_page`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SearchPage {
    /// Every match of the query, with its limit ignored.
    pub count: usize,
    /// `count > elements.len()`: a limit is given and fewer matches are listed than exist.
    pub truncated: bool,
    /// The first `limit` matches (all of them without a limit), in index order.
    pub elements: Vec<ElementRow>,
}

/// Render request: the input of `Session::render` and the `render` MCP tool.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderSpec {
    /// View name: "top", "front", "right" or "iso" (case-insensitive); `None` means "iso".
    #[serde(default)]
    pub view: Option<String>,
    /// Image width in pixels, 1..=4096; `None` means 800.
    #[serde(default)]
    pub width: Option<u32>,
    /// Image height in pixels, 1..=4096; `None` means 600.
    #[serde(default)]
    pub height: Option<u32>,
    /// Element references to highlight.
    #[serde(default)]
    pub highlight: Vec<String>,
    /// Element references to focus the camera on.
    #[serde(default)]
    pub focus: Vec<String>,
    /// Whether other elements are dimmed; `None` means dim when `highlight` is non-empty.
    #[serde(default)]
    pub dim_others: Option<bool>,
}
