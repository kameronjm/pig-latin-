#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-step: STEP Part 21 (ISO 10303-21) parser and writer.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-step". Stub: bodies are `todo!()`.

use rustc_hash::FxHashMap;

/// Numeric id of a STEP instance (`#12` -> 12).
pub type EntityId = u64;

/// One parameter value of a STEP instance.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `$`
    Null,
    /// `*`
    Derived,
    /// `12`, `-3`, `+7`
    Integer(i64),
    /// `1.5`, `1.E-05`, `.5`
    Real(f64),
    /// `'text'`, decoded
    String(String),
    /// `.ELEMENT.`, uppercase without dots; booleans are Enum("T") / Enum("F")
    Enum(String),
    /// `#12`
    Ref(EntityId),
    /// `"0FF"`, the text between the quotes
    Binary(String),
    /// `( ... )`
    List(Vec<Value>),
    /// `NAME(param)`, name uppercase
    Typed(String, Box<Value>),
}

impl Value {
    /// The id if this is a `Ref`.
    pub fn as_ref_id(&self) -> Option<EntityId> {
        todo!()
    }

    /// `Real`, or `Integer` as f64; looks through `Typed`.
    pub fn as_f64(&self) -> Option<f64> {
        todo!()
    }

    /// `Integer`; looks through `Typed`.
    pub fn as_i64(&self) -> Option<i64> {
        todo!()
    }

    /// `String`; looks through `Typed`.
    pub fn as_str(&self) -> Option<&str> {
        todo!()
    }

    /// `Enum`; looks through `Typed`.
    pub fn as_enum(&self) -> Option<&str> {
        todo!()
    }

    /// Enum "T" -> true, "F" -> false; looks through `Typed`.
    pub fn as_bool(&self) -> Option<bool> {
        todo!()
    }

    /// `List` (does not look through `Typed`).
    pub fn as_list(&self) -> Option<&[Value]> {
        todo!()
    }

    /// True for `Null` or `Derived`.
    pub fn is_null(&self) -> bool {
        todo!()
    }
}

/// One STEP instance (or a header entity when `id` is 0).
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Instance id; 0 for header entities.
    pub id: EntityId,
    /// Uppercase type name, e.g. "IFCWALL".
    pub type_name: String,
    /// Arguments of the first (or only) part.
    pub args: Vec<Value>,
    /// Complex instances only: the parts after the first.
    pub extra_parts: Vec<(String, Vec<Value>)>,
}

impl Entity {
    /// Creates an entity; uppercases `type_name`; `extra_parts` is empty.
    pub fn new(id: EntityId, type_name: &str, args: Vec<Value>) -> Entity {
        todo!()
    }

    /// Argument `i`, if present.
    pub fn arg(&self, i: usize) -> Option<&Value> {
        todo!()
    }

    /// Argument `i` as a reference id.
    pub fn ref_at(&self, i: usize) -> Option<EntityId> {
        todo!()
    }

    /// Argument `i` as f64.
    pub fn f64_at(&self, i: usize) -> Option<f64> {
        todo!()
    }

    /// Argument `i` as a string.
    pub fn str_at(&self, i: usize) -> Option<&str> {
        todo!()
    }

    /// Argument `i` as a list.
    pub fn list_at(&self, i: usize) -> Option<&[Value]> {
        todo!()
    }

    /// ASCII case-insensitive comparison with `type_name`.
    pub fn is(&self, type_name: &str) -> bool {
        todo!()
    }

    /// Every `Ref` in args then extra_parts, depth-first, in order, duplicates kept.
    pub fn refs(&self) -> Vec<EntityId> {
        todo!()
    }
}

