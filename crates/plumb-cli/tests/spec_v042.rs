//! Acceptance suite for contract v0.4.2 in plumb-cli: the write guard's Revit names and messages (guard2), pristine bytes on save (convert_bytes), search and clash counts under a limit (counts), Revit diagnostics: partial, notes and Revit names that are not Revit files (revit_diag).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

mod common;

/// Contract v0.4.2 (guard2) through the CLI: the new Revit names are refused with the v0.4.2
/// message; `convert` and `edit` keep their `cannot write '<OUT>': ` prefix.
mod guard2 {
    use super::common::{arg, plumb, status_of, stderr_of, stdout_of, TempDir};
    use std::path::{Path, PathBuf};

    fn model() -> String {
        arg(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt/synthetic-2024.ifc"))
    }

    fn message(path: &Path) -> String {
        format!(
            "plumb never writes Revit files: '{}' is a Revit file name, so nothing was written; write IFC instead",
            path.display()
        )
    }

    fn assert_refused_with(out: &std::process::Output, line: &str) {
        assert_eq!(status_of(out), 1, "{}", stderr_of(out));
        assert_eq!(stderr_of(out), format!("{line}\n"));
        assert!(stdout_of(out).is_empty(), "{}", stdout_of(out));
    }

    /// render and gen print `error: <message>`.
    #[test]
    fn render_and_gen_refuse_the_new_revit_names() {
        let dir = TempDir::new("v042-guard2-render-gen");
        for name in ["out.rvt.", "out.rvt ", "out.rvt:x"] {
            let target = dir.path().join(name);
            let render = plumb([
                "render".to_string(),
                model(),
                "-o".into(),
                arg(&target),
                "--width".into(),
                "32".into(),
                "--height".into(),
                "24".into(),
            ]);
            assert_refused_with(&render, &format!("error: {}", message(&target)));
            let gen = plumb(["gen".to_string(), "-o".into(), arg(&target)]);
            assert_refused_with(&gen, &format!("error: {}", message(&target)));
            assert!(
                std::fs::symlink_metadata(&target).is_err(),
                "{name:?} was created"
            );
        }
    }

    /// convert and edit keep their prefix.
    #[test]
    fn convert_and_edit_keep_their_prefix() {
        let dir = TempDir::new("v042-guard2-convert-edit");
        let ops = dir.path().join("ops.json");
        std::fs::write(&ops, "[]").expect("ops");
        let target = dir.path().join("out.RVT. .");
        let convert = plumb(["convert".to_string(), model(), "-o".into(), arg(&target)]);
        let line = format!(
            "error: cannot write '{}': {}",
            target.display(),
            message(&target)
        );
        assert_refused_with(&convert, &line);
        let edit = plumb([
            "edit".to_string(),
            model(),
            "--ops".into(),
            arg(&ops),
            "-o".into(),
            arg(&target),
        ]);
        assert_refused_with(&edit, &line);
        assert!(std::fs::symlink_metadata(&target).is_err());
    }
}

// Contract v0.4.2, plumb-cli: `convert` and `edit -o` write the pristine bytes of an unedited model
// (Revit: the import's STEP text; IFC: a byte copy of the input), and `convert` still refuses a
// Revit target. Inline module for crates/plumb-cli/tests/spec_v042.rs; the file already begins with
// `mod common;` at the top level, so this module imports helpers from `super::common`.
mod convert_bytes {
    use super::common::{arg, assert_failure, json_line, plumb, status_of, stderr_of, TempDir};
    use serde_json::{json, Value};
    use std::fs;
    use std::path::PathBuf;

    /// The hand-written IFC model of plumb-core's suite: a comment line, CRLF line ends, the
    /// spelled numbers 0.000000 and 1.E-5 and text after END-ISO-10303-21;. Entity #2 is an
    /// IFCWALL whose Name (attribute 2) is 'W1'.
    const HAND_IFC: &str = "ISO-10303-21;\r\n\
HEADER;\r\n\
FILE_DESCRIPTION(('ViewDefinition [X]'),'2;1');\r\n\
FILE_SCHEMA(('IFC4'));\r\n\
ENDSEC;\r\n\
/* hand-written, not plumb's writing style */\r\n\
DATA;\r\n\
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\r\n\
#2=IFCWALL('0YvctVUKr0kugbFTf53O9M',$,'W1',$,$,$,$,$,$);\r\n\
#3=IFCTESTVALUE(0.000000,1.E-5);\r\n\
ENDSEC;\r\n\
END-ISO-10303-21;\r\n\
trailing text\r\n";

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt")
            .join(name)
    }

    fn fixture_bytes(name: &str) -> Vec<u8> {
        fs::read(fixture(name)).unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"))
    }

    /// Asserts equal bytes. The message gives both lengths, the first differing offset and the
    /// start of the written text.
    fn assert_bytes(actual: &[u8], expected: &[u8], what: &str) {
        if actual != expected {
            let at = actual
                .iter()
                .zip(expected)
                .position(|(a, b)| a != b)
                .unwrap_or(actual.len().min(expected.len()));
            let shown = String::from_utf8_lossy(&actual[..actual.len().min(300)]);
            panic!(
                "{what}: {} bytes written, {} expected; first difference at byte {at}; \
                 the written bytes start {shown:?}",
                actual.len(),
                expected.len()
            );
        }
    }

