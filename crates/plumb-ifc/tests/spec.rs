//! Independent acceptance suite for `plumb-ifc`.
//!
//! Black-box: only the public API of `plumb-ifc`, `plumb-step` and std is used.
//! Every expected value is derived from docs/ARCHITECTURE.md, section "plumb-ifc".

use plumb_ifc::{
    canonical_type_name, global_id_to_u128, is_opening_type, is_product_type, is_spatial_type,
    length_unit_scale, new_global_id, type_matches, u128_to_global_id, ElementInfo, IfcIndex,
    PropValue, PropertyFilter, PropertySet, Query, StoreyInfo,
};
use plumb_step::{EntityId, StepFile};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse(text: &str) -> StepFile {
    StepFile::parse(text.as_bytes()).expect("test model must parse")
}

/// Wraps DATA lines into a complete Part 21 file with the given FILE_SCHEMA.
fn ifc(schema: &str, data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('spec.ifc','',(''),(''),'','','');\n\
         FILE_SCHEMA(('{schema}'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn build(schema: &str, data: &str) -> (StepFile, IfcIndex) {
    let file = parse(&ifc(schema, data));
    let index = IfcIndex::build(&file);
    (file, index)
}

fn element(index: &IfcIndex, id: EntityId) -> &ElementInfo {
    index
        .element(id)
        .unwrap_or_else(|| panic!("no element or spatial entry #{id}"))
}

fn element_ids(index: &IfcIndex) -> Vec<EntityId> {
    index.elements().iter().map(|e| e.id).collect()
}

fn spatial_ids(index: &IfcIndex) -> Vec<EntityId> {
    index.spatial().iter().map(|e| e.id).collect()
}

fn hits(file: &StepFile, index: &IfcIndex, query: &Query) -> Vec<EntityId> {
    index.search(file, query).iter().map(|e| e.id).collect()
}

fn types(names: &[&str]) -> Query {
    Query {
        types: names.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn prop_filter(pset: Option<&str>, name: &str, value: Option<&str>) -> PropertyFilter {
    PropertyFilter {
        pset: pset.map(str::to_string),
        name: name.to_string(),
        value: value.map(str::to_string),
    }
}

fn prop_query(pset: Option<&str>, name: &str, value: Option<&str>) -> Query {
    Query {
        property: Some(prop_filter(pset, name, value)),
        ..Default::default()
    }
}

/// Relative tolerance 1e-9, absolute floor 1e-9 for expected values below 1.
fn assert_close(actual: f64, expected: f64) {
    let tol = 1e-9 * expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual}"
    );
}

/// Pure relative tolerance of 1e-9 (for very small or very large expected values).
fn assert_rel(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs(),
        "expected {expected}, got {actual}"
    );
}

/// Length scale of a file whose project points at assignment `#9` with the given unit defs.
fn scale_of(schema: &str, defs: &str, assignment_list: &str) -> f64 {
    let data = format!(
        "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,#9);\n#9=IFCUNITASSIGNMENT({assignment_list});\n{defs}"
    );
    length_unit_scale(&parse(&ifc(schema, &data)))
}

/// Office model: IFC4, two storeys, a space, walls, door, slab and window, with property sets.
///   site #10 > building #11 > storeys #12 (L1, 0) and #13 (L2, 3000); space #14 under #12.
///   W1 #20 (IfcWallStandardCase, L1), W2 #21 (IfcWall, L2), D1 #22 (IfcDoorStandardCase, L1),
///   SL1 #23 (IfcSlab, no name, L1), WN1 #24 (IfcWindow, L2).
const OFFICE: &str = r#"
#1=IFCPROJECT('PRJ',$,'Office',$,$,$,$,$,$);
#10=IFCSITE('SITE',$,'Site',$,$,$,$,$,.ELEMENT.,$,$,$,$,$);
#11=IFCBUILDING('BLDG',$,'Main Building',$,$,$,$,$,.ELEMENT.,$,$,$);
#12=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,'Ground floor',.ELEMENT.,0.);
#13=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);
#14=IFCSPACE('SP101',$,'Office 101',$,$,$,$,$,.ELEMENT.,$,$);
#20=IFCWALLSTANDARDCASE('W1',$,'Exterior Wall',$,'Basic',$,$,'W-01');
#21=IFCWALL('W2',$,'Interior partition',$,$,$,$,$);
#22=IFCDOORSTANDARDCASE('D1',$,'Entrance Door',$,$,$,$,'D-01');
#23=IFCSLAB('SL1',$,$,$,$,$,$,$,.FLOOR.);
#24=IFCWINDOW('WN1',$,'Window A',$,$,$,$,'WIN-01');
#30=IFCRELAGGREGATES('AG1',$,$,$,#10,(#11));
#31=IFCRELAGGREGATES('AG2',$,$,$,#11,(#12,#13));
#32=IFCRELAGGREGATES('AG3',$,$,$,#12,(#14));
#33=IFCRELCONTAINEDINSPATIALSTRUCTURE('CT1',$,$,$,(#20,#22,#23),#12);
#34=IFCRELCONTAINEDINSPATIALSTRUCTURE('CT2',$,$,$,(#21,#24),#13);
#40=IFCPROPERTYSET('PS1',$,'Pset_WallCommon',$,(#41,#42));
#41=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);
#42=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);
#43=IFCRELDEFINESBYPROPERTIES('PR1',$,$,$,(#20),#40);
#44=IFCPROPERTYSET('PS2',$,'Pset_DoorCommon',$,(#45));
#45=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('30MIN'),$);
#46=IFCRELDEFINESBYPROPERTIES('PR2',$,$,$,(#22),#44);
#47=IFCELEMENTQUANTITY('Q1',$,'Qto_WallBaseQuantities',$,$,(#48));
#48=IFCQUANTITYLENGTH('Length',$,$,4.5);
#49=IFCRELDEFINESBYPROPERTIES('PR3',$,$,$,(#20),#47);
"#;

fn office() -> (StepFile, IfcIndex) {
    build("IFC4", OFFICE)
}

/// Property value model: walls #10 and #11 share pset #20 (Height, Note) and #22 (Count, Flag);
/// wall #12 has no property sets.
const VALUES: &str = r#"
#1=IFCPROJECT('P',$,'P',$,$,$,$,$,$);
#10=IFCWALL('WA',$,'Wall A',$,$,$,$,$);
#11=IFCWALL('WB',$,'Wall B',$,$,$,$,$);
#12=IFCWALL('WC',$,'Wall C',$,$,$,$,$);
#20=IFCPROPERTYSET('PS_A',$,'Pset_A',$,(#21,#23));
#21=IFCPROPERTYSINGLEVALUE('Height',$,IFCREAL(1000.0),$);
#22=IFCPROPERTYSET('PS_B',$,'Pset_B',$,(#24,#25));
#23=IFCPROPERTYSINGLEVALUE('Note',$,$,$);
#24=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(42),$);
#25=IFCPROPERTYSINGLEVALUE('Flag',$,IFCBOOLEAN(.F.),$);
#30=IFCRELDEFINESBYPROPERTIES('R1',$,$,$,(#10,#11),(#20,#22));
"#;

// ---------------------------------------------------------------------------
// Canonical names
// ---------------------------------------------------------------------------

fn check_canonical(cases: &[(&str, &str)]) {
    for &(raw, want) in cases {
        assert_eq!(canonical_type_name(raw), want, "canonical name of {raw}");
    }
}

#[test]
fn canonical_names_walls_slabs_and_structure() {
    check_canonical(&[
        ("IFCWALL", "IfcWall"),
        ("IFCWALLSTANDARDCASE", "IfcWallStandardCase"),
        ("IFCWALLELEMENTEDCASE", "IfcWallElementedCase"),
        ("IFCCURTAINWALL", "IfcCurtainWall"),
        ("IFCSLAB", "IfcSlab"),
        ("IFCSLABSTANDARDCASE", "IfcSlabStandardCase"),
        ("IFCSLABELEMENTEDCASE", "IfcSlabElementedCase"),
        ("IFCROOF", "IfcRoof"),
        ("IFCCOLUMN", "IfcColumn"),
        ("IFCCOLUMNSTANDARDCASE", "IfcColumnStandardCase"),
        ("IFCBEAM", "IfcBeam"),
        ("IFCBEAMSTANDARDCASE", "IfcBeamStandardCase"),
        ("IFCMEMBER", "IfcMember"),
        ("IFCMEMBERSTANDARDCASE", "IfcMemberStandardCase"),
        ("IFCPLATE", "IfcPlate"),
        ("IFCPLATESTANDARDCASE", "IfcPlateStandardCase"),
        ("IFCFOOTING", "IfcFooting"),
        ("IFCPILE", "IfcPile"),
        ("IFCCHIMNEY", "IfcChimney"),
        ("IFCRAILING", "IfcRailing"),
        ("IFCCOVERING", "IfcCovering"),
        ("IFCSTAIR", "IfcStair"),
        ("IFCSTAIRFLIGHT", "IfcStairFlight"),
        ("IFCRAMP", "IfcRamp"),
        ("IFCRAMPFLIGHT", "IfcRampFlight"),
        ("IFCSHADINGDEVICE", "IfcShadingDevice"),
    ]);
}

#[test]
fn canonical_names_openings_doors_windows_and_assemblies() {
    check_canonical(&[
        ("IFCDOOR", "IfcDoor"),
        ("IFCDOORSTANDARDCASE", "IfcDoorStandardCase"),
        ("IFCWINDOW", "IfcWindow"),
        ("IFCWINDOWSTANDARDCASE", "IfcWindowStandardCase"),
        ("IFCOPENINGELEMENT", "IfcOpeningElement"),
        ("IFCOPENINGSTANDARDCASE", "IfcOpeningStandardCase"),
        ("IFCVOIDINGFEATURE", "IfcVoidingFeature"),
        ("IFCBUILDINGELEMENTPROXY", "IfcBuildingElementProxy"),
        ("IFCBUILDINGELEMENTPART", "IfcBuildingElementPart"),
        ("IFCELEMENTASSEMBLY", "IfcElementAssembly"),
        ("IFCELEMENTCOMPONENT", "IfcElementComponent"),
        ("IFCFURNISHINGELEMENT", "IfcFurnishingElement"),
        ("IFCFURNITURE", "IfcFurniture"),
        ("IFCSYSTEMFURNITUREELEMENT", "IfcSystemFurnitureElement"),
        ("IFCTRANSPORTELEMENT", "IfcTransportElement"),
        ("IFCDISCRETEACCESSORY", "IfcDiscreteAccessory"),
        ("IFCFASTENER", "IfcFastener"),
        ("IFCMECHANICALFASTENER", "IfcMechanicalFastener"),
        ("IFCREINFORCINGBAR", "IfcReinforcingBar"),
        ("IFCREINFORCINGMESH", "IfcReinforcingMesh"),
        ("IFCTENDON", "IfcTendon"),
    ]);
}

#[test]
fn canonical_names_spatial_structure_and_project() {
    check_canonical(&[
        ("IFCPROJECT", "IfcProject"),
        ("IFCSITE", "IfcSite"),
        ("IFCBUILDING", "IfcBuilding"),
        ("IFCBUILDINGSTOREY", "IfcBuildingStorey"),
        ("IFCSPACE", "IfcSpace"),
        ("IFCEXTERNALSPATIALELEMENT", "IfcExternalSpatialElement"),
        ("IFCSPATIALZONE", "IfcSpatialZone"),
        ("IFCFACILITY", "IfcFacility"),
        ("IFCFACILITYPART", "IfcFacilityPart"),
        ("IFCBRIDGE", "IfcBridge"),
        ("IFCBRIDGEPART", "IfcBridgePart"),
        ("IFCROAD", "IfcRoad"),
        ("IFCROADPART", "IfcRoadPart"),
        ("IFCRAILWAY", "IfcRailway"),
        ("IFCRAILWAYPART", "IfcRailwayPart"),
        ("IFCMARINEFACILITY", "IfcMarineFacility"),
    ]);
}

#[test]
fn canonical_names_flow_segments_fittings_and_terminals() {
    check_canonical(&[
        ("IFCFLOWSEGMENT", "IfcFlowSegment"),
        ("IFCFLOWFITTING", "IfcFlowFitting"),
        ("IFCFLOWTERMINAL", "IfcFlowTerminal"),
        ("IFCDUCTSEGMENT", "IfcDuctSegment"),
        ("IFCDUCTFITTING", "IfcDuctFitting"),
        ("IFCDUCTSILENCER", "IfcDuctSilencer"),
        ("IFCPIPESEGMENT", "IfcPipeSegment"),
        ("IFCPIPEFITTING", "IfcPipeFitting"),
        ("IFCCABLECARRIERSEGMENT", "IfcCableCarrierSegment"),
        ("IFCCABLECARRIERFITTING", "IfcCableCarrierFitting"),
        ("IFCCABLESEGMENT", "IfcCableSegment"),
        ("IFCCABLEFITTING", "IfcCableFitting"),
        ("IFCAIRTERMINAL", "IfcAirTerminal"),
        ("IFCAIRTERMINALBOX", "IfcAirTerminalBox"),
        ("IFCSANITARYTERMINAL", "IfcSanitaryTerminal"),
        ("IFCWASTETERMINAL", "IfcWasteTerminal"),
        ("IFCFIRESUPPRESSIONTERMINAL", "IfcFireSuppressionTerminal"),
    ]);
}

#[test]
fn canonical_names_mep_devices_controls_and_electrical() {
    check_canonical(&[
        ("IFCFLOWCONTROLLER", "IfcFlowController"),
        ("IFCFLOWMOVINGDEVICE", "IfcFlowMovingDevice"),
        ("IFCFLOWSTORAGEDEVICE", "IfcFlowStorageDevice"),
        ("IFCFLOWTREATMENTDEVICE", "IfcFlowTreatmentDevice"),
        ("IFCENERGYCONVERSIONDEVICE", "IfcEnergyConversionDevice"),
        ("IFCDISTRIBUTIONELEMENT", "IfcDistributionElement"),
        ("IFCDISTRIBUTIONFLOWELEMENT", "IfcDistributionFlowElement"),
        (
            "IFCDISTRIBUTIONCONTROLELEMENT",
            "IfcDistributionControlElement",
        ),
        ("IFCDAMPER", "IfcDamper"),
        ("IFCFAN", "IfcFan"),
        ("IFCVALVE", "IfcValve"),
        ("IFCPUMP", "IfcPump"),
        ("IFCTANK", "IfcTank"),
        ("IFCUNITARYEQUIPMENT", "IfcUnitaryEquipment"),
        ("IFCBOILER", "IfcBoiler"),
        ("IFCCHILLER", "IfcChiller"),
        ("IFCCOIL", "IfcCoil"),
        ("IFCHEATEXCHANGER", "IfcHeatExchanger"),
        ("IFCSPACEHEATER", "IfcSpaceHeater"),
        ("IFCLIGHTFIXTURE", "IfcLightFixture"),
        ("IFCLAMP", "IfcLamp"),
        ("IFCOUTLET", "IfcOutlet"),
        ("IFCSWITCHINGDEVICE", "IfcSwitchingDevice"),
        ("IFCELECTRICAPPLIANCE", "IfcElectricAppliance"),
        ("IFCSENSOR", "IfcSensor"),
        ("IFCALARM", "IfcAlarm"),
        ("IFCCONTROLLER", "IfcController"),
        ("IFCACTUATOR", "IfcActuator"),
    ]);
}

#[test]
fn canonical_names_civil_generic_and_annotation() {
    check_canonical(&[
        ("IFCGEOGRAPHICELEMENT", "IfcGeographicElement"),
        ("IFCCIVILELEMENT", "IfcCivilElement"),
        ("IFCVIRTUALELEMENT", "IfcVirtualElement"),
        ("IFCANNOTATION", "IfcAnnotation"),
        ("IFCGRID", "IfcGrid"),
        ("IFCPROXY", "IfcProxy"),
    ]);
}

#[test]
fn canonical_fallback_unknown_ifc_name_is_camel_cased() {
    // "IFC" + next char upper + rest lower.
    check_canonical(&[("IFCFOOBAR", "IfcFoobar"), ("IFCXYZ", "IfcXyz")]);
}

#[test]
fn canonical_fallback_non_ifc_name_is_capitalised() {
    // First character upper, rest lower.
    check_canonical(&[("WIDGET", "Widget"), ("FOO", "Foo")]);
}

#[test]
fn canonical_name_accepts_any_case_on_input() {
    // All type-name arguments are ASCII case-insensitive.
    check_canonical(&[
        ("ifcwallstandardcase", "IfcWallStandardCase"),
        ("IfcSite", "IfcSite"),
    ]);
}

// ---------------------------------------------------------------------------
// Product, spatial and opening tables
// ---------------------------------------------------------------------------

fn assert_all(pred: impl Fn(&str) -> bool, names: &[&str], what: &str) {
    for &name in names {
        assert!(pred(name), "{what}: {name} should hold");
    }
}

fn assert_none(pred: impl Fn(&str) -> bool, names: &[&str], what: &str) {
    for &name in names {
        assert!(!pred(name), "{what}: {name} should not hold");
    }
}

#[test]
fn product_table_walls_slabs_structure_and_envelope() {
    assert_all(
        is_product_type,
        &[
            "IFCWALL",
            "IFCWALLSTANDARDCASE",
            "IFCWALLELEMENTEDCASE",
            "IFCCURTAINWALL",
            "IFCSLAB",
            "IFCSLABSTANDARDCASE",
            "IFCSLABELEMENTEDCASE",
            "IFCROOF",
            "IFCCOLUMN",
            "IFCCOLUMNSTANDARDCASE",
            "IFCBEAM",
            "IFCBEAMSTANDARDCASE",
            "IFCMEMBER",
            "IFCMEMBERSTANDARDCASE",
            "IFCPLATE",
            "IFCPLATESTANDARDCASE",
            "IFCDOOR",
            "IFCDOORSTANDARDCASE",
            "IFCWINDOW",
            "IFCWINDOWSTANDARDCASE",
        ],
        "product",
    );
}

#[test]
fn product_table_stairs_ramps_coverings_and_foundations() {
    assert_all(
        is_product_type,
        &[
            "IFCSTAIR",
            "IFCSTAIRFLIGHT",
            "IFCRAMP",
            "IFCRAMPFLIGHT",
            "IFCRAILING",
            "IFCCOVERING",
            "IFCFOOTING",
            "IFCPILE",
            "IFCCHIMNEY",
            "IFCSHADINGDEVICE",
            "IFCBUILDINGELEMENTPROXY",
            "IFCBUILDINGELEMENTPART",
            "IFCELEMENTASSEMBLY",
            "IFCFURNISHINGELEMENT",
            "IFCFURNITURE",
            "IFCSYSTEMFURNITUREELEMENT",
            "IFCTRANSPORTELEMENT",
            "IFCDISCRETEACCESSORY",
            "IFCFASTENER",
            "IFCMECHANICALFASTENER",
            "IFCREINFORCINGBAR",
            "IFCREINFORCINGMESH",
            "IFCTENDON",
        ],
        "product",
    );
}

#[test]
fn product_table_distribution_flow_and_duct_pipe_cable_families() {
    assert_all(
        is_product_type,
        &[
            "IFCDISTRIBUTIONELEMENT",
            "IFCDISTRIBUTIONFLOWELEMENT",
            "IFCDISTRIBUTIONCONTROLELEMENT",
            "IFCFLOWSEGMENT",
            "IFCFLOWFITTING",
            "IFCFLOWTERMINAL",
            "IFCFLOWCONTROLLER",
            "IFCFLOWMOVINGDEVICE",
            "IFCFLOWSTORAGEDEVICE",
            "IFCFLOWTREATMENTDEVICE",
            "IFCENERGYCONVERSIONDEVICE",
            "IFCDUCTSEGMENT",
            "IFCDUCTFITTING",
            "IFCDUCTSILENCER",
            "IFCAIRTERMINAL",
            "IFCAIRTERMINALBOX",
            "IFCDAMPER",
            "IFCFAN",
            "IFCPIPESEGMENT",
            "IFCPIPEFITTING",
            "IFCVALVE",
            "IFCPUMP",
            "IFCTANK",
            "IFCSANITARYTERMINAL",
            "IFCWASTETERMINAL",
            "IFCFIRESUPPRESSIONTERMINAL",
            "IFCCABLECARRIERSEGMENT",
            "IFCCABLECARRIERFITTING",
            "IFCCABLESEGMENT",
            "IFCCABLEFITTING",
        ],
        "product",
    );
}

#[test]
fn product_table_electrical_hvac_generic_and_annotation() {
    assert_all(
        is_product_type,
        &[
            "IFCLIGHTFIXTURE",
            "IFCLAMP",
            "IFCOUTLET",
            "IFCSWITCHINGDEVICE",
            "IFCELECTRICAPPLIANCE",
            "IFCSENSOR",
            "IFCALARM",
            "IFCCONTROLLER",
            "IFCACTUATOR",
            "IFCUNITARYEQUIPMENT",
            "IFCBOILER",
            "IFCCHILLER",
            "IFCCOIL",
            "IFCHEATEXCHANGER",
            "IFCSPACEHEATER",
            "IFCELEMENTCOMPONENT",
            "IFCGEOGRAPHICELEMENT",
            "IFCCIVILELEMENT",
            "IFCVIRTUALELEMENT",
            "IFCANNOTATION",
            "IFCGRID",
            "IFCPROXY",
        ],
        "product",
    );
}

#[test]
fn non_product_types_are_rejected() {
    assert_none(
        is_product_type,
        &[
            "IFCPROJECT",
            "IFCPROPERTYSET",
            "IFCRELAGGREGATES",
            "IFCCARTESIANPOINT",
            "IFCWALLTYPE",
            "IFCOWNERHISTORY",
            "IFCEXTRUDEDAREASOLID",
            "IFCUNITASSIGNMENT",
        ],
        "non-product",
    );
}

#[test]
fn spatial_table_is_recognised_and_each_spatial_type_is_a_product() {
    let names = [
        "IFCSITE",
        "IFCBUILDING",
        "IFCBUILDINGSTOREY",
        "IFCSPACE",
        "IFCEXTERNALSPATIALELEMENT",
        "IFCSPATIALZONE",
        "IFCFACILITY",
        "IFCFACILITYPART",
        "IFCBRIDGE",
        "IFCBRIDGEPART",
        "IFCROAD",
        "IFCROADPART",
        "IFCRAILWAY",
        "IFCRAILWAYPART",
        "IFCMARINEFACILITY",
    ];
    assert_all(is_spatial_type, &names, "spatial");
    assert_all(is_product_type, &names, "product");
}

#[test]
fn spatial_predicate_rejects_elements_openings_and_projects() {
    assert_none(
        is_spatial_type,
        &[
            "IFCWALL",
            "IFCDOOR",
            "IFCBUILDINGELEMENTPROXY",
            "IFCFURNITURE",
            "IFCOPENINGELEMENT",
            "IFCPROJECT",
            "IFCPROPERTYSET",
        ],
        "spatial",
    );
}

#[test]
fn opening_table_is_recognised_and_is_a_product_but_not_spatial() {
    let names = [
        "IFCOPENINGELEMENT",
        "IFCOPENINGSTANDARDCASE",
        "IFCVOIDINGFEATURE",
    ];
    assert_all(is_opening_type, &names, "opening");
    assert_all(is_product_type, &names, "product");
    assert_none(is_spatial_type, &names, "spatial");
}

#[test]
fn product_and_spatial_predicates_are_case_insensitive() {
    assert!(is_product_type("ifcwall"));
    assert!(is_spatial_type("ifcsite"));
    assert!(is_opening_type("ifcopeningelement"));
    assert!(!is_spatial_type("ifcwall"));
}

// ---------------------------------------------------------------------------
// type_matches
// ---------------------------------------------------------------------------

#[test]
fn type_matches_equal_names_and_no_reverse_group_match() {
    assert!(type_matches("IFCWALL", "IFCWALL"));
    assert!(type_matches("IFCGRID", "IFCGRID"));
    // IFCWALLSTANDARDCASE is a member of the IFCWALL group, not a group itself.
    assert!(!type_matches("IFCWALLSTANDARDCASE", "IFCWALL"));
    assert!(!type_matches("IFCWALL", "IFCDOOR"));
    assert!(!type_matches("IFCWALL", "IFCWALLTYPE"));
}

#[test]
fn type_matches_wall_group_members() {
    assert!(type_matches("IFCWALL", "IFCWALLSTANDARDCASE"));
    assert!(type_matches("IFCWALL", "IFCWALLELEMENTEDCASE"));
    // IFCCURTAINWALL is not in the IFCWALL group.
    assert!(!type_matches("IFCWALL", "IFCCURTAINWALL"));
}

#[test]
fn type_matches_standard_case_groups_for_slab_beam_column_member_plate_door_window_opening() {
    let pairs = [
        ("IFCSLAB", "IFCSLABSTANDARDCASE"),
        ("IFCSLAB", "IFCSLABELEMENTEDCASE"),
        ("IFCBEAM", "IFCBEAMSTANDARDCASE"),
        ("IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"),
        ("IFCMEMBER", "IFCMEMBERSTANDARDCASE"),
        ("IFCPLATE", "IFCPLATESTANDARDCASE"),
        ("IFCDOOR", "IFCDOORSTANDARDCASE"),
        ("IFCWINDOW", "IFCWINDOWSTANDARDCASE"),
        ("IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE"),
    ];
    for (query, member) in pairs {
        assert!(type_matches(query, member), "{query} should match {member}");
    }
    assert!(!type_matches("IFCBEAM", "IFCCOLUMNSTANDARDCASE"));
    assert!(!type_matches("IFCDOOR", "IFCWINDOWSTANDARDCASE"));
}

#[test]
fn type_matches_furnishing_and_flow_groups() {
    assert!(type_matches("IFCFURNISHINGELEMENT", "IFCFURNITURE"));
    assert!(type_matches(
        "IFCFURNISHINGELEMENT",
        "IFCSYSTEMFURNITUREELEMENT"
    ));
    for member in [
        "IFCDUCTSEGMENT",
        "IFCPIPESEGMENT",
        "IFCCABLECARRIERSEGMENT",
        "IFCCABLESEGMENT",
    ] {
        assert!(type_matches("IFCFLOWSEGMENT", member), "segment {member}");
    }
    for member in [
        "IFCDUCTFITTING",
        "IFCPIPEFITTING",
        "IFCCABLECARRIERFITTING",
        "IFCCABLEFITTING",
    ] {
        assert!(type_matches("IFCFLOWFITTING", member), "fitting {member}");
    }
    assert!(!type_matches("IFCFLOWSEGMENT", "IFCDUCTFITTING"));
    assert!(!type_matches("IFCFLOWFITTING", "IFCDUCTSEGMENT"));
}

#[test]
fn type_matches_flow_terminal_group_members() {
    for member in [
        "IFCAIRTERMINAL",
        "IFCSANITARYTERMINAL",
        "IFCWASTETERMINAL",
        "IFCFIRESUPPRESSIONTERMINAL",
        "IFCLIGHTFIXTURE",
        "IFCLAMP",
        "IFCOUTLET",
        "IFCELECTRICAPPLIANCE",
    ] {
        assert!(type_matches("IFCFLOWTERMINAL", member), "terminal {member}");
    }
    assert!(!type_matches("IFCFLOWTERMINAL", "IFCDUCTSEGMENT"));
    assert!(!type_matches("IFCFLOWTERMINAL", "IFCAIRTERMINALBOX"));
}

#[test]
fn type_matches_distribution_element_group_and_its_members() {
    for member in [
        "IFCDISTRIBUTIONFLOWELEMENT",
        "IFCDISTRIBUTIONCONTROLELEMENT",
        "IFCFLOWCONTROLLER",
        "IFCFLOWMOVINGDEVICE",
        "IFCFLOWSTORAGEDEVICE",
        "IFCFLOWTREATMENTDEVICE",
        "IFCENERGYCONVERSIONDEVICE",
        "IFCDUCTSILENCER",
        "IFCAIRTERMINALBOX",
        "IFCDAMPER",
        "IFCFAN",
        "IFCVALVE",
        "IFCPUMP",
        "IFCTANK",
        "IFCSWITCHINGDEVICE",
        "IFCSENSOR",
        "IFCALARM",
        "IFCCONTROLLER",
        "IFCACTUATOR",
        "IFCUNITARYEQUIPMENT",
        "IFCBOILER",
        "IFCCHILLER",
        "IFCCOIL",
        "IFCHEATEXCHANGER",
        "IFCSPACEHEATER",
    ] {
        assert!(
            type_matches("IFCDISTRIBUTIONELEMENT", member),
            "distribution {member}"
        );
    }
    assert!(!type_matches("IFCDISTRIBUTIONELEMENT", "IFCWALL"));
    assert!(!type_matches("IFCDISTRIBUTIONELEMENT", "IFCSPACE"));
}

#[test]
fn type_matches_distribution_element_includes_flow_group_names_and_their_members() {
    // "including the group names themselves": the three flow groups are members too.
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWSEGMENT"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWFITTING"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWTERMINAL"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCDUCTSEGMENT"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCAIRTERMINAL"));
    assert!(type_matches(
        "IFCDISTRIBUTIONELEMENT",
        "IFCDISTRIBUTIONFLOWELEMENT"
    ));
}

#[test]
fn type_matches_building_element_group() {
    for member in [
        "IFCWALLSTANDARDCASE",
        "IFCDOORSTANDARDCASE",
        "IFCSLABSTANDARDCASE",
        "IFCSTAIR",
        "IFCSTAIRFLIGHT",
        "IFCRAMP",
        "IFCRAMPFLIGHT",
        "IFCRAILING",
        "IFCCOVERING",
        "IFCCURTAINWALL",
        "IFCFOOTING",
        "IFCPILE",
        "IFCCHIMNEY",
        "IFCSHADINGDEVICE",
        "IFCBUILDINGELEMENTPROXY",
        "IFCROOF",
    ] {
        assert!(
            type_matches("IFCBUILDINGELEMENT", member),
            "building element {member}"
        );
    }
    assert!(!type_matches("IFCBUILDINGELEMENT", "IFCFURNITURE"));
    assert!(!type_matches("IFCBUILDINGELEMENT", "IFCDUCTSEGMENT"));
    assert!(!type_matches("IFCBUILDINGELEMENT", "IFCSPACE"));
}

#[test]
fn type_matches_element_rule_is_product_non_spatial_minus_three_exceptions() {
    for member in [
        "IFCWALL",
        "IFCWALLSTANDARDCASE",
        "IFCFURNITURE",
        "IFCDUCTSEGMENT",
        "IFCBUILDINGELEMENTPROXY",
        "IFCDOOR",
    ] {
        assert!(type_matches("IFCELEMENT", member), "element {member}");
    }
    for non_member in [
        "IFCSPACE",
        "IFCBUILDINGSTOREY",
        "IFCSITE",
        "IFCPROJECT",
        "IFCWALLTYPE",
    ] {
        assert!(
            !type_matches("IFCELEMENT", non_member),
            "not element {non_member}"
        );
    }
    // Exceptions named by the contract.
    for excluded in ["IFCANNOTATION", "IFCGRID", "IFCPROXY"] {
        assert!(!type_matches("IFCELEMENT", excluded), "excluded {excluded}");
    }
}

#[test]
fn type_matches_product_rule_covers_spatial_opening_and_annotation() {
    for member in [
        "IFCWALL",
        "IFCSPACE",
        "IFCANNOTATION",
        "IFCGRID",
        "IFCPROXY",
        "IFCOPENINGELEMENT",
    ] {
        assert!(type_matches("IFCPRODUCT", member), "product {member}");
    }
    assert!(!type_matches("IFCPRODUCT", "IFCPROJECT"));
    assert!(!type_matches("IFCPRODUCT", "IFCPROPERTYSET"));
}

#[test]
fn type_matches_spatial_element_and_spatial_structure_element_rules() {
    for query in ["IFCSPATIALELEMENT", "IFCSPATIALSTRUCTUREELEMENT"] {
        assert!(type_matches(query, "IFCSITE"), "{query} site");
        assert!(type_matches(query, "IFCBUILDINGSTOREY"), "{query} storey");
        assert!(type_matches(query, "IFCSPACE"), "{query} space");
        assert!(!type_matches(query, "IFCWALL"), "{query} wall");
    }
    assert!(type_matches("IFCSPATIALELEMENT", "IFCSPATIALZONE"));
    assert!(type_matches("IFCSPATIALSTRUCTUREELEMENT", "IFCBUILDING"));
}

#[test]
fn type_matches_is_ascii_case_insensitive_on_both_arguments() {
    assert!(type_matches("ifcwall", "IFCWALLSTANDARDCASE"));
    assert!(type_matches("IFCWALL", "ifcwallstandardcase"));
    assert!(type_matches("IfcDoor", "IFCDOORSTANDARDCASE"));
    assert!(!type_matches("ifcwall", "IFCDOOR"));
}

// ---------------------------------------------------------------------------
// Units
// ---------------------------------------------------------------------------

#[test]
fn unit_si_metre_without_prefix_is_one() {
    let s = scale_of("IFC4", "#10=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "(#10)");
    assert_close(s, 1.0);
}

#[test]
fn unit_millimetres_and_centimetres_ifc4_and_ifc2x3() {
    for schema in ["IFC4", "IFC2X3"] {
        let mm = scale_of(
            schema,
            "#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);",
            "(#10)",
        );
        assert_close(mm, 0.001);
        let cm = scale_of(
            schema,
            "#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);",
            "(#10)",
        );
        assert_close(cm, 0.01);
    }
}

#[test]
fn unit_kilometre_is_one_thousand_metres() {
    let s = scale_of(
        "IFC4",
        "#10=IFCSIUNIT(*,.LENGTHUNIT.,.KILO.,.METRE.);",
        "(#10)",
    );
    assert_close(s, 1000.0);
}

#[test]
fn unit_all_si_prefixes_match_the_table() {
    let table = [
        ("EXA", 1e18),
        ("PETA", 1e15),
        ("TERA", 1e12),
        ("GIGA", 1e9),
        ("MEGA", 1e6),
        ("KILO", 1e3),
        ("HECTO", 1e2),
        ("DECA", 1e1),
        ("DECI", 1e-1),
        ("CENTI", 1e-2),
        ("MILLI", 1e-3),
        ("MICRO", 1e-6),
        ("NANO", 1e-9),
        ("PICO", 1e-12),
        ("FEMTO", 1e-15),
        ("ATTO", 1e-18),
    ];
    for (prefix, want) in table {
        let defs = format!("#10=IFCSIUNIT(*,.LENGTHUNIT.,.{prefix}.,.METRE.);");
        assert_rel(scale_of("IFC4", &defs, "(#10)"), want);
    }
}

#[test]
fn unit_foot_conversion_based_unit_ifc4() {
    // 1 foot = 0.3048 * metre
    let defs = "#10=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
                #11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#10);\n\
                #12=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#11);";
    assert_close(scale_of("IFC4", defs, "(#12)"), 0.3048);
}

#[test]
fn unit_foot_conversion_based_unit_ifc2x3() {
    let defs = "#10=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
                #11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#10);\n\
                #12=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#11);";
    assert_close(scale_of("IFC2X3", defs, "(#12)"), 0.3048);
}

#[test]
fn unit_conversion_recurses_into_a_millimetre_component() {
    // inch = 25.4 * millimetre = 25.4 * 0.001 metre = 0.0254 metre
    let defs = "#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
                #11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(25.4),#10);\n\
                #12=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'INCH',#11);";
    assert_close(scale_of("IFC4", defs, "(#12)"), 0.0254);
}

#[test]
fn unit_first_length_unit_is_used_and_area_units_are_skipped() {
    let defs = "#10=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);\n\
                #11=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_close(scale_of("IFC4", defs, "(#10,#11)"), 0.001);
}

#[test]
fn unit_file_without_any_units_is_one() {
    let (file, _) = build("IFC4", "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,$);");
    assert_close(length_unit_scale(&file), 1.0);
}

#[test]
fn unit_assignment_without_project_is_used() {
    let data = "#9=IFCUNITASSIGNMENT((#10));\n#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_close(length_unit_scale(&parse(&ifc("IFC4", data))), 0.001);
}

#[test]
fn unit_project_reference_selects_its_assignment_not_the_first_in_file() {
    let data = "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,#9);\n\
                #5=IFCUNITASSIGNMENT((#6));\n#6=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
                #9=IFCUNITASSIGNMENT((#10));\n#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_close(length_unit_scale(&parse(&ifc("IFC4", data))), 0.001);
}

#[test]
fn unit_project_without_reference_falls_back_to_first_assignment_in_file() {
    let data = "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,$);\n\
                #5=IFCUNITASSIGNMENT((#6));\n#6=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);";
    assert_close(length_unit_scale(&parse(&ifc("IFC4", data))), 0.01);
}

#[test]
fn unit_assignment_with_only_non_length_units_is_one() {
    let defs = "#10=IFCSIUNIT(*,.AREAUNIT.,.MILLI.,.SQUARE_METRE.);\n\
                #11=IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);";
    assert_close(scale_of("IFC4", defs, "(#10,#11)"), 1.0);
}

#[test]
fn unit_references_to_missing_or_malformed_units_fall_back_to_one() {
    // Assignment lists a missing entity and an SI unit with no UnitType argument.
    let defs = "#10=IFCSIUNIT($);";
    assert_close(scale_of("IFC4", defs, "(#77,#10)"), 1.0);
}

#[test]
fn unit_conversion_cycle_terminates_with_a_finite_scale() {
    // #5 -> #6 -> #5: the contract bounds recursion depth; only termination and finiteness are fixed.
    let defs = "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'LOOP',#6);\n\
                #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(2.),#5);";
    let s = scale_of("IFC4", defs, "(#5)");
    assert!(s.is_finite(), "scale must be finite, got {s}");
}

#[test]
fn unit_index_length_scale_equals_length_unit_scale() {
    let data = "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,#9);\n#9=IFCUNITASSIGNMENT((#10));\n\
                #10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    let file = parse(&ifc("IFC4", data));
    let index = IfcIndex::build(&file);
    assert_close(index.length_scale(), length_unit_scale(&file));
    assert_close(index.length_scale(), 0.001);
}

// ---------------------------------------------------------------------------
// GUIDs
// ---------------------------------------------------------------------------

/// Reference implementation of the contract's GlobalId seed derivation (splitmix64).
fn splitmix_global_id(seed: u64) -> String {
    let mut state = seed;
    let mut step = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let hi = step();
    let lo = step();
    u128_to_global_id(((hi as u128) << 64) | lo as u128)
}

#[test]
fn global_id_new_is_22_alphabet_characters_with_leading_digit_0_to_3() {
    for seed in 0..200u64 {
        let g = new_global_id(seed);
        assert_eq!(g.len(), 22, "{g}");
        assert!(matches!(g.as_bytes()[0], b'0'..=b'3'), "{g}");
        assert!(
            g.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$'),
            "{g}"
        );
    }
}

#[test]
fn global_id_new_matches_splitmix64_reference_derivation() {
    for seed in [0u64, 1, 42, 7777, u64::MAX] {
        assert_eq!(new_global_id(seed), splitmix_global_id(seed), "seed {seed}");
    }
}

#[test]
fn global_id_new_is_deterministic_and_distinct_across_seeds() {
    assert_eq!(new_global_id(42), new_global_id(42));
    let mut seen = std::collections::HashSet::new();
    for seed in 1..=500u64 {
        assert!(seen.insert(new_global_id(seed)), "collision at seed {seed}");
    }
}

#[test]
fn global_id_encodes_zero_and_max() {
    assert_eq!(u128_to_global_id(0), "0000000000000000000000");
    // Top 2 bits are 11 (value 3); each 6-bit group is 63, the alphabet's '$'.
    assert_eq!(u128_to_global_id(u128::MAX), format!("3{}", "$".repeat(21)));
}

#[test]
fn global_id_encodes_small_values_in_the_last_characters() {
    // 22 chars: index 0 carries the top 2 bits; indices 1..=21 carry 6 bits each, MSB first.
    assert_eq!(u128_to_global_id(1), format!("{}1", "0".repeat(21)));
    assert_eq!(u128_to_global_id(63), format!("{}$", "0".repeat(21)));
    // 64 = 1 * 64 + 0: second-to-last digit 1, last digit 0.
    assert_eq!(u128_to_global_id(64), format!("{}10", "0".repeat(20)));
}

#[test]
fn global_id_round_trips_zero_max_and_pseudo_random_values() {
    assert_eq!(global_id_to_u128(&u128_to_global_id(0)), Some(0));
    assert_eq!(
        global_id_to_u128(&u128_to_global_id(u128::MAX)),
        Some(u128::MAX)
    );
    let mut state = 0x1234_5678u64;
    for _ in 0..2_000 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let hi = state as u128;
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v = (hi << 64) | state as u128;
        let s = u128_to_global_id(v);
        assert_eq!(s.len(), 22);
        assert_eq!(global_id_to_u128(&s), Some(v), "{s}");
    }
}

#[test]
fn global_id_decode_rejects_wrong_length_bad_characters_and_first_digit_above_3() {
    let g = new_global_id(7);
    assert_eq!(global_id_to_u128(&g[..21]), None);
    assert_eq!(global_id_to_u128(&format!("{g}0")), None);
    assert_eq!(global_id_to_u128(""), None);
    assert_eq!(global_id_to_u128(&format!("!{}", &g[1..])), None);
    assert_eq!(
        global_id_to_u128(&format!("{} {}", &g[..10], &g[11..])),
        None
    );
    for bad in ['4', '9', 'A', 'Z', '_', '$'] {
        let s = format!("{bad}{}", &g[1..]);
        assert_eq!(global_id_to_u128(&s), None, "{s}");
    }
    assert!(global_id_to_u128("3$$$$$$$$$$$$$$$$$$$$$").is_some());
}

#[test]
fn global_id_decode_alphabet_positions_for_lowercase_and_underscore() {
    // Alphabet order: 0-9 (0-9), A-Z (10-35), a-z (36-61), '_' (62), '$' (63).
    let zeros = "0".repeat(21);
    assert_eq!(global_id_to_u128(&format!("{zeros}a")), Some(36));
    assert_eq!(global_id_to_u128(&format!("{zeros}_")), Some(62));
    assert_eq!(global_id_to_u128(&format!("{zeros}A")), Some(10));
}

// ---------------------------------------------------------------------------
// Index basics: schema, element and spatial lists, fields, lookups
// ---------------------------------------------------------------------------

#[test]
fn index_empty_model_has_no_entries_and_unit_scale_one() {
    let (file, index) = build("IFC4", "");
    assert_eq!(index.schema(), "IFC4");
    assert!(index.elements().is_empty());
    assert!(index.spatial().is_empty());
    assert!(index.storeys().is_empty());
    assert!(index.counts_by_type().is_empty());
    assert!(index.fills_pairs().is_empty());
    assert!(hits(&file, &index, &Query::default()).is_empty());
    assert_close(index.length_scale(), 1.0);
}

#[test]
fn index_schema_reports_ifc2x3_and_ifc4() {
    assert_eq!(build("IFC2X3", "").1.schema(), "IFC2X3");
    assert_eq!(build("IFC4", "").1.schema(), "IFC4");
}

#[test]
fn index_schema_is_empty_string_when_file_schema_is_missing() {
    let text = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
    let file = parse(text);
    let index = IfcIndex::build(&file);
    assert_eq!(index.schema(), "");
    assert_close(index.length_scale(), 1.0);
}

#[test]
fn elements_are_products_in_file_order_and_exclude_spatial_and_openings() {
    // File order is 30, 5, 7: elements() must follow it, not id order.
    let data = "#30=IFCWALL('LATE',$,'Late wall',$,$,$,$,$);\n\
                #5=IFCDOOR('EARLY',$,'Early door',$,$,$,$,$);\n\
                #7=IFCOPENINGELEMENT('OP',$,$,$,$,$,$,$);\n\
                #8=IFCSPACE('SP',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #9=IFCPROJECT('PRJ',$,'P',$,$,$,$,$,$);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element_ids(&index), vec![30, 5]);
    assert_eq!(spatial_ids(&index), vec![8]);
    assert!(index.element(7).is_none());
}

#[test]
fn elements_and_spatial_entries_require_a_string_global_id_at_argument_zero() {
    let data = "#10=IFCWALL($,$,'No id',$,$,$,$,$);\n\
                #11=IFCBUILDINGSTOREY($,$,'No id storey',$,$,$,$,$,.ELEMENT.,0.);\n\
                #12=IFCWALL('OK',$,'Has id',$,$,$,$,$);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element_ids(&index), vec![12]);
    assert!(spatial_ids(&index).is_empty());
}

#[test]
fn spatial_list_is_in_file_order_with_storeys_and_spaces() {
    let (_, index) = office();
    assert_eq!(spatial_ids(&index), vec![10, 11, 12, 13, 14]);
    assert_eq!(element_ids(&index), vec![20, 21, 22, 23, 24]);
}

#[test]
fn element_fields_come_from_the_documented_attribute_positions() {
    let (_, index) = office();
    let door = element(&index, 22);
    assert_eq!(door.global_id, "D1");
    assert_eq!(door.ifc_type, "IfcDoorStandardCase");
    assert_eq!(door.name.as_deref(), Some("Entrance Door"));
    assert_eq!(door.object_type, None);
    assert_eq!(door.tag.as_deref(), Some("D-01"));

    let wall = element(&index, 20);
    assert_eq!(wall.ifc_type, "IfcWallStandardCase");
    assert_eq!(wall.object_type.as_deref(), Some("Basic"));
    assert_eq!(wall.tag.as_deref(), Some("W-01"));
}

#[test]
fn element_without_name_has_none_and_spatial_entries_have_no_tag() {
    let (_, index) = office();
    let slab = element(&index, 23);
    assert_eq!(slab.name, None);
    assert_eq!(slab.tag, None);

    // Argument 7 of a storey is LongName, not a tag.
    let storey = element(&index, 12);
    assert_eq!(storey.ifc_type, "IfcBuildingStorey");
    assert_eq!(storey.name.as_deref(), Some("Level 1"));
    assert_eq!(storey.tag, None);
}

#[test]
fn short_attribute_list_is_tolerated_and_optional_fields_are_none() {
    let (_, index) = build("IFC4", "#10=IFCWALL('GW');");
    let wall = element(&index, 10);
    assert_eq!(wall.global_id, "GW");
    assert_eq!(wall.ifc_type, "IfcWall");
    assert_eq!(
        (
            wall.name.clone(),
            wall.object_type.clone(),
            wall.tag.clone()
        ),
        (None, None, None)
    );
}

#[test]
fn opening_elements_are_neither_elements_nor_spatial_entries() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #11=IFCOPENINGELEMENT('OP',$,'Opening',$,$,$,$,$);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element_ids(&index), vec![10]);
    assert!(index.element(11).is_none());
    assert!(index.by_global_id("OP").is_none());
}

#[test]
fn by_global_id_finds_elements_and_spatial_entries_exactly() {
    let (_, index) = office();
    assert_eq!(index.by_global_id("D1").map(|e| e.id), Some(22));
    assert_eq!(index.by_global_id("L1").map(|e| e.id), Some(12));
    assert_eq!(index.by_global_id("NOPE").map(|e| e.id), None);
}

#[test]
fn ifc2x3_model_uses_the_same_attribute_positions() {
    // Storey elevation (arg 9) and containment in IFC2X3.
    let data = "#10=IFCBUILDINGSTOREY('S',$,'Ground',$,$,$,$,$,.ELEMENT.,1200.);\n\
                #11=IFCWALLSTANDARDCASE('W',$,'Wall',$,$,$,$,'T1');\n\
                #12=IFCRELCONTAINEDINSPATIALSTRUCTURE('C',$,$,$,(#11),#10);";
    let (_, index) = build("IFC2X3", data);
    assert_eq!(index.schema(), "IFC2X3");
    let wall = element(&index, 11);
    assert_eq!(wall.ifc_type, "IfcWallStandardCase");
    assert_eq!(wall.tag.as_deref(), Some("T1"));
    assert_eq!(wall.storey, Some(10));
    let storeys = index.storeys();
    assert_eq!(storeys.len(), 1);
    assert_eq!(storeys[0].elevation, Some(1200.0));
}

// ---------------------------------------------------------------------------
// Container and storey resolution
// ---------------------------------------------------------------------------

#[test]
fn container_direct_containment_in_storey_sets_container_and_storey() {
    let (_, index) = office();
    let w1 = element(&index, 20);
    assert_eq!(w1.container, Some(12));
    assert_eq!(w1.storey, Some(12));
    let w2 = element(&index, 21);
    assert_eq!(w2.container, Some(13));
    assert_eq!(w2.storey, Some(13));
}

#[test]
fn container_element_in_space_resolves_storey_through_the_space() {
    // Storey 10 aggregates space 11, which contains desk 12.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCSPACE('R1',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #12=IFCFURNITURE('F1',$,'Desk',$,$,$,$,$);\n\
                #20=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));\n\
                #21=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#12),#11);";
    let (_, index) = build("IFC4", data);
    let desk = element(&index, 12);
    assert_eq!(desk.container, Some(11));
    assert_eq!(desk.storey, Some(10));
    assert_eq!(element(&index, 11).container, Some(10));
    assert_eq!(element(&index, 11).storey, Some(10));
}

#[test]
fn container_element_under_non_spatial_parent_takes_parent_container() {
    // Stair 11 is contained in storey 10; flight 12 is aggregated under the stair.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCSTAIR('ST1',$,'Stair',$,$,$,$,$,.STRAIGHT_RUN_STAIR.);\n\
                #12=IFCSTAIRFLIGHT('SF1',$,'Flight',$,$,$,$,$,.STRAIGHT.,$,$,$);\n\
                #20=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#11),#10);\n\
                #21=IFCRELAGGREGATES('A1',$,$,$,#11,(#12));";
    let (_, index) = build("IFC4", data);
    let flight = element(&index, 12);
    assert_eq!(flight.container, Some(10));
    assert_eq!(flight.storey, Some(10));
    assert_eq!(element(&index, 11).container, Some(10));
}

#[test]
fn container_recurses_through_two_non_spatial_aggregation_levels() {
    // Railing 13 under flight 12 under stair 11, stair contained in storey 10.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCSTAIR('ST1',$,'Stair',$,$,$,$,$,.STRAIGHT_RUN_STAIR.);\n\
                #12=IFCSTAIRFLIGHT('SF1',$,'Flight',$,$,$,$,$,.STRAIGHT.,$,$,$);\n\
                #13=IFCRAILING('RL1',$,'Rail',$,$,$,$,$,.HANDRAIL.);\n\
                #20=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#11),#10);\n\
                #21=IFCRELAGGREGATES('A1',$,$,$,#11,(#12));\n\
                #22=IFCRELAGGREGATES('A2',$,$,$,#12,(#13));";
    let (_, index) = build("IFC4", data);
    let rail = element(&index, 13);
    assert_eq!(rail.container, Some(10));
    assert_eq!(rail.storey, Some(10));
}

#[test]
fn container_element_aggregated_directly_under_storey_uses_the_storey() {
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCCOLUMN('COL',$,'Column',$,$,$,$,$);\n\
                #20=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 11).container, Some(10));
    assert_eq!(element(&index, 11).storey, Some(10));
}

#[test]
fn container_direct_containment_wins_over_aggregation() {
    // Wall 20 is contained in storey 10 and aggregated under space 12 (under storey 11).
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #12=IFCSPACE('R2',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELAGGREGATES('A1',$,$,$,#11,(#12));\n\
                #31=IFCRELAGGREGATES('A2',$,$,$,#12,(#20));\n\
                #32=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#10);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 20).container, Some(10));
    assert_eq!(element(&index, 20).storey, Some(10));
}

#[test]
fn container_first_containment_relation_in_file_order_wins() {
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#10);\n\
                #31=IFCRELCONTAINEDINSPATIALSTRUCTURE('C2',$,$,$,(#20),#11);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 20).container, Some(10));
}

#[test]
fn container_door_filling_an_opening_takes_the_host_wall_container() {
    // Wall 20 in storey 10 is voided by opening 21; door 22 fills the opening.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #21=IFCOPENINGELEMENT('OP',$,'Opening',$,$,$,$,$);\n\
                #22=IFCDOOR('D',$,'Door',$,$,$,$,$);\n\
                #30=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#10);\n\
                #31=IFCRELVOIDSELEMENT('V1',$,$,$,#20,#21);\n\
                #32=IFCRELFILLSELEMENT('F1',$,$,$,#21,#22);";
    let (file, index) = build("IFC4", data);
    let door = element(&index, 22);
    assert_eq!(
        door.container,
        Some(10),
        "door takes the wall's container, not the wall"
    );
    assert_eq!(door.storey, Some(10));
    assert_eq!(index.fills_pairs(), &[(22, 20)]);
    assert!(file.contains(21));
}

#[test]
fn container_door_with_its_own_containment_ignores_the_filled_wall() {
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #21=IFCOPENINGELEMENT('OP',$,'Opening',$,$,$,$,$);\n\
                #22=IFCDOOR('D',$,'Door',$,$,$,$,$);\n\
                #30=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#10);\n\
                #31=IFCRELVOIDSELEMENT('V1',$,$,$,#20,#21);\n\
                #32=IFCRELFILLSELEMENT('F1',$,$,$,#21,#22);\n\
                #33=IFCRELCONTAINEDINSPATIALSTRUCTURE('C2',$,$,$,(#22),#11);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 22).container, Some(11));
    assert_eq!(element(&index, 22).storey, Some(11));
}

#[test]
fn container_filled_door_whose_host_has_no_container_is_none() {
    let data = "#20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #21=IFCOPENINGELEMENT('OP',$,'Opening',$,$,$,$,$);\n\
                #22=IFCDOOR('D',$,'Door',$,$,$,$,$);\n\
                #31=IFCRELVOIDSELEMENT('V1',$,$,$,#20,#21);\n\
                #32=IFCRELFILLSELEMENT('F1',$,$,$,#21,#22);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 22).container, None);
    assert_eq!(element(&index, 22).storey, None);
}

#[test]
fn container_element_contained_in_building_has_no_storey() {
    // Wall 20 in building 11 (no storey); building 11 aggregated under site 10.
    let data = "#10=IFCSITE('S',$,'Site',$,$,$,$,$,.ELEMENT.,$,$,$,$,$);\n\
                #11=IFCBUILDING('B',$,'Building',$,$,$,$,$,.ELEMENT.,$,$,$);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));\n\
                #31=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#11);";
    let (_, index) = build("IFC4", data);
    let wall = element(&index, 20);
    assert_eq!(wall.container, Some(11));
    assert_eq!(wall.storey, None);
}

#[test]
fn container_unrelated_element_has_no_container_and_no_storey() {
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 20).container, None);
    assert_eq!(element(&index, 20).storey, None);
}

#[test]
fn container_of_spatial_entries_is_the_aggregate_parent() {
    let (_, index) = office();
    assert_eq!(
        element(&index, 12).container,
        Some(11),
        "storey under building"
    );
    assert_eq!(
        element(&index, 11).container,
        Some(10),
        "building under site"
    );
    assert_eq!(element(&index, 10).container, None, "site has no parent");
    assert_eq!(
        element(&index, 14).container,
        Some(12),
        "space under storey"
    );
}

#[test]
fn storey_of_spatial_entries_follows_the_chain_to_the_storey() {
    let (_, index) = office();
    assert_eq!(
        element(&index, 12).storey,
        Some(12),
        "a storey is its own storey"
    );
    assert_eq!(element(&index, 14).storey, Some(12), "space under storey");
    assert_eq!(element(&index, 11).storey, None, "building above storeys");
    assert_eq!(element(&index, 10).storey, None, "site");
}

#[test]
fn storey_resolution_through_nested_spaces() {
    // Storey 10 > space 11 > space 12 > wall 20 (aggregated under space 12).
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCSPACE('R1',$,'Outer',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #12=IFCSPACE('R2',$,'Inner',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));\n\
                #31=IFCRELAGGREGATES('A2',$,$,$,#11,(#12));\n\
                #32=IFCRELAGGREGATES('A3',$,$,$,#12,(#20));";
    let (_, index) = build("IFC4", data);
    assert_eq!(element(&index, 20).container, Some(12));
    assert_eq!(element(&index, 20).storey, Some(10));
}

/// Builds an index on a worker thread so that a non-terminating build fails the test instead of hanging it.
fn build_bounded(text: String) -> IfcIndex {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let file = parse(&text);
        let _ = tx.send(IfcIndex::build(&file));
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("IfcIndex::build must finish on an aggregate cycle")
}

#[test]
fn cycle_in_spatial_aggregates_terminates_and_storey_is_none() {
    // Space 10 aggregates space 11 which aggregates space 10. Wall 20 is contained in space 10.
    let data = "#10=IFCSPACE('S1',$,'A',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #11=IFCSPACE('S2',$,'B',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));\n\
                #31=IFCRELAGGREGATES('A2',$,$,$,#11,(#10));\n\
                #32=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20),#10);";
    let index = build_bounded(ifc("IFC4", data));
    assert_eq!(spatial_ids(&index), vec![10, 11]);
    assert_eq!(element(&index, 20).container, Some(10));
    assert_eq!(
        element(&index, 20).storey,
        None,
        "no storey exists in the cycle"
    );
    assert_eq!(element(&index, 10).container, Some(11));
    assert_eq!(element(&index, 11).container, Some(10));
}

#[test]
fn cycle_in_product_aggregates_terminates_and_keeps_all_elements() {
    // Walls 10 and 11 aggregate each other; wall 20 is aggregated under wall 10.
    let data = "#10=IFCWALL('P1',$,'P1',$,$,$,$,$);\n\
                #11=IFCWALL('P2',$,'P2',$,$,$,$,$);\n\
                #20=IFCWALL('E',$,'E',$,$,$,$,$);\n\
                #30=IFCRELAGGREGATES('A1',$,$,$,#10,(#11));\n\
                #31=IFCRELAGGREGATES('A2',$,$,$,#11,(#10));\n\
                #32=IFCRELAGGREGATES('A3',$,$,$,#10,(#20));";
    let index = build_bounded(ifc("IFC4", data));
    assert_eq!(element_ids(&index), vec![10, 11, 20]);
    assert!(index.element(20).is_some());
    assert!(index.storeys().is_empty());
}

// ---------------------------------------------------------------------------
// Storeys
// ---------------------------------------------------------------------------

#[test]
fn storeys_sorted_by_elevation_with_missing_last_and_ties_in_file_order() {
    let data = "#10=IFCBUILDINGSTOREY('S_HI',$,'Roof',$,$,$,$,$,.ELEMENT.,9000.);\n\
                #11=IFCBUILDINGSTOREY('S_NONE',$,'Unknown',$,$,$,$,$,.ELEMENT.,$);\n\
                #12=IFCBUILDINGSTOREY('S_LO',$,'Ground',$,$,$,$,$,.ELEMENT.,0.);\n\
                #13=IFCBUILDINGSTOREY('S_TIE_A',$,'First tie',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #14=IFCBUILDINGSTOREY('S_TIE_B',$,'Second tie',$,$,$,$,$,.ELEMENT.,3000.);\n\
                #15=IFCSPACE('SP',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);";
    let (_, index) = build("IFC4", data);
    let storeys: Vec<StoreyInfo> = index.storeys();
    let order: Vec<EntityId> = storeys.iter().map(|s| s.id).collect();
    assert_eq!(order, vec![12, 13, 14, 10, 11]);
    assert_eq!(storeys[0].elevation, Some(0.0));
    assert_eq!(storeys[4].elevation, None);
    assert_eq!(storeys[3].name.as_deref(), Some("Roof"));
    assert_eq!(storeys[0].global_id, "S_LO");
}

#[test]
fn storey_elevation_stays_in_model_units() {
    // Millimetre model: elevation 3000 is reported as 3000 (model units), not scaled to metres.
    let data = "#9=IFCUNITASSIGNMENT((#10));\n#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
                #1=IFCPROJECT('P',$,'P',$,$,$,$,$,#9);\n\
                #12=IFCBUILDINGSTOREY('L2',$,'Level 2',$,$,$,$,$,.ELEMENT.,3000.);";
    let file = parse(&ifc("IFC4", data));
    let index = IfcIndex::build(&file);
    let storeys = index.storeys();
    assert_eq!(storeys[0].elevation, Some(3000.0));
    assert_close(index.length_scale(), 0.001);
}

// ---------------------------------------------------------------------------
// Fills, void and counts
// ---------------------------------------------------------------------------

#[test]
fn fills_pairs_list_filler_and_host_in_file_order() {
    let data = "#10=IFCWALL('W1',$,'W1',$,$,$,$,$);\n\
                #11=IFCWALL('W2',$,'W2',$,$,$,$,$);\n\
                #12=IFCOPENINGELEMENT('O1',$,$,$,$,$,$,$);\n\
                #13=IFCOPENINGELEMENT('O2',$,$,$,$,$,$,$);\n\
                #14=IFCDOOR('D1',$,'Door',$,$,$,$,$);\n\
                #15=IFCWINDOW('WN1',$,'Window',$,$,$,$,$);\n\
                #20=IFCRELVOIDSELEMENT('V1',$,$,$,#10,#12);\n\
                #21=IFCRELVOIDSELEMENT('V2',$,$,$,#11,#13);\n\
                #22=IFCRELFILLSELEMENT('F1',$,$,$,#12,#14);\n\
                #23=IFCRELFILLSELEMENT('F2',$,$,$,#13,#15);";
    let (_, index) = build("IFC4", data);
    assert_eq!(index.fills_pairs(), &[(14, 10), (15, 11)]);
}

#[test]
fn fills_pairs_skip_a_fill_whose_opening_has_no_void_relation() {
    let data = "#10=IFCWALL('W1',$,'W1',$,$,$,$,$);\n\
                #12=IFCOPENINGELEMENT('O1',$,$,$,$,$,$,$);\n\
                #13=IFCOPENINGELEMENT('O2',$,$,$,$,$,$,$);\n\
                #14=IFCDOOR('D1',$,'Door',$,$,$,$,$);\n\
                #15=IFCWINDOW('WN1',$,'Window',$,$,$,$,$);\n\
                #20=IFCRELVOIDSELEMENT('V1',$,$,$,#10,#12);\n\
                #22=IFCRELFILLSELEMENT('F1',$,$,$,#12,#14);\n\
                #23=IFCRELFILLSELEMENT('F2',$,$,$,#13,#15);";
    let (_, index) = build("IFC4", data);
    assert_eq!(index.fills_pairs(), &[(14, 10)]);
}

#[test]
fn counts_by_type_sorted_by_count_descending_then_name_ascending() {
    let data = "#10=IFCWALL('W1',$,'W1',$,$,$,$,$);\n\
                #11=IFCWALL('W2',$,'W2',$,$,$,$,$);\n\
                #12=IFCDOORSTANDARDCASE('D1',$,'D',$,$,$,$,$);\n\
                #13=IFCSLAB('S1',$,$,$,$,$,$,$,.FLOOR.);\n\
                #14=IFCSLAB('S2',$,$,$,$,$,$,$,.FLOOR.);";
    let (_, index) = build("IFC4", data);
    let counts: Vec<(String, usize)> = index.counts_by_type();
    assert_eq!(
        counts,
        vec![
            ("IfcSlab".to_string(), 2),
            ("IfcWall".to_string(), 2),
            ("IfcDoorStandardCase".to_string(), 1),
        ]
    );
}

#[test]
fn counts_by_type_counts_only_elements_not_spatial_or_openings() {
    let (_, index) = office();
    let counts = index.counts_by_type();
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    assert_eq!(total, index.elements().len());
    assert_eq!(total, 5);
    assert!(counts
        .iter()
        .all(|(name, _)| name != "IfcSpace" && name != "IfcBuildingStorey"));
    // IfcWall and IfcWallStandardCase are different canonical types.
    assert!(counts.contains(&("IfcWall".to_string(), 1)));
    assert!(counts.contains(&("IfcWallStandardCase".to_string(), 1)));
}

// ---------------------------------------------------------------------------
// Property sets
// ---------------------------------------------------------------------------

#[test]
fn property_set_via_single_ref_occurrence_relation() {
    let (file, index) = office();
    let sets = index.property_sets(&file, 20);
    assert_eq!(sets.len(), 2, "PS1 and the wall quantity set");
    assert_eq!(
        sets[0],
        PropertySet {
            id: 40,
            name: "Pset_WallCommon".to_string(),
            properties: vec![
                ("IsExternal".to_string(), PropValue::Bool(true)),
                ("FireRating".to_string(), PropValue::Text("2HR".to_string())),
            ],
            from_type: false,
        }
    );
}

#[test]
fn property_sets_from_list_of_refs_relation_keep_list_order() {
    let (file, index) = build("IFC4", VALUES);
    let sets = index.property_sets(&file, 10);
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["Pset_A", "Pset_B"]);
    assert!(sets.iter().all(|s| !s.from_type));
    assert_eq!(index.property_sets(&file, 11).len(), 2);
}

#[test]
fn property_sets_occurrence_come_before_type_sets_regardless_of_file_order() {
    // The type relation (#31) is written before the occurrence relation (#42).
    let data = "#1=IFCPROJECT('P',$,'P',$,$,$,$,$,$);\n\
                #10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS_T',$,'Pset_Type',$,(#21));\n\
                #21=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('60MIN'),$);\n\
                #30=IFCWALLTYPE('WT',$,'Type A',$,$,(#20));\n\
                #31=IFCRELDEFINESBYTYPE('RT',$,$,$,(#10),#30);\n\
                #40=IFCPROPERTYSET('PS_O',$,'Pset_Occ',$,(#41));\n\
                #41=IFCPROPERTYSINGLEVALUE('Mark',$,IFCLABEL('M1'),$);\n\
                #42=IFCRELDEFINESBYPROPERTIES('RO',$,$,$,(#10),#40);";
    let (file, index) = build("IFC4", data);
    let sets = index.property_sets(&file, 10);
    assert_eq!(sets.len(), 2);
    assert_eq!(
        (sets[0].name.as_str(), sets[0].from_type),
        ("Pset_Occ", false)
    );
    assert_eq!(
        (sets[1].name.as_str(), sets[1].from_type),
        ("Pset_Type", true)
    );
    assert_eq!(
        sets[1].properties,
        vec![(
            "FireRating".to_string(),
            PropValue::Text("60MIN".to_string())
        )]
    );
}

#[test]
fn property_sets_from_type_object_only_are_flagged_from_type() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS_T',$,'Pset_Type',$,(#21));\n\
                #21=IFCPROPERTYSINGLEVALUE('Fire',$,IFCLABEL('60MIN'),$);\n\
                #30=IFCWALLTYPE('WT',$,'Type A',$,$,(#20));\n\
                #31=IFCRELDEFINESBYTYPE('RT',$,$,$,(#10),#30);";
    let (file, index) = build("IFC4", data);
    let sets = index.property_sets(&file, 10);
    assert_eq!(sets.len(), 1);
    assert!(sets[0].from_type);
    assert_eq!(sets[0].id, 20);
}

