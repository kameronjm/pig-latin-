//! Acceptance suite for the command line of v0.5.0 (docs/ARCHITECTURE.md, plumb-cli): type lists
//! and `search --description`, the exit statuses of `clash --fail-on-clash`, the one-set line of
//! `clash`, the escaping of text from the model, and the help texts.

mod common;

use common::{
    arg, assert_failure, default_opts, json_line, plumb, status_of, stderr_of, stdout_of,
    write_model, TempDir,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Applies a JSON list of operations to `model`, writing `name` in `dir`.
fn edited(dir: &TempDir, model: &Path, ops: &Value, name: &str) -> PathBuf {
    let ops_path = dir.file(&format!("{name}.ops.json"));
    std::fs::write(&ops_path, ops.to_string()).expect("write the ops");
    let out = dir.file(name);
    let (from, with, to) = (arg(model), arg(&ops_path), arg(&out));
    let run = plumb(["edit", &from, "--ops", &with, "-o", &to]);
    assert_eq!(status_of(&run), 0, "stderr: {}", stderr_of(&run));
    out
}

/// The JSON reply of `search` with the given options.
fn search_json(model: &Path, options: &[&str]) -> Value {
    let file = arg(model);
    let mut args = vec!["search", file.as_str()];
    args.extend_from_slice(options);
    args.push("--json");
    let out = plumb(args);
    assert_eq!(status_of(&out), 0, "stderr: {}", stderr_of(&out));
    json_line(&out)
}

/// The id of the first element of a type.
fn first_id(model: &Path, ty: &str) -> u64 {
    search_json(model, &["--type", ty, "--limit", "1"])["elements"][0]["id"]
        .as_u64()
        .expect("an element of that type")
}

/// The JSON reply of `clash` with the given options, and its exit status.
fn clash(model: &Path, options: &[&str], json: bool) -> (i32, String) {
    let file = arg(model);
    let mut args = vec!["clash", file.as_str()];
    args.extend_from_slice(options);
    if json {
        args.push("--json");
    }
    let out = plumb(args);
    (status_of(&out), stdout_of(&out))
}

/// The text of a help screen with every run of white space made one space, because clap wraps
/// the help of an option at the width of the terminal.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Asserts that text holds no character that could start a new line, except the line feeds
/// that end each line.
fn assert_no_stray_control(text: &str) {
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "a control character in the output: {text:?}"
    );
}

/// Model text with a name that has a line feed, a tab and a bell in it, and a description and
/// tag with a carriage return and an escape: the element of the first duct.
fn model_with_odd_text(dir: &TempDir) -> (PathBuf, u64) {
    let (model, _) = write_model(dir, "odd.ifc", &default_opts());
    let duct = first_id(&model, "IfcDuctSegment");
    let ops = json!([
        {"op": "set_name", "id": duct, "value": "Duct\nL1\t\u{7}x"},
        {"op": "set_description", "id": duct, "value": "fire\rrated"},
        {"op": "set_tag", "id": duct, "value": "T\u{1b}[0m"}
    ]);
    (edited(dir, &model, &ops, "odd-edited.ifc"), duct)
}

#[test]
fn a_type_list_with_commas_searches_each_of_its_types() {
    let dir = TempDir::new("last-type-commas");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let walls = search_json(&model, &["--type", "IfcWall"])["count"]
        .as_u64()
        .expect("count");
    let doors = search_json(&model, &["--type", "IfcDoor"])["count"]
        .as_u64()
        .expect("count");
    assert!(walls > 0 && doors > 0, "the model has walls and doors");
    let both = search_json(&model, &["--type", "IfcWall,IfcDoor"]);
    assert_eq!(both["count"].as_u64(), Some(walls + doors), "{both}");
}

#[test]
fn comma_lists_and_repeated_type_options_add_up() {
    let dir = TempDir::new("last-type-mixed");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let mut total = 0;
    for ty in ["IfcBeam", "IfcColumn", "IfcSlab"] {
        total += search_json(&model, &["--type", ty])["count"]
            .as_u64()
            .expect("count");
    }
    assert!(total > 0);
    let mixed = search_json(
        &model,
        &["--type", "IfcBeam", "--type", "IfcColumn,IfcSlab"],
    );
    assert_eq!(mixed["count"].as_u64(), Some(total), "{mixed}");
}

