//! Acceptance tests for number tables in plumb-geom (v0.5.0): a `Value::Table` gives the same mesh,
//! or the same error with the same text, as the list of its rows (docs/ARCHITECTURE.md, "Number
//! tables").

use plumb_geom::{item_mesh, profile_polygon, GeomError, GeomOptions, Mesh};
use plumb_step::{EntityId, StepFile, Value};

fn parse(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("the model parses")
}

/// The value with every table replaced by the list of its rows.
fn expanded(value: &Value) -> Value {
    match value {
        Value::Table(table) => Value::List(table.to_rows()),
        Value::List(items) => Value::List(items.iter().map(expanded).collect()),
        Value::Typed(name, inner) => Value::Typed(name.clone(), Box::new(expanded(inner))),
        other => other.clone(),
    }
}

/// The same file without any table, and the number of tables it had.
fn without_tables(file: &StepFile) -> (StepFile, usize) {
    let mut out = file.clone();
    let mut tables = 0;
    for entity in file.iter() {
        tables += entity
            .args
            .iter()
            .filter(|v| matches!(v, Value::Table(_)))
            .count();
        let mut copy = entity.clone();
        copy.args = entity.args.iter().map(expanded).collect();
        out.replace(copy);
    }
    (out, tables)
}

/// Runs `f` on the file with tables and on the file without them; both must agree exactly.
fn agree<T: PartialEq + std::fmt::Debug>(
    what: &str,
    data: &str,
    tables: usize,
    f: impl Fn(&StepFile) -> Result<T, GeomError>,
) -> Result<T, GeomError> {
    let file = parse(data);
    let (plain, found) = without_tables(&file);
    assert_eq!(found, tables, "{what}: tables in the parsed file");
    let (with, without) = (f(&file), f(&plain));
    assert_eq!(with, without, "{what}");
    if let (Err(a), Err(b)) = (&with, &without) {
        assert_eq!(a.to_string(), b.to_string(), "{what}: error text");
    }
    with
}

const SIDE: usize = 6;

/// Coordinates of a 6 x 6 height field, as 36 rows.
fn grid_points(row: impl Fn(usize, usize) -> String) -> String {
    let mut out = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            out.push(row(x, y));
        }
    }
    format!("({})", out.join(","))
}

fn grid_xyz() -> String {
    grid_points(|x, y| format!("({x}.,{y}.,{}.5)", (x * y) % 3))
}

/// Two triangles per grid cell, 1-based, as 50 rows.
fn grid_triangles(row: impl Fn(usize, [usize; 3]) -> String) -> String {
    let mut out = Vec::new();
    for y in 0..SIDE - 1 {
        for x in 0..SIDE - 1 {
            let a = y * SIDE + x + 1;
            for t in [[a, a + 1, a + SIDE + 1], [a, a + SIDE + 1, a + SIDE]] {
                out.push(row(out.len(), t));
            }
        }
    }
    format!("({})", out.join(","))
}

fn plain_row(_: usize, t: [usize; 3]) -> String {
    format!("({},{},{})", t[0], t[1], t[2])
}

fn face_set(points: &str, triangles: &str, pn: &str) -> String {
    format!(
        "#1=IFCCARTESIANPOINTLIST3D({points});\n#2=IFCTRIANGULATEDFACESET(#1,$,.F.,{triangles},{pn});"
    )
}

fn mesh(file: &StepFile) -> Result<Mesh, GeomError> {
    item_mesh(file, 2 as EntityId, &GeomOptions::default())
}

fn mesh_mm(file: &StepFile) -> Result<Mesh, GeomError> {
    let options = GeomOptions {
        length_scale: 0.001,
        ..GeomOptions::default()
    };
    item_mesh(file, 2 as EntityId, &options)
}

