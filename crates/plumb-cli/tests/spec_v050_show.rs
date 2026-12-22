//! Acceptance suite for `plumb show` and the help texts of plumb-cli (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-cli).

mod common;

use common::{arg, default_opts, plumb, stderr_of, stdout_of, write_model, TempDir};
use plumb_core::{EditOp, Session};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A generated model with a wall type that has a property set, a box marker on that wall, and a
/// description and a property of every kind on it. Returns the path and the wall's id.
fn model(dir: &TempDir) -> (PathBuf, u64) {
    let (path, _) = write_model(dir, "m.ifc", &default_opts());
    let text = std::fs::read_to_string(&path).expect("the model");
    let wall: u64 = text
        .lines()
        .find(|l| l.contains("=IFCWALL("))
        .and_then(|l| l[1..].split('=').next()?.parse().ok())
        .expect("a wall");
    let extra = format!(
        "#9000001=IFCPROPERTYSINGLEVALUE('Fire',$,IFCLABEL('2 HR'),$);\n\
         #9000002=IFCPROPERTYSET('0000000000000009000002',$,'Pset_OfTheType',$,(#9000001));\n\
         #9000003=IFCWALLTYPE('0000000000000009000003',$,'Type W',$,$,(#9000002),$,$,$,.STANDARD.);\n\
         #9000004=IFCRELDEFINESBYTYPE('0000000000000009000004',$,$,$,(#{wall}),#9000003);\n\
         #9000005=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);\n\
         #9000006=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(3),$);\n\
         #9000007=IFCPROPERTYSINGLEVALUE('Width',$,IFCREAL(0.25),$);\n\
         #9000008=IFCPROPERTYSINGLEVALUE('External',$,IFCBOOLEAN(.T.),$);\n\
         #9000009=IFCPROPERTYSINGLEVALUE('Unknown',$,$,$);\n\
         #9000010=IFCPROPERTYSET('0000000000000009000010',$,'RvtElementRecordGeometry',$,(#9000005,#9000006,#9000007,#9000008,#9000009));\n\
         #9000011=IFCRELDEFINESBYPROPERTIES('0000000000000009000011',$,$,$,(#{wall}),#9000010);\nENDSEC;\nEND-ISO"
    );
    let text = text.replacen("ENDSEC;\nEND-ISO", &extra, 1);
    assert!(text.contains("#9000011="));
    std::fs::write(&path, text).expect("write the model");
    let ops = dir.file("ops.json");
    let list = format!(
        r#"[{{"op":"set_description","id":{wall},"value":"Check with structure"}},
            {{"op":"set_object_type","id":{wall},"value":"Type W"}},
            {{"op":"set_tag","id":{wall},"value":"4711"}}]"#
    );
    std::fs::write(&ops, list).expect("write the ops");
    let edited = dir.file("edited.ifc");
    let (from, with, to) = (arg(&path), arg(&ops), arg(&edited));
    let out = plumb(["edit", &from, "--ops", &with, "-o", &to]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    (edited, wall)
}

