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
    // The name matches as the filter matches it: a part of it, in any case. The storey was not
    // wrong, but only the storey itself is on it.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..storey("level")
    });
    assert_eq!(page.count, 0);
    assert_eq!(
        page.hints,
        [
            "Nothing is on the storey 'Level 1'.",
            "No element has a name that contains 'zzz'."
        ]
    );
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
    // One known type: the query found it, so the types of the model are not listed.
    let page = session.search_page(&types(&["IfcWal", "IfcSlab"]));
    assert_eq!(page.count, 1);
    assert_eq!(page.hints, ["No element is of type 'IfcWal'."]);
    // A known type that the other filters exclude is not blamed; an unknown one beside it is.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..types(&["ifcwall", "IfcDoor"])
    });
    assert_eq!(
        page.hints,
        ["No element is of type 'IfcDoor'. Types in this model: 'IfcWall', 'IfcSlab', 'IfcBuilding', 'IfcSpace', 'IfcBuildingStorey'.", "No element has a name that contains 'zzz'."]
    );
    // A spatial type is a type of the model; only the name is blamed.
    let page = session.search_page(&Query {
        name: Some("zzz".into()),
        ..types(&["IfcSpace"])
    });
    assert_eq!(page.hints, ["No element has a name that contains 'zzz'."]);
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
        ["No element has a property 'LoadBearing' in a set 'Pset_SlabCommon'. It is in the set 'Pset_WallCommon'."]
    );
    // The property exists; only its value differs, which is said now (hint 7).
    assert_eq!(
        hints(property(None, "loadbearing", Some("false"))),
        ["No element has the value 'false' for 'loadbearing'. Values: 'true'."]
    );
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
    let unknown =
        "Set A: No element is of type 'IfcDuct'. Types in this model: 'IfcWall', 'IfcSlab'.";
    assert_eq!(
        hints(types(&["IfcDuct"]), Some(types(&["IfcWall"]))),
        [unknown, "No element of set B has geometry."]
    );
    let unknown_b = unknown.replace("Set A: ", "Set B: ");
    assert_eq!(
        hints(types(&["IfcSlab"]), Some(types(&["IfcDuct"]))),
        ["No element of set A has geometry.", unknown_b.as_str()]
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

// (v0.5.0) Section C of the contract: the hints of the conditions, the set prefixes and the counts.

/// A model of the entities in `body`, with its own project and no other storeys.
fn raw(body: &str) -> Session {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{body}ENDSEC;\nEND-ISO-10303-21;\n"
    );
    Session::from_bytes(text.as_bytes()).expect("the model opens")
}

/// Walls `Wall A` (described `A wall`) and `Wall B`, the slab `Slab` and the space `101`. The walls
/// and the slab are in `Level 1`. Both walls have `LoadBearing` in `Pset_WallCommon`; the slab has
/// a property named `Pset_SlabCommon.Thickness` in the set `Dims`.
const BASE: &str = r#"#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);
#10=IFCWALL('0000000000000000000010',$,'Wall A','A wall',$,$,$,$,$);
#11=IFCWALL('0000000000000000000011',$,'Wall B',$,$,$,$,$,$);
#12=IFCSLAB('0000000000000000000012',$,'Slab',$,$,$,$,$,$);
#13=IFCSPACE('0000000000000000000013',$,'101',$,$,$,$,'Kitchen',.ELEMENT.,.INTERNAL.,$);
#1000=IFCBUILDINGSTOREY('0000000000000000001000',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);
#1001=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000001001',$,$,$,(#10,#11,#12),#1000);
#20=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$);
#21=IFCPROPERTYSET('0000000000000000000021',$,'Pset_WallCommon',$,(#20));
#22=IFCRELDEFINESBYPROPERTIES('0000000000000000000022',$,$,$,(#10,#11),#21);
#30=IFCPROPERTYSINGLEVALUE('Pset_SlabCommon.Thickness',$,IFCREAL(200.),$);
#31=IFCPROPERTYSET('0000000000000000000031',$,'Dims',$,(#30));
#32=IFCRELDEFINESBYPROPERTIES('0000000000000000000032',$,$,$,(#12),#31);
"#;

fn base() -> Session {
    raw(BASE)
}

fn base_with(extra: &str) -> Session {
    raw(&format!("{BASE}{extra}"))
}

