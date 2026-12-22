//! Acceptance tests for shapes with holes (v0.5.0, docs/ARCHITECTURE.md, plumb-geom): differences
//! with half spaces and solids, profiles with voids, faces with inner bounds, CSG solids. The
//! volumes are worked out by hand.

use plumb_geom::{item_mesh, product_mesh, GeomError, GeomOptions, Mesh};
use plumb_step::StepFile;

/// #1 the origin, #2 its placement, #3 the z direction, #10 a profile of 4 x 1 m around the
/// origin, #11 a wall of it, 3 m high.
const WALL: &str = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCDIRECTION((0.,0.,1.));\n\
#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,1.);\n\
#11=IFCEXTRUDEDAREASOLID(#10,#2,#3,3.);\n";

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{WALL}{data}ENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("the test file parses")
}

fn mesh(data: &str, id: u64) -> Mesh {
    item_mesh(&file(data), id, &GeomOptions::default()).expect("the item has a mesh")
}

/// The volume, and that every side of the mesh belongs to two triangles that run along it in
/// opposite directions. Faces may have corners of their own in the same places.
fn assert_volume(mesh: &Mesh, want: f64) {
    let got = mesh.signed_volume();
    assert!((got - want).abs() < 1e-9 * want.max(1.0), "{got} != {want}");
    let mut sides = std::collections::HashMap::new();
    for k in 0..mesh.triangles.len() {
        // Adding 0 turns a negative zero into a positive one.
        let corners = mesh.triangle(k).map(|p| p.map(|x| (x + 0.0).to_bits()));
        for k in 0..3 {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            *sides.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
        }
    }
    assert!(sides.values().all(|&count| count == 0), "not closed");
}

fn assert_bounds(mesh: &Mesh, min: [f64; 3], max: [f64; 3]) {
    let b = mesh.aabb();
    for k in 0..3 {
        assert!((b.min[k] - min[k]).abs() < 1e-9, "{b:?}");
        assert!((b.max[k] - max[k]).abs() < 1e-9, "{b:?}");
    }
}

/// The wall #11 without a half space whose plane is at `height`, with a normal of (x, 0, 1).
fn cut_off(height: f64, x: f64, agreement: &str) -> Mesh {
    let data = format!(
        "#20=IFCCARTESIANPOINT((0.,0.,{height:?}));\n#21=IFCDIRECTION(({x:?},0.,1.));\n\
         #22=IFCDIRECTION((0.,1.,0.));\n#23=IFCAXIS2PLACEMENT3D(#20,#21,#22);\n\
         #24=IFCPLANE(#23);\n#25=IFCHALFSPACESOLID(#24,{agreement});\n\
         #26=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#11,#25);\n"
    );
    mesh(&data, 26)
}

#[test]
fn a_half_space_takes_the_side_that_its_flag_says() {
    // The normal of the plane points up. With .F. the material is above it: the top goes.
    let low = cut_off(2.0, 0.0, ".F.");
    assert_volume(&low, 8.0);
    assert_bounds(&low, [-2.0, -0.5, 0.0], [2.0, 0.5, 2.0]);
    // With .T. the normal points away from the material: the part below goes.
    let high = cut_off(2.0, 0.0, ".T.");
    assert_volume(&high, 4.0);
    assert_bounds(&high, [-2.0, -0.5, 2.0], [2.0, 0.5, 3.0]);
}

#[test]
fn a_wall_ends_at_a_sloping_roof() {
    // The plane through (0, 0, 2) falls by 0.25 m on each metre of x: the wall is 2.5 m high at
    // x = -2 and 1.5 m at x = 2, so 2 m on average.
    let wall = cut_off(2.0, 0.25, ".F.");
    assert_volume(&wall, 8.0);
    assert_bounds(&wall, [-2.0, -0.5, 0.0], [2.0, 0.5, 2.5]);
}

#[test]
fn a_half_space_that_misses_the_solid_or_touches_it_takes_nothing() {
    for height in [3.0, 5.0] {
        let whole = cut_off(height, 0.0, ".F.");
        assert_volume(&whole, 12.0);
        assert_eq!(whole.triangles.len(), 12);
    }
    // And one that contains it leaves nothing.
    assert!(cut_off(-1.0, 0.0, ".F.").is_empty());
}

