//! What plumb-cli says on stderr and in its hints (v0.5.0, docs/ARCHITECTURE.md, section plumb-cli):
//! the warning for a Revit file that was read only in part, the length options, the hints of `edit`
//! and `convert`, the help of `edit`, a closed stderr, and direction marks in names.

mod common;
use common::{
    arg, assert_failure, default_opts, json_line, plumb, status_of, stderr_of, stdout_of,
    write_model, TempDir,
};

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Output;

/// The synthetic Revit file of the fixtures.
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/rvt/synthetic-2024.rvt"
);

/// The first 16448 bytes of the fixture, cut inside its BasicFileInfo stream: a partial read.
const CUT: usize = 16448;

/// The end of the message for a length that is not a number of metres.
const METRES: &str = "a length is a number of metres, such as 0.05";

/// Writes the first `CUT` bytes of the fixture into `dir`.
fn cut_file(dir: &TempDir) -> PathBuf {
    let bytes = std::fs::read(FIXTURE).expect("the fixture is in the repository");
    let path = dir.file("cut.rvt");
    std::fs::write(&path, &bytes[..CUT]).expect("write the cut file");
    path
}

/// The warning for a file read only in part, as the contract words it.
fn warning_for(path: &Path) -> String {
    let name = path.display();
    format!("warning: only a part of '{name}' could be read, so elements may be missing or wrong; plumb info says why")
}

/// The lines of a text output that start with `hint: `.
fn hint_lines(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with("hint: ")).collect()
}

/// A command line written as words.
fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

/// The commands that read `file` and write something; `tag` names their outputs and `ops` is an
/// operations file with no operation in it.
fn commands(file: &str, dir: &TempDir, tag: &str, ops: &str) -> Vec<Vec<String>> {
    let out = |ext: &str| arg(&dir.file(&format!("{tag}{ext}")));
    let (png, ifc, edited) = (out(".png"), out(".ifc"), out("-edit.ifc"));
    let (png, ifc, edited) = (png.as_str(), ifc.as_str(), edited.as_str());
    vec![
        words(&["search", file]),
        words(&["search", file, "--json"]),
        words(&["clash", file]),
        words(&["clash", file, "--json"]),
        words(&["render", file, "-o", png]),
        words(&["convert", file, "-o", ifc]),
        words(&["convert", file, "-o", ifc, "--json"]),
        words(&["edit", file, "--ops", ops, "-o", edited]),
        words(&["edit", file, "--ops", ops, "-o", edited, "--json"]),
    ]
}

#[test]
fn a_partly_read_file_warns_once_and_keeps_the_status_of_the_whole_file() {
    let dir = TempDir::new("told-partial");
    let cut_path = cut_file(&dir);
    let ops = dir.file("empty.json");
    std::fs::write(&ops, "[]").expect("write the ops");
    let (cut, whole, ops) = (arg(&cut_path), arg(Path::new(FIXTURE)), arg(&ops));
    let warning = format!("{}\n", warning_for(&cut_path));
    let partly = commands(&cut, &dir, "cut", &ops);
    for (command, base) in partly.iter().zip(commands(&whole, &dir, "whole", &ops)) {
        let (out, theirs) = (plumb(command), plumb(&base));
        // Stderr holds exactly the warning line; the whole file has no warning at all.
        assert_eq!(stderr_of(&out), warning, "{command:?}");
        assert_eq!(stderr_of(&theirs), "", "{base:?}");
        // The exit status is the one of the whole file.
        assert_eq!(status_of(&out), status_of(&theirs), "{command:?}");
        if command.iter().any(|word| word == "--json") {
            // Stdout is still exactly one JSON document.
            json_line(&out);
        }
    }
}

