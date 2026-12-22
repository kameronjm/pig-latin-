//! `PlumbTools`: the MCP tool handler with four tools (query, clash, render, edit) over one
//! open `Session`. Every tool returns its JSON as one text item; bad arguments are errors.

use crate::{Changeset, ClashSpec, EditOp, Image, Query, RenderSpec, Session};
use base64::Engine as _;
use plumb_mcp::{Content, ToolDef, ToolHandler, ToolResult};
use plumb_step::EntityId;
use rustc_hash::FxHashSet;
use serde::Serialize;
use serde_json::Value;

/// Default maximum number of elements returned by a `query` filter.
const DEFAULT_QUERY_LIMIT: usize = 100;
/// Default maximum number of clashes returned by the `clash` tool.
const DEFAULT_CLASH_LIMIT: usize = 100;
/// (v0.5.0) How many placements are followed upwards: in a broken file they can go in a circle.
const MAX_PLACEMENTS: usize = 1000;
/// Name reported in serverInfo, shared by `PlumbTools` and `LoadingTools`.
pub(crate) const SERVER_NAME: &str = "plumb";
/// Version reported in serverInfo, shared by `PlumbTools` and `LoadingTools`.
pub(crate) const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Instructions returned from `initialize`.
pub(crate) const INSTRUCTIONS: &str =
    "This server holds one open IFC building model, read from a Revit \
file (.rvt, .rfa) or an IFC file. Use query to summarise the model, look up one element by \
reference, or search for elements by type, name, storey, GlobalId or property. An element can be \
referenced by #id, a bare id, a GlobalId or, for Revit models, eid:<ElementId>. Use clash to find \
hard clashes and clearance violations between two sets of elements. Use render to draw the model \
as a PNG from a view, optionally highlighting and focusing elements. Use edit to apply edit \
operations, undo or redo the last edit, or save the model to a file. Edits stay in memory until \
saved, and are saved as IFC, never as a Revit file; edits return a preview image unless preview \
is false. A large model may take minutes to open; while it is still loading, a tool says so, and \
the tool should be called again. An element with box_shape true is drawn as its bounding box, \
because rvt-rs could not decode its Revit shape, so a clash with it is possible, not certain. \
Hints in a reply say why a question found nothing.";

/// The MCP tool handler: four tools over one open Session.
pub struct PlumbTools {
    session: Session,
    /// (v0.5.0) Whether the `edit` tool has changed the model since it was opened or last saved.
    changed: bool,
    /// (v0.5.0) What the operations of each transaction name, the undone ones last, so that the
    /// picture of an undo or a redo shows the elements that the edit named.
    named: Vec<Vec<EntityId>>,
}

impl PlumbTools {
    /// Wraps an open session.
    pub fn new(session: Session) -> PlumbTools {
        PlumbTools {
            session,
            changed: false,
            named: Vec::new(),
        }
    }

    /// Shared access to the session.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Mutable access to the session.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// (v0.5.0) True when edits would be lost with the model. A model whose edits are all undone
    /// has nothing to lose.
    pub(crate) fn has_unsaved_edits(&self) -> bool {
        self.changed && self.session.undo_depth() > 0
    }
}

impl ToolHandler for PlumbTools {
    /// Name reported in serverInfo.
    fn server_name(&self) -> String {
        SERVER_NAME.to_string()
    }

    /// Version reported in serverInfo.
    fn server_version(&self) -> String {
        SERVER_VERSION.to_string()
    }

    /// Instructions returned from `initialize`: one open IFC model and how the four tools relate.
    fn instructions(&self) -> Option<String> {
        Some(INSTRUCTIONS.to_string())
    }

    /// The four tools: query, clash, render and edit.
    fn tools(&self) -> Vec<ToolDef> {
        tool_defs()
    }

