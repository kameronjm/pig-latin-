//! Acceptance tests for v0.5.0 (docs/ARCHITECTURE.md, "Loading"): the rules of `open` on files that change,
//! disappear, are not models, or failed to load (docs/ARCHITECTURE.md, "Loading").

use plumb_core::{CoreError, LoadingTools, Session};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn scratch(name: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v050-open-again-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the scratch directory");
    dir
}

/// A generated building with `storeys` storeys, as text.
fn building(storeys: u32) -> String {
    plumb_gen::generate(&plumb_gen::GenOptions {
        storeys,
        bays_x: 1,
        bays_y: 1,
        ..plumb_gen::GenOptions::default()
    })
    .0
}

fn text(result: &ToolResult) -> &str {
    match result.content.first() {
        Some(Content::Text(text)) => text,
        other => panic!("text expected, got {other:?}"),
    }
}

fn error(result: &ToolResult) -> &str {
    assert!(result.is_error, "{}", text(result));
    text(result)
}

fn json(result: &ToolResult) -> Value {
    assert!(!result.is_error, "{}", text(result));
    serde_json::from_str(text(result)).expect("JSON")
}

fn storeys(summary: &Value) -> usize {
    summary["storeys"].as_array().expect("storeys").len()
}

fn mtime(path: &Path) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

/// Sets the modification time of a file, keeping its length and contents.
fn set_mtime(path: &Path, when: SystemTime) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

/// The reply of the four tools when a load failed (v0.5.0).
fn no_model(name: &str, why: &str) -> String {
    format!(
        "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open '{name}': {why})"
    )
}

#[test]
fn a_file_that_grew_while_it_loaded_is_read_again() {
    let dir = scratch("grew");
    let path = dir.join("m.ifc");
    std::fs::write(&path, building(1)).unwrap();
    let mut tools = LoadingTools::open(&path);
    // Waited for, but no call has reported it yet, so the next `open` decides by the file.
    tools.finish().expect("loaded");
    std::fs::write(&path, building(3)).unwrap();
    let reply = tools.call("open", json!({ "path": path }));
    assert_eq!(storeys(&json(&reply)), 3);
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 3);
}

#[test]
fn a_change_of_length_is_seen_when_the_time_is_the_same() {
    // A coarse clock gives the same time to two writes: the length tells them apart.
    let dir = scratch("same-time");
    let path = dir.join("m.ifc");
    std::fs::write(&path, building(1)).unwrap();
    let when = mtime(&path);
    let mut tools = LoadingTools::open(&path);
    tools.finish().expect("loaded");
    std::fs::write(&path, building(3)).unwrap();
    set_mtime(&path, when);
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": path })))),
        3
    );
}

#[test]
fn a_change_of_time_is_seen_when_the_length_is_the_same() {
    let dir = scratch("same-length");
    let (small, big) = (building(1), building(3));
    assert!(big.len() > small.len());
    // The one-storey building, padded with newlines to the length of the three-storey one. Only
    // the time tells the two files apart once the second is written.
    let path = dir.join("m.ifc");
    let padded = format!("{small}{}", "\n".repeat(big.len() - small.len()));
    std::fs::write(&path, &padded).unwrap();
    let mut tools = LoadingTools::open(&path);
    // `finish` does not count as a report, so the next `open` still decides by the file.
    let before = json(&tools.finish().expect("loaded").call("query", json!({})));
    assert_eq!(storeys(&before), 1);
    std::fs::write(&path, &big).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), padded.len() as u64);
    set_mtime(&path, mtime(&path) + Duration::from_secs(3600));
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": path })))),
        3
    );
}

#[test]
fn an_unchanged_file_is_waited_for_and_not_read_again() {
    let dir = scratch("unchanged");
    let path = dir.join("m.ifc");
    std::fs::write(&path, building(2)).unwrap();
    let mut tools = LoadingTools::open(&path);
    let reply = tools.call("open", json!({ "path": path }));
    assert_eq!(storeys(&json(&reply)), 2);
    assert!(tools.outcome().is_ok());
}

