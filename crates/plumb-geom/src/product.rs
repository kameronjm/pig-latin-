//! Product meshes: representation choice, item meshing and the object placement.

use crate::item::collect_items;
use crate::place::local_placement;
use crate::util::{ent, is_absent, list, target, State};
use crate::{GeomError, GeomOptions};
use plumb_math::{Mat4, Mesh};
use plumb_step::{Entity, EntityId, StepFile, Value};

/// Identifiers that are never preferred over the other representations.
const SUPPORT_IDENTIFIERS: [&str; 10] = [
    "AXIS",
    "FOOTPRINT",
    "ANNOTATION",
    "PROFILE",
    "REFERENCE",
    "CLEARANCE",
    "COG",
    "BOX",
    "LIGHTING",
    "SURVEY",
];

/// The solids of a product in world space, a mesh for each; `Ok(None)` when it has no usable
/// representation.
pub(crate) fn product(
    file: &StepFile,
    id: EntityId,
    opts: &GeomOptions,
    st: &mut State,
) -> Result<Option<Vec<Mesh>>, GeomError> {
    let e = ent(file, id)?;
    if is_absent(e.arg(6)) {
        return Ok(None);
    }
    let shape = target(file, id, e.arg(6), "Representation")?;
    let reps = list(shape.id, shape.arg(2), "Representations")?;
    let Some(rep) = choose_representation(file, &reps) else {
        return Ok(None);
    };
    let items = list(rep.id, rep.arg(3), "Items")?;
    let mut solids = collect_items(file, rep.id, &items, opts, st)?;
    if solids.iter().all(Mesh::is_empty) {
        return Ok(None);
    }
    let placement = if is_absent(e.arg(5)) {
        Mat4::identity()
    } else {
        let placement_id = target(file, id, e.arg(5), "ObjectPlacement")?.id;
        local_placement(file, placement_id, opts)?
    };
    solids
        .iter_mut()
        .for_each(|solid| solid.transform(&placement));
    Ok(Some(solids))
}

/// The representation to mesh: Body, else Facetation, else the first representation whose
/// identifier is not a support identifier, else Box. Dangling representation references are
/// ignored.
fn choose_representation<'a>(file: &'a StepFile, reps: &[Value]) -> Option<&'a Entity> {
    let mut candidates: Vec<(&Entity, Option<String>)> = Vec::new();
    for v in reps {
        let Some(rep) = v.as_ref_id().and_then(|rid| file.get(rid)) else {
            continue;
        };
        if !matches!(rep.arg(3), Some(Value::List(_) | Value::Table(_))) {
            continue;
        }
        let ident = rep.str_at(1).map(|s| s.to_ascii_uppercase());
        candidates.push((rep, ident));
    }
    let named = |name: &str| {
        candidates
            .iter()
            .find(|(_, ident)| ident.as_deref() == Some(name))
            .map(|(rep, _)| *rep)
    };
    if let Some(rep) = named("BODY") {
        return Some(rep);
    }
    if let Some(rep) = named("FACETATION") {
        return Some(rep);
    }
    let plain = candidates
        .iter()
        .find(|(_, ident)| match ident {
            None => true,
            Some(s) => !SUPPORT_IDENTIFIERS.contains(&s.as_str()),
        })
        .map(|(rep, _)| *rep);
    plain.or_else(|| named("BOX"))
}
