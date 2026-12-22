#![forbid(unsafe_code)]
//! plumb-step: STEP Part 21 (ISO 10303-21) parser and writer.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-step".

use rustc_hash::FxHashMap;
use std::borrow::Cow;

mod codec;
mod parse;
mod table;
mod write;

pub use table::{NumberTable, MIN_TABLE_ROWS};

/// Numeric id of a STEP instance (`#12` -> 12).
pub type EntityId = u64;

/// Largest accepted entity id (`i64::MAX`). The parser rejects larger ids, and
/// `insert` and `insert_at` return an error for them, so `next_id()` never overflows.
pub const MAX_ENTITY_ID: EntityId = i64::MAX as u64;

/// One parameter value of a STEP instance.
#[derive(Debug, Clone)]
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
    /// `((1.,2.),(3.,4.),...)`: a long list of equally long rows of numbers (v0.5.0)
    Table(Box<NumberTable>),
}

impl PartialEq for Value {
    /// Equality by content: a `Table` equals the `List` of its rows (v0.5.0).
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) | (Value::Derived, Value::Derived) => true,
            (Value::Integer(a), Value::Integer(b)) => a == b,
            (Value::Real(a), Value::Real(b)) => a == b,
            (Value::String(a), Value::String(b))
            | (Value::Enum(a), Value::Enum(b))
            | (Value::Binary(a), Value::Binary(b)) => a == b,
            (Value::Ref(a), Value::Ref(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Typed(a, x), Value::Typed(b, y)) => a == b && x == y,
            (Value::Table(a), Value::Table(b)) => a == b,
            (Value::Table(table), Value::List(rows)) | (Value::List(rows), Value::Table(table)) => {
                table.equals_rows(rows)
            }
            _ => false,
        }
    }
}

/// The innermost value of a chain of `Typed` wrappers.
fn untyped(value: &Value) -> &Value {
    let mut v = value;
    while let Value::Typed(_, inner) = v {
        v = inner;
    }
    v
}

impl Value {
    /// The id if this is a `Ref`.
    pub fn as_ref_id(&self) -> Option<EntityId> {
        match self {
            Value::Ref(id) => Some(*id),
            _ => None,
        }
    }

