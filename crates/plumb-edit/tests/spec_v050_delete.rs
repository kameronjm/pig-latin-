//! Acceptance tests for `delete` removing what only the deleted product used (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-edit). Each statement of the contract has a test that fails
//! without the change. Models are small text written here.

use plumb_edit::{Changeset, EditError, EditOp, Editor};
use plumb_step::{EntityId, StepFile};

/// An opening in the wall #10 of `wall()`, with a door in it that is placed relative to it.
const DOOR_IN_WALL: &str =
    "#60=IFCOPENINGELEMENT('0000000000000000000060',#2,'O',$,$,#61,$,$,$);\n\
#61=IFCLOCALPLACEMENT(#20,#62);\n\
#62=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
#63=IFCCARTESIANPOINT((0.,0.,0.));\n\
#64=IFCRELVOIDSELEMENT('0000000000000000000064',#2,$,$,#10,#60);\n\
#65=IFCDOOR('0000000000000000000065',#2,'D',$,$,#66,$,$,$,$,$,$,$,$);\n\
#66=IFCLOCALPLACEMENT(#61,#67);\n\
#67=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
#68=IFCRELFILLSELEMENT('0000000000000000000068',#2,$,$,#60,#65);\n";

const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
const FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

fn file(data: &str) -> StepFile {
    let text = format!("{HEADER}{data}{FOOTER}");
    StepFile::parse(text.as_bytes()).expect("the model parses")
}

/// The project, its owner history, a geometric context and the units. The project refers to all
/// of them, so none is removable by an orphan rule unless a test changes the project.
fn base() -> &'static str {
    "#1=IFCPROJECT('0000000000000000000001',#2,'P',$,$,$,$,(#90),#91);\n\
#2=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);\n\
#90=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#92,$);\n\
#91=IFCUNITASSIGNMENT(());\n\
#92=IFCAXIS2PLACEMENT3D(#93,$,$);\n\
#93=IFCCARTESIANPOINT((0.,0.,0.));\n"
}

/// Wall #10 with the placement chain #20 > #21 > #22 and the shape #30 > #31 > extrusion #32
/// (profile #33 placed by #35 > #39, extrusion position #34 > #38, direction #37).
fn wall() -> &'static str {
    "#10=IFCWALL('0000000000000000000010',#2,'W',$,$,#20,#30,$,$);\n\
#20=IFCLOCALPLACEMENT($,#21);\n\
#21=IFCAXIS2PLACEMENT3D(#22,$,$);\n\
#22=IFCCARTESIANPOINT((1.,2.,3.));\n\
#30=IFCPRODUCTDEFINITIONSHAPE($,$,(#31));\n\
#31=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));\n\
#32=IFCEXTRUDEDAREASOLID(#33,#34,#37,2.);\n\
#33=IFCRECTANGLEPROFILEDEF(.AREA.,$,#35,1.,2.);\n\
#34=IFCAXIS2PLACEMENT3D(#38,$,$);\n\
#35=IFCAXIS2PLACEMENT2D(#39,$);\n\
#37=IFCDIRECTION((0.,0.,1.));\n\
#38=IFCCARTESIANPOINT((0.,0.,0.));\n\
#39=IFCCARTESIANPOINT((0.,0.,0.));\n"
}

/// Every id that the wall's chain removes when the wall alone is deleted.
const WALL_CHAIN: [EntityId; 13] = [10, 20, 21, 22, 30, 31, 32, 33, 34, 35, 37, 38, 39];

/// A slab #50 with no placement and no representation: an element that uses nothing of the wall.
fn bare_slab() -> &'static str {
    "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,$,$,$,$);\n"
}

fn model(parts: &[&str]) -> String {
    let mut text = base().to_string();
    for part in parts {
        text.push_str(part);
    }
    text
}

fn del(id: EntityId) -> EditOp {
    EditOp::Delete { id }
}

fn removed_only(ids: &[EntityId]) -> Changeset {
    Changeset {
        added: vec![],
        modified: vec![],
        removed: ids.to_vec(),
    }
}

/// Every reference from an entity to an id that is not in the file.
fn dangling(file: &StepFile) -> Vec<(EntityId, EntityId)> {
    file.iter()
        .flat_map(|entity| {
            entity
                .refs()
                .into_iter()
                .filter(|r| !file.contains(*r))
                .map(move |r| (entity.id, r))
        })
        .collect()
}

fn delete_in(text: &str, id: EntityId) -> (Editor, Changeset) {
    let mut ed = Editor::new(file(text));
    let changes = ed.apply(&[del(id)]).expect("delete succeeds");
    (ed, changes)
}

#[test]
fn delete_removes_the_placement_and_representation_only_the_element_used() {
    let (ed, changes) = delete_in(&model(&[wall()]), 10);
    assert_eq!(changes, removed_only(&WALL_CHAIN));
    assert!(dangling(ed.file()).is_empty());
    // The context, the units and the owner history are the project's: they stay.
    assert!(ed.file().contains(90) && ed.file().contains(91) && ed.file().contains(92));
}

#[test]
fn delete_keeps_a_placement_that_another_element_uses() {
    let slab = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,#20,$,$,$);\n";
    let (ed, changes) = delete_in(&model(&[wall(), slab]), 10);
    assert!(ed.file().contains(20) && ed.file().contains(21) && ed.file().contains(22));
    assert_eq!(
        changes,
        removed_only(&[10, 30, 31, 32, 33, 34, 35, 37, 38, 39])
    );
}

#[test]
fn delete_keeps_a_placement_that_another_placement_is_relative_to() {
    let child = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,#51,$,$,$);\n\
#51=IFCLOCALPLACEMENT(#20,#52);\n\
#52=IFCAXIS2PLACEMENT3D(#53,$,$);\n\
#53=IFCCARTESIANPOINT((5.,0.,0.));\n";
    let (ed, changes) = delete_in(&model(&[wall(), child]), 10);
    assert!(
        ed.file().contains(20),
        "the child placement is relative to #20"
    );
    assert!(ed.file().contains(21) && ed.file().contains(22));
    assert!(ed.file().contains(51) && ed.file().contains(53));
    assert_eq!(
        changes,
        removed_only(&[10, 30, 31, 32, 33, 34, 35, 37, 38, 39])
    );
}