#[test]
fn a_file_that_disappeared_is_an_error_and_the_open_model_stays() {
    let dir = scratch("gone");
    let path = dir.join("m.ifc");
    std::fs::write(&path, building(1)).unwrap();
    let mut tools = LoadingTools::open(&path);
    tools.finish().expect("loaded");
    std::fs::remove_file(&path).unwrap();
    let reply = tools.call("open", json!({ "path": path }));
    assert!(
        error(&reply).starts_with(&format!("cannot open '{}': ", path.display())),
        "{}",
        text(&reply)
    );
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 1);
}

#[test]
fn a_file_that_appears_after_a_failed_start_is_read_when_opened() {
    let dir = scratch("appears");
    let path = dir.join("later.ifc");
    let mut tools = LoadingTools::open(&path);
    // Wait for the failed load (it does not count as a report), then the file appears.
    assert!(tools.outcome().is_err());
    std::fs::write(&path, building(2)).unwrap();
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": path })))),
        2
    );
    // The model given at the start was replaced, so the outcome is that of the new one.
    assert!(tools.outcome().is_ok());
}

#[test]
fn start_never_counts_its_file_as_changed() {
    let dir = scratch("start");
    let path = dir.join("m.ifc");
    std::fs::write(&path, building(3)).unwrap();
    let name = path.display().to_string();
    let mut tools = LoadingTools::start(name, || Session::from_bytes(building(2).as_bytes()));
    tools.finish().expect("loaded");
    std::fs::write(&path, building(1)).unwrap();
    // The load that start began is the model, not a new read of the file.
    assert_eq!(
        storeys(&json(&tools.call("open", json!({ "path": path })))),
        2
    );
}

#[test]
fn a_file_that_is_not_a_model_keeps_the_open_model() {
    let dir = scratch("not-model");
    let (good, bad) = (dir.join("good.ifc"), dir.join("bad.ifc"));
    std::fs::write(&good, building(1)).unwrap();
    std::fs::write(&bad, "not a model").unwrap();
    let mut tools = LoadingTools::open(&good);
    let reply = tools.call("open", json!({ "path": bad }));
    assert_eq!(
        error(&reply),
        format!(
            "cannot open '{}': it is neither a Revit nor an IFC file",
            bad.display()
        )
    );
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 1);
    assert!(tools.outcome().is_ok());
}

#[test]
fn an_empty_file_is_refused_by_name() {
    let dir = scratch("empty");
    let (good, empty) = (dir.join("good.ifc"), dir.join("empty.ifc"));
    std::fs::write(&good, building(1)).unwrap();
    std::fs::write(&empty, "").unwrap();
    let mut tools = LoadingTools::open(&good);
    let reply = tools.call("open", json!({ "path": empty }));
    assert_eq!(
        error(&reply),
        format!("cannot open '{}': it is empty", empty.display())
    );
    assert_eq!(storeys(&json(&tools.call("query", json!({})))), 1);
}

#[test]
fn ifc_text_after_a_byte_order_mark_blank_lines_or_a_comment_opens() {
    let dir = scratch("prefix");
    let body = building(2);
    let cases = [
        ("bom", format!("\u{feff}{body}")),
        ("blank", format!("\n\r\n\n{body}")),
        ("comment", format!("/* {} */\n{body}", "c".repeat(40_000))),
    ];
    for (name, content) in cases {
        let path = dir.join(format!("{name}.ifc"));
        std::fs::write(&path, content).unwrap();
        let mut tools = LoadingTools::empty();
        let reply = tools.call("open", json!({ "path": path }));
        assert_eq!(storeys(&json(&reply)), 2, "{name}: {}", text(&reply));
    }
}

#[test]
fn a_revit_file_opens_under_any_name() {
    let dir = scratch("any-name");
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/rvt/synthetic-2024.rvt"
    ));
    let mut direct = LoadingTools::open(fixture);
    let want = storeys(&json(&direct.call("query", json!({}))));
    let path = dir.join("model.txt");
    std::fs::copy(fixture, &path).unwrap();
    let mut tools = LoadingTools::empty();
    let reply = tools.call("open", json!({ "path": path }));
    assert_eq!(storeys(&json(&reply)), want, "{}", text(&reply));
}

#[test]
fn a_failed_load_says_no_model_is_open_on_the_four_tools() {
    let mut tools = LoadingTools::start("broken.rvt", || Err(CoreError::Invalid("no good".into())));
    let reply = tools.call("open", json!({ "path": "broken.rvt" }));
    assert_eq!(error(&reply), "cannot open 'broken.rvt': no good");
    for name in ["query", "edit", "render", "clash"] {
        let reply = tools.call(name, json!({}));
        assert_eq!(error(&reply), no_model("broken.rvt", "no good"), "{name}");
    }
    let finish = tools.finish().map(|_| ()).expect_err("a failed load");
    assert_eq!(finish, "cannot open 'broken.rvt': no good");
}

