//! Implementation tests for plumb-geom: placements, profiles, items, products, malformed input.

use plumb_geom::{
    axis2_placement, item_mesh, placement_transform, product_mesh, product_meshes, profile_polygon,
    triangulate_polygon, GeomError, GeomOptions, Mat4, Mesh,
};
use plumb_step::{EntityId, StepFile};

const EPS: f64 = 1e-9;

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("test file parses")
}

fn opts() -> GeomOptions {
    GeomOptions::default()
}

fn mesh(f: &StepFile, id: EntityId) -> Mesh {
    item_mesh(f, id, &opts()).expect("item meshes")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS * (1.0 + b.abs())
}

fn assert_close(a: f64, b: f64) {
    assert!(close(a, b), "expected {b}, got {a}");
}

fn assert_vec(a: [f64; 3], b: [f64; 3]) {
    for k in 0..3 {
        assert!(close(a[k], b[k]), "vector {a:?} != {b:?}");
    }
}

/// Shoelace area of a 2D polygon.
fn area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// Shared prelude: origin point, Z axis placement, Z direction, X direction.
const PRELUDE: &str = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCDIRECTION((0.,0.,1.));\n\
#4=IFCDIRECTION((1.,0.,0.));\n";

fn rect_extrusion(width: f64, depth_y: f64, depth: f64) -> String {
    format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{width:?},{depth_y:?});\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,{depth:?});\n"
    )
}

// ---------- triangulate_polygon ----------

#[test]
fn triangulate_square_ccw_and_cw() {
    let ccw = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let cw = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
    for pts in [&ccw[..], &cw[..]] {
        let tris = triangulate_polygon(pts);
        assert_eq!(tris.len(), 2);
        let mut total = 0.0;
        for t in &tris {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(cross > 0.0, "triangle {t:?} is not counter-clockwise");
            total += cross / 2.0;
        }
        assert_close(total, 1.0);
    }
}

#[test]
fn triangulate_concave_l_shape_area_and_count() {
    // L-shape: area 3, 6 vertices -> 4 triangles.
    let pts = [
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let tris = triangulate_polygon(&pts);
    assert_eq!(tris.len(), 4);
    let mut total = 0.0;
    for t in &tris {
        let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
        let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(cross > 0.0);
        total += cross / 2.0;
    }
    assert_close(total, 3.0);
}

#[test]
fn triangulate_collinear_and_duplicate_points() {
    // Square with a collinear midpoint on one edge and a duplicated corner.
    let pts = [
        [0.0, 0.0],
        [0.5, 0.0],
        [1.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    let tris = triangulate_polygon(&pts);
    let total: f64 = tris
        .iter()
        .map(|t| {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        })
        .sum();
    assert_close(total, 1.0);
    for t in &tris {
        assert!(t.iter().all(|&i| (i as usize) < pts.len()));
    }
}

#[test]
fn triangulate_degenerate_inputs_are_empty() {
    assert!(triangulate_polygon(&[]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0]]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [1.0, 1.0], [1.0, 1.0], [0.0, 0.0]]).is_empty());
    assert!(triangulate_polygon(&[[0.0, 0.0], [f64::NAN, 1.0], [1.0, 0.0]]).is_empty());
}

#[test]
fn triangulate_self_intersecting_does_not_panic() {
    // Bow-tie: non-simple input; must return valid indices without panicking.
    let pts = [[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]];
    for t in triangulate_polygon(&pts) {
        assert!(t.iter().all(|&i| (i as usize) < pts.len()));
    }
}

// ---------- placements ----------