#[test]
fn show_on_a_partly_read_file_warns_and_then_fails_for_its_own_reason() {
    let dir = TempDir::new("told-show");
    let cut = cut_file(&dir);
    let out = plumb(["show", arg(&cut).as_str(), "1"]);
    assert_eq!(status_of(&out), 1, "{}", stderr_of(&out));
    let error = "error: element reference '1' does not resolve";
    assert_eq!(stderr_of(&out), format!("{}\n{error}\n", warning_for(&cut)));
    assert_eq!(
        stdout_of(&out),
        "",
        "a failed show prints nothing on stdout"
    );
}

#[test]
fn info_and_bench_never_warn_and_an_ifc_file_never_warns() {
    let dir = TempDir::new("told-quiet");
    let cut = arg(&cut_file(&dir));
    // Only info says that the read was partial, and it says so on stdout.
    let info = plumb(["info", cut.as_str()]);
    assert_eq!(status_of(&info), 0, "{}", stderr_of(&info));
    assert_eq!(stderr_of(&info), "");
    assert!(
        stdout_of(&info).contains("partial read: the model is incomplete; the notes below say why"),
        "{}",
        stdout_of(&info)
    );
    let bench = plumb(["bench", cut.as_str(), "--runs", "1"]);
    assert!(
        !stderr_of(&bench).contains("warning"),
        "{}",
        stderr_of(&bench)
    );
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&model);
    for command in ["info", "search", "clash"] {
        let out = plumb([command, model.as_str()]);
        assert_eq!(status_of(&out), 0, "{command}: {}", stderr_of(&out));
        assert!(stderr_of(&out).is_empty(), "{command}");
    }
}

#[test]
fn a_length_that_is_not_metres_is_refused_with_the_sentence_of_the_contract() {
    let dir = TempDir::new("told-length");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&model);
    for (flag, value) in [("--tolerance", "5cm"), ("--clearance", "0,05")] {
        let out = plumb(["clash", model.as_str(), flag, value]);
        assert_failure(&out);
        assert_eq!(stderr_of(&out).lines().count(), 1, "{flag} {value}");
        assert!(
            stderr_of(&out).trim_end().ends_with(METRES),
            "{flag} {value}"
        );
    }
    for (flag, value) in [("--bay-size", "x"), ("--storey-height", "3m")] {
        let target = dir.file(&format!("gen-{value}.ifc"));
        let out = plumb(["gen", "-o", arg(&target).as_str(), flag, value]);
        assert_failure(&out);
        assert!(
            stderr_of(&out).trim_end().ends_with(METRES),
            "{flag} {value}"
        );
        assert!(!target.exists(), "gen wrote a file for {flag} {value}");
    }
}

#[test]
fn a_negative_number_is_refused_with_the_name_of_its_option() {
    let dir = TempDir::new("told-negative");
    let (model, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&model);
    // The text comes from the range check, not from clap's unknown-option message.
    let out = plumb(["clash", model.as_str(), "--tolerance", "-1"]);
    assert_failure(&out);
    assert_eq!(
        stderr_of(&out),
        "error: --tolerance must be a finite number >= 0, got -1\n"
    );
    let out = plumb(["clash", model.as_str(), "--clearance", "-0.5"]);
    assert_failure(&out);
    assert_eq!(
        stderr_of(&out),
        "error: --clearance must be a finite number >= 0, got -0.5\n"
    );
    let target = arg(&dir.file("gen.ifc"));
    for flag in ["--bay-size", "--storey-height"] {
        let out = plumb(["gen", "-o", target.as_str(), flag, "-3"]);
        assert_failure(&out);
        let expected = format!("error: {flag} must be a finite number > 0, got -3\n");
        assert_eq!(stderr_of(&out), expected);
    }
    // A count is refused by clap, which names the option and the value.
    let png = arg(&dir.file("a.png"));
    let counts = [
        words(&["search", &model, "--limit", "-1"]),
        words(&["clash", &model, "--limit", "-1"]),
        words(&["render", &model, "-o", &png, "--width", "-1"]),
        words(&["render", &model, "-o", &png, "--height", "-1"]),
        words(&["gen", "-o", &target, "--storeys", "-1"]),
        words(&["gen", "-o", &target, "--bays-x", "-1"]),
        words(&["gen", "-o", &target, "--bays-y", "-1"]),
        words(&["gen", "-o", &target, "--ducts", "-1"]),
        words(&["bench", &model, "--runs", "-1"]),
    ];
    for command in &counts {
        let out = plumb(command);
        assert_failure(&out);
        let flag = &command[command.len() - 2];
        let start = format!("error: invalid value '-1' for '{flag} <");
        assert!(stderr_of(&out).starts_with(&start), "{}", stderr_of(&out));
    }
    assert!(!Path::new(&target).exists() && !Path::new(&png).exists());
}

