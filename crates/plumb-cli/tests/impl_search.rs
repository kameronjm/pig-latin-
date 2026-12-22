//! `plumb search`: filters, limits, JSON shape and error paths.

mod common;

use common::*;
use plumb_core::{PropertyFilter, Query};

/// Runs `search` on a model, returning (exit status, stdout JSON).
fn search_json(model: &std::path::Path, extra: &[&str]) -> serde_json::Value {
    let model_s = arg(model);
    let mut args = vec!["search", model_s.as_str()];
    args.extend_from_slice(extra);
    args.push("--json");
    let out = plumb(args);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    json_line(&out)
}

#[test]
fn search_by_type_returns_every_beam() {
    let dir = TempDir::new("search-type");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcBeam"]);
    assert_eq!(json["count"], summary.beams);
    let elements = json["elements"].as_array().expect("elements");
    assert_eq!(elements.len(), summary.beams);
    assert!(elements.iter().all(|e| e["ifc_type"] == "IfcBeam"));
}

#[test]
fn search_row_has_the_element_row_fields() {
    let dir = TempDir::new("search-fields");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcDoor"]);
    let first = &json["elements"][0];
    for key in ["id", "global_id", "ifc_type", "name", "storey"] {
        assert!(first.get(key).is_some(), "missing {key} in {first}");
    }
    assert!(first["id"].as_u64().is_some());
    assert_eq!(first["global_id"].as_str().expect("guid").len(), 22);
}

#[test]
fn search_matches_the_library_result_for_type_union() {
    let dir = TempDir::new("search-union");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcBeam", "--type", "IfcColumn"]);

    let session = open_session(&model);
    let expected = session.search(&Query {
        types: vec!["IfcBeam".into(), "IfcColumn".into()],
        ..Query::default()
    });
    assert_eq!(json["count"], expected.len());
    let ids: Vec<u64> = json["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .map(|e| e["id"].as_u64().expect("id"))
        .collect();
    let expected_ids: Vec<u64> = expected.iter().map(|r| r.id).collect();
    assert_eq!(ids, expected_ids);
}

#[test]
fn search_limit_truncates_and_reports_the_truncated_count() {
    let dir = TempDir::new("search-limit");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcBeam", "--limit", "5"]);
    // v0.4.2: `count` is every match, not the number listed.
    assert_eq!(
        json["count"], summary.beams,
        "count is every beam, got {json}"
    );
    assert_eq!(
        json["truncated"], true,
        "5 of the beams are listed, got {json}"
    );
    assert_eq!(json["elements"].as_array().expect("elements").len(), 5);
}

#[test]
fn search_limit_zero_returns_nothing() {
    let dir = TempDir::new("search-limit0");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcBeam", "--limit", "0"]);
    // v0.4.2: `count` is every match; with `--limit 0` nothing is listed and the page is truncated.
    assert_eq!(
        json["count"], summary.beams,
        "--limit 0 still counts every beam, got {json}"
    );
    assert_eq!(
        json["truncated"], true,
        "--limit 0 with beams is truncated, got {json}"
    );
    assert_eq!(json["elements"], serde_json::json!([]));
}

#[test]
fn search_by_name_is_a_substring_match_like_the_library() {
    let dir = TempDir::new("search-name");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--name", "B-L1-1"]);
    let session = open_session(&model);
    let expected = session.search(&Query {
        name: Some("B-L1-1".into()),
        ..Query::default()
    });
    assert_eq!(json["count"], expected.len());
    let elements = json["elements"].as_array().expect("elements");
    assert!(elements.iter().any(|e| e["name"] == "B-L1-1"));
    assert!(elements
        .iter()
        .all(|e| e["name"].as_str().expect("name").contains("B-L1-1")));
}

#[test]
fn search_by_exact_name_finds_one_beam() {
    let dir = TempDir::new("search-name-exact");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let json = {
        let out = plumb(["search", model_s.as_str(), "--name", "B-L1-20", "--json"]);
        json_line(&out)
    };
    assert_eq!(json["count"], 1);
    assert_eq!(json["elements"][0]["name"], "B-L1-20");
}

#[test]
fn search_by_storey_returns_only_that_storey() {
    let dir = TempDir::new("search-storey");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--storey", "Level 2"]);
    let elements = json["elements"].as_array().expect("elements");
    assert!(!elements.is_empty());
    assert!(elements.iter().all(|e| e["storey"] == "Level 2"));
}

#[test]
fn search_by_guid_finds_exactly_that_element() {
    let dir = TempDir::new("search-guid");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let known = search_json(&model, &["--type", "IfcSlab"]);
    let guid = known["elements"][1]["global_id"]
        .as_str()
        .expect("guid")
        .to_owned();
    let json = search_json(&model, &["--guid", &guid]);
    assert_eq!(json["count"], 1);
    assert_eq!(json["elements"][0]["global_id"], guid.as_str());
}

#[test]
fn search_by_two_guids_finds_both() {
    let dir = TempDir::new("search-guids");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let known = search_json(&model, &["--type", "IfcSlab"]);
    let a = known["elements"][0]["global_id"]
        .as_str()
        .expect("a")
        .to_owned();
    let b = known["elements"][2]["global_id"]
        .as_str()
        .expect("b")
        .to_owned();
    let json = search_json(&model, &["--guid", &a, "--guid", &b]);
    assert_eq!(json["count"], 2);
}

#[test]
fn search_by_property_value_matches_the_library() {
    let dir = TempDir::new("search-prop");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--prop", "Pset_WallCommon.IsExternal=TRUE"]);

    let session = open_session(&model);
    let expected = session.search(&Query {
        property: Some(PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "IsExternal".into(),
            value: Some("TRUE".into()),
        }),
        ..Query::default()
    });
    assert_eq!(json["count"], expected.len());
    assert!(json["count"].as_u64().expect("count") > 0);
}

