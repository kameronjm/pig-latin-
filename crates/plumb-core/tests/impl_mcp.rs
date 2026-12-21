//! MCP tool tests: the four tools over a generated model, their result shapes, and every error
//! path including malformed arguments.

use base64::Engine as _;
use plumb_core::{PlumbTools, Session};
use plumb_gen::{generate, GenOptions, GenSummary};
use plumb_mcp::{Content, Server, ToolHandler, ToolResult};
use serde_json::{json, Value};

fn tools_for(opts: &GenOptions) -> (PlumbTools, GenSummary) {
    let (text, summary) = generate(opts);
    let session = Session::from_bytes(text.as_bytes()).expect("generated file parses");
    (PlumbTools::new(session), summary)
}

fn tools() -> (PlumbTools, GenSummary) {
    tools_for(&GenOptions::default())
}

fn text_of(result: &ToolResult) -> &str {
    match &result.content[0] {
        Content::Text(text) => text,
        other => panic!("first item is not text: {other:?}"),
    }
}

fn json_of(result: &ToolResult) -> Value {
    assert!(!result.is_error, "unexpected error: {}", text_of(result));
    assert_eq!(result.content.len(), 1, "one text item");
    serde_json::from_str(text_of(result)).expect("text is JSON")
}

fn assert_error(result: &ToolResult) {
    assert!(result.is_error, "expected an error result");
    assert_eq!(result.content.len(), 1);
    assert!(!text_of(result).is_empty());
}

fn element_id(tools: &mut PlumbTools, name: &str) -> u64 {
    let result = tools.call("query", json!({"filter": {"name": name, "limit": 1}}));
    let body = json_of(&result);
    body["elements"][0]["id"].as_u64().expect("element id")
}

fn png_of(result: &ToolResult) -> Vec<u8> {
    match &result.content[0] {
        Content::Image {
            data_base64,
            mime_type,
        } => {
            assert_eq!(mime_type, "image/png");
            base64::engine::general_purpose::STANDARD
                .decode(data_base64)
                .expect("standard base64")
        }
        other => panic!("first item is not an image: {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Handler identity and tool list
// ---------------------------------------------------------------------------------------------

#[test]
fn handler_identity_and_instructions() {
    let (tools, _) = tools();
    assert_eq!(tools.server_name(), "plumb");
    assert_eq!(tools.server_version(), env!("CARGO_PKG_VERSION"));
    let instructions = tools.instructions().expect("instructions");
    assert!(instructions.contains("one open IFC"));
}

#[test]
fn tools_lists_four_tools_with_object_schemas() {
    let (tools, _) = tools();
    let defs = tools.tools();
    let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, vec!["query", "clash", "render", "edit"]);
    for def in &defs {
        assert_eq!(def.input_schema["type"], "object", "{}", def.name);
        assert!(!def.description.is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// query
// ---------------------------------------------------------------------------------------------

#[test]
fn query_without_arguments_returns_summary() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call("query", json!({})));
    assert_eq!(body["schema"], "IFC4");
    assert_eq!(
        body["elements"],
        summary.columns
            + summary.beams
            + summary.slabs
            + summary.walls
            + summary.doors
            + summary.ducts
    );
    assert_eq!(body["spatial"], summary.storeys + 2);
    assert!(body["bounds"].is_object());
    assert_eq!(body["undo_depth"], 0);
    assert_eq!(body["redo_depth"], 0);
}

#[test]
fn query_empty_object_equals_no_arguments() {
    let (mut tools, _) = tools();
    let a = tools.call("query", json!({}));
    let b = tools.call("query", json!({"properties": null}));
    assert_eq!(a, b);
}

#[test]
fn query_element_returns_details() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "W-L1-S");
    let body = json_of(&tools.call("query", json!({"element": format!("#{id}")})));
    assert_eq!(body["id"], id);
    assert_eq!(body["ifc_type"], "IfcWall");
    assert_eq!(body["name"], "W-L1-S");
    assert!(!body["property_sets"].as_array().unwrap().is_empty());
    assert!(body["bounds"]["min"].is_array());
}

#[test]
fn query_element_accepts_global_id_and_bare_id() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "C-L2-1-1");
    let by_id = json_of(&tools.call("query", json!({"element": id.to_string()})));
    let guid = by_id["global_id"].as_str().unwrap().to_string();
    let by_guid = json_of(&tools.call("query", json!({"element": guid})));
    assert_eq!(by_guid["id"], id);
}

