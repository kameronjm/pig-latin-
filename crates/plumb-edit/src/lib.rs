#![forbid(unsafe_code)]
//! plumb-edit: edit operations, atomic transactions, undo and redo.
//!
//! Ops run on the live file while a journal records the before-image and iter() position
//! of every touched entity. A failing batch is rolled back from the journal. A successful
//! transaction keeps before- and after-images, so undo and redo replay the images and never
//! re-run ops (which would allocate different ids and GlobalIds).

mod holders;
mod journal;
mod moves;
mod ops;

use journal::{Image, Tx};
use ops::Work;
use plumb_step::{EntityId, StepFile};

/// A property value as written by `SetProperty`. In JSON it is the plain value; what is none of
/// these, and a whole number that does not fit, is an error that says what is allowed (v0.5.0).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum PropertyValue {
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(String),
}

impl<'de> serde::Deserialize<'de> for PropertyValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Plain;
        impl serde::de::Visitor<'_> for Plain {
            type Value = PropertyValue;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("text, a number, true or false as the value of a property")
            }

            fn visit_bool<E>(self, value: bool) -> Result<PropertyValue, E> {
                Ok(PropertyValue::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<PropertyValue, E> {
                Ok(PropertyValue::Int(value))
            }

            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<PropertyValue, E> {
                i64::try_from(value).map(PropertyValue::Int).map_err(|_| {
                    E::custom(format!(
                        "{value} is too large for a whole number; give it as text"
                    ))
                })
            }

            fn visit_f64<E>(self, value: f64) -> Result<PropertyValue, E> {
                Ok(PropertyValue::Real(value))
            }

            fn visit_str<E>(self, value: &str) -> Result<PropertyValue, E> {
                Ok(PropertyValue::Text(value.to_owned()))
            }
        }
        deserializer.deserialize_any(Plain)
    }
}

/// One edit operation; JSON form uses an `op` tag in snake_case.
///
/// `Serialize` writes the tagged object. `Deserialize` is implemented by hand (since v0.4.3)
/// so that the JSON form is strict: the value must be an object, an unknown key is an error
/// that names it, and the `value` of the four text ops is required but may be `null`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditOp {
    SetName {
        id: EntityId,
        value: Option<String>,
    },
    SetDescription {
        id: EntityId,
        value: Option<String>,
    },
    SetObjectType {
        id: EntityId,
        value: Option<String>,
    },
    SetTag {
        id: EntityId,
        value: Option<String>,
    },
    /// Moves the product by `delta` in model units, in its parent frame.
    Move {
        id: EntityId,
        delta: [f64; 3],
    },
    SetProperty {
        id: EntityId,
        pset: String,
        name: String,
        value: PropertyValue,
    },
    RemoveProperty {
        id: EntityId,
        pset: String,
        name: String,
    },
    /// Removes the entity and cleans up references to it.
    Delete {
        id: EntityId,
    },
}

/// Private mirror of [`EditOp`] that carries the strict JSON rules (since v0.4.3): unknown keys
/// are rejected by name, and the `value` of the four text ops must be present (it may be `null`).
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum EditOpJson {
    SetName {
        id: EntityId,
        #[serde(deserialize_with = "nullable")]
        value: Option<String>,
    },
    SetDescription {
        id: EntityId,
        #[serde(deserialize_with = "nullable")]
        value: Option<String>,
    },
    SetObjectType {
        id: EntityId,
        #[serde(deserialize_with = "nullable")]
        value: Option<String>,
    },
    SetTag {
        id: EntityId,
        #[serde(deserialize_with = "nullable")]
        value: Option<String>,
    },
    Move {
        id: EntityId,
        delta: [f64; 3],
    },
    SetProperty {
        id: EntityId,
        pset: String,
        name: String,
        value: PropertyValue,
    },
    RemoveProperty {
        id: EntityId,
        pset: String,
        name: String,
    },
    Delete {
        id: EntityId,
    },
}

/// Reads a required value that may be `null`: `null` gives `None`, a string gives `Some`.
/// Used with `deserialize_with`, so a missing key is still an error.
fn nullable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    <Option<String> as serde::Deserialize>::deserialize(d)
}

impl From<EditOpJson> for EditOp {
    fn from(op: EditOpJson) -> Self {
        match op {
            EditOpJson::SetName { id, value } => EditOp::SetName { id, value },
            EditOpJson::SetDescription { id, value } => EditOp::SetDescription { id, value },
            EditOpJson::SetObjectType { id, value } => EditOp::SetObjectType { id, value },
            EditOpJson::SetTag { id, value } => EditOp::SetTag { id, value },
            EditOpJson::Move { id, delta } => EditOp::Move { id, delta },
            EditOpJson::SetProperty {
                id,
                pset,
                name,
                value,
            } => EditOp::SetProperty {
                id,
                pset,
                name,
                value,
            },
            EditOpJson::RemoveProperty { id, pset, name } => {
                EditOp::RemoveProperty { id, pset, name }
            }
            EditOpJson::Delete { id } => EditOp::Delete { id },
        }
    }
}

