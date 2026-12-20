//! Acceptance suite for contract v0.3 plane-angle units in plumb-ifc (independent of the implementation).
//!
//! Derived by hand from docs/ARCHITECTURE.md, "Units" in "## plumb-ifc": `plane_angle_unit_scale`
//! (radians per model plane-angle unit, same rules as the length scale with UnitType PLANEANGLEUNIT)
//! and `IfcIndex::angle_scale`.

use plumb_ifc::{length_unit_scale, plane_angle_unit_scale, IfcIndex};
use plumb_step::StepFile;
use std::f64::consts::PI;

const TOL: f64 = 1e-12;
/// Degrees-to-radians factor as a file declares it (the contract's example value).
const DEG_FILE: f64 = 0.0174532925199433;

fn file(schema: &str, body: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('{schema}'));\nENDSEC;\n\
         DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

/// Plane-angle scale of an IFC4 file with the given DATA.
fn angle(body: &str) -> f64 {
    plane_angle_unit_scale(&file("IFC4", body))
}

/// SI radian (#1), degree conversion (#2 measure, #3 conversion-based unit) and a unit
/// assignment #4 holding #3.
const DEGREE_DEFS: &str = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#2=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#1);\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#2);\n\
#4=IFCUNITASSIGNMENT((#3));\n";

/// A project #5 whose UnitsInContext is `project_units`.
fn project(project_units: &str) -> String {
    format!("#5=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,{project_units});")
}

/// Degree definitions plus a project referring to `project_units`.
fn degrees_project(project_units: &str) -> String {
    format!("{DEGREE_DEFS}{}", project(project_units))
}

// ---------- SI units ----------

#[test]
fn si_radian_is_one() {
    // IFCSIUNIT named RADIAN with no prefix: 1 radian per unit.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n#2=IFCUNITASSIGNMENT((#1));";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn prefixed_milliradian_is_one_thousandth() {
    // MILLI RADIAN: 1 model unit is 0.001 radians.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n#2=IFCUNITASSIGNMENT((#1));";
    assert!((angle(body) - 0.001).abs() <= TOL);
}

#[test]
fn prefixed_kiloradian_is_a_thousand() {
    // KILO RADIAN: 1 model unit is 1000 radians.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,.KILO.,.RADIAN.);\n#2=IFCUNITASSIGNMENT((#1));";
    assert!((angle(body) - 1000.0).abs() <= 1e-9);
}

