//! Acceptance tests for the byte order mark rule of v0.5.0 (docs/ARCHITECTURE.md, plumb-mcp,
//! "Protocol").

use plumb_mcp::{Server, ToolDef, ToolHandler, ToolResult};
use serde_json::Value;
use std::io::BufReader;

struct NoTools;

impl ToolHandler for NoTools {
    fn server_name(&self) -> String {
        "none".into()
    }
    fn server_version(&self) -> String {
        "0".into()
    }
    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    fn call(&mut self, _: &str, _: Value) -> ToolResult {
        ToolResult::text("")
    }
}

/// The replies to `input`, read through a buffer of `capacity` bytes.
fn replies(input: &[u8], capacity: usize) -> Vec<Value> {
    let mut out = Vec::new();
    Server::new(NoTools)
        .serve(BufReader::with_capacity(capacity, input), &mut out)
        .expect("in-memory transport");
    String::from_utf8(out)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
}

const BOM: &str = "\u{feff}";
const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

#[test]
fn a_byte_order_mark_before_the_first_message_is_skipped() {
    for ending in ["\n", "\r\n", ""] {
        for capacity in [1, 2, 3, 4, 8192] {
            let input = format!("{BOM}{PING}{ending}");
            let got = replies(input.as_bytes(), capacity);
            assert_eq!(got.len(), 1, "{ending:?} {capacity}");
            assert_eq!(got[0]["id"], 1);
            assert!(got[0].get("result").is_some(), "{got:?}");
        }
    }
}

#[test]
fn a_byte_order_mark_alone_is_an_empty_line() {
    assert!(replies(BOM.as_bytes(), 16).is_empty());
    let input = format!("{BOM}\r\n{PING}\n");
    let got = replies(input.as_bytes(), 16);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["id"], 1);
}

#[test]
fn a_byte_order_mark_anywhere_else_is_still_an_error() {
    for input in [
        format!("{PING}\n{BOM}{PING}\n"),
        format!("\n{BOM}{PING}\n{PING}\n"),
        format!("{BOM}{BOM}{PING}\n{PING}\n"),
    ] {
        let got = replies(input.as_bytes(), 64);
        assert_eq!(got.len(), 2, "{input:?}");
        let errors = got.iter().filter(|r| r["error"]["code"] == -32700).count();
        assert_eq!(errors, 1, "{input:?}: {got:?}");
    }
    // Half a mark is invalid UTF-8.
    let got = replies(&[&b"\xEF\xBB"[..], PING.as_bytes(), b"\n"].concat(), 64);
    assert_eq!(got[0]["error"]["code"], -32700);
}
