//! Index semantics: element and spatial lists, containment, storeys, property sets,
//! search, fills, counts and lookups, on a hand-built model.

use plumb_ifc::{canonical_type_name, IfcIndex, PropValue, PropertyFilter, PropertySet, Query};
use plumb_step::StepFile;

fn parse_model(schema: &str, body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('{schema}'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

const MODEL: &str = r"
#1=IFCPROJECT('PROJECTGUID0000000001',$,'Tower',$,$,$,$,$,#2);
#2=IFCUNITASSIGNMENT((#3));
#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#10=IFCSITE('SITEGUID000000000000001',$,'Site A',$,$,$,$,$,.ELEMENT.,$,$,$,$,$);
#11=IFCBUILDING('BLDGGUID000000000000001',$,'Main Building',$,$,$,$,$,.ELEMENT.,$,$,$);
#12=IFCBUILDINGSTOREY('STOREY1GUID00000000001',$,'Level 1',$,$,$,$,$,.ELEMENT.,3000.);
#13=IFCBUILDINGSTOREY('STOREY2GUID00000000002',$,'Level 2',$,$,$,$,$,.ELEMENT.,0.);
#14=IFCBUILDINGSTOREY('STOREY0GUID00000000003',$,'Roof Plant',$,$,$,$,$,.ELEMENT.,$);
#15=IFCSPACE('SPACEGUID0000000000001',$,'Office 101',$,$,$,$,$,.ELEMENT.,$,$);
#20=IFCWALLSTANDARDCASE('WALLGUID00000000000001',$,'Wall A',$,'Basic Wall',$,$,'W-01',$);
#21=IFCDOOR('DOORGUID00000000000001',$,'Door 1',$,'Single',$,$,'D-01',$,$,$,$,$);
#22=IFCWINDOW('WINDOWGUID0000000000001',$,'Window 1',$,'Fixed',$,$,'WIN-01',$,$,$,$,$);
#23=IFCDUCTSEGMENT('DUCTGUID000000000000001',$,'Duct',$,'Round',$,$,$,$);
#24=IFCBUILDINGELEMENTPROXY('PROXYGUID000000000001',$,'Proxy',$,$,$,$,$,$);
#30=IFCOPENINGELEMENT('OPENGUID000000000000001',$,'Opening 1',$,$,$,$,$,$);
#31=IFCWALL('WALLGUID00000000000002',$,'Wall B',$,$,$,$,'W-02',$);
#32=IFCCOLUMN('COLGUID00000000000001',$,'Col',$,$,$,$,$,$);
#50=IFCBUILDINGELEMENTPART('PARTGUID0000000000001',$,'Wall part',$,$,$,$,$,$);
#40=IFCRELAGGREGATES('AGG1GUID000000000000001',$,$,$,#10,(#11));
#41=IFCRELAGGREGATES('AGG2GUID000000000000001',$,$,$,#11,(#12,#13,#14));
#46=IFCRELAGGREGATES('AGG4GUID000000000000001',$,$,$,#12,(#15));
#47=IFCRELAGGREGATES('AGG5GUID000000000000001',$,$,$,#20,(#50));
#42=IFCRELCONTAINEDINSPATIALSTRUCTURE('CONT1GUID000000000000001',$,$,$,(#20,#22,#23,#24),#12);
#43=IFCRELCONTAINEDINSPATIALSTRUCTURE('CONT2GUID000000000000001',$,$,$,(#31),#13);
#44=IFCRELVOIDSELEMENT('VOID1GUID000000000000001',$,$,$,#20,#30);
#45=IFCRELFILLSELEMENT('FILL1GUID000000000000001',$,$,$,#30,#21);
#60=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);
#61=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.F.),$);
#62=IFCPROPERTYSINGLEVALUE('ThermalTransmittance',$,IFCREAL(0.25),$);
#63=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(4),$);
#64=IFCPROPERTYSINGLEVALUE('Unset',$,$,$);
#65=IFCPROPERTYSINGLEVALUE('Mode',$,.LOADBEARING.,$);
#66=IFCPROPERTYSINGLEVALUE('Undefined',$,.U.,$);
#67=IFCPROPERTYENUMERATEDVALUE('Finish',$,(IFCLABEL('Paint'),IFCLABEL('Tile')),$);
#68=IFCPROPERTYENUMERATEDVALUE('Empty',$,(),$);
#69=IFCPROPERTYSINGLEVALUE($,$,IFCLABEL('nameless'),$);
#70=IFCPROPERTYBOUNDEDVALUE('Range',$,IFCREAL(2.),IFCREAL(1.),$,$);
#71=IFCPROPERTYSET('PSETGUID0000000000001',$,'Pset_WallCommon',$,(#60,#61,#62,#63,#64,#65,#66,#67,#68,#69,#70));
#80=IFCQUANTITYLENGTH('Length',$,$,IFCLENGTHMEASURE(12.5),$);
#81=IFCQUANTITYAREA('NetArea',$,$,IFCAREAMEASURE(30.),$);
#82=IFCQUANTITYCOUNT('Count',$,$,IFCCOUNTMEASURE(2),$);
#83=IFCELEMENTQUANTITY('QTOGUID00000000000001',$,'Qto_WallBaseQuantities',$,$,(#80,#81,#82));
#90=IFCWALLTYPE('WTYPEGUID000000000001',$,'Basic Type',$,$,(#91),$,$,$,.NOTDEFINED.);
#91=IFCPROPERTYSET('TPSETGUID000000000001',$,'Pset_WallTypeCommon',$,(#92));
#92=IFCPROPERTYSINGLEVALUE('Acoustic',$,IFCLABEL('STC50'),$);
#100=IFCRELDEFINESBYPROPERTIES('RDP1GUID000000000001',$,$,$,(#20),#71);
#101=IFCRELDEFINESBYPROPERTIES('RDP2GUID000000000001',$,$,$,(#20),#83);
#102=IFCRELDEFINESBYTYPE('RDT1GUID000000000001',$,$,$,(#20),#90);
";

fn model() -> (StepFile, IfcIndex) {
    let file = parse_model("IFC4", MODEL);
    let index = IfcIndex::build(&file);
    (file, index)
}

fn ids<'a>(items: impl IntoIterator<Item = &'a plumb_ifc::ElementInfo>) -> Vec<u64> {
    items.into_iter().map(|e| e.id).collect()
}

fn pset<'a>(sets: &'a [PropertySet], name: &str) -> &'a PropertySet {
    sets.iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no pset {name}"))
}

