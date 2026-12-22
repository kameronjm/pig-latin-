//! Acceptance tests for the `open` tool (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Loading").

use plumb_core::{LoadingTools, PlumbTools, Session};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v050-open-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the scratch directory");
    dir
}

/// A generated building with `storeys` storeys, as text.
fn building(storeys: u32) -> String {
    plumb_gen::generate(&plumb_gen::GenOptions {
        storeys,
        bays_x: 1,
        bays_y: 1,
        ..plumb_gen::GenOptions::default()
    })
    .0
}

fn text(result: &ToolResult) -> &str {
    match result.content.first() {
        Some(Content::Text(text)) => text,
        other => panic!("text expected, got {other:?}"),
    }
}

fn error(result: &ToolResult) -> &str {
    assert!(result.is_error, "{}", text(result));
    text(result)
}

fn json(result: &ToolResult) -> Value {
    assert!(!result.is_error, "{}", text(result));
    serde_json::from_str(text(result)).expect("JSON")
}

fn storeys(summary: &Value) -> usize {
    summary["storeys"].as_array().expect("storeys").len()
}

const NONE: &str =
    "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file";

#[test]
fn a_server_without_a_model_offers_open_and_says_so() {
    let mut tools = LoadingTools::empty();
    let four = PlumbTools::new(Session::from_bytes(building(1).as_bytes()).unwrap());
    let names: Vec<String> = tools.tools().iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["open", "query", "clash", "render", "edit"]);
    assert_eq!(tools.tools()[1..], four.tools()[..]);
    let own = four.instructions().unwrap();
    assert_eq!(
        tools.instructions().unwrap(),
        format!("{own} No model is open yet: use open first.")
    );
    for (name, arguments) in [
        ("query", json!({})),
        ("clash", json!({})),
        ("render", json!({})),
        ("edit", json!({"undo": true})),
    ] {
        assert_eq!(error(&tools.call(name, arguments)), NONE, "{name}");
    }
    assert!(tools.outcome().is_ok());
    assert_eq!(
        tools.finish().map(|_| ()).expect_err("nothing"),
        "no model is open"
    );
}

#[test]
fn open_gives_the_summary_and_the_other_tools_use_the_model() {
    let dir = scratch("one");
    let path = dir.join("two storeys.ifc");
    std::fs::write(&path, building(2)).unwrap();
    let mut tools = LoadingTools::empty();
    let summary = json(&tools.call("open", json!({ "path": path })));
    assert_eq!(storeys(&summary), 2);
    assert_eq!(summary, json(&tools.call("query", json!({}))));
    assert_eq!(summary["path"], json!(path));
    let walls = json(&tools.call("query", json!({"filter": {"types": ["IfcWall"]}})));
    assert_eq!(walls["count"], 8);
    assert!(tools.outcome().is_ok());
}

#[test]
fn a_model_given_at_the_start_can_be_replaced() {
    let dir = scratch("replace");
    let (a, b) = (dir.join("a.ifc"), dir.join("b.ifc"));
    std::fs::write(&a, building(1)).unwrap();
    std::fs::write(&b, building(3)).unwrap();
    let mut tools = LoadingTools::open(&a);
    assert!(tools
        .instructions()
        .unwrap()
        .ends_with(" Use open to open another file in its place."));
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 1);
    assert_eq!(storeys(&json(&tools.call("open", json!({ "path": b })))), 3);
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 3);
    // The same file again is read again.
    std::fs::write(&b, building(2)).unwrap();
    assert_eq!(
        storeys(&json(
            &tools.call("open", json!({ "path": b, "discard": false }))
        )),
        2
    );
}

