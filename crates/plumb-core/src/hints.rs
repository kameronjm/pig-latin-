//! (v0.5.0) Hints: plain sentences that say why a question found nothing, so that an empty answer
//! is not read as "all clear". Contract: docs/ARCHITECTURE.md, "Hints".

use plumb_ifc::{
    is_spatial_type, known_type_name, ElementInfo, IfcIndex, PropValue, PropertyFilter,
    PropertySet, Query,
};
use plumb_step::{EntityId, StepFile};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeSet;

use crate::{Belonging, Bond, RevitSource};

/// Most names one hint lists; the rest are counted.
const MAX_NAMES: usize = 20;

/// Says that a model has no storeys, so a storey filter cannot match.
const NO_STOREYS: &str = "This model has no storeys, so a storey filter matches nothing.";

/// Says that a Revit file gave no elements, which is usually a family file.
const REVIT_NO_ELEMENTS: &str = "No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty.";

/// Says that a Revit file gave no elements because it could not be read whole.
const PARTIAL_NO_ELEMENTS: &str = "No building elements were read from this Revit file, because only a part of it could be read. The notes of its source say why.";

/// Says that a file has no building elements.
const NO_ELEMENTS: &str = "This file has no building elements.";

/// The words of hint 8 for the property condition (see `alone`).
const PROPERTY_LABEL: &str = "the property";

/// The hints of a model summary, in the contract's order. `source` is None for an IFC file.
pub(crate) fn summary_hints(source: Option<&RevitSource>, index: &IfcIndex) -> Vec<String> {
    let elements = index.elements().len();
    let mut out = Vec::new();
    if elements == 0 {
        let text = match source {
            Some(source) if source.partial => PARTIAL_NO_ELEMENTS,
            Some(_) => REVIT_NO_ELEMENTS,
            None => NO_ELEMENTS,
        };
        out.push(text.to_string());
    } else if index.storeys().is_empty() {
        out.push(no_storeys(index));
    }
    let storeyless = index
        .elements()
        .iter()
        .filter(|info| index.storey_name(info).is_none())
        .count();
    if (1..elements).contains(&storeyless) {
        out.push(format!(
            "{storeyless} of {elements} elements {} on no storey, so a storey filter does not find {}.",
            if storeyless == 1 { "is" } else { "are" },
            if storeyless == 1 { "it" } else { "them" }
        ));
    }
    out.extend(box_shapes(index));
    out
}

/// The hint of a model in which elements are drawn as their bounding box.
pub(crate) fn box_shapes(index: &IfcIndex) -> Option<String> {
    let (boxes, elements) = (index.box_shapes(), index.elements().len());
    (boxes > 0).then(|| {
        format!(
            "{boxes} of {elements} elements are drawn as their bounding box, because rvt-rs could not decode their shape. A clash with one of them is a possible clash."
        )
    })
}

/// The hints of an edit that left something behind: doors and windows without the element that they
/// sat in or without their opening, parts without their whole, elements without their storey, and
/// openings without the doors and windows that were in them. `before` is what belonged to what
/// before the edit.
pub(crate) fn left_behind(index: &IfcIndex, file: &StepFile, before: &[Belonging]) -> Vec<String> {
    let there = |id: EntityId| index.element(id).is_some();
    let filled: FxHashSet<EntityId> = index.filled_openings().iter().copied().collect();
    let mut sat = BTreeSet::new();
    let mut parts = BTreeSet::new();
    let mut homeless = BTreeSet::new();
    let mut closed = BTreeSet::new();
    let mut empty = BTreeSet::new();
    for &Belonging { id, to, by } in before {
        match (there(id), there(to), by) {
            (true, false, Bond::Opening(_)) => {
                sat.insert(id);
            }
            (true, false, Bond::Part) => {
                parts.insert(id);
            }
            (true, _, Bond::Storey) if index.element(id).is_some_and(|x| x.storey.is_none()) => {
                homeless.insert(id);
            }
            (true, true, Bond::Opening(opening)) if file.get(opening).is_none() => {
                closed.insert((id, to));
            }
            (false, true, Bond::Opening(opening))
                if !filled.contains(&opening) && file.get(opening).is_some() =>
            {
                empty.insert((opening, to));
            }
            _ => {}
        }
    }
    // A part can be on the storey of its whole. It is named once.
    homeless.retain(|id| !parts.contains(id));
    let mut out = Vec::new();
    for (alone, one, several) in [
        (sat, "element that it sat in", "element that they sat in"),
        (
            parts,
            "element that it is a part of",
            "element that they are parts of",
        ),
        (
            homeless,
            "storey that it was on",
            "storey that they were on",
        ),
    ] {
        if !alone.is_empty() {
            let what = if alone.len() == 1 { one } else { several };
            let names = some(alone.iter().map(|&id| named(index, id)));
            out.push(format!("Still there, without the {what}: {names}."));
        }
    }
    if !closed.is_empty() {
        let what = match closed.len() {
            1 => "its opening",
            _ => "their openings",
        };
        let names = closed.iter();
        let names =
            some(names.map(|&(id, to)| format!("{} in {}", named(index, id), named(index, to))));
        out.push(format!("Still there, without {what}: {names}."));
    }
    if !empty.is_empty() {
        let (openings, them) = match empty.len() {
            1 => ("opening", "it"),
            _ => ("openings", "them"),
        };
        let names = empty.iter();
        let names = some(names.map(|&(opening, to)| format!("#{opening} in {}", named(index, to))));
        out.push(format!(
            "Still there, with nothing in {them}: the {openings} {names}. Delete the {openings} too to close {them}."
        ));
    }
    out
}

