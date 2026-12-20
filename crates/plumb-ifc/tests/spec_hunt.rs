//! Boss suite for the bug-hunt findings in plumb-ifc (contract v0.3.3): `storeys()` compares
//! elevations numerically, so `-0.0` and `0.0` tie and keep file order.

use plumb_ifc::IfcIndex;
use plumb_step::StepFile;

/// Storey names in `storeys()` order for storeys given as (name, elevation literal) in file order.
fn storey_order(storeys: &[(&str, &str)]) -> Vec<String> {
    let mut body = String::from("#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'p',$,$,$,$,$,$);\n");
    for (i, (name, elevation)) in storeys.iter().enumerate() {
        let id = i + 2;
        body.push_str(&format!(
            "#{id}=IFCBUILDINGSTOREY('{id:0>22}',$,'{name}',$,$,$,$,$,.ELEMENT.,{elevation});\n"
        ));
    }
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}ENDSEC;\nEND-ISO-10303-21;\n"
    );
    let file = StepFile::parse(text.as_bytes()).expect("fixture parses");
    IfcIndex::build(&file)
        .storeys()
        .into_iter()
        .map(|s| s.name.unwrap_or_default())
        .collect()
}

#[test]
fn positive_then_negative_zero_tie_in_file_order() {
    assert_eq!(storey_order(&[("a", "0."), ("b", "-0.")]), ["a", "b"]);
}

#[test]
fn negative_then_positive_zero_tie_in_file_order() {
    assert_eq!(storey_order(&[("a", "-0."), ("b", "0.")]), ["a", "b"]);
}

#[test]
fn signed_zeros_sort_between_negative_and_positive_elevations() {
    let got = storey_order(&[
        ("up", "3."),
        ("z1", "-0."),
        ("down", "-1.5"),
        ("z2", "0."),
        ("none", "$"),
        ("z3", "-0.E0"),
    ]);
    assert_eq!(got, ["down", "z1", "z2", "z3", "up", "none"]);
}