#[test]
fn axis2_placement_rotation_and_scale() {
    // Ref direction along +y, axis z: x maps to y, y maps to -x. Location in mm.
    let f = file(
        "#1=IFCCARTESIANPOINT((1000.,2000.,0.));\n\
         #2=IFCAXIS2PLACEMENT3D(#1,$,#5);\n\
         #5=IFCDIRECTION((0.,1.,0.));\n",
    );
    let o = GeomOptions {
        length_scale: 0.001,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    let m = axis2_placement(&f, 2, &o).unwrap();
    assert_vec(m.transform_point([1.0, 0.0, 0.0]), [1.0, 3.0, 0.0]);
    assert_vec(m.transform_point([0.0, 1.0, 0.0]), [0.0, 2.0, 0.0]);
    assert_vec(m.transform_vector([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
}

#[test]
fn axis2_placement_2d_and_degenerate_ref_direction() {
    let f = file(
        "#1=IFCCARTESIANPOINT((1.,2.));\n\
         #2=IFCAXIS2PLACEMENT2D(#1,$);\n\
         #3=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #4=IFCDIRECTION((0.,0.,0.));\n\
         #5=IFCAXIS2PLACEMENT3D(#1,$,#4);\n",
    );
    let o = opts();
    let m = axis2_placement(&f, 2, &o).unwrap();
    assert_vec(m.transform_point([0.0, 0.0, 0.0]), [1.0, 2.0, 0.0]);
    assert_vec(m.transform_vector([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
    // Zero reference direction falls back to a perpendicular frame.
    let m5 = axis2_placement(&f, 5, &o).unwrap();
    assert_close(m5.determinant().abs(), 1.0);
    assert_close(m5.transform_vector([0.0, 0.0, 1.0])[2], 1.0);
}

#[test]
fn axis2_placement_rejects_zero_axis_and_non_finite() {
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #2=IFCDIRECTION((0.,0.,0.));\n\
         #3=IFCAXIS2PLACEMENT3D(#1,#2,$);\n\
         #4=IFCCARTESIANPOINT((1.E400,0.,0.));\n\
         #5=IFCAXIS2PLACEMENT3D(#4,$,$);\n",
    );
    assert!(matches!(
        axis2_placement(&f, 3, &opts()),
        Err(GeomError::Invalid(3, _))
    ));
    assert!(matches!(
        axis2_placement(&f, 5, &opts()),
        Err(GeomError::Invalid(4, _)) | Err(GeomError::Invalid(5, _))
    ));
}

#[test]
fn local_placement_chain_and_errors() {
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCLOCALPLACEMENT($,#2);\n\
         #4=IFCCARTESIANPOINT((1.,0.,0.));\n\
         #5=IFCAXIS2PLACEMENT3D(#4,$,$);\n\
         #6=IFCLOCALPLACEMENT(#3,#5);\n\
         #7=IFCLOCALPLACEMENT(#99,#5);\n\
         #8=IFCLOCALPLACEMENT(#8,#5);\n\
         #9=IFCGRIDPLACEMENT($,$);\n\
         #10=IFCLOCALPLACEMENT(#9,#2);\n",
    );
    let o = opts();
    let m = placement_transform(&f, 6, &o).unwrap();
    assert_vec(m.transform_point([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    assert!(matches!(
        placement_transform(&f, 7, &o),
        Err(GeomError::Missing(99))
    ));
    assert!(matches!(
        placement_transform(&f, 8, &o),
        Err(GeomError::Invalid(8, _))
    ));
    assert!(matches!(
        placement_transform(&f, 10, &o),
        Err(GeomError::Unsupported(_, 9))
    ));
    assert!(matches!(
        placement_transform(&f, 77, &o),
        Err(GeomError::Missing(77))
    ));
}

#[test]
fn placement_chain_depth_limit() {
    // 64 placements chained is allowed; 65 is not.
    let mut ok =
        String::from("#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n");
    ok.push_str("#100=IFCLOCALPLACEMENT($,#2);\n");
    for i in 0..63 {
        ok.push_str(&format!(
            "#{}=IFCLOCALPLACEMENT(#{},#2);\n",
            101 + i,
            100 + i
        ));
    }
    let f = file(&ok);
    assert!(placement_transform(&f, 100 + 63, &opts()).is_ok());

    let mut too_deep = ok.clone();
    too_deep.push_str("#300=IFCLOCALPLACEMENT(#163,#2);\n");
    let f = file(&too_deep);
    assert!(matches!(
        placement_transform(&f, 300, &opts()),
        Err(GeomError::Invalid(300, _))
    ));
}

// ---------- profiles ----------

#[test]
fn rectangle_profile_is_exact_and_ccw() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,3.);\n"
    ));
    let poly = profile_polygon(&f, 10, &opts()).unwrap();
    assert_eq!(poly.len(), 4);
    assert_close(area(&poly), 6.0);
    assert!(area(&poly) > 0.0);
}

#[test]
fn circle_profile_area_matches_polygon_formula() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCCIRCLEPROFILEDEF(.AREA.,$,$,2.);\n"
    ));
    let n = 16.0_f64;
    let o = GeomOptions {
        length_scale: 1.0,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    let poly = profile_polygon(&f, 10, &o).unwrap();
    assert_eq!(poly.len(), 16);
    let expected = n / 2.0 * 4.0 * (2.0 * std::f64::consts::PI / n).sin();
    assert_close(area(&poly), expected);
}

#[test]
fn i_shape_area_is_exact() {
    // 2*B*tf + (D - 2*tf)*tw with B=0.2, D=0.3, tw=0.01, tf=0.015.
    let f = file(&format!(
        "{PRELUDE}#10=IFCISHAPEPROFILEDEF(.AREA.,$,$,0.2,0.3,0.01,0.015);\n"
    ));
    let poly = profile_polygon(&f, 10, &opts()).unwrap();
    assert_eq!(poly.len(), 12);
    assert_close(area(&poly), 2.0 * 0.2 * 0.015 + (0.3 - 2.0 * 0.015) * 0.01);
    assert!(area(&poly) > 0.0);
}

#[test]
fn l_t_u_c_shape_areas() {
    let f = file(&format!(
        "{PRELUDE}\
         #10=IFCLSHAPEPROFILEDEF(.AREA.,$,$,4.,$,1.);\n\
         #11=IFCTSHAPEPROFILEDEF(.AREA.,$,$,4.,3.,0.5,1.);\n\
         #12=IFCUSHAPEPROFILEDEF(.AREA.,$,$,4.,3.,0.5,1.);\n\
         #13=IFCCSHAPEPROFILEDEF(.AREA.,$,$,4.,3.,0.5,1.);\n"
    ));
    // L with depth 4, width 4 (Null -> depth), thickness 1: 4*1 + 3*1.
    assert_close(area(&profile_polygon(&f, 10, &opts()).unwrap()), 7.0);
    // T: web 0.5*(4-1) + flange 3*1.
    assert_close(
        area(&profile_polygon(&f, 11, &opts()).unwrap()),
        0.5 * 3.0 + 3.0 * 1.0,
    );
    // U: 2*B*tf + (D-2*tf)*tw = 2*3*1 + 2*0.5.
    assert_close(
        area(&profile_polygon(&f, 12, &opts()).unwrap()),
        2.0 * 3.0 * 1.0 + 2.0 * 0.5,
    );
    // C: t*D + 2*(B-t)*t + 2*t*(g-t) with B=3, D=4, t=0.5, g=1.
    let c_expected = 0.5 * 4.0 + 2.0 * (3.0 - 0.5) * 0.5 + 2.0 * 0.5 * (1.0 - 0.5);
    assert_close(area(&profile_polygon(&f, 13, &opts()).unwrap()), c_expected);
}

#[test]
fn arbitrary_profile_with_arc_and_derived_scale() {
    // Half disc radius 1: arc from (2,0) through (1,1) to (0,0) with 4 sampled segments,
    // closed by the chord. Polygon area = 4 * 0.5 * sin(45 deg) = sqrt(2).
    let f = file(
        "#1=IFCCARTESIANPOINTLIST2D(((2.,0.),(1.,1.),(0.,0.)));\n\
         #2=IFCINDEXEDPOLYCURVE(#1,(IFCARCINDEX((1,2,3))),.F.);\n\
         #3=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#2);\n\
         #4=IFCCARTESIANTRANSFORMATIONOPERATOR2D($,$,$,2.);\n\
         #5=IFCDERIVEDPROFILEDEF(.AREA.,$,#3,#4);\n",
    );
    let o = opts();
    let poly = profile_polygon(&f, 3, &o).unwrap();
    assert_close(area(&poly), 2.0_f64.sqrt());
    let scaled = profile_polygon(&f, 5, &o).unwrap();
    assert_close(area(&scaled), 4.0 * 2.0_f64.sqrt());
}

#[test]
fn profile_errors() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCROUNDEDRECTANGLEPROFILEDEF(.AREA.,$,$,-2.,3.,0.1);\n\
         #11=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,$,3.);\n\
         #12=IFCSOMETHINGELSE(1.);\n"
    ));
    let o = opts();
    assert!(matches!(
        profile_polygon(&f, 10, &o),
        Err(GeomError::Invalid(10, _))
    ));
    assert!(matches!(
        profile_polygon(&f, 11, &o),
        Err(GeomError::Invalid(11, _))
    ));
    assert!(matches!(
        profile_polygon(&f, 12, &o),
        Err(GeomError::Unsupported(_, 12))
    ));
    assert!(matches!(
        profile_polygon(&f, 999, &o),
        Err(GeomError::Missing(999))
    ));
}

