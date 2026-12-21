//! Runs the examples of README.md, so that what it shows is what plumb prints.
//!
//! In a `console` block, a line that starts with `$ plumb ` is a command, and the lines after it,
//! up to the next command, are its output. A line `...` stands for one or more lines. A block
//! after `<!-- file: NAME -->` is the contents of the file NAME, which later commands use. All
//! commands run in one empty folder that also has the repository's `fixtures/rvt`.
//!
//! `PLUMB_WRITE_README=1 cargo test -p plumb-cli --test readme` writes the current output into
//! README.md, except where the example has a `...` line.

mod common;

use common::TempDir;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Splits a command line at blanks; double quotes keep blanks together.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ' ' if !quoted => {
                if started {
                    out.push(std::mem::take(&mut word));
                }
                started = false;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    assert!(!quoted, "an open quote in: {line}");
    if started {
        out.push(word);
    }
    out
}

/// Runs a `plumb ...` line in `dir` and returns what a terminal would show.
fn run(dir: &Path, line: &str) -> Vec<String> {
    let words = words(line);
    assert_eq!(words[0], "plumb", "{line}");
    let out = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .args(&words[1..])
        .current_dir(dir)
        .output()
        .expect("run plumb");
    let mut text = String::from_utf8(out.stdout).expect("UTF-8");
    let errors = String::from_utf8(out.stderr).expect("UTF-8");
    assert_eq!(
        errors.is_empty(),
        out.status.code() != Some(1),
        "{line}: {errors}"
    );
    text.push_str(&errors);
    text.lines().map(|l| l.trim_end().to_string()).collect()
}

/// Whether `got` is what `shown` says, with `...` for one or more lines.
fn matches(shown: &[String], got: &[String]) -> bool {
    match shown.split_first() {
        None => got.is_empty(),
        Some((line, rest)) if line.trim() == "..." => {
            (1..=got.len()).any(|skipped| matches(rest, &got[skipped..]))
        }
        Some((line, rest)) => got
            .split_first()
            .is_some_and(|(first, others)| first == line && matches(rest, others)),
    }
}

#[test]
fn the_examples_print_what_the_readme_shows() {
    let path = repository().join("README.md");
    let text = std::fs::read_to_string(&path).expect("README.md");
    let dir = TempDir::new("readme");
    let fixtures = dir.file("fixtures/rvt");
    std::fs::create_dir_all(&fixtures).unwrap();
    let fixture = "synthetic-2024.rvt";
    std::fs::copy(
        repository().join("fixtures/rvt").join(fixture),
        fixtures.join(fixture),
    )
    .expect("the fixture");

    let write = std::env::var_os("PLUMB_WRITE_README").is_some();
    let (mut out, mut wrong, mut commands) = (Vec::<String>::new(), Vec::new(), 0);
    let mut lines = text.lines().map(str::to_string).peekable();
    let mut file: Option<String> = None;
    while let Some(line) = lines.next() {
        if let Some(name) = line
            .strip_prefix("<!-- file: ")
            .and_then(|rest| rest.strip_suffix(" -->"))
        {
            file = Some(name.to_string());
        }
        out.push(line.clone());
        let Some(info) = line.strip_prefix("```") else {
            continue;
        };
        let mut block = Vec::new();
        loop {
            let line = lines.next().expect("the block is closed");
            if line == "```" {
                break;
            }
            block.push(line);
        }
        if let Some(name) = file.take() {
            let contents = block.join("\n") + "\n";
            std::fs::write(dir.file(&name), contents).unwrap();
        }
        if info != "console" {
            out.extend(block);
            out.push("```".into());
            continue;
        }
        let mut block = block.into_iter().peekable();
        while let Some(line) = block.next() {
            let command = line.strip_prefix("$ ").unwrap_or_else(|| {
                panic!("a console block must start with a command: {line}");
            });
            let mut shown = Vec::new();
            while let Some(next) = block.next_if(|l| !l.starts_with("$ ")) {
                shown.push(next.trim_end().to_string());
            }
            let got = run(dir.path(), command);
            commands += 1;
            out.push(line.clone());
            if matches(&shown, &got) || (write && shown.iter().any(|l| l.trim() == "...")) {
                out.extend(shown);
            } else {
                wrong.push(format!(
                    "{line}\n--- README.md\n{}\n--- plumb\n{}\n",
                    shown.join("\n"),
                    got.join("\n")
                ));
                out.extend(got);
            }
        }
        out.push("```".into());
    }
    assert!(commands >= 10, "only {commands} examples found");
    if write {
        std::fs::write(&path, out.join("\n") + "\n").expect("write README.md");
        return;
    }
    assert!(
        wrong.is_empty(),
        "{} of {commands} examples differ (PLUMB_WRITE_README=1 writes the new output):\n\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn the_readme_names_every_command_and_every_crate() {
    let text = std::fs::read_to_string(repository().join("README.md")).expect("README.md");
    let help = Command::new(env!("CARGO_BIN_EXE_plumb"))
        .arg("--help")
        .output()
        .expect("run plumb");
    let help = String::from_utf8(help.stdout).unwrap();
    let commands = help
        .lines()
        .skip_while(|l| *l != "Commands:")
        .skip(1)
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.split_whitespace().next())
        .filter(|name| *name != "help");
    let mut count = 0;
    for name in commands {
        count += 1;
        assert!(
            text.contains(&format!("| `{name}` |")),
            "README.md does not list the command {name}"
        );
    }
    assert!(count >= 10, "{help}");
    for entry in std::fs::read_dir(repository().join("crates")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            text.contains(&format!("| `{name}` |")),
            "README.md does not list the crate {name}"
        );
    }
}
