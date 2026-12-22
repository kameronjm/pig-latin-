//! Contract v0.4.3 acceptance tests for plumb-mcp: an integer literal id is echoed as written,
//! digit for digit, `-0` included (serde_json reads `-0` as the float -0.0, which would be
//! written back as `-0.0`). Ids written with a fraction or an exponent, and integers beyond the
//! i64 and u64 ranges, are still echoed as serde_json reads them.

use plumb_mcp::{Server, ToolDef, ToolHandler, ToolResult};
use serde_json::Value;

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

fn answer(line: &str) -> String {
    Server::new(Bare)
        .handle_message(line)
        .unwrap_or_else(|| panic!("{line} must get a response"))
}

#[test]
fn negative_zero_is_echoed_as_written() {
    assert_eq!(
        answer(r#"{"jsonrpc":"2.0","id":-0,"method":"ping"}"#),
        r#"{"jsonrpc":"2.0","id":-0,"result":{}}"#
    );
}

#[test]
fn negative_zero_is_echoed_as_written_in_errors() {
    let unknown = answer(r#"{"jsonrpc":"2.0","id":-0,"method":"no/such/method"}"#);
    assert!(
        unknown.starts_with(r#"{"jsonrpc":"2.0","id":-0,"error":{"code":-32601,"#),
        "{unknown}"
    );
    let invalid = answer(r#"{"jsonrpc":"1.0","id":-0,"method":"ping"}"#);
    assert!(
        invalid.starts_with(r#"{"jsonrpc":"2.0","id":-0,"error":{"code":-32600,"#),
        "{invalid}"
    );
    let no_tool =
        answer(r#"{"jsonrpc":"2.0","id":-0,"method":"tools/call","params":{"name":"x"}}"#);
    assert!(
        no_tool.starts_with(r#"{"jsonrpc":"2.0","id":-0,"error":{"code":-32602,"#),
        "{no_tool}"
    );
}

#[test]
fn integer_ids_are_echoed_digit_for_digit() {
    for id in [
        "0",
        "-1",
        "7",
        "-9223372036854775808",
        "9223372036854775807",
        "18446744073709551615",
    ] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
        assert_eq!(
            answer(&line),
            format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#),
            "{line}"
        );
    }
}

#[test]
fn other_numbers_are_echoed_as_serde_json_reads_them() {
    for (id, echoed) in [
        ("-0.0", "-0.0"),
        ("1.5", "1.5"),
        ("1e3", "1000.0"),
        ("-0e0", "-0.0"),
        ("18446744073709551616", "1.8446744073709552e+19"),
        ("-9223372036854775809", "-9.223372036854776e+18"),
    ] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#);
        assert_eq!(
            answer(&line),
            format!(r#"{{"jsonrpc":"2.0","id":{echoed},"result":{{}}}}"#),
            "{line}"
        );
    }
}

#[test]
fn string_ids_are_unchanged() {
    assert_eq!(
        answer(r#"{"jsonrpc":"2.0","id":"-0","method":"ping"}"#),
        r#"{"jsonrpc":"2.0","id":"-0","result":{}}"#
    );
}

#[test]
fn guard_a_number_beyond_the_f64_range_makes_the_line_a_parse_error() {
    for line in [
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{"tolerance":1e309}}}"#,
        r#"{"jsonrpc":"2.0","id":1e309,"method":"ping"}"#,
    ] {
        assert_eq!(
            answer(line),
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error: invalid JSON"}}"#,
            "{line}"
        );
    }
}
