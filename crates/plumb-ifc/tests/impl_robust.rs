//! Malformed input: cycles, dangling references, wrong argument types and missing arguments
//! must never panic and must give sensible answers.

use plumb_ifc::{length_unit_scale, IfcIndex, PropValue, PropertyFilter, Query};
use plumb_step::StepFile;

fn parse(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn exercise_everything(file: &StepFile) -> IfcIndex {
    let index = IfcIndex::build(file);
    let _ = index.storeys();
    let _ = index.counts_by_type();
    let _ = length_unit_scale(file);
    for e in index.elements().iter().chain(index.spatial()) {
        let _ = index.property_sets(file, e.id);
    }
    let q = Query {
        property: Some(PropertyFilter {
            pset: None,
            name: "Anything".into(),
            value: Some("1".into()),
        }),
        ..Query::default()
    };
    let _ = index.search(file, &q);
    let _ = index.search(file, &Query::default());
    index
}

#[test]
fn aggregate_cycle_terminates() {
    let body = "#1=IFCWALL('W1GUIDXXXXXXXXXXXXXXX1',$,'a',$,$,$,$,$,$);\n\
                #2=IFCWALL('W2GUIDXXXXXXXXXXXXXXX2',$,'b',$,$,$,$,$,$);\n\
                #3=IFCRELAGGREGATES('AG1GUIDXXXXXXXXXXXXXX1',$,$,$,#1,(#2));\n\
                #4=IFCRELAGGREGATES('AG2GUIDXXXXXXXXXXXXXX2',$,$,$,#2,(#1));\n\
                #5=IFCRELAGGREGATES('AG3GUIDXXXXXXXXXXXXXX3',$,$,$,#5,(#5));";
    let file = parse(body);
    let index = exercise_everything(&file);
    assert_eq!(index.element(1).unwrap().container, None);
    assert_eq!(index.element(1).unwrap().storey, None);
    assert_eq!(index.element(2).unwrap().container, None);
}

#[test]
fn storey_aggregate_cycle_terminates() {
    let body = "#10=IFCBUILDINGSTOREY('S1GUIDXXXXXXXXXXXXXXX1',$,'One',$,$,$,$,$,.ELEMENT.,0.);\n\
                #11=IFCBUILDING('BLDGGUIDXXXXXXXXXXXXX1',$,'B',$,$,$,$,$,.ELEMENT.,$,$,$);\n\
                #12=IFCSPACE('SPACEGUIDXXXXXXXXXXXXX1',$,'Room',$,$,$,$,$,.ELEMENT.,$,$);\n\
                #13=IFCRELAGGREGATES('AG1GUIDXXXXXXXXXXXXXX1',$,$,$,#10,(#11));\n\
                #14=IFCRELAGGREGATES('AG2GUIDXXXXXXXXXXXXXX2',$,$,$,#11,(#10));\n\
                #15=IFCRELAGGREGATES('AG3GUIDXXXXXXXXXXXXXX3',$,$,$,#11,(#12));\n\
                #20=IFCWALL('WALLGUIDXXXXXXXXXXXXX1',$,'W',$,$,$,$,$,$);\n\
                #21=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1GUIDXXXXXXXXXXXXXXX1',$,$,$,(#20),#12);";
    let file = parse(body);
    let index = exercise_everything(&file);
    // Storey 10 is its own storey. The walk from space 12 reaches storey 10 before it
    // would loop back, so the storey is found and the walk stops there.
    assert_eq!(index.element(10).unwrap().storey, Some(10));
    assert_eq!(index.element(12).unwrap().storey, Some(10));
    assert_eq!(index.element(20).unwrap().container, Some(12));
    assert_eq!(index.element(20).unwrap().storey, Some(10));
}

#[test]
fn fill_cycle_terminates() {
    // A wall fills an opening that it hosts itself, and two walls fill each other's openings.
    let body = "#1=IFCWALL('W1GUIDXXXXXXXXXXXXXXX1',$,'a',$,$,$,$,$,$);\n\
                #2=IFCWALL('W2GUIDXXXXXXXXXXXXXXX2',$,'b',$,$,$,$,$,$);\n\
                #3=IFCOPENINGELEMENT('O1GUIDXXXXXXXXXXXXXXX1',$,'o',$,$,$,$,$,$);\n\
                #4=IFCOPENINGELEMENT('O2GUIDXXXXXXXXXXXXXXX2',$,'o',$,$,$,$,$,$);\n\
                #5=IFCRELVOIDSELEMENT('V1GUIDXXXXXXXXXXXXXXX1',$,$,$,#1,#3);\n\
                #6=IFCRELFILLSELEMENT('F1GUIDXXXXXXXXXXXXXXX1',$,$,$,#3,#1);\n\
                #7=IFCRELVOIDSELEMENT('V2GUIDXXXXXXXXXXXXXXX2',$,$,$,#2,#4);\n\
                #8=IFCRELFILLSELEMENT('F2GUIDXXXXXXXXXXXXXXX2',$,$,$,#4,#2);\n\
                #9=IFCRELVOIDSELEMENT('V3GUIDXXXXXXXXXXXXXXX3',$,$,$,#2,#3);\n\
                #10=IFCRELFILLSELEMENT('F3GUIDXXXXXXXXXXXXXXX3',$,$,$,#3,#2);\n\
                #11=IFCRELVOIDSELEMENT('V4GUIDXXXXXXXXXXXXXXX4',$,$,$,#1,#4);\n\
                #12=IFCRELFILLSELEMENT('F4GUIDXXXXXXXXXXXXXXX4',$,$,$,#4,#1);";
    let file = parse(body);
    let index = exercise_everything(&file);
    assert_eq!(index.element(1).unwrap().container, None);
    assert_eq!(index.element(2).unwrap().container, None);
    // Pairs are still reported, in file order, for rels whose opening has a host.
    assert_eq!(index.fills_pairs().len(), 4);
}

#[test]
fn containment_cycle_through_fill_and_aggregate_terminates() {
    // Wall 1 aggregates wall 2 and wall 2 fills an opening hosted by wall 1.
    let body = "#1=IFCWALL('W1GUIDXXXXXXXXXXXXXXX1',$,'a',$,$,$,$,$,$);\n\
                #2=IFCWALL('W2GUIDXXXXXXXXXXXXXXX2',$,'b',$,$,$,$,$,$);\n\
                #3=IFCOPENINGELEMENT('O1GUIDXXXXXXXXXXXXXXX1',$,'o',$,$,$,$,$,$);\n\
                #4=IFCRELAGGREGATES('AG1GUIDXXXXXXXXXXXXXX1',$,$,$,#1,(#2));\n\
                #5=IFCRELVOIDSELEMENT('V1GUIDXXXXXXXXXXXXXXX1',$,$,$,#2,#3);\n\
                #6=IFCRELFILLSELEMENT('F1GUIDXXXXXXXXXXXXXXX1',$,$,$,#3,#2);";
    let file = parse(body);
    let index = exercise_everything(&file);
    assert_eq!(index.element(2).unwrap().container, None);
}

#[test]
fn dangling_references_are_tolerated() {
    let body = "#20=IFCWALL('W1GUIDXXXXXXXXXXXXXXX1',$,'a',$,$,#999,#998,$,$);\n\
                #21=IFCRELCONTAINEDINSPATIALSTRUCTURE('C1GUIDXXXXXXXXXXXXXXX1',$,$,$,(#20,#777),#555);\n\
                #22=IFCRELAGGREGATES('AG1GUIDXXXXXXXXXXXXXX1',$,$,$,#444,(#20));\n\
                #23=IFCRELDEFINESBYPROPERTIES('RDP1GUIDXXXXXXXXXXXX1',$,$,$,(#20,#666),#333);\n\
                #24=IFCRELDEFINESBYTYPE('RDT1GUIDXXXXXXXXXXXX1',$,$,$,(#20),#222);\n\
                #25=IFCRELVOIDSELEMENT('V1GUIDXXXXXXXXXXXXXXX1',$,$,$,#111,#110);\n\
                #26=IFCRELFILLSELEMENT('F1GUIDXXXXXXXXXXXXXXX1',$,$,$,#110,#20);";
    let file = parse(body);
    let index = exercise_everything(&file);
    let wall = index.element(20).unwrap();
    // The containment points at a structure that is not in the file; it is still reported.
    assert_eq!(wall.container, Some(555));
    // No storey is found because the container is not a storey.
    assert_eq!(wall.storey, None);
    assert!(index.property_sets(&file, 20).is_empty());
    assert!(index.fills_pairs().is_empty() || index.fills_pairs() == [(20, 111)]);
}

#[test]
fn missing_and_wrong_arguments_are_tolerated() {
    let body = "#1=IFCWALL();\n\
                #2=IFCWALL('GOODGUIDXXXXXXXXXXXXX2');\n\
                #3=IFCWALL(1,2,3,4,5,6,7,8,9);\n\
                #4=IFCBUILDINGSTOREY('S4GUIDXXXXXXXXXXXXXXX4',$,'Named',$,$,$,$,$,.ELEMENT.,'high');\n\
                #5=IFCRELCONTAINEDINSPATIALSTRUCTURE();\n\
                #6=IFCRELCONTAINEDINSPATIALSTRUCTURE('C6GUIDXXXXXXXXXXXXXXX6',$,$,$,#2,#4);\n\
                #7=IFCRELAGGREGATES('AG7GUIDXXXXXXXXXXXXXX7',$,$,$,'text',(#2));\n\
                #8=IFCPROPERTYSET('PS8GUIDXXXXXXXXXXXXXXX8',$,$,$,42);\n\
                #9=IFCRELDEFINESBYPROPERTIES('RD9GUIDXXXXXXXXXXXX9',$,$,$,#2,(#8,#1,'x'));\n\
                #10=IFCELEMENTQUANTITY('Q10GUIDXXXXXXXXXXXX10',$,'Q',$,$,#8);\n\
                #11=IFCPROPERTYSET('PS11GUIDXXXXXXXXXXXX11',$,'Pset',$,(#12,#13,#14,#15));\n\
                #12=IFCPROPERTYSINGLEVALUE();\n\
                #13=IFCPROPERTYSINGLEVALUE(7,$,$,$);\n\
                #14=IFCPROPERTYENUMERATEDVALUE('E',$,42,$);\n\
                #15=IFCQUANTITYLENGTH('L',$,$,'long',$);\n\
                #16=IFCRELDEFINESBYPROPERTIES('RD16GUIDXXXXXXXXXX16',$,$,$,(#2),#11);\n\
                #17=IFCRELDEFINESBYTYPE('RD17GUIDXXXXXXXXXXX17',$,$,$,(#2),#18);\n\
                #18=IFCWALLTYPE('WT18GUIDXXXXXXXXXXXX18',$,'t',$,$,'nope',$,$,$,$);";
    let file = parse(body);
    let index = exercise_everything(&file);
    assert_eq!(
        index.element(2).unwrap().global_id,
        "GOODGUIDXXXXXXXXXXXXX2"
    );
    assert!(index.element(1).is_none());
    assert!(index.element(3).is_none());
    // Storey elevation that is not a number is missing.
    assert_eq!(index.storeys()[0].elevation, None);
    let sets = index.property_sets(&file, 2);
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["", "Pset"]);
    let pset = &sets[1];
    assert_eq!(
        pset.properties,
        vec![
            ("E".to_string(), PropValue::Null),
            ("L".to_string(), PropValue::Null),
        ]
    );
}

