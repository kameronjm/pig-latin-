//! Acceptance suite for the v0.4 Session changes: Revit files opened through plumb-rvt,
//! `eid:` references and the refusal to write over Revit files.

use plumb_core::{CoreError, PlumbTools, Session};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use plumb_rvt::CFB_MAGIC;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

fn tmp_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_rvt-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// Five walls: Tag '198694' (#5), Tag '7' twice (#6, #7), GlobalId 'eid:999' without a tag (#8)
/// and Tag '0042' (#9).
const TAGGED: &str = "ISO-10303-21;
HEADER;
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((0.,0.,0.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('1aaaaaaaaaaaaaaaaaaaaa',$,'Wall A',$,$,#4,$,'198694',.STANDARD.);
#6=IFCWALL('1bbbbbbbbbbbbbbbbbbbbb',$,'Wall B',$,$,#4,$,'7',.STANDARD.);
#7=IFCWALL('1ccccccccccccccccccccc',$,'Wall C',$,$,#4,$,'7',.STANDARD.);
#8=IFCWALL('eid:999',$,'Wall D',$,$,#4,$,$,.STANDARD.);
#9=IFCWALL('1ddddddddddddddddddddd',$,'Wall E',$,$,#4,$,'0042',.STANDARD.);
ENDSEC;
END-ISO-10303-21;
";

fn tagged() -> Session {
    Session::from_bytes(TAGGED.as_bytes()).expect("tagged file parses")
}

fn check_synthetic_session(session: &mut Session) {
    let source = session.source().expect("a Revit file has a source").clone();
    assert_eq!(source.version, Some(2024));
    assert_eq!(source.build.as_deref(), Some("20230101_0000(x64)"));
    assert_eq!(source.reader, "rvt-rs 0.29.0");
    assert!(!source.partial);
    assert!(source.notes.is_empty());
    assert_eq!(session.file().len(), 24);
    let summary = session.summary();
    assert_eq!(summary.source.as_ref(), Some(&source));
    assert_eq!(summary.schema, "IFC4");
    assert_eq!(summary.entities, 24);
    assert_eq!(summary.elements, 0);
    assert_eq!(summary.spatial, 2);
    let value = serde_json::to_value(&summary).expect("summary serializes");
    assert_eq!(value["source"]["version"], json!(2024));
    assert_eq!(value["source"]["reader"], json!("rvt-rs 0.29.0"));
    assert_eq!(value["source"]["partial"], json!(false));
    assert_eq!(value["source"]["notes"], json!([]));
}

#[test]
fn open_reads_a_revit_file() {
    let path = fixture("synthetic-2024.rvt");
    let mut session = Session::open(&path).expect("opens");
    assert_eq!(session.path(), Some(path.as_path()));
    check_synthetic_session(&mut session);
}

#[test]
fn from_bytes_reads_a_revit_file() {
    let bytes = std::fs::read(fixture("synthetic-2024.rvt")).expect("fixture");
    let mut session = Session::from_bytes(&bytes).expect("reads");
    assert_eq!(session.path(), None);
    check_synthetic_session(&mut session);
}

#[test]
fn revit_detection_ignores_the_extension() {
    let dir = tmp_dir("extension");
    let disguised = dir.join("model.ifc");
    std::fs::copy(fixture("synthetic-2024.rvt"), &disguised).expect("copy");
    let session = Session::open(&disguised).expect("opens by content");
    assert!(session.source().is_some());
    let plain = dir.join("model.rvt");
    std::fs::copy(fixture("synthetic-2024.ifc"), &plain).expect("copy");
    let session = Session::open(&plain).expect("IFC text under a .rvt name opens as IFC");
    assert!(session.source().is_none());
    assert_eq!(session.file().len(), 24);
}

#[test]
fn ifc_file_has_no_source() {
    let mut session = tagged();
    assert!(session.source().is_none());
    let summary = session.summary();
    assert!(summary.source.is_none());
    let text = serde_json::to_string(&summary).expect("serializes");
    assert!(text.contains("\"source\":null"), "{text}");
}

#[test]
fn bad_revit_bytes_are_a_revit_error() {
    let mut bytes = CFB_MAGIC.to_vec();
    bytes.extend(std::iter::repeat_n(0xAB, 4096));
    match Session::from_bytes(&bytes) {
        Err(CoreError::Revit(_)) => {}
        Err(other) => panic!("expected CoreError::Revit, got {other:?}"),
        Ok(_) => panic!("garbage opened"),
    }
    let dir = tmp_dir("bad");
    let path = dir.join("broken.rvt");
    std::fs::write(&path, &bytes).expect("write");
    assert!(matches!(Session::open(&path), Err(CoreError::Revit(_))));
}

#[test]
fn eid_resolves_by_tag() {
    let session = tagged();
    assert_eq!(session.resolve("eid:198694"), Some(5));
    assert_eq!(session.resolve("  EID:198694\t"), Some(5));
    assert_eq!(session.resolve("Eid:0042"), Some(9));
    // The first match in elements() order.
    let first_seven = session
        .index()
        .elements()
        .iter()
        .find(|info| info.tag.as_deref() == Some("7"))
        .map(|info| info.id);
    assert!(first_seven.is_some());
    assert_eq!(session.resolve("eid:7"), first_seven);
}

#[test]
fn eid_misses_are_none() {
    let session = tagged();
    for reference in [
        "eid:",
        "eid:12a",
        "eid:-1",
        "eid:31337",
        "eid: 198694",
        "eid:42",
        "eid:+7",
        "eid:7.0",
    ] {
        assert_eq!(session.resolve(reference), None, "{reference:?}");
    }
    // A GlobalId spelled like an ElementId reference is never looked up as a GlobalId.
    assert_eq!(session.resolve("eid:999"), None);
    assert_eq!(
        session.index().by_global_id("eid:999").map(|i| i.id),
        Some(8)
    );
}

#[test]
fn older_reference_forms_still_resolve() {
    let session = tagged();
    assert_eq!(session.resolve("#6"), Some(6));
    assert_eq!(session.resolve("9"), Some(9));
    assert_eq!(session.resolve("1aaaaaaaaaaaaaaaaaaaaa"), Some(5));
    assert_eq!(session.resolve("198694"), None);
}

fn assert_refused(session: &Session, path: &Path) {
    match session.save(path) {
        Err(CoreError::Invalid(message)) => {
            assert!(message.contains("IFC"), "{message}");
        }
        other => panic!("{}: expected Invalid, got {other:?}", path.display()),
    }
}

#[test]
fn save_refuses_revit_paths() {
    let dir = tmp_dir("refuse");
    let session = tagged();
    for name in ["out.rvt", "OUT.RFA", "t.rte", "t.Rft"] {
        let path = dir.join(name);
        assert_refused(&session, &path);
        assert!(!path.exists(), "{name} was written");
    }
}

#[test]
fn save_refuses_to_overwrite_a_compound_file() {
    let dir = tmp_dir("overwrite");
    let path = dir.join("looks-like.ifc");
    std::fs::copy(fixture("synthetic-2024.rvt"), &path).expect("copy");
    let before = std::fs::read(&path).expect("read");
    assert_refused(&tagged(), &path);
    assert_eq!(std::fs::read(&path).expect("read"), before, "file changed");
}

#[test]
fn save_writes_ifc_and_reopens() {
    let dir = tmp_dir("save");
    let session = Session::open(fixture("synthetic-2024.rvt")).expect("opens");
    let path = dir.join("synthetic.ifc");
    session.save(&path).expect("saves");
    let reopened = Session::open(&path).expect("re-opens");
    assert!(reopened.source().is_none());
    assert_eq!(reopened.file().len(), session.file().len());
    // An existing IFC file may be overwritten.
    tagged().save(&path).expect("overwrites IFC");
    assert_eq!(Session::open(&path).expect("re-opens").file().len(), 9);
}

fn text_of(result: &ToolResult) -> &str {
    match &result.content[0] {
        Content::Text(text) => text,
        other => panic!("first item is not text: {other:?}"),
    }
}

#[test]
fn mcp_query_resolves_eid() {
    let mut tools = PlumbTools::new(tagged());
    let result = tools.call("query", json!({"element": "eid:198694"}));
    assert!(!result.is_error, "{}", text_of(&result));
    let value: Value = serde_json::from_str(text_of(&result)).expect("JSON");
    assert_eq!(value["id"], json!(5));
    assert_eq!(value["tag"], json!("198694"));
    let missing = tools.call("query", json!({"element": "eid:31337"}));
    assert!(missing.is_error);
}

#[test]
fn mcp_summary_of_a_revit_model_has_its_source() {
    let session = Session::open(fixture("synthetic-2024.rvt")).expect("opens");
    let mut tools = PlumbTools::new(session);
    let result = tools.call("query", json!({}));
    assert!(!result.is_error, "{}", text_of(&result));
    let value: Value = serde_json::from_str(text_of(&result)).expect("JSON");
    assert_eq!(value["source"]["version"], json!(2024));
    let instructions = tools.instructions().expect("instructions");
    assert!(instructions.contains("Revit"), "{instructions}");
    assert!(instructions.contains("eid:"), "{instructions}");
}
