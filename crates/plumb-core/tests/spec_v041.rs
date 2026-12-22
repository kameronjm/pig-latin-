//! Acceptance suite for contract v0.4.1 in plumb-core: `check_write_target` and `save` through
//! it (independent of the implementation). Unix only: it makes symbolic links and a FIFO.
#![cfg(unix)]

use plumb_core::{check_write_target, CoreError, Session};
use plumb_rvt::CFB_MAGIC;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rvt")
        .join(name)
}

fn tmp_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v041-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

const IFC: &str = "ISO-10303-21;
HEADER;
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);
ENDSEC;
END-ISO-10303-21;
";

/// Asserts a refusal: `Invalid` whose message names the path and mentions Revit and IFC.
fn assert_refused(path: &Path) {
    match check_write_target(path) {
        Err(CoreError::Invalid(message)) => {
            assert!(message.contains("Revit"), "{message}");
            assert!(message.contains("IFC"), "{message}");
            assert!(
                message.contains(&path.display().to_string()),
                "message does not name {}: {message}",
                path.display()
            );
        }
        other => panic!("{} should be refused, got {other:?}", path.display()),
    }
}

fn assert_allowed(path: &Path) {
    if let Err(e) = check_write_target(path) {
        panic!("{} should be allowed, got {e:?}", path.display());
    }
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[test]
fn revit_extensions_are_refused_in_any_case() {
    let dir = tmp_dir("ext");
    for name in [
        "out.rvt",
        "OUT.RVT",
        "a.Rvt",
        "a.rfa",
        "a.RFA",
        "a.Rfa",
        "t.rte",
        "t.RTE",
        "t.rft",
        "t.Rft",
        "x.ifc.rvt",
    ] {
        let path = dir.join(name);
        assert_refused(&path);
        assert!(!exists(&path), "the check created {name}");
    }
}

#[test]
fn bare_revit_names_are_refused() {
    let dir = tmp_dir("bare");
    for name in [".rvt", ".RFA", ".rte", ".Rft"] {
        assert_refused(&dir.join(name));
    }
    assert_refused(&dir.join("sub").join(".rvt"));
}

#[test]
fn ordinary_names_are_allowed() {
    let dir = tmp_dir("ordinary");
    for name in [
        "x.ifc",
        "x.IFC",
        "x.rvt.ifc",
        "x",
        "rvt",
        "x.png",
        "x.rvtx",
        "x.rv",
        ".ifc",
        "x.rvt.png",
    ] {
        let path = dir.join(name);
        assert_allowed(&path);
        assert!(!exists(&path), "the check created {name}");
    }
}

#[test]
fn existing_files_are_judged_by_their_first_bytes() {
    let dir = tmp_dir("content");
    let cases: [(&str, Vec<u8>, bool); 6] = [
        ("magic.ifc", CFB_MAGIC.to_vec(), true),
        (
            "revit.ifc",
            std::fs::read(fixture("synthetic-2024.rvt")).expect("fixture"),
            true,
        ),
        ("prefix.ifc", CFB_MAGIC[..7].to_vec(), false),
        ("five.ifc", b"12345".to_vec(), false),
        ("empty.ifc", Vec::new(), false),
        ("model.ifc", IFC.as_bytes().to_vec(), false),
    ];
    for (name, bytes, refused) in cases {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).expect("write case");
        if refused {
            assert_refused(&path);
        } else {
            assert_allowed(&path);
        }
        assert_eq!(
            std::fs::read(&path).expect("read back"),
            bytes,
            "{name} changed"
        );
    }
}

#[test]
fn directories_missing_parents_and_fifos_are_allowed() {
    let dir = tmp_dir("special");
    assert_allowed(&dir);
    assert_allowed(&dir.join("no").join("such").join("dir").join("x.ifc"));
    let fifo = dir.join("pipe.ifc");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(status.success());
    // A FIFO must not be opened: opening it for reading would block with no writer.
    let (tx, rx) = std::sync::mpsc::channel();
    let p = fifo.clone();
    std::thread::spawn(move || {
        let _ = tx.send(check_write_target(&p).is_ok());
    });
    let ok = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("check_write_target blocked on a FIFO");
    assert!(ok, "a FIFO is allowed");
}

