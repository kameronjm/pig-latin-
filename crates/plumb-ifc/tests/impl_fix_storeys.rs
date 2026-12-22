//! Storey ordering: elevations compare numerically (-0.0 ties with 0.0), ties keep file order.

use plumb_ifc::IfcIndex;
use plumb_step::StepFile;

fn parse(body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn storey_line(id: u32, name: &str, elevation: Option<&str>) -> String {
    let elev = elevation.unwrap_or("$");
    format!("#{id}=IFCBUILDINGSTOREY('S{id:021}',$,'{name}',$,$,$,$,$,$,{elev});\n")
}

fn storey_names(body: &str) -> Vec<String> {
    let file = parse(body);
    let idx = IfcIndex::build(&file);
    idx.storeys().into_iter().filter_map(|s| s.name).collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn storey_ties_keep_file_order_for_signed_zero() {
    let body = "#1=IFCPROJECT('P0GUIDXXXXXXXXXXXXXX1',$,'p',$,$,$,$,$,$);\n\
        #2=IFCBUILDINGSTOREY('S1GUIDXXXXXXXXXXXXXXX1',$,'first',$,$,$,$,$,$,0.);\n\
        #3=IFCBUILDINGSTOREY('S2GUIDXXXXXXXXXXXXXXX2',$,'second',$,$,$,$,$,$,-0.);\n";
    assert_eq!(storey_names(body), names(&["first", "second"]));
}

#[test]
fn negative_zero_first_in_file_keeps_file_order() {
    let body = format!(
        "#1=IFCPROJECT('P0GUIDXXXXXXXXXXXXXX1',$,'p',$,$,$,$,$,$);\n{}{}",
        storey_line(2, "neg", Some("-0.")),
        storey_line(3, "pos", Some("0.")),
    );
    assert_eq!(storey_names(&body), names(&["neg", "pos"]));
}

#[test]
fn signed_zero_mixed_with_other_elevations_sorts_numerically() {
    let body = format!(
        "#1=IFCPROJECT('P0GUIDXXXXXXXXXXXXXX1',$,'p',$,$,$,$,$,$);\n{}{}{}{}{}",
        storey_line(2, "up3", Some("3.")),
        storey_line(3, "zero_b", Some("0.")),
        storey_line(4, "down1", Some("-1.")),
        storey_line(5, "zero_a", Some("-0.")),
        storey_line(6, "up1", Some("1.")),
    );
    assert_eq!(
        storey_names(&body),
        names(&["down1", "zero_b", "zero_a", "up1", "up3"])
    );
}

#[test]
fn missing_elevation_stays_last_next_to_signed_zero() {
    let body = format!(
        "#1=IFCPROJECT('P0GUIDXXXXXXXXXXXXXX1',$,'p',$,$,$,$,$,$);\n{}{}{}",
        storey_line(2, "none", None),
        storey_line(3, "neg", Some("-0.")),
        storey_line(4, "pos", Some("0.")),
    );
    assert_eq!(storey_names(&body), names(&["neg", "pos", "none"]));
}

#[test]
fn equal_nonzero_elevations_keep_file_order() {
    let body = format!(
        "#1=IFCPROJECT('P0GUIDXXXXXXXXXXXXXX1',$,'p',$,$,$,$,$,$);\n{}{}{}",
        storey_line(2, "b", Some("2.5")),
        storey_line(3, "a", Some("2.5")),
        storey_line(4, "c", Some("-2.5")),
    );
    assert_eq!(storey_names(&body), names(&["c", "b", "a"]));
}