fn named(text: &str) -> Query {
    Query {
        name: Some(text.into()),
        ..Query::default()
    }
}

/// Walls `W0`, `W1`, ... with `FireRating` set to each of `values` (`None` is a null value).
fn walls_with_fire(values: &[Option<&str>]) -> Session {
    let mut body = String::from("#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);\n");
    for (i, value) in values.iter().enumerate() {
        let text = match value {
            Some(text) => format!("IFCLABEL('{text}')"),
            None => "$".to_string(),
        };
        body.push_str(&format!(
            "#{w}=IFCWALL('{w:022}',$,'W{i}',$,$,$,$,$,$);\n\
             #{p}=IFCPROPERTYSINGLEVALUE('FireRating',$,{text},$);\n\
             #{s}=IFCPROPERTYSET('{s:022}',$,'Pset_WallCommon',$,(#{p}));\n\
             #{r}=IFCRELDEFINESBYPROPERTIES('{r:022}',$,$,$,(#{w}),#{s});\n",
            w = 100 + i,
            p = 1000 + i,
            s = 2000 + i,
            r = 3000 + i,
        ));
    }
    raw(&body)
}

fn fire(value: &str) -> Query {
    property(None, "FireRating", Some(value))
}

#[test]
fn a_name_description_or_global_id_that_nothing_has_is_named() {
    let session = base();
    let hints = |q: Query| session.search_page(&q).hints;
    assert_eq!(
        hints(named("zzz")),
        ["No element has a name that contains 'zzz'."]
    );
    // The filter's rule: a part of the name in any case; a storey's name counts too.
    assert!(hints(named("wall a")).is_empty());
    assert!(hints(named("LEVEL")).is_empty());
    let text = |t: &str| Query {
        description: Some(t.into()),
        ..Query::default()
    };
    assert_eq!(
        hints(text("zzz")),
        ["No element has a description that contains 'zzz'."]
    );
    assert!(hints(text("a WALL")).is_empty());
    let ids = |ids: &[&str]| Query {
        global_ids: ids.iter().map(|i| (*i).to_string()).collect(),
        ..Query::default()
    };
    // Only the ids that no entry has are named, as they were given, whether the query matches
    // something or not.
    assert_eq!(
        hints(ids(&["0000000000000000000010", "nope"])),
        ["No element has the GlobalId 'nope'."]
    );
    let page = session.search_page(&Query {
        name: Some("Slab".into()),
        ..ids(&["0000000000000000000010", "nope"])
    });
    assert_eq!(page.hints, ["No element has the GlobalId 'nope'."]);
    assert_eq!(
        hints(ids(&["x", "y"])),
        ["No element has the GlobalId 'x', 'y'."]
    );
    assert!(hints(ids(&["0000000000000000001000"])).is_empty());
    // A clash set has elements only: a name that only a storey has is not a match there.
    let mut clash = base();
    let spec = |a: Query| ClashSpec {
        a,
        ..ClashSpec::default()
    };
    assert_eq!(
        clash.clash(&spec(named("zzz"))).hints,
        ["Set A: No element has a name that contains 'zzz'."]
    );
    assert_eq!(
        clash.clash(&spec(named("LEVEL"))).hints,
        ["Set A has only spaces, storeys, buildings or sites, which are not checked for clashes."]
    );
}

