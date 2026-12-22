//! Acceptance tests for saves that cannot go through a new file beside the old one, and for the
//! text of a refusal that is not about Revit (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Safe
//! saves" and `check_write_target`).
#![cfg(unix)]

use plumb_core::{check_write_target, write_file, CoreError};
use std::io::{Error, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v050-in-place-{name}"));
    if dir.exists() {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).expect("create the scratch directory");
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .expect("read the directory")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// A folder that forbids new files, with a file in it that may be written. `None` for root, whom
/// permissions do not stop.
fn closed_folder(name: &str, contents: &[u8]) -> Option<(PathBuf, PathBuf)> {
    let dir = scratch(name);
    let path = dir.join("model.ifc");
    std::fs::write(&path, contents).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.join("probe"), b"").is_ok() {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("running as root: nothing to test");
        return None;
    }
    Some((dir, path))
}

#[test]
fn a_file_in_a_folder_that_forbids_new_files_is_written_in_place() {
    let Some((dir, path)) = closed_folder("ok", b"the old and longer model") else {
        return;
    };
    let inode = std::fs::metadata(&path).unwrap().ino();
    write_file(&path, |out| out.write_all(b"new")).expect("the file itself may be written");
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert_eq!(std::fs::metadata(&path).unwrap().ino(), inode);
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[test]
fn a_failure_in_place_puts_the_old_contents_back() {
    let old = vec![b'o'; 200_000];
    let Some((dir, path)) = closed_folder("fail", &old) else {
        return;
    };
    let result: Result<(), CoreError> = write_file(&path, |out| {
        out.write_all(&vec![b'n'; 300_000])?;
        out.flush()?;
        Err(Error::other("disk full, says the test"))
    });
    let error = result.expect_err("the write failed").to_string();
    assert_eq!(error, "disk full, says the test");
    assert_eq!(std::fs::read(&path).unwrap(), old);
    // The same for a new model that is shorter than the old one.
    let result: Result<(), CoreError> = write_file(&path, |out| {
        out.write_all(b"new")?;
        out.flush()?;
        Err(Error::other("no"))
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[test]
fn a_new_file_in_a_folder_that_forbids_it_is_an_error() {
    let Some((dir, _)) = closed_folder("new", b"x") else {
        return;
    };
    assert!(write_file(dir.join("other.ifc"), |out| out.write_all(b"new")).is_err());
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_pipe_behind_a_path_is_written_directly() {
    // What `-o /dev/stdout` is when the output goes to another program.
    let (mut reader, writer) = std::io::pipe().expect("a pipe");
    let path = format!("/proc/self/fd/{}", writer.as_raw_fd());
    let text = b"the model".repeat(1000);
    let count = write_file(&path, |out| {
        out.write_all(&text)?;
        Ok(text.len())
    })
    .expect("a pipe can be written");
    assert_eq!(count, text.len());
    drop(writer);
    let mut got = Vec::new();
    reader.read_to_end(&mut got).unwrap();
    assert_eq!(got, text);
    // The same through a link of the user's own.
    let dir = scratch("pipe");
    let (mut reader, writer) = std::io::pipe().expect("a pipe");
    symlink(
        format!("/proc/self/fd/{}", writer.as_raw_fd()),
        dir.join("out.ifc"),
    )
    .unwrap();
    write_file(dir.join("out.ifc"), |out| out.write_all(b"linked")).expect("written");
    drop(writer);
    let mut got = String::new();
    reader.read_to_string(&mut got).unwrap();
    assert_eq!(got, "linked");
    assert_eq!(names(&dir), ["out.ifc"]);
}

#[test]
fn a_loop_of_links_is_not_called_a_revit_file() {
    let dir = scratch("loop");
    let (a, b) = (dir.join("a.ifc"), dir.join("b.ifc"));
    symlink(&b, &a).unwrap();
    symlink(&a, &b).unwrap();
    let message = check_write_target(&a).expect_err("refused").to_string();
    assert_eq!(
        message,
        format!(
            "'{}' is a chain of more than 8 symbolic links or a loop, so plumb cannot rule out that it is a Revit file, and nothing was written",
            a.display()
        )
    );
    // A Revit name behind a link is still called one.
    symlink(dir.join("model.rvt"), dir.join("c.ifc")).unwrap();
    let message = check_write_target(dir.join("c.ifc"))
        .expect_err("refused")
        .to_string();
    assert!(
        message.starts_with("plumb never writes Revit files: "),
        "{message}"
    );
}
