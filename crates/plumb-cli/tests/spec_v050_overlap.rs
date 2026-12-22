//! Acceptance tests for the clash lines of plumb-cli and for output to a pipe (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-cli).

mod common;

use common::{arg, default_opts, json_line, plumb, stderr_of, stdout_of, write_model, TempDir};

#[test]
fn a_clash_line_says_how_much_overlaps_or_how_far_it_is() {
    let dir = TempDir::new("v050-overlap");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let file = arg(&path);
    let args = |json: bool| {
        let mut a = vec!["clash", &file, "--a", "IfcDuctSegment", "--clearance", "1"];
        a.extend(["--b", "IfcBeam,IfcSlab"]);
        if json {
            a.push("--json");
        }
        a
    };
    let report = json_line(&plumb(args(true)));
    let out = plumb(args(false));
    assert!(out.status.success(), "{}", stderr_of(&out));
    let text = stdout_of(&out);
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("  #")).collect();
    let rows = report["clashes"].as_array().expect("clashes");
    assert_eq!(lines.len(), rows.len());
    let (mut hard, mut near) = (0, 0);
    for (line, row) in lines.iter().zip(rows) {
        let part = match row["overlap"].as_f64() {
            Some(overlap) => {
                hard += 1;
                assert_eq!(row["kind"], "hard");
                format!("  Hard overlap {overlap:.4} m at (")
            }
            None => {
                near += 1;
                let distance = row["distance"].as_f64().expect("a distance");
                format!("  Clearance distance {distance:.4} m at (")
            }
        };
        assert!(line.contains(&part), "{line} has no {part:?}");
    }
    assert!(hard > 0 && near > 0, "{hard} hard, {near} near");
}

#[cfg(target_os = "linux")]
#[test]
fn standard_output_can_be_the_output_file() {
    let dir = TempDir::new("v050-stdout");
    let (path, _) = write_model(&dir, "m.ifc", &default_opts());
    let model = std::fs::read_to_string(&path).unwrap();
    for target in ["/dev/stdout", "/proc/self/fd/1"] {
        let out = plumb(["convert", &arg(&path), "-o", target]);
        assert!(out.status.success(), "{target}: {}", stderr_of(&out));
        let text = stdout_of(&out);
        assert!(text.starts_with(&model), "{target}");
    }
}
