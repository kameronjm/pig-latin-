//! Black-box acceptance tests for the `plumb` binary (contract v0.3, plumb-cli section).
//!
//! Every test runs the real binary. Only `--json` output, exit statuses, files written and the
//! documented `error:` stderr prefix are asserted; free-form text output is never checked.
//! Expected numbers come from `plumb_gen::generate`. Bench timings are never asserted.

use plumb_gen::{generate, GenOptions, GenSummary};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Builds a `Vec<String>` argument list from any values with `Display`.
macro_rules! args {
    ($($x:expr),* $(,)?) => {
        vec![$(($x).to_string()),*]
    };
}

/// A private temporary directory, unique per test name and process, removed on drop.
struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(test: &str) -> TestDir {
        let path =
            std::env::temp_dir().join(format!("plumb_spec_b_{}_{}", test, std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create test directory");
        TestDir { path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// A generated model written to disk, with its text and summary.
struct Model {
    path: PathBuf,
    text: String,
    summary: GenSummary,
}

/// Two storeys, 3 x 2 bays, default ducts (2 per storey, clashing even ones): 2 * 1 * 2 = 4 clashes.
fn small_opts() -> GenOptions {
    GenOptions {
        storeys: 2,
        bays_x: 3,
        bays_y: 2,
        ..GenOptions::default()
    }
}

fn write_model(dir: &TestDir, name: &str, opts: &GenOptions) -> Model {
    let (text, summary) = generate(opts);
    let path = dir.file(name);
    fs::write(&path, &text).expect("write model");
    Model {
        path,
        text,
        summary,
    }
}

fn run(args: Vec<String>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(&args)
        .output()
        .expect("run plumb binary")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("process exit code")
}

fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn assert_ok(out: &Output) {
    assert_eq!(code(out), 0, "expected exit 0, stderr: {}", stderr_of(out));
}

fn assert_error(out: &Output) {
    assert_eq!(code(out), 1, "expected exit 1, stderr: {}", stderr_of(out));
    assert!(
        stderr_of(out).starts_with("error:"),
        "stderr must start with `error:`, got: {}",
        stderr_of(out)
    );
}

/// Asserts success and parses stdout as exactly one compact JSON document followed by a newline.
fn json_stdout(out: &Output) -> Value {
    assert_ok(out);
    let text = String::from_utf8(out.stdout.clone()).expect("utf-8 stdout");
    assert!(text.ends_with('\n'), "stdout must end with a newline");
    assert_eq!(
        text.lines().count(),
        1,
        "stdout must be a single JSON line: {text}"
    );
    serde_json::from_str(text.trim_end()).expect("stdout is a JSON document")
}

fn info(path: &Path) -> Value {
    json_stdout(&run(args!["info", path.display(), "--json"]))
}

fn search(path: &Path, extra: &[&str]) -> Value {
    let mut a = args!["search", path.display()];
    a.extend(extra.iter().map(|s| s.to_string()));
    a.push("--json".to_string());
    json_stdout(&run(a))
}

fn count(v: &Value) -> u64 {
    v["count"].as_u64().expect("count field")
}

fn element_ids(v: &Value) -> Vec<u64> {
    v["elements"]
        .as_array()
        .expect("elements array")
        .iter()
        .map(|e| e["id"].as_u64().expect("element id"))
        .collect()
}

/// Elements counted by `info` and `search`: openings are not elements, spatial entries are not either.
fn element_total(s: &GenSummary) -> usize {
    s.columns + s.beams + s.slabs + s.walls + s.doors + s.ducts
}

/// Entity id and GlobalId of the first entity of IFC type `ty` in generated text.
fn first_entity(text: &str, ty: &str) -> (u64, String) {
    let needle = format!("={}(", ty);
    let line = text
        .lines()
        .find(|l| l.contains(&needle))
        .unwrap_or_else(|| panic!("no {ty} in generated model"));
    let id = line
        .split('=')
        .next()
        .expect("entity id")
        .trim_start_matches('#')
        .parse::<u64>()
        .expect("numeric entity id");
    let start = line.find("('").expect("GlobalId quote") + 2;
    let end = start + line[start..].find('\'').expect("GlobalId end quote");
    (id, line[start..end].to_string())
}

/// Number of STEP data lines (`#n=...`) in a file text.
fn data_lines(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with('#')).count()
}

/// Count of a canonical type in the `counts_by_type` array of an info document.
fn type_count(v: &Value, ty: &str) -> Option<u64> {
    v["counts_by_type"]
        .as_array()
        .expect("counts_by_type array")
        .iter()
        .find(|p| p[0].as_str() == Some(ty))
        .map(|p| p[1].as_u64().expect("type count"))
}

/// Checks a `gen --json` document against a `GenSummary`: exactly its nine fields.
fn check_gen_summary(v: &Value, s: &GenSummary) {
    let fields = [
        ("storeys", s.storeys),
        ("columns", s.columns),
        ("beams", s.beams),
        ("slabs", s.slabs),
        ("walls", s.walls),
        ("doors", s.doors),
        ("ducts", s.ducts),
        ("expected_duct_beam_clashes", s.expected_duct_beam_clashes),
        ("entities", s.entities),
    ];
    assert_eq!(
        v.as_object().expect("gen summary object").len(),
        fields.len(),
        "gen summary holds exactly the GenSummary fields: {v}"
    );
    for (key, n) in fields {
        assert_eq!(v[key].as_u64(), Some(n as u64), "gen summary field `{key}`");
    }
}

/// Width and height from the IHDR chunk of a PNG, checking the signature first.
fn png_dims(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() >= 24, "PNG too short: {} bytes", bytes.len());
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "PNG signature"
    );
    assert_eq!(&bytes[12..16], b"IHDR", "first chunk must be IHDR");
    let w = u32::from_be_bytes(bytes[16..20].try_into().expect("width bytes"));
    let h = u32::from_be_bytes(bytes[20..24].try_into().expect("height bytes"));
    (w, h)
}

fn render_png(model: &Path, out: &Path, extra: &[&str]) -> Vec<u8> {
    let mut a = args!["render", model.display(), "-o", out.display()];
    a.extend(extra.iter().map(|s| s.to_string()));
    assert_ok(&run(a));
    fs::read(out).expect("render wrote the PNG file")
}

fn write_text(dir: &TestDir, name: &str, body: &str) -> PathBuf {
    let p = dir.file(name);
    fs::write(&p, body).expect("write helper file");
    p
}

fn edit_json(model: &Path, ops: &Path, out: &Path) -> Value {
    json_stdout(&run(args![
        "edit",
        model.display(),
        "--ops",
        ops.display(),
        "-o",
        out.display(),
        "--json"
    ]))
}

/// Runs `plumb mcp` with the given requests written to stdin, returns one value per output line.
fn mcp(model: &Path, requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .arg("mcp")
        .arg(model)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb mcp");
    {
        let mut stdin = child.stdin.take().expect("child stdin");
        for r in requests {
            writeln!(stdin, "{}", r).expect("write request");
        }
    }
    let out = child.wait_with_output().expect("wait for plumb mcp");
    assert_ok(&out);
    String::from_utf8(out.stdout)
        .expect("utf-8 stdout")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("JSON-RPC response line"))
        .collect()
}

