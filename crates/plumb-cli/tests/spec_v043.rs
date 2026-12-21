//! Acceptance suite for contract v0.4.3 in plumb-cli: `edit --ops` reads operations through the
//! strict JSON form of `EditOp`. A key an op does not take, or a set_* op without `value`, is an
//! error: exit status 1, one `error:` line that names the key, and nothing written.

mod common;

mod strict_ops {
    use super::common::{
        arg, assert_failure, default_opts, json_line, plumb, stderr_of, write_model, TempDir,
    };

    /// Runs `plumb edit` on a generated model with `ops` and returns the output and the -o path.
    fn edit(
        tag: &str,
        ops: &str,
        json: bool,
    ) -> (std::process::Output, std::path::PathBuf, TempDir) {
        let dir = TempDir::new(tag);
        let (model, _) = write_model(&dir, "gen.ifc", &default_opts());
        let ops_file = dir.file("ops.json");
        std::fs::write(&ops_file, ops).expect("write the ops file");
        let out = dir.file("out.ifc");
        let mut args = vec!["edit".to_string()];
        if json {
            args.push("--json".to_string());
        }
        args.extend([
            arg(&model),
            "--ops".to_string(),
            arg(&ops_file),
            "-o".to_string(),
            arg(&out),
        ]);
        (plumb(args), out, dir)
    }

    #[test]
    fn an_unknown_op_key_is_an_error_and_nothing_is_written() {
        for (ops, key) in [
            (r#"[{"op":"set_name","id":609,"valeu":"typo"}]"#, "valeu"),
            (
                r#"[{"op":"move","id":609,"delta":[1000.0,0.0,0.0],"junk":1}]"#,
                "junk",
            ),
            (
                r#"[{"op":"set_name","id":609,"value":"ok"},{"op":"delete","id":609,"force":true}]"#,
                "force",
            ),
        ] {
            let (output, out, _dir) = edit("v043-unknown-key", ops, false);
            assert_failure(&output);
            assert!(
                stderr_of(&output).contains(key),
                "{ops}: {}",
                stderr_of(&output)
            );
            assert!(!out.exists(), "{ops}: nothing is written");
        }
    }

    #[test]
    fn a_text_op_without_value_is_an_error_and_nothing_is_written() {
        let (output, out, _dir) = edit("v043-no-value", r#"[{"op":"set_tag","id":609}]"#, false);
        assert_failure(&output);
        assert!(
            stderr_of(&output).contains("value"),
            "{}",
            stderr_of(&output)
        );
        assert!(!out.exists(), "nothing is written");
    }

    #[test]
    fn an_op_given_as_an_array_is_an_error_and_nothing_is_written() {
        let (output, out, _dir) =
            edit("v043-array-op", r#"[["move",609,[1000.0,0.0,0.0]]]"#, false);
        assert_failure(&output);
        assert!(!out.exists(), "nothing is written");
    }

    #[test]
    fn guard_null_still_clears_and_known_keys_still_apply() {
        let (output, out, _dir) = edit(
            "v043-null",
            r#"[{"op":"set_name","id":609,"value":null},{"op":"set_property","id":609,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}]"#,
            true,
        );
        let reply = json_line(&output);
        assert!(
            reply["changeset"]["modified"]
                .as_array()
                .is_some_and(|m| !m.is_empty()),
            "{reply}"
        );
        let text = std::fs::read_to_string(&out).expect("the edited model is written");
        assert!(text.contains("FireRating"), "the property is in the output");
    }
}
