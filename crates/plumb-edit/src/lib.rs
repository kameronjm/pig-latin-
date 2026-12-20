#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-edit: edit operations, atomic transactions, undo and redo. Stub.

use plumb_step::{EntityId, StepFile};

/// A property value as written by `SetProperty`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum PropertyValue {
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(String),
}

/// One edit operation; JSON form uses an `op` tag in snake_case.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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

/// Ids added, modified and removed by a transaction. Each list is sorted ascending and they are disjoint.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Changeset {
    pub added: Vec<EntityId>,
    pub modified: Vec<EntityId>,
    pub removed: Vec<EntityId>,
}

/// Edit errors.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("entity #{0} not found")]
    NotFound(EntityId),
    #[error("entity #{0} has no GlobalId")]
    NotRooted(EntityId),
    #[error("entity #{0} has no editable placement")]
    NoPlacement(EntityId),
    #[error("invalid edit: {0}")]
    Invalid(String),
}

/// Applies edits to a StepFile with undo and redo.
pub struct Editor {
    file: StepFile,
    undo_stack: Vec<StepFile>,
    redo_stack: Vec<StepFile>,
}

impl Editor {
    /// Wraps `file` with an empty history.
    pub fn new(file: StepFile) -> Editor {
        todo!()
    }

    /// The current file.
    pub fn file(&self) -> &StepFile {
        todo!()
    }

    /// Consumes the editor and returns the file.
    pub fn into_file(self) -> StepFile {
        todo!()
    }

    /// Applies ops atomically; on Ok the transaction is pushed onto undo and redo is cleared.
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, EditError> {
        todo!()
    }

    /// Reverts the last transaction; None if nothing to undo.
    pub fn undo(&mut self) -> Option<Changeset> {
        todo!()
    }

    /// Re-applies the last undone transaction; None if nothing to redo.
    pub fn redo(&mut self) -> Option<Changeset> {
        todo!()
    }

    /// True if an undo is available.
    pub fn can_undo(&self) -> bool {
        todo!()
    }

    /// True if a redo is available.
    pub fn can_redo(&self) -> bool {
        todo!()
    }

    /// Number of undoable transactions.
    pub fn undo_len(&self) -> usize {
        todo!()
    }

    /// Number of redoable transactions.
    pub fn redo_len(&self) -> usize {
        todo!()
    }
}
