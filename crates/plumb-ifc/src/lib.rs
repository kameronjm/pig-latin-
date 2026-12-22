#![forbid(unsafe_code)]
//! plumb-ifc: IFC semantics: element index, spatial tree, properties, search, units, GUIDs.
//!
//! Contract: docs/ARCHITECTURE.md, section "plumb-ifc".

mod schema;
mod tables;

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::hash_map::Entry;
use std::sync::OnceLock;

use plumb_step::{Entity, EntityId, StepFile, Value};
use rustc_hash::{FxHashMap, FxHashSet};

/// Maximum number of steps when walking aggregation or storey chains.
const MAX_STEPS: usize = 64;
/// Maximum nesting depth of containment resolution.
const MAX_DEPTH: usize = 64;
/// Maximum nesting depth of conversion-based units.
const MAX_UNIT_DEPTH: u32 = 8;

/// ASCII-uppercased copy of `s`, borrowed when it is already free of lowercase letters.
fn upper(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_lowercase()) {
        Cow::Owned(s.to_ascii_uppercase())
    } else {
        Cow::Borrowed(s)
    }
}

/// Canonical name table, keyed by upper-case IFC type name.
fn canonical_map() -> &'static FxHashMap<&'static str, &'static str> {
    static MAP: OnceLock<FxHashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| tables::CANONICAL.iter().copied().collect())
}

/// What a product type is for plumb.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A site, a building, a storey, a room and the like.
    Spatial,
    /// A hole in an element.
    Opening,
    /// Where a pipe or a cable is connected.
    Port,
    Other,
}

/// A row of the schema table.
struct ProductType {
    name: &'static str,
    parents: &'static [&'static str],
    /// The same in IFC2X3.
    old_parents: &'static [&'static str],
    kind: Kind,
}

/// The product types of the IFC schemas, keyed by upper-case name (v0.5.0).
fn product_types() -> &'static FxHashMap<String, ProductType> {
    static MAP: OnceLock<FxHashMap<String, ProductType>> = OnceLock::new();
    MAP.get_or_init(|| {
        let parents: FxHashMap<&str, &[&str]> = schema::PRODUCTS.iter().copied().collect();
        let old: FxHashMap<&str, &[&str]> = schema::OLD_PARENTS.iter().copied().collect();
        let is_a = |name: &str, group: &str| {
            let mut todo = vec![name];
            while let Some(name) = todo.pop() {
                if name == group {
                    return true;
                }
                todo.extend(parents.get(name).copied().unwrap_or_default());
            }
            false
        };
        let rows = schema::PRODUCTS.iter().map(|&(name, parents)| {
            let kind =
                if is_a(name, "IfcSpatialElement") || is_a(name, "IfcSpatialStructureElement") {
                    Kind::Spatial
                } else if is_a(name, "IfcFeatureElementSubtraction") {
                    Kind::Opening
                } else if is_a(name, "IfcPort") {
                    Kind::Port
                } else {
                    Kind::Other
                };
            let row = ProductType {
                name,
                parents,
                old_parents: old.get(name).copied().unwrap_or(parents),
                kind,
            };
            (name.to_ascii_uppercase(), row)
        });
        rows.collect()
    })
}

/// What a type is, if it is a product type.
fn kind_of(type_name: &str) -> Option<Kind> {
    product_types()
        .get(&*upper(type_name))
        .map(|product| product.kind)
}

/// `"WALL"` -> `"Wall"`: first character upper case, the rest lower case.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::with_capacity(s.len());
            out.push(first.to_ascii_uppercase());
            out.push_str(&chars.as_str().to_ascii_lowercase());
            out
        }
    }
}

/// Canonical IFC CamelCase name for an upper-case type name, e.g. `IFCWALL` -> `IfcWall`.
pub fn canonical_type_name(type_name: &str) -> String {
    if let Some(canonical) = known_type_name(type_name) {
        return canonical.to_string();
    }
    let up = upper(type_name);
    match up.strip_prefix("IFC") {
        Some(rest) => format!("Ifc{}", capitalize(rest)),
        None => capitalize(&up),
    }
}

/// (v0.5.0) The canonical name when plumb's table has the type, whatever its case; `None` for a
/// type whose spelling plumb can only guess.
pub fn known_type_name(type_name: &str) -> Option<&'static str> {
    let up = upper(type_name);
    let product = || product_types().get(&*up).map(|product| product.name);
    canonical_map().get(&*up).copied().or_else(product)
}

/// True for the types whose first argument is a text that is no GlobalId (v0.5.0), such as the
/// name of a style. The text may have the length and the letters of a GlobalId all the same.
pub fn starts_with_text(type_name: &str) -> bool {
    schema::TEXT_FIRST
        .binary_search(&&*upper(type_name))
        .is_ok()
}

/// True for product types (spatial and opening types included), but not for ports.
pub fn is_product_type(type_name: &str) -> bool {
    kind_of(type_name).is_some_and(|kind| kind != Kind::Port)
}

/// True for IfcSite, IfcBuilding, IfcBuildingStorey, IfcSpace and similar.
pub fn is_spatial_type(type_name: &str) -> bool {
    kind_of(type_name) == Some(Kind::Spatial)
}

/// True for IfcOpeningElement, IfcVoidingFeature and the other types that take something away.
pub fn is_opening_type(type_name: &str) -> bool {
    kind_of(type_name) == Some(Kind::Opening)
}

/// True if `query` equals `type_name` or names a type that it is derived from in IFC4 or IFC4X3
/// (v0.5.0), or a group of types.
pub fn type_matches(query: &str, type_name: &str) -> bool {
    type_matches_in(false, query, type_name)
}

/// `type_matches` for a file of IFC2X3 when `old` is true (v0.5.0), which derives some types from
/// others than the later versions do: there a reinforcing bar is a building element.
fn type_matches_in(old: bool, query: &str, type_name: &str) -> bool {
    if query.eq_ignore_ascii_case(type_name) {
        return true;
    }
    match &*upper(query) {
        "IFCPRODUCT" | "IFCOBJECT" | "IFCOBJECTDEFINITION" | "IFCROOT" => {
            is_product_type(type_name)
        }
        "IFCSPATIALELEMENT" => is_spatial_type(type_name),
        _ => {
            // Up from the type to all those that it is derived from.
            let mut todo = vec![type_name];
            while let Some(name) = todo.pop() {
                if name.eq_ignore_ascii_case(query) {
                    return true;
                }
                if let Some(product) = product_types().get(&*upper(name)) {
                    todo.extend(if old {
                        product.old_parents
                    } else {
                        product.parents
                    });
                }
            }
            false
        }
    }
}

/// Scale factor of an SI prefix, e.g. `MILLI` -> 1e-3.
fn prefix_scale(prefix: &str) -> Option<f64> {
    Some(match prefix {
        "EXA" => 1e18,
        "PETA" => 1e15,
        "TERA" => 1e12,
        "GIGA" => 1e9,
        "MEGA" => 1e6,
        "KILO" => 1e3,
        "HECTO" => 1e2,
        "DECA" => 1e1,
        "DECI" => 1e-1,
        "CENTI" => 1e-2,
        "MILLI" => 1e-3,
        "MICRO" => 1e-6,
        "NANO" => 1e-9,
        "PICO" => 1e-12,
        "FEMTO" => 1e-15,
        "ATTO" => 1e-18,
        _ => return None,
    })
}

