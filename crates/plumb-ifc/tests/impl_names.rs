//! Canonical names, type classification, type groups and length units.

use plumb_ifc::{
    canonical_type_name, is_opening_type, is_product_type, is_spatial_type, length_unit_scale,
    type_matches,
};
use plumb_step::StepFile;

fn parse(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

const SPATIAL_NAMES: &[&str] = &[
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

const OPENING_NAMES: &[&str] = &[
    "IFCOPENINGELEMENT",
    "IFCOPENINGSTANDARDCASE",
    "IFCVOIDINGFEATURE",
];

const PRODUCT_NAMES: &[&str] = &[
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

#[test]
fn canonical_examples_from_contract() {
    let cases = [
        (
            "IFCDISTRIBUTIONCONTROLELEMENT",
            "IfcDistributionControlElement",
        ),
        ("IFCFIRESUPPRESSIONTERMINAL", "IfcFireSuppressionTerminal"),
        ("IFCSYSTEMFURNITUREELEMENT", "IfcSystemFurnitureElement"),
        ("IFCEXTERNALSPATIALELEMENT", "IfcExternalSpatialElement"),
        ("IFCSTAIRFLIGHT", "IfcStairFlight"),
        ("IFCOPENINGSTANDARDCASE", "IfcOpeningStandardCase"),
        ("IFCWALLSTANDARDCASE", "IfcWallStandardCase"),
        ("IFCBUILDINGELEMENTPROXY", "IfcBuildingElementProxy"),
        ("IFCDUCTSEGMENT", "IfcDuctSegment"),
        ("IFCCABLECARRIERSEGMENT", "IfcCableCarrierSegment"),
        ("IFCAIRTERMINALBOX", "IfcAirTerminalBox"),
        ("IFCBUILDINGSTOREY", "IfcBuildingStorey"),
        ("IFCPROJECT", "IfcProject"),
        (
            "IFCRELCONTAINEDINSPATIALSTRUCTURE",
            "IfcRelContainedInSpatialStructure",
        ),
        ("IFCPROPERTYSINGLEVALUE", "IfcPropertySingleValue"),
        ("IFCCARTESIANPOINT", "IfcCartesianPoint"),
    ];
    for (upper, expected) in cases {
        assert_eq!(canonical_type_name(upper), expected, "{upper}");
    }
}

#[test]
fn canonical_names_for_every_product_and_spatial_type() {
    for name in PRODUCT_NAMES
        .iter()
        .chain(SPATIAL_NAMES)
        .chain(OPENING_NAMES)
    {
        let canonical = canonical_type_name(name);
        assert!(canonical.starts_with("Ifc"), "{name} -> {canonical}");
        assert_eq!(
            canonical.to_ascii_uppercase(),
            *name,
            "{name} -> {canonical}"
        );
        // Every name is a table entry, so no word is glued together by the fallback rule:
        // each word of the table name starts with an upper-case letter.
        assert!(canonical
            .chars()
            .nth(3)
            .is_some_and(|c| c.is_ascii_uppercase()));
    }
}

#[test]
fn canonical_fallback_rules() {
    assert_eq!(canonical_type_name("IFCFOOBAR"), "IfcFoobar");
    assert_eq!(canonical_type_name("IFCX"), "IfcX");
    assert_eq!(canonical_type_name("IFC"), "Ifc");
    assert_eq!(canonical_type_name("FOO"), "Foo");
    assert_eq!(canonical_type_name("A"), "A");
    assert_eq!(canonical_type_name(""), "");
    assert_eq!(canonical_type_name("ifcwall"), "IfcWall");
    assert_eq!(canonical_type_name("IFCNEWENTITYNAME"), "IfcNewentityname");
}

#[test]
fn product_table_classification() {
    for name in PRODUCT_NAMES {
        assert!(is_product_type(name), "{name}");
        assert!(!is_spatial_type(name), "{name}");
    }
    for name in SPATIAL_NAMES {
        assert!(is_product_type(name), "{name}");
        assert!(is_spatial_type(name), "{name}");
        assert!(!is_opening_type(name), "{name}");
    }
    for name in OPENING_NAMES {
        assert!(is_product_type(name), "{name}");
        assert!(is_opening_type(name), "{name}");
        assert!(!is_spatial_type(name), "{name}");
    }
}

#[test]
fn non_products_are_not_products() {
    for name in [
        "IFCPROJECT",
        "IFCPROPERTYSET",
        "IFCRELAGGREGATES",
        "IFCCARTESIANPOINT",
        "IFCWALLTYPE",
        "IFCOWNERHISTORY",
        "IFCEXTRUDEDAREASOLID",
        "IFCRELDEFINESBYPROPERTIES",
        "IFCUNITASSIGNMENT",
        "",
    ] {
        assert!(!is_product_type(name), "{name}");
        assert!(!is_spatial_type(name), "{name}");
        assert!(!is_opening_type(name), "{name}");
    }
}

#[test]
fn classification_is_case_insensitive() {
    assert!(is_product_type("ifcwall"));
    assert!(is_spatial_type("IfcBuildingStorey"));
    assert!(is_opening_type("ifcOpeningElement"));
    assert!(!is_product_type("ifcProject"));
}

#[test]
fn type_matches_equality_and_case() {
    assert!(type_matches("IFCWALL", "IFCWALL"));
    assert!(type_matches("ifcwall", "IFCWALL"));
    assert!(type_matches("IFCDOOR", "ifcdoor"));
    assert!(!type_matches("IFCWALL", "IFCSLAB"));
    assert!(!type_matches("IFCFOO", "IFCWALL"));
    assert!(type_matches("IFCFOO", "IFCFOO"));
}

#[test]
fn type_matches_wall_slab_beam_column_member_plate_door_window() {
    assert!(type_matches("IFCWALL", "IFCWALLSTANDARDCASE"));
    assert!(type_matches("IFCWALL", "IFCWALLELEMENTEDCASE"));
    assert!(!type_matches("IFCWALLSTANDARDCASE", "IFCWALL"));
    assert!(type_matches("IFCSLAB", "IFCSLABSTANDARDCASE"));
    assert!(type_matches("IFCSLAB", "IFCSLABELEMENTEDCASE"));
    assert!(type_matches("IFCBEAM", "IFCBEAMSTANDARDCASE"));
    assert!(type_matches("IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"));
    assert!(type_matches("IFCMEMBER", "IFCMEMBERSTANDARDCASE"));
    assert!(type_matches("IFCPLATE", "IFCPLATESTANDARDCASE"));
    assert!(type_matches("IFCDOOR", "IFCDOORSTANDARDCASE"));
    assert!(type_matches("IFCWINDOW", "IFCWINDOWSTANDARDCASE"));
    assert!(type_matches("IFCOPENINGELEMENT", "IFCOPENINGSTANDARDCASE"));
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
    assert!(!type_matches("IFCFURNISHINGELEMENT", "IFCDOOR"));

    for member in [
        "IFCDUCTSEGMENT",
        "IFCPIPESEGMENT",
        "IFCCABLECARRIERSEGMENT",
        "IFCCABLESEGMENT",
    ] {
        assert!(type_matches("IFCFLOWSEGMENT", member), "{member}");
    }
    assert!(!type_matches("IFCFLOWSEGMENT", "IFCDUCTFITTING"));

    for member in [
        "IFCDUCTFITTING",
        "IFCPIPEFITTING",
        "IFCCABLECARRIERFITTING",
        "IFCCABLEFITTING",
    ] {
        assert!(type_matches("IFCFLOWFITTING", member), "{member}");
    }
    assert!(!type_matches("IFCFLOWFITTING", "IFCDUCTSEGMENT"));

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
        assert!(type_matches("IFCFLOWTERMINAL", member), "{member}");
    }
    assert!(!type_matches("IFCFLOWTERMINAL", "IFCVALVE"));
}

#[test]
fn type_matches_distribution_element_group() {
    for member in [
        "IFCDISTRIBUTIONFLOWELEMENT",
        "IFCDISTRIBUTIONCONTROLELEMENT",
        "IFCFLOWSEGMENT",
        "IFCFLOWFITTING",
        "IFCFLOWTERMINAL",
        "IFCDUCTSEGMENT",
        "IFCPIPESEGMENT",
        "IFCCABLECARRIERSEGMENT",
        "IFCCABLESEGMENT",
        "IFCDUCTFITTING",
        "IFCPIPEFITTING",
        "IFCCABLECARRIERFITTING",
        "IFCCABLEFITTING",
        "IFCAIRTERMINAL",
        "IFCSANITARYTERMINAL",
        "IFCWASTETERMINAL",
        "IFCFIRESUPPRESSIONTERMINAL",
        "IFCLIGHTFIXTURE",
        "IFCLAMP",
        "IFCOUTLET",
        "IFCELECTRICAPPLIANCE",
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
        assert!(type_matches("IFCDISTRIBUTIONELEMENT", member), "{member}");
    }
    assert!(!type_matches("IFCDISTRIBUTIONELEMENT", "IFCWALL"));
    assert!(!type_matches("IFCDISTRIBUTIONELEMENT", "IFCSPACE"));
}

#[test]
fn type_matches_building_element_group() {
    for member in [
        "IFCWALL",
        "IFCWALLSTANDARDCASE",
        "IFCWALLELEMENTEDCASE",
        "IFCSLAB",
        "IFCSLABSTANDARDCASE",
        "IFCSLABELEMENTEDCASE",
        "IFCBEAM",
        "IFCBEAMSTANDARDCASE",
        "IFCCOLUMN",
        "IFCCOLUMNSTANDARDCASE",
        "IFCMEMBER",
        "IFCMEMBERSTANDARDCASE",
        "IFCPLATE",
        "IFCPLATESTANDARDCASE",
        "IFCDOOR",
        "IFCDOORSTANDARDCASE",
        "IFCWINDOW",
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
        assert!(type_matches("IFCBUILDINGELEMENT", member), "{member}");
    }
    assert!(!type_matches("IFCBUILDINGELEMENT", "IFCDUCTSEGMENT"));
    assert!(!type_matches("IFCBUILDINGELEMENT", "IFCSPACE"));
    assert!(!type_matches(
        "IFCBUILDINGELEMENT",
        "IFCBUILDINGELEMENTPART"
    ));
}

#[test]
fn type_matches_element_product_and_spatial_groups() {
    assert!(type_matches("IFCELEMENT", "IFCWALL"));
    assert!(type_matches("IFCELEMENT", "IFCDUCTSEGMENT"));
    assert!(type_matches("IFCELEMENT", "IFCDOOR"));
    assert!(!type_matches("IFCELEMENT", "IFCANNOTATION"));
    assert!(!type_matches("IFCELEMENT", "IFCGRID"));
    assert!(!type_matches("IFCELEMENT", "IFCPROXY"));
    assert!(!type_matches("IFCELEMENT", "IFCBUILDINGSTOREY"));
    assert!(!type_matches("IFCELEMENT", "IFCSPACE"));
    assert!(!type_matches("IFCELEMENT", "IFCPROJECT"));

    assert!(type_matches("IFCPRODUCT", "IFCWALL"));
    assert!(type_matches("IFCPRODUCT", "IFCBUILDINGSTOREY"));
    assert!(type_matches("IFCPRODUCT", "IFCOPENINGELEMENT"));
    assert!(type_matches("IFCPRODUCT", "IFCANNOTATION"));
    assert!(!type_matches("IFCPRODUCT", "IFCPROJECT"));
    assert!(!type_matches("IFCPRODUCT", "IFCPROPERTYSET"));

    for group in ["IFCSPATIALELEMENT", "IFCSPATIALSTRUCTUREELEMENT"] {
        assert!(type_matches(group, "IFCSPACE"), "{group}");
        assert!(type_matches(group, "IFCBUILDINGSTOREY"), "{group}");
        assert!(type_matches(group, "IFCSITE"), "{group}");
        assert!(type_matches(group, "IFCBUILDING"), "{group}");
        assert!(!type_matches(group, "IFCWALL"), "{group}");
        assert!(!type_matches(group, "IFCPROJECT"), "{group}");
    }
}

#[test]
fn units_default_and_metres() {
    let plain = parse("#1=IFCPROJECT('P',$,'p',$,$,$,$,$,$);");
    assert_eq!(length_unit_scale(&plain), 1.0);
    assert_eq!(length_unit_scale(&parse("")), 1.0);

    let metre = parse(
        "#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n#2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);",
    );
    assert_eq!(length_unit_scale(&metre), 1.0);
}

fn units_with(list: &str, extra: &str) -> StepFile {
    parse(&format!(
        "#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n#2=IFCUNITASSIGNMENT(({list}));\n{extra}"
    ))
}

#[test]
fn units_si_prefixes() {
    let cases = [
        ("MILLI", 1e-3),
        ("KILO", 1e3),
        ("CENTI", 1e-2),
        ("MICRO", 1e-6),
        ("DECI", 1e-1),
        ("HECTO", 1e2),
        ("DECA", 1e1),
        ("MEGA", 1e6),
        ("NANO", 1e-9),
    ];
    for (prefix, expected) in cases {
        let file = units_with(
            "#3",
            &format!("#3=IFCSIUNIT(*,.LENGTHUNIT.,.{prefix}.,.METRE.);"),
        );
        let scale = length_unit_scale(&file);
        assert!(
            (scale - expected).abs() <= expected * 1e-12,
            "{prefix}: {scale}"
        );
    }
}

#[test]
fn units_millimetres_from_project() {
    let file = units_with("#3", "#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);");
    assert!((length_unit_scale(&file) - 0.001).abs() < 1e-15);
}

#[test]
fn units_non_metre_si_unit_is_one() {
    let file = units_with("#3", "#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.FOOT.);");
    assert_eq!(length_unit_scale(&file), 1.0);
    let file = units_with("#3", "#3=IFCSIUNIT(*,.LENGTHUNIT.,.KILO.,.GRAM.);");
    assert_eq!(length_unit_scale(&file), 1.0);
}

#[test]
fn units_first_length_unit_in_list_is_used() {
    let file = units_with(
        "#4,#5,#6",
        "#4=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);\n\
         #5=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n\
         #6=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);",
    );
    assert!((length_unit_scale(&file) - 0.01).abs() < 1e-15);
}

#[test]
fn units_only_non_length_units_is_one() {
    let file = units_with("#4", "#4=IFCSIUNIT(*,.AREAUNIT.,.MILLI.,.SQUARE_METRE.);");
    assert_eq!(length_unit_scale(&file), 1.0);
}

#[test]
fn units_feet_by_conversion() {
    let file = units_with(
        "#5",
        "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'FOOT',#6);\n\
         #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#7);\n\
         #7=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);",
    );
    assert!((length_unit_scale(&file) - 0.3048).abs() < 1e-15);
}

#[test]
fn units_inch_by_conversion_to_millimetres() {
    let file = units_with(
        "#5",
        "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'INCH',#6);\n\
         #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(25.4),#7);\n\
         #7=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);",
    );
    assert!((length_unit_scale(&file) - 0.0254).abs() < 1e-12);
}

#[test]
fn units_conversion_with_unknown_component_uses_one() {
    let file = units_with(
        "#5",
        "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'X',#6);\n\
         #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(2.5),#99);",
    );
    assert!((length_unit_scale(&file) - 2.5).abs() < 1e-15);
}

#[test]
fn units_conversion_cycle_terminates() {
    let file = units_with(
        "#5",
        "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'X',#6);\n\
         #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(2.),#5);",
    );
    let scale = length_unit_scale(&file);
    assert!(scale.is_finite() && scale > 0.0, "{scale}");
}

#[test]
fn units_bad_conversion_factor_falls_back_to_one() {
    let file = units_with(
        "#5",
        "#5=IFCCONVERSIONBASEDUNIT(*,.LENGTHUNIT.,'X',#6);\n\
         #6=IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.),#7);\n\
         #7=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);",
    );
    assert_eq!(length_unit_scale(&file), 1.0);
}

#[test]
fn units_project_reference_selects_assignment() {
    let file = parse(
        "#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #4=IFCUNITASSIGNMENT((#5));\n#5=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
         #6=IFCPROJECT('Q',$,'q',$,$,$,$,$,#4);",
    );
    // The first project decides.
    assert!((length_unit_scale(&file) - 0.001).abs() < 1e-15);
}

#[test]
fn units_without_project_uses_first_assignment() {
    let file = parse("#4=IFCUNITASSIGNMENT((#5));\n#5=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);");
    assert!((length_unit_scale(&file) - 0.01).abs() < 1e-15);
}

#[test]
fn units_malformed_assignment_is_one() {
    let file = parse("#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n#2=IFCUNITASSIGNMENT($);");
    assert_eq!(length_unit_scale(&file), 1.0);
    let file = parse("#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n#2=IFCUNITASSIGNMENT((#9,'x'));");
    assert_eq!(length_unit_scale(&file), 1.0);
    let file =
        parse("#1=IFCPROJECT('P',$,'p',$,$,$,$,$,#2);\n#2=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);");
    assert_eq!(length_unit_scale(&file), 1.0);
}