// ---------- extrusions and items ----------

#[test]
fn extrusion_volume_and_orientation() {
    let f = file(&rect_extrusion(2.0, 3.0, 4.0));
    let m = mesh(&f, 20);
    assert_eq!(m.triangles.len(), 12);
    assert_close(m.signed_volume(), 24.0);
    assert_close(m.volume(), 24.0);
}

#[test]
fn extrusion_with_negative_depth_is_flipped_outward() {
    let f = file(&rect_extrusion(2.0, 3.0, -4.0));
    let m = mesh(&f, 20);
    assert!(m.signed_volume() > 0.0);
    assert_close(m.volume(), 24.0);
}

#[test]
fn extrusion_along_tilted_direction_and_scaled_units() {
    // Direction (1,0,1) with depth 4: oblique prism, volume = base area * |v_z|.
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,3.);\n\
         #5=IFCDIRECTION((1.,0.,1.));\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#5,4.);\n\
         #30=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2000.,3000.);\n\
         #31=IFCEXTRUDEDAREASOLID(#30,#2,#3,4000.);\n"
    ));
    let m = mesh(&f, 20);
    // v = (2 sqrt 2, 0, 2 sqrt 2): volume = base area 6 times v_z.
    assert_close(m.volume(), 6.0 * 2.0 * 2.0_f64.sqrt());
    let o = GeomOptions {
        length_scale: 0.001,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    let m2 = item_mesh(&f, 31, &o).unwrap();
    assert_close(m2.volume(), 2.0 * 3.0 * 4.0);
}

