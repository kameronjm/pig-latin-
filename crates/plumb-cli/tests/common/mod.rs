//! Shared helpers for the `plumb` binary tests: temp dirs, running the binary, JSON and PNG checks.
#![allow(dead_code)]

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use plumb_core::Session;
use plumb_gen::{generate, GenOptions, GenSummary};
use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A unique scratch directory under the system temp dir, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "plumb-cli-test-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Runs the `plumb` binary with the given arguments.
pub fn plumb<I, S>(args: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(args)
        .output()
        .expect("run plumb")
}

/// Runs the binary with `stdin` content piped in.
pub fn plumb_with_stdin<I, S>(args: I, stdin: &str) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb");
    {
        let mut pipe = child.stdin.take().expect("stdin pipe");
        pipe.write_all(stdin.as_bytes()).expect("write stdin");
    }
    child.wait_with_output().expect("wait for plumb")
}

pub fn stdout_of(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("utf-8 stdout")
}

pub fn stderr_of(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("utf-8 stderr")
}

pub fn status_of(output: &Output) -> i32 {
    output.status.code().expect("exit code")
}

/// Asserts a failing run: status 1, one `error: ` line on stderr, nothing on stdout.
pub fn assert_failure(output: &Output) {
    assert_eq!(status_of(output), 1, "stderr: {}", stderr_of(output));
    let err = stderr_of(output);
    assert!(err.starts_with("error: "), "stderr was: {err}");
    assert_eq!(err.lines().count(), 1, "one error line expected: {err}");
    assert!(
        stdout_of(output).is_empty(),
        "stdout must be empty on error"
    );
}

/// Parses stdout as exactly one compact JSON document followed by a newline.
pub fn json_line(output: &Output) -> Value {
    let text = stdout_of(output);
    assert!(
        text.ends_with('\n'),
        "stdout must end with a newline: {text:?}"
    );
    assert_eq!(
        text.matches('\n').count(),
        1,
        "stdout must hold exactly one line: {text:?}"
    );
    serde_json::from_str(text.trim_end_matches('\n')).expect("stdout is JSON")
}

/// Default generator options.
pub fn default_opts() -> GenOptions {
    GenOptions::default()
}

/// Writes a generated model (from the plumb-gen library, not the CLI) into `dir`.
pub fn write_model(dir: &TempDir, name: &str, opts: &GenOptions) -> (PathBuf, GenSummary) {
    let (text, summary) = generate(opts);
    let path = dir.file(name);
    std::fs::write(&path, text).expect("write model");
    (path, summary)
}

/// Opens a file with the library session.
pub fn open_session(path: &Path) -> Session {
    Session::open(path).expect("open session")
}

/// Width and height from the IHDR chunk of a PNG; also checks the signature and 8-bit RGB.
pub fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() >= 33, "PNG too short");
    assert_eq!(
        &bytes[..8],
        &[137, 80, 78, 71, 13, 10, 26, 10],
        "PNG signature"
    );
    assert_eq!(&bytes[12..16], b"IHDR", "first chunk is IHDR");
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    assert_eq!(bytes[24], 8, "bit depth 8");
    assert_eq!(bytes[25], 2, "colour type RGB");
    (width, height)
}

/// Path as a command-line argument.
pub fn arg(path: &Path) -> String {
    path.to_str().expect("utf-8 path").to_owned()
}
