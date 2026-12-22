//! Acceptance tests for v0.5.0 (docs/ARCHITECTURE.md, "Safe saves"): a command that writes its file
//! to stdout says everything else on stderr. Unix only: other systems have no name for it.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn plumb(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(args)
        .output()
        .expect("plumb runs")
}

/// A generated model in a folder of its own.
fn model(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v050_stream-{name}"));
    std::fs::create_dir_all(&dir).expect("scratch directory");
    let path = dir.join("model.ifc");
    let out = plumb(&["gen", "--storeys", "1", "-o", path.to_str().unwrap()]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("wrote '"));
    assert!(out.stderr.is_empty());
    path
}

/// The stream is exactly the file that the same command writes, and stderr says what it did.
fn check(args: &[&str], file: &Path, says: &str) {
    for name in ["-", "/dev/stdout", "/dev/fd/1", "/proc/self/fd/1"] {
        for json in [false, true] {
            if name != "/dev/stdout" && !Path::new(name).exists() {
                continue; // macOS has no /proc.
            }
            let mut args = args.to_vec();
            args.extend(["-o", name]);
            if json {
                args.push("--json");
            }
            let out = plumb(&args);
            let said = String::from_utf8(out.stderr).unwrap();
            assert!(out.status.success(), "{args:?}: {said}");
            assert!(
                out.stdout == std::fs::read(file).unwrap(),
                "{args:?}: the stream is not the file"
            );
            if json {
                let line: serde_json::Value = serde_json::from_str(&said).expect("one document");
                assert!(line.is_object(), "{said}");
            } else {
                assert!(said.contains(says), "{args:?}: {said}");
            }
        }
    }
}

#[test]
fn gen_convert_and_edit_keep_the_stream_clean() {
    let source = model("clean");
    let source_name = source.to_str().unwrap();
    check(&["gen", "--storeys", "1"], &source, "storeys 1");
    check(&["convert", source_name], &source, "entities, ");

    let ops = source.with_file_name("ops.json");
    std::fs::write(&ops, "[]").unwrap();
    let ops = ops.to_str().unwrap();
    check(
        &["edit", source_name, "--ops", ops],
        &source,
        "applied 0 operation(s)",
    );
}

#[test]
fn render_keeps_the_stream_clean() {
    let source = model("picture");
    let png = source.with_file_name("picture.png");
    let args = [
        "render",
        source.to_str().unwrap(),
        "--width",
        "64",
        "--height",
        "48",
    ];
    let mut to_file = args.to_vec();
    to_file.extend(["-o", png.to_str().unwrap()]);
    assert!(plumb(&to_file).status.success());
    let mut to_stream = args.to_vec();
    to_stream.extend(["-o", "/dev/stdout"]);
    let out = plumb(&to_stream);
    assert!(out.status.success());
    assert!(out.stdout == std::fs::read(&png).unwrap());
    assert_eq!(String::from_utf8(out.stderr).unwrap(), "/dev/stdout\n");
}

/// Only Linux: there the name of the standard output is a link to the file that it goes to.
#[cfg(target_os = "linux")]
#[test]
fn a_revit_file_that_the_shell_has_emptied_is_told() {
    let source = model("emptied");
    let target = source.with_file_name("project.rvt");
    let source = source.to_str().unwrap();
    for (before, told) in [("", true), ("a project", false)] {
        std::fs::write(&target, before).unwrap();
        let out = std::fs::OpenOptions::new()
            .append(true)
            .open(&target)
            .unwrap();
        let done = Command::new(env!("CARGO_BIN_EXE_plumb"))
            .args(["convert", source, "-o", "/dev/stdout"])
            .stdout(out)
            .output()
            .unwrap();
        assert_eq!(done.status.code(), Some(1));
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(said.contains("plumb never writes Revit files"), "{said}");
        let why = "(the file is empty: with > the shell empties a file before plumb starts)";
        assert_eq!(said.contains(why), told, "{said}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), before);
    }
}