    /// Runs a tool by name.
    fn call(&mut self, name: &str, arguments: Value) -> ToolResult {
        if !arguments.is_object() {
            return ToolResult::error("tool arguments must be a JSON object");
        }
        // (v0.4.3) The top-level keys of `query` and `edit` are checked before anything else.
        if let Some(allowed) = takes_keys(name) {
            let unknown = arguments
                .as_object()
                .and_then(|object| object.keys().find(|key| !allowed.contains(&key.as_str())));
            if let Some(key) = unknown {
                if name == "query" && FILTER_KEYS.contains(&key.as_str()) {
                    return ToolResult::error(format!(
                        "unknown argument '{key}' for query; it belongs inside filter."
                    ));
                }
                return ToolResult::error(format!(
                    "unknown argument '{key}' for {name}; it takes {}.",
                    phrase_list(allowed)
                ));
            }
        }
        match name {
            "query" => self.tool_query(&arguments),
            "clash" => self.tool_clash(&arguments),
            "render" => self.tool_render(&arguments),
            "edit" => self.tool_edit(&arguments),
            other => ToolResult::error(format!("unknown tool '{other}'")),
        }
    }
}

/// (v0.4.3) The top-level keys that `query` and `edit` take; `None` for any other tool.
fn takes_keys(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "query" => Some(&["element", "filter", "properties", "bounds"]),
        "edit" => Some(&["ops", "undo", "redo", "save", "preview"]),
        _ => None,
    }
}

/// (v0.5.0) The keys of a `Query` that `query` takes only inside `filter`.
const FILTER_KEYS: [&str; 7] = [
    "types",
    "name",
    "global_ids",
    "storey",
    "description",
    "property",
    "limit",
];

/// (v0.4.3) Joins words as an English list: `a`, `a and b`, `a, b and c`.
fn phrase_list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

impl PlumbTools {
    /// `query`: the model summary, one element's details, or a filtered element list.
    fn tool_query(&mut self, arguments: &Value) -> ToolResult {
        let element = present(arguments, "element");
        let filter = present(arguments, "filter");
        match (element, filter) {
            (Some(_), Some(_)) => ToolResult::error("give either element or filter, not both"),
            (Some(reference), None) => self.query_element(reference),
            (None, Some(filter)) => self.query_filter(filter, arguments),
            (None, None) => json_result(&self.session.summary()),
        }
    }

    fn query_element(&mut self, reference: &Value) -> ToolResult {
        let Some(text) = reference.as_str() else {
            return ToolResult::error("element must be a string reference");
        };
        let Some(id) = self.session.resolve(text) else {
            return ToolResult::error(self.session.unresolved_message(text));
        };
        match self.session.details(id) {
            Some(details) => json_result(&details),
            None => ToolResult::error(format!("element '{text}' has no row")),
        }
    }

    fn query_filter(&mut self, filter: &Value, arguments: &Value) -> ToolResult {
        let mut query: Query = match serde_json::from_value(filter.clone()) {
            Ok(query) => query,
            Err(e) => return ToolResult::error(format!("invalid filter: {e}")),
        };
        let with_properties = match present(arguments, "properties") {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return ToolResult::error("properties must be a boolean"),
        };
        let with_bounds = match present(arguments, "bounds") {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return ToolResult::error("bounds must be a boolean"),
        };
        // (v0.4.2) The page of Session::search_page: `count` and `truncated` are of every match,
        // `elements` is the first `limit` of them (default DEFAULT_QUERY_LIMIT).
        query.limit = Some(query.limit.unwrap_or(DEFAULT_QUERY_LIMIT));
        let page = self.session.search_page(&query);

        let mut elements = Vec::with_capacity(page.elements.len());
        for row in &page.elements {
            let mut value = match serde_json::to_value(row) {
                Ok(value) => value,
                Err(e) => return ToolResult::error(format!("cannot encode row: {e}")),
            };
            if with_properties {
                let sets = self
                    .session
                    .index()
                    .property_sets(self.session.file(), row.id);
                if let Some(object) = value.as_object_mut() {
                    let encoded = serde_json::to_value(&sets).unwrap_or(Value::Null);
                    object.insert("property_sets".to_string(), encoded);
                }
            }
            if with_bounds {
                let bounds = self
                    .session
                    .shown_bounds(row.id)
                    .0
                    .map(crate::rounded::aabb);
                if let Some(object) = value.as_object_mut() {
                    let encoded = serde_json::to_value(bounds).unwrap_or(Value::Null);
                    object.insert("bounds".to_string(), encoded);
                }
            }
            elements.push(value);
        }
        json_result(&FilterReply {
            count: page.count,
            truncated: page.truncated,
            elements,
            hints: page.hints.into_iter().chain(self.partial_hint()).collect(),
        })
    }