fn prop<'a>(set: &'a PropertySet, name: &str) -> &'a PropValue {
    &set.properties
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no property {name}"))
        .1
}

#[test]
fn schema_and_length_scale() {
    let (_file, index) = model();
    assert_eq!(index.schema(), "IFC4");
    assert!((index.length_scale() - 0.001).abs() < 1e-15);
}

#[test]
fn elements_are_products_in_file_order() {
    let (_file, index) = model();
    // Openings, spatial entries and rels are excluded; #50 is a product and counts.
    assert_eq!(ids(index.elements()), vec![20, 21, 22, 23, 24, 31, 32, 50]);
    let wall = index.element(20).unwrap();
    assert_eq!(wall.global_id, "WALLGUID00000000000001");
    assert_eq!(wall.ifc_type, "IfcWallStandardCase");
    assert_eq!(wall.name.as_deref(), Some("Wall A"));
    assert_eq!(wall.object_type.as_deref(), Some("Basic Wall"));
    assert_eq!(wall.tag.as_deref(), Some("W-01"));
    assert_eq!(wall.container, Some(12));
    assert_eq!(wall.storey, Some(12));
}

#[test]
fn spatial_entries_have_no_tag() {
    let (_file, index) = model();
    assert_eq!(ids(index.spatial()), vec![10, 11, 12, 13, 14, 15]);
    for s in index.spatial() {
        assert!(s.tag.is_none());
    }
    let site = index.element(10).unwrap();
    assert_eq!(site.ifc_type, "IfcSite");
    assert_eq!(site.container, None);
    assert_eq!(site.storey, None);
    let building = index.element(11).unwrap();
    assert_eq!(building.container, Some(10));
    assert_eq!(building.storey, None);
    let storey = index.element(12).unwrap();
    assert_eq!(storey.container, Some(11));
    assert_eq!(storey.storey, Some(12));
    let space = index.element(15).unwrap();
    assert_eq!(space.ifc_type, "IfcSpace");
    assert_eq!(space.container, Some(12));
    assert_eq!(space.storey, Some(12));
}

