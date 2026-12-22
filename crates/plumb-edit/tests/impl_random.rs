//! Random op sequences: every failing batch leaves the file equal to its prior state; after a run,
//! undo walks back to the original file and redo walks forward again, with equality at every step.

mod common;

use common::{all_ids, model};
use plumb_edit::{Changeset, EditOp, Editor, PropertyValue};
use plumb_step::StepFile;

/// xorshift64* generator; the tests need no external randomness.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    fn real(&mut self) -> f64 {
        (self.below(2001) as f64 - 1000.0) / 8.0
    }

    fn text(&mut self) -> String {
        const TEXTS: &[&str] = &["x", "it's", "a\\b", "Grüße", "", "2HR", "line"];
        self.pick(TEXTS).to_string()
    }

    fn opt_text(&mut self) -> Option<String> {
        if self.below(5) == 0 {
            None
        } else {
            Some(self.text())
        }
    }
}

fn random_value(rng: &mut Rng) -> PropertyValue {
    match rng.below(4) {
        0 => PropertyValue::Bool(rng.below(2) == 0),
        1 => PropertyValue::Int(rng.below(11) as i64 - 5),
        2 => PropertyValue::Real(rng.real()),
        _ => PropertyValue::Text(rng.text()),
    }
}

fn random_op(rng: &mut Rng, ids: &[u64]) -> EditOp {
    // Mostly existing ids; sometimes an id that does not exist.
    let id = if rng.below(12) == 0 {
        900_000 + rng.below(5)
    } else {
        *rng.pick(ids)
    };
    match rng.below(10) {
        0 => EditOp::SetName {
            id,
            value: rng.opt_text(),
        },
        1 => EditOp::SetDescription {
            id,
            value: rng.opt_text(),
        },
        2 => EditOp::SetObjectType {
            id,
            value: rng.opt_text(),
        },
        3 => EditOp::SetTag {
            id,
            value: rng.opt_text(),
        },
        4 | 5 => {
            let z = if rng.below(4) == 0 { rng.real() } else { 0.0 };
            EditOp::Move {
                id,
                delta: [rng.real(), rng.real(), z],
            }
        }
        6 | 7 => EditOp::SetProperty {
            id,
            pset: rng
                .pick(&["Pset_WallCommon", "Pset_DoorCommon", "Pset_New", "Nope"])
                .to_string(),
            name: rng
                .pick(&["FireRating", "IsExternal", "Width", "Z"])
                .to_string(),
            value: random_value(rng),
        },
        8 => EditOp::RemoveProperty {
            id,
            pset: rng
                .pick(&["Pset_WallCommon", "Pset_DoorCommon", "Pset_New"])
                .to_string(),
            name: rng.pick(&["FireRating", "IsExternal", "Width"]).to_string(),
        },
        _ => EditOp::Delete { id },
    }
}

/// Checks the changeset invariants against the file before and after a transaction.
fn check_changeset(cs: &Changeset, before: &StepFile, after: &StepFile) {
    for list in [&cs.added, &cs.modified, &cs.removed] {
        assert!(
            list.windows(2).all(|w| w[0] < w[1]),
            "sorted and unique: {list:?}"
        );
    }
    for id in &cs.added {
        assert!(!before.contains(*id) && after.contains(*id));
    }
    for id in &cs.removed {
        assert!(before.contains(*id) && !after.contains(*id));
    }
    for id in &cs.modified {
        assert!(before.contains(*id) && after.contains(*id));
        assert_ne!(before.get(*id), after.get(*id));
    }
}

fn run_sequence(seed: u64, steps: usize) -> (usize, usize) {
    let mut rng = Rng::new(seed);
    let mut ed = Editor::new(model());
    let mut states: Vec<StepFile> = vec![ed.file().clone()];
    let (mut ok, mut failed) = (0, 0);
    for _ in 0..steps {
        let ids = all_ids(ed.file());
        let count = 1 + rng.below(3) as usize;
        let batch: Vec<EditOp> = (0..count).map(|_| random_op(&mut rng, &ids)).collect();
        let before = ed.file().clone();
        let undo_before = ed.undo_len();
        match ed.apply(&batch) {
            Ok(cs) => {
                check_changeset(&cs, &before, ed.file());
                let text = ed.file().to_step_string();
                let reparsed = StepFile::parse(text.as_bytes()).expect("written file parses");
                assert_eq!(
                    &reparsed,
                    ed.file(),
                    "write/parse round trip, batch {batch:?}"
                );
                // (v0.4.2) A batch whose changeset is empty records nothing: no state, no undo step.
                let empty = cs.added.is_empty() && cs.modified.is_empty() && cs.removed.is_empty();
                if !empty {
                    states.push(ed.file().clone());
                }
                ok += 1;
            }
            Err(err) => {
                failed += 1;
                assert_eq!(
                    ed.file(),
                    &before,
                    "failed batch {batch:?} ({err}) changed the file"
                );
                assert_eq!(ed.undo_len(), undo_before);
            }
        }
    }
    let applied = states.len() - 1;
    assert_eq!(ed.undo_len(), applied);

    for step in (0..applied).rev() {
        assert!(ed.undo().is_some());
        assert_eq!(
            ed.file(),
            &states[step],
            "seed {seed}: undo to state {step}"
        );
    }
    assert!(ed.undo().is_none());
    assert_eq!(ed.file(), &model());

    for (step, state) in states.iter().enumerate().skip(1) {
        assert!(ed.redo().is_some());
        assert_eq!(ed.file(), state, "seed {seed}: redo to state {step}");
    }
    assert!(ed.redo().is_none());
    (ok, failed)
}

#[test]
fn random_batches_roll_back_and_history_replays_exactly() {
    let (mut ok, mut failed) = (0, 0);
    for seed in 1..=300 {
        let (o, f) = run_sequence(seed, 25);
        ok += o;
        failed += f;
    }
    assert!(
        ok > 500 && failed > 500,
        "both outcomes exercised: ok {ok}, failed {failed}"
    );
}

#[test]
fn long_random_sequences_on_the_small_model() {
    for seed in 1000..1040 {
        let (ok, failed) = run_sequence(seed, 120);
        assert!(ok > 0 && failed > 0);
    }
}
