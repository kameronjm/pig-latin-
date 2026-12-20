//! Performance check: product_meshes over 10,000 extruded rectangles, each with its own
//! local placement chain of depth 3. Run with
//! `cargo test --release -p plumb-geom --test impl_perf -- --ignored --nocapture`.

use plumb_geom::{product_meshes, GeomOptions};
use plumb_step::StepFile;
use std::time::Instant;

const PRODUCTS: usize = 10_000;

fn build_model() -> (StepFile, Vec<u64>) {
    let mut data = String::from(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCDIRECTION((0.,0.,1.));\n",
    );
    let mut products = Vec::with_capacity(PRODUCTS);
    for i in 0..PRODUCTS {
        let base = 100 + (i as u64) * 20;
        let (p_axis, p_root, p_mid, p_leaf) = (base, base + 1, base + 2, base + 3);
        let (profile, extrusion, shape, pds, wall) =
            (base + 4, base + 5, base + 6, base + 7, base + 8);
        let x = (i % 100) as f64 * 3.0;
        let y = (i / 100) as f64 * 3.0;
        data.push_str(&format!(
            "#{p_axis}=IFCAXIS2PLACEMENT3D(#{pt},$,$);\n\
             #{pt}=IFCCARTESIANPOINT(({x:?},{y:?},0.));\n\
             #{p_root}=IFCLOCALPLACEMENT($,#2);\n\
             #{p_mid}=IFCLOCALPLACEMENT(#{p_root},#{p_axis});\n\
             #{p_leaf}=IFCLOCALPLACEMENT(#{p_mid},#{p_axis});\n\
             #{profile}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.,2.);\n\
             #{extrusion}=IFCEXTRUDEDAREASOLID(#{profile},#2,#3,3.);\n\
             #{shape}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{extrusion}));\n\
             #{pds}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}));\n\
             #{wall}=IFCWALL('0000000000000000000000',$,$,$,$,#{p_leaf},#{pds},$);\n",
            pt = base + 9,
        ));
        products.push(wall);
    }
    let file = StepFile::parse(
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
             FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
             DATA;\n{data}ENDSEC;\nEND-ISO-10303-21;\n"
        )
        .as_bytes(),
    )
    .expect("generated model parses");
    (file, products)
}

#[test]
#[ignore]
fn product_meshes_ten_thousand_products_under_point_three_seconds() {
    let (file, products) = build_model();
    let opts = GeomOptions::default();
    let start = Instant::now();
    let out = product_meshes(&file, &products, &opts);
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "product_meshes: {} products in {:.4} s",
        products.len(),
        elapsed
    );
    assert_eq!(out.len(), PRODUCTS);
    for (id, result) in &out {
        let mesh = result
            .as_ref()
            .expect("no error")
            .as_ref()
            .expect("has mesh");
        assert_eq!(mesh.triangles.len(), 12, "product {id}");
    }
    assert!(elapsed < 0.3, "took {elapsed:.3} s");
}
