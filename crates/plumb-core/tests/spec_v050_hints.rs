//! Acceptance tests for hints, room ElementIds, descriptions and save errors (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-core "Hints", "Session semantics" and "MCP tools").

use plumb_core::{ClashSpec, EditOp, PlumbTools, PropertyFilter, Query, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::{json, Value as Json};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/rvt/synthetic-2024.rvt"
);

const NO_STOREYS: &str = "This model has no storeys, so a storey filter matches nothing.";

/// Walls and a slab without geometry, a room, and `storeys` storeys.
fn model(storeys: &[&str]) -> Session {
    let mut s = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);\n\
         #2=IFCBUILDING('0000000000000000000002',$,'B',$,$,$,$,$,.ELEMENT.,$,$,$);\n\
         #10=IFCWALL('0000000000000000000010',$,'Wall A','A wall',$,$,$,'700',$);\n\
         #11=IFCWALL('0000000000000000000011',$,'Wall B',$,$,$,$,$,$);\n\
         #12=IFCSLAB('0000000000000000000012',$,'Slab',$,$,$,$,'702',$);\n\
         #13=IFCSPACE('0000000000000000000013',$,'101',$,$,$,$,'Kitchen',.ELEMENT.,.INTERNAL.,$);\n\
         #20=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$);\n\
         #21=IFCPROPERTYSET('0000000000000000000021',$,'Pset_WallCommon',$,(#20));\n\
         #22=IFCRELDEFINESBYPROPERTIES('0000000000000000000022',$,$,$,(#10,#11),#21);\n\
         #30=IFCPROPERTYSINGLEVALUE('ElementId',$,IFCINTEGER(701),$);\n\
         #31=IFCPROPERTYSET('0000000000000000000031',$,'RvtElementRecordGeometry',$,(#30));\n\
         #32=IFCRELDEFINESBYPROPERTIES('0000000000000000000032',$,$,$,(#11),#31);\n\
         #33=IFCPROPERTYSINGLEVALUE('ElementId',$,IFCINTEGER(900),$);\n\
         #34=IFCPROPERTYSET('0000000000000000000034',$,'RvtElementRecordGeometry',$,(#33));\n\
         #35=IFCRELDEFINESBYPROPERTIES('0000000000000000000035',$,$,$,(#13),#34);\n\
         #36=IFCPROPERTYSINGLEVALUE('ElementId',$,IFCINTEGER(702),$);\n\
         #37=IFCPROPERTYSET('0000000000000000000037',$,'RvtElementRecordGeometry',$,(#36));\n\
         #38=IFCRELDEFINESBYPROPERTIES('0000000000000000000038',$,$,$,(#10),#37);\n",
    );
    for (i, name) in storeys.iter().enumerate() {
        let id = 1000 + i;
        let name = if name.is_empty() {
            "$".to_string()
        } else {
            format!("'{name}'")
        };
        s.push_str(&format!(
            "#{id}=IFCBUILDINGSTOREY('00000000000000000{id:05}',$,{name},$,$,$,$,$,.ELEMENT.,{i}.);\n"
        ));
    }
    s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Session::from_bytes(s.as_bytes()).expect("the model opens")
}

fn storey(name: &str) -> Query {
    Query {
        storey: Some(name.into()),
        ..Query::default()
    }
}

fn types(names: &[&str]) -> Query {
    Query {
        types: names.iter().map(|n| (*n).to_string()).collect(),
        ..Query::default()
    }
}

fn property(pset: Option<&str>, name: &str, value: Option<&str>) -> Query {
    Query {
        property: Some(PropertyFilter {
            pset: pset.map(str::to_string),
            name: name.into(),
            value: value.map(str::to_string),
        }),
        ..Query::default()
    }
}

#[test]
fn a_revit_file_without_elements_says_so() {
    let mut session = Session::open(FIXTURE).expect("the fixture opens");
    assert_eq!(
        session.summary().hints,
        ["No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty."]
    );
    // An empty IFC file is another matter.
    let text = "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);ENDSEC;END-ISO-10303-21;";
    let mut empty = Session::from_bytes(text.as_bytes()).unwrap();
    assert_eq!(
        empty.summary().hints,
        ["This file has no building elements."]
    );
    // Without a hint there is no member.
    let json = serde_json::to_value(model(&["L"]).summary()).unwrap();
    assert!(json.get("hints").is_none());
}

