//! Independent acceptance suite B for plumb-ifc (black-box, public API only).
//! Contract: docs/ARCHITECTURE.md, "plumb-ifc: IFC semantics".
//! Derivations are given in comments where a value is not obvious.

use plumb_ifc::*;
use plumb_step::{EntityId, StepFile};

// ------------------------------------------------------------------ helpers

/// Complete STEP file with the given schema and DATA lines.
fn parse_ifc(schema: &str, data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('acceptance'),'2;1');\n\
         FILE_NAME('spec_b.ifc','',(''),(''),'','','');\n\
         FILE_SCHEMA(('{schema}'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test snippet must be valid STEP")
}

fn ifc4(data: &str) -> StepFile {
    parse_ifc("IFC4", data)
}

fn ifc2x3(data: &str) -> StepFile {
    parse_ifc("IFC2X3", data)
}

fn build_ifc4(data: &str) -> (StepFile, IfcIndex) {
    let file = ifc4(data);
    let index = IfcIndex::build(&file);
    (file, index)
}

/// Relative comparison with the 1e-9 tolerance from the spec (expected is never zero here).
fn assert_rel(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs(),
        "expected {expected}, got {actual}"
    );
}

fn ids_of(list: &[ElementInfo]) -> Vec<EntityId> {
    list.iter().map(|e| e.id).collect()
}

fn ids_refs(list: &[&ElementInfo]) -> Vec<EntityId> {
    list.iter().map(|e| e.id).collect()
}

fn info(index: &IfcIndex, id: EntityId) -> &ElementInfo {
    index
        .element(id)
        .unwrap_or_else(|| panic!("no element or spatial entry #{id}"))
}

fn real_of(v: &PropValue) -> f64 {
    match v {
        PropValue::Real(x) => *x,
        other => panic!("expected PropValue::Real, got {other:?}"),
    }
}

/// Property sets of wall #1 for a body that defines #2.. and relates #1 to them.
fn occurrence_sets(body: &str) -> Vec<PropertySet> {
    let file = ifc4(&format!("#1=IFCWALL('w1',$,'W',$,$,$,$,$);\n{body}"));
    IfcIndex::build(&file).property_sets(&file, 1)
}

/// Wall #1 related to pset #3 (named Pset_T) through rel #4; the only property is #2.
fn pset_with(prop_line: &str) -> Vec<PropertySet> {
    occurrence_sets(&format!(
        "#2={prop_line};\n\
         #3=IFCPROPERTYSET('ps',$,'Pset_T',$,(#2));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#3);"
    ))
}

/// Value of the single property "P" of a single-value property set.
fn one_value(nominal: &str) -> PropValue {
    let sets = pset_with(&format!("IFCPROPERTYSINGLEVALUE('P',$,{nominal},$)"));
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].properties.len(), 1);
    sets[0].properties[0].1.clone()
}

/// Value of the single property "E" of an enumerated-value property set.
fn enum_value(list: &str) -> PropValue {
    let sets = pset_with(&format!("IFCPROPERTYENUMERATEDVALUE('E',$,{list},$)"));
    assert_eq!(sets.len(), 1);
    sets[0].properties[0].1.clone()
}

// Shared model: two storeys, a building, a site, a wall and a door and a slab,
// a space aggregated under storey 30.
const MODEL: &str = "\
#1=IFCPROJECT('proj',$,'Tower',$,$,$,$,$,$);
#10=IFCSITE('site',$,'Site',$,$,$,$,$,.ELEMENT.,$,$,$,$,$);
#20=IFCBUILDING('bld',$,'Main',$,$,$,$,$,.ELEMENT.,$,$,$);
#30=IFCBUILDINGSTOREY('st0',$,'Level 00',$,$,$,$,$,.ELEMENT.,0.);
#31=IFCBUILDINGSTOREY('st1',$,'Level 01',$,$,$,$,$,.ELEMENT.,3000.);
#40=IFCWALLSTANDARDCASE('wall1',$,'North Wall',$,'Basic',$,$,'W1');
#41=IFCDOOR('door1',$,'Entrance',$,'Single',$,$,'D1',$,$,$);
#42=IFCSLAB('slab1',$,'Floor',$,$,$,$,$,.FLOOR.);
#50=IFCSPACE('sp1',$,'Office 1',$,$,$,$,$,.ELEMENT.,.INTERNAL.,$);
#60=IFCRELAGGREGATES('a1',$,$,$,#10,(#20));
#61=IFCRELAGGREGATES('a2',$,$,$,#20,(#30,#31));
#62=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#40,#41),#30);
#63=IFCRELCONTAINEDINSPATIALSTRUCTURE('c2',$,$,$,(#42),#31);
#64=IFCRELAGGREGATES('a3',$,$,$,#30,(#50));
";

// Search model: named and unnamed elements, psets on occurrences and types.
const SEARCH: &str = "\
#1=IFCPROJECT('proj',$,'Tower',$,$,$,$,$,$);
#30=IFCBUILDINGSTOREY('st0',$,'Level 00',$,$,$,$,$,.ELEMENT.,0.);
#31=IFCBUILDINGSTOREY('st1',$,'Level 01',$,$,$,$,$,.ELEMENT.,3000.);
#40=IFCWALLSTANDARDCASE('wall1',$,'North Wall',$,$,$,$,'W1');
#41=IFCWALLSTANDARDCASE('wall2',$,'South Wall',$,$,$,$,'W2');
#42=IFCDOOR('door1',$,'Entrance Door',$,$,$,$,'D1',$,$,$);
#43=IFCSLAB('slab1',$,$,$,$,$,$,$,.FLOOR.);
#44=IFCWALL('wall3',$,'Partition',$,$,$,$,$);
#50=IFCSPACE('sp1',$,'Office 1',$,$,$,$,$,.ELEMENT.,.INTERNAL.,$);
#60=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#40,#42,#43),#30);
#61=IFCRELCONTAINEDINSPATIALSTRUCTURE('c2',$,$,$,(#41,#44),#31);
#62=IFCRELAGGREGATES('a1',$,$,$,#30,(#50));
#70=IFCPROPERTYSET('ps1',$,'Pset_WallCommon',$,(#71,#72,#73,#76));
#71=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);
#72=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);
#73=IFCPROPERTYSINGLEVALUE('ThermalTransmittance',$,IFCREAL(2.5),$);
#76=IFCPROPERTYSINGLEVALUE('Note',$,$,$);
#74=IFCRELDEFINESBYPROPERTIES('r1',$,$,$,(#40),#70);
#80=IFCDOORTYPE('dt',$,'Single',$,$,(#81));
#81=IFCPROPERTYSET('ps2',$,'Pset_DoorCommon',$,(#82));
#82=IFCPROPERTYSINGLEVALUE('FireExit',$,IFCBOOLEAN(.F.),$);
#83=IFCRELDEFINESBYTYPE('t1',$,$,$,(#42),#80);
";

fn hits(query: &Query) -> Vec<EntityId> {
    let file = ifc4(SEARCH);
    let index = IfcIndex::build(&file);
    ids_refs(&index.search(&file, query))
}