#[test]
fn a_bounded_half_space_cuts_only_over_its_boundary() {
    // The boundary is 1.5 m long, from x = -0.5 to 1, and an L in the second case; its plane is
    // at z = 2, the material above.
    let boundary = |points: &str| {
        format!(
            "{points}#40=IFCCARTESIANPOINT((0.,0.,2.));\n#41=IFCAXIS2PLACEMENT3D(#40,$,$);\n\
             #42=IFCPLANE(#41);\n#43=IFCPOLYGONALBOUNDEDHALFSPACE(#42,.F.,#2,#39);\n\
             #44=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#11,#43);\n"
        )
    };
    let rectangle = "#31=IFCCARTESIANPOINT((-0.5,-3.));\n#32=IFCCARTESIANPOINT((1.,-3.));\n\
                     #33=IFCCARTESIANPOINT((1.,3.));\n#34=IFCCARTESIANPOINT((-0.5,3.));\n\
                     #39=IFCPOLYLINE((#31,#32,#33,#34,#31));\n";
    let notched = mesh(&boundary(rectangle), 44);
    assert_volume(&notched, 12.0 - 1.5);
    assert_bounds(&notched, [-2.0, -0.5, 0.0], [2.0, 0.5, 3.0]);
    // An L over the wall: 2 m x 0.5 m and 1 m x 0.5 m of its top go.
    let corner = "#31=IFCCARTESIANPOINT((-1.,-0.5));\n#32=IFCCARTESIANPOINT((1.,-0.5));\n\
                  #33=IFCCARTESIANPOINT((1.,0.));\n#34=IFCCARTESIANPOINT((0.,0.));\n\
                  #35=IFCCARTESIANPOINT((0.,0.5));\n#36=IFCCARTESIANPOINT((-1.,0.5));\n\
                  #39=IFCPOLYLINE((#31,#32,#33,#34,#35,#36,#31));\n";
    assert_volume(&mesh(&boundary(corner), 44), 12.0 - 1.5);
}

#[test]
fn clippings_follow_each_other() {
    // Two slopes from the ridge at z = 3 in the middle: a gable. Each takes half of 2 x 1 x 1.
    let slope = |id: u32, x: f64| {
        format!(
            "#{}=IFCDIRECTION(({x:?},0.,1.));\n#{}=IFCAXIS2PLACEMENT3D(#19,#{},#18);\n\
             #{}=IFCPLANE(#{});\n#{}=IFCHALFSPACESOLID(#{},.F.);\n",
            id,
            id + 1,
            id,
            id + 2,
            id + 1,
            id + 3,
            id + 2
        )
    };
    let data = format!(
        "#18=IFCDIRECTION((0.,1.,0.));\n#19=IFCCARTESIANPOINT((0.,0.,3.));\n{}{}\
         #40=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#11,#23);\n\
         #41=IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#40,#33);\n",
        slope(20, 0.5),
        slope(30, -0.5)
    );
    let gable = mesh(&data, 41);
    assert_volume(&gable, 12.0 - 2.0);
    assert_bounds(&gable, [-2.0, -0.5, 0.0], [2.0, 0.5, 3.0]);
}

#[test]
fn a_solid_is_cut_out_and_one_that_cannot_be_read_takes_nothing() {
    // A round bar of 16 sides and 0.5 m radius along y, through the wall.
    let area = 8.0 * 0.25 * (std::f64::consts::PI / 8.0).sin();
    let data = "#20=IFCCARTESIANPOINT((0.,-2.,1.5));\n#21=IFCDIRECTION((0.,1.,0.));\n\
                #22=IFCDIRECTION((1.,0.,0.));\n#23=IFCAXIS2PLACEMENT3D(#20,#21,#22);\n\
                #24=IFCCIRCLEPROFILEDEF(.AREA.,$,$,0.5);\n#25=IFCEXTRUDEDAREASOLID(#24,#23,#3,4.);\n\
                #26=IFCBOOLEANRESULT(.DIFFERENCE.,#11,#25);\n#27=IFCCSGSOLID(#26);\n\
                #28=IFCADVANCEDBREP($);\n#29=IFCBOOLEANRESULT(.DIFFERENCE.,#11,#28);\n";
    assert_volume(&mesh(data, 26), 12.0 - area);
    // A CSG solid is what its tree gives.
    assert_eq!(mesh(data, 27), mesh(data, 26));
    assert_volume(&mesh(data, 29), 12.0);
    // An error in the first operand is still one.
    let broken = file("#28=IFCADVANCEDBREP($);\n#29=IFCBOOLEANRESULT(.DIFFERENCE.,#28,#11);\n");
    assert!(matches!(
        item_mesh(&broken, 29, &GeomOptions::default()),
        Err(GeomError::Unsupported(name, 28)) if name == "IFCADVANCEDBREP"
    ));
}

