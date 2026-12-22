//! Edit operations. Each op journals the ids it touches and then changes the live file.
//! Ops validate everything they can before they change anything; a failing batch is
//! rolled back by the editor from the journal.

use plumb_ifc::{canonical_type_name, is_product_type, starts_with_text, type_matches};
use plumb_step::{Entity, EntityId, StepFile, Value, MAX_ENTITY_ID};
use rustc_hash::FxHashSet;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::holders::Holders;
use crate::journal::{self, Tx};
use crate::{EditError, EditOp, PropertyValue};

/// Runs ops against a file while journaling them.
pub(crate) struct Work<'a> {
    file: &'a mut StepFile,
    tx: Tx,
    counter: u64,
    /// Who refers to whom, from the first delete of the transaction on.
    holders: Option<Holders>,
    /// What the deletes of the transaction have removed so far (v0.5.0).
    gone: FxHashSet<EntityId>,
}

impl<'a> Work<'a> {
    pub(crate) fn new(file: &'a mut StepFile, counter: u64) -> Work<'a> {
        Work {
            file,
            tx: Tx::default(),
            counter,
            holders: None,
            gone: FxHashSet::default(),
        }
    }

    /// The journal and the GlobalId counter after the ops ran.
    pub(crate) fn into_parts(self) -> (Tx, u64) {
        (self.tx, self.counter)
    }

    /// Restores the file to its state before this work began.
    pub(crate) fn rollback(&mut self) {
        journal::restore(&mut *self.file, self.tx.images(), false);
    }

    pub(crate) fn apply(&mut self, op: &EditOp) -> Result<(), EditError> {
        match op {
            EditOp::SetName { id, value } => self.set_text(*id, 2, value.as_deref()),
            EditOp::SetDescription { id, value } => self.set_text(*id, 3, value.as_deref()),
            EditOp::SetObjectType { id, value } => {
                self.set_typed_text(*id, 4, value.as_deref(), "object type", has_object_type)
            }
            EditOp::SetTag { id, value } => {
                self.set_typed_text(*id, 7, value.as_deref(), "tag", has_tag)
            }
            EditOp::Move { id, delta } => self.move_product(*id, *delta),
            EditOp::SetProperty {
                id,
                pset,
                name,
                value,
            } => self.set_property(*id, pset, name, value),
            EditOp::RemoveProperty { id, pset, name } => self.remove_property(*id, pset, name),
            EditOp::Delete { id } => self.delete(*id),
        }
    }

    fn touch(&mut self, id: EntityId) {
        self.tx.touch(&*self.file, id);
    }

    /// Tells the index of the references that `id` has now, because they may be new.
    fn note(&mut self, id: EntityId) {
        if let (Some(holders), Some(entity)) = (&mut self.holders, self.file.get(id)) {
            holders.note(entity);
        }
    }

    /// The id `StepFile::add` gives a new entity: `next_id()`, or the lowest free id once
    /// `next_id()` is beyond `MAX_ENTITY_ID` (or already taken).
    fn fresh_id(&self) -> Result<EntityId, EditError> {
        let next = self.file.next_id();
        if next <= MAX_ENTITY_ID && !self.file.contains(next) {
            return Ok(next);
        }
        (1..=MAX_ENTITY_ID)
            .find(|candidate| !self.file.contains(*candidate))
            .ok_or_else(|| EditError::Invalid("entity id space exhausted".to_string()))
    }

    /// Creates a new entity with the id `StepFile::add` would give it and returns that id.
    fn alloc(&mut self, mut entity: Entity) -> Result<EntityId, EditError> {
        let id = self.fresh_id()?;
        self.tx.touch(&*self.file, id);
        entity.id = id;
        self.file
            .insert(entity)
            .map_err(|err| EditError::Invalid(err.to_string()))?;
        self.note(id);
        Ok(id)
    }

    /// A GlobalId derived from the file state and the per-editor counter.
    fn new_global_id(&mut self) -> String {
        let seed = self.file.max_id().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (self.file.len() as u64).rotate_left(32)
            ^ self.counter.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        self.counter = self.counter.wrapping_add(1);
        plumb_ifc::new_global_id(seed)
    }

    /// Writes argument `index` of an existing entity.
    fn set_arg(&mut self, id: EntityId, index: usize, value: Value) -> Result<(), EditError> {
        check_arg(&*self.file, id, index)?;
        self.touch(id);
        if let Some(entity) = self.file.get_mut(id) {
            if let Some(slot) = entity.args.get_mut(index) {
                *slot = value;
            }
        }
        self.note(id);
        Ok(())
    }

    /// Edits the list in argument `index` of an existing entity; a null argument becomes an empty list.
    fn edit_list(
        &mut self,
        id: EntityId,
        index: usize,
        edit: impl FnOnce(&mut Vec<Value>) -> Result<(), EditError>,
    ) -> Result<(), EditError> {
        check_arg(&*self.file, id, index)?;
        self.touch(id);
        let Some(entity) = self.file.get_mut(id) else {
            return Err(EditError::NotFound(id));
        };
        let slot = &mut entity.args[index];
        if slot.is_null() {
            *slot = Value::List(Vec::new());
        } else if let Value::Table(table) = slot {
            *slot = Value::List(table.to_rows());
        }
        let result = match slot {
            Value::List(items) => edit(items),
            _ => Err(EditError::Invalid(format!(
                "entity #{id} argument {index} is not a list"
            ))),
        };
        self.note(id);
        result
    }

    fn set_text(
        &mut self,
        id: EntityId,
        index: usize,
        value: Option<&str>,
    ) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        check_arg(&*self.file, id, index)?;
        let value = value.map_or(Value::Null, |text| Value::String(text.to_string()));
        self.set_arg(id, index, value)
    }