/// An element as a hint names it.
fn named(index: &IfcIndex, id: EntityId) -> String {
    index.element(id).map_or_else(
        || format!("#{id}"),
        |info| {
            let name = info.name.as_deref().unwrap_or("-");
            format!("#{} {} '{}'", info.id, info.ifc_type, shortened(name))
        },
    )
}

/// The first few names of a list, and how many more there are.
fn some(names: impl ExactSizeIterator<Item = String>) -> String {
    /// Most elements that are named.
    const NAMED: usize = 5;
    let more = names.len().saturating_sub(NAMED);
    let named = names.take(NAMED).collect::<Vec<_>>().join(", ");
    match more {
        0 => named,
        n => format!("{named} and {n} more"),
    }
}

/// The hint of a model without storeys. When elements name their level, that stands for their
/// storey (see `IfcIndex::level`), and the hint says so and lists the levels.
fn no_storeys(index: &IfcIndex) -> String {
    let levels = levels(index);
    if levels.is_empty() {
        return NO_STOREYS.to_string();
    }
    format!(
        "This model has no storeys; the level that an element names stands for its storey. Levels: {}.",
        quoted(&levels)
    )
}

/// The levels that the elements of a model without storeys name, each once, in `str` order.
fn levels(index: &IfcIndex) -> Vec<&str> {
    let names: BTreeSet<&str> = index
        .elements()
        .iter()
        .filter_map(|info| index.level(info.id))
        .collect();
    names.into_iter().collect()
}

/// What a question looks at. A search finds elements and spatial entries; a clash set has
/// elements only (v0.5.0). Every hint is computed by probe queries of the filter itself, so that
/// the matching rules are those of `IfcIndex::search`.
struct Ask<'a> {
    index: &'a IfcIndex,
    file: &'a StepFile,
    search: bool,
}

impl Ask<'_> {
    /// The entries of this question that `query` matches. `query` must have no limit.
    fn hits(&self, query: &Query) -> Vec<&ElementInfo> {
        let found = self.index.search(self.file, query);
        if self.search {
            found
        } else {
            found.into_iter().filter(|info| in_elements(info)).collect()
        }
    }

    fn count(&self, query: &Query) -> usize {
        self.hits(query).len()
    }

    /// Every entry of this question, in the order of the search.
    fn entries(&self) -> Vec<&ElementInfo> {
        self.hits(&Query::default())
    }
}

/// Whether an entry is an element, not a spatial entry: spatial entries are the spatial types.
fn in_elements(info: &ElementInfo) -> bool {
    !is_spatial_type(&info.ifc_type)
}

