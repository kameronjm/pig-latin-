//! Acceptance suite for contract v0.4.2 in plumb-core: the write guard's Revit names and messages (guard2), pristine bytes on save (convert_bytes), search and clash counts under a limit (counts), GlobalId errors and no-op transactions (edit_msgs), Revit diagnostics: partial, notes and Revit names that are not Revit files (revit_diag).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

/// Contract v0.4.2, plumb-core `check_write_target` (guard2): more Revit names (trailing `.` and
/// ` `, an NTFS stream suffix) and one exact message per reason.
mod guard2 {
    use plumb_core::{check_write_target, CoreError};
    use std::path::{Path, PathBuf};

    fn tmp_dir(test: &str) -> PathBuf {
        let dir =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v042-guard2-{test}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// The v0.4.2 message for `path` and `reason`, written out from the contract.
    fn message(path: &Path, reason: &str) -> String {
        format!(
            "plumb never writes Revit files: '{}' {reason}, so nothing was written; write IFC instead",
            path.display()
        )
    }

    /// The message of a refusal; panics if `path` is allowed.
    fn refusal(path: &Path) -> String {
        match check_write_target(path) {
            Err(CoreError::Invalid(message)) => message,
            other => panic!("{} should be refused, got {other:?}", path.display()),
        }
    }

    fn exists(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok()
    }

    /// Rule 1 (v0.4.2): each candidate loses its trailing `.` and ` `, and the part before the
    /// first `:` is a candidate too.
    #[test]
    fn revit_names_with_trailing_dots_spaces_or_a_stream_suffix_are_refused() {
        let dir = tmp_dir("names");
        for name in [
            "out.rvt.",
            "out.rvt ",
            "out.RVT. .",
            "out.rvt:x",
            "out.rvt::$DATA",
            "family.rfa:Zone.Identifier",
            "t.Rte.. ",
            ".rvt.",
        ] {
            let path = dir.join(name);
            assert_eq!(
                refusal(&path),
                message(&path, "is a Revit file name"),
                "{name:?}"
            );
            assert!(!exists(&path), "{name:?} was created");
        }
    }

    /// Guard (rule 1): names with no Revit candidate stay allowed.
    #[test]
    fn guard_names_without_a_revit_candidate_are_allowed() {
        let dir = tmp_dir("allowed");
        for name in [
            "out.rvt.ifc",
            "a:b.ifc",
            "out.ifc.",
            "out.rvt2",
            "x.rvt.png ",
            "...",
            "a:out.rvt.png",
        ] {
            let path = dir.join(name);
            assert!(
                check_write_target(&path).is_ok(),
                "{name:?} should be allowed"
            );
        }
    }

    /// Rule 1 message (v0.4.2).
    #[test]
    fn a_revit_name_has_the_name_message() {
        let path = tmp_dir("name_message").join("model.rvt");
        assert_eq!(refusal(&path), message(&path, "is a Revit file name"));
    }

    /// Rule 3 message (v0.4.2): Revit content under an IFC name; the file is not changed.
    #[test]
    fn existing_revit_content_has_the_content_message() {
        let path = tmp_dir("content_message").join("model.ifc");
        let mut bytes = plumb_rvt::CFB_MAGIC.to_vec();
        bytes.extend_from_slice(b"and more");
        std::fs::write(&path, &bytes).expect("write");
        assert_eq!(refusal(&path), message(&path, "is an existing Revit file"));
        assert_eq!(
            std::fs::read(&path).expect("read"),
            bytes,
            "the file changed"
        );
    }

    /// Rule order: a Revit name is reported as a name even when the file also holds Revit content.
    #[test]
    fn the_name_rule_comes_before_the_content_rule() {
        let path = tmp_dir("order").join("model.rvt.");
        std::fs::write(&path, plumb_rvt::CFB_MAGIC).expect("write");
        assert_eq!(refusal(&path), message(&path, "is a Revit file name"));
    }

    /// Rule 3 (v0.4.2): a regular file whose first bytes cannot be read. On Linux,
    /// `/proc/self/mem` is a regular file whose read at offset 0 fails, even for root.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_unreadable_existing_file_has_the_unreadable_message() {
        let path = Path::new("/proc/self/mem");
        if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
            return; // not available on this system
        }
        let got = refusal(path);
        // (v0.5.0) The message no longer says that the file is a Revit file.
        let start = format!(
            "'{}' exists but its first bytes cannot be read (",
            path.display()
        );
        assert!(got.starts_with(&start), "{got}");
        assert!(
            got.ends_with(
                "), so plumb cannot rule out that it is a Revit file, and nothing was written"
            ),
            "{got}"
        );
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::symlink;

        /// Rule 2 message (v0.4.2): it names the resolved target that is a Revit name.
        #[test]
        fn a_link_to_a_revit_name_names_the_resolved_target() {
            let dir = tmp_dir("link_message");
            let link = dir.join("out.ifc");
            symlink("model.rvt", &link).expect("link");
            let target = dir.join("model.rvt");
            assert_eq!(
                refusal(&link),
                message(
                    &link,
                    &format!("is a link to the Revit file name '{}'", target.display())
                )
            );
            assert!(!exists(&target), "the target was created");
        }

        /// Rule 2 (v0.4.2): the first Revit name on a two-link chain, with a trailing dot.
        #[test]
        fn a_chain_names_its_first_revit_target() {
            let dir = tmp_dir("chain_message");
            let link = dir.join("out.ifc");
            symlink("mid.ifc", &link).expect("link");
            symlink("model.RFA.", dir.join("mid.ifc")).expect("link");
            assert_eq!(
                refusal(&link),
                message(
                    &link,
                    &format!(
                        "is a link to the Revit file name '{}'",
                        dir.join("model.RFA.").display()
                    )
                )
            );
        }

        /// Rule 2 message (v0.4.2): a loop of non-Revit names.
        #[test]
        fn a_loop_has_the_chain_message() {
            let dir = tmp_dir("loop_message");
            let a = dir.join("a.ifc");
            symlink("b.ifc", &a).expect("link");
            symlink("a.ifc", dir.join("b.ifc")).expect("link");
            // (v0.5.0) The message no longer says that the link is a Revit file.
            assert_eq!(
                refusal(&a),
                format!(
                    "'{}' is a chain of more than 8 symbolic links or a loop, so plumb cannot rule out that it is a Revit file, and nothing was written",
                    a.display()
                )
            );
        }

        /// Rule 3 through a link: the message names the argument, not the target.
        #[test]
        fn revit_content_behind_a_link_has_the_content_message() {
            let dir = tmp_dir("content_link");
            std::fs::write(dir.join("model.dat"), plumb_rvt::CFB_MAGIC).expect("write");
            let link = dir.join("out.ifc");
            symlink("model.dat", &link).expect("link");
            assert_eq!(refusal(&link), message(&link, "is an existing Revit file"));
        }
    }
}

// Contract v0.4.2, plumb-core: Session save writes the pristine bytes of an unedited model, the
// re-serialized model otherwise, the undo rule behind "unedited", and the MCP edit save reply.
// Inline module for crates/plumb-core/tests/spec_v042.rs (one module per item, see RULINGS.md).
mod convert_bytes {
    use plumb_core::{EditOp, PlumbTools, Session};
    use plumb_mcp::{Content, ToolHandler, ToolResult};
    use serde_json::{json, Value};
    use std::fs;
    use std::path::PathBuf;

