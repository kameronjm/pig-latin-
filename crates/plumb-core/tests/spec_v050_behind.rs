//! What an edit leaves behind, the reply of the MCP tool `edit`, the hint of a Revit file that was
//! read only in part, and the range of a move (v0.5.0, docs/ARCHITECTURE.md: "Hints", "MCP tools"
//! and "Session semantics"). The sentences are the contract's, written out here.

use plumb_core::{CoreError, EditOp, PlumbTools, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::{json, Value};

const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
const FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

/// The hint of a Revit file that could be read only in part.
const PARTIAL: &str = "Only a part of the Revit file could be read, so elements may be missing or wrong. The notes of its source say why: call query without arguments.";

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/rvt/synthetic-2024.rvt"
);

/// The bytes of the fixture that are read: the file is cut short here.
const CUT: usize = 16448;

/// IFC text written line by line. Every product sits in placement #4, at the origin.
struct Build {
    text: String,
    relations: u64,
}

impl Build {
    /// A project and an origin, in 3D or, with `two_d`, in 2D.
    fn new(two_d: bool) -> Build {
        let mut build = Build {
            text: String::new(),
            relations: 0,
        };
        build.line("#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);");
        if two_d {
            build.line("#2=IFCCARTESIANPOINT((0.,0.));");
            build.line("#3=IFCAXIS2PLACEMENT2D(#2,$);");
        } else {
            build.line("#2=IFCCARTESIANPOINT((0.,0.,0.));");
            build.line("#3=IFCAXIS2PLACEMENT3D(#2,$,$);");
        }
        build.line("#4=IFCLOCALPLACEMENT($,#3);");
        build
    }

    fn line(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
    }

    /// A product of type `ty`, named `name` or not named. Its GlobalId is its id, 22 characters.
    fn product(&mut self, id: u64, ty: &str, name: Option<&str>) {
        let name = name.map_or("$".to_string(), |n| format!("'{n}'"));
        self.line(&format!("#{id}={ty}('{id:022}',$,{name},$,$,#4,$,$,$);"));
    }

    /// A relation of type `ty` between the entities in `refs`.
    fn relation(&mut self, ty: &str, refs: &str) {
        self.relations += 1;
        let id = 5000 + self.relations;
        self.line(&format!("#{id}={ty}('{id:022}',$,$,$,{refs});"));
    }

    /// Wall `wall` with an opening `wall + 1` and a door `wall + 2` in it.
    fn door_in_wall(&mut self, wall: u64) {
        self.product(wall, "IFCWALL", Some(&format!("Wall {wall}")));
        self.opening_with_door(wall, wall + 1, wall + 2, &format!("Door {wall}"));
    }

    /// Opening `opening` in wall `wall`, and door `door` in that opening.
    fn opening_with_door(&mut self, wall: u64, opening: u64, door: u64, name: &str) {
        self.product(opening, "IFCOPENINGELEMENT", Some("Opening"));
        self.product(door, "IFCDOOR", Some(name));
        self.relation("IFCRELVOIDSELEMENT", &format!("#{wall},#{opening}"));
        self.relation("IFCRELFILLSELEMENT", &format!("#{opening},#{door}"));
    }

    /// `whole` aggregates the products `parts`.
    fn aggregate(&mut self, whole: u64, parts: &[u64]) {
        let refs: Vec<String> = parts.iter().map(|p| format!("#{p}")).collect();
        self.relation(
            "IFCRELAGGREGATES",
            &format!("#{whole},({})", refs.join(",")),
        );
    }

    /// Storey `storey` with the products `on` on it.
    fn storey(&mut self, storey: u64, on: &[u64]) {
        self.line(&format!(
            "#{storey}=IFCBUILDINGSTOREY('{storey:022}',$,'Level {storey}',$,$,#4,$,$,.ELEMENT.,0.);"
        ));
        let refs: Vec<String> = on.iter().map(|p| format!("#{p}")).collect();
        self.relation(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE",
            &format!("({}),#{storey}", refs.join(",")),
        );
    }

