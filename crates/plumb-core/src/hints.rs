//! (v0.5.0) Hints: plain sentences that say why a question found nothing, so that an empty answer
//! is not read as "all clear". Contract: docs/ARCHITECTURE.md, "Hints".

use plumb_ifc::{
    canonical_type_name, is_spatial_type, type_matches, IfcIndex, PropValue, PropertyFilter, Query,
};
use plumb_step::StepFile;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeSet;

/// Most names one hint lists; the rest are counted.
const MAX_NAMES: usize = 20;

/// Says that a model has no storeys, so a storey filter cannot match.
const NO_STOREYS: &str = "This model has no storeys, so a storey filter matches nothing.";

/// Says that a Revit file gave no elements, which is usually a family file.
const REVIT_NO_ELEMENTS: &str = "No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty.";

/// Says that a file has no building elements.
const NO_ELEMENTS: &str = "This file has no building elements.";

/// The properties that may name the level of an element, in the order the hint lists them.
const LEVEL_PROPERTIES: [&str; 4] = ["Reference Level", "Level", "Base Level", "Base Constraint"];

/// The hints of a model summary, in the contract's order.
pub(crate) fn summary_hints(revit: bool, index: &IfcIndex, file: &StepFile) -> Vec<String> {
    let elements = index.elements().len();
    let mut out = Vec::new();
    if elements == 0 {
        let text = if revit {
            REVIT_NO_ELEMENTS
        } else {
            NO_ELEMENTS
        };
        out.push(text.to_string());
    } else if index.storeys().is_empty() {
        out.push(no_storeys(index, file));
    }
    let box_shapes = index.box_shapes();
    if box_shapes > 0 {
        out.push(format!(
            "{box_shapes} of {elements} elements are drawn as their bounding box, because rvt-rs could not decode their shape. A clash with one of them is a possible clash."
        ));
    }
    out
}

/// The hint of a storey filter in a model without storeys. When elements name their level in an
/// occurrence set `Constraints`, it also says in which properties, and which levels there are.
/// Only computed when it is due.
fn no_storeys(index: &IfcIndex, file: &StepFile) -> String {
    let mut found = [false; LEVEL_PROPERTIES.len()];
    let mut levels: BTreeSet<String> = BTreeSet::new();
    for info in index.elements() {
        for set in index.property_sets(file, info.id) {
            if set.from_type || set.name != "Constraints" {
                continue;
            }
            for (name, value) in &set.properties {
                let Some(at) = LEVEL_PROPERTIES.iter().position(|p| *p == name.as_str()) else {
                    continue;
                };
                if let PropValue::Text(text) = value {
                    if !text.is_empty() {
                        found[at] = true;
                        levels.insert(text.clone());
                    }
                }
            }
        }
    }
    let mut text = NO_STOREYS.to_string();
    let names: Vec<&str> = LEVEL_PROPERTIES
        .iter()
        .zip(found)
        .filter(|(_, hit)| *hit)
        .map(|(name, _)| *name)
        .collect();
    if !names.is_empty() {
        let levels: Vec<String> = levels.into_iter().collect();
        text.push_str(&format!(
            " The level is in the property {}. Levels: {}.",
            or_list(&names),
            quoted(&levels)
        ));
    }
    text
}

/// The hints of a query that matches no entry, in the contract's order. `search` is true for a
/// search, whose matches include spatial entries; a clash set has only elements. The limit of the
/// query is not used here.
pub(crate) fn query_hints(
    index: &IfcIndex,
    file: &StepFile,
    query: &Query,
    search: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(wanted) = &query.storey {
        let storeys = index.storeys();
        if storeys.is_empty() {
            out.push(no_storeys(index, file));
        } else if !storeys
            .iter()
            .any(|s| s.name.as_deref().is_some_and(|n| contains_ci(n, wanted)))
        {
            let names: Vec<&str> = storeys
                .iter()
                .filter_map(|s| s.name.as_deref())
                .filter(|n| !n.is_empty())
                .collect();
            let mut text = format!("No storey is called '{wanted}'.");
            if !names.is_empty() {
                text.push_str(&format!(" Storeys in this model: {}.", quoted(&names)));
            }
            out.push(text);
        }
    }
    if !query.types.is_empty() {
        out.extend(type_hints(index, file, &query.types, search));
    }
    if let Some(filter) = &query.property {
        // The same filter without a value: a property of that name exists, whatever its value.
        let probe = Query {
            property: Some(PropertyFilter {
                pset: filter.pset.clone(),
                name: filter.name.clone(),
                value: None,
            }),
            ..Query::default()
        };
        if index.search(file, &probe).is_empty() {
            out.push(match &filter.pset {
                Some(pset) => format!(
                    "No element has a property '{}' in a set '{pset}'.",
                    filter.name
                ),
                None => format!("No element has a property '{}'.", filter.name),
            });
        }
    }
    out
}

