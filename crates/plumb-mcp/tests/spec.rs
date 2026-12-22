//! Independent acceptance suite for plumb-mcp (written from docs/ARCHITECTURE.md,
//! section "plumb-mcp: MCP stdio server"). Black-box: public API and serde_json only.

use plumb_mcp::{
    Content, Server, ToolDef, ToolHandler, ToolResult, LATEST_PROTOCOL_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS,
};
use serde_json::{json, Value};
use std::io::Cursor;

// ---------------------------------------------------------------------------
// Test handlers and helpers
// ---------------------------------------------------------------------------

/// Handler with two tools: `echo` (returns its arguments as compact JSON text)
/// and `fail` (returns ToolResult::error("boom")). Records every call.
struct TestHandler {
    instructions: Option<String>,
    calls: Vec<(String, Value)>,
}

impl TestHandler {
    fn new(instructions: Option<&str>) -> TestHandler {
        TestHandler {
            instructions: instructions.map(|s| s.to_string()),
            calls: Vec::new(),
        }
    }
}

impl ToolHandler for TestHandler {
    fn server_name(&self) -> String {
        "plumb-test".to_string()
    }
    fn server_version(&self) -> String {
        "0.0.1".to_string()
    }
    fn instructions(&self) -> Option<String> {
        self.instructions.clone()
    }
    fn tools(&self) -> Vec<ToolDef> {
        vec![
            ToolDef {
                name: "echo".to_string(),
                description: "Echoes its arguments".to_string(),
                input_schema: json!({"type": "object"}),
            },
            ToolDef {
                name: "fail".to_string(),
                description: "Always fails".to_string(),
                input_schema: json!({"type": "object", "properties": {}}),
            },
        ]
    }
    fn call(&mut self, name: &str, arguments: Value) -> ToolResult {
        self.calls.push((name.to_string(), arguments.clone()));
        match name {
            "echo" => ToolResult::text(arguments.to_string()),
            _ => ToolResult::error("boom"),
        }
    }
}

/// Handler that does NOT override `instructions()`, so the trait default (None) applies.
struct Bare;

impl ToolHandler for Bare {
    fn server_name(&self) -> String {
        "bare".to_string()
    }
    fn server_version(&self) -> String {
        "1.0.0".to_string()
    }
    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    fn call(&mut self, _name: &str, _arguments: Value) -> ToolResult {
        ToolResult::text("bare")
    }
}

fn parse(s: &str) -> Value {
    serde_json::from_str(s).expect("response must be valid JSON")
}

/// Sends one line and expects exactly one response, parsed.
fn reply<H: ToolHandler>(srv: &mut Server<H>, line: &str) -> Value {
    let out = srv
        .handle_message(line)
        .expect("a request must get a response");
    parse(&out)
}

/// Sends one line and expects no output at all.
fn assert_silent<H: ToolHandler>(srv: &mut Server<H>, line: &str) {
    let out = srv.handle_message(line);
    assert!(out.is_none(), "expected no output, got {:?}", out);
}

/// Builds a JSON-RPC request line. `params` is omitted when None.
fn req(id: Value, method: &str, params: Option<Value>) -> String {
    let mut m = json!({"jsonrpc": "2.0", "id": id, "method": method});
    if let Some(p) = params {
        m["params"] = p;
    }
    m.to_string()
}

/// Builds a JSON-RPC notification line (no id member). `params` is omitted when None.
fn notif(method: &str, params: Option<Value>) -> String {
    let mut m = json!({"jsonrpc": "2.0", "method": method});
    if let Some(p) = params {
        m["params"] = p;
    }
    m.to_string()
}

fn init_params(version: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": {},
        "clientInfo": {"name": "tester", "version": "0"}
    })
}

fn err_code(v: &Value) -> i64 {
    v["error"]["code"]
        .as_i64()
        .expect("error.code must be an integer")
}

fn assert_error_with_null_id(v: &Value, code: i64) {
    assert_eq!(err_code(v), code, "wrong error code in {}", v);
    assert!(v.get("id").is_some(), "id member must be present in {}", v);
    assert!(v["id"].is_null(), "id must be null in {}", v);
}

