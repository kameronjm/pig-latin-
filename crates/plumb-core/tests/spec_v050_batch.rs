//! Acceptance tests for v0.5.0 (docs/ARCHITECTURE.md, plumb-edit): operations of one batch act on
//! what the ones before them left, so a batch gives the same file as its operations one by one, and
//! a large batch of deletes is not slower for each of them.

use plumb_core::{EditOp, PropertyValue, Query, Session};
use plumb_gen::GenOptions;
use plumb_step::StepFile;
use std::time::{Duration, Instant};

fn building(storeys: u32) -> Session {
    let options = GenOptions {
        storeys,
        ..GenOptions::default()
    };
    Session::from_bytes(plumb_gen::generate(&options).0.as_bytes()).expect("a model")
}

fn ids(session: &Session, types: &[&str]) -> Vec<u64> {
    let found = session.search(&Query {
        types: types.iter().map(|t| t.to_string()).collect(),
        ..Query::default()
    });
    found.iter().map(|row| row.id).collect()
}

/// Every reference of the file leads to an entity.
fn assert_sound(file: &StepFile) {
    for entity in file.iter() {
        for target in entity.refs() {
            assert!(file.contains(target), "#{} refers to #{target}", entity.id);
        }
    }
}

#[test]
fn a_batch_gives_the_file_that_its_operations_give_one_by_one() {
    let model = building(2);
    let beams = ids(&model, &["IfcBeam"]);
    let columns = ids(&model, &["IfcColumn"]);
    let property = |id: u64, value: &str| EditOp::SetProperty {
        id,
        pset: "Pset_Test".into(),
        name: "Phase".into(),
        value: PropertyValue::Text(value.into()),
    };
    // Deletes between operations that add entities and references: a moved column gets a placement
    // of its own, a property a set and a relationship, which its delete must find again.
    let mut ops = vec![EditOp::Delete { id: beams[0] }];
    for (n, &id) in columns.iter().enumerate().take(12) {
        ops.push(property(id, "one"));
        ops.push(EditOp::Move {
            id,
            delta: [0.5, n as f64, 0.0],
        });
        ops.push(EditOp::Delete { id: beams[n + 1] });
        if n % 2 == 0 {
            ops.push(EditOp::Delete { id });
        } else {
            ops.push(property(id, "two"));
        }
    }
    let mut batch = building(2);
    batch.apply(&ops).expect("the batch");
    let mut single = building(2);
    for op in &ops {
        single
            .apply(std::slice::from_ref(op))
            .expect("one operation");
    }
    assert_sound(batch.file());
    // GlobalIds that plumb makes depend on how often it was asked, so they are the same too.
    assert!(batch.file() == single.file(), "the files differ");
    let left = ids(&batch, &["IfcColumn"]);
    assert_eq!(left.len(), columns.len() - 6);
}

#[test]
fn deleting_everything_leaves_no_shape_behind() {
    let mut model = building(1);
    let all = ids(
        &model,
        &["IfcBeam", "IfcColumn", "IfcSlab", "IfcWall", "IfcDoor"],
    );
    let ducts = ids(&model, &["IfcDuctSegment", "IfcFlowSegment"]);
    let ops: Vec<EditOp> = all
        .iter()
        .chain(&ducts)
        .map(|&id| EditOp::Delete { id })
        .collect();
    model.apply(&ops).expect("the batch");
    assert_sound(model.file());
    assert!(ids(&model, &["IfcElement"]).is_empty());
    for kind in [
        "IFCPRODUCTDEFINITIONSHAPE",
        "IFCSHAPEREPRESENTATION",
        "IFCEXTRUDEDAREASOLID",
        "IFCOPENINGELEMENT",
        "IFCRELVOIDSELEMENT",
        "IFCRELDEFINESBYPROPERTIES",
        "IFCPROPERTYSET",
        "IFCPROPERTYSINGLEVALUE",
    ] {
        assert_eq!(model.file().of_type(kind).len(), 0, "{kind}");
    }
}

#[test]
fn a_thousand_deletes_do_not_read_the_file_a_thousand_times() {
    let mut model = building(40);
    let all = ids(&model, &["IfcBeam", "IfcColumn"]);
    assert!(all.len() > 1500, "{}", all.len());
    let ops: Vec<EditOp> = all.iter().map(|&id| EditOp::Delete { id }).collect();
    let start = Instant::now();
    model.apply(&ops).expect("the batch");
    // Reading the file for every delete takes minutes without optimization; this takes a second.
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_sound(model.file());
}