#[test]
fn a_model_without_storeys_says_so() {
    assert_eq!(model(&[]).summary().hints, [NO_STOREYS]);
    assert!(model(&["Level 1"]).summary().hints.is_empty());
    let page = model(&[]).search_page(&storey("Level 1"));
    assert_eq!((page.count, page.hints), (0, vec![NO_STOREYS.to_string()]));
}

#[test]
fn an_unknown_storey_lists_the_storeys() {
    let session = model(&["Level 1", "", "Roof"]);
    let page = session.search_page(&storey("Ebene 1"));
    assert_eq!(
        page.hints,
        ["No storey is called 'Ebene 1'. Storeys in this model: 'Level 1', 'Roof'."]
    );
    // The name matches as the filter matches it: a part of it, in any case. Another filter makes
    // the result empty (a storey is on itself), but the storey was not wrong.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..storey("level")
    });
    assert_eq!(page.count, 0);
    assert!(page.hints.is_empty(), "{:?}", page.hints);
    // Only unnamed storeys: there is nothing to list.
    assert_eq!(
        model(&[""]).search_page(&storey("x")).hints,
        ["No storey is called 'x'."]
    );
}

#[test]
fn long_lists_are_cut_at_20_names() {
    let names: Vec<String> = (0..23).map(|i| format!("S{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let hint = &model(&names).search_page(&storey("x")).hints[0];
    assert!(hint.ends_with("'S18', 'S19' and 3 more."), "{hint}");
    assert_eq!(hint.matches("'S").count(), 20);
    let hint = &model(&names[..20]).search_page(&storey("x")).hints[0];
    assert!(hint.ends_with("'S18', 'S19'."), "{hint}");
}

#[test]
fn unknown_types_list_the_types() {
    let session = model(&["L"]);
    let page = session.search_page(&types(&["IfcWal", "IfcDoor"]));
    // A search also finds spatial entries, so their types are listed too, after the others.
    assert_eq!(
        page.hints,
        ["No element is of type 'IfcWal', 'IfcDoor'. Types in this model: 'IfcWall', 'IfcSlab', 'IfcBuilding', 'IfcSpace', 'IfcBuildingStorey'."]
    );
    // One known type: the query found it, so there is nothing to say.
    let page = session.search_page(&types(&["IfcWal", "IfcSlab"]));
    assert_eq!(page.count, 1);
    assert!(page.hints.is_empty());
    // A known type that the other filters exclude is not blamed; an unknown one beside it is.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..types(&["ifcwall", "IfcDoor"])
    });
    assert_eq!(
        page.hints,
        ["No element is of type 'IfcDoor'. Types in this model: 'IfcWall', 'IfcSlab', 'IfcBuilding', 'IfcSpace', 'IfcBuildingStorey'."]
    );
    // A spatial type is a type of the model.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..types(&["IfcSpace"])
    });
    assert!(page.hints.is_empty(), "{:?}", page.hints);
}

#[test]
fn an_unknown_property_is_named() {
    let session = model(&["L"]);
    let hints = |q: Query| session.search_page(&q).hints;
    assert_eq!(
        hints(property(None, "Fire Rating", None)),
        ["No element has a property 'Fire Rating'."]
    );
    assert_eq!(
        hints(property(
            Some("Pset_SlabCommon"),
            "LoadBearing",
            Some("true")
        )),
        ["No element has a property 'LoadBearing' in a set 'Pset_SlabCommon'."]
    );
    // The property exists; only its value differs.
    assert!(hints(property(None, "loadbearing", Some("false"))).is_empty());
    // Several reasons, in the order of the contract.
    let all = hints(Query {
        storey: Some("nowhere".into()),
        ..Query {
            types: vec!["IfcDoor".into()],
            ..property(None, "Nope", None)
        }
    });
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(all[0].starts_with("No storey is called 'nowhere'."));
    assert!(all[1].starts_with("No element is of type 'IfcDoor'."));
    assert_eq!(all[2], "No element has a property 'Nope'.");
}

#[test]
fn a_limit_of_zero_is_not_an_empty_answer() {
    let page = model(&["L"]).search_page(&Query {
        limit: Some(0),
        ..types(&["IfcWall"])
    });
    assert_eq!((page.count, page.elements.len()), (2, 0));
    assert!(page.hints.is_empty());
}