fn q_types(types: &[&str]) -> Query {
    Query {
        types: types.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn q_prop(pset: Option<&str>, name: &str, value: Option<&str>) -> Query {
    Query {
        property: Some(PropertyFilter {
            pset: pset.map(str::to_string),
            name: name.to_string(),
            value: value.map(str::to_string),
        }),
        ..Default::default()
    }
}

// ------------------------------------------------- canonical names

#[test]
fn canonical_table_part_one() {
    let table = [
        ("IFCPROJECT", "IfcProject"),
        ("IFCSITE", "IfcSite"),
        ("IFCBUILDING", "IfcBuilding"),
        ("IFCBUILDINGSTOREY", "IfcBuildingStorey"),
        ("IFCSPACE", "IfcSpace"),
        ("IFCSPATIALZONE", "IfcSpatialZone"),
        ("IFCEXTERNALSPATIALELEMENT", "IfcExternalSpatialElement"),
        ("IFCFACILITY", "IfcFacility"),
        ("IFCFACILITYPART", "IfcFacilityPart"),
        ("IFCBRIDGE", "IfcBridge"),
        ("IFCBRIDGEPART", "IfcBridgePart"),
        ("IFCROAD", "IfcRoad"),
        ("IFCROADPART", "IfcRoadPart"),
        ("IFCRAILWAY", "IfcRailway"),
        ("IFCRAILWAYPART", "IfcRailwayPart"),
        ("IFCMARINEFACILITY", "IfcMarineFacility"),
        ("IFCOPENINGELEMENT", "IfcOpeningElement"),
        ("IFCOPENINGSTANDARDCASE", "IfcOpeningStandardCase"),
        ("IFCVOIDINGFEATURE", "IfcVoidingFeature"),
        ("IFCWALL", "IfcWall"),
        ("IFCWALLSTANDARDCASE", "IfcWallStandardCase"),
        ("IFCWALLELEMENTEDCASE", "IfcWallElementedCase"),
        ("IFCCURTAINWALL", "IfcCurtainWall"),
        ("IFCSLAB", "IfcSlab"),
        ("IFCSLABSTANDARDCASE", "IfcSlabStandardCase"),
        ("IFCSLABELEMENTEDCASE", "IfcSlabElementedCase"),
    ];
    for (upper, want) in table {
        assert_eq!(canonical_type_name(upper), want, "for {upper}");
    }
}

#[test]
fn canonical_table_part_two() {
    let table = [
        ("IFCROOF", "IfcRoof"),
        ("IFCCOLUMN", "IfcColumn"),
        ("IFCCOLUMNSTANDARDCASE", "IfcColumnStandardCase"),
        ("IFCBEAM", "IfcBeam"),
        ("IFCBEAMSTANDARDCASE", "IfcBeamStandardCase"),
        ("IFCMEMBER", "IfcMember"),
        ("IFCMEMBERSTANDARDCASE", "IfcMemberStandardCase"),
        ("IFCPLATE", "IfcPlate"),
        ("IFCPLATESTANDARDCASE", "IfcPlateStandardCase"),
        ("IFCDOOR", "IfcDoor"),
        ("IFCDOORSTANDARDCASE", "IfcDoorStandardCase"),
        ("IFCWINDOW", "IfcWindow"),
        ("IFCWINDOWSTANDARDCASE", "IfcWindowStandardCase"),
        ("IFCSTAIR", "IfcStair"),
        ("IFCSTAIRFLIGHT", "IfcStairFlight"),
        ("IFCRAMP", "IfcRamp"),
        ("IFCRAMPFLIGHT", "IfcRampFlight"),
        ("IFCRAILING", "IfcRailing"),
        ("IFCCOVERING", "IfcCovering"),
        ("IFCFOOTING", "IfcFooting"),
        ("IFCPILE", "IfcPile"),
        ("IFCCHIMNEY", "IfcChimney"),
        ("IFCSHADINGDEVICE", "IfcShadingDevice"),
        ("IFCBUILDINGELEMENTPROXY", "IfcBuildingElementProxy"),
        ("IFCBUILDINGELEMENTPART", "IfcBuildingElementPart"),
        ("IFCELEMENTASSEMBLY", "IfcElementAssembly"),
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
    ];
    for (upper, want) in table {
        assert_eq!(canonical_type_name(upper), want, "for {upper}");
    }
}

#[test]
fn canonical_table_part_three() {
    let table = [
        ("IFCDISTRIBUTIONELEMENT", "IfcDistributionElement"),
        ("IFCDISTRIBUTIONFLOWELEMENT", "IfcDistributionFlowElement"),
        (
            "IFCDISTRIBUTIONCONTROLELEMENT",
            "IfcDistributionControlElement",
        ),
        ("IFCFLOWSEGMENT", "IfcFlowSegment"),
        ("IFCFLOWFITTING", "IfcFlowFitting"),
        ("IFCFLOWTERMINAL", "IfcFlowTerminal"),
        ("IFCFLOWCONTROLLER", "IfcFlowController"),
        ("IFCFLOWMOVINGDEVICE", "IfcFlowMovingDevice"),
        ("IFCFLOWSTORAGEDEVICE", "IfcFlowStorageDevice"),
        ("IFCFLOWTREATMENTDEVICE", "IfcFlowTreatmentDevice"),
        ("IFCENERGYCONVERSIONDEVICE", "IfcEnergyConversionDevice"),
        ("IFCDUCTSEGMENT", "IfcDuctSegment"),
        ("IFCDUCTFITTING", "IfcDuctFitting"),
        ("IFCDUCTSILENCER", "IfcDuctSilencer"),
        ("IFCAIRTERMINAL", "IfcAirTerminal"),
        ("IFCAIRTERMINALBOX", "IfcAirTerminalBox"),
        ("IFCDAMPER", "IfcDamper"),
        ("IFCFAN", "IfcFan"),
        ("IFCPIPESEGMENT", "IfcPipeSegment"),
        ("IFCPIPEFITTING", "IfcPipeFitting"),
        ("IFCVALVE", "IfcValve"),
        ("IFCPUMP", "IfcPump"),
        ("IFCTANK", "IfcTank"),
        ("IFCSANITARYTERMINAL", "IfcSanitaryTerminal"),
        ("IFCWASTETERMINAL", "IfcWasteTerminal"),
        ("IFCFIRESUPPRESSIONTERMINAL", "IfcFireSuppressionTerminal"),
        ("IFCCABLECARRIERSEGMENT", "IfcCableCarrierSegment"),
        ("IFCCABLECARRIERFITTING", "IfcCableCarrierFitting"),
        ("IFCCABLESEGMENT", "IfcCableSegment"),
        ("IFCCABLEFITTING", "IfcCableFitting"),
        ("IFCLIGHTFIXTURE", "IfcLightFixture"),
        ("IFCLAMP", "IfcLamp"),
        ("IFCOUTLET", "IfcOutlet"),
        ("IFCSWITCHINGDEVICE", "IfcSwitchingDevice"),
        ("IFCELECTRICAPPLIANCE", "IfcElectricAppliance"),
        ("IFCSENSOR", "IfcSensor"),
        ("IFCALARM", "IfcAlarm"),
        ("IFCCONTROLLER", "IfcController"),
        ("IFCACTUATOR", "IfcActuator"),
        ("IFCUNITARYEQUIPMENT", "IfcUnitaryEquipment"),
        ("IFCBOILER", "IfcBoiler"),
        ("IFCCHILLER", "IfcChiller"),
        ("IFCCOIL", "IfcCoil"),
        ("IFCHEATEXCHANGER", "IfcHeatExchanger"),
        ("IFCSPACEHEATER", "IfcSpaceHeater"),
        ("IFCELEMENTCOMPONENT", "IfcElementComponent"),
        ("IFCGEOGRAPHICELEMENT", "IfcGeographicElement"),
        ("IFCCIVILELEMENT", "IfcCivilElement"),
        ("IFCVIRTUALELEMENT", "IfcVirtualElement"),
        ("IFCANNOTATION", "IfcAnnotation"),
        ("IFCGRID", "IfcGrid"),
        ("IFCPROXY", "IfcProxy"),
    ];
    for (upper, want) in table {
        assert_eq!(canonical_type_name(upper), want, "for {upper}");
    }
}

#[test]
fn canonical_unknown_ifc_name_uses_camel_fallback() {
    assert_eq!(canonical_type_name("IFCFOOBAR"), "IfcFoobar");
    assert_eq!(canonical_type_name("IFCXYZ"), "IfcXyz");
}

#[test]
fn canonical_unknown_plain_name_capitalises_first_letter() {
    assert_eq!(canonical_type_name("FOOBAR"), "Foobar");
    assert_eq!(canonical_type_name("widget"), "Widget");
}

#[test]
fn canonical_name_is_ascii_case_insensitive_on_input() {
    assert_eq!(canonical_type_name("ifcwall"), "IfcWall");
    assert_eq!(canonical_type_name("ifcfoobar"), "IfcFoobar");
    assert_eq!(
        canonical_type_name("IfcWallStandardCase"),
        "IfcWallStandardCase"
    );
}

// ------------------------------------------------- product / spatial / opening tables

#[test]
fn every_spatial_type_is_a_product() {
    let spatial = [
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
    for t in spatial {
        assert!(is_spatial_type(t), "{t} must be spatial");
        assert!(is_product_type(t), "{t} must be a product");
        assert!(!is_opening_type(t), "{t} must not be an opening");
    }
}

#[test]
fn every_opening_type_is_a_product_and_not_spatial() {
    for t in [
        "IFCOPENINGELEMENT",
        "IFCOPENINGSTANDARDCASE",
        "IFCVOIDINGFEATURE",
    ] {
        assert!(is_opening_type(t), "{t}");
        assert!(is_product_type(t), "{t}");
        assert!(!is_spatial_type(t), "{t}");
    }
}

#[test]
fn listed_building_element_types_are_products() {
    let names = [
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
    ];
    for t in names {
        assert!(is_product_type(t), "{t}");
    }
}

#[test]
fn listed_furniture_distribution_and_other_types_are_products() {
    let names = [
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
    ];
    for t in names {
        assert!(is_product_type(t), "{t}");
    }
}

#[test]
fn non_product_types_are_not_products() {
    for t in [
        "IFCPROJECT",
        "IFCPROPERTYSET",
        "IFCRELAGGREGATES",
        "IFCCARTESIANPOINT",
        "IFCWALLTYPE",
        "IFCOWNERHISTORY",
        "IFCEXTRUDEDAREASOLID",
    ] {
        assert!(!is_product_type(t), "{t} must not be a product");
        assert!(!is_spatial_type(t), "{t} must not be spatial");
        assert!(!is_opening_type(t), "{t} must not be an opening");
    }
}

#[test]
fn product_check_is_case_insensitive() {
    assert!(is_product_type("ifcwall"));
    assert!(is_product_type("IfcDoor"));
    assert!(!is_product_type("ifcproject"));
}

#[test]
fn spatial_table_members_are_spatial() {
    for t in [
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
    ] {
        assert!(is_spatial_type(t), "{t}");
    }
    assert!(is_spatial_type("ifcspace"), "case-insensitive");
}

#[test]
fn spatial_check_rejects_elements_openings_and_project() {
    for t in [
        "IFCWALL",
        "IFCDOOR",
        "IFCOPENINGELEMENT",
        "IFCPROJECT",
        "IFCSLAB",
    ] {
        assert!(!is_spatial_type(t), "{t}");
    }
}

#[test]
fn opening_check_rejects_doors_spaces_and_walls() {
    for t in ["IFCDOOR", "IFCSPACE", "IFCWALL", "IFCPROJECT"] {
        assert!(!is_opening_type(t), "{t}");
    }
}

// ------------------------------------------------- type_matches

#[test]
fn type_matches_equal_names_and_ignores_ascii_case() {
    assert!(type_matches("IFCWALL", "IFCWALL"));
    assert!(type_matches("IFCFOO", "IFCFOO"), "equal names always match");
    assert!(type_matches("ifcwall", "IFCWALL"));
    assert!(type_matches("IFCWALL", "ifcwall"));
    assert!(type_matches("ifcwall", "IFCWALLSTANDARDCASE"));
}

#[test]
fn type_matches_different_names_do_not_match_without_group() {
    assert!(
        !type_matches("IFCWALL", "IFCWALLTYPE"),
        "prefix is not a match"
    );
    assert!(!type_matches("IFCWALL", "IFCSLAB"));
    // IFCWALLSTANDARDCASE is not a group name, so it does not match its base type.
    assert!(!type_matches("IFCWALLSTANDARDCASE", "IFCWALL"));
}

#[test]
fn type_matches_wall_and_slab_groups() {
    assert!(type_matches("IFCWALL", "IFCWALLSTANDARDCASE"));
    assert!(type_matches("IFCWALL", "IFCWALLELEMENTEDCASE"));
    assert!(type_matches("IFCSLAB", "IFCSLABSTANDARDCASE"));
    assert!(type_matches("IFCSLAB", "IFCSLABELEMENTEDCASE"));
    assert!(!type_matches("IFCWALL", "IFCDOOR"));
    assert!(!type_matches("IFCSLAB", "IFCWALLSTANDARDCASE"));
}

#[test]
fn type_matches_beam_column_member_plate_groups() {
    assert!(type_matches("IFCBEAM", "IFCBEAMSTANDARDCASE"));
    assert!(type_matches("IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"));
    assert!(type_matches("IFCMEMBER", "IFCMEMBERSTANDARDCASE"));
    assert!(type_matches("IFCPLATE", "IFCPLATESTANDARDCASE"));
    assert!(!type_matches("IFCBEAM", "IFCCOLUMNSTANDARDCASE"));
}

#[test]
fn type_matches_door_window_groups() {
    assert!(type_matches("IFCDOOR", "IFCDOORSTANDARDCASE"));
    assert!(type_matches("IFCWINDOW", "IFCWINDOWSTANDARDCASE"));
    assert!(!type_matches("IFCDOOR", "IFCWINDOWSTANDARDCASE"));
}

#[test]
fn type_matches_opening_group_is_standardcase_only() {
    assert!(type_matches("IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE"));
    // The table lists only IFCOPENINGSTANDARDCASE for this group.
    assert!(!type_matches("IFCOPENINGELEMENT", "IFCVOIDINGFEATURE"));
}

#[test]
fn type_matches_furnishing_and_flow_segment_groups() {
    assert!(type_matches("IFCFURNISHINGELEMENT", "IFCFURNITURE"));
    assert!(type_matches(
        "IFCFURNISHINGELEMENT",
        "IFCSYSTEMFURNITUREELEMENT"
    ));
    assert!(!type_matches("IFCFURNISHINGELEMENT", "IFCCOVERING"));
    for t in [
        "IFCDUCTSEGMENT",
        "IFCPIPESEGMENT",
        "IFCCABLECARRIERSEGMENT",
        "IFCCABLESEGMENT",
    ] {
        assert!(type_matches("IFCFLOWSEGMENT", t), "{t}");
    }
    assert!(!type_matches("IFCFLOWSEGMENT", "IFCDUCTFITTING"));
}

#[test]
fn type_matches_flow_fitting_and_terminal_groups() {
    for t in [
        "IFCDUCTFITTING",
        "IFCPIPEFITTING",
        "IFCCABLECARRIERFITTING",
        "IFCCABLEFITTING",
    ] {
        assert!(type_matches("IFCFLOWFITTING", t), "{t}");
    }
    for t in [
        "IFCAIRTERMINAL",
        "IFCSANITARYTERMINAL",
        "IFCWASTETERMINAL",
        "IFCFIRESUPPRESSIONTERMINAL",
        "IFCLIGHTFIXTURE",
        "IFCLAMP",
        "IFCOUTLET",
        "IFCELECTRICAPPLIANCE",
    ] {
        assert!(type_matches("IFCFLOWTERMINAL", t), "{t}");
    }
    assert!(!type_matches("IFCFLOWTERMINAL", "IFCSENSOR"));
    assert!(!type_matches("IFCFLOWFITTING", "IFCDUCTSEGMENT"));
}

#[test]
fn type_matches_distribution_element_members() {
    assert!(type_matches(
        "IFCDISTRIBUTIONELEMENT",
        "IFCDISTRIBUTIONFLOWELEMENT"
    ));
    assert!(type_matches(
        "IFCDISTRIBUTIONELEMENT",
        "IFCDISTRIBUTIONCONTROLELEMENT"
    ));
    // Flow group names themselves are members.
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWSEGMENT"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWFITTING"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCFLOWTERMINAL"));
    // Members of the flow groups.
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCDUCTSEGMENT"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCAIRTERMINAL"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCLIGHTFIXTURE"));
    assert!(type_matches("IFCDISTRIBUTIONELEMENT", "IFCCABLEFITTING"));
}

#[test]
fn type_matches_distribution_element_listed_controllers_and_devices() {
    for t in [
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
        assert!(type_matches("IFCDISTRIBUTIONELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_distribution_element_rejects_non_distribution() {
    for t in [
        "IFCWALL",
        "IFCFURNITURE",
        "IFCSPACE",
        "IFCPROJECT",
        "IFCCOVERING",
    ] {
        assert!(!type_matches("IFCDISTRIBUTIONELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_building_element_members() {
    for t in [
        "IFCWALLSTANDARDCASE",
        "IFCWALLELEMENTEDCASE",
        "IFCSLABSTANDARDCASE",
        "IFCSLABELEMENTEDCASE",
        "IFCBEAMSTANDARDCASE",
        "IFCCOLUMNSTANDARDCASE",
        "IFCMEMBERSTANDARDCASE",
        "IFCPLATESTANDARDCASE",
        "IFCDOORSTANDARDCASE",
        "IFCWINDOWSTANDARDCASE",
        "IFCROOF",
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
    ] {
        assert!(type_matches("IFCBUILDINGELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_building_element_rejects_spatial_and_distribution() {
    for t in [
        "IFCSPACE",
        "IFCBUILDINGSTOREY",
        "IFCDUCTSEGMENT",
        "IFCFURNITURE",
        "IFCDISTRIBUTIONELEMENT",
    ] {
        assert!(!type_matches("IFCBUILDINGELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_element_matches_non_spatial_products() {
    for t in [
        "IFCWALL",
        "IFCWALLSTANDARDCASE",
        "IFCDOOR",
        "IFCDUCTSEGMENT",
        "IFCBUILDINGELEMENTPROXY",
        "IFCVIRTUALELEMENT",
        "IFCOPENINGELEMENT",
    ] {
        assert!(type_matches("IFCELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_element_excludes_annotation_grid_proxy_spatial_and_project() {
    for t in [
        "IFCANNOTATION",
        "IFCGRID",
        "IFCPROXY",
        "IFCSPACE",
        "IFCSITE",
        "IFCBUILDINGSTOREY",
        "IFCPROJECT",
        "IFCPROPERTYSET",
    ] {
        assert!(!type_matches("IFCELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_product_group_matches_every_product() {
    for t in [
        "IFCSPACE",
        "IFCSITE",
        "IFCANNOTATION",
        "IFCPROXY",
        "IFCOPENINGELEMENT",
        "IFCWALL",
    ] {
        assert!(type_matches("IFCPRODUCT", t), "{t}");
    }
    for t in ["IFCPROJECT", "IFCWALLTYPE", "IFCRELAGGREGATES"] {
        assert!(!type_matches("IFCPRODUCT", t), "{t}");
    }
}

#[test]
fn type_matches_spatial_element_and_structure_element_groups() {
    for q in ["IFCSPATIALELEMENT", "IFCSPATIALSTRUCTUREELEMENT"] {
        assert!(type_matches(q, "IFCSPACE"), "{q}");
        assert!(type_matches(q, "IFCBUILDINGSTOREY"), "{q}");
        assert!(type_matches(q, "IFCSITE"), "{q}");
        assert!(!type_matches(q, "IFCWALL"), "{q}");
        assert!(!type_matches(q, "IFCPROJECT"), "{q}");
    }
}

#[test]
fn a_spatial_zone_is_no_part_of_the_spatial_structure() {
    // (v0.5.0) As the schema has it.
    for t in ["IFCSPATIALZONE", "IFCEXTERNALSPATIALELEMENT"] {
        assert!(type_matches("IFCSPATIALELEMENT", t), "{t}");
        assert!(!type_matches("IFCSPATIALSTRUCTUREELEMENT", t), "{t}");
    }
}

#[test]
fn type_matches_group_query_is_case_insensitive() {
    assert!(type_matches("ifcwall", "IFCWALLELEMENTEDCASE"));
    assert!(type_matches("ifcdistributionelement", "ifcductsegment"));
}

// ------------------------------------------------- length units

const UNIT_PROJECT_IFC4: &str = "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,#9);\n\
#9=IFCUNITASSIGNMENT((#10));\n";

fn scale_ifc4(data: &str) -> f64 {
    length_unit_scale(&ifc4(data))
}

#[test]
fn unit_metre_is_one() {
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);");
    assert_rel(scale_ifc4(&data), 1.0);
}

#[test]
fn unit_millimetre_is_one_thousandth() {
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    assert_rel(scale_ifc4(&data), 0.001);
}

#[test]
fn unit_centimetre_is_one_hundredth() {
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);");
    assert_rel(scale_ifc4(&data), 0.01);
}

#[test]
fn unit_si_prefix_table() {
    let cases = [
        ("EXA", 1e18),
        ("KILO", 1e3),
        ("HECTO", 1e2),
        ("DECA", 1e1),
        ("DECI", 1e-1),
        ("MICRO", 1e-6),
        ("NANO", 1e-9),
        ("PICO", 1e-12),
    ];
    for (prefix, expected) in cases {
        let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.{prefix}.,.METRE.);");
        assert_rel(scale_ifc4(&data), expected);
    }
}

#[test]
fn unit_foot_conversion_ifc4() {
    // 0.3048 * 1 m
    let data = format!(
        "{UNIT_PROJECT_IFC4}\
#10=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#11);\n\
#11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#12);\n\
#12=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"
    );
    assert_rel(scale_ifc4(&data), 0.3048);
}

#[test]
fn unit_foot_conversion_ifc2x3() {
    let data = format!(
        "{UNIT_PROJECT_IFC4}\
#10=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#11);\n\
#11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#12);\n\
#12=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"
    );
    assert_rel(length_unit_scale(&ifc2x3(&data)), 0.3048);
}

#[test]
fn unit_inch_conversion_through_millimetre_component() {
    // 25.4 inch-value times 0.001 m per mm = 0.0254 m
    let data = format!(
        "{UNIT_PROJECT_IFC4}\
#10=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'INCH',#11);\n\
#11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(25.4),#12);\n\
#12=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);"
    );
    assert_rel(scale_ifc4(&data), 0.0254);
}

#[test]
fn unit_conversion_value_component_multiplies_unit_scale() {
    // ValueComponent 2 times 0.001 m per mm = 0.002 m
    let data = format!(
        "{UNIT_PROJECT_IFC4}\
#10=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'TWO MM',#11);\n\
#11=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(2.),#12);\n\
#12=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);"
    );
    assert_rel(scale_ifc4(&data), 0.002);
}

#[test]
fn unit_default_without_any_units_is_one() {
    assert_rel(scale_ifc4("#1=IFCWALL('w',$,'W',$,$,$,$,$);"), 1.0);
    assert_rel(scale_ifc4("#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);"), 1.0);
}

#[test]
fn unit_assignment_used_when_project_has_no_link() {
    // No project link: the first IFCUNITASSIGNMENT in the file (millimetres) is used.
    let data = "#9=IFCUNITASSIGNMENT((#10));\n#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_rel(scale_ifc4(data), 0.001);
}

#[test]
fn unit_project_link_wins_over_earlier_assignment() {
    // The metre assignment comes first in the file, but the project points at the mm one.
    let data = "\
#5=IFCUNITASSIGNMENT((#6));\n\
#6=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,#9);\n\
#9=IFCUNITASSIGNMENT((#10));\n\
#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_rel(scale_ifc4(data), 0.001);
}

#[test]
fn unit_first_length_unit_in_list_is_used() {
    // The area unit is skipped; the first LENGTHUNIT (mm) decides.
    let data = "\
#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,#9);\n\
#9=IFCUNITASSIGNMENT((#10,#11));\n\
#10=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);\n\
#11=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);";
    assert_rel(scale_ifc4(data), 0.001);
}

#[test]
fn unit_non_metre_length_name_gives_one() {
    // Name must be METRE for an IFCSIUNIT length unit, otherwise the default 1.0 applies.
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,$,.GRAM.);");
    assert_rel(scale_ifc4(&data), 1.0);
}

#[test]
fn unit_millimetre_in_ifc2x3() {
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    assert_rel(length_unit_scale(&ifc2x3(&data)), 0.001);
}

#[test]
fn unit_index_length_scale_matches_function() {
    let data = format!("{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    let (file, index) = build_ifc4(&data);
    assert_rel(index.length_scale(), length_unit_scale(&file));
    assert_rel(index.length_scale(), 0.001);
}

// ------------------------------------------------- element and spatial index

#[test]
fn elements_exclude_spatial_entries_and_openings() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(ids_of(index.elements()), vec![40, 41, 42]);
}

#[test]
fn spatial_entries_listed_in_file_order() {
    let (_file, index) = build_ifc4(MODEL);
    // File order, not id order: ids are 10, 20, 30, 31, 50 in the file as well.
    assert_eq!(ids_of(index.spatial()), vec![10, 20, 30, 31, 50]);
}

#[test]
fn spatial_order_follows_file_not_ids() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #90=IFCBUILDINGSTOREY('late',$,'Late',$,$,$,$,$,.ELEMENT.,0.);\n\
         #5=IFCBUILDINGSTOREY('early',$,'Early',$,$,$,$,$,.ELEMENT.,3.);",
    );
    assert_eq!(ids_of(index.spatial()), vec![90, 5]);
}

#[test]
fn wall_fields_are_read_from_fixed_positions() {
    let (_file, index) = build_ifc4(MODEL);
    let wall = info(&index, 40);
    assert_eq!(wall.global_id, "wall1");
    assert_eq!(wall.ifc_type, "IfcWallStandardCase");
    assert_eq!(wall.name.as_deref(), Some("North Wall"));
    assert_eq!(wall.object_type.as_deref(), Some("Basic"));
    assert_eq!(wall.tag.as_deref(), Some("W1"));
}

#[test]
fn door_has_object_type_and_tag() {
    let (_file, index) = build_ifc4(MODEL);
    let door = info(&index, 41);
    assert_eq!(door.ifc_type, "IfcDoor");
    assert_eq!(door.name.as_deref(), Some("Entrance"));
    assert_eq!(door.object_type.as_deref(), Some("Single"));
    assert_eq!(door.tag.as_deref(), Some("D1"));
}

#[test]
fn element_without_tag_has_none() {
    // Slab argument 7 is '$', so tag is None; name is still read.
    let (_file, index) = build_ifc4(MODEL);
    let slab = info(&index, 42);
    assert_eq!(slab.ifc_type, "IfcSlab");
    assert_eq!(slab.name.as_deref(), Some("Floor"));
    assert_eq!(slab.object_type, None);
    assert_eq!(slab.tag, None);
}

#[test]
fn spatial_entries_have_no_tag_even_with_a_string_in_position_seven() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #20=IFCBUILDING('bld',$,'Main',$,$,$,$,'Long name',.ELEMENT.,$,$,$);",
    );
    let building = info(&index, 20);
    assert_eq!(building.ifc_type, "IfcBuilding");
    assert_eq!(building.name.as_deref(), Some("Main"));
    assert_eq!(building.tag, None);
}

#[test]
fn element_with_non_string_guid_is_skipped() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL($,$,'Ghost',$,$,$,$,$);\n\
         #41=IFCWALL('real',$,'Real',$,$,$,$,$);",
    );
    assert_eq!(ids_of(index.elements()), vec![41]);
    assert!(index.element(40).is_none());
}

#[test]
fn spatial_entry_with_non_string_guid_is_skipped() {
    let (_file, index) = build_ifc4(
        "#30=IFCBUILDINGSTOREY($,$,'Ghost',$,$,$,$,$,.ELEMENT.,0.);\n\
         #31=IFCBUILDINGSTOREY('ok',$,'Ok',$,$,$,$,$,.ELEMENT.,0.);",
    );
    assert_eq!(ids_of(index.spatial()), vec![31]);
    assert_eq!(index.storeys().len(), 1);
}

#[test]
fn opening_is_neither_element_nor_spatial() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('wall',$,'W',$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);",
    );
    assert!(index.elements().iter().all(|e| e.id != 45));
    assert!(index.spatial().iter().all(|e| e.id != 45));
    assert!(index.element(45).is_none());
}

#[test]
fn project_is_neither_element_nor_spatial() {
    let (_file, index) = build_ifc4(MODEL);
    assert!(index.element(1).is_none());
    assert!(index.elements().iter().all(|e| e.id != 1));
    assert!(index.spatial().iter().all(|e| e.id != 1));
}

#[test]
fn element_lookup_covers_elements_and_spatial_entries() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 40).ifc_type, "IfcWallStandardCase");
    assert_eq!(info(&index, 30).ifc_type, "IfcBuildingStorey");
    assert!(index.element(999).is_none());
}

#[test]
fn by_global_id_finds_elements_and_storeys() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(index.by_global_id("wall1").map(|e| e.id), Some(40));
    assert_eq!(index.by_global_id("st1").map(|e| e.id), Some(31));
    assert!(index.by_global_id("missing").is_none());
}

#[test]
fn by_global_id_does_not_find_openings() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('wall',$,'W',$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);",
    );
    assert!(index.by_global_id("open1").is_none());
}

#[test]
fn short_element_has_optional_fields_none() {
    // Only two arguments: name, object type and tag are absent.
    let (_file, index) = build_ifc4("#40=IFCWALL('w1',$);");
    let wall = info(&index, 40);
    assert_eq!(wall.ifc_type, "IfcWall");
    assert_eq!(wall.name, None);
    assert_eq!(wall.object_type, None);
    assert_eq!(wall.tag, None);
}

#[test]
fn index_schema_is_uppercase_file_schema() {
    let file = StepFile::new("ifc2x3");
    assert_eq!(IfcIndex::build(&file).schema(), "IFC2X3");
    let file = StepFile::new("Ifc4");
    assert_eq!(IfcIndex::build(&file).schema(), "IFC4");
}

#[test]
fn index_schema_is_empty_when_header_has_no_schema() {
    let file = StepFile::parse(
        "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n".as_bytes(),
    )
    .expect("valid file without FILE_SCHEMA");
    assert_eq!(IfcIndex::build(&file).schema(), "");
}

#[test]
fn empty_model_builds_empty_index() {
    let (file, index) = build_ifc4("");
    assert!(index.elements().is_empty());
    assert!(index.spatial().is_empty());
    assert!(index.storeys().is_empty());
    assert!(index.fills_pairs().is_empty());
    assert!(index.counts_by_type().is_empty());
    assert!(index.search(&file, &Query::default()).is_empty());
    assert_rel(index.length_scale(), 1.0);
}

// ------------------------------------------------- containers and storeys

#[test]
fn wall_contained_in_storey_gets_container_and_storey() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 40).container, Some(30));
    assert_eq!(info(&index, 40).storey, Some(30));
}