    /// (v0.5.0) The hint of a model that is not all there: "0 clashes" is no all-clear then. The
    /// client has no stderr, where plumb-cli says it.
    fn partial_hint(&self) -> Option<String> {
        let partial = self.session.source().is_some_and(|source| source.partial);
        partial.then(|| {
            "Only a part of the Revit file could be read, so elements may be missing or wrong. \
             The notes of its source say why: call query without arguments."
                .to_string()
        })
    }

    /// `clash`: a clash report for the two element sets.
    fn tool_clash(&mut self, arguments: &Value) -> ToolResult {
        let mut spec: ClashSpec = match serde_json::from_value(arguments.clone()) {
            Ok(spec) => spec,
            Err(e) => return ToolResult::error(format!("invalid clash arguments: {e}")),
        };
        if !spec.tolerance.is_finite() || spec.tolerance < 0.0 {
            return ToolResult::error("tolerance must be a finite number of metres, 0 or more");
        }
        if let Some(clearance) = spec.clearance {
            if !clearance.is_finite() || clearance < 0.0 {
                return ToolResult::error("clearance must be a finite number of metres, 0 or more");
            }
        }
        if spec.limit.is_none() {
            spec.limit = Some(DEFAULT_CLASH_LIMIT);
        }
        let mut report = self.session.clash(&spec);
        report.hints.extend(self.partial_hint());
        json_result(&report)
    }

    /// `render`: a PNG image and a one-line summary.
    fn tool_render(&mut self, arguments: &Value) -> ToolResult {
        let spec: RenderSpec = match serde_json::from_value(arguments.clone()) {
            Ok(spec) => spec,
            Err(e) => return ToolResult::error(format!("invalid render arguments: {e}")),
        };
        match self.session.render_detailed(&spec) {
            Ok(rendered) => {
                let summary = format!(
                    "{} {}x{}, {} elements, {} highlighted",
                    rendered.view,
                    rendered.image.width,
                    rendered.image.height,
                    rendered.elements,
                    rendered.highlighted
                );
                ToolResult {
                    content: vec![image_content(&rendered.image), Content::Text(summary)],
                    is_error: false,
                }
            }
            Err(e) => ToolResult::error(e.to_string()),
        }
    }

    /// `edit`: exactly one of ops, undo, redo or save.
    fn tool_edit(&mut self, arguments: &Value) -> ToolResult {
        let ops = present(arguments, "ops");
        let undo = present(arguments, "undo");
        let redo = present(arguments, "redo");
        let save = present(arguments, "save");
        let given = [ops, undo, redo, save]
            .iter()
            .filter(|value| value.is_some())
            .count();
        if given != 1 {
            return ToolResult::error("give exactly one of ops, undo, redo or save");
        }
        let preview = match present(arguments, "preview") {
            None => true,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return ToolResult::error("preview must be a boolean"),
        };

        if let Some(ops) = ops {
            return self.edit_ops(ops, preview);
        }
        if let Some(flag) = undo.or(redo) {
            if flag != &Value::Bool(true) {
                return ToolResult::error("undo and redo must be true");
            }
            let (outcome, empty_message) = if undo.is_some() {
                (self.session.undo(), "nothing to undo")
            } else {
                (self.session.redo(), "nothing to redo")
            };
            return match outcome {
                Some(changeset) => {
                    // The first of the undone transactions, or the last of the others.
                    let at = self.session.undo_depth() - usize::from(redo.is_some());
                    let named = self.named.get(at).cloned().unwrap_or_default();
                    self.edit_result(&changeset, &named, preview, Vec::new())
                }
                None => ToolResult::error(empty_message),
            };
        }
        if let Some(path) = save {
            return self.edit_save(path);
        }
        ToolResult::error("give exactly one of ops, undo, redo or save")
    }

