//! Acceptance suite for safe saves in plumb-cli (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Safe
//! saves"): when writing fails, the file that was there is still there.
#![cfg(unix)]

mod common;

use common::{arg, default_opts, write_model, TempDir};
use std::process::Command;

/// Runs `plumb` with files limited to `blocks` blocks of 512 or 1024 bytes, so that a write fails
/// part of the way with "File too large".
fn plumb_with_file_limit(blocks: u32, args: &[String]) -> std::process::Output {
    let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    Command::new("sh")
        .arg("-c")
        .arg(format!(
            "trap '' XFSZ; ulimit -f {blocks}; exec '{}' {}",
            env!("CARGO_BIN_EXE_plumb"),
            quoted.join(" ")
        ))
        .output()
        .expect("sh runs")
}

#[test]
fn no_command_destroys_the_old_file_when_the_disk_is_full() {
    let dir = TempDir::new("v050-safe");
    let (model, _) = write_model(&dir, "gen.ifc", &default_opts());
    let ops = dir.file("ops.json");
    std::fs::write(&ops, r#"[{"op":"set_name","id":609,"value":"x"}]"#).unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let ifc = out.join("keep.ifc");
    let png = out.join("keep.png");
    for (what, target, args) in [
        (
            "convert",
            &ifc,
            vec!["convert".into(), arg(&model), "-o".into(), arg(&ifc)],
        ),
        (
            "edit",
            &ifc,
            vec![
                "edit".into(),
                arg(&model),
                "--ops".into(),
                arg(&ops),
                "-o".into(),
                arg(&ifc),
            ],
        ),
        ("gen", &ifc, vec!["gen".into(), "-o".into(), arg(&ifc)]),
        (
            "render",
            &png,
            vec!["render".into(), arg(&model), "-o".into(), arg(&png)],
        ),
    ] {
        std::fs::write(target, "what was there before").unwrap();
        let output = plumb_with_file_limit(2, &args);
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(1), "{what}: {stderr}");
        assert!(
            stderr.starts_with(&format!("error: cannot write '{}': ", target.display())),
            "{what}: {stderr}"
        );
        assert_eq!(
            std::fs::read(target).unwrap(),
            b"what was there before",
            "{what}"
        );
        let left = std::fs::read_dir(&out).unwrap().count();
        assert_eq!(left, 1, "{what}: a temporary file is left behind");
        std::fs::remove_file(target).unwrap();
    }
}

#[test]
fn a_bare_file_name_is_written_in_the_current_directory() {
    let dir = TempDir::new("v050-bare");
    for _ in 0..2 {
        let output = Command::new(env!("CARGO_BIN_EXE_plumb"))
            .args(["gen", "-o", "bare.ifc", "--storeys", "1"])
            .current_dir(dir.path())
            .output()
            .expect("plumb runs");
        assert!(output.status.success());
    }
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["bare.ifc"]);
}