#[test]
fn property_sets_do_not_leak_to_unrelated_objects() {
    let (file, index) = build("IFC4", VALUES);
    assert!(
        index.property_sets(&file, 12).is_empty(),
        "wall C has no sets"
    );
    assert!(
        index.property_sets(&file, 999).is_empty(),
        "unknown id has no sets"
    );
}

#[test]
fn property_set_without_name_gets_empty_string_name() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,$,$,(#21));\n\
                #21=IFCPROPERTYSINGLEVALUE('A',$,IFCINTEGER(1),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    let sets = index.property_sets(&file, 10);
    assert_eq!(sets[0].name, "");
}

#[test]
fn quantity_set_reports_each_quantity_as_a_real() {
    let (file, index) = office();
    let sets = index.property_sets(&file, 20);
    let quantities = sets
        .iter()
        .find(|s| s.name == "Qto_WallBaseQuantities")
        .expect("quantity set");
    assert_eq!(quantities.id, 47);
    assert!(!quantities.from_type);
    assert_eq!(
        quantities.properties,
        vec![("Length".to_string(), PropValue::Real(4.5))]
    );
}

#[test]
fn quantity_kinds_length_area_volume_count_weight_time_all_read() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCELEMENTQUANTITY('Q',$,'Qto',$,$,(#21,#22,#23,#24,#25,#26));\n\
                #21=IFCQUANTITYAREA('Area',$,$,12.25);\n\
                #22=IFCQUANTITYVOLUME('Volume',$,$,3.0);\n\
                #23=IFCQUANTITYCOUNT('Count',$,$,4);\n\
                #24=IFCQUANTITYWEIGHT('Weight',$,$,100.);\n\
                #25=IFCQUANTITYTIME('Time',$,$,60.);\n\
                #26=IFCQUANTITYLENGTH('Length',$,$,2.5);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    let sets = index.property_sets(&file, 10);
    assert_eq!(
        sets[0].properties,
        vec![
            ("Area".to_string(), PropValue::Real(12.25)),
            ("Volume".to_string(), PropValue::Real(3.0)),
            ("Count".to_string(), PropValue::Real(4.0)),
            ("Weight".to_string(), PropValue::Real(100.0)),
            ("Time".to_string(), PropValue::Real(60.0)),
            ("Length".to_string(), PropValue::Real(2.5)),
        ]
    );
}

#[test]
fn enumerated_values_are_joined_with_comma_and_space() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Enum',$,(#21,#22,#23,#24));\n\
                #21=IFCPROPERTYENUMERATEDVALUE('Three',$,(IFCLABEL('a'),IFCLABEL('b'),IFCLABEL('c')),$);\n\
                #22=IFCPROPERTYENUMERATEDVALUE('Ints',$,(IFCINTEGER(1),IFCINTEGER(2)),$);\n\
                #23=IFCPROPERTYENUMERATEDVALUE('Single',$,(IFCLABEL('solo')),$);\n\
                #24=IFCPROPERTYENUMERATEDVALUE('Empty',$,(),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![
            ("Three".to_string(), PropValue::Text("a, b, c".to_string())),
            ("Ints".to_string(), PropValue::Text("1, 2".to_string())),
            ("Single".to_string(), PropValue::Text("solo".to_string())),
            ("Empty".to_string(), PropValue::Null),
        ]
    );
}