#[test]
fn a_blank_piece_in_a_type_list_is_the_same_error_in_search_and_clash() {
    let dir = TempDir::new("last-type-blank");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let file = arg(&model);
    let tail = "has an empty IFC type name; separate the names with commas, and leave none blank";
    for list in ["IfcWall,", ",IfcWall", "IfcWall,,IfcDoor", ""] {
        let found = plumb(["search", file.as_str(), "--type", list]);
        assert_failure(&found);
        assert!(stderr_of(&found).contains(tail), "{}", stderr_of(&found));
        let checked = plumb(["clash", file.as_str(), "--a", list]);
        assert_failure(&checked);
        assert!(
            stderr_of(&checked).contains(tail),
            "{}",
            stderr_of(&checked)
        );
    }
    let checked_b = plumb(["clash", file.as_str(), "--b", "IfcBeam,"]);
    assert_failure(&checked_b);
    assert!(
        stderr_of(&checked_b).contains(tail),
        "{}",
        stderr_of(&checked_b)
    );
}

#[test]
fn search_description_finds_the_elements_whose_description_has_the_text() {
    let dir = TempDir::new("last-description");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let wall = first_id(&model, "IfcWall");
    let ops = json!([{"op": "set_description", "id": wall, "value": "Fire rated wall"}]);
    let edited_model = edited(&dir, &model, &ops, "described.ifc");
    let found = search_json(&edited_model, &["--description", "Fire"]);
    assert_eq!(found["count"], 1, "{found}");
    assert_eq!(found["elements"][0]["id"].as_u64(), Some(wall), "{found}");
    let none = search_json(&edited_model, &["--description", "no such words"]);
    assert_eq!(none["count"], 0, "{none}");
}

#[test]
fn the_help_of_search_explains_description_and_the_commas() {
    let text = flat(&stdout_of(&plumb(["search", "--help"])));
    assert!(
        text.contains("Part of the description, as set_description writes it."),
        "{text}"
    );
    assert!(text.contains("separated by commas"), "{text}");
}

#[test]
fn fail_on_clash_exits_three_when_set_a_is_empty() {
    let dir = TempDir::new("last-exit3-a");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, text) = clash(&model, &["--a", "IfcNothingHere", "--fail-on-clash"], false);
    assert_eq!(status, 3, "{text}");
    assert!(text.contains("clashes: 0"), "{text}");
    let (status, text) = clash(&model, &["--a", "IfcNothingHere", "--fail-on-clash"], true);
    assert_eq!(status, 3);
    let json: Value = serde_json::from_str(text.trim_end()).expect("JSON");
    assert_eq!(json["set_a"], 0);
    assert_eq!(json["total"], 0);
}

#[test]
fn fail_on_clash_exits_three_when_b_is_given_and_set_b_is_empty() {
    let dir = TempDir::new("last-exit3-b");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let options = [
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcNothingHere",
        "--fail-on-clash",
    ];
    let (status, text) = clash(&model, &options, false);
    assert_eq!(status, 3, "{text}");
    assert!(text.contains("set B: 0 element(s)"), "{text}");
    let (status, _) = clash(&model, &options, true);
    assert_eq!(status, 3);
}

#[test]
fn an_empty_set_exits_zero_without_fail_on_clash() {
    let dir = TempDir::new("last-exit0");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, _) = clash(&model, &["--a", "IfcNothingHere"], false);
    assert_eq!(status, 0);
    let (status, _) = clash(&model, &["--a", "IfcNothingHere"], true);
    assert_eq!(status, 0);
    let (status, _) = clash(
        &model,
        &["--a", "IfcDuctSegment", "--b", "IfcNothingHere"],
        false,
    );
    assert_eq!(status, 0);
}

