//! `Session`: one open IFC model with its index, mesh cache, clash, render and edit history.

use crate::hints;
use crate::stamp::FileStamp;
use crate::{
    Aabb, Belonging, Bond, Changeset, ClashReport, ClashRow, ClashSpec, CoreError, EditOp,
    ElementDetails, ElementRow, Image, Mesh, ModelSummary, Query, RenderSpec, RevitSource,
    SearchPage, Size, View,
};
use plumb_clash::{ClashEngine, ClashTest};
use plumb_edit::Editor;
use plumb_geom::{product_meshes_without_openings, GeomOptions};
use plumb_ifc::{ElementInfo, IfcIndex};
use plumb_render::{RenderItem, RenderOptions};
use plumb_step::{EntityId, StepFile};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Margin added around the focused elements, metres.
const FOCUS_MARGIN: f64 = 0.5;
/// (v0.5.0) Least room around the place of a clash in its picture, metres.
const CLASH_MARGIN: f64 = 1.0;
/// Largest accepted image side, pixels.
const MAX_IMAGE_SIDE: u32 = 4096;
/// Default image width and height, pixels.
const DEFAULT_WIDTH: u32 = 800;
const DEFAULT_HEIGHT: u32 = 600;
/// (v0.5.0) What sits in a wall or a roof, and what it sits in.
const DOORS: [&str; 2] = ["IfcDoor", "IfcWindow"];
const HOSTS: [&str; 4] = ["IfcWall", "IfcRoof", "IfcSlab", "IfcCurtainWall"];