    fn text(&self) -> String {
        format!("{HEADER}{}{FOOTER}", self.text)
    }

    fn session(&self) -> Session {
        Session::from_bytes(self.text().as_bytes()).expect("the model opens")
    }
}

fn delete(id: u64) -> EditOp {
    EditOp::Delete { id }
}

fn move_by(id: u64, delta: [f64; 3]) -> EditOp {
    EditOp::Move { id, delta }
}

/// Applies `ops` to the model as one edit, and says what they leave behind.
fn left_by(b: &Build, ops: &[EditOp]) -> Vec<String> {
    let mut session = b.session();
    let before = session.belongings();
    session.apply(ops).expect("the edit is made");
    session.left_behind(&before)
}

/// The reply of a tool, as JSON.
fn reply(tools: &mut PlumbTools, name: &str, arguments: Value) -> Value {
    let result = tools.call(name, arguments);
    assert!(!result.is_error, "{:?}", result.content);
    let Content::Text(text) = &result.content[0] else {
        panic!("the first item is not text");
    };
    serde_json::from_str(text).expect("the reply is JSON")
}

/// The `hints` of a reply, as text; none when the key is absent.
fn hints_of(reply: &Value) -> Vec<String> {
    let hints = reply.get("hints").cloned().unwrap_or(json!([]));
    serde_json::from_value(hints).expect("hints is a list of text")
}

#[test]
fn a_door_whose_wall_is_deleted_is_said_to_be_left_behind() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    assert_eq!(
        left_by(&b, &[delete(10)]),
        ["Still there, without the element that it sat in: #12 IfcDoor 'Door 10'."]
    );
}

#[test]
fn seven_doors_name_five_in_the_order_of_their_ids_and_count_the_rest() {
    let mut b = Build::new(false);
    for wall in (100..=160).step_by(10) {
        b.door_in_wall(wall);
    }
    let walls: Vec<EditOp> = (100..=160).step_by(10).map(delete).collect();
    assert_eq!(
        left_by(&b, &walls),
        ["Still there, without the element that they sat in: #102 IfcDoor 'Door 100', #112 IfcDoor 'Door 110', #122 IfcDoor 'Door 120', #132 IfcDoor 'Door 130', #142 IfcDoor 'Door 140' and 2 more."]
    );
}

#[test]
fn seven_empty_openings_name_five_and_count_the_rest() {
    let mut b = Build::new(false);
    b.product(10, "IFCWALL", Some("Wall 10"));
    for i in 0..7 {
        b.opening_with_door(10, 20 + i, 30 + i, &format!("D{i}"));
    }
    let doors: Vec<EditOp> = (30..37).map(delete).collect();
    assert_eq!(
        left_by(&b, &doors),
        ["Still there, with nothing in them: the openings #20 in #10 IfcWall 'Wall 10', #21 in #10 IfcWall 'Wall 10', #22 in #10 IfcWall 'Wall 10', #23 in #10 IfcWall 'Wall 10', #24 in #10 IfcWall 'Wall 10' and 2 more. Delete the openings too to close them."]
    );
}

#[test]
fn a_part_whose_whole_is_deleted_is_said_to_be_left_behind() {
    let mut b = Build::new(false);
    b.product(10, "IFCWALL", Some("Assembly"));
    b.product(20, "IFCPLATE", None);
    b.product(21, "IFCPLATE", None);
    b.aggregate(10, &[20]);
    assert_eq!(
        left_by(&b, &[delete(10)]),
        ["Still there, without the element that it is a part of: #20 IfcPlate '-'."]
    );
    b.aggregate(10, &[21]);
    assert_eq!(
        left_by(&b, &[delete(10)]),
        ["Still there, without the element that they are parts of: #20 IfcPlate '-', #21 IfcPlate '-'."]
    );
}

