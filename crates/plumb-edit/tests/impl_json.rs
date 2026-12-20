//! JSON forms of EditOp and PropertyValue, and of the changeset.

use plumb_edit::{Changeset, EditOp, PropertyValue};

fn round_trip(op: &EditOp) {
    let json = serde_json::to_string(op).unwrap();
    let back: EditOp = serde_json::from_str(&json).unwrap();
    assert_eq!(&back, op, "round trip of {json}");
}

#[test]
fn every_edit_op_variant_round_trips() {
    let ops = vec![
        EditOp::SetName {
            id: 12,
            value: Some("Door \"A\"".into()),
        },
        EditOp::SetName {
            id: 12,
            value: None,
        },
        EditOp::SetDescription {
            id: 1,
            value: Some("d".into()),
        },
        EditOp::SetObjectType {
            id: u64::MAX,
            value: None,
        },
        EditOp::SetTag {
            id: 7,
            value: Some(String::new()),
        },
        EditOp::Move {
            id: 12,
            delta: [1.0, -0.5, 1e-9],
        },
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_WallCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("90".into()),
        },
        EditOp::SetProperty {
            id: 12,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Bool(false),
        },
        EditOp::SetProperty {
            id: 12,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Int(-3),
        },
        EditOp::SetProperty {
            id: 12,
            pset: "P".into(),
            name: "N".into(),
            value: PropertyValue::Real(3.5),
        },
        EditOp::RemoveProperty {
            id: 12,
            pset: "P".into(),
            name: "N".into(),
        },
        EditOp::Delete { id: 12 },
    ];
    for op in &ops {
        round_trip(op);
    }
}

#[test]
fn every_property_value_variant_round_trips() {
    let values = vec![
        PropertyValue::Bool(true),
        PropertyValue::Bool(false),
        PropertyValue::Int(0),
        PropertyValue::Int(-42),
        PropertyValue::Real(3.5),
        PropertyValue::Real(2.0),
        PropertyValue::Real(-0.125),
        PropertyValue::Text("x".into()),
        PropertyValue::Text("true".into()),
        PropertyValue::Text(String::new()),
    ];
    for value in &values {
        let json = serde_json::to_string(value).unwrap();
        let back: PropertyValue = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, value, "round trip of {json}");
    }
}

#[test]
fn property_value_json_forms_map_to_variants() {
    assert_eq!(
        serde_json::from_str::<PropertyValue>("true").unwrap(),
        PropertyValue::Bool(true)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("3").unwrap(),
        PropertyValue::Int(3)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("3.5").unwrap(),
        PropertyValue::Real(3.5)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("3.0").unwrap(),
        PropertyValue::Real(3.0)
    );
    assert_eq!(
        serde_json::from_str::<PropertyValue>("\"x\"").unwrap(),
        PropertyValue::Text("x".into())
    );
}

#[test]
fn documented_json_forms_parse() {
    let move_op: EditOp =
        serde_json::from_str(r#"{"op":"move","id":12,"delta":[1.0,0.0,0.0]}"#).unwrap();
    assert_eq!(
        move_op,
        EditOp::Move {
            id: 12,
            delta: [1.0, 0.0, 0.0]
        }
    );
    let set_property: EditOp = serde_json::from_str(
        r#"{"op":"set_property","id":12,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}"#,
    )
    .unwrap();
    assert_eq!(
        set_property,
        EditOp::SetProperty {
            id: 12,
            pset: "Pset_WallCommon".into(),
            name: "FireRating".into(),
            value: PropertyValue::Text("90".into()),
        }
    );
    let set_name: EditOp =
        serde_json::from_str(r#"{"op":"set_name","id":12,"value":null}"#).unwrap();
    assert_eq!(
        set_name,
        EditOp::SetName {
            id: 12,
            value: None
        }
    );
    let delete: EditOp = serde_json::from_str(r#"{"op":"delete","id":3}"#).unwrap();
    assert_eq!(delete, EditOp::Delete { id: 3 });
    let remove: EditOp =
        serde_json::from_str(r#"{"op":"remove_property","id":3,"pset":"P","name":"N"}"#).unwrap();
    assert_eq!(
        remove,
        EditOp::RemoveProperty {
            id: 3,
            pset: "P".into(),
            name: "N".into()
        }
    );
}

#[test]
fn unknown_or_malformed_ops_are_rejected_not_panicking() {
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"explode","id":1}"#).is_err());
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"move","id":1}"#).is_err());
    assert!(serde_json::from_str::<EditOp>(r#"{"op":"move","id":1,"delta":[1.0]}"#).is_err());
    assert!(serde_json::from_str::<EditOp>(r#"{"id":1}"#).is_err());
}

#[test]
fn changeset_serializes_its_three_lists() {
    let cs = Changeset {
        added: vec![5, 6],
        modified: vec![2],
        removed: vec![1],
    };
    let json = serde_json::to_string(&cs).unwrap();
    assert_eq!(json, r#"{"added":[5,6],"modified":[2],"removed":[1]}"#);
}
