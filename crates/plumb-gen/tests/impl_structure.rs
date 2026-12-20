//! Structural checks of the generated IFC4 text: counts, attribute counts, ids, GUIDs,
//! references, units, box coordinates and the duct clash semantics.
//! Expected values are computed by hand from docs/ARCHITECTURE.md.

#[allow(dead_code)]
mod common;

use common::*;
use plumb_gen::{generate, GenOptions, GenSummary};

fn opts(storeys: u32, bays_x: u32, bays_y: u32, ducts: u32, clash: bool) -> GenOptions {
    GenOptions {
        storeys,
        bays_x,
        bays_y,
        ducts_per_storey: ducts,
        clash_ducts: clash,
        ..GenOptions::default()
    }
}

/// Finds the rooted entity of type `ty` with the given name.
fn named<'a>(m: &'a Model, ty: &str, name: &str) -> &'a Entity {
    m.of(ty)
        .into_iter()
        .find(|e| name_of(e) == name)
        .unwrap_or_else(|| panic!("no {ty} named {name}"))
}

/// Number of `#n` references in a line, each checked against `f`.
fn for_each_ref(line: &str, mut f: impl FnMut(u64)) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                f(line[start..end].parse().unwrap());
            }
            i = end;
        } else {
            i += 1;
        }
    }
}

fn check_summary_matches_text(o: &GenOptions) {
    let (text, s) = generate(o);
    let m = Model::new(&text);
    assert_eq!(m.count("IFCBUILDINGSTOREY"), s.storeys, "storeys");
    assert_eq!(m.count("IFCCOLUMN"), s.columns, "columns");
    assert_eq!(m.count("IFCBEAM"), s.beams, "beams");
    assert_eq!(m.count("IFCSLAB"), s.slabs, "slabs");
    assert_eq!(m.count("IFCWALL"), s.walls, "walls");
    assert_eq!(m.count("IFCDOOR"), s.doors, "doors");
    assert_eq!(m.count("IFCDUCTSEGMENT"), s.ducts, "ducts");
    assert_eq!(m.ents.len(), s.entities, "entities equals DATA lines");
    assert_eq!(
        text.lines().filter(|l| l.starts_with('#')).count(),
        s.entities
    );
}