/// Base units per unit of a unit entity (IFCSIUNIT or IFCCONVERSIONBASEDUNIT).
/// `si_name` is the SI base name the unit must carry (`METRE` or `RADIAN`).
fn unit_scale(file: &StepFile, unit: &Entity, si_name: &str, depth: u32) -> f64 {
    if depth > MAX_UNIT_DEPTH {
        return 1.0;
    }
    if unit.is("IFCSIUNIT") {
        if unit.arg(3).and_then(Value::as_enum) != Some(si_name) {
            return 1.0;
        }
        return match unit.arg(2).and_then(Value::as_enum) {
            None => 1.0,
            Some(prefix) => prefix_scale(prefix).unwrap_or(1.0),
        };
    }
    if unit.is("IFCCONVERSIONBASEDUNIT") {
        let Some(measure) = unit.ref_at(3).and_then(|id| file.get(id)) else {
            return 1.0;
        };
        if !measure.is("IFCMEASUREWITHUNIT") {
            return 1.0;
        }
        let Some(value) = measure.arg(0).and_then(Value::as_f64) else {
            return 1.0;
        };
        let component = match measure.ref_at(1).and_then(|id| file.get(id)) {
            Some(component) => unit_scale(file, component, si_name, depth + 1),
            None => 1.0,
        };
        let factor = value * component;
        return if factor.is_finite() && factor > 0.0 {
            factor
        } else {
            1.0
        };
    }
    1.0
}

/// Metres per model length unit of the file (1.0 if unknown).
pub fn length_unit_scale(file: &StepFile) -> f64 {
    assigned_unit_scale(file, "LENGTHUNIT", "METRE")
}

/// Radians per model plane-angle unit of the file (1.0 if unknown).
///
/// Same rules as [`length_unit_scale`], for `PLANEANGLEUNIT` units and the SI name `RADIAN`.
/// Revit and ArchiCAD declare degrees, which gives `0.0174532925199433`.
pub fn plane_angle_unit_scale(file: &StepFile) -> f64 {
    assigned_unit_scale(file, "PLANEANGLEUNIT", "RADIAN")
}

/// Base units per model unit of `unit_type` (e.g. `LENGTHUNIT`) under the file's
/// unit assignment: the project's assignment, else the first one, else 1.0.
fn assigned_unit_scale(file: &StepFile, unit_type: &str, si_name: &str) -> f64 {
    let assignment = file
        .iter()
        .find(|e| e.is("IFCPROJECT"))
        .and_then(|project| project.ref_at(8))
        .and_then(|id| file.get(id))
        .filter(|e| e.is("IFCUNITASSIGNMENT"))
        .or_else(|| file.iter().find(|e| e.is("IFCUNITASSIGNMENT")));
    let Some(assignment) = assignment else {
        return 1.0;
    };
    let Some(units) = assignment.list_at(0) else {
        return 1.0;
    };
    for unit_ref in units {
        let Some(unit) = unit_ref.as_ref_id().and_then(|id| file.get(id)) else {
            continue;
        };
        if unit.arg(1).and_then(Value::as_enum) == Some(unit_type) {
            return unit_scale(file, unit, si_name, 0);
        }
    }
    1.0
}

/// One element (product) of the model.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementInfo {
    pub id: EntityId,
    pub global_id: String,
    /// Canonical, e.g. "IfcWallStandardCase".
    pub ifc_type: String,
    pub name: Option<String>,
    pub object_type: Option<String>,
    /// Elements only; spatial entries have `None`.
    pub tag: Option<String>,
    /// Containing spatial element.
    pub container: Option<EntityId>,
    /// Containing IfcBuildingStorey.
    pub storey: Option<EntityId>,
}

/// Numeric elevation order: `-0.0` and `0.0` tie (they are equal), everything else
/// by `total_cmp`, so the order stays total for non-NaN values.
fn cmp_elevation(x: f64, y: f64) -> Ordering {
    if x == y {
        Ordering::Equal
    } else {
        x.total_cmp(&y)
    }
}

/// A building storey with its elevation.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StoreyInfo {
    pub id: EntityId,
    pub global_id: String,
    pub name: Option<String>,
    /// Model units, from IfcBuildingStorey argument 9.
    pub elevation: Option<f64>,
}

/// A property value.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum PropValue {
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(String),
    Null,
}

/// A property set (occurrence or type).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PropertySet {
    pub id: EntityId,
    pub name: String,
    /// Serialized as an object, in this order; of several with one name, only the first (v0.5.0).
    #[serde(serialize_with = "as_object")]
    pub properties: Vec<(String, PropValue)>,
    /// True if inherited from the element's type object.
    pub from_type: bool,
}

/// A material of an element (v0.5.0).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Material {
    pub name: String,
    /// Thickness of a layer, model units; not serialized for a material that is not a layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
}

/// Serializes properties as an object (v0.5.0).
fn as_object<S: serde::Serializer>(
    properties: &[(String, PropValue)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut seen = FxHashSet::default();
    let mut map = serializer.serialize_map(None)?;
    for (name, value) in properties {
        if seen.insert(name) {
            map.serialize_entry(name, value)?;
        }
    }
    map.end()
}

/// Search filter. Absent or empty fields match everything.
///
/// `Deserialize` is implemented by hand (strict JSON form, v0.4.3): the input must be a JSON
/// object, and a key that is not a field is an error naming it.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Query {
    pub types: Vec<String>,
    pub name: Option<String>,
    pub global_ids: Vec<String>,
    pub storey: Option<String>,
    /// (v0.5.0) Part of the description.
    pub description: Option<String>,
    pub property: Option<PropertyFilter>,
    pub limit: Option<usize>,
}

/// Property match: name required, pset and value optional.
///
/// `Deserialize` is implemented by hand (strict JSON form, v0.4.3): the input must be a JSON
/// object, and a key that is not a field is an error naming it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PropertyFilter {
    pub pset: Option<String>,
    pub name: String,
    pub value: Option<String>,
}

/// Private mirror of [`Query`] that does the field-level work for its `Deserialize` impl.
/// Unknown keys are rejected; the fields and defaults are those of `Query`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryMirror {
    #[serde(default)]
    types: Vec<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    global_ids: Vec<String>,
    #[serde(default)]
    storey: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    property: Option<PropertyFilter>,
    #[serde(default)]
    limit: Option<usize>,
}

/// Private mirror of [`PropertyFilter`] that does the field-level work for its `Deserialize`
/// impl. Unknown keys are rejected; the fields and defaults are those of `PropertyFilter`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PropertyFilterMirror {
    #[serde(default)]
    pset: Option<String>,
    name: String,
    #[serde(default)]
    value: Option<String>,
}

/// Visitor that accepts only a JSON object (a map) and hands it to the mirror type `M`.
/// A JSON array, string, number or boolean is an invalid-type error, as `expecting` says.
struct MapOnly<M> {
    expecting: &'static str,
    marker: std::marker::PhantomData<M>,
}

impl<'de, M: serde::Deserialize<'de>> serde::de::Visitor<'de> for MapOnly<M> {
    type Value = M;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_map<A>(self, map: A) -> Result<M, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        M::deserialize(serde::de::value::MapAccessDeserializer::new(map))
    }
}

/// Reads an `M` through `deserialize_map`, so that only a JSON object reaches its derived impl.
fn deserialize_object<'de, D, M>(deserializer: D, expecting: &'static str) -> Result<M, D::Error>
where
    D: serde::Deserializer<'de>,
    M: serde::Deserialize<'de>,
{
    deserializer.deserialize_map(MapOnly {
        expecting,
        marker: std::marker::PhantomData,
    })
}