#[test]
fn si_unit_not_named_radian_is_one() {
    // A plane-angle SI unit that is not RADIAN does not apply: 1.0.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,.MILLI.,.STERADIAN.);\n#2=IFCUNITASSIGNMENT((#1));";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

// ---------- conversion-based degrees ----------

#[test]
fn degree_conversion_ifc4_gives_the_file_factor() {
    // The contract's degree form in IFC4: DEGREE with measure 0.0174532925199433 radians.
    assert!((angle(&degrees_project("#4")) - DEG_FILE).abs() <= TOL);
}

#[test]
fn degree_conversion_ifc2x3_gives_the_file_factor() {
    // The same conversion-based unit in an IFC2X3 file gives the same factor.
    let f = file("IFC2X3", &degrees_project("#4"));
    assert!((plane_angle_unit_scale(&f) - DEG_FILE).abs() <= TOL);
}

#[test]
fn degree_conversion_with_full_precision_pi_over_180() {
    // A file that stores pi/180 to full precision gives pi/180.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#2=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.017453292519943295),#1);\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#2);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - PI / 180.0).abs() <= 1e-15);
}

#[test]
fn gradian_conversion_is_pi_over_200() {
    // Conversion-based unit named GRAD with measure pi/200 radians: the name is not checked, the
    // factor is used as given.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#2=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.015707963267948967),#1);\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'GRAD',#2);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - PI / 200.0).abs() <= TOL);
}

#[test]
fn conversion_over_prefixed_radian_recurses() {
    // Measure 2.0 of MILLI RADIAN: the factor is 2 * 0.001 = 0.002 radians per unit.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n\
#2=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(2.0),#1);\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'TWOMILLI',#2);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - 0.002).abs() <= TOL);
}

// ---------- defaults and selection ----------

#[test]
fn no_unit_assignment_gives_one() {
    // A project without units and no IFCUNITASSIGNMENT: the default 1.0.
    let body = "#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn empty_file_gives_one() {
    // No units at all: 1.0.
    assert!((angle("#1=IFCCARTESIANPOINT((0.0,0.0,0.0));") - 1.0).abs() <= TOL);
}

#[test]
fn length_only_assignment_gives_one() {
    // A unit assignment with only a LENGTHUNIT (MILLI METRE): no plane-angle unit, so 1.0.
    let body = "#1=IFCSIUNIT($,.LENGTHUNIT.,.MILLI.,.METRE.);\n#2=IFCUNITASSIGNMENT((#1));\n\
#3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn project_assignment_wins_over_an_earlier_assignment() {
    // The first IFCUNITASSIGNMENT in the file is MILLI RADIAN, but the project refers to the
    // degree assignment: the project's assignment decides, 0.01745...
    let body = format!(
        "#20=IFCSIUNIT($,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n#21=IFCUNITASSIGNMENT((#20));\n{}",
        degrees_project("#4")
    );
    assert!((angle(&body) - DEG_FILE).abs() <= TOL);
}

#[test]
fn project_radian_assignment_wins_over_an_earlier_degree_assignment() {
    // The first assignment in the file is degrees; the project refers to a radian assignment: 1.0.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n#2=IFCUNITASSIGNMENT((#1));\n\
#10=IFCSIUNIT($,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n#11=IFCUNITASSIGNMENT((#10));\n\
#12=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#11);"
        .to_string();
    assert!((angle(&body) - 0.001).abs() <= TOL);
}

#[test]
fn without_a_project_units_the_first_assignment_is_used() {
    // The project has no UnitsInContext ($), so the first IFCUNITASSIGNMENT decides: degrees.
    let body = degrees_project("$");
    assert!((angle(&body) - DEG_FILE).abs() <= TOL);
}

#[test]
fn first_plane_angle_unit_in_the_list_is_used() {
    // The assignment lists a solid-angle unit and then the degree conversion: the plane-angle one applies.
    let body = "#1=IFCSIUNIT($,.SOLIDANGLEUNIT.,$,.STERADIAN.);\n\
#2=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
#4=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
#5=IFCUNITASSIGNMENT((#1,#4));";
    assert!((angle(body) - DEG_FILE).abs() <= TOL);
}

// ---------- malformed and cyclic units ----------

#[test]
fn conversion_without_a_measure_is_one() {
    // The ConversionFactor refers to #999, which does not exist: nothing applies, 1.0.
    let body =
        "#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#999);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn conversion_factor_that_is_not_a_measure_is_one() {
    // The ConversionFactor refers to a point, not an IFCMEASUREWITHUNIT: 1.0.
    let body = "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#1);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn conversion_with_a_non_numeric_value_is_one() {
    // The ValueComponent is a label, not a number: nothing applies, 1.0.
    let body = "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
#2=IFCMEASUREWITHUNIT(IFCLABEL('degrees'),#1);\n\
#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'DEGREE',#2);\n#4=IFCUNITASSIGNMENT((#3));";
    assert!((angle(body) - 1.0).abs() <= TOL);
}

#[test]
fn cyclic_conversion_terminates_with_a_finite_scale() {
    // The conversion unit's measure refers back to the unit: the recursion is bounded, so the call
    // returns a finite, positive value rather than looping or panicking.
    let body = "#3=IFCCONVERSIONBASEDUNIT($,.PLANEANGLEUNIT.,'LOOP',#2);\n\
#2=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.5),#3);\n#4=IFCUNITASSIGNMENT((#3));";
    let s = angle(body);
    assert!(s.is_finite() && s > 0.0, "scale {s}");
}

#[test]
fn length_units_do_not_leak_into_the_angle_scale() {
    // A millimetre length assignment and a degree assignment in one project: the angle scale is the
    // degree factor and the length scale is 0.001.
    let body = format!(
        "{DEGREE_DEFS}#20=IFCSIUNIT($,.LENGTHUNIT.,.MILLI.,.METRE.);\n#21=IFCUNITASSIGNMENT((#20,#3));\n{}",
        project("#21")
    );
    let f = file("IFC4", &body);
    assert!((length_unit_scale(&f) - 0.001).abs() <= TOL);
    assert!((plane_angle_unit_scale(&f) - DEG_FILE).abs() <= TOL);
}

// ---------- IfcIndex ----------

#[test]
fn index_angle_scale_matches_the_function_for_degrees() {
    let f = file("IFC4", &degrees_project("#4"));
    let idx = IfcIndex::build(&f);
    assert!((idx.angle_scale() - plane_angle_unit_scale(&f)).abs() <= TOL);
    assert!((idx.angle_scale() - DEG_FILE).abs() <= TOL);
}

#[test]
fn index_angle_scale_matches_the_function_for_radians() {
    let f = file(
        "IFC4",
        "#1=IFCSIUNIT($,.PLANEANGLEUNIT.,$,.RADIAN.);\n#2=IFCUNITASSIGNMENT((#1));",
    );
    let idx = IfcIndex::build(&f);
    assert!((idx.angle_scale() - 1.0).abs() <= TOL);
    assert!((idx.angle_scale() - plane_angle_unit_scale(&f)).abs() <= TOL);
}

#[test]
fn index_angle_scale_is_one_without_units() {
    let f = file("IFC4", "#1=IFCCARTESIANPOINT((0.0,0.0,0.0));");
    assert!((IfcIndex::build(&f).angle_scale() - 1.0).abs() <= TOL);
}

#[test]
fn index_angle_scale_is_independent_of_length_scale() {
    // Millimetres for length, degrees for angles: the index reports each on its own.
    let body = format!(
        "{DEGREE_DEFS}#20=IFCSIUNIT($,.LENGTHUNIT.,.MILLI.,.METRE.);\n#21=IFCUNITASSIGNMENT((#20,#3));\n{}",
        project("#21")
    );
    let f = file("IFC4", &body);
    let idx = IfcIndex::build(&f);
    assert!((idx.length_scale() - 0.001).abs() <= TOL);
    assert!((idx.angle_scale() - DEG_FILE).abs() <= TOL);
}