/// The hints of a query that matches no entry, in the contract's order (v0.5.0). `search` is true
/// for a search, whose entries include spatial ones; a clash set has only elements. The limit of
/// the query is not used here.
pub(crate) fn query_hints(
    index: &IfcIndex,
    file: &StepFile,
    query: &Query,
    search: bool,
) -> Vec<String> {
    let ask = Ask {
        index,
        file,
        search,
    };
    let query = &Query {
        limit: None,
        ..query.clone()
    };
    let mut out: Vec<String> = query
        .storey
        .as_deref()
        .and_then(|wanted| storey_hint(&ask, wanted))
        .into_iter()
        .collect();
    out.extend(type_hints(&ask, &query.types));
    if let Some(name) = &query.name {
        let probe = Query {
            name: Some(name.clone()),
            ..Query::default()
        };
        if ask.count(&probe) == 0 {
            out.push(format!("No element has a name that contains '{name}'."));
        }
    }
    if let Some(text) = &query.description {
        let probe = Query {
            description: Some(text.clone()),
            ..Query::default()
        };
        if ask.count(&probe) == 0 {
            out.push(format!(
                "No element has a description that contains '{text}'."
            ));
        }
    }
    out.extend(global_id_hints(&ask, &query.global_ids));
    // The entries that have the property, whatever its value: one scan, shared by hints 6, 7 and 8
    // (v0.5.0), so that the property sets are not read again for each of them.
    let has = query
        .property
        .as_ref()
        .map(|filter| has_property_hits(&ask, filter));
    if let (Some(filter), Some(has)) = (&query.property, &has) {
        out.extend(property_hint(&ask, filter, has));
    }
    // Hint 7 only when the hints above are empty; hint 8 only when no hint at all was given.
    if let (true, Some(filter), Some(has)) = (out.is_empty(), &query.property, &has) {
        out.extend(value_hints(&ask, query, filter, has));
    }
    if out.is_empty() {
        // Without a value, the property alone is the probe that was just counted.
        let known = query
            .property
            .as_ref()
            .filter(|filter| filter.value.is_none())
            .and(has.as_ref().map(Vec::len));
        out.extend(combined_hint(&ask, query, known));
    }
    out
}

/// Says that no storey, or in a model without storeys no level, has a name that contains `wanted`,
/// or that the storeys that do have no elements.
fn storey_hint(ask: &Ask, wanted: &str) -> Option<String> {
    let index = ask.index;
    let storeys = index.storeys();
    let (kind, names): (&str, Vec<&str>) = if storeys.is_empty() {
        ("level", levels(index))
    } else {
        let names = storeys.iter().filter_map(|s| s.name.as_deref());
        ("storey", names.collect())
    };
    if storeys.is_empty() && names.is_empty() {
        return Some(NO_STOREYS.to_string());
    }
    // As the filter takes it: this name, or else every name that contains it.
    let exact = |name: &&str| name.to_lowercase() == wanted.to_lowercase();
    let part = |name: &&str| contains_ci(name, wanted);
    let meant: BTreeSet<&str> = if names.iter().any(exact) {
        names.iter().copied().filter(exact).collect()
    } else {
        names.iter().copied().filter(part).collect()
    };
    if !meant.is_empty() {
        let probe = Query {
            storey: Some(wanted.to_string()),
            ..Query::default()
        };
        let meant: Vec<&str> = meant.into_iter().collect();
        return index
            .search(ask.file, &probe)
            .is_empty()
            .then(|| format!("Nothing is on the {kind} {}.", quoted(&meant)));
    }
    let names: Vec<&str> = names.into_iter().filter(|name| !name.is_empty()).collect();
    let mut text = format!("No {kind} is called '{wanted}'.");
    if !names.is_empty() {
        let title = if kind == "level" { "Levels" } else { "Storeys" };
        text.push_str(&format!(" {title} in this model: {}.", quoted(&names)));
    }
    Some(text)
}

/// The entries that have a property of the filter's name, in the filter's set if it has one, with
/// any value. Other conditions are not used: the probe is the filter alone.
fn has_property_hits<'s>(ask: &'s Ask<'_>, filter: &PropertyFilter) -> Vec<&'s ElementInfo> {
    let probe = Query {
        property: Some(PropertyFilter {
            value: None,
            ..filter.clone()
        }),
        ..Query::default()
    };
    ask.hits(&probe)
}