#[test]
fn delete_keeps_a_representation_map_that_a_type_uses() {
    let type_object =
        "#80=IFCWALLTYPE('0000000000000000000080',#2,'WT',$,$,$,(#81),$,$,.STANDARD.);\n\
#81=IFCREPRESENTATIONMAP(#34,#31);\n";
    let (ed, changes) = delete_in(&model(&[wall(), type_object]), 10);
    // The shape #31 and what it uses are the type's map: only the wall's own placement and PDS go.
    assert!(ed.file().contains(31) && ed.file().contains(32) && ed.file().contains(34));
    assert_eq!(changes, removed_only(&[10, 20, 21, 22, 30]));
}

#[test]
fn delete_keeps_a_profile_and_extrusion_used_by_another_element() {
    let slab = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,$,#70,$,$);\n\
#70=IFCPRODUCTDEFINITIONSHAPE($,$,(#71));\n\
#71=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#72));\n\
#72=IFCEXTRUDEDAREASOLID(#33,#34,#37,1.);\n";
    let (ed, changes) = delete_in(&model(&[wall(), slab]), 10);
    for kept in [33, 34, 35, 37, 38, 39] {
        assert!(ed.file().contains(kept), "#{kept} is used by #72");
    }
    assert_eq!(changes, removed_only(&[10, 20, 21, 22, 30, 31, 32]));
}