/// A text of the JSON form that is not empty: an empty one means the same as none (v0.5.0).
fn given(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.is_empty())
}

impl From<PropertyFilterMirror> for PropertyFilter {
    /// An empty value stays: it asks for the elements without a value.
    fn from(mirror: PropertyFilterMirror) -> Self {
        Self {
            pset: given(mirror.pset),
            name: mirror.name,
            value: mirror.value,
        }
    }
}

impl From<QueryMirror> for Query {
    /// Blank entries of the lists mean nothing, and a property without a name is none when it says
    /// nothing else either.
    fn from(mirror: QueryMirror) -> Self {
        let listed = |mut list: Vec<String>| {
            list.retain(|text| !text.trim().is_empty());
            list
        };
        Self {
            types: listed(mirror.types),
            name: given(mirror.name),
            global_ids: listed(mirror.global_ids),
            storey: given(mirror.storey),
            description: given(mirror.description),
            property: mirror.property.filter(|filter| !filter.is_blank()),
            limit: mirror.limit,
        }
    }
}

impl PropertyFilter {
    /// Whether it says nothing at all, as in a form that nobody filled in.
    fn is_blank(&self) -> bool {
        let empty = |text: &Option<String>| text.as_deref().unwrap_or("").is_empty();
        self.name.is_empty() && empty(&self.pset) && empty(&self.value)
    }
}

impl<'de> serde::Deserialize<'de> for Query {
    /// Reads a JSON object with the fields of `Query`; a JSON array or an unknown key is an error.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserialize_object::<D, QueryMirror>(deserializer, "a Query object").map(Query::from)
    }
}

impl<'de> serde::Deserialize<'de> for PropertyFilter {
    /// Reads a JSON object with the fields of `PropertyFilter`; a JSON array or an unknown key
    /// is an error.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserialize_object::<D, PropertyFilterMirror>(deserializer, "a PropertyFilter object")
            .map(PropertyFilter::from)
    }
}

/// Relationship lookup tables, built once per file.
#[derive(Debug, Clone, Default)]
struct Links {
    /// Element -> containing structure (first IfcRelContainedInSpatialStructure wins).
    containment: FxHashMap<EntityId, EntityId>,
    /// Child -> aggregating parent (first IfcRelAggregates wins).
    aggregates: FxHashMap<EntityId, EntityId>,
    /// (v0.5.0) Parent -> its parts, over every IfcRelAggregates, in file order.
    parts: FxHashMap<EntityId, Vec<EntityId>>,
    /// (v0.5.0) Object or type object -> its material (first IfcRelAssociatesMaterial wins).
    materials: FxHashMap<EntityId, EntityId>,
    /// Opening -> host element (first IfcRelVoidsElement wins).
    voids: FxHashMap<EntityId, EntityId>,
    /// (v0.5.0) Host element -> its openings, in file order.
    openings: FxHashMap<EntityId, Vec<EntityId>>,
    /// Filler -> host, for fillers of openings that have a host (first wins).
    fill_host: FxHashMap<EntityId, EntityId>,
    /// Object -> IfcRelDefinesByProperties ids, in file order.
    defines_props: FxHashMap<EntityId, Vec<EntityId>>,
    /// Object -> type object ids, in file order.
    defines_type: FxHashMap<EntityId, Vec<EntityId>>,
}

/// Element index built once per file.
#[derive(Debug, Clone)]
pub struct IfcIndex {
    schema: String,
    length_scale: f64,
    angle_scale: f64,
    elements: Vec<ElementInfo>,
    spatial: Vec<ElementInfo>,
    fills: Vec<(EntityId, EntityId)>,
    /// (v0.5.0) The opening of each pair of `fills`.
    filled: Vec<EntityId>,
    /// (v0.5.0) Pairs of elements that the file joins, each once, smaller id first, sorted.
    joined: Vec<(EntityId, EntityId)>,
    storeys: Vec<StoreyInfo>,
    /// (v0.5.0) In a model without storeys: the level that an element names in a property.
    levels: FxHashMap<EntityId, String>,
    element_pos: FxHashMap<EntityId, usize>,
    spatial_pos: FxHashMap<EntityId, usize>,
    /// GlobalId -> (is spatial, index into that list); first in file order wins.
    global_pos: FxHashMap<String, (bool, usize)>,
    /// (v0.5.0) Elements drawn as their bounding box (see `is_box_shape`).
    box_ids: FxHashSet<EntityId>,
    /// (v0.5.0) Revit ElementId -> entry; elements() before spatial(), first in order wins.
    element_ids: FxHashMap<i64, EntityId>,
    /// (v0.5.0) The first IfcProject.
    project: Option<EntityId>,
    links: Links,
}

/// (v0.5.0) The occurrence property set in which rvt-rs keeps Revit's constraints, and the
/// properties of it that name the level of an element, the most telling first.
const CONSTRAINTS_SET: &str = "Constraints";
pub const LEVEL_PROPERTIES: [&str; 4] =
    ["Reference Level", "Level", "Base Level", "Base Constraint"];

/// (v0.5.0) The occurrence property set rvt-rs writes for the geometry of each element.
const RECORD_SET: &str = "RvtElementRecordGeometry";

/// (v0.5.0) The `BodySource` texts that mark a bounding box: rvt-rs's `bounding_box_bodies`, and
/// the box of a family instance that stands at an angle, such as a tree, turned to that angle.
const BOX_BODIES: [&str; 3] = [
    "partition_element_record_bbox",
    "partition_beam_box_along_axis",
    "partition_family_instance_turned_box",
];

/// (v0.5.0) What one `RvtElementRecordGeometry` set says: whether its elements are bounding boxes,
/// and the Revit ElementId it gives.
#[derive(Debug, Clone, Copy, Default)]
struct RecordSet {
    box_body: bool,
    element_id: Option<i64>,
}

/// (v0.5.0) Reads a property set. A set that is not `RvtElementRecordGeometry`, or a missing
/// one, says nothing. Only single-value properties count.
fn record_set(file: &StepFile, id: EntityId) -> RecordSet {
    let mut out = RecordSet::default();
    let Some(set) = file.get(id) else {
        return out;
    };
    if !set.is("IFCPROPERTYSET") || set.str_at(2) != Some(RECORD_SET) {
        return out;
    }
    let mut resolved = false;
    for p in refs_of(set.arg(4)).into_iter().filter_map(|p| file.get(p)) {
        if !p.is("IFCPROPERTYSINGLEVALUE") {
            continue;
        }
        match p.str_at(0) {
            Some("BodySource") => {
                out.box_body |= text_of(p.arg(2)).is_some_and(|t| BOX_BODIES.contains(&t));
            }
            Some("ProfileResolved") => {
                resolved |=
                    matches!(p.arg(2).map(untyped), Some(Value::Enum(s)) if s.as_str() == "T");
            }
            Some("ElementId") if out.element_id.is_none() => {
                if let Some(Value::Integer(i)) = p.arg(2).map(untyped) {
                    out.element_id = Some(*i);
                }
            }
            _ => {}
        }
    }
    out.box_body &= !resolved;
    out
}

/// (v0.5.0) The text of `IFCTEXT('..')`, `IFCLABEL('..')` or a plain string value.
fn text_of(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::Typed(kind, inner) if kind == "IFCTEXT" || kind == "IFCLABEL" => match &**inner {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        },
        Value::String(s) => Some(s.as_str()),
        _ => None,
    }
}

