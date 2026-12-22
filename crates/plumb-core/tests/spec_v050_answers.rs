//! Acceptance tests for answers that used to mislead (v0.5.0, docs/ARCHITECTURE.md, plumb-core
//! "Hints" and "Session semantics"): levels without storeys, types that plumb does not list,
//! rooms in a clash set, references of the wrong kind, and elements drawn by their parts.

use plumb_core::{ClashSpec, PlumbTools, Query, RenderSpec, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::json;

const HEAD: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
    #1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);\n";

fn open(data: &str) -> Session {
    let text = format!("{HEAD}{data}ENDSEC;\nEND-ISO-10303-21;\n");
    Session::from_bytes(text.as_bytes()).expect("the model opens")
}

/// A placement and a box `size` wide whose lowest corner is at `x` on the x axis (y and z: 0 to
/// `size`), as the entities `id + 1` to `id + 9`; the last is the IfcProductDefinitionShape and
/// `id + 3` the placement.
fn shape(id: u32, x: f64, size: f64) -> String {
    let c = x + size / 2.0;
    let half = size / 2.0;
    format!(
        "#{a}=IFCCARTESIANPOINT(({c:?},{half:?},0.));\n#{b}=IFCAXIS2PLACEMENT3D(#{a},$,$);\n\
         #{d}=IFCLOCALPLACEMENT($,#{b});\n#{e}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{size:?},{size:?});\n\
         #{f}=IFCDIRECTION((0.,0.,1.));\n#{g}=IFCEXTRUDEDAREASOLID(#{e},$,#{f},{size:?});\n\
         #{h}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{g}));\n\
         #{i}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{h}));\n",
        a = id + 1,
        b = id + 2,
        d = id + 3,
        e = id + 4,
        f = id + 5,
        g = id + 6,
        h = id + 7,
        i = id + 9,
    )
}

/// An element of type `ty` with id `id`, with the box of `shape`, or without a shape for `None`.
fn element(id: u32, ty: &str, at: Option<(f64, f64)>) -> String {
    match at {
        Some((x, size)) => format!(
            "{}#{id}={ty}('00000000000000000{id:05}',$,'E{id}',$,$,#{},#{},'{id}',$);\n",
            shape(id, x, size),
            id + 3,
            id + 9
        ),
        None => {
            format!("#{id}={ty}('00000000000000000{id:05}',$,'E{id}',$,$,$,$,'{id}',$);\n")
        }
    }
}

fn aggregates(id: u32, whole: u32, parts: &[u32]) -> String {
    let parts: Vec<String> = parts.iter().map(|p| format!("#{p}")).collect();
    format!(
        "#{id}=IFCRELAGGREGATES('00000000000000000{id:05}',$,$,$,#{whole},({}));\n",
        parts.join(",")
    )
}

fn property(id: u32, set: &str, name: &str, value: &str, elements: &str) -> String {
    format!(
        "#{id}=IFCPROPERTYSINGLEVALUE('{name}',$,{value},$);\n\
         #{b}=IFCPROPERTYSET('00000000000000000{b:05}',$,'{set}',$,(#{id}));\n\
         #{c}=IFCRELDEFINESBYPROPERTIES('00000000000000000{c:05}',$,$,$,({elements}),#{b});\n",
        b = id + 1,
        c = id + 2,
    )
}

fn types(names: &[&str]) -> Query {
    Query {
        types: names.iter().map(|n| (*n).to_string()).collect(),
        ..Query::default()
    }
}

fn storey(name: &str) -> Query {
    Query {
        storey: Some(name.into()),
        ..Query::default()
    }
}

const NO_STOREYS: &str = "This model has no storeys, so a storey filter matches nothing.";

#[test]
fn without_storeys_the_levels_that_elements_name_stand_for_them() {
    let three = [
        element(100, "IFCWALL", None),
        element(200, "IFCBEAM", None),
        element(300, "IFCSLAB", None),
        property(
            400,
            "Constraints",
            "Base Constraint",
            "IFCLABEL('Level 2')",
            "#100",
        ),
        property(
            410,
            "Constraints",
            "Reference Level",
            "IFCLABEL('Roof')",
            "#200",
        ),
        property(420, "Constraints", "Level", "IFCLABEL('Level 10')", "#300"),
        // None of these counts: another set, another name, not text, empty.
        property(430, "Other", "Level", "IFCLABEL('Nowhere')", "#100"),
        property(440, "Constraints", "level", "IFCLABEL('Nowhere')", "#100"),
        property(450, "Constraints", "Base Level", "IFCINTEGER(3)", "#100"),
        property(460, "Constraints", "Base Level", "IFCLABEL('')", "#200"),
    ]
    .concat();
    let by_level = |levels: &str| {
        format!(
            "This model has no storeys; the level that an element names stands for its storey. Levels: {levels}."
        )
    };
    let mut session = open(&three);
    assert_eq!(
        session.summary().hints,
        [by_level("'Level 10', 'Level 2', 'Roof'")]
    );
    let page = session.search_page(&storey("level 2"));
    assert_eq!((page.count, page.hints), (1, vec![]));
    assert_eq!(page.elements[0].id, 100);
    assert_eq!(page.elements[0].storey.as_deref(), Some("Level 2"));
    assert_eq!(session.search_page(&storey("level")).count, 2);
    assert_eq!(
        session.search_page(&storey("Cellar")).hints,
        ["No level is called 'Cellar'. Levels in this model: 'Level 10', 'Level 2', 'Roof'."]
    );

    let two = [
        element(100, "IFCWALL", None),
        element(200, "IFCCOLUMN", None),
        property(
            400,
            "Constraints",
            "Base Constraint",
            "IFCLABEL('L1')",
            "#100",
        ),
        property(410, "Constraints", "Base Level", "IFCLABEL('L1')", "#200"),
    ]
    .concat();
    assert_eq!(open(&two).summary().hints, [by_level("'L1'")]);
    let one = [
        element(100, "IFCWALL", None),
        property(400, "Constraints", "Level", "IFCTEXT('L1')", "#100"),
    ]
    .concat();
    assert_eq!(open(&one).summary().hints, [by_level("'L1'")]);
    assert_eq!(
        open(&element(100, "IFCWALL", None)).summary().hints,
        [NO_STOREYS]
    );
    // With storeys there is nothing to say.
    let storey_line =
        "#50=IFCBUILDINGSTOREY('0000000000000000000050',$,'L1',$,$,$,$,$,.ELEMENT.,0.);\n";
    assert!(open(&format!("{one}{storey_line}"))
        .summary()
        .hints
        .is_empty());
}

#[test]
fn many_levels_are_cut_at_20_names() {
    let mut data = String::new();
    for i in 0..25u32 {
        let id = 100 + i * 10;
        data += &element(id, "IFCWALL", None);
        data += &property(
            1000 + i * 10,
            "Constraints",
            "Level",
            &format!("IFCLABEL('L{i:02}')"),
            &format!("#{id}"),
        );
    }
    let hint = &open(&data).summary().hints[0];
    assert!(hint.ends_with("'L18', 'L19' and 5 more."), "{hint}");
}

#[test]
fn a_type_that_plumb_does_not_list_is_not_called_missing() {
    let data = [
        element(100, "IFCWALL", None),
        "#200=IFCOPENINGELEMENT('0000000000000000000200',$,'O',$,$,$,$,$,$);\n".into(),
        "#201=IFCOPENINGELEMENT('0000000000000000000201',$,'O',$,$,$,$,$,$);\n".into(),
        "#50=IFCBUILDINGSTOREY('0000000000000000000050',$,'L1',$,$,$,$,$,.ELEMENT.,0.);\n".into(),
    ]
    .concat();
    let session = open(&data);
    assert_eq!(
        session.search_page(&types(&["ifcopeningelement"])).hints,
        ["The file has 2 'IfcOpeningElement', which plumb does not list as elements."]
    );
    assert_eq!(
        session
            .search_page(&types(&["IfcOpeningElement", "IfcDoor", "IfcProject"]))
            .hints,
        [
            "The file has 2 'IfcOpeningElement', which plumb does not list as elements.",
            "The file has 1 'IfcProject', which plumb does not list as elements.",
            "No element is of type 'IfcDoor'. Types in this model: 'IfcWall', 'IfcBuildingStorey'.",
        ]
    );
}

#[test]
fn an_empty_clash_set_says_why() {
    let data = [
        element(100, "IFCWALL", Some((0.0, 1.0))),
        element(200, "IFCBEAM", None),
        "#50=IFCBUILDINGSTOREY('0000000000000000000050',$,'L1',$,$,$,$,$,.ELEMENT.,0.);\n".into(),
        "#51=IFCSPACE('0000000000000000000051',$,'101',$,$,$,$,'Kitchen',.ELEMENT.,.INTERNAL.,$);\n"
            .into(),
    ]
    .concat();
    let mut session = open(&data);
    let mut hints = |a: Query, b: Option<Query>| {
        let report = session.clash(&ClashSpec {
            a,
            b,
            ..ClashSpec::default()
        });
        assert_eq!(report.total, 0);
        report.hints
    };
    let spatial = |set: &str| {
        format!("Set {set} has only spaces, storeys, buildings or sites, which are not checked for clashes.")
    };
    assert_eq!(
        hints(types(&["IfcSpace"]), Some(types(&["IfcBuildingStorey"]))),
        [spatial("A"), spatial("B")]
    );
    assert_eq!(
        hints(types(&["IfcWall"]), Some(types(&["IfcSpace"]))),
        [spatial("B")]
    );
    assert_eq!(
        hints(types(&["IfcBeam"]), None),
        ["No element of set A has geometry."]
    );
    let none = |ty: &str| Query {
        limit: Some(0),
        ..types(&[ty])
    };
    assert_eq!(
        hints(none("IfcWall"), Some(none("IfcWall"))),
        [
            "Set A is empty because its limit is 0.",
            "Set B is empty because its limit is 0."
        ]
    );
    // The types of a clash set are element types only.
    assert_eq!(
        hints(types(&["IfcDuct"]), None),
        ["Set A: No element is of type 'IfcDuct'. Types in this model: 'IfcBeam', 'IfcWall'."]
    );
    // Nothing at all to check is not all clear.
    let report = open("").clash(&ClashSpec::default());
    assert_eq!(report.hints, ["This file has no building elements."]);
}

#[test]
fn a_reference_of_the_wrong_kind_gets_a_suggestion() {
    // Wall #100 has the tag 4711; no tag is 100, no entity is #4711.
    let data = element(100, "IFCWALL", Some((0.0, 1.0))).replace("'100',$);", "'4711',$);");
    let mut tools = PlumbTools::new(open(&data));
    let mut error = |tool: &str, arguments: serde_json::Value| {
        let reply = tools.call(tool, arguments);
        assert!(reply.is_error);
        match &reply.content[0] {
            Content::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    for (reference, end) in [
        ("4711", "; did you mean 'eid:4711'?"),
        ("#4711", "; did you mean 'eid:4711'?"),
        ("eid:100", "; did you mean '#100'?"),
        ("EID:100", "; did you mean '#100'?"),
        ("eid:5", ""),
        ("5", ""),
        ("Wall", ""),
    ] {
        let expected = format!("element reference '{reference}' does not resolve{end}");
        assert_eq!(error("query", json!({"element": reference})), expected);
        assert_eq!(error("render", json!({"focus": [reference]})), expected);
        assert_eq!(error("render", json!({"highlight": [reference]})), expected);
    }
}

#[test]
fn a_filter_key_beside_the_filter_is_explained() {
    let mut tools = PlumbTools::new(open(&element(100, "IFCWALL", None)));
    let mut error = |arguments: serde_json::Value| {
        let reply = tools.call("query", arguments);
        assert!(reply.is_error);
        match &reply.content[0] {
            Content::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    for key in ["types", "name", "global_ids", "storey", "property", "limit"] {
        assert_eq!(
            error(json!({"filter": {}, key: 1})),
            format!("unknown argument '{key}' for query; it belongs inside filter.")
        );
    }
    assert_eq!(
        error(json!({"limits": 1})),
        "unknown argument 'limits' for query; it takes element, filter, properties and bounds."
    );
}

/// A curtain wall (#100) without a shape, made of a plate (#200, x from 0 to 1), and an assembly
/// (#300) without a shape, made of a member (#400, x from 5 to 6); a beam (#500, x from 0.5 to
/// 1.5), a stair (#600) that is made of itself, and a wall (#700, x from 20 to 21) with a part
/// (#800, x from 0.5 to 1.5).
fn assembled() -> Session {
    open(
        &[
            element(100, "IFCCURTAINWALL", None),
            element(200, "IFCPLATE", Some((0.0, 1.0))),
            element(300, "IFCELEMENTASSEMBLY", None),
            element(400, "IFCMEMBER", Some((5.0, 1.0))),
            element(500, "IFCBEAM", Some((0.5, 1.0))),
            element(600, "IFCSTAIR", None),
            element(700, "IFCWALL", Some((20.0, 1.0))),
            element(800, "IFCCOVERING", Some((0.5, 1.0))),
            aggregates(900, 100, &[200, 300]),
            aggregates(901, 300, &[400]),
            aggregates(902, 600, &[600]),
            aggregates(903, 700, &[800]),
        ]
        .concat(),
    )
}

#[test]
fn an_element_without_a_shape_stands_for_its_parts_in_a_clash() {
    let mut session = assembled();
    let mut clash = |a: &str, b: &str| {
        let report = session.clash(&ClashSpec {
            a: types(&[a]),
            b: Some(types(&[b])),
            ..ClashSpec::default()
        });
        let pairs: Vec<(u64, u64)> = report.clashes.iter().map(|c| (c.a.id, c.b.id)).collect();
        (report.set_a, report.set_b, pairs, report.hints)
    };
    // The plate and, two levels down, the member; the beam hits the plate. The report says that
    // parts are checked.
    let by_parts = |set: &str| {
        vec![format!(
            "1 element of set {set} has no shape of its own, so its 2 parts are checked."
        )]
    };
    assert_eq!(
        clash("IfcCurtainWall", "IfcBeam"),
        (2, 1, vec![(200, 500)], by_parts("A"))
    );
    assert_eq!(
        clash("IfcBeam", "IfcCurtainWall"),
        (1, 2, vec![(500, 200)], by_parts("B"))
    );
    // A wall with a shape of its own does not stand for its part.
    assert_eq!(clash("IfcWall", "IfcBeam"), (1, 1, vec![], vec![]));
    // A loop ends, and an element without shaped parts counts for nothing.
    assert_eq!(
        clash("IfcStair", "IfcBeam"),
        (
            0,
            1,
            vec![],
            vec!["No element of set A has geometry.".to_string()]
        )
    );
    // A part that is matched as well counts once.
    let report = session.clash(&ClashSpec {
        a: types(&["IfcCurtainWall", "IfcPlate"]),
        b: Some(types(&["IfcBeam"])),
        ..ClashSpec::default()
    });
    assert_eq!((report.set_a, report.total), (2, 1));
}

#[test]
fn an_element_without_a_shape_stands_for_its_parts_in_a_picture() {
    let mut session = assembled();
    let spec = |references: &[&str]| RenderSpec {
        view: Some("front".into()),
        width: Some(120),
        height: Some(90),
        highlight: references.iter().map(|r| (*r).to_string()).collect(),
        focus: references.iter().map(|r| (*r).to_string()).collect(),
        ..RenderSpec::default()
    };
    let whole = session
        .render(&spec(&["#100"]))
        .expect("the parts are shown");
    let parts = session.render(&spec(&["#200", "#400"])).expect("render");
    assert!(whole == parts, "the same picture");
    assert!(
        session.render(&spec(&["#600"])).is_err(),
        "nothing to frame"
    );
    // The count in the reply is of the elements drawn highlighted.
    let mut tools = PlumbTools::new(assembled());
    let reply = tools.call("render", json!({"highlight": ["#100"]}));
    match &reply.content[1] {
        Content::Text(text) => assert_eq!(text, "iso 800x600, 5 elements, 2 highlighted"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_storey_with_an_empty_name_is_not_listed() {
    let storey_line = |id: u32, name: &str| {
        format!("#{id}=IFCBUILDINGSTOREY('00000000000000000{id:05}',$,{name},$,$,$,$,$,.ELEMENT.,0.);\n")
    };
    let data = [
        element(100, "IFCWALL", None),
        storey_line(50, "'L1'"),
        storey_line(51, "''"),
        storey_line(52, "$"),
    ]
    .concat();
    assert_eq!(
        open(&data).search_page(&storey("nowhere")).hints,
        ["No storey is called 'nowhere'. Storeys in this model: 'L1'."]
    );
}

#[test]
fn a_spatial_type_in_a_clash_set_is_not_blamed_when_another_filter_excludes_it() {
    let data = [
        element(100, "IFCWALL", Some((0.0, 1.0))),
        "#51=IFCSPACE('0000000000000000000051',$,'101',$,$,$,$,'Kitchen',.ELEMENT.,.INTERNAL.,$);\n"
            .into(),
    ]
    .concat();
    let report = open(&data).clash(&ClashSpec {
        a: Query {
            name: Some("zzz".into()),
            ..types(&["IfcSpace"])
        },
        ..ClashSpec::default()
    });
    assert_eq!(report.set_a, 0);
    // The spatial type is not blamed; the name is (v0.5.0: name hints for a clash set).
    assert_eq!(
        report.hints,
        ["Set A: No element has a name that contains 'zzz'."]
    );
}

#[test]
fn a_filter_can_ask_for_the_bounds_of_every_match() {
    let data = [
        element(100, "IFCWALL", Some((0.0, 1.0))),
        element(200, "IFCWALL", Some((5.0, 2.0))),
        element(300, "IFCWALL", None),
    ]
    .concat();
    let mut tools = PlumbTools::new(open(&data));
    let mut ask = |arguments: serde_json::Value| {
        let reply = tools.call("query", arguments);
        match &reply.content[0] {
            Content::Text(text) => (reply.is_error, text.clone()),
            other => panic!("{other:?}"),
        }
    };
    let (is_error, text) = ask(json!({"filter": {"types": ["IfcWall"]}, "bounds": true}));
    assert!(!is_error, "{text}");
    let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
    let rows = reply["elements"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1]["bounds"]["min"], json!([5.0, 0.0, 0.0]));
    assert_eq!(rows[1]["bounds"]["max"], json!([7.0, 2.0, 2.0]));
    assert!(rows[2]["bounds"].is_null() && rows[2].get("bounds").is_some());
    assert!(rows[0].get("property_sets").is_none());
    // The same as the details of the element.
    let (_, one) = ask(json!({"element": "#200"}));
    let one: serde_json::Value = serde_json::from_str(&one).unwrap();
    assert_eq!(one["bounds"], rows[1]["bounds"]);
    // Only when asked for, and only true or false.
    let (_, text) = ask(json!({"filter": {"types": ["IfcWall"]}, "bounds": false}));
    assert!(!text.contains("bounds"));
    let (is_error, text) = ask(json!({"filter": {}, "bounds": "yes"}));
    assert!(is_error);
    assert_eq!(text, "bounds must be a boolean");
}
