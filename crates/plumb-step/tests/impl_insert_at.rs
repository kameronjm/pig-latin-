//! Tests for `StepFile::insert_at` and `StepFile::position`.

use plumb_step::{Entity, EntityId, StepError, StepFile, Value, MAX_ENTITY_ID};

fn ent(id: EntityId) -> Entity {
    Entity::new(id, "T", vec![Value::Integer(id as i64)])
}

/// Ids in `iter()` order.
fn ids(f: &StepFile) -> Vec<EntityId> {
    f.iter().map(|e| e.id).collect()
}

/// A file with entities 1, 2, 3 ... n in insertion order.
fn file_with(n: u64) -> StepFile {
    let mut f = StepFile::new("IFC4");
    for id in 1..=n {
        f.insert(ent(id)).unwrap();
    }
    f
}

/// Checks `position` against `iter()` order for every id, and that absent ids give None.
fn assert_positions_consistent(f: &StepFile) {
    let order = ids(f);
    for (i, id) in order.iter().enumerate() {
        assert_eq!(f.position(*id), Some(i), "position of #{id}");
    }
    assert_eq!(f.position(0), None);
    assert_eq!(f.position(EntityId::MAX), None);
}

#[test]
fn insert_at_zero_on_empty_file() {
    let mut f = StepFile::new("IFC4");
    f.insert_at(0, ent(5)).unwrap();
    assert_eq!(ids(&f), vec![5]);
    assert_eq!(f.position(5), Some(0));
    assert_eq!(f.len(), 1);
    assert_eq!(f.get(5), Some(&ent(5)));
}

