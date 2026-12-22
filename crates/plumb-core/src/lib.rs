#![forbid(unsafe_code)]
//! plumb-core: Session tying the plumb crates together. Specified in v0.3.1 of the architecture doc.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-core: the Session (v0.2)" with the MCP tools of
//! "MCP tools". `Session` holds one open model; `PlumbTools` exposes four MCP tools over it.

mod hints;
mod loading;
mod rounded;
mod session;
mod stamp;
mod tools;
mod write;

pub use loading::{LoadingTools, LOAD_WAIT};
pub use plumb_clash::ClashKind;
pub use plumb_edit::{Changeset, EditOp, PropertyValue};
pub use plumb_ifc::{
    ElementInfo, IfcIndex, Material, PropValue, PropertyFilter, PropertySet, Query, StoreyInfo,
};
pub use plumb_math::{Aabb, Mesh};
pub use plumb_render::{Image, View};
pub use plumb_rvt::RevitSource;
pub use session::Session;
pub use tools::PlumbTools;
pub use write::{is_stdout_path, write_file};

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

/// The extensions that make a name a Revit name (v0.4.1), compared ASCII case-insensitively.
const REVIT_EXTENSIONS: [&str; 4] = ["rvt", "rfa", "rte", "rft"];

/// Refuses a write target that is, or leads to, a Revit file (v0.4.1, rules as in v0.4.2). Writes
/// nothing and creates nothing. Rules, in order: (1) the last component of `path` is a Revit name;
/// (2) `path` is a symbolic link whose chain reaches a Revit name, or is longer than 8 links, or
/// loops, or has an unreadable link; (3) the existing regular file at the end of the chain holds
/// `plumb_rvt::CFB_MAGIC` or cannot be opened or read. The message names `path`. Anything else is
/// allowed, including a directory, a FIFO, a device and a path whose parent does not exist. At
/// most the first 8 bytes of one existing file are read.
pub fn check_write_target(path: impl AsRef<std::path::Path>) -> Result<(), CoreError> {
    write_target(path.as_ref()).map(|_| ())
}

/// The checks of `check_write_target` (v0.5.0), which also return the end of the chain of links
/// that starts at `path`: the file that a write goes to.
pub(crate) fn write_target(path: &std::path::Path) -> Result<std::path::PathBuf, CoreError> {
    if has_revit_name(path) {
        return Err(refusal(path, "is a Revit file name"));
    }
    // Rule 2: follow the chain of symbolic links, checking the name of each target.
    let current = link_chain_end(write::seen_as(path))?;
    // Rule 3: the existing regular file at the end of the chain.
    check_content(path, &current)?;
    Ok(current)
}

/// Rule 2 (v0.4.1, rules as in v0.4.2): the end of the chain of symbolic links that starts at
/// `path`, which is `path` itself when it is not a link. Refused as `check_write_target` says.
pub(crate) fn link_chain_end(path: &std::path::Path) -> Result<std::path::PathBuf, CoreError> {
    let mut current = path.to_path_buf();
    let mut links = 0;
    while let Ok(meta) = std::fs::symlink_metadata(&current) {
        if !meta.file_type().is_symlink() {
            break;
        }
        links += 1;
        if links > MAX_WRITE_LINKS {
            return Err(unsure(
                path,
                "is a chain of more than 8 symbolic links or a loop",
            ));
        }
        let target = std::fs::read_link(&current).map_err(|e| {
            unsure(
                path,
                &format!("is a symbolic link that cannot be read ({e})"),
            )
        })?;
        current = match current.parent() {
            Some(parent) if target.is_relative() => parent.join(target),
            _ => target,
        };
        if has_revit_name(&current) {
            return Err(refusal(
                path,
                &format!("is a link to the Revit file name '{}'", current.display()),
            ));
        }
    }
    Ok(current)
}