#[test]
fn header_is_ifc4_with_generator_names() {
    let (text, _) = generate(&GenOptions::default());
    assert!(text.starts_with("ISO-10303-21;\nHEADER;\n"));
    assert!(text.contains("FILE_DESCRIPTION(('ViewDefinition [DesignTransferView]'),'2;1');"));
    assert!(text.contains("FILE_NAME('plumb-gen.ifc',"));
    assert!(text.contains("'plumb-gen','plumb-gen',"));
    assert!(text.contains("FILE_SCHEMA(('IFC4'));"));
    assert!(text.contains("\nDATA;\n"));
    assert!(text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
}

#[test]
fn default_summary_counts_by_hand() {
    // 3 storeys, 4 x 3 bays, 2 ducts per storey, clash on.
    let (_, s) = generate(&GenOptions::default());
    assert_eq!(
        s,
        GenSummary {
            storeys: 3,
            columns: 3 * 5 * 4,
            beams: 3 * (4 * 4 + 3 * 5),
            slabs: 3,
            walls: 12,
            doors: 3,
            ducts: 6,
            expected_duct_beam_clashes: 3 * 3,
            entities: s.entities,
        }
    );
    assert_eq!(s.columns, 60);
    assert_eq!(s.beams, 93);
    assert_eq!(s.expected_duct_beam_clashes, 9);
}

#[test]
fn summary_matches_text_for_several_option_sets() {
    let sets = [
        GenOptions::default(),
        opts(1, 1, 1, 1, true),
        opts(2, 5, 2, 3, true),
        opts(2, 3, 3, 4, false),
        opts(0, 4, 3, 2, true),
        opts(2, 0, 0, 2, true),
        opts(2, 0, 4, 3, true),
        opts(3, 4, 3, 0, true),
        GenOptions {
            storeys: 2,
            bays_x: 2,
            bays_y: 2,
            ducts_per_storey: 1,
            clash_ducts: true,
            millimetres: false,
            ..GenOptions::default()
        },
    ];
    for o in &sets {
        check_summary_matches_text(o);
    }
}

#[test]
fn expected_clashes_formula() {
    let (_, s) = generate(&opts(2, 5, 2, 3, true));
    // ceil(3/2) = 2 even ducts per storey, times (5-1) inner lines, times 2 storeys.
    assert_eq!(s.expected_duct_beam_clashes, 16);
    let (_, s) = generate(&opts(2, 5, 2, 3, false));
    assert_eq!(s.expected_duct_beam_clashes, 0);
    let (_, s) = generate(&opts(2, 1, 2, 3, true));
    assert_eq!(s.expected_duct_beam_clashes, 0, "one bay has no inner line");
    let (_, s) = generate(&opts(2, 0, 2, 3, true));
    assert_eq!(s.expected_duct_beam_clashes, 0, "zero bays saturates");
}

#[test]
fn every_entity_has_the_ifc4_attribute_count() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let expected: &[(&str, usize)] = &[
        ("IFCPROJECT", 9),
        ("IFCSITE", 14),
        ("IFCBUILDING", 12),
        ("IFCBUILDINGSTOREY", 10),
        ("IFCWALL", 9),
        ("IFCSLAB", 9),
        ("IFCCOLUMN", 9),
        ("IFCBEAM", 9),
        ("IFCDUCTSEGMENT", 9),
        ("IFCOPENINGELEMENT", 9),
        ("IFCDOOR", 13),
        ("IFCRELAGGREGATES", 6),
        ("IFCRELCONTAINEDINSPATIALSTRUCTURE", 6),
        ("IFCRELVOIDSELEMENT", 6),
        ("IFCRELFILLSELEMENT", 6),
        ("IFCRELDEFINESBYPROPERTIES", 6),
        ("IFCPROPERTYSET", 5),
        ("IFCPROPERTYSINGLEVALUE", 4),
        ("IFCUNITASSIGNMENT", 1),
        ("IFCSIUNIT", 4),
        ("IFCGEOMETRICREPRESENTATIONCONTEXT", 6),
        ("IFCGEOMETRICREPRESENTATIONSUBCONTEXT", 10),
        ("IFCLOCALPLACEMENT", 2),
        ("IFCAXIS2PLACEMENT3D", 3),
        ("IFCAXIS2PLACEMENT2D", 2),
        ("IFCCARTESIANPOINT", 1),
        ("IFCDIRECTION", 1),
        ("IFCPRODUCTDEFINITIONSHAPE", 3),
        ("IFCSHAPEREPRESENTATION", 4),
        ("IFCEXTRUDEDAREASOLID", 4),
        ("IFCRECTANGLEPROFILEDEF", 5),
    ];
    for e in &m.ents {
        if let Some((_, n)) = expected.iter().find(|(t, _)| *t == e.ty) {
            assert_eq!(e.args.len(), *n, "{} #{} has {:?}", e.ty, e.id, e.args);
        } else {
            panic!("unexpected entity type {}", e.ty);
        }
    }
    // Every listed type actually occurs in the default file.
    for (ty, _) in expected {
        assert!(m.count(ty) > 0, "{ty} missing");
    }
}

#[test]
fn ids_are_sequential_from_one_and_references_point_backwards() {
    for o in [
        GenOptions::default(),
        opts(2, 3, 2, 3, true),
        opts(0, 2, 2, 1, true),
    ] {
        let (text, s) = generate(&o);
        let ids: Vec<u64> = entities(&text).iter().map(|e| e.id).collect();
        let expected: Vec<u64> = (1..=ids.len() as u64).collect();
        assert_eq!(ids, expected);
        assert_eq!(ids.len(), s.entities);
        // Every #n reference names an existing, earlier entity.
        for line in text.lines().filter(|l| l.starts_with('#')) {
            let eq = line.find('=').unwrap();
            let own: u64 = line[1..eq].parse().unwrap();
            for_each_ref(&line[eq..], |target| {
                assert!(target < own, "forward reference in {line}");
                assert!(target >= 1);
            });
        }
    }
}

#[test]
fn global_ids_are_22_chars_valid_and_unique() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let gids = global_ids(&m);
    assert!(gids.len() > 300, "many rooted entities: {}", gids.len());
    for g in &gids {
        assert_eq!(g.len(), 22, "{g}");
        assert!(plumb_ifc::global_id_to_u128(g).is_some(), "{g}");
    }
    let mut sorted = gids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), gids.len(), "GlobalIds are unique");
}