#[test]
fn delete_removes_a_loop_of_entities_that_only_the_element_used() {
    // The shape's items hold a loop #100 <-> #101 that refers to the extrusion #32.
    let looped = wall().replace(
        "#31=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));",
        "#31=IFCSHAPEREPRESENTATION(#90,'Body','Clipping',(#100));",
    ) + "#100=IFCBOOLEANRESULT(.DIFFERENCE.,#101,#32);\n\
#101=IFCBOOLEANRESULT(.UNION.,#100,#32);\n";
    let (ed, changes) = delete_in(&model(&[looped.as_str()]), 10);
    assert!(dangling(ed.file()).is_empty());
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([100, 101]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn delete_keeps_a_loop_that_a_rooted_entity_refers_to() {
    let looped = wall().replace(
        "#31=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));",
        "#31=IFCSHAPEREPRESENTATION(#90,'Body','Clipping',(#100));",
    ) + "#100=IFCBOOLEANRESULT(.DIFFERENCE.,#101,#32);\n\
#101=IFCBOOLEANRESULT(.UNION.,#100,#32);\n\
#120=IFCANNOTATION('0000000000000000000120',$,'A',$,$,$,#101,$);\n";
    let (ed, changes) = delete_in(&model(&[looped.as_str()]), 10);
    assert!(ed.file().contains(100) && ed.file().contains(101) && ed.file().contains(32));
    assert_eq!(changes, removed_only(&[10, 20, 21, 22, 30, 31]));
}

#[test]
fn delete_removes_a_styled_item_whose_item_went_and_the_style_only_it_used() {
    let styled = "#40=IFCSTYLEDITEM(#32,(#41),$);\n\
#41=IFCPRESENTATIONSTYLEASSIGNMENT((#42));\n\
#42=IFCSURFACESTYLE('Red',.BOTH.,(#43));\n\
#43=IFCCOLOURRGB($,1.,0.,0.);\n";
    let (ed, changes) = delete_in(&model(&[wall(), styled]), 10);
    // No styled item is left pointing at a missing entity, and its style is not left without a purpose.
    assert!(dangling(ed.file()).is_empty());
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([40, 41, 42, 43]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn delete_keeps_a_style_that_another_styled_item_uses() {
    // #44 has no item: it applies the style on its own, so #41 keeps a purpose.
    let styled = "#40=IFCSTYLEDITEM(#32,(#41),$);\n\
#41=IFCPRESENTATIONSTYLEASSIGNMENT((#42));\n\
#42=IFCSURFACESTYLE('Red',.BOTH.,(#43));\n\
#43=IFCCOLOURRGB($,1.,0.,0.);\n\
#44=IFCSTYLEDITEM($,(#41),'Other');\n";
    let (ed, changes) = delete_in(&model(&[wall(), styled]), 10);
    assert!(ed.file().contains(41) && ed.file().contains(42) && ed.file().contains(43));
    assert!(ed.file().contains(44));
    let mut expected = WALL_CHAIN.to_vec();
    expected.push(40);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn a_presentation_layer_loses_what_is_removed_and_goes_when_nothing_is_left() {
    // Both items of the layer belong to the wall alone: IFC does not allow an empty layer.
    let layer = "#50=IFCPRESENTATIONLAYERASSIGNMENT('A-WALL',$,(#32,#33),$);\n";
    let (ed, changes) = delete_in(&model(&[wall(), layer]), 10);
    assert!(ed.file().get(50).is_none());
    assert!(changes.removed.contains(&50), "{:?}", changes.removed);
    // A layer that lists something else too stays, with that.
    let layer = "#50=IFCPRESENTATIONLAYERASSIGNMENT('A-WALL',$,(#32,#60,#33),$);\n\
                 #60=IFCGEOMETRICSET((#61));\n#61=IFCCARTESIANPOINT((9.,9.,9.));\n";
    let (ed, changes) = delete_in(&model(&[wall(), layer]), 10);
    let left = ed.file().get(50).expect("the layer stays");
    assert_eq!(left.refs(), [60]);
    assert!(changes.modified.contains(&50), "{:?}", changes.modified);
    assert!(ed.file().get(60).is_some() && ed.file().get(61).is_some());
}

#[test]
fn an_opening_goes_with_its_wall_and_the_door_in_it_stays() {
    let opening = "#60=IFCOPENINGELEMENT('0000000000000000000060',#2,'O',$,$,#61,$,$,$);\n\
#61=IFCLOCALPLACEMENT(#20,#62);\n\
#62=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
#63=IFCCARTESIANPOINT((0.,0.,0.));\n\
#70=IFCDOOR('0000000000000000000070',#2,'D',$,$,#71,$,$,$,$,$,$,$);\n\
#71=IFCLOCALPLACEMENT($,#72);\n\
#72=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
#80=IFCRELVOIDSELEMENT('0000000000000000000080',#2,$,$,#10,#60);\n\
#81=IFCRELFILLSELEMENT('0000000000000000000081',#2,$,$,#60,#70);\n";
    let (ed, changes) = delete_in(&model(&[wall(), opening]), 10);
    // IFC has no opening without its element, and nothing fills an opening that is gone; the door
    // is an element of its own. #63 is a point of the door's placement too.
    assert!(ed.file().contains(70) && ed.file().contains(71) && ed.file().contains(63));
    assert!(dangling(ed.file()).is_empty());
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([60, 61, 62, 80, 81]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn a_placement_that_the_door_is_relative_to_stays_when_its_opening_goes() {
    let (ed, changes) = delete_in(&model(&[wall(), DOOR_IN_WALL]), 10);
    // The door's placement is relative to the opening's, and that to the wall's.
    for kept in [20, 21, 22, 61, 62, 63, 65, 66, 67] {
        assert!(ed.file().contains(kept), "#{kept}");
    }
    assert!(dangling(ed.file()).is_empty());
    assert_eq!(
        changes,
        removed_only(&[10, 30, 31, 32, 33, 34, 35, 37, 38, 39, 60, 64, 68])
    );
}

#[test]
fn an_opening_that_two_walls_name_stays_with_the_other() {
    // IFC forbids it, but files are not always right.
    let both = "#60=IFCOPENINGELEMENT('0000000000000000000060',#2,'O',$,$,$,$,$,$);\n\
#64=IFCRELVOIDSELEMENT('0000000000000000000064',#2,$,$,#10,#60);\n\
#65=IFCWALL('0000000000000000000065',#2,'W2',$,$,$,$,$,$);\n\
#66=IFCRELVOIDSELEMENT('0000000000000000000066',#2,$,$,#65,#60);\n";
    let (ed, changes) = delete_in(&model(&[wall(), both]), 10);
    assert!(ed.file().contains(60) && ed.file().contains(66));
    let mut expected = WALL_CHAIN.to_vec();
    expected.push(64);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn deleting_an_opening_leaves_its_wall_and_its_door() {
    let (ed, changes) = delete_in(&model(&[wall(), DOOR_IN_WALL]), 60);
    assert!(ed.file().contains(10) && ed.file().contains(65) && ed.file().contains(61));
    assert!(dangling(ed.file()).is_empty());
    assert_eq!(changes, removed_only(&[60, 64, 68]));
}

#[test]
fn delete_keeps_a_rooted_entity_that_the_placement_refers_to() {
    // The wall's placement is relative to the rooted proxy #130: the proxy has a GlobalId and stays.
    let text = wall().replace(
        "#20=IFCLOCALPLACEMENT($,#21);",
        "#20=IFCLOCALPLACEMENT(#130,#21);",
    ) + "#130=IFCBUILDINGELEMENTPROXY('0000000000000000000130',#2,'X',$,$,$,$,$,$);\n";
    let (ed, changes) = delete_in(&model(&[text.as_str()]), 10);
    assert!(ed.file().contains(130), "a rooted entity is never removed");
    assert_eq!(changes, removed_only(&WALL_CHAIN));
}

#[test]
fn delete_keeps_the_project_context_units_and_owner_history() {
    // The project refers to none of them, so only the wall refers to the owner history and the
    // shape refers to the context: they are protected, and the context keeps its placement.
    let project_without_links = model(&[wall()]).replace(
        "#1=IFCPROJECT('0000000000000000000001',#2,'P',$,$,$,$,(#90),#91);",
        "#1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,$,$);",
    );
    let (ed, changes) = delete_in(&project_without_links, 10);
    for kept in [2, 90, 91, 92, 93] {
        assert!(ed.file().contains(kept), "#{kept} is protected");
    }
    assert_eq!(changes, removed_only(&WALL_CHAIN));
}

#[test]
fn delete_keeps_an_unrelated_entity_that_nothing_in_the_chain_refers_to() {
    let stray = "#500=IFCCARTESIANPOINT((9.,9.,9.));\n";
    let (ed, changes) = delete_in(&model(&[wall(), stray]), 10);
    assert!(ed.file().contains(500));
    assert_eq!(changes, removed_only(&WALL_CHAIN));
}

#[test]
fn a_property_set_goes_when_no_element_has_it_any_more() {
    let pset = "#40=IFCPROPERTYSET('0000000000000000000040',#2,'PS',$,(#41));\n\
#41=IFCPROPERTYSINGLEVALUE('Fire',$,IFCLABEL('1 HR'),$);\n\
#42=IFCRELDEFINESBYPROPERTIES('0000000000000000000042',#2,$,$,(#10),#40);\n";
    let (_, changes) = delete_in(&model(&[wall(), pset]), 10);
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([40, 41, 42]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));

    // A second relationship gives the set to the slab #70: only the wall's own goes.
    let other = "#70=IFCSLAB('0000000000000000000070',#2,'S',$,$,$,$,$,$);\n\
#43=IFCRELDEFINESBYPROPERTIES('0000000000000000000043',#2,$,$,(#70),#40);\n";
    let (ed, changes) = delete_in(&model(&[wall(), pset, other]), 10);
    assert!(ed.file().contains(40) && ed.file().contains(41) && ed.file().contains(43));
    let mut expected = WALL_CHAIN.to_vec();
    expected.push(42);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));

    // A type has the set as well (HasPropertySets): it stays too.
    let of_type = "#71=IFCWALLTYPE('0000000000000000000071',#2,'T',$,$,(#40),$,$,$,.STANDARD.);\n";
    let (ed, _) = delete_in(&model(&[wall(), pset, of_type]), 10);
    assert!(ed.file().contains(40) && ed.file().contains(41) && !ed.file().contains(42));
}

#[test]
fn a_material_usage_goes_with_its_element_and_the_materials_stay() {
    let layers = "#40=IFCMATERIAL('Concrete');\n\
#41=IFCMATERIALLAYER(#40,0.2,$);\n\
#42=IFCMATERIALLAYERSET((#41),'Wall');\n\
#43=IFCMATERIALLAYERSETUSAGE(#42,.AXIS2.,.POSITIVE.,0.);\n\
#44=IFCRELASSOCIATESMATERIAL('0000000000000000000044',#2,$,$,(#10),#43);\n";
    let (ed, changes) = delete_in(&model(&[wall(), layers]), 10);
    for kept in [40, 41, 42] {
        assert!(
            ed.file().contains(kept),
            "#{kept} is in the project's library"
        );
    }
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([43, 44]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));

    // The usage is shared with another wall through the same relationship: nothing of it goes.
    let shared = layers.replace("(#10),#43", "(#10,#70),#43")
        + "#70=IFCWALL('0000000000000000000070',#2,'W2',$,$,$,$,$,$);\n";
    let (ed, changes) = delete_in(&model(&[wall(), shared.as_str()]), 10);
    assert!(ed.file().contains(43) && ed.file().contains(44));
    assert_eq!(changes.modified, [44]);
    assert_eq!(changes.removed, WALL_CHAIN);
}

#[test]
fn the_connection_geometry_of_a_space_boundary_goes_with_it() {
    let boundary =
        "#40=IFCSPACE('0000000000000000000040',#2,'R',$,$,$,$,$,.ELEMENT.,.INTERNAL.,$);\n\
#41=IFCCARTESIANPOINT((7.,7.,7.));\n\
#42=IFCCONNECTIONPOINTGEOMETRY(#41,$);\n\
#43=IFCRELSPACEBOUNDARY('0000000000000000000043',#2,$,$,#40,#10,#42,.PHYSICAL.,.INTERNAL.);\n";
    let (ed, changes) = delete_in(&model(&[wall(), boundary]), 10);
    assert!(ed.file().contains(40));
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([41, 42, 43]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn delete_in_a_batch_keeps_the_other_operations_and_undo_and_redo_are_exact() {
    let orig = file(&model(&[wall(), bare_slab()]));
    let mut ed = Editor::new(orig.clone());
    let changes = ed
        .apply(&[
            EditOp::SetName {
                id: 50,
                value: Some("Slab".into()),
            },
            del(10),
            EditOp::SetDescription {
                id: 50,
                value: Some("after".into()),
            },
        ])
        .expect("the batch succeeds");
    assert_eq!(
        changes,
        Changeset {
            added: vec![],
            modified: vec![50],
            removed: WALL_CHAIN.to_vec(),
        }
    );
    let after = ed.file().clone();
    ed.undo().expect("undo");
    assert_eq!(ed.file(), &orig, "undo restores the same bytes and order");
    ed.redo().expect("redo");
    assert_eq!(
        ed.file(),
        &after,
        "redo reproduces the state after the batch"
    );
}

#[test]
fn a_failing_op_after_a_chain_delete_restores_the_wall_and_its_chain() {
    let orig = file(&model(&[wall()]));
    let mut ed = Editor::new(orig.clone());
    let err = ed
        .apply(&[
            del(10),
            EditOp::SetName {
                id: 999,
                value: None,
            },
        ])
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(999)));
    assert_eq!(ed.file(), &orig);
    assert_eq!(ed.undo_len(), 0);
}

#[test]
fn delete_of_a_long_chain_of_placements_removes_all_of_it_without_recursion() {
    // 20,000 placements, each relative to the one before it: one delete takes the whole chain.
    const N: u64 = 20_000;
    let mut text = String::new();
    let mut prev = "$".to_string();
    for i in 0..N {
        let point = 1000 + 3 * i;
        text.push_str(&format!(
            "#{point}=IFCCARTESIANPOINT((0.,0.,{i}.));\n\
#{axis}=IFCAXIS2PLACEMENT3D(#{point},$,$);\n\
#{place}=IFCLOCALPLACEMENT({prev},#{axis});\n",
            axis = point + 1,
            place = point + 2,
        ));
        prev = format!("#{}", point + 2);
    }
    text.push_str(&format!(
        "#10=IFCWALL('0000000000000000000010',#2,'W',$,$,{prev},$,$,$);\n"
    ));
    let (ed, changes) = delete_in(&model(&[text.as_str()]), 10);
    assert_eq!(changes.removed.len() as u64, 3 * N + 1);
    assert!(ed
        .file()
        .iter()
        .all(|entity| !entity.is("IFCLOCALPLACEMENT")));
    assert!(dangling(ed.file()).is_empty());
}

#[test]
fn never_rooted_types_are_refused_even_with_a_22_character_text() {
    let types = "#60=IFCPROPERTYSINGLEVALUE('AAAAAAAAAAAAAAAAAAAAAA',$,IFCLABEL('x'),$);\n\
#61=IFCMATERIAL('MMMMMMMMMMMMMMMMMMMMMM',$,$);\n\
#62=IFCQUANTITYLENGTH('QQQQQQQQQQQQQQQQQQQQQQ',$,$,$,$);\n\
#63=IFCPHYSICALCOMPLEXQUANTITY('PPPPPPPPPPPPPPPPPPPPPP',$,$,(),$);\n\
#64=IFCCOMPLEXPROPERTY('CCCCCCCCCCCCCCCCCCCCCC',$,'X',(#60),$);\n\
#65=IFCPROPERTYENUMERATION('EEEEEEEEEEEEEEEEEEEEEE',(),$);\n";
    let orig = file(&model(&[types, wall()]));
    for id in [60, 61, 62, 63, 64, 65] {
        let mut ed = Editor::new(orig.clone());
        let set = ed.apply(&[EditOp::SetName {
            id,
            value: Some("x".into()),
        }]);
        assert!(
            matches!(set, Err(EditError::NotRooted(found)) if found == id),
            "set_name on #{id} gave {set:?}"
        );
        let deleted = ed.apply(&[del(id)]);
        assert!(
            matches!(deleted, Err(EditError::NotRooted(found)) if found == id),
            "delete of #{id} gave {deleted:?}"
        );
        assert_eq!(ed.file(), &orig, "a refused op changes nothing (#{id})");
    }
    // A rooted entity with the same 22-character text is still editable.
    let mut ed = Editor::new(orig);
    ed.apply(&[EditOp::SetName {
        id: 10,
        value: Some("W2".into()),
    }])
    .expect("a rooted wall is editable");
}

// The judge's cases for this section (build/judge-src/judge_v050.rs), kept as the judge wrote them.
mod judge_cases {

    use plumb_edit::{Changeset, EditError, EditOp, Editor};
    use plumb_step::{EntityId, StepFile};

    const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
    const FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

    fn file(data: &str) -> StepFile {
        let text = format!("{HEADER}{data}{FOOTER}");
        StepFile::parse(text.as_bytes()).expect("the model parses")
    }

    fn base() -> &'static str {
        "#1=IFCPROJECT('0000000000000000000001',#2,'P',$,$,$,$,(#90),#91);\n\
    #2=IFCOWNERHISTORY($,$,$,$,$,$,$,$,$);\n\
    #90=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#92,$);\n\
    #91=IFCUNITASSIGNMENT(());\n\
    #92=IFCAXIS2PLACEMENT3D(#93,$,$);\n\
    #93=IFCCARTESIANPOINT((0.,0.,0.));\n"
    }

    fn wall() -> &'static str {
        "#10=IFCWALL('0000000000000000000010',#2,'W',$,$,#20,#30,$,$);\n\
    #20=IFCLOCALPLACEMENT($,#21);\n\
    #21=IFCAXIS2PLACEMENT3D(#22,$,$);\n\
    #22=IFCCARTESIANPOINT((1.,2.,3.));\n\
    #30=IFCPRODUCTDEFINITIONSHAPE($,$,(#31));\n\
    #31=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));\n\
    #32=IFCEXTRUDEDAREASOLID(#33,#34,#37,2.);\n\
    #33=IFCRECTANGLEPROFILEDEF(.AREA.,$,#35,1.,2.);\n\
    #34=IFCAXIS2PLACEMENT3D(#38,$,$);\n\
    #35=IFCAXIS2PLACEMENT2D(#39,$);\n\
    #37=IFCDIRECTION((0.,0.,1.));\n\
    #38=IFCCARTESIANPOINT((0.,0.,0.));\n\
    #39=IFCCARTESIANPOINT((0.,0.,0.));\n"
    }

    const WALL_CHAIN: [EntityId; 12] = [20, 21, 22, 30, 31, 32, 33, 34, 35, 37, 38, 39];

    fn model(parts: &[&str]) -> String {
        let mut text = base().to_string();
        for part in parts {
            text.push_str(part);
        }
        text
    }

    fn del(id: EntityId) -> EditOp {
        EditOp::Delete { id }
    }

    fn dangling(f: &StepFile) -> Vec<(EntityId, EntityId)> {
        f.iter()
            .flat_map(|e| {
                e.refs()
                    .into_iter()
                    .filter(|r| !f.contains(*r))
                    .map(move |r| (e.id, r))
            })
            .collect()
    }

    fn removed_ids(orig: &StepFile, after: &StepFile) -> Vec<EntityId> {
        orig.iter()
            .map(|e| e.id)
            .filter(|id| !after.contains(*id))
            .collect()
    }

    fn delete_one(text: &str, id: EntityId) -> (Editor, Changeset, StepFile) {
        let orig = file(text);
        let mut ed = Editor::new(orig.clone());
        let changes = ed.apply(&[del(id)]).expect("delete succeeds");
        (ed, changes, orig)
    }

    // 1. Contract E bullet 1: a type that can never have a GlobalId is refused even with 22 characters.
    #[test]
    fn judge_physical_simple_quantity_with_22_char_name_is_not_rooted() {
        let text = model(&["#60=IFCPHYSICALSIMPLEQUANTITY('ABCDEFGHIJKLMNOPQRSTUV',$,$,1.,$);\n"]);
        let mut ed = Editor::new(file(&text));
        let res = ed.apply(&[EditOp::SetName {
            id: 60,
            value: Some("x".into()),
        }]);
        assert!(matches!(res, Err(EditError::NotRooted(60))), "{res:?}");
    }

    // 2. Two walls share the placement and representation; one batch deletes both: all of it goes.
    #[test]
    fn judge_two_walls_sharing_a_chain_deleted_in_one_batch_remove_it_once() {
        let twin = "#11=IFCWALL('0000000000000000000011',#2,'W2',$,$,#20,#30,$,$);\n";
        let orig = file(&model(&[wall(), twin]));
        let mut ed = Editor::new(orig.clone());
        let changes = ed.apply(&[del(10), del(11)]).expect("batch succeeds");
        assert!(dangling(ed.file()).is_empty());
        let mut want = vec![10, 11];
        want.extend(WALL_CHAIN);
        want.sort_unstable();
        assert_eq!(changes.removed, want);
    }

    // 3. A representation shared with a slab stays; only the placement chain and the wall go.
    #[test]
    fn judge_representation_shared_with_slab_stays() {
        let slab = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,$,#30,$,$);\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), slab]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert_eq!(changes.removed, vec![10, 20, 21, 22]);
    }

    // 4. removed is ascending with no duplicates, and equals what is missing afterwards.
    #[test]
    fn judge_removed_is_sorted_and_exact() {
        let (ed, changes, orig) = delete_one(&model(&[wall()]), 10);
        let missing = removed_ids(&orig, ed.file());
        assert!(changes.removed.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(changes.removed, missing);
    }

    // 5. Placement loop 20 <-> 22 where a slab outside the chain uses 22: the whole loop stays.
    #[test]
    fn judge_placement_loop_with_outside_holder_stays() {
        let loop_parts = "#20=IFCLOCALPLACEMENT(#26,#21);\n\
    #26=IFCLOCALPLACEMENT(#20,#23);\n\
    #23=IFCAXIS2PLACEMENT3D(#24,$,$);\n\
    #24=IFCCARTESIANPOINT((4.,0.,0.));\n";
        let slab = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,#26,$,$,$);\n";
        let text = model(&[wall(), slab]).replace("#20=IFCLOCALPLACEMENT($,#21);\n", loop_parts);
        let (ed, changes, _) = delete_one(&text, 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(ed.file().contains(20) && ed.file().contains(26) && ed.file().contains(23));
        assert_eq!(
            changes.removed,
            vec![10, 30, 31, 32, 33, 34, 35, 37, 38, 39]
        );
    }

    // 6. The same loop with nothing outside it goes entirely.
    #[test]
    fn judge_placement_loop_without_outside_holder_goes() {
        let loop_parts = "#20=IFCLOCALPLACEMENT(#26,#21);\n\
    #26=IFCLOCALPLACEMENT(#20,#23);\n\
    #23=IFCAXIS2PLACEMENT3D(#24,$,$);\n\
    #24=IFCCARTESIANPOINT((4.,0.,0.));\n";
        let text = model(&[wall()]).replace("#20=IFCLOCALPLACEMENT($,#21);\n", loop_parts);
        let (ed, changes, _) = delete_one(&text, 10);
        assert!(dangling(ed.file()).is_empty());
        assert_eq!(
            changes.removed,
            vec![10, 20, 21, 22, 23, 24, 26, 30, 31, 32, 33, 34, 35, 37, 38, 39]
        );
    }

    // 7. Opening in the wall with a door filling it: rel void, opening and fill go, the door stays.
    #[test]
    fn judge_opening_and_door_keep_consistent() {
        let opening = "#60=IFCOPENINGELEMENT('0000000000000000000060',#2,'O',$,$,#61,$,$,$);\n\
    #61=IFCLOCALPLACEMENT(#20,#62);\n\
    #62=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
    #63=IFCCARTESIANPOINT((0.,0.,0.));\n\
    #64=IFCRELVOIDSELEMENT('0000000000000000000064',#2,$,$,#10,#60);\n\
    #65=IFCDOOR('0000000000000000000065',#2,'D',$,$,#66,$,$,$,$,$,$,$,$);\n\
    #66=IFCLOCALPLACEMENT(#61,#67);\n\
    #67=IFCAXIS2PLACEMENT3D(#63,$,$);\n\
    #68=IFCRELFILLSELEMENT('0000000000000000000068',#2,$,$,#60,#65);\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), opening]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(!ed.file().contains(60) && ed.file().contains(65) && !ed.file().contains(68));
        assert!(
            ed.file().contains(20),
            "the opening's placement is relative to #20"
        );
        assert_eq!(
            changes.removed,
            vec![10, 30, 31, 32, 33, 34, 35, 37, 38, 39, 60, 64, 68]
        );
    }

    // 8. Styled item on the extrusion goes with it; layer keeps its other item, no dangling.
    #[test]
    fn judge_styled_item_and_layer_leave_no_dangling_reference() {
        let extra = "#70=IFCSTYLEDITEM(#32,(#71),$);\n\
    #71=IFCPRESENTATIONSTYLEASSIGNMENT((#72));\n\
    #72=IFCSURFACESTYLE($,.BOTH.,(#73));\n\
    #73=IFCCOLOURRGB($,1.,0.,0.);\n\
    #74=IFCPRESENTATIONLAYERASSIGNMENT('L1',$,(#32,#75),$);\n\
    #75=IFCCARTESIANPOINT((7.,7.,7.));\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(!ed.file().contains(70));
        assert!(changes.removed.contains(&70));
        let layer = ed.file().get(74).expect("the layer stays");
        assert_eq!(layer.refs(), vec![75]);
    }

    // 9. A pre-existing entity outside everything refers to the axis: the axis and point stay.
    #[test]
    fn judge_preexisting_holder_keeps_axis() {
        let stray = "#600=IFCLOCALPLACEMENT($,#21);\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), stray]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(ed.file().contains(21) && ed.file().contains(22));
        assert_eq!(
            changes.removed,
            vec![10, 20, 30, 31, 32, 33, 34, 35, 37, 38, 39]
        );
    }

    // 10. Placement relative to a storey placement: the storey's placement stays.
    #[test]
    fn judge_placement_relative_to_storey_keeps_storey() {
        let storey =
            "#41=IFCBUILDINGSTOREY('0000000000000000000041',#2,'L',$,$,#40,$,$,.ELEMENT.,0.);\n\
    #40=IFCLOCALPLACEMENT($,#42);\n\
    #42=IFCAXIS2PLACEMENT3D(#93,$,$);\n";
        let text = model(&[wall(), storey]).replace(
            "#20=IFCLOCALPLACEMENT($,#21);",
            "#20=IFCLOCALPLACEMENT(#40,#21);",
        );
        let (ed, changes, _) = delete_one(&text, 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(ed.file().contains(40) && ed.file().contains(42) && ed.file().contains(41));
        assert_eq!(
            changes.removed,
            vec![10, 20, 21, 22, 30, 31, 32, 33, 34, 35, 37, 38, 39]
        );
    }

    // 11. Styled item on an extrusion that a slab's representation also uses: the styled item stays.
    #[test]
    fn judge_styled_item_on_shared_item_stays() {
        let extra = "#70=IFCSTYLEDITEM(#32,(#71),$);\n\
    #71=IFCPRESENTATIONSTYLEASSIGNMENT((#72));\n\
    #72=IFCSURFACESTYLE($,.BOTH.,(#73));\n\
    #73=IFCCOLOURRGB($,1.,0.,0.);\n\
    #51=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));\n\
    #52=IFCPRODUCTDEFINITIONSHAPE($,$,(#51));\n\
    #50=IFCSLAB('0000000000000000000050',#2,'S',$,$,$,#52,$,$);\n";
        let (ed, _changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(ed.file().contains(32) && ed.file().contains(70) && ed.file().contains(71));
    }

    // 12. Undo and redo are exact for a model with styles, layers and an opening.
    #[test]
    fn judge_undo_redo_exact_with_styles_and_layers() {
        let extra = "#70=IFCSTYLEDITEM(#32,(#71),$);\n\
    #71=IFCPRESENTATIONSTYLEASSIGNMENT((#72));\n\
    #72=IFCSURFACESTYLE($,.BOTH.,(#73));\n\
    #73=IFCCOLOURRGB($,1.,0.,0.);\n\
    #74=IFCPRESENTATIONLAYERASSIGNMENT('L1',$,(#32,#75),$);\n\
    #75=IFCCARTESIANPOINT((7.,7.,7.));\n";
        let orig = file(&model(&[wall(), extra]));
        let mut ed = Editor::new(orig.clone());
        ed.apply(&[del(10)]).expect("delete");
        let after = ed.file().clone();
        ed.undo().expect("undo");
        assert_eq!(ed.file(), &orig);
        ed.redo().expect("redo");
        assert_eq!(ed.file(), &after);
    }

    // 13. Refused batch: a delete then a failing op restores everything, bytes included.
    #[test]
    fn judge_failing_op_after_delete_restores_everything() {
        let orig = file(&model(&[wall()]));
        let mut ed = Editor::new(orig.clone());
        let res = ed.apply(&[
            del(10),
            EditOp::SetName {
                id: 9999,
                value: None,
            },
        ]);
        assert!(res.is_err());
        assert_eq!(ed.file(), &orig);
        assert!(!ed.can_undo());
    }

    // 14. Context used only by the wall and not listed by the project: it is a context, so it stays.
    #[test]
    fn judge_subcontext_of_project_stays_when_only_wall_used_it() {
        let text = model(&[wall()])
            .replace(
                "#1=IFCPROJECT('0000000000000000000001',#2,'P',$,$,$,$,(#90),#91);",
                "#1=IFCPROJECT('0000000000000000000001',#2,'P',$,$,$,$,$,#91);",
            )
            .replace(
                "#31=IFCSHAPEREPRESENTATION(#90,'Body','SweptSolid',(#32));",
                "#31=IFCSHAPEREPRESENTATION(#94,'Body','SweptSolid',(#32));\n#94=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#90,$,.MODEL_VIEW.,$);",
            );
        let (ed, _changes, _) = delete_one(&text, 10);
        assert!(
            ed.file().contains(94),
            "a geometric subcontext of the project's context stays"
        );
    }

    // 15. Nothing outside the wall refers to the chain, but a rooted entity refers to the wall's
    // shape representation: the representation stays (it has a holder that is rooted).
    #[test]
    fn judge_rooted_holder_of_representation_keeps_it() {
        let extra = "#80=IFCBUILDINGELEMENTPROXY('0000000000000000000080',#2,'X',$,$,$,#30,$,$);\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(ed.file().contains(30) && ed.file().contains(31));
        assert_eq!(changes.removed, vec![10, 20, 21, 22]);
    }

    // 16. A space boundary between a surviving space and a surviving slab refers to the wall's
    // extrusion as its connection geometry. The extrusion is used by that relationship too, so it
    // stays, and the relationship between the two live elements stays with it.
    #[test]
    fn judge_relationship_between_live_elements_keeps_shared_geometry() {
        let extra = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,$,$,$,$);\n\
    #70=IFCSPACE('0000000000000000000070',#2,'SP',$,$,$,$,$,.ELEMENT.,$,$);\n\
    #71=IFCRELSPACEBOUNDARY('0000000000000000000071',#2,$,$,#70,#50,#32,.PHYSICAL.,.INTERNAL.);\n";
        let (ed, _changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(
            ed.file().contains(71),
            "the boundary relates two elements that stay"
        );
        assert!(
            ed.file().contains(32),
            "the boundary still refers to the extrusion"
        );
    }

    // 17. A styled item on the wall's own profile (removed in the second pass) goes with its style.
    #[test]
    fn judge_styled_item_on_chain_item_removed_late_takes_its_style() {
        let extra = "#40=IFCSTYLEDITEM(#33,(#41),$);\n\
    #41=IFCPRESENTATIONSTYLEASSIGNMENT((#42));\n\
    #42=IFCSURFACESTYLE('Red',.BOTH.,(#43));\n\
    #43=IFCCOLOURRGB($,1.,0.,0.);\n";
        let (ed, changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        for gone in [40, 41, 42, 43] {
            assert!(!ed.file().contains(gone), "#{gone} has no purpose and goes");
        }
        assert!(changes.removed.contains(&40) && changes.removed.contains(&43));
    }

    // 18. The style of a removed styled item is also used by a surviving styled item: it stays.
    #[test]
    fn judge_style_shared_with_surviving_styled_item_stays() {
        let extra = "#40=IFCSTYLEDITEM(#33,(#41),$);\n\
    #41=IFCPRESENTATIONSTYLEASSIGNMENT((#42));\n\
    #42=IFCSURFACESTYLE('Red',.BOTH.,(#43));\n\
    #43=IFCCOLOURRGB($,1.,0.,0.);\n\
    #44=IFCSTYLEDITEM(#75,(#41),$);\n\
    #75=IFCCARTESIANPOINT((7.,7.,7.));\n";
        let (ed, _changes, _) = delete_one(&model(&[wall(), extra]), 10);
        assert!(dangling(ed.file()).is_empty());
        assert!(!ed.file().contains(40));
        assert!(ed.file().contains(41) && ed.file().contains(42) && ed.file().contains(43));
    }
}

/// The wall's placement #20 and #51 are relative to each other: a loop of placements. #51 has
/// its own axis #52 at #53.
fn placement_loop() -> String {
    wall().replace(
        "#20=IFCLOCALPLACEMENT($,#21);",
        "#20=IFCLOCALPLACEMENT(#51,#21);",
    ) + "#51=IFCLOCALPLACEMENT(#20,#52);\n\
#52=IFCAXIS2PLACEMENT3D(#53,$,$);\n\
#53=IFCCARTESIANPOINT((5.,0.,0.));\n"
}

#[test]
fn a_loop_of_placements_goes_when_nothing_outside_refers_to_it() {
    // Nothing outside the wall's chain refers to #20 or #51, so the loop goes with the wall.
    let (ed, changes) = delete_in(&model(&[placement_loop().as_str()]), 10);
    assert!(dangling(ed.file()).is_empty());
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([51, 52, 53]);
    expected.sort_unstable();
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn a_loop_of_placements_stays_when_a_kept_entity_refers_to_it() {
    // The slab #50 is placed on #51 and survives, so #51 stays, and so does #20 that #51 refers to,
    // with its axis and the rest of the loop.
    let slab = "#50=IFCSLAB('0000000000000000000050',#2,'S',$,$,#51,$,$,$);\n";
    let (ed, changes) = delete_in(&model(&[placement_loop().as_str(), slab]), 10);
    for kept in [20, 21, 22, 51, 52, 53] {
        assert!(ed.file().contains(kept), "#{kept} stays");
    }
    assert!(dangling(ed.file()).is_empty());
    assert_eq!(
        changes,
        removed_only(&[10, 30, 31, 32, 33, 34, 35, 37, 38, 39])
    );
}

#[test]
fn a_styled_item_on_a_chain_item_removed_late_takes_its_style_with_it() {
    // The styled item #40 is on the extrusion #32 of the wall's shape. It goes when #32 goes,
    // and its style #41 (used by nothing else) goes with it.
    let styled = "#40=IFCSTYLEDITEM(#32,(#41),$);\n\
#41=IFCPRESENTATIONSTYLEASSIGNMENT((#42));\n\
#42=IFCSURFACESTYLE('Red',.BOTH.,(#43));\n\
#43=IFCCOLOURRGB($,1.,0.,0.);\n";
    let (ed, changes) = delete_in(&model(&[wall(), styled]), 10);
    for gone in [40, 41, 42, 43] {
        assert!(!ed.file().contains(gone), "#{gone} goes with the chain");
    }
    assert!(dangling(ed.file()).is_empty());
    assert_eq!(changes.removed.len(), WALL_CHAIN.len() + 4);
}

#[test]
fn a_subcontext_of_the_project_is_protected_even_when_only_the_wall_used_it() {
    // #94 is a sub-context of the model context #90; the wall's shape refers to it alone.
    let text = model(&[wall()]).replace(
        "#31=IFCSHAPEREPRESENTATION(#90,",
        "#31=IFCSHAPEREPRESENTATION(#94,",
    ) + "#94=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#90,$,.MODEL_VIEW.,$);\n";
    let (ed, changes) = delete_in(&text, 10);
    assert!(ed.file().contains(94), "a context is never removed");
    assert!(ed.file().contains(90));
    assert_eq!(changes, removed_only(&WALL_CHAIN));
}

#[test]
fn a_physical_simple_quantity_with_a_22_character_name_is_refused() {
    let text = model(&["#60=IFCPHYSICALSIMPLEQUANTITY('ABCDEFGHIJKLMNOPQRSTUV',$,$,1.,$);\n"]);
    let mut ed = Editor::new(file(&text));
    let set = ed.apply(&[EditOp::SetName {
        id: 60,
        value: Some("x".into()),
    }]);
    assert!(matches!(set, Err(EditError::NotRooted(60))), "{set:?}");
}

/// A wall type #80 with the property set #82 of its own, the set #84 that the slab #50 has too, and
/// the shape #81 that wall #60 uses through a mapped item.
const TYPE: &str =
    "#80=IFCWALLTYPE('0000000000000000000080',#2,'WT',$,$,(#82,#84),(#81),$,$,.STANDARD.);\n\
#81=IFCREPRESENTATIONMAP(#86,#87);\n\
#82=IFCPROPERTYSET('0000000000000000000082',#2,'Own',$,(#83));\n\
#83=IFCPROPERTYSINGLEVALUE('Fire',$,IFCLABEL('90'),$);\n\
#84=IFCPROPERTYSET('0000000000000000000084',#2,'Shared',$,(#85));\n\
#85=IFCPROPERTYSINGLEVALUE('Cost',$,IFCREAL(1.),$);\n\
#86=IFCAXIS2PLACEMENT3D(#93,$,$);\n\
#87=IFCSHAPEREPRESENTATION(#90,'Body','GeometricSet',(#88));\n\
#88=IFCGEOMETRICSET((#89));\n\
#89=IFCCARTESIANPOINT((1.,1.,1.));\n\
#60=IFCWALL('0000000000000000000060',#2,'W60',$,$,$,#61,$,$);\n\
#61=IFCPRODUCTDEFINITIONSHAPE($,$,(#62));\n\
#62=IFCSHAPEREPRESENTATION(#90,'Body','MappedRepresentation',(#63));\n\
#63=IFCMAPPEDITEM(#81,#64);\n\
#64=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#93,1.,$);\n\
#70=IFCRELDEFINESBYTYPE('0000000000000000000070',#2,$,$,(#60),#80);\n\
#71=IFCRELDEFINESBYPROPERTIES('0000000000000000000071',#2,$,$,(#50),#84);\n";

#[test]
fn a_type_goes_with_its_property_sets_and_shapes() {
    let text = model(&[bare_slab(), TYPE]);
    // The wall still draws the type's shape, and the slab has the shared set.
    let (ed, changes) = delete_in(&text, 80);
    assert_eq!(changes, removed_only(&[70, 80, 82, 83]));
    assert!(dangling(ed.file()).is_empty());

    // Whichever goes first, nothing of either is left.
    let left: Vec<EntityId> = vec![1, 2, 50, 71, 84, 85, 90, 91, 92, 93];
    for order in [[60, 80], [80, 60]] {
        for batches in [
            vec![order.to_vec()],
            order.iter().map(|&id| vec![id]).collect(),
        ] {
            let mut ed = Editor::new(file(&text));
            for batch in batches {
                let ops: Vec<EditOp> = batch.into_iter().map(del).collect();
                ed.apply(&ops).expect("the deletes succeed");
            }
            let mut ids: Vec<EntityId> = ed.file().iter().map(|e| e.id).collect();
            ids.sort_unstable();
            assert_eq!(ids, left, "{order:?}");
        }
    }
}

#[test]
fn the_styles_of_a_layer_go_with_it() {
    let layers = "#50=IFCPRESENTATIONLAYERWITHSTYLE('L1',$,(#32),$,.T.,.F.,.F.,(#51,#53));\n\
#51=IFCSURFACESTYLE('Only here',.BOTH.,(#52));\n\
#52=IFCSURFACESTYLESHADING(#55,0.);\n\
#53=IFCSURFACESTYLE('Of both',.BOTH.,(#54));\n\
#54=IFCSURFACESTYLESHADING(#55,0.);\n\
#55=IFCCOLOURRGB($,1.,0.,0.);\n\
#56=IFCPRESENTATIONLAYERWITHSTYLE('L2',$,(#57),$,.T.,.F.,.F.,(#53));\n\
#57=IFCGEOMETRICSET((#58));\n\
#58=IFCCARTESIANPOINT((9.,9.,9.));\n";
    let (ed, changes) = delete_in(&model(&[wall(), layers]), 10);
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([50, 51, 52]);
    assert_eq!(changes, removed_only(&expected));
    assert!(dangling(ed.file()).is_empty());
}

#[test]
fn a_name_that_looks_like_a_global_id_protects_nothing() {
    // 22 letters and digits, as in a GlobalId, but the name of a shape and of a style.
    let named = wall().replace(
        "#30=IFCPRODUCTDEFINITIONSHAPE($,",
        "#30=IFCPRODUCTDEFINITIONSHAPE('2Wall_Body_Shape_Name1',",
    );
    let style = "#40=IFCSTYLEDITEM(#32,(#41),$);\n\
#41=IFCSURFACESTYLE('0000000000000000000041',.BOTH.,());\n";
    let (_, changes) = delete_in(&model(&[&named, style]), 10);
    let mut expected = WALL_CHAIN.to_vec();
    expected.extend([40, 41]);
    assert_eq!(changes, removed_only(&expected));
}

#[test]
fn what_went_with_an_earlier_delete_of_the_list_may_be_listed_too() {
    // The opening #60 goes with the wall #10: both orders do the same.
    let text = model(&[wall(), DOOR_IN_WALL]);
    let mut left: Vec<Vec<EntityId>> = Vec::new();
    for order in [[10, 60], [60, 10]] {
        let mut ed = Editor::new(file(&text));
        ed.apply(&order.map(del)).expect("both are deleted");
        left.push(ed.file().iter().map(|e| e.id).collect());
        // In a list of its own it is not there any more.
        assert!(matches!(ed.apply(&[del(60)]), Err(EditError::NotFound(60))));
        assert!(ed.undo().is_some());
        assert_eq!(ed.file().len(), file(&text).len());
    }
    assert_eq!(left[0], left[1]);
    // Only a delete may name it: an edit of what is gone is an error, and nothing changes.
    let mut ed = Editor::new(file(&text));
    let rename = EditOp::SetName {
        id: 60,
        value: None,
    };
    assert!(ed.apply(&[del(10), rename]).is_err());
    assert_eq!(ed.file().len(), file(&text).len());
}
