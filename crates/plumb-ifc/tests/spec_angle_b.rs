//! Acceptance suite B for v0.3 plane-angle units (plumb-ifc, v03-tester-B).
//!
//! Black-box: public API only (`plane_angle_unit_scale`, `length_unit_scale`, `IfcIndex`) plus
//! `plumb_step::StepFile::parse`. Contract: docs/ARCHITECTURE.md, "## plumb-ifc", "### Units".
//!
//! Derivations: a degree is IFCCONVERSIONBASEDUNIT(..., .PLANEANGLEUNIT., 'DEGREE', #m) with
//! #m = IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433), #radian), so the scale is
//! 0.0174532925199433 radians per degree. A prefixed radian is an IFCSIUNIT named RADIAN with the
//! prefix's power of ten (MILLI 1e-3, MICRO 1e-6). The default is 1.0.

use plumb_ifc::{length_unit_scale, plane_angle_unit_scale, IfcIndex};
use plumb_step::StepFile;

/// Radians per degree, as written in the contract.
const DEG: f64 = 0.0174532925199433;

// ------------------------------------------------------------------ helpers

/// Complete STEP file with the given schema and DATA lines.
fn parse_ifc(schema: &str, data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('acceptance'),'2;1');\n\
         FILE_NAME('spec_angle_b.ifc','',(''),(''),'','','');\n\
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

/// Relative tolerance 1e-12 (the values involved are exact products or parsed literals).
fn close(got: f64, want: f64) {
    let tol = 1e-12 * want.abs().max(1.0);
    assert!((got - want).abs() <= tol, "got {got}, want {want}");
}

// ------------------------------------------------------------------ defaults and radians

/// A file with no unit assignment at all: the default 1.0.
#[test]
fn no_units_gives_default_one() {
    let f = ifc4("#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);");
    close(plane_angle_unit_scale(&f), 1.0);
}

/// An empty file: the default 1.0.
#[test]
fn empty_file_gives_default_one() {
    let f = ifc4("");
    close(plane_angle_unit_scale(&f), 1.0);
}

/// A unit assignment holding only a length unit has no plane-angle unit: the default 1.0.
#[test]
fn length_only_assignment_gives_default_one() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// IFC4 SI radian: scale 1.0.
#[test]
fn ifc4_radian_si_unit_gives_one() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// IFC2X3 radian: scale 1.0 (same unit rules in both schemas).
#[test]
fn ifc2x3_radian_si_unit_gives_one() {
    let f = ifc2x3(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

// ------------------------------------------------------------------ degrees

/// IFC4 degree declared through IFCCONVERSIONBASEDUNIT (as Revit and ArchiCAD write it).
#[test]
fn ifc4_degree_conversion_gives_degree_factor() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#5);",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// The same degree declaration in the IFC2X3 schema.
#[test]
fn ifc2x3_degree_conversion_gives_degree_factor() {
    let f = ifc2x3(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#5);",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// Degree declared without a project link: the file's first unit assignment is used.
#[test]
fn degree_in_unattached_assignment_is_used() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// A custom angle unit with ValueComponent 0.025 against radian: the scale is 0.025 (value times
/// the unit component's scale 1.0).
#[test]
fn conversion_factor_is_value_component_times_unit() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.025),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'CUSTOM',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));",
    );
    close(plane_angle_unit_scale(&f), 0.025);
}

/// A unit defined as two degrees (conversion of a conversion): 2 * DEG, the recursion case.
#[test]
fn nested_conversion_through_degree_multiplies() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(2.0),#4);\n\
         #6=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DOUBLE DEGREE',#5);\n\
         #7=IFCUNITASSIGNMENT((#6));",
    );
    close(plane_angle_unit_scale(&f), 2.0 * DEG);
}

// ------------------------------------------------------------------ prefixes

/// Prefixed radian: IFCSIUNIT with MILLI and name RADIAN gives 1e-3.
#[test]
fn milli_radian_gives_one_thousandth() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1e-3);
}

/// Prefixed radian with MICRO gives 1e-6.
#[test]
fn micro_radian_gives_one_millionth() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,.MICRO.,.RADIAN.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1e-6);
}

// ------------------------------------------------------------------ malformed

/// An SI plane-angle unit not named RADIAN (here METRE): contract says 1.0.
#[test]
fn si_plane_angle_unit_not_radian_gives_one() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.METRE.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// A conversion-based angle unit whose ConversionFactor is `$`: nothing applies, so 1.0.
#[test]
fn conversion_without_factor_gives_one() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',$);\n\
         #3=IFCUNITASSIGNMENT((#2));",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// A conversion whose unit component refers to a missing entity: must not panic and must be a
/// finite scale (the contract does not fix the value beyond that).
#[test]
fn conversion_with_missing_unit_component_is_finite() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#999);\n\
         #4=IFCUNITASSIGNMENT((#2));",
    );
    assert!(plane_angle_unit_scale(&f).is_finite());
}

