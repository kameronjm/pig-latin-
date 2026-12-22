//! Acceptance suite for contract v0.5.0 in plumb-cli: `mcp` answers while the model is loading,
//! and `edit --ops` reads the files Windows PowerShell writes.

mod common;

use common::{
    arg, assert_failure, default_opts, json_line, plumb, plumb_with_stdin, stderr_of, stdout_of,
    write_model, TempDir,
};

const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
const LIST: &str = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
const QUERY: &str =
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{}}}"#;

#[test]
fn a_file_that_does_not_open_is_explained_in_every_tool_call() {
    let dir = TempDir::new("v050-mcp-bad");
    let bad = dir.file("bad.ifc");
    std::fs::write(&bad, "this is not a building model").expect("write");
    let opened = plumb(["info".to_string(), arg(&bad)]);
    assert_failure(&opened);
    let reason = stderr_of(&opened)
        .trim_end()
        .strip_prefix("error: ")
        .expect("one error line")
        .to_string();
    assert!(reason.starts_with("cannot open '"), "{reason}");

    let input = format!("{INIT}\n{LIST}\n{QUERY}\n");
    let out = plumb_with_stdin(["mcp".to_string(), arg(&bad)], &input);
    let replies: Vec<serde_json::Value> = stdout_of(&out)
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "plumb");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 5);
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(
        replies[2]["result"]["content"][0]["text"],
        format!(
            "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file ({reason})"
        )
    );
    // The exit status and the one line on stderr are those of every other command.
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr_of(&out), stderr_of(&opened));
}

#[test]
fn a_missing_file_still_ends_with_status_1() {
    let dir = TempDir::new("v050-mcp-missing");
    let missing = dir.file("no such model.rvt");
    let out = plumb_with_stdin(["mcp".to_string(), arg(&missing)], "");
    assert_failure(&out);
    assert_eq!(stdout_of(&out), "");
    assert_eq!(
        stderr_of(&out),
        stderr_of(&plumb(["info".to_string(), arg(&missing)]))
    );
}

#[cfg(unix)]
#[test]
fn the_server_answers_before_the_model_has_been_read() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = TempDir::new("v050-mcp-early");
    let (model, _) = write_model(&dir, "gen.ifc", &default_opts());
    let pipe = dir.file("slow.ifc");
    assert!(Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo runs")
        .success());

    // plumb reads the model from a FIFO, so it cannot finish loading until the test writes to it.
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .arg("mcp")
        .arg(&pipe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("plumb starts");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.expect("UTF-8")).is_err() {
                break;
            }
        }
    });
    let ping = r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#;
    writeln!(stdin, "{INIT}\n{LIST}\n{ping}\n{QUERY}").unwrap();
    stdin.flush().unwrap();

    let next = |what: &str| -> serde_json::Value {
        let line = lines
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("no reply to {what} within 20 s"));
        serde_json::from_str(&line).expect("JSON")
    };
    assert_eq!(next("initialize")["id"], 1);
    assert_eq!(next("tools/list")["id"], 2);
    assert_eq!(next("ping")["id"], 9);

    // Now the model arrives, and the waiting call is answered from it.
    let text = std::fs::read(&model).expect("the model");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&pipe)
        .expect("plumb is reading the pipe")
        .write_all(&text)
        .expect("the model is written");
    let reply = next("query");
    assert_eq!(reply["id"], 3);
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    drop(stdin);
    assert!(child.wait().expect("plumb ends").success());
}

/// `text` as UTF-16 with a byte order mark.
fn utf16(text: &str, little_endian: bool) -> Vec<u8> {
    std::iter::once(0xFEFF)
        .chain(text.encode_utf16())
        .flat_map(|unit| {
            if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            }
        })
        .collect()
}