#[test]
fn insert_at_zero_puts_entity_first() {
    let mut f = file_with(3);
    f.insert_at(0, ent(10)).unwrap();
    assert_eq!(ids(&f), vec![10, 1, 2, 3]);
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_middle_shifts_later_entities() {
    let mut f = file_with(4);
    f.insert_at(2, ent(10)).unwrap();
    assert_eq!(ids(&f), vec![1, 2, 10, 3, 4]);
    assert_eq!(f.position(3), Some(3));
    assert_eq!(f.position(4), Some(4));
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_len_appends() {
    let mut f = file_with(3);
    let n = f.len();
    f.insert_at(n, ent(10)).unwrap();
    assert_eq!(ids(&f), vec![1, 2, 3, 10]);
    assert_eq!(f.position(10), Some(3));
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_beyond_len_clamps_to_end() {
    let mut f = file_with(3);
    f.insert_at(100, ent(10)).unwrap();
    f.insert_at(usize::MAX, ent(11)).unwrap();
    assert_eq!(ids(&f), vec![1, 2, 3, 10, 11]);
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_beyond_len_on_empty_file() {
    let mut f = StepFile::new("IFC4");
    f.insert_at(7, ent(2)).unwrap();
    f.insert_at(7, ent(1)).unwrap();
    assert_eq!(ids(&f), vec![2, 1]);
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_duplicate_id_is_rejected_and_changes_nothing() {
    let mut f = file_with(3);
    let before = f.clone();
    match f.insert_at(0, ent(2)) {
        Err(StepError::DuplicateId(2)) => {}
        other => panic!("expected DuplicateId(2), got {other:?}"),
    }
    assert_eq!(f, before);
    assert_eq!(ids(&f), vec![1, 2, 3]);
}

#[test]
fn insert_at_id_zero_is_rejected_and_changes_nothing() {
    let mut f = file_with(2);
    let before = f.clone();
    match f.insert_at(1, ent(0)) {
        Err(StepError::Parse { line: 0, .. }) => {}
        other => panic!("expected Parse at line 0, got {other:?}"),
    }
    assert_eq!(f, before);
    assert!(!f.contains(0));
}

#[test]
fn insert_at_rejects_id_that_was_removed_then_present_again() {
    let mut f = file_with(3);
    f.remove(2).unwrap();
    f.insert_at(0, ent(2)).unwrap();
    assert!(matches!(
        f.insert_at(1, ent(2)),
        Err(StepError::DuplicateId(2))
    ));
    assert_eq!(ids(&f), vec![2, 1, 3]);
}

#[test]
fn position_of_absent_id_is_none() {
    let f = file_with(3);
    assert_eq!(f.position(4), None);
    assert_eq!(StepFile::new("IFC4").position(1), None);
}

#[test]
fn position_on_empty_file_and_for_header_is_none() {
    let f = StepFile::new("IFC2X3");
    assert_eq!(f.position(0), None);
    assert_eq!(f.position(1), None);
}

#[test]
fn position_accounts_for_removed_slots() {
    let mut f = file_with(5);
    f.remove(2).unwrap();
    f.remove(4).unwrap();
    assert_eq!(ids(&f), vec![1, 3, 5]);
    assert_eq!(f.position(1), Some(0));
    assert_eq!(f.position(3), Some(1));
    assert_eq!(f.position(5), Some(2));
    assert_eq!(f.position(2), None);
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_uses_live_position_not_slot_after_removals() {
    let mut f = file_with(5);
    f.remove(1).unwrap();
    f.remove(2).unwrap();
    // Live order is 3, 4, 5; position 1 is before 4.
    f.insert_at(1, ent(10)).unwrap();
    assert_eq!(ids(&f), vec![3, 10, 4, 5]);
    assert_positions_consistent(&f);
}

#[test]
fn insert_at_after_replace_keeps_replaced_position() {
    let mut f = file_with(3);
    let old = f.replace(Entity::new(2, "NEW", vec![])).unwrap();
    assert_eq!(old, ent(2));
    assert_eq!(f.position(2), Some(1));
    f.insert_at(1, ent(10)).unwrap();
    assert_eq!(ids(&f), vec![1, 10, 2, 3]);
    assert_eq!(f.get(2).unwrap().type_name, "NEW");
    assert_positions_consistent(&f);
}

#[test]
fn replace_after_insert_at_keeps_new_position() {
    let mut f = file_with(3);
    f.insert_at(0, ent(10)).unwrap();
    f.replace(Entity::new(10, "REPL", vec![])).unwrap();
    assert_eq!(ids(&f), vec![10, 1, 2, 3]);
    assert_eq!(f.get(10).unwrap().type_name, "REPL");
    assert_positions_consistent(&f);
}

#[test]
fn remove_after_insert_at_keeps_other_positions() {
    let mut f = file_with(4);
    f.insert_at(1, ent(10)).unwrap();
    f.remove(1).unwrap();
    assert_eq!(ids(&f), vec![10, 2, 3, 4]);
    assert_positions_consistent(&f);
    f.remove(10).unwrap();
    assert_eq!(ids(&f), vec![2, 3, 4]);
    assert_positions_consistent(&f);
}

#[test]
fn remove_then_insert_at_old_position_restores_file_exactly() {
    let before = file_with(6);

    for victim in 1..=6u64 {
        let mut f = before.clone();
        let position = f.position(victim).unwrap();
        let entity = f.remove(victim).unwrap();
        assert_eq!(f.position(victim), None);
        f.insert_at(position, entity).unwrap();
        assert_eq!(f, before, "restoring #{victim}");
        assert_eq!(f.position(victim), Some(position));
        assert_positions_consistent(&f);
    }
}

#[test]
fn remove_then_insert_at_restores_file_with_earlier_removals_and_header() {
    let mut f = StepFile::parse(
        b"ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
          #1=A(1);\n#2=B($,#1);\n#3=C('x');\n#4=D(.T.);\nENDSEC;\nEND-ISO-10303-21;\n",
    )
    .unwrap();
    f.remove(1).unwrap();
    let before = f.clone();
    let pos = f.position(3).unwrap();
    let entity = f.remove(3).unwrap();
    f.insert_at(pos, entity).unwrap();
    assert_eq!(f, before);
    f.insert_at(0, ent(1)).unwrap();
    assert_eq!(f.header(), before.header());
    assert_eq!(ids(&f), vec![1, 2, 3, 4]);
}

#[test]
fn position_before_and_after_replace_of_same_id() {
    let mut f = file_with(4);
    assert_eq!(f.position(3), Some(2));
    f.replace(Entity::new(3, "R", vec![])).unwrap();
    assert_eq!(f.position(3), Some(2));
    f.remove(3).unwrap();
    assert_eq!(f.position(3), None);
    f.insert_at(2, Entity::new(3, "R", vec![])).unwrap();
    assert_eq!(f.position(3), Some(2));
    assert_positions_consistent(&f);
}

#[test]
fn next_id_after_insert_at_large_id() {
    let mut f = file_with(2);
    f.insert_at(1, ent(1_000)).unwrap();
    assert_eq!(f.max_id(), 1_000);
    assert_eq!(f.next_id(), 1_001);
    assert_eq!(f.add("NEW", vec![]), 1_001);
    assert_positions_consistent(&f);
}

#[test]
fn next_id_survives_removal_after_insert_at() {
    let mut f = StepFile::new("IFC4");
    f.insert_at(0, ent(40)).unwrap();
    f.remove(40).unwrap();
    assert_eq!(f.max_id(), 0);
    assert_eq!(f.next_id(), 41);
    f.insert_at(0, ent(3)).unwrap();
    assert_eq!(f.next_id(), 41);
}

#[test]
fn insert_at_max_entity_id_is_accepted() {
    let mut f = file_with(1);
    f.insert_at(0, ent(MAX_ENTITY_ID)).unwrap();
    assert_eq!(ids(&f), vec![MAX_ENTITY_ID, 1]);
    assert_eq!(f.next_id(), MAX_ENTITY_ID + 1);
    // `add` never goes past MAX_ENTITY_ID: it takes the lowest free id (contract v0.3.4).
    assert_eq!(f.add("NEXT", vec![]), 2);
}

#[test]
fn insert_at_beyond_max_entity_id_is_a_parse_error() {
    let mut f = file_with(1);
    for id in [MAX_ENTITY_ID + 1, EntityId::MAX] {
        assert!(
            matches!(
                f.insert_at(0, ent(id)),
                Err(StepError::Parse { line: 0, .. })
            ),
            "#{id}"
        );
    }
    assert_eq!(ids(&f), vec![1]);
}

#[test]
fn insert_at_keeps_lookups_and_type_queries_working() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(1, "IFCWALL", vec![])).unwrap();
    f.insert(Entity::new(3, "IFCSLAB", vec![])).unwrap();
    f.insert_at(1, Entity::new(2, "ifcwall", vec![])).unwrap();
    assert!(f.contains(2));
    assert_eq!(f.get(2).unwrap().type_name, "IFCWALL");
    let walls: Vec<EntityId> = f.of_type("IFCWALL").iter().map(|e| e.id).collect();
    assert_eq!(walls, vec![1, 2]);
    let inverse = {
        let mut g = StepFile::new("IFC4");
        g.insert_at(0, Entity::new(2, "A", vec![Value::Ref(9)]))
            .unwrap();
        g.inverse_refs()
    };
    assert_eq!(inverse.get(&9), Some(&vec![2]));
}

#[test]
fn insert_at_round_trips_through_write_and_parse() {
    let mut f = StepFile::new("IFC4");
    f.insert(Entity::new(5, "A", vec![Value::Ref(7)])).unwrap();
    f.insert(Entity::new(7, "B", vec![Value::String("x".into())]))
        .unwrap();
    f.insert_at(1, Entity::new(6, "C", vec![Value::Null]))
        .unwrap();
    f.insert_at(0, Entity::new(1, "D", vec![Value::Enum("T".into())]))
        .unwrap();
    let text = f.to_step_string();
    let back = StepFile::parse(text.as_bytes()).unwrap();
    assert_eq!(back, f);
    assert_eq!(ids(&back), vec![1, 5, 6, 7]);
}

/// Small deterministic PRNG (xorshift64) so the test needs no dependencies.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_remove_and_insert_at_sequences_match_vec_model() {
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut file = StepFile::new("IFC4");
        let mut model: Vec<EntityId> = Vec::new();
        let mut next: EntityId = 1;
        let mut ever_max: EntityId = 0;

        for _ in 0..300 {
            let op = rng.below(3);
            if op == 0 && !model.is_empty() {
                // Remove a random live entity, then put it back at its old position.
                let k = rng.below(model.len());
                let id = model.remove(k);
                let entity = file.remove(id).unwrap();
                assert_eq!(file.position(id), None);
                file.insert_at(k, entity).unwrap();
                model.insert(k, id);
            } else if op == 1 && !model.is_empty() {
                // Remove without restoring.
                let k = rng.below(model.len());
                let id = model.remove(k);
                assert!(file.remove(id).is_some());
            } else {
                // Insert a fresh id at a random position, possibly past the end.
                let id = next;
                next += 1 + rng.below(3) as EntityId;
                let pos = rng.below(model.len() + 3);
                file.insert_at(pos, ent(id)).unwrap();
                model.insert(pos.min(model.len()), id);
                ever_max = ever_max.max(id);
            }

            assert_eq!(ids(&file), model, "seed {seed}");
            assert_eq!(file.len(), model.len());
            assert_eq!(file.max_id(), model.iter().copied().max().unwrap_or(0));
            assert_eq!(file.next_id(), ever_max + 1, "seed {seed}");
            for (i, id) in model.iter().enumerate() {
                assert_eq!(file.position(*id), Some(i));
            }
        }
    }
}