#[test]
fn enumerated_value_null_argument_gives_null() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Enum',$,(#21));\n\
                #21=IFCPROPERTYENUMERATEDVALUE('Unset',$,$,$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![("Unset".to_string(), PropValue::Null)]
    );
}

#[test]
fn single_value_typed_and_untyped_bool_int_real_text_and_null() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Values',$,(#21,#22,#23,#24,#25,#26,#27,#28,#29,#31));\n\
                #21=IFCPROPERTYSINGLEVALUE('TypedTrue',$,IFCBOOLEAN(.T.),$);\n\
                #22=IFCPROPERTYSINGLEVALUE('UntypedFalse',$,.F.,$);\n\
                #23=IFCPROPERTYSINGLEVALUE('TypedInt',$,IFCINTEGER(42),$);\n\
                #24=IFCPROPERTYSINGLEVALUE('UntypedNegInt',$,-7,$);\n\
                #25=IFCPROPERTYSINGLEVALUE('TypedReal',$,IFCREAL(2.5),$);\n\
                #26=IFCPROPERTYSINGLEVALUE('UntypedExpReal',$,1.5E-3,$);\n\
                #27=IFCPROPERTYSINGLEVALUE('TypedText',$,IFCLABEL('abc'),$);\n\
                #28=IFCPROPERTYSINGLEVALUE('UntypedText',$,'xyz',$);\n\
                #29=IFCPROPERTYSINGLEVALUE('NoValue',$,$,$);\n\
                #31=IFCPROPERTYSINGLEVALUE('Undefined',$,IFCLOGICAL(.U.),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![
            ("TypedTrue".to_string(), PropValue::Bool(true)),
            ("UntypedFalse".to_string(), PropValue::Bool(false)),
            ("TypedInt".to_string(), PropValue::Int(42)),
            ("UntypedNegInt".to_string(), PropValue::Int(-7)),
            ("TypedReal".to_string(), PropValue::Real(2.5)),
            ("UntypedExpReal".to_string(), PropValue::Real(0.0015)),
            ("TypedText".to_string(), PropValue::Text("abc".to_string())),
            (
                "UntypedText".to_string(),
                PropValue::Text("xyz".to_string())
            ),
            ("NoValue".to_string(), PropValue::Null),
            ("Undefined".to_string(), PropValue::Null),
        ]
    );
}

