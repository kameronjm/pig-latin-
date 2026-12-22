//! Contract v0.4.3 acceptance tests for plumb-core.
//!
//! strict_arguments: a key a tool does not take, at any depth, is an invalid argument. The tool
//! returns an error result that names the key, and nothing is applied, undone, redone or saved.
//! fifo_save (unix): `Session::save` opens its target without waiting, so a FIFO that no process
//! reads is an error at once instead of a hang; a FIFO with a reader is written whole.

/// A hand-written IFC model. Entity #2 is the IFCWALL whose Name (attribute 2) is 'W1'.
const HAND_IFC: &str = "ISO-10303-21;\n\
HEADER;\n\
FILE_DESCRIPTION(('ViewDefinition [X]'),'2;1');\n\
FILE_SCHEMA(('IFC4'));\n\
ENDSEC;\n\
DATA;\n\
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\n\
#2=IFCWALL('0YvctVUKr0kugbFTf53O9M',$,'W1',$,$,$,$,$,$);\n\
ENDSEC;\n\
END-ISO-10303-21;\n";

mod strict_arguments {
    use super::HAND_IFC;
    use plumb_core::{ClashSpec, PlumbTools, RenderSpec, Session};
    use plumb_mcp::{Content, ToolHandler, ToolResult};
    use serde_json::{json, Value};
    use std::path::PathBuf;

    fn tools() -> PlumbTools {
        PlumbTools::new(
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses"),
        )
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

    #[track_caller]
    fn assert_names(result: &ToolResult, key: &str) {
        assert!(
            result.is_error,
            "an argument {key:?} must give an error result, got {}",
            text_of(result)
        );
        assert!(
            text_of(result).contains(key),
            "the error {:?} does not name {key:?}",
            text_of(result)
        );
    }

    fn name_of_wall(tools: &mut PlumbTools) -> Value {
        json_of(&tools.call("query", json!({"element": "#2"})))["name"].clone()
    }

    fn depths(tools: &mut PlumbTools) -> (u64, u64) {
        let summary = json_of(&tools.call("query", json!({})));
        (
            summary["undo_depth"].as_u64().unwrap(),
            summary["redo_depth"].as_u64().unwrap(),
        )
    }

    fn scratch(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v043-{test}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create the scratch directory");
        dir
    }

    #[test]
    fn query_names_an_unknown_top_level_key() {
        let mut tools = tools();
        assert_names(&tools.call("query", json!({"bogus": 1})), "bogus");
        assert_names(
            &tools.call("query", json!({"element": "#2", "xyzzy": true})),
            "xyzzy",
        );
        assert_names(
            &tools.call(
                "query",
                json!({"filter": {"types": ["IfcWall"]}, "propertie": true}),
            ),
            "propertie",
        );
    }

    #[test]
    fn query_names_an_unknown_filter_key() {
        let mut tools = tools();
        assert_names(
            &tools.call("query", json!({"filter": {"typez": ["IfcWall"]}})),
            "typez",
        );
        assert_names(
            &tools.call(
                "query",
                json!({"filter": {"types": ["IfcWall"], "limt": 1}}),
            ),
            "limt",
        );
        assert_names(
            &tools.call(
                "query",
                json!({"filter": {"property": {"name": "FireRating", "psett": "P"}}}),
            ),
            "psett",
        );
    }

    #[test]
    fn a_json_array_is_not_a_filter_a_clash_set_or_an_op() {
        let mut tools = tools();
        for filter in [json!([]), json!([["IfcWall"]])] {
            let result = tools.call("query", json!({"filter": filter}));
            assert!(
                result.is_error,
                "filter {filter} must be an error, got {}",
                text_of(&result)
            );
        }
        let result = tools.call(
            "query",
            json!({"filter": {"property": ["Pset_WallCommon", "IsExternal"]}}),
        );
        assert!(
            result.is_error,
            "a property filter array must be an error, got {}",
            text_of(&result)
        );
        let result = tools.call("clash", json!({"a": [["IfcWall"]], "b": [["IfcWall"]]}));
        assert!(
            result.is_error,
            "clash sets given as arrays must be an error, got {}",
            text_of(&result)
        );
        let result = tools.call(
            "edit",
            json!({"ops": [["set_name", 2, "array"]], "preview": false}),
        );
        assert!(
            result.is_error,
            "an op given as an array must be an error, got {}",
            text_of(&result)
        );
        assert_eq!(
            name_of_wall(&mut tools),
            json!("W1"),
            "the name is unchanged"
        );
        assert_eq!(depths(&mut tools), (0, 0), "no transaction was recorded");
    }

    #[test]
    fn query_still_takes_its_own_keys() {
        let mut tools = tools();
        assert_eq!(
            json_of(&tools.call("query", json!({})))["entities"],
            json!(2)
        );
        assert_eq!(
            json_of(&tools.call("query", json!({"element": null})))["entities"],
            json!(2)
        );
        let page = json_of(&tools.call(
            "query",
            json!({"filter": {"types": ["IfcWall"], "limit": 5}, "properties": true}),
        ));
        assert_eq!(page["count"], json!(1));
        assert!(page["elements"][0].get("property_sets").is_some(), "{page}");
    }

    #[test]
    fn clash_names_an_unknown_key() {
        let mut tools = tools();
        assert_names(
            &tools.call(
                "clash",
                json!({"a": {"types": ["IfcWall"]}, "bb": {"types": ["IfcWall"]}}),
            ),
            "bb",
        );
        assert_names(
            &tools.call("clash", json!({"a": {"type": ["IfcWall"]}})),
            "type",
        );
        assert_names(
            &tools.call("clash", json!({"a": {}, "b": {"typez": []}})),
            "typez",
        );
        assert_names(
            &tools.call("clash", json!({"a": {}, "tolerence": 0.01})),
            "tolerence",
        );
        assert!(!tools.call("clash", json!({"a": {"types": ["IfcWall"]}, "b": {}, "tolerance": 0.0, "clearance": 0.1, "limit": 3})).is_error);
    }

    #[test]
    fn render_names_an_unknown_key() {
        let mut tools = tools();
        assert_names(
            &tools.call("render", json!({"widht": 10, "height": 10})),
            "widht",
        );
        assert_names(
            &tools.call("render", json!({"view": "top", "zoom": 2})),
            "zoom",
        );
        let ok = tools.call("render", json!({"view": "top", "width": 8, "height": 6, "highlight": [], "focus": [], "dim_others": false}));
        assert!(!ok.is_error, "{}", text_of(&ok.clone()));
    }

    #[test]
    fn edit_names_an_unknown_key_and_does_nothing() {
        let mut tools = tools();
        let edit = tools.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": 2, "value": "W2"}], "preview": false}),
        );
        assert_eq!(json_of(&edit)["undo_depth"], json!(1));
        assert_names(
            &tools.call("edit", json!({"undo": true, "previw": false})),
            "previw",
        );
        assert_eq!(depths(&mut tools), (1, 0), "nothing was undone");
        assert_eq!(name_of_wall(&mut tools), json!("W2"));
        assert_eq!(
            json_of(&tools.call("edit", json!({"undo": true, "preview": false})))["redo_depth"],
            json!(1)
        );
        assert_names(
            &tools.call("edit", json!({"redo": true, "xyzzy": 1})),
            "xyzzy",
        );
        assert_eq!(depths(&mut tools), (0, 1), "nothing was redone");
        let target = scratch("edit_names_an_unknown_key").join("out.ifc");
        assert_names(
            &tools.call(
                "edit",
                json!({"save": target.to_str().unwrap(), "bogus": 1}),
            ),
            "bogus",
        );
        assert!(
            !target.exists(),
            "nothing is saved when the arguments are invalid"
        );
    }

