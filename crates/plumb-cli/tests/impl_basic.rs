//! Basic CLI behaviour: version, help, usage errors and `info`.

mod common;

use common::*;
use plumb_gen::GenOptions;

#[test]
fn version_prints_name_and_version() {
    let out = plumb(["--version"]);
    assert_eq!(status_of(&out), 0);
    assert_eq!(
        stdout_of(&out),
        concat!("plumb ", env!("CARGO_PKG_VERSION"), "\n")
    );
    assert!(stderr_of(&out).is_empty());
}

#[test]
fn help_exits_zero_and_lists_every_subcommand() {
    let out = plumb(["--help"]);
    assert_eq!(status_of(&out), 0);
    let text = stdout_of(&out);
    for name in [
        "info", "search", "clash", "render", "edit", "gen", "mcp", "bench",
    ] {
        assert!(text.contains(name), "help lacks {name}: {text}");
    }
}

#[test]
fn bare_invocation_is_an_error() {
    let out = plumb(Vec::<&str>::new());
    assert_failure(&out);
}

#[test]
fn unknown_subcommand_is_an_error() {
    let out = plumb(["frobnicate"]);
    assert_failure(&out);
    assert!(stderr_of(&out).contains("frobnicate"));
}

#[test]
fn missing_file_argument_is_an_error() {
    let out = plumb(["info"]);
    assert_failure(&out);
    assert!(stderr_of(&out).contains("FILE"));
}

#[test]
fn unknown_flag_is_an_error() {
    let dir = TempDir::new("flag");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str(), "--no-such-flag"]);
    assert_failure(&out);
}

#[test]
fn missing_file_is_an_error_naming_the_path() {
    let dir = TempDir::new("missing");
    let path = dir.file("absent.ifc");
    let path_s = arg(&path);
    let out = plumb(["info", path_s.as_str()]);
    assert_failure(&out);
    assert!(stderr_of(&out).contains("absent.ifc"));
}

#[test]
fn unparsable_file_is_an_error() {
    let dir = TempDir::new("garbage");
    let path = dir.file("garbage.ifc");
    std::fs::write(&path, "this is not a STEP file at all").expect("write");
    let path_s = arg(&path);
    let out = plumb(["info", path_s.as_str()]);
    assert_failure(&out);
}

#[test]
fn info_json_reports_the_model_summary() {
    let dir = TempDir::new("info-json");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str(), "--json"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = json_line(&out);

    assert_eq!(json["schema"], "IFC4");
    assert_eq!(json["entities"], summary.entities);
    assert_eq!(json["elements"], 177);
    assert_eq!(json["spatial"], 5);
    assert_eq!(json["length_unit_scale"], 0.001);
    assert_eq!(json["storeys"].as_array().expect("storeys").len(), 3);
    assert_eq!(json["undo_depth"], 0);
    assert_eq!(json["redo_depth"], 0);
    assert!(json["bounds"]["min"].is_array());
    assert!(json["bounds"]["max"].is_array());
    assert!(json["path"].as_str().expect("path").ends_with("m.ifc"));

    let counts = json["counts_by_type"].as_array().expect("counts");
    let beams = counts
        .iter()
        .find(|pair| pair[0] == "IfcBeam")
        .expect("IfcBeam count");
    assert_eq!(beams[1], summary.beams);
}

#[test]
fn info_json_matches_the_library_summary() {
    let dir = TempDir::new("info-lib");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str(), "--json"]);
    assert_eq!(status_of(&out), 0);

    // Byte-for-byte: the CLI prints the library's compact serialisation of the summary.
    let mut session = open_session(&model);
    let expected = serde_json::to_string(&session.summary()).expect("summary json");
    assert_eq!(stdout_of(&out), format!("{expected}\n"));
}

#[test]
fn info_json_of_a_metres_model_has_unit_scale_one() {
    let dir = TempDir::new("info-metres");
    let opts = GenOptions {
        millimetres: false,
        ..default_opts()
    };
    let (model, _) = write_model(&dir, "m.ifc", &opts);
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str(), "--json"]);
    assert_eq!(json_line(&out)["length_unit_scale"], 1.0);
}

#[test]
fn info_text_is_human_readable_and_informative() {
    let dir = TempDir::new("info-text");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["info", model_s.as_str()]);
    assert_eq!(status_of(&out), 0);
    let text = stdout_of(&out);
    assert!(text.contains("schema: IFC4"), "{text}");
    assert!(text.contains("elements: 177"), "{text}");
    assert!(text.contains("storeys: 3"), "{text}");
    assert!(text.contains("IfcBeam 93"), "{text}");
    assert!(text.contains("bounds: min ("), "{text}");
    assert!(
        !text.trim_start().starts_with('{'),
        "text, not JSON: {text}"
    );
}

#[test]
fn info_text_is_stable_across_runs() {
    let dir = TempDir::new("info-stable");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let first = stdout_of(&plumb(["info", model_s.as_str()]));
    let second = stdout_of(&plumb(["info", model_s.as_str()]));
    assert_eq!(first, second);
}

#[test]
fn info_on_an_empty_model_has_no_bounds() {
    let dir = TempDir::new("info-empty");
    let path = dir.file("empty.ifc");
    let text = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition []'),'2;1');\nFILE_NAME('e.ifc','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    std::fs::write(&path, text).expect("write");
    let path_s = arg(&path);
    let out = plumb(["info", path_s.as_str(), "--json"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let json = json_line(&out);
    assert_eq!(json["elements"], 0);
    assert!(json["bounds"].is_null());
}
