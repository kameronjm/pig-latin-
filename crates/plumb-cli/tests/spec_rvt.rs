//! Acceptance suite for the v0.4 CLI changes: Revit files on every subcommand, `convert`, the
//! `info` source line and the `bench` import stage.

mod common;

use common::{
    arg, assert_failure, json_line, plumb, plumb_with_stdin, status_of, stderr_of, stdout_of,
    TempDir,
};
use serde_json::{json, Value};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

fn synthetic() -> String {
    arg(&fixture("synthetic-2024.rvt"))
}

#[test]
fn info_json_has_the_revit_source() {
    let out = plumb(["info", &synthetic(), "--json"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let v = json_line(&out);
    assert_eq!(v["source"]["version"], json!(2024));
    assert_eq!(v["source"]["build"], json!("20230101_0000(x64)"));
    assert_eq!(v["source"]["reader"], json!("rvt-rs 0.29.0"));
    assert_eq!(v["source"]["partial"], json!(false));
    assert_eq!(v["schema"], json!("IFC4"));
    assert_eq!(v["entities"], json!(24));
    assert_eq!(v["elements"], json!(0));
}

#[test]
fn info_json_of_an_ifc_file_has_a_null_source() {
    let out = plumb(["info", &arg(&fixture("synthetic-2024.ifc")), "--json"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let v = json_line(&out);
    assert!(v.get("source").is_some(), "source key missing: {v}");
    assert_eq!(v["source"], Value::Null);
}

#[test]
fn info_text_has_the_source_line() {
    let out = plumb(["info", &synthetic()]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert!(
        text.lines()
            .any(|line| line
                == "source: Revit 2024, build 20230101_0000(x64), read with rvt-rs 0.29.0"),
        "{text}"
    );
    assert!(!text.contains("partial read"), "{text}");
    assert!(!text.contains("note: "), "{text}");
}

#[test]
fn convert_writes_ifc() {
    let dir = TempDir::new("convert");
    let target = dir.file("x.ifc");
    let out = plumb(["convert", &synthetic(), "-o", &arg(&target), "--json"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let v = json_line(&out);
    assert_eq!(v["source"]["version"], json!(2024));
    assert_eq!(v["entities"], json!(24));
    assert_eq!(v["elements"], json!(0));
    let size = std::fs::metadata(&target).expect("written").len();
    assert_eq!(v["bytes"], json!(size));
    let reopened = plumb(["info", &arg(&target), "--json"]);
    let r = json_line(&reopened);
    assert_eq!(r["source"], Value::Null);
    assert_eq!(r["entities"], json!(24));
}

#[test]
fn convert_text_output() {
    let dir = TempDir::new("convert_text");
    let target = dir.file("y.ifc");
    let out = plumb(["convert", &synthetic(), "-o", &arg(&target)]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert_eq!(
        stdout_of(&out).trim_end(),
        format!("wrote '{}' (24 entities, 0 elements)", arg(&target))
    );
}

#[test]
fn convert_refuses_a_revit_target() {
    let dir = TempDir::new("convert_refuse");
    let target = dir.file("x.rvt");
    let out = plumb(["convert", &synthetic(), "-o", &arg(&target)]);
    assert_failure(&out);
    assert!(!target.exists(), "a .rvt file was written");
}

#[test]
fn edit_refuses_a_revit_target() {
    let dir = TempDir::new("edit_refuse");
    let ops = dir.file("ops.json");
    std::fs::write(&ops, "[]").expect("ops");
    let target = dir.file("edited.RFA");
    let out = plumb([
        "edit",
        &synthetic(),
        "--ops",
        &arg(&ops),
        "-o",
        &arg(&target),
    ]);
    assert_failure(&out);
    assert!(!target.exists());
}

#[test]
fn bench_imports_a_revit_file() {
    let out = plumb(["bench", &synthetic(), "--runs", "1", "--json"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let v = json_line(&out);
    assert_eq!(v["source_format"], json!("revit"));
    assert!(v["import_ms"].is_number(), "{v}");
    let step_len = std::fs::metadata(fixture("synthetic-2024.ifc"))
        .expect("fixture")
        .len();
    assert_eq!(v["step_bytes"], json!(step_len));
    let rvt_len = std::fs::metadata(fixture("synthetic-2024.rvt"))
        .expect("fixture")
        .len();
    assert_eq!(v["bytes"], json!(rvt_len));
    assert_eq!(v["entities"], json!(24));
    assert_eq!(v["runs"], json!(1));
}

#[test]
fn bench_of_an_ifc_file_has_no_import_stage() {
    let path = fixture("synthetic-2024.ifc");
    let out = plumb(["bench", &arg(&path), "--runs", "1", "--json"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let v = json_line(&out);
    assert_eq!(v["source_format"], json!("ifc"));
    assert_eq!(v["import_ms"], Value::Null);
    assert_eq!(v["step_bytes"], v["bytes"]);
}

#[test]
fn bench_text_has_an_import_line_for_revit() {
    let out = plumb(["bench", &synthetic(), "--runs", "1"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    let import = text
        .lines()
        .position(|l| l.trim_start().starts_with("import"));
    let parse = text
        .lines()
        .position(|l| l.trim_start().starts_with("parse"));
    assert!(
        matches!((import, parse), (Some(i), Some(p)) if i < p),
        "{text}"
    );
}

#[test]
fn mcp_serves_a_revit_file() {
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"spec","version":"0"}}}"#;
    let call = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"query","arguments":{}}}"#;
    let out = plumb_with_stdin(["mcp", &synthetic()], &format!("{init}\n{call}\n"));
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let lines: Vec<Value> = stdout_of(&out)
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON line"))
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let instructions = lines[0]["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.contains("Revit"), "{instructions}");
    let text = lines[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    let summary: Value = serde_json::from_str(text).expect("summary JSON");
    assert_eq!(summary["source"]["version"], json!(2024));
}

#[test]
fn search_render_and_clash_accept_a_revit_file() {
    let dir = TempDir::new("rvt_commands");
    // The Revit file and the IFC text it imports to give the same answers.
    let ifc = arg(&fixture("synthetic-2024.ifc"));
    for command in ["search", "clash"] {
        let from_rvt = plumb([command, &synthetic(), "--json"]);
        assert_eq!(status_of(&from_rvt), 0, "{}", stderr_of(&from_rvt));
        let from_ifc = plumb([command, &ifc, "--json"]);
        assert_eq!(json_line(&from_rvt), json_line(&from_ifc), "{command}");
    }
    let png = dir.file("v.png");
    let out = plumb([
        "render",
        &synthetic(),
        "-o",
        &arg(&png),
        "--width",
        "64",
        "--height",
        "48",
    ]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let bytes = std::fs::read(&png).expect("png written");
    assert_eq!(common::png_size(&bytes), (64, 48));
}

#[test]
fn version_is_unchanged() {
    let out = plumb(["--version"]);
    assert_eq!(
        stdout_of(&out).trim_end(),
        concat!("plumb ", env!("CARGO_PKG_VERSION"))
    );
}