fn echo_text(v: &Value) -> Value {
    let text = v["result"]["content"][0]["text"]
        .as_str()
        .expect("echo text item");
    parse(text)
}

fn server() -> Server<TestHandler> {
    Server::new(TestHandler::new(None))
}

fn sorted_keys(v: &Value) -> Vec<String> {
    let mut keys: Vec<String> = v
        .as_object()
        .expect("object expected")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

#[test]
fn latest_protocol_version_is_2025_11_25() {
    assert_eq!(LATEST_PROTOCOL_VERSION, "2025-11-25");
}

#[test]
fn supported_protocol_versions_exact_list() {
    assert_eq!(
        SUPPORTED_PROTOCOL_VERSIONS.to_vec(),
        vec!["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
    );
}

#[test]
fn latest_version_is_among_supported_versions() {
    assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&LATEST_PROTOCOL_VERSION));
}

// ---------------------------------------------------------------------------
// ToolResult and Content
// ---------------------------------------------------------------------------

#[test]
fn text_constructor_is_one_text_item_not_error() {
    let r = ToolResult::text("hi");
    assert_eq!(
        r,
        ToolResult {
            content: vec![Content::Text("hi".to_string())],
            is_error: false,
        }
    );
}

#[test]
fn text_constructor_accepts_owned_string() {
    let r = ToolResult::text(String::from("owned"));
    assert_eq!(r.content, vec![Content::Text("owned".to_string())]);
    assert!(!r.is_error);
}

#[test]
fn error_constructor_is_one_text_item_flagged_error() {
    let r = ToolResult::error("bad input");
    assert_eq!(
        r,
        ToolResult {
            content: vec![Content::Text("bad input".to_string())],
            is_error: true,
        }
    );
}

#[test]
fn to_json_text_result_shape() {
    let v = ToolResult::text("hello").to_json();
    assert_eq!(
        v,
        json!({"content": [{"type": "text", "text": "hello"}], "isError": false})
    );
}

#[test]
fn to_json_error_result_shape() {
    let v = ToolResult::error("nope").to_json();
    assert_eq!(
        v,
        json!({"content": [{"type": "text", "text": "nope"}], "isError": true})
    );
}

#[test]
fn to_json_empty_content_is_empty_array() {
    let r = ToolResult {
        content: Vec::new(),
        is_error: false,
    };
    assert_eq!(r.to_json(), json!({"content": [], "isError": false}));
}

#[test]
fn to_json_keeps_multiple_items_in_order() {
    let r = ToolResult {
        content: vec![
            Content::Text("first".to_string()),
            Content::Text("second".to_string()),
            Content::Text("third".to_string()),
        ],
        is_error: false,
    };
    assert_eq!(
        r.to_json(),
        json!({
            "content": [
                {"type": "text", "text": "first"},
                {"type": "text", "text": "second"},
                {"type": "text", "text": "third"}
            ],
            "isError": false
        })
    );
}

#[test]
fn to_json_image_item_shape_uses_mime_type_camel_case() {
    let r = ToolResult {
        content: vec![Content::Image {
            data_base64: "QUJD".to_string(),
            mime_type: "image/png".to_string(),
        }],
        is_error: false,
    };
    assert_eq!(
        r.to_json(),
        json!({
            "content": [{"type": "image", "data": "QUJD", "mimeType": "image/png"}],
            "isError": false
        })
    );
}

#[test]
fn to_json_mixed_text_and_image_items() {
    let r = ToolResult {
        content: vec![
            Content::Text("caption".to_string()),
            Content::Image {
                data_base64: "AAAA".to_string(),
                mime_type: "image/png".to_string(),
            },
        ],
        is_error: true,
    };
    let v = r.to_json();
    assert_eq!(v["isError"], json!(true));
    assert_eq!(v["content"][0], json!({"type": "text", "text": "caption"}));
    assert_eq!(
        v["content"][1],
        json!({"type": "image", "data": "AAAA", "mimeType": "image/png"})
    );
}

#[test]
fn to_json_text_with_quotes_and_newline_round_trips() {
    // Serialisation escapes the characters; parsing must give back the original text.
    let original = "line one\n\"quoted\" \\ back";
    let v = ToolResult::text(original).to_json();
    assert_eq!(v["content"][0]["text"].as_str(), Some(original));
}

