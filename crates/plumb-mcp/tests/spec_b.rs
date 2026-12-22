//! Independent acceptance suite B for plumb-mcp (black-box, public API only).
//!
//! Every expectation follows from docs/ARCHITECTURE.md, section "plumb-mcp".

use plumb_mcp::{
    Content, Server, ToolDef, ToolHandler, ToolResult, LATEST_PROTOCOL_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS,
};
use serde_json::{json, Value};
use std::io::{self, Cursor, Write};

// ---------------------------------------------------------------------------
// Test handlers
// ---------------------------------------------------------------------------

/// Two tools: `echo` returns its arguments as compact JSON text; `fail` returns
/// `ToolResult::error`. Records every call so tests can inspect what reached it.
#[derive(Default)]
struct TestHandler {
    calls: Vec<(String, Value)>,
    instructions: Option<String>,
}

impl ToolHandler for TestHandler {
    fn server_name(&self) -> String {
        "acceptance-b".to_string()
    }

    fn server_version(&self) -> String {
        "1.2.3".to_string()
    }

    fn instructions(&self) -> Option<String> {
        self.instructions.clone()
    }

    fn tools(&self) -> Vec<ToolDef> {
        vec![echo_def(), fail_def()]
    }

    fn call(&mut self, name: &str, arguments: Value) -> ToolResult {
        self.calls.push((name.to_string(), arguments.clone()));
        match name {
            "echo" => ToolResult::text(arguments.to_string()),
            _ => ToolResult::error("it failed"),
        }
    }
}

/// Uses the trait's default `instructions()` (None) and offers no tools.
struct Bare;

impl ToolHandler for Bare {
    fn server_name(&self) -> String {
        "bare".to_string()
    }

    fn server_version(&self) -> String {
        "0.0.1".to_string()
    }

    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }

    fn call(&mut self, _name: &str, _arguments: Value) -> ToolResult {
        ToolResult::text("unused")
    }
}

fn echo_def() -> ToolDef {
    ToolDef {
        name: "echo".to_string(),
        description: "Returns its arguments as JSON text".to_string(),
        input_schema: json!({"type": "object", "properties": {"msg": {"type": "string"}}}),
    }
}

fn fail_def() -> ToolDef {
    ToolDef {
        name: "fail".to_string(),
        description: "Always returns a tool error".to_string(),
        input_schema: json!({"type": "object"}),
    }
}

fn server() -> Server<TestHandler> {
    Server::new(TestHandler::default())
}

/// Sends a message (as compact JSON) and parses the single response.
fn ask(s: &mut Server<TestHandler>, msg: Value) -> Value {
    let out = s
        .handle_message(&msg.to_string())
        .expect("request must get a response");
    serde_json::from_str(&out).expect("response must be valid JSON")
}

/// Sends a raw line and parses the single response.
fn ask_line(s: &mut Server<TestHandler>, line: &str) -> Value {
    let out = s.handle_message(line).expect("message must get a response");
    serde_json::from_str(&out).expect("response must be valid JSON")
}

fn assert_no_output(s: &mut Server<TestHandler>, msg: Value) {
    assert_eq!(
        s.handle_message(&msg.to_string()),
        None,
        "notification must give no output"
    );
}

/// Checks the error response shape: jsonrpc 2.0, id echoed, error object, no result.
fn assert_error(resp: &Value, code: i64, id: Value) {
    assert_eq!(resp["jsonrpc"], "2.0", "{resp}");
    assert!(
        resp.get("id").is_some(),
        "id member must be present: {resp}"
    );
    assert_eq!(resp["id"], id, "{resp}");
    assert!(
        resp.get("result").is_none(),
        "error response must not carry result: {resp}"
    );
    assert_eq!(resp["error"]["code"], code, "{resp}");
    assert!(
        resp["error"]["message"].is_string(),
        "error.message must be a string: {resp}"
    );
}

