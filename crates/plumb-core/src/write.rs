//! Safe file writes (v0.5.0): a failed write leaves the file that was there as it was. See
//! docs/ARCHITECTURE.md, "Safe saves (v0.5.0)".

use crate::CoreError;
use std::fs::{File, OpenOptions, Permissions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// How many numbers `create_temp` tries before it gives up on a temporary name.
const TEMP_TRIES: usize = 16;

/// Numbers the temporary files of this process (v0.5.0).
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes the file at `path` through `write` (v0.5.0), so that a failure leaves the file that was
/// there as it was. The write goes to a new file in the destination's directory, which is renamed
/// over the destination when `write`, the flush and the close have succeeded. The destination is
/// the end of the chain of symbolic links that starts at `path`, so a link stays a link. A `path`
/// that leads to something other than a regular file (a FIFO, a device, a pipe) is written
/// directly, and an existing regular file must be writable. Its permissions are kept. A file in a
/// folder that forbids new files, or one that is a mount point of its own, is written in place,
/// and gets its old contents back when that fails. A path that names the program's standard
/// output (v0.5.0) is written to that stream, as `write_stdout` says. Returns what `write` returns.
pub fn write_file<T>(
    path: impl AsRef<Path>,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<T>,
) -> Result<T, CoreError> {
    let path = path.as_ref();
    // The Revit rules come first, also for the standard output (v0.5.0): a stream that is a Revit
    // file by name or by its first bytes is refused here.
    let dest = crate::write_target(path)?;
    if is_stdout_path(path) {
        return write_stdout(write);
    }
    // Rule 2: what `path` leads to, as the system resolves it, is written directly when it is not
    // a regular file (a pipe behind `/dev/stdout` has no file name that a new file could go to).
    let permissions = match std::fs::metadata(path) {
        Ok(meta) if !meta.is_file() => return write_direct(path, write),
        Ok(_) => Some(writable_permissions(&dest)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let existing = permissions.is_some();
    let (temp, file) = match create_temp(&dest, permissions.as_ref()) {
        Ok(made) => made,
        // Rule 7: a folder that forbids new files still allows writing an existing file in place.
        Err(err) if is_forbidden_folder(&err) && existing => return write_over(&dest, write),
        Err(err) => return Err(err.into()),
    };
    let result = write_through(file, write).and_then(|value| {
        if let Some(permissions) = permissions {
            std::fs::set_permissions(&temp, permissions)?;
        }
        match std::fs::rename(&temp, &dest) {
            Ok(()) => Ok(value),
            // Rule 7: a destination that is a mount point of its own cannot be renamed over.
            Err(err) if existing && is_mount_point(&err) => {
                let copied = copy_over(&temp, &dest);
                let _ = std::fs::remove_file(&temp);
                copied.map(|()| value)
            }
            Err(err) => Err(err),
        }
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(CoreError::from)
}

/// The names of the program's standard output, compared as text (v0.5.0): `-` on every system, and
/// those that unix has for it. On other systems the latter are ordinary paths.
const STDOUT_NAMES: [&str; 4] = ["-", "/dev/stdout", "/dev/fd/1", "/proc/self/fd/1"];

/// Whether `path` names the program's own standard output (v0.5.0): `-`, or on unix `/dev/stdout`,
/// `/dev/fd/1` or `/proc/self/fd/1`, compared as text.
pub fn is_stdout_path(path: impl AsRef<Path>) -> bool {
    let known = if cfg!(unix) { STDOUT_NAMES.len() } else { 1 };
    path.as_ref()
        .to_str()
        .is_some_and(|text| STDOUT_NAMES[..known].contains(&text))
}

/// The path at which the file behind the standard output can be looked at: unix has one for `-`.
pub(crate) fn seen_as(path: &Path) -> &Path {
    if cfg!(unix) && path == Path::new("-") {
        Path::new("/dev/stdout")
    } else {
        path
    }
}

/// Writes the program's standard output (v0.5.0). The stream is written as it is: nothing is
/// opened by name, so a `>>` redirect keeps what the file had, and no temporary file is made.
/// A closed reader (EPIPE) or any other write error is returned as an error, not a panic.
/// A standard output that the shell closed (`>&-`) is not detected: when the program starts, Rust
/// opens /dev/null in place of a closed descriptor 1, so the write succeeds and writes nothing.
/// That looks the same as `> /dev/null`, so the contract promises no error there (v0.5.0).
fn write_stdout<T>(
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<T>,
) -> Result<T, CoreError> {
    Ok(write_through(std::io::stdout(), write)?)
}

/// True for the errors of creating a new file in a folder that does not allow it (rule 7).
fn is_forbidden_folder(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
    )
}

/// True for the errors of renaming over a file that is a mount point of its own (rule 7).
fn is_mount_point(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::ResourceBusy | std::io::ErrorKind::CrossesDevices
    )
}

/// Writes the existing regular file `dest` in place (v0.5.0, rule 7). Its old contents are read
/// into memory first, and written back when the write fails.
fn write_over<T>(
    dest: &Path,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<T>,
) -> Result<T, CoreError> {
    let old = std::fs::read(dest)?;
    let file = OpenOptions::new().write(true).truncate(true).open(dest)?;
    match write_through(file, write) {
        Ok(value) => Ok(value),
        Err(err) => Err(put_back(dest, &old, err).into()),
    }
}

/// Copies the new file `temp` into the existing file `dest` (v0.5.0, rule 7). The old contents of
/// `dest` are read into memory first, and written back when the copy fails.
fn copy_over(temp: &Path, dest: &Path) -> std::io::Result<()> {
    let old = std::fs::read(dest)?;
    copy_into(temp, dest).map_err(|err| put_back(dest, &old, err))
}

/// Copies the contents of `temp` over the contents of `dest`.
fn copy_into(temp: &Path, dest: &Path) -> std::io::Result<()> {
    let mut src = File::open(temp)?;
    let mut out = OpenOptions::new().write(true).truncate(true).open(dest)?;
    std::io::copy(&mut src, &mut out)?;
    Ok(())
}

/// Replaces the contents of `dest` with `old` after a failed write, and returns `err`. When that
/// fails too, the text of `err` says that the file that was there could not be put back.
fn put_back(dest: &Path, old: &[u8], err: std::io::Error) -> std::io::Error {
    match OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(dest)
        .and_then(|mut file| file.write_all(old))
    {
        Ok(()) => err,
        Err(_) => std::io::Error::new(
            err.kind(),
            format!("{err}; the file that was there could not be put back"),
        ),
    }
}

/// Opens an existing regular file for writing, without changing it, and returns its permissions.
/// The error of the open is returned (read-only, or held by another program).
fn writable_permissions(dest: &Path) -> std::io::Result<Permissions> {
    let file = OpenOptions::new().write(true).open(dest)?;
    file.metadata().map(|meta| meta.permissions())
}

/// Writes `dest` in place, as `write_file` does for a destination that is not a regular file.
fn write_direct<T>(
    dest: &Path,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<T>,
) -> Result<T, CoreError> {
    let file = open_save_target(dest)?;
    Ok(write_through(file, write)?)
}

/// Runs `write` on a buffered writer over `inner` and flushes it. The writer is not closed here, so
/// the standard output stays open for the rest of the program.
fn write_through<T, W: Write>(
    inner: W,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut out = BufWriter::new(RetryWriter { inner });
    let value = write(&mut out)?;
    out.flush()?;
    Ok(value)
}

/// Creates a new file in the directory of `dest` with a name no other file has, and returns its
/// path and the open file: `.plumb-<process id>-<number>.tmp`. The name of `dest` is not part of
/// it, because that may already be as long as a name can be. On unix the new file is open to nobody
/// who may not use the file that it replaces, whose `permissions` are given.
fn create_temp(dest: &Path, permissions: Option<&Permissions>) -> std::io::Result<(PathBuf, File)> {
    if dest.file_name().is_none() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the path has no file name",
        ));
    }
    let dir = match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(permissions) = permissions {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(permissions.mode() & 0o777);
    }
    #[cfg(not(unix))]
    let _ = permissions;
    for _ in 0..TEMP_TRIES {
        let number = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".plumb-{}-{number}.tmp", std::process::id()));
        match options.open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free temporary file name",
    ))
}

