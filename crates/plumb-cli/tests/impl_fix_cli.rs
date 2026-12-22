//! Closed stdout ends the command quietly (status 0, empty stderr), and clash text names elements.

mod common;

use std::io::Read;
use std::process::{Command, Stdio};

use common::*;

/// Generates the big model used by the pipe tests with the `plumb gen` binary.
fn big_model(dir: &TempDir) -> std::path::PathBuf {
    let path = dir.file("big.ifc");
    let path_s = arg(&path);
    let out = plumb([
        "gen",
        "-o",
        path_s.as_str(),
        "--storeys",
        "40",
        "--bays-x",
        "10",
        "--bays-y",
        "10",
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    path
}

/// Spawns `plumb` with stdout piped, reads the first chunk of output, drops the reader and waits.
/// A chunk rather than a line: a `--json` document is a single line, and a reader that waits for
/// the whole of it never closes the pipe while output is still pending.
/// Returns the status code and stderr text.
fn read_first_chunk_then_close(args: &[&str]) -> (i32, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb");
    let mut stdout = child.stdout.take().expect("stdout pipe");
    let mut first = [0u8; 256];
    let n = stdout.read(&mut first).expect("read first chunk");
    assert!(n > 0, "command printed nothing");
    drop(stdout);
    let out = child.wait_with_output().expect("wait for plumb");
    (status_of(&out), stderr_of(&out))
}

/// Pipes the command, reads one line and closes the reader; asserts a quiet status-0 exit.
fn assert_quiet_on_closed_stdout(args: &[&str]) {
    let (status, stderr) = read_first_chunk_then_close(args);
    assert_eq!(status, 0, "stderr: {stderr}");
    assert!(stderr.is_empty(), "stderr must be empty: {stderr:?}");
}

#[test]
fn search_text_survives_a_closed_pipe() {
    let dir = TempDir::new("pipe-search-text");
    let model = big_model(&dir);
    let model_s = arg(&model);
    assert_quiet_on_closed_stdout(&["search", model_s.as_str()]);
}

#[test]
fn search_json_survives_a_closed_pipe() {
    let dir = TempDir::new("pipe-search-json");
    let model = big_model(&dir);
    let model_s = arg(&model);
    assert_quiet_on_closed_stdout(&["search", model_s.as_str(), "--json"]);
}

#[test]
fn clash_text_survives_a_closed_pipe() {
    let dir = TempDir::new("pipe-clash-text");
    let model = big_model(&dir);
    let model_s = arg(&model);
    assert_quiet_on_closed_stdout(&["clash", model_s.as_str()]);
}

#[test]
fn info_survives_a_closed_pipe() {
    let dir = TempDir::new("pipe-info");
    let model = big_model(&dir);
    let model_s = arg(&model);
    assert_quiet_on_closed_stdout(&["info", model_s.as_str()]);
}

#[test]
fn closed_pipe_before_any_output_is_also_quiet() {
    let dir = TempDir::new("pipe-immediate");
    let model = big_model(&dir);
    let model_s = arg(&model);
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(["search", model_s.as_str()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait for plumb");
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert!(stderr_of(&out).is_empty());
}

#[test]
fn closed_pipe_does_not_hide_an_ordinary_error() {
    let dir = TempDir::new("pipe-missing");
    let missing = dir.file("missing.ifc");
    let missing_s = arg(&missing);
    let out = plumb(["search", missing_s.as_str()]);
    assert_failure(&out);
}

#[test]
fn full_pipe_output_is_unchanged() {
    let dir = TempDir::new("pipe-full");
    let model = big_model(&dir);
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str()]);
    assert_eq!(status_of(&out), 0);
    assert!(stdout_of(&out).starts_with("file: "));
    assert!(stderr_of(&out).is_empty());
}

#[test]
fn clash_text_labels_each_element_by_type_and_name_or_global_id() {
    let dir = TempDir::new("clash-labels");
    let model = big_model(&dir);
    let model_s = arg(&model);
    let out = plumb(["clash", model_s.as_str(), "--limit", "3"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = plumb(["clash", model_s.as_str(), "--limit", "3", "--json"]);
    let json = json_line(&json);
    let text = stdout_of(&out);
    let lines: Vec<&str> = text.lines().filter(|l| l.contains("<->")).collect();
    assert_eq!(lines.len(), 3, "{text}");
    for (line, row) in lines
        .iter()
        .zip(json["clashes"].as_array().expect("clashes"))
    {
        let label = |side: &str| {
            let e = &row[side];
            let name = e["name"].as_str().filter(|n| !n.is_empty());
            let fallback = e["global_id"].as_str().expect("guid");
            format!(
                "#{} {} '{}'",
                e["id"],
                e["ifc_type"].as_str().expect("type"),
                name.unwrap_or(fallback)
            )
        };
        let expected = format!("  {} <-> {}  ", label("a"), label("b"));
        assert!(
            line.starts_with(&expected),
            "expected {expected:?} in {line:?}"
        );
    }
}

#[test]
fn clash_json_is_unchanged_by_the_text_format() {
    let dir = TempDir::new("clash-json");
    let model = big_model(&dir);
    let model_s = arg(&model);
    let out = plumb(["clash", model_s.as_str(), "--limit", "2", "--json"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = json_line(&out);
    let first = &json["clashes"][0];
    assert!(first["a"]["global_id"].as_str().is_some());
    assert!(first["a"]["ifc_type"].as_str().is_some());
    assert_eq!(json["clashes"].as_array().map(Vec::len), Some(2));
}
