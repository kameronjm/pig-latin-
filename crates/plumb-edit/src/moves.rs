//! Moves. An element takes along what belongs to it, wherever the file places that (v0.5.0): a file
//! may place the opening in a wall relative to the wall, but as well relative to the storey. Nothing
//! else moves, also what is placed relative to the element without belonging to it.

use plumb_geom::{placement_transform, GeomOptions, Mat4};
use plumb_step::{Entity, EntityId, StepFile, Value};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, BTreeSet};

use crate::ops::{check_rooted, Work};
use crate::EditError;

impl Work<'_> {
    /// Moves a product, and what goes along with it, by `delta` along the axes of the placement that
    /// the product's own is relative to.
    pub(crate) fn move_product(&mut self, id: EntityId, delta: [f64; 3]) -> Result<(), EditError> {
        check_rooted(&*self.file, id)?;
        if delta.iter().any(|d| !d.is_finite()) {
            return Err(EditError::Invalid("delta must be finite".to_string()));
        }
        let own = place_of(&*self.file, id)?;
        let file = &*self.file;
        let hangs = self.hangs.get_or_insert_with(|| Hangs::of(file));
        let along = hangs.goes_along(id);
        // Where each of them hangs from. What hangs from the same placement needs one change.
        let mut placed: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        for &product in &along {
            if let Some(first) = self.file.get(product).and_then(|e| e.ref_at(5)) {
                placed.insert(product, placements_from(&*self.file, first));
            }
        }
        let theirs: FxHashSet<EntityId> =
            placed.values().filter_map(|c| c.first()).copied().collect();
        for chain in placed.values_mut() {
            let top = chain.iter().rposition(|p| theirs.contains(p));
            chain.truncate(top.map_or(0, |top| top + 1));
        }
        let mut tops: FxHashSet<EntityId> = FxHashSet::default();
        let mut moves: Vec<Place> = Vec::new();
        for product in [id].iter().chain(&along) {
            let Some(top) = placed.get(product).and_then(|chain| chain.last()) else {
                continue;
            };
            if !tops.insert(*top) {
                continue;
            }
            let mut place = match place_at(&*self.file, *product, *top) {
                Ok(place) => place,
                Err(error) if *product == id => return Err(error),
                // Something along with it that has no place that can be changed is not drawn.
                Err(_) => continue,
            };
            place.shift(turned(&*self.file, delta, own.parent, place.parent))?;
            moves.push(place);
        }
        if delta == [0.0; 3] {
            // (v0.4.2) A zero move changes nothing: no copy, no new entities, nothing journaled.
            return Ok(());
        }
        let now = self.own_placements(&placed)?;
        for place in moves {
            let point = self.alloc(Entity::new(
                0,
                "IFCCARTESIANPOINT",
                vec![Value::List(
                    place.coords.into_iter().map(Value::Real).collect(),
                )],
            ))?;
            let mut axis_args = place.axis_args;
            if let Some(first) = axis_args.first_mut() {
                *first = Value::Ref(point);
            }
            let axis = self.alloc(Entity::new(0, &place.axis_type, axis_args))?;
            let placement = now.get(&place.placement).copied();
            self.set_arg(placement.unwrap_or(place.placement), 1, Value::Ref(axis))?;
        }
        self.lift_storeys(id, &along, delta)
    }

    /// (v0.5.0) A storey also gives its height above the 0.00 of the building, in a number of its
    /// own. It changes when the storey moves, but not when the whole building does.
    fn lift_storeys(
        &mut self,
        id: EntityId,
        along: &BTreeSet<EntityId>,
        delta: [f64; 3],
    ) -> Result<(), EditError> {
        let is_storey = |entity: &&Entity| entity.is("IFCBUILDINGSTOREY");
        if delta[2] == 0.0 || self.file.get(id).filter(is_storey).is_none() {
            return Ok(());
        }
        // A storey may have others as its parts.
        for &storey in along {
            let entity = self.file.get(storey).filter(is_storey);
            if let Some(elevation) = entity.and_then(|entity| entity.f64_at(9)) {
                let elevation = elevation + delta[2];
                if !elevation.is_finite() {
                    return Err(beyond_numbers(storey, delta));
                }
                self.set_arg(storey, 9, Value::Real(elevation))?;
            }
        }
        Ok(())
    }

    /// Copy-on-write for a move: `placed` has the products that move, each with the placements that
    /// move it, the nearest first. Where a product that stays hangs from one of those too, the ones
    /// that move get a copy. Returns the new placement for each, or nothing when all stay in use.
    fn own_placements(
        &mut self,
        placed: &BTreeMap<EntityId, Vec<EntityId>>,
    ) -> Result<BTreeMap<EntityId, EntityId>, EditError> {
        let mut mine: FxHashMap<EntityId, usize> = FxHashMap::default();
        for p in placed.values().flatten() {
            *mine.entry(*p).or_default() += 1;
        }
        let mut now: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        let Some(mut hangs) = self.hangs.take() else {
            return Ok(now);
        };
        let shared = |p: &EntityId| hangs.from.get(p) > mine.get(p);
        let others: FxHashSet<EntityId> = mine.keys().copied().filter(shared).collect();
        if others.is_empty() {
            self.hangs = Some(hangs);
            return Ok(now);
        }
        // From the top down, so that each finds the one that it is relative to.
        for &old in placed.values().flat_map(|chain| chain.iter().rev()) {
            if now.contains_key(&old) {
                continue;
            }
            let Some(mut args) = self.file.get(old).map(|e| e.args.clone()) else {
                continue;
            };
            let parent = args.first().and_then(Value::as_ref_id);
            let moved = parent.and_then(|parent| now.get(&parent)).copied();
            let moved = moved.filter(|moved| Some(*moved) != parent);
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
        for (&product, chain) in placed {
            let old = chain.first();
            if let Some((old, &new)) = old.and_then(|old| Some((old, now.get(old)?))) {
                if new != *old {
                    self.set_arg(product, 5, Value::Ref(new))?;
                }
            }
            // The product hangs from the copies now, and from no original any more.
            for (old, new) in chain.iter().filter_map(|old| Some((*old, *now.get(old)?))) {
                if new != old {
                    *hangs.from.entry(old).or_default() -= 1;
                    *hangs.from.entry(new).or_default() += 1;
                }
            }
        }
        self.hangs = Some(hangs);
        Ok(now)
    }
}