/// The refusal for `path` with `reason`, in the v0.4.2 message form. (v0.5.0) When the file behind
/// the standard output is empty, the text says who may have emptied it.
fn refusal(path: &std::path::Path, reason: &str) -> CoreError {
    let seen = write::seen_as(path);
    let empty = || std::fs::metadata(seen).is_ok_and(|meta| meta.is_file() && meta.len() == 0);
    let emptied = if is_stdout_path(path) && empty() {
        " (the file is empty: with > the shell empties a file before plumb starts)"
    } else {
        ""
    };
    CoreError::Invalid(format!(
        "plumb never writes Revit files: '{}' {reason}, so nothing was written; write IFC instead{emptied}",
        path.display()
    ))
}

/// A refusal for `path` with `reason` that says nothing about Revit (v0.5.0): plumb cannot tell
/// whether the file is one.
fn unsure(path: &std::path::Path, reason: &str) -> CoreError {
    CoreError::Invalid(format!(
        "'{}' {reason}, so plumb cannot rule out that it is a Revit file, and nothing was written",
        path.display()
    ))
}

/// Rule 1 (v0.4.2): true when the last component of `path` is a Revit name. The candidates are the
/// name itself and, when it contains ':', the part before the first ':' (an NTFS stream suffix);
/// each loses its trailing '.' and ' ' characters. A candidate is a Revit name when its extension
/// is one of REVIT_EXTENSIONS, which also covers a candidate that is exactly `.rvt` and the like.
fn has_revit_name(path: &std::path::Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy();
    let name: &str = &name;
    let before_stream = name.split_once(':').map(|(before, _)| before);
    std::iter::once(name)
        .chain(before_stream)
        .any(|candidate| is_revit_candidate(candidate.trim_end_matches(['.', ' '])))
}

/// True when `candidate` (already trimmed) has one of REVIT_EXTENSIONS after its last '.'.
fn is_revit_candidate(candidate: &str) -> bool {
    candidate.rsplit_once('.').is_some_and(|(_, ext)| {
        REVIT_EXTENSIONS
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// Rule 3 (v0.4.2): `file` is the end of the chain of `path`. Refused when it is an existing regular
/// file whose first 8 bytes are `plumb_rvt::CFB_MAGIC`, or when it cannot be opened or read. A
/// handle that is not a regular file is not read. (v0.5.0) macOS does not say which file the
/// standard output is, and does not let it be read by its name when it is open for writing only.
/// That says nothing about its contents, so there it passes.
fn check_content(path: &std::path::Path, file: &std::path::Path) -> Result<(), CoreError> {
    if !std::fs::metadata(file).is_ok_and(|meta| meta.is_file()) {
        return Ok(());
    }
    let mut handle = match open_read_only(file) {
        Ok(handle) => handle,
        Err(_) if is_stdout_path(file) => return Ok(()),
        Err(e) => return Err(unreadable(path, e)),
    };
    if !handle
        .metadata()
        .map_err(|e| unreadable(path, e))?
        .is_file()
    {
        return Ok(());
    }
    let (head, len) = read_head(&mut handle).map_err(|e| unreadable(path, e))?;
    if len == 8 && head == plumb_rvt::CFB_MAGIC {
        return Err(refusal(path, "is an existing Revit file"));
    }
    Ok(())
}

/// The refusal for a `path` whose first bytes cannot be read, with the io error `e`.
fn unreadable(path: &std::path::Path, e: std::io::Error) -> CoreError {
    unsure(
        path,
        &format!("exists but its first bytes cannot be read ({e})"),
    )
}

/// Opens `file` read-only. On Unix the open neither blocks on a FIFO, nor follows a link that
/// appeared after the chain was resolved, nor makes a terminal the controlling terminal (the
/// flags are libc constants; the call is safe code).
fn open_read_only(file: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_NOCTTY);
    }
    options.open(file)
}

/// Reads up to 8 bytes from `file`, looping over short reads. Returns the buffer and the number of
/// bytes read, which is fewer than 8 only at end of file.
fn read_head(file: &mut std::fs::File) -> std::io::Result<([u8; 8], usize)> {
    use std::io::Read;
    let mut head = [0u8; 8];
    let mut len = 0;
    while len < head.len() {
        match file.read(&mut head[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok((head, len))
}

/// (v0.5.0) An element that belongs to another one: see `Session::belongings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Belonging {
    /// A door or window, a part, or an element on a storey.
    pub id: EntityId,
    /// The element that it sits in, such as a wall, or that it is a part of, or its storey.
    pub to: EntityId,
    pub by: Bond,
}

/// (v0.5.0) How an element belongs to another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bond {
    /// As a door or window that sits in this opening.
    Opening(EntityId),
    /// As a part of it.
    Part,
    /// As an element on a storey.
    Storey,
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
    /// (v0.5.0) Description, if any: argument 3 of the entity, what `set_description` changes.
    pub description: Option<String>,
    /// Object type name, if any.
    pub object_type: Option<String>,
    /// Element tag, if any.
    pub tag: Option<String>,
    /// Containing spatial element.
    pub container: Option<EntityId>,
    /// Property sets of the element.
    pub property_sets: Vec<PropertySet>,
    /// (v0.5.0) What it is made of, with the thickness of layers in metres; not serialized when
    /// empty.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "rounded::materials"
    )]
    pub materials: Vec<Material>,
    /// (v0.5.0) The width and height that a door or a window states; not serialized otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// (v0.5.0) The element that it sits in, such as the wall of a door; not serialized when
    /// there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<ElementRow>,
    /// (v0.5.0) How many parts stand for an element without a shape of its own; not serialized
    /// when 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub parts: usize,
    /// AABB of the element's mesh, metres, or (v0.5.0) of the parts that stand for it.
    #[serde(serialize_with = "rounded::bounds")]
    pub bounds: Option<Aabb>,
    /// (v0.5.0) True for an element drawn as its bounding box; not serialized when false.
    #[serde(skip_serializing_if = "is_false")]
    pub box_shape: bool,
}

