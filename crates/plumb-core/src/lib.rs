#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-core: Session tying the plumb crates together. Specified in v0.2 of the architecture doc.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-core: the Session (v0.2)". Stub: bodies are `todo!()`.

pub use plumb_clash::ClashKind;
pub use plumb_edit::{Changeset, EditOp, PropertyValue};
pub use plumb_ifc::{
    ElementInfo, IfcIndex, PropValue, PropertyFilter, PropertySet, Query, StoreyInfo,
};
pub use plumb_math::{Aabb, Mesh};
pub use plumb_render::{Image, View};
use plumb_step::{EntityId, StepFile};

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

/// An open IFC model with its index, geometry cache, edit history and file path.
pub struct Session {
    path: Option<std::path::PathBuf>,
    editor: plumb_edit::Editor,
    index: IfcIndex,
    meshes: rustc_hash::FxHashMap<EntityId, Option<Mesh>>,
}

impl Session {
    /// Reads and parses the IFC file at `path`, and remembers the path.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Session, CoreError> {
        todo!()
    }

    /// Parses an IFC file from bytes. `path()` is `None`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Session, CoreError> {
        todo!()
    }

    /// Wraps an already parsed file. `path()` is `None`.
    pub fn from_file(file: StepFile) -> Session {
        todo!()
    }

    /// The path the session was opened from, if any.
    pub fn path(&self) -> Option<&std::path::Path> {
        todo!()
    }

    /// The current (edited) STEP file.
    pub fn file(&self) -> &StepFile {
        todo!()
    }

    /// The element index of the current file.
    pub fn index(&self) -> &IfcIndex {
        todo!()
    }

    /// Resolves an element reference: `#<digits>`, `<digits>` or a GlobalId. `None` if it does not resolve.
    pub fn resolve(&self, reference: &str) -> Option<EntityId> {
        todo!()
    }

    /// The row of an element or spatial entry; `None` if the id is neither.
    pub fn row(&self, id: EntityId) -> Option<ElementRow> {
        todo!()
    }

    /// Elements matching `query`, as rows, in index order.
    pub fn search(&self, query: &Query) -> Vec<ElementRow> {
        todo!()
    }

    /// Full detail of an element; `None` if it has no row. Computes its mesh bounds.
    pub fn details(&mut self, id: EntityId) -> Option<ElementDetails> {
        todo!()
    }

    /// The mesh of an element, cached until the next edit; `None` if it has no geometry or fails.
    pub fn mesh(&mut self, id: EntityId) -> Option<&Mesh> {
        todo!()
    }

    /// Union of the AABBs of the meshes of all elements, metres; `None` if there are none.
    pub fn bounds(&mut self) -> Option<Aabb> {
        todo!()
    }

    /// Model overview.
    pub fn summary(&mut self) -> ModelSummary {
        todo!()
    }

    /// Runs a clash test described by `spec`.
    pub fn clash(&mut self, spec: &ClashSpec) -> ClashReport {
        todo!()
    }

    /// Renders the model as an image. `CoreError::Invalid` for a bad view, size or reference.
    pub fn render(&mut self, spec: &RenderSpec) -> Result<Image, CoreError> {
        todo!()
    }

    /// Applies edit operations atomically and returns the changeset.
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, CoreError> {
        todo!()
    }

    /// Undoes the last edit; `None` if there is nothing to undo.
    pub fn undo(&mut self) -> Option<Changeset> {
        todo!()
    }

    /// Redoes the last undone edit; `None` if there is nothing to redo.
    pub fn redo(&mut self) -> Option<Changeset> {
        todo!()
    }

    /// Number of edits that can be undone.
    pub fn undo_depth(&self) -> usize {
        todo!()
    }

    /// Number of edits that can be redone.
    pub fn redo_depth(&self) -> usize {
        todo!()
    }

    /// Writes the current file to `path`. Does not change `path()`.
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<(), CoreError> {
        todo!()
    }
}

/// The MCP tool handler: four tools over one open Session.
pub struct PlumbTools {
    session: Session,
}

impl PlumbTools {
    /// Wraps an open session.
    pub fn new(session: Session) -> PlumbTools {
        todo!()
    }

    /// Shared access to the session.
    pub fn session(&self) -> &Session {
        todo!()
    }

    /// Mutable access to the session.
    pub fn session_mut(&mut self) -> &mut Session {
        todo!()
    }
}

