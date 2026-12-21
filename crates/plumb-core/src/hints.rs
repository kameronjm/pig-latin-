//! (v0.5.0) Hints: plain sentences that say why a question found nothing, so that an empty answer
//! is not read as "all clear". Contract: docs/ARCHITECTURE.md, "Hints".

use plumb_ifc::{type_matches, IfcIndex, PropertyFilter, Query};
use plumb_step::StepFile;
use rustc_hash::FxHashSet;

/// Most names one hint lists; the rest are counted.
const MAX_NAMES: usize = 20;

/// Says that a model has no storeys, so a storey filter cannot match.
const NO_STOREYS: &str = "This model has no storeys, so a storey filter matches nothing. In a Revit model the property 'Base Constraint' may name the level.";

/// Says that a Revit file gave no elements, which is usually a family file.
const REVIT_NO_ELEMENTS: &str = "No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty.";

/// The hints of a model summary, in the contract's order.
pub(crate) fn summary_hints(
    revit: bool,
    elements: usize,
    storeys: usize,
    box_shapes: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    if revit && elements == 0 {
        out.push(REVIT_NO_ELEMENTS.to_string());
    }
    if elements > 0 && storeys == 0 {
        out.push(NO_STOREYS.to_string());
    }
    if box_shapes > 0 {
        out.push(format!(
            "{box_shapes} of {elements} elements are drawn as their bounding box, because rvt-rs could not decode their shape. A clash with one of them is a possible clash."
        ));
    }
    out
}

/// The hints of a query that matches no entry, in the contract's order. The caller checks that
/// nothing matches; the limit of `query` is not used here.
pub(crate) fn query_hints(index: &IfcIndex, file: &StepFile, query: &Query) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(wanted) = &query.storey {
        let storeys = index.storeys();
        if storeys.is_empty() {
            out.push(NO_STOREYS.to_string());
        } else if !storeys
            .iter()
            .any(|s| s.name.as_deref().is_some_and(|n| contains_ci(n, wanted)))
        {
            let names: Vec<&str> = storeys.iter().filter_map(|s| s.name.as_deref()).collect();
            let mut text = format!("No storey is called '{wanted}'.");
            if !names.is_empty() {
                text.push_str(&format!(" Storeys in this model: {}.", quoted(&names)));
            }
            out.push(text);
        }
    }
    if !query.types.is_empty() {
        let present: FxHashSet<&str> = index
            .elements()
            .iter()
            .chain(index.spatial())
            .map(|info| info.ifc_type.as_str())
            .collect();
        let unknown: Vec<&str> = query
            .types
            .iter()
            .map(String::as_str)
            .filter(|t| !present.iter().any(|ty| type_matches(t, ty)))
            .collect();
        if !unknown.is_empty() {
            let known: Vec<String> = index
                .counts_by_type()
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            let mut text = format!("No element is of type {}.", quoted(&unknown));
            if !known.is_empty() {
                text.push_str(&format!(" Types in this model: {}.", quoted(&known)));
            }
            out.push(text);
        }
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

/// The hints of an empty clash set `label` ("A" or "B") that is built from `query`: the query
/// hints when nothing matches the query, else a sentence that the matches have no geometry.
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
    if index.search(file, &unlimited).is_empty() {
        query_hints(index, file, query)
    } else {
        vec![format!("No element of set {label} has geometry.")]
    }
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