#[test]
fn a_clash_with_a_wrong_set_is_not_all_clear() {
    let mut session = model(&["L"]);
    let mut hints = |a: Query, b: Option<Query>| {
        let report = session.clash(&ClashSpec {
            a,
            b,
            ..ClashSpec::default()
        });
        assert_eq!(report.total, 0);
        report.hints
    };
    let unknown = "No element is of type 'IfcDuct'. Types in this model: 'IfcWall', 'IfcSlab'.";
    assert_eq!(
        hints(types(&["IfcDuct"]), Some(types(&["IfcWall"]))),
        [unknown, "No element of set B has geometry."]
    );
    assert_eq!(
        hints(types(&["IfcSlab"]), Some(types(&["IfcDuct"]))),
        ["No element of set A has geometry.", unknown]
    );
    assert_eq!(
        hints(Query::default(), None),
        ["No element of set A has geometry."]
    );
}

#[test]
fn a_room_is_found_by_its_revit_element_id() {
    let session = model(&["L"]);
    // A tag comes first, then the property of an element, then that of a spatial entry.
    assert_eq!(session.resolve("eid:700"), Some(10));
    assert_eq!(session.resolve("eid:702"), Some(12));
    assert_eq!(session.resolve(" EID:701 "), Some(11));
    assert_eq!(session.resolve("eid:701"), Some(11));
    assert_eq!(session.resolve("eid:900"), Some(13));
    for unknown in [
        "eid:901",
        "eid:0900x",
        "eid:-900",
        "eid:",
        "eid:99999999999999999999999",
    ] {
        assert_eq!(session.resolve(unknown), None, "{unknown}");
    }
}

#[test]
fn the_details_show_the_description() {
    let mut session = model(&["L"]);
    assert_eq!(
        session.details(10).unwrap().description.as_deref(),
        Some("A wall")
    );
    assert_eq!(session.details(11).unwrap().description, None);
    let json = serde_json::to_value(session.details(11).unwrap()).unwrap();
    assert_eq!(json.get("description"), Some(&Json::Null));
    session
        .apply(&[EditOp::SetDescription {
            id: 11,
            value: Some("New".into()),
        }])
        .expect("the edit applies");
    assert_eq!(
        session.details(11).unwrap().description.as_deref(),
        Some("New")
    );
    assert_eq!(session.details(13).unwrap().description, None);
}

fn call(tools: &mut PlumbTools, name: &str, arguments: Json) -> (String, bool) {
    let result = tools.call(name, arguments);
    match &result.content[0] {
        Content::Text(text) => (text.clone(), result.is_error),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_tools_pass_the_hints_on() {
    let mut tools = PlumbTools::new(model(&[]));
    let (text, _) = call(&mut tools, "query", json!({}));
    let summary: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(summary["hints"], json!([NO_STOREYS]));
    let (text, is_error) = call(
        &mut tools,
        "query",
        json!({"filter": {"types": ["IfcDuct"]}}),
    );
    let reply: Json = serde_json::from_str(&text).unwrap();
    assert!(!is_error);
    assert_eq!(reply["count"], 0);
    assert_eq!(
        reply["hints"],
        json!(["No element is of type 'IfcDuct'. Types in this model: 'IfcWall', 'IfcSlab', 'IfcBuilding', 'IfcSpace'."])
    );
    // No hint, no member: also with property sets in the reply.
    for arguments in [
        json!({"filter": {"types": ["IfcWall"]}}),
        json!({"filter": {"types": ["IfcWall"]}, "properties": true}),
    ] {
        let (text, _) = call(&mut tools, "query", arguments);
        assert!(!text.contains("hints"), "{text}");
    }
    let (text, _) = call(&mut tools, "clash", json!({"a": {"types": ["IfcDuct"]}}));
    let report: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(report["hints"].as_array().map(Vec::len), Some(1));
    let clash = tools
        .tools()
        .into_iter()
        .find(|t| t.name == "clash")
        .unwrap();
    assert!(
        clash.description.contains("touch") && clash.description.contains("0.01"),
        "{}",
        clash.description
    );
}

#[test]
fn a_save_that_fails_names_the_file() {
    let mut tools = PlumbTools::new(model(&["L"]));
    let path = concat!(env!("CARGO_TARGET_TMPDIR"), "/no such folder/out.ifc");
    let (text, is_error) = call(&mut tools, "edit", json!({ "save": path }));
    assert!(is_error);
    assert!(
        text.starts_with(&format!("cannot write '{path}': ")),
        "{text}"
    );
    let (text, is_error) = call(&mut tools, "edit", json!({"save": "out.rvt"}));
    assert!(is_error);
    assert!(
        text.starts_with("cannot write 'out.rvt': ") && text.contains("never writes Revit files"),
        "{text}"
    );
}