    /// Writes HAND_IFC into `dir` as hand.ifc and returns its path.
    fn hand_input(dir: &TempDir) -> PathBuf {
        let input = dir.file("hand.ifc");
        fs::write(&input, HAND_IFC).expect("write the hand-written input");
        input
    }

    /// Contract v0.4.2, plumb-cli convert: an unedited model is written as its pristine bytes; for
    /// a Revit file the STEP text of the import, byte for byte `SOURCE_DATE_EPOCH=0 rvt-ifc <FILE>`,
    /// which is fixtures/rvt/synthetic-2024.ifc. `bytes` in --json is the size written. FAILS on
    /// the skeleton: convert calls Session::save (commands.rs:270-276), which re-serializes the
    /// model and so drops the provenance comment of the fixture (fixture line 7).
    #[test]
    fn convert_of_a_revit_file_is_byte_identical_to_rvt_ifc() {
        let dir = TempDir::new("convert_bytes_revit");
        let out = dir.file("x.ifc");
        let run = plumb([
            "convert",
            &arg(&fixture("synthetic-2024.rvt")),
            "-o",
            &arg(&out),
            "--json",
        ]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let expected = fixture_bytes("synthetic-2024.ifc");
        let written = fs::read(&out).expect("convert wrote the file");
        assert_bytes(
            &written,
            &expected,
            "convert of synthetic-2024.rvt, compared with synthetic-2024.ifc",
        );
        let v = json_line(&run);
        assert_eq!(
            v["bytes"],
            json!(expected.len()),
            "--json bytes must be the size of the file written"
        );
    }

    /// Contract v0.4.2, plumb-cli convert: an unedited IFC file is written as a byte copy of its
    /// input, and `--json` `bytes` is that size. `source` is null for an IFC file. FAILS on the
    /// skeleton: the model is re-serialized, which drops the comment, CRLF line ends and trailing
    /// text.
    #[test]
    fn convert_of_an_unedited_ifc_file_is_a_byte_copy() {
        let dir = TempDir::new("convert_bytes_ifc");
        let input = hand_input(&dir);
        let out = dir.file("out.ifc");
        let run = plumb(["convert", &arg(&input), "-o", &arg(&out), "--json"]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let written = fs::read(&out).expect("convert wrote the file");
        assert_bytes(
            &written,
            HAND_IFC.as_bytes(),
            "convert of an unedited hand-written IFC file",
        );
        let v = json_line(&run);
        assert_eq!(
            v["bytes"],
            json!(HAND_IFC.len()),
            "--json bytes must be the size of the byte copy (355 bytes)"
        );
        assert_eq!(v["source"], Value::Null, "an IFC file has no Revit source");
    }

    /// Contract v0.4.2, plumb-cli convert: "`b` the number of bytes written (v0.4.2: the value
    /// `Session::save` returns, not the length of the target afterwards)". For `/dev/null` the
    /// length afterwards is 0; the v0.4.2 review found that reported.
    #[cfg(unix)]
    #[test]
    fn convert_json_bytes_count_what_was_written_to_a_device() {
        let dir = TempDir::new("convert_bytes_dev_null");
        let input = hand_input(&dir);
        let run = plumb(["convert", &arg(&input), "-o", "/dev/null", "--json"]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        assert_eq!(
            json_line(&run)["bytes"],
            json!(HAND_IFC.len()),
            "--json bytes must be the number of bytes written"
        );
    }

    /// Contract v0.4.2, plumb-cli edit (`edit` with `[]` writes the input bytes): an empty ops list
    /// records nothing, so the saved model is unedited and is written as its input bytes. FAILS on
    /// the skeleton: the file is re-serialized (commands.rs:241-256 calls Session::save).
    #[test]
    fn edit_with_an_empty_ops_list_writes_the_input_bytes() {
        let dir = TempDir::new("convert_bytes_edit_empty");
        let input = hand_input(&dir);
        let ops = dir.file("ops.json");
        fs::write(&ops, "[]").expect("write the ops file");
        let out = dir.file("out.ifc");
        let run = plumb(["edit", &arg(&input), "--ops", &arg(&ops), "-o", &arg(&out)]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let written = fs::read(&out).expect("edit wrote the file");
        assert_bytes(&written, HAND_IFC.as_bytes(), "edit with [] on an IFC file");
    }

    /// Contract v0.4.2, plumb-cli edit with an empty ops list for a Revit input: no transaction is
    /// recorded, so the output is the import's STEP text, that is fixtures/rvt/synthetic-2024.ifc.
    /// FAILS on the skeleton: Session::save re-serializes the model (session.rs:319-324), which
    /// drops the fixture's provenance comment (fixture line 7), so the bytes differ.
    #[test]
    fn edit_with_an_empty_ops_list_on_a_revit_file_writes_the_import_bytes() {
        let dir = TempDir::new("convert_bytes_edit_empty_revit");
        let ops = dir.file("ops.json");
        fs::write(&ops, "[]").expect("write the ops file");
        let out = dir.file("out.ifc");
        let run = plumb([
            "edit",
            &arg(&fixture("synthetic-2024.rvt")),
            "--ops",
            &arg(&ops),
            "-o",
            &arg(&out),
        ]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let written = fs::read(&out).expect("edit wrote the file");
        assert_bytes(
            &written,
            &fixture_bytes("synthetic-2024.ifc"),
            "edit with an empty ops list of synthetic-2024.rvt",
        );
    }

    /// Contract v0.4.2, plumb-cli edit (ops that change nothing write the input bytes): a same-value
    /// rename has an empty changeset, records nothing, and the saved model is the input bytes. The
    /// changeset in --json is empty. FAILS on the skeleton: the file is re-serialized.
    #[test]
    fn edit_that_changes_nothing_writes_the_input_bytes() {
        let dir = TempDir::new("convert_bytes_edit_noop");
        let input = hand_input(&dir);
        let ops = dir.file("ops.json");
        fs::write(&ops, r#"[{"op":"set_name","id":2,"value":"W1"}]"#).expect("write the ops file");
        let out = dir.file("out.ifc");
        let run = plumb([
            "edit",
            &arg(&input),
            "--ops",
            &arg(&ops),
            "-o",
            &arg(&out),
            "--json",
        ]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let v = json_line(&run);
        assert_eq!(v["changeset"]["added"], json!([]), "no entity added: {v}");
        assert_eq!(
            v["changeset"]["modified"],
            json!([]),
            "no entity modified: {v}"
        );
        assert_eq!(
            v["changeset"]["removed"],
            json!([]),
            "no entity removed: {v}"
        );
        let written = fs::read(&out).expect("edit wrote the file");
        assert_bytes(
            &written,
            HAND_IFC.as_bytes(),
            "edit that changes nothing on an IFC file",
        );
    }

    /// Guard (v0.4.1 behaviour, contract v0.4.2 edit bullet, other side of the rule): an edit that
    /// changes content is recorded, so the output is the re-serialized model (no comment line, the
    /// new name in place) and its changeset names entity 2. Passes on v0.4.1 and on v0.4.2.
    #[test]
    fn guard_edit_with_an_operation_writes_the_re_serialized_model() {
        let dir = TempDir::new("convert_bytes_edit_op");
        let input = hand_input(&dir);
        let ops = dir.file("ops.json");
        fs::write(&ops, r#"[{"op":"set_name","id":2,"value":"X"}]"#).expect("write the ops file");
        let out = dir.file("out.ifc");
        let run = plumb([
            "edit",
            &arg(&input),
            "--ops",
            &arg(&ops),
            "-o",
            &arg(&out),
            "--json",
        ]);
        assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
        let v = json_line(&run);
        assert_eq!(
            v["changeset"]["modified"],
            json!([2]),
            "the rename must modify entity 2: {v}"
        );
        let written = fs::read(&out).expect("edit wrote the file");
        let text = String::from_utf8(written.clone()).expect("the output is text");
        assert_ne!(
            written.as_slice(),
            HAND_IFC.as_bytes(),
            "an edited model is re-serialized, so it must differ from the input"
        );
        assert!(
            text.contains("'X'") && !text.contains("hand-written"),
            "the re-serialized model holds the new name and no comment: {text}"
        );
    }

    /// Guard (contract v0.4.2 cli checklist, "`convert -o x.rvt` still fails and writes nothing"): a
    /// Revit target is still refused with one error line that mentions Revit, and nothing is written.
    /// Passes on v0.4.1 and on v0.4.2.
    #[test]
    fn guard_convert_to_a_revit_name_is_still_refused() {
        let dir = TempDir::new("convert_bytes_refuse");
        let target = dir.file("x.rvt");
        let run = plumb([
            "convert",
            &arg(&fixture("synthetic-2024.ifc")),
            "-o",
            &arg(&target),
        ]);
        assert_failure(&run);
        assert!(
            stderr_of(&run).contains("Revit"),
            "the refusal must name Revit: {}",
            stderr_of(&run)
        );
        assert!(
            !target.exists(),
            "a Revit-named file was written at {}",
            target.display()
        );
    }
}

// Acceptance tests for contract v0.4.2, item `counts`, in plumb-cli and the MCP tools: one count rule
// for `search` (CLI and MCP `query`), the `truncated` flag and text line of `search`, and the
// `truncated` flag of `clash` (CLI and MCP). Target file: crates/plumb-cli/tests/spec_v042.rs. The
// boss adds `mod common;` at the top of that file; this file is the module `counts` only. Black box:
// runs the `plumb` binary only, no network. Tests named guard_* pin behaviour that must not change.

mod counts {
    use super::common::{
        arg, json_line, plumb, plumb_with_stdin, status_of, stderr_of, stdout_of, write_model,
        TempDir,
    };
    use plumb_gen::{GenOptions, GenSummary};
    use serde_json::{json, Value};

    /// A 3 storeys x 4 x 4 bays model written into `dir`: 120 beams, 3 doors, 9 duct/beam clashes.
    fn wide_model(dir: &TempDir) -> (String, GenSummary) {
        let opts = GenOptions {
            bays_y: 4,
            ..GenOptions::default()
        };
        let (path, summary) = write_model(dir, "wide.ifc", &opts);
        (arg(&path), summary)
    }

    /// Runs `plumb` with `args`; the exit status must be 0. Returns the output.
    fn run_ok(args: &[&str]) -> std::process::Output {
        let out = plumb(args.iter().copied());
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        out
    }

    /// `plumb search <model> <extra> --json`, parsed.
    fn search_json(model: &str, extra: &[&str]) -> Value {
        let mut args = vec!["search", model];
        args.extend_from_slice(extra);
        args.push("--json");
        json_line(&run_ok(&args))
    }

    /// `plumb clash <model> --a IfcDuctSegment --b IfcBeam <extra> --json`, parsed.
    fn clash_json(model: &str, extra: &[&str]) -> Value {
        let mut args = vec!["clash", model, "--a", "IfcDuctSegment", "--b", "IfcBeam"];
        args.extend_from_slice(extra);
        args.push("--json");
        json_line(&run_ok(&args))
    }

    /// Length of the `elements` array of a JSON reply.
    fn listed(json: &Value) -> usize {
        json["elements"].as_array().expect("elements array").len()
    }

    /// The reply to one `tools/call` of `plumb mcp <model>`, parsed from its text item.
    fn mcp_call(model: &str, name: &str, arguments: Value) -> Value {
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "0"}}});
        let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        let input = format!("{init}\n{initialized}\n{call}\n");
        let out = plumb_with_stdin(["mcp", model], &input);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let reply: Value = stdout_of(&out)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("response line is JSON"))
            .find(|v| v["id"] == 2)
            .expect("reply to tools/call");
        assert_eq!(reply["result"]["isError"], false, "tool error: {reply}");
        let text = reply["result"]["content"][0]["text"]
            .as_str()
            .expect("text item");
        serde_json::from_str(text).expect("tool text is JSON")
    }

    // Contract v0.4.2, plumb-cli search --json: "`count` is every match, not the number listed;
    // `truncated` is as in `search_page`". Here 120 beams match and `--limit 5` lists 5.
    // Fails now: crates/plumb-cli/src/commands.rs:117 passes `limit` into the query and :121 prints
    // `rows.len()`, the listed count, so count is 5, not 120.
    #[test]
    fn search_count_is_every_match_before_the_limit() {
        let dir = TempDir::new("counts-search-count");
        let (model, summary) = wide_model(&dir);
        assert_eq!(
            summary.beams, 120,
            "precondition: the 3x4x4 model has 120 beams, got {}",
            summary.beams
        );
        let cut = search_json(&model, &["--type", "IfcBeam", "--limit", "5"]);
        assert_eq!(
            cut["count"], summary.beams,
            "count must be every beam (120) ignoring --limit 5, got {cut}"
        );
        assert_eq!(
            listed(&cut),
            5,
            "--limit 5 lists 5 elements, got {}",
            listed(&cut)
        );
    }

    // Contract v0.4.2, plumb-cli search --json: "`{"count": n, "truncated": bool, "elements": [ElementRow,
    // ...]}`", with "the keys and their meaning are the same as the MCP `query` filter reply".
    // Fails now: the JSON has no `truncated` key (commands.rs:121 prints only count and elements).
    #[test]
    fn search_json_keys_are_count_truncated_elements() {
        let dir = TempDir::new("counts-search-keys");
        let (model, _) = wide_model(&dir);
        let cut = search_json(&model, &["--type", "IfcBeam", "--limit", "5"]);
        let mut keys: Vec<&str> = cut
            .as_object()
            .expect("search --json is an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["count", "elements", "truncated"],
            "search --json keys must be count, truncated, elements, got {keys:?}"
        );
    }

    // Contract v0.4.2, plumb-cli search --json: "`truncated` is as in `search_page`" (truncated is
    // `count > elements.len()`), and "the CLI `search` and `clash` have no default limit": with no
    // `--limit` every match is listed and nothing is truncated.
    // Fails now: no `truncated` key on the skeleton (commands.rs:121), so the value is null, not false.
    #[test]
    fn search_without_a_limit_lists_every_match_and_is_not_truncated() {
        let dir = TempDir::new("counts-search-nolimit");
        let (model, summary) = wide_model(&dir);
        let all = search_json(&model, &["--type", "IfcBeam"]);
        assert_eq!(
            all["count"], summary.beams,
            "no limit: count must be 120, got {all}"
        );
        assert_eq!(
            listed(&all),
            summary.beams,
            "no limit: every beam is listed, got {}",
            listed(&all)
        );
        assert_eq!(
            all["truncated"], false,
            "no limit: truncated must be false, got {all}"
        );
    }

    // Contract v0.4.2, plumb-cli search --json: "`truncated` is as in `search_page`" (truncated is
    // `count > elements.len()`), so a limit equal to the count, or above it, is not truncated.
    // Fails now: no `truncated` key on the skeleton (commands.rs:121), so the value is null, not false.
    #[test]
    fn search_not_truncated_when_a_limit_lists_every_match() {
        let dir = TempDir::new("counts-search-untruncated");
        let (model, summary) = wide_model(&dir);
        let doors_limit = summary.doors.to_string();
        let doors = search_json(
            &model,
            &["--type", "IfcDoor", "--limit", doors_limit.as_str()],
        );
        assert_eq!(doors["count"], summary.doors, "count of doors, got {doors}");
        assert_eq!(
            doors["truncated"], false,
            "limit equal to the door count is not truncated, got {doors}"
        );
        assert_eq!(
            listed(&doors),
            summary.doors,
            "all doors listed, got {doors}"
        );

        let beams_limit = summary.beams.to_string();
        let beams = search_json(
            &model,
            &["--type", "IfcBeam", "--limit", beams_limit.as_str()],
        );
        assert_eq!(beams["count"], summary.beams, "count of beams, got {beams}");
        assert_eq!(
            beams["truncated"], false,
            "limit equal to the beam count is not truncated, got {beams}"
        );
    }

    // Contract v0.4.2, plumb-cli search --json: "`count` is every match, not the number listed;
    // `truncated` is as in `search_page`", and `search_page`: "`truncated` is `count > elements.len()`:
    // a limit is given and fewer matches are listed than exist." With `--limit 0` nothing is listed,
    // so the count is every beam and the report is truncated.
    // Fails now: commands.rs:117 and :121 give count 0 under `--limit 0`, and there is no `truncated` key.
    #[test]
    fn search_limit_zero_counts_every_match() {
        let dir = TempDir::new("counts-search-zero");
        let (model, summary) = wide_model(&dir);
        let zero = search_json(&model, &["--type", "IfcBeam", "--limit", "0"]);
        assert_eq!(
            zero["count"], summary.beams,
            "--limit 0: count must be every beam (120), got {zero}"
        );
        assert_eq!(
            zero["truncated"], true,
            "--limit 0 with matches is truncated, got {zero}"
        );
        assert_eq!(
            zero["elements"],
            json!([]),
            "--limit 0 lists no element, got {zero}"
        );
    }

    // Contract v0.4.2, plumb-cli search text: "the first line is `<count> element(s)` when `truncated` is
    // false, and `<count> element(s) (showing <listed>)` when it is true, where `<listed>` is the number
    // of elements printed, as the clash line `clashes: <total> (showing <listed>)` does; then one line per
    // listed element, as before."
    // Fails now: commands.rs:124 prints "3 element(s)" (the listed count), not "120 element(s) (showing 3)".
    #[test]
    fn search_text_names_the_total_when_the_limit_cuts_the_list() {
        let dir = TempDir::new("counts-search-text");
        let (model, summary) = wide_model(&dir);
        let text = stdout_of(&run_ok(&[
            "search",
            model.as_str(),
            "--type",
            "IfcBeam",
            "--limit",
            "3",
        ]));
        let mut lines = text.lines();
        let expected = format!("{} element(s) (showing 3)", summary.beams);
        assert_eq!(
            lines.next(),
            Some(expected.as_str()),
            "first line when the limit cuts the list, got:\n{text}"
        );
        assert_eq!(
            lines.count(),
            3,
            "three element lines follow the first line, got:\n{text}"
        );
    }

    // Contract v0.4.2, plumb-cli search text: "the first line is `<count> element(s)` when `truncated` is
    // false, and `<count> element(s) (showing <listed>)` when it is true, where `<listed>` is the number
    // of elements printed". With `--limit 0` the list is cut, so the first line names the total and
    // no element line follows.
    // Fails now: commands.rs:124 prints "0 element(s)" for `--limit 0`.
    #[test]
    fn search_text_with_limit_zero_names_the_total() {
        let dir = TempDir::new("counts-search-text-zero");
        let (model, summary) = wide_model(&dir);
        let text = stdout_of(&run_ok(&[
            "search",
            model.as_str(),
            "--type",
            "IfcBeam",
            "--limit",
            "0",
        ]));
        let expected = format!("{} element(s) (showing 0)", summary.beams);
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            vec![expected.as_str()],
            "--limit 0 prints only the total line, got:\n{text}"
        );
    }

    // Guard: "the first line is `<count> element(s)` when `truncated` is false". With no limit, and with a
    // limit that does not cut (3 doors, limit 3), the text is unchanged. Passes now (commands.rs:124).
    #[test]
    fn guard_search_text_unchanged_when_nothing_is_cut() {
        let dir = TempDir::new("counts-search-text-guard");
        let (model, summary) = wide_model(&dir);
        let plain = stdout_of(&run_ok(&["search", model.as_str(), "--type", "IfcDoor"]));
        let expected = format!("{} element(s)", summary.doors);
        assert_eq!(
            plain.lines().next(),
            Some(expected.as_str()),
            "uncut text line with no limit, got:\n{plain}"
        );
        let limited = stdout_of(&run_ok(&[
            "search",
            model.as_str(),
            "--type",
            "IfcDoor",
            "--limit",
            "3",
        ]));
        assert_eq!(
            limited.lines().next(),
            Some(expected.as_str()),
            "a limit of 3 does not cut 3 doors, got:\n{limited}"
        );
    }

    // Guard: a limit above the count (10 over 3 doors) cuts nothing, so the text first line stays
    // "<count> element(s)" with no "(showing ...)" part. Passes now (commands.rs:124).
    #[test]
    fn guard_search_text_unchanged_when_the_limit_is_above_the_count() {
        let dir = TempDir::new("counts-search-text-guard2");
        let (model, summary) = wide_model(&dir);
        let text = stdout_of(&run_ok(&[
            "search",
            model.as_str(),
            "--type",
            "IfcDoor",
            "--limit",
            "10",
        ]));
        let expected = format!("{} element(s)", summary.doors);
        assert_eq!(
            text.lines().next(),
            Some(expected.as_str()),
            "a limit of 10 over 3 doors cuts nothing, got:\n{text}"
        );
    }

    // Guard: the MCP `query` filter (unchanged in v0.4.2; tools.rs:300-325) counts every match, sets
    // `truncated` to count > listed, and lists 100 by default. Contract v0.4.2: "the MCP `query` filter
    // and MCP `clash` default their limit to 100; the CLI `search` and `clash` have no default limit."
    #[test]
    fn guard_mcp_query_counts_every_match_and_defaults_to_100() {
        let dir = TempDir::new("counts-mcp-query");
        let (model, summary) = wide_model(&dir);
        let cut = mcp_call(
            &model,
            "query",
            json!({"filter": {"types": ["IfcBeam"], "limit": 5}}),
        );
        assert_eq!(
            cut["count"], summary.beams,
            "MCP count is every beam, got {cut}"
        );
        assert_eq!(
            cut["truncated"], true,
            "MCP limit 5 of 120 is truncated, got {cut}"
        );
        assert_eq!(listed(&cut), 5, "MCP limit 5 lists 5, got {}", listed(&cut));

        let default = mcp_call(&model, "query", json!({"filter": {"types": ["IfcBeam"]}}));
        assert_eq!(
            default["count"], summary.beams,
            "MCP default count is every beam, got {default}"
        );
        assert_eq!(
            default["truncated"], true,
            "MCP default limit 100 of 120 is truncated, got {default}"
        );
        assert_eq!(
            listed(&default),
            100,
            "MCP default limit lists 100, got {}",
            listed(&default)
        );
    }

    // Contract v0.4.2: "The CLI `search` and the MCP `query` filter both return this page, so they cannot
    // disagree." The same filter (IfcBeam, limit 5) gives the same count, truncated flag and number of
    // listed elements through the CLI and through MCP.
    // Fails now: the CLI gives count 5 and no `truncated` key (commands.rs:117-121), while MCP gives
    // count 120 and truncated true (tools.rs:300-325).
    #[test]
    fn search_and_mcp_query_agree_on_count_and_truncated() {
        let dir = TempDir::new("counts-agree");
        let (model, _) = wide_model(&dir);
        let mcp = mcp_call(
            &model,
            "query",
            json!({"filter": {"types": ["IfcBeam"], "limit": 5}}),
        );
        let cli = search_json(&model, &["--type", "IfcBeam", "--limit", "5"]);
        assert_eq!(
            cli["count"], mcp["count"],
            "CLI count {cli} must equal MCP count {mcp}"
        );
        assert_eq!(
            cli["truncated"], mcp["truncated"],
            "CLI truncated {cli} must equal MCP truncated {mcp}"
        );
        assert_eq!(
            listed(&cli),
            listed(&mcp),
            "CLI and MCP list the same number of elements, got {} and {}",
            listed(&cli),
            listed(&mcp)
        );
    }

    // Guard: contract v0.4.2, `ClashReport`: "`total` is the number of clashes, that is every clash the
    // engine finds before `spec.limit` is applied". Here `total` is 9 with no limit, with `--limit 2` and
    // with `--limit 0` on the CLI, and through MCP `clash` with limit 2 (2 listed).
    // Passes now: `total` is `found.len()` before `take(limit)` (crates/plumb-core/src/session.rs:255-259).
    #[test]
    fn guard_clash_total_is_every_clash_before_the_limit() {
        let dir = TempDir::new("counts-clash-total");
        let (model, summary) = wide_model(&dir);
        let expected = summary.expected_duct_beam_clashes;
        assert_eq!(
            expected, 9,
            "precondition: 9 duct/beam clashes, got {expected}"
        );
        let none = clash_json(&model, &[]);
        assert_eq!(
            none["total"], expected,
            "CLI total with no limit, got {none}"
        );
        let two = clash_json(&model, &["--limit", "2"]);
        assert_eq!(
            two["total"], expected,
            "CLI total with --limit 2, got {two}"
        );
        let zero = clash_json(&model, &["--limit", "0"]);
        assert_eq!(
            zero["total"], expected,
            "CLI total with --limit 0, got {zero}"
        );

        let mcp = mcp_call(
            &model,
            "clash",
            json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "limit": 2}),
        );
        assert_eq!(
            mcp["total"], expected,
            "MCP clash total with limit 2, got {mcp}"
        );
        let clashes = mcp["clashes"].as_array().expect("clashes array").len();
        assert_eq!(
            clashes, 2,
            "MCP clash with limit 2 lists 2 clashes, got {clashes}"
        );
    }