#[test]
fn extrusion_errors_and_empty_cases() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,3.);\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,0.);\n\
         #21=IFCEXTRUDEDAREASOLID(#10,#2,#3,1.E400);\n\
         #22=IFCEXTRUDEDAREASOLID(#10,#2,#1,4.);\n\
         #23=IFCEXTRUDEDAREASOLID(#10,#2,#3);\n\
         #24=IFCEXTRUDEDAREASOLID($,$,$,$);\n\
         #25=IFCEXTRUDEDAREASOLID(#99,#2,#3,1.);\n\
         #26=IFCSWEPTAREASOLID(#10,#2);\n"
    ));
    let o = opts();
    assert!(mesh(&f, 20).is_empty());
    assert!(matches!(
        item_mesh(&f, 21, &o),
        Err(GeomError::Invalid(21, _))
    ));
    assert!(matches!(
        item_mesh(&f, 22, &o),
        Err(GeomError::Invalid(22, _))
    ));
    assert!(matches!(
        item_mesh(&f, 23, &o),
        Err(GeomError::Invalid(23, _))
    ));
    assert!(matches!(
        item_mesh(&f, 24, &o),
        Err(GeomError::Invalid(24, _))
    ));
    assert!(matches!(item_mesh(&f, 25, &o), Err(GeomError::Missing(99))));
    match item_mesh(&f, 26, &o) {
        Err(GeomError::Unsupported(name, 26)) => assert_eq!(name, "IFCSWEPTAREASOLID"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn length_scale_multiplies_every_length() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2000.,3000.);\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,4000.);\n"
    ));
    let o = GeomOptions {
        length_scale: 0.001,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    assert_close(item_mesh(&f, 20, &o).unwrap().volume(), 24.0);
}

#[test]
fn l_polyline_extrusion_exact_volume() {
    // L outline area 4*1 + 1*2 = 6, depth 2 -> volume 12.
    let f = file(&format!(
        "{PRELUDE}\
         #10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCCARTESIANPOINT((4.,0.));\n\
         #12=IFCCARTESIANPOINT((4.,1.));\n#13=IFCCARTESIANPOINT((1.,1.));\n\
         #14=IFCCARTESIANPOINT((1.,3.));\n#15=IFCCARTESIANPOINT((0.,3.));\n\
         #16=IFCPOLYLINE((#10,#11,#12,#13,#14,#15,#10));\n\
         #17=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#16);\n\
         #20=IFCEXTRUDEDAREASOLID(#17,#2,#3,2.);\n"
    ));
    let m = mesh(&f, 20);
    assert_close(m.signed_volume(), 12.0);
}

