//! Fix tests for IfcTriangulatedFaceSet degenerate triangles (contract v0.3.3).

use plumb_geom::{item_mesh, GeomOptions};
use plumb_step::StepFile;

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test file parses")
}

/// A triangle whose CoordIndex repeats an index has fewer than 3 distinct points. The contract
/// says: "Degenerate faces or caps (fewer than 3 distinct points, zero area) are skipped without
/// error." Only the valid triangle (1,2,3) should appear in the mesh.
#[test]
fn triangulated_face_set_skips_degenerate_triangles() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3),(1,1,2)),$);",
    );
    let opts = GeomOptions::default();
    let m = item_mesh(&f, 2, &opts).expect("face set meshes");
    assert_eq!(
        m.triangles,
        vec![[0, 1, 2]],
        "contract: degenerate faces (fewer than 3 distinct points) are skipped without error"
    );
}

/// Collinear points (zero area) are skipped; kept triangles keep their order and indices.
#[test]
fn triangulated_face_set_skips_zero_area_keeps_order() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(2.,0.,0.),(0.,1.,0.),(0.,0.,1.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3),(4,5,1),(3,2,4)),$);",
    );
    let m = item_mesh(&f, 2, &GeomOptions::default()).expect("face set meshes");
    assert_eq!(m.triangles, vec![[3, 4, 0], [2, 1, 3]]);
}

/// Two different indices that name the same position are not distinct points.
#[test]
fn triangulated_face_set_skips_coincident_positions_via_pnindex() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3),(1,4,2)),(1,2,3,1));",
    );
    let m = item_mesh(&f, 2, &GeomOptions::default()).expect("face set meshes");
    assert_eq!(m.triangles, vec![[0, 1, 2]]);
}

/// An all-degenerate face set gives an empty mesh without error, and positions are unchanged.
#[test]
fn triangulated_face_set_all_degenerate_is_empty() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(2.,0.,0.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,1,1),(1,2,3)),$);",
    );
    let m = item_mesh(&f, 2, &GeomOptions::default()).expect("face set meshes");
    assert!(m.triangles.is_empty());
    assert_eq!(m.positions.len(), 3);
}

/// Out-of-range indices are still an error, not silently skipped.
#[test]
fn triangulated_face_set_out_of_range_still_errors() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,9)),$);",
    );
    assert!(item_mesh(&f, 2, &GeomOptions::default()).is_err());
}
