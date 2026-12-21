//! `Session`: one open IFC model with its index, mesh cache, clash, render and edit history.

use crate::{
    Aabb, Changeset, ClashReport, ClashRow, ClashSpec, CoreError, EditOp, ElementDetails,
    ElementRow, Image, Mesh, ModelSummary, Query, RenderSpec, RevitSource, SearchPage, View,
};
use plumb_clash::{ClashEngine, ClashTest};
use plumb_edit::Editor;
use plumb_geom::{product_mesh, product_meshes, GeomOptions};
use plumb_ifc::{ElementInfo, IfcIndex};
use plumb_render::{RenderItem, RenderOptions};
use plumb_step::{EntityId, StepFile};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};

/// Margin added around the focused elements, metres.
const FOCUS_MARGIN: f64 = 0.5;
/// Largest accepted image side, pixels.
const MAX_IMAGE_SIDE: u32 = 4096;
/// Default image width and height, pixels.
const DEFAULT_WIDTH: u32 = 800;
const DEFAULT_HEIGHT: u32 = 600;

/// An open IFC model with its index, geometry cache, edit history and file path.
pub struct Session {
    path: Option<PathBuf>,
    source: Option<RevitSource>,
    /// (v0.4.2) The bytes the session parsed: the STEP text of a Revit import, or the IFC input
    /// exactly as read. `None` for a session made by `from_file`.
    pristine: Option<Vec<u8>>,
    editor: Editor,
    index: IfcIndex,
    meshes: FxHashMap<EntityId, Option<Mesh>>,
}

/// Output of a render, with the counts the `render` tool reports.
pub(crate) struct Rendered {
    pub(crate) image: Image,
    /// Canonical view name: "top", "front", "right" or "iso".
    pub(crate) view: &'static str,
    /// Number of elements drawn.
    pub(crate) elements: usize,
    /// Number of elements drawn highlighted.
    pub(crate) highlighted: usize,
}

