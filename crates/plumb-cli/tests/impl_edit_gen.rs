//! `plumb edit` round trips and `plumb gen` output and summary.

mod common;

use common::*;
use plumb_core::{Query, Session};
use plumb_gen::{generate, GenOptions};

/// Id of the first element whose name is exactly `name`, found through the CLI search.
fn id_of_named(model: &std::path::Path, name: &str) -> u64 {
    let model_s = arg(model);
    let out = plumb(["search", model_s.as_str(), "--name", name, "--json"]);
    let json = json_line(&out);
    json["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|e| e["name"] == name)
        .expect("named element")["id"]
        .as_u64()
        .expect("id")
}

#[test]
fn edit_set_name_round_trip_is_visible_when_reopened() {
    let dir = TempDir::new("edit-rename");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let id = id_of_named(&model, "B-L1-1");
    let ops = dir.file("ops.json");
    std::fs::write(
        &ops,
        format!(r#"[{{"op":"set_name","id":{id},"value":"Renamed Beam"}}]"#),
    )
    .expect("write ops");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert!(out_path.exists());

    let reopened = Session::open(&out_path).expect("reopen output");
    let row = reopened.row(id).expect("edited element still present");
    assert_eq!(row.name.as_deref(), Some("Renamed Beam"));
    // The input file is untouched.
    let original = Session::open(&model).expect("reopen input");
    assert_eq!(
        original.row(id).expect("row").name.as_deref(),
        Some("B-L1-1")
    );
}

#[test]
fn edit_json_reports_changeset_and_entity_count() {
    let dir = TempDir::new("edit-json");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let id = id_of_named(&model, "B-L1-2");
    let ops = dir.file("ops.json");
    std::fs::write(
        &ops,
        format!(r#"[{{"op":"set_description","id":{id},"value":"checked"}}]"#),
    )
    .expect("write ops");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
        "--json",
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = json_line(&out);
    assert_eq!(json["changeset"]["modified"], serde_json::json!([id]));
    assert_eq!(json["changeset"]["added"], serde_json::json!([]));
    assert_eq!(json["changeset"]["removed"], serde_json::json!([]));
    let reopened = Session::open(&out_path).expect("reopen output");
    assert_eq!(json["entities"], reopened.file().len());
}

#[test]
fn edit_delete_removes_the_element_from_the_output() {
    let dir = TempDir::new("edit-delete");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let id = id_of_named(&model, "B-L1-3");
    let ops = dir.file("ops.json");
    std::fs::write(&ops, format!(r#"[{{"op":"delete","id":{id}}}]"#)).expect("write ops");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
        "--json",
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    // (v0.5.0) What only the beam used, its placement and its shape, goes with it.
    let removed = json_line(&out)["changeset"]["removed"].clone();
    let removed = removed.as_array().expect("a list");
    assert!(removed.contains(&serde_json::json!(id)), "{removed:?}");
    let left = Session::open(&out_path).expect("reopen").file().len();
    let before = Session::open(&model).expect("open").file().len();
    assert_eq!(left, before - removed.len());

    let reopened = Session::open(&out_path).expect("reopen");
    assert!(reopened.row(id).is_none());
    let beams = reopened.search(&Query {
        types: vec!["IfcBeam".into()],
        ..Query::default()
    });
    assert_eq!(beams.len(), 92);
}

#[test]
fn edit_with_a_bad_ops_file_is_an_error_and_writes_nothing() {
    let dir = TempDir::new("edit-badjson");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let ops = dir.file("ops.json");
    std::fs::write(&ops, "{ this is not json").expect("write");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_failure(&out);
    assert!(!out_path.exists());
}

#[test]
fn edit_with_an_object_instead_of_an_array_is_an_error() {
    let dir = TempDir::new("edit-object");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let ops = dir.file("ops.json");
    std::fs::write(&ops, r#"{"op":"delete","id":1}"#).expect("write");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_failure(&out);
    assert!(!out_path.exists());
}

#[test]
fn edit_of_an_unknown_element_is_an_error_and_writes_nothing() {
    let dir = TempDir::new("edit-unknown");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let ops = dir.file("ops.json");
    std::fs::write(&ops, r#"[{"op":"set_name","id":999999999,"value":"x"}]"#).expect("write");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_failure(&out);
    assert!(stderr_of(&out).contains("999999999"));
    assert!(!out_path.exists());
}

#[test]
fn edit_with_a_missing_ops_file_is_an_error() {
    let dir = TempDir::new("edit-noops");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let ops = dir.file("absent.json");
    let out_path = dir.file("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_failure(&out);
}

#[test]
fn edit_with_an_unwritable_output_is_an_error() {
    let dir = TempDir::new("edit-unwritable");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let ops = dir.file("ops.json");
    std::fs::write(&ops, "[]").expect("write");
    let out_path = dir.file("no-such-dir").join("out.ifc");
    let model_s = arg(&model);
    let ops_s = arg(&ops);
    let out_s = arg(&out_path);
    let out = plumb([
        "edit",
        model_s.as_str(),
        "--ops",
        ops_s.as_str(),
        "-o",
        out_s.as_str(),
    ]);
    assert_failure(&out);
}

#[test]
fn gen_writes_exactly_the_library_text() {
    let dir = TempDir::new("gen-text");
    let out_path = dir.file("gen.ifc");
    let out_s = arg(&out_path);
    let out = plumb(["gen", "-o", out_s.as_str()]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let (expected, _) = generate(&default_opts());
    assert_eq!(std::fs::read_to_string(&out_path).expect("read"), expected);
}

#[test]
fn gen_json_has_the_summary_field_names_and_values() {
    let dir = TempDir::new("gen-json");
    let out_path = dir.file("gen.ifc");
    let out_s = arg(&out_path);
    let out = plumb(["gen", "-o", out_s.as_str(), "--json"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = json_line(&out);
    let (_, summary) = generate(&default_opts());
    let object = json.as_object().expect("object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "beams",
            "columns",
            "doors",
            "ducts",
            "entities",
            "expected_duct_beam_clashes",
            "slabs",
            "storeys",
            "walls"
        ]
    );
    assert_eq!(json["storeys"], summary.storeys);
    assert_eq!(json["columns"], summary.columns);
    assert_eq!(json["beams"], summary.beams);
    assert_eq!(json["slabs"], summary.slabs);
    assert_eq!(json["walls"], summary.walls);
    assert_eq!(json["doors"], summary.doors);
    assert_eq!(json["ducts"], summary.ducts);
    assert_eq!(json["expected_duct_beam_clashes"], 9);
    assert_eq!(json["entities"], summary.entities);
}

#[test]
fn gen_flags_drive_the_options() {
    let dir = TempDir::new("gen-flags");
    let out_path = dir.file("gen.ifc");
    let out_s = arg(&out_path);
    let out = plumb([
        "gen",
        "-o",
        out_s.as_str(),
        "--storeys",
        "1",
        "--bays-x",
        "2",
        "--bays-y",
        "2",
        "--bay-size",
        "4.5",
        "--storey-height",
        "3",
        "--ducts",
        "4",
        "--metres",
        "--seed",
        "7",
        "--no-clash-ducts",
        "--json",
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let opts = GenOptions {
        storeys: 1,
        bays_x: 2,
        bays_y: 2,
        bay_size: 4.5,
        storey_height: 3.0,
        ducts_per_storey: 4,
        clash_ducts: false,
        millimetres: false,
        seed: 7,
    };
    let (expected_text, expected) = generate(&opts);
    assert_eq!(
        std::fs::read_to_string(&out_path).expect("read"),
        expected_text
    );
    let json = json_line(&out);
    assert_eq!(json["storeys"], 1);
    assert_eq!(json["ducts"], expected.ducts);
    assert_eq!(json["expected_duct_beam_clashes"], 0);
    assert_eq!(json["entities"], expected.entities);

    // The written file reports metre units.
    let session = Session::open(&out_path).expect("reopen");
    assert_eq!(session.index().length_scale(), 1.0);
}

#[test]
fn gen_output_reopens_with_the_generated_counts() {
    let dir = TempDir::new("gen-reopen");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let session = open_session(&model);
    assert_eq!(session.index().elements().len(), 177);
    let beams = session.search(&Query {
        types: vec!["IfcBeam".into()],
        ..Query::default()
    });
    assert_eq!(beams.len(), summary.beams);
}

#[test]
fn gen_with_zero_storeys_is_an_error() {
    let dir = TempDir::new("gen-zero");
    let out_path = dir.file("gen.ifc");
    let out_s = arg(&out_path);
    let out = plumb(["gen", "-o", out_s.as_str(), "--storeys", "0"]);
    assert_failure(&out);
    assert!(!out_path.exists());
}

#[test]
fn gen_with_non_positive_bay_size_is_an_error() {
    let dir = TempDir::new("gen-bay");
    let out_path = dir.file("gen.ifc");
    let out_s = arg(&out_path);
    assert_failure(&plumb(["gen", "-o", out_s.as_str(), "--bay-size=0"]));
    assert_failure(&plumb(["gen", "-o", out_s.as_str(), "--storey-height=-2"]));
}

#[test]
fn gen_into_a_missing_directory_is_an_error() {
    let dir = TempDir::new("gen-nodir");
    let out_path = dir.file("missing").join("gen.ifc");
    let out_s = arg(&out_path);
    assert_failure(&plumb(["gen", "-o", out_s.as_str()]));
}

#[test]
fn gen_requires_an_output_path() {
    assert_failure(&plumb(["gen"]));
}
