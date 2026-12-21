#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-rvt: Revit files (`.rvt`, `.rfa`, `.rte`, `.rft`) read through rvt-rs into IFC4 STEP
//! text in memory.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-rvt: Revit files through rvt-rs (v0.4)".

use std::path::Path;

/// The signature of an OLE compound file, the container of every Revit file.
pub const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// The reader plumb-rvt is built on.
pub const READER: &str = "rvt-rs 0.29.0";

/// Errors of a Revit import.
#[derive(Debug, thiserror::Error)]
pub enum RvtError {
    /// The file could not be read.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The bytes do not start with `CFB_MAGIC`.
    #[error("not a Revit file")]
    NotRevit,
    /// rvt-rs could not open, read or write the model.
    #[error("cannot read the Revit file: {0}")]
    Read(String),
}

/// What plumb knows about the Revit file a model was read from.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RevitSource {
    /// Revit release from BasicFileInfo, e.g. 2024.
    pub version: Option<u32>,
    /// BasicFileInfo build, e.g. "20230308_1635(x64)".
    pub build: Option<String>,
    /// `READER`.
    pub reader: String,
    /// rvt-rs could not read every stream whole.
    pub partial: bool,
    /// What rvt-rs reported while reading, in its order.
    pub notes: Vec<String>,
}

/// A Revit file read into IFC4 STEP text.
#[derive(Debug, Clone, PartialEq)]
pub struct RevitImport {
    /// IFC4 STEP text.
    pub step: Vec<u8>,
    /// Facts about the Revit file.
    pub source: RevitSource,
}

/// True if `bytes` starts with `CFB_MAGIC`.
pub fn is_revit(bytes: &[u8]) -> bool {
    todo!("plumb-rvt v0.4: is_revit")
}

/// Reads a Revit file from its bytes into IFC4 STEP text.
pub fn import_bytes(bytes: Vec<u8>) -> Result<RevitImport, RvtError> {
    todo!("plumb-rvt v0.4: import_bytes")
}

/// Reads the Revit file at `path` into IFC4 STEP text.
pub fn import_path(path: impl AsRef<Path>) -> Result<RevitImport, RvtError> {
    todo!("plumb-rvt v0.4: import_path")
}