impl Session {
    /// Reads the file at `path` and remembers the path. A Revit file (detected by its content,
    /// not its name) is imported through plumb-rvt; anything else is parsed as IFC. (v0.4.2) When
    /// the bytes are neither a compound file nor IFC text and the last component of `path` is a
    /// Revit name, the error is `CoreError::Revit(RvtError::Read(..))`.
    pub fn open(path: impl AsRef<Path>) -> Result<Session, CoreError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path)?;
        let mut session = Session::parse_input(bytes, Some(path))?;
        session.path = Some(path.to_path_buf());
        Ok(session)
    }

    /// Opens bytes as a Revit file (detected by content, through plumb-rvt) or as IFC text.
    /// `path()` is `None`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Session, CoreError> {
        Session::parse_input(bytes.to_vec(), None)
    }

    /// The shared body of `open` and `from_bytes`. `name` is the path the bytes were read from,
    /// when there is one; it only matters for the (v0.4.2) Revit-name error of IFC parsing.
    fn parse_input(bytes: Vec<u8>, name: Option<&Path>) -> Result<Session, CoreError> {
        if plumb_rvt::is_revit(&bytes) {
            let plumb_rvt::RevitImport { step, source } = plumb_rvt::import_bytes(bytes)?;
            let mut session = Session::from_file(StepFile::parse(&step)?);
            session.pristine = Some(step);
            session.source = Some(source);
            return Ok(session);
        }
        let file = match StepFile::parse(&bytes) {
            Ok(file) => file,
            Err(err) => {
                if name.is_some_and(crate::has_revit_name) {
                    return Err(CoreError::Revit(plumb_rvt::RvtError::Read(format!(
                        "it is not a compound file, and not IFC text either ({err})"
                    ))));
                }
                return Err(err.into());
            }
        };
        let mut session = Session::from_file(file);
        session.pristine = Some(bytes);
        Ok(session)
    }

    /// Wraps an already parsed file. `path()` is `None`, and the session keeps no pristine bytes.
    pub fn from_file(file: StepFile) -> Session {
        let editor = Editor::new(file);
        let index = IfcIndex::build(editor.file());
        Session {
            path: None,
            source: None,
            pristine: None,
            editor,
            index,
            meshes: FxHashMap::default(),
        }
    }

    /// The path the session was opened from, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The Revit file the model was read from; `None` for an IFC file (v0.4).
    pub fn source(&self) -> Option<&RevitSource> {
        self.source.as_ref()
    }

    /// The current (edited) STEP file.
    pub fn file(&self) -> &StepFile {
        self.editor.file()
    }

    /// The element index of the current file.
    pub fn index(&self) -> &IfcIndex {
        &self.index
    }

    /// Resolves an element reference: `#<digits>`, `<digits>`, a GlobalId, or `eid:<ElementId>`
    /// (v0.4, the Revit ElementId kept as the element's tag). `None` if it does not resolve.
    pub fn resolve(&self, reference: &str) -> Option<EntityId> {
        let text = reference.trim();
        if let Some(rest) = strip_eid_prefix(text) {
            // An ElementId reference is never looked up as a GlobalId.
            if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            return self
                .index
                .elements()
                .iter()
                .find(|info| info.tag.as_deref() == Some(rest))
                .map(|info| info.id);
        }
        let digits = text.strip_prefix('#').unwrap_or(text);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Some(info) = digits
                .parse::<EntityId>()
                .ok()
                .and_then(|id| self.index.element(id))
            {
                return Some(info.id);
            }
        }
        self.index.by_global_id(text).map(|info| info.id)
    }

    /// The row of an element or spatial entry; `None` if the id is neither.
    pub fn row(&self, id: EntityId) -> Option<ElementRow> {
        self.index
            .element(id)
            .map(|info| make_row(&self.index, info))
    }

    /// Elements matching `query`, as rows, in index order.
    pub fn search(&self, query: &Query) -> Vec<ElementRow> {
        self.index
            .search(self.editor.file(), query)
            .into_iter()
            .map(|info| make_row(&self.index, info))
            .collect()
    }

    /// (v0.4.2) Every match of `query` counted, the first `query.limit` of them listed. The count
    /// runs the search with the limit cleared, so it is the number of matches `search` returns with
    /// no limit; `elements` takes the first `limit` of those, in the same order.
    pub fn search_page(&self, query: &Query) -> SearchPage {
        let unlimited = Query {
            limit: None,
            ..query.clone()
        };
        let matches = self.index.search(self.editor.file(), &unlimited);
        let count = matches.len();
        let shown = query.limit.map_or(count, |limit| limit.min(count));
        let elements = matches
            .into_iter()
            .take(shown)
            .map(|info| make_row(&self.index, info))
            .collect::<Vec<ElementRow>>();
        SearchPage {
            count,
            truncated: count > elements.len(),
            elements,
        }
    }

    /// Full detail of an element; `None` if it has no row. Computes its mesh bounds.
    pub fn details(&mut self, id: EntityId) -> Option<ElementDetails> {
        let info = self.index.element(id)?;
        let row = make_row(&self.index, info);
        let object_type = info.object_type.clone();
        let tag = info.tag.clone();
        let container = info.container;
        let property_sets = self.index.property_sets(self.editor.file(), id);
        let bounds = self.mesh(id).map(Mesh::aabb);
        Some(ElementDetails {
            row,
            object_type,
            tag,
            container,
            property_sets,
            bounds,
        })
    }

    /// The mesh of an element, cached until the next edit; `None` if it has no geometry or fails.
    pub fn mesh(&mut self, id: EntityId) -> Option<&Mesh> {
        if !self.meshes.contains_key(&id) {
            let opts = self.geom_options();
            let mesh = product_mesh(self.editor.file(), id, &opts).ok().flatten();
            self.meshes.insert(id, mesh);
        }
        self.meshes.get(&id).and_then(Option::as_ref)
    }

    /// Union of the AABBs of the meshes of all elements, metres; `None` if there are none.
    pub fn bounds(&mut self) -> Option<Aabb> {
        let ids: Vec<EntityId> = self.index.elements().iter().map(|info| info.id).collect();
        self.ensure_meshes(&ids);
        union_aabb(ids.iter().filter_map(|id| self.meshes.get(id)?.as_ref()))
    }

    /// Model overview.
    pub fn summary(&mut self) -> ModelSummary {
        let bounds = self.bounds();
        ModelSummary {
            path: self
                .path
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned()),
            source: self.source.clone(),
            schema: self.index.schema().to_string(),
            entities: self.editor.file().len(),
            elements: self.index.elements().len(),
            spatial: self.index.spatial().len(),
            length_unit_scale: self.index.length_scale(),
            storeys: self.index.storeys(),
            counts_by_type: self.index.counts_by_type(),
            bounds,
            undo_depth: self.undo_depth(),
            redo_depth: self.redo_depth(),
        }
    }

    /// Runs a clash test described by `spec`.
    pub fn clash(&mut self, spec: &ClashSpec) -> ClashReport {
        let set_a = self.clash_set(&spec.a);
        let set_b = match &spec.b {
            Some(query) => self.clash_set(query),
            None => Vec::new(),
        };
        let (size_a, size_b) = (set_a.len(), set_b.len());
        // A `b` query that matches nothing leaves an empty set B; the engine would then run a
        // single-set test, so no clashes are reported instead.
        if set_a.is_empty() || (spec.b.is_some() && set_b.is_empty()) {
            return ClashReport {
                set_a: size_a,
                set_b: size_b,
                total: 0,
                clashes: Vec::new(),
                truncated: is_truncated(spec.limit, 0),
            };
        }

        let mut members: Vec<EntityId> = set_a.iter().chain(set_b.iter()).copied().collect();
        members.sort_unstable();
        members.dedup();
        let found = {
            let engine =
                ClashEngine::new(members.iter().filter_map(|&id| match self.meshes.get(&id) {
                    Some(Some(mesh)) => Some((id, mesh)),
                    _ => None,
                }));
            let test = ClashTest {
                name: "plumb".to_string(),
                set_a,
                set_b,
                tolerance: spec.tolerance,
                clearance: spec.clearance,
                ignore_pairs: self.index.fills_pairs().to_vec(),
            };
            engine.run(&test)
        };

        let total = found.len();
        let limit = spec.limit.unwrap_or(total);
        let clashes = found
            .iter()
            .take(limit)
            .filter_map(|clash| {
                Some(ClashRow {
                    a: self.row(clash.a)?,
                    b: self.row(clash.b)?,
                    kind: clash.kind,
                    distance: clash.distance,
                    point: clash.point,
                })
            })
            .collect();
        ClashReport {
            set_a: size_a,
            set_b: size_b,
            total,
            clashes,
            truncated: is_truncated(spec.limit, total),
        }
    }

    /// Renders the model as an image. `CoreError::Invalid` for a bad view, size or reference.
    pub fn render(&mut self, spec: &RenderSpec) -> Result<Image, CoreError> {
        self.render_detailed(spec).map(|rendered| rendered.image)
    }

    /// Applies edit operations atomically and returns the changeset.
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, CoreError> {
        let changeset = self.editor.apply(ops)?;
        self.rebuild();
        Ok(changeset)
    }

    /// Undoes the last edit; `None` if there is nothing to undo.
    pub fn undo(&mut self) -> Option<Changeset> {
        let changeset = self.editor.undo()?;
        self.rebuild();
        Some(changeset)
    }

    /// Redoes the last undone edit; `None` if there is nothing to redo.
    pub fn redo(&mut self) -> Option<Changeset> {
        let changeset = self.editor.redo()?;
        self.rebuild();
        Some(changeset)
    }

    /// Number of edits that can be undone.
    pub fn undo_depth(&self) -> usize {
        self.editor.undo_len()
    }

    /// Number of edits that can be redone.
    pub fn redo_depth(&self) -> usize {
        self.editor.redo_len()
    }

    /// Writes the session to `path` as IFC and returns the number of bytes written (v0.4.2). Does
    /// not change `path()`. A Revit file is never written (v0.4): `check_write_target(path)` runs
    /// first (v0.4.1) and its error is returned unchanged, and then nothing is written. (v0.4.2)
    /// An unedited session (`undo_depth() == 0`) that has pristine bytes writes them unchanged;
    /// otherwise the current file is written as `StepFile::write` writes it. The count is what
    /// was written, also for a target that is not a regular file (such as `/dev/null`).
    pub fn save(&self, path: impl AsRef<Path>) -> Result<u64, CoreError> {
        let path = path.as_ref();
        crate::check_write_target(path)?;
        match &self.pristine {
            Some(bytes) if self.undo_depth() == 0 => {
                let mut out = RetryWriter {
                    inner: open_save_target(path)?,
                };
                std::io::Write::write_all(&mut out, bytes)?;
                std::io::Write::flush(&mut out)?;
                Ok(bytes.len() as u64)
            }
            _ => {
                // As `StepFile::write` does, counting the bytes on their way to the file.
                let file = open_save_target(path)?;
                let mut out = Counted {
                    inner: std::io::BufWriter::new(RetryWriter { inner: file }),
                    count: 0,
                };
                self.editor.file().write_to(&mut out)?;
                std::io::Write::flush(&mut out)?;
                Ok(out.count)
            }
        }
    }

    /// True if `id` is an entry of `elements()` (an element, not a spatial entry).
    pub(crate) fn is_element(&self, id: EntityId) -> bool {
        self.index
            .element(id)
            .is_some_and(|info| !plumb_ifc::is_spatial_type(&info.ifc_type))
    }

    /// Render with the counts used by the `render` tool.
    pub(crate) fn render_detailed(&mut self, spec: &RenderSpec) -> Result<Rendered, CoreError> {
        let (view, view_name) = parse_view(spec.view.as_deref())?;
        let width = spec.width.unwrap_or(DEFAULT_WIDTH);
        let height = spec.height.unwrap_or(DEFAULT_HEIGHT);
        check_side("width", width)?;
        check_side("height", height)?;
        let highlight = self.resolve_all(&spec.highlight)?;
        let focus_ids = self.resolve_all(&spec.focus)?;
        let dim_others = spec.dim_others.unwrap_or(!highlight.is_empty());

        let element_ids: Vec<EntityId> = self.index.elements().iter().map(|info| info.id).collect();
        self.ensure_meshes(&element_ids);

        let focus = if focus_ids.is_empty() {
            None
        } else {
            self.ensure_meshes(&focus_ids);
            let region = union_aabb(
                focus_ids
                    .iter()
                    .filter_map(|id| self.meshes.get(id)?.as_ref()),
            )
            .ok_or_else(|| {
                CoreError::Invalid("none of the focus elements has geometry".to_string())
            })?;
            Some(region.inflate(FOCUS_MARGIN))
        };

        let highlight_set: FxHashSet<EntityId> = highlight.into_iter().collect();
        let mut items = Vec::new();
        let mut highlighted = 0usize;
        for info in self.index.elements() {
            if let Some(Some(mesh)) = self.meshes.get(&info.id) {
                let is_highlight = highlight_set.contains(&info.id);
                highlighted += usize::from(is_highlight);
                items.push(RenderItem {
                    mesh,
                    color: plumb_render::color_for_type(&info.ifc_type),
                    highlight: is_highlight,
                });
            }
        }

        let options = RenderOptions {
            view,
            width,
            height,
            focus,
            dim_others,
            ..RenderOptions::default()
        };
        let image = plumb_render::render(&items, &options);
        Ok(Rendered {
            image,
            view: view_name,
            elements: items.len(),
            highlighted,
        })
    }

    /// Discards the index and every cached mesh after the file changed.
    fn rebuild(&mut self) {
        self.index = IfcIndex::build(self.editor.file());
        self.meshes.clear();
    }

    /// Geometry options of this model: its length and angle units.
    fn geom_options(&self) -> GeomOptions {
        GeomOptions {
            length_scale: self.index.length_scale(),
            angle_scale: self.index.angle_scale(),
            ..GeomOptions::default()
        }
    }

    /// Computes and caches the meshes of the given ids that are not cached yet, in parallel.
    fn ensure_meshes(&mut self, ids: &[EntityId]) {
        let mut missing: Vec<EntityId> = ids
            .iter()
            .copied()
            .filter(|id| !self.meshes.contains_key(id))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        if missing.is_empty() {
            return;
        }
        let opts = self.geom_options();
        for (id, result) in product_meshes(self.editor.file(), &missing, &opts) {
            self.meshes.insert(id, result.ok().flatten());
        }
    }

    /// The members of a clash set: matches of `query` that are elements and have a mesh.
    fn clash_set(&mut self, query: &Query) -> Vec<EntityId> {
        let candidates: Vec<EntityId> = self
            .index
            .search(self.editor.file(), query)
            .into_iter()
            .map(|info| info.id)
            .filter(|&id| self.is_element(id))
            .collect();
        self.ensure_meshes(&candidates);
        candidates
            .into_iter()
            .filter(|id| matches!(self.meshes.get(id), Some(Some(_))))
            .collect()
    }

    /// Resolves every reference, failing on the first one that does not resolve.
    fn resolve_all(&self, references: &[String]) -> Result<Vec<EntityId>, CoreError> {
        references
            .iter()
            .map(|reference| {
                self.resolve(reference).ok_or_else(|| {
                    CoreError::Invalid(format!("element reference '{reference}' does not resolve"))
                })
            })
            .collect()
    }
}

