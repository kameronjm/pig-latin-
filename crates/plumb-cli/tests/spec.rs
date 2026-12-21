//! Independent acceptance suite for the `plumb` binary (contract v0.3, plumb-cli section).
//!
//! Every test runs the real binary. Only `--json` output, exit statuses, files written and the
//! documented stderr prefix (`error:`) are asserted. Expected model numbers come from
//! `plumb_gen::generate`. Each test works in its own scratch directory.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use plumb_gen::{generate, GenOptions, GenSummary};
use serde_json::{json, Value};

const VERSION_LINE: &str = concat!("plumb ", env!("CARGO_PKG_VERSION"));

const INIT_2025_06: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"spec","version":"0"}}}"#;

/// A scratch directory unique to one test in one process. Removed on drop.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(test: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("plumb-spec-{}-{}", test, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch dir");
        Scratch { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn path_str(p: &Path) -> &str {
    p.to_str().expect("temp paths are UTF-8")
}

fn plumb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_plumb"))
}

fn run<I, S>(args: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    plumb().args(args).output().expect("run plumb")
}

fn run_ok<I, S>(args: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = run(args);
    assert!(
        out.status.success(),
        "plumb failed with {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// Asserts exit status 1 and an `error:` stderr prefix.
fn run_err<I, S>(args: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = run(args);
    assert_eq!(out.status.code(), Some(1), "expected exit status 1");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(stderr.starts_with("error:"), "stderr was {stderr:?}");
    out
}

/// Parses `--json` stdout: exactly one compact JSON document followed by a newline.
fn json_out(out: &Output) -> Value {
    let text = String::from_utf8(out.stdout.clone()).expect("utf-8 stdout");
    assert!(
        text.ends_with('\n'),
        "--json output must end with a newline"
    );
    assert_eq!(
        text.lines().count(),
        1,
        "--json output must be one line: {text:?}"
    );
    serde_json::from_str(text.trim_end()).expect("stdout is one JSON document")
}

fn small() -> GenOptions {
    GenOptions {
        storeys: 2,
        bays_x: 3,
        bays_y: 2,
        ..GenOptions::default()
    }
}

fn gen_args(o: &GenOptions) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    for (flag, value) in [
        ("--storeys", o.storeys.to_string()),
        ("--bays-x", o.bays_x.to_string()),
        ("--bays-y", o.bays_y.to_string()),
        ("--bay-size", o.bay_size.to_string()),
        ("--storey-height", o.storey_height.to_string()),
        ("--ducts", o.ducts_per_storey.to_string()),
        ("--seed", o.seed.to_string()),
    ] {
        a.push(flag.to_string());
        a.push(value);
    }
    if !o.clash_ducts {
        a.push("--no-clash-ducts".to_string());
    }
    if !o.millimetres {
        a.push("--metres".to_string());
    }
    a
}

/// Runs `plumb gen -o file` with the given options.
fn gen_run(file: &Path, o: &GenOptions, json: bool) -> Output {
    let mut args: Vec<String> = vec!["gen".into(), "-o".into(), path_str(file).into()];
    args.extend(gen_args(o));
    if json {
        args.push("--json".into());
    }
    run_ok(&args)
}

/// Writes a model with `plumb gen`; returns its path and the expected summary.
fn gen_model(sc: &Scratch, name: &str, o: &GenOptions) -> (PathBuf, GenSummary) {
    let file = sc.path(name);
    gen_run(&file, o, false);
    (file, generate(o).1)
}

fn info(file: &Path) -> Value {
    json_out(&run_ok(["info", path_str(file), "--json"]))
}

fn search(file: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["search", path_str(file)];
    args.extend_from_slice(extra);
    args.push("--json");
    json_out(&run_ok(&args))
}

fn count(v: &Value) -> u64 {
    v["count"].as_u64().expect("count")
}

fn ids(v: &Value) -> Vec<u64> {
    v["elements"]
        .as_array()
        .expect("elements array")
        .iter()
        .map(|e| e["id"].as_u64().expect("numeric id"))
        .collect()
}

fn names(v: &Value) -> Vec<String> {
    v["elements"]
        .as_array()
        .expect("elements array")
        .iter()
        .map(|e| e["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

fn clash_json(file: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["clash", path_str(file)];
    args.extend_from_slice(extra);
    args.push("--json");
    json_out(&run_ok(&args))
}

fn write_text(path: &Path, text: &str) -> PathBuf {
    fs::write(path, text).expect("write scratch file");
    path.to_path_buf()
}

/// Applies an ops document with `plumb edit`; returns the output IFC path.
fn edit_with(sc: &Scratch, file: &Path, ops: &Value, out_name: &str) -> PathBuf {
    let ops_file = write_text(&sc.path("ops.json"), &ops.to_string());
    let out = sc.path(out_name);
    run_ok([
        "edit",
        path_str(file),
        "--ops",
        path_str(&ops_file),
        "-o",
        path_str(&out),
    ]);
    out
}

/// Asserts that a `GenSummary` object has exactly the documented fields with the right values.
fn assert_summary_json(v: &Value, s: &GenSummary) {
    let fields: [(&str, usize); 9] = [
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
    for (key, want) in fields {
        assert_eq!(v[key].as_u64(), Some(want as u64), "summary field {key}");
    }
    assert_eq!(
        v.as_object().expect("object").len(),
        9,
        "summary has the GenSummary fields only"
    );
}

/// Number of lines that start with `#n=` (DATA instances).
fn count_entity_lines(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let t = l.trim_start();
            t.starts_with('#') && t.contains('=')
        })
        .count()
}

/// PNG signature and IHDR check; returns (width, height).
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() >= 24, "PNG too short: {} bytes", bytes.len());
    assert_eq!(
        &bytes[0..8],
        &[0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "PNG signature"
    );
    assert_eq!(&bytes[12..16], b"IHDR", "IHDR chunk type");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w, h)
}

/// Standard base64 decoder (padding and whitespace ignored).
fn base64_decode(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in text.bytes() {
        let v: u32 = match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Runs `plumb mcp` with the given input lines and returns each stdout line parsed as JSON.
fn mcp(file: &Path, lines: &[&str]) -> Vec<Value> {
    let mut child = plumb()
        .args(["mcp", path_str(file)])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn plumb mcp");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        for line in lines {
            let _ = writeln!(stdin, "{line}");
        }
    }
    let out = child.wait_with_output().expect("wait for plumb mcp");
    assert!(
        out.status.success(),
        "plumb mcp exited {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf-8 stdout")
        .lines()
        .map(|l| serde_json::from_str(l).expect("each response line is JSON"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// --version
// ---------------------------------------------------------------------------------------------

#[test]
fn version_flag_prints_version_and_exits_zero() {
    let out = run_ok(["--version"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), VERSION_LINE);
}

// ---------------------------------------------------------------------------------------------
// info --json
// ---------------------------------------------------------------------------------------------

#[test]
fn info_json_counts_match_generated_model() {
    let sc = Scratch::new("info_counts");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = info(&file);
    assert_eq!(v["schema"].as_str(), Some("IFC4"));
    assert_eq!(v["path"].as_str(), Some(path_str(&file)));
    assert_eq!(v["entities"].as_u64(), Some(sum.entities as u64));
    let elements = sum.columns + sum.beams + sum.slabs + sum.walls + sum.doors + sum.ducts;
    assert_eq!(v["elements"].as_u64(), Some(elements as u64));
    // Site, building and one entry per storey.
    assert_eq!(v["spatial"].as_u64(), Some((sum.storeys + 2) as u64));
    assert_eq!(v["storeys"].as_array().expect("storeys").len(), sum.storeys);
    assert_eq!(v["undo_depth"].as_u64(), Some(0));
    assert_eq!(v["redo_depth"].as_u64(), Some(0));
}

#[test]
fn info_json_lists_named_storeys_with_elevations() {
    let sc = Scratch::new("info_storeys");
    let o = GenOptions {
        storeys: 3,
        ..small()
    };
    let (file, _) = gen_model(&sc, "m.ifc", &o);
    let v = info(&file);
    let storeys = v["storeys"].as_array().expect("storeys");
    assert_eq!(storeys.len(), 3);
    for (k, st) in storeys.iter().enumerate() {
        assert_eq!(
            st["name"].as_str(),
            Some(format!("Level {}", k + 1).as_str())
        );
        assert_eq!(st["global_id"].as_str().map(str::len), Some(22));
        // Default model is in millimetres: elevation k * 3.5 m = k * 3500 model units.
        let elevation = st["elevation"].as_f64().expect("elevation");
        assert!(
            (elevation - k as f64 * 3500.0).abs() < 1e-6,
            "storey {k} elevation {elevation}"
        );
    }
}

#[test]
fn info_json_counts_by_type_match_summary() {
    let sc = Scratch::new("info_by_type");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = info(&file);
    let pairs = v["counts_by_type"].as_array().expect("counts_by_type");
    let find = |name: &str| -> Option<u64> {
        pairs
            .iter()
            .find(|p| p[0].as_str() == Some(name))
            .and_then(|p| p[1].as_u64())
    };
    assert_eq!(find("IfcColumn"), Some(sum.columns as u64));
    assert_eq!(find("IfcBeam"), Some(sum.beams as u64));
    assert_eq!(find("IfcSlab"), Some(sum.slabs as u64));
    assert_eq!(find("IfcWall"), Some(sum.walls as u64));
    assert_eq!(find("IfcDoor"), Some(sum.doors as u64));
    assert_eq!(find("IfcDuctSegment"), Some(sum.ducts as u64));
    // Openings are not elements.
    assert_eq!(find("IfcOpeningElement"), None);
    // Sorted by count, descending.
    let counts: Vec<u64> = pairs
        .iter()
        .map(|p| p[1].as_u64().expect("count"))
        .collect();
    assert!(
        counts.windows(2).all(|w| w[0] >= w[1]),
        "not sorted descending: {counts:?}"
    );
}

#[test]
fn info_json_length_unit_scale_is_metres_per_model_unit() {
    let sc = Scratch::new("info_units");
    let (mm, _) = gen_model(&sc, "mm.ifc", &small());
    let m = sc.path("m.ifc");
    gen_run(
        &m,
        &GenOptions {
            millimetres: false,
            ..small()
        },
        false,
    );
    let scale_mm = info(&mm)["length_unit_scale"].as_f64().expect("scale");
    let scale_m = info(&m)["length_unit_scale"].as_f64().expect("scale");
    assert!(
        (scale_mm - 0.001).abs() < 1e-12,
        "millimetre model scale {scale_mm}"
    );
    assert!((scale_m - 1.0).abs() < 1e-12, "metre model scale {scale_m}");
}

#[test]
fn info_json_bounds_match_model_extent_in_metres() {
    let sc = Scratch::new("info_bounds");
    // 3 bays of 6 m in x, 2 bays in y, storeys of 3.5 m, 2 storeys.
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = info(&file);
    let min = &v["bounds"]["min"];
    let max = &v["bounds"]["max"];
    let want_min = [-0.4, -0.4, -0.25];
    let want_max = [18.4, 12.4, 6.75];
    for axis in 0..3 {
        let lo = min[axis].as_f64().expect("min");
        let hi = max[axis].as_f64().expect("max");
        assert!((lo - want_min[axis]).abs() < 1e-6, "min axis {axis}: {lo}");
        assert!((hi - want_max[axis]).abs() < 1e-6, "max axis {axis}: {hi}");
    }
}

#[test]
fn info_on_non_step_file_exits_one() {
    let sc = Scratch::new("info_garbage");
    let file = write_text(&sc.path("junk.ifc"), "this is not a STEP file at all\n");
    run_err(["info", path_str(&file), "--json"]);
}

// ---------------------------------------------------------------------------------------------
// search
// ---------------------------------------------------------------------------------------------

#[test]
fn search_type_counts_match_summary() {
    let sc = Scratch::new("search_types");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let cases = [
        ("IfcColumn", sum.columns),
        ("IfcBeam", sum.beams),
        ("IfcSlab", sum.slabs),
        ("IfcWall", sum.walls),
        ("IfcDoor", sum.doors),
        ("IfcDuctSegment", sum.ducts),
    ];
    for (ty, want) in cases {
        let v = search(&file, &["--type", ty]);
        assert_eq!(count(&v), want as u64, "count for {ty}");
        assert_eq!(
            v["elements"].as_array().expect("elements").len(),
            want,
            "rows for {ty}"
        );
    }
}

#[test]
fn search_repeated_type_flags_form_a_union() {
    let sc = Scratch::new("search_union");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--type", "IfcColumn", "--type", "IfcSlab"]);
    assert_eq!(count(&v), (sum.columns + sum.slabs) as u64);
}

#[test]
fn search_type_group_matches_flow_segments() {
    let sc = Scratch::new("search_group");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    // IfcFlowSegment is a supertype group of IfcDuctSegment.
    let v = search(&file, &["--type", "IfcFlowSegment"]);
    assert_eq!(count(&v), sum.ducts as u64);
}

#[test]
fn search_without_filters_returns_every_element_and_spatial_entry() {
    let sc = Scratch::new("search_all");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let i = info(&file);
    let all = search(&file, &[]);
    let want = i["elements"].as_u64().unwrap() + i["spatial"].as_u64().unwrap();
    assert_eq!(count(&all), want);
}

#[test]
fn search_opening_elements_are_not_returned() {
    let sc = Scratch::new("search_openings");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--type", "IfcOpeningElement"]);
    assert_eq!(count(&v), 0);
}

#[test]
fn search_storey_and_type_filters_combine() {
    let sc = Scratch::new("search_storey");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    // One column per grid intersection: (3 + 1) * (2 + 1) = 12 per storey.
    let v = search(&file, &["--type", "IfcColumn", "--storey", "Level 2"]);
    assert_eq!(count(&v), 12);
    for row in v["elements"].as_array().expect("elements") {
        assert_eq!(row["storey"].as_str(), Some("Level 2"));
        assert_eq!(row["ifc_type"].as_str(), Some("IfcColumn"));
    }
}

#[test]
fn search_name_is_case_insensitive_substring() {
    let sc = Scratch::new("search_name");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--name", "c-l2-1-1"]);
    assert_eq!(count(&v), 1);
    assert_eq!(names(&v), vec!["C-L2-1-1".to_string()]);
}

#[test]
fn search_by_global_id_returns_that_element() {
    let sc = Scratch::new("search_guid");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let first = search(&file, &["--type", "IfcBeam", "--limit", "1"]);
    let guid = first["elements"][0]["global_id"]
        .as_str()
        .expect("guid")
        .to_string();
    let id = ids(&first)[0];
    let v = search(&file, &["--guid", guid.as_str()]);
    assert_eq!(count(&v), 1);
    assert_eq!(ids(&v), vec![id]);
    assert_eq!(v["elements"][0]["global_id"].as_str(), Some(guid.as_str()));
}

#[test]
fn search_unknown_global_id_matches_nothing() {
    let sc = Scratch::new("search_guid_none");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--guid", "NOSUCHGUID"]);
    assert_eq!(count(&v), 0);
}

#[test]
fn search_property_bool_value_matches_walls() {
    let sc = Scratch::new("search_prop_bool");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let yes = search(&file, &["--prop", "Pset_WallCommon.IsExternal=true"]);
    assert_eq!(count(&yes), sum.walls as u64);
    let no = search(&file, &["--prop", "Pset_WallCommon.IsExternal=false"]);
    assert_eq!(count(&no), 0);
}

#[test]
fn search_property_text_value_matches_one_duct() {
    let sc = Scratch::new("search_prop_text");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(
        &file,
        &["--prop", "Pset_DuctSegmentCommon.Reference=DUCT-L2-2"],
    );
    assert_eq!(count(&v), 1);
    assert_eq!(names(&v), vec!["Duct L2-2".to_string()]);
    assert_eq!(
        v["elements"][0]["ifc_type"].as_str(),
        Some("IfcDuctSegment")
    );
}

#[test]
fn search_property_without_value_matches_presence() {
    let sc = Scratch::new("search_prop_presence");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--prop", "Pset_ColumnCommon.LoadBearing"]);
    assert_eq!(count(&v), sum.columns as u64);
    // Pset name may be omitted: the property name alone also matches.
    let bare = search(&file, &["--prop", "LoadBearing"]);
    assert_eq!(count(&bare), sum.columns as u64);
}

#[test]
fn search_limit_truncates_rows() {
    let sc = Scratch::new("search_limit");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--type", "IfcColumn", "--limit", "5"]);
    assert_eq!(v["elements"].as_array().expect("elements").len(), 5);
}

#[test]
fn search_rows_are_in_ascending_id_order() {
    let sc = Scratch::new("search_order");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = search(&file, &["--type", "IfcBeam"]);
    let list = ids(&v);
    assert!(
        list.windows(2).all(|w| w[0] < w[1]),
        "ids not ascending: {list:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// clash
// ---------------------------------------------------------------------------------------------

#[test]
fn clash_total_equals_expected_duct_beam_clashes() {
    let sc = Scratch::new("clash_total");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = clash_json(&file, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    assert_eq!(
        v["total"].as_u64(),
        Some(sum.expected_duct_beam_clashes as u64)
    );
    assert_eq!(
        v["clashes"].as_array().expect("clashes").len(),
        sum.expected_duct_beam_clashes
    );
    assert_eq!(v["set_a"].as_u64(), Some(sum.ducts as u64));
    assert_eq!(v["set_b"].as_u64(), Some(sum.beams as u64));
}

#[test]
fn clash_expected_total_holds_for_a_larger_model() {
    let sc = Scratch::new("clash_larger");
    let o = GenOptions {
        storeys: 3,
        bays_x: 4,
        bays_y: 2,
        ducts_per_storey: 4,
        ..GenOptions::default()
    };
    let (file, sum) = gen_model(&sc, "m.ifc", &o);
    assert!(sum.expected_duct_beam_clashes > 0);
    let v = clash_json(&file, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    assert_eq!(
        v["total"].as_u64(),
        Some(sum.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_rows_pair_ducts_with_beams_at_zero_distance() {
    let sc = Scratch::new("clash_rows");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let v = clash_json(&file, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    for row in v["clashes"].as_array().expect("clashes") {
        assert_eq!(row["a"]["ifc_type"].as_str(), Some("IfcDuctSegment"));
        assert_eq!(row["b"]["ifc_type"].as_str(), Some("IfcBeam"));
        assert_eq!(row["distance"].as_f64(), Some(0.0));
        assert_eq!(row["point"].as_array().expect("point").len(), 3);
    }
}

#[test]
fn clash_comma_separated_b_types_widen_the_set() {
    let sc = Scratch::new("clash_comma");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = clash_json(
        &file,
        &["--a", "IfcDuctSegment", "--b", "IfcBeam,IfcColumn"],
    );
    assert_eq!(v["set_b"].as_u64(), Some((sum.beams + sum.columns) as u64));
    // Columns stop below the duct height, so the total is unchanged.
    assert_eq!(
        v["total"].as_u64(),
        Some(sum.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_limit_truncates_rows_but_not_total() {
    let sc = Scratch::new("clash_limit");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = clash_json(
        &file,
        &["--a", "IfcDuctSegment", "--b", "IfcBeam", "--limit", "1"],
    );
    assert_eq!(v["clashes"].as_array().expect("clashes").len(), 1);
    assert_eq!(
        v["total"].as_u64(),
        Some(sum.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_without_clashing_ducts_reports_zero() {
    let sc = Scratch::new("clash_none");
    let o = GenOptions {
        clash_ducts: false,
        ..small()
    };
    let (file, sum) = gen_model(&sc, "m.ifc", &o);
    assert_eq!(sum.expected_duct_beam_clashes, 0);
    let v = clash_json(&file, &["--a", "IfcDuctSegment", "--b", "IfcBeam"]);
    assert_eq!(v["total"].as_u64(), Some(0));
    assert!(v["clashes"].as_array().expect("clashes").is_empty());
}

#[test]
fn clash_fail_on_clash_exits_two_when_clashes_exist() {
    let sc = Scratch::new("clash_fail_yes");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let out = run([
        "clash",
        path_str(&file),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2));
    // The report is still printed before the non-zero exit.
    let v = json_out(&out);
    assert_eq!(
        v["total"].as_u64(),
        Some(sum.expected_duct_beam_clashes as u64)
    );
}

#[test]
fn clash_fail_on_clash_exits_zero_when_clash_free() {
    let sc = Scratch::new("clash_fail_no");
    let o = GenOptions {
        clash_ducts: false,
        ..small()
    };
    let (file, _) = gen_model(&sc, "m.ifc", &o);
    let out = run([
        "clash",
        path_str(&file),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--fail-on-clash",
    ]);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn clash_without_fail_flag_exits_zero_even_with_clashes() {
    let sc = Scratch::new("clash_nofail");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    run_ok([
        "clash",
        path_str(&file),
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
    ]);
}

// ---------------------------------------------------------------------------------------------
// render
// ---------------------------------------------------------------------------------------------

#[test]
fn render_default_size_is_800_by_600() {
    let sc = Scratch::new("render_default");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let png = sc.path("out.png");
    run_ok(["render", path_str(&file), "-o", path_str(&png)]);
    let bytes = fs::read(&png).expect("png written");
    assert_eq!(png_size(&bytes), (800, 600));
}

#[test]
fn render_writes_png_of_requested_size() {
    let sc = Scratch::new("render_size");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let png = sc.path("out.png");
    run_ok([
        "render",
        path_str(&file),
        "-o",
        path_str(&png),
        "--width",
        "320",
        "--height",
        "240",
    ]);
    let bytes = fs::read(&png).expect("png written");
    assert_eq!(png_size(&bytes), (320, 240));
}

#[test]
fn render_every_view_writes_a_png() {
    let sc = Scratch::new("render_views");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    for view in ["top", "front", "right", "iso"] {
        let png = sc.path(&format!("{view}.png"));
        run_ok([
            "render",
            path_str(&file),
            "-o",
            path_str(&png),
            "--view",
            view,
            "--width",
            "64",
            "--height",
            "48",
        ]);
        let bytes = fs::read(&png).expect("png written");
        assert_eq!(png_size(&bytes), (64, 48), "view {view}");
    }
}

#[test]
fn render_accepts_highlight_and_focus_references() {
    let sc = Scratch::new("render_refs");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let guid = col["elements"][0]["global_id"]
        .as_str()
        .expect("guid")
        .to_string();
    let by_hash = sc.path("hash.png");
    let hash_ref = format!("#{id}");
    run_ok([
        "render",
        path_str(&file),
        "-o",
        path_str(&by_hash),
        "--width",
        "128",
        "--height",
        "96",
        "--highlight",
        hash_ref.as_str(),
        "--focus",
        guid.as_str(),
    ]);
    assert_eq!(png_size(&fs::read(&by_hash).expect("png")), (128, 96));
    let by_bare = sc.path("bare.png");
    let bare_ref = id.to_string();
    run_ok([
        "render",
        path_str(&file),
        "-o",
        path_str(&by_bare),
        "--width",
        "128",
        "--height",
        "96",
        "--highlight",
        bare_ref.as_str(),
    ]);
    assert_eq!(png_size(&fs::read(&by_bare).expect("png")), (128, 96));
}

#[test]
fn render_unresolved_reference_exits_one() {
    let sc = Scratch::new("render_badref");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let png = sc.path("out.png");
    run_err([
        "render",
        path_str(&file),
        "-o",
        path_str(&png),
        "--highlight",
        "NO-SUCH-ELEMENT",
    ]);
}

#[test]
fn render_size_out_of_range_exits_one() {
    let sc = Scratch::new("render_range");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let png = sc.path("out.png");
    run_err([
        "render",
        path_str(&file),
        "-o",
        path_str(&png),
        "--width",
        "0",
    ]);
    run_err([
        "render",
        path_str(&file),
        "-o",
        path_str(&png),
        "--width",
        "5000",
    ]);
}

// ---------------------------------------------------------------------------------------------
// edit
// ---------------------------------------------------------------------------------------------

#[test]
fn edit_rename_is_visible_when_output_is_reread() {
    let sc = Scratch::new("edit_rename");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let out = edit_with(
        &sc,
        &file,
        &json!([{"op": "set_name", "id": id, "value": "Renamed Column"}]),
        "out.ifc",
    );
    let found = search(&out, &["--name", "renamed column"]);
    assert_eq!(count(&found), 1);
    assert_eq!(ids(&found), vec![id]);
}

#[test]
fn edit_json_reports_changeset_and_entity_count() {
    let sc = Scratch::new("edit_json");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let ops = sc.path("ops.json");
    write_text(
        &ops,
        &json!([{"op": "set_name", "id": id, "value": "X"}]).to_string(),
    );
    let out_file = sc.path("out.ifc");
    let v = json_out(&run_ok([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
        "--json",
    ]));
    let cs = &v["changeset"];
    assert_eq!(
        cs["modified"]
            .as_array()
            .expect("modified")
            .iter()
            .map(|x| x.as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![id]
    );
    assert!(cs["added"].as_array().expect("added").is_empty());
    assert!(cs["removed"].as_array().expect("removed").is_empty());
    assert_eq!(v["entities"].as_u64(), info(&out_file)["entities"].as_u64());
}

#[test]
fn edit_multiple_ops_form_one_changeset() {
    let sc = Scratch::new("edit_multi");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let cols = search(&file, &["--type", "IfcColumn", "--limit", "2"]);
    let list = ids(&cols);
    let ops = sc.path("ops.json");
    write_text(
        &ops,
        &json!([
            {"op": "set_name", "id": list[1], "value": "B"},
            {"op": "set_name", "id": list[0], "value": "A"}
        ])
        .to_string(),
    );
    let out_file = sc.path("out.ifc");
    let v = json_out(&run_ok([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
        "--json",
    ]));
    let mut want = list.clone();
    want.sort_unstable();
    let got: Vec<u64> = v["changeset"]["modified"]
        .as_array()
        .expect("modified")
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect();
    assert_eq!(got, want, "modified ids are sorted ascending");
}

#[test]
fn edit_set_property_changes_only_the_target_wall() {
    let sc = Scratch::new("edit_prop");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let wall = search(&file, &["--type", "IfcWall", "--limit", "1"]);
    let id = ids(&wall)[0];
    let out = edit_with(
        &sc,
        &file,
        &json!([{"op": "set_property", "id": id, "pset": "Pset_WallCommon", "name": "FireRating", "value": "90"}]),
        "out.ifc",
    );
    let changed = search(&out, &["--prop", "Pset_WallCommon.FireRating=90"]);
    assert_eq!(ids(&changed), vec![id]);
    let original = search(&out, &["--prop", "Pset_WallCommon.FireRating=60"]);
    assert_eq!(count(&original), (sum.walls - 1) as u64);
}

#[test]
fn edit_delete_removes_one_element() {
    let sc = Scratch::new("edit_delete");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let guid = col["elements"][0]["global_id"]
        .as_str()
        .expect("guid")
        .to_string();
    let ops = sc.path("ops.json");
    write_text(&ops, &json!([{"op": "delete", "id": id}]).to_string());
    let out_file = sc.path("out.ifc");
    let v = json_out(&run_ok([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
        "--json",
    ]));
    let removed: Vec<u64> = v["changeset"]["removed"]
        .as_array()
        .expect("removed")
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect();
    assert!(
        removed.contains(&id),
        "removed {removed:?} should contain {id}"
    );
    let elements_before = info(&file)["elements"].as_u64().unwrap();
    let after = info(&out_file);
    assert_eq!(after["elements"].as_u64(), Some(elements_before - 1));
    assert_eq!(count(&search(&out_file, &["--guid", guid.as_str()])), 0);
    assert_eq!(
        count(&search(&out_file, &["--type", "IfcColumn"])),
        (sum.columns - 1) as u64
    );
}

#[test]
fn edit_leaves_the_input_file_unchanged() {
    let sc = Scratch::new("edit_input");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let before = fs::read(&file).expect("read input");
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    edit_with(
        &sc,
        &file,
        &json!([{"op": "set_name", "id": id, "value": "Z"}]),
        "out.ifc",
    );
    assert_eq!(fs::read(&file).expect("read input again"), before);
}

#[test]
fn edit_empty_ops_array_changes_nothing() {
    let sc = Scratch::new("edit_empty");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let ops = sc.path("ops.json");
    write_text(&ops, "[]");
    let out_file = sc.path("out.ifc");
    let v = json_out(&run_ok([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
        "--json",
    ]));
    for key in ["added", "modified", "removed"] {
        assert!(
            v["changeset"][key].as_array().expect(key).is_empty(),
            "{key} should be empty"
        );
    }
    assert_eq!(v["entities"].as_u64(), info(&file)["entities"].as_u64());
}

#[test]
fn edit_failing_op_rejects_the_whole_transaction() {
    let sc = Scratch::new("edit_atomic");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let ops = sc.path("ops.json");
    write_text(
        &ops,
        &json!([
            {"op": "set_name", "id": id, "value": "Partly"},
            {"op": "set_name", "id": 999_999_999u64, "value": "Missing"}
        ])
        .to_string(),
    );
    let out_file = sc.path("out.ifc");
    run_err([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
    ]);
}

#[test]
fn edit_unknown_element_exits_one() {
    let sc = Scratch::new("edit_unknown");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let ops = sc.path("ops.json");
    write_text(
        &ops,
        &json!([{"op": "set_name", "id": 999_999_999u64, "value": "X"}]).to_string(),
    );
    let out_file = sc.path("out.ifc");
    run_err([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
    ]);
}

#[test]
fn edit_ops_that_are_not_json_exit_one() {
    let sc = Scratch::new("edit_badjson");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let ops = write_text(&sc.path("ops.json"), "this is { not json");
    let out_file = sc.path("out.ifc");
    run_err([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
    ]);
}

#[test]
fn edit_ops_that_are_not_an_array_exit_one() {
    let sc = Scratch::new("edit_notarray");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let id = ids(&col)[0];
    let ops = write_text(
        &sc.path("ops.json"),
        &json!({"op": "set_name", "id": id, "value": "X"}).to_string(),
    );
    let out_file = sc.path("out.ifc");
    run_err([
        "edit",
        path_str(&file),
        "--ops",
        path_str(&ops),
        "-o",
        path_str(&out_file),
    ]);
}

// ---------------------------------------------------------------------------------------------
// gen
// ---------------------------------------------------------------------------------------------

#[test]
fn gen_json_summary_with_defaults_matches_plumb_gen() {
    let sc = Scratch::new("gen_default");
    let file = sc.path("d.ifc");
    let v = json_out(&gen_run_bare(&file));
    assert_summary_json(&v, &generate(&GenOptions::default()).1);
}

/// `plumb gen -o file --json` with no model options.
fn gen_run_bare(file: &Path) -> Output {
    run_ok(["gen", "-o", path_str(file), "--json"])
}

#[test]
fn gen_json_summary_with_custom_options_matches_plumb_gen() {
    let sc = Scratch::new("gen_custom");
    let o = GenOptions {
        storeys: 3,
        bays_x: 5,
        bays_y: 2,
        bay_size: 4.5,
        storey_height: 3.0,
        ducts_per_storey: 3,
        clash_ducts: false,
        millimetres: false,
        seed: 7,
    };
    let file = sc.path("c.ifc");
    let v = json_out(&gen_run(&file, &o, true));
    assert_summary_json(&v, &generate(&o).1);
}

#[test]
fn gen_writes_exactly_the_plumb_gen_text() {
    let sc = Scratch::new("gen_bytes");
    let o = GenOptions {
        storeys: 2,
        bays_x: 2,
        bays_y: 2,
        seed: 42,
        ..GenOptions::default()
    };
    let file = sc.path("b.ifc");
    gen_run(&file, &o, false);
    let written = fs::read_to_string(&file).expect("read generated file");
    assert_eq!(written, generate(&o).0);
}

#[test]
fn gen_is_deterministic_for_the_same_options() {
    let sc = Scratch::new("gen_determinism");
    let o = small();
    let a = sc.path("a.ifc");
    let b = sc.path("b.ifc");
    gen_run(&a, &o, false);
    gen_run(&b, &o, false);
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
}

#[test]
fn gen_seed_changes_the_file_but_not_the_counts() {
    let sc = Scratch::new("gen_seed");
    let a_opts = GenOptions { seed: 1, ..small() };
    let b_opts = GenOptions { seed: 2, ..small() };
    let a = sc.path("a.ifc");
    let b = sc.path("b.ifc");
    gen_run(&a, &a_opts, false);
    gen_run(&b, &b_opts, false);
    assert_ne!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    let ia = info(&a);
    let ib = info(&b);
    assert_eq!(ia["entities"], ib["entities"]);
    assert_eq!(ia["elements"], ib["elements"]);
}

#[test]
fn gen_entity_lines_match_summary_and_info() {
    let sc = Scratch::new("gen_entities");
    let o = small();
    let file = sc.path("e.ifc");
    let v = json_out(&gen_run(&file, &o, true));
    let text = fs::read_to_string(&file).expect("read generated file");
    let lines = count_entity_lines(&text);
    assert_eq!(v["entities"].as_u64(), Some(lines as u64));
    assert_eq!(info(&file)["entities"].as_u64(), Some(lines as u64));
}

// ---------------------------------------------------------------------------------------------
// mcp (newline-delimited JSON-RPC over stdin and stdout)
// ---------------------------------------------------------------------------------------------

#[test]
fn mcp_initialize_reports_server_info_and_echoes_version() {
    let sc = Scratch::new("mcp_init");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let r = mcp(
        &file,
        &[
            INIT_2025_06,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        ],
    );
    assert_eq!(r.len(), 1, "notifications produce no response: {r:?}");
    assert_eq!(r[0]["jsonrpc"].as_str(), Some("2.0"));
    assert_eq!(r[0]["id"].as_u64(), Some(1));
    let res = &r[0]["result"];
    assert_eq!(res["protocolVersion"].as_str(), Some("2025-06-18"));
    assert_eq!(
        res["capabilities"]["tools"]["listChanged"].as_bool(),
        Some(false)
    );
    assert_eq!(res["serverInfo"]["name"].as_str(), Some("plumb"));
    assert_eq!(
        res["serverInfo"]["version"].as_str(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert!(res["instructions"].as_str().is_some_and(|s| !s.is_empty()));
}

#[test]
fn mcp_unsupported_protocol_version_falls_back_to_latest() {
    let sc = Scratch::new("mcp_version");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let unsupported = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#;
    let older = r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#;
    let r = mcp(&file, &[unsupported, older]);
    assert_eq!(
        r[0]["result"]["protocolVersion"].as_str(),
        Some("2025-11-25")
    );
    assert_eq!(
        r[1]["result"]["protocolVersion"].as_str(),
        Some("2024-11-05")
    );
}

#[test]
fn mcp_tools_list_offers_the_four_tools() {
    let sc = Scratch::new("mcp_list");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
    let r = mcp(&file, &[INIT_2025_06, list]);
    assert_eq!(r.len(), 2);
    let tools = r[1]["result"]["tools"].as_array().expect("tools");
    let mut got: Vec<String> = tools
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    got.sort();
    assert_eq!(got, vec!["clash", "edit", "open", "query", "render"]);
    for t in tools {
        assert_eq!(
            t["inputSchema"]["type"].as_str(),
            Some("object"),
            "schema of {}",
            t["name"]
        );
        assert!(t["description"].as_str().is_some_and(|d| !d.is_empty()));
    }
}

#[test]
fn mcp_query_without_arguments_returns_model_summary() {
    let sc = Scratch::new("mcp_query");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{}}}"#;
    let r = mcp(&file, &[INIT_2025_06, call]);
    let res = &r[1]["result"];
    assert_eq!(res["isError"].as_bool(), Some(false));
    let item = &res["content"][0];
    assert_eq!(item["type"].as_str(), Some("text"));
    let summary: Value =
        serde_json::from_str(item["text"].as_str().expect("text")).expect("JSON text");
    assert_eq!(summary["schema"].as_str(), Some("IFC4"));
    let elements = sum.columns + sum.beams + sum.slabs + sum.walls + sum.doors + sum.ducts;
    assert_eq!(summary["elements"].as_u64(), Some(elements as u64));
}

#[test]
fn mcp_query_by_element_returns_details() {
    let sc = Scratch::new("mcp_query_el");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let col = search(&file, &["--type", "IfcColumn", "--limit", "1"]);
    let guid = col["elements"][0]["global_id"]
        .as_str()
        .expect("guid")
        .to_string();
    let call = json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "query", "arguments": {"element": guid}}
    })
    .to_string();
    let r = mcp(&file, &[INIT_2025_06, call.as_str()]);
    let item = &r[1]["result"]["content"][0];
    let details: Value =
        serde_json::from_str(item["text"].as_str().expect("text")).expect("JSON text");
    assert_eq!(details["global_id"].as_str(), Some(guid.as_str()));
    assert_eq!(details["ifc_type"].as_str(), Some("IfcColumn"));
}

#[test]
fn mcp_query_unresolved_element_is_a_tool_error_not_rpc_error() {
    let sc = Scratch::new("mcp_query_bad");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let call = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"query","arguments":{"element":"NO-SUCH"}}}"#;
    let r = mcp(&file, &[INIT_2025_06, call]);
    assert!(
        r[1].get("error").is_none(),
        "no JSON-RPC error expected: {:?}",
        r[1]
    );
    assert_eq!(r[1]["result"]["isError"].as_bool(), Some(true));
}

#[test]
fn mcp_render_returns_png_image_then_text() {
    let sc = Scratch::new("mcp_render");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let call = r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"render","arguments":{"view":"top","width":64,"height":48}}}"#;
    let r = mcp(&file, &[INIT_2025_06, call]);
    let content = r[1]["result"]["content"].as_array().expect("content");
    assert_eq!(content[0]["type"].as_str(), Some("image"));
    assert_eq!(content[0]["mimeType"].as_str(), Some("image/png"));
    let png = base64_decode(content[0]["data"].as_str().expect("data"));
    assert_eq!(png_size(&png), (64, 48));
    assert_eq!(content[1]["type"].as_str(), Some("text"));
}

#[test]
fn mcp_tools_call_errors_use_jsonrpc_codes() {
    let sc = Scratch::new("mcp_codes");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let unknown_tool =
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#;
    let missing_name =
        r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"arguments":{}}}"#;
    let bad_args =
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"query","arguments":5}}"#;
    let r = mcp(&file, &[INIT_2025_06, unknown_tool, missing_name, bad_args]);
    assert_eq!(r[1]["error"]["code"].as_i64(), Some(-32602));
    assert_eq!(r[2]["error"]["code"].as_i64(), Some(-32602));
    assert_eq!(r[3]["error"]["code"].as_i64(), Some(-32602));
    assert_eq!(r[1]["id"].as_u64(), Some(7));
}

#[test]
fn mcp_ping_answers_and_notifications_stay_silent() {
    let sc = Scratch::new("mcp_ping");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let unknown_note = r#"{"jsonrpc":"2.0","method":"notifications/whatever"}"#;
    let ping = r#"{"jsonrpc":"2.0","id":11,"method":"ping"}"#;
    let r = mcp(&file, &[INIT_2025_06, "", unknown_note, ping]);
    // Initialize and ping only: blank lines and notifications give nothing.
    assert_eq!(r.len(), 2, "responses: {r:?}");
    assert_eq!(r[1]["id"].as_u64(), Some(11));
    assert_eq!(r[1]["result"], json!({}));
}

#[test]
fn mcp_invalid_json_gets_parse_error_with_null_id() {
    let sc = Scratch::new("mcp_parse");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let r = mcp(&file, &["{not json"]);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["error"]["code"].as_i64(), Some(-32700));
    assert!(r[0]["id"].is_null());
}

#[test]
fn mcp_invalid_request_and_unknown_method_codes() {
    let sc = Scratch::new("mcp_codes2");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let bad_version = r#"{"jsonrpc":"1.0","id":5,"method":"ping"}"#;
    let unknown = r#"{"jsonrpc":"2.0","id":6,"method":"resources/list"}"#;
    let r = mcp(&file, &[bad_version, unknown]);
    assert_eq!(r[0]["error"]["code"].as_i64(), Some(-32600));
    assert_eq!(r[0]["id"].as_u64(), Some(5));
    assert_eq!(r[1]["error"]["code"].as_i64(), Some(-32601));
    assert_eq!(r[1]["id"].as_u64(), Some(6));
}

#[test]
fn mcp_string_ids_are_echoed_exactly() {
    let sc = Scratch::new("mcp_strid");
    let (file, _) = gen_model(&sc, "m.ifc", &small());
    let ping = r#"{"jsonrpc":"2.0","id":"req-abc","method":"ping"}"#;
    let r = mcp(&file, &[ping]);
    assert_eq!(r[0]["id"].as_str(), Some("req-abc"));
}

// ---------------------------------------------------------------------------------------------
// bench --json
// ---------------------------------------------------------------------------------------------

#[test]
fn bench_json_has_every_field_numeric() {
    let sc = Scratch::new("bench_fields");
    let (file, sum) = gen_model(&sc, "m.ifc", &small());
    let v = json_out(&run_ok(["bench", path_str(&file), "--runs", "1", "--json"]));
    assert_eq!(v["file"].as_str(), Some(path_str(&file)));
    let size = fs::metadata(&file).expect("metadata").len();
    assert_eq!(v["bytes"].as_u64(), Some(size));
    assert_eq!(v["runs"].as_u64(), Some(1));
    assert_eq!(v["entities"].as_u64(), Some(sum.entities as u64));
    let elements = sum.columns + sum.beams + sum.slabs + sum.walls + sum.doors + sum.ducts;
    assert_eq!(v["elements"].as_u64(), Some(elements as u64));
    for key in ["meshes", "clashes"] {
        assert!(
            v[key].as_u64().is_some(),
            "{key} must be a non-negative integer"
        );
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
        let x = v[key]
            .as_f64()
            .unwrap_or_else(|| panic!("{key} must be numeric"));
        assert!(x.is_finite() && x >= 0.0, "{key} = {x}");
    }
}

// ---------------------------------------------------------------------------------------------
// Error reporting across subcommands
// ---------------------------------------------------------------------------------------------

#[test]
fn every_file_subcommand_reports_a_missing_file_as_error() {
    let sc = Scratch::new("missing_all");
    let missing = path_str(&sc.path("absent.ifc")).to_string();
    let png = path_str(&sc.path("out.png")).to_string();
    let ops = path_str(&sc.path("ops.json")).to_string();
    let out = path_str(&sc.path("out.ifc")).to_string();
    run_err(["info", missing.as_str(), "--json"]);
    run_err(["search", missing.as_str(), "--json"]);
    run_err(["clash", missing.as_str(), "--json"]);
    run_err(["render", missing.as_str(), "-o", png.as_str()]);
    run_err([
        "edit",
        missing.as_str(),
        "--ops",
        ops.as_str(),
        "-o",
        out.as_str(),
    ]);
    run_err(["bench", missing.as_str(), "--runs", "1", "--json"]);
    run_err(["mcp", missing.as_str()]);
}

#[test]
fn garbage_model_is_reported_by_clash_and_render() {
    let sc = Scratch::new("garbage_more");
    let file = write_text(&sc.path("junk.ifc"), "ISO-10303-21;\nnot really\n");
    let png = sc.path("out.png");
    run_err(["clash", path_str(&file), "--json"]);
    run_err(["render", path_str(&file), "-o", path_str(&png)]);
}
