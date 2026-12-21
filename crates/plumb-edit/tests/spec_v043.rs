//! Contract v0.4.3 acceptance tests for plumb-edit: the JSON form of `EditOp` is strict. A key
//! that is not a field of the op is an error that names it, and the `value` of the four set_*
//! text ops is required: `null` clears the attribute, a missing `value` is an error.

use plumb_edit::{EditOp, PropertyValue};

fn op_error(json: &str) -> String {
    match serde_json::from_str::<EditOp>(json) {
        Ok(op) => panic!("{json} parsed as {op:?}; it must be an error"),
        Err(e) => e.to_string(),
    }
}

fn text_op(op: &str, id: u64, value: Option<&str>) -> EditOp {
    let value = value.map(str::to_string);
    match op {
        "set_name" => EditOp::SetName { id, value },
        "set_description" => EditOp::SetDescription { id, value },
        "set_object_type" => EditOp::SetObjectType { id, value },
        "set_tag" => EditOp::SetTag { id, value },
        other => panic!("not a text op: {other}"),
    }
}

const TEXT_OPS: [&str; 4] = ["set_name", "set_description", "set_object_type", "set_tag"];

#[test]
fn a_json_array_is_not_an_op() {
    for json in [
        r#"["move",1,[1.0,0.0,0.0]]"#,
        r#"["set_name",1,null]"#,
        r#"["set_name",1,"x"]"#,
        r#"["delete",1]"#,
        r#"["set_property",1,"P","N","V"]"#,
    ] {
        op_error(json);
    }
}

#[test]
fn a_text_op_without_value_is_an_error() {
    for op in TEXT_OPS {
        let json = format!(r#"{{"op":"{op}","id":7}}"#);
        let message = op_error(&json);
        assert!(
            message.contains("value"),
            "{json}: the message {message:?} does not name value"
        );
    }
}

#[test]
fn a_text_op_with_null_clears_and_with_text_sets() {
    for op in TEXT_OPS {
        let null = format!(r#"{{"op":"{op}","id":7,"value":null}}"#);
        assert_eq!(
            serde_json::from_str::<EditOp>(&null).expect(&null),
            text_op(op, 7, None)
        );
        let text = format!(r#"{{"op":"{op}","id":7,"value":"T-1"}}"#);
        assert_eq!(
            serde_json::from_str::<EditOp>(&text).expect(&text),
            text_op(op, 7, Some("T-1"))
        );
    }
}

#[test]
fn a_misspelled_value_key_is_an_error_that_names_it() {
    let message = op_error(r#"{"op":"set_name","id":609,"valeu":"typo"}"#);
    assert!(message.contains("valeu"), "{message}");
}

#[test]
fn an_unknown_key_on_any_op_is_an_error_that_names_it() {
    for (json, key) in [
        (
            r#"{"op":"move","id":1,"delta":[1.0,0.0,0.0],"junk":1}"#,
            "junk",
        ),
        (r#"{"op":"delete","id":1,"force":true}"#, "force"),
        (
            r#"{"op":"set_property","id":1,"pset":"P","name":"N","value":"V","unit":"mm"}"#,
            "unit",
        ),
        (
            r#"{"op":"remove_property","id":1,"pset":"P","name":"N","value":"V"}"#,
            "value",
        ),
        (r#"{"op":"set_tag","id":1,"value":"T","Id":2}"#, "Id"),
        (
            r#"{"op":"set_name","id":1,"value":"x","preview":false}"#,
            "preview",
        ),
    ] {
        let message = op_error(json);
        assert!(
            message.contains(key),
            "{json}: the message {message:?} does not name {key}"
        );
    }
}

#[test]
fn the_json_form_of_every_op_round_trips() {
    let ops = vec![
        EditOp::SetName { id: 1, value: None },
        EditOp::SetDescription {
            id: 2,
            value: Some("d".to_string()),
        },
        EditOp::SetObjectType { id: 3, value: None },
        EditOp::SetTag {
            id: 4,
            value: Some("T".to_string()),
        },
        EditOp::Move {
            id: 5,
            delta: [1.5, -2.0, 0.25],
        },
        EditOp::SetProperty {
            id: 6,
            pset: "Pset_WallCommon".to_string(),
            name: "FireRating".to_string(),
            value: PropertyValue::Text("90".to_string()),
        },
        EditOp::RemoveProperty {
            id: 7,
            pset: "Pset_WallCommon".to_string(),
            name: "FireRating".to_string(),
        },
        EditOp::Delete { id: 8 },
    ];
    let text = serde_json::to_string(&ops).expect("serialize");
    assert!(
        text.contains(r#""value":null"#),
        "a cleared value is written as null: {text}"
    );
    let back: Vec<EditOp> = serde_json::from_str(&text).expect("what serialize writes parses");
    assert_eq!(back, ops);
}

#[test]
fn an_unknown_op_and_a_missing_field_are_still_errors() {
    op_error(r#"{"op":"explode","id":1}"#);
    op_error(r#"{"op":"move","id":1}"#);
    op_error(r#"{"op":"set_property","id":1,"pset":"P","name":"N"}"#);
    op_error(r#"{"id":1,"value":"x"}"#);
}