fn tool_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments}})
}

/// The JSON document inside the first text item of a tool result.
fn tool_text(resp: &Value) -> Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("first text item");
    serde_json::from_str(text).expect("tool text is JSON")
}

/// Standard base64 decoder for the image items of MCP results (padding is skipped).
fn b64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

// ---------------------------------------------------------------- version

#[test]
fn version_flag_prints_plumb_version() {
    let out = run(args!["--version"]);
    assert_ok(&out);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("plumb ", env!("CARGO_PKG_VERSION"))
    );
}

// ---------------------------------------------------------------- info

#[test]
fn info_json_matches_generated_model() {
    let dir = TestDir::new("info_matches");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let s = &m.summary;
    let v = info(&m.path);
    assert_eq!(v["entities"].as_u64(), Some(s.entities as u64), "entities");
    assert_eq!(
        v["elements"].as_u64(),
        Some(element_total(s) as u64),
        "elements"
    );
    // Site, building and the storeys are spatial; the project is not in the spatial type table.
    assert_eq!(v["spatial"].as_u64(), Some(s.storeys as u64 + 2), "spatial");
    assert!(
        v["schema"].as_str().unwrap_or("").contains("IFC4"),
        "schema"
    );
    assert_eq!(
        v["storeys"].as_array().map(Vec::len),
        Some(s.storeys),
        "storey list length"
    );
    assert_eq!(v["undo_depth"].as_u64(), Some(0));
    assert_eq!(v["redo_depth"].as_u64(), Some(0));
    assert!(
        v["path"].as_str().unwrap_or("").ends_with("m.ifc"),
        "path names the opened file"
    );
    assert!(!v["bounds"].is_null(), "a model with elements has bounds");
}

#[test]
fn info_json_counts_by_type_match_generated_counts() {
    let dir = TestDir::new("info_by_type");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let s = &m.summary;
    let v = info(&m.path);
    assert_eq!(type_count(&v, "IfcColumn"), Some(s.columns as u64));
    assert_eq!(type_count(&v, "IfcBeam"), Some(s.beams as u64));
    assert_eq!(type_count(&v, "IfcSlab"), Some(s.slabs as u64));
    assert_eq!(type_count(&v, "IfcWall"), Some(s.walls as u64));
    assert_eq!(type_count(&v, "IfcDoor"), Some(s.doors as u64));
    assert_eq!(type_count(&v, "IfcDuctSegment"), Some(s.ducts as u64));
    assert_eq!(
        type_count(&v, "IfcOpeningElement"),
        None,
        "openings are not elements"
    );
}

#[test]
fn info_json_storeys_are_in_metres_for_a_model_in_millimetres() {
    let dir = TestDir::new("info_mm");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = info(&m.path);
    assert!((v["length_unit_scale"].as_f64().expect("scale") - 0.001).abs() < 1e-12);
    let storeys = v["storeys"].as_array().expect("storeys");
    assert_eq!(storeys[0]["name"].as_str(), Some("Level 1"));
    assert_eq!(storeys[1]["name"].as_str(), Some("Level 2"));
    assert!(storeys[0]["elevation"].as_f64().expect("elevation").abs() < 1e-9);
    // Elevations are in metres, as everything else that plumb gives (v0.5.0).
    assert!((storeys[1]["elevation"].as_f64().expect("elevation") - 3.5).abs() < 1e-9);
}