fn init_msg(id: Value, version: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": version,
            "capabilities": {},
            "clientInfo": {"name": "client", "version": "0"}
        }
    })
}

fn call_msg(id: Value, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params})
}

/// Parses the JSON text carried by the first content item of a tool result.
fn text_of(resp: &Value) -> Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("first content item must be text");
    serde_json::from_str(text).expect("tool text must be JSON")
}

/// Runs `serve` over the given input and returns each output line parsed.
fn run_serve(input: &str) -> Vec<Value> {
    let mut s = server();
    let mut out: Vec<u8> = Vec::new();
    s.serve(Cursor::new(input), &mut out)
        .expect("serve must succeed");
    String::from_utf8(out)
        .expect("output must be UTF-8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("each output line is JSON"))
        .collect()
}

/// Writer that counts flush calls.
#[derive(Default)]
struct Flushes {
    buf: Vec<u8>,
    flushes: usize,
}

impl Write for Flushes {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// initialize, version negotiation, instructions
// ---------------------------------------------------------------------------

#[test]
fn initialize_result_contains_protocol_version_capabilities_and_server_info() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "2025-11-25"));
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        resp["result"]["capabilities"],
        json!({"tools": {"listChanged": false}})
    );
    assert_eq!(
        resp["result"]["serverInfo"],
        json!({"name": "acceptance-b", "version": "1.2.3"})
    );
}

#[test]
fn initialize_success_response_has_jsonrpc_id_and_result_but_no_error() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(5), "2025-11-25"));
    assert_eq!(resp["jsonrpc"], "2.0");
    assert_eq!(resp["id"], json!(5));
    assert!(resp.get("result").is_some());
    assert!(resp.get("error").is_none());
}

#[test]
fn initialize_result_without_instructions_has_exactly_three_keys() {
    // instructions() is None for TestHandler::default(), so no "instructions" key.
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "2025-11-25"));
    let mut keys: Vec<&String> = resp["result"]
        .as_object()
        .expect("result object")
        .keys()
        .collect();
    keys.sort();
    assert_eq!(keys, vec!["capabilities", "protocolVersion", "serverInfo"]);
}

#[test]
fn initialize_omits_instructions_when_handler_uses_default_none() {
    let mut s = Server::new(Bare);
    let resp: Value = serde_json::from_str(
        &s.handle_message(&init_msg(json!(1), "2025-11-25").to_string())
            .expect("response"),
    )
    .expect("json");
    assert!(resp["result"].get("instructions").is_none(), "{resp}");
}

#[test]
fn initialize_includes_instructions_when_handler_provides_some() {
    let mut s = Server::new(TestHandler {
        calls: Vec::new(),
        instructions: Some("Edit with care".to_string()),
    });
    let resp: Value = serde_json::from_str(
        &s.handle_message(&init_msg(json!(1), "2025-11-25").to_string())
            .expect("response"),
    )
    .expect("json");
    assert_eq!(resp["result"]["instructions"], "Edit with care");
}

#[test]
fn initialize_echoes_each_supported_version() {
    for v in SUPPORTED_PROTOCOL_VERSIONS {
        let mut s = server();
        let resp = ask(&mut s, init_msg(json!(1), v));
        assert_eq!(
            resp["result"]["protocolVersion"], *v,
            "version {v} must be echoed"
        );
    }
}

#[test]
fn initialize_echoes_2024_11_05() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "2024-11-05"));
    assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
}

#[test]
fn initialize_echoes_2025_06_18() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "2025-06-18"));
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
}

#[test]
fn initialize_unsupported_old_version_gets_latest() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "1999-01-01"));
    assert_eq!(resp["result"]["protocolVersion"], LATEST_PROTOCOL_VERSION);
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn initialize_unsupported_future_version_gets_latest() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!(1), "2099-12-31"));
    assert_eq!(resp["result"]["protocolVersion"], LATEST_PROTOCOL_VERSION);
}