#[test]
fn to_json_top_level_has_exactly_content_and_is_error() {
    let v = ToolResult::text("x").to_json();
    assert_eq!(sorted_keys(&v), vec!["content", "isError"]);
}

// ---------------------------------------------------------------------------
// ToolDef
// ---------------------------------------------------------------------------

#[test]
fn tooldef_serializes_input_schema_as_camel_case_key() {
    let def = ToolDef {
        name: "t".to_string(),
        description: "d".to_string(),
        input_schema: json!({"type": "object"}),
    };
    let v = serde_json::to_value(&def).expect("serialize");
    assert_eq!(
        v,
        json!({"name": "t", "description": "d", "inputSchema": {"type": "object"}})
    );
}

#[test]
fn tooldef_deserializes_from_camel_case_json() {
    let def: ToolDef = serde_json::from_value(json!({
        "name": "n",
        "description": "desc",
        "inputSchema": {"type": "object", "required": ["a"]}
    }))
    .expect("deserialize");
    assert_eq!(def.name, "n");
    assert_eq!(def.description, "desc");
    assert_eq!(
        def.input_schema,
        json!({"type": "object", "required": ["a"]})
    );
}

#[test]
fn tooldef_round_trip_preserves_nested_schema() {
    let schema = json!({
        "type": "object",
        "properties": {"x": {"type": "number", "minimum": 0.5}, "tags": {"type": "array"}},
        "required": ["x"]
    });
    let def = ToolDef {
        name: "rt".to_string(),
        description: "round trip".to_string(),
        input_schema: schema.clone(),
    };
    let back: ToolDef =
        serde_json::from_value(serde_json::to_value(&def).unwrap()).expect("round trip");
    assert_eq!(back, def);
    assert_eq!(back.input_schema, schema);
}

// ---------------------------------------------------------------------------
// initialize
// ---------------------------------------------------------------------------

#[test]
fn initialize_reports_server_info_from_handler() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(
        v["result"]["serverInfo"],
        json!({"name": "plumb-test", "version": "0.0.1"})
    );
}

#[test]
fn initialize_capabilities_are_tools_list_changed_false() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(
        v["result"]["capabilities"],
        json!({"tools": {"listChanged": false}})
    );
}

#[test]
fn initialize_echoes_supported_version_2025_06_18() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-06-18"))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-06-18"));
}

#[test]
fn initialize_echoes_supported_version_2025_03_26() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-03-26"))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-03-26"));
}

#[test]
fn initialize_echoes_supported_version_2024_11_05() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2024-11-05"))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2024-11-05"));
}

#[test]
fn initialize_echoes_latest_version_when_client_asks_for_it() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
}

#[test]
fn initialize_unsupported_future_version_falls_back_to_latest() {
    // "2999-01-01" is not in SUPPORTED_PROTOCOL_VERSIONS, so the server answers LATEST.
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2999-01-01"))),
    );
    assert_eq!(
        v["result"]["protocolVersion"],
        json!(LATEST_PROTOCOL_VERSION)
    );
}

#[test]
fn initialize_unsupported_old_version_falls_back_to_latest() {
    // "2024-01-01" is not in the supported list (only 2024-11-05 is).
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2024-01-01"))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
}

#[test]
fn initialize_empty_string_version_falls_back_to_latest() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params(""))),
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
}

#[test]
fn initialize_includes_instructions_when_handler_provides_some() {
    let mut srv = Server::new(TestHandler::new(Some("Use echo to test.")));
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(v["result"]["instructions"], json!("Use echo to test."));
}

#[test]
fn initialize_omits_instructions_when_default_none() {
    // Bare does not override instructions(), so the trait default None applies.
    let mut srv = Server::new(Bare);
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert!(v["result"].get("instructions").is_none());
}

#[test]
fn initialize_result_has_exactly_three_members_without_instructions() {
    let mut srv = Server::new(Bare);
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(
        sorted_keys(&v["result"]),
        vec!["capabilities", "protocolVersion", "serverInfo"]
    );
}