#[test]
fn info_json_reports_metres_when_generated_in_metres() {
    let dir = TestDir::new("info_metres");
    let opts = GenOptions {
        millimetres: false,
        ..small_opts()
    };
    let m = write_model(&dir, "m.ifc", &opts);
    let v = info(&m.path);
    assert!((v["length_unit_scale"].as_f64().expect("scale") - 1.0).abs() < 1e-12);
    let storeys = v["storeys"].as_array().expect("storeys");
    assert!((storeys[1]["elevation"].as_f64().expect("elevation") - 3.5).abs() < 1e-9);
}

// ---------------------------------------------------------------- search

#[test]
fn search_json_without_filters_lists_every_element_in_id_order() {
    let dir = TestDir::new("search_all");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &[]);
    // Elements plus the spatial entries: one site, one building and one storey per level.
    let spatial = 2 + m.summary.storeys;
    assert_eq!(count(&v), (element_total(&m.summary) + spatial) as u64);
    let ids = element_ids(&v);
    assert_eq!(ids.len() as u64, count(&v));
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "ids ascending");
    for row in v["elements"].as_array().expect("elements") {
        for key in ["id", "global_id", "ifc_type", "name", "storey"] {
            assert!(row.get(key).is_some(), "row has `{key}`");
        }
        assert_eq!(row["global_id"].as_str().map(str::len), Some(22));
    }
}

#[test]
fn search_type_filter_counts_one_type() {
    let dir = TestDir::new("search_type");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--type", "IfcBeam"]);
    assert_eq!(count(&v), m.summary.beams as u64);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["ifc_type"].as_str(), Some("IfcBeam"));
    }
}

#[test]
fn search_repeated_type_filters_take_the_union() {
    let dir = TestDir::new("search_union");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--type", "IfcBeam", "--type", "IfcColumn"]);
    assert_eq!(count(&v), (m.summary.beams + m.summary.columns) as u64);
}

#[test]
fn search_type_names_are_case_insensitive_and_follow_groups() {
    let dir = TestDir::new("search_group");
    let m = write_model(&dir, "m.ifc", &small_opts());
    // IFCFLOWSEGMENT covers IFCDUCTSEGMENT.
    let v = search(&m.path, &["--type", "ifcflowsegment"]);
    assert_eq!(count(&v), m.summary.ducts as u64);
}

#[test]
fn search_name_is_case_insensitive_substring() {
    let dir = TestDir::new("search_name");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--name", "DUCT"]);
    assert_eq!(count(&v), m.summary.ducts as u64);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["ifc_type"].as_str(), Some("IfcDuctSegment"));
    }
}

#[test]
fn search_storey_filter_returns_only_that_storey() {
    let dir = TestDir::new("search_storey");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let per_storey = (element_total(&m.summary) / m.summary.storeys) as u64;
    let v = search(&m.path, &["--storey", "Level 2"]);
    // The storey entry itself matches too: a storey's own storey is itself.
    assert_eq!(count(&v), per_storey + 1);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["storey"].as_str(), Some("Level 2"));
    }
}

#[test]
fn search_guid_filter_finds_exact_elements() {
    let dir = TestDir::new("search_guid");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (beam, gid) = first_entity(&m.text, "IFCBEAM");
    let one = search(&m.path, &["--guid", &gid]);
    assert_eq!(count(&one), 1);
    assert_eq!(element_ids(&one), vec![beam]);
    assert_eq!(one["elements"][0]["global_id"].as_str(), Some(gid.as_str()));

    let (column, gid2) = first_entity(&m.text, "IFCCOLUMN");
    let two = search(&m.path, &["--guid", &gid, "--guid", &gid2]);
    assert_eq!(count(&two), 2);
    let mut ids = element_ids(&two);
    ids.sort_unstable();
    let mut expected = vec![beam, column];
    expected.sort_unstable();
    assert_eq!(ids, expected);
}

#[test]
fn search_property_filter_with_pset_matches_boolean_value() {
    let dir = TestDir::new("search_prop_pset");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--prop", "Pset_WallCommon.IsExternal=true"]);
    assert_eq!(count(&v), m.summary.walls as u64);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["ifc_type"].as_str(), Some("IfcWall"));
    }
    let none = search(&m.path, &["--prop", "Pset_WallCommon.IsExternal=false"]);
    assert_eq!(count(&none), 0);
}

#[test]
fn search_property_filter_without_pset_matches_text_value() {
    let dir = TestDir::new("search_prop_bare");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--prop", "FireRating=60"]);
    assert_eq!(count(&v), m.summary.walls as u64);
    let duct = search(&m.path, &["--prop", "Reference=DUCT-L2-2"]);
    assert_eq!(count(&duct), 1);
    assert_eq!(duct["elements"][0]["name"].as_str(), Some("Duct L2-2"));
}

#[test]
fn search_limit_keeps_the_first_matches_in_id_order() {
    let dir = TestDir::new("search_limit");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let all = element_ids(&search(&m.path, &[]));
    let limited = search(&m.path, &["--limit", "2"]);
    assert_eq!(element_ids(&limited), all[..2].to_vec());
}