#[test]
fn rooted_entity_count_matches_expectations() {
    let (text, s) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let rooted = global_ids(&m).len();
    // project, site, building, storeys, elements (slab, columns, beams, walls, doors, openings, ducts),
    // psets (columns, walls, ducts) with one rel each, and the relationships.
    let storey_elements = s.slabs + s.columns + s.beams + s.walls + s.doors + s.ducts + s.doors;
    let psets = s.columns + s.walls + s.ducts;
    let rels_contained = s.storeys;
    let rels_voids_fills = 2 * s.doors;
    let aggregates = 2 + 1;
    let total = 3
        + s.storeys
        + storey_elements
        + 2 * psets
        + rels_contained
        + rels_voids_fills
        + aggregates;
    assert_eq!(rooted, total);
}

#[test]
fn determinism_and_seed_dependence() {
    let a = generate(&GenOptions::default());
    let b = generate(&GenOptions::default());
    assert_eq!(a.0, b.0, "same options give identical bytes");
    assert_eq!(a.1, b.1);

    let other = generate(&GenOptions {
        seed: 2,
        ..GenOptions::default()
    });
    let ma = Model::new(&a.0);
    let mb = Model::new(&other.0);
    assert_eq!(ma.ents.len(), mb.ents.len());
    let ga = global_ids(&ma);
    let gb = global_ids(&mb);
    assert!(
        ga.iter().all(|g| !gb.contains(g)),
        "seed changes every GlobalId"
    );
    // Geometry is seed independent.
    let pa: Vec<String> =
        a.0.lines()
            .filter(|l| l.contains("IFCCARTESIANPOINT"))
            .map(String::from)
            .collect();
    let pb: Vec<String> = other
        .0
        .lines()
        .filter(|l| l.contains("IFCCARTESIANPOINT"))
        .map(String::from)
        .collect();
    assert_eq!(pa, pb);
}

#[test]
fn millimetre_units_and_scaling() {
    let (text, _) = generate(&GenOptions::default());
    assert!(text.contains("IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);"));
    assert!(text.contains("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);"));
    assert!(text.contains("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);"));
    let m = Model::new(&text);
    assert_eq!(unit_factor(&m), 1000.0);
    let col = named(&m, "IFCCOLUMN", "C-L1-0-0");
    assert_box(
        element_box(&m, col.id),
        [[-200.0, -200.0, 0.0], [200.0, 200.0, 2750.0]],
        "column",
    );
}

#[test]
fn metre_units_without_scaling() {
    let o = GenOptions {
        millimetres: false,
        ..GenOptions::default()
    };
    let (text, _) = generate(&o);
    assert!(!text.contains(".MILLI."));
    assert!(text.contains("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"));
    let m = Model::new(&text);
    assert_eq!(unit_factor(&m), 1.0);
    let col = named(&m, "IFCCOLUMN", "C-L1-0-0");
    assert_box(
        element_box(&m, col.id),
        [[-0.2, -0.2, 0.0], [0.2, 0.2, 2.75]],
        "column",
    );
    let door = named(&m, "IFCDOOR", "D-L1");
    assert_eq!(num(&door.args[8]), 2.1);
    assert_eq!(num(&door.args[9]), 0.9);
}