/// JSON Schema of a `plumb_ifc::Query` argument.
fn query_schema() -> serde_json::Value {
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
                "description": "Element name to match."
            },
            "global_ids": {
                "type": "array",
                "items": { "type": "string" },
                "description": "IFC GlobalIds to match."
            },
            "storey": {
                "type": "string",
                "description": "Name of the containing storey to match."
            },
            "property": {
                "type": "object",
                "description": "Property to match. Its name is required; pset and value are optional.",
                "properties": {
                    "pset": {
                        "type": "string",
                        "description": "Property set name to match."
                    },
                    "name": {
                        "type": "string",
                        "description": "Property name to match."
                    },
                    "value": {
                        "type": "string",
                        "description": "Property value to match, as text."
                    }
                },
                "required": ["name"]
            },
            "limit": {
                "type": "integer",
                "minimum": 0,
                "description": "Maximum number of elements returned."
            }
        }
    })
}

/// JSON Schema of an element reference: `#<id>`, a bare id, or a GlobalId.
fn element_ref_schema(description: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "string",
        "description": description
    })
}

impl plumb_mcp::ToolHandler for PlumbTools {
    /// Name reported in serverInfo.
    fn server_name(&self) -> String {
        "plumb".to_string()
    }

    /// Version reported in serverInfo.
    fn server_version(&self) -> String {
        "0.1.0".to_string()
    }

    /// Instructions returned from `initialize`: one open IFC model and how the four tools relate.
    fn instructions(&self) -> Option<String> {
        todo!()
    }

    /// The four tools: query, clash, render and edit.
    fn tools(&self) -> Vec<plumb_mcp::ToolDef> {
        vec![
            plumb_mcp::ToolDef {
                name: "query".to_string(),
                description: "Summarise the open IFC model, look up one element in detail, or search for elements.".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "description": "Give nothing for the model summary, element for one element, or filter to search. Do not give both element and filter.",
                    "properties": {
                        "element": element_ref_schema(
                            "Element reference: \"#<id>\", a bare id, or an IFC GlobalId. Returns the element's details."
                        ),
                        "filter": query_schema(),
                        "properties": {
                            "type": "boolean",
                            "default": false,
                            "description": "When true, each element in a filter result includes its property sets."
                        }
                    },
                    "additionalProperties": false
                }),
            },
            plumb_mcp::ToolDef {
                name: "clash".to_string(),
                description: "Find hard clashes and clearance violations between two sets of elements in the open model.".to_string(),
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
                            "description": "Tolerance in metres."
                        },
                        "clearance": {
                            "type": "number",
                            "minimum": 0,
                            "description": "Clearance distance in metres. Omit it to test hard clashes only."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 0,
                            "default": 100,
                            "description": "Maximum number of clashes returned; the total is still reported."
                        }
                    },
                    "additionalProperties": false
                }),
            },
            plumb_mcp::ToolDef {
                name: "render".to_string(),
                description: "Render the open model to a PNG image from a chosen view, with optional highlighting and focus.".to_string(),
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
                                "Element reference: \"#<id>\", a bare id, or an IFC GlobalId."
                            ),
                            "description": "Elements to draw highlighted in red."
                        },
                        "focus": {
                            "type": "array",
                            "items": element_ref_schema(
                                "Element reference: \"#<id>\", a bare id, or an IFC GlobalId."
                            ),
                            "description": "Elements to frame the camera on. Empty means the whole model."
                        },
                        "dim_others": {
                            "type": "boolean",
                            "description": "Whether elements other than the highlighted ones are dimmed. Defaults to true when highlight is non-empty."
                        }
                    },
                    "additionalProperties": false
                }),
            },
            plumb_mcp::ToolDef {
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
                                        "description": "Instance id of the element to edit."
                                    },
                                    "value": {
                                        "description": "New value for set_name, set_description, set_object_type, set_tag, or set_property. A string or null for the set_* text ops."
                                    },
                                    "delta": {
                                        "type": "array",
                                        "items": { "type": "number" },
                                        "minItems": 3,
                                        "maxItems": 3,
                                        "description": "Translation [x, y, z] in model units, in the element's parent frame, for move."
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
                            "description": "File path to write the current model to."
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

    /// Runs a tool by name.
    fn call(&mut self, name: &str, arguments: serde_json::Value) -> plumb_mcp::ToolResult {
        todo!()
    }
}
