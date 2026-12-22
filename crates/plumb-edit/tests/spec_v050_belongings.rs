//! Acceptance tests for `Move { delta }` (v0.5.0, plumb-edit). A product takes along what belongs
//! to it, wherever the file places that: openings and what fills them, parts, parts of parts,
//! projections, ports, coverings and what a storey contains, and a door or a window the opening
//! that it is in. Nothing else moves: placements that something else uses too are copied. A
//! placement is a location relative to the placement it names; without turned axes a position is
//! the sum of the locations along the chain of placements.

use plumb_edit::{Changeset, EditError, EditOp, Editor};
use plumb_step::{Entity, EntityId, StepFile};

const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
const FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";
const CONTAINED: &str = "IFCRELCONTAINEDINSPATIALSTRUCTURE";
const REFUSED: &str =
    "entity #10 has a 2D placement, so it can only move in the plane of that one; \
    this move leads out of it";

/// A model with an owner history (#2) and the given entities.
fn build(parts: &[String]) -> StepFile {
    let text = format!(
        "{HEADER}#2=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);\n{}{FOOTER}",
        parts.concat()
    );
    StepFile::parse(text.as_bytes()).expect("the model parses")
}

/// An entity `#id=kind(args)`. A `@` in the arguments is its GlobalId, made from its number.
fn ent(id: EntityId, kind: &str, args: &str) -> String {
    let global_id = format!("'{id:0>22}'");
    format!("#{id}={kind}({});\n", args.replacen('@', &global_id, 1))
}

/// A local placement `id` relative to `parent` ("$" for none), at `at`. Its axis is `id + 1` and
/// its point `id + 2`.
fn place(id: EntityId, parent: &str, at: [f64; 3]) -> String {
    let [x, y, z] = at;
    format!(
        "#{id}=IFCLOCALPLACEMENT({parent},#{a});\n#{a}=IFCAXIS2PLACEMENT3D(#{p},$,$);\n\
         #{p}=IFCCARTESIANPOINT(({x:.1},{y:.1},{z:.1}));\n",
        a = id + 1,
        p = id + 2,
    )
}

/// A 2D placement `id` whose point has the numbers `coords`. Its axis is `id + 1` and its point
/// `id + 2`.
fn place2d(id: EntityId, coords: &str) -> String {
    format!(
        "#{id}=IFCLOCALPLACEMENT($,#{a});\n#{a}=IFCAXIS2PLACEMENT2D(#{p},$);\n\
         #{p}=IFCCARTESIANPOINT(({coords}));\n",
        a = id + 1,
        p = id + 2,
    )
}

fn node(file: &StepFile, id: EntityId) -> &Entity {
    file.get(id).expect("the entity is in the file")
}

fn placement_of(file: &StepFile, product: EntityId) -> EntityId {
    node(file, product).ref_at(5).expect("a placement")
}

fn placements(file: &StepFile) -> usize {
    file.of_type("IFCLOCALPLACEMENT").len()
}

/// Where a placement is: its location plus the places of the placements it is relative to.
fn place_of(file: &StepFile, placement: EntityId) -> [f64; 3] {
    let entity = node(file, placement);
    let axis = node(file, entity.ref_at(1).expect("an axis"));
    let point = node(file, axis.ref_at(0).expect("a location"));
    let mut xyz = [0.0; 3];
    for (i, value) in point.list_at(0).expect("coordinates").iter().enumerate() {
        xyz[i] = value.as_f64().expect("a number");
    }
    match entity.ref_at(0) {
        Some(parent) => {
            let up = place_of(file, parent);
            [xyz[0] + up[0], xyz[1] + up[1], xyz[2] + up[2]]
        }
        None => xyz,
    }
}

fn at(file: &StepFile, product: EntityId) -> [f64; 3] {
    place_of(file, placement_of(file, product))
}

fn assert_at(file: &StepFile, product: EntityId, expected: [f64; 3]) {
    let actual = at(file, product);
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            (a - e).abs() < 1e-9,
            "#{product} is at {actual:?}, not {expected:?}"
        );
    }
}

fn move_by(ed: &mut Editor, id: EntityId, delta: [f64; 3]) -> Changeset {
    ed.apply(&[EditOp::Move { id, delta }])
        .expect("the move applies")
}