#[test]
fn container_and_storey_resolution() {
    let (_file, index) = model();
    // Door fills an opening in wall 20: it takes the wall's container.
    let door = index.element(21).unwrap();
    assert_eq!((door.container, door.storey), (Some(12), Some(12)));
    // Aggregated sub-element of wall 20 takes the wall's container.
    let part = index.element(50).unwrap();
    assert_eq!((part.container, part.storey), (Some(12), Some(12)));
    // Wall 31 is contained in storey 13 directly.
    let wall_b = index.element(31).unwrap();
    assert_eq!((wall_b.container, wall_b.storey), (Some(13), Some(13)));
    // Column with no relationships.
    let column = index.element(32).unwrap();
    assert_eq!((column.container, column.storey), (None, None));
}

#[test]
fn storeys_sorted_by_elevation_with_missing_last() {
    let (_file, index) = model();
    let storeys = index.storeys();
    let summary: Vec<(u64, Option<f64>)> = storeys.iter().map(|s| (s.id, s.elevation)).collect();
    assert_eq!(
        summary,
        vec![(13, Some(0.0)), (12, Some(3000.0)), (14, None)]
    );
    assert_eq!(storeys[0].name.as_deref(), Some("Level 2"));
    assert_eq!(storeys[0].global_id, "STOREY2GUID00000000002");
}

#[test]
fn element_and_global_id_lookup() {
    let (_file, index) = model();
    assert_eq!(index.element(30), None, "openings are not indexed");
    assert_eq!(index.element(9999), None);
    assert_eq!(index.element(12).unwrap().ifc_type, "IfcBuildingStorey");
    let door = index.by_global_id("DOORGUID00000000000001").unwrap();
    assert_eq!(door.id, 21);
    assert_eq!(door.tag.as_deref(), Some("D-01"));
    assert_eq!(index.by_global_id("STOREY2GUID00000000002").unwrap().id, 13);
    assert_eq!(index.by_global_id("missing"), None);
}

#[test]
fn fills_pairs_are_filler_host() {
    let (_file, index) = model();
    assert_eq!(index.fills_pairs(), &[(21, 20)]);
}

#[test]
fn counts_by_type_sorted() {
    let (_file, index) = model();
    let counts = index.counts_by_type();
    let names: Vec<&str> = counts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "IfcBuildingElementPart",
            "IfcBuildingElementProxy",
            "IfcColumn",
            "IfcDoor",
            "IfcDuctSegment",
            "IfcWall",
            "IfcWallStandardCase",
            "IfcWindow",
        ]
    );
    assert!(counts.iter().all(|(_, c)| *c == 1));
}

#[test]
fn counts_by_type_orders_by_count_then_name() {
    let body = "#1=IFCWALL('A',$,'a',$,$,$,$,$,$);\n#2=IFCWALL('B',$,'b',$,$,$,$,$,$);\n\
                #3=IFCDOOR('C',$,'c',$,$,$,$,$,$,$,$,$,$);";
    let file = parse_model("IFC4", body);
    let index = IfcIndex::build(&file);
    assert_eq!(
        index.counts_by_type(),
        vec![("IfcWall".to_string(), 2), ("IfcDoor".to_string(), 1)]
    );
}

#[test]
fn property_sets_occurrence_then_type() {
    let (file, index) = model();
    let sets = index.property_sets(&file, 20);
    let summary: Vec<(&str, bool)> = sets
        .iter()
        .map(|s| (s.name.as_str(), s.from_type))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("Pset_WallCommon", false),
            ("Qto_WallBaseQuantities", false),
            ("Pset_WallTypeCommon", true),
        ]
    );
    assert_eq!(sets[0].id, 71);
    assert_eq!(sets[2].id, 91);
}

#[test]
fn single_value_properties_convert_by_kind() {
    let (file, index) = model();
    let sets = index.property_sets(&file, 20);
    let common = pset(&sets, "Pset_WallCommon");
    assert_eq!(prop(common, "FireRating"), &PropValue::Text("2HR".into()));
    assert_eq!(prop(common, "IsExternal"), &PropValue::Bool(false));
    assert_eq!(prop(common, "ThermalTransmittance"), &PropValue::Real(0.25));
    assert_eq!(prop(common, "Count"), &PropValue::Int(4));
    assert_eq!(prop(common, "Unset"), &PropValue::Null);
    assert_eq!(prop(common, "Mode"), &PropValue::Text("LOADBEARING".into()));
    assert_eq!(prop(common, "Undefined"), &PropValue::Null);
    assert_eq!(prop(common, "Range"), &PropValue::Null);
}