#[test]
fn an_ops_file_may_start_with_a_byte_order_mark() {
    let dir = TempDir::new("v050-bom");
    let (model, _) = write_model(&dir, "gen.ifc", &default_opts());
    let ops = r#"[{"op":"set_name","id":609,"value":"Träger 梁 𝔅"}]"#;
    let run = |name: &str, bytes: &[u8]| {
        let file = dir.file(name);
        std::fs::write(&file, bytes).expect("write the ops file");
        let out = dir.file(&format!("{name}.ifc"));
        let output = plumb([
            "edit".to_string(),
            arg(&model),
            "--ops".to_string(),
            arg(&file),
            "-o".to_string(),
            arg(&out),
            "--json".to_string(),
        ]);
        (output, std::fs::read(&out).ok())
    };
    let (plain, want) = run("plain", ops.as_bytes());
    assert!(plain.status.success(), "{}", stderr_of(&plain));
    let summary = json_line(&plain);
    for (name, bytes) in [
        ("utf8", format!("\u{feff}{ops}").into_bytes()),
        ("utf16le", utf16(&format!("{ops}\r\n"), true)),
        ("utf16be", utf16(ops, false)),
    ] {
        let (output, got) = run(name, &bytes);
        assert!(output.status.success(), "{name}: {}", stderr_of(&output));
        assert_eq!(json_line(&output), summary, "{name}");
        assert!(got.is_some() && got == want, "{name}: another file");
    }

    let mut odd = utf16(ops, true);
    odd.push(0);
    let mut lone = utf16(ops, true);
    lone.extend([0x00, 0xD8]);
    for (name, bytes) in [
        ("odd", odd),
        ("lone-surrogate", lone),
        (
            "latin1",
            b"[{\"op\":\"set_name\",\"id\":609,\"value\":\"Tr\xE4ger\"}]".to_vec(),
        ),
        ("only-half-a-mark", b"\xEF\xBB[]".to_vec()),
    ] {
        let (output, got) = run(name, &bytes);
        assert_failure(&output);
        assert!(
            stderr_of(&output).starts_with("error: cannot read ops file '"),
            "{name}: {}",
            stderr_of(&output)
        );
        assert!(got.is_none(), "{name}: nothing is written");
    }
    // A file that is only a byte order mark is empty JSON.
    let (output, got) = run("empty", "\u{feff}".as_bytes());
    assert_failure(&output);
    assert!(stderr_of(&output).contains("invalid ops JSON"));
    assert!(got.is_none());
}

#[test]
fn an_mcp_session_file_may_start_with_a_byte_order_mark() {
    let dir = TempDir::new("v050-mcp-bom");
    let (model, _) = write_model(&dir, "gen.ifc", &default_opts());
    let input = format!("\u{feff}{INIT}\r\n{LIST}\r\n");
    let out = plumb_with_stdin(["mcp".to_string(), arg(&model)], &input);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let ids: Vec<i64> = stdout_of(&out)
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).expect("JSON")["id"].as_i64())
        .map(|id| id.expect("an id"))
        .collect();
    assert_eq!(ids, [1, 2]);
}

#[test]
fn mcp_starts_without_a_file_and_opens_the_one_it_is_told_to() {
    let dir = TempDir::new("v050-mcp-open");
    let (path, summary) = common::write_model(&dir, "m.ifc", &common::default_opts());
    let open = serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":
        {"name":"open","arguments":{"path": arg(&path)}}});
    let query = |id: u32| QUERY.replace("\"id\":3", &format!("\"id\":{id}"));
    let input = format!("{INIT}\n{LIST}\n{QUERY}\n{open}\n{}\n", query(5));
    let out = plumb_with_stdin(["mcp"], &input);
    assert_eq!(out.status.code(), Some(0), "{}", stderr_of(&out));
    let replies: Vec<serde_json::Value> = stdout_of(&out)
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[1]["result"]["tools"][0]["name"], "open");
    assert_eq!(replies[2]["result"]["isError"], true);
    let text = |i: usize| {
        replies[i]["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
    };
    assert!(text(2).starts_with("no model is open"), "{}", text(2));
    let opened: serde_json::Value = serde_json::from_str(text(3)).expect("the summary");
    assert_eq!(opened["entities"], summary.entities);
    assert_eq!(text(3), text(4));
}

#[test]
fn a_file_that_the_client_could_not_open_does_not_fail_the_server() {
    let dir = TempDir::new("v050-mcp-open-bad");
    let bad = dir.file("bad.ifc");
    std::fs::write(&bad, "not a model").unwrap();
    let open = serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":
        {"name":"open","arguments":{"path": arg(&bad)}}});
    let out = plumb_with_stdin(["mcp"], &format!("{INIT}\n{open}\n"));
    assert_eq!(out.status.code(), Some(0), "{}", stderr_of(&out));
    assert!(stdout_of(&out).contains("cannot open"));
    let out = plumb_with_stdin(["mcp"], "");
    assert_eq!(out.status.code(), Some(0), "{}", stderr_of(&out));
}
