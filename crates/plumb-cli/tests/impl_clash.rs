//! `plumb clash`: report contents, limits, clearance, exit status and error paths.

mod common;

use common::*;
use plumb_core::{ClashSpec, Query};
use plumb_gen::GenOptions;

fn clash_json(model: &std::path::Path, extra: &[&str]) -> serde_json::Value {
    let model_s = arg(model);
    let mut args = vec!["clash", model_s.as_str()];
    args.extend_from_slice(extra);
    args.push("--json");
    let out = plumb(args);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    json_line(&out)
}

#[test]
fn duct_beam_clash_total_equals_generator_expectation() {
    let dir = TempDir::new("clash-expected");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    assert_eq!(json["total"], summary.expected_duct_beam_clashes);
    assert_eq!(json["total"], 9);
    assert_eq!(json["set_a"], summary.ducts);
    assert_eq!(json["set_b"], summary.beams);
    assert_eq!(
        json["clashes"].as_array().expect("clashes").len(),
        summary.expected_duct_beam_clashes
    );
}

#[test]
fn every_reported_clash_pairs_a_duct_with_a_beam() {
    let dir = TempDir::new("clash-pairs");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    for clash in json["clashes"].as_array().expect("clashes") {
        assert_eq!(clash["a"]["ifc_type"], "IfcDuctSegment");
        assert_eq!(clash["b"]["ifc_type"], "IfcBeam");
        assert_eq!(clash["kind"], "hard");
        assert!(clash["point"].as_array().expect("point").len() == 3);
    }
}

#[test]
fn clash_json_matches_the_library_report() {
    let dir = TempDir::new("clash-lib");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb([
        "clash",
        model_s.as_str(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--json",
    ]);
    assert_eq!(status_of(&out), 0);
    let mut session = open_session(&model);
    let spec = ClashSpec {
        a: Query {
            types: vec!["IfcDuctSegment".into()],
            ..Query::default()
        },
        b: Some(Query {
            types: vec!["IfcBeam".into()],
            ..Query::default()
        }),
        ..ClashSpec::default()
    };
    let report = session.clash(&spec);
    let expected = serde_json::to_string(&report).expect("report json");
    assert_eq!(stdout_of(&out), format!("{expected}\n"));
}

#[test]
fn single_set_clash_without_b_tests_set_a_against_itself() {
    let dir = TempDir::new("clash-single");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment"]);
    assert_eq!(json["set_b"], 0);
    assert_eq!(json["set_a"], 6);
    assert!(json["total"].is_u64());
}

#[test]
fn default_a_is_every_element() {
    let dir = TempDir::new("clash-all");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &[]);
    let elements = summary.columns
        + summary.beams
        + summary.slabs
        + summary.walls
        + summary.doors
        + summary.ducts;
    assert_eq!(json["set_a"], elements);
    assert_eq!(json["set_b"], 0);
}

#[test]
fn clash_limit_truncates_clashes_but_not_total() {
    let dir = TempDir::new("clash-limit");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(
        &model,
        &["--a", "IfcDuctSegment", "--b", "IfcBeam", "--limit", "3"],
    );
    assert_eq!(json["total"], summary.expected_duct_beam_clashes);
    assert_eq!(json["clashes"].as_array().expect("clashes").len(), 3);
}

#[test]
fn clash_without_limit_reports_all_clashes() {
    let dir = TempDir::new("clash-nolimit");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    assert_eq!(
        json["clashes"].as_array().expect("clashes").len(),
        summary.expected_duct_beam_clashes
    );
}

#[test]
fn clash_free_model_gives_zero_total_and_exit_zero() {
    let dir = TempDir::new("clash-free");
    let opts = GenOptions {
        clash_ducts: false,
        ..default_opts()
    };
    let (model, summary) = write_model(&dir, "m.ifc", &opts);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
    let model_s = arg(&model);
    let out = plumb([
        "clash",
        model_s.as_str(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
        "--json",
    ]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert_eq!(json_line(&out)["total"], 0);
}

#[test]
fn fail_on_clash_exits_two_after_printing_the_report() {
    let dir = TempDir::new("clash-fail");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb([
        "clash",
        model_s.as_str(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
        "--json",
    ]);
    assert_eq!(status_of(&out), 2, "stderr: {}", stderr_of(&out));
    assert!(stderr_of(&out).is_empty());
    let json = json_line(&out);
    assert_eq!(json["total"], summary.expected_duct_beam_clashes);
}

#[test]
fn fail_on_clash_with_text_output_still_prints_the_summary() {
    let dir = TempDir::new("clash-fail-text");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb([
        "clash",
        model_s.as_str(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
    ]);
    assert_eq!(status_of(&out), 2);
    assert!(
        stdout_of(&out).contains("clashes: 9"),
        "{}",
        stdout_of(&out)
    );
}

#[test]
fn clash_text_output_names_the_totals() {
    let dir = TempDir::new("clash-text");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb([
        "clash",
        model_s.as_str(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
    ]);
    assert_eq!(status_of(&out), 0);
    let text = stdout_of(&out);
    assert!(text.contains("set A: 6 element(s)"), "{text}");
    assert!(text.contains("set B: 93 element(s)"), "{text}");
    assert!(text.contains("clashes: 9"), "{text}");
    assert!(text.contains("IfcDuctSegment"), "{text}");
}

#[test]
fn clearance_report_matches_the_library() {
    let dir = TempDir::new("clash-clearance");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment", "--clearance", "0.5"]);
    let mut session = open_session(&model);
    let report = session.clash(&ClashSpec {
        a: Query {
            types: vec!["IfcDuctSegment".into()],
            ..Query::default()
        },
        clearance: Some(0.5),
        ..ClashSpec::default()
    });
    assert_eq!(json["total"], report.total);
    assert_eq!(json["set_b"], 0);
}

#[test]
fn tolerance_flag_is_accepted() {
    let dir = TempDir::new("clash-tol");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(
        &model,
        &[
            "--a",
            "IfcDuctSegment",
            "--b",
            "IfcBeam",
            "--tolerance",
            "0.01",
        ],
    );
    assert!(json["total"].is_u64());
}

#[test]
fn negative_tolerance_is_an_error() {
    let dir = TempDir::new("clash-neg");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["clash", model_s.as_str(), "--tolerance=-1", "--json"]);
    assert_failure(&out);
}

#[test]
fn negative_clearance_is_an_error() {
    let dir = TempDir::new("clash-negc");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["clash", model_s.as_str(), "--clearance=-0.5"]);
    assert_failure(&out);
}

#[test]
fn empty_type_list_is_an_error() {
    let dir = TempDir::new("clash-emptylist");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["clash", model_s.as_str(), "--b", " , "]);
    assert_failure(&out);
}

#[test]
fn clash_on_missing_file_is_an_error() {
    let dir = TempDir::new("clash-missing");
    let path = dir.file("nope.ifc");
    let path_s = arg(&path);
    let out = plumb(["clash", path_s.as_str(), "--json"]);
    assert_failure(&out);
}

#[test]
fn comma_separated_types_are_a_union() {
    let dir = TempDir::new("clash-comma");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = clash_json(&model, &["--a", "IfcDuctSegment,IfcColumn"]);
    assert_eq!(json["set_a"], summary.ducts + summary.columns);
}