/// (v0.4.2) True exactly when a limit is given and it is below `total`: the clash report's
/// `truncated`, which is the rule of `search_page` (`count > elements.len()`).
fn is_truncated(limit: Option<usize>, total: usize) -> bool {
    matches!(limit, Some(limit) if limit < total)
}

/// The text after an ASCII case-insensitive `eid:` prefix, if `text` has one.
fn strip_eid_prefix(text: &str) -> Option<&str> {
    let head = text.get(..4)?;
    head.eq_ignore_ascii_case("eid:").then(|| &text[4..])
}

/// Builds the row of an index entry, with the name of its storey.
fn make_row(index: &IfcIndex, info: &ElementInfo) -> ElementRow {
    let storey = info
        .storey
        .and_then(|id| index.element(id))
        .and_then(|entry| entry.name.clone());
    ElementRow {
        id: info.id,
        global_id: info.global_id.clone(),
        ifc_type: info.ifc_type.clone(),
        name: info.name.clone(),
        storey,
    }
}

/// Union of the AABBs of the given meshes; `None` if there are none.
fn union_aabb<'a>(meshes: impl IntoIterator<Item = &'a Mesh>) -> Option<Aabb> {
    meshes
        .into_iter()
        .map(Mesh::aabb)
        .reduce(|a, b| a.union(&b))
}