#[test]
fn single_value_other_enum_is_text_and_text_quotes_are_decoded() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Misc',$,(#21,#22));\n\
                #21=IFCPROPERTYSINGLEVALUE('Kind',$,.LOADBEARING.,$);\n\
                #22=IFCPROPERTYSINGLEVALUE('Owner',$,IFCLABEL('It''s mine'),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![
            (
                "Kind".to_string(),
                PropValue::Text("LOADBEARING".to_string())
            ),
            (
                "Owner".to_string(),
                PropValue::Text("It's mine".to_string())
            ),
        ]
    );
}

#[test]
fn property_of_another_kind_with_a_name_reads_as_null() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Bounds',$,(#21));\n\
                #21=IFCPROPERTYBOUNDEDVALUE('Bounded',$,IFCREAL(1.),$,IFCREAL(9.),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![("Bounded".to_string(), PropValue::Null)]
    );
}

#[test]
fn unnamed_properties_are_skipped() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Named',$,(#21,#22));\n\
                #21=IFCPROPERTYSINGLEVALUE($,$,IFCLABEL('orphan'),$);\n\
                #22=IFCPROPERTYSINGLEVALUE('Kept',$,IFCINTEGER(1),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        index.property_sets(&file, 10)[0].properties,
        vec![("Kept".to_string(), PropValue::Int(1))]
    );
}