/// What the MCP tool `query` replies for one element.
fn queried(path: &Path, reference: &str) -> Value {
    use plumb_mcp::{Content, ToolHandler};
    let mut tools = plumb_core::PlumbTools::new(Session::open(path).expect("open"));
    let reply = tools.call("query", serde_json::json!({ "element": reference }));
    assert!(!reply.is_error);
    match &reply.content[0] {
        Content::Text(text) => serde_json::from_str(text).expect("JSON"),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn show_prints_every_detail_of_an_element() {
    let dir = TempDir::new("v050-show");
    let (path, wall) = model(&dir);
    let file = arg(&path);
    let out = plumb(["show", &file, &format!("#{wall}")]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let text = stdout_of(&out);
    let lines: Vec<&str> = text.lines().collect();

    let found = plumb(["search", &file, "--type", "IfcWall"]);
    let row = stdout_of(&found)
        .lines()
        .find(|l| l.starts_with(&format!("#{wall} ")))
        .expect("the wall in the search output")
        .to_owned();
    assert_eq!(lines[0], row);
    assert_eq!(
        &lines[1..4],
        [
            "  description: Check with structure",
            "  object type: Type W",
            "  tag: 4711"
        ]
    );
    assert!(lines[4].starts_with("  bounds: min ("), "{}", lines[4]);
    assert_eq!(
        lines[5],
        "  shape: drawn as its bounding box, because rvt-rs could not decode its shape"
    );
    let own = lines
        .iter()
        .position(|l| *l == "  RvtElementRecordGeometry")
        .expect("the element's set");
    assert_eq!(
        &lines[own + 1..own + 6],
        [
            "    BodySource = partition_element_record_bbox",
            "    Count = 3",
            "    Width = 0.25",
            "    External = true",
            "    Unknown = -",
        ]
    );
    let of_type = lines
        .iter()
        .position(|l| *l == "  Pset_OfTheType (from the type)")
        .expect("the type's set");
    assert_eq!(lines[of_type + 1], "    Fire = 2 HR");
    assert!(own < of_type);
}

#[test]
fn show_json_is_what_the_mcp_query_gives_for_an_element() {
    let dir = TempDir::new("v050-show-json");
    let (path, wall) = model(&dir);
    let file = arg(&path);
    let session = Session::open(&path).expect("open");
    let storey = session.index().storeys()[0].id;
    let guid = session
        .index()
        .elements()
        .iter()
        .find(|e| e.id != wall)
        .expect("another element")
        .global_id
        .clone();
    // A #id, a bare id twice, a GlobalId, a tag as a Revit ElementId and a storey.
    let references = [
        format!("#{wall}"),
        wall.to_string(),
        guid,
        wall.to_string(),
        "eid:4711".to_string(),
        format!("#{storey}"),
    ];
    let mut args = vec!["show".to_string(), file];
    args.extend(references.iter().cloned());
    args.push("--json".to_string());
    let out = plumb(&args);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let text = stdout_of(&out);
    assert_eq!(text.lines().count(), 1);
    let value: Value = serde_json::from_str(&text).expect("one JSON document");
    let shown = value["elements"].as_array().expect("elements");
    assert_eq!(value.as_object().expect("an object").len(), 1);
    assert_eq!(shown.len(), references.len());
    for (reference, element) in references.iter().zip(shown) {
        assert_eq!(element, &queried(&path, reference), "{reference}");
    }
    assert_eq!(shown[0]["id"], wall);
    assert_eq!(shown[4]["id"], wall);
    assert_eq!(shown[0]["box_shape"], true);
    assert!(shown[5]["bounds"].is_null());
}

#[test]
fn show_separates_elements_with_an_empty_line_and_keeps_their_order() {
    let dir = TempDir::new("v050-show-many");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let session = Session::open(&path).expect("open");
    let ids: Vec<u64> = session.index().elements()[..3]
        .iter()
        .rev()
        .map(|e| e.id)
        .collect();
    let mut args = vec!["show".to_string(), arg(&path)];
    args.extend(ids.iter().map(u64::to_string));
    let out = plumb(&args);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let text = stdout_of(&out);
    let blocks: Vec<&str> = text.split("\n\n").collect();
    assert_eq!(blocks.len(), 3);
    for (id, block) in ids.iter().zip(blocks) {
        assert!(block.starts_with(&format!("#{id} Ifc")), "{block}");
    }
}

#[test]
fn show_prints_nothing_when_a_reference_does_not_resolve() {
    let dir = TempDir::new("v050-show-bad");
    let (path, wall) = model(&dir);
    let file = arg(&path);
    let good = wall.to_string();
    for bad in ["#1", "99999999", "eid:1", "nonsense", ""] {
        for json in [false, true] {
            let mut args = vec!["show", &file, &good, bad];
            if json {
                args.push("--json");
            }
            let out = plumb(&args);
            assert_eq!(out.status.code(), Some(1), "{bad:?}");
            assert_eq!(stdout_of(&out), "", "{bad:?}");
            assert_eq!(
                stderr_of(&out),
                format!("error: element reference '{bad}' does not resolve\n")
            );
        }
    }
    let out = plumb(["show", &file]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_of(&out).contains("REF"), "{}", stderr_of(&out));
}

#[test]
fn the_help_of_edit_shows_every_operation_in_a_form_that_works() {
    for flag in ["-h", "--help"] {
        let out = plumb(["edit", flag]);
        assert!(out.status.success());
        let text = stdout_of(&out);
        let examples: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with(r#"{"op":"#))
            .collect();
        let mut names = Vec::new();
        for example in &examples {
            let op: EditOp = serde_json::from_str(example)
                .unwrap_or_else(|e| panic!("the example {example} is wrong: {e}"));
            let value = serde_json::to_value(&op).expect("JSON");
            names.push(value["op"].as_str().expect("op").to_owned());
        }
        assert_eq!(
            names,
            [
                "set_name",
                "set_description",
                "set_object_type",
                "set_tag",
                "move",
                "set_property",
                "remove_property",
                "delete"
            ]
        );
    }
}

#[test]
fn the_help_lists_show_and_its_examples_use_options_that_exist() {
    let all = stdout_of(&plumb(["--help"]));
    assert!(
        all.lines().any(|l| l.trim_start().starts_with("show ")),
        "{all}"
    );
    for command in ["search", "clash"] {
        let text = stdout_of(&plumb([command, "--help"]));
        let (options, examples) = text.split_once("\nExample").expect("examples");
        for word in examples.split_whitespace().filter(|w| w.starts_with("--")) {
            assert!(
                options.contains(&format!("{word} ")) || options.contains(&format!("{word}\n")),
                "{command}: {word}"
            );
        }
        assert!(examples.contains(&format!("plumb {command} model.rvt")));
    }
}

#[test]
fn render_draws_a_clash() {
    let dir = TempDir::new("v050-render-clash");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let file = arg(&path);
    let report = common::json_line(&plumb([
        "clash",
        &file,
        "--a",
        "IfcDuctSegment",
        "--b",
        "IfcBeam",
        "--limit",
        "1",
        "--json",
    ]));
    let id = |side: &str| report["clashes"][0][side]["id"].to_string();
    let (a, b) = (id("a"), id("b"));
    let png = arg(&dir.file("clash.png"));
    let out = plumb(["render", &file, "-o", &png, "--clash", &a, &b]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    let first = std::fs::read(&png).expect("the picture");
    let turned = arg(&dir.file("turned.png"));
    let out = plumb(["render", &file, "-o", &turned, "--clash", &b, &a]);
    assert!(out.status.success(), "{}", stderr_of(&out));
    assert_ne!(first, std::fs::read(&turned).expect("the picture"));

    for (args, message) in [
        (vec!["--clash", a.as_str()], "2 values"),
        (
            vec!["--clash", &a, &b, "--clash", &a, &b],
            "--clash takes two elements and can be given once, but there are 4",
        ),
        (
            vec!["--clash", &a, &b, "--highlight", &a],
            "give clash, or highlight and focus, not both",
        ),
    ] {
        let mut all = vec!["render", &file, "-o", &turned];
        all.extend(args);
        let out = plumb(&all);
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr_of(&out).contains(message), "{}", stderr_of(&out));
    }
}

#[test]
fn search_with_details_shows_every_match() {
    let dir = TempDir::new("v050-search-details");
    let (path, _) = model(&dir);
    let file = arg(&path);
    let filter = ["search", &file, "--type", "IfcWall", "--storey", "Level 1"];
    let plain = common::json_line(&plumb(filter.iter().chain(&["--json"])));
    let ids: Vec<String> = plain["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].to_string())
        .collect();
    assert_eq!(ids.len(), 4);

    // As JSON: the page of the search with what `show` gives for each element.
    let detailed = common::json_line(&plumb(filter.iter().chain(&["--details", "--json"])));
    let mut show = vec!["show", &file, "--json"];
    show.extend(ids.iter().map(String::as_str));
    let shown = common::json_line(&plumb(&show));
    assert_eq!(detailed["elements"], shown["elements"]);
    assert_eq!(detailed["count"], 4);
    assert_eq!(detailed["truncated"], false);
    assert!(detailed.get("hints").is_none());

    // As text: the count, then what `show` prints.
    show.remove(2);
    let expected = format!("4 element(s)\n\n{}", stdout_of(&plumb(&show)));
    assert_eq!(
        stdout_of(&plumb(filter.iter().chain(&["--details"]))),
        expected
    );

    // The limit and the hints are those of the search.
    let one = common::json_line(&plumb(filter.iter().chain(&[
        "--details",
        "--limit",
        "1",
        "--json",
    ])));
    assert_eq!(one["elements"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&one["count"], &one["truncated"]),
        (&4.into(), &true.into())
    );
    let none = plumb(["search", &file, "--type", "IfcPipe", "--details"]);
    let text = stdout_of(&none);
    assert!(
        text.starts_with("0 element(s)\nhint: No element is of type 'IfcPipe'."),
        "{text}"
    );
    assert_eq!(text.lines().count(), 2);
    let none = common::json_line(&plumb([
        "search",
        &file,
        "--name",
        "zzz",
        "--details",
        "--json",
    ]));
    assert_eq!(none["elements"], serde_json::json!([]));
}

#[test]
fn properties_are_an_object() {
    let dir = TempDir::new("v050-properties");
    let (path, wall) = model(&dir);
    let value = common::json_line(&plumb(["show", &arg(&path), &wall.to_string(), "--json"]));
    let sets = value["elements"][0]["property_sets"].as_array().unwrap();
    let set = sets
        .iter()
        .find(|s| s["name"] == "RvtElementRecordGeometry")
        .unwrap();
    assert_eq!(
        set["properties"],
        serde_json::json!({
            "BodySource": "partition_element_record_bbox",
            "Count": 3,
            "Width": 0.25,
            "External": true,
            "Unknown": null
        })
    );
}

#[test]
fn the_main_help_shows_every_command_in_a_form_that_works() {
    let dir = TempDir::new("v050-main-help");
    let (path, _) = write_model(&dir, "tower.rvt.ifc", &default_opts());
    let edits = dir.file("edits.json");
    std::fs::write(&edits, r#"[{"op":"set_name","id":609,"value":"N"}]"#).unwrap();
    let help = stdout_of(&plumb(["--help"]));
    let mut commands = std::collections::BTreeSet::new();
    for line in help.lines().map(str::trim) {
        if !(line.starts_with("plumb ") && line.contains("tower.rvt")) {
            continue;
        }
        // Words in quotes belong together: every second piece between the quotes.
        let words: Vec<String> = line
            .split('"')
            .enumerate()
            .flat_map(|(i, piece)| match i % 2 {
                0 => piece.split_whitespace().map(String::from).collect(),
                _ => vec![piece.to_string()],
            })
            .skip(1)
            .map(|word| match word.as_str() {
                "tower.rvt" => arg(&path),
                "edits.json" => arg(&edits),
                w if w.ends_with(".ifc") || w.ends_with(".png") => arg(&dir.file(w)),
                _ => word,
            })
            .collect();
        commands.insert(words[0].clone());
        let out = plumb(&words);
        assert!(out.status.success(), "{line}: {}", stderr_of(&out));
    }
    let expected = [
        "clash", "convert", "edit", "info", "render", "search", "show",
    ];
    assert_eq!(commands.into_iter().collect::<Vec<_>>(), expected);
}

#[test]
fn the_main_help_names_keys_that_the_json_output_has() {
    fn keys(value: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, inner) in map {
                    out.insert(key.clone());
                    keys(inner, out);
                }
            }
            serde_json::Value::Array(list) => list.iter().for_each(|inner| keys(inner, out)),
            _ => {}
        }
    }
    let dir = TempDir::new("v050-main-help-keys");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let file = arg(&path);
    let help = stdout_of(&plumb(["--help"]));
    let (_, json) = help.split_once("With --json").unwrap();
    let mut command = "";
    let mut seen = 0;
    for line in json.lines().skip(1) {
        // A line that starts a command has its name first; the others go on with the last one.
        if line.starts_with("  ") && !line.starts_with("   ") {
            command = line.split_whitespace().next().unwrap();
        }
        let args: &[&str] = match command {
            "search" => &["search", &file, "--type", "IfcWall", "--json"],
            "show" => &["show", &file, "687", "--json"],
            "clash" => &[
                "clash",
                &file,
                "--a",
                "IfcDuctSegment",
                "--b",
                "IfcBeam",
                "--json",
            ],
            other => panic!("no example for {other:?} in {line:?}"),
        };
        let mut found = std::collections::BTreeSet::new();
        keys(&common::json_line(&plumb(args)), &mut found);
        for key in line.split('"').skip(1).step_by(2) {
            assert!(found.contains(key), "{command} has no {key:?}: {found:?}");
            seen += 1;
        }
    }
    assert_eq!(seen, 25, "{json}");
}