    #[test]
    fn an_op_with_an_unknown_key_or_no_value_changes_nothing() {
        let mut tools = tools();
        assert_names(
            &tools.call(
                "edit",
                json!({"ops": [{"op": "set_name", "id": 2, "valeu": "typo"}], "preview": false}),
            ),
            "valeu",
        );
        assert_names(
            &tools.call(
                "edit",
                json!({"ops": [{"op": "set_name", "id": 2}], "preview": false}),
            ),
            "value",
        );
        assert_names(
            &tools.call("edit", json!({"ops": [{"op": "set_name", "id": 2, "value": "ok"}, {"op": "move", "id": 2, "delta": [1.0, 0.0, 0.0], "junk": 1}], "preview": false})),
            "junk",
        );
        assert_eq!(
            name_of_wall(&mut tools),
            json!("W1"),
            "the name is unchanged"
        );
        assert_eq!(depths(&mut tools), (0, 0), "no transaction was recorded");
        let cleared = tools.call(
            "edit",
            json!({"ops": [{"op": "set_name", "id": 2, "value": null}], "preview": false}),
        );
        assert_eq!(json_of(&cleared)["undo_depth"], json!(1));
        assert_eq!(
            name_of_wall(&mut tools),
            Value::Null,
            "an explicit null still clears the name"
        );
    }