#[test]
fn a_path_that_cannot_be_read_keeps_the_open_model() {
    let dir = scratch("wrong");
    let path = dir.join("a.ifc");
    std::fs::write(&path, building(1)).unwrap();
    let mut tools = LoadingTools::open(&path);
    let before = json(&tools.call("query", json!({})));
    let missing = dir.join("missing.rvt");
    let reply = tools.call("open", json!({ "path": missing }));
    assert!(
        error(&reply).starts_with(&format!("cannot open '{}': ", missing.display())),
        "{}",
        text(&reply)
    );
    let reply = tools.call("open", json!({ "path": dir }));
    assert!(
        error(&reply).starts_with(&format!("cannot open '{}': ", dir.display())),
        "{}",
        text(&reply)
    );
    assert_eq!(json(&tools.call("query", json!({}))), before);
    assert!(tools.outcome().is_ok());
}

#[test]
fn a_file_that_is_not_a_model_keeps_the_open_model_and_says_why() {
    let dir = scratch("garbage");
    let (good, bad) = (dir.join("good.ifc"), dir.join("bad.ifc"));
    std::fs::write(&good, building(1)).unwrap();
    std::fs::write(&bad, "not a model").unwrap();
    let mut tools = LoadingTools::open(&good);
    let why = error(&tools.call("open", json!({ "path": bad }))).to_string();
    assert_eq!(
        why,
        format!(
            "cannot open '{}': it is neither a Revit nor an IFC file",
            bad.display()
        )
    );
    // A wrong file does not cost the open model (v0.5.0), so the tools still answer from it.
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 1);
    assert!(!tools.call("render", json!({})).is_error);
    // The model of the command line was not replaced, and it loaded, so its outcome is Ok.
    assert!(tools.outcome().is_ok());
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": good })))),
        1
    );
}

#[test]
fn unsaved_edits_are_not_dropped_without_a_word() {
    let dir = scratch("unsaved");
    let (a, b, saved) = (dir.join("a.ifc"), dir.join("b.ifc"), dir.join("s.ifc"));
    std::fs::write(&a, building(1)).unwrap();
    std::fs::write(&b, building(2)).unwrap();
    let mut tools = LoadingTools::open(&a);
    let wall = json(&tools.call("query", json!({"filter": {"types": ["IfcWall"]}})))["elements"][0]
        ["id"]
        .as_u64()
        .unwrap();
    let rename = |name: &str| json!({"ops": [{"op": "set_name", "id": wall, "value": name}], "preview": false});
    let refusal = format!(
        "'{}' has edits that are not saved; save them with edit, or use open with discard set to true to drop them",
        a.display()
    );
    let open_b = json!({ "path": b });

    assert!(!tools.call("edit", rename("X")).is_error);
    assert_eq!(error(&tools.call("open", open_b.clone())), refusal);
    // The same file again would drop them too.
    assert_eq!(error(&tools.call("open", json!({ "path": a }))), refusal);
    // Still there, and can be undone: then there is nothing to lose.
    assert!(
        !tools
            .call("edit", json!({"undo": true, "preview": false}))
            .is_error
    );
    assert_eq!(storeys(&json(&tools.call("open", open_b.clone()))), 2);

    // Saved: nothing to lose. Edited after the save: something is.
    json(&tools.call("open", json!({ "path": a })));
    assert!(!tools.call("edit", rename("Y")).is_error);
    assert!(!tools.call("edit", json!({ "save": saved })).is_error);
    assert!(!tools.call("edit", rename("Y")).is_error, "changes nothing");
    assert_eq!(storeys(&json(&tools.call("open", open_b.clone()))), 2);
    json(&tools.call("open", json!({ "path": a })));
    assert!(!tools.call("edit", rename("Y")).is_error);
    assert!(!tools.call("edit", json!({ "save": saved })).is_error);
    assert!(!tools.call("edit", rename("Z")).is_error);
    assert_eq!(error(&tools.call("open", open_b.clone())), refusal);
    // A save that fails saves nothing.
    assert!(
        tools
            .call("edit", json!({"save": dir.join("no/s.ifc")}))
            .is_error
    );
    assert_eq!(error(&tools.call("open", open_b)), refusal);
    assert_eq!(
        storeys(&json(
            &tools.call("open", json!({"path": b, "discard": true}))
        )),
        2
    );
}

