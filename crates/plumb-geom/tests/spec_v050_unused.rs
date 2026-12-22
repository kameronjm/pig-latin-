//! Acceptance tests for points that no face uses (v0.5.0, docs/ARCHITECTURE.md, plumb-geom,
//! `product_mesh`).

use plumb_geom::{product_mesh, product_meshes, GeomOptions, Mesh, Vec3};
use plumb_step::StepFile;

/// The mesh of a wall with these representation items.
fn wall(items: &str, data: &str) -> Mesh {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\n\
         #90=IFCSHAPEREPRESENTATION($,'Body','Tessellation',({items}));\n\
         #91=IFCPRODUCTDEFINITIONSHAPE($,$,(#90));\n\
         #92=IFCWALL('0000000000000000000092',$,'W',$,$,$,#91,$,$);\n\
         ENDSEC;\nEND-ISO-10303-21;\n"
    );
    let file = StepFile::parse(text.as_bytes()).expect("the model parses");
    let opts = GeomOptions::default();
    let mesh = product_mesh(&file, 92, &opts)
        .expect("a mesh")
        .expect("a shape");
    let many = product_meshes(&file, &[92], &opts);
    assert_eq!(many[0].1.as_ref().unwrap().as_ref().unwrap(), &mesh);
    mesh
}

/// The corners of every triangle, in order.
fn corners(mesh: &Mesh) -> Vec<[Vec3; 3]> {
    mesh.triangles
        .iter()
        .map(|t| t.map(|i| mesh.positions[i as usize]))
        .collect()
}

const FACES: &str = "((2,4,3),(2,3,6),(3,4,6),(4,2,6))";

/// A tetrahedron on points 2, 3, 4 and 6; points 1, 5 and 7 are far away and unused.
const SPARE: &str = "#1=IFCCARTESIANPOINTLIST3D(((-500.,0.,0.),(0.,0.,0.),(1.,0.,0.),(0.,1.,0.),(0.,900.,0.),(0.,0.,1.),(0.,0.,700.)));";

#[test]
fn unused_points_do_not_widen_the_box() {
    let mesh = wall(
        "#2",
        &format!("{SPARE}\n#2=IFCTRIANGULATEDFACESET(#1,$,.T.,{FACES},$);"),
    );
    assert_eq!(mesh.positions.len(), 4);
    assert_eq!(mesh.triangles.len(), 4);
    let bounds = mesh.aabb();
    assert_eq!((bounds.min, bounds.max), ([0.0; 3], [1.0; 3]));
    // The same triangles as without the spare points.
    let plain = wall(
        "#2",
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.),(0.,0.,1.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,3,2),(1,2,4),(2,3,4),(3,1,4)),$);",
    );
    assert_eq!(mesh, plain);
}

#[test]
fn a_point_list_that_two_items_share_gives_each_point_once_per_item() {
    let data = format!(
        "{SPARE}\n#2=IFCTRIANGULATEDFACESET(#1,$,.T.,{FACES},$);\n\
         #3=IFCTRIANGULATEDFACESET(#1,$,.T.,((7,3,2)),$);"
    );
    let mesh = wall("#2,#3", &data);
    assert_eq!(mesh.positions.len(), 4 + 3);
    assert_eq!(
        corners(&mesh)[4],
        [[0.0, 0.0, 700.0], [1.0, 0.0, 0.0], [0.0; 3]]
    );
    assert_eq!(mesh.aabb().max, [1.0, 1.0, 700.0]);
}

#[test]
fn a_polygonal_face_set_loses_its_unused_points_too() {
    let data = format!(
        "{SPARE}\n#10=IFCINDEXEDPOLYGONALFACE((2,4,3));\n#11=IFCINDEXEDPOLYGONALFACE((2,3,6));\n\
         #12=IFCINDEXEDPOLYGONALFACE((3,4,6));\n#13=IFCINDEXEDPOLYGONALFACE((4,2,6));\n\
         #2=IFCPOLYGONALFACESET(#1,.T.,(#10,#11,#12,#13),$);"
    );
    let bounds = wall("#2", &data).aabb();
    assert_eq!((bounds.min, bounds.max), ([0.0; 3], [1.0; 3]));
}
