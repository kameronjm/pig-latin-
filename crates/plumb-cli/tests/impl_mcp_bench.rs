//! `plumb mcp` over stdin and stdout, and `plumb bench` output.

mod common;

use common::*;
use plumb_clash::{ClashEngine, ClashTest};
use plumb_core::Query;
use serde_json::{json, Value};

const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#;
const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

/// Runs `plumb mcp` with the given request lines and returns each response line parsed.
fn mcp_session(model: &std::path::Path, requests: &[Value]) -> (std::process::Output, Vec<Value>) {
    let mut input = String::new();
    for request in requests {
        input.push_str(&request.to_string());
        input.push('\n');
    }
    let model_s = arg(model);
    let out = plumb_with_stdin(["mcp", model_s.as_str()], &input);
    let responses = stdout_of(&out)
        .lines()
        .map(|line| serde_json::from_str(line).expect("response line is JSON"))
        .collect();
    (out, responses)
}

fn init_requests() -> Vec<Value> {
    vec![
        serde_json::from_str(INIT).expect("init json"),
        serde_json::from_str(INITIALIZED).expect("initialized json"),
    ]
}

fn tool_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

/// The JSON text inside the first text item of a tools/call result.
fn result_text(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("text item");
    serde_json::from_str(text).expect("tool text is JSON")
}

#[test]
fn mcp_initialize_reports_the_plumb_server() {
    let dir = TempDir::new("mcp-init");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (out, responses) = mcp_session(&model, &init_requests()[..1]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    assert_eq!(responses.len(), 1);
    let result = &responses[0]["result"];
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(result["serverInfo"]["name"], "plumb");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(result["protocolVersion"].is_string());
    assert!(result["capabilities"]["tools"].is_object());
}

#[test]
fn mcp_tools_list_offers_the_four_tools() {
    let dir = TempDir::new("mcp-tools");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let (out, responses) = mcp_session(&model, &requests);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let list = responses
        .iter()
        .find(|r| r["id"] == 2)
        .expect("tools/list response");
    let tools = list["result"]["tools"].as_array().expect("tools");
    let mut names: Vec<&str> = tools
        .iter()
        .map(|t| t["name"].as_str().expect("name"))
        .collect();
    names.sort_unstable();
    assert_eq!(names, vec!["clash", "edit", "open", "query", "render"]);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
}

#[test]
fn mcp_query_returns_the_model_summary() {
    let dir = TempDir::new("mcp-query");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(tool_call(3, "query", json!({})));
    let (out, responses) = mcp_session(&model, &requests);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let reply = responses
        .iter()
        .find(|r| r["id"] == 3)
        .expect("query reply");
    assert_eq!(reply["result"]["isError"], false);
    let summary_json = result_text(reply);
    assert_eq!(summary_json["entities"], summary.entities);
    assert_eq!(summary_json["elements"], 177);
    assert_eq!(summary_json["schema"], "IFC4");
}

#[test]
fn mcp_query_filter_matches_the_library_count() {
    let dir = TempDir::new("mcp-filter");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(tool_call(
        4,
        "query",
        json!({"filter": {"types": ["IfcBeam"], "limit": 2}}),
    ));
    let (_, responses) = mcp_session(&model, &requests);
    let reply = responses.iter().find(|r| r["id"] == 4).expect("reply");
    let body = result_text(reply);
    assert_eq!(body["count"], summary.beams);
    assert_eq!(body["truncated"], true);
    assert_eq!(body["elements"].as_array().expect("elements").len(), 2);

    let session = open_session(&model);
    let expected = session.search(&Query {
        types: vec!["IfcBeam".into()],
        ..Query::default()
    });
    assert_eq!(body["elements"][0]["id"], expected[0].id);
}

#[test]
fn mcp_unresolved_element_is_a_tool_error_not_a_crash() {
    let dir = TempDir::new("mcp-err");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(tool_call(5, "query", json!({"element": "no-such-guid"})));
    requests.push(tool_call(6, "query", json!({})));
    let (out, responses) = mcp_session(&model, &requests);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let failed = responses.iter().find(|r| r["id"] == 5).expect("reply 5");
    assert_eq!(failed["result"]["isError"], true);
    let ok = responses.iter().find(|r| r["id"] == 6).expect("reply 6");
    assert_eq!(ok["result"]["isError"], false);
}

#[test]
fn mcp_clash_tool_reports_the_generator_expectation() {
    let dir = TempDir::new("mcp-clash");
    let (model, summary) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(tool_call(
        7,
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}}),
    ));
    let (_, responses) = mcp_session(&model, &requests);
    let reply = responses.iter().find(|r| r["id"] == 7).expect("reply");
    assert_eq!(
        result_text(reply)["total"],
        summary.expected_duct_beam_clashes
    );
}

