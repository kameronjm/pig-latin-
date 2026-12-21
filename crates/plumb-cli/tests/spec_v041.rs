//! Acceptance suite for contract v0.4.1 in plumb-cli: no subcommand writes a Revit file
//! (`render -o` and `gen -o` check their output; `convert` and `edit` refuse through
//! `Session::save`). Unix only: it makes symbolic links.
#![cfg(unix)]

mod common;

use common::{arg, assert_failure, plumb, status_of, stderr_of, TempDir};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

fn model() -> String {
    arg(&fixture("synthetic-2024.ifc"))
}

/// Asserts a refused write: exit 1, one `error:` line that mentions Revit, nothing on stdout.
fn assert_refused(out: &std::process::Output) {
    assert_failure(out);
    assert!(stderr_of(out).contains("Revit"), "{}", stderr_of(out));
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// The writes to check: `render` and `gen` to `target`.
fn writes(target: &Path) -> Vec<Vec<String>> {
    vec![
        vec![
            "render".into(),
            model(),
            "-o".into(),
            arg(target),
            "--width".into(),
            "32".into(),
            "--height".into(),
            "24".into(),
        ],
        vec!["gen".into(), "-o".into(), arg(target)],
    ]
}

#[test]
fn render_and_gen_refuse_a_revit_name_and_create_nothing() {
    let dir = TempDir::new("v041-name");
    for name in ["x.rvt", "X.RFA", "t.rte", "t.Rft", ".rvt"] {
        let target = dir.path().join(name);
        for args in writes(&target) {
            let out = plumb(&args);
            assert_refused(&out);
            assert!(!exists(&target), "{args:?} created {name}");
        }
    }
}

#[test]
fn render_and_gen_leave_an_existing_revit_file_unchanged() {
    let dir = TempDir::new("v041-existing");
    let revit = std::fs::read(fixture("synthetic-2024.rvt")).expect("fixture");
    for name in ["model.rvt", "model.ifc", "picture.png"] {
        let target = dir.path().join(name);
        std::fs::write(&target, &revit).expect("copy");
        for args in writes(&target) {
            let out = plumb(&args);
            assert_refused(&out);
            assert_eq!(
                std::fs::read(&target).expect("read"),
                revit,
                "{args:?} changed {name}"
            );
        }
    }
}

#[test]
fn every_write_refuses_a_dangling_link_to_a_revit_name() {
    let dir = TempDir::new("v041-link");
    let link = dir.path().join("out.ifc");
    symlink("behind.rvt", &link).expect("link");
    let behind = dir.path().join("behind.rvt");
    let ops = dir.path().join("ops.json");
    std::fs::write(&ops, "[]").expect("ops");
    let mut all = writes(&link);
    all.push(vec!["convert".into(), model(), "-o".into(), arg(&link)]);
    all.push(vec![
        "edit".into(),
        model(),
        "--ops".into(),
        arg(&ops),
        "-o".into(),
        arg(&link),
    ]);
    for args in all {
        let out = plumb(&args);
        assert_refused(&out);
        assert!(!exists(&behind), "{args:?} wrote behind the link");
    }
}

#[test]
fn convert_and_edit_refuse_the_bare_name_rvt() {
    let dir = TempDir::new("v041-bare");
    let target = dir.path().join(".rvt");
    let ops = dir.path().join("ops.json");
    std::fs::write(&ops, "[]").expect("ops");
    for args in [
        vec!["convert".to_string(), model(), "-o".into(), arg(&target)],
        vec![
            "edit".to_string(),
            model(),
            "--ops".into(),
            arg(&ops),
            "-o".into(),
            arg(&target),
        ],
    ] {
        let out = plumb(&args);
        assert_refused(&out);
        assert!(!exists(&target));
    }
}

#[test]
fn render_and_gen_still_write_ordinary_paths() {
    let dir = TempDir::new("v041-ok");
    let png = dir.path().join("view.png");
    let out = plumb(writes(&png).remove(0));
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert!(std::fs::read(&png).expect("png").starts_with(b"\x89PNG"));
    let ifc = dir.path().join("gen.ifc");
    let out = plumb(["gen", "-o", &arg(&ifc)]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert!(std::fs::read(&ifc)
        .expect("ifc")
        .starts_with(b"ISO-10303-21"));
}