#[test]
fn sample_element_boxes_in_millimetres() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);

    let slab1 = named(&m, "IFCSLAB", "Slab L1");
    assert_box(
        element_box(&m, slab1.id),
        [[-400.0, -400.0, -250.0], [24400.0, 18400.0, 0.0]],
        "slab L1",
    );
    let slab2 = named(&m, "IFCSLAB", "Slab L2");
    assert_box(
        element_box(&m, slab2.id),
        [[-400.0, -400.0, 3250.0], [24400.0, 18400.0, 3500.0]],
        "slab L2",
    );

    let col = named(&m, "IFCCOLUMN", "C-L2-4-3");
    assert_box(
        element_box(&m, col.id),
        [[23800.0, 17800.0, 3500.0], [24200.0, 18200.0, 6250.0]],
        "column L2 corner",
    );

    let beam = named(&m, "IFCBEAM", "B-L1-1");
    assert_box(
        element_box(&m, beam.id),
        [[200.0, -150.0, 2750.0], [5800.0, 150.0, 3250.0]],
        "beam x line 0",
    );
    // Beams are numbered x-direction first: 4 bays x 4 lines = 16, so B-L1-17 is the first y beam.
    let ybeam = named(&m, "IFCBEAM", "B-L1-17");
    assert_box(
        element_box(&m, ybeam.id),
        [[-150.0, 200.0, 2750.0], [150.0, 5800.0, 3250.0]],
        "beam y line 0",
    );

    let ws = named(&m, "IFCWALL", "W-L1-S");
    assert_box(
        element_box(&m, ws.id),
        [[-400.0, -400.0, 0.0], [24400.0, -200.0, 3250.0]],
        "south wall",
    );
    let wn = named(&m, "IFCWALL", "W-L1-N");
    assert_box(
        element_box(&m, wn.id),
        [[-400.0, 18200.0, 0.0], [24400.0, 18400.0, 3250.0]],
        "north wall",
    );
    let ww = named(&m, "IFCWALL", "W-L1-W");
    assert_box(
        element_box(&m, ww.id),
        [[-400.0, -200.0, 0.0], [-200.0, 18200.0, 3250.0]],
        "west wall",
    );
    let we = named(&m, "IFCWALL", "W-L1-E");
    assert_box(
        element_box(&m, we.id),
        [[24200.0, -200.0, 0.0], [24400.0, 18200.0, 3250.0]],
        "east wall",
    );

    let door = named(&m, "IFCDOOR", "D-L1");
    assert_box(
        element_box(&m, door.id),
        [[2550.0, -400.0, 0.0], [3450.0, -200.0, 2100.0]],
        "door",
    );
    assert_eq!(num(&door.args[8]), 2100.0);
    assert_eq!(num(&door.args[9]), 900.0);
    assert_eq!(door.args[10], ".DOOR.");
    assert_eq!(door.args[11], ".SINGLE_SWING_LEFT.");

    let duct1 = named(&m, "IFCDUCTSEGMENT", "Duct L1-1");
    assert_box(
        element_box(&m, duct1.id),
        [[500.0, 2800.0, 2850.0], [23500.0, 3200.0, 3150.0]],
        "clash duct L1-1",
    );
    let duct2 = named(&m, "IFCDUCTSEGMENT", "Duct L1-2");
    assert_box(
        element_box(&m, duct2.id),
        [[500.0, 8800.0, 2350.0], [23500.0, 9200.0, 2650.0]],
        "normal duct L1-2",
    );
    let duct_l2 = named(&m, "IFCDUCTSEGMENT", "Duct L2-1");
    assert_box(
        element_box(&m, duct_l2.id),
        [[500.0, 2800.0, 6350.0], [23500.0, 3200.0, 6650.0]],
        "clash duct L2-1",
    );
    let duct_l3 = named(&m, "IFCDUCTSEGMENT", "Duct L3-2");
    assert_box(
        element_box(&m, duct_l3.id),
        [[500.0, 8800.0, 9350.0], [23500.0, 9200.0, 9650.0]],
        "normal duct L3-2",
    );
}

#[test]
fn duct_z_ranges_follow_clash_flag() {
    let (text, s) = generate(&opts(3, 4, 3, 4, true));
    let m = Model::new(&text);
    let ducts = m.of("IFCDUCTSEGMENT");
    assert_eq!(ducts.len(), s.ducts);
    let h = 3.5 * 1000.0;
    for d in ducts {
        // Names are "Duct L{level}-{index}" with 1-based level and index.
        let name = name_of(d);
        let (level_part, index_part) = name.trim_start_matches("Duct L").split_once('-').unwrap();
        let level: f64 = level_part.parse().unwrap();
        let idx: usize = index_part.parse().unwrap();
        let zk = (level - 1.0) * h;
        let (lo, hi) = (element_box(&m, d.id).0[2], element_box(&m, d.id).1[2]);
        if idx % 2 == 1 {
            // Duct d (0-based) even -> 1-based odd: clashing.
            assert_close(lo, zk + h - 650.0, 1e-6, &format!("{name} z min"));
            assert_close(hi, zk + h - 350.0, 1e-6, &format!("{name} z max"));
        } else {
            assert_close(lo, zk + h - 1150.0, 1e-6, &format!("{name} z min"));
            assert_close(hi, zk + h - 850.0, 1e-6, &format!("{name} z max"));
        }
    }
    // With clashing off, every duct is in the low band.
    let (text, _) = generate(&opts(1, 4, 3, 4, false));
    let m = Model::new(&text);
    for d in m.of("IFCDUCTSEGMENT") {
        let (lo, hi) = (element_box(&m, d.id).0[2], element_box(&m, d.id).1[2]);
        assert_close(lo, 2350.0, 1e-6, "no clash z min");
        assert_close(hi, 2650.0, 1e-6, "no clash z max");
    }
}

