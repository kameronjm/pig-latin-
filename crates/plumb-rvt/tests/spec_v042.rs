//! Acceptance suite for contract v0.4.2 in plumb-rvt: the panic guard around rvt-rs (panic_guard), Revit diagnostics: partial, notes and Revit names that are not Revit files (revit_diag), the CFB directory check (cfb_reach).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

mod panic_guard {
    //! Contract v0.4.2, plumb-rvt: the guard around every rvt-rs call, and `quiet_guarded_panics`.
    //! Written against the public API only (plumb_rvt, std, the committed fixtures). Deterministic,
    //! no network. Tests that read stderr run this test binary again on one test (`--exact`), with
    //! an environment variable naming that test, so the process-wide panic hook is set in the child
    //! only.

    use plumb_rvt::{
        guard_for_tests, import_bytes, quiet_guarded_panics, RvtError, CFB_MAGIC, READER,
    };
    use std::path::PathBuf;
    use std::process::Output;

    const CHILD_ENV: &str = "PLUMB_RVT_PANIC_GUARD_CHILD";

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt")
            .join(name)
    }

    /// True in the child process that runs exactly the test `test_name`.
    fn in_child(test_name: &str) -> bool {
        std::env::var(CHILD_ENV).ok().as_deref() == Some(test_name)
    }

    /// Runs this test binary again, on the one test `test_name` (child mode selected by the env var).
    fn run_child(test_name: &str) -> Output {
        let exe = std::env::current_exe().expect("the path of the test binary");
        std::process::Command::new(exe)
            .arg("--exact")
            .arg(format!("panic_guard::{test_name}"))
            .arg("--nocapture")
            .arg("--test-threads=1")
            .env(CHILD_ENV, test_name)
            .output()
            .expect("the child test binary runs")
    }

    fn stderr_of(out: &Output) -> String {
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    /// Contract v0.4.2 (guard): a `&str` panic becomes `RvtError::Read` whose text is
    /// "rvt-rs panicked: " followed by the payload. Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_str_panic_becomes_a_read_error_with_its_text() {
        let err = guard_for_tests(|| -> u32 { panic!("forced") })
            .expect_err("a panic inside the guard is an error");
        assert!(
            matches!(err, RvtError::Read(_)),
            "not a Read error: {err:?}"
        );
        assert_eq!(
            err.to_string(),
            "cannot read the Revit file: rvt-rs panicked: forced",
            "the Display text of the caught panic: {err:?}"
        );
    }

    /// Contract v0.4.2 (guard): a formatted panic (a `String` payload) keeps its text verbatim.
    /// Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_formatted_panic_keeps_its_text() {
        let block = 3;
        let err = guard_for_tests(move || -> u32 { panic!("bad block {block}") })
            .expect_err("a panic inside the guard is an error");
        assert_eq!(
            err.to_string(),
            "cannot read the Revit file: rvt-rs panicked: bad block 3",
            "the Display text of a String payload: {err:?}"
        );
    }

    /// Contract v0.4.2 (guard): a payload that is neither `&str` nor `String` gives the fixed text
    /// "a payload that is not text". Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_panic_with_a_value_that_is_not_text_says_so() {
        let err = guard_for_tests(|| -> u32 { std::panic::panic_any(42_u32) })
            .expect_err("a panic inside the guard is an error");
        assert_eq!(
            err.to_string(),
            "cannot read the Revit file: rvt-rs panicked: a payload that is not text",
            "the Display text of a non-text payload: {err:?}"
        );
    }

    /// Contract v0.4.2 (guard): each `\n` and `\r` in a `&str` payload becomes a space, so the
    /// error stays one line. Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_multi_line_str_payload_becomes_one_line() {
        let err = guard_for_tests(|| -> u32 { panic!("first\nsecond\rthird") })
            .expect_err("a panic inside the guard is an error");
        assert_eq!(
            err.to_string(),
            "cannot read the Revit file: rvt-rs panicked: first second third",
            "the Display text of a multi-line &str payload: {err:?}"
        );
    }

    /// Contract v0.4.2 (guard): a `String` payload with a newline also has it replaced by a space.
    /// Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_multi_line_string_payload_becomes_one_line() {
        let err = guard_for_tests(|| -> u32 { panic!("first {}\nsecond", 1) })
            .expect_err("a panic inside the guard is an error");
        assert_eq!(
            err.to_string(),
            "cannot read the Revit file: rvt-rs panicked: first 1 second",
            "the Display text of a multi-line String payload: {err:?}"
        );
    }

    /// Contract v0.4.2 (guard): `guard_for_tests(f)` returns `Ok` of the value of a call that does
    /// not panic. Current code: lib.rs:104-106 is todo!().
    #[test]
    fn a_call_without_a_panic_returns_its_value() {
        let value = guard_for_tests(|| 7_u32).expect("a call that does not panic is Ok");
        assert_eq!(
            value, 7,
            "the value of a call that does not panic: {value:?}"
        );
    }

    /// Contract v0.4.2 (guard): the guard decrements its counter and leaves no state behind, so a
    /// later import of the fixture still works. Current code: the first call panics in todo!()
    /// (lib.rs:106), so the test fails there.
    #[test]
    fn an_import_still_works_after_a_caught_panic() {
        let first = guard_for_tests(|| -> u32 { panic!("first") });
        assert!(
            matches!(first, Err(RvtError::Read(_))),
            "the caught panic is a Read error: {first:?}"
        );
        let bytes = std::fs::read(fixture("synthetic-2024.rvt")).expect("the synthetic fixture");
        let import =
            import_bytes(bytes).expect("the synthetic fixture imports after a caught panic");
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(import.source.reader, READER, "{:?}", import.source);
    }

    /// Contract v0.4.2 (CLI error output, quiet hook): after `quiet_guarded_panics`, a panic caught
    /// by the guard writes nothing to stderr; only the caller's single `error:` line appears. Run
    /// in a child process: the hook is process-wide. Current code: quiet_guarded_panics() is
    /// todo!() (lib.rs:99), so the child exits 101 and the status check fails.
    #[test]
    fn a_caught_panic_prints_only_the_callers_error_line() {
        const NAME: &str = "a_caught_panic_prints_only_the_callers_error_line";
        if in_child(NAME) {
            quiet_guarded_panics();
            let err = guard_for_tests(|| -> u32 { panic!("forced\ndetail") })
                .expect_err("a panic inside the guard is an error");
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert_eq!(
            out.status.code(),
            Some(1),
            "the child exit status; stderr was {stderr:?}"
        );
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(
            lines,
            vec!["error: cannot read the Revit file: rvt-rs panicked: forced detail"],
            "stderr must hold only the caller's error line, got: {stderr:?}"
        );
    }

    /// Contract v0.4.2 (quiet hook): "a panic hook that writes nothing for a panic on a thread whose
    /// counter of running guards is above zero". A panic inside `guard_for_tests` with the hook
    /// installed leaves stderr empty, and the child exits 0. Current code: lib.rs:99 is todo!().
    #[test]
    fn a_panic_inside_a_guard_writes_nothing_to_stderr() {
        const NAME: &str = "a_panic_inside_a_guard_writes_nothing_to_stderr";
        if in_child(NAME) {
            quiet_guarded_panics();
            let err = guard_for_tests(|| -> u32 { panic!("silent one") })
                .expect_err("a panic inside the guard is an error");
            assert_eq!(
                err.to_string(),
                "cannot read the Revit file: rvt-rs panicked: silent one",
                "the Display text: {err:?}"
            );
            return;
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert!(
            out.status.success(),
            "child exit status {:?}; stderr: {stderr:?}",
            out.status.code()
        );
        assert!(stderr.is_empty(), "stderr must be empty, got: {stderr:?}");
    }

    /// Contract v0.4.2 (quiet hook): "otherwise calls the hook that was installed before it". A
    /// panic on a thread with no running guard (here, a named thread outside any guard) still prints
    /// through the default hook. Current code: lib.rs:99 is todo!().
    #[test]
    fn a_panic_outside_every_guard_still_prints_through_the_previous_hook() {
        const NAME: &str = "a_panic_outside_every_guard_still_prints_through_the_previous_hook";
        if in_child(NAME) {
            quiet_guarded_panics();
            let handle = std::thread::Builder::new()
                .name("outside-guard".to_string())
                .spawn(|| -> u32 { panic!("outside the guard") })
                .expect("the thread spawns");
            let joined = handle.join();
            assert!(joined.is_err(), "the thread must have panicked: {joined:?}");
            return;
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert!(
            out.status.success(),
            "child exit status {:?}; stderr: {stderr:?}",
            out.status.code()
        );
        assert!(
            // The default hook prints "thread '<name>' panicked at", or with newer toolchains
            // "thread '<name>' (<id>) panicked at": accept both.
            stderr.contains("thread 'outside-guard'") && stderr.contains("panicked at"),
            "the previous hook must print the panic of a thread outside every guard; stderr: {stderr:?}"
        );
        assert!(
            stderr.contains("outside the guard"),
            "the previous hook must print the panic message; stderr: {stderr:?}"
        );
    }

    /// Contract v0.4.2 (quiet hook, thread-local counter): the counter is "this thread's counter of
    /// running guards", so a panic on a NEW thread spawned inside a guard has no running guard and
    /// still prints. A process-wide counter would silence it. Current code: lib.rs:99 is todo!().
    #[test]
    fn a_panic_on_another_thread_inside_a_guard_still_prints() {
        const NAME: &str = "a_panic_on_another_thread_inside_a_guard_still_prints";
        if in_child(NAME) {
            quiet_guarded_panics();
            let result = guard_for_tests(|| {
                let inner = std::thread::Builder::new()
                    .name("inner-thread".to_string())
                    .spawn(|| -> u32 { panic!("from the inner thread") })
                    .expect("the thread spawns");
                let _ = inner.join();
                7_u32
            });
            assert_eq!(
                result.as_ref().ok(),
                Some(&7_u32),
                "the outer guarded call must return its value: {result:?}"
            );
            return;
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert!(
            out.status.success(),
            "child exit status {:?}; stderr: {stderr:?}",
            out.status.code()
        );
        assert!(
            // The default hook prints "thread '<name>' panicked at", or with newer toolchains
            // "thread '<name>' (<id>) panicked at": accept both.
            stderr.contains("thread 'inner-thread'") && stderr.contains("panicked at"),
            "a panic on a thread with no running guard must print; stderr: {stderr:?}"
        );
        assert!(
            stderr.contains("from the inner thread"),
            "the message of that panic must print; stderr: {stderr:?}"
        );
    }

    /// Contract v0.4.2 (guard counter): the counter is decremented after each call, caught or not,
    /// and nested guards count. After two caught panics (one plain, one nested in another guard),
    /// a plain panic on the main thread must print, and the earlier ones must stay silent.
    /// Current code: lib.rs:99 is todo!().
    #[test]
    fn a_guard_counter_returns_to_zero_after_caught_and_nested_panics() {
        const NAME: &str = "a_guard_counter_returns_to_zero_after_caught_and_nested_panics";
        if in_child(NAME) {
            quiet_guarded_panics();
            let first = guard_for_tests(|| -> u32 { panic!("caught one") });
            assert!(
                matches!(first, Err(RvtError::Read(_))),
                "the first caught panic must be a Read error: {first:?}"
            );
            let mut inner_text = String::new();
            let nested = guard_for_tests(|| -> u32 {
                let inner = guard_for_tests(|| -> u32 { panic!("inner one") });
                if let Err(err) = inner {
                    inner_text = err.to_string();
                }
                panic!("outer one")
            });
            assert_eq!(
                inner_text, "cannot read the Revit file: rvt-rs panicked: inner one",
                "the inner guard's error text"
            );
            assert_eq!(
                nested.as_ref().err().map(|e| e.to_string()),
                Some("cannot read the Revit file: rvt-rs panicked: outer one".to_string()),
                "the outer guard's error text: {nested:?}"
            );
            let caught = std::panic::catch_unwind(|| -> u32 { panic!("after the guards") });
            assert!(
                caught.is_err(),
                "the plain catch_unwind must catch its panic: is_err was {}",
                caught.is_err()
            );
            return;
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert!(
            out.status.success(),
            "child exit status {:?}; stderr: {stderr:?}",
            out.status.code()
        );
        assert!(
            stderr.contains("after the guards"),
            "a panic after every guard has ended must print (counter back to zero); stderr: {stderr:?}"
        );
        assert!(
            !stderr.contains("caught one")
                && !stderr.contains("inner one")
                && !stderr.contains("outer one"),
            "panics inside guards must stay silent; stderr: {stderr:?}"
        );
    }

    /// Contract v0.4.2 (quiet_guarded_panics): "installs, once per process" means a second call
    /// changes nothing: the guarded panic stays silent and an outside panic prints. Weakness: a
    /// double installation cannot be seen in output counts, so this pins only the observable part.
    /// Current code: quiet_guarded_panics() is todo!() (lib.rs:99), so the child exits 101.
    #[test]
    fn quiet_guarded_panics_may_be_called_twice() {
        const NAME: &str = "quiet_guarded_panics_may_be_called_twice";
        if in_child(NAME) {
            quiet_guarded_panics();
            quiet_guarded_panics();
            let _ = guard_for_tests(|| -> u32 { panic!("inside forced") });
            let _ = std::panic::catch_unwind(|| -> u32 { panic!("outside forced") });
            std::process::exit(0);
        }
        let out = run_child(NAME);
        let stderr = stderr_of(&out);
        assert!(
            out.status.success(),
            "child exit status {:?}; stderr: {stderr:?}",
            out.status.code()
        );
        assert_eq!(
            stderr.matches("outside forced").count(),
            1,
            "the outside panic must print exactly once; stderr: {stderr:?}"
        );
        assert!(
            !stderr.contains("inside forced"),
            "the guarded panic must be silent; stderr: {stderr:?}"
        );
    }

    /// Contract v0.4.2 (guard, must not change): an rvt-rs error that is not a panic stays a
    /// `Read` error whose text does not mention a panic. Input: the CFB signature then 100 zero
    /// bytes (108 bytes, under the 512-byte CFB header). cfb 0.16.0 returns an invalid-data error
    /// for a file shorter than its header (cfb lib.rs:434-437), which rvt-rs maps to Error::Cfb
    /// ("CFB open: ..."). No panic. Passes on the skeleton: import_bytes is the v0.4.1 code.
    #[test]
    fn guard_an_rvt_error_is_still_a_read_error_without_panic_text() {
        let mut bytes = CFB_MAGIC.to_vec();
        bytes.extend_from_slice(&[0_u8; 100]);
        let err = import_bytes(bytes).expect_err("garbage after the signature is an error");
        assert!(
            matches!(err, RvtError::Read(_)),
            "not a Read error: {err:?}"
        );
        let text = err.to_string();
        assert!(
            text.starts_with("cannot read the Revit file: "),
            "the error text is {text:?}"
        );
        assert!(
            !text.contains("panicked"),
            "an rvt-rs error must not mention a panic: {text:?}"
        );
    }

    /// Contract v0.4.2 (guard, must not change): the guard changes no output of a clean import.
    /// The synthetic fixture still gives the committed STEP text, version 2024, build
    /// "20230101_0000(x64)", READER, not partial, and no notes. Passes on the skeleton
    /// (import_bytes is unchanged for this input; spec.rs asserts the same build).
    #[test]
    fn guard_import_output_is_unchanged_by_the_guard() {
        let bytes = std::fs::read(fixture("synthetic-2024.rvt")).expect("the synthetic fixture");
        let import = import_bytes(bytes).expect("the synthetic fixture imports");
        let expected =
            std::fs::read(fixture("synthetic-2024.ifc")).expect("the committed STEP text");
        assert!(
            import.step == expected,
            "STEP text differs from synthetic-2024.ifc: {} bytes, expected {}",
            import.step.len(),
            expected.len()
        );
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(
            import.source.build.as_deref(),
            Some("20230101_0000(x64)"),
            "{:?}",
            import.source
        );
        assert_eq!(import.source.reader, READER, "{:?}", import.source);
        assert!(!import.source.partial, "{:?}", import.source);
        assert!(import.source.notes.is_empty(), "{:?}", import.source.notes);
    }

    /// Contract v0.4.2 (guard, must not change): "Unwinding is required: the workspace must not set
    /// `panic = \"abort\"`, which would make the guard inert." Checks the workspace manifest and
    /// this crate's manifest, ignoring whitespace. Passes on the skeleton (no such setting).
    #[test]
    fn guard_the_workspace_does_not_abort_on_panic() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for manifest in [root.join("../../Cargo.toml"), root.join("Cargo.toml")] {
            let text = std::fs::read_to_string(&manifest)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest.display()));
            let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            assert!(
                !squeezed.contains("panic=\"abort\""),
                "{} sets panic = \"abort\", which makes the guard inert",
                manifest.display()
            );
        }
    }
}

mod revit_diag {
    //! Contract v0.4.2, plumb-rvt: step 2 and the partial/notes paragraph (a) to (e), and the
    //! plumb-rvt acceptance checklist (v0.4.2 sentences). Inputs are the synthetic fixture changed in
    //! memory; nothing is read from the network. BasicFileInfo (230 bytes, mini stream) has byte k at
    //! file byte 16384 + k; the 8-byte stream size of directory entries 6, 11 and 13 is at 9080, 9720
    //! and 9976.

    use plumb_rvt::{import_bytes, is_revit, RvtError, READER};
    use std::path::PathBuf;

    /// File offset of BasicFileInfo byte 0.
    const BFI: usize = 16384;
    /// The stream size fields of directory entries 6, 11 and 13, with the stream each one belongs to.
    const SIZE_FIELDS: [(usize, &str); 3] = [
        (9080, "Formats/Latest"),
        (9720, "Global/Latest"),
        (9976, "PartAtom"),
    ];
    /// Contract (v0.4.2) paragraph (a), the note for a build that is missing.
    const NO_BUILD: &str = "BasicFileInfo has no build tag, so the build is unknown";
    /// Contract (v0.4.2) paragraph (a), the note for a build tag with a control character.
    const CONTROL: &str =
        "BasicFileInfo build tag holds a control character, so the version and build are unknown";
    /// The build of the synthetic fixture.
    const BUILD: &str = "20230101_0000(x64)";

    fn fixture_bytes() -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt")
            .join("synthetic-2024.rvt");
        let bytes = std::fs::read(&path).expect("fixture synthetic-2024.rvt");
        assert_eq!(bytes.len(), 20480, "fixture length");
        bytes
    }

    /// The UTF-16LE bytes of `text`, which is how BasicFileInfo stores its text.
    fn utf16le(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect()
    }

    /// The fixture with the 8-byte stream size at `at` set to 0xFFFFFFFF (over the stream limit).
    fn huge_stream_size(at: usize) -> Vec<u8> {
        let mut bytes = fixture_bytes();
        bytes[at..at + 8].copy_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        bytes
    }

    /// True when `note` is rvt-rs's text for a stream over the limit (`UnreadStream`) that names `stream`.
    fn is_unread_note(note: &str, stream: &str) -> bool {
        note.contains(stream) && note.contains("is larger than the stream limit")
    }

    /// Guard: the offsets and sizes the other tests rely on hold in the fixture.
    #[test]
    fn guard_fixture_offsets_hold() {
        let bytes = fixture_bytes();
        assert_eq!(
            &bytes[BFI..BFI + 8],
            &utf16le("2024")[..],
            "BasicFileInfo version text at {BFI}"
        );
        assert_eq!(
            &bytes[BFI + 12..BFI + 16],
            &utf16le("20")[..],
            "build characters `20` at BasicFileInfo bytes 12 to 15"
        );
        assert_eq!(
            &bytes[9080..9088],
            &119u64.to_le_bytes()[..],
            "stream size of Formats/Latest"
        );
        assert_eq!(
            &bytes[9720..9728],
            &168u64.to_le_bytes()[..],
            "stream size of Global/Latest"
        );
        assert_eq!(
            &bytes[9976..9984],
            &305u64.to_le_bytes()[..],
            "stream size of PartAtom"
        );
    }

    /// Guard (v0.4.1 and v0.4.2): the whole fixture is read whole. No notes, build known.
    #[test]
    fn guard_the_whole_fixture_is_complete_with_no_notes() {
        let import = import_bytes(fixture_bytes()).expect("the fixture imports");
        assert!(!import.source.partial, "partial: {:?}", import.source);
        assert!(
            import.source.notes.is_empty(),
            "notes of the whole fixture: {:?}",
            import.source.notes
        );
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(
            import.source.build.as_deref(),
            Some(BUILD),
            "{:?}",
            import.source
        );
        assert_eq!(import.source.reader, READER, "{:?}", import.source);
    }

    /// Guard (v0.4 rule, unchanged; checklist v0.4.2 "`NotRevit` for IFC bytes"): bytes without the
    /// CFB signature are not Revit and import as `NotRevit`. import_bytes lib.rs:61-62.
    #[test]
    fn guard_ifc_bytes_are_not_revit() {
        assert!(!is_revit(b"ISO-10303-21;\nEND-ISO-10303-21;\n"));
        let result = import_bytes(b"ISO-10303-21;\n".to_vec());
        assert!(
            matches!(result, Err(RvtError::NotRevit)),
            "IFC bytes must be NotRevit, got {:?}",
            result.as_ref().err()
        );
    }

    /// Contract (v0.4.2) "`partial` (v0.4.2) is `true` when `run.diagnostics.is_partial()`" and
    /// paragraph (c) "each entry of `run.unread`, formatted with `Display`": the unread stream
    /// Formats/Latest makes the import partial, and its note names the stream.
    /// v0.4.1 gives partial true and no notes (lib.rs:72-73, the notes are `run.notes` only).
    #[test]
    fn an_unread_stream_is_partial_with_a_note_that_names_it() {
        let import = import_bytes(huge_stream_size(9080)).expect("a partial read still imports");
        assert!(import.source.partial, "{:?}", import.source);
        assert!(
            import
                .source
                .notes
                .iter()
                .any(|note| is_unread_note(note, "Formats/Latest")),
            "no note names Formats/Latest: {:?}",
            import.source.notes
        );
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(
            import.source.build.as_deref(),
            Some(BUILD),
            "{:?}",
            import.source
        );
    }

    /// Contract (v0.4.2) "every partial import has at least one note", and paragraph (c): the same
    /// fault in three directory entries; each partial import has a note that names its stream.
    /// v0.4.1 gives partial true and no notes for all three (lib.rs:72-73).
    #[test]
    fn every_partial_import_has_a_note_that_names_its_stream() {
        for (at, stream) in SIZE_FIELDS {
            let import = import_bytes(huge_stream_size(at)).expect("a partial read still imports");
            assert!(import.source.partial, "offset {at}: {:?}", import.source);
            assert!(
                !import.source.notes.is_empty(),
                "offset {at}: a partial import has no note: {:?}",
                import.source
            );
            assert!(
                import
                    .source
                    .notes
                    .iter()
                    .any(|note| is_unread_note(note, stream)),
                "offset {at}: no note names {stream}: {:?}",
                import.source.notes
            );
        }
    }

    /// Contract (v0.4.2) checklist: "BasicFileInfo bytes 12 to 15 zeroed: `version == Some(2024)`, `build == None`,
    /// `partial == false`, the single note `BasicFileInfo has no build tag, so the build is unknown`".
    /// v0.4.1 gives the same fields with no notes (lib.rs:67, 73), so the note check fails.
    #[test]
    fn a_basic_file_info_with_no_build_tag_is_complete_with_one_note() {
        let mut bytes = fixture_bytes();
        bytes[BFI + 12..BFI + 16].fill(0);
        let import = import_bytes(bytes).expect("imports");
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(import.source.build, None, "{:?}", import.source);
        assert!(!import.source.partial, "{:?}", import.source);
        assert_eq!(
            import.source.notes,
            vec![NO_BUILD.to_string()],
            "the single note, got {:?}",
            import.source.notes
        );
    }

    /// Contract (v0.4.2) checklist: "BasicFileInfo bytes 20 to 21 zeroed: `build == None`, `partial == false`,
    /// the single note `BasicFileInfo has no build tag, so the build is unknown`" (the NUL breaks the
    /// plain build tag, so rvt-rs gives no build). v0.4.1 gives no notes (lib.rs:73).
    #[test]
    fn a_nul_inside_the_build_tag_is_complete_with_the_no_build_note() {
        let mut bytes = fixture_bytes();
        bytes[BFI + 20..BFI + 22].fill(0);
        let import = import_bytes(bytes).expect("imports");
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(import.source.build, None, "{:?}", import.source);
        assert!(!import.source.partial, "{:?}", import.source);
        assert_eq!(
            import.source.notes,
            vec![NO_BUILD.to_string()],
            "the single note, got {:?}",
            import.source.notes
        );
    }

    /// Contract (v0.4.2) checklist: "BasicFileInfo bytes 12 to 229 zeroed" gives `version == Some(2024)`,
    /// `build == None`, `partial == false` and the single no-build note (the build is cut before it
    /// starts). v0.4.1 gives no notes (lib.rs:73).
    #[test]
    fn a_basic_file_info_cut_before_its_build_is_complete_with_the_no_build_note() {
        let mut bytes = fixture_bytes();
        bytes[BFI + 12..BFI + 230].fill(0);
        let import = import_bytes(bytes).expect("imports");
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        assert_eq!(import.source.build, None, "{:?}", import.source);
        assert!(!import.source.partial, "{:?}", import.source);
        assert_eq!(
            import.source.notes,
            vec![NO_BUILD.to_string()],
            "the single note, got {:?}",
            import.source.notes
        );
    }

    /// Contract (v0.4.2) E3 and paragraph (a): "unless the build holds a character for which `char::is_control`
    /// is true; then both are `None`", and the note `BasicFileInfo build tag holds a control character, so
    /// the version and build are unknown`. The text `  Build: 2023`, NUL, `101_0000(x64)` (UTF-16LE from
    /// byte 8, the rest of the stream zero) gives version 2023 on v0.4.1, a silently wrong release.
    #[test]
    fn a_control_character_in_the_build_drops_version_and_build_with_a_note() {
        let mut bytes = fixture_bytes();
        bytes[BFI..BFI + 230].fill(0);
        let text = utf16le("  Build: 2023\u{0}101_0000(x64)");
        bytes[BFI + 8..BFI + 8 + text.len()].copy_from_slice(&text);
        let import = import_bytes(bytes).expect("imports");
        assert_eq!(
            import.source.version, None,
            "a damaged build must not give a version: {:?}",
            import.source
        );
        assert_eq!(import.source.build, None, "{:?}", import.source);
        assert!(!import.source.partial, "{:?}", import.source);
        assert_eq!(
            import.source.notes,
            vec![CONTROL.to_string()],
            "the control-character note, got {:?}",
            import.source.notes
        );
    }

    /// Contract (v0.4.2) paragraph (a): "when step 2 failed, exactly one note `BasicFileInfo could not be read
    /// (<error>), so the Revit version and build are unknown`". The cut file (first 16448 bytes) cannot
    /// read BasicFileInfo. Its first note is that one; v0.4.1 has no such note (lib.rs:68).
    #[test]
    fn an_unreadable_basic_file_info_is_the_first_note() {
        let cut = fixture_bytes()[..16448].to_vec();
        let import = import_bytes(cut).expect("the cut file still imports");
        let source = &import.source;
        assert!(source.partial, "{:?}", source);
        assert_eq!(source.version, None, "{:?}", source);
        assert_eq!(source.build, None, "{:?}", source);
        let first = source.notes.first().map(String::as_str).unwrap_or("");
        assert!(
            first.starts_with("BasicFileInfo could not be read ("),
            "the first note must say BasicFileInfo could not be read: {first:?}; all notes {:?}",
            source.notes
        );
        assert!(
            first.ends_with("), so the Revit version and build are unknown"),
            "the first note must end with the version and build sentence: {first:?}"
        );
        assert!(
            !first.contains('\n') && !first.contains('\r'),
            "the note must be one line: {first:?}"
        );
        let count = source
            .notes
            .iter()
            .filter(|note| note.starts_with("BasicFileInfo could not be read"))
            .count();
        assert_eq!(
            count, 1,
            "exactly one BasicFileInfo note: {:?}",
            source.notes
        );
    }
}