/// The row of the one element that `search` finds for a type and a name.
fn row_of(model: &str, ty: &str, name: &str) -> Value {
    let reply = json_line(&plumb([
        "search", model, "--type", ty, "--name", name, "--json",
    ]));
    assert_eq!(reply["count"], 1, "{ty} named {name}: {reply}");
    reply["elements"][0].clone()
}

/// The number after `#` on the one line of the model text that holds `kind` and `text`.
fn entity_id_in(path: &Path, kind: &str, text: &str) -> u64 {
    let content = std::fs::read_to_string(path).expect("the model text");
    let found: Vec<&str> = content
        .lines()
        .filter(|l| l.contains(kind) && l.contains(text))
        .collect();
    assert_eq!(found.len(), 1, "one {kind} line with {text}");
    let id = found[0].split('=').next().expect("an entity line");
    id[1..].parse().expect("an entity number after the #")
}

/// Runs `edit` on `model` with the operations `ops`, writing `name` in `dir`.
fn edit_run(dir: &TempDir, model: &str, ops: &Value, name: &str, json: bool) -> Output {
    let ops_path = dir.file(&format!("{name}.ops.json"));
    std::fs::write(&ops_path, ops.to_string()).expect("write the ops");
    let (ops_arg, target) = (arg(&ops_path), arg(&dir.file(name)));
    let mut args = vec![
        "edit",
        model,
        "--ops",
        ops_arg.as_str(),
        "-o",
        target.as_str(),
    ];
    if json {
        args.push("--json");
    }
    plumb(args)
}

#[test]
fn a_deleted_wall_names_the_door_that_stays_in_a_hint_and_in_json() {
    let dir = TempDir::new("told-wall");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&path);
    let wall = row_of(&model, "IfcWall", "W-L1-S")["id"].clone();
    let door = row_of(&model, "IfcDoor", "D-L1")["id"].clone();
    let ops = json!([{"op": "delete", "id": wall}]);
    let sentence =
        format!("Still there, without the element that it sat in: #{door} IfcDoor 'D-L1'.");
    let out = edit_run(&dir, &model, &ops, "no-wall.ifc", false);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert_eq!(
        hint_lines(&stdout_of(&out)),
        vec![format!("hint: {sentence}")]
    );
    let told = json_line(&edit_run(&dir, &model, &ops, "no-wall-json.ifc", true));
    assert_eq!(told["hints"], json!([sentence]), "{told}");
}

#[test]
fn a_deleted_door_names_the_opening_that_stays_in_its_wall() {
    let dir = TempDir::new("told-door");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&path);
    let door = row_of(&model, "IfcDoor", "D-L1")["id"].clone();
    let wall = row_of(&model, "IfcWall", "W-L1-S")["id"].clone();
    // Openings are not listed as elements, so the id comes from the text of the model.
    let opening = entity_id_in(&path, "IFCOPENINGELEMENT(", "'Opening D-L1'");
    let ops = json!([{"op": "delete", "id": door}]);
    let sentence = format!(
        "Still there, with nothing in it: the opening #{opening} in #{wall} IfcWall 'W-L1-S'. Delete the opening too to close it."
    );
    let out = edit_run(&dir, &model, &ops, "no-door.ifc", false);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert_eq!(
        hint_lines(&stdout_of(&out)),
        vec![format!("hint: {sentence}")]
    );
    let told = json_line(&edit_run(&dir, &model, &ops, "no-door-json.ifc", true));
    assert_eq!(told["hints"], json!([sentence]), "{told}");
}

