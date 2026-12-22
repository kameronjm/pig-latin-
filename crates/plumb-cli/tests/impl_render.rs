//! `plumb render`: PNG size, views, references and error paths.

mod common;

use common::*;

fn render_to(
    model: &std::path::Path,
    png: &std::path::Path,
    extra: &[&str],
) -> std::process::Output {
    let model_s = arg(model);
    let png_s = arg(png);
    let mut args = vec!["render", model_s.as_str(), "-o", png_s.as_str()];
    args.extend_from_slice(extra);
    plumb(args)
}

#[test]
fn render_writes_a_png_of_the_requested_size() {
    let dir = TempDir::new("render-size");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &["--width", "320", "--height", "240"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let bytes = std::fs::read(&png).expect("png written");
    assert_eq!(png_size(&bytes), (320, 240));
}

#[test]
fn render_prints_the_output_path() {
    let dir = TempDir::new("render-path");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &["--width", "64", "--height", "48"]);
    assert_eq!(stdout_of(&out), format!("{}\n", png.display()));
}

#[test]
fn render_defaults_to_800_by_600() {
    let dir = TempDir::new("render-default");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &[]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert_eq!(png_size(&std::fs::read(&png).expect("png")), (800, 600));
}

#[test]
fn render_every_view_name_succeeds() {
    let dir = TempDir::new("render-views");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    for view in ["top", "front", "right", "iso", "TOP", "Front"] {
        let png = dir.file(&format!("{view}.png"));
        let out = render_to(
            &model,
            &png,
            &["--view", view, "--width", "100", "--height", "80"],
        );
        assert_eq!(status_of(&out), 0, "view {view}: {}", stderr_of(&out));
        assert_eq!(png_size(&std::fs::read(&png).expect("png")), (100, 80));
    }
}

#[test]
fn different_views_produce_different_pixels() {
    let dir = TempDir::new("render-distinct");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let top = dir.file("top.png");
    let iso = dir.file("iso.png");
    assert_eq!(
        status_of(&render_to(
            &model,
            &top,
            &["--view", "top", "--width", "160", "--height", "120"]
        )),
        0
    );
    assert_eq!(
        status_of(&render_to(
            &model,
            &iso,
            &["--view", "iso", "--width", "160", "--height", "120"]
        )),
        0
    );
    assert_ne!(
        std::fs::read(&top).expect("top"),
        std::fs::read(&iso).expect("iso")
    );
}

#[test]
fn unknown_view_is_an_error_and_writes_nothing() {
    let dir = TempDir::new("render-badview");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &["--view", "sideways"]);
    assert_failure(&out);
    assert!(!png.exists());
}

#[test]
fn size_zero_is_an_error() {
    let dir = TempDir::new("render-zero");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    assert_failure(&render_to(&model, &png, &["--width", "0"]));
    assert_failure(&render_to(&model, &png, &["--height", "0"]));
    assert!(!png.exists());
}

#[test]
fn size_above_4096_is_an_error() {
    let dir = TempDir::new("render-big");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    assert_failure(&render_to(
        &model,
        &png,
        &["--width", "4097", "--height", "10"],
    ));
}

#[test]
fn size_at_the_4096_limit_is_accepted() {
    let dir = TempDir::new("render-limit");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &["--width", "4096", "--height", "1"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert_eq!(png_size(&std::fs::read(&png).expect("png")), (4096, 1));
}

#[test]
fn highlight_by_id_and_guid_render() {
    let dir = TempDir::new("render-hl");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let found = plumb(["search", model_s.as_str(), "--name", "B-L1-1", "--json"]);
    let row = &json_line(&found)["elements"][0];
    let id = format!("#{}", row["id"].as_u64().expect("id"));
    let guid = row["global_id"].as_str().expect("guid").to_owned();
    let png = dir.file("hl.png");
    let out = render_to(
        &model,
        &png,
        &[
            "--width",
            "200",
            "--height",
            "150",
            "--highlight",
            &id,
            "--highlight",
            &guid,
            "--focus",
            &guid,
        ],
    );
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert_eq!(png_size(&std::fs::read(&png).expect("png")), (200, 150));
}

#[test]
fn unresolved_highlight_is_an_error() {
    let dir = TempDir::new("render-unres");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    let out = render_to(&model, &png, &["--highlight", "no-such-element"]);
    assert_failure(&out);
    assert!(!png.exists());
}

#[test]
fn unresolved_focus_is_an_error() {
    let dir = TempDir::new("render-unfocus");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("out.png");
    assert_failure(&render_to(&model, &png, &["--focus", "#999999999"]));
}

#[test]
fn unwritable_output_is_an_error() {
    let dir = TempDir::new("render-unwritable");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let png = dir.file("missing-dir").join("out.png");
    let out = render_to(&model, &png, &["--width", "32", "--height", "32"]);
    assert_failure(&out);
}

#[test]
fn render_of_missing_model_is_an_error() {
    let dir = TempDir::new("render-missing");
    let model = dir.file("nope.ifc");
    let png = dir.file("out.png");
    assert_failure(&render_to(&model, &png, &[]));
}

#[test]
fn render_requires_an_output_path() {
    let dir = TempDir::new("render-nooutput");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    assert_failure(&plumb(["render", model_s.as_str()]));
}