    // Guard: "The text line `clashes: <total> (showing <listed>)` is unchanged." Passes now (commands.rs:185).
    #[test]
    fn guard_clash_text_line_unchanged() {
        let dir = TempDir::new("counts-clash-text");
        let (model, summary) = wide_model(&dir);
        let text = stdout_of(&run_ok(&[
            "clash",
            model.as_str(),
            "--a",
            "IfcDuctSegment",
            "--b",
            "IfcBeam",
            "--limit",
            "2",
        ]));
        let expected = format!(
            "clashes: {} (showing 2)",
            summary.expected_duct_beam_clashes
        );
        assert!(
            text.contains(expected.as_str()),
            "clash text must contain {expected:?}, got:\n{text}"
        );
    }

    // Contract v0.4.2, ClashReport via `clash --json`: "the `ClashReport` (limit as given, default none),
    // including `truncated` (v0.4.2)"; `truncated` is true exactly when `spec.limit` is `Some(l)` and
    // `l < total`. With total 9: `--limit 2` is truncated, no limit is not, and `--limit 9` is not.
    // Fails now: session.rs:276 always sets `truncated` to false, so `--limit 2` gives false.
    #[test]
    fn clash_json_has_truncated_set_by_the_limit() {
        let dir = TempDir::new("counts-clash-truncated");
        let (model, summary) = wide_model(&dir);
        let expected = summary.expected_duct_beam_clashes.to_string();
        let cut = clash_json(&model, &["--limit", "2"]);
        assert_eq!(
            cut["truncated"], true,
            "--limit 2 < total 9: truncated must be true, got {cut}"
        );
        let none = clash_json(&model, &[]);
        assert_eq!(
            none["truncated"], false,
            "no limit: truncated must be false, got {none}"
        );
        let equal = clash_json(&model, &["--limit", expected.as_str()]);
        assert_eq!(
            equal["truncated"], false,
            "limit equal to total {expected}: truncated must be false, got {equal}"
        );
    }