#[test]
fn slab_contained_in_upper_storey() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 42).container, Some(31));
    assert_eq!(info(&index, 42).storey, Some(31));
}

#[test]
fn space_aggregated_under_storey_has_storey_as_container_and_storey() {
    let (_file, index) = build_ifc4(MODEL);
    let space = info(&index, 50);
    assert_eq!(space.container, Some(30));
    assert_eq!(space.storey, Some(30));
    assert_eq!(space.tag, None);
}

#[test]
fn storey_container_is_building_and_building_container_is_site() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 30).container, Some(20));
    assert_eq!(info(&index, 20).container, Some(10));
}

#[test]
fn site_has_no_container_and_no_storey() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 10).container, None);
    assert_eq!(info(&index, 10).storey, None);
}

#[test]
fn building_without_storey_ancestor_has_no_storey() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 20).storey, None);
}

#[test]
fn storey_is_its_own_storey() {
    let (_file, index) = build_ifc4(MODEL);
    assert_eq!(info(&index, 31).storey, Some(31));
}

#[test]
fn element_contained_in_building_has_no_storey() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #20=IFCBUILDING('bld',$,'B',$,$,$,$,$,.ELEMENT.,$,$,$);\n\
         #40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#40),#20);",
    );
    assert_eq!(info(&index, 40).container, Some(20));
    assert_eq!(info(&index, 40).storey, None);
}