mod cfb_reach {
    //! Contract v0.4.2, "plumb-rvt": the CFB directory check (the "Directory check (v0.4.2)"
    //! bullet), the partial rule and notes (d), and the v0.4.2 checklist sentences for the
    //! directory. Offsets are those of fixtures/rvt/synthetic-2024.rvt: 4096-byte sectors
    //! (sector shift 12), directory in sector 1 at byte 8192, directory entry n at 8192 + 128 * n.
    //! Stream sizes are read as 64-bit words (sector shift 12), so every bit counts.

    use plumb_rvt::{import_bytes, RvtError};
    use std::path::PathBuf;

    /// Byte offset of directory entry 0 (the root entry).
    const DIR: usize = 8192;
    /// Offset of the left sibling word inside a directory entry (MS-CFB 2.6.1).
    const LEFT: usize = 0x44;
    /// Offset of the 64-bit stream size word inside a directory entry.
    const SIZE: usize = 0x78;
    /// Length of the fixture in bytes.
    const FIXTURE_LEN: usize = 20480;
    /// The fixture's size limit for one stream in rvt-rs (256 MiB, as a byte count).
    const STREAM_LIMIT: &str = "268435456";

    fn entry_field(id: usize, field: usize) -> usize {
        DIR + 128 * id + field
    }