/// Maps a view name to the render view and its canonical name. `None` means "iso".
fn parse_view(name: Option<&str>) -> Result<(View, &'static str), CoreError> {
    let lowered = name.map(|text| text.trim().to_ascii_lowercase());
    match lowered.as_deref() {
        None | Some("iso") => Ok((View::Iso, "iso")),
        Some("top") => Ok((View::Top, "top")),
        Some("front") => Ok((View::Front, "front")),
        Some("right") => Ok((View::Right, "right")),
        Some(other) => Err(CoreError::Invalid(format!("unknown view '{other}'"))),
    }
}

/// Rejects an image side outside 1..=4096.
fn check_side(name: &str, value: u32) -> Result<(), CoreError> {
    if (1..=MAX_IMAGE_SIDE).contains(&value) {
        Ok(())
    } else {
        Err(CoreError::Invalid(format!(
            "{name} {value} is outside 1..={MAX_IMAGE_SIDE}"
        )))
    }
}

/// Opens the target of `Session::save` for writing, creating and truncating it. On unix the file
/// is opened with `O_NONBLOCK | O_NOCTTY`, so a FIFO with no reader fails at once with `ENXIO`
/// instead of waiting; that error is reported as a `CoreError::Io` naming the FIFO. Any other
/// open error is returned unchanged.
fn open_save_target(path: &Path) -> Result<std::fs::File, CoreError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    match options.open(path) {
        Ok(file) => Ok(file),
        Err(err) if is_fifo_without_reader(&err, path) => {
            Err(CoreError::Io(std::io::Error::other(format!(
                "'{}' is a FIFO that no process is reading, so nothing was written",
                path.display()
            ))))
        }
        Err(err) => Err(err.into()),
    }
}

