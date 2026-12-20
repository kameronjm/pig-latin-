//! Plane-angle unit scale (v0.3): radians per model plane-angle unit, through
//! `plane_angle_unit_scale` and `IfcIndex::angle_scale`.

use plumb_ifc::{length_unit_scale, plane_angle_unit_scale, IfcIndex};
use plumb_step::StepFile;

const DEGREE: f64 = 0.0174532925199433;

fn parse_model(schema: &str, body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('{schema}'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * b.abs().max(1.0)
}

/// IFC4 project with a degree unit assignment (the conversion-based form Revit writes).
const IFC4_DEGREES: &str = r"
#1=IFCPROJECT('PROJECTGUID0000000001',$,'Tower',$,$,$,$,$,#2);
#2=IFCUNITASSIGNMENT((#3,#4));
#3=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);
#5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);
#6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#7);
#7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);
";

/// Same as IFC4_DEGREES, in IFC2X3 spelling (same entities and argument order).
const IFC2X3_DEGREES: &str = r"
#1=IFCPROJECT('PROJECTGUID0000000001',$,'Tower',$,$,$,$,$,#2);
#2=IFCUNITASSIGNMENT((#4));
#4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);
#5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);
#6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#7);
#7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);
";

#[test]
fn radian_is_one() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
    assert_eq!(IfcIndex::build(&f).angle_scale(), 1.0);
}

#[test]
fn degree_conversion_based_ifc4() {
    let f = parse_model("IFC4", IFC4_DEGREES);
    assert!(close(plane_angle_unit_scale(&f), DEGREE));
    assert!(close(IfcIndex::build(&f).angle_scale(), DEGREE));
    // Lengths are unaffected by the angle unit.
    assert_eq!(length_unit_scale(&f), 1.0);
}

#[test]
fn degree_conversion_based_ifc2x3() {
    let f = parse_model("IFC2X3", IFC2X3_DEGREES);
    assert!(close(plane_angle_unit_scale(&f), DEGREE));
    assert!(close(IfcIndex::build(&f).angle_scale(), DEGREE));
}

#[test]
fn conversion_factor_two_radians() {
    // Conversion factor 2.0 * radian gives 2.0.
    let f = parse_model(
        "IFC2X3",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DOUBLE',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCREAL(2.0),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert!(close(plane_angle_unit_scale(&f), 2.0));
}

#[test]
fn prefixed_radian_milli() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);",
    );
    assert!(close(plane_angle_unit_scale(&f), 0.001));
    assert!(close(IfcIndex::build(&f).angle_scale(), 0.001));
}

#[test]
fn non_radian_si_name_gives_one() {
    // A plane-angle unit that names METRE is not a radian: 1.0 by contract.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.METRE.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn non_radian_si_name_does_not_fall_through_to_later_units() {
    // The first PLANEANGLEUNIT decides; a later degree unit is not used.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3,#4));\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.GRAM.);\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn no_units_gives_one() {
    let f = parse_model("IFC4", "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,$);");
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
    assert_eq!(IfcIndex::build(&f).angle_scale(), 1.0);
}

#[test]
fn assignment_without_plane_angle_unit_gives_one() {
    // Only a length unit is declared; no plane-angle unit applies.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
    assert!(close(length_unit_scale(&f), 0.001));
}

#[test]
fn project_assignment_wins_over_earlier_one() {
    // The first IFCUNITASSIGNMENT in the file declares degrees; the one the
    // project references declares milliradians. The project's wins.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#20);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #20=IFCUNITASSIGNMENT((#21));\n\
         #21=IFCSIUNIT(*,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);",
    );
    assert!(close(plane_angle_unit_scale(&f), 0.001));
    assert!(close(IfcIndex::build(&f).angle_scale(), 0.001));
}

#[test]
fn first_assignment_used_when_project_has_none_of_its_own() {
    // The project points at a missing assignment, so the first one in the file applies.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#99);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert!(close(plane_angle_unit_scale(&f), DEGREE));
}

#[test]
fn malformed_missing_measure_gives_one() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#98);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn malformed_measure_not_a_measure_gives_one() {
    // The conversion factor points at a plain radian unit, not an IFCMEASUREWITHUNIT.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#7);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn malformed_measure_value_not_a_number_gives_one() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'DEGREE',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCLABEL('x'),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn malformed_zero_factor_gives_one() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'ZERO',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0),#7);\n\
         #7=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}

#[test]
fn malformed_dangling_unit_reference_gives_one() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#50,#51));",
    );
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
    assert_eq!(IfcIndex::build(&f).angle_scale(), 1.0);
}

#[test]
fn conversion_cycle_terminates() {
    // #4 converts through #6 whose component is #4 again.
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'LOOP',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(2.0),#4);",
    );
    let s = plane_angle_unit_scale(&f);
    assert!(s.is_finite() && s > 0.0, "got {s}");
    let idx = IfcIndex::build(&f);
    assert!(idx.angle_scale().is_finite() && idx.angle_scale() > 0.0);
}

#[test]
fn self_referencing_unit_terminates() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #4=IFCCONVERSIONBASEDUNIT(#5,.PLANEANGLEUNIT.,'SELF',#6);\n\
         #5=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #6=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(3.0),#6);",
    );
    let s = plane_angle_unit_scale(&f);
    assert!(s.is_finite() && s > 0.0, "got {s}");
}

#[test]
fn length_scale_unchanged_by_angle_units_in_same_assignment() {
    let f = parse_model(
        "IFC4",
        "#1=IFCPROJECT('P',$,'T',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3,#4));\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #4=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);",
    );
    assert!(close(length_unit_scale(&f), 0.001));
    assert_eq!(plane_angle_unit_scale(&f), 1.0);
}
