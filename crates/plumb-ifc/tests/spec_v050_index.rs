//! Acceptance tests for the v0.5.0 index rules (docs/ARCHITECTURE.md, plumb-ifc): storey names, descriptions, overridden type properties, type groups,
//! `project_name`, `parts`, `host`, `overall_size` and `materials`.
//! Every expected value is worked out by hand from the contract, never copied from the program.

use plumb_ifc::{type_matches, IfcIndex, Material, PropertyFilter, Query};
use plumb_step::{EntityId, StepFile};

/// A file with the given schema and DATA section.
fn file(schema: &str, body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('{schema}'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

/// A 22-character GlobalId for entity `id`.
fn gid(id: EntityId) -> String {
    format!("{id:022}")
}

/// Unit assignment #3 with length in metres (model unit = metre).
const METRES: &str = "#2=IFCSIUNIT($,.LENGTHUNIT.,$,.METRE.);\n#3=IFCUNITASSIGNMENT((#2));\n";
/// Unit assignment #3 with length in millimetres (model unit = millimetre).
const MILLIMETRES: &str =
    "#2=IFCSIUNIT($,.LENGTHUNIT.,.MILLI.,.METRE.);\n#3=IFCUNITASSIGNMENT((#2));\n";

/// Project #1, with the name and long name given as STEP literals (`$` or `'text'`).
fn project(name: &str, long_name: &str) -> String {
    format!(
        "#1=IFCPROJECT('{}',$,{name},$,$,{long_name},$,$,#3);\n",
        gid(1)
    )
}

/// Building storey #id with a name given as a STEP literal.
fn storey(id: EntityId, name: &str) -> String {
    format!(
        "#{id}=IFCBUILDINGSTOREY('{}',$,{name},$,$,$,$,$,.ELEMENT.,0.);\n",
        gid(id)
    )
}

/// Wall #id with a name and a description, both given as STEP literals.
fn wall(id: EntityId, name: &str, description: &str) -> String {
    format!(
        "#{id}=IFCWALL('{}',$,{name},{description},$,$,$,$,$);\n",
        gid(id)
    )
}

/// Door #id with OverallHeight and OverallWidth given as STEP literals.
fn door(id: EntityId, height: &str, width: &str) -> String {
    format!(
        "#{id}=IFCDOOR('{}',$,'Door',$,$,$,$,$,{height},{width});\n",
        gid(id)
    )
}

/// Spatial containment (IfcRelContainedInSpatialStructure #rel) of `elements` in `structure`.
fn contain(rel: EntityId, elements: &str, structure: EntityId) -> String {
    format!(
        "#{rel}=IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,({elements}),#{structure});\n",
        gid(rel)
    )
}

/// A single-value property #id with a value given as a STEP literal.
fn single(id: EntityId, name: &str, value: &str) -> String {
    format!("#{id}=IFCPROPERTYSINGLEVALUE('{name}',$,{value},$);\n")
}

/// A property set #id named `name` with the properties `props` (ids).
fn pset(id: EntityId, name: &str, props: &[EntityId]) -> String {
    let refs: Vec<String> = props.iter().map(|p| format!("#{p}")).collect();
    format!(
        "#{id}=IFCPROPERTYSET('{}',$,'{name}',$,({}));\n",
        gid(id),
        refs.join(",")
    )
}

/// Relationship #rel giving the property set (or type object) `def` to `objects` (raw list).
fn defines(rel: EntityId, objects: &str, def: EntityId) -> String {
    format!(
        "#{rel}=IFCRELDEFINESBYPROPERTIES('{}',$,$,$,({objects}),#{def});\n",
        gid(rel)
    )
}

/// Wall type #id whose property sets are the raw list `sets`, e.g. `(#31)`.
fn wall_type(id: EntityId, sets: &str) -> String {
    format!(
        "#{id}=IFCWALLTYPE('{}',$,$,$,$,{sets},$,$,$,.NOTDEFINED.);\n",
        gid(id)
    )
}

/// Relationship #rel typing `objects` (raw list) by type object #ty.
fn typed(rel: EntityId, objects: &str, ty: EntityId) -> String {
    format!(
        "#{rel}=IFCRELDEFINESBYTYPE('{}',$,$,$,({objects}),#{ty});\n",
        gid(rel)
    )
}

/// Relationship #rel associating material `material` (a raw reference) with `objects` (raw list).
fn associates(rel: EntityId, objects: &str, material: &str) -> String {
    format!(
        "#{rel}=IFCRELASSOCIATESMATERIAL('{}',$,$,$,({objects}),{material});\n",
        gid(rel)
    )
}

/// Ids of the entries that `query` finds, in the order that search gives them.
fn found(index: &IfcIndex, file: &StepFile, query: &Query) -> Vec<EntityId> {
    index.search(file, query).iter().map(|e| e.id).collect()
}

/// Walls (IFCWALL, groups included) of storey name `storey`.
fn walls_in(index: &IfcIndex, file: &StepFile, storey: &str) -> Vec<EntityId> {
    let query = Query {
        types: vec!["IFCWALL".into()],
        storey: Some(storey.into()),
        ..Query::default()
    };
    found(index, file, &query)
}

/// Walls that have the property `name` with the textual value `value`, in any set.
fn walls_with(index: &IfcIndex, file: &StepFile, name: &str, value: &str) -> Vec<EntityId> {
    let query = Query {
        types: vec!["IFCWALL".into()],
        property: Some(PropertyFilter {
            pset: None,
            name: name.into(),
            value: Some(value.into()),
        }),
        ..Query::default()
    };
    found(index, file, &query)
}

/// A material with a thickness (a layer).
fn layer(name: &str, thickness: f64) -> Material {
    Material {
        name: name.into(),
        thickness: Some(thickness),
    }
}

/// A material that is not a layer.
fn plain(name: &str) -> Material {
    Material {
        name: name.into(),
        thickness: None,
    }
}

/// The materials of element `id`.
fn materials_of(index: &IfcIndex, file: &StepFile, id: EntityId) -> Vec<Material> {
    index.materials(file, id)
}

// ---------- storeys ----------

#[test]
fn storey_name_is_exact_and_ignores_case() {
    // "Level 1" is a part of "Level 10"; an exact name wins, in any letter case.
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &storey(5, "'Level 1'"),
            &storey(6, "'Level 10'"),
            &wall(11, "'A'", "$"),
            &wall(12, "'B'", "$"),
            &contain(20, "#11", 5),
            &contain(21, "#12", 6),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(walls_in(&index, &f, "level 1"), vec![11]);
    assert_eq!(walls_in(&index, &f, "LEVEL 1"), vec![11]);
    assert_eq!(walls_in(&index, &f, "Level 10"), vec![12]);
}

#[test]
fn storey_part_of_name_finds_every_storey_that_has_it() {
    // No storey is named "UPPER" exactly, so every storey whose name contains it is meant.
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &storey(5, "'Upper Level A'"),
            &storey(6, "'Upper Level B'"),
            &storey(7, "'Basement'"),
            &wall(11, "$", "$"),
            &wall(12, "$", "$"),
            &wall(13, "$", "$"),
            &contain(20, "#11", 5),
            &contain(21, "#12", 6),
            &contain(22, "#13", 7),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(walls_in(&index, &f, "UPPER"), vec![11, 12]);
    assert_eq!(walls_in(&index, &f, "Roof"), Vec::<EntityId>::new());
}

// ---------- descriptions ----------

#[test]
fn description_part_ignores_case_and_skips_missing_text() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &wall(11, "$", "'Fire rated A'"),
            &wall(12, "$", "$"),
            &wall(13, "$", "'Load bearing'"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    let by = |text: &str| {
        found(
            &index,
            &f,
            &Query {
                types: vec!["IFCWALL".into()],
                description: Some(text.into()),
                ..Query::default()
            },
        )
    };
    assert_eq!(by("FIRE"), vec![11]);
    assert_eq!(by("bearing"), vec![13]);
    assert_eq!(by("Acoustic"), Vec::<EntityId>::new());
}

// ---------- overridden type properties ----------

/// Wall 11 with type #20 whose set Pset_WallCommon has FireRating 'B'.
/// `own` holds the element's own sets (STEP text, using ids 32 to 34), attached to wall 11.
fn typed_wall(own: &str) -> String {
    [
        METRES.to_string(),
        project("$", "$"),
        wall(11, "$", "$"),
        single(30, "FireRating", "IFCLABEL('B')"),
        pset(31, "Pset_WallCommon", &[30]),
        wall_type(20, "(#31)"),
        typed(35, "#11", 20),
        own.to_string(),
    ]
    .concat()
}

#[test]
fn type_property_is_hidden_by_own_value_of_the_same_set() {
    // The element's own Pset_WallCommon has FireRating 'A', so the type's 'B' does not count.
    let own = [
        single(32, "FireRating", "IFCLABEL('A')"),
        pset(33, "Pset_WallCommon", &[32]),
        defines(34, "#11", 33),
    ]
    .concat();
    let f = file("IFC4", &typed_wall(&own));
    let index = IfcIndex::build(&f);
    assert_eq!(
        walls_with(&index, &f, "FireRating", "B"),
        Vec::<EntityId>::new()
    );
    assert_eq!(walls_with(&index, &f, "FireRating", "A"), vec![11]);
}

#[test]
fn override_ignores_the_case_of_set_and_property_names() {
    let own = [
        single(32, "firerating", "IFCLABEL('A')"),
        pset(33, "pset_wallcommon", &[32]),
        defines(34, "#11", 33),
    ]
    .concat();
    let f = file("IFC4", &typed_wall(&own));
    let index = IfcIndex::build(&f);
    assert_eq!(
        walls_with(&index, &f, "FireRating", "B"),
        Vec::<EntityId>::new()
    );
    let query = Query {
        types: vec!["IFCWALL".into()],
        property: Some(PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "FireRating".into(),
            value: Some("A".into()),
        }),
        ..Query::default()
    };
    assert_eq!(found(&index, &f, &query), vec![11]);
}

#[test]
fn type_property_counts_when_own_set_lacks_that_property() {
    // The element's own Pset_WallCommon has IsExternal only, so FireRating comes from the type.
    let own = [
        single(32, "IsExternal", "IFCBOOLEAN(.T.)"),
        pset(33, "Pset_WallCommon", &[32]),
        defines(34, "#11", 33),
    ]
    .concat();
    let f = file("IFC4", &typed_wall(&own));
    let index = IfcIndex::build(&f);
    assert_eq!(walls_with(&index, &f, "FireRating", "B"), vec![11]);
}

#[test]
fn type_property_counts_when_own_set_has_another_name() {
    // The element's own set has FireRating too, but in Pset_Other: no override.
    let own = [
        single(32, "FireRating", "IFCLABEL('A')"),
        pset(33, "Pset_Other", &[32]),
        defines(34, "#11", 33),
    ]
    .concat();
    let f = file("IFC4", &typed_wall(&own));
    let index = IfcIndex::build(&f);
    assert_eq!(walls_with(&index, &f, "FireRating", "B"), vec![11]);
    assert_eq!(walls_with(&index, &f, "FireRating", "A"), vec![11]);
}

// ---------- type groups ----------

#[test]
fn object_definition_and_root_groups_are_products() {
    assert!(type_matches("IFCOBJECT", "IFCWALL"));
    assert!(type_matches("ifcobjectdefinition", "IFCWALLSTANDARDCASE"));
    assert!(type_matches("IFCROOT", "IFCBUILDINGSTOREY"));
    assert!(type_matches("IFCROOT", "IFCOPENINGELEMENT"));
    assert!(!type_matches("IFCOBJECT", "IFCMATERIAL"));
    assert!(!type_matches(
        "IFCROOT",
        "IFCRELCONTAINEDINSPATIALSTRUCTURE"
    ));
    assert!(!type_matches("IFCOBJECTDEFINITION", "IFCPROPERTYSET"));
}

#[test]
fn search_for_a_type_group_finds_storeys_and_walls() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &storey(5, "'Level 1'"),
            &wall(11, "$", "$"),
            &contain(20, "#11", 5),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    let by_type = |t: &str| {
        found(
            &index,
            &f,
            &Query {
                types: vec![t.into()],
                ..Query::default()
            },
        )
    };
    assert_eq!(by_type("IFCOBJECT"), vec![5, 11]);
    assert_eq!(by_type("IFCROOT"), vec![5, 11]);
}