#[test]
fn initialize_response_is_a_result_with_jsonrpc_and_id() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(5), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(v["jsonrpc"], json!("2.0"));
    assert_eq!(v["id"], json!(5));
    assert!(v.get("error").is_none());
}

// ---------------------------------------------------------------------------
// ping
// ---------------------------------------------------------------------------

#[test]
fn ping_returns_empty_object_result() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(2), "ping", None));
    assert_eq!(v, json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
}

#[test]
fn ping_with_string_id_echoes_string_id() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!("p-1"), "ping", None));
    assert_eq!(v["id"], json!("p-1"));
    assert_eq!(v["result"], json!({}));
}

// ---------------------------------------------------------------------------
// tools/list
// ---------------------------------------------------------------------------

#[test]
fn tools_list_returns_handler_tools_in_order() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(3), "tools/list", None));
    let tools = v["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["echo", "fail"]);
}

#[test]
fn tools_list_entries_have_exactly_name_description_input_schema() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(3), "tools/list", None));
    let first = &v["result"]["tools"][0];
    assert_eq!(
        sorted_keys(first),
        vec!["description", "inputSchema", "name"]
    );
    assert_eq!(first["description"], json!("Echoes its arguments"));
}

#[test]
fn tools_list_passes_input_schema_through_unchanged() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(3), "tools/list", None));
    assert_eq!(
        v["result"]["tools"][1]["inputSchema"],
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn tools_list_with_no_tools_is_empty_array() {
    let mut srv = Server::new(Bare);
    let v = reply(&mut srv, &req(json!(3), "tools/list", None));
    assert_eq!(v["result"], json!({"tools": []}));
}

#[test]
fn tools_list_result_has_only_tools_member() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(3), "tools/list", None));
    assert_eq!(sorted_keys(&v["result"]), vec!["tools"]);
}

// ---------------------------------------------------------------------------
// tools/call
// ---------------------------------------------------------------------------

#[test]
fn tools_call_success_returns_handler_result_as_json() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(
            json!(4),
            "tools/call",
            Some(json!({"name": "echo", "arguments": {"x": 1}})),
        ),
    );
    assert_eq!(v["result"]["isError"], json!(false));
    assert_eq!(v["result"]["content"][0]["type"], json!("text"));
    // The handler echoes its arguments as text; the text parses back to {"x":1}.
    assert_eq!(echo_text(&v), json!({"x": 1}));
}

#[test]
fn tools_call_passes_name_and_arguments_to_handler() {
    let mut srv = server();
    reply(
        &mut srv,
        &req(
            json!(4),
            "tools/call",
            Some(json!({"name": "echo", "arguments": {"a": [1, 2], "b": "s"}})),
        ),
    );
    assert_eq!(srv.handler().calls.len(), 1);
    assert_eq!(srv.handler().calls[0].0, "echo");
    assert_eq!(srv.handler().calls[0].1, json!({"a": [1, 2], "b": "s"}));
}

#[test]
fn tools_call_missing_arguments_defaults_to_empty_object() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(4), "tools/call", Some(json!({"name": "echo"}))),
    );
    assert_eq!(srv.handler().calls[0].1, json!({}));
    assert_eq!(echo_text(&v), json!({}));
}

#[test]
fn tools_call_nested_arguments_are_passed_unchanged() {
    let mut srv = server();
    let args = json!({"deep": {"list": [null, true, 2.5, "x"]}});
    reply(
        &mut srv,
        &req(
            json!(4),
            "tools/call",
            Some(json!({"name": "echo", "arguments": args.clone()})),
        ),
    );
    assert_eq!(srv.handler().calls[0].1, args);
}

#[test]
fn tools_call_error_tool_yields_result_with_is_error_not_jsonrpc_error() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(6), "tools/call", Some(json!({"name": "fail"}))),
    );
    assert!(
        v.get("error").is_none(),
        "tool error must not be a JSON-RPC error"
    );
    assert_eq!(v["result"]["isError"], json!(true));
    assert_eq!(
        v["result"]["content"],
        json!([{"type": "text", "text": "boom"}])
    );
}

