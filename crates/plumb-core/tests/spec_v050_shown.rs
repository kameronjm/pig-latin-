//! Acceptance suite for the picture that the `edit` tool returns (v0.5.0, docs/ARCHITECTURE.md,
//! plumb-core): it shows the elements that the operations name, for an opening the wall that it is
//! in, and all that a move takes along; an undo and a redo show the same.

use base64::Engine as _;
use plumb_core::{PlumbTools, Query, RenderSpec, Session};
use plumb_gen::{generate, GenOptions};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use plumb_step::EntityId;
use serde_json::{json, Value};

fn tools() -> PlumbTools {
    let (text, _) = generate(&GenOptions::default());
    PlumbTools::new(Session::from_bytes(text.as_bytes()).expect("the generated model"))
}

fn named(tools: &PlumbTools, name: &str) -> EntityId {
    let elements = tools.session().index().elements();
    let of = |e: &&plumb_ifc::ElementInfo| e.name.as_deref() == Some(name);
    elements
        .iter()
        .find(of)
        .expect("an element of that name")
        .id
}

/// The picture of the model as it is now, with these elements in red.
fn picture(tools: &mut PlumbTools, ids: &[EntityId]) -> Vec<u8> {
    let references: Vec<String> = ids.iter().map(|id| format!("#{id}")).collect();
    let spec = RenderSpec {
        view: Some("iso".to_string()),
        highlight: references.clone(),
        focus: references,
        ..RenderSpec::default()
    };
    let image = tools.session_mut().render(&spec).expect("render");
    image.to_png()
}

fn edit(tools: &mut PlumbTools, arguments: Value) -> ToolResult {
    let reply = tools.call("edit", arguments);
    assert!(!reply.is_error, "{:?}", reply.content);
    reply
}

/// The reply has a picture, and it is the one of these elements.
fn assert_shows(tools: &mut PlumbTools, reply: &ToolResult, ids: &[EntityId]) {
    let Some(Content::Image { data_base64, .. }) = reply.content.get(1) else {
        panic!("no picture");
    };
    let png = base64::engine::general_purpose::STANDARD
        .decode(data_base64)
        .expect("base64");
    assert!(
        png == picture(tools, ids),
        "the picture shows other elements"
    );
}

#[test]
fn undo_and_redo_of_a_move_show_the_moved_element() {
    let mut tools = tools();
    let duct = named(&tools, "Duct L1-1");
    let ops = json!([{"op": "move", "id": duct, "delta": [0, 0, 0.5]}]);
    let there = edit(&mut tools, json!({ "ops": ops }));
    assert_shows(&mut tools, &there, &[duct]);
    let back = edit(&mut tools, json!({"undo": true}));
    assert_shows(&mut tools, &back, &[duct]);
    let again = edit(&mut tools, json!({"redo": true}));
    assert_shows(&mut tools, &again, &[duct]);
    assert_ne!(picture(&mut tools, &[duct]), {
        edit(&mut tools, json!({"undo": true}));
        picture(&mut tools, &[duct])
    });
}

#[test]
fn the_move_of_a_storey_shows_everything_on_it() {
    let mut tools = tools();
    let storey = tools.session().index().storeys()[1].clone();
    let on_it = tools.session().search(&Query {
        storey: storey.name.clone(),
        ..Query::default()
    });
    let on_it: Vec<EntityId> = on_it
        .iter()
        .map(|row| row.id)
        .filter(|&id| id != storey.id)
        .collect();
    assert!(on_it.len() > 50, "{}", on_it.len());
    let ops = json!([{"op": "move", "id": storey.id, "delta": [0, 0, 1]}]);
    let reply = edit(&mut tools, json!({ "ops": ops }));
    assert_shows(&mut tools, &reply, &on_it);
    let reply = edit(&mut tools, json!({"undo": true}));
    assert_shows(&mut tools, &reply, &on_it);
    // A new name moves nothing.
    let ops = json!([{"op": "set_name", "id": storey.id, "value": "First floor"}]);
    assert_eq!(edit(&mut tools, json!({ "ops": ops })).content.len(), 1);
    assert_eq!(edit(&mut tools, json!({"undo": true})).content.len(), 1);
}

#[test]
fn the_move_of_a_wall_shows_its_door_too_and_that_of_the_door_only_the_door() {
    let mut tools = tools();
    let pairs = tools.session().index().fills_pairs().to_vec();
    let &(door, wall) = pairs.first().expect("a door in a wall");
    let ops = json!([{"op": "move", "id": wall, "delta": [0, 0.5, 0]}]);
    let reply = edit(&mut tools, json!({ "ops": ops }));
    assert_shows(&mut tools, &reply, &[door, wall]);
    let ops = json!([{"op": "move", "id": door, "delta": [0.25, 0, 0]}]);
    let reply = edit(&mut tools, json!({ "ops": ops }));
    assert_shows(&mut tools, &reply, &[door]);
}

#[test]
fn undo_and_redo_of_a_property_show_the_element_that_has_it() {
    let mut tools = tools();
    let (wall, duct) = (named(&tools, "W-L1-S"), named(&tools, "Duct L1-1"));
    let rate = |id: EntityId, value: &str| json!({"ops": [{"op": "set_property", "id": id, "pset": "Pset_X", "name": "Y", "value": value}]});
    let reply = edit(&mut tools, rate(duct, "1"));
    assert_shows(&mut tools, &reply, &[duct]);
    let reply = edit(&mut tools, json!({"undo": true}));
    assert_shows(&mut tools, &reply, &[duct]);
    // Another edit takes the place of the one that was undone.
    let reply = edit(&mut tools, rate(wall, "1"));
    assert_shows(&mut tools, &reply, &[wall]);
    let reply = edit(&mut tools, rate(duct, "2"));
    assert_shows(&mut tools, &reply, &[duct]);
    for id in [duct, wall] {
        let reply = edit(&mut tools, json!({"undo": true}));
        assert_shows(&mut tools, &reply, &[id]);
    }
    for id in [wall, duct] {
        let reply = edit(&mut tools, json!({"redo": true}));
        assert_shows(&mut tools, &reply, &[id]);
    }
}

#[test]
fn a_deleted_element_is_shown_when_it_is_back_and_an_opening_by_its_wall() {
    let mut tools = tools();
    let index = tools.session().index();
    let &(door, wall) = index.fills_pairs().first().expect("a door in a wall");
    let &opening = index.filled_openings().first().expect("its opening");
    let reply = edit(&mut tools, json!({"ops": [{"op": "delete", "id": door}]}));
    assert_eq!(reply.content.len(), 1, "nothing is left to show");
    let reply = edit(
        &mut tools,
        json!({"ops": [{"op": "delete", "id": opening}]}),
    );
    assert_shows(&mut tools, &reply, &[wall]);
    let reply = edit(&mut tools, json!({"undo": true}));
    assert_shows(&mut tools, &reply, &[wall]);
    let reply = edit(&mut tools, json!({"undo": true}));
    assert_shows(&mut tools, &reply, &[door]);
    let reply = edit(&mut tools, json!({"redo": true}));
    assert_eq!(reply.content.len(), 1);
}