/// A floor of 6 x 4 m with a square shaft of 1 m and an L-shaped one of 0.75 m2.
const FLOOR: &str = "#50=IFCCARTESIANPOINT((0.,0.));\n#51=IFCCARTESIANPOINT((6.,0.));\n\
#52=IFCCARTESIANPOINT((6.,4.));\n#53=IFCCARTESIANPOINT((0.,4.));\n\
#54=IFCPOLYLINE((#50,#51,#52,#53,#50));\n\
#60=IFCCARTESIANPOINT((1.,1.));\n#61=IFCCARTESIANPOINT((2.,1.));\n\
#62=IFCCARTESIANPOINT((2.,2.));\n#63=IFCCARTESIANPOINT((1.,2.));\n\
#64=IFCPOLYLINE((#60,#61,#62,#63,#60));\n\
#70=IFCCARTESIANPOINT((4.,2.));\n#71=IFCCARTESIANPOINT((4.,3.));\n\
#72=IFCCARTESIANPOINT((4.5,3.));\n#73=IFCCARTESIANPOINT((4.5,2.5));\n\
#74=IFCCARTESIANPOINT((5.,2.5));\n#75=IFCCARTESIANPOINT((5.,2.));\n\
#76=IFCPOLYLINE((#70,#71,#72,#73,#74,#75,#70));\n\
#80=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#54,(#64,#76));\n";

#[test]
fn the_voids_of_a_profile_are_holes() {
    let floor = |direction: &str| {
        format!(
            "{FLOOR}#81=IFCDIRECTION({direction});\n#82=IFCEXTRUDEDAREASOLID(#80,#2,#81,0.3);\n"
        )
    };
    let want = (24.0 - 1.75) * 0.3;
    for direction in ["(0.,0.,1.)", "(0.,0.,-1.)"] {
        assert_volume(&mesh(&floor(direction), 82), want);
    }
    // A void that cannot be read is left out, the others stay.
    let broken = floor("(0.,0.,1.)").replace("(#64,#76)", "(#64,#99)");
    assert_volume(&mesh(&broken, 82), 23.0 * 0.3);
    // A profile derived from it has the same voids, twice as long and as wide.
    let derived = format!(
        "{FLOOR}#83=IFCCARTESIANTRANSFORMATIONOPERATOR2D($,$,#50,2.);\n\
         #84=IFCDERIVEDPROFILEDEF(.AREA.,$,#80,#83,$);\n#85=IFCEXTRUDEDAREASOLID(#84,#2,#3,0.3);\n"
    );
    assert_volume(&mesh(&derived, 85), 4.0 * want);
}

#[test]
fn a_hollow_section_counts_as_solid() {
    // What is inside of a pipe is in its way, so its section has no hole.
    let area = 8.0 * 0.01 * (std::f64::consts::PI / 8.0).sin();
    let pipe = "#20=IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,$,0.1,0.005);\n\
                #21=IFCEXTRUDEDAREASOLID(#20,#2,#3,5.);\n";
    assert_volume(&mesh(pipe, 21), area * 5.0);
}

