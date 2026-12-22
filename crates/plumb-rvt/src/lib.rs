#![forbid(unsafe_code)]
//! plumb-rvt: Revit files (`.rvt`, `.rfa`, `.rte`, `.rft`) read through rvt-rs into IFC4 STEP
//! text in memory.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-rvt: Revit files through rvt-rs (v0.4)".

use rvt::reader::OpenLimits;
use std::cell::Cell;
use std::path::Path;
use std::sync::Once;

mod damage;
mod directory;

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
    /// rvt-rs could not open, read or write the model, or a call into rvt-rs panicked (v0.4.2):
    /// the text of a panic starts with `rvt-rs panicked: ` and has no line break. (v0.4.2) A file
    /// with a Revit name that is neither a compound file nor IFC text is also `Read`, as
    /// `plumb-core` `open` reports it.
    #[error("cannot read the Revit file: {0}")]
    Read(String),
}

/// What plumb knows about the Revit file a model was read from.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RevitSource {
    /// Revit release from BasicFileInfo, e.g. 2024. `None` when BasicFileInfo could not be read,
    /// when its build holds a control character, or when its version is 0.
    pub version: Option<u32>,
    /// BasicFileInfo build, e.g. "20230308_1635(x64)". `None` when there is no build tag, when
    /// BasicFileInfo could not be read, or when the build holds a control character.
    pub build: Option<String>,
    /// `READER`.
    pub reader: String,
    /// The import is incomplete (v0.4.2): rvt-rs reported that it could not read every stream
    /// whole, or BasicFileInfo could not be read, or the CFB directory has an unreachable
    /// allocated entry or a reachable stream larger than the file, or the directory could not be
    /// checked. (v0.5.0) Also when two streams start at the same sector, when a stream that holds
    /// the model is damaged, missing or empty, and when rvt-rs left out a step because of an error.
    /// A missing build, a version of 0 and a damaged build tag do not make the import partial: the
    /// model itself was read whole.
    pub partial: bool,
    /// The reasons, in order (v0.4.2): the BasicFileInfo notes, then what rvt-rs reported while
    /// reading, then the streams it could not read whole, then those that are damaged and those that
    /// are missing or empty (v0.5.0), then the CFB directory notes. A partial import always has at
    /// least one note.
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

thread_local! {
    /// The number of panic guards running on this thread (v0.4.2).
    static RUNNING_GUARDS: Cell<u32> = const { Cell::new(0) };
}

/// True if `bytes` starts with `CFB_MAGIC`.
pub fn is_revit(bytes: &[u8]) -> bool {
    bytes.starts_with(&CFB_MAGIC)
}

/// True if the bytes of a compound file have a directory entry that only Revit files have (v0.5.0).
/// Word, Excel and Outlook files and Windows installers are compound files too. An entry has 128
/// bytes and starts at a multiple of 128: its name in UTF-16, and at byte 64 the length of the name
/// in bytes with the zero at its end.
pub fn has_revit_streams(bytes: &[u8]) -> bool {
    const ENTRY: usize = 128;
    // Several names, so that a file is still known when one entry is damaged.
    let names = [
        "BasicFileInfo",
        "RevitPreview4.0",
        "TransmissionData",
        "PartAtom",
        "Partitions",
    ]
    .map(|name| -> Vec<u8> {
        let name = name.encode_utf16().chain([0]);
        name.flat_map(u16::to_le_bytes).collect()
    });
    bytes.chunks_exact(ENTRY).any(|entry| {
        names.iter().any(|name| {
            entry.starts_with(name) && entry[64..66] == (name.len() as u16).to_le_bytes()
        })
    })
}