#[test]
fn tools_call_unknown_tool_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(7), "tools/call", Some(json!({"name": "nope"}))),
    );
    assert_eq!(err_code(&v), -32602);
    assert_eq!(v["id"], json!(7));
}

#[test]
fn tools_call_unknown_tool_does_not_reach_handler() {
    let mut srv = server();
    reply(
        &mut srv,
        &req(json!(7), "tools/call", Some(json!({"name": "nope"}))),
    );
    assert!(srv.handler().calls.is_empty());
}

#[test]
fn tools_call_missing_name_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(8), "tools/call", Some(json!({"arguments": {}}))),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_missing_params_entirely_is_minus_32602() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(8), "tools/call", None));
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_numeric_name_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(8), "tools/call", Some(json!({"name": 5}))),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_null_name_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(8), "tools/call", Some(json!({"name": null}))),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_empty_name_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(8), "tools/call", Some(json!({"name": ""}))),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_name_match_is_case_sensitive() {
    // Only the exact name "echo" is in tools(); "ECHO" is unknown.
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(8), "tools/call", Some(json!({"name": "ECHO"}))),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_string_arguments_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(
            json!(9),
            "tools/call",
            Some(json!({"name": "echo", "arguments": "not-an-object"})),
        ),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_array_arguments_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(
            json!(9),
            "tools/call",
            Some(json!({"name": "echo", "arguments": [1, 2]})),
        ),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_number_arguments_is_minus_32602() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(
            json!(9),
            "tools/call",
            Some(json!({"name": "echo", "arguments": 42})),
        ),
    );
    assert_eq!(err_code(&v), -32602);
}

#[test]
fn tools_call_text_result_with_newline_is_still_one_line() {
    let mut srv = server();
    let out = srv
        .handle_message(&req(
            json!(10),
            "tools/call",
            Some(json!({"name": "echo", "arguments": {"s": "a\nb"}})),
        ))
        .expect("response");
    assert!(!out.contains('\n'), "response must be a single line");
    assert_eq!(echo_text(&parse(&out)), json!({"s": "a\nb"}));
}

#[test]
fn tools_call_with_string_id_echoes_id() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!("call-A"), "tools/call", Some(json!({"name": "fail"}))),
    );
    assert_eq!(v["id"], json!("call-A"));
    assert_eq!(v["result"]["isError"], json!(true));
}

// ---------------------------------------------------------------------------
// Unknown methods
// ---------------------------------------------------------------------------

#[test]
fn unknown_method_is_minus_32601() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(11), "no/such/method", None));
    assert_eq!(err_code(&v), -32601);
    assert_eq!(v["id"], json!(11));
    assert!(v.get("result").is_none());
}

#[test]
fn unknown_method_with_string_id_echoes_string_id() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!("m-x"), "resources/list", None));
    assert_eq!(err_code(&v), -32601);
    assert_eq!(v["id"], json!("m-x"));
}

#[test]
fn unknown_method_error_message_is_a_string() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(11), "bogus", None));
    assert!(v["error"]["message"].is_string());
}

// ---------------------------------------------------------------------------
// Notifications: no output at all
// ---------------------------------------------------------------------------

#[test]
fn notifications_initialized_gives_no_output() {
    let mut srv = server();
    assert_silent(&mut srv, &notif("notifications/initialized", None));
}

#[test]
fn unknown_notification_method_gives_no_output() {
    let mut srv = server();
    assert_silent(&mut srv, &notif("notifications/unknown-thing", None));
}

#[test]
fn ping_without_id_is_a_notification_and_gives_no_output() {
    let mut srv = server();
    assert_silent(&mut srv, &notif("ping", None));
}

#[test]
fn tools_list_without_id_gives_no_output() {
    let mut srv = server();
    assert_silent(&mut srv, &notif("tools/list", None));
}

#[test]
fn tools_call_without_id_gives_no_output_even_for_unknown_tool() {
    let mut srv = server();
    assert_silent(
        &mut srv,
        &notif("tools/call", Some(json!({"name": "nope"}))),
    );
}

#[test]
fn unknown_method_notification_with_params_gives_no_output() {
    let mut srv = server();
    assert_silent(&mut srv, &notif("made/up", Some(json!({"a": 1, "b": [2]}))));
}