#[test]
fn initialize_string_id_is_echoed() {
    let mut s = server();
    let resp = ask(&mut s, init_msg(json!("init-α-1"), "2025-11-25"));
    assert_eq!(resp["id"], "init-α-1");
}

#[test]
fn supported_versions_constant_lists_the_four_documented_versions() {
    assert_eq!(
        SUPPORTED_PROTOCOL_VERSIONS.to_vec(),
        vec!["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
    );
}

#[test]
fn latest_protocol_version_constant_is_2025_11_25() {
    assert_eq!(LATEST_PROTOCOL_VERSION, "2025-11-25");
}

// ---------------------------------------------------------------------------
// ping
// ---------------------------------------------------------------------------

#[test]
fn ping_returns_empty_object_result() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
    assert_eq!(resp["result"], json!({}));
    assert_eq!(resp["id"], json!(1));
}

#[test]
fn ping_with_string_id_echoes_the_string() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": "p-9", "method": "ping"}),
    );
    assert_eq!(resp["id"], "p-9");
    assert_eq!(resp["result"], json!({}));
}

// ---------------------------------------------------------------------------
// tools/list
// ---------------------------------------------------------------------------

#[test]
fn tools_list_returns_handler_tools_in_order_as_json() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    assert_eq!(
        resp["result"]["tools"],
        json!([
            {
                "name": "echo",
                "description": "Returns its arguments as JSON text",
                "inputSchema": {"type": "object", "properties": {"msg": {"type": "string"}}}
            },
            {
                "name": "fail",
                "description": "Always returns a tool error",
                "inputSchema": {"type": "object"}
            }
        ])
    );
}

#[test]
fn tools_list_entries_have_exactly_name_description_and_input_schema() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    for tool in resp["result"]["tools"].as_array().expect("tools array") {
        let mut keys: Vec<&String> = tool.as_object().expect("tool object").keys().collect();
        keys.sort();
        assert_eq!(keys, vec!["description", "inputSchema", "name"]);
    }
}

#[test]
fn tools_list_result_has_only_tools_key_and_no_pagination() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    assert_eq!(resp["result"].as_object().expect("object").len(), 1);
    assert!(resp["result"].get("nextCursor").is_none());
}

#[test]
fn tools_list_with_no_tools_returns_empty_array() {
    let mut s = Server::new(Bare);
    let resp: Value = serde_json::from_str(
        &s.handle_message(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}).to_string())
            .expect("response"),
    )
    .expect("json");
    assert_eq!(resp["result"], json!({"tools": []}));
}

#[test]
fn tooldef_serializes_input_schema_under_camel_case_key() {
    let v = serde_json::to_value(echo_def()).expect("serialize");
    assert_eq!(
        v["inputSchema"],
        json!({"type": "object", "properties": {"msg": {"type": "string"}}})
    );
    assert!(v.get("input_schema").is_none());
    assert_eq!(v["name"], "echo");
    assert_eq!(v["description"], "Returns its arguments as JSON text");
}

#[test]
fn tooldef_deserializes_from_input_schema_key() {
    let def: ToolDef = serde_json::from_value(json!({
        "name": "x",
        "description": "d",
        "inputSchema": {"type": "object"}
    }))
    .expect("deserialize");
    assert_eq!(def.name, "x");
    assert_eq!(def.description, "d");
    assert_eq!(def.input_schema, json!({"type": "object"}));
}

// ---------------------------------------------------------------------------
// ToolResult constructors and to_json
// ---------------------------------------------------------------------------

#[test]
fn tool_result_text_has_one_text_item_and_is_not_error() {
    let r = ToolResult::text("hi");
    assert_eq!(r.content, vec![Content::Text("hi".to_string())]);
    assert!(!r.is_error);
}

#[test]
fn tool_result_error_has_one_text_item_and_is_error() {
    let r = ToolResult::error("bad");
    assert_eq!(r.content, vec![Content::Text("bad".to_string())]);
    assert!(r.is_error);
}