    fn fixture_bytes() -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/rvt")
            .join("synthetic-2024.rvt");
        let bytes = std::fs::read(path).expect("read the synthetic fixture");
        assert_eq!(bytes.len(), FIXTURE_LEN, "fixture length");
        bytes
    }

    /// The fixture with `with` written at byte `offset`.
    fn patched(mut bytes: Vec<u8>, offset: usize, with: &[u8]) -> Vec<u8> {
        bytes[offset..offset + with.len()].copy_from_slice(with);
        bytes
    }

    /// The first 16448 bytes of the fixture: cut inside its BasicFileInfo stream.
    fn cut_bytes() -> Vec<u8> {
        fixture_bytes()[..16448].to_vec()
    }

    /// Left sibling of entry 1 (Formats) set to 0xFFFFFFFF: entry 2 (Global) and the entries
    /// reached only through it (7 to 12) are no longer reachable from the root.
    fn left_sibling_cut() -> Vec<u8> {
        patched(fixture_bytes(), entry_field(1, LEFT), &[0xFF; 4])
    }

    /// Size of entry 6 (Formats/Latest) set to 0xFFFFFFFF00000000, far larger than the file.
    fn oversize_stream_6() -> Vec<u8> {
        patched(
            fixture_bytes(),
            entry_field(6, SIZE),
            &[0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF],
        )
    }

    /// The notes of an import, as `&str`, for comparison with literal expectations.
    fn note_texts(notes: &[String]) -> Vec<&str> {
        notes.iter().map(String::as_str).collect()
    }

    /// Contract v0.4.2, "Directory check (v0.4.2)" rule (a), notes (d) in entry-id order, and
    /// the partial rule ("Any finding makes the import partial"): the left sibling of entry 1
    /// cut makes entries 2, 7, 8, 9, 10, 11 and 12 unreachable from the root, so the import is
    /// partial with exactly those seven directory notes, in that order, and the Revit version
    /// is still read.
    /// Fails now: the skeleton's `partial` is `run.diagnostics.is_partial() || basic_info_failed`
    /// (plumb-rvt/src/lib.rs:72), with no directory check, so partial is false.
    #[test]
    fn an_unreachable_directory_entry_makes_the_import_partial_with_a_note_per_entry() {
        let import = import_bytes(left_sibling_cut()).expect("the cut directory still imports");
        assert!(import.source.partial, "{:?}", import.source);
        assert_eq!(import.source.version, Some(2024), "{:?}", import.source);
        let expected: Vec<&str> = vec![
            r#"directory entry 2 "Global" (storage) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 7 "ContentDocuments" (stream) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 8 "DocumentIncrementTable" (stream) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 9 "ElemTable" (stream) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 10 "History" (stream) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 11 "Latest" (stream) is allocated but not reachable from the root entry, so it is not read"#,
            r#"directory entry 12 "PartitionTable" (stream) is allocated but not reachable from the root entry, so it is not read"#,
        ];
        assert_eq!(
            note_texts(&import.source.notes),
            expected,
            "the notes are the seven directory notes, in entry-id order; actual notes: {:?}",
            import.source.notes
        );
    }

    /// Contract v0.4.2, rule (b) with the notes order (c) then (d): a reachable stream whose
    /// declared size (0xFFFFFFFF00000000) is larger than the file makes the import partial;
    /// rvt-rs's note for the stream comes first, then the directory note for entry 6. This is
    /// exactly the checklist sentence "Bytes 9080 to 9087 set to `00 00 00 00 ff ff ff ff`".
    /// Fails now: the skeleton's notes are `run.notes` only (plumb-rvt/src/lib.rs:73), which is
    /// empty for this file on v0.4.1, so both expected notes are missing.
    #[test]
    fn a_stream_declaring_more_bytes_than_the_file_is_partial_with_both_notes_in_order() {
        let import = import_bytes(oversize_stream_6()).expect("the oversize directory imports");
        assert!(import.source.partial, "{:?}", import.source);
        let expected: Vec<&str> = vec![
            r#"stream "Formats/Latest" (18446744069414584320 bytes stored) is larger than the stream limit of 268435456 bytes, so what it holds is missing"#,
            r#"directory entry 6 "Latest" (stream) declares 18446744069414584320 bytes, more than the file's 20480 bytes, so the directory entry is corrupt and the stream is not read"#,
        ];
        assert_eq!(
            note_texts(&import.source.notes),
            expected,
            "exactly two notes: the rvt-rs note, then the directory note; actual notes: {:?}",
            import.source.notes
        );
    }

    /// Contract v0.4.2, rule (b) for the three streams the checklist names (Formats/Latest at
    /// 9080, Global/Latest at 9720, PartAtom at 9976) with a declared size of 0x00000000FFFFFFFF
    /// (4294967295 bytes): the import is partial, the rvt-rs "is larger than the stream limit"
    /// note names that stream, and the last note is the directory note for its entry. The
    /// contract requires "a note naming that stream", so the rvt-rs note is matched exactly
    /// but not counted; other notes may precede the directory note.
    /// Fails now: partial is rvt-rs's own, but the skeleton has no directory note
    /// (plumb-rvt/src/lib.rs:73), so the last note is not the directory note.
    #[test]
    fn a_stream_declaring_four_gib_is_partial_with_its_rvt_rs_note_and_its_directory_note() {
        // (byte offset of the size word, entry id, stream path as rvt-rs names it, leaf name)
        let cases: [(usize, usize, &str, &str); 3] = [
            (9080, 6, "Formats/Latest", "Latest"),
            (9720, 11, "Global/Latest", "Latest"),
            (9976, 13, "PartAtom", "PartAtom"),
        ];
        for (offset, id, stream, leaf) in cases {
            assert_eq!(
                entry_field(id, SIZE),
                offset,
                "entry {id}'s size word is at byte {offset}"
            );
            let import =
                import_bytes(four_gib_size_at(offset)).expect("the oversize directory imports");
            assert!(
                import.source.partial,
                "entry {id} ({stream}): {:?}",
                import.source
            );
            let rvt_rs_note = format!(
                r#"stream "{stream}" (4294967295 bytes stored) is larger than the stream limit of {STREAM_LIMIT} bytes, so what it holds is missing"#
            );
            assert!(
                import.source.notes.iter().any(|note| note == &rvt_rs_note),
                "entry {id} ({stream}): expected a note {rvt_rs_note:?}; actual notes: {:?}",
                import.source.notes
            );
            let directory_note = format!(
                r#"directory entry {id} "{leaf}" (stream) declares 4294967295 bytes, more than the file's 20480 bytes, so the directory entry is corrupt and the stream is not read"#
            );
            assert_eq!(
                import.source.notes.last().map(String::as_str),
                Some(directory_note.as_str()),
                "entry {id} ({stream}): the last note is the directory note; actual notes: {:?}",
                import.source.notes
            );
        }
    }

    /// The fixture with the 8-byte size word at byte `offset` set to 4294967295, as in
    /// `a_stream_declaring_four_gib_is_partial_with_its_rvt_rs_note_and_its_directory_note`.
    fn four_gib_size_at(offset: usize) -> Vec<u8> {
        patched(
            fixture_bytes(),
            offset,
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00],
        )
    }

    /// Contract v0.4.2, "So a partial import always has at least one note." (notes (e) and the
    /// invariant), checked on every partial variant this item makes: the left sibling cut, the
    /// oversize stream at 9080, the cut file, and the 4-GiB streams at 9720 and 9976.
    /// Fails now: the oversize variants (9080, 9720, 9976) are partial with empty notes on the
    /// skeleton, because notes are `run.notes` only (plumb-rvt/src/lib.rs:73).
    #[test]
    fn a_partial_import_always_has_a_note() {
        let variants: Vec<(&str, Vec<u8>)> = vec![
            ("left sibling cut", left_sibling_cut()),
            ("oversize stream 6", oversize_stream_6()),
            ("cut file", cut_bytes()),
            ("4-GiB stream 11", four_gib_size_at(9720)),
            ("4-GiB stream 13", four_gib_size_at(9976)),
        ];
        for (name, bytes) in variants {
            let import = import_bytes(bytes).expect("the variant imports");
            assert!(
                !import.source.partial || !import.source.notes.is_empty(),
                "{name}: a partial import has no note: {:?}",
                import.source
            );
        }
    }

    /// Contract v0.4.2, notes (a): the cut file's first note is the failed BasicFileInfo read,
    /// which starts with `BasicFileInfo could not be read (` and ends with `), so the Revit
    /// version and build are unknown` (checklist sentence for the cut file). The version and
    /// build stay None, and the import is partial.
    /// Fails now: the skeleton sets `basic_info_failed` (plumb-rvt/src/lib.rs:68-70) but writes no
    /// BasicFileInfo note; notes are `run.notes` only (lib.rs:73), so the first note is rvt-rs's.
    #[test]
    fn the_cut_file_first_note_says_basic_file_info_could_not_be_read() {
        let import = import_bytes(cut_bytes()).expect("the cut file still imports");
        assert!(import.source.partial, "{:?}", import.source);
        assert_eq!(import.source.version, None, "{:?}", import.source);
        assert_eq!(import.source.build, None, "{:?}", import.source);
        let first = import
            .source
            .notes
            .first()
            .map(String::as_str)
            .unwrap_or("<no notes>");
        assert!(
            first.starts_with("BasicFileInfo could not be read (")
                && first.ends_with("), so the Revit version and build are unknown"),
            "the first note is the BasicFileInfo note; actual first note: {first:?}; all notes: {:?}",
            import.source.notes
        );
    }

    /// Guard (v0.4.1 behaviour kept): garbage links in a free directory entry (entry 31, object
    /// type 0) are not reported and do not make the import partial; the directory check counts
    /// only allocated entries. Contract v0.4.2: "An entry is *allocated* when its object type
    /// (byte 0x42) is not 0." Passes now: the skeleton reads no directory links.
    #[test]
    fn guard_garbage_links_in_a_free_directory_entry_are_not_reported() {
        let bytes = patched(
            fixture_bytes(),
            entry_field(31, LEFT),
            &[0x02, 0x00, 0x00, 0x00],
        );
        let import = import_bytes(bytes).expect("the file imports");
        assert!(!import.source.partial, "{:?}", import.source);
        assert!(import.source.notes.is_empty(), "{:?}", import.source.notes);
    }

    /// Guard (v0.4.1 behaviour kept): the whole synthetic fixture is not partial and has no
    /// notes; every directory entry is reachable and every stream is within the file.
    /// Contract v0.4.2 checklist: "The whole fixture stays `partial == false` with no notes."
    /// Passes now.
    #[test]
    fn guard_the_whole_fixture_is_still_not_partial_and_has_no_notes() {
        let import = import_bytes(fixture_bytes()).expect("the fixture imports");
        assert!(!import.source.partial, "{:?}", import.source);
        assert!(import.source.notes.is_empty(), "{:?}", import.source.notes);
    }

    /// Guard (v0.4.1 behaviour kept): a sector shift that is neither 9 nor 12 is refused by
    /// cfb when the file is opened (cfb-0.16.0 src/internal/header.rs:91-98, the shift must
    /// match the version), before the directory check could give a partial import; the import
    /// is a `Read` error, as for any step 1 failure. Contract v0.4.2: "An error in step 1, 3 or
    /// 4 is `Read` with the error's `Display` text. A partial read is not an error."
    /// Passes now.
    #[test]
    fn guard_a_sector_shift_other_than_9_or_12_is_a_read_error() {
        let bytes = patched(fixture_bytes(), 0x1E, &[0x07, 0x00]);
        match import_bytes(bytes) {
            Err(RvtError::Read(_)) => {}
            other => panic!(
                "a file with sector shift 7 must be a Read error, not an import; got {:?}",
                other.map(|import| import.source)
            ),
        }
    }

    /// Guard (never panics): a corrupt first directory sector (0x30) makes the import either a
    /// `Read` error, or an import that is partial and says why. The check never panics.
    /// Contract v0.4.2: "plumb-rvt itself never panics on malformed input, the directory check
    /// included." Passes now: cfb-0.16.0 src/lib.rs:617-640 rejects a directory sector beyond the
    /// file at open, so the result is `Read`.
    #[test]
    fn guard_a_corrupt_directory_start_never_panics() {
        let bytes = patched(fixture_bytes(), 0x30, &0x7FFF_FFF0u32.to_le_bytes());
        match import_bytes(bytes) {
            Err(RvtError::Read(_)) => {}
            Ok(import) => assert!(
                import.source.partial && !import.source.notes.is_empty(),
                "an import of a corrupt directory is partial with a note: {:?}",
                import.source
            ),
            other => panic!(
                "a corrupt directory start must be a Read error or a partial import; got {:?}",
                other.map(|import| import.source)
            ),
        }
    }

    /// Guard (cfb's reading, v0.4.2 review): "every word after the first 0xFFFFFFFF counts as
    /// 0xFFFFFFFF (`cfb` stops reading the header there)" and "a FAT word that names a regular
    /// sector (at most 0xFFFFFFFA) beyond the end of the file ends the chain, as `cfb` makes it
    /// when it opens the file". Header DIFAT word 13 (bytes 128 to 131) set to 0x7FFFFFFF, and
    /// separately the FAT word of the directory sector (bytes 4100 to 4103) set to 256: cfb reads
    /// both files whole, so the import is complete, with no notes and the fixture's STEP text.
    /// Differential fuzzing against cfb found the first v0.4.2 check calling both unreadable.
    #[test]
    fn guard_words_cfb_ignores_or_ends_a_chain_at_give_a_complete_import() {
        let whole = import_bytes(fixture_bytes()).expect("the fixture imports");
        let cases = [
            (
                "header DIFAT word 13",
                patched(fixture_bytes(), 128, &0x7FFF_FFFFu32.to_le_bytes()),
            ),
            (
                "FAT word of the directory sector",
                patched(fixture_bytes(), 4100, &256u32.to_le_bytes()),
            ),
        ];
        for (what, bytes) in cases {
            let import = import_bytes(bytes).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            assert!(!import.source.partial, "{what}: {:?}", import.source);
            assert!(
                import.source.notes.is_empty(),
                "{what}: {:?}",
                import.source.notes
            );
            assert!(import.step == whole.step, "{what}: the STEP text differs");
        }
    }

    /// Guard: "Bytes 4100 to 4103 set to `ff ff ff ff`: `Err(Read)` (a free sector inside the
    /// directory chain; `cfb` refuses the file)".
    #[test]
    fn guard_a_free_sector_in_the_directory_chain_is_a_read_error() {
        let bytes = patched(fixture_bytes(), 4100, &[0xFF; 4]);
        match import_bytes(bytes) {
            Err(RvtError::Read(_)) => {}
            other => panic!(
                "expected a Read error, got {:?}",
                other.map(|import| import.source)
            ),
        }
    }
}