#[test]
fn property_sets_keep_property_order_from_the_list() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS',$,'Pset_Order',$,(#23,#21,#22));\n\
                #21=IFCPROPERTYSINGLEVALUE('B',$,IFCINTEGER(2),$);\n\
                #22=IFCPROPERTYSINGLEVALUE('C',$,IFCINTEGER(3),$);\n\
                #23=IFCPROPERTYSINGLEVALUE('A',$,IFCINTEGER(1),$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#10),#20);";
    let (file, index) = build("IFC4", data);
    let names: Vec<String> = index.property_sets(&file, 10)[0]
        .properties
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(names, vec!["A", "B", "C"]);
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[test]
fn search_default_query_returns_every_element_and_spatial_entry_by_id() {
    let (file, index) = office();
    assert_eq!(
        hits(&file, &index, &Query::default()),
        vec![10, 11, 12, 13, 14, 20, 21, 22, 23, 24]
    );
}

#[test]
fn search_results_are_ordered_by_id_not_by_file_order() {
    let data = "#90=IFCWALL('LATE',$,'Late wall',$,$,$,$,$);\n\
                #5=IFCDOOR('EARLY',$,'Early door',$,$,$,$,$);\n\
                #50=IFCSPACE('MID',$,'Mid space',$,$,$,$,$,.ELEMENT.,$,$);";
    let (file, index) = build("IFC4", data);
    assert_eq!(hits(&file, &index, &Query::default()), vec![5, 50, 90]);
    assert_eq!(element_ids(&index), vec![90, 5]);
}