#[test]
fn an_opening_left_with_nothing_in_it_is_said_so() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.door_in_wall(20);
    assert_eq!(
        left_by(&b, &[delete(12)]),
        ["Still there, with nothing in it: the opening #11 in #10 IfcWall 'Wall 10'. Delete the opening too to close it."]
    );
    assert_eq!(
        left_by(&b, &[delete(12), delete(22)]),
        ["Still there, with nothing in them: the openings #11 in #10 IfcWall 'Wall 10', #21 in #20 IfcWall 'Wall 20'. Delete the openings too to close them."]
    );
}

#[test]
fn a_door_whose_opening_is_deleted_is_said_to_be_without_it() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.door_in_wall(20);
    assert_eq!(
        left_by(&b, &[delete(11)]),
        ["Still there, without its opening: #12 IfcDoor 'Door 10' in #10 IfcWall 'Wall 10'."]
    );
    assert_eq!(
        left_by(&b, &[delete(21), delete(11)]),
        ["Still there, without their openings: #12 IfcDoor 'Door 10' in #10 IfcWall 'Wall 10', #22 IfcDoor 'Door 20' in #20 IfcWall 'Wall 20'."]
    );
    // When the wall goes as well, that is what is said, and once.
    assert_eq!(
        left_by(&b, &[delete(11), delete(10)]),
        ["Still there, without the element that it sat in: #12 IfcDoor 'Door 10'."]
    );
}

#[test]
fn the_elements_of_a_deleted_storey_are_said_to_be_without_it() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.product(20, "IFCSLAB", Some("Floor"));
    b.storey(40, &[10, 12]);
    b.storey(41, &[20]);
    assert_eq!(
        left_by(&b, &[delete(41)]),
        ["Still there, without the storey that it was on: #20 IfcSlab 'Floor'."]
    );
    assert_eq!(
        left_by(&b, &[delete(40)]),
        ["Still there, without the storey that they were on: #10 IfcWall 'Wall 10', #12 IfcDoor 'Door 10'."]
    );
    // What is deleted with its storey is not left behind, and an empty storey leaves nothing.
    assert!(left_by(&b, &[delete(41), delete(20)]).is_empty());
    let mut empty = Build::new(false);
    empty.product(10, "IFCWALL", Some("Wall"));
    empty.storey(40, &[10]);
    empty
        .line("#42=IFCBUILDINGSTOREY('0000000000000000000042',$,'Attic',$,$,#4,$,$,.ELEMENT.,3.);");
    assert!(left_by(&empty, &[delete(42)]).is_empty());
}

#[test]
fn a_part_that_was_on_the_storey_of_its_whole_is_named_once() {
    let mut b = Build::new(false);
    b.product(30, "IFCCURTAINWALL", Some("Front"));
    b.product(31, "IFCPLATE", None);
    b.aggregate(30, &[31]);
    b.storey(40, &[30]);
    let session = b.session();
    let row = |id: u64| session.row(id).expect("an element").storey;
    assert_eq!(
        row(31).as_deref(),
        Some("Level 40"),
        "the storey of its whole"
    );
    assert_eq!(
        left_by(&b, &[delete(30)]),
        ["Still there, without the element that it is a part of: #31 IfcPlate '-'."]
    );
}

#[test]
fn one_edit_says_everything_in_the_order_of_the_contract() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.door_in_wall(20);
    b.product(30, "IFCWALL", Some("Wall 30"));
    b.product(31, "IFCPLATE", None);
    b.aggregate(30, &[31]);
    b.door_in_wall(50);
    b.product(60, "IFCSLAB", Some("Floor"));
    b.storey(40, &[60]);
    // The ops come in another order: the sentences follow the contract, not the ops.
    let ops = [22, 51, 40, 30, 10].map(delete);
    assert_eq!(
        left_by(&b, &ops),
        [
            "Still there, without the element that it sat in: #12 IfcDoor 'Door 10'.",
            "Still there, without the element that it is a part of: #31 IfcPlate '-'.",
            "Still there, without the storey that it was on: #60 IfcSlab 'Floor'.",
            "Still there, without its opening: #52 IfcDoor 'Door 50' in #50 IfcWall 'Wall 50'.",
            "Still there, with nothing in it: the opening #21 in #20 IfcWall 'Wall 20'. Delete the opening too to close it.",
        ]
    );
}