#[test]
fn the_conditions_that_match_nothing_together_are_counted_alone() {
    let session = base();
    let page = session.search_page(&Query {
        types: vec!["IfcWall".into()],
        name: Some("Slab".into()),
        ..Query::default()
    });
    assert_eq!(page.count, 0);
    assert_eq!(
        page.hints,
        ["No element matches all conditions together. Alone, the type matches 2 and the name 1."]
    );
    // Every condition, in the contract's order. The property alone counts the entries that have
    // it, whatever the value; with its value, none does.
    let all = Query {
        types: vec!["IfcWall".into()],
        name: Some("Slab".into()),
        global_ids: vec!["0000000000000000000010".into()],
        storey: Some("Level 1".into()),
        description: Some("A wall".into()),
        property: property(None, "LoadBearing", Some("false")).property,
        ..Query::default()
    };
    assert_eq!(
        session.search_page(&all).hints,
        ["No element matches all conditions together. Alone, the type matches 2, the name 1, the GlobalId 1, the storey 3, the description 1 and the property 0."]
    );
    let without_value = Query {
        property: property(None, "LoadBearing", None).property,
        ..all.clone()
    };
    let hints = session.search_page(&without_value).hints;
    assert!(
        hints[0].ends_with("the description 1 and the property 2."),
        "{hints:?}"
    );
    // A hint given before keeps this sentence away: the type is named, not counted.
    let page = session.search_page(&Query {
        types: vec!["IfcDuct".into()],
        name: Some("Slab".into()),
        ..Query::default()
    });
    assert_eq!(page.hints.len(), 1, "{:?}", page.hints);
    assert!(page.hints[0].starts_with("No element is of type 'IfcDuct'."));
    // One condition alone gives no such sentence. A storey with nothing on it is told.
    let roof = base_with(
        "#1002=IFCBUILDINGSTOREY('0000000000000000001002',$,'Roof',$,$,$,$,$,.ELEMENT.,5.);\n",
    );
    let storey = |name: &str| Query {
        storey: Some(name.into()),
        ..Query::default()
    };
    assert_eq!(
        roof.search_page(&storey("Roof")).hints,
        ["Nothing is on the storey 'Roof'."]
    );
    let page = roof.search_page(&Query {
        types: vec!["IfcWall".into()],
        ..storey("Roof")
    });
    assert_eq!(page.hints, ["Nothing is on the storey 'Roof'."]);
}

#[test]
fn the_hints_come_in_the_contract_order() {
    let session = base();
    let page = session.search_page(&Query {
        storey: Some("nowhere".into()),
        types: vec!["IfcDuct".into()],
        name: Some("zzz".into()),
        global_ids: vec!["x".into()],
        property: property(None, "Nope", None).property,
        ..Query::default()
    });
    assert_eq!(page.count, 0);
    assert_eq!(page.hints.len(), 5, "{:?}", page.hints);
    assert!(page.hints[0].starts_with("No storey is called 'nowhere'."));
    assert!(page.hints[1].starts_with("No element is of type 'IfcDuct'."));
    assert_eq!(page.hints[2], "No element has a name that contains 'zzz'.");
    assert_eq!(page.hints[3], "No element has the GlobalId 'x'.");
    assert_eq!(page.hints[4], "No element has a property 'Nope'.");
}

#[test]
fn a_property_in_other_sets_is_said_after_the_set_hint() {
    let session = base();
    let in_set = |pset: &str, name: &str| property(Some(pset), name, None);
    assert_eq!(
        session.search_page(&in_set("Pset_SlabCommon", "LoadBearing")).hints,
        ["No element has a property 'LoadBearing' in a set 'Pset_SlabCommon'. It is in the set 'Pset_WallCommon'."]
    );
    // The whole name `pset.name` is a property of another set: its set is named, with the full form.
    assert_eq!(
        session.search_page(&in_set("Pset_SlabCommon", "Thickness")).hints,
        ["No element has a property 'Thickness' in a set 'Pset_SlabCommon'. The property 'Pset_SlabCommon.Thickness' is in the set 'Dims': write 'Dims.Pset_SlabCommon.Thickness'."]
    );
    // Several sets, in the order in which the entries have them.
    let two = base_with(
        "#40=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.F.),$);\n\
         #41=IFCPROPERTYSET('0000000000000000000041',$,'Pset_Other',$,(#40));\n\
         #42=IFCRELDEFINESBYPROPERTIES('0000000000000000000042',$,$,$,(#11),#41);\n",
    );
    assert_eq!(
        two.search_page(&in_set("Pset_SlabCommon", "LoadBearing")).hints,
        ["No element has a property 'LoadBearing' in a set 'Pset_SlabCommon'. It is in the set 'Pset_WallCommon' or 'Pset_Other'."]
    );
    // Without a set, nothing else is said.
    assert_eq!(
        session.search_page(&property(None, "Nope", None)).hints,
        ["No element has a property 'Nope'."]
    );
}