#[test]
fn query_element_unresolved_is_error() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("query", json!({"element": "#424242424"})));
}

#[test]
fn query_element_and_filter_together_is_error() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("query", json!({"element": "#1", "filter": {}})));
}

#[test]
fn query_filter_returns_count_truncated_and_elements() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call("query", json!({"filter": {"types": ["IfcBeam"]}})));
    assert_eq!(body["count"], summary.beams);
    assert_eq!(body["truncated"], summary.beams > 100);
    assert_eq!(
        body["elements"].as_array().unwrap().len(),
        summary.beams.min(100)
    );
    assert!(body["elements"][0].get("property_sets").is_none());
}

#[test]
fn query_filter_limit_applies_but_count_ignores_it() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call(
        "query",
        json!({"filter": {"types": ["IfcBeam"], "limit": 4}}),
    ));
    assert_eq!(body["count"], summary.beams);
    assert_eq!(body["truncated"], true);
    assert_eq!(body["elements"].as_array().unwrap().len(), 4);
}

#[test]
fn query_filter_limit_zero_returns_no_rows() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call(
        "query",
        json!({"filter": {"types": ["IfcColumn"], "limit": 0}}),
    ));
    assert_eq!(body["count"], summary.columns);
    assert_eq!(body["truncated"], true);
    assert!(body["elements"].as_array().unwrap().is_empty());
}

#[test]
fn query_filter_properties_flag_adds_property_sets() {
    let (mut tools, _) = tools();
    let body = json_of(&tools.call(
        "query",
        json!({"filter": {"types": ["IfcWall"], "limit": 2}, "properties": true}),
    ));
    let rows = body["elements"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        let sets = row["property_sets"].as_array().expect("property_sets");
        assert!(sets.iter().any(|set| set["name"] == "Pset_WallCommon"));
    }
}

#[test]
fn query_filter_by_property_value() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call(
        "query",
        json!({"filter": {"property": {"pset": "Pset_WallCommon", "name": "FireRating", "value": "60"}}}),
    ));
    assert_eq!(body["count"], summary.walls);
}

#[test]
fn query_filter_by_storey_and_global_id() {
    let (mut tools, _) = tools();
    let body = json_of(&tools.call(
        "query",
        json!({"filter": {"storey": "Level 3", "types": ["IfcDoor"]}}),
    ));
    assert_eq!(body["count"], 1);
    let row = &body["elements"][0];
    assert_eq!(row["storey"], "Level 3");
    let guid = row["global_id"].as_str().unwrap().to_string();
    let by_guid = json_of(&tools.call("query", json!({"filter": {"global_ids": [guid.clone()]}})));
    assert_eq!(by_guid["count"], 1);
    assert_eq!(by_guid["elements"][0]["global_id"], guid);
}

#[test]
fn query_filter_empty_matches_everything_in_count() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call("query", json!({"filter": {}})));
    let total = summary.columns
        + summary.beams
        + summary.slabs
        + summary.walls
        + summary.doors
        + summary.ducts
        + summary.storeys
        + 2;
    assert_eq!(body["count"], total);
}

#[test]
fn query_malformed_arguments_are_errors() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("query", json!({"filter": 5})));
    assert_error(&tools.call("query", json!({"filter": "IfcWall"})));
    assert_error(&tools.call("query", json!({"filter": {"limit": "ten"}})));
    assert_error(&tools.call("query", json!({"filter": {"limit": -1}})));
    assert_error(&tools.call("query", json!({"filter": {"types": "IfcWall"}})));
    assert_error(&tools.call("query", json!({"filter": {"property": {"value": "x"}}})));
    assert_error(&tools.call("query", json!({"filter": {}, "properties": "yes"})));
    assert_error(&tools.call("query", json!({"element": 12})));
    assert_error(&tools.call("query", json!({"element": ["#1"]})));
}

// ---------------------------------------------------------------------------------------------
// clash
// ---------------------------------------------------------------------------------------------

