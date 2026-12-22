//! Acceptance tests for `LoadingTools` (v0.5.0, docs/ARCHITECTURE.md, "Loading"): the server can
//! answer before the model is open.

use plumb_core::{CoreError, LoadingTools, PlumbTools, Session, LOAD_WAIT};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use serde_json::json;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/rvt/synthetic-2024.rvt"
);

fn building() -> Session {
    let (text, _) = plumb_gen::generate(&plumb_gen::GenOptions {
        storeys: 1,
        bays_x: 1,
        bays_y: 1,
        ..plumb_gen::GenOptions::default()
    });
    Session::from_bytes(text.as_bytes()).expect("the generated building opens")
}

fn text(result: &ToolResult) -> &str {
    match result.content.first() {
        Some(Content::Text(text)) => text,
        other => panic!("text expected, got {other:?}"),
    }
}

/// Tools whose model opens only when the returned sender is used (or dropped, which fails it).
fn blocked() -> (mpsc::Sender<()>, LoadingTools) {
    let (release, wait) = mpsc::channel::<()>();
    let tools = LoadingTools::start("big model.rvt", move || match wait.recv() {
        Ok(()) => Ok(building()),
        Err(_) => Err(CoreError::Invalid("never released".into())),
    });
    (release, tools)
}

#[test]
fn everything_but_a_call_is_answered_before_the_model_is_open() {
    let started = Instant::now();
    let (release, tools) = blocked();
    let ready = PlumbTools::new(building());
    assert_eq!(tools.server_name(), ready.server_name());
    assert_eq!(tools.server_version(), ready.server_version());
    // The instructions and the tools of a ready model, and `open` (see spec_v050_open.rs).
    let own = ready.instructions().unwrap();
    assert!(tools.instructions().unwrap().starts_with(&own));
    assert_eq!(tools.tools()[1..], ready.tools()[..]);
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(release);
}

#[test]
fn a_call_waits_for_the_model() {
    let mut tools = LoadingTools::start("slow.rvt", || {
        std::thread::sleep(Duration::from_millis(300));
        Ok(building())
    });
    let got = tools.call("query", json!({}));
    let want = PlumbTools::new(building()).call("query", json!({}));
    assert!(!got.is_error, "{got:?}");
    assert_eq!(got, want);
}

#[test]
fn a_call_gives_up_after_the_wait_and_the_load_goes_on() {
    let (release, tools) = blocked();
    let mut tools = tools.with_wait(Duration::from_millis(100));
    let started = Instant::now();
    for _ in 0..2 {
        let result = tools.call("query", json!({}));
        assert!(result.is_error);
        assert_eq!(
            text(&result),
            "'big model.rvt' is still loading after 0 s. Large Revit files can take minutes; call the tool again."
        );
    }
    // The second call came right after the first one gave up, so it did not wait again
    // (spec_v050_queue.rs).
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(100), "{took:?}");
    release.send(()).unwrap();
    assert!(tools.finish().is_ok());
    let result = tools.call("query", json!({}));
    assert!(!result.is_error, "{result:?}");
}

#[test]
fn the_seconds_count_from_the_start_of_the_load() {
    let (release, tools) = blocked();
    let mut tools = tools.with_wait(Duration::from_millis(10));
    std::thread::sleep(Duration::from_millis(1100));
    let result = tools.call("clash", json!({}));
    assert!(
        text(&result).contains("still loading after 1 s."),
        "{result:?}"
    );
    drop(release);
}

#[test]
fn the_default_wait_is_shorter_than_a_client_request() {
    assert_eq!(LOAD_WAIT, Duration::from_secs(50));
}

#[test]
fn a_failed_load_explains_itself_on_every_call() {
    let mut tools = LoadingTools::start("broken.rvt", || Err(CoreError::Invalid("no good".into())));
    // The four tools say that no model is open, and why (v0.5.0).
    for name in ["query", "edit", "query"] {
        let result = tools.call(name, json!({}));
        assert!(result.is_error);
        assert_eq!(
            text(&result),
            "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open 'broken.rvt': no good)"
        );
    }
    let error = tools.finish().map(|_| ()).expect_err("a failed load");
    assert_eq!(error, "cannot open 'broken.rvt': no good");
}

#[test]
fn a_panic_while_loading_is_a_failed_load() {
    let mut tools = LoadingTools::start("evil.rvt", || panic!("deliberate, from the test"));
    let why = "the file could not be read (the reader stopped unexpectedly)";
    let want = format!("no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open 'evil.rvt': {why})");
    assert_eq!(text(&tools.call("render", json!({}))), want);
    assert_eq!(
        tools.finish().map(|_| ()).expect_err("failed"),
        format!("cannot open 'evil.rvt': {why}")
    );
}

#[test]
fn edits_are_kept_from_call_to_call() {
    let mut tools = LoadingTools::start("m.ifc", || Ok(building()));
    let id = tools.finish().expect("open").session().index().elements()[0].id;
    let edit = tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": id, "value": "Renamed"}], "preview": false}),
    );
    assert!(!edit.is_error, "{edit:?}");
    let query = tools.call("query", json!({"element": format!("#{id}")}));
    assert!(text(&query).contains("Renamed"), "{query:?}");
    let undo = tools.call("edit", json!({"undo": true, "preview": false}));
    assert!(!undo.is_error, "{undo:?}");
    assert_eq!(tools.finish().unwrap().session().undo_depth(), 0);
}

#[test]
fn open_reads_the_file_at_the_path() {
    let mut tools = LoadingTools::open(FIXTURE);
    let got = tools.call("query", json!({}));
    let want = PlumbTools::new(Session::open(FIXTURE).unwrap()).call("query", json!({}));
    assert_eq!(got, want);

    let missing = concat!(env!("CARGO_MANIFEST_DIR"), "/no such model.rvt");
    let Err(error) = Session::open(missing) else {
        panic!("a missing file opened")
    };
    let mut tools = LoadingTools::open(missing);
    let result = tools.call("query", json!({}));
    assert!(result.is_error);
    assert_eq!(
        text(&result),
        format!("no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open '{missing}': {error})")
    );
}

#[test]
fn a_deeply_nested_file_loads_on_the_loading_thread() {
    // The parser accepts 256 levels of nesting; the loading thread has the stack for it.
    let nested = format!("{}1.{}", "(".repeat(250), ")".repeat(250));
    let text = format!(
        "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;#1=IFCX({nested});ENDSEC;END-ISO-10303-21;"
    );
    let mut tools = LoadingTools::start("deep.ifc", move || Session::from_bytes(text.as_bytes()));
    assert!(tools.finish().is_ok());
}
