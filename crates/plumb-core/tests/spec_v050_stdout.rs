//! Acceptance tests of contract v0.5.0 (docs/ARCHITECTURE.md, "Safe saves"): a path that names the program's own
//! standard output is written to that stream. Unix only: the names are ordinary paths elsewhere.
//!
//! The stream is the standard output of a child process, so each test runs this test binary again
//! with `--exact child_writes_stdout`. That child test does nothing unless the parent sets the
//! `PLUMB_STDOUT_TEST_PATH` variable.
#![cfg(unix)]

use plumb_core::write_file;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};

/// The names of the standard output that the contract lists.
const NAMES: [&str; 3] = ["/dev/stdout", "/dev/fd/1", "/proc/self/fd/1"];
/// The tests of this file run one at a time: while a test has a pipe open, another test's child
/// process can hold its read end, and then a save to the pipe does not see the reader close.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
const PATH_VAR: &str = "PLUMB_STDOUT_TEST_PATH";
const TEXT_VAR: &str = "PLUMB_STDOUT_TEST_TEXT";
/// Set by the closed-reader test: the child says "ready" on stderr, then waits for one line on
/// stdin, so that the parent can close the reader of its standard output first.
const WAIT_VAR: &str = "PLUMB_STDOUT_TEST_WAIT";
/// Set by the kill test: the child writes its text, flushes it, says "ready" on stderr and waits
/// for one line on stdin, so that the parent can kill it in the middle of the save.
const PAUSE_VAR: &str = "PLUMB_STDOUT_TEST_PAUSE";
/// The text that the child writes after the pause of the kill test, which must never appear.
const AFTER_PAUSE: &[u8] = b" MORE";

/// Tells the parent that the child is ready. Written straight to the stream: libtest captures
/// `eprintln!` output of a test.
fn say_ready() {
    let _ = std::io::stderr().write_all(b"ready\n");
}

/// Waits until the parent writes one line on stdin.
fn wait_for_line() {
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

/// The child side: saves the text of `TEXT_VAR` to the path of `PATH_VAR` and exits with 0, or 1
/// when the save fails. Without `PATH_VAR` this test does nothing.
#[test]
fn child_writes_stdout() {
    let Ok(path) = std::env::var(PATH_VAR) else {
        return;
    };
    let text = std::env::var(TEXT_VAR).unwrap_or_default();
    if std::env::var(WAIT_VAR).is_ok() {
        say_ready();
        wait_for_line();
    }
    let pause = std::env::var(PAUSE_VAR).is_ok();
    let result = write_file(&path, |out| {
        out.write_all(text.as_bytes())?;
        if pause {
            // Flushed, so that the text is in the stream before the parent kills this process.
            out.flush()?;
            say_ready();
            wait_for_line();
            out.write_all(AFTER_PAUSE)?;
        }
        Ok(())
    });
    std::process::exit(if result.is_ok() { 0 } else { 1 });
}

/// The command that runs the child side with `path` and `text`. Its standard output is set by the
/// caller.
fn child(path: &str, text: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().expect("the test binary"));
    cmd.args(["child_writes_stdout", "--exact", "--test-threads=1"])
        .env(PATH_VAR, path)
        .env(TEXT_VAR, text)
        .stderr(Stdio::null());
    cmd
}

/// An empty folder for one test, under the target folder of the build.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("stdout-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

/// The names of the files in `dir`.
fn names(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_redirect_that_appends_keeps_what_the_file_had() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    for name in NAMES {
        let dir = scratch("append");
        let log = dir.join("log.txt");
        std::fs::write(&log, "OLD LINE\n").unwrap();
        let inode = std::fs::metadata(&log).unwrap().ino();
        let file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        let status = child(name, "NEW TEXT")
            .stdout(Stdio::from(file))
            .status()
            .unwrap();
        assert!(status.success(), "{name}: the save failed: {status}");
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(
            text.starts_with("OLD LINE\n"),
            "{name}: the old line is gone: {text:?}"
        );
        assert!(
            text.ends_with("NEW TEXT"),
            "{name}: the new text is not last: {text:?}"
        );
        assert_eq!(
            std::fs::metadata(&log).unwrap().ino(),
            inode,
            "{name}: the file was replaced"
        );
        assert_eq!(
            names(&dir),
            ["log.txt"],
            "{name}: a temporary file was left"
        );
    }
}