/// (v0.5.0) The width and height of a door or a window, metres.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Size {
    #[serde(serialize_with = "rounded::metres")]
    pub width: f64,
    #[serde(serialize_with = "rounded::metres")]
    pub height: f64,
}

/// Model overview: the output of `Session::summary`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ModelSummary {
    /// Path the session was opened from, as a lossy string.
    pub path: Option<String>,
    /// The Revit file the model was read from; `None` for an IFC file (v0.4).
    pub source: Option<RevitSource>,
    /// (v0.5.0) Name of the project; not serialized when the file has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// IFC schema name of the file.
    pub schema: String,
    /// Number of entities in the file.
    pub entities: usize,
    /// Number of elements in the index.
    pub elements: usize,
    /// (v0.5.0) Number of elements drawn as bounding boxes; not serialized when 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub box_shapes: usize,
    /// Number of spatial entries in the index.
    pub spatial: usize,
    /// Metres per model unit.
    pub length_unit_scale: f64,
    /// Building storeys with their elevations, metres (v0.5.0; in model units until v0.4.3).
    #[serde(serialize_with = "rounded::storeys")]
    pub storeys: Vec<StoreyInfo>,
    /// Element counts per canonical type name.
    pub counts_by_type: Vec<(String, usize)>,
    /// Union of the element mesh AABBs, metres.
    #[serde(serialize_with = "rounded::bounds")]
    pub bounds: Option<Aabb>,
    /// Number of edits that can be undone.
    pub undo_depth: usize,
    /// Number of edits that can be redone.
    pub redo_depth: usize,
    /// (v0.5.0) Hints about the model, in order; not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
}

/// Clash query: the input of `Session::clash` and the `clash` MCP tool.
///
/// `Deserialize` is implemented by hand (strict JSON form, v0.4.3): the input must be a JSON
/// object, and a key that is not a field is an error naming it.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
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
    #[serde(serialize_with = "rounded::metres")]
    pub distance: f64,
    /// (v0.5.0) How deep a hard clash is, metres: the narrowest width of what the elements have in
    /// common; `None`, and not serialized, for a clearance violation.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "rounded::maybe"
    )]
    pub overlap: Option<f64>,
    /// Representative point of the clash, metres.
    #[serde(serialize_with = "rounded::point")]
    pub point: [f64; 3],
    /// (v0.5.0) True when `a` or `b` is a box shape; not serialized when false.
    #[serde(skip_serializing_if = "is_false")]
    pub box_shape: bool,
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
    /// (v0.5.0) How many of the `total` clashes, not only the listed ones, involve a box shape;
    /// not serialized when 0.
    #[serde(skip_serializing_if = "is_zero")]
    pub box_shapes: usize,
    /// (v0.5.0) Why a set is empty, in order (set A, then set B); not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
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
    /// (v0.5.0) The query hints when `count` is 0; not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
}