#[test]
fn tool_result_text_accepts_owned_string() {
    assert_eq!(ToolResult::text(String::from("x")), ToolResult::text("x"));
}

#[test]
fn tool_result_error_accepts_owned_string() {
    assert_eq!(ToolResult::error(String::from("x")), ToolResult::error("x"));
}

#[test]
fn tool_result_to_json_text_shape() {
    assert_eq!(
        ToolResult::text("hello").to_json(),
        json!({"content": [{"type": "text", "text": "hello"}], "isError": false})
    );
}

#[test]
fn tool_result_to_json_error_shape() {
    assert_eq!(
        ToolResult::error("oops").to_json(),
        json!({"content": [{"type": "text", "text": "oops"}], "isError": true})
    );
}

#[test]
fn tool_result_to_json_image_shape_uses_mime_type_camel_case() {
    let r = ToolResult {
        content: vec![Content::Image {
            data_base64: "AAEC".to_string(),
            mime_type: "image/png".to_string(),
        }],
        is_error: false,
    };
    assert_eq!(
        r.to_json(),
        json!({"content": [{"type": "image", "data": "AAEC", "mimeType": "image/png"}], "isError": false})
    );
}

#[test]
fn tool_result_to_json_keeps_mixed_content_order() {
    let r = ToolResult {
        content: vec![
            Content::Text("a".to_string()),
            Content::Image {
                data_base64: "QQ==".to_string(),
                mime_type: "image/png".to_string(),
            },
            Content::Text("b".to_string()),
        ],
        is_error: true,
    };
    assert_eq!(
        r.to_json(),
        json!({
            "content": [
                {"type": "text", "text": "a"},
                {"type": "image", "data": "QQ==", "mimeType": "image/png"},
                {"type": "text", "text": "b"}
            ],
            "isError": true
        })
    );
}

#[test]
fn tool_result_to_json_has_only_content_and_is_error_keys() {
    let v = ToolResult::text("x").to_json();
    let mut keys: Vec<&String> = v.as_object().expect("object").keys().collect();
    keys.sort();
    assert_eq!(keys, vec!["content", "isError"]);
}

#[test]
fn tool_result_to_json_preserves_unicode_text() {
    let s = "naïve ✓ 🙂";
    assert_eq!(
        ToolResult::text(s).to_json()["content"][0]["text"],
        json!(s)
    );
}

#[test]
fn tool_result_to_json_allows_empty_text() {
    assert_eq!(
        ToolResult::text("").to_json(),
        json!({"content": [{"type": "text", "text": ""}], "isError": false})
    );
}

// ---------------------------------------------------------------------------
// tools/call
// ---------------------------------------------------------------------------

#[test]
fn tools_call_success_returns_handler_result_as_json() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(
            json!(10),
            json!({"name": "echo", "arguments": {"msg": "hi"}}),
        ),
    );
    assert_eq!(resp["result"]["isError"], false);
    assert_eq!(text_of(&resp), json!({"msg": "hi"}));
}

#[test]
fn tools_call_result_has_content_and_is_error_only() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(json!(10), json!({"name": "echo", "arguments": {}})),
    );
    let mut keys: Vec<&String> = resp["result"].as_object().expect("object").keys().collect();
    keys.sort();
    assert_eq!(keys, vec!["content", "isError"]);
}

#[test]
fn tools_call_passes_name_and_arguments_unchanged_to_handler() {
    let mut s = server();
    ask(
        &mut s,
        call_msg(
            json!(1),
            json!({"name": "echo", "arguments": {"msg": "x", "n": 2}}),
        ),
    );
    assert_eq!(
        s.handler().calls,
        vec![("echo".to_string(), json!({"msg": "x", "n": 2}))]
    );
}

