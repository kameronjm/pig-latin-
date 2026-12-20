//! Transaction journal: before- and after-images of every touched entity, the
//! changeset derived from them, and exact restoration of a file state.
//!
//! A transaction runs its ops on the live file. The first time an id is touched its
//! content is recorded. Ops never reorder surviving entities and new entities are
//! appended, so the positions of entities in the pre-transaction file follow from their
//! positions at removal (for removed entities) or at commit (for survivors).

use std::collections::BTreeSet;

use plumb_step::{Entity, EntityId, StepFile};
use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;

use crate::Changeset;

/// An entity's content and its `iter()` position in one file state.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub(crate) entity: Entity,
    pub(crate) position: usize,
}

/// The state of one touched id before and after a transaction.
#[derive(Debug, Clone)]
pub(crate) struct Image {
    pub(crate) id: EntityId,
    pub(crate) before: Option<Slot>,
    pub(crate) after: Option<Slot>,
    /// The pre-transaction entity was removed in this transaction. Its id may be reused by a
    /// later entity of the same transaction (a fallback id); that entity is not the original.
    pub(crate) removed: bool,
}

/// The journal of a transaction that is still running.
#[derive(Default)]
pub(crate) struct Tx {
    images: Vec<Image>,
    index: FxHashMap<EntityId, usize>,
    /// Pre-transaction positions of the entities removed so far.
    removed: BTreeSet<usize>,
}

impl Tx {
    /// Journals `id` before its first change. Later calls for the same id do nothing.
    ///
    /// The before-slot of an existing entity carries a placeholder position: it is set when
    /// the entity is removed ([`Tx::remove_all`]) or when the transaction is sealed.
    pub(crate) fn touch(&mut self, file: &StepFile, id: EntityId) {
        if self.index.contains_key(&id) {
            return;
        }
        let before = file.get(id).map(|entity| Slot {
            entity: entity.clone(),
            position: 0,
        });
        self.index.insert(id, self.images.len());
        self.images.push(Image {
            id,
            before,
            after: None,
            removed: false,
        });
    }

    /// The images journaled so far.
    pub(crate) fn images(&self) -> &[Image] {
        &self.images
    }

    /// Removes `ids` from the file and journals them. Their pre-transaction positions are
    /// computed from one pass over the file, before any of them is removed.
    pub(crate) fn remove_all(&mut self, file: &mut StepFile, ids: &[EntityId]) {
        for &id in ids {
            self.touch(file, id);
        }
        let mut wanted: FxHashSet<EntityId> = FxHashSet::default();
        for &id in ids {
            let existed = self.index.get(&id).is_some_and(|&slot| {
                let image = &self.images[slot];
                image.before.is_some() && !image.removed
            });
            if existed && file.contains(id) {
                wanted.insert(id);
            }
        }
        let mut live: FxHashMap<EntityId, usize> = FxHashMap::default();
        if !wanted.is_empty() {
            for (position, entity) in file.iter().enumerate() {
                if wanted.contains(&entity.id) {
                    live.insert(entity.id, position);
                    if live.len() == wanted.len() {
                        break;
                    }
                }
            }
        }
        // Positions are computed against the removals made so far, then recorded.
        let mut origins = Vec::with_capacity(live.len());
        for (&id, &position) in &live {
            origins.push((id, original_position(position, &self.removed)));
        }
        for (id, origin) in origins {
            self.removed.insert(origin);
            if let Some(&slot) = self.index.get(&id) {
                let image = &mut self.images[slot];
                image.removed = true;
                if let Some(before) = image.before.as_mut() {
                    before.position = origin;
                }
            }
        }
        for &id in ids {
            file.remove(id);
        }
    }

    /// Completes the transaction against the final file state: records the after-images
    /// with their iter() positions, and the before-positions of the surviving entities.
    pub(crate) fn seal(mut self, file: &StepFile) -> Vec<Image> {
        let mut pending = self
            .images
            .iter()
            .filter(|image| file.contains(image.id))
            .count();
        if pending > 0 {
            for (position, entity) in file.iter().enumerate() {
                if let Some(&slot) = self.index.get(&entity.id) {
                    self.images[slot].after = Some(Slot {
                        entity: entity.clone(),
                        position,
                    });
                    pending -= 1;
                    if pending == 0 {
                        break;
                    }
                }
            }
        }
        // A survivor's final position is its original position minus the removed entities before it.
        // A removed original keeps the position it was removed from.
        for image in &mut self.images {
            if image.removed {
                continue;
            }
            if let (Some(before), Some(after)) = (image.before.as_mut(), image.after.as_ref()) {
                before.position = original_position(after.position, &self.removed);
            }
        }
        self.images
    }
}

/// The pre-transaction position of an entity whose current position is `live`, given the
/// pre-transaction positions of the entities removed since (`removed`, ascending).
fn original_position(live: usize, removed: &BTreeSet<usize>) -> usize {
    let mut origin = live;
    for &gone in removed {
        if gone <= origin {
            origin += 1;
        }
    }
    origin
}

/// The changeset between the before- and after-images of a transaction.
pub(crate) fn changeset(images: &[Image]) -> Changeset {
    let mut changes = Changeset::default();
    for image in images {
        match (&image.before, &image.after) {
            (None, Some(_)) => changes.added.push(image.id),
            (Some(_), None) => changes.removed.push(image.id),
            (Some(before), Some(after)) if before.entity != after.entity => {
                changes.modified.push(image.id)
            }
            _ => {}
        }
    }
    changes.added.sort_unstable();
    changes.modified.sort_unstable();
    changes.removed.sort_unstable();
    changes
}

/// The slot of `image` in the target state: after (`to_after`) or before.
fn target(image: &Image, to_after: bool) -> Option<&Slot> {
    if to_after {
        image.after.as_ref()
    } else {
        image.before.as_ref()
    }
}

/// Moves `file` to the state of the images' after-slots (`to_after`) or before-slots.
///
/// Only touched ids differ between the current state and the target, so:
/// (a) ids absent from the target are removed; (b) ids present in both are replaced
/// in place; (c) ids present only in the target are inserted at their target
/// positions in ascending order. Each id present in the target before step (c) has
/// its position in the target among the already-present ones, so each insertion
/// lands exactly where the target has it.
pub(crate) fn restore(file: &mut StepFile, images: &[Image], to_after: bool) {
    for image in images {
        if target(image, to_after).is_none() {
            file.remove(image.id);
        }
    }
    // A removed original whose id was reused holds the wrong entity at the wrong position:
    // take it out so that it is inserted at its target position below.
    for image in images {
        if image.removed && target(image, to_after).is_some() {
            file.remove(image.id);
        }
    }
    for image in images {
        if let Some(slot) = target(image, to_after) {
            if file.contains(image.id) {
                file.replace(slot.entity.clone());
            }
        }
    }
    let mut missing: Vec<&Slot> = images
        .iter()
        .filter_map(|image| target(image, to_after))
        .filter(|slot| !file.contains(slot.entity.id))
        .collect();
    missing.sort_by_key(|slot| slot.position);
    for slot in missing {
        // Cannot fail: the id is absent and never 0 (touched ids are data entities).
        let _ = file.insert_at(slot.position, slot.entity.clone());
    }
}