    #[test]
    fn clash_and_render_specs_reject_unknown_keys() {
        for json in ["[]", r#"[{"types":["IfcWall"]}]"#] {
            assert!(
                serde_json::from_str::<ClashSpec>(json).is_err(),
                "{json} is not a ClashSpec"
            );
        }
        for json in ["[]", r#"["top",10,10]"#] {
            assert!(
                serde_json::from_str::<RenderSpec>(json).is_err(),
                "{json} is not a RenderSpec"
            );
        }
        for (json, key) in [
            (r#"{"bb":{}}"#, "bb"),
            (r#"{"a":{"typez":[]}}"#, "typez"),
            (r#"{"limits":1}"#, "limits"),
        ] {
            let e = serde_json::from_str::<ClashSpec>(json)
                .expect_err(json)
                .to_string();
            assert!(e.contains(key), "{json}: {e}");
        }
        for (json, key) in [(r#"{"widht":1}"#, "widht"), (r#"{"dim":true}"#, "dim")] {
            let e = serde_json::from_str::<RenderSpec>(json)
                .expect_err(json)
                .to_string();
            assert!(e.contains(key), "{json}: {e}");
        }
        serde_json::from_str::<ClashSpec>(
            r#"{"a":{"types":["IfcWall"]},"b":null,"tolerance":0.0,"clearance":null,"limit":2}"#,
        )
        .expect("every ClashSpec key");
        serde_json::from_str::<RenderSpec>(r##"{"view":"iso","width":4,"height":3,"highlight":["#2"],"focus":[],"dim_others":null}"##)
            .expect("every RenderSpec key");
    }
}

#[cfg(unix)]
mod fifo_save {
    use super::HAND_IFC;
    use plumb_core::{EditOp, PlumbTools, Session};
    use plumb_mcp::ToolHandler;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn fifo(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("spec_v043-fifo-{test}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create the scratch directory");
        let path = dir.join("pipe.ifc");
        let status = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(status.success(), "mkfifo {}", path.display());
        path
    }

    /// Runs `f` on its own thread and returns its value, failing the test if it takes over 10 s.
    fn within_10s<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("{what} did not return within 10 s"))
    }

    fn is_fifo(path: &Path) -> bool {
        use std::os::unix::fs::FileTypeExt;
        std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_fifo())
            .unwrap_or(false)
    }

    fn session(edited: bool) -> Session {
        let mut session =
            Session::from_bytes(HAND_IFC.as_bytes()).expect("the hand-written model parses");
        if edited {
            session
                .apply(&[EditOp::SetName {
                    id: 2,
                    value: Some("W2".to_string()),
                }])
                .expect("the edit applies");
        }
        session
    }

    #[test]
    fn a_fifo_with_no_reader_is_an_error_not_a_wait() {
        for edited in [false, true] {
            let path = fifo(if edited {
                "no_reader_edited"
            } else {
                "no_reader_unedited"
            });
            let target = path.clone();
            let result = within_10s("save to a FIFO with no reader", move || {
                session(edited).save(&target).map_err(|e| e.to_string())
            });
            assert!(
                result.is_err(),
                "edited {edited}: saving to a FIFO nobody reads must fail, got {result:?}"
            );
            assert!(is_fifo(&path), "the FIFO is left in place");
        }
    }

    #[test]
    fn a_fifo_with_a_reader_gets_every_byte() {
        for edited in [false, true] {
            let path = fifo(if edited {
                "reader_edited"
            } else {
                "reader_unedited"
            });
            let reading = path.clone();
            let reader = std::thread::spawn(move || {
                std::fs::read(&reading).expect("the reader reads the FIFO")
            });
            let session = session(edited);
            let start = Instant::now();
            // The reader thread opens the FIFO first; retry until it has.
            let written = loop {
                match session.save(&path) {
                    Ok(count) => break count,
                    Err(e) if start.elapsed() < Duration::from_secs(10) => {
                        let _ = e;
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => panic!("edited {edited}: save to a FIFO with a reader failed: {e}"),
                }
            };
            let read = reader.join().expect("the reader thread");
            assert_eq!(
                read.len() as u64,
                written,
                "edited {edited}: every byte reached the reader"
            );
            assert!(String::from_utf8_lossy(&read).contains(if edited { "'W2'" } else { "'W1'" }));
        }
    }

    #[test]
    fn mcp_save_to_a_fifo_with_no_reader_is_an_error_result() {
        let path = fifo("mcp");
        let target = path.to_str().unwrap().to_string();
        let (error, still_serving) =
            within_10s("the MCP save to a FIFO with no reader", move || {
                let mut tools = PlumbTools::new(session(false));
                let saved = tools.call("edit", json!({"save": target}));
                let summary = tools.call("query", json!({}));
                (saved.is_error, !summary.is_error)
            });
        assert!(error, "the save reply is an error result");
        assert!(still_serving, "the tools keep working afterwards");
        assert!(is_fifo(&path));
    }
}