impl<'de> serde::Deserialize<'de> for EditOp {
    /// Reads only a JSON object (since v0.4.3); a JSON array is refused with the expectation
    /// "an edit operation object", then converts the mirror into `EditOp`.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct OpVisitor;

        impl<'de> serde::de::Visitor<'de> for OpVisitor {
            type Value = EditOp;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an edit operation object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<EditOp, A::Error> {
                let mirror = <EditOpJson as serde::Deserialize>::deserialize(
                    serde::de::value::MapAccessDeserializer::new(map),
                )?;
                Ok(EditOp::from(mirror))
            }
        }

        d.deserialize_map(OpVisitor)
    }
}

/// Ids added, modified and removed by a transaction. Each list is sorted ascending and they are disjoint.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Changeset {
    pub added: Vec<EntityId>,
    pub modified: Vec<EntityId>,
    pub removed: Vec<EntityId>,
}

impl Changeset {
    /// The changeset of the reverse transition.
    fn inverse(&self) -> Changeset {
        Changeset {
            added: self.removed.clone(),
            modified: self.modified.clone(),
            removed: self.added.clone(),
        }
    }
}

/// Edit errors.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("entity #{0} not found")]
    NotFound(EntityId),
    #[error(
        "entity #{0} has no GlobalId, so it is no element; search prints the numbers of elements"
    )]
    NotRooted(EntityId),
    /// (v0.4.2) Argument 0 is a String whose length in characters is not 22.
    #[error("entity #{0} has a GlobalId of {1} characters; an IFC GlobalId has 22")]
    BadGlobalId(EntityId, usize),
    #[error("entity #{0} has no editable placement")]
    NoPlacement(EntityId),
    #[error("invalid edit: {0}")]
    Invalid(String),
}

/// A committed transaction: its images (for replay) and its changeset.
struct Transaction {
    images: Vec<Image>,
    changes: Changeset,
}

/// Applies edits to a StepFile with undo and redo.
pub struct Editor {
    file: StepFile,
    undo_stack: Vec<Transaction>,
    redo_stack: Vec<Transaction>,
    /// Counts the GlobalIds generated by committed transactions.
    counter: u64,
}

impl Editor {
    /// Wraps `file` with an empty history.
    pub fn new(file: StepFile) -> Editor {
        Editor {
            file,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            counter: 0,
        }
    }

    /// The current file.
    pub fn file(&self) -> &StepFile {
        &self.file
    }

    /// Consumes the editor and returns the file.
    pub fn into_file(self) -> StepFile {
        self.file
    }

    /// Applies ops atomically; on Ok the transaction is pushed onto undo and redo is cleared.
    /// (v0.4.2) A transaction whose changeset is empty records nothing: the file is restored to its
    /// state before the transaction, no undo step is pushed, the redo stack is kept, the GlobalId
    /// counter is not advanced, and the result is `Ok` with the empty changeset.
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, EditError> {
        if ops.is_empty() {
            return Ok(Changeset::default());
        }
        let mut work = Work::new(&mut self.file, self.counter);
        if let Err(err) = ops.iter().try_for_each(|op| work.apply(op)) {
            work.rollback();
            return Err(err);
        }
        let (tx, counter): (Tx, u64) = work.into_parts();
        let images = tx.seal(&self.file);
        let changes = journal::changeset(&images);
        if changes == Changeset::default() {
            // The sealed before-images restore the exact pre-transaction file, iter() order included.
            journal::restore(&mut self.file, &images, false);
            return Ok(changes);
        }
        self.counter = counter;
        self.undo_stack.push(Transaction {
            images,
            changes: changes.clone(),
        });
        self.redo_stack.clear();
        Ok(changes)
    }

    /// Reverts the last transaction; None if nothing to undo.
    pub fn undo(&mut self) -> Option<Changeset> {
        let transaction = self.undo_stack.pop()?;
        journal::restore(&mut self.file, &transaction.images, false);
        let inverse = transaction.changes.inverse();
        self.redo_stack.push(transaction);
        Some(inverse)
    }

    /// Re-applies the last undone transaction; None if nothing to redo.
    pub fn redo(&mut self) -> Option<Changeset> {
        let transaction = self.redo_stack.pop()?;
        journal::restore(&mut self.file, &transaction.images, true);
        let changes = transaction.changes.clone();
        self.undo_stack.push(transaction);
        Some(changes)
    }

    /// True if an undo is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// True if a redo is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Number of undoable transactions.
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redoable transactions.
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }
}