#[test]
fn notification_gives_no_output_on_repeat_too() {
    // Two notifications in a row, both silent; the server stays usable afterwards.
    let mut srv = server();
    assert_silent(&mut srv, &notif("notifications/initialized", None));
    assert_silent(&mut srv, &notif("notifications/initialized", None));
    let v = reply(&mut srv, &req(json!(1), "ping", None));
    assert_eq!(v["result"], json!({}));
}

// ---------------------------------------------------------------------------
// Parse errors and invalid requests (order of checks)
// ---------------------------------------------------------------------------

#[test]
fn invalid_json_is_minus_32700_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, "this is not json");
    assert_error_with_null_id(&v, -32700);
    assert!(v["error"]["message"].is_string());
}

#[test]
fn truncated_json_is_minus_32700() {
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc":"2.0","id":1,"method":"#);
    assert_error_with_null_id(&v, -32700);
}

#[test]
fn parse_error_response_has_no_result_member() {
    let mut srv = server();
    let v = reply(&mut srv, "{");
    assert!(v.get("result").is_none());
    assert!(v.get("error").is_some());
}

#[test]
fn top_level_array_is_minus_32600_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, "[1, 2, 3]");
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn top_level_number_is_minus_32600_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, "42");
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn top_level_string_is_minus_32600_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, r#""ping""#);
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn top_level_null_is_minus_32600_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, "null");
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn object_without_jsonrpc_member_is_minus_32600_echoing_id() {
    let mut srv = server();
    let v = reply(&mut srv, r#"{"id": 11, "method": "ping"}"#);
    assert_eq!(err_code(&v), -32600);
    assert_eq!(v["id"], json!(11));
}

#[test]
fn object_without_jsonrpc_and_without_id_is_minus_32600_with_null_id() {
    // Invalid messages are answered even without an id; only valid notifications are silent.
    let mut srv = server();
    let v = reply(&mut srv, r#"{"method": "ping"}"#);
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn wrong_jsonrpc_version_is_minus_32600() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        r#"{"jsonrpc": "1.0", "id": 12, "method": "ping"}"#,
    );
    assert_eq!(err_code(&v), -32600);
    assert_eq!(v["id"], json!(12));
}

#[test]
fn numeric_jsonrpc_member_is_minus_32600() {
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc": 2, "id": 13, "method": "ping"}"#);
    assert_eq!(err_code(&v), -32600);
    assert_eq!(v["id"], json!(13));
}

#[test]
fn invalid_request_without_id_is_answered_not_silenced() {
    // jsonrpc is wrong and there is no id: still an error response, with id null.
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc": "1.0", "method": "ping"}"#);
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn non_string_method_is_minus_32600_echoing_string_id() {
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc": "2.0", "id": "abc", "method": 7}"#);
    assert_eq!(err_code(&v), -32600);
    assert_eq!(v["id"], json!("abc"));
}

#[test]
fn non_string_method_without_id_is_answered_with_null_id() {
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc": "2.0", "method": 7}"#);
    assert_error_with_null_id(&v, -32600);
}

#[test]
fn invalid_request_takes_precedence_over_method_not_found() {
    // Order of checks: -32600 is decided before the method name is looked up.
    let mut srv = server();
    let v = reply(
        &mut srv,
        r#"{"jsonrpc": "1.0", "id": 14, "method": "no/such/method"}"#,
    );
    assert_eq!(err_code(&v), -32600);
}

#[test]
fn valid_request_with_unknown_method_is_32601_not_32600() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        r#"{"jsonrpc": "2.0", "id": 15, "method": "no/such/method"}"#,
    );
    assert_eq!(err_code(&v), -32601);
}

#[test]
fn invalid_json_is_checked_before_any_id_logic() {
    // Unparseable input carries no id, so the reply must use null.
    let mut srv = server();
    let v = reply(&mut srv, r#"{"jsonrpc": "2.0", "id": 16, "method": "ping""#);
    assert_error_with_null_id(&v, -32700);
}

#[test]
fn error_responses_have_no_result_member() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(17), "bogus", None));
    assert!(v.get("result").is_none());
    assert!(v.get("error").is_some());
}