#[test]
fn the_arguments_are_strict() {
    let mut tools = LoadingTools::empty();
    for (arguments, message) in [
        (
            json!({"file": "x.ifc"}),
            "unknown argument 'file' for open; it takes path and discard.",
        ),
        (json!({}), "path must be the path of a file"),
        (json!({"path": null}), "path must be the path of a file"),
        (json!({"path": 5}), "path must be the path of a file"),
        (json!({"path": ""}), "path must be the path of a file"),
        (
            json!({"path": "x.ifc", "discard": "yes"}),
            "discard must be a boolean",
        ),
        (json!([]), "tool arguments must be a JSON object"),
    ] {
        assert_eq!(error(&tools.call("open", arguments)), message);
    }
    assert_eq!(error(&tools.call("query", json!({}))), NONE);
    let open = &tools.tools()[0];
    assert_eq!(open.input_schema["required"], json!(["path"]));
    assert_eq!(open.input_schema["additionalProperties"], json!(false));
    for name in ["path", "discard"] {
        assert!(open.input_schema["properties"][name]["description"].is_string());
    }
}

#[test]
fn opening_the_file_that_is_loading_waits_for_it() {
    let (go, gate) = mpsc::channel::<()>();
    let mut tools = LoadingTools::start("slow.rvt", move || {
        let _ = gate.recv();
        Ok(Session::from_bytes(building(1).as_bytes()).unwrap())
    })
    .with_wait(Duration::from_millis(300));
    // Nothing of that name exists: had the call started a new load, it would fail.
    let reply = tools.call("open", json!({"path": "slow.rvt"}));
    assert!(error(&reply).contains("'slow.rvt' is still loading"));
    go.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(
        storeys(&json(&tools.call("open", json!({"path": "slow.rvt"})))),
        1
    );
}

#[test]
fn a_load_can_be_replaced_by_another_and_its_own_wait_is_not_cut_short() {
    let dir = scratch("race");
    let path = dir.join("b.ifc");
    std::fs::write(&path, building(2)).unwrap();
    let (_go, gate) = mpsc::channel::<()>();
    let mut tools = LoadingTools::start("never.rvt", move || {
        let _ = gate.recv();
        Ok(Session::from_bytes(building(1).as_bytes()).unwrap())
    })
    .with_wait(Duration::from_secs(1));
    assert!(error(&tools.call("query", json!({}))).contains("is still loading"));
    // Right after a call that gave up: `open` still waits for its own, new load.
    let start = Instant::now();
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": path })))),
        2
    );
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 2);
    assert!(tools.outcome().is_ok());
}

#[test]
fn the_outcome_is_that_of_the_model_given_at_the_start() {
    let dir = scratch("outcome");
    let missing = dir.join("missing.ifc");
    let mut tools = LoadingTools::open(&missing);
    let why = tools.outcome().expect_err("it does not exist");
    assert!(
        why.starts_with(&format!("cannot open '{}': ", missing.display())),
        "{why}"
    );
    // The four tools say that no model is open, and why (v0.5.0).
    let no_model = format!(
        "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file ({why})"
    );
    assert_eq!(error(&tools.call("query", json!({}))), no_model);
    // A wrong file does not replace the model given at the start, so its failure still counts.
    let bad = dir.join("bad.ifc");
    std::fs::write(&bad, "x").unwrap();
    assert!(tools.call("open", json!({ "path": bad })).is_error);
    assert_eq!(tools.outcome().expect_err("still failed"), why);
    // An `open` that starts nothing leaves the outcome as it is.
    let mut tools = LoadingTools::open(&missing);
    assert!(
        tools
            .call("open", json!({"path": dir.join("nothing.ifc")}))
            .is_error
    );
    assert!(tools.outcome().is_err());
}