#[test]
fn nothing_is_said_when_nothing_is_left_behind() {
    // A wall and its door; a door and its opening; a move and a rename; a wall without openings.
    let mut b = Build::new(false);
    b.door_in_wall(10);
    assert!(left_by(&b, &[delete(10), delete(12)]).is_empty());
    assert!(left_by(&b, &[delete(12), delete(11)]).is_empty());
    let rename = EditOp::SetName {
        id: 12,
        value: Some("Renamed".into()),
    };
    assert!(left_by(&b, &[move_by(10, [1.0, 0.0, 0.0]), rename]).is_empty());
    let mut plain = Build::new(false);
    plain.product(10, "IFCWALL", Some("Plain"));
    assert!(left_by(&plain, &[delete(10)]).is_empty());
}

#[test]
fn the_undo_of_a_delete_leaves_nothing_behind() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    let mut session = b.session();
    let before = session.belongings();
    session.apply(&[delete(10)]).expect("the wall is deleted");
    assert_eq!(session.left_behind(&before).len(), 1);
    session.undo().expect("there is an edit to undo");
    assert!(session.left_behind(&before).is_empty());
}

#[test]
fn a_second_door_in_an_opening_keeps_the_opening_filled() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.product(13, "IFCDOOR", Some("Door 13"));
    b.relation("IFCRELFILLSELEMENT", "#11,#13");
    assert!(left_by(&b, &[delete(12)]).is_empty());
    assert_eq!(
        left_by(&b, &[delete(12), delete(13)]),
        ["Still there, with nothing in it: the opening #11 in #10 IfcWall 'Wall 10'. Delete the opening too to close it."]
    );
}

#[test]
fn the_reply_of_edit_has_the_hints_and_no_key_without_them() {
    let mut b = Build::new(false);
    b.door_in_wall(10);
    b.product(20, "IFCWALL", Some("Plain"));
    let mut tools = PlumbTools::new(b.session());
    let value = reply(
        &mut tools,
        "edit",
        json!({"ops": [{"op": "delete", "id": 10}], "preview": false}),
    );
    assert_eq!(
        value["hints"],
        json!(["Still there, without the element that it sat in: #12 IfcDoor 'Door 10'."])
    );
    let value = reply(
        &mut tools,
        "edit",
        json!({"ops": [{"op": "delete", "id": 20}], "preview": false}),
    );
    assert!(value.get("hints").is_none(), "{value}");
}

#[test]
fn a_revit_file_read_only_in_part_says_so_last() {
    let bytes = std::fs::read(FIXTURE).expect("the fixture is read");
    let session = Session::from_bytes(&bytes[..CUT]).expect("the cut file is read");
    let mut tools = PlumbTools::new(session);
    let summary = reply(&mut tools, "query", json!({}));
    assert_eq!(summary["source"]["partial"], json!(true));
    // It is no family file that looks empty.
    assert_eq!(summary["elements"], json!(0));
    assert_eq!(
        hints_of(&summary),
        ["No building elements were read from this Revit file, because only a part of it could be read. The notes of its source say why."]
    );
    assert!(!summary["source"]["notes"]
        .as_array()
        .expect("notes")
        .is_empty());
    let found = reply(
        &mut tools,
        "query",
        json!({"filter": {"types": ["IfcWall"]}}),
    );
    assert_eq!(hints_of(&found).last().map(String::as_str), Some(PARTIAL));
    let report = reply(&mut tools, "clash", json!({"a": {"types": ["IfcWall"]}}));
    assert_eq!(hints_of(&report).last().map(String::as_str), Some(PARTIAL));
    // The saved file is an IFC file like any other: only this reply says that it is not whole.
    assert_eq!(hints_of(&saved(&mut tools, "partial")), [PARTIAL]);
}