/// The sentences about type names that match nothing listed. A name that the file has entities of
/// (openings, ports and the like) gets its own sentence; the others are named together.
fn type_hints(index: &IfcIndex, file: &StepFile, types: &[String], search: bool) -> Vec<String> {
    let present: FxHashSet<&str> = index
        .elements()
        .iter()
        .chain(index.spatial())
        .map(|info| info.ifc_type.as_str())
        .collect();
    let unknown: Vec<&str> = types
        .iter()
        .map(String::as_str)
        .filter(|t| !present.iter().any(|ty| type_matches(t, ty)))
        .collect();
    if unknown.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut missing: Vec<&str> = Vec::new();
    for (name, found) in unknown.iter().zip(file_counts(file, &unknown)) {
        match found {
            Some((canonical, count)) => out.push(format!(
                "The file has {count} '{canonical}', which plumb does not list as elements."
            )),
            None => missing.push(*name),
        }
    }
    if !missing.is_empty() {
        let mut known: Vec<String> = index
            .counts_by_type()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        if search {
            let mut listed: FxHashSet<String> = known.iter().cloned().collect();
            for info in index.spatial() {
                if listed.insert(info.ifc_type.clone()) {
                    known.push(info.ifc_type.clone());
                }
            }
        }
        let mut text = format!("No element is of type {}.", quoted(&missing));
        if !known.is_empty() {
            text.push_str(&format!(" Types in this model: {}.", quoted(&known)));
        }
        out.push(text);
    }
    out
}

/// For each name, the canonical type name and the number of entities of `file` of that type
/// (compared ignoring case), when there are any. One pass over the file.
fn file_counts(file: &StepFile, names: &[&str]) -> Vec<Option<(String, usize)>> {
    let wanted: FxHashSet<String> = names.iter().map(|n| n.to_ascii_uppercase()).collect();
    let mut counts: FxHashMap<String, (String, usize)> = FxHashMap::default();
    for entity in file.iter() {
        let upper = entity.type_name.to_ascii_uppercase();
        if wanted.contains(&upper) {
            counts
                .entry(upper)
                .or_insert_with(|| (canonical_type_name(&entity.type_name), 0))
                .1 += 1;
        }
    }
    names
        .iter()
        .map(|n| counts.get(&n.to_ascii_uppercase()).cloned())
        .collect()
}

/// The hints of an empty clash set `label` ("A" or "B") that is built from `query`: why the
/// query matches nothing, or else what its matches lack.
pub(crate) fn set_hints(
    index: &IfcIndex,
    file: &StepFile,
    query: &Query,
    label: &str,
) -> Vec<String> {
    let unlimited = Query {
        limit: None,
        ..query.clone()
    };
    let matches = index.search(file, &unlimited);
    if matches.is_empty() {
        let hints = query_hints(index, file, query, false);
        if hints.is_empty() && index.elements().is_empty() {
            return vec![NO_ELEMENTS.to_string()];
        }
        return hints;
    }
    if query.limit == Some(0) {
        return vec![format!("Set {label} is empty because its limit is 0.")];
    }
    if matches.iter().all(|info| is_spatial_type(&info.ifc_type)) {
        return vec![format!(
            "Set {label} has only spaces, storeys, buildings or sites, which are not checked for clashes."
        )];
    }
    vec![format!("No element of set {label} has geometry.")]
}

/// The filter's rule for a storey name: a case-insensitive substring.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Names in single quotes, separated by commas: at most `MAX_NAMES`, then ` and <n> more`.
fn quoted<S: AsRef<str>>(names: &[S]) -> String {
    let shown: Vec<String> = names
        .iter()
        .take(MAX_NAMES)
        .map(|name| format!("'{}'", name.as_ref()))
        .collect();
    let mut text = shown.join(", ");
    if names.len() > MAX_NAMES {
        text.push_str(&format!(" and {} more", names.len() - MAX_NAMES));
    }
    text
}

/// Names in single quotes joined as an English alternative: `'a'`, `'a' or 'b'`, `'a', 'b' or 'c'`.
fn or_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, init)) => format!("{} or {last}", init.join(", ")),
        None => String::new(),
    }
}