/// Argument references: a single `Ref` or the `Ref`s of a list.
fn refs_of(value: Option<&Value>) -> Vec<EntityId> {
    match value {
        Some(Value::Ref(id)) => vec![*id],
        Some(Value::List(items)) => items.iter().filter_map(Value::as_ref_id).collect(),
        _ => Vec::new(),
    }
}

/// Appends `id` unless it is already the last element.
fn push_unique(list: &mut Vec<EntityId>, id: EntityId) {
    if list.last() != Some(&id) {
        list.push(id);
    }
}

/// The value with any `Typed` wrappers removed.
fn untyped(value: &Value) -> &Value {
    let mut v = value;
    while let Value::Typed(_, inner) = v {
        v = &**inner;
    }
    v
}

fn is_type(file: &StepFile, id: EntityId, type_name: &str) -> bool {
    file.get(id).is_some_and(|e| e.is(type_name))
}

fn is_spatial_entity(file: &StepFile, id: EntityId) -> bool {
    file.get(id).is_some_and(|e| is_spatial_type(&e.type_name))
}

fn is_product_entity(file: &StepFile, id: EntityId) -> bool {
    file.get(id).is_some_and(|e| is_product_type(&e.type_name))
}

/// Container of a product: containment, then aggregating non-spatial product parent,
/// then the host of an opening it fills. Cycle-safe through `visited` and `depth`.
fn resolve_container(
    file: &StepFile,
    links: &Links,
    id: EntityId,
    depth: usize,
    visited: &mut Vec<EntityId>,
) -> Option<EntityId> {
    if depth > MAX_DEPTH || visited.contains(&id) {
        return None;
    }
    visited.push(id);
    if let Some(&structure) = links.containment.get(&id) {
        return Some(structure);
    }
    if let Some(&parent) = links.aggregates.get(&id) {
        if is_spatial_entity(file, parent) {
            return Some(parent);
        }
        if is_product_entity(file, parent) {
            if let Some(found) = resolve_container(file, links, parent, depth + 1, visited) {
                return Some(found);
            }
        }
    }
    if let Some(&host) = links.fill_host.get(&id) {
        return resolve_container(file, links, host, depth + 1, visited);
    }
    None
}

/// (v0.5.0) What a file says about elements that are joined to each other: pipes and fittings by
/// their ports, walls at a corner, a beam and its column.
#[derive(Default)]
struct Joints {
    /// Port -> the element it belongs to.
    ports: FxHashMap<EntityId, EntityId>,
    /// The two ports of a joint, and the element that realizes it, such as a gasket.
    port_pairs: Vec<(EntityId, EntityId, Option<EntityId>)>,
    /// Elements that a relationship joins directly.
    pairs: Vec<(EntityId, EntityId)>,
}

impl Joints {
    /// Takes note of a relationship that joins elements; anything else is ignored.
    fn read(&mut self, e: &Entity) {
        if e.is("IFCRELNESTS") {
            // Since IFC4 an element nests its ports. Other nested things are never a port of a
            // joint, so they do no harm here.
            if let Some(owner) = e.ref_at(4) {
                for port in refs_of(e.arg(5)) {
                    self.ports.entry(port).or_insert(owner);
                }
            }
        } else if e.is("IFCRELCONNECTSPORTTOELEMENT") {
            if let (Some(port), Some(owner)) = (e.ref_at(4), e.ref_at(5)) {
                self.ports.entry(port).or_insert(owner);
            }
        } else if e.is("IFCRELCONNECTSPORTS") {
            if let (Some(a), Some(b)) = (e.ref_at(4), e.ref_at(5)) {
                self.port_pairs.push((a, b, e.ref_at(6)));
            }
        } else if e.is("IFCRELCONNECTSELEMENTS")
            || e.is("IFCRELCONNECTSPATHELEMENTS")
            || e.is("IFCRELCONNECTSWITHREALIZINGELEMENTS")
        {
            if let (Some(a), Some(b)) = (e.ref_at(5), e.ref_at(6)) {
                self.pairs.push((a, b));
                if e.is("IFCRELCONNECTSWITHREALIZINGELEMENTS") {
                    for part in refs_of(e.arg(7)) {
                        self.pairs.extend([(a, part), (b, part)]);
                    }
                }
            }
        } else if e.is("IFCRELCOVERSBLDGELEMENTS") {
            // A finish and the wall, slab or duct that it is laid on.
            if let Some(covered) = e.ref_at(4) {
                let coverings = refs_of(e.arg(5)).into_iter();
                self.pairs
                    .extend(coverings.map(|covering| (covered, covering)));
            }
        }
    }