#[test]
fn tools_call_tool_error_is_a_result_with_is_error_true_not_jsonrpc_error() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(11), json!({"name": "fail"})));
    assert!(
        resp.get("error").is_none(),
        "tool error must not be a JSON-RPC error: {resp}"
    );
    assert_eq!(
        resp["result"],
        json!({"content": [{"type": "text", "text": "it failed"}], "isError": true})
    );
}

#[test]
fn tools_call_default_arguments_are_empty_object_when_absent() {
    let mut s = server();
    ask(&mut s, call_msg(json!(1), json!({"name": "echo"})));
    assert_eq!(s.handler().calls[0].1, json!({}));
}

#[test]
fn tools_call_explicit_empty_object_arguments_pass_through() {
    let mut s = server();
    ask(
        &mut s,
        call_msg(json!(1), json!({"name": "echo", "arguments": {}})),
    );
    assert_eq!(s.handler().calls[0].1, json!({}));
}

#[test]
fn tools_call_unicode_arguments_round_trip() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(
            json!(1),
            json!({"name": "echo", "arguments": {"msg": "héllo ✓"}}),
        ),
    );
    assert_eq!(text_of(&resp), json!({"msg": "héllo ✓"}));
}

#[test]
fn tools_call_unknown_tool_gives_32602_and_handler_not_called() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(12), json!({"name": "nope"})));
    assert_error(&resp, -32602, json!(12));
    assert!(s.handler().calls.is_empty());
}

#[test]
fn tools_call_tool_name_must_match_exactly_not_as_prefix() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(13), json!({"name": "ech"})));
    assert_error(&resp, -32602, json!(13));
}

#[test]
fn tools_call_tool_name_is_case_sensitive() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(14), json!({"name": "ECHO"})));
    assert_error(&resp, -32602, json!(14));
}

#[test]
fn tools_call_missing_name_gives_32602() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(15), json!({"arguments": {}})));
    assert_error(&resp, -32602, json!(15));
    assert!(s.handler().calls.is_empty());
}

#[test]
fn tools_call_missing_params_gives_32602() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 16, "method": "tools/call"}),
    );
    assert_error(&resp, -32602, json!(16));
}

#[test]
fn tools_call_params_as_array_gives_32602() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(17), json!(["echo"])));
    assert_error(&resp, -32602, json!(17));
}

#[test]
fn tools_call_non_string_name_gives_32602() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!(18), json!({"name": 5})));
    assert_error(&resp, -32602, json!(18));
}

#[test]
fn tools_call_arguments_array_gives_32602_without_calling_handler() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(json!(19), json!({"name": "echo", "arguments": [1, 2]})),
    );
    assert_error(&resp, -32602, json!(19));
    assert!(s.handler().calls.is_empty());
}

#[test]
fn tools_call_arguments_string_gives_32602() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(json!(20), json!({"name": "echo", "arguments": "text"})),
    );
    assert_error(&resp, -32602, json!(20));
}

#[test]
fn tools_call_arguments_number_gives_32602() {
    let mut s = server();
    let resp = ask(
        &mut s,
        call_msg(json!(21), json!({"name": "echo", "arguments": 3})),
    );
    assert_error(&resp, -32602, json!(21));
}

#[test]
fn tools_call_error_with_string_id_echoes_the_id() {
    let mut s = server();
    let resp = ask(&mut s, call_msg(json!("tc-err"), json!({"name": "nope"})));
    assert_error(&resp, -32602, json!("tc-err"));
}

// ---------------------------------------------------------------------------
// Parse errors (-32700) and invalid requests (-32600)
// ---------------------------------------------------------------------------

#[test]
fn invalid_json_gets_32700_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, "not json at all");
    assert_error(&resp, -32700, Value::Null);
}

#[test]
fn truncated_json_gets_32700_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, r#"{"jsonrpc":"2.0","#);
    assert_error(&resp, -32700, Value::Null);
}

#[test]
fn invalid_json_is_answered_even_without_an_id() {
    // Order of checks: -32700 is answered, never treated as a silent notification.
    let mut s = server();
    assert!(s.handle_message("{oops").is_some());
}