/// True if opening `path` failed with `ENXIO` and `path` is a FIFO (unix only).
#[cfg(unix)]
fn is_fifo_without_reader(err: &std::io::Error, path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    err.raw_os_error() == Some(libc::ENXIO)
        && std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_fifo())
}

/// Never true off unix: no open is made without `O_NONBLOCK`, so there is no `ENXIO` case.
#[cfg(not(unix))]
fn is_fifo_without_reader(_err: &std::io::Error, _path: &Path) -> bool {
    false
}

/// How long `RetryWriter` sleeps before it retries a write or flush that would block.
const RETRY_SLEEP: std::time::Duration = std::time::Duration::from_millis(1);

/// A writer over a save target that retries a write or flush failing with `WouldBlock` (the
/// target may be open `O_NONBLOCK`), sleeping 1 ms between tries, and retries `Interrupted`.
/// Any other error is returned.
struct RetryWriter<W> {
    inner: W,
}

impl<W: std::io::Write> std::io::Write for RetryWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        loop {
            match self.inner.write(buf) {
                Ok(n) => return Ok(n),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(RETRY_SLEEP)
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        loop {
            match self.inner.flush() {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(RETRY_SLEEP)
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }
}

/// A writer that counts the bytes it passes on (for `Session::save`).
struct Counted<W> {
    inner: W,
    count: u64,
}

impl<W: std::io::Write> std::io::Write for Counted<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.count += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