#[test]
fn a_face_set_in_tables_gives_the_mesh_of_the_lists() {
    let data = face_set(&grid_xyz(), &grid_triangles(plain_row), "$");
    let got = agree("metres", &data, 2, mesh).expect("a mesh");
    assert_eq!((got.positions.len(), got.triangles.len()), (36, 50));
    assert_eq!(got.positions[7], [1.0, 1.0, 1.5]);
    let millimetres = agree("millimetres", &data, 2, mesh_mm).expect("a mesh");
    assert_eq!(millimetres.positions[7][0], 0.001);
}

#[test]
fn integer_coordinates_and_two_columns_are_read_as_before() {
    let triangles = grid_triangles(plain_row);
    let whole = grid_points(|x, y| format!("({x},{y},{})", x * y));
    let got = agree("integers", &face_set(&whole, &triangles, "$"), 2, mesh).expect("a mesh");
    assert_eq!(got.positions[14], [2.0, 2.0, 4.0]);
    let flat = grid_points(|x, y| format!("({x}.,{y}.)"));
    let got = agree("two columns", &face_set(&flat, &triangles, "$"), 2, mesh).expect("a mesh");
    assert_eq!(got.positions[14], [2.0, 2.0, 0.0]);
}

#[test]
fn a_point_number_index_still_applies() {
    // PnIndex reverses the points; CoordIndex then refers to PnIndex.
    let pn: Vec<String> = (1..=36).rev().map(|i| i.to_string()).collect();
    let data = face_set(
        &grid_xyz(),
        &grid_triangles(plain_row),
        &format!("({})", pn.join(",")),
    );
    let got = agree("PnIndex", &data, 2, mesh).expect("a mesh");
    assert_eq!(got.triangles.len(), 50);
    let short = face_set(&grid_xyz(), &grid_triangles(plain_row), "(1,2,3)");
    agree("PnIndex too short", &short, 2, mesh).expect_err("an index outside PnIndex");
}

#[test]
fn degenerate_triangles_are_skipped_as_before() {
    let triangles = grid_triangles(|k, t| {
        if k % 5 == 0 {
            format!("({},{},{})", t[0], t[0], t[2])
        } else {
            plain_row(k, t)
        }
    });
    let got = agree(
        "degenerate",
        &face_set(&grid_xyz(), &triangles, "$"),
        2,
        mesh,
    )
    .expect("mesh");
    assert_eq!(got.triangles.len(), 40);
}

#[test]
fn malformed_tables_give_the_error_of_the_lists() {
    let points = grid_xyz();
    let triangles = grid_triangles(plain_row);
    let one = |at: usize, bad: &'static str| {
        grid_triangles(move |k, t| {
            if k == at {
                bad.to_string()
            } else {
                plain_row(k, t)
            }
        })
    };
    let coordinate = |cols: &'static str| grid_points(move |_, _| cols.to_string());
    let cases: Vec<(&str, String, String)> = vec![
        ("index 0", points.clone(), one(3, "(1,0,2)")),
        ("a negative index", points.clone(), one(49, "(1,-2,3)")),
        (
            "an index past the points",
            points.clone(),
            one(20, "(1,2,37)"),
        ),
        (
            "the largest index",
            points.clone(),
            one(20, "(1,2,2147483647)"),
        ),
        (
            "the smallest index",
            points.clone(),
            one(20, "(-2147483648,2,3)"),
        ),
        (
            "real indices",
            points.clone(),
            grid_triangles(|_, _| "(1.,2.,3.)".into()),
        ),
        (
            "two indices",
            points.clone(),
            grid_triangles(|_, _| "(1,2)".into()),
        ),
        (
            "four indices",
            points.clone(),
            grid_triangles(|_, _| "(1,2,3,4)".into()),
        ),
        (
            "one index",
            points.clone(),
            grid_triangles(|_, _| "(1)".into()),
        ),
        ("one column", coordinate("(1.)"), triangles.clone()),
        (
            "four columns",
            coordinate("(1.,2.,3.,4.)"),
            triangles.clone(),
        ),
        (
            "overflowing coordinates",
            coordinate("(1.E400,0.,0.)"),
            triangles.clone(),
        ),
        (
            "huge coordinates",
            coordinate("(1.E308,1.E308,1.E308)"),
            triangles.clone(),
        ),
    ];
    let mut errors = 0;
    for (what, p, t) in cases {
        let got = agree(what, &face_set(&p, &t, "$"), 2, mesh);
        errors += usize::from(got.is_err());
        let _ = agree(what, &face_set(&p, &t, "$"), 2, mesh_mm);
    }
    assert!(errors >= 11, "only {errors} cases were errors");
}

