//! Contract v0.4.3 acceptance tests for plumb-ifc: strict keys in the JSON form of `Query` and
//! `PropertyFilter`. A key that is not a field is an error that names it, so a misspelled key
//! cannot widen a search to every element.

use plumb_ifc::{PropertyFilter, Query};

#[test]
fn a_json_array_is_not_a_query_or_a_property_filter() {
    for json in [
        "[]",
        r#"[["IfcWall"]]"#,
        r#"[["IfcWall"],"W1"]"#,
        r#"[[],null,[],null,null,5]"#,
    ] {
        query_error(json);
    }
    query_error(r#"{"property":["Pset_WallCommon","IsExternal"]}"#);
    assert!(serde_json::from_str::<PropertyFilter>(r#"[null,"IsExternal",null]"#).is_err());
    assert!(serde_json::from_str::<PropertyFilter>(r#"["IsExternal"]"#).is_err());
}

fn query_error(json: &str) -> String {
    match serde_json::from_str::<Query>(json) {
        Ok(query) => panic!("{json} parsed as {query:?}; an unknown key must be an error"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_misspelled_query_key_is_an_error_that_names_it() {
    for (json, key) in [
        (r#"{"typez":["IfcWall"]}"#, "typez"),
        (r#"{"type":["IfcWall"]}"#, "type"),
        (r#"{"types":["IfcWall"],"limt":1}"#, "limt"),
        (r#"{"globalIds":["0YvctVUKr0kugbFTf53O9M"]}"#, "globalIds"),
        (r#"{"Storey":"Level 1"}"#, "Storey"),
    ] {
        let message = query_error(json);
        assert!(
            message.contains(key),
            "{json}: the message {message:?} does not name {key}"
        );
    }
}

#[test]
fn a_misspelled_property_filter_key_is_an_error_that_names_it() {
    let message = query_error(r#"{"property":{"name":"FireRating","psett":"Pset_WallCommon"}}"#);
    assert!(message.contains("psett"), "{message}");
    match serde_json::from_str::<PropertyFilter>(r#"{"name":"FireRating","valeu":"90"}"#) {
        Ok(filter) => panic!("parsed as {filter:?}; an unknown key must be an error"),
        Err(e) => assert!(e.to_string().contains("valeu"), "{e}"),
    }
}

#[test]
fn every_query_field_still_parses() {
    let query: Query = serde_json::from_str(
        r#"{"types":["IfcWall"],"name":"W1","global_ids":["0YvctVUKr0kugbFTf53O9M"],
            "storey":"Level 1","property":{"pset":"Pset_WallCommon","name":"FireRating","value":"90"},
            "limit":3}"#,
    )
    .expect("every field of Query is a known key");
    assert_eq!(query.types, vec!["IfcWall".to_string()]);
    assert_eq!(query.name.as_deref(), Some("W1"));
    assert_eq!(query.global_ids, vec!["0YvctVUKr0kugbFTf53O9M".to_string()]);
    assert_eq!(query.storey.as_deref(), Some("Level 1"));
    assert_eq!(
        query.property,
        Some(PropertyFilter {
            pset: Some("Pset_WallCommon".to_string()),
            name: "FireRating".to_string(),
            value: Some("90".to_string()),
        })
    );
    assert_eq!(query.limit, Some(3));
    assert_eq!(
        serde_json::from_str::<Query>("{}").expect("an empty filter"),
        Query::default()
    );
    let nulls: Query =
        serde_json::from_str(r#"{"name":null,"storey":null,"property":null,"limit":null}"#)
            .expect("null is still accepted for the optional fields");
    assert_eq!(nulls, Query::default());
}

#[test]
fn the_json_form_round_trips() {
    let query = Query {
        types: vec!["IfcDuctSegment".to_string()],
        name: None,
        global_ids: Vec::new(),
        storey: Some("Level 2".to_string()),
        description: Some("check".to_string()),
        property: Some(PropertyFilter {
            pset: None,
            name: "IsExternal".to_string(),
            value: None,
        }),
        limit: Some(0),
    };
    let text = serde_json::to_string(&query).expect("serialize");
    assert_eq!(
        serde_json::from_str::<Query>(&text).expect("what serialize writes parses"),
        query
    );
}