#[test]
fn aggregated_flight_takes_container_of_its_stair() {
    // Flight under stair; stair in storey. The flight's container is the storey, not the stair.
    // A landing under the flight is one level deeper and still gets the storey.
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #40=IFCSTAIR('stair',$,'Stair',$,$,$,$,$,$);\n\
         #41=IFCSTAIRFLIGHT('flight',$,'Flight',$,$,$,$,$,$,$);\n\
         #42=IFCSTAIRFLIGHT('landing',$,'Landing',$,$,$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#40),#30);\n\
         #51=IFCRELAGGREGATES('a',$,$,$,#40,(#41));\n\
         #52=IFCRELAGGREGATES('b',$,$,$,#41,(#42));",
    );
    assert_eq!(info(&index, 40).container, Some(30));
    assert_eq!(info(&index, 41).container, Some(30));
    assert_eq!(info(&index, 41).storey, Some(30));
    assert_eq!(info(&index, 42).container, Some(30));
    assert_eq!(info(&index, 42).storey, Some(30));
}

#[test]
fn element_aggregated_directly_under_storey_takes_storey_as_container() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #50=IFCRELAGGREGATES('a',$,$,$,#30,(#40));",
    );
    assert_eq!(info(&index, 40).container, Some(30));
    assert_eq!(info(&index, 40).storey, Some(30));
}