    // Contract v0.4.2, ClashReport via MCP `clash`: the same `truncated` rule as the CLI ("`truncated`
    // (v0.4.2) is `true` exactly when `spec.limit` is `Some(l)` and `l < total`, and `false` otherwise").
    // Fails now: session.rs:276 always sets `truncated` to false, so MCP limit 2 (2 < 9) gives false.
    #[test]
    fn clash_mcp_report_has_truncated() {
        let dir = TempDir::new("counts-clash-mcp");
        let (model, summary) = wide_model(&dir);
        let expected = summary.expected_duct_beam_clashes;
        let cut = mcp_call(
            &model,
            "clash",
            json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "limit": 2}),
        );
        assert_eq!(
            cut["truncated"], true,
            "MCP limit 2 < total 9: truncated must be true, got {cut}"
        );
        let all = mcp_call(
            &model,
            "clash",
            json!({"a": {"types": ["IfcDuctSegment"]}, "b": {"types": ["IfcBeam"]}, "limit": expected}),
        );
        assert_eq!(
            all["truncated"], false,
            "MCP limit equal to total {expected}: truncated must be false, got {all}"
        );
    }
}

mod revit_diag {
    //! Contract v0.4.2, plumb-cli, the `info` bullet (partial line, R4) and the R1 open error through the CLI.
    //! The boss adds `mod common;` at the top of spec_v042.rs. Fixtures are the synthetic Revit file, cut
    //! or changed in a temp file; nothing is read from the network.

