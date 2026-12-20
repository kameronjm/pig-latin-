#![forbid(unsafe_code)]
#![allow(unused_variables, dead_code)]
//! plumb-ifc: IFC semantics: element index, spatial tree, properties, search, units, GUIDs.
//!
//! The GUID helpers (`new_global_id`, `global_id_to_u128`, `u128_to_global_id`) are
//! implemented. Everything else is a stub with `todo!()` bodies.

use plumb_step::{EntityId, StepFile};

/// Canonical IFC CamelCase name for an upper-case type name, e.g. `IFCWALL` -> `IfcWall`.
pub fn canonical_type_name(type_name: &str) -> String {
    todo!()
}

/// True for product types (spatial and opening types included).
pub fn is_product_type(type_name: &str) -> bool {
    todo!()
}

/// True for IfcSite, IfcBuilding, IfcBuildingStorey, IfcSpace and similar.
pub fn is_spatial_type(type_name: &str) -> bool {
    todo!()
}

/// True for IfcOpeningElement, IfcOpeningStandardCase, IfcVoidingFeature.
pub fn is_opening_type(type_name: &str) -> bool {
    todo!()
}

/// True if `query` equals `type_name` or names a group containing it.
pub fn type_matches(query: &str, type_name: &str) -> bool {
    todo!()
}

/// Metres per model length unit of the file (1.0 if unknown).
pub fn length_unit_scale(file: &StepFile) -> f64 {
    todo!()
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
    pub properties: Vec<(String, PropValue)>,
    /// True if inherited from the element's type object.
    pub from_type: bool,
}

/// Search filter. Absent or empty fields match everything.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Query {
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub global_ids: Vec<String>,
    #[serde(default)]
    pub storey: Option<String>,
    #[serde(default)]
    pub property: Option<PropertyFilter>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Property match: name required, pset and value optional.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PropertyFilter {
    #[serde(default)]
    pub pset: Option<String>,
    pub name: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// Element index built once per file.
#[derive(Debug, Clone)]
pub struct IfcIndex {
    schema: String,
    length_scale: f64,
    elements: Vec<ElementInfo>,
    spatial: Vec<ElementInfo>,
    fills: Vec<(EntityId, EntityId)>,
}

impl IfcIndex {
    /// Builds the index for `file`.
    pub fn build(file: &StepFile) -> IfcIndex {
        todo!()
    }

    /// `file.schema()`, or "" if missing.
    pub fn schema(&self) -> &str {
        todo!()
    }

    /// Metres per model unit.
    pub fn length_scale(&self) -> f64 {
        todo!()
    }

    /// Product elements (not spatial, not openings), in file order.
    pub fn elements(&self) -> &[ElementInfo] {
        todo!()
    }

    /// Spatial structure entries, in file order.
    pub fn spatial(&self) -> &[ElementInfo] {
        todo!()
    }

    /// Storeys sorted by elevation ascending.
    pub fn storeys(&self) -> Vec<StoreyInfo> {
        todo!()
    }

    /// Element or spatial entry with this id.
    pub fn element(&self, id: EntityId) -> Option<&ElementInfo> {
        todo!()
    }

    /// Element or spatial entry with this GlobalId.
    pub fn by_global_id(&self, global_id: &str) -> Option<&ElementInfo> {
        todo!()
    }

    /// Property sets (occurrence then type) of entity `id`.
    pub fn property_sets(&self, file: &StepFile, id: EntityId) -> Vec<PropertySet> {
        todo!()
    }

    /// Elements and spatial entries matching every filter, ordered by id.
    pub fn search(&self, file: &StepFile, query: &Query) -> Vec<&ElementInfo> {
        todo!()
    }

    /// `(filler, host)` pairs, e.g. `(door, wall)`.
    pub fn fills_pairs(&self) -> &[(EntityId, EntityId)] {
        todo!()
    }

    /// Element counts per canonical type, count descending then name ascending.
    pub fn counts_by_type(&self) -> Vec<(String, usize)> {
        todo!()
    }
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