    /// Applies the `ops` array as one transaction.
    fn edit_ops(&mut self, ops_value: &Value, preview: bool) -> ToolResult {
        let ops: Vec<EditOp> = match serde_json::from_value(ops_value.clone()) {
            Ok(ops) => ops,
            Err(e) => return ToolResult::error(format!("invalid ops: {e}")),
        };
        let before = self.session.belongings();
        let named = self.named_by(&ops);
        let changeset = match self.session.apply(&ops) {
            Ok(changeset) => changeset,
            Err(e) => return ToolResult::error(e.to_string()),
        };
        let hints = self.session.left_behind(&before);
        if !changeset_is_empty(&changeset) {
            // This is the last transaction now; the undone ones are gone.
            let earlier = self.session.undo_depth().saturating_sub(1);
            self.named.resize(earlier, Vec::new());
            self.named.push(named.clone());
        }
        self.edit_result(&changeset, &named, preview, hints)
    }

    /// (v0.5.0) What the operations name, and for an opening also the element that it is in: its
    /// shape changes. To be asked before the edit, because a delete takes the relation along.
    fn named_by(&self, ops: &[EditOp]) -> Vec<EntityId> {
        let named: FxHashSet<EntityId> = ops.iter().map(op_id).collect();
        let voids = self.session.file().of_type("IFCRELVOIDSELEMENT");
        let hosts = voids.iter().filter_map(|rel| {
            let (host, opening) = (rel.ref_at(4)?, rel.ref_at(5)?);
            named.contains(&opening).then_some(host)
        });
        named.iter().copied().chain(hosts).collect()
    }

    /// Writes the model to a file and reports the size written.
    fn edit_save(&mut self, path_value: &Value) -> ToolResult {
        let Some(path) = path_value.as_str() else {
            return ToolResult::error("save must be a file path string");
        };
        if crate::is_stdout_path(path) {
            // (v0.5.0) The model would end up between the answers.
            return ToolResult::error(
                "save needs the path of a file: the standard output carries the answers of this server",
            );
        }
        // (v0.4.2) `bytes` is the number of bytes written, as `Session::save` counts them.
        match self.session.save(path) {
            Ok(bytes) => {
                self.changed = false;
                json_result(&SaveReply {
                    saved: path,
                    bytes,
                    hints: self.partial_hint().into_iter().collect(),
                })
            }
            // (v0.5.0) The same words as plumb-cli's save error.
            Err(e) => ToolResult::error(format!("cannot write '{path}': {e}")),
        }
    }

    /// The reply of an ops, undo or redo: the changeset, the depths and an optional preview.
    fn edit_result(
        &mut self,
        changeset: &Changeset,
        named: &[EntityId],
        preview: bool,
        hints: Vec<String>,
    ) -> ToolResult {
        self.changed |= !changeset_is_empty(changeset);
        let reply = EditReply {
            changeset,
            undo_depth: self.session.undo_depth(),
            redo_depth: self.session.redo_depth(),
            hints,
        };
        let mut content = Vec::new();
        match serde_json::to_string(&reply) {
            Ok(text) => content.push(Content::Text(text)),
            Err(e) => return ToolResult::error(format!("cannot encode result: {e}")),
        }
        // (v0.4.2) An empty changeset (a no-op transaction) previews nothing.
        if preview && !changeset_is_empty(changeset) {
            let ids = self.touched(changeset, named);
            if let Some(image) = self.preview_image(&ids) {
                content.push(image);
            }
        }
        ToolResult {
            content,
            is_error: false,
        }
    }