/// (v0.5.0) `skip_serializing_if` for a count that is not serialized when it is zero.
fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// (v0.5.0) `skip_serializing_if` for a flag that is not serialized when it is false.
fn is_false(flag: &bool) -> bool {
    !*flag
}

/// Render request: the input of `Session::render` and the `render` MCP tool.
///
/// `Deserialize` is implemented by hand (strict JSON form, v0.4.3): the input must be a JSON
/// object, and a key that is not a field is an error naming it.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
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
    /// Whether other elements are dimmed; `None` means dim when `highlight` is non-empty or
    /// `clash` is given.
    #[serde(default)]
    pub dim_others: Option<bool>,
    /// (v0.5.0) Two element references: draws the first in red and the second in blue, framed on
    /// the place where they meet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<[String; 2]>,
}

/// Private mirror of [`ClashSpec`] that does the field-level work for its `Deserialize` impl.
/// Unknown keys are rejected; the fields and defaults are those of `ClashSpec`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ClashSpecMirror {
    #[serde(default)]
    a: Query,
    #[serde(default)]
    b: Option<Query>,
    #[serde(default)]
    tolerance: f64,
    #[serde(default)]
    clearance: Option<f64>,
    #[serde(default)]
    limit: Option<usize>,
}

/// Private mirror of [`RenderSpec`] that does the field-level work for its `Deserialize` impl.
/// Unknown keys are rejected; the fields and defaults are those of `RenderSpec`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RenderSpecMirror {
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    highlight: Vec<String>,
    #[serde(default)]
    focus: Vec<String>,
    #[serde(default)]
    dim_others: Option<bool>,
    #[serde(default)]
    clash: Option<[String; 2]>,
}

/// Visitor that accepts only a JSON object (a map) and hands it to the mirror type `M`.
/// A JSON array, string, number or boolean is an invalid-type error, as `expecting` says.
struct MapOnly<M> {
    expecting: &'static str,
    marker: std::marker::PhantomData<M>,
}

impl<'de, M: serde::Deserialize<'de>> serde::de::Visitor<'de> for MapOnly<M> {
    type Value = M;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_map<A>(self, map: A) -> Result<M, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        M::deserialize(serde::de::value::MapAccessDeserializer::new(map))
    }
}

/// Reads an `M` through `deserialize_map`, so that only a JSON object reaches its derived impl.
fn deserialize_object<'de, D, M>(deserializer: D, expecting: &'static str) -> Result<M, D::Error>
where
    D: serde::Deserializer<'de>,
    M: serde::Deserialize<'de>,
{
    deserializer.deserialize_map(MapOnly {
        expecting,
        marker: std::marker::PhantomData,
    })
}

impl From<ClashSpecMirror> for ClashSpec {
    fn from(mirror: ClashSpecMirror) -> Self {
        Self {
            a: mirror.a,
            b: mirror.b,
            tolerance: mirror.tolerance,
            clearance: mirror.clearance,
            limit: mirror.limit,
        }
    }
}

impl From<RenderSpecMirror> for RenderSpec {
    fn from(mirror: RenderSpecMirror) -> Self {
        Self {
            view: mirror.view,
            width: mirror.width,
            height: mirror.height,
            highlight: mirror.highlight,
            focus: mirror.focus,
            dim_others: mirror.dim_others,
            clash: mirror.clash,
        }
    }
}

impl<'de> serde::Deserialize<'de> for ClashSpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mirror: ClashSpecMirror =
            deserialize_object(deserializer, "clash arguments as a JSON object")?;
        Ok(mirror.into())
    }
}

impl<'de> serde::Deserialize<'de> for RenderSpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mirror: RenderSpecMirror =
            deserialize_object(deserializer, "render arguments as a JSON object")?;
        Ok(mirror.into())
    }
}
