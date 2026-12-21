//! Acceptance suite for contract v0.4.1 in plumb-rvt: an import whose BasicFileInfo cannot be
//! read is partial (independent of the implementation).

use plumb_rvt::{import_bytes, import_path, READER};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

/// The synthetic fixture cut inside its BasicFileInfo stream.
fn cut_fixture() -> Vec<u8> {
    let bytes = std::fs::read(fixture("synthetic-2024.rvt")).expect("fixture");
    assert_eq!(bytes.len(), 20480);
    bytes[..16448].to_vec()
}

#[test]
fn a_file_whose_basic_file_info_cannot_be_read_imports_as_partial() {
    let import = import_bytes(cut_fixture()).expect("the cut file still imports");
    assert!(import.source.partial, "{:?}", import.source);
    assert_eq!(import.source.version, None);
    assert_eq!(import.source.build, None);
    assert_eq!(import.source.reader, READER);
    assert!(!import.source.notes.is_empty(), "{:?}", import.source);
}

#[test]
fn the_cut_file_gives_the_same_step_text_as_rvt_ifc() {
    let import = import_bytes(cut_fixture()).expect("imports");
    let expected = std::fs::read(fixture("synthetic-2024-cut16448.ifc")).expect("fixture");
    assert_eq!(import.step.len(), expected.len());
    assert!(import.step == expected, "STEP text differs from rvt-ifc's");
}

#[test]
fn the_whole_fixture_is_not_partial() {
    let import = import_path(fixture("synthetic-2024.rvt")).expect("imports");
    assert!(!import.source.partial);
    assert_eq!(import.source.version, Some(2024));
    assert!(import.source.notes.is_empty());
}

#[test]
fn the_cut_import_is_deterministic() {
    let a = import_bytes(cut_fixture()).expect("imports");
    let b = import_bytes(cut_fixture()).expect("imports");
    assert_eq!(a, b);
}