#[test]
fn a_property_with_the_wrong_value_names_the_values_that_there_are() {
    // Most entries first, then the rest in `str` order; empty and null values are not listed.
    let session = walls_with_fire(&[
        Some("2h"),
        Some("2h"),
        Some("2h"),
        Some("1h"),
        Some(""),
        None,
        Some("EI"),
    ]);
    assert_eq!(
        session.search_page(&fire("x")).hints,
        ["No element has the value 'x' for 'FireRating'. Values: '2h', '1h', 'EI'."]
    );
    // Twenty names, then the number of the rest.
    let many: Vec<String> = (0..23).map(|i| format!("v{i:02}")).collect();
    let values: Vec<Option<&str>> = many.iter().map(|v| Some(v.as_str())).collect();
    let listed: Vec<String> = (0..20).map(|i| format!("'v{i:02}'")).collect();
    assert_eq!(
        walls_with_fire(&values).search_page(&fire("x")).hints,
        [format!(
            "No element has the value 'x' for 'FireRating'. Values: {} and 3 more.",
            listed.join(", ")
        )]
    );
    // Only null values: nothing to list.
    assert_eq!(
        walls_with_fire(&[None, None]).search_page(&fire("x")).hints,
        ["No element has the value 'x' for 'FireRating'. They have no value."]
    );
    // Numbers, reals and booleans are written as the filter takes them.
    let mixed = raw(
        "#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);\n\
         #10=IFCWALL('0000000000000000000010',$,'A',$,$,$,$,$,$);\n\
         #11=IFCWALL('0000000000000000000011',$,'B',$,$,$,$,$,$);\n\
         #12=IFCWALL('0000000000000000000012',$,'C',$,$,$,$,$,$);\n\
         #20=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(5),$);\n\
         #21=IFCPROPERTYSINGLEVALUE('Count',$,IFCREAL(2.5),$);\n\
         #22=IFCPROPERTYSINGLEVALUE('Count',$,IFCBOOLEAN(.F.),$);\n\
         #23=IFCPROPERTYSET('0000000000000000000023',$,'P',$,(#20));\n\
         #24=IFCPROPERTYSET('0000000000000000000024',$,'P',$,(#21));\n\
         #25=IFCPROPERTYSET('0000000000000000000025',$,'P',$,(#22));\n\
         #26=IFCRELDEFINESBYPROPERTIES('0000000000000000000026',$,$,$,(#10),#23);\n\
         #27=IFCRELDEFINESBYPROPERTIES('0000000000000000000027',$,$,$,(#11),#24);\n\
         #28=IFCRELDEFINESBYPROPERTIES('0000000000000000000028',$,$,$,(#12),#25);\n",
    );
    assert_eq!(
        mixed.search_page(&property(None, "Count", Some("9"))).hints,
        ["No element has the value '9' for 'Count'. Values: '2.5', '5', 'false'."]
    );
}

#[test]
fn the_value_sentence_speaks_of_the_entries_that_match_the_other_conditions() {
    let session = walls_with_fire(&[Some("2h"), Some("1h")]);
    let typed = Query {
        types: vec!["IfcWall".into()],
        ..fire("x")
    };
    assert_eq!(
        session.search_page(&typed).hints,
        ["None of the 2 elements that match the other conditions has the value 'x' for 'FireRating'. Values: '1h', '2h'."]
    );
    // One element: its own values only.
    let one = Query {
        name: Some("W0".into()),
        ..fire("x")
    };
    assert_eq!(
        session.search_page(&one).hints,
        ["The element that matches the other conditions does not have the value 'x' for 'FireRating'. Values: '2h'."]
    );
    // No element of the other conditions has the property, with and without one element.
    assert_eq!(
        base()
            .search_page(&Query {
                types: vec!["IfcSlab".into()],
                ..property(None, "LoadBearing", Some("true"))
            })
            .hints,
        ["The element that matches the other conditions has no property 'LoadBearing'."]
    );
    assert_eq!(
        base().search_page(&Query {
            types: vec!["IfcSpace".into(), "IfcSlab".into()],
            ..property(Some("Pset_WallCommon"), "LoadBearing", None)
        }).hints,
        ["None of the 2 elements that match the other conditions has a property 'LoadBearing' in a set 'Pset_WallCommon'."]
    );
}

