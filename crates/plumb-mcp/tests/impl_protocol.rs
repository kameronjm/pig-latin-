//! Implementation tests for plumb-mcp: protocol rules from docs/ARCHITECTURE.md.

use plumb_mcp::{
    Content, Server, ToolDef, ToolHandler, ToolResult, LATEST_PROTOCOL_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS,
};
use serde_json::{json, Value};

/// Two tools: `echo` returns its arguments as text, `fail` returns an error result.
/// Counts calls so tests can check whether a handler ran.
struct TestHandler {
    calls: Vec<(String, Value)>,
    instructions: Option<String>,
}

impl TestHandler {
    fn new() -> TestHandler {
        TestHandler {
            calls: Vec::new(),
            instructions: None,
        }
    }
}

impl ToolHandler for TestHandler {
    fn server_name(&self) -> String {
        "test-server".to_string()
    }
    fn server_version(&self) -> String {
        "9.8.7".to_string()
    }
    fn instructions(&self) -> Option<String> {
        self.instructions.clone()
    }
    fn tools(&self) -> Vec<ToolDef> {
        vec![
            ToolDef {
                name: "echo".to_string(),
                description: "Echoes arguments".to_string(),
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
            "fail" => ToolResult::error("boom"),
            _ => ToolResult::error("unexpected"),
        }
    }
}

fn server() -> Server<TestHandler> {
    Server::new(TestHandler::new())
}

/// Sends one line and parses the single response as JSON.
fn respond(srv: &mut Server<TestHandler>, line: &str) -> Value {
    let out = srv
        .handle_message(line)
        .unwrap_or_else(|| panic!("expected a response for {line}"));
    assert!(!out.contains('\n'), "response must be single line: {out}");
    serde_json::from_str(&out).expect("response is JSON")
}

fn assert_error(v: &Value, id: Value, code: i64) {
    assert_eq!(v["jsonrpc"], json!("2.0"));
    assert_eq!(v["id"], id, "id mismatch in {v}");
    assert!(v.get("result").is_none(), "error must not have result: {v}");
    assert_eq!(v["error"]["code"], json!(code), "code mismatch in {v}");
    assert!(v["error"]["message"].is_string());
}

// ---------- initialize ----------

#[test]
fn initialize_reports_latest_when_no_version_given() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
    assert_eq!(
        v["result"]["protocolVersion"],
        json!(LATEST_PROTOCOL_VERSION)
    );
    assert_eq!(
        v["result"]["capabilities"],
        json!({"tools": {"listChanged": false}})
    );
    assert_eq!(
        v["result"]["serverInfo"],
        json!({"name": "test-server", "version": "9.8.7"})
    );
    assert!(v["result"].get("instructions").is_none());
}

#[test]
fn initialize_without_params_uses_latest() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#,
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
}

#[test]
fn initialize_echoes_each_supported_version() {
    let mut srv = server();
    for ver in SUPPORTED_PROTOCOL_VERSIONS {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"initialize","params":{{"protocolVersion":"{ver}"}}}}"#
        );
        let v = respond(&mut srv, &line);
        assert_eq!(v["result"]["protocolVersion"], json!(ver));
    }
}

#[test]
fn initialize_unsupported_version_gets_latest() {
    let mut srv = server();
    for ver in ["1999-01-01", "2025-11-26", "", "2024-11-05 "] {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"initialize","params":{{"protocolVersion":"{ver}"}}}}"#
        );
        let v = respond(&mut srv, &line);
        assert_eq!(
            v["result"]["protocolVersion"],
            json!("2025-11-25"),
            "for {ver:?}"
        );
    }
}

#[test]
fn initialize_non_string_version_gets_latest() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":5,"method":"initialize","params":{"protocolVersion":2024}}"#,
    );
    assert_eq!(v["result"]["protocolVersion"], json!("2025-11-25"));
}

#[test]
fn initialize_includes_instructions_when_some() {
    let mut srv = server();
    srv.handler_mut().instructions = Some("Use echo.".to_string());
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":6,"method":"initialize","params":{}}"#,
    );
    assert_eq!(v["result"]["instructions"], json!("Use echo."));
}