#[test]
fn clash_reports_expected_total_and_rows() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}}),
    ));
    assert_eq!(body["total"], summary.expected_duct_beam_clashes);
    assert_eq!(body["set_a"], summary.ducts);
    assert_eq!(body["set_b"], summary.beams);
    let first = &body["clashes"][0];
    assert_eq!(first["a"]["ifc_type"], "IfcDuctSegment");
    assert_eq!(first["b"]["ifc_type"], "IfcBeam");
    assert_eq!(first["kind"], "hard");
    assert_eq!(first["distance"], 0.0);
    assert_eq!(first["point"].as_array().unwrap().len(), 3);
}

#[test]
fn clash_default_limit_is_100() {
    // 8 storeys x 3 even ducts x 5 inner lines = 120 clashes.
    let opts = GenOptions {
        storeys: 8,
        bays_x: 6,
        ducts_per_storey: 6,
        ..GenOptions::default()
    };
    let (mut tools, summary) = tools_for(&opts);
    assert!(summary.expected_duct_beam_clashes > 100);
    let body = json_of(&tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}}),
    ));
    assert_eq!(body["total"], summary.expected_duct_beam_clashes);
    assert_eq!(body["clashes"].as_array().unwrap().len(), 100);
}

#[test]
fn clash_explicit_limit_and_self_test() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "limit": 1}),
    ));
    assert_eq!(body["total"], summary.expected_duct_beam_clashes);
    assert_eq!(body["clashes"].as_array().unwrap().len(), 1);

    let self_test = json_of(&tools.call("clash", json!({"a": {"types": ["IfcDuctSegment"]}})));
    assert_eq!(self_test["set_b"], 0);
    assert_eq!(self_test["total"], 0);
}

#[test]
fn clash_defaults_match_everything_for_set_a() {
    let (mut tools, summary) = tools();
    let body = json_of(&tools.call("clash", json!({})));
    let elements = summary.columns
        + summary.beams
        + summary.slabs
        + summary.walls
        + summary.doors
        + summary.ducts;
    assert_eq!(body["set_a"], elements);
    assert_eq!(body["set_b"], 0);
}

#[test]
fn clash_clearance_and_tolerance_are_applied() {
    let (mut tools, _) = tools();
    let body = json_of(&tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "tolerance": 0.31}),
    ));
    assert_eq!(body["total"], 0);
    let clearance = json_of(&tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "clearance": 0.0}),
    ));
    assert_eq!(clearance["total"], 9);
}

#[test]
fn clash_malformed_arguments_are_errors() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("clash", json!({"a": "IfcWall"})));
    assert_error(&tools.call("clash", json!({"a": {"types": 3}})));
    assert_error(&tools.call("clash", json!({"b": 7})));
    assert_error(&tools.call("clash", json!({"limit": "many"})));
    assert_error(&tools.call("clash", json!({"limit": -2})));
    assert_error(&tools.call("clash", json!({"tolerance": "small"})));
    assert_error(&tools.call("clash", json!({"tolerance": -0.1})));
    assert_error(&tools.call("clash", json!({"clearance": -1.0})));
}

// ---------------------------------------------------------------------------------------------
// render
// ---------------------------------------------------------------------------------------------

#[test]
fn render_returns_image_then_summary_line() {
    let (mut tools, _) = tools();
    let result = tools.call("render", json!({"width": 320, "height": 240}));
    assert!(!result.is_error);
    assert_eq!(result.content.len(), 2);
    let png = png_of(&result);
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert_eq!((width, height), (320, 240));
    match &result.content[1] {
        Content::Text(line) => assert_eq!(line, "iso 320x240, 177 elements, 0 highlighted"),
        other => panic!("second item is not text: {other:?}"),
    }
}

#[test]
fn render_defaults_and_highlight_count() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "W-L1-S");
    let result = tools.call(
        "render",
        json!({"view": "TOP", "highlight": [format!("#{id}")]}),
    );
    match &result.content[1] {
        Content::Text(line) => assert_eq!(line, "top 800x600, 177 elements, 1 highlighted"),
        other => panic!("second item is not text: {other:?}"),
    }
}

#[test]
fn render_with_empty_arguments_uses_iso_800_600() {
    let (mut tools, _) = tools();
    let result = tools.call("render", json!({}));
    assert!(!result.is_error);
    match &result.content[1] {
        Content::Text(line) => assert!(line.starts_with("iso 800x600,"), "{line}"),
        other => panic!("second item is not text: {other:?}"),
    }
}