/// The hints of a query that matches something (v0.5.0): the types and the GlobalIds of its lists
/// that no entry has. Without them a misspelled name in a list goes unnoticed, because the others
/// match. The types of the model are not listed here: most of these answers are what was meant.
pub(crate) fn unmatched_hints(
    index: &IfcIndex,
    file: &StepFile,
    query: &Query,
    search: bool,
) -> Vec<String> {
    let ask = Ask {
        index,
        file,
        search,
    };
    let mut out = Vec::new();
    if query.types.len() > 1 {
        let (mut unlisted, missing) = unknown_types(&ask, &query.types);
        out.append(&mut unlisted);
        if !missing.is_empty() {
            out.push(format!("No element is of type {}.", quoted(&missing)));
        }
    }
    if query.global_ids.len() > 1 {
        out.extend(global_id_hints(&ask, &query.global_ids));
    }
    out
}

/// Hint 2: the type names that no entry of the model has, with the types of the model.
fn type_hints(ask: &Ask, types: &[String]) -> Vec<String> {
    let (mut out, missing) = unknown_types(ask, types);
    if !missing.is_empty() {
        out.push(missing_types(ask, &missing));
    }
    out
}

/// The type names that no entry of the model has (as before: a spatial type is an entry of the
/// model even in a clash set, where it is not an element). A name that the file has entities of
/// (openings, ports and the like) gets a sentence; the others are returned after the sentences.
fn unknown_types<'a>(ask: &Ask, types: &'a [String]) -> (Vec<String>, Vec<&'a str>) {
    let unknown: Vec<&str> = distinct(types, true)
        .into_iter()
        .filter(|name| {
            let probe = Query {
                types: vec![(*name).to_string()],
                ..Query::default()
            };
            ask.index.search(ask.file, &probe).is_empty()
        })
        .collect();
    let mut out = Vec::new();
    let mut missing: Vec<&str> = Vec::new();
    if unknown.is_empty() {
        return (out, missing);
    }
    for (name, found) in unknown.iter().zip(file_counts(ask.file, &unknown)) {
        match found {
            Some(count) => out.push(format!(
                "The file has {count} '{}', which plumb does not list as elements.",
                shown_name(name)
            )),
            None => missing.push(name),
        }
    }
    (out, missing)
}

/// The names of a list, each once, in the order given; `any_case` when upper and lower case are
/// the same name.
fn distinct(names: &[String], any_case: bool) -> Vec<&str> {
    let mut seen = FxHashSet::default();
    let key = |name: &str| {
        if any_case {
            name.to_ascii_uppercase()
        } else {
            name.to_owned()
        }
    };
    let names = names.iter().map(String::as_str);
    names.filter(|name| seen.insert(key(name))).collect()
}

/// The sentence for type names that the file has no entity of, with the types of the model.
fn missing_types(ask: &Ask, missing: &[&str]) -> String {
    let mut known: Vec<String> = ask
        .index
        .counts_by_type()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    if ask.search {
        let mut listed: FxHashSet<String> = known.iter().cloned().collect();
        for info in ask.index.spatial() {
            if listed.insert(info.ifc_type.clone()) {
                known.push(info.ifc_type.clone());
            }
        }
    }
    let mut text = format!("No element is of type {}.", quoted(missing));
    if !known.is_empty() {
        text.push_str(&format!(" Types in this model: {}.", quoted(&known)));
    }
    text
}

/// For each name, the number of entities of `file` of that type (compared ignoring case), when
/// there are any. One pass over the file.
fn file_counts(file: &StepFile, names: &[&str]) -> Vec<Option<usize>> {
    let wanted: FxHashSet<String> = names.iter().map(|n| n.to_ascii_uppercase()).collect();
    let mut counts: FxHashMap<String, usize> = FxHashMap::default();
    for entity in file.iter() {
        let upper = entity.type_name.to_ascii_uppercase();
        if wanted.contains(&upper) {
            *counts.entry(upper).or_insert(0) += 1;
        }
    }
    names
        .iter()
        .map(|n| counts.get(&n.to_ascii_uppercase()).copied())
        .collect()
}

/// The name of a type in a hint: plumb's spelling when plumb knows the type, otherwise the name as
/// the user wrote it, so that an unknown type is not given a made-up spelling.
fn shown_name(name: &str) -> String {
    known_type_name(name).unwrap_or(name).to_string()
}