#[test]
fn fail_on_clash_exits_zero_when_sets_are_checked_and_nothing_clashes() {
    let dir = TempDir::new("last-exit0-clean");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let options = [
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--tolerance",
        "100",
        "--fail-on-clash",
    ];
    let (status, text) = clash(&model, &options, true);
    assert_eq!(status, 0, "{text}");
    let json: Value = serde_json::from_str(text.trim_end()).expect("JSON");
    assert_eq!(json["total"], 0);
    assert!(json["set_a"].as_u64().unwrap_or(0) > 0);
}

#[test]
fn a_clash_run_without_b_says_checked_against_each_other_on_its_first_line() {
    let dir = TempDir::new("last-one-set");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, text) = clash(&model, &["--a", "IfcDuctSegment,IfcBeam"], false);
    assert_eq!(status, 0, "{text}");
    let (_, json_text) = clash(&model, &["--a", "IfcDuctSegment,IfcBeam"], true);
    let report: Value = serde_json::from_str(json_text.trim_end()).expect("JSON");
    let set_a = report["set_a"].as_u64().expect("set_a");
    assert!(set_a > 0, "{json_text}");
    let first = text.lines().next().expect("a first line");
    assert_eq!(
        first,
        format!("set A: {set_a} element(s), checked against each other")
    );
}

#[test]
fn the_one_set_line_is_printed_when_set_a_is_empty() {
    let dir = TempDir::new("last-one-set-empty");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (_, text) = clash(&model, &["--a", "IfcNothingHere"], false);
    assert_eq!(
        text.lines().next(),
        Some("set A: 0 element(s), checked against each other"),
        "{text}"
    );
}

#[test]
fn a_clash_run_with_b_keeps_both_counts_on_its_first_line() {
    let dir = TempDir::new("last-two-sets");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, text) = clash(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"], false);
    assert_eq!(status, 0);
    assert_eq!(
        text.lines().next(),
        Some("set A: 6 element(s); set B: 93 element(s)"),
        "{text}"
    );
}

#[test]
fn a_type_that_matches_nothing_prints_a_hint_and_fails_the_check_with_three() {
    let dir = TempDir::new("last-no-match");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, text) = clash(&model, &["--a", "IfcNothingHere", "--fail-on-clash"], false);
    assert_eq!(status, 3);
    assert!(text.lines().any(|l| l.starts_with("hint: ")), "{text}");
}