#[test]
fn a_deleted_opening_names_its_door_which_then_clashes_with_the_wall() {
    let dir = TempDir::new("told-opening");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&path);
    let door = row_of(&model, "IfcDoor", "D-L1")["id"].clone();
    let wall = row_of(&model, "IfcWall", "W-L1-S")["id"].clone();
    let opening = entity_id_in(&path, "IFCOPENINGELEMENT(", "'Opening D-L1'");
    let clashes = |file: &str| {
        let args = ["clash", file, "--a", "IfcDoor", "--b", "IfcWall", "--json"];
        json_line(&plumb(args))["clashes"].clone()
    };
    assert_eq!(clashes(&model), json!([]), "a door in its opening");
    let ops = json!([{"op": "delete", "id": opening}]);
    let out = edit_run(&dir, &model, &ops, "closed.ifc", false);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert_eq!(
        hint_lines(&stdout_of(&out)),
        vec![format!(
            "hint: Still there, without its opening: #{door} IfcDoor 'D-L1' in #{wall} IfcWall 'W-L1-S'."
        )]
    );
    let found = clashes(&arg(&dir.file("closed.ifc")));
    assert_eq!(found.as_array().map(Vec::len), Some(1), "{found}");
    assert_eq!(found[0]["a"]["id"], door);
    assert_eq!(found[0]["b"]["id"], wall);
    // The door is as wide as its opening was, and the wall 0.2 m thick.
    assert_eq!(found[0]["overlap"], 0.2, "{found}");
}

#[test]
fn an_edit_that_leaves_nothing_behind_prints_no_hint_and_no_hints_key() {
    let dir = TempDir::new("told-none");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&path);
    let wall = row_of(&model, "IfcWall", "W-L1-S")["id"].clone();
    let ops = json!([{"op": "set_description", "id": wall, "value": "Checked"}]);
    let out = edit_run(&dir, &model, &ops, "described.ifc", false);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    assert!(
        hint_lines(&stdout_of(&out)).is_empty(),
        "{}",
        stdout_of(&out)
    );
    // The JSON is the reply of a successful edit, so the missing key is not an error's omission.
    let told = json_line(&edit_run(&dir, &model, &ops, "described-json.ifc", true));
    assert!(told["changeset"].is_object(), "{told}");
    assert!(told.get("hints").is_none(), "{told}");
}