#[test]
fn enumerated_and_unnamed_properties() {
    let (file, index) = model();
    let sets = index.property_sets(&file, 20);
    let common = pset(&sets, "Pset_WallCommon");
    assert_eq!(
        prop(common, "Finish"),
        &PropValue::Text("Paint, Tile".into())
    );
    assert_eq!(prop(common, "Empty"), &PropValue::Null);
    // The unnamed property #69 is skipped.
    assert_eq!(common.properties.len(), 10);
    assert!(common.properties.iter().all(|(n, _)| n != "nameless"));
    // Property order is the HasProperties list order.
    let names: Vec<&str> = common.properties.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "FireRating",
            "IsExternal",
            "ThermalTransmittance",
            "Count",
            "Unset",
            "Mode",
            "Undefined",
            "Finish",
            "Empty",
            "Range",
        ]
    );
}

#[test]
fn quantities_become_real_values() {
    let (file, index) = model();
    let sets = index.property_sets(&file, 20);
    let qto = pset(&sets, "Qto_WallBaseQuantities");
    assert_eq!(qto.properties.len(), 3);
    assert_eq!(prop(qto, "Length"), &PropValue::Real(12.5));
    assert_eq!(prop(qto, "NetArea"), &PropValue::Real(30.0));
    assert_eq!(prop(qto, "Count"), &PropValue::Real(2.0));
}

#[test]
fn type_property_sets_are_inherited() {
    let (file, index) = model();
    let sets = index.property_sets(&file, 20);
    let type_set = pset(&sets, "Pset_WallTypeCommon");
    assert!(type_set.from_type);
    assert_eq!(prop(type_set, "Acoustic"), &PropValue::Text("STC50".into()));
}

#[test]
fn property_sets_of_unrelated_entity_are_empty() {
    let (file, index) = model();
    assert!(index.property_sets(&file, 31).is_empty());
    assert!(index.property_sets(&file, 21).is_empty());
    assert!(index.property_sets(&file, 424242).is_empty());
}

fn query() -> Query {
    Query::default()
}

fn found(index: &IfcIndex, file: &StepFile, q: &Query) -> Vec<u64> {
    ids(index.search(file, q))
}

#[test]
fn search_empty_query_returns_everything_by_id() {
    let (file, index) = model();
    assert_eq!(
        found(&index, &file, &query()),
        vec![10, 11, 12, 13, 14, 15, 20, 21, 22, 23, 24, 31, 32, 50]
    );
}

#[test]
fn search_by_type_uses_groups() {
    let (file, index) = model();
    let mut q = query();
    q.types = vec!["IFCWALL".into()];
    assert_eq!(found(&index, &file, &q), vec![20, 31]);
    q.types = vec!["IFCBUILDINGELEMENT".into()];
    assert_eq!(found(&index, &file, &q), vec![20, 21, 22, 24, 31, 32]);
    q.types = vec!["IFCFLOWSEGMENT".into()];
    assert_eq!(found(&index, &file, &q), vec![23]);
    q.types = vec!["IFCSPATIALELEMENT".into()];
    assert_eq!(found(&index, &file, &q), vec![10, 11, 12, 13, 14, 15]);
    q.types = vec!["ifcwall".into(), "IFCDOOR".into()];
    assert_eq!(found(&index, &file, &q), vec![20, 21, 31]);
}

#[test]
fn search_by_name_is_case_insensitive_substring() {
    let (file, index) = model();
    let mut q = query();
    q.name = Some("WALL".into());
    assert_eq!(found(&index, &file, &q), vec![20, 31, 50]);
    q.name = Some("level".into());
    assert_eq!(found(&index, &file, &q), vec![12, 13]);
    q.name = Some("nothing like this".into());
    assert!(found(&index, &file, &q).is_empty());
}

