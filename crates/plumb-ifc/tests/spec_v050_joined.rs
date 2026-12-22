//! Acceptance tests for joined pairs and levels (v0.5.0, docs/ARCHITECTURE.md, plumb-ifc):
//! `joined_pairs`, `level`, `storey_name` and the storey filter in a
//! model without storeys. Every expected value is worked out by hand from the contract.

use plumb_ifc::{IfcIndex, Query};
use plumb_step::StepFile;

fn file(schema: &str, data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('{schema}'));\nENDSEC;\nDATA;\n{data}ENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("parses")
}

fn index(schema: &str, data: &str) -> IfcIndex {
    IfcIndex::build(&file(schema, data))
}

/// A wall (an element) with the given entity number.
fn wall(id: u32) -> String {
    format!("#{id}=IFCWALL('w{id:x}',$,'W{id}',$,$,$,$,$,$);\n")
}

/// A distribution port with the given entity number; it has no owner unless a relationship says so.
fn port(id: u32) -> String {
    format!("#{id}=IFCDISTRIBUTIONPORT('p{id:x}',$,'P{id}',$,$,$,$,$,$,$);\n")
}

/// A property set `key * 1000 + 500` with the given name and text properties, related to the
/// `targets` (for example "#10" or "#10,#11"). Each key must be used once per model.
fn text_set(key: u32, targets: &str, set_name: &str, props: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut refs = Vec::new();
    for (k, (name, value)) in props.iter().enumerate() {
        let pid = key * 1000 + k as u32 + 1;
        refs.push(format!("#{pid}"));
        out += &format!("#{pid}=IFCPROPERTYSINGLEVALUE('{name}',$,IFCLABEL('{value}'),$);\n");
    }
    let sid = key * 1000 + 500;
    let rid = key * 1000 + 600;
    out += &format!(
        "#{sid}=IFCPROPERTYSET('ps{key}',$,'{set_name}',$,({}));\n",
        refs.join(",")
    );
    out += &format!("#{rid}=IFCRELDEFINESBYPROPERTIES('rp{key}',$,$,$,({targets}),#{sid});\n");
    out
}

/// The walls of the first `count` numbers from 10, each with no shape and no relationship.
fn walls(ids: &[u32]) -> String {
    ids.iter().map(|&id| wall(id)).collect()
}

/// The storey filter's matches among the walls of `data`, as entity numbers, sorted. Storeys
/// themselves are left out: a storey named 'Level 1' matches its own name.
fn storey_matches(data: &str, storey: &str) -> Vec<u64> {
    let f = file("IFC4", data);
    let idx = IfcIndex::build(&f);
    let query = Query {
        storey: Some(storey.into()),
        ..Default::default()
    };
    let mut ids: Vec<u64> = idx
        .search(&f, &query)
        .iter()
        .filter(|e| e.ifc_type.eq_ignore_ascii_case("IFCWALL"))
        .map(|e| e.id)
        .collect();
    ids.sort_unstable();
    ids
}

// ---- joined_pairs ----------------------------------------------------------------------------

