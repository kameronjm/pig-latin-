//! Boss suite for the bug-hunt findings in plumb-geom (contract v0.3.3): the `circle_segments`
//! cap and floor, and degenerate IFCTRIANGULATEDFACESET triangles.

use plumb_geom::{item_mesh, profile_polygon, GeomOptions};
use plumb_step::StepFile;

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

fn circle_sides(circle_segments: u32) -> usize {
    let f = file("#1=IFCCIRCLEPROFILEDEF(.AREA.,$,$,1.0);");
    let opts = GeomOptions {
        circle_segments,
        ..GeomOptions::default()
    };
    profile_polygon(&f, 1, &opts).expect("circle profile").len()
}

#[test]
fn circle_segments_above_1024_behave_as_1024() {
    assert_eq!(circle_sides(1024), 1024);
    assert_eq!(circle_sides(1025), 1024);
    assert_eq!(circle_sides(4000), 1024);
    assert_eq!(circle_sides(u32::MAX), 1024);
}

#[test]
fn circle_profiles_have_at_least_3_sides() {
    assert_eq!(circle_sides(0), 3);
    assert_eq!(circle_sides(1), 3);
    assert_eq!(circle_sides(2), 3);
    assert_eq!(circle_sides(3), 3);
}

fn face_set(points: &str, triangles: &str) -> Vec<[u32; 3]> {
    let f = file(&format!(
        "#1=IFCCARTESIANPOINTLIST3D(({points}));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.F.,({triangles}),$);"
    ));
    item_mesh(&f, 2, &GeomOptions::default())
        .expect("face set meshes")
        .triangles
}

const SQUARE: &str = "(0.,0.,0.),(1.,0.,0.),(1.,1.,0.),(0.,1.,0.)";

#[test]
fn face_set_skips_triangles_with_a_repeated_index() {
    let tris = face_set(SQUARE, "(1,2,3),(1,1,2),(2,3,3),(4,4,4),(1,3,4)");
    assert_eq!(tris, vec![[0, 1, 2], [0, 2, 3]]);
}

#[test]
fn face_set_skips_triangles_whose_points_coincide() {
    // Points 1 and 5 are the same place under different indices.
    let pts = format!("{SQUARE},(0.,0.,0.)");
    let tris = face_set(&pts, "(1,2,3),(5,1,2)");
    assert_eq!(tris, vec![[0, 1, 2]]);
}

#[test]
fn face_set_skips_zero_area_triangles() {
    let pts = "(0.,0.,0.),(1.,0.,0.),(2.,0.,0.),(0.,1.,0.)";
    let tris = face_set(pts, "(1,2,3),(1,2,4)");
    assert_eq!(tris, vec![[0, 1, 3]]);
}

#[test]
fn face_set_keeps_tiny_but_real_triangles() {
    // A 1 micrometre triangle has area; only zero-area ones are skipped.
    let pts = "(0.,0.,0.),(0.000001,0.,0.),(0.,0.000001,0.)";
    assert_eq!(face_set(pts, "(1,2,3)"), vec![[0, 1, 2]]);
}