#[test]
fn number_message_gets_32600_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, "42");
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn array_message_gets_32600_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, "[1, 2]");
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn json_null_message_gets_32600_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, "null");
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn string_message_gets_32600_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, r#""ping""#);
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn empty_object_gets_32600_with_null_id() {
    let mut s = server();
    let resp = ask_line(&mut s, "{}");
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn missing_jsonrpc_member_gets_32600_with_request_id_echoed() {
    let mut s = server();
    let resp = ask(&mut s, json!({"id": 3, "method": "ping"}));
    assert_error(&resp, -32600, json!(3));
}

#[test]
fn wrong_jsonrpc_version_gets_32600_with_request_id_echoed() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "1.0", "id": 4, "method": "ping"}));
    assert_error(&resp, -32600, json!(4));
}

#[test]
fn jsonrpc_version_must_be_exact_string_2_0() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0.0", "id": 4, "method": "ping"}),
    );
    assert_error(&resp, -32600, json!(4));
}

#[test]
fn non_string_method_gets_32600_with_string_id_echoed() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0", "id": "m1", "method": 5}));
    assert_error(&resp, -32600, json!("m1"));
}

#[test]
fn missing_method_gets_32600_with_request_id_echoed() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0", "id": 9}));
    assert_error(&resp, -32600, json!(9));
}

#[test]
fn invalid_request_without_id_is_answered_with_null_id_not_silenced() {
    // Order of checks: -32600 comes before the notification rule.
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0", "method": 7}));
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn wrong_version_without_id_is_answered_not_treated_as_notification() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0.0", "method": "ping"}));
    assert_error(&resp, -32600, Value::Null);
}

#[test]
fn invalid_request_is_checked_before_method_dispatch() {
    // Wrong jsonrpc and an unknown method: the envelope error wins (-32600, not -32601).
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "1.0", "id": 1, "method": "nope"}));
    assert_error(&resp, -32600, json!(1));
}

// ---------------------------------------------------------------------------
// Unknown methods (-32601)
// ---------------------------------------------------------------------------

#[test]
fn unknown_method_request_gets_32601_with_id() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 12, "method": "tools/destroy"}),
    );
    assert_error(&resp, -32601, json!(12));
}

#[test]
fn method_names_are_case_sensitive() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 13, "method": "Ping"}),
    );
    assert_error(&resp, -32601, json!(13));
}

#[test]
fn unknown_method_with_string_id_echoes_the_string() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": "u-1", "method": "resources/list"}),
    );
    assert_error(&resp, -32601, json!("u-1"));
}

// ---------------------------------------------------------------------------
// Notifications (no id): never a response
// ---------------------------------------------------------------------------

#[test]
fn notifications_initialized_gets_no_output() {
    let mut s = server();
    assert_no_output(
        &mut s,
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
}

#[test]
fn notification_with_unknown_method_gets_no_output() {
    let mut s = server();
    assert_no_output(
        &mut s,
        json!({"jsonrpc": "2.0", "method": "something/unknown"}),
    );
}

#[test]
fn notification_ping_gets_no_output() {
    let mut s = server();
    assert_no_output(&mut s, json!({"jsonrpc": "2.0", "method": "ping"}));
}

#[test]
fn notification_initialize_gets_no_output() {
    let mut s = server();
    let mut msg = init_msg(json!(1), "2025-11-25");
    msg.as_object_mut().expect("object").remove("id");
    assert_no_output(&mut s, msg);
}

#[test]
fn notification_tools_call_gets_no_output() {
    let mut s = server();
    let mut msg = call_msg(json!(1), json!({"name": "echo", "arguments": {}}));
    msg.as_object_mut().expect("object").remove("id");
    assert_no_output(&mut s, msg);
}

#[test]
fn notification_with_params_gets_no_output() {
    let mut s = server();
    assert_no_output(
        &mut s,
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}),
    );
}

