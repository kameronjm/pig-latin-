#![forbid(unsafe_code)]
//! plumb-mcp: MCP stdio JSON-RPC server and the tool-handler trait.

use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};

/// Latest MCP protocol version this server reports.
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
/// Protocol versions the server accepts from clients.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The UTF-8 byte order mark (EF BB BF), which `serve` skips at the start of its input.
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Fixed text sent if a response value cannot be encoded (never expected in practice).
const INTERNAL_ERROR_LINE: &str =
    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"Internal error"}}"#;

/// Tool definition as listed by `tools/list`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: serde_json::Value,
}

/// One content item of a tool result.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Text(String),
    Image {
        data_base64: String,
        mime_type: String,
    },
}

/// Result of a tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    pub content: Vec<Content>,
    pub is_error: bool,
}

impl ToolResult {
    /// One text item, not an error.
    pub fn text(s: impl Into<String>) -> ToolResult {
        ToolResult {
            content: vec![Content::Text(s.into())],
            is_error: false,
        }
    }

    /// One text item, flagged as an error.
    pub fn error(s: impl Into<String>) -> ToolResult {
        ToolResult {
            content: vec![Content::Text(s.into())],
            is_error: true,
        }
    }

    /// `{"content": [...], "isError": bool}`.
    pub fn to_json(&self) -> serde_json::Value {
        let content: Vec<Value> = self.content.iter().map(content_json).collect();
        json!({ "content": content, "isError": self.is_error })
    }
}

fn content_json(item: &Content) -> Value {
    match item {
        Content::Text(text) => json!({ "type": "text", "text": text }),
        Content::Image {
            data_base64,
            mime_type,
        } => json!({ "type": "image", "data": data_base64, "mimeType": mime_type }),
    }
}

/// Implemented by the application that exposes tools.
pub trait ToolHandler {
    /// Name reported in serverInfo.
    fn server_name(&self) -> String;
    /// Version reported in serverInfo.
    fn server_version(&self) -> String;
    /// Optional instructions returned from `initialize`.
    fn instructions(&self) -> Option<String> {
        None
    }
    /// Tools this handler offers.
    fn tools(&self) -> Vec<ToolDef>;
    /// Runs a tool by name.
    fn call(&mut self, name: &str, arguments: serde_json::Value) -> ToolResult;
}

/// JSON-RPC server around a ToolHandler.
pub struct Server<H: ToolHandler> {
    handler: H,
}

/// A JSON-RPC error to be reported to the client.
struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> RpcError {
        RpcError {
            code,
            message: message.into(),
        }
    }
}

impl<H: ToolHandler> Server<H> {
    /// Wraps a handler.
    pub fn new(handler: H) -> Server<H> {
        Server { handler }
    }

    /// Shared access to the handler.
    pub fn handler(&self) -> &H {
        &self.handler
    }

    /// Mutable access to the handler.
    pub fn handler_mut(&mut self) -> &mut H {
        &mut self.handler
    }

    /// Handles one message line; None for notifications.
    pub fn handle_message(&mut self, line: &str) -> Option<String> {
        let message: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => {
                return Some(error_response(
                    NULL_ID,
                    PARSE_ERROR,
                    "Parse error: invalid JSON",
                ))
            }
        };
        let Some(object) = message.as_object() else {
            return Some(error_response(
                NULL_ID,
                INVALID_REQUEST,
                "Invalid Request: message must be a JSON object",
            ));
        };

        // The id is echoed only when it is a string or a number; otherwise null.
        let id = object.get("id");
        let id_is_valid = id.is_none_or(|v| v.is_string() || v.is_number());
        let jsonrpc_ok = object.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
        let method = object.get("method").and_then(Value::as_str);

        let method = match (jsonrpc_ok, method, id_is_valid) {
            (true, Some(method), true) => method,
            _ => {
                return Some(error_response(
                    &echo_text(line, id),
                    INVALID_REQUEST,
                    "Invalid Request: expected jsonrpc \"2.0\", a string method and a string or number id",
                ))
            }
        };

        // A message without an id is a notification: it never gets a response.
        // Notifications are not dispatched at all, so they cannot run tools.
        let id = id?;
        let id_text = encoded_id(line, id);