#[test]
fn a_type_value_that_the_own_set_overrides_is_not_listed() {
    // Wall W0 has FireRating 2h of its own; its type has 1h, which the filter does not count.
    let session = raw(
        "#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);\n\
         #10=IFCWALL('0000000000000000000010',$,'W0',$,$,$,$,$,$);\n\
         #11=IFCWALL('0000000000000000000011',$,'W1',$,$,$,$,$,$);\n\
         #20=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2h'),$);\n\
         #21=IFCPROPERTYSET('0000000000000000000021',$,'Pset_WallCommon',$,(#20));\n\
         #22=IFCRELDEFINESBYPROPERTIES('0000000000000000000022',$,$,$,(#10),#21);\n\
         #30=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('1h'),$);\n\
         #31=IFCPROPERTYSET('0000000000000000000031',$,'Pset_WallCommon',$,(#30));\n\
         #32=IFCWALLTYPE('0000000000000000000032',$,'WT',$,$,(#31),$,$,.NOTDEFINED.);\n\
         #33=IFCRELDEFINESBYTYPE('0000000000000000000033',$,$,$,(#10),#32);\n",
    );
    let typed = Query {
        types: vec!["IfcWall".into()],
        ..property(Some("Pset_WallCommon"), "FireRating", Some("1h"))
    };
    assert_eq!(session.search_page(&typed).count, 0);
    assert_eq!(
        session.search_page(&typed).hints,
        ["None of the 2 elements that match the other conditions has the value '1h' for 'FireRating'. Values: '2h'."]
    );
}

#[test]
fn a_clash_set_names_its_set_and_counts_elements_only() {
    let mut session = base();
    let spec = |a: Query, b: Option<Query>| ClashSpec {
        a,
        b,
        ..ClashSpec::default()
    };
    // A space is no element, but the model has the type, so the type is not blamed (as before);
    // the name is the condition that no element has.
    let report = session.clash(&spec(
        Query {
            types: vec!["IfcSpace".into()],
            name: Some("zzz".into()),
            ..Query::default()
        },
        None,
    ));
    assert_eq!(
        report.hints,
        ["Set A: No element has a name that contains 'zzz'."]
    );
    // Set B alone is named when it is empty and set A is not.
    let report = session.clash(&spec(
        Query {
            types: vec!["IfcWall".into()],
            ..Query::default()
        },
        Some(named("zzz")),
    ));
    // The walls have no geometry, so set A is empty for that reason, as before.
    assert_eq!(
        report.hints,
        [
            "No element of set A has geometry.",
            "Set B: No element has a name that contains 'zzz'."
        ]
    );
}

#[test]
fn a_type_is_spelled_as_plumb_knows_it_or_as_the_user_wrote_it() {
    let session = base_with("#90=IFCSOMETHINGODD('0000000000000000000090',$,'x');\n");
    let page = session.search_page(&Query {
        types: vec!["ifcsomethingodd".into(), "ifcfoo".into()],
        ..Query::default()
    });
    assert_eq!(
        page.hints,
        [
            "The file has 1 'ifcsomethingodd', which plumb does not list as elements.",
            "No element is of type 'ifcfoo'. Types in this model: 'IfcWall', 'IfcSlab', 'IfcSpace', 'IfcBuildingStorey'."
        ]
    );
}

#[test]
fn a_name_in_a_list_that_matches_nothing_is_told_although_the_others_match() {
    let model = model(&["Level 1"]);
    // One name of the list is misspelled: the walls are found, and the hint says what is not there.
    let page = model.search_page(&types(&["IfcWall", "IfcWallz", "IfcSlab", "ifcdoor"]));
    assert_eq!(page.count, 3);
    assert_eq!(page.hints, ["No element is of type 'IfcWallz', 'ifcdoor'."]);
    // What the file has but plumb does not list has its own sentence, first.
    let page = model.search_page(&types(&["IfcRelDefinesByProperties", "IfcSlab", "IfcFoo"]));
    assert_eq!(
        page.hints,
        [
            "The file has 4 'IfcRelDefinesByProperties', which plumb does not list as elements.",
            "No element is of type 'IfcFoo'."
        ]
    );
    // A list in which every name matches, and a single name, need no hint.
    assert!(model
        .search_page(&types(&["IfcWall", "IfcSlab", "IfcSpace"]))
        .hints
        .is_empty());
    assert!(model.search_page(&types(&["IfcWall"])).hints.is_empty());

    let ids = |ids: &[&str]| Query {
        global_ids: ids.iter().map(|id| (*id).to_string()).collect(),
        ..Query::default()
    };
    let page = model.search_page(&ids(&["0000000000000000000010", "0000000000000000000099"]));
    assert_eq!(page.count, 1);
    assert_eq!(
        page.hints,
        ["No element has the GlobalId '0000000000000000000099'."]
    );
}