#[test]
fn a_missing_file_says_no_model_is_open_and_open_keeps_its_own_text() {
    let dir = scratch("missing");
    let missing = dir.join("missing.ifc");
    let mut tools = LoadingTools::open(&missing);
    let why = tools.outcome().expect_err("it does not exist");
    let reply = tools.call("query", json!({}));
    assert!(
        error(&reply).starts_with(&format!(
            "no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open '{}': ",
            missing.display()
        )),
        "{}",
        text(&reply)
    );
    assert!(error(&reply).ends_with(')'));
    assert!(why.starts_with(&format!("cannot open '{}': ", missing.display())));
}

/// The number of storeys that the model of `tools` answers with.
fn query_storeys(tools: &mut LoadingTools) -> usize {
    storeys(&json(&tools.call("query", json!({}))))
}

/// Opens `p` with `text`, waits for the load (which does not count as a report, so the next
/// `open` of the same path decides by the file), and gives the modification time it has now.
fn loaded(p: &Path, text: &str) -> (LoadingTools, SystemTime) {
    std::fs::write(p, text).unwrap();
    let when = mtime(p);
    let mut tools = LoadingTools::open(p);
    tools.finish().expect("loads");
    (tools, when)
}

#[test]
fn a_length_change_with_the_old_time_is_read_again() {
    let p = scratch("length-old-time").join("m.ifc");
    let (mut tools, when) = loaded(&p, &building(1));
    std::fs::write(&p, building(2)).unwrap();
    set_mtime(&p, when);
    let r = tools.call("open", json!({ "path": p }));
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(query_storeys(&mut tools), 2);
}