/// An open IFC model with its index, geometry cache, edit history and file path.
pub struct Session {
    path: Option<PathBuf>,
    /// (v0.5.0) The stamp of the file at `path` when it was read, or when a save last wrote it.
    stamp: Mutex<Option<FileStamp>>,
    source: Option<RevitSource>,
    /// (v0.4.2) The bytes the session parsed: the STEP text of a Revit import, or the IFC input
    /// exactly as read. `None` for a session made by `from_file`.
    pristine: Option<Vec<u8>>,
    editor: Editor,
    index: IfcIndex,
    /// (v0.5.0) The doors and windows that rvt-rs did not know the host of. None in a file that
    /// another program wrote.
    without_host: FxHashSet<EntityId>,
    /// (v0.5.0) Where those, and all that they may sit in, were when the model was opened.
    opened_at: FxHashMap<EntityId, [f64; 3]>,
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
        // Taken first, so that a change made while the file is read is seen.
        let stamp = FileStamp::of(path);
        let bytes = std::fs::read(path)?;
        let mut session = Session::parse_input(bytes, Some(path))?;
        session.path = Some(path.to_path_buf());
        session.stamp = Mutex::new(stamp);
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
        let mut session = Session {
            path: None,
            source: None,
            stamp: Mutex::new(None),
            pristine: None,
            editor,
            index,
            without_host: FxHashSet::default(),
            opened_at: FxHashMap::default(),
            meshes: FxHashMap::default(),
        };
        if is_from_rvt_rs(session.file()) {
            session.note_doors_without_host();
        }
        session
    }

    /// (v0.5.0) Fills `without_host` and `opened_at`.
    fn note_doors_without_host(&mut self) {
        let elements = || self.index.elements().iter();
        let doors = elements().filter(|info| is_one_of(&DOORS, info));
        let alone = doors.filter(|info| self.index.host(info.id).is_none());
        let doors: FxHashSet<EntityId> = alone.map(|info| info.id).collect();
        if !doors.is_empty() {
            let hosts = elements().filter(|info| is_one_of(&HOSTS, info));
            let ids = doors.iter().copied().chain(hosts.map(|info| info.id));
            self.opened_at = ids.map(|id| (id, self.origin(id))).collect();
        }
        self.without_host = doors;
    }

    /// (v0.5.0) The origin of an element's placement in the model, metres.
    fn origin(&self, id: EntityId) -> [f64; 3] {
        let placement = self.file().get(id).and_then(|element| element.ref_at(5));
        placement
            .and_then(|id| {
                plumb_geom::placement_transform(self.file(), id, &self.geom_options()).ok()
            })
            .map_or([0.0; 3], |place| place.transform_point([0.0; 3]))
    }

    /// (v0.5.0) How far one of `opened_at` has moved since the model was opened, metres.
    fn moved(&self, id: EntityId) -> [f64; 3] {
        let now = self.origin(id);
        let then = self.opened_at.get(&id).unwrap_or(&now);
        std::array::from_fn(|k| now[k] - then[k])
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
            // (v0.5.0) A tag first; then the ElementId of an occurrence set, as a room has no tag.
            if let Some(info) = self
                .index
                .elements()
                .iter()
                .find(|info| info.tag.as_deref() == Some(rest))
            {
                return Some(info.id);
            }
            return rest
                .parse::<i64>()
                .ok()
                .and_then(|element_id| self.index.by_element_id(element_id));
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

    /// (v0.5.0) The message for a reference that does not resolve, as `render`, `query` and
    /// `plumb show` give it. When the other form of the ElementId resolves, it is suggested:
    /// `eid:<digits>` for `#<digits>` or `<digits>`, and `#<digits>` for `eid:<digits>`.
    pub fn unresolved_message(&self, reference: &str) -> String {
        let text = reference.trim();
        let suggestion = if let Some(digits) = strip_eid_prefix(text) {
            let other = format!("#{digits}");
            (is_digits(digits) && self.resolve(&other).is_some()).then_some(other)
        } else {
            let digits = text.strip_prefix('#').unwrap_or(text);
            let other = format!("eid:{digits}");
            (is_digits(digits) && self.resolve(&other).is_some()).then_some(other)
        };
        let mut message = format!("element reference '{reference}' does not resolve");
        if let Some(other) = suggestion {
            message.push_str(&format!("; did you mean '{other}'?"));
        }
        message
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
        // (v0.5.0) Why nothing matched, or which names of a list did not.
        let hints = if count == 0 {
            hints::query_hints(&self.index, self.editor.file(), query, true)
        } else {
            hints::unmatched_hints(&self.index, self.editor.file(), query, true)
        };
        let elements = matches
            .into_iter()
            .take(shown)
            .map(|info| make_row(&self.index, info))
            .collect::<Vec<ElementRow>>();
        SearchPage {
            count,
            truncated: count > elements.len(),
            elements,
            hints,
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
        let description = self
            .editor
            .file()
            .get(id)
            .and_then(|e| e.str_at(3))
            .map(str::to_owned);
        let box_shape = self.index.is_box_shape(id);
        let scale = self.index.length_scale();
        let mut materials = self.index.materials(self.editor.file(), id);
        for thickness in materials.iter_mut().filter_map(|m| m.thickness.as_mut()) {
            *thickness *= scale;
        }
        let size = self
            .index
            .overall_size(self.editor.file(), id)
            .map(|(width, height)| Size {
                width: width * scale,
                height: height * scale,
            });
        let host = self.index.host(id).and_then(|host| self.row(host));
        let (bounds, parts) = self.shown_bounds(id);
        Some(ElementDetails {
            row,
            description,
            object_type,
            tag,
            container,
            property_sets,
            materials,
            size,
            host,
            parts,
            bounds,
            box_shape,
        })
    }

    /// (v0.5.0) The box of the element's mesh and 0, or, for an element without one, the box of
    /// the parts that stand for it and their number.
    pub(crate) fn shown_bounds(&mut self, id: EntityId) -> (Option<Aabb>, usize) {
        if let Some(mesh) = self.mesh(id) {
            return (Some(mesh.aabb()), 0);
        }
        let parts = self.stand_in(&[id]);
        let bounds = union_aabb(parts.iter().filter_map(|id| self.meshes.get(id)?.as_ref()));
        (bounds, parts.len())
    }

    /// The mesh of an element, with its openings cut out (v0.5.0), cached until the next edit;
    /// `None` if it has no geometry or fails.
    pub fn mesh(&mut self, id: EntityId) -> Option<&Mesh> {
        self.ensure_meshes(&[id]);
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
        // (v0.5.0) The index gives elevations in model units; the summary is in metres throughout.
        let mut storeys = self.index.storeys();
        for elevation in storeys.iter_mut().filter_map(|s| s.elevation.as_mut()) {
            *elevation *= self.index.length_scale();
        }
        ModelSummary {
            path: self
                .path
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned()),
            source: self.source.clone(),
            project: self
                .index
                .project_name(self.editor.file())
                .map(str::to_owned),
            schema: self.index.schema().to_string(),
            entities: self.editor.file().len(),
            elements: self.index.elements().len(),
            box_shapes: self.index.box_shapes(),
            spatial: self.index.spatial().len(),
            length_unit_scale: self.index.length_scale(),
            storeys,
            counts_by_type: self.index.counts_by_type(),
            bounds,
            undo_depth: self.undo_depth(),
            redo_depth: self.redo_depth(),
            hints: hints::summary_hints(self.source.as_ref(), &self.index),
        }
    }

    /// Runs a clash test described by `spec`.
    pub fn clash(&mut self, spec: &ClashSpec) -> ClashReport {
        let (set_a, parts_a) = self.clash_set(&spec.a, "A");
        let (set_b, parts_b) = match &spec.b {
            Some(query) => self.clash_set(query, "B"),
            None => (Vec::new(), None),
        };
        // (v0.5.0) Elements that are checked by their parts are explained first.
        let mut hints: Vec<String> = parts_a.into_iter().chain(parts_b).collect();
        let (size_a, size_b) = (set_a.len(), set_b.len());
        // (v0.5.0) Why a set is empty: a wrong type name is not "all clear", also not in a list.
        for (label, query, size) in [("A", Some(&spec.a), size_a), ("B", spec.b.as_ref(), size_b)] {
            if let Some(query) = query {
                hints.extend(hints::set_hints(
                    &self.index,
                    self.editor.file(),
                    query,
                    label,
                    size == 0,
                ));
            }
        }
        // A `b` query that matches nothing leaves an empty set B; the engine would then run a
        // single-set test, so no clashes are reported instead.
        if set_a.is_empty() || (spec.b.is_some() && set_b.is_empty()) {
            return ClashReport {
                set_a: size_a,
                set_b: size_b,
                total: 0,
                clashes: Vec::new(),
                truncated: is_truncated(spec.limit, 0),
                box_shapes: 0,
                hints,
            };
        }

        let mut members: Vec<EntityId> = set_a.iter().chain(set_b.iter()).copied().collect();
        members.sort_unstable();
        members.dedup();
        let ignore_pairs = self.pairs_that_belong_together(&members);
        let mut found = {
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
                ignore_pairs,
            };
            engine.run(&test)
        };
        // (v0.5.0) A clash with a box shape is a possible clash; the count covers every clash.
        let is_box_clash = |clash: &plumb_clash::Clash| {
            self.index.is_box_shape(clash.a) || self.index.is_box_shape(clash.b)
        };
        // (v0.5.0) Worst first: hard clashes, then clearance violations; among each the certain
        // ones first, because the boxes of two trees overlap by more metres than any pipe; then
        // by overlap, largest first, or by distance, smallest first. Equal ones, to a micrometre,
        // keep the engine's order (a, b).
        found.sort_by_cached_key(|clash| {
            let hard = clash.kind == plumb_clash::ClashKind::Hard;
            let metres = if hard { -clash.overlap } else { clash.distance };
            (!hard, is_box_clash(clash), (metres * 1e6).round() as i64)
        });
        let total = found.len();
        let box_shapes = found.iter().filter(|clash| is_box_clash(clash)).count();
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
                    overlap: (clash.kind == plumb_clash::ClashKind::Hard).then_some(clash.overlap),
                    point: clash.point,
                    box_shape: is_box_clash(clash),
                })
            })
            .collect();
        ClashReport {
            set_a: size_a,
            set_b: size_b,
            total,
            clashes,
            truncated: is_truncated(spec.limit, total),
            box_shapes,
            hints,
        }
    }

    /// Renders the model as an image. `CoreError::Invalid` for a bad view, size or reference.
    pub fn render(&mut self, spec: &RenderSpec) -> Result<Image, CoreError> {
        self.render_detailed(spec).map(|rendered| rendered.image)
    }

    /// Applies edit operations atomically and returns the changeset. (v0.5.0) Here the `delta` of a
    /// move is in metres along the axes of the model, as everything else that plumb takes and gives;
    /// plumb-edit has it in the file's unit along the axes of the element's parent.
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, CoreError> {
        let ops: Result<Vec<EditOp>, CoreError> =
            ops.iter().map(|op| self.in_file_terms(op)).collect();
        let changeset = self.editor.apply(&ops?)?;
        self.rebuild();
        Ok(changeset)
    }

    /// An operation as plumb-edit takes it: a move in the file's unit, along the axes of the
    /// placement that the element's own is relative to. An error if the numbers are too large for it.
    fn in_file_terms(&self, op: &EditOp) -> Result<EditOp, CoreError> {
        let EditOp::Move { id, delta } = op else {
            return Ok(op.clone());
        };
        let file = self.file();
        let parent = file
            .get(*id)
            .and_then(|element| file.get(element.ref_at(5)?)?.ref_at(0));
        let turned = parent
            .and_then(|parent| {
                plumb_geom::placement_transform(file, parent, &self.geom_options()).ok()
            })
            .and_then(|place| place.inverse())
            .map_or(*delta, |back| back.transform_vector(*delta));
        // What a turn leaves of a zero is no move.
        let rounding = 1e-12 * delta.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        let scale = self.index.length_scale();
        let in_file = turned.map(|x| if x.abs() <= rounding { 0.0 } else { x / scale });
        let finite = |delta: &[f64; 3]| delta.iter().all(|x| x.is_finite());
        if finite(delta) && !finite(&in_file) {
            return Err(CoreError::Invalid(format!(
                "moving #{id} by {delta:?} goes beyond the range of numbers"
            )));
        }
        Ok(EditOp::Move {
            id: *id,
            delta: in_file,
        })
    }

    /// (v0.5.0) What sits in the openings, what is a part of another element and what is on a storey
    /// now, to be given to `left_behind` after an edit.
    pub fn belongings(&self) -> Vec<Belonging> {
        let index = &self.index;
        let openings = index.filled_openings().iter();
        let fillers = index.fills_pairs().iter().zip(openings);
        let fillers = fillers.map(|(&(id, to), &opening)| Belonging {
            id,
            to,
            by: Bond::Opening(opening),
        });
        let parts = index.elements().iter().filter_map(|part| {
            let (id, to) = (part.id, index.whole(part.id)?);
            index.element(to)?;
            Some(Belonging {
                id,
                to,
                by: Bond::Part,
            })
        });
        let on_storeys = index.elements().iter().filter_map(|info| {
            Some(Belonging {
                id: info.id,
                to: info.storey?,
                by: Bond::Storey,
            })
        });
        fillers.chain(parts).chain(on_storeys).collect()
    }

    /// (v0.5.0) What an edit has left behind, in a sentence each: the doors and windows whose wall
    /// or whose opening is gone, the parts whose whole is, the elements whose storey is, and the
    /// openings whose doors and windows are. `before` is `belongings()` from before the edit. IFC
    /// lets all of them stay, and so does plumb.
    pub fn left_behind(&self, before: &[Belonging]) -> Vec<String> {
        hints::left_behind(&self.index, self.file(), before)
    }

    /// (v0.5.0) The hint of a model with elements that are drawn as their bounding box.
    pub fn box_shape_hint(&self) -> Option<String> {
        hints::box_shapes(&self.index)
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
    /// was written, also for a target that is not a regular file (such as `/dev/null`). (v0.5.0)
    /// The write goes through `write_file`, so a failure leaves the file that was there. The file
    /// that the session was opened from is not replaced when it has changed since: that is an
    /// error, and nothing is written.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<u64, CoreError> {
        let path = path.as_ref();
        crate::check_write_target(path)?;
        let own = self.path.as_deref().is_some_and(|own| same_file(own, path));
        let mut stamp = self.stamp.lock().unwrap_or_else(PoisonError::into_inner);
        let now = FileStamp::of(path).filter(|_| own);
        if now.is_some() && now != *stamp {
            return Err(CoreError::Invalid(format!(
                "another program has changed '{}' since plumb read or wrote it, and saving over it would lose that; save under another name",
                path.display()
            )));
        }
        let written = self.write_model(path)?;
        if own {
            *stamp = FileStamp::of(path);
        }
        Ok(written)
    }

    /// Writes the model to `path`, as `save` says.
    fn write_model(&self, path: &Path) -> Result<u64, CoreError> {
        crate::write_file(path, |out| match &self.pristine {
            Some(bytes) if self.undo_depth() == 0 => {
                out.write_all(bytes)?;
                Ok(bytes.len() as u64)
            }
            _ => {
                // As `StepFile::write` does, counting the bytes on their way to the file.
                let mut counted = Counted {
                    inner: out,
                    count: 0,
                };
                self.editor.file().write_to(&mut counted)?;
                Ok(counted.count)
            }
        })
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
        let highlight_refs = self.resolve_all(&spec.highlight)?;
        let focus_refs = self.resolve_all(&spec.focus)?;
        let dim_others = spec
            .dim_others
            .unwrap_or(!highlight_refs.is_empty() || spec.clash.is_some());
        let mut highlight_set: FxHashSet<EntityId> =
            self.stand_in(&highlight_refs).into_iter().collect();
        // (v0.5.0) The second element of a clash, which has a colour of its own.
        let mut second: FxHashSet<EntityId> = FxHashSet::default();

        let focus = if let Some(clash) = &spec.clash {
            if !highlight_refs.is_empty() || !focus_refs.is_empty() {
                return Err(CoreError::Invalid(
                    "give clash, or highlight and focus, not both".to_string(),
                ));
            }
            let ids = self.resolve_all(clash)?;
            let mut boxes = Vec::with_capacity(2);
            for (id, reference) in ids.into_iter().zip(clash) {
                let shown = self.stand_in(&[id]);
                if shown.is_empty() {
                    return Err(CoreError::Invalid(format!(
                        "element '{reference}' has no geometry"
                    )));
                }
                let of: Vec<Aabb> = shown
                    .iter()
                    .filter_map(|id| Some(self.meshes.get(id)?.as_ref()?.aabb()))
                    .collect();
                boxes.push(of);
                if !highlight_set.is_empty() {
                    second = shown
                        .iter()
                        .copied()
                        .filter(|id| !highlight_set.contains(id))
                        .collect();
                }
                highlight_set.extend(shown);
            }
            Some(meeting_place(&boxes[0], &boxes[1]))
        } else if focus_refs.is_empty() {
            None
        } else {
            let mut parts = self.stand_in(&focus_refs);
            // A room is not an element, but it can have a shape to frame.
            let rooms = focus_refs
                .iter()
                .copied()
                .filter(|&id| !self.is_element(id));
            parts.extend(rooms.collect::<Vec<_>>());
            self.ensure_meshes(&parts);
            let region = union_aabb(parts.iter().filter_map(|id| self.meshes.get(id)?.as_ref()))
                .ok_or_else(|| {
                    CoreError::Invalid("none of the focus elements has geometry".to_string())
                })?;
            Some(region.inflate(FOCUS_MARGIN))
        };

        let element_ids: Vec<EntityId> = self.index.elements().iter().map(|info| info.id).collect();
        self.ensure_meshes(&element_ids);
        // (v0.5.0) Otherwise the whole model would be drawn pale, with nothing marked in it.
        let shown = |id: &EntityId| self.meshes.get(id).is_some_and(Option::is_some);
        if !highlight_refs.is_empty() && !highlight_set.iter().any(shown) {
            return Err(CoreError::Invalid(
                "none of the highlighted elements has geometry".to_string(),
            ));
        }
        let mut items = Vec::new();
        // (v0.5.0) An element that is only known as a box does not hide the others.
        let mut boxes = Vec::new();
        // (v0.5.0) What to frame when nothing is asked for: not the boxes of trees, which stand
        // far around the building and would make it small.
        let (mut building, mut scenery) = (Aabb::empty(), false);
        let mut highlighted = 0usize;
        for info in self.index.elements() {
            if let Some(Some(mesh)) = self.meshes.get(&info.id) {
                let is_highlight = highlight_set.contains(&info.id);
                highlighted += usize::from(is_highlight);
                let see_through = !is_highlight && self.index.is_box_shape(info.id);
                if focus.is_none() {
                    if self.index.is_scenery(self.editor.file(), info.id) {
                        scenery = true;
                    } else {
                        building = building.union(&mesh.aabb());
                    }
                }
                let layer = if see_through { &mut boxes } else { &mut items };
                layer.push(RenderItem {
                    mesh,
                    color: match (is_highlight, second.contains(&info.id)) {
                        (_, true) => plumb_render::HIGHLIGHT_B,
                        (true, false) => plumb_render::HIGHLIGHT,
                        (false, false) => plumb_render::color_for_type(&info.ifc_type),
                    },
                    highlight: is_highlight,
                });
            }
        }

        let options = RenderOptions {
            view,
            width,
            height,
            focus: focus.or((scenery && !building.is_empty()).then_some(building)),
            dim_others,
            own_highlight: true,
            ..RenderOptions::default()
        };
        let image = plumb_render::render_with_boxes(&items, &boxes, &options);
        Ok(Rendered {
            image,
            view: view_name,
            elements: items.len() + boxes.len(),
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
        // (v0.5.0) With the openings of each element cut out of it.
        let products: Vec<(EntityId, Vec<EntityId>)> = missing
            .into_iter()
            .map(|id| (id, self.index.openings(id)))
            .collect();
        let opts = self.geom_options();
        let file = self.editor.file();
        for (id, result) in product_meshes_without_openings(file, &products, &opts) {
            self.meshes.insert(id, result.ok().flatten());
        }
    }

    /// The members of a clash set: the matches of `query`, each standing for itself or its parts
    /// (see `stand_in`).
    /// (v0.5.0) The second value says how many of the matches are checked by their parts, when
    /// the query does not match these itself; `label` is the name of the set.
    fn clash_set(&mut self, query: &Query, label: &str) -> (Vec<EntityId>, Option<String>) {
        let matches: Vec<EntityId> = self
            .index
            .search(self.editor.file(), query)
            .into_iter()
            .map(|info| info.id)
            .collect();
        let set = self.stand_in(&matches);
        let asked: FxHashSet<EntityId> = matches.iter().copied().collect();
        if set.iter().all(|id| asked.contains(id)) {
            return (set, None);
        }
        // Only now, because most sets have no such elements.
        let mut replaced = 0;
        let mut parts: FxHashSet<EntityId> = FxHashSet::default();
        for id in matches {
            if self.mesh(id).is_none() {
                let own = self.stand_in(&[id]);
                replaced += usize::from(!own.is_empty());
                parts.extend(own);
            }
        }
        (
            set,
            Some(hints::checked_by_parts(label, replaced, parts.len())),
        )
    }

    /// (v0.5.0) The pairs that a clash test of `members` leaves out, because the two belong
    /// together: a door and the wall it sits in, with all parts of that wall, such as its layers or
    /// the panels of a curtain wall; two elements that the file joins, such as a pipe and its
    /// fitting; an element and its own parts. Where one of two that are joined has no shape of its
    /// own its parts take its place.
    fn pairs_that_belong_together(&mut self, members: &[EntityId]) -> Vec<(EntityId, EntityId)> {
        let given: Vec<(EntityId, EntityId)> = self.index.joined_pairs().to_vec();
        let mut out = Vec::with_capacity(given.len());
        for &(filler, host) in self.index.fills_pairs() {
            // The opening can be in a layer: then the wall is what the layer is a part of.
            let mut top = host;
            let mut above: FxHashSet<EntityId> = FxHashSet::from_iter([host]);
            while let Some(whole) = self.index.whole(top).filter(|&id| self.is_element(id)) {
                if !above.insert(whole) {
                    break;
                }
                top = whole;
            }
            out.push((filler, top));
            out.extend(self.all_parts(top).into_iter().map(|part| (filler, part)));
        }
        for (a, b) in given {
            // Meshes are only made for an element that has parts, not for every wall and door.
            let mut shown = |id: EntityId| {
                if self.index.parts(id).is_empty() {
                    vec![id]
                } else {
                    self.stand_in(&[id])
                }
            };
            let (left, right) = (shown(a), shown(b));
            out.extend(
                left.iter()
                    .flat_map(|&a| right.iter().map(move |&b| (a, b))),
            );
        }
        for &whole in members {
            out.extend(self.all_parts(whole).into_iter().map(|part| (whole, part)));
        }
        out.extend(self.pairs_the_file_does_not_name(members));
        out
    }

    /// The parts of an element, with their parts and so on.
    fn all_parts(&self, whole: EntityId) -> Vec<EntityId> {
        let mut out: Vec<EntityId> = self.index.parts(whole).to_vec();
        let mut seen: FxHashSet<EntityId> = out.iter().copied().collect();
        let mut at = 0;
        while let Some(&part) = out.get(at) {
            at += 1;
            let deeper = self.index.parts(part).iter().copied();
            out.extend(deeper.filter(|&id| seen.insert(id)));
        }
        out
    }

    /// (v0.5.0) Two kinds of pairs that belong together although the file does not say so, as in
    /// much of what rvt-rs writes: a stair and the flights and landings inside of its bounding
    /// box, and a door or a window that came without a host, such as a skylight, and the wall, roof
    /// or slab that it sits in. One that lost its host since the model was opened, or was moved into
    /// another wall, is in no hole.
    fn pairs_the_file_does_not_name(&self, members: &[EntityId]) -> Vec<(EntityId, EntityId)> {
        const STAIRS: [&str; 2] = ["IfcStair", "IfcRamp"];
        const FLIGHTS: [&str; 3] = ["IfcStairFlight", "IfcRampFlight", "IfcSlab"];
        /// Boxes that are equal in the drawing can differ by rounding.
        const SLACK: f64 = 1e-3;
        let of_type = |types: &[&str]| -> Vec<(EntityId, Aabb)> {
            let is_one = |id: EntityId| {
                let info = self.index.element(id);
                info.is_some_and(|info| is_one_of(types, info))
            };
            members
                .iter()
                .filter(|&&id| is_one(id))
                .filter_map(|&id| Some((id, self.meshes.get(&id)?.as_ref()?.aabb())))
                .collect()
        };
        let mut out = Vec::new();
        let mut stairs = of_type(&STAIRS);
        stairs.retain(|(id, _)| self.index.parts(*id).is_empty());
        if !stairs.is_empty() {
            let flights = of_type(&FLIGHTS);
            for (stair, bounds) in stairs {
                let around = bounds.inflate(SLACK);
                let is_inside = |part: &Aabb| {
                    around.contains_point(part.min) && around.contains_point(part.max)
                };
                let inside = flights.iter().filter(|(_, part)| is_inside(part));
                out.extend(inside.map(|&(part, _)| (stair, part)));
            }
        }
        if !self.without_host.is_empty() {
            let hosts: Vec<(EntityId, Aabb, [f64; 3])> = of_type(&HOSTS)
                .into_iter()
                .map(|(id, bounds)| (id, bounds.inflate(SLACK), self.moved(id)))
                .collect();
            let is_alone = |id| self.without_host.contains(&id) && self.index.host(id).is_none();
            for (door, bounds) in of_type(&DOORS).into_iter().filter(|&(id, _)| is_alone(id)) {
                let (centre, moved) = (bounds.center(), self.moved(door));
                for (host, around, by) in &hosts {
                    // Where the door was in this wall when the model was opened, if it was in it.
                    let before = std::array::from_fn(|k| centre[k] - moved[k] + by[k]);
                    if around.contains_point(centre) && around.contains_point(before) {
                        out.push((*host, door));
                    }
                }
            }
        }
        out
    }

    /// (v0.5.0, see "Parts") The entries that stand for `ids` in a clash or a picture, sorted and
    /// without repeats. An element with a mesh stands for itself. An element without one stands
    /// for the parts it aggregates that are elements, and a part without a mesh for its own parts,
    /// to any depth; a loop ends the walk. Entries that are not elements stand for nothing.
    fn stand_in(&mut self, ids: &[EntityId]) -> Vec<EntityId> {
        let mut seen: FxHashSet<EntityId> = FxHashSet::default();
        let mut level: Vec<EntityId> = ids
            .iter()
            .copied()
            .filter(|&id| self.is_element(id) && seen.insert(id))
            .collect();
        let mut out = Vec::new();
        while !level.is_empty() {
            self.ensure_meshes(&level);
            let mut next = Vec::new();
            for id in level {
                if matches!(self.meshes.get(&id), Some(Some(_))) {
                    out.push(id);
                    continue;
                }
                for &child in self.index.parts(id) {
                    if self.is_element(child) && seen.insert(child) {
                        next.push(child);
                    }
                }
            }
            level = next;
        }
        out.sort_unstable();
        out
    }

    /// Resolves every reference, failing on the first one that does not resolve.
    fn resolve_all(&self, references: &[String]) -> Result<Vec<EntityId>, CoreError> {
        references
            .iter()
            .map(|reference| {
                self.resolve(reference)
                    .ok_or_else(|| CoreError::Invalid(self.unresolved_message(reference)))
            })
            .collect()
    }
}

/// (v0.5.0) Whether it has one of these types, each of which stands for its group.
fn is_one_of(types: &[&str], info: &ElementInfo) -> bool {
    let mut types = types.iter();
    types.any(|ty| plumb_ifc::type_matches(ty, &info.ifc_type))
}

/// (v0.5.0) Whether rvt-rs wrote the model, be it just now or in an earlier `convert`: the header
/// names it as the program that made the file.
fn is_from_rvt_rs(file: &StepFile) -> bool {
    let mut names = file.header().iter().filter(|line| line.is("FILE_NAME"));
    names.any(|name| name.str_at(4).is_some_and(|by| by.starts_with("rvt-rs")))
}

/// (v0.4.2) True exactly when a limit is given and it is below `total`: the clash report's
/// `truncated`, which is the rule of `search_page` (`count > elements.len()`).
fn is_truncated(limit: Option<usize>, total: usize) -> bool {
    matches!(limit, Some(limit) if limit < total)
}

/// (v0.5.0) The region to frame for a picture of a clash between two elements with these boxes: the
/// intersection of the pair of boxes that overlap most, or the box between the two nearest ones,
/// with room around it.
fn meeting_place(a: &[Aabb], b: &[Aabb]) -> Aabb {
    let smallest_extent = |b: &Aabb| b.size().into_iter().fold(f64::INFINITY, f64::min);
    let mut best: Option<(f64, Aabb)> = None;
    for x in a {
        for y in b {
            let common = x.intersection(y);
            // How far they overlap, or minus how far they are apart.
            let depth = if common.is_empty() {
                -x.distance(y)
            } else {
                smallest_extent(&common)
            };
            if best.is_none_or(|(most, _)| depth > most) {
                best = Some((depth, common));
            }
        }
    }
    let mut place = best.map_or_else(Aabb::empty, |(_, place)| place);
    // On an axis where the two are apart, the intersection is the gap, turned around.
    for i in 0..3 {
        if place.min[i] > place.max[i] {
            std::mem::swap(&mut place.min[i], &mut place.max[i]);
        }
    }
    let largest = place.size().into_iter().fold(0.0, f64::max);
    place.inflate((largest / 2.0).max(CLASH_MARGIN))
}

/// True for one or more ASCII digits and nothing else.
fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// The text after an ASCII case-insensitive `eid:` prefix, if `text` has one.
fn strip_eid_prefix(text: &str) -> Option<&str> {
    let head = text.get(..4)?;
    head.eq_ignore_ascii_case("eid:").then(|| &text[4..])
}

/// Builds the row of an index entry, with the name of its storey.
fn make_row(index: &IfcIndex, info: &ElementInfo) -> ElementRow {
    let storey = index.storey_name(info).map(str::to_owned);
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

/// Whether two paths lead to the same file (v0.5.0): equal paths, paths that the system resolves to
/// the same one, or on unix two names of one file (hard links).
fn same_file(a: &Path, b: &Path) -> bool {
    let resolved = |path: &Path| std::fs::canonicalize(path).ok();
    a == b || resolved(a).is_some_and(|a| Some(a) == resolved(b)) || same_inode(a, b)
}

#[cfg(unix)]
fn same_inode(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let of = |path: &Path| std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
    of(a).is_some_and(|a| Some(a) == of(b))
}

#[cfg(not(unix))]
fn same_inode(_a: &Path, _b: &Path) -> bool {
    false
}