#[test]
fn initialize_includes_empty_instructions_when_some_empty() {
    let mut srv = server();
    srv.handler_mut().instructions = Some(String::new());
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":6,"method":"initialize"}"#,
    );
    assert_eq!(v["result"]["instructions"], json!(""));
}

// ---------- ping ----------

#[test]
fn ping_returns_empty_object() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":"p","method":"ping"}"#);
    assert_eq!(v, json!({"jsonrpc": "2.0", "id": "p", "result": {}}));
}

// ---------- tools/list ----------

#[test]
fn tools_list_returns_all_tools_in_contract_shape() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":10,"method":"tools/list"}"#,
    );
    let tools = v["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 2);
    assert_eq!(
        tools[0],
        json!({
            "name": "echo",
            "description": "Echoes arguments",
            "inputSchema": {"type": "object"}
        })
    );
    assert_eq!(tools[1]["name"], json!("fail"));
    // Exactly three keys per tool, camelCase inputSchema.
    assert_eq!(tools[1].as_object().map(|o| o.len()), Some(3));
    assert!(tools[1].get("input_schema").is_none());
}

#[test]
fn tools_list_ignores_params() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":11,"method":"tools/list","params":{"cursor":"x"}}"#,
    );
    assert_eq!(v["result"]["tools"].as_array().map(|a| a.len()), Some(2));
}

// ---------- tools/call ----------

#[test]
fn tools_call_success_returns_tool_result_json() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"echo","arguments":{"a":1}}}"#,
    );
    assert_eq!(
        v,
        json!({
            "jsonrpc": "2.0",
            "id": 20,
            "result": {
                "content": [{"type": "text", "text": "{\"a\":1}"}],
                "isError": false
            }
        })
    );
    assert_eq!(srv.handler().calls.len(), 1);
    assert_eq!(srv.handler().calls[0].0, "echo");
    assert_eq!(srv.handler().calls[0].1, json!({"a": 1}));
}

#[test]
fn tools_call_tool_error_is_result_not_rpc_error() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"fail"}}"#,
    );
    assert!(v.get("error").is_none());
    assert_eq!(
        v["result"],
        json!({"content": [{"type": "text", "text": "boom"}], "isError": true})
    );
}

#[test]
fn tools_call_default_arguments_is_empty_object() {
    let mut srv = server();
    respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"echo"}}"#,
    );
    assert_eq!(srv.handler().calls[0].1, json!({}));
}

#[test]
fn tools_call_unknown_tool_is_invalid_params() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"nope"}}"#,
    );
    assert_error(&v, json!(23), -32602);
    assert!(
        srv.handler().calls.is_empty(),
        "unknown tool must not reach call()"
    );
}

#[test]
fn tools_call_missing_name_is_invalid_params() {
    let mut srv = server();
    for line in [
        r#"{"jsonrpc":"2.0","id":24,"method":"tools/call"}"#,
        r#"{"jsonrpc":"2.0","id":24,"method":"tools/call","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":24,"method":"tools/call","params":[]}"#,
        r#"{"jsonrpc":"2.0","id":24,"method":"tools/call","params":null}"#,
    ] {
        let v = respond(&mut srv, line);
        assert_error(&v, json!(24), -32602);
    }
    assert!(srv.handler().calls.is_empty());
}

#[test]
fn tools_call_non_string_name_is_invalid_params() {
    let mut srv = server();
    for name in ["7", "null", "true", "[\"echo\"]", "{}"] {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":25,"method":"tools/call","params":{{"name":{name}}}}}"#
        );
        let v = respond(&mut srv, &line);
        assert_error(&v, json!(25), -32602);
    }
}

#[test]
fn tools_call_non_object_arguments_is_invalid_params() {
    let mut srv = server();
    for args in ["\"x\"", "[1]", "3", "true", "null"] {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":26,"method":"tools/call","params":{{"name":"echo","arguments":{args}}}}}"#
        );
        let v = respond(&mut srv, &line);
        assert_error(&v, json!(26), -32602);
    }
    assert!(srv.handler().calls.is_empty());
}