#[test]
fn a_revit_file_is_told_from_an_office_file_by_its_directory() {
    // Directory entries of 128 bytes: the name in UTF-16, and its length at byte 64 (v0.5.0).
    let entry = |name: &str| {
        let mut entry: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let len = entry.len() as u16 + 2;
        entry.resize(128, 0);
        entry[64..66].copy_from_slice(&len.to_le_bytes());
        entry
    };
    let file = |names: &[&str], shift: usize| {
        let mut bytes = plumb_rvt::CFB_MAGIC.to_vec();
        bytes.resize(512 + shift, 0);
        names.iter().for_each(|name| bytes.extend(entry(name)));
        bytes
    };
    let names = ["Root Entry", "Formats", "BasicFileInfo"];
    assert!(plumb_rvt::has_revit_streams(&file(&names, 0)));
    assert!(plumb_rvt::has_revit_streams(&file(&names[2..], 512)));
    // One of the others is enough, when the entry of BasicFileInfo is damaged.
    assert!(plumb_rvt::has_revit_streams(&file(
        &["Root Entry", "Partitions"],
        0
    )));
    assert!(!plumb_rvt::has_revit_streams(&file(
        &["Root Entry", "Workbook"],
        0
    )));
    assert!(!plumb_rvt::has_revit_streams(&file(&["BasicFileInfo2"], 0)));
    assert!(!plumb_rvt::has_revit_streams(&file(&["BasicFile"], 0)));
    // A name inside of a stream is no entry.
    assert!(!plumb_rvt::has_revit_streams(&file(&names, 2)));
    assert!(!plumb_rvt::has_revit_streams(&[]));
}