#[test]
fn contained_relation_wins_over_aggregate_parent() {
    // The wall is contained in storey 30 and aggregated under a stair whose container is storey 31.
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #31=IFCBUILDINGSTOREY('st1',$,'L1',$,$,$,$,$,.ELEMENT.,3000.);\n\
         #40=IFCSTAIR('stair',$,'Stair',$,$,$,$,$,$);\n\
         #41=IFCWALL('wall',$,'W',$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#40),#31);\n\
         #51=IFCRELCONTAINEDINSPATIALSTRUCTURE('c2',$,$,$,(#41),#30);\n\
         #52=IFCRELAGGREGATES('a',$,$,$,#40,(#41));",
    );
    assert_eq!(info(&index, 41).container, Some(30));
    assert_eq!(info(&index, 41).storey, Some(30));
}

#[test]
fn first_containment_relation_in_file_order_wins() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #31=IFCBUILDINGSTOREY('st1',$,'L1',$,$,$,$,$,.ELEMENT.,3000.);\n\
         #40=IFCWALL('wall',$,'W',$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#40),#31);\n\
         #51=IFCRELCONTAINEDINSPATIALSTRUCTURE('c2',$,$,$,(#40),#30);",
    );
    assert_eq!(info(&index, 40).container, Some(31));
    assert_eq!(info(&index, 40).storey, Some(31));
}

#[test]
fn element_contained_in_space_resolves_storey_through_space() {
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #50=IFCSPACE('room',$,'Room',$,$,$,$,$,.ELEMENT.,.INTERNAL.,$);\n\
         #40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #60=IFCRELAGGREGATES('a',$,$,$,#30,(#50));\n\
         #61=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#40),#50);",
    );
    assert_eq!(info(&index, 40).container, Some(50));
    assert_eq!(info(&index, 40).storey, Some(30));
}

#[test]
fn door_fills_opening_takes_host_container() {
    // Door (#41) fills opening #45 in wall #40, which is contained in storey #30.
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #40=IFCWALL('wall1',$,'W',$,$,$,$,$);\n\
         #41=IFCDOOR('door1',$,'D',$,$,$,$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#40),#30);\n\
         #51=IFCRELVOIDSELEMENT('v1',$,$,$,#40,#45);\n\
         #52=IFCRELFILLSELEMENT('f1',$,$,$,#45,#41);",
    );
    let door = info(&index, 41);
    assert_eq!(
        door.container,
        Some(30),
        "host is the wall, whose container is the storey"
    );
    assert_eq!(door.storey, Some(30));
    assert_eq!(index.fills_pairs(), &[(41, 40)]);
    assert!(index.elements().iter().all(|e| e.id != 45));
}