#[test]
fn search_filters_combine_with_and() {
    let dir = TestDir::new("search_combined");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--type", "IfcBeam", "--name", "B-L2"]);
    assert_eq!(count(&v), (m.summary.beams / m.summary.storeys) as u64);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["ifc_type"].as_str(), Some("IfcBeam"));
        assert_eq!(row["storey"].as_str(), Some("Level 2"));
    }
}

#[test]
fn search_with_no_match_gives_zero_and_empty_list() {
    let dir = TestDir::new("search_none");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = search(&m.path, &["--type", "IfcPipeSegment"]);
    assert_eq!(count(&v), 0);
    assert_eq!(v["elements"].as_array().map(Vec::len), Some(0));
}

// ---------------------------------------------------------------- clash

#[test]
fn clash_json_total_equals_expected_duct_beam_clashes() {
    let dir = TestDir::new("clash_total");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let expected = m.summary.expected_duct_beam_clashes as u64;
    assert!(expected > 0, "test model must clash");
    let v = json_stdout(&run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--json"
    ]));
    assert_eq!(v["total"].as_u64(), Some(expected));
    assert_eq!(v["set_a"].as_u64(), Some(m.summary.ducts as u64));
    assert_eq!(v["set_b"].as_u64(), Some(m.summary.beams as u64));
    assert_eq!(
        v["clashes"].as_array().map(Vec::len).map(|n| n as u64),
        Some(expected)
    );
}

#[test]
fn clash_json_limit_truncates_rows_but_not_total() {
    let dir = TestDir::new("clash_limit");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let expected = m.summary.expected_duct_beam_clashes as u64;
    let v = json_stdout(&run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--limit",
        "1",
        "--json"
    ]));
    assert_eq!(v["total"].as_u64(), Some(expected));
    assert_eq!(v["clashes"].as_array().map(Vec::len), Some(1));
}

#[test]
fn clash_json_rows_name_duct_and_beam_elements() {
    let dir = TestDir::new("clash_rows");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = json_stdout(&run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--json"
    ]));
    let rows = v["clashes"].as_array().expect("clashes");
    assert!(!rows.is_empty());
    for row in rows {
        assert_eq!(row["a"]["ifc_type"].as_str(), Some("IfcDuctSegment"));
        assert_eq!(row["b"]["ifc_type"].as_str(), Some("IfcBeam"));
        assert!(row["distance"].is_number(), "distance is a number");
        assert_eq!(
            row["point"].as_array().map(Vec::len),
            Some(3),
            "point has 3 coordinates"
        );
    }
}