/// Walls #10 and #11 share #100 at (10, 20, 0). Opening #60 (in wall 10) is 1 along from #100,
/// and door #65 (filling #60) is 0.5 further along. Opening #70 (in wall 10) is placed by #100
/// itself. Opening #72 (in wall 11) is 1 up from #100, and pipe #80 is 4 up from it.
fn shared_walls() -> StepFile {
    build(&[
        place(100, "$", [10.0, 20.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W1',$,$,#100,$,$,$"),
        ent(11, "IFCWALL", "@,#2,'W2',$,$,#100,$,$,$"),
        place(110, "#100", [1.0, 0.0, 0.0]),
        ent(60, "IFCOPENINGELEMENT", "@,#2,'O1',$,$,#110,$,$"),
        ent(64, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#60"),
        place(120, "#110", [0.5, 0.0, 0.0]),
        ent(65, "IFCDOOR", "@,#2,'D',$,$,#120,$,$,$,$"),
        ent(84, "IFCRELFILLSELEMENT", "@,#2,$,$,#60,#65"),
        ent(70, "IFCOPENINGELEMENT", "@,#2,'O2',$,$,#100,$,$"),
        ent(71, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#70"),
        place(130, "#100", [0.0, 1.0, 0.0]),
        ent(72, "IFCOPENINGELEMENT", "@,#2,'OB',$,$,#130,$,$"),
        ent(74, "IFCRELVOIDSELEMENT", "@,#2,$,$,#11,#72"),
        place(140, "#100", [0.0, 0.0, 4.0]),
        ent(80, "IFCPIPESEGMENT", "@,#2,'Pipe',$,$,#140,$,$,$"),
    ])
}

/// Walls #10 and #11 share #100 at (10, 20, 0). Wall 10 aggregates column #200, which nests member
/// #230, and projects proxy #270. Wall 11 aggregates part #290.
fn wall_with_parts() -> StepFile {
    build(&[
        place(100, "$", [10.0, 20.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W1',$,$,#100,$,$,$"),
        ent(11, "IFCWALL", "@,#2,'W2',$,$,#100,$,$,$"),
        place(210, "#100", [1.0, 0.0, 0.0]),
        ent(200, "IFCCOLUMN", "@,#2,'C',$,$,#210,$,$"),
        place(240, "#210", [0.0, 1.0, 0.0]),
        ent(230, "IFCMEMBER", "@,#2,'M',$,$,#240,$,$"),
        place(280, "#100", [0.0, 0.0, 3.0]),
        ent(270, "IFCBUILDINGELEMENTPROXY", "@,#2,'Pr',$,$,#280,$,$,$"),
        place(295, "#100", [0.0, -1.0, 0.0]),
        ent(290, "IFCBUILDINGELEMENTPART", "@,#2,'Pt',$,$,#295,$,$,$"),
        ent(220, "IFCRELAGGREGATES", "@,#2,$,$,#10,(#200)"),
        ent(250, "IFCRELNESTS", "@,#2,$,$,#200,(#230)"),
        ent(260, "IFCRELPROJECTSELEMENT", "@,#2,$,$,#10,#270"),
        ent(221, "IFCRELAGGREGATES", "@,#2,$,$,#11,(#290)"),
    ])
}

/// Building #300 and storey #310 share #200 at (5, 0, 0). Storey #320 is at (0, 0, 3). Wall 330
/// (in storey 310) is 1 along from #200; wall 340 (in storey 320) is 2 along from #220.
fn building_and_storeys() -> StepFile {
    build(&[
        place(200, "$", [5.0, 0.0, 0.0]),
        ent(300, "IFCBUILDING", "@,#2,'B',$,$,#200,$,$,$,$"),
        ent(310, "IFCBUILDINGSTOREY", "@,#2,'L1',$,$,#200,$,$"),
        place(220, "$", [0.0, 0.0, 3.0]),
        ent(320, "IFCBUILDINGSTOREY", "@,#2,'L2',$,$,#220,$,$"),
        place(230, "#200", [1.0, 0.0, 0.0]),
        ent(330, "IFCWALL", "@,#2,'Wa',$,$,#230,$,$,$"),
        place(240, "#220", [0.0, 2.0, 0.0]),
        ent(340, "IFCWALL", "@,#2,'Wb',$,$,#240,$,$,$"),
        ent(350, CONTAINED, "@,#2,$,$,(#330),#310"),
        ent(360, CONTAINED, "@,#2,$,$,(#340),#320"),
    ])
}

/// Walls #10 and #11 share #100 at (10, 20, 0). Pipe #80 is placed by #110, which is 2 along from
/// #100. Column #200 (in wall 10) is placed by #120, which is 1 up from #110.
fn copy_between_shared_and_part() -> StepFile {
    build(&[
        place(100, "$", [10.0, 20.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W1',$,$,#100,$,$,$"),
        ent(11, "IFCWALL", "@,#2,'W2',$,$,#100,$,$,$"),
        place(110, "#100", [2.0, 0.0, 0.0]),
        ent(80, "IFCPIPESEGMENT", "@,#2,'E',$,$,#110,$,$,$"),
        place(120, "#110", [0.0, 1.0, 0.0]),
        ent(200, "IFCCOLUMN", "@,#2,'A',$,$,#120,$,$"),
        ent(220, "IFCRELAGGREGATES", "@,#2,$,$,#10,(#200)"),
    ])
}

/// Wall #10 alone on #100 at (10, 20, 0): opening #60 is 1 along from #100 and opening #70 is
/// placed by #100 itself.
fn lone_wall() -> StepFile {
    build(&[
        place(100, "$", [10.0, 20.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W3',$,$,#100,$,$,$"),
        place(110, "#100", [1.0, 0.0, 0.0]),
        ent(60, "IFCOPENINGELEMENT", "@,#2,'O',$,$,#110,$,$"),
        ent(64, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#60"),
        ent(70, "IFCOPENINGELEMENT", "@,#2,'O2',$,$,#100,$,$"),
        ent(71, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#70"),
    ])
}

/// Walls #10 and #11 share #100 at (10, 20, 0). Wall 10 aggregates column #200, which aggregates
/// wall 10 back. Column and member #230 nest each other. The column is 2 along from #100 and the
/// member is 1 up from the column.
fn circle() -> StepFile {
    build(&[
        place(100, "$", [10.0, 20.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W1',$,$,#100,$,$,$"),
        ent(11, "IFCWALL", "@,#2,'W2',$,$,#100,$,$,$"),
        place(110, "#100", [2.0, 0.0, 0.0]),
        ent(200, "IFCCOLUMN", "@,#2,'C',$,$,#110,$,$"),
        place(240, "#110", [0.0, 0.0, 1.0]),
        ent(230, "IFCMEMBER", "@,#2,'M',$,$,#240,$,$"),
        ent(220, "IFCRELAGGREGATES", "@,#2,$,$,#10,(#200)"),
        ent(221, "IFCRELAGGREGATES", "@,#2,$,$,#200,(#10)"),
        ent(222, "IFCRELNESTS", "@,#2,$,$,#200,(#230)"),
        ent(223, "IFCRELNESTS", "@,#2,$,$,#230,(#200)"),
    ])
}

#[test]
fn moving_one_of_two_walls_that_share_a_placement_leaves_the_other_where_it_was() {
    let mut ed = Editor::new(shared_walls());
    let before = placements(ed.file());
    move_by(&mut ed, 10, [5.0, -3.0, 2.0]);
    let after = ed.file();
    // Wall 10 gets one placement of its own, a copy of #100; nothing else is copied.
    assert_eq!(placements(after), before + 1);
    assert_eq!(placement_of(after, 11), 100);
    // Wall 10: (10, 20, 0) + (5, -3, 2) = (15, 17, 2). Opening #70 is placed by #100, so it moves
    // with the wall; opening #60 is 1 along and door #65 another 0.5 along.
    assert_at(after, 10, [15.0, 17.0, 2.0]);
    assert_at(after, 70, [15.0, 17.0, 2.0]);
    assert_at(after, 60, [16.0, 17.0, 2.0]);
    assert_at(after, 65, [16.5, 17.0, 2.0]);
    // Wall 11, its opening #72 and the pipe #80 stay where they were.
    assert_at(after, 11, [10.0, 20.0, 0.0]);
    assert_at(after, 72, [10.0, 21.0, 0.0]);
    assert_at(after, 80, [10.0, 20.0, 4.0]);
}

#[test]
fn parts_of_parts_and_projections_go_along_with_the_wall() {
    let mut ed = Editor::new(wall_with_parts());
    let before = placements(ed.file());
    let changes = move_by(&mut ed, 10, [2.0, 1.0, 0.5]);
    // Wall 10 is at (10, 20, 0) and moves to (12, 21, 0.5). Column 200 is 1 along from #100, the
    // member 1 along the column, and proxy 270 is 3 up: all move by the same delta.
    assert_eq!(placements(ed.file()), before + 1);
    assert_eq!(changes.added.len(), 3, "copy, point, axis");
    assert_at(ed.file(), 10, [12.0, 21.0, 0.5]);
    assert_at(ed.file(), 200, [13.0, 21.0, 0.5]);
    assert_at(ed.file(), 230, [13.0, 22.0, 0.5]);
    assert_at(ed.file(), 270, [12.0, 21.0, 3.5]);
    // Wall 11 and its part #290 stay where they were.
    assert_at(ed.file(), 11, [10.0, 20.0, 0.0]);
    assert_at(ed.file(), 290, [10.0, 19.0, 0.0]);
}

#[test]
fn moving_a_storey_takes_what_it_contains_and_not_what_another_storey_contains() {
    let mut ed = Editor::new(building_and_storeys());
    move_by(&mut ed, 310, [0.0, 4.0, 0.0]);
    let after = ed.file();
    // The building keeps #200 and stays put. Storey 310 moves with wall 330 in it.
    assert_eq!(placement_of(after, 300), 200);
    assert_at(after, 300, [5.0, 0.0, 0.0]);
    assert_at(after, 310, [5.0, 4.0, 0.0]);
    assert_at(after, 330, [6.0, 4.0, 0.0]);
    // Storey 320 and wall 340 in it stay where they were.
    assert_at(after, 320, [0.0, 0.0, 3.0]);
    assert_at(after, 340, [0.0, 2.0, 3.0]);
}

/// Building #300 with storey #310, which has the storey #320 as its part and no elevation of its
/// own, and storey #330. All stand on placement #200, and the wall #340 is in #330.
fn storeys_with(elevations: [&str; 3]) -> StepFile {
    let storey = |id: EntityId, elevation: &str| {
        let args = format!("@,#2,'L',$,$,#200,$,$,.ELEMENT.,{elevation}");
        ent(id, "IFCBUILDINGSTOREY", &args)
    };
    let [first, part, other] = elevations;
    build(&[
        place(200, "$", [0.0, 0.0, 0.0]),
        ent(300, "IFCBUILDING", "@,#2,'B',$,$,#200,$,$,$,3000.,$"),
        storey(310, first),
        storey(320, part),
        storey(330, other),
        ent(340, "IFCWALL", "@,#2,'W',$,$,#200,$,$,3000."),
        ent(350, "IFCRELAGGREGATES", "@,#2,$,$,#300,(#310,#330)"),
        ent(360, "IFCRELAGGREGATES", "@,#2,$,$,#310,(#320)"),
        ent(370, CONTAINED, "@,#2,$,$,(#340),#330"),
    ])
}

/// The elevations of the three storeys.
fn elevations(file: &StepFile) -> [Option<f64>; 3] {
    [310, 320, 330].map(|id| node(file, id).f64_at(9))
}

#[test]
fn a_storey_that_moves_up_has_a_higher_elevation() {
    let mut ed = Editor::new(storeys_with(["0.", "1500.", "3000"]));
    let before = ed.file().clone();
    let changes = move_by(&mut ed, 330, [10.0, 0.0, -250.0]);
    assert_eq!(
        elevations(ed.file()),
        [Some(0.0), Some(1500.0), Some(2750.0)]
    );
    assert!(changes.modified.contains(&330), "{changes:?}");
    // One that has another one as its part takes that along.
    let changes = move_by(&mut ed, 310, [0.0, 0.0, 100.0]);
    assert_eq!(
        elevations(ed.file()),
        [Some(100.0), Some(1600.0), Some(2750.0)]
    );
    assert_eq!(changes.modified, [310, 320]);
    // To the side, and up in a move of its own that is taken back.
    move_by(&mut ed, 310, [5.0, 5.0, 0.0]);
    assert_eq!(elevations(ed.file())[0], Some(100.0));
    while ed.undo().is_some() {}
    assert_eq!(*ed.file(), before);
}

#[test]
fn the_elevations_stay_when_the_building_or_a_wall_moves() {
    let mut ed = Editor::new(storeys_with(["0.", "1500.", "3000."]));
    move_by(&mut ed, 300, [0.0, 0.0, 500.0]);
    move_by(&mut ed, 340, [0.0, 0.0, 500.0]);
    assert_eq!(
        elevations(ed.file()),
        [Some(0.0), Some(1500.0), Some(3000.0)]
    );
    // The building's own argument 9 is a height too: that of its 0.00.
    assert_eq!(node(ed.file(), 300).f64_at(9), Some(3000.0));
}

#[test]
fn an_elevation_that_is_not_given_stays_so_and_one_beyond_all_numbers_is_refused() {
    let mut ed = Editor::new(storeys_with(["$", "7.", "1.7E308"]));
    move_by(&mut ed, 310, [0.0, 0.0, 1.0]);
    assert_eq!(elevations(ed.file()), [None, Some(8.0), Some(1.7e308)]);
    let before = ed.file().clone();
    let delta = [0.0, 0.0, 1.0e308];
    let error = ed.apply(&[EditOp::Move { id: 330, delta }]).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("invalid edit: moving #330 by {delta:?} goes beyond the range of numbers")
    );
    assert_eq!(*ed.file(), before);
}

#[test]
fn a_placement_between_the_shared_one_and_a_part_is_copied_when_another_element_uses_it() {
    let mut ed = Editor::new(copy_between_shared_and_part());
    let before = placements(ed.file());
    move_by(&mut ed, 10, [1.0, 1.0, 1.0]);
    let after = ed.file();
    // #100 is copied for wall 10 and #110 for the column: wall 11 and the pipe still use them.
    // #120 is used only by the column, so it is moved along and not copied.
    assert_eq!(placements(after), before + 2);
    // Wall 10: (10, 20, 0) + (1, 1, 1) = (11, 21, 1). Column 200: (12, 21, 0) + (1, 1, 1).
    assert_at(after, 10, [11.0, 21.0, 1.0]);
    assert_at(after, 200, [13.0, 22.0, 1.0]);
    // The pipe keeps #110 and stays at (12, 20, 0); wall 11 stays at (10, 20, 0).
    assert_eq!(placement_of(after, 80), 110);
    assert_at(after, 80, [12.0, 20.0, 0.0]);
    assert_at(after, 11, [10.0, 20.0, 0.0]);
}

#[test]
fn no_copy_is_made_when_every_product_on_the_placement_belongs_to_the_moved_wall() {
    let mut ed = Editor::new(lone_wall());
    let before = placements(ed.file());
    let changes = move_by(&mut ed, 10, [2.0, 0.0, 0.0]);
    assert_eq!(placements(ed.file()), before);
    // Only the new point and axis are added; #100 is changed in place.
    assert_eq!(changes.added.len(), 2, "only a point and an axis are new");
    assert_eq!(changes.modified, vec![100]);
    assert_eq!(placement_of(ed.file(), 10), 100);
    // Wall (10, 20, 0) + (2, 0, 0); opening #70 is on #100; opening #60 is 1 along from it.
    assert_at(ed.file(), 10, [12.0, 20.0, 0.0]);
    assert_at(ed.file(), 70, [12.0, 20.0, 0.0]);
    assert_at(ed.file(), 60, [13.0, 20.0, 0.0]);
}

#[test]
fn relations_in_a_circle_do_not_hang_the_move() {
    let mut ed = Editor::new(circle());
    move_by(&mut ed, 10, [1.0, 0.0, 0.0]);
    // Wall 10 (10, 20, 0) and column 200 (12, 20, 0) move by (1, 0, 0); the member, 1 up from the
    // column, moves with them. Wall 11 stays.
    assert_at(ed.file(), 10, [11.0, 20.0, 0.0]);
    assert_at(ed.file(), 200, [13.0, 20.0, 0.0]);
    assert_at(ed.file(), 230, [13.0, 20.0, 1.0]);
    assert_at(ed.file(), 11, [10.0, 20.0, 0.0]);
}

#[test]
fn undo_gives_the_file_back_exactly_and_redo_moves_the_wall_again() {
    let mut ed = Editor::new(shared_walls());
    let before = ed.file().clone();
    move_by(&mut ed, 10, [5.0, -3.0, 2.0]);
    let after = ed.file().clone();
    assert!(ed.undo().is_some(), "there is a move to undo");
    assert_eq!(ed.file(), &before);
    assert!(ed.redo().is_some(), "there is a move to redo");
    assert_eq!(ed.file(), &after);
}

#[test]
fn a_second_move_makes_no_second_copy_and_the_other_wall_can_be_moved_too() {
    let mut ed = Editor::new(shared_walls());
    move_by(&mut ed, 10, [5.0, -3.0, 2.0]);
    let before = placements(ed.file());
    let changes = move_by(&mut ed, 10, [1.0, 0.0, 0.0]);
    assert_eq!(placements(ed.file()), before);
    assert_eq!(changes.added.len(), 2, "only a point and an axis are new");
    // Wall 10: (15, 17, 2) + (1, 0, 0).
    assert_at(ed.file(), 10, [16.0, 17.0, 2.0]);
    // Wall 11 moves to (10, 20, 0) + (-1, 1, 0) = (9, 21, 0), and its opening #72 with it.
    // Wall 10 stays.
    move_by(&mut ed, 11, [-1.0, 1.0, 0.0]);
    assert_at(ed.file(), 11, [9.0, 21.0, 0.0]);
    assert_at(ed.file(), 72, [9.0, 22.0, 0.0]);
    assert_at(ed.file(), 10, [16.0, 17.0, 2.0]);
}

#[test]
fn the_second_wall_can_be_the_one_that_moves_first() {
    let mut ed = Editor::new(shared_walls());
    let before = placements(ed.file());
    move_by(&mut ed, 11, [1.0, 2.0, 0.0]);
    move_by(&mut ed, 10, [-5.0, 0.0, 0.0]);
    assert_eq!(placements(ed.file()), before + 2);
    // Wall 11: (10, 20, 0) + (1, 2, 0) = (11, 22, 0); its opening #72 is 1 up from #100.
    assert_at(ed.file(), 11, [11.0, 22.0, 0.0]);
    assert_at(ed.file(), 72, [11.0, 23.0, 0.0]);
    // Wall 10: (10, 20, 0) + (-5, 0, 0) = (5, 20, 0). Opening #70 moves with it, opening #60 is 1
    // along and door #65 another 0.5 along.
    assert_at(ed.file(), 10, [5.0, 20.0, 0.0]);
    assert_at(ed.file(), 70, [5.0, 20.0, 0.0]);
    assert_at(ed.file(), 60, [6.0, 20.0, 0.0]);
    assert_at(ed.file(), 65, [6.5, 20.0, 0.0]);
    // The pipe still uses #100 and stays at (10, 20, 4).
    assert_at(ed.file(), 80, [10.0, 20.0, 4.0]);
}

#[test]
fn a_2d_placement_moves_in_its_plane_and_is_refused_out_of_it() {
    // A point with two numbers, or a malformed third one: the axis is 2D either way.
    for coords in ["5.,6.", "5.,6.,7."] {
        let wall = ent(10, "IFCWALL", "@,#2,'W',$,$,#100,$,$,$");
        let mut ed = Editor::new(build(&[place2d(100, coords), wall]));
        let before = ed.file().clone();
        let out = EditOp::Move {
            id: 10,
            delta: [1.0, 2.0, 1.0],
        };
        match ed.apply(&[out]).err() {
            Some(EditError::Invalid(text)) => assert_eq!(text, REFUSED),
            _ => panic!("a move out of the plane must be refused as Invalid"),
        }
        assert_eq!(ed.file(), &before, "a refused move changes nothing");
        assert_eq!(ed.undo_len(), 0, "a refused move is not journaled");
        move_by(&mut ed, 10, [1.0, 2.0, 0.0]);
        assert_at(ed.file(), 10, [6.0, 8.0, 0.0]);
    }
}

#[test]
fn what_only_hangs_from_the_placement_of_the_moved_wall_stays_whoever_moved_before() {
    // Pipe #80 is placed relative to #100, but belongs to neither wall. After wall 10 has moved
    // away, wall 11 is the only product placed by #100.
    let mut ed = Editor::new(shared_walls());
    move_by(&mut ed, 10, [5.0, -3.0, 2.0]);
    move_by(&mut ed, 11, [-1.0, 1.0, 0.0]);
    assert_at(ed.file(), 11, [9.0, 21.0, 0.0]);
    assert_at(ed.file(), 72, [9.0, 22.0, 0.0]);
    assert_at(ed.file(), 80, [10.0, 20.0, 4.0]);
}

/// Wall #10 at (10, 20, 0). The opening #60 in it and the door #65 in that are placed relative to
/// the storey #300 at (1, 2, 3), as files made from Revit models have it: at (11, 20, 0) and
/// (11.5, 20, 0). Window #66 fills the opening too when `twice` is set.
fn placed_by_the_storey(twice: bool) -> StepFile {
    let window = ent(66, "IFCWINDOW", "@,#2,'F',$,$,#150,$,$,$,$");
    let filled = ent(85, "IFCRELFILLSELEMENT", "@,#2,$,$,#60,#66");
    build(&[
        place(200, "$", [1.0, 2.0, 3.0]),
        ent(300, "IFCBUILDINGSTOREY", "@,#2,'L1',$,$,#200,$,$"),
        place(100, "#200", [9.0, 18.0, -3.0]),
        ent(10, "IFCWALL", "@,#2,'W1',$,$,#100,$,$,$"),
        place(110, "#200", [10.0, 18.0, -3.0]),
        ent(60, "IFCOPENINGELEMENT", "@,#2,'O1',$,$,#110,$,$"),
        ent(64, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#60"),
        place(120, "#200", [10.5, 18.0, -3.0]),
        ent(65, "IFCDOOR", "@,#2,'D',$,$,#120,$,$,$,$"),
        ent(84, "IFCRELFILLSELEMENT", "@,#2,$,$,#60,#65"),
        place(150, "#200", [10.7, 18.0, -3.0]),
        if twice { window + &filled } else { window },
    ])
}

#[test]
fn an_opening_and_its_door_go_along_with_the_wall_when_the_storey_places_them() {
    let mut ed = Editor::new(placed_by_the_storey(false));
    let before = placements(ed.file());
    let changes = move_by(&mut ed, 10, [1.0, -2.0, 0.5]);
    assert_at(ed.file(), 10, [11.0, 18.0, 0.5]);
    assert_at(ed.file(), 60, [12.0, 18.0, 0.5]);
    assert_at(ed.file(), 65, [12.5, 18.0, 0.5]);
    // The storey and the window, which is in no opening, stay.
    assert_at(ed.file(), 300, [1.0, 2.0, 3.0]);
    assert_at(ed.file(), 66, [11.7, 20.0, 0.0]);
    // Each of the three has a point and an axis of its own; no placement is copied.
    assert_eq!(placements(ed.file()), before);
    assert_eq!(changes.added.len(), 6);
    assert_eq!(changes.modified, vec![100, 110, 120]);
}

#[test]
fn a_door_takes_the_opening_along_that_only_it_is_in() {
    let mut ed = Editor::new(placed_by_the_storey(false));
    move_by(&mut ed, 65, [0.25, 0.0, 0.0]);
    assert_at(ed.file(), 65, [11.75, 20.0, 0.0]);
    assert_at(ed.file(), 60, [11.25, 20.0, 0.0]);
    assert_at(ed.file(), 10, [10.0, 20.0, 0.0]);
    // The window is in the opening too, and it stays; so the opening does.
    let mut ed = Editor::new(placed_by_the_storey(true));
    move_by(&mut ed, 65, [0.25, 0.0, 0.0]);
    assert_at(ed.file(), 65, [11.75, 20.0, 0.0]);
    assert_at(ed.file(), 60, [11.0, 20.0, 0.0]);
    assert_at(ed.file(), 66, [11.7, 20.0, 0.0]);
    // The wall takes all of them.
    move_by(&mut ed, 10, [0.0, 0.0, 1.0]);
    assert_at(ed.file(), 10, [10.0, 20.0, 1.0]);
    assert_at(ed.file(), 60, [11.0, 20.0, 1.0]);
    assert_at(ed.file(), 65, [11.75, 20.0, 1.0]);
    assert_at(ed.file(), 66, [11.7, 20.0, 1.0]);
}

#[test]
fn a_door_that_is_placed_relative_to_its_opening_moves_once() {
    // In `shared_walls` door #65 is 0.5 along from opening #60, which is 1 along from the walls.
    let mut ed = Editor::new(shared_walls());
    let before = placements(ed.file());
    let changes = move_by(&mut ed, 65, [0.0, 0.0, 2.0]);
    assert_at(ed.file(), 65, [11.5, 20.0, 2.0]);
    assert_at(ed.file(), 60, [11.0, 20.0, 2.0]);
    assert_at(ed.file(), 10, [10.0, 20.0, 0.0]);
    // The placement of the opening is moved, and that of the door hangs from it.
    assert_eq!(placements(ed.file()), before);
    assert_eq!(changes.modified, vec![110]);
}

#[test]
fn the_ports_and_the_covering_of_a_pipe_go_along() {
    let mut ed = Editor::new(build(&[
        place(100, "$", [1.0, 0.0, 0.0]),
        ent(10, "IFCPIPESEGMENT", "@,#2,'P',$,$,#100,$,$,$"),
        place(110, "$", [2.0, 0.0, 0.0]),
        ent(20, "IFCDISTRIBUTIONPORT", "@,#2,'In',$,$,#110,$,$,$,$"),
        ent(21, "IFCRELCONNECTSPORTTOELEMENT", "@,#2,$,$,#20,#10"),
        place(120, "$", [3.0, 0.0, 0.0]),
        ent(30, "IFCCOVERING", "@,#2,'I',$,$,#120,$,$,$"),
        ent(31, "IFCRELCOVERSBLDGELEMENTS", "@,#2,$,$,#10,(#30)"),
        place(130, "$", [4.0, 0.0, 0.0]),
        ent(40, "IFCPIPESEGMENT", "@,#2,'Q',$,$,#130,$,$,$"),
        ent(41, "IFCRELCONNECTSELEMENTS", "@,#2,$,$,$,#10,#40"),
    ]));
    move_by(&mut ed, 10, [0.0, 5.0, 0.0]);
    assert_at(ed.file(), 10, [1.0, 5.0, 0.0]);
    assert_at(ed.file(), 20, [2.0, 5.0, 0.0]);
    assert_at(ed.file(), 30, [3.0, 5.0, 0.0]);
    // A pipe that it is connected with does not belong to it.
    assert_at(ed.file(), 40, [4.0, 0.0, 0.0]);
}

#[test]
fn what_is_placed_along_other_axes_moves_the_same_way_in_the_model() {
    // Placement #200 is turned by 90 degrees about z: its x axis is the y axis of the model and its
    // y axis the x axis backwards. The wall hangs from it, its opening does not.
    let mut ed = Editor::new(build(&[
        "#200=IFCLOCALPLACEMENT($,#201);\n#201=IFCAXIS2PLACEMENT3D(#202,#203,#204);\n".into(),
        "#202=IFCCARTESIANPOINT((0.,0.,0.));\n#203=IFCDIRECTION((0.,0.,1.));\n".into(),
        "#204=IFCDIRECTION((0.,1.,0.));\n".into(),
        place(100, "#200", [3.0, 0.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W',$,$,#100,$,$,$"),
        place(110, "$", [0.0, 4.0, 0.0]),
        ent(60, "IFCOPENINGELEMENT", "@,#2,'O',$,$,#110,$,$"),
        ent(64, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#60"),
    ]));
    // (1, 0, 2) along the axes that the wall hangs from is (0, 1, 2) in the model.
    move_by(&mut ed, 10, [1.0, 0.0, 2.0]);
    let location = |product| {
        let placement = node(ed.file(), placement_of(ed.file(), product));
        let axis = node(ed.file(), placement.ref_at(1).expect("an axis"));
        let point = node(ed.file(), axis.ref_at(0).expect("a location"));
        let numbers = point.list_at(0).expect("coordinates").iter();
        numbers.map(|v| v.as_f64()).collect::<Vec<_>>()
    };
    assert_eq!(location(10), [Some(4.0), Some(0.0), Some(2.0)]);
    assert_eq!(location(60), [Some(0.0), Some(5.0), Some(2.0)]);
}

#[test]
fn a_part_that_cannot_go_along_out_of_its_plane_refuses_the_move() {
    let mut ed = Editor::new(build(&[
        place(100, "$", [1.0, 0.0, 0.0]),
        ent(10, "IFCWALL", "@,#2,'W',$,$,#100,$,$,$"),
        place2d(110, "2.,0."),
        ent(60, "IFCOPENINGELEMENT", "@,#2,'O',$,$,#110,$,$"),
        ent(64, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#60"),
        ent(61, "IFCOPENINGELEMENT", "@,#2,'O',$,$,$,$,$"),
        ent(65, "IFCRELVOIDSELEMENT", "@,#2,$,$,#10,#61"),
    ]));
    let before = ed.file().clone();
    let up = EditOp::Move {
        id: 10,
        delta: [0.0, 0.0, 1.0],
    };
    match ed.apply(&[up]).err() {
        Some(EditError::Invalid(text)) => assert_eq!(text, REFUSED.replace("#10", "#60")),
        _ => panic!("the opening cannot go along"),
    }
    assert_eq!(ed.file(), &before);
    // In the plane it can; opening #61, which has no placement at all, is left alone.
    move_by(&mut ed, 10, [0.0, 3.0, 0.0]);
    assert_at(ed.file(), 10, [1.0, 3.0, 0.0]);
    assert_at(ed.file(), 60, [2.0, 3.0, 0.0]);
}

#[test]
fn a_batch_of_moves_and_deletes_does_what_they_do_one_after_the_other() {
    let go = |id, delta| EditOp::Move { id, delta };
    let ops = [
        go(10, [1.0, 0.0, 0.0]),
        go(11, [0.0, 1.0, 0.0]),
        go(10, [0.0, 0.0, 5.0]),
        // Door #65 goes; its opening #60 stays, and still belongs to wall 10.
        EditOp::Delete { id: 65 },
        go(10, [0.5, 0.0, 0.0]),
        // Opening #72 goes, so that only the pipe hangs from the first placement.
        EditOp::Delete { id: 72 },
        go(11, [0.0, 0.0, -1.0]),
        go(80, [0.0, 2.0, 0.0]),
    ];
    let mut together = Editor::new(shared_walls());
    together.apply(&ops).expect("the batch applies");
    let mut alone = Editor::new(shared_walls());
    for op in &ops {
        alone
            .apply(std::slice::from_ref(op))
            .expect("the operation applies");
    }
    for ed in [&together, &alone] {
        // Wall 10 with its openings: (1.5, 0, 5) further. Wall 11: (0, 1, -1) further.
        assert_at(ed.file(), 10, [11.5, 20.0, 5.0]);
        assert_at(ed.file(), 60, [12.5, 20.0, 5.0]);
        assert_at(ed.file(), 70, [11.5, 20.0, 5.0]);
        assert_at(ed.file(), 11, [10.0, 21.0, -1.0]);
        assert_at(ed.file(), 80, [10.0, 22.0, 4.0]);
        assert!(ed.file().get(65).is_none() && ed.file().get(72).is_none());
    }
    // Neither has made a placement that the other did not need.
    assert_eq!(placements(together.file()), placements(alone.file()));
    let before = shared_walls();
    assert!(together.undo().is_some());
    assert_eq!(together.file(), &before);
}

#[test]
fn a_placement_that_only_one_wall_is_left_with_is_not_copied_again() {
    // Walls 10 and 11 share #100. The first that moves gets a copy, the other has the old one for
    // itself then, also when both move in one transaction.
    let mut ed = Editor::new(wall_with_parts());
    let before = placements(ed.file());
    let go = |id, delta| EditOp::Move { id, delta };
    ed.apply(&[go(10, [1.0, 0.0, 0.0]), go(11, [0.0, 1.0, 0.0])])
        .expect("both move");
    assert_eq!(placements(ed.file()), before + 1);
    assert_at(ed.file(), 10, [11.0, 20.0, 0.0]);
    assert_at(ed.file(), 200, [12.0, 20.0, 0.0]);
    assert_at(ed.file(), 11, [10.0, 21.0, 0.0]);
    assert_at(ed.file(), 290, [10.0, 20.0, 0.0]);
}