#[test]
fn a_pipe_receives_the_text() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    for name in NAMES {
        let out = child(name, "PIPE TEXT")
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {}", out.status);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.ends_with("PIPE TEXT"), "{name}: {text:?}");
    }
}

#[test]
fn a_closed_reader_is_an_error_with_status_1_and_no_panic() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    for name in NAMES {
        let mut child = child(name, "LOST TEXT")
            .env(WAIT_VAR, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut err = BufReader::new(child.stderr.take().unwrap());
        wait_for_ready(&mut err);
        drop(child.stdout.take());
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"go\n").unwrap();
        drop(stdin);
        let status = child.wait().unwrap();
        let mut rest = String::new();
        err.read_to_string(&mut rest).unwrap();
        assert_eq!(status.code(), Some(1), "{name}: {status}");
        assert!(!rest.contains("panicked"), "{name}: {rest}");
    }
}

/// Reads the lines that the child writes on stderr, up to its "ready" line.
fn wait_for_ready<R: Read>(err: &mut BufReader<R>) {
    let mut line = String::new();
    loop {
        line.clear();
        if err.read_line(&mut line).unwrap() == 0 || line.trim() == "ready" {
            break;
        }
    }
}

#[test]
fn a_save_stopped_by_a_signal_keeps_the_text_written_so_far() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    for name in NAMES {
        let dir = scratch("killed");
        let log = dir.join("log.txt");
        let mut child = child(name, "PART ONE")
            .env(PAUSE_VAR, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::from(File::create(&log).unwrap()))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Kept open until the kill: a closed stdin would end the child's pause at once.
        let _held = child.stdin.take();
        let mut err = BufReader::new(child.stderr.take().unwrap());
        wait_for_ready(&mut err);
        child.kill().unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(9), "{name}: {status}");
        // libtest writes its own header to the stream first, so only the end is compared.
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.ends_with("PART ONE"), "{name}: {text:?}");
        assert!(
            !text.contains("MORE"),
            "{name}: text after the signal: {text:?}"
        );
        assert_eq!(
            names(&dir),
            ["log.txt"],
            "{name}: a temporary file was left"
        );
    }
}

/// Only Linux: there the name of the standard output is a link to the file that it goes to, also to
/// one that may only be written. macOS does not say which file that is, and does not let it be read.
#[cfg(target_os = "linux")]
#[test]
fn the_revit_rules_come_first_for_the_standard_output() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let magic = [0xD0u8, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::Permissions::from_mode;
    for (file, bytes, allowed) in [
        ("model.rvt", b"not revit".to_vec(), 0o600),
        ("model.ifc", magic.to_vec(), 0o600),
        ("model.ifc", magic.to_vec(), 0o200),
    ] {
        for name in NAMES {
            let dir = scratch("revit");
            let target = dir.join(file);
            std::fs::write(&target, &bytes).unwrap();
            std::fs::set_permissions(&target, mode(allowed)).unwrap();
            let out = std::fs::OpenOptions::new()
                .append(true)
                .open(&target)
                .unwrap();
            let status = child(name, "PAYLOAD")
                .stdout(Stdio::from(out))
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(1), "{name} to {file}: {status}");
            std::fs::set_permissions(&target, mode(0o600)).unwrap();
            let now = std::fs::read(&target).unwrap();
            assert!(
                now.starts_with(&bytes),
                "{name} to {file}: the file changed"
            );
            assert!(
                !String::from_utf8_lossy(&now).contains("PAYLOAD"),
                "{name} to {file}"
            );
        }
    }
}

#[test]
fn an_ordinary_path_with_a_similar_name_is_still_a_file() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = scratch("ordinary");
    let path = dir.join("stdout");
    write_file(&path, |out| out.write_all(b"plain")).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"plain");
    assert_eq!(names(&dir), ["stdout"]);
}