#[test]
fn clash_comma_separated_lists_widen_the_first_set() {
    let dir = TestDir::new("clash_lists");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = json_stdout(&run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment,IfcDoor",
        "--b",
        "IfcBeam",
        "--json"
    ]));
    assert_eq!(
        v["set_a"].as_u64(),
        Some((m.summary.ducts + m.summary.doors) as u64)
    );
    assert_eq!(
        v["total"].as_u64(),
        Some(m.summary.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_fail_on_clash_exits_2_after_printing_the_report() {
    let dir = TestDir::new("clash_fail_yes");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let out = run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
        "--json"
    ]);
    assert_eq!(
        code(&out),
        2,
        "clashes must give exit status 2, stderr: {}",
        stderr_of(&out)
    );
    let text = String::from_utf8(out.stdout).expect("utf-8");
    let v: Value = serde_json::from_str(text.trim_end()).expect("report still printed");
    assert_eq!(
        v["total"].as_u64(),
        Some(m.summary.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_fail_on_clash_exits_0_when_there_are_no_clashes() {
    let dir = TestDir::new("clash_fail_no");
    let opts = GenOptions {
        clash_ducts: false,
        ..small_opts()
    };
    let m = write_model(&dir, "m.ifc", &opts);
    assert_eq!(m.summary.expected_duct_beam_clashes, 0);
    let out = run(args![
        "clash",
        m.path.display(),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
        "--json"
    ]);
    assert_ok(&out);
    let text = String::from_utf8(out.stdout).expect("utf-8");
    let v: Value = serde_json::from_str(text.trim_end()).expect("report");
    assert_eq!(v["total"].as_u64(), Some(0));
}

// ---------------------------------------------------------------- render

#[test]
fn render_writes_png_of_default_size() {
    let dir = TestDir::new("render_default");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let bytes = render_png(&m.path, &dir.file("out.png"), &[]);
    assert_eq!(png_dims(&bytes), (800, 600));
}

#[test]
fn render_png_size_matches_requested_width_and_height() {
    let dir = TestDir::new("render_size");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let bytes = render_png(
        &m.path,
        &dir.file("out.png"),
        &["--width", "320", "--height", "240"],
    );
    assert_eq!(png_dims(&bytes), (320, 240));
}

#[test]
fn render_every_view_produces_requested_size() {
    let dir = TestDir::new("render_views");
    let m = write_model(&dir, "m.ifc", &small_opts());
    for view in ["top", "front", "right", "iso"] {
        let bytes = render_png(
            &m.path,
            &dir.file(&format!("{view}.png")),
            &["--view", view, "--width", "160", "--height", "120"],
        );
        assert_eq!(png_dims(&bytes), (160, 120), "view {view}");
    }
}

#[test]
fn render_highlight_and_focus_accept_global_ids_and_numeric_ids() {
    let dir = TestDir::new("render_refs");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (beam, gid) = first_entity(&m.text, "IFCBEAM");
    let (column, _) = first_entity(&m.text, "IFCCOLUMN");
    let bytes = render_png(
        &m.path,
        &dir.file("out.png"),
        &[
            "--width",
            "320",
            "--height",
            "240",
            "--highlight",
            &gid,
            "--highlight",
            &format!("#{beam}"),
            "--focus",
            &format!("{column}"),
        ],
    );
    assert_eq!(png_dims(&bytes), (320, 240));
}

#[test]
fn render_is_deterministic_for_identical_arguments() {
    let dir = TestDir::new("render_det");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let a = render_png(
        &m.path,
        &dir.file("a.png"),
        &["--width", "200", "--height", "150"],
    );
    let b = render_png(
        &m.path,
        &dir.file("b.png"),
        &["--width", "200", "--height", "150"],
    );
    assert!(a == b, "same inputs must give identical pixels");
}

#[test]
fn render_unknown_element_reference_is_an_error() {
    let dir = TestDir::new("render_bad_ref");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let out = run(args![
        "render",
        m.path.display(),
        "-o",
        dir.file("out.png").display(),
        "--highlight",
        "#999999"
    ]);
    assert_error(&out);
}

#[test]
fn render_zero_width_is_an_error() {
    let dir = TestDir::new("render_zero");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let out = run(args![
        "render",
        m.path.display(),
        "-o",
        dir.file("out.png").display(),
        "--width",
        "0"
    ]);
    assert_error(&out);
}

// ---------------------------------------------------------------- edit

#[test]
fn edit_applies_ops_file_and_output_reads_back_with_info() {
    let dir = TestDir::new("edit_roundtrip");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (column, _) = first_entity(&m.text, "IFCCOLUMN");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(r#"[{{"op":"set_name","id":{column},"value":"Renamed"}}]"#),
    );
    let out_path = dir.file("out.ifc");
    let v = edit_json(&m.path, &ops, &out_path);
    assert!(v["changeset"].is_object(), "changeset object");

    let before = info(&m.path);
    let after = info(&out_path);
    assert_eq!(
        after["entities"], before["entities"],
        "same entity count after rename"
    );
    assert_eq!(after["elements"], before["elements"]);

    let found = search(&out_path, &["--name", "Renamed"]);
    assert_eq!(count(&found), 1);
    assert_eq!(element_ids(&found), vec![column]);
}

#[test]
fn edit_json_reports_changeset_and_saved_entity_count() {
    let dir = TestDir::new("edit_json");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (column, _) = first_entity(&m.text, "IFCCOLUMN");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(r#"[{{"op":"set_name","id":{column},"value":"Renamed"}}]"#),
    );
    let out_path = dir.file("out.ifc");
    let v = edit_json(&m.path, &ops, &out_path);
    assert_eq!(v["changeset"]["modified"], json!([column]));
    assert_eq!(v["changeset"]["added"], json!([]));
    assert_eq!(v["changeset"]["removed"], json!([]));
    let saved = fs::read_to_string(&out_path).expect("output file");
    assert_eq!(v["entities"].as_u64(), Some(data_lines(&saved) as u64));
    assert_eq!(v["entities"].as_u64(), Some(m.summary.entities as u64));
}

#[test]
fn edit_set_property_updates_an_existing_value() {
    let dir = TestDir::new("edit_setprop");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (wall, _) = first_entity(&m.text, "IFCWALL");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(
            r#"[{{"op":"set_property","id":{wall},"pset":"Pset_WallCommon","name":"FireRating","value":"90"}}]"#
        ),
    );
    let out_path = dir.file("out.ifc");
    edit_json(&m.path, &ops, &out_path);
    let hit = search(&out_path, &["--prop", "Pset_WallCommon.FireRating=90"]);
    assert_eq!(count(&hit), 1);
    assert_eq!(element_ids(&hit), vec![wall]);
    let rest = search(&out_path, &["--prop", "FireRating=60"]);
    assert_eq!(
        count(&rest),
        (m.summary.walls - 1) as u64,
        "other walls keep their value"
    );
}

#[test]
fn edit_set_property_creates_typed_values_on_a_new_set() {
    let dir = TestDir::new("edit_newpset");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (beam, _) = first_entity(&m.text, "IFCBEAM");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(
            r#"[{{"op":"set_property","id":{beam},"pset":"Pset_Custom","name":"Count","value":3}},
                {{"op":"set_property","id":{beam},"pset":"Pset_Custom","name":"Flag","value":true}}]"#
        ),
    );
    let out_path = dir.file("out.ifc");
    edit_json(&m.path, &ops, &out_path);
    let count_hit = search(&out_path, &["--prop", "Pset_Custom.Count=3"]);
    assert_eq!(element_ids(&count_hit), vec![beam]);
    let flag_hit = search(&out_path, &["--prop", "Pset_Custom.Flag=true"]);
    assert_eq!(element_ids(&flag_hit), vec![beam]);
}