#[test]
fn cylinder_block_and_bounding_box_volumes() {
    let f = file(&format!(
        "{PRELUDE}\
         #20=IFCRIGHTCIRCULARCYLINDER(#2,3.,2.);\n\
         #21=IFCBLOCK(#2,1.,2.,3.);\n\
         #22=IFCBOUNDINGBOX(#1,1.,2.,3.);\n"
    ));
    let n = 16.0_f64;
    let cyl_area = n / 2.0 * 4.0 * (2.0 * std::f64::consts::PI / n).sin();
    assert_close(mesh(&f, 20).signed_volume(), cyl_area * 3.0);
    assert_close(mesh(&f, 21).signed_volume(), 6.0);
    assert_close(mesh(&f, 22).signed_volume(), 6.0);
    assert_vec(mesh(&f, 22).aabb().max, [1.0, 2.0, 3.0]);
}

#[test]
fn faceted_brep_cube_volume_and_reversed_faces() {
    let quads = [
        [1, 4, 3, 2],
        [5, 6, 7, 8],
        [1, 2, 6, 5],
        [4, 8, 7, 3],
        [1, 5, 8, 4],
        [2, 3, 7, 6],
    ];
    // Corners: 1 (0,0,0), 2 (2,0,0), 3 (2,2,0), 4 (0,2,0), 5..8 same at z=2.
    let mut data = String::from(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCCARTESIANPOINT((2.,0.,0.));\n\
         #3=IFCCARTESIANPOINT((2.,2.,0.));\n#4=IFCCARTESIANPOINT((0.,2.,0.));\n\
         #5=IFCCARTESIANPOINT((0.,0.,2.));\n#6=IFCCARTESIANPOINT((2.,0.,2.));\n\
         #7=IFCCARTESIANPOINT((2.,2.,2.));\n#8=IFCCARTESIANPOINT((0.,2.,2.));\n",
    );
    let mut faces = Vec::new();
    for (k, q) in quads.iter().enumerate() {
        let base = 100 + k as u64 * 10;
        let loop_id = base;
        let bound = base + 1;
        let face = base + 2;
        data.push_str(&format!(
            "#{loop_id}=IFCPOLYLOOP((#{},#{},#{},#{}));\n\
             #{bound}=IFCFACEOUTERBOUND(#{loop_id},.T.);\n\
             #{face}=IFCFACE((#{bound}));\n",
            q[0], q[1], q[2], q[3]
        ));
        faces.push(format!("#{face}"));
    }
    data.push_str(&format!(
        "#200=IFCCLOSEDSHELL(({}));\n#201=IFCFACETEDBREP(#200);\n",
        faces.join(",")
    ));
    let f = file(&data);
    let m = mesh(&f, 201);
    assert_close(m.signed_volume(), 8.0);
    assert!(m.triangles.len() >= 12);

    // Same shell with every face reversed: the mesh is inside out.
    let rev = data.replace(".T.);", ".F.);");
    let f = file(&rev);
    assert_close(mesh(&f, 201).signed_volume(), -8.0);
}

#[test]
fn polygonal_and_triangulated_face_sets_with_pn_index() {
    let f = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.),(0.,0.,1.),(9.,9.,9.),(5.,5.,5.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3),(1,3,4)),$);\n\
         #3=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3)),(6,2,3,4));\n\
         #4=IFCINDEXEDPOLYGONALFACE((1,2,3));\n\
         #5=IFCPOLYGONALFACESET(#1,.T.,(#4),$);\n",
    );
    let m = mesh(&f, 2);
    assert_eq!(m.triangles.len(), 2);
    assert_vec(m.triangle(0)[0], [0.0, 0.0, 0.0]);
    let m3 = mesh(&f, 3);
    assert_vec(m3.triangle(0)[0], [5.0, 5.0, 5.0]);
    assert_vec(m3.triangle(0)[1], [1.0, 0.0, 0.0]);
    let m5 = mesh(&f, 5);
    assert_eq!(m5.triangles.len(), 1);
    // Bad index: out of range.
    let bad = file(
        "#1=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.)));\n\
         #2=IFCTRIANGULATEDFACESET(#1,$,.T.,((1,2,3)),$);\n",
    );
    assert!(matches!(
        item_mesh(&bad, 2, &opts()),
        Err(GeomError::Invalid(2, _))
    ));
}