#[test]
fn mcp_with_empty_input_exits_zero_and_prints_nothing() {
    let dir = TempDir::new("mcp-empty");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb_with_stdin(["mcp", model_s.as_str()], "");
    assert_eq!(status_of(&out), 0);
    assert!(stdout_of(&out).is_empty());
}

#[test]
fn mcp_with_missing_model_is_an_error() {
    let dir = TempDir::new("mcp-missing");
    let path = dir.file("nope.ifc");
    let path_s = arg(&path);
    let out = plumb_with_stdin(["mcp", path_s.as_str()], "");
    assert_failure(&out);
}

#[test]
fn mcp_stdout_holds_only_json_rpc_lines() {
    let dir = TempDir::new("mcp-lines");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let mut requests = init_requests();
    requests.push(json!({"jsonrpc":"2.0","id":9,"method":"ping"}));
    let (out, responses) = mcp_session(&model, &requests);
    assert_eq!(status_of(&out), 0);
    assert_eq!(stdout_of(&out).lines().count(), responses.len());
    for response in &responses {
        assert_eq!(response["jsonrpc"], "2.0");
    }
}

// ---- bench -------------------------------------------------------------------------------

const BENCH_KEYS: [&str; 17] = [
    "file",
    "bytes",
    "runs",
    "source_format",
    "import_ms",
    "step_bytes",
    "entities",
    "elements",
    "meshes",
    "clashes",
    "parse_ms",
    "index_ms",
    "geometry_ms",
    "clash_ms",
    "render_ms",
    "write_ms",
    "parse_mb_per_s",
];

fn bench_json(model: &std::path::Path, extra: &[&str]) -> Value {
    let model_s = arg(model);
    let mut args = vec!["bench", model_s.as_str()];
    args.extend_from_slice(extra);
    args.push("--json");
    let out = plumb(args);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    json_line(&out)
}

#[test]
fn bench_json_has_exactly_the_contract_keys() {
    let dir = TempDir::new("bench-keys");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = bench_json(&model, &["--runs", "2"]);
    let object = json.as_object().expect("object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut expected: Vec<&str> = BENCH_KEYS.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected);
}

#[test]
fn bench_json_counts_match_the_library() {
    let dir = TempDir::new("bench-counts");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = bench_json(&model, &["--runs", "1"]);

    let mut session = open_session(&model);
    let ids: Vec<u64> = session.index().elements().iter().map(|e| e.id).collect();
    assert_eq!(json["file"], arg(&model).as_str());
    assert_eq!(
        json["bytes"],
        std::fs::metadata(&model).expect("meta").len()
    );
    assert_eq!(json["runs"], 1);
    assert_eq!(json["entities"], session.file().len());
    assert_eq!(json["elements"], ids.len());

    let meshes: Vec<_> = ids
        .iter()
        .filter_map(|&id| session.mesh(id).cloned().map(|m| (id, m)))
        .collect();
    assert_eq!(json["meshes"], meshes.len());

    let engine = ClashEngine::new(meshes.iter().map(|(id, m)| (*id, m)));
    let test = ClashTest {
        name: "expected".into(),
        set_a: ids.clone(),
        tolerance: 0.0,
        ..ClashTest::default()
    };
    assert_eq!(json["clashes"], engine.run(&test).len());
}

#[test]
fn bench_timings_are_finite_and_non_negative() {
    let dir = TempDir::new("bench-times");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let json = bench_json(&model, &[]);
    assert_eq!(json["runs"], 5, "default runs");
    for key in [
        "parse_ms",
        "index_ms",
        "geometry_ms",
        "clash_ms",
        "render_ms",
        "write_ms",
    ] {
        let value = json[key]
            .as_f64()
            .unwrap_or_else(|| panic!("{key} is a number"));
        assert!(value.is_finite() && value >= 0.0, "{key} = {value}");
    }
    let rate = json["parse_mb_per_s"].as_f64().expect("rate");
    assert!(rate.is_finite() && rate > 0.0, "rate {rate}");
}

#[test]
fn bench_text_output_lists_every_stage() {
    let dir = TempDir::new("bench-text");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    let out = plumb(["bench", model_s.as_str(), "--runs", "1"]);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    let text = stdout_of(&out);
    for stage in ["parse", "index", "geometry", "clash", "render", "write"] {
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with(stage)),
            "no {stage} line in {text}"
        );
    }
    assert!(!text.trim_start().starts_with('{'));
}

#[test]
fn bench_zero_runs_is_an_error() {
    let dir = TempDir::new("bench-zero");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model_s = arg(&model);
    assert_failure(&plumb(["bench", model_s.as_str(), "--runs", "0"]));
}

#[test]
fn bench_missing_file_is_an_error() {
    let dir = TempDir::new("bench-missing");
    let path = dir.file("nope.ifc");
    let path_s = arg(&path);
    assert_failure(&plumb(["bench", path_s.as_str(), "--json"]));
}