#[test]
fn edit_remove_property_takes_the_value_away() {
    let dir = TestDir::new("edit_rmprop");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (wall, _) = first_entity(&m.text, "IFCWALL");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(
            r#"[{{"op":"remove_property","id":{wall},"pset":"Pset_WallCommon","name":"FireRating"}}]"#
        ),
    );
    let out_path = dir.file("out.ifc");
    edit_json(&m.path, &ops, &out_path);
    let v = search(&out_path, &["--prop", "FireRating=60"]);
    assert_eq!(count(&v), (m.summary.walls - 1) as u64);
}

#[test]
fn edit_move_changes_model_bounds() {
    let dir = TestDir::new("edit_move");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (slab, _) = first_entity(&m.text, "IFCSLAB");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(r#"[{{"op":"move","id":{slab},"delta":[10.0,0.0,0.0]}}]"#),
    );
    let out_path = dir.file("out.ifc");
    let v = edit_json(&m.path, &ops, &out_path);
    assert!(!v["changeset"]["modified"]
        .as_array()
        .expect("modified")
        .is_empty());
    let before = info(&m.path);
    let after = info(&out_path);
    assert_ne!(
        before["bounds"], after["bounds"],
        "moving a slab 10 m in x changes the bounds"
    );
    assert_eq!(after["elements"], before["elements"]);
}

#[test]
fn edit_delete_removes_the_element() {
    let dir = TestDir::new("edit_delete");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (column, _) = first_entity(&m.text, "IFCCOLUMN");
    let ops = write_text(
        &dir,
        "ops.json",
        &format!(r#"[{{"op":"delete","id":{column}}}]"#),
    );
    let out_path = dir.file("out.ifc");
    let v = edit_json(&m.path, &ops, &out_path);
    assert!(
        v["changeset"]["removed"]
            .as_array()
            .expect("removed")
            .contains(&json!(column)),
        "removed list names the deleted column"
    );
    let after = info(&out_path);
    assert_eq!(
        after["elements"].as_u64(),
        Some((element_total(&m.summary) - 1) as u64)
    );
    let cols = search(&out_path, &["--type", "IfcColumn"]);
    assert_eq!(count(&cols), (m.summary.columns - 1) as u64);
}

#[test]
fn edit_empty_ops_array_changes_nothing() {
    let dir = TestDir::new("edit_empty");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let ops = write_text(&dir, "ops.json", "[]");
    let out_path = dir.file("out.ifc");
    let v = edit_json(&m.path, &ops, &out_path);
    assert_eq!(v["changeset"]["added"], json!([]));
    assert_eq!(v["changeset"]["modified"], json!([]));
    assert_eq!(v["changeset"]["removed"], json!([]));
    assert_eq!(v["entities"].as_u64(), Some(m.summary.entities as u64));
}

#[test]
fn edit_rejects_unknown_ids_and_malformed_ops() {
    let dir = TestDir::new("edit_bad");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let bodies = [
        r#"[{"op":"set_name","id":999999,"value":"x"}]"#,
        r#"[{"op":"set_name","id":"#,
        r#"[{"op":"explode","id":1}]"#,
        r#"{"op":"set_name","id":1,"value":"x"}"#,
    ];
    for (i, body) in bodies.iter().enumerate() {
        let ops = write_text(&dir, &format!("ops{i}.json"), body);
        let out = run(args![
            "edit",
            m.path.display(),
            "--ops",
            ops.display(),
            "-o",
            dir.file(&format!("out{i}.ifc")).display()
        ]);
        assert_error(&out);
    }
}

// ---------------------------------------------------------------- gen

#[test]
fn gen_default_writes_generate_output_and_matching_json_summary() {
    let dir = TestDir::new("gen_default");
    let out_path = dir.file("g.ifc");
    let v = json_stdout(&run(args!["gen", "-o", out_path.display(), "--json"]));
    let (text, s) = generate(&GenOptions::default());
    check_gen_summary(&v, &s);
    assert_eq!(fs::read_to_string(&out_path).expect("gen output"), text);
    assert_eq!(v["entities"].as_u64(), Some(data_lines(&text) as u64));
}

#[test]
fn gen_with_options_matches_plumb_gen_summary() {
    let dir = TestDir::new("gen_options");
    let out_path = dir.file("g.ifc");
    let v = json_stdout(&run(args![
        "gen",
        "-o",
        out_path.display(),
        "--storeys",
        "2",
        "--bays-x",
        "3",
        "--bays-y",
        "2",
        "--bay-size",
        "5.5",
        "--storey-height",
        "3.2",
        "--ducts",
        "3",
        "--no-clash-ducts",
        "--metres",
        "--seed",
        "7",
        "--json"
    ]));
    let opts = GenOptions {
        storeys: 2,
        bays_x: 3,
        bays_y: 2,
        bay_size: 5.5,
        storey_height: 3.2,
        ducts_per_storey: 3,
        clash_ducts: false,
        millimetres: false,
        seed: 7,
    };
    let (text, s) = generate(&opts);
    check_gen_summary(&v, &s);
    assert_eq!(s.expected_duct_beam_clashes, 0);
    assert_eq!(fs::read_to_string(&out_path).expect("gen output"), text);

    let info_v = info(&out_path);
    assert!((info_v["length_unit_scale"].as_f64().expect("scale") - 1.0).abs() < 1e-12);
    let storeys = info_v["storeys"].as_array().expect("storeys");
    assert!((storeys[1]["elevation"].as_f64().expect("elevation") - 3.2).abs() < 1e-9);
}

#[test]
fn gen_is_deterministic_and_seed_changes_global_ids() {
    let dir = TestDir::new("gen_det");
    let a = dir.file("a.ifc");
    let b = dir.file("b.ifc");
    let c = dir.file("c.ifc");
    assert_ok(&run(args!["gen", "-o", a.display()]));
    assert_ok(&run(args!["gen", "-o", b.display()]));
    assert_ok(&run(args!["gen", "-o", c.display(), "--seed", "2"]));
    let ta = fs::read(&a).expect("a");
    assert!(ta == fs::read(&b).expect("b"), "same options, same bytes");
    assert!(
        ta != fs::read(&c).expect("c"),
        "another seed gives other GlobalIds"
    );
}

// ---------------------------------------------------------------- mcp

#[test]
fn mcp_initialize_negotiates_version_and_lists_four_tools() {
    let dir = TestDir::new("mcp_init");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let responses = mcp(
        &m.path,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                              "clientInfo": {"name": "spec-b", "version": "0"}}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        ],
    );
    assert_eq!(responses.len(), 2, "the notification gets no response");
    let init = &responses[0];
    assert_eq!(init["id"].as_u64(), Some(1));
    assert_eq!(
        init["result"]["protocolVersion"].as_str(),
        Some("2025-11-25")
    );
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert_eq!(init["result"]["serverInfo"]["name"].as_str(), Some("plumb"));
    assert_eq!(
        init["result"]["serverInfo"]["version"].as_str(),
        Some(env!("CARGO_PKG_VERSION"))
    );

    let list = &responses[1];
    assert_eq!(list["id"].as_u64(), Some(2));
    let mut names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    names.sort_unstable();
    assert_eq!(names, vec!["clash", "edit", "open", "query", "render"]);
}