#[test]
fn tilted_planar_face_triangles_follow_newell_normal() {
    // A quad in the plane x + y + z = 1 with a counter-clockwise loop seen from (1,1,1).
    let f = file(
        "#1=IFCCARTESIANPOINT((1.,0.,0.));\n#2=IFCCARTESIANPOINT((0.,1.,0.));\n\
         #3=IFCCARTESIANPOINT((0.,0.,1.));\n#4=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #5=IFCPOLYLOOP((#1,#2,#3));\n#6=IFCFACEOUTERBOUND(#5,.T.);\n#7=IFCFACE((#6));\n\
         #8=IFCCLOSEDSHELL((#7));\n#9=IFCFACETEDBREP(#8);\n",
    );
    let m = mesh(&f, 9);
    assert_eq!(m.triangles.len(), 1);
    let [a, b, c] = m.triangle(0);
    let n = plumb_math_cross(sub3(b, a), sub3(c, a));
    // Newell normal of (1,0,0),(0,1,0),(0,0,1) is (1,1,1).
    assert!(n[0] > 0.0 && n[1] > 0.0 && n[2] > 0.0);
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn plumb_math_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[test]
fn mapped_item_applies_target_times_origin() {
    // Origin (1,0,0); target: scale 2, local origin (10,0,0).
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCCARTESIANPOINT((1.,0.,0.));\n#4=IFCAXIS2PLACEMENT3D(#3,$,$);\n\
         #5=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));\n\
         #6=IFCTRIANGULATEDFACESET(#5,$,.T.,((1,2,3)),$);\n\
         #7=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#6));\n\
         #8=IFCREPRESENTATIONMAP(#4,#7);\n\
         #9=IFCCARTESIANPOINT((10.,0.,0.));\n\
         #10=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#9,2.,$);\n\
         #11=IFCMAPPEDITEM(#8,#10);\n",
    );
    let m = mesh(&f, 11);
    assert_eq!(m.triangles.len(), 1);
    assert_vec(m.triangle(0)[0], [12.0, 0.0, 0.0]);
    assert_vec(m.triangle(0)[1], [14.0, 0.0, 0.0]);
    assert_vec(m.triangle(0)[2], [12.0, 2.0, 0.0]);
}

#[test]
fn mapped_item_non_uniform_scale_and_self_reference() {
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #5=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(1.,0.,0.),(0.,1.,0.)));\n\
         #6=IFCTRIANGULATEDFACESET(#5,$,.T.,((1,2,3)),$);\n\
         #7=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#6));\n\
         #8=IFCREPRESENTATIONMAP(#2,#7);\n\
         #10=IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM($,$,#1,2.,$,3.,4.);\n\
         #11=IFCMAPPEDITEM(#8,#10);\n\
         #20=IFCSHAPEREPRESENTATION($,'Body','Tessellation',(#21));\n\
         #21=IFCMAPPEDITEM(#22,#10);\n\
         #22=IFCREPRESENTATIONMAP(#2,#20);\n",
    );
    let m = mesh(&f, 11);
    assert_vec(m.triangle(0)[1], [2.0, 0.0, 0.0]);
    assert_vec(m.triangle(0)[2], [0.0, 3.0, 0.0]);
    // A mapped item whose representation contains itself must fail, not recurse forever.
    assert!(matches!(
        item_mesh(&f, 21, &opts()),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn boolean_difference_cuts_intersection_is_the_first_and_union_appends() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,2.);\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,1.);\n\
         #21=IFCEXTRUDEDAREASOLID(#10,#2,#3,5.);\n\
         #30=IFCBOOLEANRESULT(.DIFFERENCE.,#20,#21);\n\
         #31=IFCBOOLEANCLIPPINGRESULT(.INTERSECTION.,#20,#21);\n\
         #32=IFCBOOLEANRESULT(.UNION.,#20,#21);\n\
         #33=IFCBOOLEANRESULT(.XOR.,#20,#21);\n"
    ));
    // (v0.5.0) The second operand contains the first: nothing is left.
    assert!(mesh(&f, 30).is_empty());
    assert_close(mesh(&f, 31).signed_volume(), 4.0);
    assert_eq!(mesh(&f, 32).triangles.len(), 24);
    assert!(matches!(
        item_mesh(&f, 33, &opts()),
        Err(GeomError::Invalid(33, _))
    ));
}

