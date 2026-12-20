#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-mcp: MCP stdio JSON-RPC server and the tool-handler trait. Stub.

/// Latest MCP protocol version this server reports.
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
/// Protocol versions the server accepts from clients.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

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
        todo!()
    }

    /// One text item, flagged as an error.
    pub fn error(s: impl Into<String>) -> ToolResult {
        todo!()
    }

    /// `{"content": [...], "isError": bool}`.
    pub fn to_json(&self) -> serde_json::Value {
        todo!()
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

impl<H: ToolHandler> Server<H> {
    /// Wraps a handler.
    pub fn new(handler: H) -> Server<H> {
        todo!()
    }

    /// Shared access to the handler.
    pub fn handler(&self) -> &H {
        todo!()
    }

    /// Mutable access to the handler.
    pub fn handler_mut(&mut self) -> &mut H {
        todo!()
    }

    /// Handles one message line; None for notifications.
    pub fn handle_message(&mut self, line: &str) -> Option<String> {
        todo!()
    }

    /// Reads lines until EOF, writing and flushing each response.
    pub fn serve<R: std::io::BufRead, W: std::io::Write>(
        &mut self,
        reader: R,
        writer: W,
    ) -> std::io::Result<()> {
        todo!()
    }
}
