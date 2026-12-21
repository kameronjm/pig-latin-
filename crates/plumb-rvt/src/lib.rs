#![forbid(unsafe_code)]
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
    /// The import is incomplete: rvt-rs could not read every stream whole, or the file's
    /// BasicFileInfo could not be read (v0.4.1), in which case `version` and `build` are `None`.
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
    bytes.starts_with(&CFB_MAGIC)
}

/// Reads a Revit file from its bytes into IFC4 STEP text.
pub fn import_bytes(bytes: Vec<u8>) -> Result<RevitImport, RvtError> {
    if !is_revit(&bytes) {
        return Err(RvtError::NotRevit);
    }
    let mut file = rvt::RevitFile::open_bytes(bytes).map_err(read_error)?;
    // A file whose BasicFileInfo cannot be read is partial even if rvt-rs reports no gap.
    let (version, build, basic_info_failed) = match file.basic_file_info() {
        Ok(info) => (Some(info.version).filter(|&v| v != 0), info.build, false),
        Err(_) => (None, None, true),
    };
    let run =
        rvt::ifc::run_export(&mut file, &rvt::ifc::ExportOptions::default()).map_err(read_error)?;
    let partial = run.diagnostics.is_partial() || basic_info_failed;
    let notes: Vec<String> = run.notes.iter().map(ToString::to_string).collect();
    // The Revit file is no longer needed; drop it before the STEP text is written.
    drop(file);
    let mut step = Vec::new();
    let options = rvt::ifc::step_writer::StepOptions { timestamp: Some(0) };
    rvt::ifc::step_writer::write_step_to(&run.model, &options, &mut step).map_err(read_error)?;
    Ok(RevitImport {
        step,
        source: RevitSource {
            version,
            build,
            reader: READER.to_string(),
            partial,
            notes,
        },
    })
}

/// Maps an error of rvt-rs or of the STEP writer to `RvtError::Read` with its text.
fn read_error(error: impl std::fmt::Display) -> RvtError {
    RvtError::Read(error.to_string())
}

/// (v0.4.2) Installs, once per process, a panic hook that is silent for panics caught by the
/// plumb-rvt guard and otherwise defers to the hook installed before it.
pub fn quiet_guarded_panics() {
    todo!("v0.4.2: quiet_guarded_panics")
}

/// (v0.4.2) Runs `f` through the guard used for every rvt-rs call. For acceptance tests only.
#[doc(hidden)]
pub fn guard_for_tests<T>(f: impl FnOnce() -> T) -> Result<T, RvtError> {
    let _ = f;
    todo!("v0.4.2: guard_for_tests")
}

/// Reads the Revit file at `path` into IFC4 STEP text.
pub fn import_path(path: impl AsRef<Path>) -> Result<RevitImport, RvtError> {
    let bytes = std::fs::read(path)?;
    import_bytes(bytes)
}