#[test]
fn filler_with_uncontained_host_has_no_container() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('wall1',$,'W',$,$,$,$,$);\n\
         #41=IFCDOOR('door1',$,'D',$,$,$,$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);\n\
         #51=IFCRELVOIDSELEMENT('v1',$,$,$,#40,#45);\n\
         #52=IFCRELFILLSELEMENT('f1',$,$,$,#45,#41);",
    );
    assert_eq!(info(&index, 41).container, None);
    assert_eq!(info(&index, 41).storey, None);
}

#[test]
fn aggregate_cycle_does_not_hang_and_has_no_container() {
    // 40 under 41 and 41 under 40, plus a self-cycle on 42. Nothing is contained in a storey.
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('a',$,'A',$,$,$,$,$);\n\
         #41=IFCCOLUMN('b',$,'B',$,$,$,$,$);\n\
         #42=IFCBEAM('s',$,'S',$,$,$,$,$);\n\
         #50=IFCRELAGGREGATES('x1',$,$,$,#40,(#41));\n\
         #51=IFCRELAGGREGATES('x2',$,$,$,#41,(#40));\n\
         #52=IFCRELAGGREGATES('x3',$,$,$,#42,(#42));",
    );
    assert_eq!(ids_of(index.elements()), vec![40, 41, 42]);
    for id in [40, 41, 42] {
        assert_eq!(info(&index, id).container, None, "#{id}");
        assert_eq!(info(&index, id).storey, None, "#{id}");
    }
}

#[test]
fn malformed_related_elements_gives_no_container() {
    // RelatedElements is '$', so the element is in no containment relation.
    let (_file, index) = build_ifc4(
        "#1=IFCPROJECT('proj',$,'P',$,$,$,$,$,$);\n\
         #30=IFCBUILDINGSTOREY('st0',$,'L0',$,$,$,$,$,.ELEMENT.,0.);\n\
         #40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #50=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,$,#30);",
    );
    assert_eq!(ids_of(index.elements()), vec![40]);
    assert_eq!(info(&index, 40).container, None);
    assert_eq!(info(&index, 40).storey, None);
}

#[test]
fn dangling_aggregate_parent_gives_no_container() {
    // The parent #999 is not in the file, so it is not a spatial parent.
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #50=IFCRELAGGREGATES('a',$,$,$,#999,(#40));",
    );
    assert_eq!(ids_of(index.elements()), vec![40]);
    assert_eq!(info(&index, 40).container, None);
}

// ------------------------------------------------- storeys

#[test]
fn storeys_sorted_by_elevation_ascending() {
    let (_file, index) = build_ifc4(
        "#30=IFCBUILDINGSTOREY('s3',$,'Third',$,$,$,$,$,.ELEMENT.,6000.);\n\
         #31=IFCBUILDINGSTOREY('s1',$,'First',$,$,$,$,$,.ELEMENT.,3000.);\n\
         #32=IFCBUILDINGSTOREY('s0',$,'Ground',$,$,$,$,$,.ELEMENT.,0.);",
    );
    let names: Vec<Option<String>> = index.storeys().into_iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        vec![
            Some("Ground".to_string()),
            Some("First".to_string()),
            Some("Third".to_string())
        ]
    );
}

#[test]
fn storeys_missing_elevation_sorted_last() {
    let (_file, index) = build_ifc4(
        "#30=IFCBUILDINGSTOREY('nil',$,'Nil',$,$,$,$,$,.ELEMENT.,$);\n\
         #31=IFCBUILDINGSTOREY('mid',$,'Mid',$,$,$,$,$,.ELEMENT.,3.);\n\
         #32=IFCBUILDINGSTOREY('gnd',$,'Ground',$,$,$,$,$,.ELEMENT.,0.);",
    );
    let storeys = index.storeys();
    assert_eq!(ids_of_storeys(&storeys), vec![32, 31, 30]);
    assert_eq!(storeys[2].elevation, None);
}

fn ids_of_storeys(list: &[StoreyInfo]) -> Vec<EntityId> {
    list.iter().map(|s| s.id).collect()
}

#[test]
fn storeys_with_equal_elevation_keep_file_order() {
    // Both at 3.0; file order is 50 then 30, which is not id order.
    let (_file, index) = build_ifc4(
        "#50=IFCBUILDINGSTOREY('tieA',$,'A',$,$,$,$,$,.ELEMENT.,3.);\n\
         #30=IFCBUILDINGSTOREY('tieB',$,'B',$,$,$,$,$,.ELEMENT.,3.);",
    );
    assert_eq!(ids_of_storeys(&index.storeys()), vec![50, 30]);
}

#[test]
fn storey_elevation_is_in_model_units_not_metres() {
    // Millimetre file: elevation 3000 stays 3000 model units.
    let (file, index) = build_ifc4(&format!(
        "{UNIT_PROJECT_IFC4}#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #30=IFCBUILDINGSTOREY('st1',$,'L1',$,$,$,$,$,.ELEMENT.,3000.);"
    ));
    assert_rel(index.length_scale(), length_unit_scale(&file));
    let storeys = index.storeys();
    assert_rel(storeys[0].elevation.expect("elevation present"), 3000.0);
}

#[test]
fn storey_integer_elevation_and_non_numeric_elevation() {
    let (_file, index) = build_ifc4(
        "#30=IFCBUILDINGSTOREY('int',$,'Int',$,$,$,$,$,.ELEMENT.,3);\n\
         #31=IFCBUILDINGSTOREY('txt',$,'Txt',$,$,$,$,$,.ELEMENT.,'high');",
    );
    let storeys = index.storeys();
    assert_eq!(storeys[0].id, 30);
    assert_rel(storeys[0].elevation.expect("integer elevation"), 3.0);
    assert_eq!(storeys[1].id, 31);
    assert_eq!(storeys[1].elevation, None);
}

#[test]
fn storeys_empty_when_no_storey_entities() {
    let (_file, index) = build_ifc4("#40=IFCWALL('w',$,'W',$,$,$,$,$);");
    assert!(index.storeys().is_empty());
}

#[test]
fn storeys_from_model_expose_fields() {
    let (_file, index) = build_ifc4(MODEL);
    let storeys = index.storeys();
    assert_eq!(ids_of_storeys(&storeys), vec![30, 31]);
    assert_eq!(storeys[0].global_id, "st0");
    assert_eq!(storeys[0].name.as_deref(), Some("Level 00"));
    assert_rel(storeys[1].elevation.expect("elevation"), 3000.0);
}

// ------------------------------------------------- property sets

#[test]
fn occurrence_single_ref_pset_is_not_from_type() {
    let sets = pset_with("IFCPROPERTYSINGLEVALUE('P',$,.T.,$)");
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].name, "Pset_T");
    assert_eq!(sets[0].id, 3);
    assert!(!sets[0].from_type);
}

#[test]
fn occurrence_list_of_refs_yields_each_set_in_order() {
    let sets = occurrence_sets(
        "#2=IFCPROPERTYSINGLEVALUE('A',$,IFCINTEGER(1),$);\n\
         #3=IFCPROPERTYSET('psA',$,'Pset_A',$,(#2));\n\
         #5=IFCPROPERTYSINGLEVALUE('B',$,IFCLABEL('x'),$);\n\
         #6=IFCPROPERTYSET('psB',$,'Pset_B',$,(#5));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),(#3,#6));",
    );
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["Pset_A", "Pset_B"]);
    assert_eq!(sets.iter().map(|s| s.id).collect::<Vec<_>>(), vec![3, 6]);
    assert!(sets.iter().all(|s| !s.from_type));
}

#[test]
fn unrelated_element_gets_no_property_sets() {
    let file = ifc4(
        "#1=IFCWALL('w1',$,'W',$,$,$,$,$);\n\
         #2=IFCWALL('w2',$,'W2',$,$,$,$,$);\n\
         #3=IFCPROPERTYSET('ps',$,'Pset_T',$,());\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#3);",
    );
    let index = IfcIndex::build(&file);
    assert_eq!(index.property_sets(&file, 1).len(), 1);
    assert!(index.property_sets(&file, 2).is_empty());
}

#[test]
fn type_sets_are_marked_from_type() {
    let file = ifc4(
        "#1=IFCWALL('w1',$,'W',$,$,$,$,$);\n\
         #2=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('1HR'),$);\n\
         #3=IFCPROPERTYSET('ps_t',$,'Pset_TypeOnly',$,(#2));\n\
         #4=IFCWALLTYPE('wt',$,'Basic',$,$,(#3));\n\
         #5=IFCRELDEFINESBYTYPE('rt',$,$,$,(#1),#4);",
    );
    let sets = IfcIndex::build(&file).property_sets(&file, 1);
    assert_eq!(sets.len(), 1);
    assert!(sets[0].from_type);
    assert_eq!(sets[0].name, "Pset_TypeOnly");
    assert_eq!(
        sets[0].properties,
        vec![("FireRating".to_string(), PropValue::Text("1HR".into()))]
    );
}