#[test]
fn mcp_initialize_echoes_supported_and_falls_back_for_unknown_versions() {
    let dir = TestDir::new("mcp_versions");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let responses = mcp(
        &m.path,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": "2024-11-05", "capabilities": {}}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
                   "params": {"protocolVersion": "1999-01-01", "capabilities": {}}}),
        ],
    );
    assert_eq!(
        responses[0]["result"]["protocolVersion"].as_str(),
        Some("2024-11-05")
    );
    assert_eq!(
        responses[1]["result"]["protocolVersion"].as_str(),
        Some("2025-11-25")
    );
}

#[test]
fn mcp_query_tool_answers_model_summary_and_filters() {
    let dir = TestDir::new("mcp_query");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let responses = mcp(
        &m.path,
        &[
            tool_call(1, "query", json!({})),
            tool_call(2, "query", json!({"filter": {"types": ["IfcBeam"]}})),
        ],
    );
    let summary = tool_text(&responses[0]);
    assert_eq!(
        summary["elements"].as_u64(),
        Some(element_total(&m.summary) as u64)
    );
    assert_eq!(
        summary["entities"].as_u64(),
        Some(m.summary.entities as u64)
    );
    assert_eq!(responses[0]["result"]["isError"].as_bool(), Some(false));

    let beams = tool_text(&responses[1]);
    assert_eq!(beams["count"].as_u64(), Some(m.summary.beams as u64));
}

#[test]
fn mcp_query_element_details_and_tool_errors() {
    let dir = TestDir::new("mcp_query_err");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (beam, gid) = first_entity(&m.text, "IFCBEAM");
    let responses = mcp(
        &m.path,
        &[
            tool_call(1, "query", json!({"element": format!("#{beam}")})),
            tool_call(2, "query", json!({"element": "#999999"})),
            tool_call(
                3,
                "query",
                json!({"element": format!("#{beam}"), "filter": {}}),
            ),
            json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}),
        ],
    );
    let details = tool_text(&responses[0]);
    assert_eq!(details["global_id"].as_str(), Some(gid.as_str()));
    assert_eq!(details["ifc_type"].as_str(), Some("IfcBeam"));
    assert_eq!(responses[1]["result"]["isError"].as_bool(), Some(true));
    assert_eq!(
        responses[2]["result"]["isError"].as_bool(),
        Some(true),
        "element and filter together"
    );
    assert_eq!(
        responses[3]["result"],
        json!({}),
        "ping answers an empty object"
    );
}

#[test]
fn mcp_protocol_errors_use_json_rpc_codes() {
    let dir = TestDir::new("mcp_errors");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let out = mcp(
        &m.path,
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "nope"}}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {}}),
        ],
    );
    assert_eq!(out[0]["error"]["code"].as_i64(), Some(-32601));
    assert_eq!(out[0]["id"].as_u64(), Some(1));
    assert_eq!(out[1]["error"]["code"].as_i64(), Some(-32602));
    assert_eq!(out[2]["error"]["code"].as_i64(), Some(-32602));
}