/// The reply of a save into a file of its own, which is removed again.
fn saved(tools: &mut PlumbTools, name: &str) -> Value {
    let name = format!("plumb-behind-{name}-{}.ifc", std::process::id());
    let path = std::env::temp_dir().join(name);
    let answer = reply(tools, "edit", json!({"save": path}));
    std::fs::remove_file(&path).expect("the file was saved");
    answer
}

#[test]
fn a_whole_revit_file_and_an_ifc_file_have_no_partial_hint() {
    let bytes = std::fs::read(FIXTURE).expect("the fixture is read");
    let mut b = Build::new(false);
    b.door_in_wall(10);
    let filter = json!({"filter": {"types": ["IfcWall"]}});
    for session in [
        Session::from_bytes(&bytes).expect("the fixture is read"),
        b.session(),
    ] {
        let mut tools = PlumbTools::new(session);
        let found = reply(&mut tools, "query", filter.clone());
        assert!(
            !hints_of(&found).iter().any(|hint| hint == PARTIAL),
            "{found}"
        );
        let saved = saved(&mut tools, "whole");
        assert!(saved.get("hints").is_none(), "{saved}");
    }
}

#[test]
fn a_move_beyond_the_range_of_numbers_is_refused_and_changes_nothing() {
    // The model is in millimetres: a metre is 1000 units, so a move of 1e306 metres is 1e309
    // units, which no f64 holds.
    let mut b = Build::new(false);
    b.line("#90=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    b.line("#91=IFCUNITASSIGNMENT((#90));");
    b.product(10, "IFCWALL", Some("Wall 10"));
    let mut sane = b.session();
    sane.apply(&[move_by(10, [1.0, 0.0, 0.0])])
        .expect("a move of one metre is made");
    assert_eq!(sane.undo_depth(), 1);

    let mut session = b.session();
    let delta = [1.0e306, 0.0, 0.0];
    let Err(err) = session.apply(&[move_by(10, delta)]) else {
        panic!("the move is not refused");
    };
    assert_eq!(
        err.to_string(),
        format!("moving #10 by {delta:?} goes beyond the range of numbers")
    );
    assert_eq!(session.undo_depth(), 0);
    let path = std::env::temp_dir().join(format!("plumb-behind-range-{}.ifc", std::process::id()));
    session.save(&path).expect("the model is saved");
    let saved = std::fs::read(&path).expect("the saved file is read");
    let _ = std::fs::remove_file(&path);
    assert_eq!(saved, b.text().as_bytes());
}

#[test]
fn a_move_out_of_the_plane_of_a_2d_placement_is_refused() {
    let mut b = Build::new(true);
    b.product(10, "IFCWALL", Some("Flat"));
    let mut session = b.session();
    let Err(err) = session.apply(&[move_by(10, [0.0, 0.0, 1.0])]) else {
        panic!("the move is not refused");
    };
    // The text of the edit error's `Invalid`; its display adds "invalid edit: " in front.
    let CoreError::Edit(plumb_edit::EditError::Invalid(text)) = err else {
        panic!("not an invalid edit: {err}");
    };
    assert_eq!(
        text,
        "entity #10 has a 2D placement, so it can only move in the plane of that one; this move leads out of it"
    );
    assert_eq!(session.undo_depth(), 0);
    session
        .apply(&[move_by(10, [1.0, 0.0, 0.0])])
        .expect("a move in the plane is made");
    assert_eq!(session.undo_depth(), 1);
}
