//! Acceptance suite for box shapes in the text output of plumb-cli (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-cli).

mod common;

use common::{arg, default_opts, json_line, plumb, stderr_of, stdout_of, write_model, TempDir};

/// A generated model whose first `marked` elements carry rvt-rs's box marker.
fn model(dir: &TempDir, name: &str, marked: usize) -> std::path::PathBuf {
    let (path, _) = write_model(dir, name, &default_opts());
    let text = std::fs::read_to_string(&path).expect("the model");
    let ids: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("=IFCBEAM(") || l.contains("=IFCDUCTSEGMENT("))
        .filter_map(|l| l.split('=').next())
        .take(marked)
        .collect();
    assert_eq!(ids.len(), marked);
    let extra = format!(
        "#9000001=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);\n\
         #9000002=IFCPROPERTYSET('0000000000000009000002',$,'RvtElementRecordGeometry',$,(#9000001));\n\
         #9000003=IFCRELDEFINESBYPROPERTIES('0000000000000009000003',$,$,$,({}),#9000002);\nENDSEC;\nEND-ISO",
        ids.join(",")
    );
    if marked > 0 {
        let text = text.replacen("ENDSEC;\nEND-ISO", &extra, 1);
        assert!(text.contains("#9000003="));
        std::fs::write(&path, text).expect("write the marked model");
    }
    path
}

#[test]
fn info_and_clash_explain_box_shapes() {
    let dir = TempDir::new("v050-boxes");
    let path = model(&dir, "marked.ifc", 5);

    let info = plumb(["info".to_string(), arg(&path)]);
    assert!(info.status.success(), "{}", stderr_of(&info));
    let text = stdout_of(&info);
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("elements: "))
        .expect("the elements line");
    let elements = &lines[at]["elements: ".len()..];
    assert_eq!(
        lines[at + 1],
        format!("hint: 5 of {elements} elements are drawn as their bounding box, because rvt-rs could not decode their shape. A clash with one of them is a possible clash.")
    );

    let args = |json: bool| {
        let mut a = vec!["clash".to_string(), arg(&path)];
        if json {
            a.push("--json".to_string());
        }
        a
    };
    let report = json_line(&plumb(args(true)));
    let total = report["total"].as_u64().expect("total");
    let boxes = report["box_shapes"].as_u64().expect("box_shapes");
    assert!(boxes > 0 && boxes < total, "{boxes} of {total}");

    let out = plumb(args(false));
    let text = stdout_of(&out);
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("clashes: "))
        .expect("the clashes line");
    assert_eq!(lines[at], format!("clashes: {total} (showing {total})"));
    assert_eq!(
        lines[at + 1],
        format!("box shapes: {boxes} of these clashes involve an element drawn as its bounding box, so they are possible clashes")
    );
    let marked = lines[at + 2..]
        .iter()
        .filter(|l| l.ends_with(" [box shape]"))
        .count() as u64;
    assert_eq!(marked, boxes);
    assert_eq!(lines.len() as u64, at as u64 + 2 + total);
    // It is the box that overlaps, so such a clash is not called hard.
    for line in &lines[at + 2..] {
        let possible = line.contains("  Possible overlap ");
        assert_eq!(possible, line.ends_with(" [box shape]"), "{line}");
        assert_ne!(possible, line.contains("  Hard overlap "), "{line}");
    }
}

#[test]
fn a_model_without_box_shapes_prints_what_it_did() {
    let dir = TempDir::new("v050-no-boxes");
    let path = model(&dir, "plain.ifc", 0);
    for command in ["info", "clash"] {
        for json in [false, true] {
            let mut args = vec![command.to_string(), arg(&path)];
            if json {
                args.push("--json".to_string());
            }
            let out = plumb(args);
            assert!(out.status.success(), "{}", stderr_of(&out));
            assert!(!stdout_of(&out).contains("box shape"), "{command}");
            assert!(!stdout_of(&out).contains("box_shape"), "{command}");
        }
    }
}

#[test]
fn hints_are_lines_of_the_text_output() {
    let dir = TempDir::new("v050-hints");
    let path = model(&dir, "plain.ifc", 0);
    let run = |args: &[&str]| {
        let mut all = vec![args[0].to_string(), arg(&path)];
        all.extend(args[1..].iter().map(|a| (*a).to_string()));
        let out = plumb(all);
        assert!(out.status.success(), "{}", stderr_of(&out));
        stdout_of(&out)
    };
    let text = run(&["search", "--type", "IfcWal"]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(lines[0], "0 element(s)");
    assert!(
        lines[1].starts_with("hint: No element is of type 'IfcWal'. Types in this model: '"),
        "{text}"
    );
    let text = run(&["clash", "--a", "IfcDuctt", "--b", "IfcBeam"]);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[1], "clashes: 0 (showing 0)");
    assert!(
        lines[2].starts_with("hint: Set A: No element is of type 'IfcDuctt'."),
        "{text}"
    );
    assert_eq!(lines.len(), 3, "{text}");

    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/rvt/synthetic-2024.rvt"
    );
    let out = plumb(["info", fixture]);
    let text = stdout_of(&out);
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| *l == "elements: 0")
        .expect("elements: 0");
    assert_eq!(lines[at + 1], "hint: No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty.");
}