#[test]
fn a_time_change_with_the_same_length_is_read_again() {
    let p = scratch("time-same-length").join("m.ifc");
    let good = building(1);
    let (mut tools, when) = loaded(&p, &good);
    std::fs::write(&p, "x".repeat(good.len())).unwrap();
    set_mtime(&p, when + Duration::from_secs(3600));
    let r = tools.call("open", json!({ "path": p }));
    assert_eq!(
        error(&r),
        format!(
            "cannot open '{}': it is neither a Revit nor an IFC file",
            p.display()
        )
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn the_same_length_and_the_same_time_are_taken_as_unchanged() {
    let p = scratch("unchanged-stamp").join("m.ifc");
    let good = building(1);
    let (mut tools, when) = loaded(&p, &good);
    std::fs::write(&p, "x".repeat(good.len())).unwrap();
    set_mtime(&p, when);
    let r = tools.call("open", json!({ "path": p }));
    assert!(!r.is_error, "{}", text(&r));
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn a_vanished_file_is_an_error_and_keeps_the_model() {
    let p = scratch("vanished").join("m.ifc");
    let (mut tools, _) = loaded(&p, &building(1));
    std::fs::remove_file(&p).unwrap();
    let r = tools.call("open", json!({ "path": p }));
    assert!(
        error(&r).starts_with(&format!("cannot open '{}': ", p.display())),
        "{}",
        text(&r)
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn a_directory_is_refused_and_keeps_the_model() {
    let dir = scratch("directory");
    let p = dir.join("m.ifc");
    let (mut tools, _) = loaded(&p, &building(1));
    let r = tools.call("open", json!({ "path": dir }));
    assert_eq!(
        error(&r),
        format!("cannot open '{}': is a directory", dir.display())
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn ifc_text_after_other_text_is_refused_and_keeps_the_model() {
    let p = scratch("boundary-out").join("m.ifc");
    let (mut tools, _) = loaded(&p, &building(1));
    let mut content = "x".repeat(65536 - 11);
    content.push_str("ISO-10303-21");
    std::fs::write(&p, &content).unwrap();
    let r = tools.call("open", json!({ "path": p }));
    assert_eq!(
        error(&r),
        format!(
            "cannot open '{}': it is neither a Revit nor an IFC file",
            p.display()
        )
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

/// Windows has no FIFO in the file system.
#[cfg(unix)]
#[test]
fn a_pipe_or_a_device_is_refused_and_the_open_model_stays() {
    let dir = scratch("fifo");
    let model = dir.join("m.ifc");
    std::fs::write(&model, building(1)).unwrap();
    let pipe = dir.join("pipe.ifc");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut tools = LoadingTools::open(&model);
        for path in [&pipe, Path::new("/dev/zero")] {
            let reply = tools.call("open", json!({ "path": path }));
            let after = query_storeys(&mut tools);
            let said = (path.display().to_string(), error(&reply).to_string(), after);
            tx.send(said).unwrap();
        }
    });
    // Had the server opened the pipe to read it, this would never answer.
    for _ in 0..2 {
        let (path, why, after) = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("the open call answers");
        assert_eq!(
            why,
            format!("cannot open '{path}': it is a pipe or a device, not a file")
        );
        assert_eq!(after, 1);
    }
}

#[test]
fn a_file_that_only_speaks_of_ifc_or_looks_like_revit_does_not_cost_the_model() {
    let dir = scratch("speaks-of-ifc");
    let model = dir.join("m.ifc");
    std::fs::write(&model, building(1)).unwrap();
    let mut tools = LoadingTools::open(&model);
    // A Word or Excel file starts with the bytes of a Revit file, and has a directory too.
    let mut office = plumb_rvt::CFB_MAGIC.to_vec();
    office.resize(1024, 0);
    office.extend("Workbook\0".encode_utf16().flat_map(u16::to_le_bytes));
    office.resize(4096, 0);
    for (name, bytes) in [
        (
            "notes.md",
            b"An IFC file starts with ISO-10303-21;\n".to_vec(),
        ),
        ("quoted.txt", b"'ISO-10303-21;'\n".to_vec()),
        ("after.txt", b"/* a comment */ x ISO-10303-21;\n".to_vec()),
        (
            "about.txt",
            b"ISO-10303-21 is the STEP file format.\n".to_vec(),
        ),
        (
            "cut.ifc",
            b"/* a comment that does not end\nISO-10303-21;".to_vec(),
        ),
        ("only.ifc", b"/* a comment */\n".to_vec()),
        ("page.ifc", b"\x0cISO-10303-21;\n".to_vec()),
        ("sheet.xls", office),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let reply = tools.call("open", json!({ "path": path }));
        assert_eq!(
            error(&reply),
            format!(
                "cannot open '{}': it is neither a Revit nor an IFC file",
                path.display()
            )
        );
        assert_eq!(query_storeys(&mut tools), 1, "{name}");
    }
    // With the name of a Revit file the answer says what may be wrong with it.
    let named = dir.join("report.rvt");
    std::fs::copy(dir.join("sheet.xls"), &named).unwrap();
    let reply = tools.call("open", json!({ "path": named }));
    assert_eq!(
        error(&reply),
        format!(
            "cannot open '{}': it is not a Revit file, or a damaged one",
            named.display()
        )
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn whatever_the_parser_takes_before_the_mark_is_taken_by_open() {
    let dir = scratch("before-the-mark");
    for (name, before) in [
        ("mark", "\u{feff}".to_string()),
        ("space", " \r\n\t\n".to_string()),
        ("comments", "/* a */\n/* b * / */ /**/".to_string()),
        (
            "licence",
            format!("/* {} */\n", "all rights reserved ".repeat(6000)),
        ),
        ("spaces", " ".repeat(70_000)),
        ("across", " ".repeat((64 << 10) - 5)),
    ] {
        let path = dir.join(format!("{name}.ifc"));
        std::fs::write(&path, format!("{before}{}", building(1))).unwrap();
        assert!(Session::open(&path).is_ok(), "{name}");
        let mut tools = LoadingTools::empty();
        let reply = tools.call("open", json!({ "path": path }));
        assert_eq!(storeys(&json(&reply)), 1, "{name}");
    }
    // The parser takes the mark in any case, and space before its semicolon.
    let path = dir.join("lower.ifc");
    let text = building(1).replacen("ISO-10303-21;", "iso-10303-21 /* x */ ;", 1);
    std::fs::write(&path, text).unwrap();
    let mut tools = LoadingTools::empty();
    let reply = tools.call("open", json!({ "path": path }));
    assert_eq!(storeys(&json(&reply)), 1);
}

#[test]
fn query_does_not_read_a_changed_file_again() {
    let p = scratch("query-no-reread").join("m.ifc");
    let (mut tools, when) = loaded(&p, &building(1));
    std::fs::write(&p, building(2)).unwrap();
    set_mtime(&p, when);
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn open_replacing_a_failed_start_model_has_an_ok_outcome() {
    let good = scratch("replace-failed-start").join("m.ifc");
    std::fs::write(&good, building(1)).unwrap();
    let mut tools = LoadingTools::start("broken.ifc", || Err(CoreError::Invalid("no good".into())));
    assert!(tools.outcome().is_err());
    let r = tools.call("open", json!({ "path": good }));
    assert!(!r.is_error, "{}", text(&r));
    assert!(tools.outcome().is_ok());
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn a_refused_file_keeps_the_outcome_of_the_start_model() {
    let bad = scratch("refused-keeps-outcome").join("bad.ifc");
    std::fs::write(&bad, "not a model").unwrap();
    let mut tools = LoadingTools::start("broken.ifc", || Err(CoreError::Invalid("no good".into())));
    let r = tools.call("open", json!({ "path": bad }));
    assert!(r.is_error);
    assert_eq!(
        tools.outcome().expect_err("still the failed start model"),
        "cannot open 'broken.ifc': no good"
    );
}

#[test]
fn an_empty_file_is_refused_with_its_exact_text_and_keeps_the_model() {
    let p = scratch("empty-exact").join("m.ifc");
    let (mut tools, _) = loaded(&p, &building(1));
    std::fs::write(&p, "").unwrap();
    let r = tools.call("open", json!({ "path": p }));
    assert_eq!(
        text(&r),
        format!("cannot open '{}': it is empty", p.display())
    );
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn a_byte_order_mark_blank_lines_and_a_long_comment_before_the_text_open() {
    let p = scratch("prefix-long-comment").join("m.ifc");
    let mut content = String::from("\u{feff}\n\n/*");
    content.push_str(&"c".repeat(40_000));
    content.push_str("*/\n");
    content.push_str(&building(1));
    std::fs::write(&p, &content).unwrap();
    let mut tools = LoadingTools::open(&p);
    assert_eq!(query_storeys(&mut tools), 1);
}

#[test]
fn the_four_tools_after_a_failed_start_say_no_model_is_open() {
    let missing = scratch("four-tools-failed-start").join("missing.ifc");
    let mut tools = LoadingTools::start("broken.ifc", || Err(CoreError::Invalid("no good".into())));
    let r = tools.call("open", json!({ "path": missing }));
    assert!(text(&r).starts_with(&format!("cannot open '{}': ", missing.display())));
    assert_eq!(
        text(&tools.call("query", json!({}))),
        no_model("broken.ifc", "no good")
    );
}

/// A path that flips between a regular file and a FIFO by renames, while `open` is asked about
/// it again and again. A server that checks the file and then opens it may open the FIFO in
/// between and block; the contract says a FIFO must not block the server.
#[cfg(unix)]
#[test]
fn a_path_flipped_to_a_fifo_during_checks_does_not_block_the_server() {
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = scratch("flip-fifo");
    let reg = dir.join("model.ifc");
    std::fs::write(&reg, building(1)).unwrap();
    let pipe = dir.join("pipe.ifc");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let watched = dir.join("watched.ifc");
    symlink(&reg, &watched).unwrap();
    let (t1, t2) = (dir.join("t1"), dir.join("t2"));
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, watched2, reg2, pipe2) = (stop.clone(), watched.clone(), reg.clone(), pipe.clone());
    let swapper = std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&t1);
            if symlink(&reg2, &t1).is_ok() {
                let _ = std::fs::rename(&t1, &watched2);
            }
            let _ = std::fs::remove_file(&t2);
            if symlink(&pipe2, &t2).is_ok() {
                let _ = std::fs::rename(&t2, &watched2);
            }
        }
    });
    for round in 0..300 {
        let target = watched.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut tools = LoadingTools::empty().with_wait(Duration::from_millis(5));
            let _ = tools.call("open", json!({ "path": target }));
            let _ = tx.send(());
        });
        rx.recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("open blocked on a FIFO in round {round}"));
    }
    stop.store(true, Ordering::Relaxed);
    let _ = swapper.join();
}