#[test]
fn search_type_filter_uses_type_matches_groups_and_exact_names() {
    let (file, index) = office();
    assert_eq!(
        hits(&file, &index, &types(&["IFCWALL"])),
        vec![20, 21],
        "group includes standard case"
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCWALLSTANDARDCASE"])),
        vec![20]
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCDOOR"])),
        vec![22],
        "door group includes standard case"
    );
    assert_eq!(hits(&file, &index, &types(&["IFCSPACE"])), vec![14]);
    assert_eq!(
        hits(&file, &index, &types(&["IFCBUILDINGSTOREY"])),
        vec![12, 13]
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCELEMENT"])),
        vec![20, 21, 22, 23, 24]
    );
}

#[test]
fn search_type_filter_multiple_names_and_spatial_groups() {
    let (file, index) = office();
    assert_eq!(
        hits(&file, &index, &types(&["IFCSLAB", "IFCWINDOW"])),
        vec![23, 24]
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCWALL", "IFCDOOR"])),
        vec![20, 21, 22]
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCSPATIALELEMENT"])),
        vec![10, 11, 12, 13, 14]
    );
    assert_eq!(
        hits(&file, &index, &types(&["IFCPRODUCT"])),
        vec![10, 11, 12, 13, 14, 20, 21, 22, 23, 24]
    );
    assert!(hits(&file, &index, &types(&["IFCPROJECT"])).is_empty());
}