/// Reads a Revit file from its bytes into IFC4 STEP text. (v0.4.2) Steps 1 to 4 run under the
/// panic guard; a panic in step 2 is the failure of step 2 (see `RevitSource`).
pub fn import_bytes(bytes: Vec<u8>) -> Result<RevitImport, RvtError> {
    if !is_revit(&bytes) {
        return Err(RvtError::NotRevit);
    }
    // The directory check reads the bytes, so it runs before step 1 consumes them.
    let directory = directory::directory_notes(&bytes);
    let (length, whole) = (bytes.len(), directory::length_of_whole(&bytes));
    let mut file = guarded_read(|| rvt::RevitFile::open_bytes_with_limits(bytes, limits(length)))
        .map_err(|error| not_complete(error, length, whole))?;
    let mut notes = Vec::new();
    // A file whose BasicFileInfo cannot be read is partial even if rvt-rs reports no gap.
    let mut partial = !directory.is_empty();
    let (version, build) = match guard(|| file.basic_file_info()) {
        Ok(Ok(info)) if info.build.as_deref().is_some_and(has_control_character) => {
            notes.push(
                "BasicFileInfo build tag holds a control character, so the version and build are unknown"
                    .to_string(),
            );
            (None, None)
        }
        Ok(Ok(info)) => {
            let version = Some(info.version).filter(|&v| v != 0);
            if version.is_none() {
                notes.push(
                    "BasicFileInfo gives no version, so the Revit release is unknown".to_string(),
                );
            }
            if info.build.is_none() {
                notes.push("BasicFileInfo has no build tag, so the build is unknown".to_string());
            }
            (version, info.build)
        }
        Ok(Err(error)) => {
            partial = true;
            notes.push(basic_info_failure(&error.to_string()));
            (None, None)
        }
        Err(text) => {
            partial = true;
            notes.push(basic_info_failure(&text));
            (None, None)
        }
    };
    // (v0.5.0) A panic here is left to the export, which reads the same streams.
    let damaged = guard(|| damage::damaged_streams(&mut file)).unwrap_or_default();
    // What the directory has lost is in its own notes.
    let mut missing = Vec::new();
    if directory.is_empty() {
        missing = guard(|| damage::missing_streams(&mut file)).unwrap_or_default();
    }
    let run =
        guarded_read(|| rvt::ifc::run_export(&mut file, &rvt::ifc::ExportOptions::default()))?;
    partial |= run.diagnostics.is_partial() || !damaged.is_empty() || !missing.is_empty();
    // (v0.5.0) A step that rvt-rs left out because it could not read something.
    partial |= run.notes.iter().any(|note| note.skipped().is_some());
    notes.extend(run.notes.iter().map(ToString::to_string));
    notes.extend(run.unread.iter().map(ToString::to_string));
    // A stream that a limit has cut short has its note already.
    let told = |name: &str| run.unread.iter().any(|unread| unread.name == name);
    let damaged = damaged.into_iter().filter(|(name, _)| !told(name));
    notes.extend(damaged.map(|(_, note)| note));
    notes.extend(missing);
    notes.extend(directory);
    if partial && notes.is_empty() {
        notes.push("rvt-rs reported the import as partial without a reason".to_string());
    }
    // The Revit file is no longer needed; drop it before the STEP text is written.
    drop(file);
    let mut step = Vec::new();
    let options = rvt::ifc::step_writer::StepOptions { timestamp: Some(0) };
    guarded_read(|| rvt::ifc::step_writer::write_step_to(&run.model, &options, &mut step))?;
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

/// (v0.5.0) The limits that rvt-rs reads a file of `length` bytes with: its own, but a stream may
/// be as long as the file. The main partition of a large project is longer than the 256 MiB that
/// rvt-rs reads by default, and the file is in memory already.
fn limits(length: usize) -> OpenLimits {
    let mut limits = OpenLimits::default();
    limits.max_stream_bytes = limits.max_stream_bytes.max(length as u64);
    limits
}

/// (v0.5.0) The error of a file that cannot be opened, with the reason that most of them have: the
/// download broke off. `whole` is the least length that the file should have when it is shorter.
fn not_complete(error: RvtError, length: usize, whole: Option<usize>) -> RvtError {
    match (error, whole) {
        (RvtError::Read(text), Some(whole)) => RvtError::Read(format!(
            "the file is not complete: it has {length} bytes, but should have {whole} or more; \
             copy or download it again ({text})"
        )),
        (error, _) => error,
    }
}

/// True if `build` holds a character for which `char::is_control` is true.
fn has_control_character(build: &str) -> bool {
    build.chars().any(char::is_control)
}

/// The note for a BasicFileInfo that could not be read; `error` is its text.
fn basic_info_failure(error: &str) -> String {
    format!(
        "BasicFileInfo could not be read ({}), so the Revit version and build are unknown",
        one_line(error)
    )
}

/// Maps an error of rvt-rs or of the STEP writer to `RvtError::Read` with its text.
fn read_error(error: impl std::fmt::Display) -> RvtError {
    RvtError::Read(error.to_string())
}

/// Runs an rvt-rs call that returns a `Result` under the guard: its error is `Read` with the
/// error's text, and a panic is `Read` with the panic's text.
fn guarded_read<T, E: std::fmt::Display>(f: impl FnOnce() -> Result<T, E>) -> Result<T, RvtError> {
    match guard(f) {
        Ok(result) => result.map_err(read_error),
        Err(text) => Err(RvtError::Read(text)),
    }
}

/// Runs `f` with this thread's guard counter raised. A panic in `f` is caught and returned as its
/// text: `rvt-rs panicked: ` followed by the payload (see `panic_text`).
fn guard<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    RUNNING_GUARDS.with(|count| count.set(count.get() + 1));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    RUNNING_GUARDS.with(|count| count.set(count.get() - 1));
    outcome.map_err(|payload| panic_text(payload.as_ref()))
}