#[test]
fn the_inner_bounds_of_a_face_are_holes() {
    // A plate of 4 x 4 with a hole of 2 x 2 and one of 1 x 0.5, as a face and as a face set.
    let points = "#20=IFCCARTESIANPOINT((0.,0.,1.));\n#21=IFCCARTESIANPOINT((4.,0.,1.));\n\
                  #22=IFCCARTESIANPOINT((4.,4.,1.));\n#23=IFCCARTESIANPOINT((0.,4.,1.));\n\
                  #24=IFCCARTESIANPOINT((1.,1.,1.));\n#25=IFCCARTESIANPOINT((3.,1.,1.));\n\
                  #26=IFCCARTESIANPOINT((3.,3.,1.));\n#27=IFCCARTESIANPOINT((1.,3.,1.));\n\
                  #28=IFCCARTESIANPOINT((0.25,3.25,1.));\n#29=IFCCARTESIANPOINT((0.25,3.75,1.));\n\
                  #30=IFCCARTESIANPOINT((1.25,3.75,1.));\n#31=IFCCARTESIANPOINT((1.25,3.25,1.));\n";
    let face = format!(
        "{points}#40=IFCPOLYLOOP((#20,#21,#22,#23));\n#41=IFCPOLYLOOP((#27,#26,#25,#24));\n\
         #42=IFCPOLYLOOP((#28,#29,#30,#31));\n#43=IFCFACEBOUND(#41,.T.);\n\
         #44=IFCFACEOUTERBOUND(#40,.T.);\n#45=IFCFACEBOUND(#42,.F.);\n#46=IFCFACE((#43,#44,#45));\n\
         #47=IFCOPENSHELL((#46));\n#48=IFCSHELLBASEDSURFACEMODEL((#47));\n"
    );
    let plate = mesh(&face, 48);
    assert!((plate.surface_area() - 11.5).abs() < 1e-9);
    // Every triangle looks up, as the outer bound does.
    for k in 0..plate.triangles.len() {
        let [a, b, c] = plate.triangle(k);
        let up = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(up > 0.0 && a[2] == 1.0);
    }
    // A solid whose bottom and top have a hole: the pieces of the faces are joined to the sides.
    let ring = |z: f64, first: u32| {
        let corners = [
            [0, 0],
            [4, 0],
            [4, 4],
            [0, 4],
            [1, 1],
            [1, 3],
            [3, 3],
            [3, 1],
        ];
        let points = corners.iter().zip(first..);
        let points = points
            .map(|(c, id)| format!("#{id}=IFCCARTESIANPOINT(({}.,{}.,{z:?}));\n", c[0], c[1]));
        points.collect::<String>()
    };
    let mut solid = ring(0.0, 100) + &ring(1.0, 200);
    let mut faces = Vec::new();
    let mut face = |loops: &[&[u32]]| {
        let id = 1000 + 10 * faces.len() as u32;
        let mut bounds = Vec::new();
        for (k, corners) in loops.iter().enumerate() {
            let k = k as u32;
            let list: Vec<String> = corners.iter().map(|c| format!("#{c}")).collect();
            let kind = if k == 0 {
                "IFCFACEOUTERBOUND"
            } else {
                "IFCFACEBOUND"
            };
            solid.push_str(&format!(
                "#{}=IFCPOLYLOOP(({}));\n#{}={kind}(#{},.T.);\n",
                id + 2 * k,
                list.join(","),
                id + 2 * k + 1,
                id + 2 * k
            ));
            bounds.push(format!("#{}", id + 2 * k + 1));
        }
        solid.push_str(&format!("#{}=IFCFACE(({}));\n", id + 9, bounds.join(",")));
        faces.push(format!("#{}", id + 9));
    };
    face(&[&[103, 102, 101, 100], &[107, 106, 105, 104]]);
    face(&[&[200, 201, 202, 203], &[204, 205, 206, 207]]);
    for ring in [[100, 101, 102, 103], [104, 105, 106, 107]] {
        for k in 0..4 {
            let (a, b) = (ring[k], ring[(k + 1) % 4]);
            face(&[&[a, b, b + 100, a + 100]]);
        }
    }
    let solid = format!(
        "{solid}#2000=IFCCLOSEDSHELL(({}));\n#2001=IFCFACETEDBREP(#2000);\n",
        faces.join(",")
    );
    assert_volume(&mesh(&solid, 2001), 16.0 - 4.0);
    let set = "#20=IFCCARTESIANPOINTLIST3D(((0.,0.,1.),(4.,0.,1.),(4.,4.,1.),(0.,4.,1.),\
               (1.,1.,1.),(3.,1.,1.),(3.,3.,1.),(1.,3.,1.)));\n\
               #21=IFCINDEXEDPOLYGONALFACEWITHVOIDS((1,2,3,4),((8,7,6,5)));\n\
               #22=IFCPOLYGONALFACESET(#20,.F.,(#21),$);\n";
    assert!((mesh(set, 22).surface_area() - 12.0).abs() < 1e-9);
}

#[test]
fn a_product_that_is_cut_away_entirely_has_no_mesh() {
    let data = "#20=IFCBOOLEANRESULT(.DIFFERENCE.,#11,#11);\n\
                #21=IFCSHAPEREPRESENTATION($,'Body','CSG',(#20));\n\
                #22=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));\n\
                #23=IFCWALL('0000000000000000000023',$,'W',$,$,$,#22,$,$);\n";
    let none = product_mesh(&file(data), 23, &GeomOptions::default());
    assert!(matches!(none, Ok(None)), "{none:?}");
}