    /// An iso image highlighting and focusing the given elements that have geometry.
    fn preview_image(&mut self, ids: &[EntityId]) -> Option<Content> {
        let shown: Vec<EntityId> = ids
            .iter()
            .copied()
            .filter(|&id| self.session.mesh(id).is_some())
            .collect();
        if shown.is_empty() {
            return None;
        }
        let references: Vec<String> = shown.iter().map(|id| format!("#{id}")).collect();
        let spec = RenderSpec {
            view: Some("iso".to_string()),
            width: None,
            height: None,
            highlight: references.clone(),
            focus: references,
            dim_others: None,
            clash: None,
        };
        let rendered = self.session.render_detailed(&spec).ok()?;
        Some(image_content(&rendered.image))
    }

    /// (v0.5.0) The elements that the picture of a change shows: those that its operations name,
    /// those that are new or changed themselves, and those that a changed placement moves.
    fn touched(&self, changeset: &Changeset, named: &[EntityId]) -> Vec<EntityId> {
        let ids = changeset.added.iter().chain(&changeset.modified);
        let changed: FxHashSet<EntityId> = ids.chain(named).copied().collect();
        let file = self.session.file();
        // Argument 5 of a product is its placement, argument 0 of that the one it is relative to.
        let moved = |id: EntityId| {
            let own = file.get(id).and_then(|product| product.ref_at(5));
            std::iter::successors(own, |&id| file.get(id)?.ref_at(0))
                .take(MAX_PLACEMENTS)
                .any(|id| changed.contains(&id))
        };
        let elements = self.session.index().elements().iter();
        elements
            .map(|info| info.id)
            .filter(|&id| self.session.is_element(id) && (changed.contains(&id) || moved(id)))
            .collect()
    }
}

/// Reply of `query` with a filter.
#[derive(Serialize)]
struct FilterReply {
    count: usize,
    truncated: bool,
    elements: Vec<Value>,
    /// (v0.5.0) The hints of the page; not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<String>,
}

/// Reply of `edit` with ops, undo or redo.
#[derive(Serialize)]
struct EditReply<'a> {
    changeset: &'a Changeset,
    undo_depth: usize,
    redo_depth: usize,
    /// (v0.5.0) What the edit left behind; not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<String>,
}

/// Reply of `edit` with save.
#[derive(Serialize)]
struct SaveReply<'a> {
    saved: &'a str,
    bytes: u64,
    /// (v0.5.0) That the file does not have the whole model; not serialized when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<String>,
}

/// An argument that is present and not null.
fn present<'a>(arguments: &'a Value, key: &str) -> Option<&'a Value> {
    arguments.get(key).filter(|value| !value.is_null())
}

/// (v0.4.2) True when a transaction changed nothing: no added, modified or removed ids.
fn changeset_is_empty(changeset: &Changeset) -> bool {
    changeset.added.is_empty() && changeset.modified.is_empty() && changeset.removed.is_empty()
}

/// The target of an edit operation.
fn op_id(op: &EditOp) -> EntityId {
    match op {
        EditOp::SetName { id, .. }
        | EditOp::SetDescription { id, .. }
        | EditOp::SetObjectType { id, .. }
        | EditOp::SetTag { id, .. }
        | EditOp::Move { id, .. }
        | EditOp::SetProperty { id, .. }
        | EditOp::RemoveProperty { id, .. }
        | EditOp::Delete { id } => *id,
    }
}

/// Compact JSON as one text item, or an error item if encoding fails.
fn json_result<T: Serialize>(value: &T) -> ToolResult {
    match serde_json::to_string(value) {
        Ok(text) => ToolResult::text(text),
        Err(e) => ToolResult::error(format!("cannot encode result: {e}")),
    }
}

/// A PNG image item with standard base64.
fn image_content(image: &Image) -> Content {
    Content::Image {
        data_base64: base64::engine::general_purpose::STANDARD.encode(image.to_png()),
        mime_type: "image/png".to_string(),
    }
}