#[test]
fn links_are_followed_for_content_and_checked_for_names() {
    let dir = tmp_dir("links");
    let compound = dir.join("data.bin");
    std::fs::write(&compound, CFB_MAGIC).expect("write");
    let ifc = dir.join("model.ifc");
    std::fs::write(&ifc, IFC).expect("write");

    // A link to an existing compound file, whatever its own name.
    let to_compound = dir.join("a.ifc");
    symlink(&compound, &to_compound).expect("link");
    assert_refused(&to_compound);

    // A dangling link to a Revit name, relative and absolute.
    let rel = dir.join("b.ifc");
    symlink("missing.rvt", &rel).expect("link");
    assert_refused(&rel);
    let abs = dir.join("c.ifc");
    symlink(dir.join("missing2.RFA"), &abs).expect("link");
    assert_refused(&abs);
    assert!(!exists(&dir.join("missing.rvt")) && !exists(&dir.join("missing2.RFA")));

    // A dangling link to an ordinary name, and a link to an IFC file.
    let plain = dir.join("d.ifc");
    symlink("missing.ifc", &plain).expect("link");
    assert_allowed(&plain);
    let to_ifc = dir.join("e.ifc");
    symlink(&ifc, &to_ifc).expect("link");
    assert_allowed(&to_ifc);

    // A chain whose last link points at a missing .rvt.
    symlink("missing3.rvt", dir.join("f3.ifc")).expect("link");
    symlink("f3.ifc", dir.join("f2.ifc")).expect("link");
    symlink("f2.ifc", dir.join("f1.ifc")).expect("link");
    assert_refused(&dir.join("f1.ifc"));
}

#[test]
fn link_chains_longer_than_eight_and_loops_are_refused() {
    let dir = tmp_dir("chains");
    let ifc = dir.join("model.ifc");
    std::fs::write(&ifc, IFC).expect("write");
    // l1 -> l2 -> ... -> l8 -> model.ifc: 8 links.
    for k in 1..=8 {
        let next = if k == 8 {
            "model.ifc".to_string()
        } else {
            format!("l{}.ifc", k + 1)
        };
        symlink(&next, dir.join(format!("l{k}.ifc"))).expect("link");
    }
    assert_allowed(&dir.join("l1.ifc"));
    // (v0.5.0) These refusals say that plumb cannot tell, not that the file is a Revit file.
    let assert_unsure = |path: &Path| {
        let message = check_write_target(path).expect_err("refused").to_string();
        assert!(message.contains("cannot rule out"), "{message}");
        assert!(
            message.contains(&path.display().to_string()),
            "message does not name {}: {message}",
            path.display()
        );
    };
    // m0 -> l1: 9 links.
    symlink("l1.ifc", dir.join("m0.ifc")).expect("link");
    assert_unsure(&dir.join("m0.ifc"));
    // A loop.
    symlink("loop2.ifc", dir.join("loop1.ifc")).expect("link");
    symlink("loop1.ifc", dir.join("loop2.ifc")).expect("link");
    assert_unsure(&dir.join("loop1.ifc"));
}

#[test]
fn save_refuses_through_the_check_and_writes_nothing() {
    let dir = tmp_dir("save");
    let session = Session::from_bytes(IFC.as_bytes()).expect("parses");

    let bare = dir.join(".rvt");
    match session.save(&bare) {
        Err(CoreError::Invalid(m)) => assert!(m.contains("IFC") && m.contains("Revit"), "{m}"),
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert!(!exists(&bare));

    let link = dir.join("out.ifc");
    symlink("behind.rvt", &link).expect("link");
    assert!(matches!(session.save(&link), Err(CoreError::Invalid(_))));
    assert!(
        !exists(&dir.join("behind.rvt")),
        "save wrote behind the link"
    );

    let compound = dir.join("data.bin");
    std::fs::write(&compound, CFB_MAGIC).expect("write");
    let to_compound = dir.join("c.ifc");
    symlink(&compound, &to_compound).expect("link");
    assert!(matches!(
        session.save(&to_compound),
        Err(CoreError::Invalid(_))
    ));
    assert_eq!(std::fs::read(&compound).expect("read"), CFB_MAGIC.to_vec());

    let ok = dir.join("ok.ifc");
    session.save(&ok).expect("an ordinary path is written");
    assert!(Session::open(&ok).expect("re-opens").file().len() == 1);
}