#[test]
fn a_clash_set_says_which_of_its_types_match_nothing() {
    let options = plumb_gen::GenOptions {
        storeys: 1,
        ..plumb_gen::GenOptions::default()
    };
    let text = plumb_gen::generate(&options).0;
    let mut model = Session::from_bytes(text.as_bytes()).unwrap();
    let clash = |model: &mut Session, a: &[&str], b: &[&str]| {
        model.clash(&ClashSpec {
            a: types(a),
            b: Some(types(b)),
            ..ClashSpec::default()
        })
    };
    let right = clash(&mut model, &["IfcDuctSegment"], &["IfcBeam"]);
    assert!(
        right.total > 0 && right.hints.is_empty(),
        "{:?}",
        right.hints
    );
    let wrong = clash(&mut model, &["IfcDuctSegment"], &["IfcBeam", "IfcBeamm"]);
    assert_eq!(wrong.total, right.total);
    assert_eq!(wrong.hints, ["Set B: No element is of type 'IfcBeamm'."]);
    // The other set is empty: each set is explained, A first.
    let empty = clash(&mut model, &["IfcDuctSegment", "IfcPipe"], &["IfcFoo"]);
    assert_eq!(empty.hints.len(), 2, "{:?}", empty.hints);
    assert_eq!(empty.hints[0], "Set A: No element is of type 'IfcPipe'.");
    assert!(
        empty.hints[1].starts_with("Set B: No element is of type 'IfcFoo'. Types in this model:")
    );
}

#[test]
fn a_storey_with_nothing_on_it_is_told() {
    let model = base_with(
        "#1002=IFCBUILDINGSTOREY('0000000000000000001002',$,'Roof Line',$,$,$,$,$,.ELEMENT.,9.);\n",
    );
    let on = |storey: &str, types: &[&str]| Query {
        storey: Some(storey.into()),
        types: types.iter().map(|t| (*t).to_string()).collect(),
        ..Query::default()
    };
    let page = model.search_page(&on("Roof Line", &["IfcWall"]));
    assert_eq!((page.count, page.hints.len()), (0, 1), "{:?}", page.hints);
    assert_eq!(page.hints[0], "Nothing is on the storey 'Roof Line'.");
    // The storey itself is not on it, so the filter alone finds nothing either. It names the storey
    // as the file does.
    let page = model.search_page(&on("roof", &[]));
    assert_eq!(page.count, 0);
    assert_eq!(page.hints, ["Nothing is on the storey 'Roof Line'."]);
    // A storey with elements, none of them of this type, is counted as before.
    let page = model.search_page(&on("Level 1", &["IfcSpace"]));
    assert_eq!(
        page.hints,
        ["No element matches all conditions together. Alone, the type matches 1 and the storey 3."]
    );
}

#[test]
fn a_name_given_twice_is_told_once() {
    let model = base();
    let page = model.search_page(&types(&["IfcWal", "IfcWal", "IfcFoo"]));
    assert!(
        page.hints[0].starts_with("No element is of type 'IfcWal', 'IfcFoo'. Types"),
        "{:?}",
        page.hints
    );
    let page = model.search_page(&Query {
        global_ids: vec!["ZZZ".into(), "ZZZ".into()],
        ..Query::default()
    });
    assert_eq!(page.hints, ["No element has the GlobalId 'ZZZ'."]);
}

#[test]
fn a_misspelled_type_beside_a_storey_is_told() {
    let mut model = base();
    let report = model.clash(&ClashSpec {
        a: types(&["IfcBuildingStorey", "IfcWal"]),
        ..ClashSpec::default()
    });
    assert_eq!(report.hints.len(), 2, "{:?}", report.hints);
    assert_eq!(report.hints[0], "Set A: No element is of type 'IfcWal'.");
    assert_eq!(
        report.hints[1],
        "Set A has only spaces, storeys, buildings or sites, which are not checked for clashes."
    );
}

#[test]
fn a_form_with_empty_fields_is_the_same_as_none() {
    let mut tools = PlumbTools::new(base());
    let (all, _) = call(
        &mut tools,
        "query",
        json!({ "filter": { "types": ["IfcWall"] } }),
    );
    let filled = json!({ "filter": {
        "types": ["IfcWall"], "name": "", "global_ids": [], "storey": "", "description": ""
    } });
    let (same, failed) = call(&mut tools, "query", filled);
    assert!(!failed, "{same}");
    assert_eq!(all, same);
}
