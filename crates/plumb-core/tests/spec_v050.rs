//! Acceptance tests for v0.5.0 number tables across the crates (docs/ARCHITECTURE.md, "Number
//! tables"): a table anywhere in a model, sensible or not, gives the result of the list of its
//! rows, in the index, the properties, the geometry and the edits; and a model with tables is
//! saved, edited and undone like any other.

use plumb_core::{ClashSpec, Session};
use plumb_edit::{EditOp, PropertyValue};
use plumb_geom::{product_meshes, GeomOptions};
use plumb_ifc::Query;
use plumb_step::{EntityId, NumberTable, StepFile, Value};
use std::collections::BTreeSet;

fn small_building() -> StepFile {
    let (text, _) = plumb_gen::generate(&plumb_gen::GenOptions {
        storeys: 1,
        bays_x: 1,
        bays_y: 1,
        ducts_per_storey: 1,
        ..plumb_gen::GenOptions::default()
    });
    StepFile::parse(text.as_bytes()).expect("the generated building parses")
}

/// The same rows of numbers as a list and as a table.
fn both(rows: Vec<Value>) -> [Value; 2] {
    let table = NumberTable::from_rows(&rows).expect("tabular rows");
    [Value::List(rows), Value::Table(Box::new(table))]
}

/// Everything plumb derives from a model, as text.
fn portrait(file: &StepFile) -> String {
    let mut session = Session::from_file(file.clone());
    let mut out = String::new();
    let ids: Vec<EntityId> = session.index().elements().iter().map(|e| e.id).collect();
    let spatial: Vec<EntityId> = session.index().spatial().iter().map(|e| e.id).collect();
    out.push_str(&format!("{:?}\n", session.summary()));
    out.push_str(&format!("{:?}\n", session.index().storeys()));
    out.push_str(&format!("{:?}\n", session.search(&Query::default())));
    for &id in ids.iter().chain(&spatial) {
        out.push_str(&format!("{:?}\n", session.details(id)));
        out.push_str(&format!(
            "{:?}\n",
            session.index().property_sets(session.file(), id)
        ));
    }
    let options = GeomOptions {
        length_scale: session.index().length_scale(),
        angle_scale: session.index().angle_scale(),
        ..GeomOptions::default()
    };
    for (id, mesh) in product_meshes(session.file(), &ids, &options) {
        out.push_str(&format!("{id} {mesh:?}\n"));
    }
    // Edits of an element, one transaction each, with the file they leave behind.
    let Some(&target) = ids.first() else {
        return out;
    };
    let pset = session
        .index()
        .property_sets(session.file(), target)
        .first()
        .map_or("Pset_New".to_string(), |p| p.name.clone());
    let property = |value| EditOp::SetProperty {
        id: target,
        pset: pset.clone(),
        name: "LoadBearing".into(),
        value,
    };
    for op in [
        property(PropertyValue::Bool(true)),
        property(PropertyValue::Text("x".into())),
        EditOp::RemoveProperty {
            id: target,
            pset: pset.clone(),
            name: "LoadBearing".into(),
        },
        EditOp::SetName {
            id: target,
            value: Some("renamed".into()),
        },
        EditOp::Move {
            id: target,
            delta: [1.0, 2.0, 3.0],
        },
        EditOp::Delete { id: target },
    ] {
        match session.apply(&[op]) {
            Ok(changes) => out.push_str(&format!("{changes:?}\n")),
            Err(err) => out.push_str(&format!("error: {err}\n")),
        }
    }
    out.push_str(&session.file().to_step_string());
    while session.undo().is_some() {}
    out.push_str(&session.file().to_step_string());
    out
}

#[test]
fn a_table_anywhere_in_a_model_acts_as_the_list_of_its_rows() {
    let base = small_building();
    let reals = both(
        (0..16)
            .map(|i| {
                Value::List(vec![
                    Value::Real(f64::from(i)),
                    Value::Real(0.5),
                    Value::Real(-1.0),
                ])
            })
            .collect(),
    );
    let integers = both(
        (1..=17)
            .map(|i| Value::List(vec![Value::Integer(i)]))
            .collect(),
    );
    // The first entity of every type, every argument, one kind of table each.
    let mut seen = BTreeSet::new();
    let mut cases: Vec<(EntityId, usize, &[Value; 2])> = Vec::new();
    for entity in base.iter() {
        if seen.insert(entity.type_name.clone()) {
            for i in 0..entity.args.len() {
                let kind = if (i + seen.len()) % 2 == 0 {
                    &reals
                } else {
                    &integers
                };
                cases.push((entity.id, i, kind));
            }
        }
    }
    assert!(cases.len() > 100, "{} cases", cases.len());
    let check = |&(id, i, [list, table]): &(EntityId, usize, &[Value; 2])| {
        let with = |value: &Value| {
            let mut file = base.clone();
            file.get_mut(id).expect("an entity").args[i] = value.clone();
            portrait(&file)
        };
        let (a, b) = (with(list), with(table));
        assert!(
            a == b,
            "#{id} {} argument {i}: {}",
            base.get(id).unwrap().type_name,
            first_difference(&a, &b)
        );
    };
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(4)) {
            scope.spawn(move || part.iter().for_each(check));
        }
    });
}