/// JSON Schema of a `plumb_ifc::Query` argument.
fn query_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "description": "Search filter. Absent or empty fields match everything.",
        "properties": {
            "types": {
                "type": "array",
                "items": { "type": "string" },
                "description": "IFC type names to match, e.g. \"IfcWall\" (subtypes included)."
            },
            "name": {
                "type": "string",
                "description": "Text that the element's name contains. Case does not matter."
            },
            "global_ids": {
                "type": "array",
                "items": { "type": "string" },
                "description": "IFC GlobalIds to match."
            },
            "storey": {
                "type": "string",
                "description": "Name of the element's storey, or a part of it when no storey has exactly this name. Case does not matter."
            },
            "description": {
                "type": "string",
                "description": "Text that the element's description contains. Case does not matter."
            },
            "property": {
                "type": "object",
                "description": "Property that the element has. Its name is required; pset and value are optional. Case does not matter.",
                "properties": {
                    "pset": {
                        "type": "string",
                        "description": "Name of the property set. Omit it to look in every set."
                    },
                    "name": {
                        "type": "string",
                        "description": "Name of the property."
                    },
                    "value": {
                        "type": "string",
                        "description": "Value as text: the whole text, a number, \"true\" or \"false\". Omit it to find every element that has the property. An empty text finds the elements that have no value for it."
                    }
                },
                "required": ["name"]
            },
            "limit": {
                "type": "integer",
                "minimum": 0,
                "description": "Maximum number of elements taken. query takes 100 when it is omitted, and still counts all of them."
            }
        }
    })
}

/// JSON Schema of an element reference: `#<id>`, a bare id, or a GlobalId.
fn element_ref_schema(description: &str) -> Value {
    serde_json::json!({
        "type": "string",
        "description": description
    })
}

