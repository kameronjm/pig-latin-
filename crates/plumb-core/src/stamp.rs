//! What tells that a file has changed since plumb read it (v0.5.0).

use std::path::Path;
use std::time::SystemTime;

/// The length and modification time of a file. Both count: a file that is rewritten within one
/// tick of a coarse clock has the same time, but not the same length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    /// The stamp of the file at `path`, or `None` when it cannot be looked at.
    pub(crate) fn of(path: &Path) -> Option<FileStamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(FileStamp {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}