// ---------------------------------------------------------------------------
// Id echo
// ---------------------------------------------------------------------------

#[test]
fn numeric_id_is_echoed_as_number_on_success() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 42, "method": "ping"}),
    );
    assert_eq!(resp["id"].as_i64(), Some(42));
    assert!(resp["id"].is_number());
}

#[test]
fn string_id_is_echoed_as_string_on_success() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": "abc-7", "method": "ping"}),
    );
    assert_eq!(resp["id"], "abc-7");
    assert!(resp["id"].is_string());
}

#[test]
fn numeric_id_is_echoed_on_error() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 99, "method": "nope"}),
    );
    assert_error(&resp, -32601, json!(99));
}

#[test]
fn zero_is_a_valid_numeric_id_and_gets_a_response() {
    let mut s = server();
    let resp = ask(&mut s, json!({"jsonrpc": "2.0", "id": 0, "method": "ping"}));
    assert_eq!(resp["id"], json!(0));
    assert_eq!(resp["result"], json!({}));
}

#[test]
fn negative_numeric_id_is_echoed() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": -5, "method": "ping"}),
    );
    assert_eq!(resp["id"], json!(-5));
}

#[test]
fn empty_string_id_is_a_valid_id_and_echoed() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": "", "method": "ping"}),
    );
    assert_eq!(resp["id"], "");
    assert!(resp.get("result").is_some());
}

#[test]
fn large_numeric_id_is_echoed_exactly() {
    let mut s = server();
    let resp = ask(
        &mut s,
        json!({"jsonrpc": "2.0", "id": 9007199254740993_i64, "method": "ping"}),
    );
    assert_eq!(resp["id"], json!(9007199254740993_i64));
}

// ---------------------------------------------------------------------------
// Responses are single-line compact JSON
// ---------------------------------------------------------------------------

#[test]
fn response_is_a_single_line_without_trailing_newline() {
    let mut s = server();
    let out = s
        .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .expect("response");
    assert!(!out.contains('\n'));
    assert!(!out.ends_with('\n'));
}

#[test]
fn response_is_compact_with_no_space_after_colon() {
    // serde_json::to_string output has no spaces around ':' or ','.
    let mut s = server();
    let out = s
        .handle_message(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
        .expect("response");
    assert!(!out.contains(": "), "response not compact: {out}");
}

#[test]
fn tool_text_with_newline_still_gives_single_line_response() {
    let mut s = server();
    let out = s
        .handle_message(
            &call_msg(
                json!(1),
                json!({"name": "echo", "arguments": {"msg": "line1\nline2"}}),
            )
            .to_string(),
        )
        .expect("response");
    assert!(
        !out.contains('\n'),
        "raw newline leaked into response: {out}"
    );
    let resp: Value = serde_json::from_str(&out).expect("json");
    assert_eq!(text_of(&resp), json!({"msg": "line1\nline2"}));
}

// ---------------------------------------------------------------------------
// serve
// ---------------------------------------------------------------------------

#[test]
fn serve_answers_each_request_line_in_order() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n"
    );
    let lines = run_serve(input);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["id"], json!(1));
    assert_eq!(lines[1]["id"], json!(2));
}

#[test]
fn serve_skips_blank_lines() {
    let input = concat!(
        "\n",
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        "\n",
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n",
        "\n"
    );
    let lines = run_serve(input);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["id"], json!(1));
    assert_eq!(lines[1]["id"], json!(2));
}

#[test]
fn serve_with_only_blank_lines_writes_nothing() {
    assert!(run_serve("\n\n\n").is_empty());
}

#[test]
fn serve_with_empty_input_returns_ok_and_writes_nothing() {
    assert!(run_serve("").is_empty());
}

#[test]
fn serve_notification_produces_no_output_line() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n"
    );
    assert!(run_serve(input).is_empty());
}