#[test]
fn search_property_without_value_matches_any_value() {
    let dir = TempDir::new("search-prop-any");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let with_value = search_json(&model, &["--prop", "Pset_WallCommon.IsExternal"]);
    let session = open_session(&model);
    let expected = session.search(&Query {
        property: Some(PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "IsExternal".into(),
            value: None,
        }),
        ..Query::default()
    });
    assert_eq!(with_value["count"], expected.len());
}

#[test]
fn search_property_value_that_matches_nothing_gives_zero() {
    let dir = TempDir::new("search-prop-none");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--prop", "Pset_WallCommon.IsExternal=NOPE"]);
    assert_eq!(json["count"], 0);
}

#[test]
fn search_property_without_pset_is_accepted() {
    let dir = TempDir::new("search-prop-nopset");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--prop", "IsExternal=TRUE"]);
    let session = open_session(&model);
    let expected = session.search(&Query {
        property: Some(PropertyFilter {
            pset: None,
            name: "IsExternal".into(),
            value: Some("TRUE".into()),
        }),
        ..Query::default()
    });
    assert_eq!(json["count"], expected.len());
}

#[test]
fn search_with_empty_property_name_is_an_error() {
    let dir = TempDir::new("search-prop-bad");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["search", model_s.as_str(), "--prop", "=TRUE"]);
    assert_failure(&out);
}

#[test]
fn search_no_match_gives_empty_list_and_exit_zero() {
    let dir = TempDir::new("search-none");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = search_json(&model, &["--type", "IfcPipeSegment"]);
    assert_eq!(json["count"], 0);
    assert_eq!(json["elements"], serde_json::json!([]));
}

#[test]
fn search_without_json_is_human_readable() {
    let dir = TempDir::new("search-text");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["search", model_s.as_str(), "--type", "IfcDoor"]);
    assert_eq!(status_of(&out), 0);
    let text = stdout_of(&out);
    assert!(text.starts_with("3 element(s)"), "{text}");
    assert!(text.contains("IfcDoor"), "{text}");
    assert!(!text.trim_start().starts_with('{'));
}

#[test]
fn search_on_missing_file_is_an_error() {
    let dir = TempDir::new("search-missing");
    let path = dir.file("nope.ifc");
    let path_s = arg(&path);
    let out = plumb(["search", path_s.as_str(), "--json"]);
    assert_failure(&out);
}