    /// `Real`, or `Integer` as f64; looks through `Typed`.
    pub fn as_f64(&self) -> Option<f64> {
        match untyped(self) {
            Value::Real(x) => Some(*x),
            Value::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    /// `Integer`; looks through `Typed`.
    pub fn as_i64(&self) -> Option<i64> {
        match untyped(self) {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// `String`; looks through `Typed`.
    pub fn as_str(&self) -> Option<&str> {
        match untyped(self) {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// `Enum`; looks through `Typed`.
    pub fn as_enum(&self) -> Option<&str> {
        match untyped(self) {
            Value::Enum(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Enum "T" -> true, "F" -> false; looks through `Typed`.
    pub fn as_bool(&self) -> Option<bool> {
        match untyped(self) {
            Value::Enum(s) if s == "T" => Some(true),
            Value::Enum(s) if s == "F" => Some(false),
            _ => None,
        }
    }

    /// `List` (does not look through `Typed`).
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// The items of a `List`, or the rows of a `Table` each as a `List`; does not look through
    /// `Typed` (v0.5.0). Builds the rows, so read large tables through `as_table`.
    pub fn items(&self) -> Option<Cow<'_, [Value]>> {
        match self {
            Value::List(items) => Some(Cow::Borrowed(items)),
            Value::Table(table) => Some(Cow::Owned(table.to_rows())),
            _ => None,
        }
    }

    /// The table of a `Table` (does not look through `Typed`) (v0.5.0).
    pub fn as_table(&self) -> Option<&NumberTable> {
        match self {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    /// True for `Null` or `Derived`.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null | Value::Derived)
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
        Entity {
            id,
            type_name: type_name.to_ascii_uppercase(),
            args,
            extra_parts: Vec::new(),
        }
    }

    /// Argument `i`, if present.
    pub fn arg(&self, i: usize) -> Option<&Value> {
        self.args.get(i)
    }

    /// Argument `i` as a reference id.
    pub fn ref_at(&self, i: usize) -> Option<EntityId> {
        self.arg(i).and_then(Value::as_ref_id)
    }

    /// Argument `i` as f64.
    pub fn f64_at(&self, i: usize) -> Option<f64> {
        self.arg(i).and_then(Value::as_f64)
    }

    /// Argument `i` as a string.
    pub fn str_at(&self, i: usize) -> Option<&str> {
        self.arg(i).and_then(Value::as_str)
    }

    /// Argument `i` as a list.
    pub fn list_at(&self, i: usize) -> Option<&[Value]> {
        self.arg(i).and_then(Value::as_list)
    }

    /// ASCII case-insensitive comparison with `type_name`.
    pub fn is(&self, type_name: &str) -> bool {
        self.type_name.eq_ignore_ascii_case(type_name)
    }

    /// Every `Ref` in args then extra_parts, depth-first, in order, duplicates kept.
    pub fn refs(&self) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut stack: Vec<&Value> = self
            .args
            .iter()
            .chain(self.extra_parts.iter().flat_map(|(_, args)| args.iter()))
            .collect();
        stack.reverse();
        while let Some(value) = stack.pop() {
            match value {
                Value::Ref(id) => out.push(*id),
                Value::List(items) => stack.extend(items.iter().rev()),
                Value::Typed(_, inner) => stack.push(inner),
                _ => {}
            }
        }
        out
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
    /// Data entities in insertion order; `None` marks a removed slot.
    entities: Vec<Option<Entity>>,
    /// Entity id -> slot in `entities`, for live entities only.
    index: FxHashMap<EntityId, usize>,
    /// 1 + the largest id ever present (0 for a default-constructed file).
    next_id: EntityId,
}

impl PartialEq for StepFile {
    /// Equal iff `header()` is equal and `iter()` yields equal entities in the same order.
    fn eq(&self, other: &StepFile) -> bool {
        self.header == other.header && self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl StepFile {
    /// Empty file with the standard three-entity header for `schema`.
    pub fn new(schema: &str) -> StepFile {
        let header = vec![
            Entity::new(
                0,
                "FILE_DESCRIPTION",
                vec![
                    Value::List(vec![Value::String(String::new())]),
                    Value::String("2;1".to_string()),
                ],
            ),
            Entity::new(
                0,
                "FILE_NAME",
                vec![
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::List(vec![Value::String(String::new())]),
                    Value::List(vec![Value::String(String::new())]),
                    Value::String(String::new()),
                    Value::String(String::new()),
                    Value::String(String::new()),
                ],
            ),
            Entity::new(
                0,
                "FILE_SCHEMA",
                vec![Value::List(vec![Value::String(
                    schema.to_ascii_uppercase(),
                )])],
            ),
        ];
        StepFile {
            header,
            entities: Vec::new(),
            index: FxHashMap::default(),
            next_id: 1,
        }
    }

    /// Parses STEP Part 21 bytes.
    pub fn parse(input: &[u8]) -> Result<StepFile, StepError> {
        parse::parse_file(input)
    }

    /// Reads and parses a file.
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<StepFile, StepError> {
        let bytes = std::fs::read(path)?;
        StepFile::parse(&bytes)
    }

    /// Header entities (id 0) in file order.
    pub fn header(&self) -> &[Entity] {
        &self.header
    }

    /// First string of `FILE_SCHEMA`, uppercased.
    pub fn schema(&self) -> Option<String> {
        let entity = self.header.iter().find(|e| e.is("FILE_SCHEMA"))?;
        let list = entity.list_at(0)?;
        list.iter()
            .find_map(Value::as_str)
            .map(|s| s.to_ascii_uppercase())
    }

    /// Number of DATA entities.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// True if there are no DATA entities.
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Data entity with this id.
    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        let slot = *self.index.get(&id)?;
        self.entities.get(slot)?.as_ref()
    }

    /// Mutable data entity with this id. Callers must not change `id`.
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        let slot = *self.index.get(&id)?;
        self.entities.get_mut(slot)?.as_mut()
    }

    /// True if a data entity has this id.
    pub fn contains(&self, id: EntityId) -> bool {
        self.index.contains_key(&id)
    }

    /// DATA entities in insertion order (file order first).
    pub fn iter(&self) -> impl Iterator<Item = &Entity> + '_ {
        self.entities.iter().filter_map(|slot| slot.as_ref())
    }

    /// Entities whose type equals `type_name` ASCII-case-insensitively, in `iter()` order.
    pub fn of_type(&self, type_name: &str) -> Vec<&Entity> {
        self.iter().filter(|e| e.is(type_name)).collect()
    }

    /// Largest id currently present (0 if none).
    pub fn max_id(&self) -> EntityId {
        self.index.keys().copied().max().unwrap_or(0)
    }

    /// 1 + the largest id ever present (1 for an empty file).
    pub fn next_id(&self) -> EntityId {
        self.next_id.max(1)
    }

    /// Inserts an entity; errors on a duplicate id or id 0.
    pub fn insert(&mut self, entity: Entity) -> Result<(), StepError> {
        self.check_new_id(entity.id)?;
        self.store(entity);
        Ok(())
    }

    /// Inserts an entity so that it becomes element `min(position, len())` of `iter()`;
    /// the entities from that index on move one place later. Same errors as `insert`.
    pub fn insert_at(&mut self, position: usize, entity: Entity) -> Result<(), StepError> {
        self.check_new_id(entity.id)?;
        // Slot of the live entity at `position`; past the last live entity, append.
        let slot = self
            .entities
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.is_some())
            .nth(position)
            .map(|(slot, _)| slot);
        let Some(slot) = slot else {
            self.store(entity);
            return Ok(());
        };
        self.next_id = self.next_id.max(entity.id.saturating_add(1));
        self.entities.insert(slot, Some(entity));
        // Slots at and after `slot` moved by one; refresh their index entries.
        for (i, slot) in self.entities.iter().enumerate().skip(slot) {
            if let Some(entity) = slot {
                self.index.insert(entity.id, i);
            }
        }
        Ok(())
    }

    /// Index of the entity with this id in `iter()` order, or `None` if it is absent.
    pub fn position(&self, id: EntityId) -> Option<usize> {
        let slot = *self.index.get(&id)?;
        Some(
            self.entities
                .iter()
                .take(slot)
                .filter(|s| s.is_some())
                .count(),
        )
    }

    /// Creates an entity with `next_id()` and returns its id.
    pub fn add(&mut self, type_name: &str, args: Vec<Value>) -> EntityId {
        let mut id = self.next_id();
        if id > MAX_ENTITY_ID || self.index.contains_key(&id) {
            // Only reachable once the largest possible id has been used: take the lowest free id.
            id = (1..=MAX_ENTITY_ID)
                .find(|candidate| !self.index.contains_key(candidate))
                .expect("entity id space exhausted");
        }
        self.store(Entity::new(id, type_name, args));
        id
    }

    /// Removes a data entity and returns it.
    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        let slot = self.index.remove(&id)?;
        self.entities.get_mut(slot)?.take()
    }

    /// Replaces an entity with the same id in place; inserts it at the end if the id is new.
    /// An entity with id 0 is ignored (returns `None`), since id 0 is reserved for headers.
    pub fn replace(&mut self, entity: Entity) -> Option<Entity> {
        if entity.id == 0 {
            return None;
        }
        match self.index.get(&entity.id).copied() {
            Some(slot) => self.entities.get_mut(slot)?.replace(entity),
            None => {
                self.store(entity);
                None
            }
        }
    }

    /// Map from each referenced id to the ids of entities referencing it, in `iter()` order.
    pub fn inverse_refs(&self) -> rustc_hash::FxHashMap<EntityId, Vec<EntityId>> {
        let mut map: rustc_hash::FxHashMap<EntityId, Vec<EntityId>> = Default::default();
        for entity in self.iter() {
            let mut refs = entity.refs();
            refs.sort_unstable();
            refs.dedup();
            for target in refs {
                map.entry(target).or_default().push(entity.id);
            }
        }
        map
    }

    /// Writes the file in STEP Part 21 form.
    pub fn write_to<W: std::io::Write>(&self, w: &mut W) -> std::io::Result<()> {
        self.render(&mut |chunk| w.write_all(chunk.as_bytes()))
    }

    /// The file as a STEP Part 21 string.
    pub fn to_step_string(&self) -> String {
        let mut out = String::new();
        // Appending to a String cannot fail.
        let _ = self.render(&mut |chunk| {
            out.push_str(chunk);
            Ok(())
        });
        out
    }

    /// Writes the file to `path`.
    pub fn write(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        let file = std::fs::File::create(path)?;
        let mut w = std::io::BufWriter::new(file);
        self.write_to(&mut w)?;
        std::io::Write::flush(&mut w)
    }

    /// Errors unless `id` is non-zero and not present.
    fn check_new_id(&self, id: EntityId) -> Result<(), StepError> {
        if id == 0 {
            return Err(StepError::Parse {
                line: 0,
                msg: "entity id 0 is reserved for header entities".to_string(),
            });
        }
        if id > MAX_ENTITY_ID {
            return Err(StepError::Parse {
                line: 0,
                msg: "entity id too large".to_string(),
            });
        }
        if self.index.contains_key(&id) {
            return Err(StepError::DuplicateId(id));
        }
        Ok(())
    }

    /// Adds an entity whose id is known to be free and non-zero.
    fn store(&mut self, entity: Entity) {
        self.next_id = self.next_id.max(entity.id.saturating_add(1));
        self.index.insert(entity.id, self.entities.len());
        self.entities.push(Some(entity));
    }
}

/// Formats an f64 as a STEP real (`1.`, `0.1`, `1.E-5`); NaN and infinities become `0.`.
pub fn format_real(x: f64) -> String {
    codec::format_real(x)
}

/// Encodes a string as a full STEP literal including quotes.
pub fn encode_string(s: &str) -> String {
    codec::encode_string(s)
}

/// Decodes the body of a STEP string literal (without the quotes).
pub fn decode_string(raw: &str) -> String {
    codec::decode_string(raw)
}