#[test]
fn success_responses_have_no_error_member() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(18), "ping", None));
    assert!(v.get("error").is_none());
    assert!(v.get("result").is_some());
}

#[test]
fn every_response_carries_jsonrpc_2_0() {
    let mut srv = server();
    let lines = [
        req(json!(1), "ping", None),
        req(json!(2), "bogus", None),
        "{".to_string(),
        r#"{"id": 3, "method": "ping"}"#.to_string(),
    ];
    for line in lines.iter() {
        let v = reply(&mut srv, line);
        assert_eq!(v["jsonrpc"], json!("2.0"), "in response {}", v);
    }
}

// ---------------------------------------------------------------------------
// Id echo
// ---------------------------------------------------------------------------

#[test]
fn numeric_id_is_echoed_as_number() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(7), "ping", None));
    assert_eq!(v["id"], json!(7));
    assert!(v["id"].is_number());
}

#[test]
fn zero_id_is_echoed() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(0), "ping", None));
    assert_eq!(v["id"], json!(0));
}

#[test]
fn negative_id_is_echoed() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(-3), "ping", None));
    assert_eq!(v["id"], json!(-3));
}

#[test]
fn string_id_is_echoed_as_string() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!("req-42"), "ping", None));
    assert_eq!(v["id"], json!("req-42"));
    assert!(v["id"].is_string());
}

#[test]
fn numeric_looking_string_id_stays_a_string() {
    // The id "1" must not be converted to the number 1.
    let mut srv = server();
    let v = reply(&mut srv, &req(json!("1"), "ping", None));
    assert!(v["id"].is_string());
    assert_eq!(v["id"], json!("1"));
}

#[test]
fn empty_string_id_is_echoed() {
    let mut srv = server();
    let v = reply(&mut srv, &req(json!(""), "ping", None));
    assert_eq!(v["id"], json!(""));
}

#[test]
fn id_is_echoed_on_initialize_response() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        &req(json!(99), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(v["id"], json!(99));
}

#[test]
fn id_is_echoed_on_error_response_for_invalid_request() {
    let mut srv = server();
    let v = reply(
        &mut srv,
        r#"{"id": "bad-version", "jsonrpc": "9", "method": "ping"}"#,
    );
    assert_eq!(v["id"], json!("bad-version"));
}

// ---------------------------------------------------------------------------
// Server wrapper and determinism
// ---------------------------------------------------------------------------

#[test]
fn handler_accessor_returns_wrapped_handler() {
    let srv = server();
    assert_eq!(srv.handler().server_name(), "plumb-test");
    assert!(srv.handler().calls.is_empty());
}

#[test]
fn handler_mut_changes_are_seen_by_later_requests() {
    let mut srv = server();
    srv.handler_mut().instructions = Some("set later".to_string());
    let v = reply(
        &mut srv,
        &req(json!(1), "initialize", Some(init_params("2025-11-25"))),
    );
    assert_eq!(v["result"]["instructions"], json!("set later"));
}

#[test]
fn same_input_gives_same_output_string() {
    let mut srv = server();
    let line = req(json!(3), "tools/list", None);
    let a = srv.handle_message(&line).unwrap();
    let b = srv.handle_message(&line).unwrap();
    assert_eq!(a, b);
}

#[test]
fn response_string_is_single_line_for_plain_request() {
    let mut srv = server();
    let out = srv
        .handle_message(&req(json!(1), "tools/list", None))
        .expect("response");
    assert!(!out.contains('\n'));
}

// ---------------------------------------------------------------------------
// serve over a reader and writer
// ---------------------------------------------------------------------------

fn run_serve<H: ToolHandler>(srv: &mut Server<H>, input: &str) -> String {
    let mut out: Vec<u8> = Vec::new();
    srv.serve(Cursor::new(input.as_bytes()), &mut out)
        .expect("serve must return Ok at EOF");
    String::from_utf8(out).expect("output must be UTF-8")
}