#[test]
fn render_invalid_arguments_are_errors() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("render", json!({"view": "oblique"})));
    assert_error(&tools.call("render", json!({"view": 3})));
    assert_error(&tools.call("render", json!({"width": 0})));
    assert_error(&tools.call("render", json!({"height": 4097})));
    assert_error(&tools.call("render", json!({"width": "wide"})));
    assert_error(&tools.call("render", json!({"width": -5})));
    assert_error(&tools.call("render", json!({"highlight": 5})));
    assert_error(&tools.call("render", json!({"highlight": ["#999999"]})));
    assert_error(&tools.call("render", json!({"focus": ["#999999"]})));
    assert_error(&tools.call("render", json!({"dim_others": "no"})));
}

// ---------------------------------------------------------------------------------------------
// edit
// ---------------------------------------------------------------------------------------------

#[test]
fn edit_ops_returns_changeset_depths_and_preview() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "W-L1-N");
    let result = tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": id, "value": "North wall"}]}),
    );
    assert!(!result.is_error);
    assert_eq!(result.content.len(), 2, "text and preview image");
    let body: Value = serde_json::from_str(text_of(&result)).unwrap();
    assert_eq!(body["changeset"]["modified"], json!([id]));
    assert_eq!(body["undo_depth"], 1);
    assert_eq!(body["redo_depth"], 0);
    // The edit reply is the text item followed by the preview image.
    let preview = ToolResult {
        content: vec![result.content[1].clone()],
        is_error: false,
    };
    let png = png_of(&preview);
    assert_eq!(&png[1..4], b"PNG");
    let check = json_of(&tools.call("query", json!({"element": format!("#{id}")})));
    assert_eq!(check["name"], "North wall");
}

#[test]
fn edit_preview_false_returns_only_text() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "W-L1-E");
    let result = tools.call(
        "edit",
        json!({"ops": [{"op": "set_tag", "id": id, "value": "T1"}], "preview": false}),
    );
    assert!(!result.is_error);
    assert_eq!(result.content.len(), 1);
    let body: Value = serde_json::from_str(text_of(&result)).unwrap();
    assert_eq!(body["changeset"]["modified"], json!([id]));
}

#[test]
fn edit_move_changes_preview_and_element_bounds() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "C-L1-2-2");
    let before = json_of(&tools.call("query", json!({"element": format!("#{id}")})))["bounds"]
        ["min"][0]
        .as_f64()
        .unwrap();
    let result = tools.call(
        "edit",
        json!({"ops": [{"op": "move", "id": id, "delta": [1000.0, 0.0, 0.0]}]}),
    );
    assert!(!result.is_error);
    let after = json_of(&tools.call("query", json!({"element": format!("#{id}")})))["bounds"]
        ["min"][0]
        .as_f64()
        .unwrap();
    assert!((after - before - 1.0).abs() < 1e-6);
}

#[test]
fn edit_undo_and_redo_round_trip() {
    let (mut tools, _) = tools();
    let id = element_id(&mut tools, "W-L2-W");
    tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": id, "value": "Renamed"}], "preview": false}),
    );
    let undone = tools.call("edit", json!({"undo": true}));
    assert!(!undone.is_error);
    let body: Value = serde_json::from_str(text_of(&undone)).unwrap();
    assert_eq!(body["undo_depth"], 0);
    assert_eq!(body["redo_depth"], 1);
    assert_eq!(body["changeset"]["modified"], json!([id]));
    assert_eq!(
        undone.content.len(),
        2,
        "undo previews the modified element"
    );
    assert_eq!(
        json_of(&tools.call("query", json!({"element": id.to_string()})))["name"],
        "W-L2-W"
    );

    let redone = tools.call("edit", json!({"redo": true, "preview": false}));
    assert!(!redone.is_error);
    assert_eq!(
        json_of(&tools.call("query", json!({"element": id.to_string()})))["name"],
        "Renamed"
    );
}

#[test]
fn edit_undo_or_redo_with_nothing_is_error() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("edit", json!({"undo": true})));
    assert_error(&tools.call("edit", json!({"redo": true})));
}

#[test]
fn edit_save_writes_file_and_reports_bytes() {
    let (mut tools, _) = tools();
    let path = std::env::temp_dir().join(format!("plumb_core_mcp_save_{}.ifc", std::process::id()));
    let path_text = path.to_str().unwrap().to_string();
    let result = tools.call("edit", json!({"save": path_text}));
    let body = json_of(&result);
    assert_eq!(body["saved"], path_text.as_str());
    let on_disk = std::fs::metadata(&path).expect("written").len();
    assert_eq!(body["bytes"], on_disk);
    std::fs::remove_file(&path).ok();
}