/// Hint 5: the GlobalIds that no entry of this question has, as given.
fn global_id_hints(ask: &Ask, ids: &[String]) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let probe = Query {
        global_ids: ids.to_vec(),
        ..Query::default()
    };
    let found: FxHashSet<&str> = ask
        .hits(&probe)
        .iter()
        .map(|info| info.global_id.as_str())
        .collect();
    let missing: Vec<&str> = distinct(ids, false)
        .into_iter()
        .filter(|id| !found.contains(id))
        .collect();
    if missing.is_empty() {
        return Vec::new();
    }
    vec![format!("No element has the GlobalId {}.", quoted(&missing))]
}

/// Hint 6: the property is in no entry of this question, in a set of its name when `pset` is given.
/// Then it says where the property is, when it is in another set or under the name `pset.name`.
/// `has` are the entries that have it, whatever its value.
fn property_hint(ask: &Ask, filter: &PropertyFilter, has: &[&ElementInfo]) -> Vec<String> {
    if !has.is_empty() {
        return Vec::new();
    }
    let name = &filter.name;
    vec![match &filter.pset {
        None => format!("No element has a property '{name}'."),
        Some(pset) => format!(
            "No element has a property '{name}' in a set '{pset}'.{}",
            other_sets(ask, pset, name)
        ),
    }]
}

/// The sentence after hint 6 for a property that is in a set other than `pset`: the sets that have
/// a property of that name, in order of first appearance; or else the first set that has a
/// property named `pset.name`. Empty when neither is there.
fn other_sets(ask: &Ask, pset: &str, name: &str) -> String {
    let whole = format!("{pset}.{name}");
    let mut sets: Vec<String> = Vec::new();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    let mut first_whole: Option<String> = None;
    for info in ask.entries() {
        for set in ask.index.property_sets(ask.file, info.id) {
            if has_property(&set, name) && seen.insert(set.name.clone()) {
                sets.push(set.name.clone());
            }
            if first_whole.is_none() && has_property(&set, &whole) {
                first_whole = Some(set.name.clone());
            }
        }
    }
    if !sets.is_empty() {
        let shown: Vec<&str> = sets.iter().take(MAX_NAMES).map(String::as_str).collect();
        let more = sets.len().saturating_sub(MAX_NAMES);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        return format!(" It is in the set {}{more}.", or_list(&shown));
    }
    match first_whole {
        Some(set) => {
            format!(" The property '{whole}' is in the set '{set}': write '{set}.{pset}.{name}'.")
        }
        None => String::new(),
    }
}

/// Hint 7: the property is in some entry of this question, but the entries that match the other
/// conditions either lack it or have another value. Nothing when no entry matches the other
/// conditions; hint 8 then says so.
/// `has` are the entries that have the property, whatever its value: the entries of `rest` among
/// them are those that have it, so `rest` is the only scan here (v0.5.0).
fn value_hints(
    ask: &Ask,
    query: &Query,
    filter: &PropertyFilter,
    has: &[&ElementInfo],
) -> Vec<String> {
    let rest = ask.hits(&Query {
        property: None,
        ..query.clone()
    });
    if rest.is_empty() {
        return Vec::new();
    }
    let n = rest.len();
    let has_ids: FxHashSet<EntityId> = has.iter().map(|info| info.id).collect();
    let with: Vec<&ElementInfo> = rest
        .iter()
        .copied()
        .filter(|info| has_ids.contains(&info.id))
        .collect();
    let name = &filter.name;
    let on = filter
        .pset
        .as_ref()
        .map_or(String::new(), |pset| format!(" in a set '{pset}'"));
    if with.is_empty() {
        return vec![if n == 1 {
            format!("The element that matches the other conditions has no property '{name}'{on}.")
        } else {
            format!(
                "None of the {n} elements that match the other conditions has a property '{name}'{on}."
            )
        }];
    }
    let Some(wanted) = &filter.value else {
        return Vec::new();
    };
    if wanted.is_empty() {
        // Asked for those without a value, and there are none.
        return vec![if n == 1 {
            format!("The element that matches the other conditions has a value for '{name}'{on}.")
        } else {
            format!(
                "All {n} elements that match the other conditions have a value for '{name}'{on}."
            )
        }];
    }
    let values = value_list(ask, &with, filter);
    let tail = if values.is_empty() {
        " They have no value.".to_string()
    } else {
        format!(" Values: {}.", quoted(&values))
    };
    let head = if !has_other_conditions(query) {
        format!("No element has the value '{wanted}' for '{name}'.")
    } else if n == 1 {
        format!(
            "The element that matches the other conditions does not have the value '{wanted}' for '{name}'."
        )
    } else {
        format!(
            "None of the {n} elements that match the other conditions has the value '{wanted}' for '{name}'."
        )
    };
    vec![head + &tail]
}

