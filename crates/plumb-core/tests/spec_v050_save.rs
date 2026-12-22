//! Acceptance tests for safe saves (v0.5.0, docs/ARCHITECTURE.md, plumb-core "Safe saves"): a
//! failure leaves the file that was there as it was.

use plumb_core::{write_file, CoreError, EditOp, Session};
use std::io::Error;
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v050-save-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the scratch directory");
    dir
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .expect("read the directory")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn building() -> Session {
    let (text, _) = plumb_gen::generate(&plumb_gen::GenOptions {
        storeys: 1,
        bays_x: 1,
        bays_y: 1,
        ..plumb_gen::GenOptions::default()
    });
    Session::from_bytes(text.as_bytes()).expect("the generated building opens")
}

#[test]
fn a_write_that_fails_leaves_the_old_file() {
    let dir = scratch("fail");
    let path = dir.join("model.ifc");
    std::fs::write(&path, "the old model").unwrap();
    let big = vec![b'x'; 300_000];
    let result: Result<(), CoreError> = write_file(&path, |out| {
        out.write_all(&big)?;
        out.flush()?;
        Err(Error::other("disk full, says the test"))
    });
    let error = result.expect_err("the write failed").to_string();
    assert_eq!(error, "disk full, says the test");
    assert_eq!(std::fs::read(&path).unwrap(), b"the old model");
    assert_eq!(names(&dir), ["model.ifc"], "nothing is left behind");

    // The same for a file that did not exist: there is still none.
    let path = dir.join("new.ifc");
    let result: Result<(), CoreError> = write_file(&path, |out| {
        out.write_all(b"half")?;
        Err(Error::other("no"))
    });
    assert!(result.is_err());
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[test]
fn while_it_writes_the_old_file_is_whole() {
    let dir = scratch("during");
    let path = dir.join("model.ifc");
    std::fs::write(&path, "old").unwrap();
    let seen = write_file(&path, |out| {
        out.write_all(&vec![b'n'; 100_000])?;
        out.flush()?;
        std::fs::read(&path)
    })
    .expect("the write succeeds");
    assert_eq!(
        seen, b"old",
        "the value of the closure, read during the write"
    );
    assert_eq!(std::fs::read(&path).unwrap(), vec![b'n'; 100_000]);
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[test]
fn a_shorter_file_replaces_a_longer_one() {
    let dir = scratch("shorter");
    let path = dir.join("model.ifc");
    std::fs::write(&path, vec![b'o'; 10_000]).unwrap();
    write_file(&path, |out| out.write_all(b"short")).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"short");
}

#[test]
fn a_name_as_long_as_a_name_can_be_is_saved_and_replaced() {
    let dir = scratch("long");
    let path = dir.join(format!("{}.ifc", "n".repeat(251)));
    for text in ["first", "second"] {
        write_file(&path, |out| out.write_all(text.as_bytes())).expect("a name of 255 bytes");
        assert_eq!(std::fs::read(&path).unwrap(), text.as_bytes());
    }
    assert_eq!(names(&dir).len(), 1);
}

#[test]
fn a_revit_name_is_refused_before_anything_is_written() {
    let dir = scratch("revit");
    let mut called = false;
    let result = write_file(dir.join("model.rvt"), |_| {
        called = true;
        Ok(())
    });
    let error = result.expect_err("refused").to_string();
    assert!(error.contains("never writes Revit files"), "{error}");
    assert!(!called);
    assert!(names(&dir).is_empty());
}

#[test]
fn a_target_that_cannot_be_a_file_is_an_error() {
    let dir = scratch("odd");
    std::fs::create_dir(dir.join("folder.ifc")).unwrap();
    assert!(write_file(dir.join("folder.ifc"), |out| out.write_all(b"x")).is_err());
    assert!(dir.join("folder.ifc").is_dir());
    assert!(write_file(dir.join("missing").join("x.ifc"), |out| out.write_all(b"x")).is_err());
    assert_eq!(names(&dir), ["folder.ifc"]);
}

#[test]
fn a_session_saves_over_the_file_it_was_opened_from() {
    let dir = scratch("session");
    let path = dir.join("model.ifc");
    building().save(&path).expect("the first save");
    let first = std::fs::read(&path).unwrap();
    let mut session = Session::open(&path).expect("the saved model opens");
    let id = session.index().elements()[0].id;
    session
        .apply(&[EditOp::SetName {
            id,
            value: Some("Renamed".into()),
        }])
        .unwrap();
    let bytes = session.save(&path).expect("the second save");
    let second = std::fs::read(&path).unwrap();
    assert_eq!(bytes, second.len() as u64);
    assert_ne!(first, second);
    assert_eq!(second, session.file().to_step_string().into_bytes());
    assert_eq!(names(&dir), ["model.ifc"]);
}

#[cfg(unix)]
mod unix {
    use super::{names, scratch, write_file};
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

    #[test]
    fn permissions_are_kept_and_a_new_file_gets_the_usual_ones() {
        let dir = scratch("mode");
        let path = dir.join("model.ifc");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_file(&path, |out| out.write_all(b"new")).unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o640);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        // A new file has the mode any new file gets here.
        std::fs::write(dir.join("plain"), "x").unwrap();
        write_file(dir.join("fresh.ifc"), |out| out.write_all(b"x")).unwrap();
        assert_eq!(mode(&dir.join("fresh.ifc")), mode(&dir.join("plain")));
    }

    #[test]
    fn a_link_stays_a_link_and_its_target_is_replaced() {
        let dir = scratch("link");
        std::fs::create_dir(dir.join("real")).unwrap();
        let real = dir.join("real").join("model.ifc");
        std::fs::write(&real, "old").unwrap();
        // A chain of two links, one of them relative.
        symlink("real/model.ifc", dir.join("b.ifc")).unwrap();
        symlink(dir.join("b.ifc"), dir.join("a.ifc")).unwrap();
        write_file(dir.join("a.ifc"), |out| out.write_all(b"new")).unwrap();
        for link in ["a.ifc", "b.ifc"] {
            let meta = std::fs::symlink_metadata(dir.join(link)).unwrap();
            assert!(meta.file_type().is_symlink(), "{link}");
        }
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        assert_eq!(names(&dir.join("real")), ["model.ifc"]);
        // A link to a file that does not exist yet creates that file.
        symlink("real/later.ifc", dir.join("c.ifc")).unwrap();
        write_file(dir.join("c.ifc"), |out| out.write_all(b"later")).unwrap();
        assert_eq!(std::fs::read(dir.join("real/later.ifc")).unwrap(), b"later");
        assert_eq!(names(&dir.join("real")), ["later.ifc", "model.ifc"]);
    }

    #[test]
    fn a_read_only_file_is_not_replaced() {
        let dir = scratch("read-only");
        let path = dir.join("model.ifc");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
            return; // root may write to anything
        }
        assert!(write_file(&path, |out| out.write_all(b"new")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn a_folder_without_write_permission_still_allows_its_writable_files() {
        let dir = scratch("folder");
        let path = dir.join("model.ifc");
        std::fs::write(&path, "the old one").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let blocked = std::fs::File::create(dir.join("probe")).is_err();
        let result = write_file(&path, |out| out.write_all(b"new"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !blocked {
            return; // root may write to anything
        }
        result.expect("the file itself is writable");
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_device_is_written_directly() {
        write_file("/dev/null", |out| out.write_all(&[0; 5000])).expect("/dev/null takes it");
        let meta = std::fs::metadata("/dev/null").unwrap();
        assert!(!meta.is_file() && meta.rdev() != 0, "still a device");
    }
}

#[test]
fn a_file_that_has_changed_since_it_was_opened_is_not_replaced() {
    let dir = scratch("changed");
    let path = dir.join("model.ifc");
    building().save(&path).unwrap();
    let mut session = Session::open(&path).unwrap();
    let id = session.index().elements()[0].id;
    let rename = |name: &str| EditOp::SetName {
        id,
        value: Some(name.into()),
    };
    session.apply(&[rename("first")]).unwrap();
    // Its own save is no change.
    session.save(&path).unwrap();
    session.apply(&[rename("second")]).unwrap();
    session.save(&path).unwrap();

    // Another program writes the file: it stays, by whatever name it is saved.
    let newer = "a newer export";
    std::fs::write(&path, newer).unwrap();
    session.apply(&[rename("third")]).unwrap();
    let mut names_of_it = vec![
        path.clone(),
        dir.join("..")
            .join("spec_v050-save-changed")
            .join("model.ifc"),
    ];
    if cfg!(unix) {
        // A second name of the same file.
        let link = scratch("changed-link").join("link.ifc");
        std::fs::hard_link(&path, &link).unwrap();
        names_of_it.push(link);
    }
    for name in names_of_it {
        let error = session.save(&name).expect_err("it has changed").to_string();
        assert_eq!(
            error,
            format!(
                "another program has changed '{}' since plumb read or wrote it, and saving over it would lose that; save under another name",
                name.display()
            )
        );
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
    assert_eq!(names(&dir), ["model.ifc"]);

    // Another name works, also one that exists; and so does this one when the file is gone.
    session.save(dir.join("other.ifc")).unwrap();
    session.save(dir.join("other.ifc")).unwrap();
    std::fs::remove_file(&path).unwrap();
    session.save(&path).unwrap();
    assert!(Session::open(&path).is_ok());
}

#[cfg(unix)]
#[test]
fn nobody_else_can_read_the_new_file_while_it_is_written() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("private");
    let path = dir.join("model.ifc");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let modes = write_file(&path, |out| {
        out.write_all(b"new")?;
        out.flush()?;
        names(&dir)
            .into_iter()
            .map(|name| Ok(std::fs::metadata(dir.join(name))?.permissions().mode() & 0o777))
            .collect::<std::io::Result<Vec<u32>>>()
    })
    .unwrap();
    assert_eq!(modes, [0o600, 0o600], "the new file and the old one");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