        Some(match self.dispatch(method, object.get("params")) {
            Ok(result) => success_response(&id_text, result),
            Err(err) => error_response(&id_text, err.code, &err.message),
        })
    }

    /// Reads lines until EOF, writing and flushing each response.
    pub fn serve<R: BufRead, W: Write>(&mut self, mut reader: R, mut writer: W) -> io::Result<()> {
        let mut buf: Vec<u8> = Vec::new();
        let mut first = true;
        loop {
            buf.clear();
            if reader.read_until(b'\n', &mut buf)? == 0 {
                break;
            }
            if buf.last() == Some(&b'\n') {
                buf.pop();
            }
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            // (v0.5.0) A UTF-8 byte order mark at the very start of the input is skipped.
            if std::mem::take(&mut first) && buf.starts_with(UTF8_BOM) {
                buf.drain(..UTF8_BOM.len());
            }

            let response = match std::str::from_utf8(&buf) {
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    self.handle_message(line)
                }
                Err(_) => Some(error_response(
                    NULL_ID,
                    PARSE_ERROR,
                    "Parse error: invalid UTF-8",
                )),
            };

            if let Some(response) = response {
                writer.write_all(response.as_bytes())?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        writer.flush()
    }

    /// Routes a request to its method. `params` is the raw `params` member, if any.
    fn dispatch(&mut self, method: &str, params: Option<&Value>) -> Result<Value, RpcError> {
        match method {
            "initialize" => Ok(self.initialize(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tool_list() })),
            "tools/call" => self.tools_call(params),
            _ => Err(RpcError::new(
                METHOD_NOT_FOUND,
                format!("Method not found: {method}"),
            )),
        }
    }

    fn initialize(&self, params: Option<&Value>) -> Value {
        let requested = params
            .and_then(|p| p.get("protocolVersion"))
            .and_then(Value::as_str);
        let version = match requested {
            Some(v) if SUPPORTED_PROTOCOL_VERSIONS.contains(&v) => v,
            _ => LATEST_PROTOCOL_VERSION,
        };

        let mut result = Map::new();
        result.insert("protocolVersion".to_string(), json!(version));
        result.insert(
            "capabilities".to_string(),
            json!({ "tools": { "listChanged": false } }),
        );
        result.insert(
            "serverInfo".to_string(),
            json!({
                "name": self.handler.server_name(),
                "version": self.handler.server_version(),
            }),
        );
        if let Some(instructions) = self.handler.instructions() {
            result.insert("instructions".to_string(), json!(instructions));
        }
        Value::Object(result)
    }

    fn tool_list(&self) -> Vec<Value> {
        self.handler
            .tools()
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                })
            })
            .collect()
    }

    fn tools_call(&mut self, params: Option<&Value>) -> Result<Value, RpcError> {
        let name = params
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                RpcError::new(INVALID_PARAMS, "Invalid params: name must be a string")
            })?;

        let known = self.handler.tools().iter().any(|tool| tool.name == name);
        if !known {
            return Err(RpcError::new(
                INVALID_PARAMS,
                format!("Invalid params: unknown tool \"{name}\""),
            ));
        }

        let arguments = match params.and_then(|p| p.get("arguments")) {
            None => Value::Object(Map::new()),
            Some(value @ Value::Object(_)) => value.clone(),
            Some(_) => {
                return Err(RpcError::new(
                    INVALID_PARAMS,
                    "Invalid params: arguments must be an object",
                ))
            }
        };

        Ok(self.handler.call(name, arguments).to_json())
    }
}

fn encode(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| INTERNAL_ERROR_LINE.to_string())
}

/// The JSON text written for an id that is not echoed (absent, or neither a string nor a number).
const NULL_ID: &str = "null";

/// The `id` member of a message, kept as its raw JSON text.
#[derive(serde::Deserialize)]
struct RawId<'a> {
    #[serde(borrow)]
    id: &'a serde_json::value::RawValue,
}

/// The JSON text to echo for a request's id, read from the message `line` it came from.
///
/// serde_json reads the integer `-0` as the float -0.0, which it would write back as `-0.0`.
/// For that float, the id's text is taken from the line itself, and `-0` is echoed as written.
/// Every other id, including `-0.0` and `-0e0`, is encoded from its parsed value. If the line
/// cannot be parsed again, the parsed value is used.
fn encoded_id(line: &str, id: &Value) -> String {
    if id
        .as_f64()
        .is_some_and(|f| f == 0.0 && f.is_sign_negative())
    {
        if let Ok(raw) = serde_json::from_str::<RawId>(line) {
            if raw.id.get().trim() == "-0" {
                return "-0".to_string();
            }
        }
    }
    encode(id)
}

/// The JSON text to echo for the `id` member of a message `line`: [`encoded_id`] for a string or
/// a number, and `null` when the member is absent or of any other type.
fn echo_text(line: &str, id: Option<&Value>) -> String {
    match id {
        Some(v) if v.is_string() || v.is_number() => encoded_id(line, v),
        _ => NULL_ID.to_string(),
    }
}

// The envelopes are written member by member so the key order matches the contract
// (`jsonrpc`, `id`, `result` or `error`) regardless of the JSON map type in use.

/// A `result` response. `id` is the JSON text of the id to echo (see [`encoded_id`]).
fn success_response(id: &str, result: Value) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id,
        encode(&result)
    )
}

/// An `error` response. `id` is the JSON text of the id to echo (see [`encoded_id`]).
fn error_response(id: &str, code: i64, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":{}}}}}",
        id,
        code,
        encode(&Value::String(message.to_string()))
    )
}