#[test]
fn quantities_and_properties_with_weird_values() {
    let body = "#1=IFCPROPERTYSET('PS1GUIDXXXXXXXXXXXXXXX1',$,'P',$,(#2,#3,#4,#5,#6));\n\
                #2=IFCPROPERTYSINGLEVALUE('Empty',$,$,$);\n\
                #3=IFCPROPERTYSINGLEVALUE('Star',$,*,$);\n\
                #4=IFCPROPERTYSINGLEVALUE('Lst',$,(1,2),$);\n\
                #5=IFCPROPERTYSINGLEVALUE('Refd',$,#9,$);\n\
                #6=IFCPROPERTYSINGLEVALUE('Typed',$,IFCLOGICAL(.U.),$);\n\
                #9=IFCWALL('W9GUIDXXXXXXXXXXXXXXX9',$,'w',$,$,$,$,$,$);\n\
                #10=IFCWALL('W10GUIDXXXXXXXXXXXXX10',$,'w',$,$,$,$,$,$);\n\
                #11=IFCRELDEFINESBYPROPERTIES('RD11GUIDXXXXXXXXXX11',$,$,$,(#10),#1);";
    let file = parse(body);
    let index = IfcIndex::build(&file);
    let sets = index.property_sets(&file, 10);
    assert_eq!(sets.len(), 1);
    assert_eq!(
        sets[0].properties,
        vec![
            ("Empty".to_string(), PropValue::Null),
            ("Star".to_string(), PropValue::Null),
            ("Lst".to_string(), PropValue::Null),
            ("Refd".to_string(), PropValue::Null),
            ("Typed".to_string(), PropValue::Null),
        ]
    );
}