#[test]
fn serve_mixed_notifications_and_requests_only_answers_requests() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n"
    );
    let lines = run_serve(input);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["id"], json!(1));
    assert_eq!(lines[1]["id"], json!(2));
}

#[test]
fn serve_returns_ok_at_eof() {
    let mut s = server();
    let mut out: Vec<u8> = Vec::new();
    let r = s.serve(
        Cursor::new(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#),
        &mut out,
    );
    assert!(r.is_ok());
}

#[test]
fn serve_answers_final_line_without_trailing_newline() {
    let lines = run_serve(r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], json!(8));
}

#[test]
fn serve_invalid_json_line_gets_32700_and_serving_continues() {
    let input = concat!(
        "garbage\n",
        r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#,
        "\n"
    );
    let lines = run_serve(input);
    assert_eq!(lines.len(), 2);
    assert_error(&lines[0], -32700, Value::Null);
    assert_eq!(lines[1]["id"], json!(5));
    assert_eq!(lines[1]["result"], json!({}));
}

#[test]
fn serve_writes_newline_after_every_response() {
    let mut s = server();
    let mut out: Vec<u8> = Vec::new();
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n"
    );
    s.serve(Cursor::new(input), &mut out).expect("serve");
    assert_eq!(out.last(), Some(&b'\n'));
    assert_eq!(out.iter().filter(|&&b| b == b'\n').count(), 2);
}

#[test]
fn serve_flushes_after_each_response() {
    let mut s = server();
    let mut w = Flushes::default();
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#,
        "\n"
    );
    s.serve(Cursor::new(input), &mut w).expect("serve");
    assert!(
        w.flushes >= 3,
        "expected a flush per response, got {}",
        w.flushes
    );
}

#[test]
fn serve_runs_tools_call_end_to_end() {
    let input = format!(
        "{}\n",
        call_msg(
            json!(7),
            json!({"name": "echo", "arguments": {"msg": "wire"}})
        )
    );
    let lines = run_serve(&input);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], json!(7));
    assert_eq!(text_of(&lines[0]), json!({"msg": "wire"}));
}

#[test]
fn serve_handles_many_requests_in_sequence() {
    let mut input = String::new();
    for i in 0..200 {
        input.push_str(&format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{i},\"method\":\"ping\"}}\n"
        ));
    }
    let lines = run_serve(&input);
    assert_eq!(lines.len(), 200);
    for (i, l) in lines.iter().enumerate() {
        assert_eq!(l["id"], json!(i));
    }
}

#[test]
fn serve_error_responses_keep_jsonrpc_envelope() {
    let input = "{\"jsonrpc\":\"2.0\",\"id\":\"e\",\"method\":\"nope\"}\n";
    let lines = run_serve(input);
    assert_eq!(lines.len(), 1);
    assert_error(&lines[0], -32601, json!("e"));
}

// ---------------------------------------------------------------------------
// handler access
// ---------------------------------------------------------------------------

#[test]
fn handler_accessor_sees_calls_made_through_server() {
    let mut s = server();
    assert!(s.handler().calls.is_empty());
    ask(
        &mut s,
        call_msg(json!(1), json!({"name": "echo", "arguments": {}})),
    );
    assert_eq!(s.handler().calls.len(), 1);
}

#[test]
fn handler_mut_changes_are_visible_to_later_requests() {
    let mut s = server();
    s.handler_mut().instructions = Some("set later".to_string());
    let resp = ask(&mut s, init_msg(json!(1), "2025-11-25"));
    assert_eq!(resp["result"]["instructions"], "set later");
}

#[test]
fn server_name_and_version_come_from_handler_not_constants() {
    let mut s = Server::new(Bare);
    let resp: Value = serde_json::from_str(
        &s.handle_message(&init_msg(json!(1), "2025-11-25").to_string())
            .expect("response"),
    )
    .expect("json");
    assert_eq!(
        resp["result"]["serverInfo"],
        json!({"name": "bare", "version": "0.0.1"})
    );
}
