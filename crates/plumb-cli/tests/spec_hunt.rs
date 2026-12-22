//! Boss suite for the bug-hunt findings in plumb-cli (contract v0.3.3): a closed stdout ends the
//! command quietly with status 0, while a failed write to an output file is still an error.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn plumb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_plumb"))
}

/// A scratch directory unique to one test in one process. Removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("plumb-hunt-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A model whose `search` output is far larger than a pipe buffer.
fn big_model(sc: &Scratch) -> PathBuf {
    let file = sc.0.join("big.ifc");
    let out = plumb()
        .args(["gen", "-o"])
        .arg(&file)
        .args(["--storeys", "20", "--bays-x", "6", "--bays-y", "6"])
        .output()
        .expect("run plumb gen");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    file
}

/// Runs plumb, reads one line of stdout, closes the pipe and returns (status, stderr).
fn first_line_then_close(args: &[&str], file: &PathBuf) -> (Option<i32>, String) {
    let mut child = plumb()
        .args(&args[..1])
        .arg(file)
        .args(&args[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("first line");
    assert!(!line.is_empty(), "no output before the pipe closed");
    let out = child.wait_with_output().expect("wait");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn closed_stdout_ends_search_clash_and_info_quietly() {
    let sc = Scratch::new("closed");
    let file = big_model(&sc);
    for args in [
        &["search"][..],
        &["search", "--json"],
        &["clash"],
        &["clash", "--json"],
        &["info"],
    ] {
        let (code, stderr) = first_line_then_close(args, &file);
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        assert!(stderr.is_empty(), "{args:?}: {stderr}");
    }
}

#[cfg(unix)]
#[test]
fn a_broken_pipe_on_an_output_file_is_still_an_error() {
    let sc = Scratch::new("fifo");
    let fifo = sc.0.join("out.ifc");
    let made = Command::new("mkfifo").arg(&fifo).status();
    if !matches!(made, Ok(s) if s.success()) {
        eprintln!("mkfifo is not available; skipped");
        return;
    }
    // A reader that takes one byte and goes away.
    let fifo_text = fifo.to_str().expect("utf-8 path").to_string();
    let reader = std::thread::spawn(move || {
        let mut f = fs::File::open(fifo_text).expect("open fifo for reading");
        let mut byte = [0u8; 1];
        std::io::Read::read(&mut f, &mut byte).expect("read one byte");
    });
    let out = plumb()
        .args(["gen", "-o"])
        .arg(&fifo)
        .args(["--storeys", "40"])
        .output()
        .expect("run plumb gen");
    reader.join().expect("reader");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error: "), "{stderr}");
}

#[test]
fn clash_text_names_each_element() {
    let sc = Scratch::new("names");
    let file = big_model(&sc);
    let out = plumb()
        .arg("clash")
        .arg(&file)
        .output()
        .expect("run plumb clash");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    let line = text
        .lines()
        .find(|l| l.contains(" <-> "))
        .expect("the generated model has clashes");
    // `#<id> <IfcType> '<name>' <-> #<id> <IfcType> '<name>'`
    let (a, b) = line.trim_start().split_once(" <-> ").expect("pair");
    for side in [a, b.split("  ").next().expect("element")] {
        assert!(side.starts_with('#'), "{line}");
        assert!(side.contains(" Ifc"), "{line}");
        assert!(side.ends_with('\''), "{line}");
        assert_eq!(side.matches('\'').count(), 2, "{line}");
    }
}