// ---------- project_name ----------

#[test]
fn project_name_is_the_name_of_the_project() {
    let f = file(
        "IFC4",
        &[METRES, &project("'Office tower'", "'Long name'")].concat(),
    );
    assert_eq!(IfcIndex::build(&f).project_name(&f), Some("Office tower"));
}

#[test]
fn project_name_falls_back_to_the_long_name_and_is_none_without_either() {
    let with_long = file("IFC4", &[METRES, &project("$", "'Long name'")].concat());
    assert_eq!(
        IfcIndex::build(&with_long).project_name(&with_long),
        Some("Long name")
    );
    let bare = file("IFC4", &[METRES, &project("$", "$")].concat());
    assert_eq!(IfcIndex::build(&bare).project_name(&bare), None);
}

#[test]
fn project_name_is_taken_from_the_first_project() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("'First'", "$"),
            "#4=IFCPROJECT('0000000000000000000004',$,'Second',$,$,$,$,$,#3);\n",
        ]
        .concat(),
    );
    assert_eq!(IfcIndex::build(&f).project_name(&f), Some("First"));
}

// ---------- parts ----------

/// Building #10 with storeys 5, 6 and 7 (in that file order).
fn building_with_storeys(relations: &str) -> String {
    [
        METRES.to_string(),
        project("$", "$"),
        "#10=IFCBUILDING('0000000000000000000010',$,'Building',$,$,$,$,$,.ELEMENT.,$,$,$);\n"
            .to_string(),
        storey(5, "'L1'"),
        storey(6, "'L2'"),
        storey(7, "'L3'"),
        relations.to_string(),
    ]
    .concat()
}