/// A cyclic conversion (a unit defined through itself): must terminate and return a finite scale.
#[test]
fn cyclic_conversion_terminates_with_finite_scale() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'LOOP',#3);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(2.0),#2);\n\
         #4=IFCUNITASSIGNMENT((#2));",
    );
    let s = plane_angle_unit_scale(&f);
    assert!(s.is_finite(), "scale {s}");
    let idx = IfcIndex::build(&f);
    assert!(idx.angle_scale().is_finite());
}

// ------------------------------------------------------------------ selection rules

/// The project's assignment wins: the first assignment in the file is unattached and says
/// degree, the project's says radian, so the result is 1.0.
#[test]
fn project_assignment_wins_over_earlier_assignment() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #7=IFCUNITASSIGNMENT((#6));\n\
         #8=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#7);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// The project's assignment is degree and an earlier unattached one is radian: degree wins.
#[test]
fn project_degree_assignment_wins_over_radian_first_in_file() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCUNITASSIGNMENT((#2));\n\
         #4=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #5=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#4);\n\
         #6=IFCUNITASSIGNMENT((#5));\n\
         #7=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#6);",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// Without a project link the first unit assignment in the file is used (degree, not radian).
#[test]
fn first_assignment_in_file_used_when_no_project_link() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCUNITASSIGNMENT((#2));",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// The project's assignment has no plane-angle unit; another assignment in the file has degree.
/// The project's assignment is the one consulted, so nothing applies: 1.0.
#[test]
fn project_assignment_without_angle_unit_gives_one() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #7=IFCUNITASSIGNMENT((#6));\n\
         #8=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#7);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

/// Within one unit list the first plane-angle unit counts: degree listed before radian gives degree.
#[test]
fn first_plane_angle_unit_in_list_wins_degree_first() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #6=IFCUNITASSIGNMENT((#5,#4,#2));\n\
         #7=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#6);",
    );
    close(plane_angle_unit_scale(&f), DEG);
}

/// Within one unit list the first plane-angle unit counts: radian listed before degree gives 1.0.
#[test]
fn first_plane_angle_unit_in_list_wins_radian_first() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #6=IFCUNITASSIGNMENT((#5,#2,#4));\n\
         #7=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#6);",
    );
    close(plane_angle_unit_scale(&f), 1.0);
}

// ------------------------------------------------------------------ independence and index

/// Millimetres for length with degrees for angles: the two scales are independent.
#[test]
fn angle_scale_is_independent_of_length_unit() {
    let f = ifc2x3(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #4=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#3);\n\
         #5=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#4);\n\
         #6=IFCUNITASSIGNMENT((#2,#5));\n\
         #7=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#6);",
    );
    close(length_unit_scale(&f), 1e-3);
    close(plane_angle_unit_scale(&f), DEG);
}

/// IfcIndex::angle_scale equals plane_angle_unit_scale for a degree file.
#[test]
fn index_angle_scale_equals_function_for_degrees() {
    let f = ifc4(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#5);",
    );
    let idx = IfcIndex::build(&f);
    close(idx.angle_scale(), plane_angle_unit_scale(&f));
    close(idx.angle_scale(), DEG);
}

/// IfcIndex::angle_scale equals the function for a file without units (default 1.0).
#[test]
fn index_angle_scale_equals_function_without_units() {
    let f = ifc4("#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);");
    let idx = IfcIndex::build(&f);
    close(idx.angle_scale(), 1.0);
    close(idx.angle_scale(), plane_angle_unit_scale(&f));
}

/// IfcIndex::angle_scale equals the function for a prefixed radian file.
#[test]
fn index_angle_scale_equals_function_for_milli_radians() {
    let f = ifc4(
        "#1=IFCSIUNIT(*,.PLANEANGLEUNIT.,.MILLI.,.RADIAN.);\n\
         #2=IFCUNITASSIGNMENT((#1));\n\
         #3=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#2);",
    );
    let idx = IfcIndex::build(&f);
    close(idx.angle_scale(), plane_angle_unit_scale(&f));
    close(idx.angle_scale(), 1e-3);
}

/// IfcIndex::angle_scale on an IFC2X3 degree file equals the function.
#[test]
fn index_angle_scale_equals_function_for_ifc2x3_degrees() {
    let f = ifc2x3(
        "#1=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n\
         #2=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
         #3=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#2);\n\
         #4=IFCCONVERSIONBASEDUNIT(#1,.PLANEANGLEUNIT.,'DEGREE',#3);\n\
         #5=IFCUNITASSIGNMENT((#4));\n\
         #6=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,#5);",
    );
    let idx = IfcIndex::build(&f);
    close(idx.angle_scale(), plane_angle_unit_scale(&f));
    close(idx.angle_scale(), DEG);
}