#[test]
fn empty_and_header_only_files() {
    let file = StepFile::new("IFC4");
    let index = exercise_everything(&file);
    assert!(index.elements().is_empty());
    assert!(index.spatial().is_empty());
    assert!(index.storeys().is_empty());
    assert_eq!(index.counts_by_type(), Vec::new());
    assert!(index.fills_pairs().is_empty());
    assert_eq!(index.length_scale(), 1.0);
    assert_eq!(index.schema(), "IFC4");

    let no_schema = StepFile::default();
    let index = IfcIndex::build(&no_schema);
    assert_eq!(index.schema(), "");
}

#[test]
fn zero_limit_and_large_limit() {
    let body = "#1=IFCWALL('W1GUIDXXXXXXXXXXXXXXX1',$,'a',$,$,$,$,$,$);\n\
                #2=IFCWALL('W2GUIDXXXXXXXXXXXXXXX2',$,'b',$,$,$,$,$,$);";
    let file = parse(body);
    let index = IfcIndex::build(&file);
    let q = Query {
        limit: Some(0),
        ..Query::default()
    };
    assert!(index.search(&file, &q).is_empty());
    let q = Query {
        limit: Some(usize::MAX),
        ..Query::default()
    };
    assert_eq!(index.search(&file, &q).len(), 2);
}