    /// A hand-written IFC model that is not plumb's writing style: a comment line, CRLF line ends,
    /// the spelled number 0.000000 and 1.E-5, and text after END-ISO-10303-21;. Entity #2 is the
    /// IFCWALL whose Name (attribute 2) is 'W1'. The parser skips the comment and ignores the
    /// trailing text (plumb-step parse.rs: comments in skip_space, file() returns after END).
    const HAND_IFC: &str = "ISO-10303-21;\r\n\
HEADER;\r\n\
FILE_DESCRIPTION(('ViewDefinition [X]'),'2;1');\r\n\
FILE_SCHEMA(('IFC4'));\r\n\
ENDSEC;\r\n\
/* hand-written, not plumb's writing style */\r\n\
DATA;\r\n\
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\r\n\
#2=IFCWALL('0YvctVUKr0kugbFTf53O9M',$,'W1',$,$,$,$,$,$);\r\n\
#3=IFCTESTVALUE(0.000000,1.E-5);\r\n\
ENDSEC;\r\n\
END-ISO-10303-21;\r\n\
trailing text\r\n";

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt")
            .join(name)
    }

    fn fixture_bytes(name: &str) -> Vec<u8> {
        fs::read(fixture(name)).unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"))
    }

    /// A scratch directory for one test, emptied first.
    fn scratch(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("spec_v042-convert_bytes-{test}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create the scratch directory");
        dir
    }

    /// Saves `session` to a fresh file in the scratch directory and returns the bytes written.
    fn saved(session: &Session, test: &str) -> Vec<u8> {
        let path = scratch(test).join("out.ifc");
        let count = session.save(&path).expect("save writes the file");
        let written = fs::read(&path).expect("read back the saved file");
        // (v0.4.2) `save` returns the number of bytes it wrote.
        assert_eq!(count, written.len() as u64, "the byte count save returns");
        written
    }

    /// Asserts equal bytes. The message gives both lengths, the first differing offset and the
    /// start of the written text.
    fn assert_bytes(actual: &[u8], expected: &[u8], what: &str) {
        if actual != expected {
            let at = actual
                .iter()
                .zip(expected)
                .position(|(a, b)| a != b)
                .unwrap_or(actual.len().min(expected.len()));
            let shown = String::from_utf8_lossy(&actual[..actual.len().min(300)]);
            panic!(
                "{what}: {} bytes written, {} expected; first difference at byte {at}; \
                 the written bytes start {shown:?}",
                actual.len(),
                expected.len()
            );
        }
    }

    /// SetName on entity #2 of HAND_IFC (its Name is attribute 2).
    fn rename(value: &str) -> EditOp {
        EditOp::SetName {
            id: 2,
            value: Some(value.to_string()),
        }
    }

    fn text_of(result: &ToolResult) -> &str {
        match &result.content[0] {
            Content::Text(text) => text.as_str(),
            other => panic!("first item is not text: {other:?}"),
        }
    }

    fn json_of(result: &ToolResult) -> Value {
        assert!(!result.is_error, "unexpected error: {}", text_of(result));
        serde_json::from_str(text_of(result)).expect("the text item is JSON")
    }

    /// Contract v0.4.2, plumb-core Session semantics, 'Pristine bytes' and the save bullet: an
    /// unedited Revit session saves the STEP text of the import, which is byte for byte the
    /// fixture synthetic-2024.ifc (the SOURCE_DATE_EPOCH=0 rvt-ifc output). The premise is pinned
    /// by plumb-rvt's check_synthetic (crates/plumb-rvt/tests/spec.rs:51-56). FAILS on the skeleton:
    /// Session::save re-serializes with StepFile::write (session.rs:319-324), which drops the
    /// provenance comment line `/* Revit 2024 export; ... */` of the fixture (fixture line 7).
    #[test]
    fn unedited_revit_session_saves_the_import_bytes() {
        let expected = fixture_bytes("synthetic-2024.ifc");
        let opened =
            Session::open(fixture("synthetic-2024.rvt")).expect("the synthetic Revit file opens");
        assert_eq!(opened.undo_depth(), 0, "a new session has no undo history");
        assert_bytes(
            &saved(&opened, "revit_open"),
            &expected,
            "Session::open of synthetic-2024.rvt, saved unedited",
        );
        let bytes = fixture_bytes("synthetic-2024.rvt");
        let from_bytes = Session::from_bytes(&bytes).expect("the synthetic Revit bytes open");
        assert_bytes(
            &saved(&from_bytes, "revit_from_bytes"),
            &expected,
            "Session::from_bytes of the synthetic Revit bytes, saved unedited",
        );
    }

    /// Contract v0.4.2, Session semantics, 'Pristine bytes' and 'Unedited': an unedited IFC session
    /// saves a byte copy of its input, with the comment, CRLF line ends, number spelling and
    /// trailing text kept. FAILS on the skeleton: save re-serializes (session.rs:319-324), which
    /// drops the comment, writes LF line ends and drops the trailing text.
    #[test]
    fn unedited_ifc_session_saves_a_byte_copy_of_its_input() {
        let hand = Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        assert_eq!(hand.undo_depth(), 0, "a new session has no undo history");
        assert_bytes(
            &saved(&hand, "ifc_hand"),
            HAND_IFC.as_bytes(),
            "Session::from_bytes of the hand-written IFC, saved unedited",
        );
        let fixture_text = fixture_bytes("synthetic-2024.ifc");
        let opened = Session::open(fixture("synthetic-2024.ifc")).expect("the IFC fixture opens");
        assert_bytes(
            &saved(&opened, "ifc_fixture"),
            &fixture_text,
            "Session::open of synthetic-2024.ifc, saved unedited",
        );
    }

    /// Contract v0.4.2, Session semantics (B3) and 'Unedited': a Revit session whose only edit is
    /// undone is unedited, so save writes the import bytes again (the rename is no longer in the
    /// file). FAILS on the skeleton: save re-serializes the model (session.rs:319-324).
    #[test]
    fn unedited_revit_session_after_an_undone_edit_saves_the_import_bytes() {
        let mut session =
            Session::open(fixture("synthetic-2024.rvt")).expect("the synthetic Revit file opens");
        let project = session
            .file()
            .iter()
            .find(|entity| entity.is("IFCPROJECT"))
            .map(|entity| entity.id)
            .expect("the import holds an IFCPROJECT");
        session
            .apply(&[EditOp::SetName {
                id: project,
                value: Some("Renamed project".to_string()),
            }])
            .expect("the project can be renamed");
        assert_eq!(session.undo_depth(), 1, "one edit on the undo stack");
        session.undo().expect("undo the rename");
        assert_eq!(session.undo_depth(), 0, "the undo stack is empty again");
        assert_bytes(
            &saved(&session, "revit_undone"),
            &fixture_bytes("synthetic-2024.ifc"),
            "Session::open of synthetic-2024.rvt, edited then undone, saved",
        );
    }

    /// Contract v0.4.2, Session semantics (B3): undo of every edit leaves the session unedited,
    /// whatever redo_depth is, so save writes the input bytes. Two edits are undone, so the redo
    /// stack holds two transactions. FAILS on the skeleton: save re-serializes the model.
    #[test]
    fn edits_all_undone_leave_the_session_unedited() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        session.apply(&[rename("X")]).expect("first edit");
        session.apply(&[rename("Y")]).expect("second edit");
        assert_eq!(session.undo_depth(), 2, "two edits on the undo stack");
        session.undo().expect("undo the second edit");
        session.undo().expect("undo the first edit");
        assert_eq!(session.undo_depth(), 0, "every edit is undone");
        assert_eq!(
            session.redo_depth(),
            2,
            "both undone edits are on the redo stack"
        );
        assert_bytes(
            &saved(&session, "all_undone"),
            HAND_IFC.as_bytes(),
            "IFC session with every edit undone, saved",
        );
    }

    /// Contract v0.4.2, Session semantics (B3) and the undo-stack rule (plumb-edit, contract line
    /// 730: a no-op transaction with an empty changeset records nothing): a same-value rename has
    /// an empty changeset, so it leaves undo_depth at 0 and the session unedited; save writes the
    /// input bytes. FAILS on the skeleton twice: Editor::apply pushes the empty transaction
    /// (plumb-edit lib.rs:153-157), so undo_depth is 1, and save re-serializes.
    #[test]
    fn a_transaction_that_changed_nothing_leaves_the_session_unedited() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        let changes = session
            .apply(&[rename("W1")])
            .expect("a same-value rename is a valid edit");
        assert!(
            changes.added.is_empty() && changes.modified.is_empty() && changes.removed.is_empty(),
            "a same-value rename has an empty changeset: {changes:?}"
        );
        assert_eq!(
            session.undo_depth(),
            0,
            "a transaction with an empty changeset records nothing"
        );
        assert_bytes(
            &saved(&session, "no_op"),
            HAND_IFC.as_bytes(),
            "IFC session after a transaction that changed nothing, saved",
        );
    }

    /// Contract v0.4.2, plumb-edit `apply` (line 730): a transaction whose changeset is empty
    /// records nothing and the redo stack is kept. Here an edit is undone (redo_depth 1), then a
    /// same-value rename runs: redo_depth stays 1, undo_depth stays 0, and save writes the input
    /// bytes. FAILS on the skeleton: Editor::apply pushes a transaction and clears the redo stack
    /// (plumb-edit lib.rs:153-157), so redo_depth is 0.
    #[test]
    fn a_transaction_that_changed_nothing_keeps_the_redo_stack() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        session.apply(&[rename("X")]).expect("the rename applies");
        session.undo().expect("one edit to undo");
        assert_eq!(session.redo_depth(), 1, "redo_depth before the no-op");
        let changes = session
            .apply(&[rename("W1")])
            .expect("a same-value rename is accepted");
        assert!(
            changes.added.is_empty() && changes.modified.is_empty() && changes.removed.is_empty(),
            "the changeset of a same-value rename must be empty, got {changes:?}"
        );
        assert_eq!(
            session.redo_depth(),
            1,
            "redo_depth after a transaction that changed nothing (kept)"
        );
        assert_eq!(
            session.undo_depth(),
            0,
            "undo_depth after a transaction that changed nothing"
        );
        assert_bytes(
            &saved(&session, "noop_redo"),
            HAND_IFC.as_bytes(),
            "session after a changeless transaction with a redo stack",
        );
    }

    /// Contract v0.4.2, Session semantics (guard): an edit still on the undo stack makes the
    /// session edited, so save writes the re-serialized model, also after an undo and a redo.
    #[test]
    fn guard_an_edit_on_the_undo_stack_saves_the_re_serialized_model() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        session.apply(&[rename("X")]).expect("apply");
        let edited = session.file().to_step_string().into_bytes();
        assert_ne!(
            edited,
            HAND_IFC.as_bytes(),
            "the re-serialized text differs from the input"
        );
        assert_bytes(
            &saved(&session, "edited"),
            &edited,
            "edited IFC session, saved",
        );
        session.undo().expect("undo");
        session.redo().expect("redo");
        assert_eq!(
            session.undo_depth(),
            1,
            "the edit is back on the undo stack"
        );
        assert_bytes(
            &saved(&session, "redone"),
            &edited,
            "edited IFC session after undo and redo, saved",
        );
    }

    /// Contract v0.4.2, Session semantics (guard): "A redo makes it edited again." After an edit,
    /// an undo and a redo, save writes the re-serialized model, not the input bytes. Passes on
    /// v0.4.1, which always re-serializes.
    #[test]
    fn guard_a_redo_makes_the_session_edited_again() {
        let mut session = Session::from_bytes(HAND_IFC.as_bytes()).expect("the model parses");
        session.apply(&[rename("X")]).expect("the rename applies");
        session.undo().expect("one edit to undo");
        session.redo().expect("one edit to redo");
        assert_eq!(session.undo_depth(), 1, "undo_depth after the redo");
        assert_eq!(session.redo_depth(), 0, "redo_depth after the redo");
        let edited = session.file().to_step_string().into_bytes();
        assert_ne!(
            edited.as_slice(),
            HAND_IFC.as_bytes(),
            "the re-serialized model must differ from the input"
        );
        assert_bytes(
            &saved(&session, "redone_guard"),
            &edited,
            "session after a redo",
        );
    }

    /// Contract v0.4.2, Session semantics (guard): two edits that bring the text back to the
    /// original still leave the session edited, because the rule looks at the undo stack and not
    /// at the text. Save writes the re-serialized model.
    #[test]
    fn guard_edits_that_restore_the_text_still_count_as_edits() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        session.apply(&[rename("X")]).expect("first edit");
        session
            .apply(&[rename("W1")])
            .expect("second edit restores the name");
        assert_eq!(session.undo_depth(), 2, "both edits are on the undo stack");
        let re_serialized = session.file().to_step_string().into_bytes();
        assert_ne!(
            re_serialized,
            HAND_IFC.as_bytes(),
            "the restored text is still re-serialized, not the input"
        );
        assert_bytes(
            &saved(&session, "restored"),
            &re_serialized,
            "IFC session whose edits restore the text, saved",
        );
    }

    /// Contract v0.4.2, Session semantics (guard): "`from_file` keeps none." A session built from a
    /// parsed StepFile keeps no bytes, so its save writes the re-serialized model.
    #[test]
    fn guard_a_session_from_a_parsed_file_saves_the_re_serialized_model() {
        let file = plumb_step::StepFile::parse(HAND_IFC.as_bytes())
            .expect("the hand-written model parses");
        let session = Session::from_file(file);
        let re_serialized = session.file().to_step_string().into_bytes();
        assert_bytes(
            &saved(&session, "from_file"),
            &re_serialized,
            "Session::from_file, saved",
        );
    }

    /// Contract v0.4.2, plumb-core MCP tools, the `edit` save sentence: "`edit` with `save` writes
    /// the file as `Session::save` does: the pristine bytes of an unedited model". Its `bytes` is
    /// the number of bytes written. FAILS on the skeleton: the file is re-serialized.
    #[test]
    fn mcp_save_of_an_unedited_ifc_writes_the_input_bytes_and_reports_them() {
        let session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        let mut tools = PlumbTools::new(session);
        let path = scratch("mcp_unedited").join("out.ifc");
        let path_text = path.to_str().expect("utf-8 path").to_string();
        let result = tools.call("edit", json!({ "save": path_text }));
        let body = json_of(&result);
        let written = fs::read(&path).expect("the save wrote the file");
        assert_bytes(
            &written,
            HAND_IFC.as_bytes(),
            "MCP edit save of an unedited IFC model",
        );
        assert_eq!(body["saved"], json!(path_text), "the reply names the path");
        assert_eq!(
            body["bytes"],
            json!(written.len()),
            "the reply's bytes must be the number of bytes written"
        );
    }

    /// Contract v0.4.2, plumb-core MCP tools (guard): after an edit, the MCP save writes the
    /// re-serialized model and `bytes` is the number of bytes written.
    #[test]
    fn guard_mcp_save_of_an_edited_model_reports_the_bytes_written() {
        let session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        let mut tools = PlumbTools::new(session);
        let applied = tools.call(
            "edit",
            json!({ "ops": [{ "op": "set_name", "id": 2, "value": "X" }], "preview": false }),
        );
        let applied_body = json_of(&applied);
        assert_eq!(
            applied_body["changeset"]["modified"],
            json!([2]),
            "the rename modifies entity #2"
        );
        let path = scratch("mcp_edited").join("out.ifc");
        let path_text = path.to_str().expect("utf-8 path").to_string();
        let result = tools.call("edit", json!({ "save": path_text }));
        let body = json_of(&result);
        let written = fs::read(&path).expect("the save wrote the file");
        let expected = tools.session().file().to_step_string().into_bytes();
        assert_bytes(&written, &expected, "MCP edit save of an edited IFC model");
        assert_eq!(
            body["bytes"],
            json!(written.len()),
            "the reply's bytes must be the number of bytes written"
        );
    }

    /// Contract v0.4.2, Session semantics: `save` "returns the number of bytes it wrote (also for a
    /// target that is not a regular file, such as `/dev/null`, whose length stays 0)", and the MCP
    /// `edit` save reply's `bytes` is "the value `Session::save` returns". The v0.4.2 review found
    /// the length of the target afterwards reported instead: 0 for `/dev/null`.
    #[cfg(unix)]
    #[test]
    fn save_to_a_device_counts_the_bytes_written() {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        assert_eq!(
            session.save("/dev/null").expect("save writes to /dev/null"),
            HAND_IFC.len() as u64,
            "unedited: the input bytes"
        );
        session.apply(&[rename("X")]).expect("rename");
        let expected = session.file().to_step_string().len() as u64;
        assert_eq!(
            session.save("/dev/null").expect("save writes to /dev/null"),
            expected,
            "edited: the re-serialized text"
        );
        let mut tools = PlumbTools::new(session);
        let body = json_of(&tools.call("edit", json!({ "save": "/dev/null" })));
        assert_eq!(
            body["saved"],
            json!("/dev/null"),
            "the reply names the path"
        );
        assert_eq!(
            body["bytes"],
            json!(expected),
            "the reply counts the bytes written"
        );
    }
}