#[test]
fn a_line_feed_in_a_name_does_not_start_a_new_line_in_search() {
    let dir = TempDir::new("last-escape-search");
    let (model, duct) = model_with_odd_text(&dir);
    let file = arg(&model);
    let out = plumb(["search", file.as_str(), "--name", "Duct"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert_no_stray_control(&text);
    let listed = search_json(&model, &["--name", "Duct"]);
    let count = listed["count"].as_u64().expect("count") as usize;
    assert_eq!(text.lines().count(), count + 1, "{text}");
    let line = format!("#{duct} IfcDuctSegment");
    assert!(
        text.lines()
            .any(|l| l.starts_with(&line) && l.contains(r"name=Duct\nL1\t\u{7}x")),
        "{text}"
    );
}

#[test]
fn json_output_keeps_the_real_characters() {
    let dir = TempDir::new("last-escape-json");
    let (model, duct) = model_with_odd_text(&dir);
    let found = search_json(&model, &["--name", "Duct"]);
    let row = found["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .find(|row| row["id"].as_u64() == Some(duct))
        .expect("the duct");
    assert_eq!(row["name"], "Duct\nL1\t\u{7}x");
}

#[test]
fn show_prints_the_description_and_tag_on_one_line_each() {
    let dir = TempDir::new("last-escape-show");
    let (model, duct) = model_with_odd_text(&dir);
    let file = arg(&model);
    let id = duct.to_string();
    let out = plumb(["show", file.as_str(), id.as_str()]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert_no_stray_control(&text);
    assert!(text.contains("\n  description: fire\\rrated\n"), "{text}");
    assert!(text.contains("\n  tag: T\\u{1b}[0m\n"), "{text}");
    assert!(text.contains(r"name=Duct\nL1\t\u{7}x"), "{text}");
}

#[test]
fn search_details_prints_escaped_text_too() {
    let dir = TempDir::new("last-escape-details");
    let (model, _) = model_with_odd_text(&dir);
    let file = arg(&model);
    let out = plumb(["search", file.as_str(), "--name", "Duct", "--details"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert_no_stray_control(&text);
    assert!(text.contains("\n  description: fire\\rrated\n"), "{text}");
}

#[test]
fn a_clash_line_keeps_an_element_name_on_one_line() {
    let dir = TempDir::new("last-escape-clash");
    let (model, duct) = model_with_odd_text(&dir);
    let (status, text) = clash(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"], false);
    assert_eq!(status, 0);
    assert_no_stray_control(&text);
    let line = format!("  #{duct} IfcDuctSegment 'Duct");
    assert!(
        text.lines()
            .any(|l| l.starts_with(&line) && l.contains(r"'Duct\nL1\t\u{7}x'")),
        "{text}"
    );
}

#[test]
fn info_prints_a_storey_name_with_a_line_feed_on_one_line() {
    let dir = TempDir::new("last-escape-info");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let storey: u64 = std::fs::read_to_string(&model)
        .expect("the model")
        .lines()
        .find(|l| l.contains("=IFCBUILDINGSTOREY("))
        .and_then(|l| l[1..].split('=').next()?.parse().ok())
        .expect("a storey");
    let ops = json!([{"op": "set_name", "id": storey, "value": "Lev\nel"}]);
    let renamed = edited(&dir, &model, &ops, "storey.ifc");
    let file = arg(&renamed);
    let out = plumb(["info", file.as_str()]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert_no_stray_control(&text);
    assert!(
        text.lines().any(|l| l == r"  Lev\nel elevation 0.000 m"),
        "{text}"
    );
}

#[test]
fn the_help_of_clash_explains_the_order_the_point_and_the_overlap() {
    let text = flat(&stdout_of(&plumb(["clash", "--help"])));
    assert!(text.contains("The worst clash comes first"), "{text}");
    assert!(
        text.contains("equal ones are in the order of their numbers"),
        "{text}"
    );
    assert!(text.contains("middle of the box"), "{text}");
    assert!(
        text.contains("the narrowest width of what the two elements have in common"),
        "{text}"
    );
}

#[test]
fn the_help_of_clash_names_the_label_that_the_output_prints_for_overlap() {
    // The help must use the words the report prints: a hard clash line says "Hard overlap".
    let text = flat(&stdout_of(&plumb(["clash", "--help"])));
    assert!(
        text.contains("\"overlap\" (shown as \"Hard overlap\")"),
        "{text}"
    );
    let dir = TempDir::new("last-overlap-label");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let (status, out) = clash(&model, &["--a", "IfcDuctSegment", "--b", "IfcBeam"], false);
    assert_eq!(status, 0, "{out}");
    assert!(out.contains("Hard overlap "), "{out}");
}

#[test]
fn the_help_of_clash_states_the_exit_statuses_of_fail_on_clash() {
    let text = flat(&stdout_of(&plumb(["clash", "--help"])));
    assert!(
        text.contains("With --fail-on-clash the exit status is 2"),
        "{text}"
    );
    assert!(
        text.contains("3 when none is found and nothing was checked"),
        "{text}"
    );
    // The option's own help, as clap shows it under Options.
    assert!(text.contains("with status 3 when none is found"), "{text}");
}

#[test]
fn the_main_help_states_the_exit_statuses() {
    let text = flat(&stdout_of(&plumb(["--help"])));
    assert!(
        text.contains("Exit status: 0 when the command worked"),
        "{text}"
    );
    assert!(text.contains("3 when nothing was checked"), "{text}");
}

#[test]
fn marks_that_split_or_turn_a_line_are_escaped() {
    let dir = TempDir::new("last-marks");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let text = std::fs::read_to_string(&model).unwrap();
    // A line separator, and the marks that show the rest of the line from right to left.
    let odd = text.replacen("'Level 1'", r"'A\X2\2028202E20662069\X0\B'", 1);
    assert_ne!(odd, text);
    std::fs::write(&model, odd).unwrap();
    let file = arg(&model);
    let out = plumb(["info", file.as_str()]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let said = stdout_of(&out);
    assert!(
        said.contains(r"A\u{2028}\u{202e}\u{2066}\u{2069}B"),
        "{said}"
    );
    let marks = |c: char| matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    assert!(!said.contains(marks), "{said:?}");
}

/// Windows does not allow a line feed in a file name.
#[cfg(unix)]
#[test]
fn the_name_of_a_file_does_not_start_a_new_line() {
    let dir = TempDir::new("last-path-lines");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let odd = model.with_file_name("a\nelements: 999\u{1b}[2K.ifc");
    std::fs::rename(&model, &odd).unwrap();
    let file = arg(&odd);
    let lines = |text: &str| text.lines().filter(|l| l.starts_with("elements: ")).count();
    let out = plumb(["info", file.as_str()]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let said = stdout_of(&out);
    assert_no_stray_control(&said);
    assert_eq!(lines(&said), 1, "{said}");
    assert!(said.contains(r"a\nelements: 999\u{1b}[2K.ifc"), "{said}");

    let copy = arg(&odd.with_file_name("b\nelements: 999.ifc"));
    for args in [
        ["convert", file.as_str(), "-o", copy.as_str()],
        ["render", file.as_str(), "-o", copy.as_str()],
    ] {
        let out = plumb(args);
        assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
        assert_eq!(stdout_of(&out).lines().count(), 1, "{}", stdout_of(&out));
    }
    let out = plumb([
        "info",
        arg(&odd.with_file_name("no\nsuch\nfile.ifc")).as_str(),
    ]);
    assert_eq!(status_of(&out), 1);
    assert_eq!(stderr_of(&out).lines().count(), 1, "{}", stderr_of(&out));
}

#[test]
fn an_error_quotes_an_argument_on_one_line() {
    let odd = "7\u{c}error: forged\r\u{202e}\u{2028}x";
    let out = plumb(["search", "x.ifc", "--limit", odd]);
    assert_eq!(status_of(&out), 1);
    let said = stderr_of(&out);
    assert_eq!(said.lines().count(), 1, "{said:?}");
    let raw = |c: char| c != '\n' && (c.is_control() || matches!(c, '\u{2028}'..='\u{202e}'));
    assert!(!said.contains(raw), "{said:?}");
}

#[test]
fn a_file_without_a_command_is_told_what_is_missing() {
    let dir = TempDir::new("last-no-command");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let out = plumb([arg(&model).as_str()]);
    assert_eq!(status_of(&out), 1);
    assert!(
        stderr_of(&out).contains("plumb info FILE"),
        "{}",
        stderr_of(&out)
    );
    // What is no file is a wrong command, as before.
    let out = plumb(["inof"]);
    assert!(stderr_of(&out).contains("'inof'"), "{}", stderr_of(&out));
}

#[test]
fn an_empty_option_is_no_condition() {
    let dir = TempDir::new("last-empty-option");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let all = search_json(&model, &[])["count"].clone();
    for option in ["--name", "--storey", "--description"] {
        assert_eq!(search_json(&model, &[option, ""])["count"], all, "{option}");
    }
}

#[test]
fn a_delete_says_which_doors_it_leaves_behind() {
    let dir = TempDir::new("last-left-behind");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let wall = search_json(&model, &["--name", "W-L1-S"])["elements"][0]["id"].clone();
    let ops = dir.path().join("ops.json");
    std::fs::write(&ops, format!(r#"[{{"op":"delete","id":{wall}}}]"#)).unwrap();
    let target = arg(&dir.path().join("out.ifc"));
    let args = ["edit", &arg(&model), "--ops", &arg(&ops), "-o", &target].map(str::to_owned);
    let out = plumb(args.clone());
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let said = stdout_of(&out);
    let hint = "Still there, without the element that it sat in: #";
    assert!(
        said.lines()
            .any(|l| l.starts_with(&format!("hint: {hint}"))),
        "{said}"
    );
    let out = plumb(args.into_iter().chain(["--json".to_owned()]));
    let told: serde_json::Value = serde_json::from_str(&stdout_of(&out)).unwrap();
    assert!(
        told["hints"][0].as_str().unwrap().starts_with(hint),
        "{told}"
    );
}