#[test]
fn the_help_of_edit_says_what_a_move_takes_along_and_what_a_delete_leaves() {
    let out = plumb(["edit", "--help"]);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let text = stdout_of(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for part in [
        "A move is in metres",
        "What belongs to the element goes along: its openings with their doors and windows",
        "A delete takes the openings of the element along. The doors and windows in them stay",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

/// A generated model whose first `marked` beams and duct segments carry the reader's box marker
/// (the marking of tests/spec_v050_boxes.rs).
fn boxed_model(dir: &TempDir, name: &str, marked: usize) -> PathBuf {
    let (path, _) = write_model(dir, name, &default_opts());
    let text = std::fs::read_to_string(&path).expect("the model");
    let ids: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("=IFCBEAM(") || l.contains("=IFCDUCTSEGMENT("))
        .filter_map(|l| l.split('=').next())
        .take(marked)
        .collect();
    assert_eq!(ids.len(), marked, "the model has enough beams and ducts");
    let extra = format!(
        "#9000001=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);\n\
         #9000002=IFCPROPERTYSET('0000000000000009000002',$,'RvtElementRecordGeometry',$,(#9000001));\n\
         #9000003=IFCRELDEFINESBYPROPERTIES('0000000000000009000003',$,$,$,({}),#9000002);\nENDSEC;\nEND-ISO",
        ids.join(",")
    );
    std::fs::write(&path, text.replacen("ENDSEC;\nEND-ISO", &extra, 1)).expect("write the model");
    path
}

#[test]
fn convert_prints_the_box_shape_hint_as_a_line_and_in_json() {
    let dir = TempDir::new("told-boxes");
    let model = arg(&boxed_model(&dir, "boxed.ifc", 5));
    let target = arg(&dir.file("boxed-out.ifc"));
    let told = json_line(&plumb([
        "convert",
        model.as_str(),
        "-o",
        target.as_str(),
        "--json",
    ]));
    // Five elements carry the marker, so five of the model's elements are drawn as boxes.
    let elements = told["elements"].as_u64().expect("elements");
    let head = format!("5 of {elements} elements are drawn as their bounding box, because ");
    let tail = ". A clash with one of them is a possible clash.";
    let hints = told["hints"].as_array().expect("hints");
    assert_eq!(hints.len(), 1, "{told}");
    let sentence = hints[0].as_str().expect("a sentence");
    assert!(
        sentence.starts_with(&head) && sentence.ends_with(tail),
        "{told}"
    );
    let text = stdout_of(&plumb(["convert", model.as_str(), "-o", target.as_str()]));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].starts_with("wrote '"), "{text}");
    assert_eq!(lines[1], format!("hint: {sentence}"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_command_keeps_its_exit_status_when_stderr_is_closed() {
    let dir = TempDir::new("told-closed");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let missing = arg(&dir.file("missing.ifc"));
    // The shell closes stderr for plumb only.
    let closed = |file: &str| -> i32 {
        let out = std::process::Command::new("sh")
            .args(["-c", r#"exec "$0" "$@" 2>&-"#])
            .arg(env!("CARGO_BIN_EXE_plumb"))
            .args(["info", file])
            .output()
            .expect("run sh");
        status_of(&out)
    };
    assert_eq!(closed(&missing), 1);
    assert_eq!(closed(&arg(&path)), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn an_error_whose_stderr_cannot_be_written_keeps_its_exit_status() {
    // Rust reopens a closed stderr at start, so a closed one never fails a write. /dev/full fails
    // every write, which is the case that a write which is not checked must survive.
    let dir = TempDir::new("told-full");
    let missing = arg(&dir.file("missing.ifc"));
    let out = std::process::Command::new("sh")
        .args(["-c", r#"exec "$0" "$@" 2>/dev/full"#])
        .arg(env!("CARGO_BIN_EXE_plumb"))
        .args(["info", missing.as_str()])
        .output()
        .expect("run sh");
    assert_eq!(status_of(&out), 1);
}

#[test]
fn direction_marks_in_a_name_are_escaped_in_text_and_kept_in_json() {
    let dir = TempDir::new("told-marks");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = arg(&path);
    let wall = row_of(&model, "IfcWall", "W-L1-S");
    let guid = wall["global_id"].as_str().expect("a GlobalId");
    // U+061C, U+200E and U+200F, as a name might carry them.
    let marked = "A\u{61c}B\u{200e}C\u{200f}D";
    let ops = json!([{"op": "set_name", "id": wall["id"], "value": marked}]);
    let out = edit_run(&dir, &model, &ops, "marked.ifc", false);
    assert_eq!(status_of(&out), 0, "{}", stderr_of(&out));
    let edited = arg(&dir.file("marked.ifc"));
    let said = stdout_of(&plumb(["search", edited.as_str(), "--guid", guid]));
    assert!(
        said.contains("name=A\\u{61c}B\\u{200e}C\\u{200f}D storey=Level 1"),
        "the marks are escaped as hexadecimal: {said}"
    );
    assert!(
        !said.contains(['\u{61c}', '\u{200e}', '\u{200f}']),
        "{said:?}"
    );
    let reply = json_line(&plumb([
        "search",
        edited.as_str(),
        "--guid",
        guid,
        "--json",
    ]));
    assert_eq!(reply["elements"][0]["name"], marked, "{reply}");
}