#[test]
fn search_by_global_ids_is_exact() {
    let (file, index) = model();
    let mut q = query();
    q.global_ids = vec![
        "DOORGUID00000000000001".into(),
        "WALLGUID00000000000002".into(),
    ];
    assert_eq!(found(&index, &file, &q), vec![21, 31]);
    q.global_ids = vec!["doorguid00000000000001".into()];
    assert!(found(&index, &file, &q).is_empty());
}

#[test]
fn search_by_storey_name() {
    let (file, index) = model();
    let mut q = query();
    q.storey = Some("LEVEL 1".into());
    assert_eq!(
        found(&index, &file, &q),
        vec![12, 15, 20, 21, 22, 23, 24, 50]
    );
    q.storey = Some("level".into());
    assert_eq!(
        found(&index, &file, &q),
        vec![12, 13, 15, 20, 21, 22, 23, 24, 31, 50]
    );
    // Storey 14 is its own storey, so only the storey entry itself matches.
    q.storey = Some("roof".into());
    assert_eq!(found(&index, &file, &q), vec![14]);
    q.storey = Some("nowhere".into());
    assert!(found(&index, &file, &q).is_empty());
}

#[test]
fn search_by_property_name_and_value() {
    let (file, index) = model();
    let filter = |name: &str, value: Option<&str>, pset: Option<&str>| {
        let mut q = query();
        q.property = Some(PropertyFilter {
            pset: pset.map(str::to_owned),
            name: name.into(),
            value: value.map(str::to_owned),
        });
        q
    };
    // Text is case-insensitive.
    assert_eq!(
        found(&index, &file, &filter("FireRating", Some("2hr"), None)),
        vec![20]
    );
    // Name only: any value, including Null.
    assert_eq!(found(&index, &file, &filter("Unset", None, None)), vec![20]);
    assert!(found(&index, &file, &filter("Unset", Some("x"), None)).is_empty());
    // Bool.
    assert_eq!(
        found(&index, &file, &filter("IsExternal", Some("FALSE"), None)),
        vec![20]
    );
    assert!(found(&index, &file, &filter("IsExternal", Some("true"), None)).is_empty());
    // Int matches its decimal form.
    assert_eq!(
        found(&index, &file, &filter("Count", Some("4"), None)),
        vec![20]
    );
    // Real is numeric with relative tolerance 1e-9.
    assert_eq!(
        found(
            &index,
            &file,
            &filter("ThermalTransmittance", Some("0.25"), None)
        ),
        vec![20]
    );
    assert_eq!(
        found(
            &index,
            &file,
            &filter("ThermalTransmittance", Some("0.25000000001"), None)
        ),
        vec![20]
    );
    assert!(found(
        &index,
        &file,
        &filter("ThermalTransmittance", Some("0.2500001"), None)
    )
    .is_empty());
    assert!(found(
        &index,
        &file,
        &filter("ThermalTransmittance", Some("abc"), None)
    )
    .is_empty());
    // Enumerated values are joined.
    assert_eq!(
        found(&index, &file, &filter("Finish", Some("paint, tile"), None)),
        vec![20]
    );
    assert!(found(&index, &file, &filter("Finish", Some("Tile"), None)).is_empty());
    // Quantities are reals, from the occurrence set.
    assert_eq!(
        found(&index, &file, &filter("Length", Some("12.5"), None)),
        vec![20]
    );
    // Type set properties count.
    assert_eq!(
        found(&index, &file, &filter("Acoustic", Some("stc50"), None)),
        vec![20]
    );
    // The pset name restricts the match.
    assert_eq!(
        found(
            &index,
            &file,
            &filter("FireRating", Some("2HR"), Some("pset_wallcommon"))
        ),
        vec![20]
    );
    assert!(found(
        &index,
        &file,
        &filter("FireRating", Some("2HR"), Some("Other"))
    )
    .is_empty());
    assert!(found(
        &index,
        &file,
        &filter("Length", None, Some("Pset_WallCommon"))
    )
    .is_empty());
    assert_eq!(
        found(
            &index,
            &file,
            &filter("Length", None, Some("Qto_WallBaseQuantities"))
        ),
        vec![20]
    );
    // Unknown property matches nothing.
    assert!(found(&index, &file, &filter("Nope", None, None)).is_empty());
}