    /// Every pair once, smaller id first, sorted. An element is not joined to itself.
    fn pairs(self) -> Vec<(EntityId, EntityId)> {
        let mut out = self.pairs;
        for (a, b, realizing) in self.port_pairs {
            let (a, b) = (self.ports.get(&a), self.ports.get(&b));
            if let (Some(&a), Some(&b)) = (a, b) {
                out.push((a, b));
            }
            for owner in [a, b].into_iter().flatten() {
                out.extend(realizing.map(|part| (*owner, part)));
            }
        }
        for pair in &mut out {
            *pair = (pair.0.min(pair.1), pair.0.max(pair.1));
        }
        out.retain(|(a, b)| a != b);
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// (v0.5.0) The level that an element names in its own set `Constraints`.
fn named_level(file: &StepFile, links: &Links, id: EntityId) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for rel in links.defines_props.get(&id).into_iter().flatten() {
        for set in refs_of(file.get(*rel).and_then(|rel| rel.arg(5))) {
            let Some(set) = file.get(set) else {
                continue;
            };
            if !set.is("IFCPROPERTYSET") || set.str_at(2) != Some(CONSTRAINTS_SET) {
                continue;
            }
            for p in refs_of(set.arg(4)).into_iter().filter_map(|p| file.get(p)) {
                let Some(rank) = LEVEL_PROPERTIES
                    .iter()
                    .position(|name| p.str_at(0) == Some(*name))
                else {
                    continue;
                };
                if best.as_ref().is_some_and(|(so_far, _)| *so_far <= rank) {
                    continue;
                }
                if let Some((_, PropValue::Text(text))) = property_entry(p) {
                    if !text.trim().is_empty() {
                        best = Some((rank, text));
                    }
                }
            }
        }
    }
    best.map(|(_, text)| text)
}

/// First IfcBuildingStorey reached from `start` by following aggregation parents.
fn storey_of(file: &StepFile, links: &Links, start: Option<EntityId>) -> Option<EntityId> {
    let mut current = start;
    for _ in 0..MAX_STEPS {
        let id = current?;
        if is_type(file, id, "IFCBUILDINGSTOREY") {
            return Some(id);
        }
        current = links.aggregates.get(&id).copied();
    }
    None
}

/// Builds a PropertySet from an IFCPROPERTYSET or IFCELEMENTQUANTITY entity.
fn property_set(file: &StepFile, id: EntityId, from_type: bool) -> Option<PropertySet> {
    let e = file.get(id)?;
    let (name, properties) = if e.is("IFCPROPERTYSET") {
        let properties = refs_of(e.arg(4))
            .into_iter()
            .filter_map(|p| file.get(p))
            .filter_map(property_entry)
            .collect();
        (e.str_at(2).unwrap_or("").to_owned(), properties)
    } else if e.is("IFCELEMENTQUANTITY") {
        let properties = refs_of(e.arg(5))
            .into_iter()
            .filter_map(|q| file.get(q))
            .filter_map(quantity_entry)
            .collect();
        (e.str_at(2).unwrap_or("").to_owned(), properties)
    } else {
        return None;
    };
    Some(PropertySet {
        id,
        name,
        properties,
        from_type,
    })
}

/// A property (IfcProperty subtype) as (name, value). Unnamed properties are skipped.
fn property_entry(p: &Entity) -> Option<(String, PropValue)> {
    let name = p.str_at(0)?.to_owned();
    let value = if p.is("IFCPROPERTYSINGLEVALUE") {
        single_value(p.arg(2))
    } else if p.is("IFCPROPERTYENUMERATEDVALUE") {
        enumerated_value(p.arg(2))
    } else {
        PropValue::Null
    };
    Some((name, value))
}

fn single_value(value: Option<&Value>) -> PropValue {
    match value.map(untyped) {
        None | Some(Value::Null) | Some(Value::Derived) => PropValue::Null,
        Some(Value::Integer(i)) => PropValue::Int(*i),
        // JSON has no number for what is out of range: the text says so in both outputs.
        Some(Value::Real(x)) if !x.is_finite() => PropValue::Text(x.to_string()),
        Some(Value::Real(x)) => PropValue::Real(*x),
        Some(Value::String(s)) => PropValue::Text(s.clone()),
        Some(Value::Enum(s)) => match s.as_str() {
            "T" => PropValue::Bool(true),
            "F" => PropValue::Bool(false),
            "U" => PropValue::Null,
            other => PropValue::Text(other.to_owned()),
        },
        Some(_) => PropValue::Null,
    }
}

fn enumerated_value(value: Option<&Value>) -> PropValue {
    let Some(items) = value.and_then(Value::as_list) else {
        return PropValue::Null;
    };
    let parts: Vec<String> = items
        .iter()
        .filter_map(|item| match untyped(item) {
            Value::String(s) | Value::Enum(s) => Some(s.clone()),
            Value::Integer(i) => Some(i.to_string()),
            Value::Real(x) => Some(x.to_string()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        PropValue::Null
    } else {
        PropValue::Text(parts.join(", "))
    }
}

/// A quantity as (name, value). Unnamed quantities are skipped.
fn quantity_entry(q: &Entity) -> Option<(String, PropValue)> {
    let name = q.str_at(0)?.to_owned();
    let is_quantity = [
        "IFCQUANTITYLENGTH",
        "IFCQUANTITYAREA",
        "IFCQUANTITYVOLUME",
        "IFCQUANTITYCOUNT",
        "IFCQUANTITYWEIGHT",
        "IFCQUANTITYTIME",
    ]
    .iter()
    .any(|t| q.is(t));
    let value = match q.f64_at(3) {
        Some(x) if is_quantity => PropValue::Real(x),
        _ => PropValue::Null,
    };
    Some((name, value))
}

/// (v0.5.0) Appends the materials that the IfcMaterialSelect entity `id` stands for. An entry
/// without a name is left out, and so is what lies deeper than any schema allows.
fn collect_materials(
    file: &StepFile,
    id: EntityId,
    thickness: Option<f64>,
    depth: usize,
    out: &mut Vec<Material>,
) {
    let Some(e) = file.get(id) else {
        return;
    };
    if depth > 4 {
        return;
    }
    let mut follow = |refs: Vec<EntityId>, thickness: Option<f64>| {
        for next in refs {
            collect_materials(file, next, thickness, depth + 1, out);
        }
    };
    match upper(&e.type_name).as_ref() {
        "IFCMATERIALLAYERSETUSAGE"
        | "IFCMATERIALPROFILESETUSAGE"
        | "IFCMATERIALPROFILESETUSAGETAPERING"
        | "IFCMATERIALLIST"
        | "IFCMATERIALLAYERSET" => follow(refs_of(e.arg(0)), None),
        "IFCMATERIALPROFILESET" | "IFCMATERIALCONSTITUENTSET" => follow(refs_of(e.arg(2)), None),
        "IFCMATERIALLAYER" | "IFCMATERIALLAYERWITHOFFSETS" => {
            follow(refs_of(e.arg(0)), e.f64_at(1));
        }
        "IFCMATERIALPROFILE" | "IFCMATERIALPROFILEWITHOFFSETS" | "IFCMATERIALCONSTITUENT" => {
            follow(refs_of(e.arg(2)), None);
        }
        "IFCMATERIAL" => {
            if let Some(name) = e.str_at(0).filter(|n| !n.trim().is_empty()) {
                out.push(Material {
                    name: name.to_owned(),
                    thickness,
                });
            }
        }
        _ => {}
    }
}

/// Case-insensitive (Unicode-aware) equality.
fn eq_ci(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// Case-insensitive (Unicode-aware) substring test.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Whether a property value matches the textual value of a filter.
fn value_matches(value: &PropValue, wanted: &str) -> bool {
    match value {
        PropValue::Bool(b) => eq_ci(if *b { "true" } else { "false" }, wanted),
        PropValue::Int(i) => i.to_string() == wanted,
        PropValue::Real(a) => match wanted.parse::<f64>() {
            Ok(b) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
            Err(_) => false,
        },
        PropValue::Text(s) => eq_ci(s, wanted),
        PropValue::Null => false,
    }
}

/// Whether one of the sets of an element has a property that matches. (v0.5.0) A property that
/// the element's own set of the same name has too is not looked at in the type's set: the
/// element's value overrides that of its type. An empty value asks for the elements that do not
/// have the property, or have it without a value.
fn property_filter_matches(sets: &[PropertySet], filter: &PropertyFilter) -> bool {
    let mut values = sets
        .iter()
        .filter(|set| {
            filter
                .pset
                .as_ref()
                .is_none_or(|pset| eq_ci(&set.name, pset))
        })
        .filter(|set| {
            let overridden = set.from_type
                && sets.iter().any(|own| {
                    !own.from_type
                        && eq_ci(&own.name, &set.name)
                        && own.properties.iter().any(|(n, _)| eq_ci(n, &filter.name))
                });
            !overridden
        })
        .flat_map(|set| &set.properties)
        .filter(|(name, _)| eq_ci(name, &filter.name))
        .map(|(_, value)| value);
    match filter.value.as_deref() {
        None => values.next().is_some(),
        Some("") => values.all(|value| match value {
            PropValue::Null => true,
            PropValue::Text(text) => text.trim().is_empty(),
            _ => false,
        }),
        Some(wanted) => values.any(|value| value_matches(value, wanted)),
    }
}

impl IfcIndex {
    /// Builds the index for `file`.
    pub fn build(file: &StepFile) -> IfcIndex {
        // Pass 1: relationships.
        let mut links = Links::default();
        let mut fills: Vec<(EntityId, EntityId)> = Vec::new();
        // (v0.5.0) Each property set is read once, however many relationships name it.
        let mut records: FxHashMap<EntityId, RecordSet> = FxHashMap::default();
        let mut box_objects: FxHashSet<EntityId> = FxHashSet::default();
        let mut rvt_ids: FxHashMap<EntityId, Vec<i64>> = FxHashMap::default();
        let mut project: Option<EntityId> = None;
        let mut joints = Joints::default();
        let mut aggregated: FxHashSet<(EntityId, EntityId)> = FxHashSet::default();
        for e in file.iter() {
            if e.is("IFCRELCONTAINEDINSPATIALSTRUCTURE") {
                if let Some(structure) = e.ref_at(5) {
                    for id in refs_of(e.arg(4)) {
                        links.containment.entry(id).or_insert(structure);
                    }
                }
            } else if e.is("IFCRELAGGREGATES") {
                if let Some(parent) = e.ref_at(4) {
                    for child in refs_of(e.arg(5)) {
                        links.aggregates.entry(child).or_insert(parent);
                        if aggregated.insert((parent, child)) {
                            links.parts.entry(parent).or_default().push(child);
                        }
                    }
                }
            } else if e.is("IFCRELASSOCIATESMATERIAL") {
                if let Some(material) = e.ref_at(5) {
                    for object in refs_of(e.arg(4)) {
                        links.materials.entry(object).or_insert(material);
                    }
                }
            } else if project.is_none() && e.is("IFCPROJECT") {
                project = Some(e.id);
            } else if e.is("IFCRELVOIDSELEMENT") {
                if let (Some(host), Some(opening)) = (e.ref_at(4), e.ref_at(5)) {
                    if let Entry::Vacant(free) = links.voids.entry(opening) {
                        free.insert(host);
                        links.openings.entry(host).or_default().push(opening);
                    }
                }
            } else if e.is("IFCRELFILLSELEMENT") {
                if let (Some(opening), Some(filler)) = (e.ref_at(4), e.ref_at(5)) {
                    fills.push((opening, filler));
                }
            } else if e.is("IFCRELDEFINESBYPROPERTIES") {
                let objects = refs_of(e.arg(4));
                for &object in &objects {
                    push_unique(links.defines_props.entry(object).or_default(), e.id);
                }
                for def in refs_of(e.arg(5)) {
                    let record = *records.entry(def).or_insert_with(|| record_set(file, def));
                    if record.box_body {
                        box_objects.extend(objects.iter().copied());
                    }
                    if let Some(element_id) = record.element_id {
                        for &object in &objects {
                            rvt_ids.entry(object).or_default().push(element_id);
                        }
                    }
                }
            } else if e.is("IFCRELDEFINESBYTYPE") {
                if let Some(type_id) = e.ref_at(5) {
                    for object in refs_of(e.arg(4)) {
                        push_unique(links.defines_type.entry(object).or_default(), type_id);
                    }
                }
            } else {
                joints.read(e);
            }
        }

        let mut fills_pairs = Vec::new();
        let mut filled = Vec::new();
        for (opening, filler) in fills {
            if let Some(&host) = links.voids.get(&opening) {
                fills_pairs.push((filler, host));
                filled.push(opening);
                links.fill_host.entry(filler).or_insert(host);
            }
        }

        // Pass 2: element and spatial entries, in file order.
        let mut elements: Vec<ElementInfo> = Vec::new();
        let mut spatial: Vec<ElementInfo> = Vec::new();
        let mut storeys: Vec<StoreyInfo> = Vec::new();
        let mut element_pos: FxHashMap<EntityId, usize> = FxHashMap::default();
        let mut spatial_pos: FxHashMap<EntityId, usize> = FxHashMap::default();
        let mut global_pos: FxHashMap<String, (bool, usize)> = FxHashMap::default();
        let mut visited: Vec<EntityId> = Vec::new();
        for e in file.iter() {
            let is_spatial = is_spatial_type(&e.type_name);
            let is_element =
                !is_spatial && !is_opening_type(&e.type_name) && is_product_type(&e.type_name);
            if !is_spatial && !is_element {
                continue;
            }
            let Some(global_id) = e.str_at(0).map(str::to_owned) else {
                continue;
            };
            let ifc_type = canonical_type_name(&e.type_name);
            let name = e.str_at(2).map(str::to_owned);
            if is_spatial {
                let is_storey = e.is("IFCBUILDINGSTOREY");
                let container = links.aggregates.get(&e.id).copied();
                let storey = if is_storey {
                    storeys.push(StoreyInfo {
                        id: e.id,
                        global_id: global_id.clone(),
                        name: name.clone(),
                        elevation: e.f64_at(9),
                    });
                    Some(e.id)
                } else {
                    storey_of(file, &links, container)
                };
                spatial_pos.insert(e.id, spatial.len());
                global_pos
                    .entry(global_id.clone())
                    .or_insert((true, spatial.len()));
                spatial.push(ElementInfo {
                    id: e.id,
                    global_id,
                    ifc_type,
                    name,
                    object_type: e.str_at(4).map(str::to_owned),
                    tag: None,
                    container,
                    storey,
                });
            } else {
                visited.clear();
                let container = resolve_container(file, &links, e.id, 0, &mut visited);
                let storey = storey_of(file, &links, container);
                element_pos.insert(e.id, elements.len());
                global_pos
                    .entry(global_id.clone())
                    .or_insert((false, elements.len()));
                elements.push(ElementInfo {
                    id: e.id,
                    global_id,
                    ifc_type,
                    name,
                    object_type: e.str_at(4).map(str::to_owned),
                    tag: e.str_at(7).map(str::to_owned),
                    container,
                    storey,
                });
            }
        }

        // (v0.5.0) Only elements can be box shapes. ElementIds: elements first, then spatial
        // entries, in order, so the first entry that has an ElementId keeps it.
        // (v0.5.0) An element whose Representation is not a reference has no shape at all.
        let box_ids: FxHashSet<EntityId> = elements
            .iter()
            .map(|info| info.id)
            .filter(|id| box_objects.contains(id))
            .filter(|&id| file.get(id).is_some_and(|e| e.ref_at(6).is_some()))
            .collect();
        let mut element_ids: FxHashMap<i64, EntityId> = FxHashMap::default();
        for info in elements.iter().chain(spatial.iter()) {
            for &element_id in rvt_ids.get(&info.id).into_iter().flatten() {
                element_ids.entry(element_id).or_insert(info.id);
            }
        }

        storeys.sort_by(|a, b| match (a.elevation, b.elevation) {
            (Some(x), Some(y)) => cmp_elevation(x, y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        });

        let levels = if storeys.is_empty() {
            elements
                .iter()
                .filter_map(|info| Some((info.id, named_level(file, &links, info.id)?)))
                .collect()
        } else {
            FxHashMap::default()
        };

        IfcIndex {
            schema: file.schema().unwrap_or_default(),
            length_scale: length_unit_scale(file),
            angle_scale: plane_angle_unit_scale(file),
            elements,
            spatial,
            fills: fills_pairs,
            filled,
            joined: joints.pairs(),
            storeys,
            levels,
            element_pos,
            spatial_pos,
            global_pos,
            box_ids,
            element_ids,
            project,
            links,
        }
    }

    /// `file.schema()`, or "" if missing.
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// Metres per model unit.
    pub fn length_scale(&self) -> f64 {
        self.length_scale
    }

    /// Radians per model plane-angle unit (1.0 if unknown).
    pub fn angle_scale(&self) -> f64 {
        self.angle_scale
    }

    /// Product elements (not spatial, not openings), in file order.
    pub fn elements(&self) -> &[ElementInfo] {
        &self.elements
    }

    /// Spatial structure entries, in file order.
    pub fn spatial(&self) -> &[ElementInfo] {
        &self.spatial
    }

    /// Storeys sorted by elevation ascending.
    pub fn storeys(&self) -> Vec<StoreyInfo> {
        self.storeys.clone()
    }

    /// Element or spatial entry with this id.
    pub fn element(&self, id: EntityId) -> Option<&ElementInfo> {
        if let Some(&i) = self.element_pos.get(&id) {
            return self.elements.get(i);
        }
        self.spatial_pos.get(&id).and_then(|&i| self.spatial.get(i))
    }

    /// Element or spatial entry with this GlobalId.
    pub fn by_global_id(&self, global_id: &str) -> Option<&ElementInfo> {
        let &(is_spatial, i) = self.global_pos.get(global_id)?;
        if is_spatial {
            self.spatial.get(i)
        } else {
            self.elements.get(i)
        }
    }

    /// (v0.5.0) The entry whose occurrence set `RvtElementRecordGeometry` has property `ElementId`
    /// `element_id`: the first of elements(), then of spatial(), in order. `None` if none has.
    pub fn by_element_id(&self, element_id: i64) -> Option<EntityId> {
        self.element_ids.get(&element_id).copied()
    }

    /// (v0.5.0) True when `id` is an element drawn as its bounding box, because rvt-rs could not
    /// decode its shape (see "Box shapes"). False for any other id.
    pub fn is_box_shape(&self, id: EntityId) -> bool {
        self.box_ids.contains(&id)
    }

    /// (v0.5.0) True for a tree, a person or a car that is only known as a box: a box shape of
    /// type IfcBuildingElementProxy whose Revit category (the property `Category` of one of its
    /// own sets) is Planting or Entourage.
    pub fn is_scenery(&self, file: &StepFile, id: EntityId) -> bool {
        self.is_box_shape(id)
            && is_type(file, id, "IFCBUILDINGELEMENTPROXY")
            && self.property_sets(file, id).iter().any(|set| {
                !set.from_type && set.properties.iter().any(|(name, value)| {
                name == "Category"
                    && matches!(value, PropValue::Text(t) if t == "Planting" || t == "Entourage")
            })
            })
    }

    /// (v0.5.0) How many of `elements()` are box shapes.
    pub fn box_shapes(&self) -> usize {
        self.box_ids.len()
    }

    /// (v0.5.0) The name of the project: Name of the first IfcProject, or else its LongName.
    pub fn project_name<'f>(&self, file: &'f StepFile) -> Option<&'f str> {
        let project = file.get(self.project?)?;
        let text = |at| project.str_at(at).filter(|s| !s.trim().is_empty());
        text(2).or_else(|| text(5))
    }

    /// (v0.5.0) What aggregates `id` (IfcRelAggregates): the whole that it is a part of.
    pub fn whole(&self, id: EntityId) -> Option<EntityId> {
        self.links.aggregates.get(&id).copied()
    }

    /// (v0.5.0) What `id` aggregates (IfcRelAggregates), in file order, without repeats.
    pub fn parts(&self, id: EntityId) -> &[EntityId] {
        self.links.parts.get(&id).map_or(&[], Vec::as_slice)
    }

    /// (v0.5.0) The openings that are to be cut out of `id`, in file order: its own, and then
    /// those of the element it is a part of, because a wall drawn by its layers is voided as a
    /// whole.
    pub fn openings(&self, id: EntityId) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut at = Some(id);
        for _ in 0..MAX_STEPS {
            let Some(element) = at else { break };
            out.extend(self.links.openings.get(&element).into_iter().flatten());
            at = self.links.aggregates.get(&element).copied();
        }
        let mut seen = FxHashSet::default();
        out.retain(|opening| seen.insert(*opening));
        out
    }

    /// (v0.5.0) The element whose opening `id` fills, such as the wall of a door: the host of its
    /// first pair in `fills_pairs`.
    pub fn host(&self, id: EntityId) -> Option<EntityId> {
        self.links.fill_host.get(&id).copied()
    }

    /// (v0.5.0) The width and height that a door or a window states (OverallWidth and
    /// OverallHeight), model units. `None` for anything else, and when one of them is missing.
    pub fn overall_size(&self, file: &StepFile, id: EntityId) -> Option<(f64, f64)> {
        const SIZED: [&str; 4] = [
            "IFCDOOR",
            "IFCWINDOW",
            "IFCDOORSTANDARDCASE",
            "IFCWINDOWSTANDARDCASE",
        ];
        let e = file.get(id)?;
        if !SIZED.iter().any(|t| e.is(t)) {
            return None;
        }
        let side = |at| e.f64_at(at).filter(|v| v.is_finite() && *v > 0.0);
        Some((side(9)?, side(8)?))
    }

    /// (v0.5.0) The materials of `id`, or else those of its type object: the layers of a wall
    /// from the first to the last, or the constituents, profiles or list entries, or the one
    /// material.
    pub fn materials(&self, file: &StepFile, id: EntityId) -> Vec<Material> {
        let own = self.links.materials.get(&id);
        let of_type = || {
            let types = self.links.defines_type.get(&id)?;
            types.iter().find_map(|t| self.links.materials.get(t))
        };
        let mut out = Vec::new();
        if let Some(&material) = own.or_else(of_type) {
            collect_materials(file, material, None, 0, &mut out);
        }
        out
    }

    /// Property sets (occurrence then type) of entity `id`.
    pub fn property_sets(&self, file: &StepFile, id: EntityId) -> Vec<PropertySet> {
        let mut out = Vec::new();
        for rel_id in self.links.defines_props.get(&id).into_iter().flatten() {
            let Some(rel) = file.get(*rel_id) else {
                continue;
            };
            for def in refs_of(rel.arg(5)) {
                if let Some(set) = property_set(file, def, false) {
                    out.push(set);
                }
            }
        }
        for type_id in self.links.defines_type.get(&id).into_iter().flatten() {
            let Some(type_object) = file.get(*type_id) else {
                continue;
            };
            for def in refs_of(type_object.arg(5)) {
                if let Some(set) = property_set(file, def, true) {
                    out.push(set);
                }
            }
        }
        out
    }

    /// Elements and spatial entries matching every filter, ordered by id.
    pub fn search(&self, file: &StepFile, query: &Query) -> Vec<&ElementInfo> {
        let mut candidates: Vec<&ElementInfo> =
            self.elements.iter().chain(self.spatial.iter()).collect();
        candidates.sort_by_key(|info| info.id);
        if !query.types.is_empty() {
            // Each type of the model is looked up once.
            let old = upper(&self.schema).starts_with("IFC2X");
            let mut meant: FxHashMap<&str, bool> = FxHashMap::default();
            candidates.retain(|info| {
                let own = info.ifc_type.as_str();
                let is_meant = || query.types.iter().any(|t| type_matches_in(old, t, own));
                *meant.entry(own).or_insert_with(is_meant)
            });
        }
        let storeys = query.storey.as_deref().map(|name| self.on_storey(name));
        let mut out = Vec::new();
        for info in candidates {
            if let Some(limit) = query.limit {
                if out.len() >= limit {
                    break;
                }
            }
            if self.matches(file, info, query, storeys.as_deref()) {
                out.push(info);
            }
        }
        out
    }

    /// The name of an entry's storey, or, in a model without storeys, of its level (v0.5.0).
    pub fn storey_name(&self, info: &ElementInfo) -> Option<&str> {
        match info.storey {
            Some(storey) => self.element(storey)?.name.as_deref(),
            None => self.level(info.id),
        }
    }

    /// The names of storeys, or of levels in a model without storeys, that a storey filter means:
    /// exactly this name, or else every name that contains it (v0.5.0), so that `Level 1` does
    /// not find `Level 10` too.
    fn on_storey(&self, wanted: &str) -> Vec<String> {
        let mut names: Vec<&str> = self
            .storeys
            .iter()
            .filter_map(|s| s.name.as_deref())
            .chain(self.levels.values().map(String::as_str))
            .collect();
        names.sort_unstable();
        names.dedup();
        let exact = names.iter().any(|name| eq_ci(name, wanted));
        let rule = if exact { eq_ci } else { contains_ci };
        names.retain(|name| rule(name, wanted));
        names.into_iter().map(str::to_owned).collect()
    }

    /// Whether an entry matches every condition of `query` but its types; `storeys` are the names
    /// that its storey filter means.
    fn matches(
        &self,
        file: &StepFile,
        info: &ElementInfo,
        query: &Query,
        storeys: Option<&[String]>,
    ) -> bool {
        if let Some(name) = &query.name {
            match &info.name {
                Some(own) if contains_ci(own, name) => {}
                _ => return false,
            }
        }
        if !query.global_ids.is_empty() && !query.global_ids.contains(&info.global_id) {
            return false;
        }
        if let Some(storeys) = storeys {
            // A storey is not on itself.
            let own = self
                .storey_name(info)
                .filter(|_| info.storey != Some(info.id));
            if !own.is_some_and(|own| storeys.iter().any(|s| s == own)) {
                return false;
            }
        }
        if let Some(text) = &query.description {
            match file.get(info.id).and_then(|e| e.str_at(3)) {
                Some(own) if contains_ci(own, text) => {}
                _ => return false,
            }
        }
        if let Some(filter) = &query.property {
            if !property_filter_matches(&self.property_sets(file, info.id), filter) {
                return false;
            }
        }
        true
    }

    /// (v0.5.0) In a model without storeys, the level that the element names in one of the
    /// `LEVEL_PROPERTIES` of its own set `Constraints`; it stands for its storey. `None` in a
    /// model that has storeys.
    pub fn level(&self, id: EntityId) -> Option<&str> {
        self.levels.get(&id).map(String::as_str)
    }

    /// (v0.5.0) Pairs of elements that the file joins to each other: by their ports, as a pipe
    /// and a fitting, or by an IfcRelConnectsElements, as two walls at a corner. Each pair once,
    /// smaller id first, sorted.
    pub fn joined_pairs(&self) -> &[(EntityId, EntityId)] {
        &self.joined
    }

    /// `(filler, host)` pairs, e.g. `(door, wall)`.
    pub fn fills_pairs(&self) -> &[(EntityId, EntityId)] {
        &self.fills
    }

    /// (v0.5.0) The openings that the pairs of `fills_pairs` are about, in the same order.
    pub fn filled_openings(&self) -> &[EntityId] {
        &self.filled
    }

    /// Element counts per canonical type, count descending then name ascending.
    pub fn counts_by_type(&self) -> Vec<(String, usize)> {
        let mut counts: FxHashMap<&str, usize> = FxHashMap::default();
        for e in &self.elements {
            *counts.entry(e.ifc_type.as_str()).or_insert(0) += 1;
        }
        let mut out: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(name, count)| (name.to_owned(), count))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

const GUID_ALPHABET: &[u8; 64] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/// Deterministic 22-character IFC GlobalId from a seed (splitmix64).
pub fn new_global_id(seed: u64) -> String {
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let hi = next();
    let lo = next();
    u128_to_global_id(((hi as u128) << 64) | (lo as u128))
}

/// Decodes a 22-character GlobalId; `None` unless it is 22 alphabet characters with first value 0..=3.
pub fn global_id_to_u128(global_id: &str) -> Option<u128> {
    let bytes = global_id.as_bytes();
    if bytes.len() != 22 {
        return None;
    }
    let mut digits = [0u8; 22];
    for (i, &b) in bytes.iter().enumerate() {
        digits[i] = GUID_ALPHABET.iter().position(|&a| a == b)? as u8;
    }
    if digits[0] > 3 {
        return None;
    }
    let mut v: u128 = 0;
    for d in digits {
        v = (v << 6) | d as u128;
    }
    Some(v)
}

/// Encodes 128 bits as a 22-character IFC GlobalId.
pub fn u128_to_global_id(v: u128) -> String {
    let mut out = String::with_capacity(22);
    out.push(GUID_ALPHABET[((v >> 126) & 3) as usize] as char);
    for k in 1..22u32 {
        let shift = 126 - 6 * k;
        out.push(GUID_ALPHABET[((v >> shift) & 63) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random_u128(state: &mut u64) -> u128 {
        let mut next = || {
            *state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *state
        };
        ((next() as u128) << 64) | next() as u128
    }

    #[test]
    fn guid_length_and_alphabet() {
        for seed in 0..200u64 {
            let g = new_global_id(seed);
            assert_eq!(g.len(), 22);
            assert!(g.bytes().all(|b| GUID_ALPHABET.contains(&b)), "{g}");
        }
    }

    #[test]
    fn guid_first_char_is_0_to_3() {
        for seed in 0..500u64 {
            let g = new_global_id(seed);
            assert!(matches!(g.as_bytes()[0], b'0'..=b'3'), "{g}");
        }
        assert_eq!(u128_to_global_id(0).as_bytes()[0], b'0');
        assert_eq!(u128_to_global_id(u128::MAX).as_bytes()[0], b'3');
    }

    #[test]
    fn guid_round_trip_zero_max_and_random() {
        assert_eq!(global_id_to_u128(&u128_to_global_id(0)), Some(0));
        assert_eq!(
            global_id_to_u128(&u128_to_global_id(u128::MAX)),
            Some(u128::MAX)
        );
        assert_eq!(u128_to_global_id(0), "0000000000000000000000");
        assert_eq!(u128_to_global_id(u128::MAX), "3$$$$$$$$$$$$$$$$$$$$$");
        let mut state = 0x1234_5678u64;
        for _ in 0..10_000 {
            let v = random_u128(&mut state);
            let s = u128_to_global_id(v);
            assert_eq!(s.len(), 22);
            assert_eq!(global_id_to_u128(&s), Some(v));
        }
    }

    #[test]
    fn guid_new_is_round_trippable_and_deterministic() {
        let a = new_global_id(42);
        let b = new_global_id(42);
        assert_eq!(a, b);
        assert!(global_id_to_u128(&a).is_some());
    }

    #[test]
    fn guid_different_seeds_differ() {
        let mut seen = std::collections::HashSet::new();
        for seed in 0..1000u64 {
            assert!(seen.insert(new_global_id(seed)), "collision at seed {seed}");
        }
    }

    #[test]
    fn guid_decode_rejects_wrong_length() {
        let g = new_global_id(7);
        assert_eq!(global_id_to_u128(&g[..21]), None);
        assert_eq!(global_id_to_u128(&format!("{g}0")), None);
        assert_eq!(global_id_to_u128(""), None);
    }

    #[test]
    fn guid_decode_rejects_bad_characters() {
        let mut bytes = new_global_id(7).into_bytes();
        bytes[5] = b'!';
        assert_eq!(
            global_id_to_u128(std::str::from_utf8(&bytes).unwrap()),
            None
        );
        let mut bytes = new_global_id(7).into_bytes();
        bytes[10] = b' ';
        assert_eq!(
            global_id_to_u128(std::str::from_utf8(&bytes).unwrap()),
            None
        );
        // Non-ASCII text of the right byte length is rejected too.
        let s = "é".repeat(11);
        assert_eq!(s.len(), 22);
        assert_eq!(global_id_to_u128(&s), None);
    }

    #[test]
    fn guid_decode_rejects_first_char_above_3() {
        let g = new_global_id(7);
        for bad in ['4', '9', 'A', 'Z', '_', '$'] {
            let s = format!("{bad}{}", &g[1..]);
            assert_eq!(global_id_to_u128(&s), None, "{s}");
        }
        assert!(global_id_to_u128("3$$$$$$$$$$$$$$$$$$$$$").is_some());
    }
}