#[test]
fn swept_disk_volume_is_prism_sum() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCCARTESIANPOINT((0.,0.,0.));\n#11=IFCCARTESIANPOINT((0.,0.,5.));\n\
         #12=IFCCARTESIANPOINT((0.,0.,10.));\n\
         #13=IFCPOLYLINE((#10,#11,#12));\n\
         #20=IFCSWEPTDISKSOLID(#13,1.,0.,0.,1.);\n"
    ));
    let n = 16.0_f64;
    let area = n / 2.0 * (2.0 * std::f64::consts::PI / n).sin();
    assert_close(mesh(&f, 20).signed_volume(), area * 10.0);
}

#[test]
fn product_mesh_representation_choice_and_placement() {
    // Body is preferred over Axis; Box is only used as a last resort.
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,2.);\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,1.);\n\
         #30=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,9.,9.);\n\
         #31=IFCEXTRUDEDAREASOLID(#30,#2,#3,9.);\n\
         #40=IFCSHAPEREPRESENTATION($,'Axis','Curve',(#31));\n\
         #41=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#20));\n\
         #42=IFCSHAPEREPRESENTATION($,'Box','BoundingBox',(#31));\n\
         #50=IFCPRODUCTDEFINITIONSHAPE($,$,(#40,#41,#42));\n\
         #51=IFCPRODUCTDEFINITIONSHAPE($,$,(#42,#40));\n\
         #52=IFCPRODUCTDEFINITIONSHAPE($,$,(#40));\n\
         #60=IFCLOCALPLACEMENT($,#2);\n\
         #61=IFCWALL('0000000000000000000000',$,$,$,$,#60,#50,$);\n\
         #62=IFCWALL('0000000000000000000001',$,$,$,$,$,#51,$);\n\
         #63=IFCWALL('0000000000000000000002',$,$,$,$,$,#52,$);\n\
         #64=IFCWALL('0000000000000000000003',$,$,$,$,$,$,$);\n\
         #65=IFCWALL('0000000000000000000004',$,$,$,$,#99,#51,$);\n"
    ));
    let o = opts();
    let m = product_mesh(&f, 61, &o).unwrap().expect("has body");
    assert_close(m.volume(), 4.0);
    // Box-only representation chosen when no other is available.
    let b = product_mesh(&f, 62, &o).unwrap().expect("box");
    assert_close(b.volume(), 9.0 * 9.0 * 9.0);
    // Axis is a support identifier: an Axis-only product has no usable representation.
    assert!(product_mesh(&f, 63, &o).unwrap().is_none());
    assert!(product_mesh(&f, 64, &o).unwrap().is_none());
    assert!(matches!(
        product_mesh(&f, 65, &o),
        Err(GeomError::Missing(99))
    ));
    assert!(matches!(
        product_mesh(&f, 4242, &o),
        Err(GeomError::Missing(4242))
    ));
}

#[test]
fn product_placement_chain_with_millimetres_and_rotation() {
    // P1: origin (1000,0,0) mm. P2 relative to P1: origin (1000,0,0) mm, ref direction +y.
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCDIRECTION((0.,0.,1.));\n#4=IFCDIRECTION((0.,1.,0.));\n\
         #5=IFCCARTESIANPOINT((1000.,0.,0.));\n#6=IFCAXIS2PLACEMENT3D(#5,$,$);\n\
         #7=IFCLOCALPLACEMENT($,#6);\n\
         #8=IFCAXIS2PLACEMENT3D(#5,$,#4);\n#9=IFCLOCALPLACEMENT(#7,#8);\n\
         #10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1000.,1000.);\n\
         #11=IFCEXTRUDEDAREASOLID(#10,#2,#3,1000.);\n\
         #12=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#11));\n\
         #13=IFCPRODUCTDEFINITIONSHAPE($,$,(#12));\n\
         #14=IFCWALL('0000000000000000000005',$,$,$,$,#9,#13,$);\n",
    );
    let o = GeomOptions {
        length_scale: 0.001,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    let m = product_mesh(&f, 14, &o).unwrap().unwrap();
    assert_close(m.volume(), 1.0);
    let bb = m.aabb();
    assert_vec(bb.min, [1.5, -0.5, 0.0]);
    assert_vec(bb.max, [2.5, 0.5, 1.0]);
}