// Acceptance tests for contract v0.4.2, item `counts`, in plumb-core: `Session::search_page`
// (SearchPage: count, truncated, elements) and the ClashReport `total` and `truncated` fields.
// Target file: crates/plumb-core/tests/spec_v042.rs (one inline module per item; this is `counts`).
// Black box: public API only, no network. Tests named guard_* pin behaviour that must not change;
// every other test fails on the v0.4.2 skeleton and passes once the contract is implemented.

mod counts {
    use plumb_core::{ClashSpec, ElementRow, Query, Session};
    use plumb_gen::{generate, GenOptions, GenSummary};

    /// Session over the default generated model, with its summary. Default options: 3 storeys and
    /// 4 x 3 bays, so 93 beams, 3 doors, 6 ducts and 9 duct/beam clashes (plumb-gen build.rs:425-443).
    fn model() -> (Session, GenSummary) {
        let (text, summary) = generate(&GenOptions::default());
        let session = Session::from_bytes(text.as_bytes()).expect("generated model parses");
        (session, summary)
    }

    /// Query for every IfcBeam, with the given limit.
    fn beams(limit: Option<usize>) -> Query {
        Query {
            types: vec!["IfcBeam".to_string()],
            limit,
            ..Query::default()
        }
    }

    /// Ducts in set A tested against beams in set B, with the given limit.
    fn duct_beam(limit: Option<usize>) -> ClashSpec {
        ClashSpec {
            a: Query {
                types: vec!["IfcDuctSegment".to_string()],
                ..Query::default()
            },
            b: Some(Query {
                types: vec!["IfcBeam".to_string()],
                ..Query::default()
            }),
            tolerance: 0.0,
            clearance: None,
            limit,
        }
    }