/// Opens the target of a direct write for writing, creating and truncating it. On unix the file
/// is opened with `O_NONBLOCK | O_NOCTTY`, so a FIFO with no reader fails at once with `ENXIO`
/// instead of waiting; that error is reported as a `CoreError::Io` naming the FIFO. Any other
/// open error is returned unchanged.
fn open_save_target(path: &Path) -> Result<File, CoreError> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    match options.open(path) {
        Ok(file) => Ok(file),
        Err(err) if is_fifo_without_reader(&err, path) => {
            Err(CoreError::Io(std::io::Error::other(format!(
                "'{}' is a FIFO that no process is reading, so nothing was written",
                path.display()
            ))))
        }
        Err(err) => Err(err.into()),
    }
}

/// True if opening `path` failed with `ENXIO` and `path` is a FIFO (unix only).
#[cfg(unix)]
fn is_fifo_without_reader(err: &std::io::Error, path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    err.raw_os_error() == Some(libc::ENXIO)
        && std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_fifo())
}

/// Never true off unix: no open is made without `O_NONBLOCK`, so there is no `ENXIO` case.
#[cfg(not(unix))]
fn is_fifo_without_reader(_err: &std::io::Error, _path: &Path) -> bool {
    false
}

/// How long `RetryWriter` sleeps before it retries a write or flush that would block.
const RETRY_SLEEP: std::time::Duration = std::time::Duration::from_millis(1);

/// A writer over a save target that retries a write or flush failing with `WouldBlock` (the
/// target may be open `O_NONBLOCK`), sleeping 1 ms between tries, and retries `Interrupted`.
/// Any other error is returned.
struct RetryWriter<W> {
    inner: W,
}

impl<W: Write> Write for RetryWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        loop {
            match self.inner.write(buf) {
                Ok(n) => return Ok(n),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(RETRY_SLEEP)
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        loop {
            match self.inner.flush() {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(RETRY_SLEEP)
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }
}