#[test]
fn search_name_is_case_insensitive_substring() {
    let (file, index) = office();
    let by = |name: &str| Query {
        name: Some(name.to_string()),
        ..Default::default()
    };
    assert_eq!(
        hits(&file, &index, &by("WALL")),
        vec![20],
        "Exterior Wall only"
    );
    assert_eq!(
        hits(&file, &index, &by("ior par")),
        vec![21],
        "Interior partition"
    );
    assert_eq!(
        hits(&file, &index, &by("level")),
        vec![12, 13],
        "storeys are searchable"
    );
    assert_eq!(
        hits(&file, &index, &by("office")),
        vec![14],
        "spatial space"
    );
    assert!(hits(&file, &index, &by("zzz")).is_empty());
}

#[test]
fn search_name_never_matches_an_entry_without_a_name() {
    let (file, index) = office();
    // Slab 23 has no name; "slab" is only its type, not its name.
    let query = Query {
        name: Some("slab".to_string()),
        ..Default::default()
    };
    assert!(hits(&file, &index, &query).is_empty());
}

#[test]
fn search_global_ids_match_exactly_and_unknown_ids_match_nothing() {
    let (file, index) = office();
    let by = |ids: &[&str]| Query {
        global_ids: ids.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    assert_eq!(hits(&file, &index, &by(&["D1", "L1"])), vec![12, 22]);
    assert_eq!(hits(&file, &index, &by(&["NOPE", "WN1"])), vec![24]);
    assert!(hits(&file, &index, &by(&["NOPE"])).is_empty());
}

#[test]
fn search_storey_filter_matches_the_storey_name_and_includes_the_storey_itself() {
    let (file, index) = office();
    let by = |s: &str| Query {
        storey: Some(s.to_string()),
        ..Default::default()
    };
    // Storey 12 is its own storey; space 14 and the elements in storey 12 follow.
    assert_eq!(
        hits(&file, &index, &by("level 1")),
        vec![12, 14, 20, 22, 23]
    );
    assert_eq!(hits(&file, &index, &by("LEVEL 2")), vec![13, 21, 24]);
    // Site and building have no storey, so they never match a storey filter.
    assert!(!hits(&file, &index, &by("main")).contains(&11));
}

#[test]
fn search_storey_filter_uses_the_name_not_the_long_name() {
    let (file, index) = office();
    // Storey 12 has LongName 'Ground floor' but name 'Level 1'.
    let query = Query {
        storey: Some("ground".to_string()),
        ..Default::default()
    };
    assert!(hits(&file, &index, &query).is_empty());
}

#[test]
fn search_property_by_name_alone_and_with_a_value() {
    let (file, index) = office();
    assert_eq!(
        hits(&file, &index, &prop_query(None, "FireRating", None)),
        vec![20, 22]
    );
    assert_eq!(
        hits(&file, &index, &prop_query(None, "FireRating", Some("2hr"))),
        vec![20],
        "text is case-insensitive"
    );
    assert_eq!(
        hits(&file, &index, &prop_query(None, "FireRating", Some("2H"))),
        Vec::<EntityId>::new(),
        "equality, not substring"
    );
    assert!(hits(&file, &index, &prop_query(None, "Missing", None)).is_empty());
}

#[test]
fn search_property_pset_filter_narrows_to_the_named_set() {
    let (file, index) = office();
    assert_eq!(
        hits(
            &file,
            &index,
            &prop_query(Some("Pset_DoorCommon"), "fireRATING", Some("30MIN"))
        ),
        vec![22]
    );
    assert!(hits(
        &file,
        &index,
        &prop_query(Some("Pset_WallCommon"), "FireRating", Some("30MIN"))
    )
    .is_empty());
}

#[test]
fn search_property_boolean_and_quantity_values() {
    let (file, index) = office();
    assert_eq!(
        hits(&file, &index, &prop_query(None, "IsExternal", Some("true"))),
        vec![20]
    );
    assert!(hits(
        &file,
        &index,
        &prop_query(None, "IsExternal", Some("false"))
    )
    .is_empty());
    assert_eq!(
        hits(&file, &index, &prop_query(None, "Length", Some("4.50"))),
        vec![20],
        "numeric match"
    );
    assert!(hits(&file, &index, &prop_query(None, "Length", Some("4.6"))).is_empty());
}

#[test]
fn search_property_value_matching_rules_on_a_value_model() {
    let (file, index) = build("IFC4", VALUES);
    // Real: numeric comparison.
    assert_eq!(
        hits(&file, &index, &prop_query(None, "Height", Some("1000"))),
        vec![10, 11]
    );
    assert_eq!(
        hits(
            &file,
            &index,
            &prop_query(None, "Height", Some("1000.0000001"))
        ),
        vec![10, 11]
    );
    assert!(hits(&file, &index, &prop_query(None, "Height", Some("1000.01"))).is_empty());
    // Integer: decimal form.
    assert_eq!(
        hits(&file, &index, &prop_query(None, "Count", Some("42"))),
        vec![10, 11]
    );
    assert!(hits(&file, &index, &prop_query(None, "Count", Some("41"))).is_empty());
    // Bool: "true" / "false".
    assert_eq!(
        hits(&file, &index, &prop_query(None, "Flag", Some("false"))),
        vec![10, 11]
    );
    assert!(hits(&file, &index, &prop_query(None, "Flag", Some("true"))).is_empty());
    // Null matches a name-only filter but no value.
    assert_eq!(
        hits(&file, &index, &prop_query(None, "Note", None)),
        vec![10, 11]
    );
    assert!(hits(&file, &index, &prop_query(None, "Note", Some("x"))).is_empty());
    assert!(hits(&file, &index, &prop_query(None, "Note", Some("NULL"))).is_empty());
    // A pset name that does not hold the property narrows the match to nothing.
    assert!(hits(&file, &index, &prop_query(Some("Pset_B"), "Height", None)).is_empty());
}

#[test]
fn search_finds_properties_inherited_from_the_type_object() {
    let data = "#10=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #20=IFCPROPERTYSET('PS_T',$,'Pset_Type',$,(#21));\n\
                #21=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('60MIN'),$);\n\
                #30=IFCWALLTYPE('WT',$,'Type A',$,$,(#20));\n\
                #31=IFCRELDEFINESBYTYPE('RT',$,$,$,(#10),#30);";
    let (file, index) = build("IFC4", data);
    assert_eq!(
        hits(
            &file,
            &index,
            &prop_query(Some("Pset_Type"), "FireRating", Some("60min"))
        ),
        vec![10]
    );
}

#[test]
fn search_combined_filters_intersect() {
    let (file, index) = office();
    let combined = Query {
        types: vec!["IFCWALL".to_string()],
        storey: Some("level 2".to_string()),
        ..Default::default()
    };
    assert_eq!(hits(&file, &index, &combined), vec![21]);

    let combined = Query {
        types: vec!["IFCWALL".to_string()],
        name: Some("wall".to_string()),
        property: Some(prop_filter(None, "FireRating", Some("2HR"))),
        ..Default::default()
    };
    assert_eq!(hits(&file, &index, &combined), vec![20]);

    let none = Query {
        types: vec!["IFCDOOR".to_string()],
        global_ids: vec!["W1".to_string()],
        ..Default::default()
    };
    assert!(hits(&file, &index, &none).is_empty());
}

#[test]
fn search_limit_keeps_the_first_matches_by_id() {
    let (file, index) = office();
    let limited = |n: usize, q: Query| Query {
        limit: Some(n),
        ..q
    };
    assert_eq!(
        hits(&file, &index, &limited(2, Query::default())),
        vec![10, 11]
    );
    assert_eq!(
        hits(&file, &index, &limited(1, types(&["IFCWALL"]))),
        vec![20]
    );
    // The limit is applied after the filters.
    assert_eq!(
        hits(&file, &index, &limited(2, types(&["IFCSPATIALELEMENT"]))),
        vec![10, 11]
    );
    let zero = Query {
        limit: Some(0),
        ..Default::default()
    };
    assert!(hits(&file, &index, &zero).is_empty());
    let big = Query {
        limit: Some(100),
        ..Default::default()
    };
    assert_eq!(hits(&file, &index, &big).len(), 10);
}

#[test]
fn search_on_empty_model_returns_nothing() {
    let (file, index) = build("IFC4", "");
    assert!(hits(&file, &index, &Query::default()).is_empty());
    assert!(hits(&file, &index, &types(&["IFCWALL"])).is_empty());
}

// ---------------------------------------------------------------------------
// Robustness
// ---------------------------------------------------------------------------

#[test]
fn malformed_dangling_references_are_ignored_without_panic() {
    // Containment lists a missing #999; fill and void point at missing openings.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n\
                #20=IFCWALL('W',$,'Wall',$,$,$,$,$);\n\
                #30=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1',$,$,$,(#20,#999),#10);\n\
                #31=IFCRELFILLSELEMENT('F1',$,$,$,#998,#997);\n\
                #32=IFCRELVOIDSELEMENT('V1',$,$,$,#20,#996);";
    let (file, index) = build("IFC4", data);
    assert_eq!(element(&index, 20).container, Some(10));
    assert!(index.fills_pairs().is_empty());
    assert_eq!(hits(&file, &index, &Query::default()), vec![10, 20]);
}

#[test]
fn malformed_entities_with_wrong_argument_types_do_not_panic() {
    // Storey elevation is a string, a wall name is an integer, property set name is a list.
    let data = "#10=IFCBUILDINGSTOREY('L1',$,'Level 1',$,$,$,$,$,.ELEMENT.,'high');\n\
                #20=IFCWALL('W',$,42,$,$,$,$,$);\n\
                #21=IFCPROPERTYSET('PS',$,(1,2),$,$);\n\
                #30=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#20),#21);";
    let (file, index) = build("IFC4", data);
    assert_eq!(index.storeys()[0].elevation, None);
    assert_eq!(element(&index, 20).name, None);
    assert_eq!(index.property_sets(&file, 20).len(), 1);
}