/// The text of a caught panic: `rvt-rs panicked: ` and the payload. A `&str` or `String` payload
/// is kept, with each line break replaced by a space; any other payload gives a fixed text.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    let text = if let Some(text) = payload.downcast_ref::<&str>() {
        one_line(text)
    } else if let Some(text) = payload.downcast_ref::<String>() {
        one_line(text)
    } else {
        "a payload that is not text".to_string()
    };
    format!("rvt-rs panicked: {text}")
}

/// `text` with each `\n` and `\r` replaced by a space.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// (v0.4.2) Installs, once per process, a panic hook that is silent for panics on a thread that
/// is inside a guard and otherwise defers to the hook installed before it.
pub fn quiet_guarded_panics() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let inside_guard = RUNNING_GUARDS.try_with(Cell::get).unwrap_or(0) > 0;
            if !inside_guard {
                previous(info);
            }
        }));
    });
}

/// (v0.4.2) Runs `f` through the guard used for every rvt-rs call. For acceptance tests only.
#[doc(hidden)]
pub fn guard_for_tests<T>(f: impl FnOnce() -> T) -> Result<T, RvtError> {
    guard(f).map_err(RvtError::Read)
}

/// Reads the Revit file at `path` into IFC4 STEP text.
pub fn import_path(path: impl AsRef<Path>) -> Result<RevitImport, RvtError> {
    let bytes = std::fs::read(path)?;
    import_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::limits;

    #[test]
    fn a_stream_may_be_as_long_as_the_file_but_no_limit_of_rvt_rs_gets_smaller() {
        let own = rvt::reader::OpenLimits::default();
        for (length, longest) in [
            (0, 256 << 20),
            (256 << 20, 256 << 20),
            (300 << 20, 300 << 20),
        ] {
            let limits = limits(length);
            assert_eq!(limits.max_stream_bytes, longest);
            assert_eq!(limits.max_file_bytes, own.max_file_bytes);
            let inflated = limits.inflate_limits.max_output_bytes;
            assert_eq!(inflated, own.inflate_limits.max_output_bytes);
        }
    }
}