    /// The element ids of a list of rows, in order.
    fn ids(rows: &[ElementRow]) -> Vec<u64> {
        rows.iter().map(|row| row.id).collect()
    }

    // Contract v0.4.2, Session::search_page: "`count` is the number of elements and spatial entries
    // that match `query` with `query.limit` ignored, the same matches `search` returns with no limit."
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_count_is_every_match_before_the_limit() {
        let (session, summary) = model();
        let all = session.search(&beams(None));
        assert_eq!(
            all.len(),
            summary.beams,
            "precondition: search finds every beam, got {}",
            all.len()
        );

        let page = session.search_page(&beams(Some(5)));
        assert_eq!(
            page.count, summary.beams,
            "count must be every beam (93) with limit 5 ignored, got {}",
            page.count
        );
        assert_eq!(
            page.elements.len(),
            5,
            "elements must hold the first 5 matches, got {}",
            page.elements.len()
        );
        assert_eq!(
            ids(&page.elements),
            ids(&all[..5]),
            "elements must be the first 5 matches in search order, got {:?}",
            ids(&page.elements)
        );
        assert!(
            page.truncated,
            "5 of {} beams are listed, so truncated must be true, got {}",
            summary.beams, page.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`elements` is the first `query.limit` of those matches,
    // in the same order, each as an `ElementRow` (all of them when `limit` is `None`)."
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_lists_the_first_matches_in_search_order() {
        let (session, summary) = model();
        let all = ids(&session.search(&beams(None)));
        assert_eq!(
            all.len(),
            summary.beams,
            "precondition: search lists every beam, got {}",
            all.len()
        );

        let cut = session.search_page(&beams(Some(7)));
        assert_eq!(
            ids(&cut.elements),
            all[..7].to_vec(),
            "the first 7 listed ids must equal the first 7 search ids, in order, got {:?}",
            ids(&cut.elements)
        );

        let every = session.search_page(&beams(None));
        assert_eq!(
            ids(&every.elements),
            all,
            "with no limit every match is listed in search order, got {} ids",
            every.elements.len()
        );
        assert_eq!(
            every.count,
            all.len(),
            "count with no limit is the number of matches, got {}",
            every.count
        );
        assert!(
            !every.truncated,
            "no limit lists every match: truncated must be false, got {}",
            every.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`truncated` is `count > elements.len()`: a limit is given
    // and fewer matches are listed than exist." With no limit nothing is cut.
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_without_a_limit_lists_every_match_untruncated() {
        let (session, summary) = model();
        let all = session.search(&beams(None));
        let page = session.search_page(&beams(None));
        assert_eq!(
            page.count, summary.beams,
            "count must be every beam (93) with no limit, got {}",
            page.count
        );
        assert_eq!(
            page.elements,
            all,
            "with no limit, elements must equal the search result, got {} rows",
            page.elements.len()
        );
        assert!(
            !page.truncated,
            "no limit, so nothing is cut: truncated must be false, got {}",
            page.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`elements` is the first `query.limit` of those matches,
    // in the same order" (limit 0 lists none) and "`truncated` is `count > elements.len()`".
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_limit_zero_counts_every_match_and_lists_nothing() {
        let (session, summary) = model();
        let page = session.search_page(&beams(Some(0)));
        assert_eq!(
            page.count, summary.beams,
            "count must be every beam (93) with limit 0, got {}",
            page.count
        );
        assert!(
            page.elements.is_empty(),
            "limit 0 lists nothing, got {} elements",
            page.elements.len()
        );
        assert!(
            page.truncated,
            "limit 0 with 93 matches: truncated must be true, got {}",
            page.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`truncated` is `count > elements.len()`: a limit is given
    // and fewer matches are listed than exist." A limit equal to or above `count` lists every match.
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_limit_at_or_above_the_count_is_not_truncated() {
        let (session, summary) = model();
        let at = session.search_page(&beams(Some(summary.beams)));
        assert_eq!(
            at.elements.len(),
            summary.beams,
            "limit equal to the count lists every beam, got {}",
            at.elements.len()
        );
        assert!(
            !at.truncated,
            "limit equal to the count is not truncated, got {}",
            at.truncated
        );

        let above = session.search_page(&beams(Some(summary.beams + 5)));
        assert_eq!(
            above.count, summary.beams,
            "count with a limit above the count must be 93, got {}",
            above.count
        );
        assert_eq!(
            above.elements.len(),
            summary.beams,
            "limit above the count lists every beam, got {}",
            above.elements.len()
        );
        assert!(
            !above.truncated,
            "limit above the count is not truncated, got {}",
            above.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`count` is the number of elements and spatial entries
    // that match `query` with `query.limit` ignored"; an empty query matches every element and spatial
    // entry, so `count` is more than the 93 beams.
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_empty_query_counts_the_spatial_entries_too() {
        let (session, summary) = model();
        let everything = session.search(&Query::default());
        assert!(
            everything.len() > summary.beams,
            "precondition: the empty query matches more than the beams, got {}",
            everything.len()
        );

        let page = session.search_page(&Query {
            limit: Some(10),
            ..Query::default()
        });
        assert_eq!(
            page.count,
            everything.len(),
            "count must be every element and spatial entry, got {}",
            page.count
        );
        assert_eq!(
            ids(&page.elements),
            ids(&everything[..10]),
            "elements must be the first 10 matches in search order, got {:?}",
            ids(&page.elements)
        );
        assert!(
            page.truncated,
            "10 of {} matches are listed, so truncated must be true, got {}",
            everything.len(),
            page.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`count` is the number of elements and spatial entries
    // that match `query` with `query.limit` ignored". A query with two types counts their union, and
    // `elements` is the first `query.limit` of that union in search order.
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_counts_the_union_of_two_types() {
        let (session, _) = model();
        let union = Query {
            types: vec!["IfcBeam".to_string(), "IfcColumn".to_string()],
            ..Query::default()
        };
        let all = session.search(&union);
        assert!(
            all.len() > 7,
            "precondition: more than 7 beams and columns, got {}",
            all.len()
        );
        let page = session.search_page(&Query {
            limit: Some(7),
            ..union
        });
        assert_eq!(
            page.count,
            all.len(),
            "count must be the union size {}, got {}",
            all.len(),
            page.count
        );
        assert_eq!(
            ids(&page.elements),
            ids(&all[..7]),
            "elements must be the first 7 of the union in search order, got {:?}",
            ids(&page.elements)
        );
        assert!(
            page.truncated,
            "7 of {} listed, so truncated must be true, got {}",
            all.len(),
            page.truncated
        );
    }

    // Contract v0.4.2, Session::search_page: "`count` is the number of elements and spatial entries
    // that match `query` with `query.limit` ignored"; with no match, `count` is 0, nothing is listed and
    // nothing is truncated. The generator writes no IfcPipeSegment (only ducts), so this query matches none.
    // Fails now: `Session::search_page` is `todo!()` (crates/plumb-core/src/session.rs:151-153).
    #[test]
    fn search_page_with_no_match_is_empty_and_not_truncated() {
        let (session, _) = model();
        let none = session.search_page(&Query {
            types: vec!["IfcPipeSegment".to_string()],
            limit: Some(3),
            ..Query::default()
        });
        assert_eq!(
            none.count, 0,
            "no pipe segments: count must be 0, got {}",
            none.count
        );
        assert!(
            none.elements.is_empty(),
            "no pipe segments: nothing listed, got {} elements",
            none.elements.len()
        );
        assert!(
            !none.truncated,
            "no matches: truncated must be false, got {}",
            none.truncated
        );
    }

    // Guard: "`search` itself is unchanged." It is not touched by the skeleton, so it passes now and
    // must keep passing: with a limit it lists the first matches in search order, and with no limit
    // every match. It does not call `search_page`.
    #[test]
    fn guard_search_is_unchanged_and_still_lists_at_most_the_limit() {
        let (session, _) = model();
        let all = session.search(&beams(None));
        let five = session.search(&beams(Some(5)));
        assert_eq!(
            five.len(),
            5,
            "search with limit 5 lists 5, got {}",
            five.len()
        );
        assert_eq!(
            ids(&five),
            ids(&all[..5]),
            "search with limit 5 must be the first 5 of the unlimited search, got {:?}",
            ids(&five)
        );
    }

    // Contract v0.4.2, ClashReport: "`total` is the number of clashes, that is every clash the engine
    // finds before `spec.limit` is applied (v0.4.2); `clashes` ... truncated to `spec.limit` when given;
    // `truncated` (v0.4.2) is `true` exactly when `spec.limit` is `Some(l)` and `l < total`, and `false`
    // otherwise."
    // Fails now: `truncated` is always `false` (crates/plumb-core/src/session.rs:231 and :276), so the
    // limit-1 case fails. `total` and the listed count already hold on the skeleton.
    #[test]
    fn clash_total_is_every_clash_and_truncated_follows_the_limit() {
        let (mut session, summary) = model();
        let expected = summary.expected_duct_beam_clashes;
        assert!(
            expected >= 2,
            "precondition: at least two duct/beam clashes, got {expected}"
        );

        let all = session.clash(&duct_beam(None));
        assert_eq!(
            all.total, expected,
            "total with no limit must be every clash ({expected}), got {}",
            all.total
        );
        assert_eq!(
            all.clashes.len(),
            expected,
            "with no limit every clash is listed, got {}",
            all.clashes.len()
        );
        assert!(
            !all.truncated,
            "no limit: truncated must be false, got {}",
            all.truncated
        );

        let one = session.clash(&duct_beam(Some(1)));
        assert_eq!(
            one.total, expected,
            "total with limit 1 must still be every clash ({expected}), got {}",
            one.total
        );
        assert_eq!(
            one.clashes.len(),
            1,
            "limit 1 lists one clash, got {}",
            one.clashes.len()
        );
        assert!(
            one.truncated,
            "limit 1 below total {expected}: truncated must be true, got {}",
            one.truncated
        );
    }

    // Contract v0.4.2, ClashReport: "`truncated` (v0.4.2) is `true` exactly when `spec.limit` is `Some(l)`
    // and `l < total`, and `false` otherwise." With l = 0 and a clash present, nothing is listed and the
    // report is truncated; `total` keeps every clash.
    // Fails now: `truncated` is always `false` (crates/plumb-core/src/session.rs:276).
    #[test]
    fn clash_limit_zero_lists_nothing_and_is_truncated() {
        let (mut session, summary) = model();
        let expected = summary.expected_duct_beam_clashes;
        let zero = session.clash(&duct_beam(Some(0)));
        assert_eq!(
            zero.total, expected,
            "limit 0 keeps total at every clash ({expected}), got {}",
            zero.total
        );
        assert!(
            zero.clashes.is_empty(),
            "limit 0 lists no clash, got {}",
            zero.clashes.len()
        );
        assert!(
            zero.truncated,
            "limit 0 with {expected} clashes: truncated must be true, got {}",
            zero.truncated
        );
    }

    // Guard: "`truncated` (v0.4.2) is `true` exactly when `spec.limit` is `Some(l)` and `l < total`, and
    // `false` otherwise." A limit equal to or above `total` truncates nothing. `truncated` is already
    // false on the skeleton (session.rs:276) and the rule must keep it false for these limits.
    #[test]
    fn guard_clash_limit_at_or_above_total_is_not_truncated() {
        let (mut session, summary) = model();
        let expected = summary.expected_duct_beam_clashes;

        let at = session.clash(&duct_beam(Some(expected)));
        assert_eq!(
            at.total, expected,
            "limit equal to total keeps total, got {}",
            at.total
        );
        assert_eq!(
            at.clashes.len(),
            expected,
            "limit equal to total lists every clash, got {}",
            at.clashes.len()
        );
        assert!(
            !at.truncated,
            "limit equal to total truncates nothing: truncated must be false, got {}",
            at.truncated
        );

        let above = session.clash(&duct_beam(Some(expected + 5)));
        assert_eq!(
            above.total, expected,
            "limit above total keeps total, got {}",
            above.total
        );
        assert!(
            !above.truncated,
            "limit above total truncates nothing: truncated must be false, got {}",
            above.truncated
        );
    }

    // Guard: v0.4.1 behaviour that must not change. A `b` query that matches nothing reports no clashes
    // (it is not turned into a single-set test), with total 0 and nothing truncated (session.rs:216-234
    // early return). `total` does not depend on the limit: it is every clash before `spec.limit`
    // (session.rs:255-259), so it is 9 for limits None, 1 and 0.
    #[test]
    fn guard_empty_set_b_reports_nothing_and_total_ignores_the_limit() {
        let (mut session, summary) = model();
        let empty_b = ClashSpec {
            a: Query {
                types: vec!["IfcDuctSegment".to_string()],
                ..Query::default()
            },
            b: Some(Query {
                types: vec!["IfcNothing".to_string()],
                ..Query::default()
            }),
            tolerance: 0.0,
            clearance: None,
            limit: Some(3),
        };
        let report = session.clash(&empty_b);
        assert_eq!(
            report.total, 0,
            "empty set B: total must be 0, got {}",
            report.total
        );
        assert!(
            report.clashes.is_empty(),
            "empty set B: no clashes listed, got {}",
            report.clashes.len()
        );
        assert!(
            !report.truncated,
            "total 0 is never below the limit: truncated must be false, got {}",
            report.truncated
        );

        for limit in [None, Some(1), Some(0)] {
            let total = session.clash(&duct_beam(limit)).total;
            assert_eq!(
                total, summary.expected_duct_beam_clashes,
                "total with limit {limit:?} must be every clash, got {total}"
            );
        }
    }
}

mod edit_msgs {
    //! Acceptance tests for contract v0.4.2, plumb-core: the MCP `edit` reply for an empty changeset
    //! (no preview image, depths unchanged, no undo step), `Session::apply` as `Editor::apply`, and
    //! the GlobalId length error through `CoreError::Edit`. Guards are named `guard_`.

    use plumb_core::{Changeset, CoreError, EditOp, PlumbTools, Session};
    use plumb_edit::EditError;
    use plumb_gen::{generate, GenOptions};
    use plumb_mcp::{Content, ToolHandler, ToolResult};
    use serde_json::{json, Value};

    const HDR: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
    const FTR: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

    /// A 22-character IFC GlobalId.
    const GID22: &str = "0atkRQgbH5pHU9yAA3vjZd";
    /// A 21-character string.
    const GID21: &str = "0atkRQgbH5pHU9yAA3vjZ";

    fn ifc_wall(gid: &str) -> String {
        format!("{HDR}#20=IFCWALL('{gid}',$,'Wall A',$,$,$,$,$,$);\n{FTR}")
    }

    fn tools() -> PlumbTools {
        let (text, _) = generate(&GenOptions::default());
        let session = Session::from_bytes(text.as_bytes()).expect("generated file parses");
        PlumbTools::new(session)
    }

    /// The first item of a result, parsed as JSON. Panics with the actual item if it is not text.
    fn reply_json(result: &ToolResult) -> Value {
        match &result.content[0] {
            Content::Text(text) => serde_json::from_str(text)
                .unwrap_or_else(|e| panic!("reply text is not JSON ({e}): {text}")),
            other => panic!("first item is not text: {other:?}"),
        }
    }

    fn element_id(tools: &mut PlumbTools, name: &str) -> u64 {
        let result = tools.call("query", json!({"filter": {"name": name, "limit": 1}}));
        let body = reply_json(&result);
        body["elements"][0]["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("no element named {name}: {body}"))
    }

    fn name_of(tools: &mut PlumbTools, id: u64) -> String {
        let result = tools.call("query", json!({"element": id.to_string()}));
        reply_json(&result)["name"]
            .as_str()
            .unwrap_or_else(|| panic!("element #{id} has no name"))
            .to_string()
    }

    /// The reply of a no-op: an empty changeset with the given depths.
    fn empty_reply(undo_depth: u64, redo_depth: u64) -> Value {
        json!({
            "changeset": {"added": [], "modified": [], "removed": []},
            "undo_depth": undo_depth,
            "redo_depth": redo_depth
        })
    }

    // -----------------------------------------------------------------------------------------
    // MCP edit reply for an empty changeset
    // -----------------------------------------------------------------------------------------

    // Contract (plumb-core, MCP `edit` row, v0.4.2): "An `ops` transaction whose changeset is empty is
    // not an error (v0.4.2): it replies `{"changeset": {"added": [], "modified": [], "removed": []},
    // "undo_depth": n, "redo_depth": m}` with `n` and `m` unchanged, and it returns no preview image."
    // Fails on the skeleton: tools.rs:421-437 still passes the op ids to edit_result, so a preview image
    // (second item) is returned, and plumb-edit pushed an undo step (undo_depth 1).
    #[test]
    fn mcp_edit_with_an_empty_changeset_replies_text_only_and_records_nothing() {
        let mut t = tools();
        let id = element_id(&mut t, "W-L1-N");
        let name = name_of(&mut t, id);
        assert_eq!(name, "W-L1-N", "precondition: the element is named W-L1-N");
        let result = t.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": id, "value": name.clone()}]}),
        );
        assert!(!result.is_error, "a no-op is not an error");
        assert_eq!(
            result.content.len(),
            1,
            "an empty changeset returns no preview image; got {} items",
            result.content.len()
        );
        assert_eq!(
            reply_json(&result),
            empty_reply(0, 0),
            "the reply of a no-op with no history"
        );
    }

    // Same contract sentence: "with `n` and `m` unchanged". A no-op after an undo keeps the redo stack,
    // so the reply shows redo_depth 1 and the redo still works afterwards.
    // Fails on the skeleton: the no-op pushes an undo step and clears redo (plumb-edit lib.rs:153-157),
    // and a preview image is returned.
    #[test]
    fn mcp_empty_changeset_keeps_the_depths_and_the_redo_stack() {
        let mut t = tools();
        let id = element_id(&mut t, "W-L2-W");
        let original_name = name_of(&mut t, id);
        assert_eq!(
            original_name, "W-L2-W",
            "precondition: the element is named W-L2-W"
        );
        t.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": id, "value": "Renamed"}], "preview": false}),
        );
        let undone = t.call("edit", json!({"undo": true, "preview": false}));
        assert!(!undone.is_error, "undo succeeds");
        assert_eq!(
            reply_json(&undone)["redo_depth"],
            json!(1),
            "one redo after the undo"
        );

        let result = t.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": id, "value": original_name.clone()}]}),
        );
        assert!(!result.is_error, "a no-op is not an error");
        assert_eq!(
            result.content.len(),
            1,
            "an empty changeset returns no preview image; got {} items",
            result.content.len()
        );
        assert_eq!(
            reply_json(&result),
            empty_reply(0, 1),
            "a no-op keeps undo_depth 0 and redo_depth 1"
        );

        let redone = t.call("edit", json!({"redo": true, "preview": false}));
        assert!(
            !redone.is_error,
            "the redo is still available after the no-op; content items: {}",
            redone.content.len()
        );
        assert_eq!(
            name_of(&mut t, id),
            "Renamed",
            "the redo re-applies the rename after the no-op"
        );
    }

    // Contract (plumb-core, MCP `edit` row, v0.4.2) with a Move: a zero `delta` is an empty transaction,
    // so the reply has an empty changeset, depths 0 and 0, and no preview image.
    // Fails on the skeleton: plumb-edit allocates a point and an axis for a zero move (ops.rs:139-170),
    // so the changeset is not empty and a preview image is returned.
    #[test]
    fn mcp_zero_move_records_nothing_and_replies_no_image() {
        let mut t = tools();
        let id = element_id(&mut t, "C-L1-2-2");
        let result = t.call(
            "edit",
            json!({"ops": [{"op": "move", "id": id, "delta": [0.0, 0.0, 0.0]}]}),
        );
        assert!(!result.is_error, "a zero move is not an error");
        assert_eq!(
            result.content.len(),
            1,
            "a zero move returns no preview image; got {} items",
            result.content.len()
        );
        assert_eq!(
            reply_json(&result),
            empty_reply(0, 0),
            "reply to a zero move"
        );
    }

    // Contract (plumb-core, MCP `edit` row, v0.4.2), with plumb-edit Semantics: "In that case ... no undo
    // step is pushed". Seen through MCP: after a no-op, `undo` has nothing to undo and is an error.
    // Fails on the skeleton: the no-op was pushed (undo_depth 1), so `undo` succeeds.
    #[test]
    fn mcp_no_op_records_nothing_so_undo_has_nothing_to_undo() {
        let mut t = tools();
        let id = element_id(&mut t, "W-L1-N");
        let name = name_of(&mut t, id);
        let noop = t.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": id, "value": name.clone()}], "preview": false}),
        );
        assert!(!noop.is_error, "the no-op is not an error");
        assert_eq!(t.session().undo_depth(), 0, "no undo step after a no-op");
        let undo = t.call("edit", json!({"undo": true}));
        assert!(
            undo.is_error,
            "undo after a no-op must be an error (nothing to undo); got {} items",
            undo.content.len()
        );
    }

    // Guard (unchanged by v0.4.2): a real edit still returns the text item and the preview image, with
    // undo_depth 1. Passes on the skeleton (impl_mcp.rs:430 already pins this shape for a real edit).
    #[test]
    fn guard_mcp_real_edit_still_returns_text_and_preview_image() {
        let mut t = tools();
        let id = element_id(&mut t, "W-L1-N");
        let result = t.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": id, "value": "Renamed"}]}),
        );
        assert!(!result.is_error, "a real edit is not an error");
        assert_eq!(
            result.content.len(),
            2,
            "a real change returns text and a preview image"
        );
        assert_eq!(reply_json(&result)["undo_depth"], json!(1), "one undo step");
    }

    // Guard: an empty `ops` list replies the empty changeset, zero depths and no image. Passes on the
    // skeleton (apply returns early; no ids are previewed).
    #[test]
    fn guard_mcp_empty_ops_list_replies_zero_depths_and_no_image() {
        let mut t = tools();
        let result = t.call("edit", json!({"ops": []}));
        assert!(!result.is_error, "an empty ops list is not an error");
        assert_eq!(
            result.content.len(),
            1,
            "no preview image for an empty ops list"
        );
        assert_eq!(
            reply_json(&result),
            empty_reply(0, 0),
            "reply to an empty ops list"
        );
    }

    // -----------------------------------------------------------------------------------------
    // Session (plumb-core) over Editor
    // -----------------------------------------------------------------------------------------

    // Contract (plumb-core, Session row, v0.4.2): "`apply(ops)` = `Editor::apply`, errors as
    // `CoreError::Edit`", and "a session whose transactions all changed nothing (plumb-edit records no
    // transaction for them, v0.4.2)" keeps undo_depth 0. Fails on the skeleton: plumb-edit pushes an
    // undo step for a same-value rename (lib.rs:153), so undo_depth is 1.
    #[test]
    fn session_apply_of_a_no_op_returns_empty_changeset_and_records_nothing() {
        let mut s = Session::from_bytes(ifc_wall(GID22).as_bytes()).expect("the model parses");
        let changes = s
            .apply(&[EditOp::SetName {
                id: 20,
                value: Some("Wall A".to_string()),
            }])
            .expect("a same-value name is Ok");
        assert_eq!(changes, Changeset::default(), "the changeset is empty");
        assert_eq!(s.undo_depth(), 0, "a no-op records no undo step");
        assert_eq!(s.redo_depth(), 0, "a no-op leaves the redo depth at 0");

        s.apply(&[EditOp::SetName {
            id: 20,
            value: Some("Renamed".to_string()),
        }])
        .expect("a real rename is Ok");
        assert_eq!(s.undo_depth(), 1, "the real rename is one undo step");
        s.apply(&[EditOp::SetName {
            id: 20,
            value: Some("Renamed".to_string()),
        }])
        .expect("a no-op after it is Ok");
        assert_eq!(
            s.undo_depth(),
            1,
            "the no-op after the rename is not an undo step"
        );
    }

    // Contract (plumb-core, Session, v0.4.2): `apply(ops)` = `Editor::apply`; a no-op keeps the redo
    // stack. Fails on the skeleton: plumb-edit clears redo on every Ok (lib.rs:157), so redo_depth()
    // is 0 after the no-op.
    #[test]
    fn session_no_op_keeps_redo_depth() {
        let (text, _) = generate(&GenOptions::default());
        let mut s = Session::from_bytes(text.as_bytes()).expect("generated file parses");
        let wall: u64 = s.file().of_type("IFCWALL")[0].id;
        let original = s
            .row(wall)
            .expect("wall row")
            .name
            .expect("wall has a name");
        s.apply(&[EditOp::SetName {
            id: wall,
            value: Some("Renamed".to_string()),
        }])
        .expect("rename applies");
        assert!(s.undo().is_some(), "undo the rename");
        assert_eq!(s.redo_depth(), 1, "one redoable edit");
        let changes = s
            .apply(&[EditOp::SetName {
                id: wall,
                value: Some(original),
            }])
            .expect("a same-value rename applies");
        assert_eq!(changes, Changeset::default(), "changeset of the no-op");
        assert_eq!(s.redo_depth(), 1, "a no-op keeps the redo stack");
        assert!(
            s.redo().is_some(),
            "redo is still available after the no-op"
        );
        assert_eq!(
            s.row(wall).expect("wall row").name.as_deref(),
            Some("Renamed"),
            "name after redo"
        );
    }

    // Contract (plumb-edit Semantics, v0.4.2, seen through plumb-core): "A String whose length in
    // characters is not 22 is `BadGlobalId(id, len)`" and `apply(ops)` errors as `CoreError::Edit`.
    // A 21-character GlobalId is refused with `BadGlobalId(20, 21)`, with the message `entity #20 has a
    // GlobalId of 21 characters; an IFC GlobalId has 22`. Fails on the skeleton: check_rooted gives
    // NotRooted(20) (ops.rs:502-507).
    #[test]
    fn session_apply_refuses_a_wrong_length_global_id_as_a_bad_global_id_edit_error() {
        let mut s = Session::from_bytes(ifc_wall(GID21).as_bytes()).expect("the model parses");
        let err = s
            .apply(&[EditOp::SetName {
                id: 20,
                value: Some("x".to_string()),
            }])
            .expect_err("a 21-character GlobalId is refused");
        assert!(
            matches!(err, CoreError::Edit(EditError::BadGlobalId(20, 21))),
            "gave {err:?}, expected CoreError::Edit(BadGlobalId(20, 21))"
        );
        assert_eq!(
            err.to_string(),
            "entity #20 has a GlobalId of 21 characters; an IFC GlobalId has 22",
            "Display of the error"
        );
        assert_eq!(s.undo_depth(), 0, "a refused edit records nothing");
    }
}

mod revit_diag {
    //! Contract v0.4.2, plumb-core, "Session semantics", the `open` exception (R1): a file whose last
    //! path component is a Revit name (rule 1 of `check_write_target`), whose bytes are not a compound
    //! file and whose IFC parse fails, is `CoreError::Revit(RvtError::Read(..))` with the message
    //! `cannot read the Revit file: it is not a compound file, and not IFC text either (<e>)`. Also the
    //! v0.4.2 notes of a partial import reached through `Session`.

    use plumb_core::{CoreError, Session};
    use plumb_rvt::RvtError;
    use std::path::{Path, PathBuf};

    /// The message prefix the R1 error has for every Revit-named file that is neither compound nor IFC.
    const READ_PREFIX: &str =
        "cannot read the Revit file: it is not a compound file, and not IFC text either (";

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/rvt")
                .join(name),
        )
        .expect("fixture")
    }

    fn tmp_dir(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("revit_diag-{test}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// The error of `Session::open(path)`; panics if the file opens.
    fn open_error(path: &Path) -> CoreError {
        match Session::open(path) {
            Ok(_) => panic!("{} opened, expected an error", path.display()),
            Err(err) => err,
        }
    }

    /// Asserts that `err` is the R1 read error: `CoreError::Revit(RvtError::Read(text))` whose
    /// message is `READ_PREFIX` followed by the STEP parse error and `)`.
    fn assert_neither_compound_nor_ifc(err: &CoreError, name: &str) {
        match err {
            CoreError::Revit(RvtError::Read(text)) => assert!(
                text.starts_with("it is not a compound file, and not IFC text either (")
                    && text.ends_with(')'),
                "{name}: the read text is {text:?}"
            ),
            other => panic!("{name}: expected CoreError::Revit(RvtError::Read(_)), got {other:?}"),
        }
        let message = err.to_string();
        assert!(
            message.starts_with(READ_PREFIX) && message.ends_with(')'),
            "{name}: the message is {message:?}"
        );
    }

    /// Contract (v0.4.2, `open` exception): "`open` returns `CoreError::Revit(RvtError::Read(..))` ...
    /// whose message is `cannot read the Revit file: it is not a compound file, and not IFC text either (<e>)`".
    /// An empty file named `out.rvt` (and other Revit names, any case). v0.4.1 gives the plain STEP error
    /// (session.rs:63-69), a `CoreError::Step`, so this fails.
    #[test]
    fn an_empty_file_with_a_revit_name_is_a_revit_read_error() {
        let dir = tmp_dir("empty");
        for name in ["out.rvt", "a.rfa", "b.RTE", "c.Rft"] {
            let path = dir.join(name);
            std::fs::write(&path, b"").expect("write");
            let err = open_error(&path);
            assert_neither_compound_nor_ifc(&err, name);
        }
    }

    /// Contract (v0.4.2, `open` exception): the message of an empty `out.rvt` is exactly the R1 text, with
    /// the STEP parse error of an empty file (`line 1: expected ISO-10303-21;`, parse.rs:150-154) inside the
    /// parentheses. v0.4.1 gives `line 1: expected ISO-10303-21;` alone (session.rs:69).
    #[test]
    fn the_message_of_an_empty_file_named_out_rvt_is_exact() {
        let dir = tmp_dir("message");
        let path = dir.join("out.rvt");
        std::fs::write(&path, b"").expect("write");
        let err = open_error(&path);
        let expected = "cannot read the Revit file: it is not a compound file, and not IFC text either (line 1: expected ISO-10303-21;)";
        assert_eq!(
            err.to_string(),
            expected,
            "the message of an empty out.rvt, got {:?}",
            err.to_string()
        );
    }

    /// Contract (v0.4.2, `open` exception): a file named `a.rfa` holding the fixture with its first byte
    /// zeroed is neither compound (the signature is broken) nor IFC text. v0.4.1 gives the plain STEP error.
    #[test]
    fn a_revit_named_file_with_a_zeroed_first_byte_is_a_revit_read_error() {
        let dir = tmp_dir("zeroed");
        let mut bytes = fixture("synthetic-2024.rvt");
        bytes[0] = 0;
        let path = dir.join("a.rfa");
        std::fs::write(&path, &bytes).expect("write");
        let err = open_error(&path);
        assert_neither_compound_nor_ifc(&err, "a.rfa");
    }

    /// Contract (v0.4.2, `open` exception): `x.RVT` holding `garbage` is a Revit name in any ASCII case and
    /// neither compound nor IFC. v0.4.1 gives the plain STEP error.
    #[test]
    fn a_revit_named_file_holding_garbage_is_a_revit_read_error() {
        let dir = tmp_dir("garbage");
        let path = dir.join("x.RVT");
        std::fs::write(&path, b"garbage").expect("write");
        let err = open_error(&path);
        assert_neither_compound_nor_ifc(&err, "x.RVT");
    }

    /// Contract (v0.4.2, checklist core v0.4): "a file named `x.RVT.` holding `garbage`" is refused the same
    /// way: rule 1 of `check_write_target` removes a trailing `.` from a candidate name (guard2 rule 1),
    /// so `x.RVT.` is a Revit name. v0.4.1 gives the plain STEP error (session.rs:69).
    #[test]
    fn a_revit_name_with_a_trailing_dot_holding_garbage_is_a_revit_read_error() {
        let dir = tmp_dir("trailing_dot");
        let path = dir.join("x.RVT.");
        std::fs::write(&path, b"garbage").expect("write");
        let err = open_error(&path);
        assert_neither_compound_nor_ifc(&err, "x.RVT.");
    }

    /// Contract (v0.4.2, `open` exception): "IFC text under a Revit name opens as IFC". The parse succeeds, so
    /// the file is IFC (no source). Guard: v0.4 test `revit_detection_ignores_the_extension` says the same.
    #[test]
    fn guard_ifc_text_under_a_revit_name_still_opens_as_ifc() {
        let dir = tmp_dir("guard_ifc_under_rvt");
        let path = dir.join("model.rvt");
        std::fs::write(&path, fixture("synthetic-2024.ifc")).expect("write");
        let session = match Session::open(&path) {
            Ok(session) => session,
            Err(err) => panic!("IFC text under model.rvt must open as IFC, got {err}"),
        };
        assert!(session.source().is_none(), "IFC has no Revit source");
        assert_eq!(
            session.file().len(),
            24,
            "entities of the IFC fixture, got {}",
            session.file().len()
        );
    }

    /// Contract (v0.4.2, `open` exception): "Other names are read by content as before": an empty file under
    /// `model.ifc`, `model.txt` or no extension keeps the plain STEP error, a `CoreError::Step`. `from_bytes`
    /// (no name) is unchanged: empty bytes are a Step error too. Guard (v0.4 behaviour).
    #[test]
    fn guard_an_empty_file_under_another_name_keeps_the_step_error() {
        let dir = tmp_dir("guard_empty_other");
        for name in ["model.ifc", "model.txt", "model"] {
            let path = dir.join(name);
            std::fs::write(&path, b"").expect("write");
            let err = open_error(&path);
            assert!(
                matches!(err, CoreError::Step(_)),
                "{name}: expected the plain STEP error, got {err:?}"
            );
            assert!(
                !err.to_string().contains("not a compound file"),
                "{name}: the Revit message must not appear: {err}"
            );
        }
        let bytes_error = match Session::from_bytes(b"") {
            Ok(_) => panic!("empty bytes opened"),
            Err(err) => err,
        };
        assert!(
            matches!(bytes_error, CoreError::Step(_)),
            "from_bytes of empty bytes: expected CoreError::Step, got {bytes_error:?}"
        );
    }

    /// Contract (v0.4.2, `partial` and `notes`): a partial Revit file opened through `Session::from_bytes` keeps
    /// its `partial` flag and at least one note in `source()`, and the note names the unread stream
    /// (Formats/Latest). v0.4.1 gives partial true and no notes (plumb-rvt lib.rs:73, passed through
    /// session.rs:50 and session.rs:63-66).
    #[test]
    fn a_partial_revit_session_carries_a_note_that_names_the_stream() {
        let mut bytes = fixture("synthetic-2024.rvt");
        bytes[9080..9088].copy_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        let session = match Session::from_bytes(&bytes) {
            Ok(session) => session,
            Err(err) => panic!("a partial Revit file must still open, got {err}"),
        };
        let source = session.source().expect("a Revit file has a source");
        assert!(source.partial, "{source:?}");
        assert!(
            source
                .notes
                .iter()
                .any(|note| note.contains("Formats/Latest")
                    && note.contains("is larger than the stream limit")),
            "no note names Formats/Latest: {:?}",
            source.notes
        );
    }
}