#[test]
fn connects_elements_joins_both_ends_with_the_smaller_id_first() {
    let data = [
        walls(&[10, 20]),
        "#30=IFCRELCONNECTSELEMENTS('c',$,$,$,$,#20,#10);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).joined_pairs(), [(10, 20)]);
}

#[test]
fn connects_path_elements_joins_both_ends() {
    let data = [
        walls(&[10, 20]),
        "#30=IFCRELCONNECTSPATHELEMENTS('c',$,$,$,$,#20,#10,$,$,$,$);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).joined_pairs(), [(10, 20)]);
}

#[test]
fn connects_with_realizing_elements_joins_each_realizer_with_both_ends() {
    let data = [
        walls(&[10, 11, 12, 13]),
        "#30=IFCRELCONNECTSWITHREALIZINGELEMENTS('c',$,$,$,$,#10,#11,(#12,#13),$);\n".into(),
    ]
    .concat();
    // 10-11 from the ends; 12 and 13 each with 10 and 11.
    assert_eq!(
        index("IFC4", &data).joined_pairs(),
        [(10, 11), (10, 12), (10, 13), (11, 12), (11, 13)]
    );
}

#[test]
fn a_covering_belongs_to_what_it_covers() {
    // The finishes #11 and #12 lie on #10. They are not joined with each other.
    let data = walls(&[10, 11, 12, 13])
        + "#20=IFCRELCOVERSBLDGELEMENTS('r1',$,$,$,#10,(#12,#11));\n\
           #21=IFCRELCOVERSBLDGELEMENTS('r2',$,$,$,#13,());\n\
           #22=IFCRELCOVERSBLDGELEMENTS('r3',$,$,$,$,(#13));\n";
    for schema in ["IFC2X3", "IFC4"] {
        assert_eq!(index(schema, &data).joined_pairs(), [(10, 11), (10, 12)]);
    }
}

#[test]
fn ports_join_the_owners_of_both_ports_and_the_realizing_element_with_both() {
    let data = [
        walls(&[10, 11, 12]),
        port(20),
        port(21),
        "#30=IFCRELNESTS('n1',$,$,$,#10,(#20));\n".into(),
        "#31=IFCRELNESTS('n2',$,$,$,#11,(#21));\n".into(),
        "#32=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,#12);\n".into(),
    ]
    .concat();
    assert_eq!(
        index("IFC4", &data).joined_pairs(),
        [(10, 11), (10, 12), (11, 12)]
    );
}

#[test]
fn ports_take_their_owner_from_connects_port_to_element() {
    let data = [
        walls(&[10, 11]),
        port(20),
        port(21),
        "#30=IFCRELCONNECTSPORTTOELEMENT('e1',$,$,$,#20,#10);\n".into(),
        "#31=IFCRELCONNECTSPORTTOELEMENT('e2',$,$,$,#21,#11);\n".into(),
        "#32=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,$);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).joined_pairs(), [(10, 11)]);
}

#[test]
fn a_port_of_unknown_owner_joins_nothing() {
    // Port 21 has no owner in the file, so no pair may name it.
    let data = [
        walls(&[10, 11]),
        port(20),
        port(21),
        "#30=IFCRELNESTS('n1',$,$,$,#10,(#20));\n".into(),
        "#31=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,#11);\n".into(),
    ]
    .concat();
    let pairs = index("IFC4", &data).joined_pairs().to_vec();
    assert!(
        pairs
            .iter()
            .all(|&(a, b)| a != 20 && a != 21 && b != 20 && b != 21),
        "ports must never be in a pair: {pairs:?}"
    );
}

#[test]
fn a_port_nested_twice_takes_the_owner_that_comes_first_in_the_file() {
    let data = [
        walls(&[10, 11, 12]),
        port(20),
        port(21),
        "#30=IFCRELNESTS('n1',$,$,$,#10,(#20));\n".into(),
        "#31=IFCRELNESTS('n2',$,$,$,#11,(#20));\n".into(),
        "#32=IFCRELNESTS('n3',$,$,$,#12,(#21));\n".into(),
        "#33=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,$);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).joined_pairs(), [(10, 12)]);
}

#[test]
fn an_element_is_never_joined_with_itself() {
    // Two ports of wall 10 are connected, wall 10 connects to itself, and wall 10 realizes
    // its own connection: none of these may give the pair (10, 10).
    let data = [
        walls(&[10]),
        port(20),
        port(21),
        "#30=IFCRELNESTS('n1',$,$,$,#10,(#20,#21));\n".into(),
        "#31=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,#10);\n".into(),
        "#32=IFCRELCONNECTSELEMENTS('e',$,$,$,$,#10,#10);\n".into(),
    ]
    .concat();
    assert!(index("IFC4", &data).joined_pairs().is_empty());
}

#[test]
fn a_pair_joined_twice_is_reported_once() {
    let data = [
        walls(&[10, 20]),
        port(30),
        port(31),
        "#40=IFCRELCONNECTSPORTTOELEMENT('e1',$,$,$,#30,#10);\n".into(),
        "#41=IFCRELCONNECTSPORTTOELEMENT('e2',$,$,$,#31,#20);\n".into(),
        "#42=IFCRELCONNECTSPORTS('c',$,$,$,#30,#31,$);\n".into(),
        "#43=IFCRELCONNECTSELEMENTS('e',$,$,$,$,#20,#10);\n".into(),
        "#44=IFCRELCONNECTSELEMENTS('f',$,$,$,$,#10,#20);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).joined_pairs(), [(10, 20)]);
}

#[test]
fn pairs_are_sorted_by_the_smaller_then_the_larger_id() {
    let data = [
        walls(&[10, 11, 12, 13, 14]),
        "#30=IFCRELCONNECTSELEMENTS('a',$,$,$,$,#14,#12);\n".into(),
        "#31=IFCRELCONNECTSELEMENTS('b',$,$,$,$,#13,#11);\n".into(),
        "#32=IFCRELCONNECTSELEMENTS('c',$,$,$,$,#12,#10);\n".into(),
        "#33=IFCRELCONNECTSELEMENTS('d',$,$,$,$,#11,#14);\n".into(),
    ]
    .concat();
    assert_eq!(
        index("IFC4", &data).joined_pairs(),
        [(10, 12), (11, 13), (11, 14), (12, 14)]
    );
}

#[test]
fn an_ifc2x3_model_joins_by_ports_and_by_connects_elements() {
    let data = [
        walls(&[10, 11, 12]),
        port(20),
        port(21),
        "#30=IFCRELCONNECTSPORTTOELEMENT('e1',$,$,$,#20,#10);\n".into(),
        "#31=IFCRELCONNECTSPORTTOELEMENT('e2',$,$,$,#21,#11);\n".into(),
        "#32=IFCRELCONNECTSPORTS('c',$,$,$,#20,#21,$);\n".into(),
        "#33=IFCRELCONNECTSELEMENTS('d',$,$,$,$,#12,#11);\n".into(),
    ]
    .concat();
    assert_eq!(index("IFC2X3", &data).joined_pairs(), [(10, 11), (11, 12)]);
}

#[test]
fn aggregates_and_element_nests_join_nothing() {
    let data = [
        walls(&[10, 11]),
        "#30=IFCRELAGGREGATES('a',$,$,$,#10,(#11));\n".into(),
        "#31=IFCRELNESTS('n',$,$,$,#10,(#11));\n".into(),
    ]
    .concat();
    assert!(index("IFC4", &data).joined_pairs().is_empty());
}

// ---- level, storey_name and the storey filter in a model without storeys ---------------------

#[test]
fn level_reads_each_of_the_four_properties_on_its_own() {
    let data = [
        walls(&[10, 11, 12, 13]),
        text_set(1, "#10", "Constraints", &[("Reference Level", "Level A")]),
        text_set(2, "#11", "Constraints", &[("Level", "Level B")]),
        text_set(3, "#12", "Constraints", &[("Base Level", "Level C")]),
        text_set(4, "#13", "Constraints", &[("Base Constraint", "Level D")]),
    ]
    .concat();
    let idx = index("IFC4", &data);
    assert_eq!(idx.level(10), Some("Level A"));
    assert_eq!(idx.level(11), Some("Level B"));
    assert_eq!(idx.level(12), Some("Level C"));
    assert_eq!(idx.level(13), Some("Level D"));
}

#[test]
fn level_prefers_reference_level_then_level_then_base_level_then_base_constraint() {
    // The file lists the properties in the reverse order of preference.
    let data = [
        walls(&[10]),
        text_set(
            1,
            "#10",
            "Constraints",
            &[
                ("Base Constraint", "Level 4"),
                ("Base Level", "Level 3"),
                ("Level", "Level 2"),
                ("Reference Level", "Level 1"),
            ],
        ),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).level(10), Some("Level 1"));
}

#[test]
fn level_skips_blank_texts_in_the_order_of_preference() {
    let data = [
        walls(&[10, 11, 12]),
        text_set(
            1,
            "#10",
            "Constraints",
            &[
                ("Reference Level", "  "),
                ("Level", ""),
                ("Base Level", "Level 3"),
                ("Base Constraint", "Level 4"),
            ],
        ),
        text_set(
            2,
            "#11",
            "Constraints",
            &[("Reference Level", ""), ("Base Constraint", "Level 4")],
        ),
        text_set(3, "#12", "Constraints", &[("Reference Level", " \t ")]),
    ]
    .concat();
    let idx = index("IFC4", &data);
    assert_eq!(idx.level(10), Some("Level 3"));
    assert_eq!(idx.level(11), Some("Level 4"));
    assert_eq!(idx.level(12), None);
}

#[test]
fn level_names_are_compared_exactly() {
    let data = [
        walls(&[10, 11, 12]),
        text_set(1, "#10", "Constraints", &[("reference level", "Level 1")]),
        text_set(2, "#11", "Constraints", &[("LEVEL", "Level 2")]),
        text_set(3, "#12", "Constraints", &[("Level ", "Level 3")]),
    ]
    .concat();
    let idx = index("IFC4", &data);
    assert_eq!(idx.level(10), None);
    assert_eq!(idx.level(11), None);
    assert_eq!(idx.level(12), None);
}

#[test]
fn level_comes_only_from_a_set_named_constraints() {
    let data = [
        walls(&[10, 11]),
        text_set(1, "#10", "Dimensions", &[("Level", "Level 1")]),
        text_set(
            2,
            "#10",
            "Pset_WallCommon",
            &[("Reference Level", "Level 2")],
        ),
        text_set(3, "#11", "Constraint", &[("Level", "Level 3")]),
    ]
    .concat();
    let idx = index("IFC4", &data);
    assert_eq!(idx.level(10), None);
    assert_eq!(idx.level(11), None);
}

#[test]
fn level_comes_only_from_the_elements_own_sets_not_from_its_type() {
    // The type (#50) has the set #1500 'Constraints' with a level; wall 10 has no own set.
    let data = [
        walls(&[10]),
        "#50=IFCWALLTYPE('t',$,'T',$,$,(#1500),$,$,$,$);\n".into(),
        "#51=IFCRELDEFINESBYTYPE('rt',$,$,$,(#10),#50);\n".into(),
        text_set(1, "#50", "Constraints", &[("Level", "Type Level")]),
    ]
    .concat();
    assert_eq!(index("IFC4", &data).level(10), None);
}

#[test]
fn storey_name_is_the_level_in_a_model_without_storeys() {
    let data = [
        walls(&[10, 11]),
        text_set(1, "#10", "Constraints", &[("Level", "Level 1")]),
    ]
    .concat();
    let idx = index("IFC4", &data);
    let with = idx.element(10).expect("wall 10 is an element");
    let without = idx.element(11).expect("wall 11 is an element");
    assert_eq!(idx.storey_name(with), Some("Level 1"));
    assert_eq!(idx.storey_name(without), None);
}

#[test]
fn storey_filter_takes_the_exact_name_first_then_any_name_containing_it() {
    let data = [
        walls(&[10, 11]),
        text_set(1, "#10", "Constraints", &[("Level", "Level 1")]),
        text_set(2, "#11", "Constraints", &[("Level", "Level 10")]),
    ]
    .concat();
    // An exact match exists, so "Level 1" does not find "Level 10".
    assert_eq!(storey_matches(&data, "Level 1"), [10]);
    // No exact match for "Level", so every name that contains it counts.
    assert_eq!(storey_matches(&data, "Level"), [10, 11]);
}

#[test]
fn storey_filter_skips_elements_without_a_level() {
    let data = [
        walls(&[10, 11]),
        text_set(1, "#11", "Constraints", &[("Level", "Level 1")]),
    ]
    .concat();
    assert_eq!(storey_matches(&data, "Level 1"), [11]);
    assert_eq!(storey_matches(&data, "Level"), [11]);
}

#[test]
fn in_a_model_with_storeys_the_level_property_is_ignored() {
    // Wall 10 is in storey 'Level 1' and names 'Level 2'; wall 11 names 'Level 2' but is in no
    // storey. Only storeys count when the model has them.
    let data = [
        walls(&[10, 11]),
        "#30=IFCBUILDINGSTOREY('s1',$,'Level 1',$,$,$,$,$,.ELEMENT.,0.);\n".into(),
        "#31=IFCRELCONTAINEDINSPATIALSTRUCTURE('c1',$,$,$,(#10),#30);\n".into(),
        text_set(1, "#10", "Constraints", &[("Level", "Level 2")]),
        text_set(2, "#11", "Constraints", &[("Level", "Level 2")]),
    ]
    .concat();
    let f = file("IFC4", &data);
    let idx = IfcIndex::build(&f);
    assert_eq!(idx.level(10), None);
    assert_eq!(idx.level(11), None);
    assert_eq!(
        idx.storey_name(idx.element(10).expect("wall 10")),
        Some("Level 1")
    );
    assert_eq!(idx.storey_name(idx.element(11).expect("wall 11")), None);
    assert_eq!(storey_matches(&data, "Level 2"), Vec::<u64>::new());
    assert_eq!(storey_matches(&data, "Level 1"), [10]);
}