/// Errors from parsing, inserting and I/O.
#[derive(Debug, thiserror::Error)]
pub enum StepError {
    /// Syntax error; `line` is the 1-based line where the instance starts.
    #[error("line {line}: {msg}")]
    Parse { line: usize, msg: String },
    /// An instance id appears twice.
    #[error("duplicate entity id #{0}")]
    DuplicateId(EntityId),
    /// File read or write failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// An in-memory STEP file: a header plus data instances in insertion order.
#[derive(Debug, Clone, Default)]
pub struct StepFile {
    header: Vec<Entity>,
    entities: Vec<Entity>,
    index: FxHashMap<EntityId, usize>,
    next_id: EntityId,
}

impl PartialEq for StepFile {
    /// Equal iff `header()` is equal and `iter()` yields equal entities in the same order.
    fn eq(&self, other: &StepFile) -> bool {
        todo!()
    }
}

impl StepFile {
    /// Empty file with the standard three-entity header for `schema`.
    pub fn new(schema: &str) -> StepFile {
        todo!()
    }

    /// Parses STEP Part 21 bytes.
    pub fn parse(input: &[u8]) -> Result<StepFile, StepError> {
        todo!()
    }

    /// Reads and parses a file.
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<StepFile, StepError> {
        todo!()
    }

    /// Header entities (id 0) in file order.
    pub fn header(&self) -> &[Entity] {
        todo!()
    }

    /// First string of `FILE_SCHEMA`, uppercased.
    pub fn schema(&self) -> Option<String> {
        todo!()
    }

    /// Number of DATA entities.
    pub fn len(&self) -> usize {
        todo!()
    }

    /// True if there are no DATA entities.
    pub fn is_empty(&self) -> bool {
        todo!()
    }

    /// Data entity with this id.
    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        todo!()
    }

    /// Mutable data entity with this id. Callers must not change `id`.
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        todo!()
    }

    /// True if a data entity has this id.
    pub fn contains(&self, id: EntityId) -> bool {
        todo!()
    }

    /// DATA entities in insertion order (file order first).
    #[allow(unreachable_code)]
    pub fn iter(&self) -> impl Iterator<Item = &Entity> + '_ {
        todo!();
        std::iter::empty()
    }

    /// Entities whose type equals `type_name` ASCII-case-insensitively, in `iter()` order.
    pub fn of_type(&self, type_name: &str) -> Vec<&Entity> {
        todo!()
    }

    /// Largest id currently present (0 if none).
    pub fn max_id(&self) -> EntityId {
        todo!()
    }

    /// 1 + the largest id ever present (1 for an empty file).
    pub fn next_id(&self) -> EntityId {
        todo!()
    }

    /// Inserts an entity; errors on a duplicate id or id 0.
    pub fn insert(&mut self, entity: Entity) -> Result<(), StepError> {
        todo!()
    }

    /// Creates an entity with `next_id()` and returns its id.
    pub fn add(&mut self, type_name: &str, args: Vec<Value>) -> EntityId {
        todo!()
    }

    /// Removes a data entity and returns it.
    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        todo!()
    }

    /// Replaces an entity with the same id in place; inserts it at the end if the id is new.
    pub fn replace(&mut self, entity: Entity) -> Option<Entity> {
        todo!()
    }

    /// Map from each referenced id to the ids of entities referencing it, in `iter()` order.
    pub fn inverse_refs(&self) -> rustc_hash::FxHashMap<EntityId, Vec<EntityId>> {
        todo!()
    }

    /// Writes the file in STEP Part 21 form.
    pub fn write_to<W: std::io::Write>(&self, w: &mut W) -> std::io::Result<()> {
        todo!()
    }

    /// The file as a STEP Part 21 string.
    pub fn to_step_string(&self) -> String {
        todo!()
    }

    /// Writes the file to `path`.
    pub fn write(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        todo!()
    }
}

/// Formats an f64 as a STEP real (`1.`, `0.1`, `1.E-5`); NaN and infinities become `0.`.
pub fn format_real(x: f64) -> String {
    todo!()
}

/// Encodes a string as a full STEP literal including quotes.
pub fn encode_string(s: &str) -> String {
    todo!()
}

/// Decodes the body of a STEP string literal (without the quotes).
pub fn decode_string(raw: &str) -> String {
    todo!()
}