#[test]
fn tools_call_object_arguments_are_passed_unchanged() {
    let mut srv = server();
    respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":27,"method":"tools/call","params":{"name":"echo","arguments":{"nested":{"list":[1,2.5,"s",null]}}}}"#,
    );
    assert_eq!(
        srv.handler().calls[0].1,
        json!({"nested": {"list": [1, 2.5, "s", null]}})
    );
}

// ---------- parse and request errors ----------

#[test]
fn invalid_json_is_parse_error_with_null_id() {
    let mut srv = server();
    for line in [
        "{",
        "not json",
        "{\"jsonrpc\":\"2.0\",}",
        "",
        "   ",
        "{} extra",
    ] {
        let v = respond(&mut srv, line);
        assert_error(&v, Value::Null, -32700);
    }
}

#[test]
fn non_object_json_is_invalid_request_with_null_id() {
    let mut srv = server();
    for line in [
        "[]",
        "1",
        "\"s\"",
        "null",
        "true",
        "[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}]",
    ] {
        let v = respond(&mut srv, line);
        assert_error(&v, Value::Null, -32600);
    }
}

#[test]
fn wrong_jsonrpc_is_invalid_request_with_echoed_id() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"1.0","id":30,"method":"ping"}"#);
    assert_error(&v, json!(30), -32600);
    let v = respond(&mut srv, r#"{"jsonrpc":2,"id":"s","method":"ping"}"#);
    assert_error(&v, json!("s"), -32600);
}

#[test]
fn missing_jsonrpc_is_invalid_request_with_echoed_id() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"id":31,"method":"ping"}"#);
    assert_error(&v, json!(31), -32600);
}

#[test]
fn missing_jsonrpc_without_id_is_invalid_request_with_null_id() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"method":"ping"}"#);
    assert_error(&v, Value::Null, -32600);
}

#[test]
fn missing_or_non_string_method_is_invalid_request() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":32}"#);
    assert_error(&v, json!(32), -32600);
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":33,"method":5}"#);
    assert_error(&v, json!(33), -32600);
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":"x","method":null}"#);
    assert_error(&v, json!("x"), -32600);
}

#[test]
fn invalid_method_without_id_is_still_answered_with_null_id() {
    // The notification rule applies to valid messages only.
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","method":7}"#);
    assert_error(&v, Value::Null, -32600);
    let v = respond(&mut srv, r#"{"jsonrpc":"3.0","method":"ping"}"#);
    assert_error(&v, Value::Null, -32600);
}

#[test]
fn invalid_id_type_is_invalid_request_with_null_id() {
    let mut srv = server();
    for id in ["null", "true", "[1]", "{\"a\":1}"] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
        let v = respond(&mut srv, &line);
        assert_error(&v, Value::Null, -32600);
    }
}

#[test]
fn unknown_method_is_method_not_found_with_id() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":40,"method":"resources/list"}"#,
    );
    assert_error(&v, json!(40), -32601);
    assert!(v["error"]["message"]
        .as_str()
        .unwrap_or("")
        .contains("resources/list"));
}

// ---------- ids ----------

#[test]
fn string_id_is_echoed_as_string() {
    let mut srv = server();
    let v = respond(
        &mut srv,
        r#"{"jsonrpc":"2.0","id":"abc-1","method":"ping"}"#,
    );
    assert_eq!(v["id"], json!("abc-1"));
    assert!(v["id"].is_string());
}

#[test]
fn numeric_id_stays_number() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#);
    assert!(v["id"].is_number());
    assert_eq!(v["id"], json!(7));
}

