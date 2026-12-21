//! Acceptance suite for plumb-rvt (contract v0.4.0, "plumb-rvt: Revit files through rvt-rs").

use plumb_rvt::{import_bytes, import_path, is_revit, RevitImport, RvtError, CFB_MAGIC, READER};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

#[test]
fn is_revit_checks_the_compound_file_signature() {
    assert!(is_revit(&CFB_MAGIC));
    let mut longer = CFB_MAGIC.to_vec();
    longer.extend_from_slice(b"anything at all");
    assert!(is_revit(&longer));
    assert!(!is_revit(b"ISO-10303-21;\nHEADER;\n"));
    assert!(!is_revit(b""));
    assert!(!is_revit(&CFB_MAGIC[..7]));
}

#[test]
fn ifc_bytes_are_not_revit() {
    let ifc = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let err = import_bytes(ifc.to_vec()).unwrap_err();
    assert!(matches!(err, RvtError::NotRevit), "{err:?}");
    assert_eq!(err.to_string(), "not a Revit file");
}

#[test]
fn garbage_after_the_signature_is_a_read_error() {
    for tail_len in [0usize, 600, 4096] {
        let mut bytes = CFB_MAGIC.to_vec();
        bytes.extend(std::iter::repeat_n(0xAB, tail_len));
        let err = import_bytes(bytes).unwrap_err();
        assert!(matches!(err, RvtError::Read(_)), "{tail_len}: {err:?}");
        assert!(
            err.to_string().starts_with("cannot read the Revit file: "),
            "{err}"
        );
    }
}

#[test]
fn missing_file_is_io() {
    let err = import_path(fixture("does-not-exist.rvt")).unwrap_err();
    assert!(matches!(err, RvtError::Io(_)), "{err:?}");
}

fn check_synthetic(import: &RevitImport) {
    let expected = std::fs::read(fixture("synthetic-2024.ifc")).expect("expected IFC fixture");
    assert!(
        import.step == expected,
        "STEP text differs from rvt-ifc's: {} bytes vs {} expected",
        import.step.len(),
        expected.len()
    );
    assert_eq!(import.source.version, Some(2024));
    assert_eq!(import.source.build.as_deref(), Some("20230101_0000(x64)"));
    assert_eq!(import.source.reader, READER);
    assert!(!import.source.partial);
    assert!(import.source.notes.is_empty(), "{:?}", import.source.notes);
}

#[test]
fn reader_names_the_pinned_rvt_rs() {
    assert_eq!(READER, "rvt-rs 0.29.0");
}

#[test]
fn synthetic_fixture_imports_through_path() {
    let import = import_path(fixture("synthetic-2024.rvt")).expect("imports");
    check_synthetic(&import);
}

#[test]
fn synthetic_fixture_imports_through_bytes() {
    let bytes = std::fs::read(fixture("synthetic-2024.rvt")).expect("fixture");
    assert!(is_revit(&bytes));
    let import = import_bytes(bytes).expect("imports");
    check_synthetic(&import);
}

#[test]
fn import_is_deterministic() {
    let a = import_path(fixture("synthetic-2024.rvt")).expect("imports");
    let b = import_path(fixture("synthetic-2024.rvt")).expect("imports");
    assert_eq!(a, b);
}
