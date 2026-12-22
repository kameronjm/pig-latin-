//! Boss suite for the bug-hunt finding in plumb-mcp (contract v0.3.3): integer ids in the i64 or
//! u64 range are echoed digit for digit; a larger or fractional number is echoed as serde_json
//! reads it (its nearest f64).

use plumb_mcp::{Server, ToolDef, ToolHandler, ToolResult};
use serde_json::Value;

struct NoTools;

impl ToolHandler for NoTools {
    fn server_name(&self) -> String {
        "spec".to_string()
    }
    fn server_version(&self) -> String {
        "0".to_string()
    }
    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    fn call(&mut self, _name: &str, _arguments: Value) -> ToolResult {
        ToolResult::text("")
    }
}

/// The raw text of the `id` member in the response to a ping with this raw id.
fn echoed(raw_id: &str) -> String {
    let mut server = Server::new(NoTools);
    let line = format!(r#"{{"jsonrpc":"2.0","id":{raw_id},"method":"ping"}}"#);
    let response = server
        .handle_message(&line)
        .expect("a request gets a response");
    let value: Value = serde_json::from_str(&response).expect("response is JSON");
    assert_eq!(value["result"], serde_json::json!({}), "{response}");
    let start = response.find(r#""id":"#).expect("id member") + 5;
    let rest = &response[start..];
    let end = rest.find([',', '}']).expect("end of id");
    rest[..end].to_string()
}

#[test]
fn integer_ids_in_the_i64_and_u64_range_are_echoed_digit_for_digit() {
    for raw in [
        "0",
        "1",
        "-1",
        "9223372036854775807",
        "-9223372036854775808",
        "9223372036854775808",
        "18446744073709551615",
    ] {
        assert_eq!(echoed(raw), raw);
    }
}

#[test]
fn larger_and_fractional_ids_are_echoed_as_their_nearest_f64() {
    for raw in ["18446744073709551617", "-9223372036854775809", "1.5", "1e3"] {
        let want: f64 = raw.parse().unwrap();
        let got: f64 = echoed(raw).parse().expect("a number");
        assert_eq!(got, want, "id {raw}");
    }
}

#[test]
fn string_ids_are_echoed_exactly() {
    assert_eq!(echoed(r#""abc""#), r#""abc""#);
    assert_eq!(
        echoed(r#""18446744073709551617""#),
        r#""18446744073709551617""#
    );
}