    /// Writes a text argument of an entity only if `allowed` says its type has that argument
    /// (v0.5.0); the entity is checked first, and the type before the argument count.
    fn set_typed_text(
        &mut self,
        id: EntityId,
        index: usize,
        value: Option<&str>,
        what: &str,
        allowed: fn(&str) -> bool,
    ) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        let type_name = self
            .file
            .get(id)
            .map_or("", |entity| entity.type_name.as_str());
        if !allowed(type_name) {
            return Err(EditError::Invalid(format!(
                "#{id} is an {}, which has no {what}",
                canonical_type_name(type_name)
            )));
        }
        self.set_text(id, index, value)
    }

    fn move_product(&mut self, id: EntityId, delta: [f64; 3]) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        if delta.iter().any(|d| !d.is_finite()) {
            return Err(EditError::Invalid("delta must be finite".to_string()));
        }
        let chain = placement_chain(&*self.file, id)?;
        if delta[2] != 0.0 && (chain.two_d || chain.coords.len() < 3) {
            return Err(EditError::Invalid(format!(
                "entity #{id} has a 2D placement, so it can only move in the plane of that one; \
                 this move leads out of it"
            )));
        }
        if delta == [0.0; 3] {
            // (v0.4.2) A zero move changes nothing: no copy, no new entities, nothing journaled.
            return Ok(());
        }
        // A 2D location gets a 2-coordinate point, even when the old point had 3 (malformed: an
        // IFCAXIS2PLACEMENT2D needs a 2D location).
        let dims = if chain.two_d { 2 } else { chain.coords.len() };
        let moved: Vec<f64> = chain
            .coords
            .iter()
            .take(dims)
            .enumerate()
            .map(|(axis, coord)| coord + delta[axis])
            .collect();
        if moved.iter().any(|coord| !coord.is_finite()) {
            // (v0.5.0) Refused before anything changes, rather than written as 0.
            return Err(EditError::Invalid(format!(
                "moving #{id} by {delta:?} goes beyond the range of numbers"
            )));
        }
        let shared = self.file.iter().any(|entity| {
            entity.id != id
                && entity.args.get(5).and_then(Value::as_ref_id) == Some(chain.placement)
        });
        let placement = if shared {
            self.own_placement(id, chain.placement)?
        } else {
            chain.placement
        };
        let coords: Vec<Value> = moved.into_iter().map(Value::Real).collect();
        let point = self.alloc(Entity::new(
            0,
            "IFCCARTESIANPOINT",
            vec![Value::List(coords)],
        ))?;
        let mut axis_args = chain.axis_args;
        if let Some(first) = axis_args.first_mut() {
            *first = Value::Ref(point);
        }
        let axis = self.alloc(Entity::new(0, &chain.axis_type, axis_args))?;
        self.set_arg(placement, 1, Value::Ref(axis))
    }

    /// Copy-on-write for a move: gives a product a placement of its own when `placement` is also
    /// the one of a product that does not belong to it, and returns the one to change. What belongs
    /// to the product (v0.5.0) follows it, if it is placed by the same placement or relative to it;
    /// placements that other products use are copied for that, and stay as they were.
    fn own_placement(&mut self, id: EntityId, placement: EntityId) -> Result<EntityId, EditError> {
        let own = with_belongings(&*self.file, id);
        let mut others: BTreeSet<EntityId> = BTreeSet::new();
        // The placements between the shared one and those of the belongings, from the top down.
        let mut mine: Vec<EntityId> = vec![placement];
        for product in self.file.iter() {
            let Some(first) = product.ref_at(5) else {
                continue;
            };
            let chain = placements_from(&*self.file, first);
            if !own.contains(&product.id) {
                others.extend(chain);
            } else if let Some(end) = chain.iter().position(|&p| p == placement) {
                for &p in chain[..end].iter().rev() {
                    if !mine.contains(&p) {
                        mine.push(p);
                    }
                }
            }
        }
        if !others.contains(&placement) {
            return Ok(placement);
        }
        let mut now: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for old in mine {
            let mut args = self
                .file
                .get(old)
                .map(|e| e.args.clone())
                .unwrap_or_default();
            let parent = args.first().and_then(Value::as_ref_id);
            let moved = parent.and_then(|parent| now.get(&parent)).copied();
            if let (Some(moved), Some(first)) = (moved, args.first_mut()) {
                *first = Value::Ref(moved);
            }
            let new = if others.contains(&old) {
                self.alloc(Entity::new(0, "IFCLOCALPLACEMENT", args))?
            } else {
                if let Some(moved) = moved {
                    self.set_arg(old, 0, Value::Ref(moved))?;
                }
                old
            };
            now.insert(old, new);
        }
        for product in own {
            let old = self.file.get(product).and_then(|e| e.ref_at(5));
            if let Some((old, &new)) = old.and_then(|old| Some((old, now.get(&old)?))) {
                if new != old {
                    self.set_arg(product, 5, Value::Ref(new))?;
                }
            }
        }
        Ok(now.get(&placement).copied().unwrap_or(placement))
    }

    fn set_property(
        &mut self,
        id: EntityId,
        pset: &str,
        name: &str,
        value: &PropertyValue,
    ) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        if let PropertyValue::Real(x) = value {
            if !x.is_finite() {
                return Err(EditError::Invalid("real values must be finite".to_string()));
            }
        }
        let Some((rel, _)) = find_pset_relation(&*self.file, id, pset) else {
            return self.create_property_set(id, pset, name, value);
        };
        let set = self.privatize(rel, id)?;
        match find_property(&*self.file, set, name, true) {
            Some((index, prop)) => {
                let old = self
                    .file
                    .get(prop)
                    .and_then(|entity| entity.arg(2))
                    .cloned();
                let encoded = encode_value(old.as_ref(), value);
                if self.is_shared(prop, set) {
                    let mut copy = self
                        .file
                        .get(prop)
                        .cloned()
                        .ok_or(EditError::NotFound(prop))?;
                    pad_args(&mut copy.args, 3);
                    copy.args[2] = encoded;
                    let new_prop = self.alloc(copy)?;
                    self.edit_list(set, 4, |items| put(items, index, Value::Ref(new_prop)))
                } else {
                    self.set_arg(prop, 2, encoded)
                }
            }
            None => {
                let prop = self.alloc(single_value(name, value))?;
                self.edit_list(set, 4, |items| {
                    items.push(Value::Ref(prop));
                    Ok(())
                })
            }
        }
    }

    /// Creates the property set and relationship for a first property of `pset` on `id`.
    fn create_property_set(
        &mut self,
        id: EntityId,
        pset: &str,
        name: &str,
        value: &PropertyValue,
    ) -> Result<(), EditError> {
        let owner = self
            .file
            .get(id)
            .and_then(|entity| entity.arg(1))
            .cloned()
            .unwrap_or(Value::Null);
        let prop = self.alloc(single_value(name, value))?;
        let set_gid = self.new_global_id();
        let set = self.alloc(Entity::new(
            0,
            "IFCPROPERTYSET",
            vec![
                Value::String(set_gid),
                owner.clone(),
                Value::String(pset.to_string()),
                Value::Null,
                Value::List(vec![Value::Ref(prop)]),
            ],
        ))?;
        let rel_gid = self.new_global_id();
        self.alloc(Entity::new(
            0,
            "IFCRELDEFINESBYPROPERTIES",
            vec![
                Value::String(rel_gid),
                owner,
                Value::Null,
                Value::Null,
                Value::List(vec![Value::Ref(id)]),
                Value::Ref(set),
            ],
        ))?;
        Ok(())
    }

    fn remove_property(&mut self, id: EntityId, pset: &str, name: &str) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        let Some((rel, set)) = find_pset_relation(&*self.file, id, pset) else {
            return Err(EditError::Invalid(format!(
                "entity #{id} has no property set '{pset}'"
            )));
        };
        if find_property(&*self.file, set, name, false).is_none() {
            return Err(EditError::Invalid(format!(
                "property set '{pset}' of #{id} has no property '{name}'"
            )));
        }
        let set = self.privatize(rel, id)?;
        let Some((index, _)) = find_property(&*self.file, set, name, false) else {
            return Err(EditError::Invalid(format!(
                "property set '{pset}' of #{id} has no property '{name}'"
            )));
        };
        self.edit_list(set, 4, |items| {
            if index < items.len() {
                items.remove(index);
            }
            Ok(())
        })
    }

    /// True if another entity than `owner` refers to `target`.
    fn is_shared(&self, target: EntityId, owner: EntityId) -> bool {
        self.file
            .iter()
            .any(|entity| entity.id != owner && entity_refers(entity, &|r: EntityId| r == target))
    }

    /// Makes the property set `set` of relationship `rel` private to `element` when it is
    /// shared, copying the set and its properties. Returns the set to write.
    fn privatize(&mut self, rel: EntityId, element: EntityId) -> Result<EntityId, EditError> {
        let file = &*self.file;
        let relation = file.get(rel).ok_or(EditError::NotFound(rel))?;
        let set = relation
            .ref_at(5)
            .ok_or_else(|| EditError::Invalid(format!("relationship #{rel} has no set")))?;
        let others_in_relation = relation.list_at(4).is_some_and(|items| {
            items
                .iter()
                .any(|item| matches!(item.as_ref_id(), Some(other) if other != element))
        });
        let shared_set = file
            .iter()
            .any(|entity| entity.id != rel && entity_refers(entity, &|r: EntityId| r == set));
        if !others_in_relation && !shared_set {
            return Ok(set);
        }

        let owner = relation.arg(1).cloned().unwrap_or(Value::Null);
        let relation_items: Vec<Value> = relation
            .list_at(4)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.as_ref_id() != Some(element))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let set_entity = file.get(set).ok_or(EditError::NotFound(set))?;
        let mut set_args = set_entity.args.clone();
        pad_args(&mut set_args, 5);
        let props: Vec<Value> = set_entity
            .arg(4)
            .and_then(Value::items)
            .map(Cow::into_owned)
            .unwrap_or_default();
        let copies: Vec<Option<Entity>> = props
            .iter()
            .map(|prop| prop.as_ref_id().and_then(|pid| file.get(pid)).cloned())
            .collect();

        let set_gid = self.new_global_id();
        let mut new_props = Vec::with_capacity(props.len());
        for (prop, copy) in props.into_iter().zip(copies) {
            match copy {
                Some(entity) => new_props.push(Value::Ref(self.alloc(entity)?)),
                None => new_props.push(prop),
            }
        }
        set_args[0] = Value::String(set_gid);
        set_args[4] = Value::List(new_props);
        let new_set = self.alloc(Entity::new(0, "IFCPROPERTYSET", set_args))?;

        if others_in_relation {
            self.set_arg(rel, 4, Value::List(relation_items))?;
            let rel_gid = self.new_global_id();
            self.alloc(Entity::new(
                0,
                "IFCRELDEFINESBYPROPERTIES",
                vec![
                    Value::String(rel_gid),
                    owner,
                    Value::Null,
                    Value::Null,
                    Value::List(vec![Value::Ref(element)]),
                    Value::Ref(new_set),
                ],
            ))?;
        } else {
            self.set_arg(rel, 5, Value::Ref(new_set))?;
        }
        Ok(new_set)
    }

    /// Deletes `id` and cleans up every reference to it, cascading through relationships. Then
    /// removes what only the deleted product used (v0.5.0): see [`orphans`]. Nothing is removed
    /// from the file until the end, so the whole delete reaches the journal in one `remove_all`.
    fn delete(&mut self, id: EntityId) -> Result<(), EditError> {
        if self.gone.contains(&id) && self.file.get(id).is_none() {
            // (v0.5.0) It went with an earlier delete of the same list, as an opening does with its
            // wall: what the list asks for is done.
            return Ok(());
        }
        check_rooted(&*self.file, id)?;
        if self
            .file
            .get(id)
            .is_some_and(|entity| entity.is("IFCPROJECT"))
        {
            // (v0.5.0) Every IFC file needs its project.
            return Err(EditError::Invalid(format!(
                "#{id} is the IfcProject, which every IFC file needs"
            )));
        }
        let holders = match self.holders.take() {
            Some(holders) => holders,
            None => Holders::of(&*self.file),
        };
        let gone = self.delete_with(&holders, id);
        self.holders = Some(holders);
        let gone = gone?;
        self.tx.remove_all(&mut *self.file, &gone);
        self.gone.extend(gone);
        Ok(())
    }

    /// Removes every reference to `id` and to what goes with it, and returns all of them, sorted.
    fn delete_with(&mut self, holders: &Holders, id: EntityId) -> Result<Vec<EntityId>, EditError> {
        let mut first = vec![id];
        first.extend(openings_of(&*self.file, holders, id));
        let mut gone: FxHashSet<EntityId> = first.iter().copied().collect();
        let mut seeds: Vec<EntityId> = first
            .iter()
            .flat_map(|&deleted| own_parts(&*self.file, deleted))
            .collect();
        let mut going = first;
        while !going.is_empty() {
            self.cascade(holders, &mut gone, going, &mut seeds)?;
            // What goes now can free something else, as a layer that is left empty its styles.
            going = orphans(&*self.file, holders, &gone, &seeds);
            gone.extend(going.iter().copied());
            seeds.clear();
        }
        let mut ids: Vec<EntityId> = gone.into_iter().collect();
        ids.sort_unstable();
        Ok(ids)
    }

    /// Removes the references to the ids in `gone` from their holders, one wave at a time.
    /// `frontier` holds the ids that went in the last wave; they are in `gone` already. A holder
    /// that must go too joins `gone` and the next wave. The file itself is not changed here, only
    /// the holders; the caller removes `gone`. What the removed holders referred to and may now be
    /// unused is added to `freed` (v0.5.0): see [`own_parts`].
    fn cascade(
        &mut self,
        holders: &Holders,
        gone: &mut FxHashSet<EntityId>,
        mut frontier: Vec<EntityId>,
        freed: &mut Vec<EntityId>,
    ) -> Result<(), EditError> {
        while !frontier.is_empty() {
            let mut touched: Vec<EntityId> = frontier
                .iter()
                .flat_map(|&id| holders.holding(&*self.file, id))
                .map(|entity| entity.id)
                .filter(|holder| !gone.contains(holder))
                .collect();
            touched.sort_unstable();
            touched.dedup();
            let mut next = Vec::new();
            for holder in touched {
                let parts = own_parts(&*self.file, holder);
                if self.strip_references(holder, gone)? {
                    freed.extend(parts);
                    gone.insert(holder);
                    next.push(holder);
                }
            }
            frontier = next;
        }
        Ok(())
    }

    /// Removes references to deleted ids from `holder`. Returns true if `holder` must now be
    /// deleted too: a relationship that referred to a deleted id directly or whose list became
    /// empty, or (v0.5.0) a styled item whose item (argument 0) is gone, or a presentation layer
    /// that has nothing left, since IFC does not allow an empty one.
    fn strip_references(
        &mut self,
        holder: EntityId,
        dead: &FxHashSet<EntityId>,
    ) -> Result<bool, EditError> {
        let entity = self.file.get(holder).ok_or(EditError::NotFound(holder))?;
        let is_relationship = entity.type_name.starts_with("IFCREL");
        let is_layer = is_layer(entity);
        let item_gone =
            entity.is("IFCSTYLEDITEM") && entity.arg(0).is_some_and(|item| is_dead_ref(item, dead));
        let mut args = entity.args.clone();
        let mut extra = entity.extra_parts.clone();
        let mut changed = false;
        let mut direct = false;
        let mut emptied = false;
        for value in args
            .iter_mut()
            .chain(extra.iter_mut().flat_map(|(_, values)| values.iter_mut()))
        {
            if is_dead_ref(value, dead) {
                *value = Value::Null;
                changed = true;
                direct = true;
            } else if let Some(items) = list_items_mut(value) {
                if strip_list(items, dead) {
                    changed = true;
                    emptied |= items.is_empty();
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        self.touch(holder);
        if let Some(entity) = self.file.get_mut(holder) {
            entity.args = args;
            entity.extra_parts = extra;
        }
        Ok((is_relationship && (direct || emptied)) || (is_layer && emptied) || item_gone)
    }
}

/// What an entity refers to that is of no use without it, unless something else uses it too: the
/// first candidates for removal when the entity goes (v0.5.0). For a product they are its
/// placement (argument 5) and its representation (argument 6); for a type object its property
/// sets (argument 5) and its shapes (argument 6); for a relationship the property set, the use of
/// a material, or the connection geometry that it gives to its elements; for a layer its styles
/// (argument 7); for a property set and for a styled item everything.
fn own_parts(file: &StepFile, id: EntityId) -> Vec<EntityId> {
    let Some(entity) = file.get(id) else {
        return Vec::new();
    };
    if is_product_type(&entity.type_name) {
        [entity.ref_at(5), entity.ref_at(6)]
            .into_iter()
            .flatten()
            .collect()
    } else if is_type_object(&entity.type_name) {
        listed(entity, 5).chain(listed(entity, 6)).collect()
    } else if entity.is("IFCPRESENTATIONLAYERWITHSTYLE") {
        listed(entity, 7).collect()
    } else if is_property_set(entity) || entity.is("IFCSTYLEDITEM") {
        entity.refs()
    } else if entity.type_name.starts_with("IFCREL") {
        let mut parts = entity.refs();
        parts.retain(|&part| {
            file.get(part).is_some_and(|part| {
                is_property_set(part)
                    || is_material_usage(part)
                    || part.type_name.starts_with("IFCCONNECTION")
            })
        });
        parts
    } else {
        Vec::new()
    }
}

/// The references in the list at argument `index`.
fn listed(entity: &Entity, index: usize) -> impl Iterator<Item = EntityId> + '_ {
    let items = entity.list_at(index).unwrap_or_default();
    items.iter().filter_map(Value::as_ref_id)
}

/// The openings of a deleted element: IFC has no opening without the element that it voids
/// (v0.5.0). An opening that another element is voided by as well stays.
fn openings_of(file: &StepFile, holders: &Holders, id: EntityId) -> Vec<EntityId> {
    // The element (argument 4) and the opening (argument 5) of the relationships that hold `of`.
    let voids = |of: EntityId| {
        holders
            .holding(file, of)
            .filter(|entity| entity.is("IFCRELVOIDSELEMENT"))
            .map(|entity| (entity.ref_at(4), entity.ref_at(5)))
    };
    let mut openings: Vec<EntityId> = voids(id)
        .filter(|&(element, _)| element == Some(id))
        .filter_map(|(_, opening)| opening)
        .filter(|&opening| {
            opening != id
                && voids(opening).all(|(element, of)| of != Some(opening) || element == Some(id))
        })
        .collect();
    openings.sort_unstable();
    openings.dedup();
    openings
}

/// The entities that only a deleted product used (v0.5.0), sorted ascending.
///
/// `gone` are the entities that the delete removes; they are treated as absent. Candidates are
/// the removable entities reachable from `seeds`. A candidate stays if an entity that is not a
/// candidate refers to it, directly or through a candidate that stays; so a loop of unused
/// entities goes, and a placement that another placement is relative to stays. Presentation
/// layers keep nothing: their entries for removed entities are stripped by the cascade. A styled
/// item is a candidate when its item is, and stays only through its item.
fn orphans(
    file: &StepFile,
    holders: &Holders,
    gone: &FxHashSet<EntityId>,
    seeds: &[EntityId],
) -> Vec<EntityId> {
    let candidates = candidates(file, holders, gone, seeds);
    let kept = kept(file, holders, gone, &candidates);
    let mut unused: Vec<EntityId> = candidates
        .into_iter()
        .filter(|id| !kept.contains(id))
        .collect();
    unused.sort_unstable();
    unused
}

/// The removable entities reachable from `seeds`, through references and through styled items.
fn candidates(
    file: &StepFile,
    holders: &Holders,
    gone: &FxHashSet<EntityId>,
    seeds: &[EntityId],
) -> FxHashSet<EntityId> {
    let mut found = FxHashSet::default();
    let mut stack = seeds.to_vec();
    while let Some(id) = stack.pop() {
        let Some(entity) = file.get(id) else {
            continue;
        };
        if gone.contains(&id) || is_protected(entity) || !found.insert(id) {
            continue;
        }
        stack.extend(entity.refs());
        stack.extend(holders.styling(file, id).map(|styled| styled.id));
    }
    found
}

/// The candidates that something keeps: what an entity outside the candidates (and not gone)
/// refers to, transitively. A candidate styled item is kept only through its item (a styled
/// item keeps nothing by itself, its item keeps it).
fn kept(
    file: &StepFile,
    holders: &Holders,
    gone: &FxHashSet<EntityId>,
    candidates: &FxHashSet<EntityId>,
) -> FxHashSet<EntityId> {
    let mut kept = FxHashSet::default();
    let mut stack: Vec<EntityId> = candidates
        .iter()
        .copied()
        .filter(|&id| {
            // A layer keeps its styles, but not what is on it.
            let keeps = |holder: &Entity| !is_layer(holder) || listed(holder, 7).any(|s| s == id);
            holders.holding(file, id).any(|holder| {
                !candidates.contains(&holder.id) && !gone.contains(&holder.id) && keeps(holder)
            })
        })
        .collect();
    while let Some(id) = stack.pop() {
        if !kept.insert(id) {
            continue;
        }
        if let Some(entity) = file.get(id) {
            stack.extend(entity.refs().into_iter().filter(|r| candidates.contains(r)));
        }
        stack.extend(
            holders
                .styling(file, id)
                .map(|styled| styled.id)
                .filter(|styled| candidates.contains(styled)),
        );
    }
    kept
}

/// Entities that orphan removal never touches (v0.5.0): an entity with a GlobalId that is no
/// property set, the project's contexts, units and owner histories, and materials, which are the
/// project's library.
fn is_protected(entity: &Entity) -> bool {
    const PROJECT_LEVEL: [&str; 5] = [
        "IFCPROJECT",
        "IFCUNITASSIGNMENT",
        "IFCOWNERHISTORY",
        "IFCGEOMETRICREPRESENTATIONCONTEXT",
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
    ];
    PROJECT_LEVEL.iter().any(|name| entity.is(name))
        || (entity.type_name.starts_with("IFCMATERIAL") && !is_material_usage(entity))
        || (has_global_id(entity) && !is_property_set(entity))
}

/// Property sets and quantity sets: they have a GlobalId, but only describe what has them.
fn is_property_set(entity: &Entity) -> bool {
    entity.is("IFCPROPERTYSET") || entity.is("IFCELEMENTQUANTITY")
}

/// How one element uses a set of material layers or profiles. IFC allows no usage without one.
fn is_material_usage(entity: &Entity) -> bool {
    entity.is("IFCMATERIALLAYERSETUSAGE")
        || entity.is("IFCMATERIALPROFILESETUSAGE")
        || entity.is("IFCMATERIALPROFILESETUSAGETAPERING")
}

/// True if the entity is rooted: its type can have a GlobalId and argument 0 is one.
fn has_global_id(entity: &Entity) -> bool {
    !starts_with_text(&entity.type_name)
        && entity
            .str_at(0)
            .is_some_and(|text| plumb_ifc::global_id_to_u128(text).is_some())
}

/// Presentation layer assignments, which refer to items without keeping them (v0.5.0).
fn is_layer(entity: &Entity) -> bool {
    entity.is("IFCPRESENTATIONLAYERASSIGNMENT") || entity.is("IFCPRESENTATIONLAYERWITHSTYLE")
}

/// The parts of a product's placement that a move rewrites.
struct PlacementChain {
    placement: EntityId,
    axis_type: String,
    axis_args: Vec<Value>,
    two_d: bool,
    coords: Vec<f64>,
}

fn placement_chain(file: &StepFile, id: EntityId) -> Result<PlacementChain, EditError> {
    let no_placement = || EditError::NoPlacement(id);
    let product = file.get(id).ok_or(EditError::NotFound(id))?;
    let placement_id = product.ref_at(5).ok_or_else(no_placement)?;
    let placement = file
        .get(placement_id)
        .filter(|entity| entity.is("IFCLOCALPLACEMENT"))
        .ok_or_else(no_placement)?;
    let axis_id = placement.ref_at(1).ok_or_else(no_placement)?;
    let axis = file
        .get(axis_id)
        .filter(|entity| entity.is("IFCAXIS2PLACEMENT3D") || entity.is("IFCAXIS2PLACEMENT2D"))
        .ok_or_else(no_placement)?;
    let point_id = axis.ref_at(0).ok_or_else(no_placement)?;
    let point = file
        .get(point_id)
        .filter(|entity| entity.is("IFCCARTESIANPOINT"))
        .ok_or_else(no_placement)?;
    let coords = point
        .list_at(0)
        .and_then(|items| {
            items
                .iter()
                .map(Value::as_f64)
                .collect::<Option<Vec<f64>>>()
        })
        .ok_or_else(no_placement)?;
    if !(2..=3).contains(&coords.len()) {
        return Err(no_placement());
    }
    Ok(PlacementChain {
        placement: placement_id,
        axis_type: axis.type_name.clone(),
        axis_args: axis.args.clone(),
        two_d: axis.is("IFCAXIS2PLACEMENT2D"),
        coords,
    })
}

/// A placement and those that it is relative to, one after the other.
fn placements_from(file: &StepFile, first: EntityId) -> Vec<EntityId> {
    let mut chain = Vec::new();
    let mut next = Some(first);
    while let Some(id) = next {
        let Some(placement) = file.get(id).filter(|e| e.is("IFCLOCALPLACEMENT")) else {
            break;
        };
        if chain.contains(&id) {
            break;
        }
        chain.push(id);
        next = placement.ref_at(0);
    }
    chain
}

/// A product and what belongs to it (v0.5.0): its openings and projections, what fills them, its
/// parts, and what is in it when it is a storey or a space; and what belongs to those.
fn with_belongings(file: &StepFile, id: EntityId) -> BTreeSet<EntityId> {
    let mut parts: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
    for relation in file.iter() {
        let (whole, part) = match relation.type_name.as_str() {
            "IFCRELVOIDSELEMENT"
            | "IFCRELPROJECTSELEMENT"
            | "IFCRELFILLSELEMENT"
            | "IFCRELAGGREGATES"
            | "IFCRELNESTS" => (4, 5),
            "IFCRELCONTAINEDINSPATIALSTRUCTURE" => (5, 4),
            _ => continue,
        };
        let Some(whole) = relation.ref_at(whole) else {
            continue;
        };
        let list = parts.entry(whole).or_default();
        list.extend(relation.ref_at(part));
        if let Some(items) = relation.list_at(part) {
            list.extend(items.iter().filter_map(Value::as_ref_id));
        }
    }
    let mut own = BTreeSet::new();
    let mut todo = vec![id];
    while let Some(next) = todo.pop() {
        if own.insert(next) {
            todo.extend(parts.get(&next).into_iter().flatten());
        }
    }
    own
}

fn check_rooted(file: &StepFile, id: EntityId) -> Result<(), EditError> {
    let entity = file.get(id).ok_or(EditError::NotFound(id))?;
    // (v0.5.0) A text in argument 0 does not make these types rooted: refused even at 22 characters.
    if starts_with_text(&entity.type_name) {
        return Err(EditError::NotRooted(id));
    }
    match entity.str_at(0) {
        // (v0.4.2) The length is counted in characters; an IFC GlobalId has 22.
        Some(global_id) => match global_id.chars().count() {
            22 => Ok(()),
            len => Err(EditError::BadGlobalId(id, len)),
        },
        None => Err(EditError::NotRooted(id)),
    }
}

/// True if an entity of this type has an object type (argument 4): a product type, or the
/// project (v0.5.0). Relationships and property sets have none.
fn has_object_type(type_name: &str) -> bool {
    is_product_type(type_name) || type_name.eq_ignore_ascii_case("IFCPROJECT")
}

/// True if an entity of this type has a tag (argument 7) (v0.5.0): an IfcElement, or a type
/// object, but not a process, event or resource type.
fn has_tag(type_name: &str) -> bool {
    let up = type_name.to_ascii_uppercase();
    let untagged = matches!(
        up.as_str(),
        "IFCTASKTYPE" | "IFCEVENTTYPE" | "IFCPROCEDURETYPE"
    ) || up.ends_with("RESOURCETYPE");
    type_matches("IfcElement", type_name) || (is_type_object(type_name) && !untagged)
}

/// True for the types of type objects, such as IFCWALLTYPE and IFCDOORSTYLE (v0.5.0): the name
/// ends in TYPE or STYLE. A relationship, and a style of the presentation, whose first argument is
/// its name, are none.
fn is_type_object(type_name: &str) -> bool {
    let up = type_name.to_ascii_uppercase();
    (up.ends_with("TYPE") || up.ends_with("STYLE"))
        && !up.starts_with("IFCREL")
        && !starts_with_text(&up)
}

fn check_arg(file: &StepFile, id: EntityId, index: usize) -> Result<(), EditError> {
    let entity = file.get(id).ok_or(EditError::NotFound(id))?;
    if entity.args.len() > index {
        Ok(())
    } else {
        Err(EditError::Invalid(format!(
            "entity #{id} has no argument {index}"
        )))
    }
}

fn pad_args(args: &mut Vec<Value>, len: usize) {
    if args.len() < len {
        args.resize(len, Value::Null);
    }
}

fn put(items: &mut [Value], index: usize, value: Value) -> Result<(), EditError> {
    match items.get_mut(index) {
        Some(slot) => {
            *slot = value;
            Ok(())
        }
        None => Err(EditError::Invalid(
            "property index out of range".to_string(),
        )),
    }
}

/// `(relationship, set)` of the first IFCRELDEFINESBYPROPERTIES relating `element` to an
/// IFCPROPERTYSET named `pset`.
fn find_pset_relation(
    file: &StepFile,
    element: EntityId,
    pset: &str,
) -> Option<(EntityId, EntityId)> {
    file.iter().find_map(|relation| {
        if !relation.is("IFCRELDEFINESBYPROPERTIES") || !list_contains(relation.arg(4), element) {
            return None;
        }
        let set = relation.ref_at(5)?;
        let entity = file.get(set)?;
        (entity.is("IFCPROPERTYSET") && entity.str_at(2) == Some(pset))
            .then_some((relation.id, set))
    })
}

/// `(index in HasProperties, property id)` of the first property named `name`; with
/// `single_only`, only IFCPROPERTYSINGLEVALUE entities count.
fn find_property(
    file: &StepFile,
    set: EntityId,
    name: &str,
    single_only: bool,
) -> Option<(usize, EntityId)> {
    let items = file.get(set)?.list_at(4)?;
    items.iter().enumerate().find_map(|(index, item)| {
        let prop = item.as_ref_id()?;
        let entity = file.get(prop)?;
        let kind_ok = !single_only || entity.is("IFCPROPERTYSINGLEVALUE");
        (kind_ok && entity.str_at(0) == Some(name)).then_some((index, prop))
    })
}

fn list_contains(value: Option<&Value>, id: EntityId) -> bool {
    value
        .and_then(Value::as_list)
        .is_some_and(|items| items.iter().any(|item| item.as_ref_id() == Some(id)))
}

fn single_value(name: &str, value: &PropertyValue) -> Entity {
    Entity::new(
        0,
        "IFCPROPERTYSINGLEVALUE",
        vec![
            Value::String(name.to_string()),
            Value::Null,
            encode_value(None, value),
            Value::Null,
        ],
    )
}

/// The NominalValue for `value`. An existing typed value of the same kind keeps its type name;
/// an integer written over a real-valued type is stored as a real.
fn encode_value(existing: Option<&Value>, value: &PropertyValue) -> Value {
    let (kept, inner) = match existing {
        Some(Value::Typed(name, inner)) => (Some(name.clone()), Some(&**inner)),
        Some(other) => (None, Some(other)),
        None => (None, None),
    };
    let (default_type, plain, compatible) = match value {
        PropertyValue::Bool(flag) => (
            "IFCBOOLEAN",
            Value::Enum(if *flag { "T" } else { "F" }.to_string()),
            matches!(inner, Some(Value::Enum(_))),
        ),
        PropertyValue::Int(number) => match inner {
            Some(Value::Real(_)) => ("IFCREAL", Value::Real(*number as f64), true),
            Some(Value::Integer(_)) => ("IFCINTEGER", Value::Integer(*number), true),
            _ => ("IFCINTEGER", Value::Integer(*number), false),
        },
        PropertyValue::Real(x) => (
            "IFCREAL",
            Value::Real(*x),
            matches!(inner, Some(Value::Real(_))),
        ),
        PropertyValue::Text(text) => (
            "IFCLABEL",
            Value::String(text.clone()),
            matches!(inner, Some(Value::String(_))),
        ),
    };
    if !compatible {
        return Value::Typed(default_type.to_string(), Box::new(plain));
    }
    match kept {
        Some(name) => Value::Typed(name, Box::new(plain)),
        None => plain,
    }
}

/// True if `value` is a reference to a dead id, possibly wrapped in typed parameters.
fn is_dead_ref(value: &Value, dead: &FxHashSet<EntityId>) -> bool {
    match value {
        Value::Ref(id) => dead.contains(id),
        Value::Typed(_, inner) => is_dead_ref(inner, dead),
        _ => false,
    }
}

/// The items of a list, looking through typed parameters that wrap a list.
fn list_items_mut(value: &mut Value) -> Option<&mut Vec<Value>> {
    match value {
        Value::List(items) => Some(items),
        Value::Typed(_, inner) => list_items_mut(inner),
        _ => None,
    }
}

/// Removes references to `dead` from a list and its nested lists. True if anything was removed.
fn strip_list(items: &mut Vec<Value>, dead: &FxHashSet<EntityId>) -> bool {
    let mut changed = false;
    items.retain(|value| {
        let gone = is_dead_ref(value, dead);
        changed |= gone;
        !gone
    });
    for item in items.iter_mut() {
        if let Some(inner) = list_items_mut(item) {
            changed |= strip_list(inner, dead);
        }
    }
    changed
}

/// True if any reference of `entity` (in args or complex parts) satisfies `pred`.
pub(crate) fn entity_refers(entity: &Entity, pred: &dyn Fn(EntityId) -> bool) -> bool {
    entity.args.iter().any(|value| value_refers(value, pred))
        || entity
            .extra_parts
            .iter()
            .any(|(_, values)| values.iter().any(|value| value_refers(value, pred)))
}

fn value_refers(value: &Value, pred: &dyn Fn(EntityId) -> bool) -> bool {
    match value {
        Value::Ref(id) => pred(*id),
        Value::List(items) => items.iter().any(|item| value_refers(item, pred)),
        Value::Typed(_, inner) => value_refers(inner, pred),
        _ => false,
    }
}
