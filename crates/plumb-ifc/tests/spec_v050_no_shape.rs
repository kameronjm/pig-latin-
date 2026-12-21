//! Acceptance test for box markers on elements that have no shape at all (v0.5.0,
//! docs/ARCHITECTURE.md, plumb-ifc "Box shapes").

use plumb_ifc::IfcIndex;
use plumb_step::StepFile;

#[test]
fn an_element_without_a_representation_is_not_a_box_shape() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
        #1=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);\n\
        #2=IFCPROPERTYSET('0000000000000000000002',$,'RvtElementRecordGeometry',$,(#1));\n\
        #3=IFCRELDEFINESBYPROPERTIES('0000000000000000000003',$,$,$,(#10,#11,#12,#13),#2);\n\
        #9=IFCPRODUCTDEFINITIONSHAPE($,$,());\n\
        #10=IFCSTAIR('0000000000000000000010',$,'by its parts',$,$,$,$,$,$);\n\
        #11=IFCSTAIR('0000000000000000000011',$,'with a shape',$,$,$,#9,$,$);\n\
        #12=IFCSTAIR('0000000000000000000012',$,'derived',$,$,$,*,$,$);\n\
        #13=IFCSTAIR('0000000000000000000013',$,'short',$,$,$);\n\
        ENDSEC;\nEND-ISO-10303-21;\n";
    let index = IfcIndex::build(&StepFile::parse(text.as_bytes()).expect("parses"));
    assert_eq!(index.elements().len(), 4);
    let boxes: Vec<u64> = [10, 11, 12, 13]
        .into_iter()
        .filter(|&id| index.is_box_shape(id))
        .collect();
    assert_eq!(boxes, [11]);
    assert_eq!(index.box_shapes(), 1);
}