#[test]
fn edit_requires_exactly_one_of_ops_undo_redo_save() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("edit", json!({})));
    assert_error(&tools.call("edit", json!({"undo": true, "redo": true})));
    assert_error(&tools.call("edit", json!({"ops": [], "save": "x.ifc"})));
    assert_error(&tools.call("edit", json!({"preview": true})));
    assert_error(&tools.call("edit", json!({"ops": null})));
}

#[test]
fn edit_empty_ops_is_a_no_op() {
    let (mut tools, _) = tools();
    let result = tools.call("edit", json!({"ops": []}));
    let body = json_of(&result);
    assert_eq!(body["undo_depth"], 0);
    assert!(body["changeset"]["added"].as_array().unwrap().is_empty());
}

#[test]
fn edit_malformed_arguments_are_errors() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("edit", json!({"ops": 3})));
    assert_error(&tools.call("edit", json!({"ops": "set_name"})));
    assert_error(&tools.call("edit", json!({"ops": [{"op": "explode", "id": 1}]})));
    assert_error(&tools.call("edit", json!({"ops": [{"op": "set_name"}]})));
    assert_error(&tools.call(
        "edit",
        json!({"ops": [{"op": "move", "id": 1, "delta": [1, 2]}]}),
    ));
    assert_error(&tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": -1, "value": "x"}]}),
    ));
    assert_error(&tools.call(
        "edit",
        json!({"ops": [{"op": "set_name", "id": 999999, "value": "x"}]}),
    ));
    assert_error(&tools.call("edit", json!({"undo": "yes"})));
    assert_error(&tools.call("edit", json!({"undo": false})));
    assert_error(&tools.call("edit", json!({"save": 7})));
    assert_error(&tools.call("edit", json!({"save": "/no/such/dir/x.ifc"})));
    assert_error(&tools.call("edit", json!({"preview": "maybe", "undo": true})));
}

#[test]
fn edit_failed_ops_leave_history_empty() {
    let (mut tools, _) = tools();
    let result = tools.call("edit", json!({"ops": [{"op": "delete", "id": 999999}]}));
    assert_error(&result);
    assert_eq!(tools.session().undo_depth(), 0);
}

// ---------------------------------------------------------------------------------------------
// Dispatch, JSON-RPC and error paths
// ---------------------------------------------------------------------------------------------

#[test]
fn unknown_tool_is_error() {
    let (mut tools, _) = tools();
    assert_error(&tools.call("delete_everything", json!({})));
}

#[test]
fn non_object_arguments_are_errors_for_every_tool() {
    let (mut tools, _) = tools();
    for name in ["query", "clash", "render", "edit"] {
        assert_error(&tools.call(name, json!([1, 2])));
        assert_error(&tools.call(name, json!("text")));
    }
}

#[test]
fn json_rpc_tools_call_round_trip() {
    let (tools, _) = tools();
    let mut server = Server::new(tools);

    let init = server
        .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#)
        .expect("response");
    let init: Value = serde_json::from_str(&init).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "plumb");
    assert!(init["result"]["instructions"].is_string());

    let list = server
        .handle_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("response");
    let list: Value = serde_json::from_str(&list).unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);

    let call = server
        .handle_message(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{"filter":{"types":["IfcSlab"]}}}}"#)
        .expect("response");
    let call: Value = serde_json::from_str(&call).unwrap();
    assert_eq!(call["result"]["isError"], false);
    let inner: Value =
        serde_json::from_str(call["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["count"], 3);

    let bad = server
        .handle_message(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"edit","arguments":{"ops":"no"}}}"#)
        .expect("response");
    let bad: Value = serde_json::from_str(&bad).unwrap();
    assert_eq!(bad["result"]["isError"], true);
}

#[test]
fn render_result_json_carries_png_base64() {
    let (tools, _) = tools();
    let mut server = Server::new(tools);
    let reply = server
        .handle_message(r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"render","arguments":{"width":16,"height":16}}}"#)
        .expect("response");
    let reply: Value = serde_json::from_str(&reply).unwrap();
    let image = &reply["result"]["content"][0];
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(image["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&bytes[1..4], b"PNG");
}