    use super::common::{arg, plumb, status_of, stderr_of, stdout_of, TempDir};
    use std::path::PathBuf;

    /// The v0.4.2 line `info` prints for a partial read (contract, plumb-cli, the `info` bullet).
    const PARTIAL_LINE: &str = "partial read: the model is incomplete; the notes below say why";

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/rvt")
                .join(name),
        )
        .expect("fixture")
    }

    /// Contract (v0.4.2, plumb-cli `info` bullet): the partial line is exactly
    /// `partial read: the model is incomplete; the notes below say why` (v0.4.1 printed
    /// `partial read: some streams were not read whole`, commands.rs:58), and the note line for the
    /// BasicFileInfo that cannot be read follows it. The cut file (first 16448 bytes), source line
    /// `unknown` for version and build.
    #[test]
    fn info_of_a_partial_read_prints_the_v042_partial_line_and_its_notes() {
        let dir = TempDir::new("revit_diag_partial");
        let path = dir.file("cut.rvt");
        std::fs::write(&path, &fixture("synthetic-2024.rvt")[..16448]).expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(
            text.lines().any(|line| line == PARTIAL_LINE),
            "the partial line is missing: {text}"
        );
        assert!(
            !text.contains("some streams were not read whole"),
            "the v0.4.1 partial line is still printed: {text}"
        );
        assert!(
            text.lines().any(|line| line
                == "source: Revit unknown, build unknown, read with rvt-rs 0.29.0"),
            "the source line of the cut file: {text}"
        );
        assert!(
            text.lines().any(
                |line| line.starts_with("note: BasicFileInfo could not be read (")
                    && line.ends_with("), so the Revit version and build are unknown")
            ),
            "the BasicFileInfo note is missing: {text}"
        );
    }

    /// Contract (v0.4.2, plumb-cli `info` bullet and paragraph (c)): a partial read whose cause is an
    /// unread stream (PartAtom, entry 13, size 0xFFFFFFFF) prints the v0.4.2 partial line, and a note line
    /// that names PartAtom and says it is larger than the stream limit. v0.4.1 prints the old partial line
    /// and no note line (commands.rs:58, 60-62).
    #[test]
    fn info_of_an_unread_stream_names_the_stream_in_a_note() {
        let dir = TempDir::new("revit_diag_unread");
        let mut bytes = fixture("synthetic-2024.rvt");
        bytes[9976..9984].copy_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        let path = dir.file("partatom.rvt");
        std::fs::write(&path, &bytes).expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(
            text.lines().any(|line| line == PARTIAL_LINE),
            "the partial line is missing: {text}"
        );
        assert!(
            text.lines().any(|line| line.starts_with("note: ")
                && line.contains("PartAtom")
                && line.contains("is larger than the stream limit")),
            "no note line names PartAtom: {text}"
        );
    }

    /// Contract (v0.4.2, plumb-rvt paragraph (a) and plumb-cli `info` bullet): a build that is missing is
    /// not a partial read, so there is no partial line. The source line says `build unknown`, and the one
    /// note line is `note: BasicFileInfo has no build tag, so the build is unknown`. v0.4.1 prints the same
    /// source line but no note line (commands.rs:60-62 prints only `source.notes`, which is empty).
    #[test]
    fn info_of_a_file_without_a_build_is_complete_and_says_the_build_is_unknown() {
        let dir = TempDir::new("revit_diag_nobuild");
        let mut bytes = fixture("synthetic-2024.rvt");
        bytes[16384 + 12..16384 + 16].fill(0);
        let path = dir.file("nobuild.rvt");
        std::fs::write(&path, &bytes).expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(
            text.lines()
                .any(|line| line == "source: Revit 2024, build unknown, read with rvt-rs 0.29.0"),
            "the source line: {text}"
        );
        assert!(
            !text.contains("partial read"),
            "a missing build is not partial: {text}"
        );
        assert!(
            text.lines()
                .any(|line| line == "note: BasicFileInfo has no build tag, so the build is unknown"),
            "the no-build note line is missing: {text}"
        );
    }

    /// Contract (v0.4.2, R1 through the CLI): `info` of an empty file named `out.rvt` prints
    /// `error: cannot open '<path>': cannot read the Revit file: it is not a compound file, and not IFC
    /// text either (line 1: expected ISO-10303-21;)` on stderr, nothing on stdout, and exits 1. The prefix
    /// `cannot open '<path>': ` comes from commands.rs:26 with `{err:#}` in main.rs:222. v0.4.1 prints the
    /// STEP error alone.
    #[test]
    fn info_of_an_empty_file_named_out_rvt_prints_the_revit_read_error() {
        let dir = TempDir::new("revit_diag_empty");
        let path = dir.file("out.rvt");
        std::fs::write(&path, b"").expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 1, "stdout: {}", stdout_of(&out));
        assert!(
            stdout_of(&out).is_empty(),
            "stdout must be empty on error: {}",
            stdout_of(&out)
        );
        assert_eq!(
            stderr_of(&out).trim_end(),
            format!(
                "error: cannot open '{}': cannot read the Revit file: it is not a compound file, and not IFC text either (line 1: expected ISO-10303-21;)",
                arg(&path)
            ),
            "the error line of an empty out.rvt"
        );
    }

    /// Guard (v0.4.1 and v0.4.2): the whole fixture prints no partial line and no note line.
    #[test]
    fn guard_info_of_the_whole_fixture_has_no_partial_line_and_no_note() {
        let dir = TempDir::new("revit_diag_guard");
        let path = dir.file("synthetic-2024.rvt");
        std::fs::write(&path, fixture("synthetic-2024.rvt")).expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(!text.contains("partial read"), "{text}");
        assert!(
            !text.lines().any(|line| line.starts_with("note: ")),
            "{text}"
        );
    }

    /// Guard (v0.4 rule, kept by v0.4.2): IFC text under a Revit name is read as IFC, so `info` prints no
    /// `source:` line and succeeds.
    #[test]
    fn guard_info_of_ifc_text_named_rvt_reads_it_as_ifc() {
        let dir = TempDir::new("revit_diag_guard_ifc");
        let path = dir.file("model.rvt");
        std::fs::write(&path, fixture("synthetic-2024.ifc")).expect("write");
        let out = plumb(["info", &arg(&path)]);
        assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(
            !text.lines().any(|line| line.starts_with("source: ")),
            "IFC text has no source line: {text}"
        );
    }
}