#[test]
fn polygonal_face_sets_and_curves_read_tables() {
    let faces: Vec<String> = (0..5)
        .map(|k| {
            let a = k * SIDE + 1;
            format!(
                "#{}=IFCINDEXEDPOLYGONALFACE(({},{},{},{}));",
                10 + k,
                a,
                a + 1,
                a + SIDE + 1,
                a + SIDE
            )
        })
        .collect();
    let data = format!(
        "#1=IFCCARTESIANPOINTLIST3D({});\n{}\n#2=IFCPOLYGONALFACESET(#1,.F.,(#10,#11,#12,#13,#14),$);",
        grid_points(|x, y| format!("({x}.,{y}.,0.)")),
        faces.join("\n")
    );
    let got = agree("polygons", &data, 1, mesh).expect("a mesh");
    assert_eq!(got.triangles.len(), 10);

    // A circle of 24 points as the outline of a profile, with and without segments.
    let circle: Vec<String> = (0..24)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / 24.0;
            format!("({:?},{:?})", a.cos(), a.sin())
        })
        .collect();
    let segments: Vec<String> = (1..=24)
        .map(|i| format!("IFCLINEINDEX(({},{}))", i, i % 24 + 1))
        .collect();
    for segs in ["$".to_string(), format!("({})", segments.join(","))] {
        let data = format!(
            "#1=IFCCARTESIANPOINTLIST2D(({}));\n#3=IFCINDEXEDPOLYCURVE(#1,{segs},.F.);\n#4=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#3);",
            circle.join(",")
        );
        let outline = agree("outline", &data, 1, |f| {
            profile_polygon(f, 4, &GeomOptions::default())
        })
        .expect("an outline");
        assert_eq!(outline.len(), 24);
    }
    // A curve over a table whose rows are too wide.
    let wide: Vec<String> = (0..24).map(|i| format!("({i}.,1.,2.,3.)")).collect();
    let data = format!(
        "#1=IFCCARTESIANPOINTLIST2D(({}));\n#3=IFCINDEXEDPOLYCURVE(#1,$,.F.);\n#4=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#3);",
        wide.join(",")
    );
    agree("wide outline", &data, 1, |f| {
        profile_polygon(f, 4, &GeomOptions::default())
    })
    .expect_err("four coordinates");
}

#[test]
fn a_table_where_something_else_belongs_is_the_same_error() {
    let table = grid_xyz();
    // The point list reference is itself a table; PnIndex is a table; the face list is a table.
    for (what, data, tables) in [
        (
            "table as Coordinates",
            format!("#2=IFCTRIANGULATEDFACESET({table},$,.F.,((1,2,3)),$);"),
            1,
        ),
        (
            "table as PnIndex",
            face_set(&table, &grid_triangles(plain_row), &grid_triangles(plain_row)),
            3,
        ),
        (
            "table as Faces",
            format!("#1=IFCCARTESIANPOINTLIST3D({table});\n#2=IFCPOLYGONALFACESET(#1,.F.,{table},$);"),
            2,
        ),
        (
            "table as an extrusion depth",
            format!("#1=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.,1.);\n#3=IFCDIRECTION((0.,0.,1.));\n#2=IFCEXTRUDEDAREASOLID(#1,$,#3,{table});"),
            1,
        ),
        (
            "table as a direction",
            format!("#1=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.,1.);\n#3=IFCDIRECTION({table});\n#2=IFCEXTRUDEDAREASOLID(#1,$,#3,1.);"),
            1,
        ),
    ] {
        agree(what, &data, tables, mesh).expect_err(what);
    }
}
