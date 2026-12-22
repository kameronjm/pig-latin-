//! Release-mode timings on a file of about 500,000 entities. Run with:
//! `cargo test --release -p plumb-edit --test impl_perf -- --ignored --nocapture`
//! The thresholds (Move under 50 ms; Delete, undo and redo under 1 s) are enforced only when
//! optimizations are on.

mod common;

use std::time::{Duration, Instant};

use common::gid;
use plumb_edit::{EditOp, Editor, PropertyValue};
use plumb_step::{EntityId, StepFile, Value};

/// Builds a file of `4 * groups + 1` entities: a wall, its placement chain and one owner history.
/// Every 1000th wall shares the placement of the wall before it.
fn big_file(groups: u32) -> (StepFile, Vec<EntityId>) {
    let mut file = StepFile::new("IFC4");
    let owner = file.add("IFCOWNERHISTORY", vec![Value::Null]);
    let mut walls = Vec::with_capacity(groups as usize);
    let mut placement = 0;
    for i in 0..groups {
        if i % 1000 != 1 {
            let x = f64::from(i);
            let point = file.add(
                "IFCCARTESIANPOINT",
                vec![Value::List(vec![
                    Value::Real(x),
                    Value::Real(0.5),
                    Value::Real(0.0),
                ])],
            );
            let axis = file.add(
                "IFCAXIS2PLACEMENT3D",
                vec![Value::Ref(point), Value::Null, Value::Null],
            );
            placement = file.add("IFCLOCALPLACEMENT", vec![Value::Null, Value::Ref(axis)]);
        }
        let wall = file.add(
            "IFCWALL",
            vec![
                Value::String(gid(i + 1)),
                Value::Ref(owner),
                Value::String(format!("W{i}")),
                Value::Null,
                Value::Null,
                Value::Ref(placement),
                Value::Null,
                Value::Null,
            ],
        );
        walls.push(wall);
    }
    (file, walls)
}

fn timed<T>(label: &str, f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let out = f();
    let elapsed = start.elapsed();
    eprintln!("{label}: {:.2} ms", elapsed.as_secs_f64() * 1000.0);
    (out, elapsed)
}

#[test]
#[ignore]
fn perf_moves_properties_delete_undo_redo_on_500k_entities() {
    let (file, walls) = big_file(126_000);
    assert!(file.len() >= 500_000, "file has {} entities", file.len());
    eprintln!("entities: {}", file.len());
    let mut ed = Editor::new(file);
    let release = !cfg!(debug_assertions);

    let unshared = walls[60_000];
    let (_, move_time) = timed("move (unshared placement)", || {
        ed.apply(&[EditOp::Move {
            id: unshared,
            delta: [1.0, 2.0, 0.0],
        }])
        .unwrap()
    });

    let shared = walls[1];
    timed("move (shared placement, copy-on-write)", || {
        ed.apply(&[EditOp::Move {
            id: shared,
            delta: [0.5, 0.0, 0.0],
        }])
        .unwrap()
    });

    timed("set_property (new set and relationship)", || {
        ed.apply(&[EditOp::SetProperty {
            id: walls[70_000],
            pset: "Pset_Perf".into(),
            name: "Level".into(),
            value: PropertyValue::Real(1.0),
        }])
        .unwrap()
    });

    let victim = walls[90_000];
    let (_, delete_time) = timed("delete", || {
        ed.apply(&[EditOp::Delete { id: victim }]).unwrap()
    });
    assert!(!ed.file().contains(victim));

    let (_, undo_time) = timed("undo (delete)", || ed.undo().unwrap());
    assert!(ed.file().contains(victim));
    let (_, redo_time) = timed("redo (delete)", || ed.redo().unwrap());
    assert!(!ed.file().contains(victim));

    timed("undo (move)", || ed.undo().unwrap());
    timed("redo (move)", || ed.redo().unwrap());

    if release {
        assert!(
            move_time < Duration::from_millis(50),
            "move took {move_time:?}"
        );
        assert!(
            delete_time < Duration::from_secs(1),
            "delete took {delete_time:?}"
        );
        assert!(
            undo_time < Duration::from_secs(1),
            "undo took {undo_time:?}"
        );
        assert!(
            redo_time < Duration::from_secs(1),
            "redo took {redo_time:?}"
        );
    }
}