#[test]
fn search_limit_applies_last() {
    let (file, index) = model();
    let mut q = query();
    q.types = vec!["IFCWALL".into()];
    q.limit = Some(1);
    assert_eq!(found(&index, &file, &q), vec![20]);
    q.limit = Some(0);
    assert!(found(&index, &file, &q).is_empty());
    q.limit = Some(100);
    assert_eq!(found(&index, &file, &q), vec![20, 31]);
    // Limit after filtering: first two matching storey 12 elements.
    let mut q = query();
    q.storey = Some("Level 1".into());
    q.types = vec!["IFCBUILDINGELEMENT".into()];
    q.limit = Some(2);
    assert_eq!(found(&index, &file, &q), vec![20, 21]);
}

#[test]
fn search_combined_filters() {
    let (file, index) = model();
    let mut q = query();
    q.types = vec!["IFCWALL".into()];
    q.storey = Some("level 2".into());
    assert_eq!(found(&index, &file, &q), vec![31]);
    q.name = Some("zz".into());
    assert!(found(&index, &file, &q).is_empty());
    let mut q = query();
    q.global_ids = vec!["WALLGUID00000000000001".into()];
    q.property = Some(PropertyFilter {
        pset: None,
        name: "FireRating".into(),
        value: Some("2HR".into()),
    });
    assert_eq!(found(&index, &file, &q), vec![20]);
}

#[test]
fn search_returns_references_into_index() {
    let (file, index) = model();
    let mut q = query();
    q.global_ids = vec!["DOORGUID00000000000001".into()];
    let hits = index.search(&file, &q);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0], index.element(21).unwrap());
}

#[test]
fn canonical_names_match_contract() {
    assert_eq!(
        canonical_type_name("IFCWALLSTANDARDCASE"),
        "IfcWallStandardCase"
    );
    assert_eq!(
        canonical_type_name("IFCBUILDINGELEMENTPROXY"),
        "IfcBuildingElementProxy"
    );
    assert_eq!(canonical_type_name("IFCDUCTSEGMENT"), "IfcDuctSegment");
    assert_eq!(
        canonical_type_name("IFCCABLECARRIERSEGMENT"),
        "IfcCableCarrierSegment"
    );
    assert_eq!(
        canonical_type_name("IFCAIRTERMINALBOX"),
        "IfcAirTerminalBox"
    );
    assert_eq!(
        canonical_type_name("IFCBUILDINGSTOREY"),
        "IfcBuildingStorey"
    );
    assert_eq!(canonical_type_name("IFCPROJECT"), "IfcProject");
    assert_eq!(canonical_type_name("IFCFOOBAR"), "IfcFoobar");
}

#[test]
fn ifc2x3_input_uses_same_positions() {
    let body = "#1=IFCPROJECT('PROJECTGUID0000000001',$,'P',$,$,$,$,$,#2);\n\
                #2=IFCUNITASSIGNMENT((#3));\n\
                #3=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
                #10=IFCBUILDINGSTOREY('STOREY1GUID00000000001',$,'Ground',$,$,$,$,$,.ELEMENT.,0.);\n\
                #20=IFCWALLSTANDARDCASE('WALLGUID00000000000001',$,'W',$,'Std',$,$,'T-1');\n\
                #21=IFCRELCONTAINEDINSPATIALSTRUCTURE('CONTGUID000000000000001',$,$,$,(#20),#10);";
    let file = parse_model("IFC2X3", body);
    let index = IfcIndex::build(&file);
    assert_eq!(index.schema(), "IFC2X3");
    assert!((index.length_scale() - 1.0).abs() < 1e-15);
    let wall = index.element(20).unwrap();
    assert_eq!(wall.tag.as_deref(), Some("T-1"));
    assert_eq!(wall.storey, Some(10));
    assert_eq!(index.storeys()[0].elevation, Some(0.0));
}

#[test]
fn first_containment_rel_wins() {
    let body = "#10=IFCBUILDINGSTOREY('S1GUIDXXXXXXXXXXXXXXX1',$,'One',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDINGSTOREY('S2GUIDXXXXXXXXXXXXXXX2',$,'Two',$,$,$,$,$,.ELEMENT.,1.);\n\
                #20=IFCWALL('WALLGUIDXXXXXXXXXXXXX1',$,'W',$,$,$,$,$,$);\n\
                #30=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1GUIDXXXXXXXXXXXXXXX1',$,$,$,(#20),#10);\n\
                #31=IFCRELCONTAINEDINSPATIALSTRUCTURE('C2GUIDXXXXXXXXXXXXXXX2',$,$,$,(#20),#11);";
    let file = parse_model("IFC4", body);
    let index = IfcIndex::build(&file);
    assert_eq!(index.element(20).unwrap().container, Some(10));
    assert_eq!(index.element(20).unwrap().storey, Some(10));
}