#[test]
fn parts_are_what_the_element_aggregates_in_file_order() {
    let relations = "#20=IFCRELAGGREGATES('00000000000000000020',$,$,$,#10,(#5));\n\
                     #21=IFCRELAGGREGATES('00000000000000000021',$,$,$,#10,(#6,#7));\n";
    let f = file("IFC4", &building_with_storeys(relations));
    let index = IfcIndex::build(&f);
    assert_eq!(index.parts(10), &[5, 6, 7]);
    assert_eq!(index.parts(5), &[] as &[EntityId]);
}

#[test]
fn a_part_aggregated_twice_is_listed_once() {
    let relations = "#20=IFCRELAGGREGATES('00000000000000000020',$,$,$,#10,(#5));\n\
                     #21=IFCRELAGGREGATES('00000000000000000021',$,$,$,#10,(#5,#6));\n";
    let f = file("IFC4", &building_with_storeys(relations));
    let index = IfcIndex::build(&f);
    assert_eq!(index.parts(10), &[5, 6]);
}

// ---------- host ----------

#[test]
fn host_of_a_door_is_the_wall_its_opening_is_in() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &wall(11, "$", "$"),
            &door(12, "2100.", "900."),
            "#13=IFCOPENINGELEMENT('00000000000000000013',$,$,$,$,$,$,$,$);\n",
            "#20=IFCRELVOIDSELEMENT('00000000000000000020',$,$,$,#11,#13);\n",
            "#21=IFCRELFILLSELEMENT('00000000000000000021',$,$,$,#13,#12);\n",
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(index.host(12), Some(11));
    assert_eq!(index.host(11), None);
    assert_eq!(index.host(13), None);
}