#[test]
fn occurrence_sets_precede_type_sets_regardless_of_file_order() {
    // The type relation is written first in the file; occurrence sets still come first.
    let file = ifc4(
        "#1=IFCWALL('w1',$,'W',$,$,$,$,$);\n\
         #8=IFCRELDEFINESBYTYPE('r2',$,$,$,(#1),#7);\n\
         #2=IFCPROPERTYSINGLEVALUE('Occ',$,.T.,$);\n\
         #3=IFCPROPERTYSET('ps_o',$,'Pset_Occ',$,(#2));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r1',$,$,$,(#1),#3);\n\
         #5=IFCPROPERTYSINGLEVALUE('Typ',$,IFCLABEL('x'),$);\n\
         #6=IFCPROPERTYSET('ps_t',$,'Pset_Typ',$,(#5));\n\
         #7=IFCWALLTYPE('wt',$,'Basic',$,$,(#6));",
    );
    let sets = IfcIndex::build(&file).property_sets(&file, 1);
    let flags: Vec<(String, bool)> = sets.iter().map(|s| (s.name.clone(), s.from_type)).collect();
    assert_eq!(
        flags,
        vec![
            ("Pset_Occ".to_string(), false),
            ("Pset_Typ".to_string(), true)
        ]
    );
}

#[test]
fn type_object_without_property_sets_contributes_nothing() {
    let file = ifc4(
        "#1=IFCWALL('w1',$,'W',$,$,$,$,$);\n\
         #4=IFCWALLTYPE('wt',$,'Basic',$,$,$);\n\
         #5=IFCRELDEFINESBYTYPE('rt',$,$,$,(#1),#4);",
    );
    assert!(IfcIndex::build(&file).property_sets(&file, 1).is_empty());
}

#[test]
fn property_set_missing_name_is_empty_string() {
    let sets = occurrence_sets(
        "#2=IFCPROPERTYSINGLEVALUE('P',$,.T.,$);\n\
         #3=IFCPROPERTYSET('ps',$,$,$,(#2));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#3);",
    );
    assert_eq!(sets[0].name, "");
}

#[test]
fn property_without_name_is_skipped() {
    let sets = occurrence_sets(
        "#2=IFCPROPERTYSINGLEVALUE($,$,IFCLABEL('x'),$);\n\
         #5=IFCPROPERTYSINGLEVALUE('Kept',$,.T.,$);\n\
         #3=IFCPROPERTYSET('ps',$,'Pset_T',$,(#2,#5));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#3);",
    );
    let names: Vec<&str> = sets[0].properties.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["Kept"]);
}

#[test]
fn unknown_named_property_kind_gives_null_value() {
    let sets = pset_with("IFCPROPERTYLISTVALUE('L',$,(IFCLABEL('a')),$)");
    assert_eq!(sets[0].properties, vec![("L".to_string(), PropValue::Null)]);
}

#[test]
fn properties_keep_list_order() {
    let sets = occurrence_sets(
        "#2=IFCPROPERTYSINGLEVALUE('Zed',$,.T.,$);\n\
         #5=IFCPROPERTYSINGLEVALUE('Alpha',$,.F.,$);\n\
         #6=IFCPROPERTYSINGLEVALUE('Mid',$,IFCINTEGER(2),$);\n\
         #3=IFCPROPERTYSET('ps',$,'Pset_T',$,(#2,#5,#6));\n\
         #4=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#3);",
    );
    let names: Vec<&str> = sets[0].properties.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["Zed", "Alpha", "Mid"]);
}

#[test]
fn quantities_become_real_values() {
    let sets = occurrence_sets(
        "#2=IFCQUANTITYLENGTH('Length',$,$,IFCLENGTHMEASURE(3.5));\n\
         #3=IFCQUANTITYAREA('Area',$,$,12.25);\n\
         #4=IFCQUANTITYVOLUME('Volume',$,$,0.5);\n\
         #5=IFCQUANTITYCOUNT('Count',$,$,2);\n\
         #6=IFCQUANTITYWEIGHT('Weight',$,$,100.);\n\
         #7=IFCQUANTITYTIME('Time',$,$,60.);\n\
         #8=IFCELEMENTQUANTITY('qto',$,'Qto_Test',$,$,(#2,#3,#4,#5,#6,#7));\n\
         #9=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#1),#8);",
    );
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].name, "Qto_Test");
    let props = &sets[0].properties;
    assert_eq!(props.len(), 6);
    let expected = [
        ("Length", 3.5),
        ("Area", 12.25),
        ("Volume", 0.5),
        ("Count", 2.0),
        ("Weight", 100.0),
        ("Time", 60.0),
    ];
    for ((name, value), (want_name, want)) in props.iter().zip(expected) {
        assert_eq!(name, want_name);
        assert_rel(real_of(value), want);
    }
}

#[test]
fn boolean_values_typed_and_untyped() {
    assert_eq!(one_value("IFCBOOLEAN(.T.)"), PropValue::Bool(true));
    assert_eq!(one_value("IFCBOOLEAN(.F.)"), PropValue::Bool(false));
    assert_eq!(one_value(".T."), PropValue::Bool(true));
    assert_eq!(one_value(".F."), PropValue::Bool(false));
}

#[test]
fn integer_and_real_values_typed_and_untyped() {
    assert_eq!(one_value("7"), PropValue::Int(7));
    assert_eq!(one_value("IFCINTEGER(-3)"), PropValue::Int(-3));
    assert_rel_value(one_value("2.5"), 2.5);
    assert_rel_value(one_value("IFCREAL(0.125)"), 0.125);
    assert_rel_value(one_value("IFCLENGTHMEASURE(3000.)"), 3000.0);
}

fn assert_rel_value(v: PropValue, expected: f64) {
    assert_rel(real_of(&v), expected);
}

#[test]
fn string_values_typed_and_untyped() {
    assert_eq!(one_value("'abc'"), PropValue::Text("abc".into()));
    assert_eq!(
        one_value("IFCLABEL('Concrete')"),
        PropValue::Text("Concrete".into())
    );
    assert_eq!(one_value("'it''s'"), PropValue::Text("it's".into()));
}

#[test]
fn null_and_unknown_enum_values_are_null() {
    assert_eq!(one_value("$"), PropValue::Null);
    assert_eq!(one_value(".U."), PropValue::Null);
}

#[test]
fn other_enum_values_are_text() {
    assert!(matches!(one_value(".A."), PropValue::Text(_)));
}

#[test]
fn enumerated_values_joined_with_comma_space() {
    assert_eq!(
        enum_value("(IFCLABEL('red'),IFCLABEL('blue'))"),
        PropValue::Text("red, blue".into())
    );
    assert_eq!(
        enum_value("('a','b','c')"),
        PropValue::Text("a, b, c".into())
    );
    assert_eq!(enum_value("(1,2,3)"), PropValue::Text("1, 2, 3".into()));
}

#[test]
fn enumerated_empty_or_absent_values_are_null() {
    assert_eq!(enum_value("()"), PropValue::Null);
    assert_eq!(enum_value("$"), PropValue::Null);
}

// ------------------------------------------------- search

#[test]
fn search_default_query_returns_elements_and_spatial_sorted_by_id() {
    assert_eq!(
        hits(&Query::default()),
        vec![30, 31, 40, 41, 42, 43, 44, 50]
    );
}

#[test]
fn search_type_group_wall_matches_base_and_cases() {
    assert_eq!(hits(&q_types(&["IFCWALL"])), vec![40, 41, 44]);
}

#[test]
fn search_exact_standardcase_type_excludes_base_wall() {
    assert_eq!(hits(&q_types(&["IFCWALLSTANDARDCASE"])), vec![40, 41]);
}

#[test]
fn search_multiple_types_match_any() {
    assert_eq!(hits(&q_types(&["IFCDOOR", "IFCSLAB"])), vec![42, 43]);
}

#[test]
fn search_includes_spatial_entries_by_type() {
    assert_eq!(hits(&q_types(&["IFCSPACE"])), vec![50]);
    assert_eq!(hits(&q_types(&["IFCSPATIALELEMENT"])), vec![30, 31, 50]);
}

#[test]
fn search_name_is_case_insensitive_substring() {
    let q = Query {
        name: Some("WALL".into()),
        ..Default::default()
    };
    assert_eq!(hits(&q), vec![40, 41]);
}

#[test]
fn search_name_never_matches_unnamed_element() {
    // Slab 43 has no name at all, so a name filter never selects it (no other entry says "floor").
    let q = Query {
        name: Some("floor".into()),
        ..Default::default()
    };
    assert!(hits(&q).is_empty());
}