#[test]
fn first_aggregate_parent_wins_and_storey_walks_upwards() {
    // Space 40 is aggregated by storey 10 and the storey is aggregated by building 11.
    let body = "#10=IFCBUILDINGSTOREY('S1GUIDXXXXXXXXXXXXXXX1',$,'One',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDING('BLDGGUIDXXXXXXXXXXXXX1',$,'B',$,$,$,$,$,.ELEMENT.,$,$,$);\n\
                #40=IFCSPACE('SPACEGUIDXXXXXXXXXXXXX1',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #50=IFCWALL('WALLGUIDXXXXXXXXXXXXX1',$,'W',$,$,$,$,$,$);\n\
                #60=IFCRELAGGREGATES('AG1GUIDXXXXXXXXXXXXXX1',$,$,$,#11,(#10));\n\
                #61=IFCRELAGGREGATES('AG2GUIDXXXXXXXXXXXXXX2',$,$,$,#10,(#40));\n\
                #62=IFCRELAGGREGATES('AG3GUIDXXXXXXXXXXXXXX3',$,$,$,#10,(#40));\n\
                #63=IFCRELAGGREGATES('AG4GUIDXXXXXXXXXXXXXX4',$,$,$,#11,(#50));\n\
                #70=IFCFURNISHINGELEMENT('CHAIRGUIDXXXXXXXXXXX1',$,'Chair',$,$,$,$,$,$);\n\
                #64=IFCRELAGGREGATES('AG5GUIDXXXXXXXXXXXXXX5',$,$,$,#40,(#70));";
    let file = parse_model("IFC4", body);
    let index = IfcIndex::build(&file);
    let space = index.element(40).unwrap();
    assert_eq!(space.container, Some(10));
    assert_eq!(space.storey, Some(10));
    // Furniture aggregated by the space: container is the space, storey walks up to storey 10.
    let chair = index.element(70).unwrap();
    assert_eq!(chair.container, Some(40));
    assert_eq!(chair.storey, Some(10));
    // The wall is aggregated by the building, which is not a storey and has no storey above it.
    let wall = index.element(50).unwrap();
    assert_eq!(wall.container, Some(11));
    assert_eq!(wall.storey, None);
    // The building's own storey is None (aggregated by nothing).
    assert_eq!(index.element(11).unwrap().storey, None);
}

#[test]
fn filler_without_void_is_not_a_pair() {
    let body = "#20=IFCWALL('WALLGUIDXXXXXXXXXXXXX1',$,'W',$,$,$,$,$,$);\n\
                #21=IFCDOOR('DOORGUIDXXXXXXXXXXXXX1',$,'D',$,$,$,$,$,$,$,$,$,$);\n\
                #30=IFCOPENINGELEMENT('OPENGUIDXXXXXXXXXXXXX1',$,'O',$,$,$,$,$,$);\n\
                #31=IFCRELFILLSELEMENT('FILLGUIDXXXXXXXXXXXXX1',$,$,$,#30,#21);";
    let file = parse_model("IFC4", body);
    let index = IfcIndex::build(&file);
    assert!(index.fills_pairs().is_empty());
    assert_eq!(index.element(21).unwrap().container, None);
}

#[test]
fn elements_without_global_id_or_wrong_types_are_skipped() {
    let body = "#1=IFCWALL(#2,$,'bad',$,$,$,$,$,$);\n\
                #2=IFCWALL('GOODGUIDXXXXXXXXXXXXX1',$,'good',$,$,$,$,$,$);\n\
                #3=IFCBUILDINGSTOREY(7,$,'x',$,$,$,$,$,.ELEMENT.,$);";
    let file = parse_model("IFC4", body);
    let index = IfcIndex::build(&file);
    assert_eq!(ids(index.elements()), vec![2]);
    assert!(index.spatial().is_empty());
    assert!(index.storeys().is_empty());
}