/// The four tools (query, clash, render, edit), shared by `PlumbTools` and `LoadingTools`.
pub(crate) fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "query".to_string(),
            description: "Summarise the open model, look up one element in detail (type, storey, description, materials, size of a door or window and the wall it sits in, bounds, property sets), or search for elements. Property values are as in the file, in the model's own units; everything else is in metres.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "description": "Give nothing for the model summary, element for one element, or filter to search. Do not give both element and filter.",
                "properties": {
                    "element": element_ref_schema(
                        "Element reference: \"#<id>\", a bare id, an IFC GlobalId or, for a Revit model, \"eid:<ElementId>\". Returns the element's details."
                    ),
                    "filter": query_schema(),
                    "properties": {
                        "type": "boolean",
                        "default": false,
                        "description": "When true, each element in a filter result includes its property sets."
                    },
                    "bounds": {
                        "type": "boolean",
                        "default": false,
                        "description": "When true, each element in a filter result includes its bounding box in metres, min and max as [x, y, z] with z up."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "clash".to_string(),
            description: "Find hard clashes and clearance violations between two sets of elements in the open model. Clashes are listed worst first: hard clashes by overlap, the largest first, then clearance violations by distance, the closest first. The overlap of a hard clash is how deep it is: the narrowest width, in metres, of what the two elements have in common, or, for a pipe in a hole that is a little too narrow, the thickness of the ring that they share (0 for elements that only touch). At tolerance 0, elements that only touch are reported too; 0.01 leaves those out. Elements that belong together are not checked against each other: a door and its wall, an element and its parts, and what the file itself joins, such as a pipe and its fitting or two walls at a corner. A clash with an element whose box_shape is true is a possible clash, not a certain one, because that element is drawn as its bounding box.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "description": "Clash test: set a, optional set b, tolerance and clearance in metres, and a result limit.",
                "properties": {
                    "a": query_schema(),
                    "b": {
                        "type": "object",
                        "description": "Query for the second set. Omit it to test set a against itself.",
                        "properties": query_schema()["properties"].clone()
                    },
                    "tolerance": {
                        "type": "number",
                        "minimum": 0,
                        "default": 0,
                        "description": "Leave out hard clashes that are less than this many metres deep. It does not apply to clearance violations."
                    },
                    "clearance": {
                        "type": "number",
                        "minimum": 0,
                        "description": "Also report elements that do not touch but are closer than this many metres. Omit it to test hard clashes only."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 100,
                        "description": "Maximum number of clashes returned; the total is still reported, and truncated is true when some clashes were not returned."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "render".to_string(),
            description: "Render the open model to a PNG image from a chosen view, with optional highlighting and focus. To look at a clash, give its two elements as clash.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "description": "Render options. All properties are optional.",
                "properties": {
                    "view": {
                        "type": "string",
                        "default": "iso",
                        "description": "Camera view: \"top\", \"front\", \"right\" or \"iso\". Case-insensitive."
                    },
                    "width": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 4096,
                        "default": 800,
                        "description": "Image width in pixels."
                    },
                    "height": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 4096,
                        "default": 600,
                        "description": "Image height in pixels."
                    },
                    "highlight": {
                        "type": "array",
                        "items": element_ref_schema(
                            "Element reference: \"#<id>\", a bare id, an IFC GlobalId or, for a Revit model, \"eid:<ElementId>\"."
                        ),
                        "description": "Elements to draw in red. Where other elements hide them, they show through in a paler red."
                    },
                    "focus": {
                        "type": "array",
                        "items": element_ref_schema(
                            "Element reference: \"#<id>\", a bare id, an IFC GlobalId or, for a Revit model, \"eid:<ElementId>\"."
                        ),
                        "description": "Elements to frame the camera on. Empty means the whole model."
                    },
                    "clash": {
                        "type": "array",
                        "items": element_ref_schema(
                            "Element reference: \"#<id>\", a bare id, an IFC GlobalId or, for a Revit model, \"eid:<ElementId>\"."
                        ),
                        "minItems": 2,
                        "maxItems": 2,
                        "description": "Two elements that clash. The first is drawn in red and the second in blue, and the picture is framed on the place where they meet. Use it instead of highlight and focus."
                    },
                    "dim_others": {
                        "type": "boolean",
                        "description": "Whether the other elements are dimmed and highlighted ones show through them. Defaults to true when highlight is non-empty or clash is given."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "edit".to_string(),
            description: "Apply edit operations to the open model, undo or redo the last edit, or save the model to a file.".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "description": "Give exactly one of ops, undo, redo or save. Edits return a preview image unless preview is false.",
                "properties": {
                    "ops": {
                        "type": "array",
                        "description": "Edit operations, applied atomically as one transaction.",
                        "items": {
                            "type": "object",
                            "description": "One edit operation, tagged by op.",
                            "properties": {
                                "op": {
                                    "type": "string",
                                    "enum": [
                                        "set_name",
                                        "set_description",
                                        "set_object_type",
                                        "set_tag",
                                        "move",
                                        "set_property",
                                        "remove_property",
                                        "delete"
                                    ],
                                    "description": "Kind of edit."
                                },
                                "id": {
                                    "type": "integer",
                                    "minimum": 0,
                                    "description": "Id of the element to edit: the id that query returns."
                                },
                                "value": {
                                    "description": "New value. For set_name, set_description, set_object_type and set_tag: text, or null to clear it. For set_property: text, a number, true or false."
                                },
                                "delta": {
                                    "type": "array",
                                    "items": { "type": "number" },
                                    "minItems": 3,
                                    "maxItems": 3,
                                    "description": "For move: translation [x, y, z] in metres, along the axes of the model. What belongs to the element goes along (its openings with their doors and windows, its parts, ports and coverings; a storey takes what is on it), so do not move that as well. Nothing else moves."
                                },
                                "pset": {
                                    "type": "string",
                                    "description": "Property set name, for set_property and remove_property."
                                },
                                "name": {
                                    "type": "string",
                                    "description": "Property name, for set_property and remove_property."
                                }
                            },
                            "required": ["op", "id"],
                            "additionalProperties": false
                        }
                    },
                    "undo": {
                        "type": "boolean",
                        "description": "Set true to undo the last edit."
                    },
                    "redo": {
                        "type": "boolean",
                        "description": "Set true to redo the last undone edit."
                    },
                    "save": {
                        "type": "string",
                        "description": "File path to write the current model to, as IFC. A Revit file path (.rvt, .rfa, .rte, .rft) is refused."
                    },
                    "preview": {
                        "type": "boolean",
                        "default": true,
                        "description": "When true, an edit, undo or redo also returns an iso preview image of the affected elements."
                    }
                },
                "additionalProperties": false
            }),
        },
    ]
}