/// The parts of a placement that a move rewrites, and the entity whose placement it is.
struct Place {
    product: EntityId,
    placement: EntityId,
    parent: Option<EntityId>,
    axis_type: String,
    axis_args: Vec<Value>,
    two_d: bool,
    coords: Vec<f64>,
}

impl Place {
    fn shift(&mut self, delta: [f64; 3]) -> Result<(), EditError> {
        if delta[2] != 0.0 && (self.two_d || self.coords.len() < 3) {
            return Err(EditError::Invalid(format!(
                "entity #{} has a 2D placement, so it can only move in the plane of that one; \
                 this move leads out of it",
                self.product
            )));
        }
        // A 2D location gets a 2-coordinate point, even when the old point had 3 (malformed: an
        // IFCAXIS2PLACEMENT2D needs a 2D location).
        if self.two_d {
            self.coords.truncate(2);
        }
        for (coord, d) in self.coords.iter_mut().zip(delta) {
            *coord += d;
        }
        if self.coords.iter().any(|coord| !coord.is_finite()) {
            return Err(beyond_numbers(self.product, delta));
        }
        Ok(())
    }
}

/// (v0.5.0) A number that no f64 holds is refused, rather than written as 0.
fn beyond_numbers(product: EntityId, delta: [f64; 3]) -> EditError {
    EditError::Invalid(format!(
        "moving #{product} by {delta:?} goes beyond the range of numbers"
    ))
}

/// The place of a product by its own placement.
fn place_of(file: &StepFile, id: EntityId) -> Result<Place, EditError> {
    let product = file.get(id).ok_or(EditError::NotFound(id))?;
    let placement = product.ref_at(5).ok_or(EditError::NoPlacement(id))?;
    place_at(file, id, placement)
}