#[test]
fn search_name_matches_spatial_entries() {
    let q = Query {
        name: Some("office".into()),
        ..Default::default()
    };
    assert_eq!(hits(&q), vec![50]);
}

#[test]
fn search_global_ids_exact_match() {
    let q = Query {
        global_ids: vec!["wall1".into(), "sp1".into()],
        ..Default::default()
    };
    assert_eq!(hits(&q), vec![40, 50]);
    let partial = Query {
        global_ids: vec!["wall".into()],
        ..Default::default()
    };
    assert!(hits(&partial).is_empty());
}

#[test]
fn search_empty_global_ids_matches_everything() {
    let q = Query {
        global_ids: vec![],
        ..Default::default()
    };
    assert_eq!(hits(&q), hits(&Query::default()));
}

#[test]
fn search_storey_filter_leaves_the_storey_entry_itself_out() {
    // (v0.5.0) A storey is not on itself: "level 01" matches its contents and nothing else.
    let q = Query {
        storey: Some("level 01".into()),
        ..Default::default()
    };
    assert_eq!(hits(&q), vec![41, 44]);
}

#[test]
fn search_storey_filter_includes_contained_and_aggregated_entries() {
    let q = Query {
        storey: Some("LEVEL 00".into()),
        ..Default::default()
    };
    assert_eq!(hits(&q), vec![40, 42, 43, 50]);
}

#[test]
fn search_property_value_true_matches_bool() {
    assert_eq!(hits(&q_prop(None, "IsExternal", Some("true"))), vec![40]);
    assert!(hits(&q_prop(None, "IsExternal", Some("false"))).is_empty());
}

#[test]
fn search_property_pset_name_is_case_insensitive_and_value_optional() {
    assert_eq!(
        hits(&q_prop(Some("pset_wallcommon"), "isexternal", None)),
        vec![40]
    );
}

#[test]
fn search_property_real_matches_numerically() {
    assert_eq!(
        hits(&q_prop(None, "ThermalTransmittance", Some("2.5"))),
        vec![40]
    );
    assert!(hits(&q_prop(None, "ThermalTransmittance", Some("2.6"))).is_empty());
}

#[test]
fn search_property_text_matches_case_insensitively() {
    assert_eq!(hits(&q_prop(None, "FireRating", Some("2hr"))), vec![40]);
}

#[test]
fn search_property_from_type_set_is_searchable() {
    // Door 42 gets Pset_DoorCommon through its type object.
    assert_eq!(
        hits(&q_prop(Some("Pset_DoorCommon"), "FireExit", Some("false"))),
        vec![42]
    );
}

#[test]
fn search_property_null_value_matches_name_only() {
    assert_eq!(hits(&q_prop(None, "Note", None)), vec![40]);
    assert!(hits(&q_prop(None, "Note", Some("x"))).is_empty());
}

#[test]
fn search_property_wrong_pset_does_not_match() {
    assert!(hits(&q_prop(Some("Pset_DoorCommon"), "IsExternal", None)).is_empty());
    assert!(hits(&q_prop(Some("Pset_WallCommon"), "FireExit", None)).is_empty());
}

#[test]
fn search_combined_type_and_name() {
    let mut q = q_types(&["IFCWALL"]);
    q.name = Some("north".into());
    assert_eq!(hits(&q), vec![40]);
}

#[test]
fn search_combined_type_and_storey() {
    let mut q = q_types(&["IFCWALL"]);
    q.storey = Some("level 01".into());
    assert_eq!(hits(&q), vec![41, 44]);
}

#[test]
fn search_combined_type_storey_and_property() {
    let mut q = q_types(&["IFCWALL"]);
    q.storey = Some("level 00".into());
    q.property = Some(PropertyFilter {
        pset: None,
        name: "IsExternal".into(),
        value: Some("true".into()),
    });
    assert_eq!(hits(&q), vec![40]);
}

#[test]
fn search_limit_keeps_lowest_ids() {
    let mut q = q_types(&["IFCWALL"]);
    q.limit = Some(2);
    assert_eq!(hits(&q), vec![40, 41]);
    q.limit = Some(1);
    assert_eq!(hits(&q), vec![40]);
    q.limit = Some(10);
    assert_eq!(hits(&q), vec![40, 41, 44]);
}

#[test]
fn search_limit_zero_returns_nothing() {
    let q = Query {
        limit: Some(0),
        ..Default::default()
    };
    assert!(hits(&q).is_empty());
}

#[test]
fn search_limit_applied_after_filters() {
    // Candidates in id order that match: 42, 43, 50. The limit of 2 keeps the first two of those.
    let mut q = q_types(&["IFCDOOR", "IFCSLAB", "IFCSPACE"]);
    q.storey = Some("level 00".into());
    q.limit = Some(2);
    assert_eq!(hits(&q), vec![42, 43]);
}

#[test]
fn search_unknown_type_returns_nothing() {
    assert!(hits(&q_types(&["IFCFOOBAR"])).is_empty());
}

// ------------------------------------------------- fills and counts

#[test]
fn fills_pairs_empty_without_relations() {
    let (_file, index) = build_ifc4(MODEL);
    assert!(index.fills_pairs().is_empty());
}

#[test]
fn fills_pairs_emits_filler_and_host() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('wall1',$,'W',$,$,$,$,$);\n\
         #41=IFCDOOR('door1',$,'D',$,$,$,$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);\n\
         #51=IFCRELVOIDSELEMENT('v1',$,$,$,#40,#45);\n\
         #52=IFCRELFILLSELEMENT('f1',$,$,$,#45,#41);",
    );
    assert_eq!(index.fills_pairs(), &[(41, 40)]);
}

#[test]
fn fills_pairs_requires_a_matching_void() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('wall1',$,'W',$,$,$,$,$);\n\
         #41=IFCDOOR('door1',$,'D',$,$,$,$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('open1',$,'Opening',$,$,$,$,$);\n\
         #52=IFCRELFILLSELEMENT('f1',$,$,$,#45,#41);",
    );
    assert!(index.fills_pairs().is_empty());
}

#[test]
fn fills_pairs_in_file_order() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('w1',$,'W1',$,$,$,$,$);\n\
         #41=IFCWALL('w2',$,'W2',$,$,$,$,$);\n\
         #42=IFCDOOR('d1',$,'D1',$,$,$,$,$,$,$,$);\n\
         #43=IFCWINDOW('n1',$,'N1',$,$,$,$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('o1',$,'O1',$,$,$,$,$);\n\
         #46=IFCOPENINGELEMENT('o2',$,'O2',$,$,$,$,$);\n\
         #51=IFCRELVOIDSELEMENT('v1',$,$,$,#40,#45);\n\
         #52=IFCRELVOIDSELEMENT('v2',$,$,$,#41,#46);\n\
         #53=IFCRELFILLSELEMENT('f2',$,$,$,#46,#43);\n\
         #54=IFCRELFILLSELEMENT('f1',$,$,$,#45,#42);",
    );
    assert_eq!(index.fills_pairs(), &[(43, 41), (42, 40)]);
}

#[test]
fn counts_sorted_by_count_then_name() {
    let (_file, index) = build_ifc4(
        "#40=IFCWALL('a',$,'A',$,$,$,$,$);\n\
         #41=IFCWALL('b',$,'B',$,$,$,$,$);\n\
         #42=IFCWALLSTANDARDCASE('c',$,'C',$,$,$,$,$);\n\
         #43=IFCDOOR('d',$,'D',$,$,$,$,$,$,$,$);\n\
         #44=IFCDOOR('e',$,'E',$,$,$,$,$,$,$,$);\n\
         #45=IFCSLAB('f',$,'F',$,$,$,$,$,.FLOOR.);",
    );
    let raw = index.counts_by_type();
    let counts: Vec<(&str, usize)> = raw.iter().map(|(n, c)| (n.as_str(), *c)).collect();
    assert_eq!(
        counts,
        vec![
            ("IfcDoor", 2),
            ("IfcWall", 2),
            ("IfcSlab", 1),
            ("IfcWallStandardCase", 1)
        ]
    );
}

#[test]
fn counts_exclude_spatial_entries_and_openings() {
    let (_file, index) = build_ifc4(
        "#30=IFCBUILDINGSTOREY('st',$,'L',$,$,$,$,$,.ELEMENT.,0.);\n\
         #31=IFCSPACE('sp',$,'S',$,$,$,$,$,.ELEMENT.,.INTERNAL.,$);\n\
         #40=IFCWALL('w',$,'W',$,$,$,$,$);\n\
         #45=IFCOPENINGELEMENT('o',$,'O',$,$,$,$,$);",
    );
    let counts = index.counts_by_type();
    assert_eq!(counts, vec![("IfcWall".to_string(), 1)]);
}