/// Counts duct-beam pairs with positive-volume overlap in the generated boxes.
fn duct_beam_overlaps(text: &str) -> usize {
    let m = Model::new(text);
    let beams: Vec<_> = m
        .of("IFCBEAM")
        .iter()
        .map(|b| element_box(&m, b.id))
        .collect();
    let mut n = 0;
    for d in m.of("IFCDUCTSEGMENT") {
        let db = element_box(&m, d.id);
        n += beams.iter().filter(|b| overlaps(&db, b)).count();
    }
    n
}

#[test]
fn clash_ducts_really_hit_beams_as_counted() {
    for (o, expected) in [
        (GenOptions::default(), 9),
        (opts(2, 5, 2, 3, true), 16),
        (opts(2, 3, 3, 4, false), 0),
        (opts(1, 1, 2, 2, true), 0),
    ] {
        let (text, s) = generate(&o);
        assert_eq!(s.expected_duct_beam_clashes, expected);
        assert_eq!(duct_beam_overlaps(&text), expected, "{o:?}");
    }
}

#[test]
fn door_opening_relationships() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let door = named(&m, "IFCDOOR", "D-L1");
    let opening = named(&m, "IFCOPENINGELEMENT", "Opening D-L1");
    assert_eq!(opening.args[8], ".OPENING.");
    // Opening box equals door box.
    assert_box(
        element_box(&m, opening.id),
        [[2550.0, -400.0, 0.0], [3450.0, -200.0, 2100.0]],
        "opening",
    );

    let wall_s = named(&m, "IFCWALL", "W-L1-S");
    let voids: Vec<_> = m
        .of("IFCRELVOIDSELEMENT")
        .into_iter()
        .filter(|e| r(&e.args[5]) == opening.id)
        .collect();
    assert_eq!(voids.len(), 1);
    assert_eq!(r(&voids[0].args[4]), wall_s.id);

    let fills: Vec<_> = m
        .of("IFCRELFILLSELEMENT")
        .into_iter()
        .filter(|e| r(&e.args[4]) == opening.id)
        .collect();
    assert_eq!(fills.len(), 1);
    assert_eq!(r(&fills[0].args[5]), door.id);
}

#[test]
fn containment_lists_all_storey_elements_but_not_openings() {
    let (text, s) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let rels = m.of("IFCRELCONTAINEDINSPATIALSTRUCTURE");
    assert_eq!(rels.len(), s.storeys);
    let per_storey = 1 + 60 / 3 + 93 / 3 + 4 + 1 + 2;
    for rel in rels {
        let items = refs(&rel.args[4]);
        assert_eq!(items.len(), per_storey);
        for id in &items {
            let ty = &m.get(*id).ty;
            assert_ne!(ty, "IFCOPENINGELEMENT");
        }
        let storey = m.get(r(&rel.args[5]));
        assert_eq!(storey.ty, "IFCBUILDINGSTOREY");
    }
}

#[test]
fn spatial_structure_and_storey_elevations() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    assert_eq!(m.count("IFCPROJECT"), 1);
    assert_eq!(m.count("IFCSITE"), 1);
    assert_eq!(m.count("IFCBUILDING"), 1);
    assert_eq!(m.count("IFCGEOMETRICREPRESENTATIONCONTEXT"), 1);
    assert_eq!(m.count("IFCGEOMETRICREPRESENTATIONSUBCONTEXT"), 1);
    let storeys = m.of("IFCBUILDINGSTOREY");
    for (k, st) in storeys.iter().enumerate() {
        assert_eq!(name_of(st), format!("Level {}", k + 1));
        assert_close(num(&st.args[9]), k as f64 * 3500.0, 1e-6, "elevation");
    }
    let aggregates = m.of("IFCRELAGGREGATES");
    assert_eq!(aggregates.len(), 3);
    let building_agg = aggregates
        .iter()
        .find(|a| r(&a.args[4]) == m.of("IFCBUILDING")[0].id)
        .expect("building aggregates storeys");
    assert_eq!(refs(&building_agg.args[5]).len(), 3);
    // The project context is the 3D model context.
    let project = m.of("IFCPROJECT")[0];
    let ctx = m.get(refs(&project.args[7])[0]);
    assert_eq!(unquote(&ctx.args[1]), "Model");
    assert_eq!(ctx.args[2], "3");
    assert_eq!(ctx.args[3], "1.E-5");
}