/// Whether the query has a condition other than the property.
fn has_other_conditions(query: &Query) -> bool {
    !query.types.is_empty()
        || query.name.is_some()
        || !query.global_ids.is_empty()
        || query.storey.is_some()
        || query.description.is_some()
}

/// The values of the filter's property that the entries have, as text: those that most entries
/// have first, equal counts in `str` order (v0.5.0).
fn value_list(ask: &Ask, entries: &[&ElementInfo], filter: &PropertyFilter) -> Vec<String> {
    let mut counts: FxHashMap<String, usize> = FxHashMap::default();
    for info in entries {
        for text in counted_values(ask, info, filter) {
            *counts.entry(text).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().map(|(text, _)| text).collect()
}

/// The distinct texts of the values that the filter counts for an entry: those of the property in
/// the sets of `pset` (or in any set). A type's value does not count when the entry's own set of
/// that name has the property, as the filter says (v0.5.0). Null and empty texts are left out.
fn counted_values(ask: &Ask, info: &ElementInfo, filter: &PropertyFilter) -> Vec<String> {
    let sets = ask.index.property_sets(ask.file, info.id);
    let mut out: Vec<String> = Vec::new();
    for set in &sets {
        let in_pset = filter
            .pset
            .as_deref()
            .is_none_or(|pset| same_text(&set.name, pset));
        if !in_pset || overridden(&sets, set, &filter.name) {
            continue;
        }
        for (name, value) in &set.properties {
            if !same_text(name, &filter.name) {
                continue;
            }
            if let Some(text) = value_text(value) {
                if !out.contains(&text) {
                    out.push(text);
                }
            }
        }
    }
    out
}

/// Whether a type's set does not count for the property `name`: the entry's own set of the same
/// name has a property of that name.
fn overridden(sets: &[PropertySet], set: &PropertySet, name: &str) -> bool {
    set.from_type
        && sets.iter().any(|own| {
            !own.from_type
                && same_text(&own.name, &set.name)
                && own.properties.iter().any(|(p, _)| same_text(p, name))
        })
}

/// A property value as the filter takes it: `true`, `false`, a number in `{}` form, or the text.
fn value_text(value: &PropValue) -> Option<String> {
    match value {
        PropValue::Bool(b) => Some(b.to_string()),
        PropValue::Int(i) => Some(i.to_string()),
        PropValue::Real(x) => Some(x.to_string()),
        PropValue::Text(text) => (!text.is_empty()).then(|| text.clone()),
        PropValue::Null => None,
    }
}

/// Whether a set has a property of this name, ignoring case.
fn has_property(set: &PropertySet, name: &str) -> bool {
    set.properties.iter().any(|(p, _)| same_text(p, name))
}

/// Case-insensitive equality, as the filter compares names.
fn same_text(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Hint 8: no hint so far, and the query has two conditions or more: how many entries each
/// condition matches alone.
/// `known_property` is the number of entries that have the property, when the query's property has
/// no value: that count is the property's own count, so it is not searched again (v0.5.0).
fn combined_hint(ask: &Ask, query: &Query, known_property: Option<usize>) -> Option<String> {
    let conditions = alone(query);
    if conditions.len() < 2 {
        return None;
    }
    // The contract's words: `the type matches 47, the name 3 and the storey 12`; the verb only
    // in the first part.
    let parts: Vec<String> = conditions
        .iter()
        .enumerate()
        .map(|(at, (label, probe))| {
            let count = match known_property {
                Some(known) if *label == PROPERTY_LABEL => known,
                _ => ask.count(probe),
            };
            if at == 0 {
                format!("{label} matches {count}")
            } else {
                format!("{label} {count}")
            }
        })
        .collect();
    Some(format!(
        "No element matches all conditions together. Alone, {}.",
        and_list(&parts)
    ))
}

/// Each condition of the query as a query of its own, with the words of hint 8.
fn alone(query: &Query) -> Vec<(&'static str, Query)> {
    let mut out = Vec::new();
    if !query.types.is_empty() {
        let probe = Query {
            types: query.types.clone(),
            ..Query::default()
        };
        out.push(("the type", probe));
    }
    if let Some(name) = &query.name {
        let probe = Query {
            name: Some(name.clone()),
            ..Query::default()
        };
        out.push(("the name", probe));
    }
    if !query.global_ids.is_empty() {
        let probe = Query {
            global_ids: query.global_ids.clone(),
            ..Query::default()
        };
        out.push(("the GlobalId", probe));
    }
    if let Some(storey) = &query.storey {
        let probe = Query {
            storey: Some(storey.clone()),
            ..Query::default()
        };
        out.push(("the storey", probe));
    }
    if let Some(text) = &query.description {
        let probe = Query {
            description: Some(text.clone()),
            ..Query::default()
        };
        out.push(("the description", probe));
    }
    if let Some(filter) = &query.property {
        let probe = Query {
            property: Some(filter.clone()),
            ..Query::default()
        };
        out.push((PROPERTY_LABEL, probe));
    }
    out
}

/// The hints of the clash set `label` ("A" or "B") that is built from `query`: when it is `empty`
/// why the query matches nothing, or else what its matches lack; otherwise the names of its lists
/// that match nothing. The query hints start with `Set A: ` or `Set B: ` (v0.5.0).
pub(crate) fn set_hints(
    index: &IfcIndex,
    file: &StepFile,
    query: &Query,
    label: &str,
    empty: bool,
) -> Vec<String> {
    let labelled = |hints: Vec<String>| -> Vec<String> {
        let hints = hints.into_iter();
        hints.map(|hint| format!("Set {label}: {hint}")).collect()
    };
    if !empty {
        return labelled(unmatched_hints(index, file, query, false));
    }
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
        return labelled(hints);
    }
    if query.limit == Some(0) {
        return vec![format!("Set {label} is empty because its limit is 0.")];
    }
    if !matches.iter().any(|info| in_elements(info)) {
        let mut hints = labelled(unmatched_hints(index, file, query, false));
        hints.push(format!(
            "Set {label} has only spaces, storeys, buildings or sites, which are not checked for clashes."
        ));
        return hints;
    }
    vec![format!("No element of set {label} has geometry.")]
}

/// (v0.5.0) Says that elements of a clash set have no shape of their own and that their parts are
/// checked instead, because the sizes of the sets and the names in the report are then those of
/// the parts.
pub(crate) fn checked_by_parts(label: &str, elements: usize, parts: usize) -> String {
    let (count, whose) = match elements {
        1 => ("1 element".to_string(), "has no shape of its own, so its"),
        n => (
            format!("{n} elements"),
            "have no shape of their own, so their",
        ),
    };
    let checked = match parts {
        1 => "1 part is".to_string(),
        n => format!("{n} parts are"),
    };
    format!("{count} of set {label} {whose} {checked} checked.")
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
        .map(|name| format!("'{}'", shortened(name.as_ref())))
        .collect();
    let mut text = shown.join(", ");
    if names.len() > MAX_NAMES {
        text.push_str(&format!(" and {} more", names.len() - MAX_NAMES));
    }
    text
}

/// A text cut to a length that fits into a sentence.
fn shortened(text: &str) -> String {
    const LONGEST: usize = 80;
    if text.chars().count() <= LONGEST {
        return text.to_owned();
    }
    let start: String = text.chars().take(LONGEST - 3).collect();
    format!("{start}...")
}

/// Names in single quotes joined as an English alternative: `'a'`, `'a' or 'b'`, `'a', 'b' or 'c'`.
fn or_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    joined(&quoted, "or")
}

/// Parts joined as an English list, with `word` before the last: `a`, `a and b`, `a, b and c`.
fn and_list(parts: &[String]) -> String {
    joined(parts, "and")
}

fn joined(parts: &[String], word: &str) -> String {
    match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, init)) => format!("{} {word} {last}", init.join(", ")),
        None => String::new(),
    }
}