#[test]
fn mcp_invalid_json_line_gets_parse_error_with_null_id() {
    let dir = TestDir::new("mcp_parse");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .arg("mcp")
        .arg(&m.path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb mcp");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        writeln!(stdin, "{{not json").expect("write");
    }
    let out = child.wait_with_output().expect("wait");
    assert_ok(&out);
    let line = String::from_utf8(out.stdout).expect("utf-8");
    let v: Value = serde_json::from_str(line.trim()).expect("one response line");
    assert_eq!(v["error"]["code"].as_i64(), Some(-32700));
    assert!(v["id"].is_null());
}

#[test]
fn mcp_edit_tool_previews_and_undoes() {
    let dir = TestDir::new("mcp_edit");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let (column, _) = first_entity(&m.text, "IFCCOLUMN");
    let responses = mcp(
        &m.path,
        &[
            tool_call(
                1,
                "edit",
                json!({"ops": [{"op": "set_name", "id": column, "value": "Previewed"}], "preview": true}),
            ),
            tool_call(2, "edit", json!({"undo": true, "preview": false})),
        ],
    );
    let content = responses[0]["result"]["content"]
        .as_array()
        .expect("content");
    assert_eq!(content.len(), 2, "preview adds an image item");
    assert_eq!(content[1]["type"].as_str(), Some("image"));
    assert_eq!(content[1]["mimeType"].as_str(), Some("image/png"));
    let png = b64_decode(content[1]["data"].as_str().expect("image data"));
    assert!(png_dims(&png).0 > 0);
    let applied = tool_text(&responses[0]);
    assert_eq!(applied["changeset"]["modified"], json!([column]));
    assert_eq!(applied["undo_depth"].as_u64(), Some(1));

    let undone = &responses[1];
    assert_eq!(
        undone["result"]["content"].as_array().map(Vec::len),
        Some(1)
    );
    let back = tool_text(undone);
    assert_eq!(back["changeset"]["modified"], json!([column]));
    assert_eq!(back["undo_depth"].as_u64(), Some(0));
    assert_eq!(back["redo_depth"].as_u64(), Some(1));
}

#[test]
fn mcp_render_tool_returns_png_of_requested_size() {
    let dir = TestDir::new("mcp_render");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let responses = mcp(
        &m.path,
        &[tool_call(
            1,
            "render",
            json!({"view": "top", "width": 200, "height": 120}),
        )],
    );
    let content = responses[0]["result"]["content"]
        .as_array()
        .expect("content");
    assert_eq!(content[0]["type"].as_str(), Some("image"));
    assert_eq!(content[0]["mimeType"].as_str(), Some("image/png"));
    let png = b64_decode(content[0]["data"].as_str().expect("image data"));
    assert_eq!(png_dims(&png), (200, 120));
}

// ---------------------------------------------------------------- bench

#[test]
fn bench_json_reports_every_documented_field_as_numbers() {
    let dir = TestDir::new("bench_fields");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = json_stdout(&run(args![
        "bench",
        m.path.display(),
        "--runs",
        "1",
        "--json"
    ]));
    for key in ["bytes", "runs", "entities", "elements", "meshes", "clashes"] {
        assert!(v[key].is_number(), "`{key}` is a number");
    }
    for key in [
        "parse_ms",
        "index_ms",
        "geometry_ms",
        "clash_ms",
        "render_ms",
        "write_ms",
        "parse_mb_per_s",
    ] {
        assert!(v[key].as_f64().is_some(), "`{key}` is numeric");
    }
    assert!(
        v["file"].as_str().unwrap_or("").ends_with("m.ifc"),
        "file names the input"
    );
    assert_eq!(v["runs"].as_u64(), Some(1));
    assert_eq!(v["entities"].as_u64(), Some(m.summary.entities as u64));
    assert_eq!(
        v["elements"].as_u64(),
        Some(element_total(&m.summary) as u64)
    );
    assert_eq!(v["bytes"].as_u64(), Some(m.text.len() as u64));
}

#[test]
fn bench_default_runs_is_five() {
    let dir = TestDir::new("bench_default");
    let m = write_model(&dir, "m.ifc", &small_opts());
    let v = json_stdout(&run(args!["bench", m.path.display(), "--json"]));
    assert_eq!(v["runs"].as_u64(), Some(5));
}

// ---------------------------------------------------------------- errors

#[test]
fn missing_file_is_an_error_for_every_subcommand() {
    let dir = TestDir::new("missing");
    let missing = dir.file("does_not_exist.ifc");
    let ops = write_text(&dir, "ops.json", "[]");
    let out_png = dir.file("out.png");
    let out_ifc = dir.file("out.ifc");
    let cases: Vec<Vec<String>> = vec![
        args!["info", missing.display(), "--json"],
        args!["search", missing.display(), "--json"],
        args!["clash", missing.display(), "--json"],
        args!["render", missing.display(), "-o", out_png.display()],
        args![
            "edit",
            missing.display(),
            "--ops",
            ops.display(),
            "-o",
            out_ifc.display()
        ],
        args!["bench", missing.display(), "--json"],
        args!["mcp", missing.display()],
    ];
    for case in cases {
        let label = case.join(" ");
        let out = run(case);
        assert_eq!(
            code(&out),
            1,
            "`{label}` exit status, stderr: {}",
            stderr_of(&out)
        );
        assert!(
            stderr_of(&out).starts_with("error:"),
            "`{label}` stderr prefix"
        );
    }
}