#[test]
fn zero_storeys_is_valid_and_empty_of_storeys() {
    let (text, s) = generate(&opts(0, 2, 2, 2, true));
    assert_eq!(s.storeys, 0);
    let m = Model::new(&text);
    assert_eq!(m.count("IFCBUILDINGSTOREY"), 0);
    assert_eq!(m.count("IFCSLAB"), 0);
    assert_eq!(m.count("IFCSITE"), 1);
    // Only the project-site and site-building aggregates remain.
    assert_eq!(m.count("IFCRELAGGREGATES"), 2);
    assert_eq!(s.entities, m.ents.len());
}

#[test]
fn real_tokens_always_contain_a_dot() {
    let (text, _) = generate(&GenOptions {
        bay_size: 1e-9,
        storey_height: 1e18,
        ..GenOptions::default()
    });
    let mut saw_exponent = false;
    for line in text.lines().filter(|l| l.starts_with('#')) {
        let cleaned = strip_strings_and_refs(line);
        for word in cleaned
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+'))
        {
            if word.is_empty() || !word.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            if word.chars().any(|c| c.is_ascii_alphabetic() && c != 'E') {
                continue; // identifiers like IFCAXIS2PLACEMENT3D
            }
            if word.contains('E') {
                saw_exponent = true;
                assert!(word.contains('.'), "exponent real needs '.': {word}");
                continue;
            }
            if word == "3" {
                continue; // CoordinateSpaceDimension is an INTEGER
            }
            assert!(word.contains('.'), "real without '.': {word} in {line}");
        }
    }
    assert!(saw_exponent, "tiny and huge values use exponent form");
}

/// Removes quoted strings and `#n` references so only literal tokens remain.
fn strip_strings_and_refs(line: &str) -> String {
    let mut out = String::new();
    let mut in_str = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            in_str = !in_str;
            out.push(' ');
        } else if in_str {
            continue;
        } else if c == '#' {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn malformed_options_do_not_panic() {
    let weird = [
        GenOptions {
            bay_size: f64::NAN,
            storey_height: f64::INFINITY,
            ..GenOptions::default()
        },
        GenOptions {
            bay_size: -6.0,
            storey_height: -3.5,
            ..GenOptions::default()
        },
        GenOptions {
            bay_size: 0.0,
            storey_height: 0.0,
            ..GenOptions::default()
        },
        GenOptions {
            seed: u64::MAX,
            ..GenOptions::default()
        },
        GenOptions {
            bays_x: 0,
            bays_y: 0,
            ducts_per_storey: 5,
            ..GenOptions::default()
        },
        GenOptions {
            ducts_per_storey: 0,
            ..GenOptions::default()
        },
    ];
    for o in &weird {
        let (text, s) = generate(o);
        let m = Model::new(&text);
        assert_eq!(s.entities, m.ents.len());
        assert_eq!(m.count("IFCBUILDINGSTOREY"), s.storeys);
        assert_eq!(m.count("IFCDUCTSEGMENT"), s.ducts);
        // Non-finite lengths are written as zero, never as NaN or inf. Quoted strings (GUIDs
        // may contain any letters) are excluded from the check.
        for line in text.lines().filter(|l| l.starts_with('#')) {
            let cleaned = strip_strings_and_refs(line);
            assert!(
                !cleaned.contains("NaN") && !cleaned.contains("inf"),
                "{line}"
            );
        }
    }
}

#[test]
fn seed_max_produces_valid_guids() {
    let (text, _) = generate(&GenOptions {
        seed: u64::MAX,
        ..GenOptions::default()
    });
    let m = Model::new(&text);
    for g in global_ids(&m) {
        assert_eq!(g.len(), 22);
    }
}

#[test]
fn zero_bays_have_no_beams_and_one_column_per_grid_point() {
    let (text, s) = generate(&opts(2, 0, 3, 2, true));
    let m = Model::new(&text);
    // Along y only: bays_y beams on each of the bays_x+1 = 1 lines.
    assert_eq!(s.beams, 2 * 3);
    assert_eq!(m.count("IFCBEAM"), 6);
    assert_eq!(m.count("IFCCOLUMN"), 2 * 4);
}