#[test]
fn zero_negative_float_and_large_numeric_ids_are_echoed_exactly() {
    let mut srv = server();
    let out = srv
        .handle_message(r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#)
        .expect("response");
    assert!(out.starts_with(r#"{"jsonrpc":"2.0","id":0,"#), "got {out}");

    let out = srv
        .handle_message(r#"{"jsonrpc":"2.0","id":-12,"method":"ping"}"#)
        .expect("response");
    assert!(
        out.starts_with(r#"{"jsonrpc":"2.0","id":-12,"#),
        "got {out}"
    );

    let out = srv
        .handle_message(r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#)
        .expect("response");
    assert!(
        out.starts_with(r#"{"jsonrpc":"2.0","id":1.5,"#),
        "got {out}"
    );

    let out = srv
        .handle_message(r#"{"jsonrpc":"2.0","id":9007199254740993,"method":"ping"}"#)
        .expect("response");
    assert!(
        out.starts_with(r#"{"jsonrpc":"2.0","id":9007199254740993,"#),
        "got {out}"
    );
}

#[test]
fn empty_string_id_is_a_request_and_is_echoed() {
    let mut srv = server();
    let v = respond(&mut srv, r#"{"jsonrpc":"2.0","id":"","method":"ping"}"#);
    assert_eq!(v["id"], json!(""));
    assert_eq!(v["result"], json!({}));
}

#[test]
fn response_has_exactly_one_result_or_error_member() {
    let mut srv = server();
    let ok = respond(&mut srv, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
    assert!(ok.get("result").is_some() && ok.get("error").is_none());
    let bad = respond(&mut srv, r#"{"jsonrpc":"2.0","id":1,"method":"zzz"}"#);
    assert!(bad.get("error").is_some() && bad.get("result").is_none());
}

// ---------- notifications ----------

#[test]
fn notifications_give_no_output() {
    let mut srv = server();
    for line in [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"ping"}"#,
        r#"{"jsonrpc":"2.0","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","method":"some/unknown/thing"}"#,
        r#"{"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"nope"}}"#,
    ] {
        assert_eq!(srv.handle_message(line), None, "for {line}");
    }
}

#[test]
fn notification_tools_call_does_not_run_the_tool() {
    let mut srv = server();
    let out = srv.handle_message(
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"echo","arguments":{"x":1}}}"#,
    );
    assert_eq!(out, None);
    assert!(srv.handler().calls.is_empty());
}

#[test]
fn notification_with_null_params_still_no_output() {
    let mut srv = server();
    assert_eq!(
        srv.handle_message(r#"{"jsonrpc":"2.0","method":"tools/call","params":null}"#),
        None
    );
}

// ---------- serve ----------

#[test]
fn serve_handles_several_lines_with_blanks_and_notifications() {
    let mut srv = server();
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        "\n",
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        "   \n",
        r#"{"jsonrpc":"2.0","id":"two","method":"ping"}"#,
        "\r\n",
        "{broken\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fail"}}"#,
    );
    let mut out: Vec<u8> = Vec::new();
    srv.serve(input.as_bytes(), &mut out).expect("serve ok");
    let text = String::from_utf8(out).expect("utf8");
    assert!(text.ends_with('\n'));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "got: {text}");

    let v0: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(v0["id"], json!(1));
    assert_eq!(v0["result"]["protocolVersion"], json!("2024-11-05"));
    let v1: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(v1, json!({"jsonrpc": "2.0", "id": "two", "result": {}}));
    let v2: Value = serde_json::from_str(lines[2]).unwrap();
    assert_error(&v2, Value::Null, -32700);
    let v3: Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(v3["id"], json!(3));
    assert_eq!(v3["result"]["isError"], json!(true));
    assert_eq!(v3["result"]["content"][0]["text"], json!("boom"));
}

#[test]
fn serve_empty_input_writes_nothing() {
    let mut srv = server();
    let mut out: Vec<u8> = Vec::new();
    srv.serve("".as_bytes(), &mut out).expect("serve ok");
    assert!(out.is_empty());
}

#[test]
fn serve_last_line_without_newline_is_answered() {
    let mut srv = server();
    let mut out: Vec<u8> = Vec::new();
    srv.serve(
        r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#.as_bytes(),
        &mut out,
    )
    .expect("serve ok");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "{\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{}}\n"
    );
}

#[test]
fn serve_invalid_utf8_line_is_parse_error_and_serving_continues() {
    let mut srv = server();
    let mut input: Vec<u8> = Vec::new();
    input.extend_from_slice(&[b'{', 0xff, 0xfe, b'}', b'\n']);
    input.extend_from_slice(br#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#);
    input.push(b'\n');
    let mut out: Vec<u8> = Vec::new();
    srv.serve(input.as_slice(), &mut out).expect("serve ok");
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_error(
        &serde_json::from_str(lines[0]).unwrap(),
        Value::Null,
        -32700,
    );
    assert_eq!(
        serde_json::from_str::<Value>(lines[1]).unwrap()["id"],
        json!(5)
    );
}

struct FailingWriter;

impl std::io::Write for FailingWriter {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "closed",
        ))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn serve_propagates_write_errors() {
    let mut srv = server();
    let res = srv.serve(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#.as_bytes(),
        FailingWriter,
    );
    assert!(res.is_err());
}

// ---------- ToolResult and content shapes ----------

#[test]
fn tool_result_constructors_and_json() {
    let t = ToolResult::text("hi");
    assert_eq!(t.content, vec![Content::Text("hi".to_string())]);
    assert!(!t.is_error);
    assert_eq!(
        t.to_json(),
        json!({"content": [{"type": "text", "text": "hi"}], "isError": false})
    );

    let e = ToolResult::error(String::from("bad"));
    assert_eq!(e.content, vec![Content::Text("bad".to_string())]);
    assert!(e.is_error);
    assert_eq!(
        e.to_json(),
        json!({"content": [{"type": "text", "text": "bad"}], "isError": true})
    );
}

#[test]
fn image_content_json_shape() {
    let r = ToolResult {
        content: vec![
            Content::Text("caption".to_string()),
            Content::Image {
                data_base64: "AAAA".to_string(),
                mime_type: "image/png".to_string(),
            },
        ],
        is_error: false,
    };
    assert_eq!(
        r.to_json(),
        json!({
            "content": [
                {"type": "text", "text": "caption"},
                {"type": "image", "data": "AAAA", "mimeType": "image/png"}
            ],
            "isError": false
        })
    );
}

#[test]
fn empty_content_json_is_empty_array() {
    let r = ToolResult {
        content: Vec::new(),
        is_error: true,
    };
    assert_eq!(r.to_json(), json!({"content": [], "isError": true}));
}

#[test]
fn tool_result_text_accepts_unicode_and_preserves_it() {
    let r = ToolResult::text("héllo \"quoted\" \n tab\t");
    let out = r.to_json();
    assert_eq!(
        out["content"][0]["text"],
        json!("héllo \"quoted\" \n tab\t")
    );
}

// ---------- accessors ----------

#[test]
fn handler_accessors_expose_the_same_handler() {
    let mut srv = server();
    assert_eq!(srv.handler().calls.len(), 0);
    srv.handler_mut().instructions = Some("x".to_string());
    assert_eq!(srv.handler().instructions.as_deref(), Some("x"));
}

#[test]
fn tool_def_serde_uses_input_schema_key() {
    let def = ToolDef {
        name: "n".to_string(),
        description: "d".to_string(),
        input_schema: json!({"type": "object"}),
    };
    assert_eq!(
        serde_json::to_value(&def).unwrap(),
        json!({"name": "n", "description": "d", "inputSchema": {"type": "object"}})
    );
    let back: ToolDef =
        serde_json::from_value(json!({"name": "n", "description": "d", "inputSchema": {}}))
            .unwrap();
    assert_eq!(back.input_schema, json!({}));
}

#[test]
fn handle_message_is_deterministic_for_same_input() {
    let mut a = server();
    let mut b = server();
    let line = r#"{"jsonrpc":"2.0","id":"same","method":"tools/call","params":{"name":"echo","arguments":{"k":[1,2]}}}"#;
    assert_eq!(a.handle_message(line), b.handle_message(line));
}