/// The first line that differs, for the failure message.
fn first_difference(a: &str, b: &str) -> String {
    let short = |s: Option<&str>| {
        s.unwrap_or("(nothing)")
            .chars()
            .take(300)
            .collect::<String>()
    };
    let (mut x, mut y) = (a.lines(), b.lines());
    loop {
        let (l, t) = (x.next(), y.next());
        if l != t || l.is_none() {
            return format!("list: {}\ntable: {}", short(l), short(t));
        }
    }
}

/// A wall whose body is a tessellated plate of 8 x 2 cells, so that its lists become tables.
fn tessellated() -> String {
    let mut points = Vec::new();
    for y in 0..3 {
        for x in 0..9 {
            points.push(format!("({}.,{}.,{}.5)", x * 500, y * 500, (x + y) % 2));
        }
    }
    let mut triangles = Vec::new();
    for y in 0..2 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            triangles.push(format!("({a},{},{})", a + 1, a + 10));
            triangles.push(format!("({a},{},{})", a + 10, a + 9));
        }
    }
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCPROJECT('0000000000000000000001',$,'P',$,$,$,$,(#3),#2);\n\
         #2=IFCUNITASSIGNMENT((#4));\n\
         #3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#5,$);\n\
         #4=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #5=IFCAXIS2PLACEMENT3D(#6,$,$);\n\
         #6=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #7=IFCLOCALPLACEMENT($,#5);\n\
         #8=IFCCARTESIANPOINTLIST3D(({}));\n\
         #9=IFCTRIANGULATEDFACESET(#8,$,.F.,({}),$);\n\
         #10=IFCSHAPEREPRESENTATION(#3,'Body','Tessellation',(#9));\n\
         #11=IFCPRODUCTDEFINITIONSHAPE($,$,(#10));\n\
         #12=IFCWALL('0000000000000000000002',$,'Plate',$,$,#7,#11,$,$);\n\
         ENDSEC;\nEND-ISO-10303-21;\n",
        points.join(","),
        triangles.join(",")
    )
}

#[test]
fn a_model_with_tables_is_drawn_edited_undone_and_saved() {
    let text = tessellated();
    let mut session = Session::from_bytes(text.as_bytes()).expect("the model opens");
    let tables = session
        .file()
        .iter()
        .flat_map(|e| &e.args)
        .filter(|v| matches!(v, Value::Table(_)))
        .count();
    assert_eq!(tables, 2, "both lists are tables");
    let mesh = session.mesh(12).expect("a mesh");
    assert_eq!((mesh.positions.len(), mesh.triangles.len()), (27, 32));
    assert_eq!(mesh.aabb().max, [4.0, 1.0, 0.0015]);

    let before = session.file().to_step_string();
    assert_eq!(before, text, "written as it was read");
    session
        .apply(&[
            EditOp::Move {
                id: 12,
                delta: [1.0, 0.0, 0.0],
            },
            EditOp::SetName {
                id: 12,
                value: Some("Moved".into()),
            },
        ])
        .expect("the edit applies");
    assert_eq!(session.bounds().expect("bounds").max, [5.0, 1.0, 0.0015]);
    let edited = session.file().to_step_string();
    let lists = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| l.starts_with("#8=") || l.starts_with("#9="))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(lists(&edited), lists(&text), "the lists are untouched");
    let again = Session::from_bytes(edited.as_bytes()).expect("the edited model opens");
    assert_eq!(again.file(), session.file());
    session.undo().expect("one undo");
    assert_eq!(session.file().to_step_string(), text);
    session.apply(&[EditOp::Delete { id: 12 }]).expect("delete");
    assert!(session.bounds().is_none());
    session.undo().expect("undo of the delete");
    assert_eq!(session.file().to_step_string(), text);
}

#[test]
fn a_generated_building_has_the_clashes_that_its_summary_says() {
    // Also with more ducts than bays, and with bays so small that a duct meets the beams along x.
    for (bays_x, bays_y, ducts, bay_size) in [
        (4, 3, 2, 6.0),
        (2, 1, 8, 6.0),
        (1, 2, 12, 6.0),
        (4, 2, 11, 6.0),
        (3, 1, 2, 1.0),
        (2, 2, 5, 0.8),
    ] {
        let options = plumb_gen::GenOptions {
            storeys: 2,
            bays_x,
            bays_y,
            bay_size,
            ducts_per_storey: ducts,
            ..plumb_gen::GenOptions::default()
        };
        let (text, summary) = plumb_gen::generate(&options);
        let mut session = Session::from_bytes(text.as_bytes()).unwrap();
        let of = |ty: &str| Query {
            types: vec![ty.into()],
            ..Query::default()
        };
        let report = session.clash(&ClashSpec {
            a: of("IfcDuctSegment"),
            b: Some(of("IfcBeam")),
            ..ClashSpec::default()
        });
        let of_it = format!("{bays_x} x {bays_y} bays of {bay_size} m, {ducts} ducts");
        assert_eq!(report.total, summary.expected_duct_beam_clashes, "{of_it}");
    }
}