#[test]
fn serve_skips_blank_lines_and_answers_each_request() {
    let mut srv = server();
    let input = format!(
        "{}\n\n{}\n\n\n{}\n",
        req(json!(1), "ping", None),
        req(json!(2), "tools/list", None),
        req(json!(3), "bogus", None)
    );
    let out = run_serve(&mut srv, &input);
    let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 3, "output was {:?}", out);
    assert_eq!(parse(lines[0])["id"], json!(1));
    assert_eq!(parse(lines[1])["id"], json!(2));
    assert_eq!(parse(lines[2])["id"], json!(3));
    assert_eq!(err_code(&parse(lines[2])), -32601);
}

#[test]
fn serve_writes_each_response_followed_by_newline() {
    let mut srv = server();
    let input = format!("{}\n", req(json!(1), "ping", None));
    let out = run_serve(&mut srv, &input);
    assert!(
        out.ends_with('\n'),
        "output {:?} must end with newline",
        out
    );
    assert_eq!(out.matches('\n').count(), 1);
}

#[test]
fn serve_output_lines_match_handle_message_outputs() {
    let mut srv = server();
    let lines = [
        req(json!(1), "ping", None),
        req(json!("s"), "tools/list", None),
        req(json!(3), "tools/call", Some(json!({"name": "fail"}))),
    ];
    let input = lines.join("\n") + "\n";
    let out = run_serve(&mut srv, &input);
    let served: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    let mut direct_srv = server();
    for (i, line) in lines.iter().enumerate() {
        let direct = direct_srv.handle_message(line).expect("response");
        assert_eq!(served[i], direct);
    }
}

#[test]
fn serve_continues_after_invalid_json_line() {
    let mut srv = server();
    let input = format!("not json\n{}\n", req(json!(21), "ping", None));
    let out = run_serve(&mut srv, &input);
    let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2);
    assert_error_with_null_id(&parse(lines[0]), -32700);
    assert_eq!(parse(lines[1])["id"], json!(21));
}

#[test]
fn serve_produces_no_output_for_notifications_only() {
    let mut srv = server();
    let input = format!(
        "{}\n{}\n",
        notif("notifications/initialized", None),
        notif("tools/call", Some(json!({"name": "nope"})))
    );
    let out = run_serve(&mut srv, &input);
    assert_eq!(out, "");
}

#[test]
fn serve_empty_input_gives_no_output_and_ok() {
    let mut srv = server();
    let out = run_serve(&mut srv, "");
    assert_eq!(out, "");
}

#[test]
fn serve_only_blank_lines_gives_no_output() {
    let mut srv = server();
    let out = run_serve(&mut srv, "\n\n\n");
    assert_eq!(out, "");
}

#[test]
fn serve_processes_final_line_without_trailing_newline() {
    let mut srv = server();
    let input = req(json!(31), "ping", None); // no trailing '\n'
    let out = run_serve(&mut srv, &input);
    let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(parse(lines[0])["id"], json!(31));
}

#[test]
fn serve_handles_tool_call_then_tool_error_in_sequence() {
    let mut srv = server();
    let input = format!(
        "{}\n{}\n",
        req(
            json!(1),
            "tools/call",
            Some(json!({"name": "echo", "arguments": {"k": "v"}}))
        ),
        req(json!(2), "tools/call", Some(json!({"name": "fail"})))
    );
    let out = run_serve(&mut srv, &input);
    let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(echo_text(&parse(lines[0])), json!({"k": "v"}));
    assert_eq!(parse(lines[1])["result"]["isError"], json!(true));
    assert_eq!(srv.handler().calls.len(), 2);
}

#[test]
fn serve_mixed_notifications_and_requests_only_answers_requests() {
    let mut srv = server();
    let input = format!(
        "{}\n{}\n{}\n{}\n",
        notif("notifications/initialized", None),
        req(json!("a"), "ping", None),
        notif("ping", None),
        req(json!("b"), "ping", None)
    );
    let out = run_serve(&mut srv, &input);
    let lines: Vec<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(parse(lines[0])["id"], json!("a"));
    assert_eq!(parse(lines[1])["id"], json!("b"));
}

#[test]
fn serve_returns_ok_after_eof() {
    let mut srv = server();
    let mut out: Vec<u8> = Vec::new();
    let result = srv.serve(Cursor::new(b"".as_slice()), &mut out);
    assert!(result.is_ok());
}