fn place_at(file: &StepFile, id: EntityId, placement_id: EntityId) -> Result<Place, EditError> {
    let no_placement = || EditError::NoPlacement(id);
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
    Ok(Place {
        product: id,
        placement: placement_id,
        parent: placement.ref_at(0),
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

/// A direction along the axes of one placement as one along those of another; None is the model.
fn turned(
    file: &StepFile,
    delta: [f64; 3],
    from: Option<EntityId>,
    to: Option<EntityId>,
) -> [f64; 3] {
    if from == to {
        return delta;
    }
    let place = |id: Option<EntityId>| {
        id.and_then(|id| placement_transform(file, id, &GeomOptions::default()).ok())
            .unwrap_or_else(Mat4::identity)
    };
    let model = place(from).transform_vector(delta);
    let there = place(to).inverse();
    let there = there.map_or(model, |back| back.transform_vector(model));
    // What a turn leaves of a zero is no move.
    let rounding = 1e-12 * delta.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    there.map(|x| if x.abs() <= rounding { 0.0 } else { x })
}

/// The type of a relationship between a whole and what belongs to it, and the arguments that name
/// the whole and its parts.
const BELONGS: [(&str, usize, usize); 10] = [
    ("IFCRELVOIDSELEMENT", 4, 5),
    ("IFCRELPROJECTSELEMENT", 4, 5),
    ("IFCRELADHERESTOELEMENT", 4, 5),
    ("IFCRELFILLSELEMENT", 4, 5),
    ("IFCRELAGGREGATES", 4, 5),
    ("IFCRELNESTS", 4, 5),
    ("IFCRELCONNECTSPORTTOELEMENT", 5, 4),
    ("IFCRELCOVERSBLDGELEMENTS", 4, 5),
    ("IFCRELCOVERSSPACES", 4, 5),
    ("IFCRELCONTAINEDINSPATIALSTRUCTURE", 5, 4),
];

/// What a move has to know of the whole file. It is read once for all moves of a transaction, and
/// again after a delete.
pub(crate) struct Hangs {
    /// What belongs to an element.
    parts: FxHashMap<EntityId, Vec<EntityId>>,
    /// What fills an opening, and the openings that something fills.
    fillers: FxHashMap<EntityId, Vec<EntityId>>,
    fills: FxHashMap<EntityId, Vec<EntityId>>,
    /// How many products a placement places, or places something that they are relative to.
    from: FxHashMap<EntityId, usize>,
}

impl Hangs {
    fn of(file: &StepFile) -> Hangs {
        let mut hangs = Hangs {
            parts: FxHashMap::default(),
            fillers: FxHashMap::default(),
            fills: FxHashMap::default(),
            from: FxHashMap::default(),
        };
        for entity in file.iter() {
            if let Some(&(kind, whole, part)) = BELONGS.iter().find(|(kind, ..)| entity.is(kind)) {
                let Some(whole) = entity.ref_at(whole) else {
                    continue;
                };
                let mut named: Vec<EntityId> = entity.ref_at(part).into_iter().collect();
                if let Some(items) = entity.list_at(part) {
                    named.extend(items.iter().filter_map(Value::as_ref_id));
                }
                if kind == "IFCRELFILLSELEMENT" {
                    for &filler in &named {
                        hangs.fillers.entry(whole).or_default().push(filler);
                        hangs.fills.entry(filler).or_default().push(whole);
                    }
                }
                hangs.parts.entry(whole).or_default().extend(named);
            } else if let Some(first) = entity.ref_at(5) {
                for placement in placements_from(file, first) {
                    *hangs.from.entry(placement).or_default() += 1;
                }
            }
        }
        hangs
    }

    /// A product and what goes along when it moves (v0.5.0): its openings and projections, what
    /// fills the openings, its parts, ports and coverings, what is in it when it is a storey or a
    /// space, and what goes along with those; and the opening that a door or a window is in, unless
    /// something that stays is in it too.
    fn goes_along(&self, id: EntityId) -> BTreeSet<EntityId> {
        let mut along = BTreeSet::new();
        let mut todo = vec![id];
        loop {
            while let Some(next) = todo.pop() {
                if along.insert(next) {
                    todo.extend(self.parts.get(&next).into_iter().flatten());
                }
            }
            let filled = along.iter().filter_map(|filler| self.fills.get(filler));
            todo.extend(filled.flatten().filter(|opening| {
                let mut fillers = self.fillers.get(opening).into_iter().flatten();
                !along.contains(opening) && fillers.all(|filler| along.contains(filler))
            }));
            if todo.is_empty() {
                return along;
            }
        }
    }
}
