//! Who refers to whom while a transaction runs (v0.5.0). A delete asks this index instead of
//! reading the whole file, so a thousand deletes in one batch cost little more than one.

use plumb_step::{Entity, EntityId, StepFile};
use rustc_hash::FxHashMap;

/// Built from the file once and told of every change that adds references. So it never misses a
/// holder, but it can name one that no longer refers to the entity, or that is gone: the methods
/// ask the file and leave those out.
pub(crate) struct Holders {
    /// Entity -> those that refer to it. An id can occur more than once.
    all: FxHashMap<EntityId, Vec<EntityId>>,
    /// Item -> the styled items that colour it (their argument 0).
    styled: FxHashMap<EntityId, Vec<EntityId>>,
}

impl Holders {
    /// The index of the file as it is now.
    pub(crate) fn of(file: &StepFile) -> Holders {
        let mut holders = Holders {
            all: FxHashMap::default(),
            styled: FxHashMap::default(),
        };
        for entity in file.iter() {
            holders.note(entity);
        }
        holders
    }

    /// Adds the references of an entity that is new or has changed.
    pub(crate) fn note(&mut self, entity: &Entity) {
        for target in entity.refs() {
            let list = self.all.entry(target).or_default();
            if list.last() != Some(&entity.id) {
                list.push(entity.id);
            }
        }
        if let Some(item) = styled_item(entity) {
            self.styled.entry(item).or_default().push(entity.id);
        }
    }

    /// The entities that refer to `id`, directly or inside a list.
    pub(crate) fn holding<'a>(
        &'a self,
        file: &'a StepFile,
        id: EntityId,
    ) -> impl Iterator<Item = &'a Entity> + 'a {
        listed(&self.all, file, id).filter(move |entity| entity.refs().contains(&id))
    }

    /// The styled items that colour the item `id`.
    pub(crate) fn styling<'a>(
        &'a self,
        file: &'a StepFile,
        id: EntityId,
    ) -> impl Iterator<Item = &'a Entity> + 'a {
        listed(&self.styled, file, id).filter(move |entity| styled_item(entity) == Some(id))
    }
}

/// The item that a styled item colours; `None` for any other entity.
fn styled_item(entity: &Entity) -> Option<EntityId> {
    entity
        .is("IFCSTYLEDITEM")
        .then(|| entity.ref_at(0))
        .flatten()
}

/// The entities that `map` lists for `id` and that the file still has.
fn listed<'a>(
    map: &'a FxHashMap<EntityId, Vec<EntityId>>,
    file: &'a StepFile,
    id: EntityId,
) -> impl Iterator<Item = &'a Entity> + 'a {
    map.get(&id)
        .into_iter()
        .flatten()
        .filter_map(|&holder| file.get(holder))
}