#[test]
fn host_is_none_without_a_void_or_a_fill() {
    // Door 12 is filled by an opening that voids no wall; door 14 is filled by nothing.
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &door(12, "2100.", "900."),
            &door(14, "2100.", "900."),
            "#13=IFCOPENINGELEMENT('00000000000000000013',$,$,$,$,$,$,$,$);\n",
            "#21=IFCRELFILLSELEMENT('00000000000000000021',$,$,$,#13,#12);\n",
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(index.host(12), None);
    assert_eq!(index.host(14), None);
}

// ---------- overall_size ----------

#[test]
fn overall_size_of_a_door_is_in_model_units_millimetres() {
    // Height 2100 and width 900 millimetres: the model unit is the millimetre, so no scaling.
    let f = file(
        "IFC4",
        &[MILLIMETRES, &project("$", "$"), &door(12, "2100.", "900.")].concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(index.overall_size(&f, 12), Some((900.0, 2100.0)));
}

#[test]
fn overall_size_of_a_window_in_ifc2x3_is_width_then_height() {
    // IFC2X3: OverallHeight is argument 8 and OverallWidth argument 9, as in IFC4.
    let f = file(
        "IFC2X3",
        &[
            METRES,
            &project("$", "$"),
            &format!(
                "#12=IFCWINDOWSTANDARDCASE('{}',$,'W',$,$,$,$,$,1.5,1.2);\n",
                gid(12)
            ),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(index.overall_size(&f, 12), Some((1.2, 1.5)));
}

#[test]
fn overall_size_is_none_for_a_wall_or_a_missing_side() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            &wall(11, "$", "$"),
            &door(12, "$", "900."),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(index.overall_size(&f, 11), None);
    assert_eq!(index.overall_size(&f, 12), None);
}

// ---------- materials ----------

#[test]
fn layer_set_usage_in_ifc2x3_lists_the_layers_from_first_to_last() {
    let f = file(
        "IFC2X3",
        &[
            METRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Brick');\n#22=IFCMATERIAL('Insulation');\n#23=IFCMATERIAL('Plaster');\n\
             #31=IFCMATERIALLAYER(#21,0.1,.F.);\n#32=IFCMATERIALLAYER(#22,0.05,.F.);\n\
             #33=IFCMATERIALLAYER(#23,0.015,.F.);\n\
             #34=IFCMATERIALLAYERSET((#31,#32,#33),'Wall');\n\
             #35=IFCMATERIALLAYERSETUSAGE(#34,.AXIS2.,.POSITIVE.,-0.05);\n",
            &wall(11, "$", "$"),
            &associates(40, "#11", "#35"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(
        materials_of(&index, &f, 11),
        vec![
            layer("Brick", 0.1),
            layer("Insulation", 0.05),
            layer("Plaster", 0.015)
        ]
    );
}

#[test]
fn layers_in_millimetres_keep_their_model_unit_thickness() {
    // Offset layers (IFC4) of 200 and 12.5 millimetres, and a layer set given directly.
    let f = file(
        "IFC4",
        &[
            MILLIMETRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Concrete',$,$);\n#22=IFCMATERIAL('Gypsum',$,$);\n\
             #31=IFCMATERIALLAYERWITHOFFSETS(#21,200.,.F.,$,$,$,$,.AXIS2.,(0.,0.));\n\
             #32=IFCMATERIALLAYER(#22,12.5,.F.,$,$,$,$);\n\
             #33=IFCMATERIALLAYERSET((#31,#32),'Core',$);\n",
            &wall(11, "$", "$"),
            &associates(40, "#11", "#33"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(
        materials_of(&index, &f, 11),
        vec![layer("Concrete", 200.0), layer("Gypsum", 12.5)]
    );
}

#[test]
fn constituent_and_profile_kinds_give_their_materials_in_ifc4() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Steel',$,$);\n#22=IFCMATERIAL('Coating',$,$);\n\
             #31=IFCMATERIALCONSTITUENT('Core',$,#21,0.9,$);\n\
             #32=IFCMATERIALCONSTITUENT('Skin',$,#22,0.1,$);\n\
             #33=IFCMATERIALCONSTITUENTSET('Parts',$,(#31,#32));\n\
             #34=IFCMATERIALPROFILE('Angle',$,#21,$,$,$);\n\
             #35=IFCMATERIALPROFILESET('Profiles',$,(#34),$);\n\
             #36=IFCMATERIALPROFILESETUSAGE(#35,.X.,$);\n",
            &wall(11, "$", "$"),
            &wall(12, "$", "$"),
            &wall(13, "$", "$"),
            &wall(14, "$", "$"),
            &associates(40, "#11", "#33"),
            &associates(41, "#12", "#36"),
            &associates(42, "#13", "#35"),
            &associates(43, "#14", "#34"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(
        materials_of(&index, &f, 11),
        vec![plain("Steel"), plain("Coating")]
    );
    assert_eq!(materials_of(&index, &f, 12), vec![plain("Steel")]);
    assert_eq!(materials_of(&index, &f, 13), vec![plain("Steel")]);
    assert_eq!(materials_of(&index, &f, 14), vec![plain("Steel")]);
}

#[test]
fn material_list_and_bare_material_and_bare_layer_in_ifc2x3() {
    let f = file(
        "IFC2X3",
        &[
            METRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Brick');\n#22=IFCMATERIAL('Insulation');\n\
             #31=IFCMATERIALLIST((#21,#22));\n\
             #32=IFCMATERIALLAYER(#22,0.2,.F.);\n",
            &wall(11, "$", "$"),
            &wall(12, "$", "$"),
            &wall(13, "$", "$"),
            &associates(40, "#11", "#31"),
            &associates(41, "#12", "#21"),
            &associates(42, "#13", "#32"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(
        materials_of(&index, &f, 11),
        vec![plain("Brick"), plain("Insulation")]
    );
    assert_eq!(materials_of(&index, &f, 12), vec![plain("Brick")]);
    assert_eq!(materials_of(&index, &f, 13), vec![layer("Insulation", 0.2)]);
}

#[test]
fn own_material_overrides_the_type_material() {
    // Wall 11 has none of its own, so Brick comes from its type 20; wall 12 has Insulation.
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Brick',$,$);\n#22=IFCMATERIAL('Insulation',$,$);\n",
            &wall(11, "$", "$"),
            &wall(12, "$", "$"),
            &wall_type(20, "()"),
            &typed(42, "#11,#12", 20),
            &associates(40, "#20", "#21"),
            &associates(41, "#12", "#22"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(materials_of(&index, &f, 11), vec![plain("Brick")]);
    assert_eq!(materials_of(&index, &f, 12), vec![plain("Insulation")]);
}

#[test]
fn profile_set_usage_tapering_gives_the_start_profile_materials() {
    let f = file(
        "IFC4",
        &[
            METRES,
            &project("$", "$"),
            "#21=IFCMATERIAL('Steel',$,$);\n\
             #34=IFCMATERIALPROFILE('Angle',$,#21,$,$,$);\n\
             #35=IFCMATERIALPROFILESET('Profiles',$,(#34),$);\n\
             #37=IFCMATERIALPROFILESETUSAGETAPERING(#35,.X.,$,$,$);\n",
            &wall(11, "$", "$"),
            &associates(40, "#11", "#37"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(materials_of(&index, &f, 11), vec![plain("Steel")]);
}

#[test]
fn numbers_in_the_same_place_of_another_type_are_no_size() {
    // A stair flight has numbers where a door has its height and width.
    let f = file(
        "IFC4",
        &format!(
            "#12=IFCSTAIRFLIGHT('{}',$,'F',$,$,$,$,$,12,11,0.18,0.28,$);\n",
            gid(12)
        ),
    );
    assert_eq!(IfcIndex::build(&f).overall_size(&f, 12), None);
}

#[test]
fn the_first_material_of_an_element_counts() {
    let f = file(
        "IFC4",
        &[
            wall(12, "'W'", "$"),
            "#20=IFCMATERIAL('Concrete',$,$);\n#21=IFCMATERIAL('Paint',$,$);\n".to_string(),
            associates(30, "#12", "#20"),
            associates(31, "#12", "#21"),
        ]
        .concat(),
    );
    let index = IfcIndex::build(&f);
    assert_eq!(materials_of(&index, &f, 12), [plain("Concrete")]);
}

#[test]
fn openings_are_those_of_the_element_and_of_the_whole_it_is_a_part_of() {
    let opening =
        |id: EntityId| format!("#{id}=IFCOPENINGELEMENT('{}',$,'O',$,$,$,$,$);\n", gid(id));
    let voids = |rel: EntityId, host: EntityId, opening: EntityId| {
        format!(
            "#{rel}=IFCRELVOIDSELEMENT('{}',$,$,$,#{host},#{opening});\n",
            gid(rel)
        )
    };
    let aggregates = |rel: EntityId, whole: EntityId, part: EntityId| {
        format!(
            "#{rel}=IFCRELAGGREGATES('{}',$,$,$,#{whole},(#{part}));\n",
            gid(rel)
        )
    };
    let mut body = String::new();
    for id in [10, 11, 12, 13] {
        body.push_str(&wall(id, "'W'", "$"));
    }
    for id in [20, 21, 22, 23] {
        body.push_str(&opening(id));
    }
    // The wall #10 has the openings #21 and #20, in that order, #20 named twice; its layer #11 has
    // #22 of its own. #23 is claimed by #12 first, so it is not one of #13.
    body.push_str(&voids(30, 10, 21));
    body.push_str(&voids(31, 10, 20));
    body.push_str(&voids(32, 10, 20));
    body.push_str(&voids(33, 11, 22));
    body.push_str(&voids(34, 12, 23));
    body.push_str(&voids(35, 13, 23));
    body.push_str(&aggregates(40, 10, 11));
    let file = file("IFC4", &body);
    let index = IfcIndex::build(&file);
    assert_eq!(index.openings(10), [21, 20]);
    assert_eq!(index.openings(11), [22, 21, 20]);
    assert_eq!(index.openings(12), [23]);
    assert!(index.openings(13).is_empty());
    assert!(index.openings(20).is_empty() && index.openings(999).is_empty());
}

#[test]
fn openings_end_in_a_loop_of_parts() {
    // Two walls that are each a part of the other: malformed, but it must end.
    let body = format!(
        "{}{}#20=IFCOPENINGELEMENT('{}',$,'O',$,$,$,$,$);\n\
         #30=IFCRELVOIDSELEMENT('{}',$,$,$,#11,#20);\n\
         #40=IFCRELAGGREGATES('{}',$,$,$,#10,(#11));\n#41=IFCRELAGGREGATES('{}',$,$,$,#11,(#10));\n",
        wall(10, "'A'", "$"),
        wall(11, "'B'", "$"),
        gid(20),
        gid(30),
        gid(40),
        gid(41)
    );
    let file = file("IFC4", &body);
    let index = IfcIndex::build(&file);
    assert_eq!(index.openings(10), [20]);
    assert_eq!(index.openings(11), [20]);
}

#[test]
fn a_type_means_the_types_that_are_derived_from_it() {
    // One of each kind of element that the tables of v0.4.3 did not have, and the groups that they
    // are in, by IFC2X3, IFC4 and IFC4X3.
    for (group, member) in [
        ("IfcDistributionFlowElement", "IfcDuctSegment"),
        ("IfcFlowController", "IfcValve"),
        ("IfcFlowMovingDevice", "IfcPump"),
        ("IfcFlowTreatmentDevice", "IfcDuctSilencer"),
        ("IfcFlowTerminal", "IfcSpaceHeater"),
        ("IfcFlowTerminal", "IfcStackTerminal"),
        ("IfcFlowFitting", "IfcJunctionBox"),
        ("IfcEnergyConversionDevice", "IfcTransformer"),
        ("IfcDistributionControlElement", "IfcFlowInstrument"),
        ("IfcDistributionElement", "IfcDistributionChamberElement"),
        ("IfcElementComponent", "IfcBuildingElementPart"),
        ("IfcElementComponent", "IfcReinforcingBar"),
        ("IfcReinforcingElement", "IfcTendonAnchor"),
        ("IfcFlowController", "IfcElectricDistributionPoint"),
        ("IfcElement", "IfcElectricalElement"),
        ("IfcBuiltElement", "IfcRail"),
        ("IfcBuiltElement", "IfcWall"),
        ("IfcBuildingElement", "IfcRail"),
        ("IfcDeepFoundation", "IfcPile"),
        ("IfcElement", "IfcProjectionElement"),
    ] {
        assert!(type_matches(group, member), "{member} is an {group}");
        assert!(type_matches(&group.to_uppercase(), &member.to_uppercase()));
        assert!(!type_matches(member, group), "{group} is no {member}");
        assert!(type_matches("IfcProduct", member), "{member}");
    }
    for (group, other) in [
        ("IfcFlowTerminal", "IfcValve"),
        ("IfcBuildingElement", "IfcReinforcingBar"),
        ("IfcBuildingElement", "IfcBuildingElementPart"),
        ("IfcElement", "IfcStructuralCurveMember"),
        ("IfcElement", "IfcDistributionPort"),
        ("IfcProduct", "IfcDistributionPort"),
        ("IfcElement", "IfcFoo"),
        ("IfcFoo", "IfcWall"),
    ] {
        assert!(!type_matches(group, other), "{other} is no {group}");
    }
}

#[test]
fn elements_of_every_product_type_are_listed() {
    let types = [
        "IfcJunctionBox",
        "IfcDistributionChamberElement",
        "IfcElectricDistributionBoard",
        "IfcMedicalDevice",
        "IfcPavement",
        "IfcTendonAnchor",
        "IfcStructuralCurveMember",
        "IfcElectricDistributionPoint",
    ];
    let mut body = String::new();
    for (id, name) in (10..).zip(types) {
        body.push_str(&format!(
            "#{id}={}('{}',$,'E',$,$,$,$,$,$);\n",
            name.to_uppercase(),
            gid(id)
        ));
    }
    body.push_str(&format!(
        "#30=IFCDISTRIBUTIONPORT('{}',$,'P',$,$,$,$,$);\n",
        gid(30)
    ));
    body.push_str(&format!(
        "#31=IFCEARTHWORKSCUT('{}',$,'C',$,$,$,$,$,$);\n",
        gid(31)
    ));
    body.push_str(&format!(
        "#32=IFCMARINEPART('{}',$,'M',$,$,$,$,$,$,$,$);\n",
        gid(32)
    ));
    let file = file("IFC4X3_ADD2", &body);
    let index = IfcIndex::build(&file);
    let listed: Vec<&str> = index
        .elements()
        .iter()
        .map(|e| e.ifc_type.as_str())
        .collect();
    assert_eq!(listed, types);
    let spatial: Vec<&str> = index
        .spatial()
        .iter()
        .map(|e| e.ifc_type.as_str())
        .collect();
    assert_eq!(spatial, ["IfcMarinePart"]);
}

#[test]
fn a_text_is_told_from_a_global_id_by_its_type() {
    for name in [
        "IfcSurfaceStyle",
        "IFCPRODUCTDEFINITIONSHAPE",
        "IfcColourRgb",
        "IfcPropertySingleValue",
        "IfcQuantityArea",
        "ifcmaterial",
        "IfcOrganization",
        "IfcPresentationLayerWithStyle",
        // Neighbours whose order depends on the case: a table sorted the other way loses them.
        "IfcExternalReferenceRelationship",
        "IfcExternallyDefinedHatchStyle",
        "IfcExternallyDefinedSurfaceStyle",
    ] {
        assert!(plumb_ifc::starts_with_text(name), "{name}");
    }
    for name in [
        "IfcWall",
        "IfcPropertySet",
        "IfcRelAggregates",
        "IfcProject",
        "IfcWallType",
        "IfcLocalPlacement",
        "IfcFoo",
    ] {
        assert!(!plumb_ifc::starts_with_text(name), "{name}");
    }
}

#[test]
fn an_empty_text_in_a_json_query_means_none() {
    // Programs that fill in a form often send every field.
    let query: Query = serde_json::from_str(
        r#"{"types": [], "name": "", "global_ids": [], "storey": "", "description": "",
            "property": {"pset": "", "name": "Mark", "value": ""}}"#,
    )
    .unwrap();
    let filter = query.property.clone().unwrap();
    assert_eq!(filter.pset, None);
    // An empty value asks for something: "without a mark" is not "with any mark".
    assert_eq!(filter.value.as_deref(), Some(""));
    let rest = Query {
        property: None,
        ..query
    };
    assert_eq!(rest, Query::default());
}

#[test]
fn blank_entries_of_a_json_query_mean_nothing() {
    let query: Query = serde_json::from_str(
        r#"{"types": ["", "IfcWall", " "], "global_ids": [""], "property": {"name": "", "pset": ""}}"#,
    )
    .unwrap();
    let wall = Query {
        types: vec!["IfcWall".into()],
        ..Query::default()
    };
    assert_eq!(query, wall);
}

#[test]
fn an_ifc2x3_file_has_the_groups_of_ifc2x3() {
    let mut body = String::new();
    for (id, name) in [
        (10, "IFCREINFORCINGBAR"),
        (11, "IFCBUILDINGELEMENTPART"),
        (12, "IFCMECHANICALFASTENER"),
        (13, "IFCTENDONANCHOR"),
        (14, "IFCWALL"),
    ] {
        body.push_str(&format!("#{id}={name}('{}',$,'E',$,$,$,$,$);\n", gid(id)));
    }
    let found_in = |schema: &str, types: &str| {
        let file = file(schema, &body);
        let query = Query {
            types: vec![types.into()],
            ..Query::default()
        };
        found(&IfcIndex::build(&file), &file, &query)
    };
    for (group, old, new) in [
        ("IfcBuildingElement", vec![10, 11, 13, 14], vec![14]),
        ("IfcBuildingElementComponent", vec![10, 11, 13], vec![]),
        ("IfcFastener", vec![12], vec![]),
        ("IfcElementComponent", vec![12], vec![10, 11, 12, 13]),
        ("IfcReinforcingElement", vec![10, 13], vec![10, 13]),
        (
            "IfcElement",
            vec![10, 11, 12, 13, 14],
            vec![10, 11, 12, 13, 14],
        ),
    ] {
        assert_eq!(found_in("IFC2X3", group), old, "{group} in IFC2X3");
        assert_eq!(found_in("IFC4", group), new, "{group} in IFC4");
    }
}

#[test]
fn an_empty_value_finds_what_has_none() {
    // 10 has a rating, 11 has it empty, 12 has it as $, 13 has blanks, 14 does not have it, 15 has
    // it by its type, 16 has the type's hidden by an empty one of its own.
    let ids = [10, 11, 12, 13, 14, 15, 16];
    let mut body: String = ids.map(|id| wall(id, "'W'", "$")).concat();
    for (k, value) in [
        (10, "IFCLABEL('60')"),
        (11, "IFCLABEL('')"),
        (12, "$"),
        (13, "IFCLABEL('  ')"),
        (16, "IFCLABEL('')"),
    ] {
        body += &single(100 + k, "FireRating", value);
        body += &pset(200 + k, "Pset_WallCommon", &[100 + k]);
        body += &defines(300 + k, &format!("#{k}"), 200 + k);
    }
    body += &single(400, "FireRating", "IFCLABEL('90')");
    body += &pset(401, "Pset_WallCommon", &[400]);
    body += &wall_type(402, "(#401)");
    body += &typed(403, "#15,#16", 402);
    let file = file("IFC4", &body);
    let index = IfcIndex::build(&file);
    assert_eq!(
        walls_with(&index, &file, "FireRating", ""),
        [11, 12, 13, 14, 16]
    );
    let in_set = |pset: &str| Query {
        property: Some(PropertyFilter {
            pset: Some(pset.into()),
            name: "FireRating".into(),
            value: Some(String::new()),
        }),
        ..Query::default()
    };
    assert_eq!(
        found(&index, &file, &in_set("Pset_WallCommon")),
        [11, 12, 13, 14, 16]
    );
    assert_eq!(found(&index, &file, &in_set("Pset_Other")), ids);
}

#[test]
fn a_number_out_of_range_is_told_as_text() {
    let mut body = wall(10, "'W'", "$");
    body += &single(20, "Load", "IFCREAL(1.E+400)");
    body += &pset(21, "Loads", &[20]);
    body += &defines(22, "#10", 21);
    let file = file("IFC4", &body);
    let index = IfcIndex::build(&file);
    let sets = index.property_sets(&file, 10);
    let json = serde_json::to_string(&sets[0].properties).unwrap();
    assert!(json.contains("inf") && !json.contains("null"), "{json}");
}