#[test]
fn product_meshes_preserves_input_order_and_errors() {
    let f = file(&format!(
        "{PRELUDE}#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.,1.);\n\
         #20=IFCEXTRUDEDAREASOLID(#10,#2,#3,2.);\n\
         #21=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#20));\n\
         #22=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));\n\
         #30=IFCWALL('0000000000000000000006',$,$,$,$,$,#22,$);\n\
         #31=IFCWALL('0000000000000000000007',$,$,$,$,$,$,$);\n"
    ));
    let ids = [31, 30, 4444, 30];
    let out = product_meshes(&f, &ids, &opts());
    assert_eq!(out.len(), 4);
    for (k, (id, _)) in out.iter().enumerate() {
        assert_eq!(*id, ids[k]);
    }
    assert!(matches!(out[0].1, Ok(None)));
    assert!(matches!(out[1].1, Ok(Some(_))));
    assert!(matches!(out[2].1, Err(GeomError::Missing(4444))));
    let single = product_mesh(&f, 30, &opts()).unwrap().unwrap();
    assert_eq!(out[3].1.as_ref().unwrap().as_ref().unwrap(), &single);
}

#[test]
fn non_finite_length_scale_is_rejected() {
    let f = file(&rect_extrusion(1.0, 1.0, 1.0));
    let o = GeomOptions {
        length_scale: f64::NAN,
        circle_segments: 16,
        angle_scale: 1.0,
    };
    assert!(matches!(
        item_mesh(&f, 20, &o),
        Err(GeomError::Invalid(_, _))
    ));
    assert!(matches!(
        product_mesh(&f, 20, &o),
        Err(GeomError::Invalid(_, _))
    ));
}

#[test]
fn mesh_transform_helper_is_consistent() {
    // Mat4 import keeps the public type exported; a translation keeps volumes.
    let f = file(&rect_extrusion(1.0, 1.0, 1.0));
    let m = mesh(&f, 20);
    let moved = m.transformed(&Mat4::translation([5.0, 6.0, 7.0]));
    assert_close(moved.volume(), m.volume());
}

#[test]
fn cyclic_references_never_panic() {
    // An item that refers to its own representation map through a mapped item.
    let f = file(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCREPRESENTATIONMAP(#2,#4);\n\
         #4=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#5));\n\
         #5=IFCMAPPEDITEM(#3,#6);\n\
         #6=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,$);\n\
         #7=IFCBOOLEANRESULT(.UNION.,#7,#7);\n",
    );
    assert!(item_mesh(&f, 5, &opts()).is_err());
    assert!(item_mesh(&f, 7, &opts()).is_err());
}

#[test]
fn missing_arguments_and_wrong_types_never_panic() {
    let f = file(
        "#1=IFCCARTESIANPOINT(5.);\n\
         #2=IFCAXIS2PLACEMENT3D(#1,'x',#99);\n\
         #3=IFCBOOLEANRESULT(7,$,$);\n\
         #4=IFCFACETEDBREP($);\n\
         #5=IFCBLOCK();\n\
         #6=IFCTRIANGULATEDFACESET(7,7,7,7,7);\n\
         #7=IFCPOLYGONALFACESET(#1,.T.,(7),$);\n\
         #8=IFCMAPPEDITEM(#3,#3);\n\
         #9=IFCSWEPTDISKSOLID(#1,1.,0.,0.,1.);\n\
         #10=IFCINDEXEDPOLYCURVE($,$,$);\n\
         #11=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#10);\n",
    );
    let o = opts();
    for id in 1..=11 {
        let _ = item_mesh(&f, id, &o);
        let _ = profile_polygon(&f, id, &o);
        let _ = product_mesh(&f, id, &o);
        let _ = placement_transform(&f, id, &o);
        let _ = axis2_placement(&f, id, &o);
    }
    assert!(item_mesh(&f, 4, &o).is_err());
    assert!(item_mesh(&f, 5, &o).is_err());
    assert!(axis2_placement(&f, 2, &o).is_err());
}
